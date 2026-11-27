//! 领域层统一错误类型。
//!
//! 服务端 `ApiError` 依赖这里的错误分类完成 HTTP 状态映射，
//! 新增变体时需同步 `crates/onesite-server/src/error.rs`。

use thiserror::Error;

/// 领域层错误。
#[derive(Debug, Error)]
pub enum CoreError {
    /// 配置内容不合法。
    #[error("配置无效：{0}")]
    Config(String),
    /// 读取配置文件失败。
    #[error("读取配置文件失败：{0}")]
    Io(#[from] std::io::Error),
    /// 口令哈希或校验失败。
    #[error("口令处理失败：{0}")]
    Password(String),
    /// 数据库操作失败（连接 / SQL / 迁移）。
    #[error("数据库操作失败：{0}")]
    Db(String),
    /// 目标资源不存在。
    #[error("资源不存在：{0}")]
    NotFound(String),
    /// 与现有数据冲突（如用户名重复）。
    #[error("数据冲突：{0}")]
    Conflict(String),
    /// 入参校验未通过。
    #[error("参数无效：{0}")]
    Validation(String),
    /// 未认证或会话已失效。
    #[error("未认证或会话已失效")]
    Unauthorized,
}
