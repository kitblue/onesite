//! OneSite 3.0 领域层：配置装配、领域模型、口令与会话令牌工具。
//!
//! 该 crate 刻意不依赖任何 HTTP / 数据库框架，使纯逻辑可以在单元测试中
//! 独立验证；服务端 crate 只调用这里的公开 API。

pub mod config;
pub mod error;
pub mod legacy_hash;
pub mod model;
pub mod password;
pub mod token;
pub mod validate;

/// OneSite 语义版本号，来源于 `Cargo.toml`。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
