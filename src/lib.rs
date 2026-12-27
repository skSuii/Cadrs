//! # Cadrs — a 2D CAD library written in Rust
//!
//! Cadrs is a 2D CAD library written in Rust. It ships three interfaces built on one core:
//!
//! - **Rust library** — [`data_structure::Document`] for the object model,
//!   [`render::frame::build_frame`] for a backend-agnostic display list ([`render::frame::Frame`]),
//!   [`interaction`] for screen-space pick / box-select / osnap, and [`app::DrawingFile`] +
//!   [`app::exec_single`] / [`app::exec_batch`] for the JSON op engine used by the CLI & C ABI.
//! - **C ABI** (`feature = "ffi"`) — `cadrs_*` symbols in [`ffi`]: document lifecycle, op exec,
//!   frame build, pick / snap, with every entry point wrapped in `catch_unwind`.
//! - **CLI** (`feature = "cli"`, binary `cadrs`) — full command set (`doc` / `layer` / `draw` /
//!   `edit` / `block` / `constraint` / `query` / `view` / `render` / `frame` / `io` / `history` /
//!   `apply` / `run` / `shell` / `ops`) with a stable JSON-in / JSON-out envelope for agents.
//!
//! ## Module map
//!
//! - Core model: [`math`], [`geometry`], [`data_structure`], [`error`]
//! - Editing & solving: [`edit`], [`command`], [`history`], [`constraint`], [`parameter`]
//! - CAD objects: [`dimension`], [`hatch`], [`text`], [`multileader`], [`layer`], [`line_type`],
//!   [`block_attribute`], [`dynamic_block`], [`group`], [`geometric_tolerance`], [`welding_symbol`]
//! - Presentation: [`render`] (tessellation + viewport + frame display list + pluggable
//!   [`render::renderer::Renderer`]), [`preview`] (open API for ANSI / SVG frames and the
//!   live SVG file watcher), [`interaction`], [`snap`], [`grid`], [`selection`],
//!   [`grip_editor`]
//! - Data exchange: [`io`] (DXF / SVG / raster PNG·JPEG·WebP·BMP / native JSON), [`xref`],
//!   [`xdata`], [`layout`], [`sheet_set`], [`measurement`], [`spatial`], [`performance`]
//! - Interfaces: [`app`] (drawing session + JSON op engine + catalog), [`ffi`] (C ABI)
//!
//! Convenience re-exports: [`Entity`](data_structure::Entity), [`ObjectId`](data_structure::ObjectId),
//! [`Layer`](data_structure::Layer), [`Document`](data_structure::Document), [`Vector2`](math::Vector2).
//!
//! ## Quick start
//!
//! ```no_run
//! use cadrs::app::{exec_single, DrawingFile};
//! use cadrs::data_structure::Units;
//! use cadrs::render::frame::{build_frame, FrameOptions};
//! use serde_json::json;
//!
//! let mut file = DrawingFile::new("plan".to_string(), Units::Millimeters);
//! exec_single(&mut file, &json!({"op": "draw.rect", "from": [0, 0], "to": [200, 120]})).unwrap();
//! exec_single(&mut file, &json!({"op": "draw.circle", "center": [100, 60], "radius": 30})).unwrap();
//!
//! // Backend-independent display list: hand it to any GPU / Canvas / Skia backend.
//! let frame = build_frame(&file.doc, &FrameOptions::new(800, 600));
//! let (strokes, fills, markers) = frame.counts();
//! assert!(strokes > 0 && fills == 0 && markers == 0);
//! file.save("plan.cad.json").unwrap();
//! ```

// Legacy style lints kept as-is to avoid churn in the pre-existing modules; each one is either
// stylistic or intentional here (NaN-safe negated comparisons in validation code, doc formatting,
// public API compatibility). Soundness/correctness lints are NOT relaxed.
#![allow(
    clippy::doc_lazy_continuation,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::vec_init_then_push,
    clippy::same_item_push,
    clippy::module_inception,
    clippy::type_complexity,
    clippy::approx_constant,
    clippy::needless_range_loop,
    clippy::if_same_then_else,
    clippy::new_without_default,
    clippy::too_many_arguments,
    clippy::inherent_to_string,
    clippy::large_enum_variant,
    clippy::should_implement_trait,
    clippy::field_reassign_with_default,
    clippy::manual_find,
    clippy::unnecessary_filter_map,
    clippy::format_in_format_args,
    clippy::unnecessary_get_then_check,
    clippy::not_unsafe_ptr_arg_deref
)]

/// 几何曲线：点、直线、圆、圆弧、椭圆及求交等基础几何运算。
pub mod geometry;
/// 数学基础：二维/三维向量、矩阵与数值工具。
pub mod math;
/// 统一错误类型 `CadError`、结果别名 `CadResult` 及校验辅助函数。
pub mod error;
/// 文档对象模型：Entity 实体、Document 文档、Layer 图层与 ObjectId 标识。
pub mod data_structure;

/// 对外 API 聚合层：命令、事件与脚本绑定入口。
pub mod api;
/// 块属性（Block Attribute）定义与取值。
pub mod block_attribute;
/// 命令系统：`Command` trait、命令注册表、命令管理器与撤销历史。
pub mod command;
/// 几何约束与尺寸约束的求解。
pub mod constraint;
/// 尺寸标注：线性、角度、半径、坐标等标注对象。
pub mod dimension;
/// 动态块：参数、动作与可见性状态。
pub mod dynamic_block;
/// 编辑操作：移动、复制、旋转、镜像、修剪等变换与修改。
pub mod edit;
/// 几何公差（形位公差）标注及公差带符号。
pub mod geometric_tolerance;
/// 栅格与正交：Grid 栅格生成/捕捉与 Ortho 正交约束。
pub mod grid;
/// 夹点编辑器：夹点定义、命中检测与拖拽编辑。
pub mod grip_editor;
/// 编组（Group）：实体的命名集合。
pub mod group;
/// 图案填充：Hatch 填充对象、填充图案与渐变填充。
pub mod hatch;
/// 操作历史：历史记录条目与文档快照。
pub mod history;
/// 文件读写：DXF 等格式的导入导出与序列化。
pub mod io;
/// 图层：图层属性、状态与过滤器。
pub mod layer;
/// 布局与图纸空间视口（Viewport）。
pub mod layout;
/// 线型：线型定义、图案段与加载。
pub mod line_type;
/// 测量：距离、角度、面积、半径、弧长及单位换算。
pub mod measurement;
/// 多重引线（Multileader）标注。
pub mod multileader;
/// OLE 对象嵌入。
pub mod ole;
/// 参数化设计的参数与表达式。
pub mod parameter;
/// 性能统计与剖析工具。
pub mod performance;
/// 渲染：视口、细分（Tessellation）与图元绘制数据生成。
pub mod render;
/// 交互层：基于屏幕坐标的点选、框选与对象捕捉。
pub mod interaction;
/// 应用层：DrawingFile 会话、JSON op 引擎与能力目录（CLI / C ABI / 应用共用）。
pub mod app;
/// 实时预览开放 API：终端 ANSI 帧、矢量 SVG 帧与轮询文件的实时 SVG 查看器（供宿主程序调用）。
pub mod preview;
/// C ABI（`cadrs_*` 导出符号），供 C/C++/C#/Python/Node 等非 Rust 语言调用。
#[cfg(feature = "ffi")]
pub mod ffi;
/// 选择：选择集、选择模式、选择过滤器与选择管理器。
pub mod selection;
/// 图纸集（Sheet Set）管理。
pub mod sheet_set;
/// 对象捕捉（Snap）：端点、中点、圆心等特征点求解。
pub mod snap;
/// 空间索引：R-Tree、四叉树与网格索引。
pub mod spatial;
/// 曲面纹理贴图参数。
pub mod surface_texture;
/// 文字：单行/多行文字、字段与文字样式。
pub mod text;
/// 焊接符号标注。
pub mod welding_symbol;
/// 扩展数据（XDATA）：附着在实体上的自定义数据。
pub mod xdata;
/// 外部参照（XRef）：外部图纸的引用与加载。
pub mod xref;

/// 二维向量类型 `Vector2` 的再导出。
pub use math::Vector2;
/// 文档对象模型核心类型的再导出：Entity 实体、ObjectId、Layer 图层、Document 文档。
pub use data_structure::{Entity, ObjectId, Layer, Document};
