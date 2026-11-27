//! 运行日志查询接口：读取落盘日志并支持级别筛选、关键字过滤与分页。
//!
//! 日志由 [`crate::logging`] 以 tracing 默认文本格式写入，
//! 每行形如 `2026-11-26T02:11:22.123456Z  INFO 已应用数据库迁移`。

use std::fs;
use std::io::{Read, Seek, SeekFrom};

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::ensure_admin;
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::logging;
use crate::state::AppState;

/// 单次最多解析的日志字节数（从文件尾部往前读）。
const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;
/// 默认每页条数。
const DEFAULT_PER_PAGE: u32 = 100;
/// 每页条数上限。
const MAX_PER_PAGE: u32 = 500;

/// 日志查询参数。
#[derive(Debug, Default, Deserialize)]
pub struct LogQuery {
    /// `all` / `error` / `warn` / `info` / `debug` / `trace`。
    pub level: Option<String>,
    /// 关键字（大小写不敏感）。
    #[serde(alias = "q")]
    pub keyword: Option<String>,
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

#[derive(Debug, Clone)]
struct LogLine {
    index: usize,
    ts: String,
    level: String,
    message: String,
}

/// `GET /api/logs`
pub async fn list(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<LogQuery>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;

    let path = logging::log_path(&state.config.paths.data_dir);
    let (raw, size, truncated) = read_tail(&path)?;
    let lines = parse(&raw);
    let counts = count_levels(&lines);

    let level = query
        .level
        .as_deref()
        .map(str::trim)
        .map(str::to_lowercase)
        .filter(|value| !value.is_empty() && value != "all");
    let keyword = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);

    let filtered: Vec<&LogLine> = lines
        .iter()
        .filter(|line| match &level {
            Some(level) => line.level.eq_ignore_ascii_case(level),
            None => true,
        })
        .filter(|line| match &keyword {
            Some(keyword) => line.message.to_lowercase().contains(keyword),
            None => true,
        })
        .collect();

    let per_page = query
        .per_page
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_PER_PAGE)
        .min(MAX_PER_PAGE);
    let total = filtered.len() as i64;
    let total_pages = if total == 0 {
        1
    } else {
        (total + per_page as i64 - 1) / per_page as i64
    };
    let page = query.page.unwrap_or(1).max(1) as i64;
    let page = page.min(total_pages);

    // 最新日志在前：倒序取页。
    let start = ((page - 1) * per_page as i64) as usize;
    let items: Vec<Value> = filtered
        .iter()
        .rev()
        .skip(start)
        .take(per_page as usize)
        .map(|line| {
            json!({
                "index": line.index,
                "time": line.ts,
                "level": line.level,
                "message": line.message,
            })
        })
        .collect();

    Ok(json_ok(json!({
        "items": items,
        "total": total,
        "page": page,
        "per_page": per_page,
        "total_pages": total_pages,
        "counts": counts,
        "file": path.display().to_string(),
        "size": size,
        "truncated": truncated,
    })))
}

/// 从文件尾部读取日志文本，返回（文本, 文件大小, 是否只读了尾部）。
fn read_tail(path: &std::path::Path) -> Result<(String, u64, bool), ApiError> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        // 尚未产生日志时返回空集，而不是报错。
        Err(_) => return Ok((String::new(), 0, false)),
    };
    let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let truncated = size > MAX_READ_BYTES;
    if truncated {
        let offset = size - MAX_READ_BYTES;
        file.seek(SeekFrom::Start(offset))
            .map_err(|err| ApiError::internal(format!("读取日志失败：{err}")))?;
    }
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer)
        .map_err(|err| ApiError::internal(format!("读取日志失败：{err}")))?;
    let mut text = String::from_utf8_lossy(&buffer).to_string();
    if truncated {
        // 丢弃可能被截断的首行。
        if let Some(pos) = text.find('\n') {
            text.drain(..=pos);
        }
    }
    Ok((text, size, truncated))
}

/// 解析日志文本为结构化行。
fn parse(text: &str) -> Vec<LogLine> {
    let mut lines: Vec<LogLine> = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim_end_matches('\r');
        if raw.trim().is_empty() {
            continue;
        }
        match split_line(raw) {
            Some((ts, level, message)) => lines.push(LogLine {
                index: lines.len() + 1,
                ts,
                level,
                message,
            }),
            None => {
                // 续行（如多行错误堆栈）并入上一条。
                if let Some(last) = lines.last_mut() {
                    last.message.push('\n');
                    last.message.push_str(raw);
                }
            }
        }
    }
    lines
}

/// 拆分 `时间 级别 正文`，非日志行返回 `None`。
fn split_line(raw: &str) -> Option<(String, String, String)> {
    let (ts, rest) = raw.split_once(' ')?;
    if !ts.contains('T') && !ts.contains('-') {
        return None;
    }
    let rest = rest.trim_start();
    let (level, message) = rest.split_once(' ').unwrap_or((rest, ""));
    let level = level.trim();
    if !matches!(level, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR") {
        return None;
    }
    Some((
        ts.to_owned(),
        level.to_owned(),
        message.trim_start().to_owned(),
    ))
}

/// 统计各级别条数。
fn count_levels(lines: &[LogLine]) -> Value {
    let mut counts = json!({"trace": 0, "debug": 0, "info": 0, "warn": 0, "error": 0, "other": 0});
    for line in lines {
        let key = line.level.to_lowercase();
        let key = if matches!(key.as_str(), "trace" | "debug" | "info" | "warn" | "error") {
            key
        } else {
            "other".to_owned()
        };
        let current = counts.get(&key).and_then(Value::as_i64).unwrap_or(0);
        counts[&key] = json!(current + 1);
    }
    counts
}
