//! 升级后的既有站点重识别。
//!
//! 识别能力随版本演进（新增资源包类型、框架、支持程度判定）会变强，但站点目录
//! 本身一个字节都没动，单靠目录指纹无法让旧结论失效。所以每次启动都用
//! [`crate::siteinfo::RULES_VERSION`] 与库中记录的版本比对：版本变了就在后台
//! 按新规则重扫一遍既有站点，把「以前判为不支持 / 部分支持，现在能跑」的站点刷出来，
//! 同时清空技术指纹缓存，并把变化写进审计日志。
//!
//! 设计约束：
//!
//! - **幂等**：版本一致时直接跳过，重复启动不会重复扫盘；
//! - **不阻塞启动**：整体丢进 `tokio::spawn` 的后台任务，扫描本身在阻塞线程池；
//! - **有界**：只扫站点目录一层子目录，单站点扫描由 `siteinfo` 自己限条目数。

use std::collections::BTreeMap;

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use serde::{Deserialize, Serialize};

use crate::siteinfo::{self, RULES_VERSION};
use crate::state::AppState;
use crate::store::{audit, DbResultExt};

/// 上一次识别结果的快照（存 `settings` 表）。
pub const SNAPSHOT_KEY: &str = "internal.recognize.snapshot";

/// 上次识别结果的持久化形态：规则版本 + `slug -> support`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    /// 上次完成识别时的 [`RULES_VERSION`]，为 0 表示从未识别过。
    #[serde(default)]
    pub version: u32,
    /// `slug -> support`（`supported` / `partial` / `unsupported`）。
    #[serde(default)]
    pub support: BTreeMap<String, String>,
}

/// 一次重识别的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshReport {
    /// 是否因为规则版本一致而跳过。
    pub skipped: bool,
    /// 实际重扫的站点数。
    pub scanned: usize,
    /// 支持程度发生变化的站点（含降级）。
    pub changed: Vec<String>,
    /// 由不支持 / 部分支持变为支持的站点。
    pub upgraded: Vec<String>,
}

/// 对比旧快照与新结果，得出变化集合。
///
/// 只比较两版都出现过的 slug：新增站点本来就没结论可对比，不算「重识别变化」。
fn classify(
    prev: &BTreeMap<String, String>,
    now: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>) {
    let mut changed = Vec::new();
    let mut upgraded = Vec::new();
    for (slug, support) in now {
        let Some(before) = prev.get(slug) else {
            continue;
        };
        if before != support {
            changed.push(slug.clone());
            if before != "supported" && support == "supported" {
                upgraded.push(slug.clone());
            }
        }
    }
    (changed, upgraded)
}

/// 读取「默认文档」设置，与托管 / 列表探测保持一致。
async fn index_file(state: &AppState) -> String {
    let flat = crate::store::settings::load(&state.db)
        .await
        .unwrap_or_default();
    flat.get(crate::paths::INDEX_FILE_KEY)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "index.html".to_owned())
}

/// 按当前规则重扫既有站点；规则版本没变时直接跳过。
pub async fn refresh(state: &AppState) -> Result<RefreshReport, CoreError> {
    let flat = crate::store::settings::load(&state.db).await?;
    let prev: Snapshot = flat
        .get(SNAPSHOT_KEY)
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    if prev.version == RULES_VERSION {
        return Ok(RefreshReport {
            skipped: true,
            ..RefreshReport::default()
        });
    }

    let dirs = crate::paths::resolve(state).await;
    let index = index_file(state).await;
    let rows = state
        .db
        .run_blocking(|conn| {
            let mut stmt = conn
                .prepare("SELECT slug FROM sites ORDER BY id ASC")
                .db()?;
            let mut rows = stmt.query([]).db()?;
            let mut out: Vec<String> = Vec::new();
            while let Some(row) = rows.next().db()? {
                let slug: Option<String> = row.get(0).db()?;
                out.push(slug.unwrap_or_default());
            }
            Ok(out)
        })
        .await?;

    let root = dirs.sites_dir.clone();
    let (now, scanned) = tokio::task::spawn_blocking(move || {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let mut count = 0usize;
        for slug in rows {
            let slug = slug.trim().to_owned();
            // 外链站点没有目录，跳过；目录被手工删掉的也跳过，留给人处理。
            if slug.is_empty() || !root.join(&slug).is_dir() {
                continue;
            }
            let info = siteinfo::probe(&root, &slug, &index);
            count += 1;
            map.insert(slug, info.support);
        }
        (map, count)
    })
    .await
    .unwrap_or_else(|err| {
        tracing::warn!(error = %err, "重识别扫描线程异常退出");
        (BTreeMap::new(), 0)
    });

    let (changed, upgraded) = classify(&prev.support, &now);
    let mut changed = changed;
    let mut upgraded = upgraded;
    changed.sort();
    upgraded.sort();

    // 识别规则变了，旧的技术指纹同样是过期结论，直接清掉让后台按需重算。
    let cleared = crate::tech::clear_all(&state.db).await;

    let next = Snapshot {
        version: RULES_VERSION,
        support: now,
    };
    if let Ok(payload) = serde_json::to_string(&next) {
        let db = state.db.clone();
        db.run_blocking(move |conn| {
            conn.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                rusqlite::params![SNAPSHOT_KEY, payload, now_unix()],
            )
            .db()?;
            Ok(())
        })
        .await?;
    }

    let report = RefreshReport {
        skipped: false,
        scanned,
        changed: std::mem::take(&mut changed),
        upgraded: std::mem::take(&mut upgraded),
    };

    if !report.changed.is_empty() || !report.upgraded.is_empty() {
        let detail = format!(
            "识别规则 v{RULES_VERSION}：重扫 {} 个站点，{} 个结论变化，{} 个现已支持；清空 {} 条技术指纹缓存",
            report.scanned,
            report.changed.len(),
            report.upgraded.len(),
            cleared
        );
        let entry = audit::AuditEntry::new(None, "site.recognize", "system", detail, None);
        if let Err(err) = audit::write(&state.db, entry).await {
            tracing::warn!(error = %err, "写入重识别审计日志失败");
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(items: &[(&str, &str)]) -> BTreeMap<String, String> {
        items
            .iter()
            .map(|(slug, support)| ((*slug).to_owned(), (*support).to_owned()))
            .collect()
    }

    #[test]
    fn newly_supported_site_is_reported_as_upgraded() {
        let prev = map(&[
            ("source-repo", "unsupported"),
            ("streamlit-app", "partial"),
            ("plain-site", "supported"),
        ]);
        let now = map(&[
            ("source-repo", "supported"),
            ("streamlit-app", "supported"),
            ("plain-site", "supported"),
        ]);
        let (changed, upgraded) = classify(&prev, &now);
        assert_eq!(
            changed,
            vec!["source-repo".to_owned(), "streamlit-app".to_owned()]
        );
        assert_eq!(
            upgraded,
            vec!["source-repo".to_owned(), "streamlit-app".to_owned()]
        );
    }

    #[test]
    fn downgraded_site_is_changed_but_not_upgraded() {
        let prev = map(&[("site-a", "supported")]);
        let now = map(&[("site-a", "unsupported")]);
        let (changed, upgraded) = classify(&prev, &now);
        assert_eq!(changed, vec!["site-a".to_owned()]);
        assert!(upgraded.is_empty());
    }

    #[test]
    fn untouched_sites_are_not_reported() {
        let prev = map(&[("site-a", "supported"), ("site-b", "partial")]);
        let now = prev.clone();
        let (changed, upgraded) = classify(&prev, &now);
        assert!(changed.is_empty());
        assert!(upgraded.is_empty());
    }

    #[test]
    fn new_slug_without_history_is_not_a_change() {
        let prev = map(&[("site-a", "supported")]);
        let now = map(&[("site-a", "supported"), ("site-b", "unsupported")]);
        let (changed, upgraded) = classify(&prev, &now);
        assert!(changed.is_empty());
        assert!(upgraded.is_empty());
    }

    #[test]
    fn snapshot_roundtrips_and_defaults_to_version_zero() {
        let empty: Snapshot = serde_json::from_str("{}").expect("空对象应可解析");
        assert_eq!(empty.version, 0);
        assert!(empty.support.is_empty());

        let snapshot = Snapshot {
            version: RULES_VERSION,
            support: map(&[("site-a", "supported")]),
        };
        let raw = serde_json::to_string(&snapshot).expect("序列化应成功");
        let back: Snapshot = serde_json::from_str(&raw).expect("反序列化应成功");
        assert_eq!(back.version, RULES_VERSION);
        assert_eq!(
            back.support.get("site-a").map(String::as_str),
            Some("supported")
        );
    }
}
