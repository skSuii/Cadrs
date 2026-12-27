//! 应用层（`cadrs::app`）：面向应用、CLI 与 Agent 的统一文档会话层。
//!
//! - [`DrawingFile`]：`.cadr` 图纸文件（文档 + 别名 + 约束 + 视图 + 撤销栈）；
//! - [`exec_op`] / [`exec_single`] / [`exec_batch`]：JSON op 引擎（所有编辑能力的唯一入口）；
//! - [`op_catalog`] / [`catalog_json`]：机器可读的 op 能力目录。

pub mod catalog;
pub mod error;
pub mod ops;
pub mod state;

pub use catalog::{catalog_json, op_catalog, op_names, OpSpec, ParamSpec, OP_SPECS};
pub use error::{
    AppError, AppResult, E_BAD_ARG, E_EMPTY, E_FORMAT, E_IO, E_NOT_FOUND, E_RENDER, E_UNKNOWN_LAYER,
    E_UNKNOWN_OP, E_UNSUPPORTED, E_USAGE,
};
pub use ops::{exec_batch, exec_op, exec_single, parse_ops_value, resolve_viewport, text_size_report, units_name, CONSTRAINT_KINDS};
pub use state::{CliState, ConstraintRecord, DrawingFile, Snapshot, SnapshotStack, ViewState, FORMAT, MAX_UNDO};