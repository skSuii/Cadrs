# Cadrs API 参考（中文）

> 本文档按模块整理 Cadrs 当前公开 API，内容以 `src/` 中的实际代码为准；完整签名与中文 rustdoc 注释请以源码或 `cargo doc --open` 为准。
>
> **语言**：[English](../../API.md) ｜ 相关文档：[中文 README](../../README.zh-CN.md) · [中文架构文档](ARCHITECTURE.md)

## 目录

- [通用约定](#通用约定)
- [模块速查表](#模块速查表)
- [核心模块](#核心模块)
  - [data_structure：文档对象模型](#data_structure文档对象模型)
  - [geometry：几何图元与算法](#geometry几何图元与算法)
  - [math：数学基础](#math数学基础)
  - [error：统一错误](#error统一错误)
- [应用与命令](#应用与命令)
  - [api：对外 API 与插件框架](#api对外-api-与插件框架)
  - [command：命令系统](#command命令系统)
  - [history：撤销与历史](#history撤销与历史)
- [交互与编辑](#交互与编辑)
  - [selection：选择](#selection选择)
  - [snap：对象捕捉](#snap对象捕捉)
  - [grid：栅格与正交](#grid栅格与正交)
  - [edit：变换与编辑](#edit变换与编辑)
  - [grip_editor：夹点编辑](#grip_editor夹点编辑)
  - [layer：图层管理](#layer图层管理)
  - [line_type：线型与线宽](#line_type线型与线宽)
  - [group：编组](#group编组)
  - [constraint：几何约束](#constraint几何约束)
- [标注与注释对象](#标注与注释对象)
  - [dimension：尺寸标注](#dimension尺寸标注)
  - [text：文字与多行文字](#text文字与多行文字)
  - [hatch：图案填充](#hatch图案填充)
  - [geometric_tolerance：几何公差](#geometric_tolerance几何公差)
  - [multileader：多重引线](#multileader多重引线)
  - [welding_symbol：焊接符号](#welding_symbol焊接符号)
  - [surface_texture：表面纹理](#surface_texture表面纹理)
  - [block_attribute / dynamic_block / parameter：块与参数化](#block_attribute--dynamic_block--parameter块与参数化)
- [数据交换与呈现](#数据交换与呈现)
  - [io：导入导出](#io导入导出)
  - [render：渲染](#render渲染)
  - [measurement：测量](#measurement测量)
  - [spatial：空间索引](#spatial空间索引)
  - [layout：布局与打印](#layout布局与打印)
  - [sheet_set / xref / xdata / ole](#sheet_set--xref--xdata--ole)
  - [performance：性能工具](#performance性能工具)
- [完整示例](#完整示例)
- [特性开关](#特性开关)
- [错误处理速查](#错误处理速查)

---

## 通用约定

| 主题 | 约定 |
|------|------|
| crate 名 | 代码中为 `cadrs`（包名 `Cadrs`） |
| 单位 | 长度默认毫米（文档单位）；角度一律**弧度**，`Renderer::draw_arc` 等绘制接口使用角度制 |
| 坐标 | 右手直角坐标系，模型空间 y 轴向上；屏幕坐标 y 轴向下（`Viewport::world_to_screen` 负责翻转） |
| 标识 | `ObjectId` 为 128 位 UUID 包装；`ObjectId::nil()` / `null()` 表示"未设置" |
| 模块导出门面 | `src/lib.rs`，并在根再导出 `Vector2`、`Entity`、`ObjectId`、`Layer`、`Document` |
| 工厂函数 | `data_structure::make_*` 自动配对 `EntityType` 与 `EntityGeometry` |

---

## 模块速查表

| 模块 | 主要入口 | 说明 |
|------|----------|------|
| `data_structure` | `Document`, `Entity`, `Layer`, `Block`, `BlockReference`, `ObjectId`, `make_*` | 文档对象模型 |
| `geometry` | `Point`, `Line`, `Circle`, `Arc`, `Ellipse`, `Polyline`, `BSpline`, `NURBS`, `Curve`, `algorithms`, `intersection` | 几何图元与算法 |
| `math` | `Vector2`, `Matrix3`, `Matrix4`, `Transform2D` | 数学基础 |
| `error` | `CadError`, `CadResult`, `Validate`, `validation`, `numeric` | 统一错误与校验 |
| `api` | `plugin::*`, `error::{CADError, CADResult}` | 插件框架 |
| `command` | `Command`, `CommandContext`, `CommandResult`, `CommandManager`, `CommandRegistry`, `CommandBuilder` | 命令系统 |
| `history` | `HistoryManager`, `HistoryAction`, `DocumentHistoryManager`, `OpHistory` | 撤销/重做、事务、快照 |
| `selection` | `SelectionManager`, `SelectionSet`, `SelectionMode`, `SelectionFilter` | 选择 |
| `snap` | `SnapManager`, `SnapType`, `Snapshot`, `OsnapTracker` | 对象捕捉 |
| `grid` | `Grid`, `GridSettings`, `Ortho`, `OrthoMode` | 栅格与正交 |
| `edit` | `MoveTool`, `RotateTool`, `ScaleTool`, `MirrorTool`, `ArrayTool`, `Transform2D`, `transform_entity` | 变换与编辑 |
| `grip_editor` | `Grip`, `GripEditor`, `EntityGrips`, `GripOptions` | 夹点编辑 |
| `layer` | `LayerManager`, `layer::Layer`, `LayerFilter`, `LayerStateManager` | 图层管理（独立于 `data_structure::Layer`） |
| `line_type` | `Linetype`, `LinetypePattern`, `LinetypeManager`, `Lineweight` | 线型与线宽 |
| `group` | `Group`, `GroupManager` | 编组 |
| `constraint` | `GeometricConstraint`, `ConstraintEntity`, `GeometricSolver`, `SolverState` | 几何约束求解 |
| `dimension` | `strokes::{make_linear, make_radial, make_angular, decompose}`, `LinearDimension`, `AngularDimension`, `RadialDimension`, `OrdinateDimension`, `Leader`, `DimensionStyle` | 尺寸标注 |
| `text` | `Text`, `TextBuilder`, `MText`, `TextStyle`, `TextStyleManager` | 文字 |
| `hatch` | `Hatch`, `HatchPattern`, `HatchLine`, `GradientFill`, `PatternLibrary` | 图案填充 |
| `geometric_tolerance` | `GeometricTolerance`, `FeatureControlFrame`, `ToleranceFrame`, `DatumReference` | 几何公差 |
| `multileader` | `Multileader`, `MultileaderBuilder`, `LeaderLine`, `Arrowhead`, `MultileaderManager` | 多重引线 |
| `welding_symbol` | `WeldingSymbol`, `BasicWeldSymbol`, `WeldReferenceLine` | 焊接符号 |
| `surface_texture` | `SurfaceTexture`, `SurfaceTextureSymbol`, `SurfaceTextureAnnotation` | 表面纹理 |
| `block_attribute` | `Attribute`, `AttributeDefinition`, `BlockTable`, `InsertEntity` | 块属性与块表 |
| `dynamic_block` | `DynamicBlock`, `BlockParameter`, `BlockAction`, `DynamicBlockManager` | 动态块 |
| `parameter` | `Parameter`, `ParameterManager`, `ParameterExpression` | 参数与表达式 |
| `io` | `dxf`, `svg`, `eps`, `pdf`, `wmf`, `raster`, `step`, `iges`, `dwg`, `ImporterRegistry`, `ExporterRegistry` | 导入导出 |
| `render` | `Viewport`, `tessellation`, `Renderer`, `RenderStyle`, `RenderQueue`, `RenderBackend`, `SVGRendererImpl`, `frame::{build_frame, Frame, FrameOptions}`, `terminal::{frame_to_ansi, render_to_ansi, rgb_to_ansi, TerminalOptions}` | 渲染、细分、显示列表与终端编码 |
| `preview` | `PreviewOptions`, `render_ansi`, `render_svg`, `LiveSvgWatcher`, `LiveFrame`, `live_viewer_html`, `write_live_viewer_html`, `open_in_browser` | 实时预览库 API（ANSI 帧 / 实时 SVG 查看页；CLI 不暴露） |
| `measurement` | `MeasurementCalculator`, `entity_length`, `entity_area`, `MeasurementUnit` | 测量 |
| `spatial` | `RTree`, `QuadtreeNode`, `GridIndex`, `BoundingBox2D`, `SpatialIndexFactory` | 空间索引 |
| `layout` | `Layout`, `LayoutManager`, `PlotSettings`, `PaperSize`, `Viewport` | 布局与打印 |
| `sheet_set` | `SheetSet`, `Sheet`, `SheetSetManager`, `RevisionTable` | 图纸集 |
| `xref` | `XrefManager`, `XrefDefinition`, `XrefInstance`, `XrefType` | 外部参照 |
| `xdata` | `XData`, `XDataSet`, `ExtendedDataRegistry` | 扩展数据 |
| `ole` | `OleObject`, `OleManager` | OLE 对象 |
| `performance` | `SimpleArena`, `ObjectPool<T>`, `ParallelBatcher<T>`, `parallel::num_threads` | 性能工具与并行执行 |

---

## 核心模块

### data_structure：文档对象模型

#### `Document`

```rust
pub struct Document { /* entities, layers, blocks, block_references, units, active_space, ... */ }

impl Document {
    pub fn new(name: String) -> Self;                 // 预置 "ModelSpace"、"PaperSpace" 图层，默认毫米
    pub fn add_entity(&mut self, entity: Entity) -> ObjectId;
    pub fn remove_entity(&mut self, id: &ObjectId) -> bool;
    pub fn get_entity(&self, id: &ObjectId) -> Option<&Entity>;
    pub fn add_layer(&mut self, layer: Layer) -> ObjectId;
    pub fn add_block(&mut self, block: Block) -> ObjectId;
    pub fn add_block_reference(&mut self, block_ref: BlockReference) -> ObjectId;
    pub fn bounding_box(&self) -> Option<(Point, Point)>; // 目前仅累加 Point/Line/Circle
    // 以及 entity_count() / entities() / layers() / model_space() / paper_space() 等访问器
}
```

- 以对象自身 `id` 为键插入哈希表，**同 id 会覆盖**；返回值不是 `Result`。
- `Document::new` 的 `model_space()` 与 `paper_space()` 返回的 `ObjectId` 即两个默认图层的 id。
- `bounding_box()` 目前只对 `Point`、`Line`、`Circle` 计算；完整范围请用 `render::tessellation::document_bbox`。

#### `Entity` 与 `EntityGeometry`

```rust
pub struct Entity {
    pub id: ObjectId,
    pub entity_type: EntityType,
    pub layer_id: ObjectId,
    pub properties: HashMap<String, String>,
    pub visibility: Visibility,
    pub transform: Transform,
    pub geometry: EntityGeometry,
}

impl Entity {
    pub fn new(entity_type: EntityType, geometry: EntityGeometry) -> Self;
    pub fn geometry(&self) -> &EntityGeometry;
    pub fn geometry_mut(&mut self) -> &mut EntityGeometry;
    pub fn set_layer_id(&mut self, layer_id: ObjectId);
    pub fn bounding_box(&self) -> Option<(Point, Point)>; // 仅 Point/Line/Circle
}
```

- `Entity::new` 的 `layer_id` 默认为 `ObjectId::nil()`（未归属图层）。
- `EntityGeometry` 变体：`Point`、`Line`、`Circle`、`Arc`、`Ellipse`、`Polyline`、`BSpline`、`NURBS`、`Text`、`Dimension`、`BlockRef`、`Hatch`、`Solid`。
- `EntityType::Image` 存在但当前无对应 `EntityGeometry` 变体。
- `Visibility::{Visible, Hidden, Frozen, Locked}`。

#### 工厂函数（`data_structure::entity_factory`，大多在 `data_structure` 根部再导出）

```rust
pub fn make_entity(geometry: EntityGeometry) -> Entity;
pub fn make_point(p: Point) -> Entity;
pub fn make_line(a: Point, b: Point) -> Entity;
pub fn make_circle(center: Point, radius: f64) -> Entity;
pub fn make_arc(center: Point, radius: f64, start_angle: f64, end_angle: f64) -> Entity;
pub fn make_ellipse(center: Point, semi_major: f64, semi_minor: f64, rotation: f64) -> Entity;
pub fn make_spline(points: &[Point]) -> Option<Entity>;          // 少于 3 个点返回 None
pub fn make_polyline(points: &[Point], closed: bool) -> Entity;
pub fn make_solid(points: &[Point], color: (u8, u8, u8)) -> Option<Entity>; // 3~4 个点
pub fn make_hatch(boundary: &[Point], color: (u8, u8, u8)) -> Option<Entity>; // 至少 3 个点
pub fn clone_with_new_id(e: &Entity) -> Entity;
```

> 推荐使用工厂函数；手工构造 `Entity::new` 时必须自行保证 `EntityType` 与 `EntityGeometry` 一致。

#### `Layer`、`Block`、`BlockReference`、`ObjectId`

```rust
let mut layer = Layer::new("Walls".to_string());
layer.set_color(Color { red: 255, green: 64, blue: 0 });
layer.set_line_weight(0.5);         // 毫米
layer.set_visibility(LayerVisibility::Hidden);
```

- `LayerVisibility::{Visible, Hidden, Frozen, Locked}`；`layer.is_visible()`。
- `Block::new(name)` + `add_entity(entity)`，保存插入基点 `origin`；`Document::add_block` 加入文档。
- `BlockReference::new(block_id, insertion_point)`，默认缩放 `(1.0, 1.0)`、旋转 `0.0`；提供缩放与旋转设置器。
- `ObjectId::new()` 随机生成；`ObjectId::nil()` / `null()` 全零；`as_uuid()`、`get_id()`。
- `data_structure::SelectionSet` 是 `HashSet<ObjectId>` 的命名选择集（`new()`、`add`）；与 `selection::SelectionSet` 不同。

---

### geometry：几何图元与算法

`geometry` 根导出：

| 类型 | 说明 / 常用构造 |
|------|----------------|
| `Point` | `Point::new(x, y, z)`、`Point::new2d(x, y)`、`Point::origin()`；`distance_to`、`midpoint`、`angle_to`、`to_vector2`、`add_vector`、`scale`，实现 `Add`/`Sub`/`Mul`/`Div`/`Neg` |
| `Line` | `Line::new(start, end)`、`new2d`；`direction()`、`length()`、`midpoint()`、`point_at_parameter(t)`、`is_horizontal()`、`is_vertical()` |
| `Circle` | `Circle::new(center, radius)` |
| `Arc` | 由圆心、半径、起止角（弧度）构造 |
| `Ellipse` | 中心、长/短半轴（及旋转） |
| `Polyline` | 来自 `geometry::extended_geometry`（真实实现，不是遗留的 `polyline.rs`） |
| `EllipseArc`、`SplineFittedPolyline` | 同样来自 `extended_geometry` |
| `BSpline`、`NURBS` | 样条与 NURBS 曲线 |
| `Curve` trait | 曲线统一接口 |
| `IntersectionResult` | 求交结果 |
| `algorithms` | 距离、凸包、偏移、修剪等自由函数（`pub use algorithms::*`） |
| `intersection` | 各类求交函数；部分函数受 `nurbs` / `polyline` / `ellipse` 特性控制 |
| `boolean` | 多边形布尔运算（仅 `boolean` 特性，`geometry::boolean` 模块） |
| `Vector2` | 由 `math` 再导出 |

---

### math：数学基础

- `Vector2`：二维向量（`new(x, y)` 等），由 `lib.rs` 根部再导出。
- `Matrix3`、`Matrix4`：3×3 / 4×4 矩阵。
- `Transform2D`：二维变换（`translation`、`rotation`、`scale`、`uniform_scale`、`mirror_x`、`mirror_y`、`apply_to_point` 等）；`edit` 模块另有同名 `Transform2D` 再导出。

---

### error：统一错误

```rust
pub enum CadError {
    Geometry { message: String, source: Option<Box<dyn std::error::Error + Send + Sync>> },
    // ... 其余变体
}

pub type CadResult<T> = Result<T, CadError>;
```

- 变体类别（均为带字段的结构体变体）：`Geometry`、`Render`、`IO`（直接包含 `std::io::Error`）、`Parse`、`Validation { message, field }`、`Transform`、`Index { message, index, max_index }`、`Document`、`Layer { message, layer_name }`、`Block { message, block_name }`、`Entity { entity_type, entity_id, message }`、`Snap { message, snap_type }`、`Command { command, message }` 等；完整字段见 `src/error.rs`。

- 构造辅助：`CadError::geometry`、`render`、`validation`、`validation_with_field`、`transform`、`index`、`command`、`document`、`layer`、`block`、`entity`、`snap`、`format`、`serialization`。
- 分类：`is_transient()`、`is_fatal()`、`user_message()`。
- `Validate` trait 以及 `validation` 子模块（`positive`、`non_negative`、`in_range`、`index`、`non_empty`、`scale_factor`、`angle_radians`、`angle_degrees`、`coordinate`、`safe_mul`、`safe_add`、`safe_div`、`safe_sqrt`、`degrees_to_radians`、`radians_to_degrees`、`approx_eq`、`approx_zero`、`lerp`）。
- 启用 `io` 特性时，`error.rs` 提供 `quick_xml::Error` 到 `CadError` 的 `From` 转换。

---

## 应用与命令

### api：对外 API 与插件框架

- `api::error::{CADError, CADResult}` —— 与 `error::CadError` 并存的另一套错误类型。
- `api::plugin`（在 `api` 根部再导出）：
  - `Plugin`（`Send + Sync`）、`PluginManager`、`PluginContext`、`PluginRegistry`
  - `PluginRegistry::new()`、`register_plugin<P: Plugin + 'static>(plugin) -> Result<(), CADError>`、`unregister_plugin(name)`、`get_plugin(name)`、`list_plugins()`
  - `PluginCommand::new(name, description, handler)`，支持 `with_icon`、`with_category`、`with_parameters`；`register_command`、`find_command`、`list_commands`、`execute_command(name, &[Box<dyn Any>]) -> Result<Box<dyn Any>, CADError>`
  - `PluginMenu`、`MenuItem`、`MenuPosition`、`PluginToolbar`、`ToolbarItem`、`ToolbarPosition`、`CommandParameter`、`ParameterType`、`PluginInfo`、`PluginLoader`（`add_search_path`、`discover_plugins`）、`HookType`、`HookFunction`、`LogLevel`

### command：命令系统

```rust
pub trait CommandClone {
    fn clone_command(&self) -> Box<dyn Command>;
}

pub trait Command: CommandClone {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn execute(&self, ctx: &mut CommandContext) -> CommandResult;
    fn undo(&self, ctx: &mut CommandContext) -> CommandResult;
    fn preview(&self, ctx: &CommandContext) -> Option<Entity>;
    fn requires_selection(&self) -> bool;
    fn get_required_entity_types(&self) -> &[&'static str];
    fn is_undoable(&self) -> bool;
    // receive_input(&mut self, input: &str) 有默认实现，交互式命令可覆盖
}

pub enum CommandResult { Success, Failed(String), Canceled, RequireInput(String) }
```

- `CommandContext`：`CommandContext::new(&mut doc)`；`get_document()` / `get_document_mut()`、`active_layer`、`current_ucs`、`selection_set`（`selection::SelectionSet`）、`active_block`、`viewport`、`current_point`、`user_data`。
- `CommandResult::is_success()` 可用于判断结果。
- `CommandManager::new()`；`register_command(cmd) -> bool`、`execute_command(name, &mut ctx)`、`undo`；支持 `start_command` / `continue_command` / `end_command`、`push_command` / `pop_command`，以及 `start_macro_recording` / `stop_macro_recording`。
- `CommandRegistry`：命令名大小写不敏感；`register`、`register_with_alias`、`add_alias`、`remove_alias`、`get`、`get_command_names`、`get_aliases`。
- `CommandBuilder` / `GenericCommand` / `CommandType`（集中在 `command::command`）。
- `command::command_history` 另提供 `CommandHistory`、`HistoryAction`、`HistoryActionType`、`HistorySnapshot`（与 `history` 模块同名类型相互独立）。

### history：撤销与历史

```rust
use cadrs::history::{ActionType, HistoryAction, HistoryManager};

let mut manager = HistoryManager::new(100); // 默认即开始记录，默认上限 500
manager.record(HistoryAction::new(
    ActionType::Add,
    vec!["entity-1".to_string()],
    "Add line",
));
assert!(manager.can_undo());
let undone = manager.undo();  // Option<&HistoryAction>
assert!(manager.can_redo());
```

- `HistoryAction::new(action_type, entity_ids, description)`、`HistoryAction::with_data(action_type, entity_ids, before_data, after_data, description)`；`set_user`、`get_entity_count`、`is_same_action`。
- `ActionType`：`Add`、`Delete`、`Modify`、`Transform`、`LayerChange`、`VisibilityChange`、`BlockOperation`、`DimensionOperation`、`TextOperation`、`GroupOperation`、`BlockEdit`。
- `HistoryManager`：`record`、`undo`、`redo`、`undo_n`、`redo_n`、`can_undo`、`can_redo`、`begin_transaction`、`commit_transaction`、`rollback_transaction`、`mark_saved`、`is_saved`。事务内的操作会合并为撤销栈中的一步。
- `DocumentHistoryManager`、`HistoryEntry`、`UndoRedoState`、`HistoryListener`；`OpHistory`、`HistoryOp`。

---

## 交互与编辑

### selection：选择

- `SelectionSet`：有序选择集（内部 `Vec<ObjectId>`）——`add`、`add_multiple`、`clear`、`get_selected() -> &[ObjectId]`、`toggle`、`select_all`。
- `SelectionManager`：`add(id)`、`add_to_selection`、`toggle`、`select_all`、`clear_selection`、`get_selected()`、`get_selected_entities()`、`last_selection_mode()`、`set_last_selection_mode()`。
- `SelectionMode`、`SelectionOption`、`SelectionFilter`（`SelectionFilter::all()` 等）、`EntitySelector`。
- 注意与 `data_structure::SelectionSet`（`HashSet` 命名选择集）区分。

### snap：对象捕捉

```rust
let mut snap = SnapManager::new();
// 默认：enabled = true，snap_types = [EndPoint, MidPoint, Center, Intersection]
// snap_radius = 10.0，snap_to_grid = true，snap_increment = 1.0
snap.enable_snap_type(SnapType::EndPoint, true);
snap.enable_grid_snapping(false);

if let Some(hit) = snap.snap_point(cursor, &entities, None) {
    // hit: Snapshot { point, snap_type, entity_id, sub_entity_index }
    println!("{:?} @ {:?}", hit.snap_type, hit.point);
}
```

- `SnapManager::snap_point(&self, cursor: Point, entities: &[Entity], reference: Option<Point>) -> Option<Snapshot>`。
- 根导出：`SnapPoint`、`SnapType`、`SnapPriority`、`SnapCalculator`、`Snapshot`、`OsnapTracker`、`OsnapMode`、`OsnapSettings`、`OsnapMarker`。
- 候选辅助函数：`snap_candidates`、`intersection_candidates`、`intersection_candidates_capped`、`entity_segments_capped`（`snap::candidates`）。

### grid：栅格与正交

- `Grid::new()`、`Grid::new_with_spacing(...)`、`enable`、`enable_snap`、`set_spacing`、`snap_to_grid(point)`、`get_grid_points`。
- 根导出：`Grid`、`GridSettings`、`GridPoint`、`GridType`、`GridSnapStyle`、`Ortho`、`OrthoMode`、`OrthoSettings`。

### edit：变换与编辑

- `Transform2D`：`translation`、`rotation`、`scale`、`uniform_scale`、`mirror_x`、`mirror_y`、`apply_to_point`。
- 工具：`TransformTool`、`MoveTool`、`RotateTool`、`ScaleTool`、`MirrorTool`、`ArrayTool`（`transform_entity(&entity)` 生成新实体）；`TransformType`。
- 自由函数：`transform_entity`、`rotate_about`、`scale_about`、`mirror_entity`。
- 夹点管理（旧式）：`GripPoint`、`GripType`、`GripMode`、`GripHotSpot`、`GripManager`、`GripColors`、`GripEditHandler`。

### grip_editor：夹点编辑

- `Grip`：`id: GripId`、`position: Point`、`grip_type`、`is_dragging`、`is_highlighted`；`start_drag`、`end_drag`、`move_to`、`move_by`。
- `GripEditor`：`set_entity_grips`、`clear_all_grips`、`remove_entity_grips`、`get_all_grips`、`find_grip_at_point`、`start_drag`、`drag_to`、`end_drag`、`cancel_drag`、`update_entity_from_grips`。
- `EntityGrips`、`GripOptions`、`GripId`、`GripType`。

### layer：图层管理

> 与 `data_structure::Layer` 是**不同**的类型：`layer::Layer` 属于图层管理器子系统，复用 `hatch::hatch::Color`。

- `LayerManager::new()`：预置 `0`、`DEFPOINTS`、`VIEWPORT`、`CONSTRUCTION` 图层，默认活动图层为 `"0"`。
  - 字段：`layers: HashMap<String, Layer>`、`layer_groups`、`active_layer`、`layer_states`、`filters`。
  - 方法：`create_layer`、`get_layer`、`get_layer_mut`、`delete_layer`、`rename_layer`、`set_active_layer`、`get_active_layer`、`get_active_layer_mut`、`create_layer_group`、`add_layer_to_group`、`remove_layer_from_group`、`get_group`、`apply_filter`、`create_filter`、`save_state`、`restore_state`、`available_states`、`all_layers`、`visible_layers`、`locked_layers`、`printable_layers`、`freeze_all`、`thaw_all`、`lock_all`、`unlock_all`。
- `layer::Layer::new(name)`，builder 风格：`with_color`、`with_line_type`、`with_line_weight`、`with_description`、`with_plot_style`、`add_property`；`is_editable()`。
- `LayerFilter`、`FilterCriteria`、`LayerGroup`、`LayerStateManager`、`PlotStyle` 等。

### line_type：线型与线宽

- `Linetype`、`LinetypePattern`、`LinetypeBuilder`、`LinetypeManager`、`Lineweight`（枚举值以百分之一毫米计：`W0`、`W5`、`W9`、`W13`、`W15`、`W18`、`W20`、`W25`、`W30`、`W35`、`W40`、`W50`、`W53` 等）。

### group：编组

- `Group { name, description, members: Vec<ObjectId>, is_selectable, is_undoable, is_highlighted }`，`Group::new()` / `Default`。
- `GroupManager` 管理多个编组。

### constraint：几何约束

```rust
pub enum GeometricConstraint {
    Coincident, Perpendicular, Parallel, Tangent, Horizontal, Vertical,
    EqualLength, EqualRadius, Symmetric, Midpoint, Center, Fix,
}
```

- `ConstraintEntity`：builder 风格 `new()`、`with_type`、`with_first_entity`、`with_second_entity`、`with_first_point`、`with_second_point`。
- `GeometricSolver::new()`：`add_entity(entity_id: &str, position: Point, angle: f64, length: f64)`、`add_constraint(ConstraintEntity) -> bool`、`remove_constraint`、`get_constraint`、`constraints_for_entity`、`validate_constraint`、`solve() -> &SolverState`、`set_entity_position`、`clear_constraints`、`constraint_count`、`is_fully_constrained`、`is_over_constrained`。
- `SolverState`、`EntityState`。
- 注意：早期 `ConstraintSolver` / `ConstraintSystem` 位于未编译的 `src/constraint/constraint_solver.rs`，不属于公开 API。

---

## 标注与注释对象

### dimension：尺寸标注

- 构造与分解（`dimension::strokes`，部分在 `dimension` 根部再导出）：
  - `make_linear(...)`、`make_radial(...)`、`make_angular(...)` 返回 `Entity`（`EntityType::Dimension`）
  - `decompose(&entity) -> Vec<(Vec<Point>, bool)>` 把标注拆成折线笔画
  - `text_strokes(text, ...)`、`text_width(text, ...)`
- 类型：`LinearDimension`、`AngularDimension`、`RadialDimension`、`OrdinateDimension`、`Leader`、`DimensionStyle`；各标注类型实现 `Into<Entity>` / `From<...> for Entity`。
- 坐标使用世界单位，角度为弧度。

```rust
use cadrs::data_structure::Document;
use cadrs::dimension::strokes::make_radial;
use cadrs::geometry::Point;

let mut doc = Document::new("dim".to_string());

// make_radial(center, radius, aim, diameter, text_height) -> Option<Entity>
let dim = make_radial(
    Point::new2d(0.0, 0.0), // 圆心
    20.0,                   // 半径
    Point::new2d(20.0, 0.0),// 标注指向点（aim）
    false,                  // false = 半径标注，true = 直径标注
    2.5,                    // 字高
).expect("radial dimension");
doc.add_entity(dim);
```

> `make_linear(p1, p2, placement, text_height)`、`make_radial(...)`、`make_angular(vertex, ray1, ray2, text_height)` 均返回 `Option<Entity>`；参数细节请以 `dimension::strokes` 与 `dimension::{linear, angular, radial, ordinate, leader}` 中的 rustdoc 为准。

### text：文字与多行文字

- `Text::new(content: String, position: Point, height: f64)`。
- `TextBuilder::new().content(...).position(x, y)` / `.position_point(p)`、`.height(...)`、`.rotation(...)`、`.alignment(TextAlignment, TextVerticalAlignment)`、`.build()`。
- `TextStyle { name, font_name, height, width_factor, oblique_angle, color: (u8, u8, u8), ... }`，默认 `"Standard"` / `"Arial"` / 字高 `2.5`；`TextStyleManager` 管理样式。
- 枚举：`TextAlignment`、`TextVerticalAlignment`；`FormattedText`、`TextFormatting`、`MText`。
- `text::mtext`：`MTextParagraph`、`MTextSymbol`、`MTextBlock`、`MTextColumn`、`MTextWithColumns`、`MTextFlowDirection`、`MTextBullet`。
- 注意：`text::TextStyle` 与 `data_structure::TextStyle` 是不同类型。

### hatch：图案填充

- `Hatch::new()` + builder：`with_pattern`、`with_gradient`、`with_boundary`、`with_boundaries`、`with_associativity`、`with_origin`、`with_rotation`、`with_scale`、`with_transparency`、`as_solid_fill`；`calculate_coverage()`、`is_point_inside(point)`。
- `HatchPattern::new(name, description)`，`add_line(HatchLine)`、`add_dot(HatchDot)`、`with_angle`、`with_scale`、`as_double`、`as_single`、`generate_pattern_lines(bounding_box)`。
- `HatchLine::new(angle, spacing)`、`HatchDot::new(position, spacing)`。
- `GradientFill::new(gradient_type, color1, color2)` + `with_angle`、`with_shift`、`with_tint`、`as_one_color`。
- `PatternLibrary`、`BoundaryPath`、`Color`（`Color::white()` 等）。

### geometric_tolerance：几何公差

- 根导出：`GeometricTolerance`、`FeatureControlFrame`、`ToleranceFrame`、`CompositeFrame`、`ToleranceSymbol`、`DatumReference`、`MaterialCondition`、`ToleranceModifier`、`DatumSystem` 等。
- 仅组织公差数据，供 `dimension::leader` / 标注与显示层使用；实现位于 `src/geometric_tolerance.rs`。

### multileader：多重引线

- `Multileader`（引线集合 + 箭头 + 内容 + 排版参数）、`MultileaderBuilder`、`LeaderLine`、`Arrowhead`、`MultileaderStyle`、`MultileaderManager`、`LeaderType`。角度为弧度，点为世界坐标。

### welding_symbol：焊接符号

- `WeldingSymbol`、`BasicWeldSymbol`、`SupplementarySymbol`、`WeldDetail`、`FinishSymbol`、`RootSymbol`、`ContourSymbol`、`WeldReferenceLine`、`WeldingSymbolPlacement`。
- 角度按原样保存，不做角度/弧度换算；`Display` 仅用于预览。

### surface_texture：表面纹理

- `SurfaceTexture`（`symbol`、`value`、`unit`、`sampling_length`、`production_method`、`direction`、`allowance`、`symbol_placement` 等）、`SurfaceTextureSymbol`、`SurfaceTextureAnnotation`、`SurfaceSymbol`、`TextureUnit`、`ProductionMethod`、`TextureDirection`、`SymbolPlacement`。

### block_attribute / dynamic_block / parameter：块与参数化

- **`block_attribute`**：`Attribute`、`AttributeDefinition`（`create_attribute`）、`BlockTableRecord`、`BlockTable`（预置 `*` 开头的内置记录，不可删除/改名）、`InsertEntity`（插入点、比例、旋转弧度、属性值、行列阵列）、`DrawingUnit`、`BlockUnit`。
- **`dynamic_block`**：`DynamicBlock`、`BlockParameter`、`BlockAction`、`VisibilitySetting`、`GripPoint`、`DynamicBlockManager`、`ParameterType`、`ActionType`；距离为世界单位，角度为弧度。
- **`parameter`**：`Parameter`（`name`、`value`、`data_type`、`unit`、`minimum`、`maximum`、`step`、`expressions`、`constraints` 等）、`ParameterValue`、`ParameterDataType`、`ParameterExpression`、`ParameterConstraint`、`ParameterManager`。

---

## 数据交换与呈现

### io：导入导出

#### 直接函数（最常用）

| 模块 | 函数 | 返回 |
|------|------|------|
| `io::dxf` | `export(&Document) -> String` | DXF 文本 |
| `io::dxf` | `import(&str) -> Result<Document, String>` | 文档 |
| `io::svg` | `export(&Document) -> Result<String, String>` | SVG 文本 |
| `io::svg` | `import(&str) -> Result<Document, String>` | 文档 |
| `io::eps` | `export(&Document) -> Result<String, String>` | EPS 文本 |
| `io::pdf` | `export(&Document) -> Result<Vec<u8>, String>` | PDF 字节 |
| `io::wmf` | `export(&Document) -> Result<Vec<u8>, String>` | WMF 字节 |
| `io::raster` | `export(&Document, RasterFormat) -> Result<Vec<u8>, String>` | 位图字节；`RasterFormat::{Png, Bmp, Jpeg, WebP}` |

#### 格式类型

- 导入器：`DXFImporter`、`SVGImporter`、`DWGImporter`（`io::dwg`）、`IGESImporter`（`io::iges`）、`STEPImporter`（`io::step`），均提供 `new()` 并实现 `Importer`。
- 导出器：`DXFExporter::new()`（默认 R2018；`io::dxf`）、`SVGExporter::new()`（`io::svg`）、`JSONExporter`（`io::exporter_impl`）、`STEPExporter::new()` / `STEPVersion`、`IGESExporter::new()` / `IGESVersion`（`io::{step_exporter, iges_exporter}`）。
- `Importer` trait：`can_import(extension)`、`import_from_file`、`import_from_bytes` 等（见 `io::importer` / `io::io`）。
- `Exporter` trait：`can_export(extension)`、`export_to_file`、`export_to_bytes` 等。

#### 注册表与统一入口

```rust
use cadrs::io::importer_impl::ImporterRegistry;
use cadrs::io::exporter_impl::ExporterRegistry;

let importers = ImporterRegistry::new(); // 预置 DXF / SVG / DWG / IGES / STEP
let doc = importers.import_from_file("drawing.dxf").expect("import");

let exporters = ExporterRegistry::new(); // 预置 DXF / SVG / JSON
exporters.export_to_file(&doc, "drawing.svg").expect("export");
let bytes = exporters.export_to_bytes(&doc, "dxf").expect("export bytes");
```

- `ExporterRegistry`：`get_exporter(ext)`、`supported_formats()`、`export_to_file(doc, filename)`、`export_to_bytes(doc, ext)`。
- `ImporterRegistry`：`get_importer(ext)`、`import_from_file(filename)`。
- `UnifiedDataExchange::new()` + `register_importer` / `register_exporter`、`import_file(filename, Option<ImportOptions>)`、`export_file(doc, filename, Option<ExportOptions>)`、`import_from_data`、`export_to_data`、`supported_import_formats` / `supported_export_formats`、`detect_format`。**注意**：当前 `FormatRegistry` 的注册键固定为占位扩展名 `"unknown"`，尚不能按扩展名正确分派；且 `new()` 后注册表为空，需要手工注册。
- `FormatRegistry::new()`；选项类型 `ImportOptions`、`ExportOptions`、`LengthUnit`、`LayerMappingMode`、`EntityFilter`、`CoordinateSystem`；格式描述 `FormatInfo` 与静态清单 `SUPPORTED_FORMATS`（仅用于展示与选择）。
- `io::Error` 变体：`Io`、`UnsupportedFormat`、`ParseError`、`ExportError`、`RegistrationError`、`ConversionError`。

### render：渲染

#### 视口与细分

```rust
use cadrs::render::{ViewRect, Viewport};
use cadrs::render::tessellation::{document_bbox, entity_fills, entity_polylines};

let mut viewport = Viewport::new(); // 默认 800x600，缩放 1.0
viewport.zoom_extents(ViewRect::new(min_x, min_y, max_x, max_y));

let (sx, sy) = viewport.world_to_screen(point.x, point.y);
let polylines: Vec<(Vec<cadrs::geometry::Point>, bool)> = entity_polylines(&entity);
let fills = entity_fills(&entity);
let bbox = document_bbox(&doc); // Option<(Point, Point)>
```

- `Viewport`：`new()`、`world_to_screen(x, y)`、`screen_to_world`、`set_view`、`pan`、`zoom_at`、`zoom_extents(ViewRect)`。
- `ViewRect::new(min_x, min_y, max_x, max_y)`。
- `tessellation::{entity_polylines, entity_fills, document_bbox, geometry_polylines}`。

#### `Renderer` trait 与 `RenderStyle`

```rust
use cadrs::render::svg_renderer::SVGRendererImpl;
use cadrs::render::{RenderStyle, Renderer};

let mut renderer = SVGRendererImpl::new(800, 600);
renderer.clear((255, 255, 255));
renderer.draw_line(0.0, 0.0, 100.0, 50.0, &RenderStyle::default());
let svg: String = renderer.get_svg_content();
```

- `Renderer` trait 方法：`initialize`、`clear`、`draw_line`、`draw_circle`、`draw_arc`、`draw_polyline`、`draw_point`、`draw_text`、`draw_text_enhanced`、`present`、`flush`。
- `RenderStyle`：`color: (u8, u8, u8)`、`line_width`、`line_pattern`、`fill`、`anti_aliasing`，默认黑色。
- `RenderQueue`（`new(viewport)`、`add_entity`、`clear`、`sort_by_layer`、`entities`）、`RenderBuffer`、`LinePattern`、`EntityRenderer`。
- `render::renderer` 与 `render::svg_renderer` 均被 `render` 根再导出 `Renderer`、`RenderStyle` 等。

#### `RenderBackend` trait 与后端

- `RenderBackend`：面向帧缓冲/纹理的后端接口；`BackendType`、`BackendCapabilities`、`RenderingContext`。
- `SoftwareRenderer`（CPU 帧缓冲）、`SVGRenderer`（SVG 文本）、以及 `render_backend` 中的 `GPURenderer`、`Direct2DRenderer`、`D3D11Renderer`、`MetalRenderer`、`OpenGLRenderer`、`VulkanRenderer`、`WebGLRenderer` 等后端骨架。
- `render::gpu_renderer::WGPURenderer`：`#[cfg(feature = "gpu")]`，基于 `wgpu`。
- `render::SoftwareRenderer`、`render::SVGRenderer`（`software_renderer` 中）与 `render::render_backend::SoftwareRenderer` / `SVGRenderer` 是彼此独立的同名类型；`SVGRendererImpl` 是第三个类型。

#### 实时预览、显示列表与多线程（`preview` / `frame` / `terminal` / `io::raster`）

```rust
use cadrs::preview::{open_in_browser, render_ansi, render_svg, LiveSvgWatcher, PreviewOptions};
use cadrs::render::frame::{build_frame, build_frame_with_bbox, FrameOptions};
use cadrs::render::terminal::{frame_to_ansi, render_to_ansi, rgb_to_ansi, TerminalOptions};

// 1) 显示列表：build_frame 返回 Frame（屏幕空间图元，按绘制顺序）
let frame = build_frame(&doc, &FrameOptions::new(800, 600));
// 已有 document_bbox 时可复用，省一次全量遍历
let frame = build_frame_with_bbox(&doc, &fopts, Some((min, max)));

// 2) 实时预览（仅库 API，CLI 无对应命令）：按需渲染
let ansi = render_ansi(&file, 100, 30, &PreviewOptions::default())?;
let svg = render_svg(&file, 1680, 1200, &PreviewOptions::default())?;

// 3) 实时 SVG 查看页：轮询图纸文件，变化即原子重写 SVG 并生成自动刷新的 .html
let mut watcher = LiveSvgWatcher::new("plan.cad.json", "plan.live.svg", PreviewOptions::default())
    .with_size(1680, 1200)
    .with_interval_ms(200);
if watcher.poll()?.is_some() {
    let _ = open_in_browser(watcher.html_path());
}
watcher.run(
    |f| println!("#{} {} 实体 {:.1} ms", f.frame_index, f.entities, f.render_ms),
    |e| eprintln!("{}", e.message),
    || true,
);

// 4) 底层 ANSI 编码：cols 列 × rows 行字符 = cols × (rows×2) 像素
let topts = TerminalOptions { cols: 100, rows: 30, ..Default::default() };
let (pw, ph) = topts.pixel_size();
let ansi = render_to_ansi(&doc, &FrameOptions::new(pw, ph), &topts)?; // 或 frame_to_ansi(&frame, &topts)?

// 5) 原始像素 → ANSI（不经 Frame）
let (rgb, w, h) = cadrs::io::raster::rasterize_frame_rgb(&frame, &RasterOptions::default())?;
let text = rgb_to_ansi(&rgb, w as usize, h as usize, (255, 255, 255), true, false);
```

- `preview`（实时预览仅通过该模块提供给宿主程序，CLI 只保留静态 `render` / `frame`）：`PreviewOptions { view, background, padding, grid, grid_step, color_by_layer, truecolor, line_width, clear_eol }`（`Default`：白底、padding 12、extents 视图、按图层着色、24 位真彩、无网格）；`render_ansi(&DrawingFile, cols, rows, &opts) -> AppResult<String>`；`render_svg(&DrawingFile, width, height, &opts) -> AppResult<String>`；`live_viewer_html(svg_file_name, title, refresh_ms)` / `write_live_viewer_html(svg_path, title, refresh_ms)` 生成自动刷新的查看页；`open_in_browser(html_path)` 用系统默认浏览器打开；`LiveSvgWatcher::{new, with_size, with_interval_ms, drawing_path, svg_path, html_path, options, interval, poll, run}`，`poll()` 非阻塞返回 `Option<LiveFrame>`（首次成功同时写 HTML；同一文件指纹不重复报错；失败保留上一份 SVG），`run(on_frame, on_error, keep_running)` 为阻塞循环（错误去重）。`LiveFrame { drawing_path, svg_path, html_path, width, height, entities, svg_bytes, render_ms, html_written, frame_index }`；常量 `DEFAULT_SVG_WIDTH = 1680`、`DEFAULT_SVG_HEIGHT = 1200`、`DEFAULT_REFRESH_MS = 200`、`MIN_REFRESH_MS = 20`、`MIN_HTML_REFRESH_MS = 100`。
- `render::frame`：`build_frame`、`build_frame_with_bbox`、`Frame { width, height, viewport, bbox_world, background, primitives }`、`FrameOptions`、`Primitive::{Stroke, Fill, Marker}`、`PrimitiveRole`、`MarkerKind`、`marker_shapes`（`render` 根同时再导出 `Frame` / `FrameOptions` / `build_frame` 等）。
- `render::terminal`（`preview::render_ansi` 底层编码器）：`TerminalOptions { cols, rows, background, truecolor, supersample, line_width, clear_eol }`（`pixel_size()` 给出像素宽高）；`frame_to_ansi(&frame, &opts) -> Result<String, String>`；`render_to_ansi(&doc, &frame_opts, &opts)`；`rgb_to_ansi(pixels, width, height, background, truecolor, clear_eol)`。每格 `▀`：前景 = 上方像素、背景 = 下方像素；`truecolor=false` 时退化为 256 色；连续相同颜色只发一次 SGR，行末 `\x1b[0m`（`clear_eol` 时追加 `\x1b[K`）。
- `io::raster`：`rasterize_frame_rgb(&frame, &RasterOptions) -> Result<(Vec<u8>, u32, u32), String>`（原始 RGB，光栅化本身多线程）；`rasterize_frame`（编码 PNG/JPEG/WebP/BMP）；`export_with(&doc, RasterFormat::Png, &opts)`。
- 并行：`cadrs::performance::parallel::num_threads()` 读取 `CADRS_THREADS`（`1` 为单线程），否则取 `available_parallelism()`；`build_frame`（实体 ≥ 48）、`document_bbox`（≥ 64 实体）、光栅化（超采样像素 ≥ 120 000 且图元 ≥ 8）与下采样（输出像素 ≥ 100 000）自动并行，结果与单线程逐字节一致。
- 持久化：`app::state::SnapshotStack` 惰性保存撤销/重做快照（磁盘 slot 只解析 `label`，不反序列化历史文档），`DrawingFile::save` 流式写出当前文档 + 原样写回未修改的历史快照。

### measurement：测量

- `MeasurementCalculator`；`DistanceMeasurement`、`AngleMeasurement`、`AreaMeasurement`、`RadiusMeasurement`、`ArcLengthMeasurement`；自由函数 `entity_length`、`entity_area`；`MeasurementResult { value, unit, display }`、`MeasurementUnit::{Millimeters, Centimeters, Meters, Inches, Feet, Degrees, ...}`。

### spatial：空间索引

- `BoundingBox2D`（`new`、`from_points`、`center`、`width`、`height`、`area`、`contains_point`、`intersects`、`contains`、`union`、`intersection`、`expand`、`is_empty`、`diagonal_length`）。
- `SpatialObject` trait；`RTree<T>`（`new`、`insert`、`query_point`、`query_bbox`、`query_radius`、`nearest_neighbor`、`clear`、`is_empty`、`len`）。
- `QuadtreeNode<T>`、`GridIndex<T>`、`SpatialIndexFactory`、`SpatialIndexEntry<T>`。
- 遗留的 `geometry/spatial_index.rs`（`QuadTree`、`BVH`）未被编译。

### layout：布局与打印

- `PaperSize` / `PaperUnit` / `PaperOrientation`（尺寸以毫米给出）。
- `PlotSettings`（设备、图纸、比例、旋转、打印样式表等）、`PlotRotation`（度）。
- `Layout`（图纸尺寸、页边距、可打印区域，毫米）、`Viewport`（布局视口：模型空间取景范围、比例、捕捉/栅格设置）。
- `LayoutManager`（按下标管理布局，初始为 `Layout1`、`Layout2`，并单独持有模型空间布局）。
- 注意：`layout::Viewport` 与 `render::Viewport` 是不同类型。

### sheet_set / xref / xdata / ole

- **`sheet_set`**：`SheetSet`、`Sheet`、`SheetSetManager`、`RevisionTable`、`SheetCategory`。
- **`xref`**：`XrefManager`、`XrefDefinition`、`XrefInstance`、`XrefType::{Dwg, Dwf, Dxf, Pdf, Image, Dgn, Scene}`。
- **`xdata`**：`XData { app_name, data: Vec<XDataItem> }`、`XDataSet`、`XDataItem`、`ExtendedDataRegistry`。
- **`ole`**：`OleObject`、`OleManager`、`OleObjectType::{Embed, Link, Olev1, Olev2, Ocx, Package}`。

### performance：性能工具

- `SimpleArena`（`new(capacity)`、`reset`、`capacity`、`used`、`allocate(size) -> Option<&mut [u8]>`）。
- `ObjectPool<T>`（`new(max_size)`、`get() -> T`、`release(obj)`、`size()`）。
- `ParallelBatcher<T>`（`new(batch_size)`、`batch_size()`、`threads()`、`with_threads(threads)`、`process_batches(items, f) -> Vec<R>`）：基于 `std::thread::scope` 的真并行批处理，动态领取分块、按输入顺序返回结果。
- `parallel::num_threads()`：工作线程数（`CADRS_THREADS=N` 可覆盖，`1` = 单线程；默认 `available_parallelism()`）。

---

## 完整示例

```rust
use cadrs::data_structure::layer::{Color, Layer};
use cadrs::data_structure::{make_circle, make_line, Document};
use cadrs::geometry::Point;
use cadrs::io::{dxf, svg};

fn main() {
    let mut doc = Document::new("demo".to_string());

    let mut layer = Layer::new("Walls".to_string());
    layer.set_color(Color { red: 255, green: 64, blue: 0 });
    let layer_id = doc.add_layer(layer);

    let mut line = make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0));
    line.set_layer_id(layer_id);
    doc.add_entity(line);
    doc.add_entity(make_circle(Point::new2d(50.0, 0.0), 20.0));

    // DXF 文本导入导出
    let dxf_text = dxf::export(&doc);
    let roundtrip = dxf::import(&dxf_text).expect("valid DXF");
    assert!(!roundtrip.entities().is_empty());

    // SVG 导出
    let svg_text = svg::export(&doc).expect("svg export");
    std::fs::write("demo.svg", svg_text).expect("write");
}
```

更多可运行示例见测试 `tests/dimension_integration.rs` 与各模块 rustdoc。

---

## 特性开关

| 特性 | 默认 | 实际效果 |
|------|:----:|----------|
| `geometry` / `math` / `data_structure` / `render` | ✅ | 当前不进行条件编译（模块始终可用） |
| `io` | ✅ | 启用 `error.rs` 中 `quick_xml::Error` → `CadError` 的转换；其余 I/O 代码始终编译 |
| `boolean` | ❌ | 启用 `geometry::boolean` 模块 |
| `gpu` | ❌ | 启用 `render::gpu_renderer::WGPURenderer` 并引入可选依赖 `wgpu` |
| `nurbs` / `polyline` / `ellipse` | ❌ | 启用 `geometry::intersection` 中对应的求交函数 |
| `api` / `performance` / `constraint` | ❌ | 当前不门控任何代码（对应模块始终编译） |

以源码中的 `#[cfg(feature = "...")]` 为准，详见[架构文档第 10 节](ARCHITECTURE.md#10-特性开关门控)。

---

## 错误处理速查

| 场景 | 类型 |
|------|------|
| 常规计算、校验 | `cadrs::error::{CadError, CadResult}` |
| 插件与对外 API | `cadrs::api::error::{CADError, CADResult}` |
| I/O 抽象层 | `cadrs::io::Error` |
| 格式直接函数 | `Result<_, String>`（`io::dxf::export` 直接返回 `String`） |

常见错误构造：`CadError::geometry(msg)`、`CadError::validation(msg)`、`CadError::layer(msg, "Walls")`、`CadError::snap(msg, "Endpoint")`。

---

## 已知限制

- `Document::bounding_box` / `Entity::bounding_box` 仅支持 Point / Line / Circle。
- `UnifiedDataExchange` / `FormatRegistry` 当前不能按扩展名正确分派；请使用直接函数或 `ImporterRegistry` / `ExporterRegistry`。
- `DXFExporter` 实际只写出直线、圆、圆弧、多段线及分解后的标注。
- 若干遗留源文件未参与编译，详见[架构文档源码地图](ARCHITECTURE.md#11-源码地图)。
- `Cargo.toml` 的 `license = "Apache-2.0"` 与 `LICENSE`（MIT）不一致，以 `LICENSE` 为准。
