//! 打赏收款码：图片以 BLOB 存库，固定单行（`id = 1`）。
//!
//! 后台「设置 → 打赏」上传/更换/清除的收款码不落任何文件，
//! 门户与后台预览统一按 `/donation/qr` 取图；表里没有行即视为「用内置默认图」。

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use rusqlite::{params, OptionalExtension};

use crate::store::{Db, DbResultExt};

/// 收款码元信息（不含图片字节）。
#[derive(Debug, Clone, Copy)]
pub struct DonationQr {
    /// 是否为后台上传的自有图片；`false` 表示使用内置默认图。
    pub custom: bool,
    pub mime: &'static str,
    pub size: i64,
    /// 最后更新时间；使用默认图时为 0，用于前端拼缓存击穿参数。
    pub updated_at: i64,
}

/// 取元信息；无自有图片时返回「使用默认图」。
pub async fn meta(db: &Db) -> Result<DonationQr, CoreError> {
    let row = db
        .run_blocking(|conn| {
            conn.query_row(
                "SELECT mime, size, updated_at FROM donation_qr WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .db()
        })
        .await?;
    Ok(match row {
        Some((mime, size, updated_at)) => DonationQr {
            custom: true,
            mime: static_mime(&mime),
            size,
            updated_at,
        },
        None => DonationQr {
            custom: false,
            mime: crate::assets::DONATION_QR_DEFAULT_MIME,
            size: crate::assets::DONATION_QR_DEFAULT.len() as i64,
            updated_at: 0,
        },
    })
}

/// 数据库里的 MIME 只有少数几种（上传时由 `sniff` 决定），
/// 这里映射成静态字符串，省掉调用点到处传 `String`。
fn static_mime(mime: &str) -> &'static str {
    match mime {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        "image/svg+xml" => "image/svg+xml",
        "image/x-icon" | "image/vnd.microsoft.icon" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// 取图片字节与 MIME；无自有图片时返回 `None`（由调用方回退到默认图）。
pub async fn bytes(db: &Db) -> Result<Option<(&'static str, Vec<u8>)>, CoreError> {
    let row = db
        .run_blocking(|conn| {
            conn.query_row(
                "SELECT mime, bytes FROM donation_qr WHERE id = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
            )
            .optional()
            .db()
        })
        .await?;
    Ok(row.map(|(mime, data)| (static_mime(&mime), data)))
}

/// 写入（上传或更换）自有收款码，返回落库后的元信息。
pub async fn save(db: &Db, mime: &str, data: &[u8]) -> Result<DonationQr, CoreError> {
    let mime = mime.to_owned();
    let payload = data.to_vec();
    let size = i64::try_from(payload.len()).unwrap_or(i64::MAX);
    db.run_blocking(move |conn| {
        let now = now_unix();
        conn.execute(
            "INSERT INTO donation_qr (id, mime, bytes, size, updated_at) VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                 mime = excluded.mime,
                 bytes = excluded.bytes,
                 size = excluded.size,
                 updated_at = excluded.updated_at",
            params![mime, payload, size, now],
        )
        .db()?;
        Ok(())
    })
    .await?;
    meta(db).await
}

/// 清除自有收款码，回到内置默认图；返回是否真的删掉了行。
pub async fn clear(db: &Db) -> Result<bool, CoreError> {
    let removed = db
        .run_blocking(|conn| {
            conn.execute("DELETE FROM donation_qr WHERE id = 1", [])
                .db()
        })
        .await?;
    Ok(removed > 0)
}
