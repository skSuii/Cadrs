# Cadrs Architecture & Topology Diagrams

> This document is for Cadrs users and maintainers. It explains the SDK's layered structure, module dependencies, and key flows, with several Mermaid topology diagrams.
>
> **Language**: English · [简体中文](zh-CN/ARCHITECTURE.md) ｜ Related: [README](../README.md) · [API Reference](../API.md)

## Table of Contents

- [1. Design Overview](#1-design-overview)
- [2. Layered Architecture Topology](#2-layered-architecture-topology)
- [3. Module Dependency Topology](#3-module-dependency-topology)
- [4. Core Data Model Topology](#4-core-data-model-topology)
- [5. Entity Geometry Data Topology](#5-entity-geometry-data-topology)
- [6. Render Pipeline Topology](#6-render-pipeline-topology)
- [7. Data Exchange (I/O) Topology](#7-data-exchange-io-topology)
- [8. Command, Undo & Transaction Sequence](#8-command-undo--transaction-sequence)
- [9. Interaction Chain: Snap · Selection · Grip · Edit](#9-interaction-chain-snap--selection--grip--edit)
- [10. Feature Flag Gating](#10-feature-flag-gating)
- [11. Source Map](#11-source-map)
- [12. Extension Guide](#12-extension-guide)
- [13. Known Limitations & Caveats](#13-known-limitations--caveats)

---

## 1. Design Overview

Cadrs is a pure-Rust 2D CAD SDK; the crate name is `cadrs` and the package name is `Cadrs`. Its architecture follows these principles:

1. **Facade exports**: `src/lib.rs` only declares and re-exports top-level submodules, with no implementation; callers `use cadrs::<module>::...` as needed.
2. **Document-centric**: `data_structure::Document` is the aggregate root of the in-memory drawing model. Entities, layers, blocks, and block references are keyed by `ObjectId` (UUID) inside the document; other modules cooperate by reading/writing a `Document` or accepting its `Entity` / `ObjectId`.
3. **Geometry separated from documents**: primitives in `geometry` (`Point`, `Line`, `Circle`, etc.) describe shape only, without document attributes such as layer or visibility; those live on `data_structure::Entity`.
4. **Annotation data separated from display**: modules such as `dimension`, `geometric_tolerance`, and `welding_symbol` only organize annotation data; actual display is produced by decomposing into polylines via `render::tessellation` or `dimension::strokes` before rendering/exporting.
5. **Format implementations decoupled**: `io` abstracts formats behind the `Importer` / `Exporter` traits; each format offers both direct functions (e.g. `dxf::export`) and trait-implementing types (e.g. `DXFExporter`).
6. **Consistent units and angles**: lengths default to millimeters (document units); geometry and document-model angles are always radians; model space has y pointing up.

> In this document an arrow `A --> B` means "module A references module B". Dependencies were compiled from `use crate::...` and `super::super::...` references in source, excluding references inside `#[cfg(test)]` blocks. Rust allows intra-crate module cycles, so `crate::` links that appear only in doc comments do not represent compile-time dependencies.

## 2. Layered Architecture Topology

By responsibility the 36 public modules can be grouped into five layers (with shared error infrastructure `error` and base layer `math`). Upper layers depend on lower layers; `error` and `math` are infrastructure shared by all layers.

```mermaid
flowchart TB
    subgraph APP["Application & Extension"]
        API["api<br/>plugin framework · CADError"]
        CMD["command<br/>commands · registry · macros"]
        HIST["history<br/>undo/redo · transactions · snapshots"]
        PERF["performance<br/>object pool · parallel batching"]
    end

    subgraph INTERACT["Interaction & Editing"]
        SEL["selection<br/>selection set · filter"]
        SNAP["snap<br/>object snap · Osnap"]
        GRIP["grip_editor<br/>grip editing"]
        EDIT["edit<br/>move · rotate · mirror · array"]
        GRID["grid<br/>grid · ortho"]
        LAYER["layer<br/>layer manager · states · filters"]
        LTY["line_type<br/>linetypes · lineweights"]
        GROUP["group<br/>groups"]
    end

    subgraph ANNOT["Annotation Objects"]
        DIM["dimension<br/>dimensions"]
        TEXT["text<br/>text · MText · styles"]
        GT["geometric_tolerance<br/>GD&T"]
        HATCH["hatch<br/>hatch · gradient"]
        ML["multileader<br/>multileaders"]
        WS["welding_symbol<br/>welding symbols"]
        ST["surface_texture<br/>surface texture"]
        BA["block_attribute<br/>block attributes"]
        DB["dynamic_block<br/>dynamic blocks"]
        PARAM["parameter<br/>parameters & expressions"]
    end

    subgraph CORE["Core Model"]
        DS["data_structure<br/>Document · Entity · Layer · Block"]
        GEO["geometry<br/>point · line · circle · arc · ellipse · splines"]
        MATH["math<br/>Vector2 · Matrix3/4 · Transform2D"]
        CONSTRAINT["constraint<br/>geometric constraint solver"]
        SPATIAL["spatial<br/>R-Tree · quadtree · grid index"]
        MEAS["measurement<br/>distance · angle · area"]
    end

    subgraph EXCHANGE["Data Exchange & Presentation"]
        IO["io<br/>DXF · SVG · DWG · IGES · STEP · PDF · raster"]
        RENDER["render<br/>Viewport · Tessellation · backends"]
        LAYOUT["layout<br/>layout · plot"]
        SHEET["sheet_set<br/>sheet sets"]
        XREF["xref<br/>external references"]
        XDATA["xdata<br/>extended data"]
        OLE["ole<br/>OLE objects"]
    end

    ERR["error<br/>CadError · CadResult"]

    APP --> CORE
    APP --> INTERACT
    INTERACT --> CORE
    ANNOT --> CORE
    EXCHANGE --> CORE
    EXCHANGE --> ANNOT
    CORE --> MATH
    CORE --> ERR
```

### Layer Responsibilities

| Layer | Responsibility | Modules |
|-------|----------------|---------|
| Application & Extension | Application-facing entry points: plugin registration/execution, command dispatch, undo history, performance utilities | `api`, `command`, `history`, `performance` |
| Interaction & Editing | Turn user input into selection and document edits: selection, snapping, grips, transform tools, grid/ortho, layer management, linetypes, groups | `selection`, `snap`, `grip_editor`, `edit`, `grid`, `layer`, `line_type`, `group` |
| Annotation Objects | Standalone annotation/comment data models and generators, convertible to `Entity` or draw commands | `dimension`, `text`, `geometric_tolerance`, `hatch`, `multileader`, `welding_symbol`, `surface_texture`, `block_attribute`, `dynamic_block`, `parameter` |
| Core Model | Document model, geometric primitives and algorithms, math facilities, constraint solving, spatial indexing, measurement | `data_structure`, `geometry`, `math`, `constraint`, `spatial`, `measurement` |
| Data Exchange & Presentation | File I/O, rendering & tessellation, layouts/plotting, sheet sets, external references, extended data, OLE | `io`, `render`, `layout`, `sheet_set`, `xref`, `xdata`, `ole` |
| Infrastructure | Unified errors, validation and numeric helpers | `error` |

## 3. Module Dependency Topology

The diagram below is derived from actual source references and shows which top-level modules each module depends on. Lower means more fundamental; `math`, `error`, `line_type`, `performance`, `group`, `sheet_set`, `xdata` have no internal module dependencies.

```mermaid
flowchart TB
    subgraph BASE["Base layer (no internal module dependencies)"]
        math["math"]
        error["error"]
        line_type["line_type"]
        performance["performance"]
        group["group"]
        sheet_set["sheet_set"]
        xdata["xdata"]
    end

    subgraph CORE["Core model"]
        geometry["geometry"]
        data_structure["data_structure"]
    end

    subgraph SUPPORT["Solvers · indexes · interaction basics"]
        constraint["constraint"]
        spatial["spatial"]
        grid["grid"]
        selection["selection"]
        edit["edit"]
        grip_editor["grip_editor"]
        history["history"]
        snap["snap"]
    end

    subgraph OBJECTS["Annotations & domain objects"]
        text["text"]
        hatch["hatch"]
        layer["layer"]
        geometric_tolerance["geometric_tolerance"]
        dimension["dimension"]
        multileader["multileader"]
        parameter["parameter"]
        block_attribute["block_attribute"]
        dynamic_block["dynamic_block"]
        welding_symbol["welding_symbol"]
        surface_texture["surface_texture"]
        layout["layout"]
        xref["xref"]
        ole["ole"]
    end

    subgraph TOP["Render · I/O · Command · API"]
        render["render"]
        io["io"]
        measurement["measurement"]
        command["command"]
        api["api"]
    end

    geometry --> math
    data_structure --> geometry

    constraint --> geometry
    spatial --> geometry
    grid --> geometry
    selection --> data_structure
    selection --> geometry
    edit --> data_structure
    edit --> geometry
    edit --> math
    grip_editor --> data_structure
    grip_editor --> geometry
    history --> data_structure
    snap --> data_structure
    snap --> geometry
    snap --> render

    text --> data_structure
    text --> geometry
    hatch --> geometry
    layer --> hatch
    geometric_tolerance --> data_structure
    geometric_tolerance --> geometry
    dimension --> data_structure
    dimension --> geometry
    dimension --> geometric_tolerance
    multileader --> geometry
    multileader --> text
    parameter --> geometry
    parameter --> xdata
    block_attribute --> geometry
    block_attribute --> math
    block_attribute --> text
    dynamic_block --> geometry
    welding_symbol --> geometry
    surface_texture --> geometry
    layout --> geometry
    xref --> geometry
    ole --> geometry

    render --> data_structure
    render --> geometry
    render --> math
    render --> dimension
    io --> data_structure
    io --> geometry
    io --> render
    measurement --> data_structure
    measurement --> geometry
    measurement --> render
    command --> data_structure
    command --> error
    command --> geometry
    command --> math
    command --> render
    command --> selection
    api --> data_structure
    api --> selection
```

### Dependency Notes

- **`geometry` only depends on `math`**: geometric primitives are pure shape computations independent of the document model; `data_structure` in turn depends on `geometry` to hold geometric data.
- **`command` is the "heaviest" upper module**: it references `data_structure` (accessing the document through `CommandContext`), `selection` (current selection set), `render` (viewport type), `math` (UCS matrix), and `error`.
- **`render` depends on `dimension`**: `render::tessellation` reuses `dimension::strokes` vector stroke decomposition when tessellating `EntityGeometry::Dimension`.
- **`layer` depends on `hatch`**: only because `layer::Layer` reuses `hatch::hatch::Color` as its color type.
- **`snap` and `measurement` depend on `render`**: for line segment samples (`entity_segments_capped`) and bounding boxes.
- **`parameter` depends on `xdata`**: the parameter system reuses extended data to describe extra information.
- **No cyclic dependencies** (the module-level dependency graph above is a DAG); layers can be tested and evolved independently bottom-up.

## 4. Core Data Model Topology

The `data_structure` module defines the document object model. `Document` owns four tables keyed by `ObjectId` and establishes weak references via `layer_id` / `block_id`.

```mermaid
classDiagram
    direction LR

    class Document {
        +ObjectId id
        +String name
        +String version
        +Units units
        +SpaceType active_space
        +HashMap~ObjectId, Entity~ entities
        +HashMap~ObjectId, Layer~ layers
        +HashMap~ObjectId, Block~ blocks
        +HashMap~ObjectId, BlockReference~ block_references
        +new(name: String) Document
        +add_entity(entity: Entity) ObjectId
        +get_entity(id: &ObjectId) Option~&Entity~
        +remove_entity(id: &ObjectId) bool
        +add_layer(layer: Layer) ObjectId
        +add_block(block: Block) ObjectId
        +add_block_reference(block_ref: BlockReference) ObjectId
        +model_space() &ObjectId
        +paper_space() &ObjectId
        +bounding_box() Option~(Point, Point)~
    }

    class ObjectId {
        <<UUID 128-bit>>
        +new() ObjectId
        +nil() ObjectId
        +null() ObjectId
        +as_uuid() &Uuid
        +get_id() u64
    }

    class Entity {
        +ObjectId id
        +EntityType entity_type
        +ObjectId layer_id
        +Visibility visibility
        +Transform transform
        +HashMap~String, String~ properties
        +EntityGeometry geometry
        +new(entity_type, geometry) Entity
        +geometry() &EntityGeometry
        +geometry_mut() &mut EntityGeometry
        +set_layer_id(layer_id)
        +bounding_box() Option~(Point, Point)~
    }

    class EntityGeometry {
        <<enum>>
        Point
        Line
        Circle
        Arc
        Ellipse
        Polyline
        BSpline
        NURBS
        Text
        Dimension
        BlockRef
        Hatch
        Solid
    }

    class Layer {
        +ObjectId id
        +String name
        +String description
        +Color color
        +f64 line_weight
        +LayerVisibility visibility
        +new(name: String) Layer
        +set_color(color)
        +set_visibility(visibility)
        +is_visible() bool
    }

    class Block {
        +ObjectId id
        +String name
        +Vec~Entity~ entities
        +Point origin
        +String description
        +new(name: String) Block
        +add_entity(entity: Entity)
    }

    class BlockReference {
        +ObjectId id
        +ObjectId block_id
        +Point insertion_point
        +Vector2 scale
        +f64 rotation
        +new(block_id: ObjectId, insertion_point: Point) BlockReference
    }

    Document "1" *-- "0..*" Entity : entities
    Document "1" *-- "0..*" Layer : layers
    Document "1" *-- "0..*" Block : blocks
    Document "1" *-- "0..*" BlockReference : block_references
    Entity "1" *-- "1" EntityGeometry : geometry
    Entity --> ObjectId : id
    Entity ..> Layer : layer_id
    Block "1" *-- "0..*" Entity : entities
    BlockReference ..> Block : block_id
    Layer --> ObjectId : id
    Block --> ObjectId : id
    BlockReference --> ObjectId : id
```

### Model Semantics

- **`Document::new(name)`** pre-creates the layers `"ModelSpace"` and `"PaperSpace"`, and the `ObjectId`s returned by `model_space()` / `paper_space()` equal those layers' ids. The default unit is `Units::Millimeters` and the active space is `SpaceType::ModelSpace`.
- **Entity ownership**: `Entity::new` sets `layer_id` to `ObjectId::nil()` (unassigned); call `set_layer_id` to bind it to a layer. Deleting a layer does not migrate its entities automatically.
- **Mutation semantics**: `add_entity` / `add_layer` / `add_block` / `add_block_reference` insert into hash maps keyed by the object's own id, so **an existing id is overwritten**; they return `ObjectId` directly (not `Result`).
- **Blocks and block references**: `Block` stores its entity set and insertion base point in its own coordinate system; `BlockReference` stores only `block_id`, insertion point, scale, and rotation, without copying the block's entities.
- **`Units` and `SpaceType`** are enums in `data_structure::document`; common types are re-exported at the `data_structure` root (`Document`, `Entity`, `EntityGeometry`, `EntityType`, `Layer`, `Block`, `BlockReference`, `ObjectId`, etc.).

## 5. Entity Geometry Data Topology

`Entity` = common attributes + `EntityGeometry`. `EntityType` is a quick classification tag; the `make_*` factory functions keep `EntityType` and the `EntityGeometry` variant consistent.

```mermaid
flowchart LR
    E["Entity"]
    E --> ID["id: ObjectId"]
    E --> TY["entity_type: EntityType"]
    E --> LY["layer_id: ObjectId"]
    E --> VIS["visibility: Visibility<br/>Visible / Hidden / Frozen / Locked"]
    E --> TR["transform: Transform<br/>translation · rotation · scale"]
    E --> PR["properties: HashMap&lt;String, String&gt;"]
    E --> GEO["geometry: EntityGeometry"]

    GEO --> G1["Geometric primitives<br/>Point · Line · Circle · Arc · Ellipse<br/>Polyline · BSpline · NURBS"]
    GEO --> G2["Text & dimension variants<br/>Text { content, position, height, ... }<br/>Dimension { dim_type, measurement, ... }"]
    GEO --> G3["Composite object variants<br/>BlockRef { block_name, position, scale_*, ... }<br/>Hatch { pattern_name, fill_color, boundary_paths, ... }<br/>Solid { points: [Point; 4], color }"]

    G1 --> F["make_point / make_line / make_circle / make_arc<br/>make_ellipse / make_polyline / make_spline / make_hatch"]
    F --> E
```

| `EntityType` | Corresponding `EntityGeometry` variant | Factory function |
|--------------|-----------------------------------------|------------------|
| `Point` | `Point(Point)` | `make_point` |
| `Line` | `Line(Line)` | `make_line` |
| `Circle` | `Circle(Circle)` | `make_circle` |
| `Arc` | `Arc(Arc)` | `make_arc` |
| `Ellipse` | `Ellipse(Ellipse)` | `make_ellipse` |
| `Polyline` | `Polyline(Polyline)` | `make_polyline` |
| `BSpline` | `BSpline(BSpline)` | `make_spline` |
| `NURBS` | `NURBS(NURBS)` | `make_entity(EntityGeometry::NURBS(..))` |
| `Solid` | `Solid { points, color }` | `make_solid` |
| `Hatch` | `Hatch { .. }` | `make_hatch` |
| `Text` | `Text { .. }` | `make_entity(EntityGeometry::Text { .. })` |
| `Dimension` | `Dimension { .. }` | `Entity::from(dimension)` or `make_entity(..)` |
| `BlockRef` | `BlockRef { .. }` | `make_entity(EntityGeometry::BlockRef { .. })` |
| `Image` | *currently no corresponding `EntityGeometry` variant* | — |

> `Entity::bounding_box()` currently returns a bounding box only for `Point`, `Line`, and `Circle`; other geometries return `None`. For full extents use `render::tessellation::document_bbox` or `render::tessellation::entity_polylines`.

## 6. Render Pipeline Topology

The `render` module exposes two parallel interfaces:

- **`Renderer` trait** (`render::renderer`): `initialize → clear → draw_* → present`, implemented by `render::svg_renderer::SVGRendererImpl`, producing SVG text.
- **`RenderBackend` trait** (`render::render_backend`): backend-oriented initialization, sizing, clear, framebuffer/present, and capability description, implemented by `SoftwareRenderer`, `SVGRenderer`, and platform backend skeletons; the `gpu` feature provides `WGPURenderer`.

```mermaid
flowchart TB
    DOC["Document"]

    subgraph RENDER["render module"]
        direction TB
        VP["viewport::Viewport<br/>world_to_screen / screen_to_world<br/>pan / zoom_at / zoom_extents"]
        TESS["tessellation<br/>entity_polylines / entity_fills<br/>geometry_polylines / document_bbox"]
        RM["renderer<br/>RenderStyle · LinePattern<br/>RenderQueue · RenderBuffer"]
        RT["Renderer trait<br/>initialize · clear · draw_* · present"]
        RBT["RenderBackend trait<br/>BackendCapabilities · BackendType"]
        SVGIMPL["svg_renderer::SVGRendererImpl<br/>implements Renderer"]
        SW["software_renderer::SoftwareRenderer<br/>implements RenderBackend · CPU framebuffer"]
        SVGB["software_renderer::SVGRenderer<br/>implements RenderBackend · SVG text"]
        RB2["render_backend platform backends<br/>GPURenderer / Direct2DRenderer / D3D11Renderer<br/>MetalRenderer / OpenGLRenderer / VulkanRenderer / WebGLRenderer"]
        GPU["gpu_renderer::WGPURenderer<br/>#[cfg(feature = gpu)]"]
    end

    subgraph IO["io module"]
        SVGEXP["svg::export / SVGExporter"]
        RASTER["raster::export<br/>PNG · BMP · JPEG · WebP"]
        DXFEXP["dxf::export / DXFExporter"]
    end

    DOC --> TESS
    DOC --> RM
    VP --> RM
    VP --> TESS
    TESS --> SVGEXP
    TESS --> RASTER
    TESS --> DXFEXP
    RM --> RT
    RT --> SVGIMPL
    RM --> RBT
    RBT --> SW
    RBT --> SVGB
    RBT --> RB2
    RBT --> GPU
    SW --> BUF["RenderBuffer (0x00RRGGBB pixels)"]
    SVGIMPL --> SVGTXT["SVG string (get_svg_content)"]
    SVGB --> SVGTXT
```

### Typical Render Flow

1. **Prepare viewport**: `Viewport::new()` creates a default 800×600 viewport with zoom 1.0; adjust the visible world region via `set_view(x, y, width, height)`, `pan(dx, dy)`, `zoom_at(factor, cx, cy)`, or `zoom_extents(rect)`.
2. **Tessellate**: for each `Entity`, call `tessellation::entity_polylines(&entity)` to obtain polyline vertices (`Vec<(Vec<Point>, bool)>`, where the boolean marks closure) and `entity_fills(&entity)` for fill polygons; use `document_bbox(&doc)` for document extents.
3. **Transform coordinates**: `Viewport::world_to_screen(x, y)` maps world coordinates (y up) to screen pixels (y down); `screen_to_world` is used for picking.
4. **Draw**:
   - With the `Renderer` interface, create `SVGRendererImpl::new(w, h)`, call `draw_line` / `draw_circle` / `draw_arc` / `draw_polyline` / `draw_text` etc., then retrieve the complete SVG with `get_svg_content()`.
   - With the `RenderBackend` interface, choose `SoftwareRenderer::with_size(w, h)` or `SVGRenderer::with_size(w, h)`, call `initialize`, `clear`, `present` in order, and read the software backend's `RenderBuffer` via `get_framebuffer()`.
5. **Export**: `io::svg::export(&doc)` and `io::raster::export(&doc, RasterFormat::Png)` internally reuse the same `render::tessellation` results, so dimensions and fills look consistent across all output formats.

> Note: `render::SoftwareRenderer` vs `render::render_backend::SoftwareRenderer`, and `render::SVGRenderer` (present separately in `software_renderer` and `render_backend`), are distinct same-named types; `render::SVGRenderer` is also not the same type as `render::svg_renderer::SVGRendererImpl`. Verify `use` paths before use.

### Display list, live preview and parallelism

- **Frame pipeline (`render::frame`)**: `build_frame(&doc, &FrameOptions)` produces a retained `Frame` (screen-space `Stroke` / `Fill` / `Marker` primitives in paint order). `build_frame_with_bbox(&doc, &opts, Some((min, max)))` reuses a precomputed `document_bbox` (the CLI `render` / `frame` paths, `cadrs::preview` and `io::raster::export_with` do this to skip a second traversal).
- **Rasterizer (`io::raster`)**: `rasterize_frame_rgb(&frame, &RasterOptions)` returns raw RGB pixels `(Vec<u8>, w, h)`; `rasterize_frame` encodes them to PNG / JPEG / WebP / BMP. Strokes are rasterized as per-segment capsule bands (row- or column-wise span intervals, O(length × width) instead of O(bbox area)), fills use even-odd scan conversion including holes.
- **Live preview API (`cadrs::preview`, library only)**: there is no CLI command for live preview. `render_ansi(&file, cols, rows, &PreviewOptions)` returns one ANSI frame, `render_svg(&file, width, height, &PreviewOptions)` returns a vector SVG string, `live_viewer_html` / `write_live_viewer_html` build the auto-refreshing `.html` viewer page and `open_in_browser` launches the system default browser. `LiveSvgWatcher::poll` checks the drawing file fingerprint (mtime + length), re-opens and re-renders on change, atomically writes the SVG (`.tmp` → rename) and generates the same-named `.html` viewer on first success (timer refresh of the SVG; zoom / pan / reset); `LiveSvgWatcher::run` is the blocking loop with deduplicated errors. `LiveFrame` reports `drawing_path`, `svg_path`, `html_path`, `width`, `height`, `entities`, `svg_bytes`, `render_ms`, `html_written`, `frame_index`.
- **Terminal encoding (`render::terminal`)**: the low-level encoder behind `cadrs::preview::render_ansi`. `frame_to_ansi(&frame, &TerminalOptions)` rasterizes to `cols × (rows × 2)` pixels and encodes each character cell as `▀` (foreground = upper pixel, background = lower pixel) with 24-bit SGR colors, or 256-color SGR when `truecolor = false`; `render_to_ansi(&doc, &FrameOptions, &TerminalOptions)` wraps `build_frame`; `rgb_to_ansi` encodes an existing RGB buffer.
- **Parallel execution (`performance::parallel`)**: `ParallelBatcher` runs ordered chunks on `std::thread::scope` workers (dynamic work-stealing via an `AtomicUsize` cursor); `num_threads()` honours `CADRS_THREADS` (`1` = sequential). Parallel call sites: `build_frame` per-entity primitive extraction (≥ 48 entities), `document_bbox` chunk merge (≥ 64 entities), `rasterize_frame_rgb` horizontal strips (≥ 120 000 supersampled pixels and ≥ 8 primitives) plus per-output-row downsampling (≥ 100 000 output pixels). Every parallel path writes disjoint rows/slots and merges in input order, so results are bit-identical to single-threaded runs (unit-tested on raster buffers and PNGs).
- **Lazy history persistence (`app::state::SnapshotStack`)**: `cli.undo` / `cli.redo` entries loaded from disk are kept as raw JSON (`RawValue`) with only the `label` extracted, and are hydrated when undo/redo actually needs them; `DrawingFile::save` freezes in-memory snapshots to compact raw JSON and streams the file through a `BufWriter` + temp-file rename.

## 7. Data Exchange (I/O) Topology

The `io` module has three layers: **direct format functions** (fastest; return `Result<_, String>` or `String`), **format-specific types** (implementing `Importer` / `Exporter`), and **registry dispatch**.

```mermaid
flowchart LR
    subgraph IMPORT["Import paths"]
        F1["File / bytes"] --> IR["ImporterRegistry::new()<br/>built-in DXF · SVG · DWG · IGES · STEP"]
        F1 --> GI["importer_impl::get_importer(ext)"]
        F1 --> UDE_IN["UnifiedDataExchange::import_file"]
        IR --> IMPL["Importer trait<br/>can_import · import_from_file · import_from_bytes"]
        GI --> IMPL
        UDE_IN -. "FormatRegistry is currently keyed by 'unknown'<br/>cannot dispatch by extension yet" .-> IMPL
        IMPL --> DOC1["Document"]
    end

    subgraph EXPORT["Export paths"]
        DOC2["Document"] --> ER["ExporterRegistry::new()<br/>built-in DXF · SVG · JSON"]
        DOC2 --> GE["exporter_impl::get_exporter(ext)"]
        DOC2 --> DIRECT["direct format functions<br/>dxf::export · svg::export · eps::export<br/>pdf::export · wmf::export · raster::export"]
        DOC2 --> SPECIAL["dedicated exporters<br/>IGESExporter · STEPExporter<br/>DXFExporter · SVGExporter · JSONExporter"]
        ER --> EXPL["Exporter trait<br/>can_export · export_to_file · export_to_bytes"]
        GE --> EXPL
        EXPL --> OUT["File / bytes"]
        DIRECT --> OUT
        SPECIAL --> OUT
    end
```

### Format Support Matrix

| Format | Extension | Import | Export | Import implementation | Export implementation |
|--------|-----------|:------:|:------:|-----------------------|----------------------|
| DXF (ASCII) | `dxf` | ✅ | ✅ | `dxf::import`, `DXFImporter` | `dxf::export`, `DXFExporter` (R12/R2000/R2018) |
| SVG | `svg` | ✅ | ✅ | `svg::import`, `SVGImporter` | `svg::export`, `SVGExporter`, `SVGRendererImpl` |
| DWG (binary) | `dwg` | ✅ | ❌ | `DWGImporter` | — |
| IGES | `iges`, `igs` | ✅ | ✅ | `IGESImporter` | `IGESExporter` |
| STEP | `step`, `stp` | ✅ | ✅ | `STEPImporter` | `STEPExporter` |
| EPS | `eps` | ❌ | ✅ | — | `eps::export` |
| PDF | `pdf` | ❌ | ✅ | — | `pdf::export` |
| WMF | `wmf` | ❌ | ✅ | — | `wmf::export` |
| PNG / BMP / JPEG / WebP | — | ❌ | ✅ | — | `raster::export(doc, RasterFormat)` |
| JSON | `json` | ❌ | ✅ | — | `JSONExporter` |

### Implementation Details

- `DXFExporter` concatenates ASCII DXF text directly, writing `HEADER` / `CLASSES` / `BLOCKS` / `ENTITIES` / `OBJECTS` sections in order. It currently outputs lines, circles, arcs, polylines, and tessellated dimension polylines; other entity types are skipped.
- `io::SUPPORTED_FORMATS` is a declarative list (DXF/SVG/JSON/DWG/IGES/STEP/OBJ/FBX and versions) **for display and selection only**; it does not imply that the corresponding importer/exporter is registered.
- `ImporterRegistry::new()` and `ExporterRegistry::new()` pre-register the available implementations, so `import_from_file` / `export_to_file` / `export_to_bytes` work directly.
- `UnifiedDataExchange` is a forward-looking unified entry point: after `new()` you must call `register_importer` / `register_exporter`, but the current `FormatRegistry` always uses the placeholder key `"unknown"`, so a second registration conflicts and `get_importer("dxf")` cannot find registered implementations. Until this is fixed, use the direct functions or `ImporterRegistry` / `ExporterRegistry`.

## 8. Command, Undo & Transaction Sequence

The `command` module provides the `Command` trait, `CommandRegistry`, `CommandManager`, and `CommandHistory`; the `history` module provides the standalone `HistoryManager`, `DocumentHistoryManager`, and `OpHistory`. `CommandManager` does not record history automatically; undo information is recorded by command implementations or the application.

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Mgr as CommandManager
    participant Reg as CommandRegistry
    participant Cmd as Command impl
    participant Ctx as CommandContext
    participant Doc as Document
    participant Hist as HistoryManager / CommandHistory

    User->>Mgr: execute_command("move", &mut ctx)
    Mgr->>Reg: get("move")
    Reg-->>Mgr: &dyn Command
    Mgr->>Mgr: current_command = cmd.clone_command()
    Mgr->>Cmd: execute(&mut ctx)
    Cmd->>Ctx: get_document_mut()
    Ctx-->>Cmd: Option<&mut Document>
    Cmd->>Doc: add_entity / get_entity_mut / remove_entity
    Cmd-->>Mgr: CommandResult
    alt Result is Success and macro recording is active
        Mgr->>Mgr: macro_commands.push(current.clone_command())
    end
    Mgr-->>User: CommandResult
    User->>Hist: record(HistoryAction)
    User->>Hist: undo() / redo()
    Hist-->>User: Option<&HistoryAction>
    Note over Cmd,Hist: Multi-step command: start_command → continue_command(input) → end_command
```

### Key Points

- **Command names are case-insensitive**: `CommandRegistry` lowercases names on register, lookup, and unregister; `register_with_alias` also creates an alias.
- **The `Command` trait requires**: `name`, `description`, `execute`, `undo`, `preview`, `requires_selection`, `get_required_entity_types`, `is_undoable`, plus `CommandClone::clone_command` for cloning; `receive_input` has a default implementation (returns `Failed("command does not accept interactive input")`) and can be overridden by interactive commands.
- **`CommandContext`** provides `document: Option<&mut Document>`, `active_layer` (defaults to `"0"`), `current_ucs: Matrix4`, `selection_set: selection::SelectionSet`, `active_block` (defaults to `"ModelSpace"`), `viewport`, `current_point`, and a temporary `user_data` map.
- **Multi-step command lifecycle**: `start_command(name)` → `continue_command(input)` (forwarded to the current command's `receive_input`) → `end_command()`; `push_command` / `pop_command` maintain the command stack; `start_macro_recording` / `stop_macro_recording` record successfully executed commands.
- **History**: `HistoryManager::new(max_actions)` starts recording by default; `record(HistoryAction::new(action_type, entity_ids, description))`; `begin_transaction` / `commit_transaction` / `rollback_transaction` merge operations within a transaction into one step; `undo` / `redo` / `undo_n` / `redo_n`; `mark_saved` / `is_saved` track the save point.

## 9. Interaction Chain: Snap · Selection · Grip · Edit

```mermaid
flowchart LR
    CURSOR["Mouse position<br/>Point (world coordinates)"] --> SNAP["snap::SnapManager::snap_point()"]
    SNAP --> SNAP_OUT["Option&lt;Snapshot&gt;<br/>point · snap_type · entity_id"]
    SNAP --> OSNAP["snap::osnap::OsnapTracker<br/>snap markers / tooltips"]
    SNAP --> INFO["snap::candidates<br/>snap_candidates · intersection_candidates"]
    SEL["selection::SelectionManager<br/>SelectionMode · SelectionFilter"] --> SEL_OUT["selected ObjectId list"]
    GRIP["grip_editor::GripEditor<br/>find_grip_at_point · drag_to · end_drag"] --> GRIP_OUT["grip position changes"]
    EDIT["edit::TransformTool<br/>MoveTool · RotateTool · ScaleTool · MirrorTool · ArrayTool"] --> EDIT_OUT["transform_entity(&Entity) -> Entity"]
    SEL_OUT --> EDIT
    GRIP_OUT --> EDIT
    SNAP_OUT --> EDIT
    EDIT_OUT --> DOC["Document"]
    GRID["grid::Grid / Ortho<br/>snap_to_grid · constrain"] --> EDIT
```

### Key Points

- **Two selection types**: `selection::SelectionSet` keeps selection order in a `Vec<ObjectId>` and tracks `SelectionMode`; `data_structure::SelectionSet` is an older `HashSet<ObjectId>` named selection set. `CommandContext.selection_set` uses `selection::SelectionSet`.
- **`SnapManager` defaults**: endpoint, midpoint, center, and intersection snaps enabled; snap radius `10.0`; grid snapping enabled by default (`snap_increment = 1.0`). To snap only to entity feature points, call `enable_grid_snapping(false)` first.
- **`edit` offers two API levels**: stateful tools `MoveTool` / `RotateTool` / `ScaleTool` / `MirrorTool` / `ArrayTool` (producing a new entity via `transform_entity(&entity)`), and free functions `edit::{rotate_about, scale_about, transform_entity, mirror_entity}`.
- **Division of labor between grid and object snap**: `grid` handles regular grid points and ortho constraints; `snap` handles entity feature points (endpoint, midpoint, center, quadrant, perpendicular, tangent, nearest, etc.).

## 10. Feature Flag Gating

`Cargo.toml` defines 13 features, but in the current version only the following places actually participate in `#[cfg(feature = ...)]` conditional compilation:

```mermaid
flowchart LR
    subgraph FEATURES["Cargo Features"]
        f_gpu["gpu"]
        f_bool["boolean"]
        f_io["io"]
        f_nurbs["nurbs"]
        f_poly["polyline"]
        f_ell["ellipse"]
        f_other["geometry · math · data_structure · render<br/>api · performance · constraint"]
    end

    f_gpu --> g1["render::gpu_renderer::WGPURenderer<br/>(and pulls in optional dependency wgpu)"]
    f_bool --> g2["geometry::boolean module<br/>BooleanEngine · point_in_polygon, etc."]
    f_io --> g3["error.rs: From conversion from quick_xml::Error to CadError"]
    f_nurbs --> g4["geometry::intersection::intersect_nurbs_*"]
    f_poly --> g5["geometry::intersection::intersect_polyline_*"]
    f_ell --> g6["geometry::intersection::intersect_arc_ellipse · intersect_ellipse_ellipse"]
    f_other -. "currently gates no code<br/>corresponding modules compile regardless" .-> g7["modules available as usual"]
```

- `default = ["geometry", "math", "data_structure", "io", "render"]`.
- Even with `default-features = false`, modules such as `api`, `performance`, `command`, `constraint`, `selection` are still compiled; rely on the diagram above when planning trimming.
- With `boolean` disabled, code in `geometry::intersection` that depends on the boolean engine is unavailable, and the `geometry::boolean` module does not exist.

## 11. Source Map

Not every `.rs` file under `src/` is compiled: only files declared with `mod xxx;` by `lib.rs` or a parent `mod.rs` belong to the crate. The table below lists legacy files **not declared by any module and not compiled**; editing or referencing them does not affect build artifacts:

| Uncompiled file | Notes / Current implementation |
|-----------------|--------------------------------|
| `src/mod.rs` | Early aggregate entry point (with `initialize` / `get_config` / `shutdown`, etc.); the current entry is `src/lib.rs` |
| `src/api/cad_api.rs` | Early `CADAPI` high-level wrapper (`api/mod.rs` comments state it is not public API); current public API is `api::plugin` and the modules |
| `src/data_structure/command_manager.rs` | Early document command manager; the current command system is the `command` module |
| `src/data_structure/event_system.rs` | Early event bus (`EventBus` / `EventEmitter`); no event system is exported currently |
| `src/data_structure/Visibility.rs` | Early split copy of `entity.rs`; current type definitions live in `src/data_structure/entity.rs` |
| `src/dimension/dimensions.rs` | Early dimension aggregate file; currently split into `linear` / `angular` / `radial` / `ordinate` / `leader` / `strokes` |
| `src/dimension/ordinate_dimension.rs` | Early ordinate dimension copy; current implementation is `src/dimension/ordinate.rs` |
| `src/geometry/advanced_ops.rs` | Early advanced operations (offset, chamfer, fillet, sweep, loft, etc.); not compiled |
| `src/geometry/analysis.rs` | Early curve analysis (curvature, Frenet frame, etc.); not compiled |
| `src/geometry/polyline.rs` | Early polyline; current `geometry::Polyline` comes from `src/geometry/extended_geometry.rs` |
| `src/geometry/spatial_index.rs` | Early geometry spatial index; current spatial index is the `spatial` module |
| `src/math/vector3.rs` | Early 3D vector; `math` currently exports only `Vector2`, `Matrix3`, `Matrix4`, `Transform2D` |
| `src/constraint/constraint_solver.rs` | Early constraint solver (`ConstraintSolver`); current public implementation is `GeometricSolver` in `src/constraint.rs` |
| `src/geometric_tolerance/geometric_tolerance.rs` | Early geometric tolerance copy; current implementation is `src/geometric_tolerance.rs` |

### Compiled Module Files

| Module | Source files |
|--------|--------------|
| `lib.rs` | `src/lib.rs` |
| `error` | `src/error.rs` |
| Top-level single-file modules | `src/block_attribute.rs`, `src/constraint.rs`, `src/dynamic_block.rs`, `src/geometric_tolerance.rs`, `src/grip_editor.rs`, `src/group.rs`, `src/layout.rs`, `src/line_type.rs`, `src/measurement.rs`, `src/multileader.rs`, `src/ole.rs`, `src/parameter.rs`, `src/sheet_set.rs`, `src/surface_texture.rs`, `src/welding_symbol.rs`, `src/xdata.rs`, `src/xref.rs` |
| `api` | `api/mod.rs`, `api/error.rs`, `api/plugin.rs` |
| `command` | `command/mod.rs`, `command/command.rs`, `command/command_history.rs`, `command/command_manager.rs` |
| `data_structure` | `data_structure/mod.rs`, `document.rs`, `entity.rs`, `entity_factory.rs`, `layer.rs`, `block.rs`, `block_reference.rs`, `selection.rs`, `entity_id.rs` |
| `dimension` | `dimension/mod.rs`, `linear.rs`, `angular.rs`, `radial.rs`, `ordinate.rs`, `leader.rs`, `strokes.rs` |
| `edit` | `edit/mod.rs`, `grip.rs`, `transformation.rs`, `entity_transform.rs` |
| `geometry` | `geometry/mod.rs`, `point.rs`, `line.rs`, `circle.rs`, `arc.rs`, `ellipse.rs`, `curve.rs`, `algorithms.rs`, `intersection.rs`, `boolean.rs` (`boolean` feature), `extended_geometry.rs`, `bspline.rs`, `nurbs.rs` |
| `grid` / `hatch` / `history` / `layer` | Each directory's `mod.rs` and implementation files |
| `io` | `io/mod.rs`, `io.rs`, `dxf.rs`, `svg.rs`, `eps.rs`, `pdf.rs`, `wmf.rs`, `raster.rs`, `dwg.rs`, `iges.rs`, `step.rs`, `iges_exporter.rs`, `step_exporter.rs`, `importer.rs`, `importer_impl.rs`, `exporter.rs`, `exporter_impl.rs` |
| `math` | `math/mod.rs`, `vector.rs`, `matrix.rs`, `matrix4.rs`, `transformation.rs` |
| `performance` | `performance/mod.rs`, `memory.rs`, `parallel.rs` |
| `render` | `render/mod.rs`, `viewport.rs`, `renderer.rs`, `software_renderer.rs`, `svg_renderer.rs`, `render_backend.rs`, `tessellation.rs`, `frame.rs`, `terminal.rs`, `gpu_renderer.rs` (`gpu` feature) |
| `selection` / `snap` / `spatial` / `text` | Each directory's `mod.rs` and implementation files |

## 12. Extension Guide

### Adding an Entity Geometry Type

1. Add a variant to `EntityGeometry` (and `EntityType` if needed) in `data_structure/entity.rs`, and add matching branches to `bounding_box`, `get_position`, etc.
2. Add a `make_xxx` factory in `data_structure/entity_factory.rs`, keeping `EntityType` and `EntityGeometry` in one-to-one correspondence.
3. Add tessellation logic in `render/tessellation.rs` (`geometry_polylines` / `geometry_fills`) so rendering, picking, and DXF/SVG/raster export support it automatically.
4. Add snap feature points as needed in `SnapCalculatorImpl` in `snap/snap_point.rs`.
5. Add read/write logic in the `io` format implementations and update the [API reference](../API.md) and this document.

### Adding a Command

Implement both `CommandClone` and `Command`, then call `CommandManager::register_command(cmd)` or `CommandRegistry::register_with_alias(cmd, "alias")`; a generic command can be built with `CommandBuilder` (see `command::command`).

### Adding an Import/Export Format

1. Add a format module under `io/`, providing `import` / `export` functions or structs and implementing `io::Importer` / `io::Exporter`.
2. Declare and `pub use` the new module in `io/mod.rs`.
3. Register it in `io/importer_impl.rs` (`ImporterRegistry::register_all` and `get_importer`) or `io/exporter_impl.rs` (`ExporterRegistry::register_all` and `get_exporter`).
4. Update `io::SUPPORTED_FORMATS` and the format matrix in the documentation.

### Adding a Render Backend

- To output per-primitive instructions, implement `render::Renderer` (see `SVGRendererImpl` in `svg_renderer.rs`).
- To output framebuffers/textures, implement `render::RenderBackend` (see `SoftwareRenderer` in `software_renderer.rs`) and register the type in `BackendType` in `render_backend.rs`.

### Adding an Annotation Type

Provide construction and `decompose` logic in `dimension/strokes.rs`, returning `Entity` (`EntityType::Dimension`) so it automatically gains tessellation, bounding boxes, and export in all formats. Standalone annotation types can follow the pure-data-model + `Display` design of `geometric_tolerance.rs` and `welding_symbol.rs`.

## 13. Known Limitations & Caveats

| Topic | Notes |
|-------|-------|
| Feature flags | Most modules always compile; see [Section 10](#10-feature-flag-gating) |
| `FormatRegistry` / `UnifiedDataExchange` | Registration key is currently hard-coded to `"unknown"`, so dispatch by extension does not work; use direct functions or `ImporterRegistry` / `ExporterRegistry` |
| `EntityGeometry::Image` | `EntityType::Image` exists but has no corresponding geometry variant |
| Bounding boxes | `Entity::bounding_box` supports only Point/Line/Circle; `Document::bounding_box` likewise sums only these three |
| DXF export scope | Only lines, circles, arcs, polylines, and decomposed dimensions are actually written; other entities are skipped |
| Duplicate type names | `data_structure::Layer` vs `layer::Layer`, `data_structure::SelectionSet` vs `selection::SelectionSet`, `data_structure::TextStyle` vs `text::TextStyle`, `render::SoftwareRenderer` vs `render::render_backend::SoftwareRenderer`, etc. |
| Angle units | Geometry/document model use radians; `Renderer` drawing methods use degrees; `welding_symbol` stores angles as-is |
| Uncompiled legacy files | See [Section 11](#11-source-map); do not write new code against them |
| License metadata | `Cargo.toml` has `license = "Apache-2.0"` while `LICENSE` is MIT; `LICENSE` prevails |
