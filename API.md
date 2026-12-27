# Cadrs API Reference (English)

> This document organizes Cadrs' current public API by module. Content reflects the actual code under `src/`; for full signatures and rustdoc comments, see the source or run `cargo doc --open`.
>
> **Language**: English · [简体中文](docs/zh-CN/API.md) ｜ Related: [README](README.md) · [Architecture](docs/ARCHITECTURE.md)

## Table of Contents

- [Conventions](#conventions)
- [Module Cheat Sheet](#module-cheat-sheet)
- [Core Modules](#core-modules)
  - [data_structure: Document Object Model](#data_structure-document-object-model)
  - [geometry: Primitives & Algorithms](#geometry-primitives--algorithms)
  - [math: Math Fundamentals](#math-math-fundamentals)
  - [error: Unified Errors](#error-unified-errors)
- [Application & Commands](#application--commands)
  - [api: Public API & Plugin Framework](#api-public-api--plugin-framework)
  - [command: Command System](#command-command-system)
  - [history: Undo & History](#history-undo--history)
- [Interaction & Editing](#interaction--editing)
  - [selection](#selection)
  - [snap: Object Snap](#snap-object-snap)
  - [grid: Grid & Ortho](#grid-grid--ortho)
  - [edit: Transform & Edit](#edit-transform--edit)
  - [grip_editor](#grip_editor)
  - [layer: Layer Manager](#layer-layer-manager)
  - [line_type: Linetypes & Lineweights](#line_type-linetypes--lineweights)
  - [group](#group)
  - [constraint: Geometric Constraints](#constraint-geometric-constraints)
- [Dimensions & Annotation Objects](#dimensions--annotation-objects)
  - [dimension](#dimension)
  - [text: Text & Multiline Text](#text-text--multiline-text)
  - [hatch: Hatch & Gradient Fills](#hatch-hatch--gradient-fills)
  - [geometric_tolerance](#geometric_tolerance)
  - [multileader](#multileader)
  - [welding_symbol](#welding_symbol)
  - [surface_texture](#surface_texture)
  - [block_attribute / dynamic_block / parameter](#block_attribute--dynamic_block--parameter)
- [Data Exchange & Presentation](#data-exchange--presentation)
  - [io: Import / Export](#io-import--export)
  - [render](#render)
  - [measurement](#measurement)
  - [spatial: Spatial Indexes](#spatial-spatial-indexes)
  - [layout: Layout & Plot](#layout-layout--plot)
  - [sheet_set / xref / xdata / ole](#sheet_set--xref--xdata--ole)
  - [performance](#performance)
- [Complete Example](#complete-example)
- [Feature Flags](#feature-flags)
- [Error Handling Cheat Sheet](#error-handling-cheat-sheet)

---

## Conventions

| Topic | Convention |
|-------|------------|
| Crate name | `cadrs` in code (package name `Cadrs`) |
| Units | Lengths default to millimeters (document units); angles are always **radians**, except drawing APIs such as `Renderer::draw_arc`, which take degrees |
| Coordinates | Right-handed Cartesian; model space y-axis points up; screen pixels y-axis points down (flipped by `Viewport::world_to_screen`) |
| Identifiers | `ObjectId` wraps a 128-bit UUID; `ObjectId::nil()` / `null()` mean "unset" |
| Facade | `src/lib.rs`; re-exports `Vector2`, `Entity`, `ObjectId`, `Layer`, `Document` at the crate root |
| Factory functions | `data_structure::make_*` keep `EntityType` and `EntityGeometry` paired automatically |

---

## Module Cheat Sheet

| Module | Main Entry Points | Notes |
|--------|-------------------|-------|
| `data_structure` | `Document`, `Entity`, `Layer`, `Block`, `BlockReference`, `ObjectId`, `make_*` | Document object model |
| `geometry` | `Point`, `Line`, `Circle`, `Arc`, `Ellipse`, `Polyline`, `BSpline`, `NURBS`, `Curve`, `algorithms`, `intersection` | Primitives and algorithms |
| `math` | `Vector2`, `Matrix3`, `Matrix4`, `Transform2D` | Math foundations |
| `error` | `CadError`, `CadResult`, `Validate`, `validation`, `numeric` | Unified errors and validation |
| `api` | `plugin::*`, `error::{CADError, CADResult}` | Plugin framework |
| `command` | `Command`, `CommandContext`, `CommandResult`, `CommandManager`, `CommandRegistry`, `CommandBuilder` | Command system |
| `history` | `HistoryManager`, `HistoryAction`, `DocumentHistoryManager`, `OpHistory` | Undo/redo, transactions, snapshots |
| `selection` | `SelectionManager`, `SelectionSet`, `SelectionMode`, `SelectionFilter` | Selection |
| `snap` | `SnapManager`, `SnapType`, `Snapshot`, `OsnapTracker` | Object snap |
| `grid` | `Grid`, `GridSettings`, `Ortho`, `OrthoMode` | Grid and ortho |
| `edit` | `MoveTool`, `RotateTool`, `ScaleTool`, `MirrorTool`, `ArrayTool`, `Transform2D`, `transform_entity` | Transform and edit |
| `grip_editor` | `Grip`, `GripEditor`, `EntityGrips`, `GripOptions` | Grip editing |
| `layer` | `LayerManager`, `layer::Layer`, `LayerFilter`, `LayerStateManager` | Layer manager (distinct from `data_structure::Layer`) |
| `line_type` | `Linetype`, `LinetypePattern`, `LinetypeManager`, `Lineweight` | Linetypes and lineweights |
| `group` | `Group`, `GroupManager` | Groups |
| `constraint` | `GeometricConstraint`, `ConstraintEntity`, `GeometricSolver`, `SolverState` | Geometric constraint solver |
| `dimension` | `strokes::{make_linear, make_radial, make_angular, decompose}`, `LinearDimension`, `AngularDimension`, `RadialDimension`, `OrdinateDimension`, `Leader`, `DimensionStyle` | Dimensions |
| `text` | `Text`, `TextBuilder`, `MText`, `TextStyle`, `TextStyleManager` | Text |
| `hatch` | `Hatch`, `HatchPattern`, `HatchLine`, `GradientFill`, `PatternLibrary` | Hatch and gradient fills |
| `geometric_tolerance` | `GeometricTolerance`, `FeatureControlFrame`, `ToleranceFrame`, `DatumReference` | GD&T |
| `multileader` | `Multileader`, `MultileaderBuilder`, `LeaderLine`, `Arrowhead`, `MultileaderManager` | Multileaders |
| `welding_symbol` | `WeldingSymbol`, `BasicWeldSymbol`, `WeldReferenceLine` | Welding symbols |
| `surface_texture` | `SurfaceTexture`, `SurfaceTextureSymbol`, `SurfaceTextureAnnotation` | Surface texture |
| `block_attribute` | `Attribute`, `AttributeDefinition`, `BlockTable`, `InsertEntity` | Block attributes and block table |
| `dynamic_block` | `DynamicBlock`, `BlockParameter`, `BlockAction`, `DynamicBlockManager` | Dynamic blocks |
| `parameter` | `Parameter`, `ParameterManager`, `ParameterExpression` | Parameters and expressions |
| `io` | `dxf`, `svg`, `eps`, `pdf`, `wmf`, `raster`, `step`, `iges`, `dwg`, `ImporterRegistry`, `ExporterRegistry` | Import / export |
| `render` | `Viewport`, `tessellation`, `Renderer`, `RenderStyle`, `RenderQueue`, `RenderBackend`, `SVGRendererImpl`, `frame::{build_frame, Frame, FrameOptions}`, `terminal::{frame_to_ansi, render_to_ansi, rgb_to_ansi, TerminalOptions}` | Rendering, tessellation, display list and terminal encoding |
| `preview` | `PreviewOptions`, `render_ansi`, `render_svg`, `LiveSvgWatcher`, `LiveFrame`, `live_viewer_html`, `write_live_viewer_html`, `open_in_browser` | Live preview library API (ANSI frames / live SVG viewer page; not a CLI command) |
| `measurement` | `MeasurementCalculator`, `entity_length`, `entity_area`, `MeasurementUnit` | Measurement |
| `spatial` | `RTree`, `QuadtreeNode`, `GridIndex`, `BoundingBox2D`, `SpatialIndexFactory` | Spatial indexes |
| `layout` | `Layout`, `LayoutManager`, `PlotSettings`, `PaperSize`, `Viewport` | Layout and plotting |
| `sheet_set` | `SheetSet`, `Sheet`, `SheetSetManager`, `RevisionTable` | Sheet sets |
| `xref` | `XrefManager`, `XrefDefinition`, `XrefInstance`, `XrefType` | External references |
| `xdata` | `XData`, `XDataSet`, `ExtendedDataRegistry` | Extended data |
| `ole` | `OleObject`, `OleManager` | OLE objects |
| `performance` | `SimpleArena`, `ObjectPool<T>`, `ParallelBatcher<T>` | Performance utilities |

---

## Core Modules

### data_structure: Document Object Model

#### `Document`

```rust
pub struct Document { /* entities, layers, blocks, block_references, units, active_space, ... */ }

impl Document {
    pub fn new(name: String) -> Self;                 // pre-creates "ModelSpace" and "PaperSpace" layers; millimeters
    pub fn add_entity(&mut self, entity: Entity) -> ObjectId;
    pub fn remove_entity(&mut self, id: &ObjectId) -> bool;
    pub fn get_entity(&self, id: &ObjectId) -> Option<&Entity>;
    pub fn add_layer(&mut self, layer: Layer) -> ObjectId;
    pub fn add_block(&mut self, block: Block) -> ObjectId;
    pub fn add_block_reference(&mut self, block_ref: BlockReference) -> ObjectId;
    pub fn bounding_box(&self) -> Option<(Point, Point)>; // currently sums only Point/Line/Circle
    // plus accessors such as entity_count() / entities() / layers() / model_space() / paper_space()
}
```

- Objects are inserted into hash maps keyed by their own `id`, so **an existing id is overwritten**; these methods return `ObjectId`, not `Result`.
- The `ObjectId`s returned by `model_space()` and `paper_space()` are the ids of the two default layers created by `Document::new`.
- `bounding_box()` currently computes only for `Point`, `Line`, and `Circle`; use `render::tessellation::document_bbox` for full extents.

#### `Entity` and `EntityGeometry`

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
    pub fn bounding_box(&self) -> Option<(Point, Point)>; // Point/Line/Circle only
}
```

- `Entity::new` sets `layer_id` to `ObjectId::nil()` (unassigned).
- `EntityGeometry` variants: `Point`, `Line`, `Circle`, `Arc`, `Ellipse`, `Polyline`, `BSpline`, `NURBS`, `Text`, `Dimension`, `BlockRef`, `Hatch`, `Solid`.
- `EntityType::Image` exists but currently has no corresponding `EntityGeometry` variant.
- `Visibility::{Visible, Hidden, Frozen, Locked}`.

#### Factory Functions (`data_structure::entity_factory`; most re-exported at the `data_structure` root)

```rust
pub fn make_entity(geometry: EntityGeometry) -> Entity;
pub fn make_point(p: Point) -> Entity;
pub fn make_line(a: Point, b: Point) -> Entity;
pub fn make_circle(center: Point, radius: f64) -> Entity;
pub fn make_arc(center: Point, radius: f64, start_angle: f64, end_angle: f64) -> Entity;
pub fn make_ellipse(center: Point, semi_major: f64, semi_minor: f64, rotation: f64) -> Entity;
pub fn make_spline(points: &[Point]) -> Option<Entity>;          // returns None if fewer than 3 points
pub fn make_polyline(points: &[Point], closed: bool) -> Entity;
pub fn make_solid(points: &[Point], color: (u8, u8, u8)) -> Option<Entity>; // 3–4 points
pub fn make_hatch(boundary: &[Point], color: (u8, u8, u8)) -> Option<Entity>; // at least 3 points
pub fn clone_with_new_id(e: &Entity) -> Entity;
```

> Prefer the factory functions; if you construct `Entity::new` manually you must keep `EntityType` and `EntityGeometry` consistent.

#### `Layer`, `Block`, `BlockReference`, `ObjectId`

```rust
let mut layer = Layer::new("Walls".to_string());
layer.set_color(Color { red: 255, green: 64, blue: 0 });
layer.set_line_weight(0.5);         // millimeters
layer.set_visibility(LayerVisibility::Hidden);
```

- `LayerVisibility::{Visible, Hidden, Frozen, Locked}`; `layer.is_visible()`.
- `Block::new(name)` + `add_entity(entity)`, storing insertion base point `origin`; add to the document with `Document::add_block`.
- `BlockReference::new(block_id, insertion_point)`, default scale `(1.0, 1.0)` and rotation `0.0`; offers setters for scale and rotation.
- `ObjectId::new()` generates a random id; `ObjectId::nil()` / `null()` are all-zero; `as_uuid()`, `get_id()`.
- `data_structure::SelectionSet` is a named selection set over a `HashSet<ObjectId>` (`new()`, `add`); it differs from `selection::SelectionSet`.

---

### geometry: Primitives & Algorithms

Exports at the `geometry` root:

| Type | Notes / Common Constructors |
|------|-----------------------------|
| `Point` | `Point::new(x, y, z)`, `Point::new2d(x, y)`, `Point::origin()`; `distance_to`, `midpoint`, `angle_to`, `to_vector2`, `add_vector`, `scale`; implements `Add`/`Sub`/`Mul`/`Div`/`Neg` |
| `Line` | `Line::new(start, end)`, `new2d`; `direction()`, `length()`, `midpoint()`, `point_at_parameter(t)`, `is_horizontal()`, `is_vertical()` |
| `Circle` | `Circle::new(center, radius)` |
| `Arc` | Constructed from center, radius, start/end angles (radians) |
| `Ellipse` | Center, semi-major/semi-minor axes (and rotation) |
| `Polyline` | From `geometry::extended_geometry` (the real implementation, not the legacy `polyline.rs`) |
| `EllipseArc`, `SplineFittedPolyline` | Also from `extended_geometry` |
| `BSpline`, `NURBS` | Spline and NURBS curves |
| `Curve` trait | Unified curve interface |
| `IntersectionResult` | Intersection result |
| `algorithms` | Free functions for distance, convex hull, offset, trim, etc. (`pub use algorithms::*`) |
| `intersection` | Intersection functions; some gated by `nurbs` / `polyline` / `ellipse` features |
| `boolean` | Polygon boolean operations (`boolean` feature only; `geometry::boolean` module) |
| `Vector2` | Re-exported from `math` |

---

### math: Math Fundamentals

- `Vector2`: 2D vector (`new(x, y)`, etc.), re-exported at the crate root by `lib.rs`.
- `Matrix3`, `Matrix4`: 3×3 / 4×4 matrices.
- `Transform2D`: 2D transform (`translation`, `rotation`, `scale`, `uniform_scale`, `mirror_x`, `mirror_y`, `apply_to_point`, etc.); `edit` also re-exports a `Transform2D` under the same name.

---

### error: Unified Errors

```rust
pub enum CadError {
    Geometry { message: String, source: Option<Box<dyn std::error::Error + Send + Sync>> },
    // ... other variants
}

pub type CadResult<T> = Result<T, CadError>;
```

- Variant categories (all struct variants): `Geometry`, `Render`, `IO` (wraps `std::io::Error` directly), `Parse`, `Validation { message, field }`, `Transform`, `Index { message, index, max_index }`, `Document`, `Layer { message, layer_name }`, `Block { message, block_name }`, `Entity { entity_type, entity_id, message }`, `Snap { message, snap_type }`, `Command { command, message }`, etc.; see `src/error.rs` for exact fields.
- Construction helpers: `CadError::geometry`, `render`, `validation`, `validation_with_field`, `transform`, `index`, `command`, `document`, `layer`, `block`, `entity`, `snap`, `format`, `serialization`.
- Classification: `is_transient()`, `is_fatal()`, `user_message()`.
- The `Validate` trait and `validation` submodule (`positive`, `non_negative`, `in_range`, `index`, `non_empty`, `scale_factor`, `angle_radians`, `angle_degrees`, `coordinate`, `safe_mul`, `safe_add`, `safe_div`, `safe_sqrt`, `degrees_to_radians`, `radians_to_degrees`, `approx_eq`, `approx_zero`, `lerp`).
- With the `io` feature enabled, `error.rs` provides a `From` conversion from `quick_xml::Error` to `CadError`.

---

## Application & Commands

### api: Public API & Plugin Framework

- `api::error::{CADError, CADResult}`: a second error family alongside `error::CadError`.
- `api::plugin` (re-exported at the `api` root):
  - `Plugin` (`Send + Sync`), `PluginManager`, `PluginContext`, `PluginRegistry`
  - `PluginRegistry::new()`, `register_plugin<P: Plugin + 'static>(plugin) -> Result<(), CADError>`, `unregister_plugin(name)`, `get_plugin(name)`, `list_plugins()`
  - `PluginCommand::new(name, description, handler)` with `with_icon`, `with_category`, `with_parameters`; `register_command`, `find_command`, `list_commands`, `execute_command(name, &[Box<dyn Any>]) -> Result<Box<dyn Any>, CADError>`
  - `PluginMenu`, `MenuItem`, `MenuPosition`, `PluginToolbar`, `ToolbarItem`, `ToolbarPosition`, `CommandParameter`, `ParameterType`, `PluginInfo`, `PluginLoader` (`add_search_path`, `discover_plugins`), `HookType`, `HookFunction`, `LogLevel`

### command: Command System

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
    // receive_input(&mut self, input: &str) has a default impl; interactive commands may override it
}

pub enum CommandResult { Success, Failed(String), Canceled, RequireInput(String) }
```

- `CommandContext`: `CommandContext::new(&mut doc)`; `get_document()` / `get_document_mut()`, `active_layer`, `current_ucs`, `selection_set` (`selection::SelectionSet`), `active_block`, `viewport`, `current_point`, `user_data`.
- `CommandResult::is_success()` checks for success.
- `CommandManager::new()`; `register_command(cmd) -> bool`, `execute_command(name, &mut ctx)`, `undo`; supports `start_command` / `continue_command` / `end_command`, `push_command` / `pop_command`, and `start_macro_recording` / `stop_macro_recording`.
- `CommandRegistry`: command names are case-insensitive; `register`, `register_with_alias`, `add_alias`, `remove_alias`, `get`, `get_command_names`, `get_aliases`.
- `CommandBuilder` / `GenericCommand` / `CommandType` (in `command::command`).
- `command::command_history` additionally provides `CommandHistory`, `HistoryAction`, `HistoryActionType`, `HistorySnapshot` (independent of the same-named types in `history`).

### history: Undo & History

```rust
use cadrs::history::{ActionType, HistoryAction, HistoryManager};

let mut manager = HistoryManager::new(100); // recording starts on by default; default cap 500
manager.record(HistoryAction::new(
    ActionType::Add,
    vec!["entity-1".to_string()],
    "Add line",
));
assert!(manager.can_undo());
let undone = manager.undo();  // Option<&HistoryAction>
assert!(manager.can_redo());
```

- `HistoryAction::new(action_type, entity_ids, description)`, `HistoryAction::with_data(action_type, entity_ids, before_data, after_data, description)`; `set_user`, `get_entity_count`, `is_same_action`.
- `ActionType`: `Add`, `Delete`, `Modify`, `Transform`, `LayerChange`, `VisibilityChange`, `BlockOperation`, `DimensionOperation`, `TextOperation`, `GroupOperation`, `BlockEdit`.
- `HistoryManager`: `record`, `undo`, `redo`, `undo_n`, `redo_n`, `can_undo`, `can_redo`, `begin_transaction`, `commit_transaction`, `rollback_transaction`, `mark_saved`, `is_saved`. Operations inside a transaction are merged into one undo step.
- `DocumentHistoryManager`, `HistoryEntry`, `UndoRedoState`, `HistoryListener`; `OpHistory`, `HistoryOp`.

---

## Interaction & Editing

### selection

- `SelectionSet`: ordered selection set (a `Vec<ObjectId>` internally) — `add`, `add_multiple`, `clear`, `get_selected() -> &[ObjectId]`, `toggle`, `select_all`.
- `SelectionManager`: `add(id)`, `add_to_selection`, `toggle`, `select_all`, `clear_selection`, `get_selected()`, `get_selected_entities()`, `last_selection_mode()`, `set_last_selection_mode()`.
- `SelectionMode`, `SelectionOption`, `SelectionFilter` (`SelectionFilter::all()`, etc.), `EntitySelector`.
- Note: distinct from `data_structure::SelectionSet` (a `HashSet` named selection set).

### snap: Object Snap

```rust
let mut snap = SnapManager::new();
// defaults: enabled = true, snap_types = [EndPoint, MidPoint, Center, Intersection]
// snap_radius = 10.0, snap_to_grid = true, snap_increment = 1.0
snap.enable_snap_type(SnapType::EndPoint, true);
snap.enable_grid_snapping(false);

if let Some(hit) = snap.snap_point(cursor, &entities, None) {
    // hit: Snapshot { point, snap_type, entity_id, sub_entity_index }
    println!("{:?} @ {:?}", hit.snap_type, hit.point);
}
```

- `SnapManager::snap_point(&self, cursor: Point, entities: &[Entity], reference: Option<Point>) -> Option<Snapshot>`.
- Root exports: `SnapPoint`, `SnapType`, `SnapPriority`, `SnapCalculator`, `Snapshot`, `OsnapTracker`, `OsnapMode`, `OsnapSettings`, `OsnapMarker`.
- Candidate helpers: `snap_candidates`, `intersection_candidates`, `intersection_candidates_capped`, `entity_segments_capped` (`snap::candidates`).

### grid: Grid & Ortho

- `Grid::new()`, `Grid::new_with_spacing(...)`, `enable`, `enable_snap`, `set_spacing`, `snap_to_grid(point)`, `get_grid_points`.
- Root exports: `Grid`, `GridSettings`, `GridPoint`, `GridType`, `GridSnapStyle`, `Ortho`, `OrthoMode`, `OrthoSettings`.

### edit: Transform & Edit

- `Transform2D`: `translation`, `rotation`, `scale`, `uniform_scale`, `mirror_x`, `mirror_y`, `apply_to_point`.
- Tools: `TransformTool`, `MoveTool`, `RotateTool`, `ScaleTool`, `MirrorTool`, `ArrayTool` (`transform_entity(&entity)` produces a new entity); `TransformType`.
- Free functions: `transform_entity`, `rotate_about`, `scale_about`, `mirror_entity`.
- Legacy grip management: `GripPoint`, `GripType`, `GripMode`, `GripHotSpot`, `GripManager`, `GripColors`, `GripEditHandler`.

### grip_editor

- `Grip`: `id: GripId`, `position: Point`, `grip_type`, `is_dragging`, `is_highlighted`; `start_drag`, `end_drag`, `move_to`, `move_by`.
- `GripEditor`: `set_entity_grips`, `clear_all_grips`, `remove_entity_grips`, `get_all_grips`, `find_grip_at_point`, `start_drag`, `drag_to`, `end_drag`, `cancel_drag`, `update_entity_from_grips`.
- `EntityGrips`, `GripOptions`, `GripId`, `GripType`.

### layer: Layer Manager

> **Different type** from `data_structure::Layer`: `layer::Layer` belongs to the layer manager subsystem and reuses `hatch::hatch::Color`.

- `LayerManager::new()`: preloads layers `0`, `DEFPOINTS`, `VIEWPORT`, `CONSTRUCTION`; the default active layer is `"0"`.
  - Fields: `layers: HashMap<String, Layer>`, `layer_groups`, `active_layer`, `layer_states`, `filters`.
  - Methods: `create_layer`, `get_layer`, `get_layer_mut`, `delete_layer`, `rename_layer`, `set_active_layer`, `get_active_layer`, `get_active_layer_mut`, `create_layer_group`, `add_layer_to_group`, `remove_layer_from_group`, `get_group`, `apply_filter`, `create_filter`, `save_state`, `restore_state`, `available_states`, `all_layers`, `visible_layers`, `locked_layers`, `printable_layers`, `freeze_all`, `thaw_all`, `lock_all`, `unlock_all`.
- `layer::Layer::new(name)` with builder-style helpers: `with_color`, `with_line_type`, `with_line_weight`, `with_description`, `with_plot_style`, `add_property`; `is_editable()`.
- `LayerFilter`, `FilterCriteria`, `LayerGroup`, `LayerStateManager`, `PlotStyle`, etc.

### line_type: Linetypes & Lineweights

- `Linetype`, `LinetypePattern`, `LinetypeBuilder`, `LinetypeManager`, `Lineweight` (enum values in hundredths of a millimeter: `W0`, `W5`, `W9`, `W13`, `W15`, `W18`, `W20`, `W25`, `W30`, `W35`, `W40`, `W50`, `W53`, etc.).

### group

- `Group { name, description, members: Vec<ObjectId>, is_selectable, is_undoable, is_highlighted }`, `Group::new()` / `Default`.
- `GroupManager` manages multiple groups.

### constraint: Geometric Constraints

```rust
pub enum GeometricConstraint {
    Coincident, Perpendicular, Parallel, Tangent, Horizontal, Vertical,
    EqualLength, EqualRadius, Symmetric, Midpoint, Center, Fix,
}
```

- `ConstraintEntity`: builder style `new()`, `with_type`, `with_first_entity`, `with_second_entity`, `with_first_point`, `with_second_point`.
- `GeometricSolver::new()`: `add_entity(entity_id: &str, position: Point, angle: f64, length: f64)`, `add_constraint(ConstraintEntity) -> bool`, `remove_constraint`, `get_constraint`, `constraints_for_entity`, `validate_constraint`, `solve() -> &SolverState`, `set_entity_position`, `clear_constraints`, `constraint_count`, `is_fully_constrained`, `is_over_constrained`.
- `SolverState`, `EntityState`.
- Note: the earlier `ConstraintSolver` / `ConstraintSystem` live in the uncompiled `src/constraint/constraint_solver.rs` and are not public API.

---

## Dimensions & Annotation Objects

### dimension

- Construction and decomposition (`dimension::strokes`, partially re-exported at the `dimension` root):
  - `make_linear(p1, p2, placement, text_height)`, `make_radial(center, radius, aim, diameter, text_height)`, `make_angular(vertex, ray1, ray2, text_height)` return `Option<Entity>` (`EntityType::Dimension`)
  - `decompose(&entity)` decomposes a dimension into polyline strokes
  - `text_strokes`, `text_width`
- Types: `LinearDimension`, `AngularDimension`, `RadialDimension`, `OrdinateDimension`, `Leader`, `DimensionStyle`; dimension types implement `Into<Entity>` / `From<...> for Entity`.
- Coordinates use world units; angles are in radians.

```rust
use cadrs::data_structure::Document;
use cadrs::dimension::strokes::make_radial;
use cadrs::geometry::Point;

let mut doc = Document::new("dim".to_string());

// make_radial(center, radius, aim, diameter, text_height) -> Option<Entity>
let dim = make_radial(
    Point::new2d(0.0, 0.0), // center
    20.0,                   // radius
    Point::new2d(20.0, 0.0),// aim point
    false,                  // false = radial dimension, true = diametric dimension
    2.5,                    // text height
).expect("radial dimension");
doc.add_entity(dim);
```

> See the rustdoc in `dimension::strokes` and `dimension::{linear, angular, radial, ordinate, leader}` for details.

### text: Text & Multiline Text

- `Text::new(content: String, position: Point, height: f64)`.
- `TextBuilder::new().content(...).position(x, y)` / `.position_point(p)`, `.height(...)`, `.rotation(...)`, `.alignment(TextAlignment, TextVerticalAlignment)`, `.build()`.
- `TextStyle { name, font_name, height, width_factor, oblique_angle, color: (u8, u8, u8), ... }`, defaults `"Standard"` / `"Arial"` / height `2.5`; `TextStyleManager` manages styles.
- Enums: `TextAlignment`, `TextVerticalAlignment`; `FormattedText`, `TextFormatting`, `MText`.
- `text::mtext`: `MTextParagraph`, `MTextSymbol`, `MTextBlock`, `MTextColumn`, `MTextWithColumns`, `MTextFlowDirection`, `MTextBullet`.
- Note: `text::TextStyle` and `data_structure::TextStyle` are different types.

### hatch: Hatch & Gradient Fills

- `Hatch::new()` + builders: `with_pattern`, `with_gradient`, `with_boundary`, `with_boundaries`, `with_associativity`, `with_origin`, `with_rotation`, `with_scale`, `with_transparency`, `as_solid_fill`; `calculate_coverage()`, `is_point_inside(point)`.
- `HatchPattern::new(name, description)`, `add_line(HatchLine)`, `add_dot(HatchDot)`, `with_angle`, `with_scale`, `as_double`, `as_single`, `generate_pattern_lines(bounding_box)`.
- `HatchLine::new(angle, spacing)`, `HatchDot::new(position, spacing)`.
- `GradientFill::new(gradient_type, color1, color2)` + `with_angle`, `with_shift`, `with_tint`, `as_one_color`.
- `PatternLibrary`, `BoundaryPath`, `Color` (`Color::white()`, etc.).

### geometric_tolerance

- Root exports: `GeometricTolerance`, `FeatureControlFrame`, `ToleranceFrame`, `CompositeFrame`, `ToleranceSymbol`, `DatumReference`, `MaterialCondition`, `ToleranceModifier`, `DatumSystem`, etc.
- Organizes tolerance data only, consumed by `dimension::leader` and the annotation/display layer; implemented in `src/geometric_tolerance.rs`.

### multileader

- `Multileader` (leader lines + arrowheads + content + layout parameters), `MultileaderBuilder`, `LeaderLine`, `Arrowhead`, `MultileaderStyle`, `MultileaderManager`, `LeaderType`. Angles are radians; points are world coordinates.

### welding_symbol

- `WeldingSymbol`, `BasicWeldSymbol`, `SupplementarySymbol`, `WeldDetail`, `FinishSymbol`, `RootSymbol`, `ContourSymbol`, `WeldReferenceLine`, `WeldingSymbolPlacement`.
- Angles are stored as-is without degree/radian conversion; `Display` is for preview only.

### surface_texture

- `SurfaceTexture` (`symbol`, `value`, `unit`, `sampling_length`, `production_method`, `direction`, `allowance`, `symbol_placement`, etc.), `SurfaceTextureSymbol`, `SurfaceTextureAnnotation`, `SurfaceSymbol`, `TextureUnit`, `ProductionMethod`, `TextureDirection`, `SymbolPlacement`.

### block_attribute / dynamic_block / parameter

- **`block_attribute`**: `Attribute`, `AttributeDefinition` (`create_attribute`), `BlockTableRecord`, `BlockTable` (preloads built-in records starting with `*`, which cannot be deleted or renamed), `InsertEntity` (insertion point, scale, rotation in radians, attribute values, row/column array), `DrawingUnit`, `BlockUnit`.
- **`dynamic_block`**: `DynamicBlock`, `BlockParameter`, `BlockAction`, `VisibilitySetting`, `GripPoint`, `DynamicBlockManager`, `ParameterType`, `ActionType`; distances in world units, angles in radians.
- **`parameter`**: `Parameter` (`name`, `value`, `data_type`, `unit`, `minimum`, `maximum`, `step`, `expressions`, `constraints`, etc.), `ParameterValue`, `ParameterDataType`, `ParameterExpression`, `ParameterConstraint`, `ParameterManager`.

---

## Data Exchange & Presentation

### io: Import / Export

#### Direct Functions (most common)

| Module | Function | Returns |
|--------|----------|---------|
| `io::dxf` | `export(&Document) -> String` | DXF text |
| `io::dxf` | `import(&str) -> Result<Document, String>` | document |
| `io::svg` | `export(&Document) -> Result<String, String>` | SVG text |
| `io::svg` | `import(&str) -> Result<Document, String>` | document |
| `io::eps` | `export(&Document) -> Result<String, String>` | EPS text |
| `io::pdf` | `export(&Document) -> Result<Vec<u8>, String>` | PDF bytes |
| `io::wmf` | `export(&Document) -> Result<Vec<u8>, String>` | WMF bytes |
| `io::raster` | `export(&Document, RasterFormat) -> Result<Vec<u8>, String>` | bitmap bytes; `RasterFormat::{Png, Bmp, Jpeg, WebP}` |

#### Format Types

- Importers: `DXFImporter`, `SVGImporter`, `DWGImporter` (`io::dwg`), `IGESImporter` (`io::iges`), `STEPImporter` (`io::step`), each with `new()` and implementing `Importer`.
- Exporters: `DXFExporter::new()` (default R2018; `io::dxf`), `SVGExporter::new()` (`io::svg`), `JSONExporter` (`io::exporter_impl`), `STEPExporter::new()` / `STEPVersion`, `IGESExporter::new()` / `IGESVersion` (`io::{step_exporter, iges_exporter}`).
- `Importer` trait: `can_import(extension)`, `import_from_file`, `import_from_bytes`, etc.
- `Exporter` trait: `can_export(extension)`, `export_to_file`, `export_to_bytes`, etc.

#### Registries and Unified Entry Point

```rust
use cadrs::io::importer_impl::ImporterRegistry;
use cadrs::io::exporter_impl::ExporterRegistry;

let importers = ImporterRegistry::new(); // preloads DXF / SVG / DWG / IGES / STEP
let doc = importers.import_from_file("drawing.dxf").expect("import");

let exporters = ExporterRegistry::new(); // preloads DXF / SVG / JSON
exporters.export_to_file(&doc, "drawing.svg").expect("export");
let bytes = exporters.export_to_bytes(&doc, "dxf").expect("export bytes");
```

- `ExporterRegistry`: `get_exporter(ext)`, `supported_formats()`, `export_to_file(doc, filename)`, `export_to_bytes(doc, ext)`.
- `ImporterRegistry`: `get_importer(ext)`, `import_from_file(filename)`.
- `UnifiedDataExchange::new()` + `register_importer` / `register_exporter`, `import_file(filename, Option<ImportOptions>)`, `export_file(doc, filename, Option<ExportOptions>)`, `import_from_data`, `export_to_data`, `supported_import_formats` / `supported_export_formats`, `detect_format`. **Note**: `FormatRegistry` currently uses the placeholder extension `"unknown"` as its registration key, so dispatch by extension does not work yet; also `new()` starts with an empty registry, so you must register manually.
- `FormatRegistry::new()`; option types `ImportOptions`, `ExportOptions`, `LengthUnit`, `LayerMappingMode`, `EntityFilter`, `CoordinateSystem`; format descriptor `FormatInfo` and static list `SUPPORTED_FORMATS` (for display and selection only).
- `io::Error` variants: `Io`, `UnsupportedFormat`, `ParseError`, `ExportError`, `RegistrationError`, `ConversionError`.

### render

#### Viewport and Tessellation

```rust
use cadrs::render::{ViewRect, Viewport};
use cadrs::render::tessellation::{document_bbox, entity_fills, entity_polylines};

let mut viewport = Viewport::new(); // default 800x600, zoom 1.0
viewport.zoom_extents(ViewRect::new(min_x, min_y, max_x, max_y));

let (sx, sy) = viewport.world_to_screen(point.x, point.y);
let polylines: Vec<(Vec<cadrs::geometry::Point>, bool)> = entity_polylines(&entity);
let fills = entity_fills(&entity);
let bbox = document_bbox(&doc); // Option<(Point, Point)>
```

- `Viewport`: `new()`, `world_to_screen(x, y)`, `screen_to_world`, `set_view`, `pan`, `zoom_at`, `zoom_extents(ViewRect)`.
- `ViewRect::new(min_x, min_y, max_x, max_y)`.
- `tessellation::{entity_polylines, entity_fills, document_bbox, geometry_polylines}`.

#### `Renderer` Trait and `RenderStyle`

```rust
use cadrs::render::svg_renderer::SVGRendererImpl;
use cadrs::render::{RenderStyle, Renderer};

let mut renderer = SVGRendererImpl::new(800, 600);
renderer.clear((255, 255, 255));
renderer.draw_line(0.0, 0.0, 100.0, 50.0, &RenderStyle::default());
let svg: String = renderer.get_svg_content();
```

- `Renderer` trait methods: `initialize`, `clear`, `draw_line`, `draw_circle`, `draw_arc`, `draw_polyline`, `draw_point`, `draw_text`, `draw_text_enhanced`, `present`, `flush`.
- `RenderStyle`: `color: (u8, u8, u8)`, `line_width`, `line_pattern`, `fill`, `anti_aliasing`, default black.
- `RenderQueue` (`new(viewport)`, `add_entity`, `clear`, `sort_by_layer`, `entities`), `RenderBuffer`, `LinePattern`, `EntityRenderer`.
- `render::renderer` and `render::svg_renderer` are both re-exported by the `render` root (`Renderer`, `RenderStyle`, etc.).

#### `RenderBackend` Trait and Backends

- `RenderBackend`: framebuffer/texture-oriented backend interface; `BackendType`, `BackendCapabilities`, `RenderingContext`.
- `SoftwareRenderer` (CPU framebuffer), `SVGRenderer` (SVG text), plus platform backend skeletons in `render_backend`: `GPURenderer`, `Direct2DRenderer`, `D3D11Renderer`, `MetalRenderer`, `OpenGLRenderer`, `VulkanRenderer`, `WebGLRenderer`.
- `render::gpu_renderer::WGPURenderer`: `#[cfg(feature = "gpu")]`, based on `wgpu`.
- `render::SoftwareRenderer` and `render::SVGRenderer` (in `software_renderer`) are distinct same-named types from `render::render_backend::SoftwareRenderer` / `SVGRenderer`; `SVGRendererImpl` is a third type.

#### Live Preview (`preview`) and Display List (`frame`)

Live preview is a public library API only — the CLI exposes no watch/preview command.

```rust
use cadrs::preview::{open_in_browser, render_ansi, render_svg, LiveSvgWatcher, PreviewOptions};
use cadrs::render::frame::{build_frame, build_frame_with_bbox, FrameOptions};
use cadrs::render::terminal::{frame_to_ansi, render_to_ansi, TerminalOptions};

// Display list: screen-space primitives in paint order
let frame = build_frame(&doc, &FrameOptions::new(800, 600));
let frame = build_frame_with_bbox(&doc, &fopts, Some((min, max))); // reuse a precomputed document_bbox

// One-shot previews from a DrawingFile
let opts = PreviewOptions::default();
let ansi = render_ansi(&file, 100, 30, &opts)?;          // terminal frame (cols × rows cells)
let svg = render_svg(&file, 1680, 1200, &opts)?;         // crisp vector SVG string

// Live vector SVG page: polls the drawing file and refreshes SVG + HTML on change
let mut watcher = LiveSvgWatcher::new("plan.cad.json", "plan.live.svg", opts)
    .with_size(1680, 1200)
    .with_interval_ms(200);
if watcher.poll()?.is_some() {
    let _ = open_in_browser(watcher.html_path());
}
watcher.run(
    |f| println!("#{} {} entities {:.1} ms", f.frame_index, f.entities, f.render_ms),
    |e| eprintln!("{}", e.message),
    || true,
);
```

- `preview::PreviewOptions { view, background, padding, grid, grid_step, color_by_layer, truecolor, line_width, clear_eol }` (`Default`: white background, padding 12, extents view, layer colours, 24-bit colour, no grid).
- `preview::render_svg(&DrawingFile, width, height, &opts) -> AppResult<String>`, `live_viewer_html(svg_file_name, title, refresh_ms)`, `write_live_viewer_html(svg_path, title, refresh_ms) -> AppResult<PathBuf>`, `open_in_browser(html_path) -> AppResult<()>` (system default browser).
- `preview::LiveSvgWatcher::{new, with_size, with_interval_ms, drawing_path, svg_path, html_path, options, interval, poll, run}` — `poll()` is non-blocking and returns `Option<LiveFrame>`; the SVG is written atomically (`.tmp` → rename), the `.html` viewer is written on first success, a failed read/render keeps the previous SVG and is not retried for the same file revision. `LiveFrame { drawing_path, svg_path, html_path, width, height, entities, svg_bytes, render_ms, html_written, frame_index }`. Constants: `DEFAULT_SVG_WIDTH = 1680`, `DEFAULT_SVG_HEIGHT = 1200`, `DEFAULT_REFRESH_MS = 200`, `MIN_REFRESH_MS = 20`, `MIN_HTML_REFRESH_MS = 100`.
- `render::terminal` is the low-level ANSI encoder behind `preview::render_ansi`: `TerminalOptions { cols, rows, background, truecolor, supersample, line_width, clear_eol }`, `pixel_size()`, `frame_to_ansi(&frame, &opts)`, `render_to_ansi(&doc, &frame_opts, &opts)`, `rgb_to_ansi(pixels, width, height, background, truecolor, clear_eol)`. Each cell is `▀` (foreground = upper pixel, background = lower pixel); `truecolor=false` falls back to 256 colours.

### measurement

- `MeasurementCalculator`; `DistanceMeasurement`, `AngleMeasurement`, `AreaMeasurement`, `RadiusMeasurement`, `ArcLengthMeasurement`; free functions `entity_length`, `entity_area`; `MeasurementResult { value, unit, display }`, `MeasurementUnit::{Millimeters, Centimeters, Meters, Inches, Feet, Degrees, ...}`.

### spatial: Spatial Indexes

- `BoundingBox2D` (`new`, `from_points`, `center`, `width`, `height`, `area`, `contains_point`, `intersects`, `contains`, `union`, `intersection`, `expand`, `is_empty`, `diagonal_length`).
- `SpatialObject` trait; `RTree<T>` (`new`, `insert`, `query_point`, `query_bbox`, `query_radius`, `nearest_neighbor`, `clear`, `is_empty`, `len`).
- `QuadtreeNode<T>`, `GridIndex<T>`, `SpatialIndexFactory`, `SpatialIndexEntry<T>`.
- Legacy `geometry/spatial_index.rs` (`QuadTree`, `BVH`) is uncompiled.

### layout: Layout & Plot

- `PaperSize` / `PaperUnit` / `PaperOrientation` (dimensions in millimeters).
- `PlotSettings` (device, paper, scale, rotation, plot style table, etc.), `PlotRotation` (degrees).
- `Layout` (paper size, margins, printable area; millimeters), `Viewport` (layout viewport: model-space view range, scale, snap/grid settings).
- `LayoutManager` (manages layouts by index, initially `Layout1` and `Layout2`, and separately holds the model-space layout).
- Note: `layout::Viewport` and `render::Viewport` are different types.

### sheet_set / xref / xdata / ole

- **`sheet_set`**: `SheetSet`, `Sheet`, `SheetSetManager`, `RevisionTable`, `SheetCategory`.
- **`xref`**: `XrefManager`, `XrefDefinition`, `XrefInstance`, `XrefType::{Dwg, Dwf, Dxf, Pdf, Image, Dgn, Scene}`.
- **`xdata`**: `XData { app_name, data: Vec<XDataItem> }`, `XDataSet`, `XDataItem`, `ExtendedDataRegistry`.
- **`ole`**: `OleObject`, `OleManager`, `OleObjectType::{Embed, Link, Olev1, Olev2, Ocx, Package}`.

### performance

- `SimpleArena` (`new(capacity)`, `reset`, `capacity`, `used`, `allocate(size) -> Option<&mut [u8]>`).
- `ObjectPool<T>` (`new(max_size)`, `get() -> T`, `release(obj)`, `size()`).
- `ParallelBatcher<T>` (`new(batch_size)`, `process_batches(items, f) -> Vec<R>`).

---

## Complete Example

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

    // DXF text import/export
    let dxf_text = dxf::export(&doc);
    let roundtrip = dxf::import(&dxf_text).expect("valid DXF");
    assert!(!roundtrip.entities().is_empty());

    // SVG export
    let svg_text = svg::export(&doc).expect("svg export");
    std::fs::write("demo.svg", svg_text).expect("write");
}
```

More runnable examples can be found in `tests/dimension_integration.rs` and module rustdoc.

---

## Feature Flags

| Feature | Default | Actual Effect |
|---------|:-------:|---------------|
| `geometry` / `math` / `data_structure` / `render` | ✅ | No conditional compilation currently (modules are always available) |
| `io` | ✅ | Enables the `quick_xml::Error` → `CadError` conversion in `error.rs`; the rest of I/O compiles always |
| `boolean` | ❌ | Enables the `geometry::boolean` module |
| `gpu` | ❌ | Enables `render::gpu_renderer::WGPURenderer` and pulls in optional dependency `wgpu` |
| `nurbs` / `polyline` / `ellipse` | ❌ | Enables corresponding intersection functions in `geometry::intersection` |
| `api` / `performance` / `constraint` | ❌ | Currently gate no code (corresponding modules always compile) |

Rely on the actual `#[cfg(feature = "...")]` in the source; see [Architecture §10](docs/ARCHITECTURE.md#10-feature-flag-gating).

---

## Error Handling Cheat Sheet

| Scenario | Type |
|----------|------|
| General computation, validation | `cadrs::error::{CadError, CadResult}` |
| Plugins and public API | `cadrs::api::error::{CADError, CADResult}` |
| I/O abstraction layer | `cadrs::io::Error` |
| Direct format functions | `Result<_, String>` (`io::dxf::export` returns `String` directly) |

Common constructors: `CadError::geometry(msg)`, `CadError::validation(msg)`, `CadError::layer(msg, "Walls")`, `CadError::snap(msg, "Endpoint")`.

---

## Known Limitations

- `Document::bounding_box` / `Entity::bounding_box` support only Point / Line / Circle.
- `UnifiedDataExchange` / `FormatRegistry` cannot currently dispatch by extension; use the direct functions or `ImporterRegistry` / `ExporterRegistry`.
- `DXFExporter` actually writes only lines, circles, arcs, polylines, and decomposed dimensions.
- Several legacy source files are uncompiled; see the [architecture source map](docs/ARCHITECTURE.md#11-source-map).
- `Cargo.toml` has `license = "Apache-2.0"` while `LICENSE` is MIT; `LICENSE` prevails.
