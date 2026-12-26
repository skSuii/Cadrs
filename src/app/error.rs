//! 应用层统一错误类型与稳定错误码。
//!
//! 错误码是 CLI JSON 协议、C ABI 与 Rust API 共用的稳定契约：
//! - `E_USAGE`：命令或参数用法错误（CLI 退出码 2）；
//! - `E_IO`：文件读写失败；
//! - `E_FORMAT`：文件格式无法解析；
//! - `E_NOT_FOUND`：实体 / 别名 / 图层 / 块不存在；
//! - `E_BAD_ARG`：参数取值非法（数值、类型不匹配等）；
//! - `E_UNKNOWN_LAYER`：引用了不存在的图层；
//! - `E_UNKNOWN_OP`：未知 op 名；
//! - `E_UNSUPPORTED`：该实体类型不支持此操作；
//! - `E_RENDER`：渲染 / 导出失败；
//! - `E_EMPTY`：文档为空或没有可操作内容。

use std::fmt;

/// 用法错误。
pub const E_USAGE: &str = "E_USAGE";
/// 文件读写错误。
pub const E_IO: &str = "E_IO";
/// 文件格式错误。
pub const E_FORMAT: &str = "E_FORMAT";
/// 对象不存在。
pub const E_NOT_FOUND: &str = "E_NOT_FOUND";
/// 参数非法。
pub const E_BAD_ARG: &str = "E_BAD_ARG";
/// 未知图层。
pub const E_UNKNOWN_LAYER: &str = "E_UNKNOWN_LAYER";
/// 未知 op。
pub const E_UNKNOWN_OP: &str = "E_UNKNOWN_OP";
/// 不支持的操作。
pub const E_UNSUPPORTED: &str = "E_UNSUPPORTED";
/// 渲染 / 导出失败。
pub const E_RENDER: &str = "E_RENDER";
/// 空文档。
pub const E_EMPTY: &str = "E_EMPTY";

/// 应用层错误：稳定错误码 + 可读信息 + 可选修复提示 + 批量操作中的 op 序号。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppError {
    /// 稳定错误码，取值见模块常量 `E_*`。
    pub code: String,
    /// 面向人的错误描述。
    pub message: String,
    /// 可选的修复提示（例如应先用哪个 op 创建图层）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// `apply` / 批量执行中失败 op 的下标（从 0 开始）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<usize>,
}

/// 应用层结果别名。
pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// 以错误码与消息构造错误。
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into(), hint: None, op_index: None }
    }

    /// 附加修复提示。
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// 用法错误。
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(E_USAGE, message)
    }
    /// IO 错误。
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(E_IO, message)
    }
    /// 格式错误。
    pub fn format(message: impl Into<String>) -> Self {
        Self::new(E_FORMAT, message)
    }
    /// 未找到。
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(E_NOT_FOUND, message)
    }
    /// 参数非法。
    pub fn bad_arg(message: impl Into<String>) -> Self {
        Self::new(E_BAD_ARG, message)
    }
    /// 资源不支持。
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(E_UNSUPPORTED, message)
    }
    /// 渲染失败。
    pub fn render(message: impl Into<String>) -> Self {
        Self::new(E_RENDER, message)
    }

    /// 对应的 CLI 进程退出码：用法错误为 2，其余执行期错误为 1。
    pub fn exit_code(&self) -> i32 {
        if self.code == E_USAGE {
            2
        } else {
            1
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " (hint: {h})")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}