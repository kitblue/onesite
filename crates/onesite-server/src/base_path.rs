//! 部署路径前缀（飞牛统一网关 `/app/<appname>`）。
//!
//! 端口模式下应用挂在站点根（`/`）；统一网关模式下飞牛把请求转发到
//! `/app/onesite/...`，应用侧必须用同一前缀注册路由、生成站内链接，
//! 否则静态资源、接口与站点托管都会 404。前缀来源按顺序取：
//!
//! 1. `FNNAS_GATEWAY_PREFIX`（飞牛统一网关注入，形如 `/app/onesite`）
//! 2. `ONESITE_BASE_PATH`（手工部署时的显式覆盖，留空表示挂在根路径）
//!
//! 前缀在进程生命周期内不变，只读一次并缓存。

use std::sync::OnceLock;

static BASE_PATH: OnceLock<String> = OnceLock::new();

/// 归一化：以 `/` 开头、不带结尾 `/`；空串表示挂在根路径。
fn normalize(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

/// 当前前缀；未挂在子路径时返回空串。
pub fn get() -> &'static str {
    BASE_PATH.get_or_init(|| {
        let raw = std::env::var("FNNAS_GATEWAY_PREFIX")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| std::env::var("ONESITE_BASE_PATH").ok())
            .unwrap_or_default();
        normalize(&raw)
    })
}

/// 给站内绝对路径补前缀：`join("/api/a")` → `/app/onesite/api/a`。
pub fn join(path: &str) -> String {
    let base = get();
    if base.is_empty() {
        return path.to_owned();
    }
    if path.is_empty() || path == "/" {
        return format!("{base}/");
    }
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

/// 前缀根（供入口配置与重定向使用）：`/app/onesite/` 或 `/`。
pub fn root() -> String {
    let base = get();
    if base.is_empty() {
        "/".to_owned()
    } else {
        format!("{base}/")
    }
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn normalizes_prefix() {
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("/"), "");
        assert_eq!(normalize("/app/onesite"), "/app/onesite");
        assert_eq!(normalize("/app/onesite/"), "/app/onesite");
        assert_eq!(normalize("app/onesite"), "/app/onesite");
        assert_eq!(normalize("  /app/onesite//  "), "/app/onesite");
    }
}
