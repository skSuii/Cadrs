# Cadrs 架构与拓扑图

> 本文档面向 Cadrs 的使用者与维护者，说明 SDK 的分层结构、模块依赖关系与关键流程，并给出多张 Mermaid 拓扑图。
>
> **语言**：[English](../ARCHITECTURE.md) · 简体中文 ｜ 相关文档：[中文 README](../../README.zh-CN.md) · [中文 API 参考](API.md)

## 目录

- [1. 设计概览](#1-设计概览)
- [2. 分层架构拓扑图](#2-分层架构拓扑图)
- [3. 模块依赖拓扑图](#3-模块依赖拓扑图)
- [4. 核心数据模型拓扑](#4-核心数据模型拓扑)
- [5. 实体几何数据拓扑](#5-实体几何数据拓扑)
- [6. 渲染管线拓扑](#6-渲染管线拓扑)
- [7. 数据交换（I/O）拓扑](#7-数据交换io拓扑)
- [8. 命令、撤销与事务时序](#8-命令撤销与事务时序)
- [9. 交互链路拓扑：捕捉 · 选择 · 夹点 · 编辑](#9-交互链路拓扑捕捉--选择--夹点--编辑)
- [10. 特性开关门控](#10-特性开关门控)
- [11. 源码地图](#11-源码地图)
- [12. 扩展指南](#12-扩展指南)
- [13. 已知限制与注意事项](#13-已知限制与注意事项)

---

## 1. 设计概览

Cadrs 是一个纯 Rust 的二维 CAD SDK，crate 名为 `cadrs`，包名为 `Cadrs`。其架构遵循以下原则：

1. **门面导出**：`src/lib.rs` 只声明并再导出一级子模块，不包含实现；调用者按需 `use cadrs::<module>::...`。
2. **文档为中心**：`data_structure::Document` 是图纸内存模型的聚合根，实体、图层、块、块参照都以 `ObjectId`（UUID）为键存放在文档中；其他模块通过读写 `Document` 或接受其 `Entity`/`ObjectId` 协同工作。
3. **几何与文档分离**：`geometry` 中的图元（`Point`、`Line`、`Circle` 等）只描述形状，不携带图层、可见性等文档属性；这些属性位于 `data_structure::Entity`。
4. **标注数据与显示分离**：`dimension`、`geometric_tolerance`、`welding_symbol` 等模块只组织标注数据；真正的显示由 `render::tessellation` 或 `dimension::strokes` 分解为折线后交给渲染/导出。
5. **格式实现解耦**：`io` 通过 `Importer` / `Exporter` trait 抽象格式；每种格式既提供直接函数（如 `dxf::export`），也提供实现 trait 的类型（如 `DXFExporter`）。
6. **单位与角度约定统一**：长度默认毫米（文档单位），库内几何与文档模型的角度一律使用弧度，模型空间 y 轴向上。

> 本文中的依赖箭头 `A --> B` 表示"模块 A 引用模块 B"。依赖关系由源码中的 `use crate::...` 及 `super::super::...` 引用整理而来，`#[cfg(test)]` 测试块内的引用不计入。Rust 允许同一 crate 内模块互相引用，因此注释性文档中出现的 `crate::` 链接不代表编译期依赖。

## 2. 分层架构拓扑图

按职责可将 36 个公开模块划分为五层（另有共享的错误基础设施 `error` 与基础层 `math`）。上层依赖下层；`error` 与 `math` 是所有层共享的基础设施。

```mermaid
flowchart TB
    subgraph APP["应用与扩展层"]
        API["api<br/>插件框架 · CADError"]
        CMD["command<br/>命令 · 注册表 · 宏录制"]
        HIST["history<br/>撤销重做 · 事务 · 快照"]
        PERF["performance<br/>对象池 · 并行批处理"]
    end

    subgraph INTERACT["交互与编辑层"]
        SEL["selection<br/>选择集 · 选择过滤器"]
        SNAP["snap<br/>对象捕捉 · Osnap"]
        GRIP["grip_editor<br/>夹点编辑"]
        EDIT["edit<br/>移动 · 旋转 · 镜像 · 阵列"]
        GRID["grid<br/>栅格 · 正交"]
        LAYER["layer<br/>图层管理器 · 状态 · 过滤"]
        LTY["line_type<br/>线型 · 线宽"]
        GROUP["group<br/>编组"]
    end

    subgraph ANNOT["标注与注释对象层"]
        DIM["dimension<br/>尺寸标注"]
        TEXT["text<br/>文字 · 多行文字 · 样式"]
        GT["geometric_tolerance<br/>几何公差"]
        HATCH["hatch<br/>图案填充 · 渐变"]
        ML["multileader<br/>多重引线"]
        WS["welding_symbol<br/>焊接符号"]
        ST["surface_texture<br/>表面纹理"]
        BA["block_attribute<br/>块属性"]
        DB["dynamic_block<br/>动态块"]
        PARAM["parameter<br/>参数与表达式"]
    end

    subgraph CORE["核心模型层"]
        DS["data_structure<br/>Document · Entity · Layer · Block"]
        GEO["geometry<br/>点 · 线 · 圆 · 弧 · 椭圆 · 样条"]
        MATH["math<br/>Vector2 · Matrix3/4 · Transform2D"]
        CONSTRAINT["constraint<br/>几何约束求解"]
        SPATIAL["spatial<br/>R-Tree · 四叉树 · 网格索引"]
        MEAS["measurement<br/>距离 · 角度 · 面积"]
    end

    subgraph EXCHANGE["数据交换与呈现层"]
        IO["io<br/>DXF · SVG · DWG · IGES · STEP · PDF · 光栅"]
        RENDER["render<br/>Viewport · Tessellation · 后端"]
        LAYOUT["layout<br/>布局 · 打印"]
        SHEET["sheet_set<br/>图纸集"]
        XREF["xref<br/>外部参照"]
        XDATA["xdata<br/>扩展数据"]
        OLE["ole<br/>OLE 对象"]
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

### 各层职责

| 层 | 职责 | 模块 |
|----|------|------|
| 应用与扩展层 | 面向应用的入口：插件注册与执行、命令调度、撤销历史与性能工具 | `api`、`command`、`history`、`performance` |
| 交互与编辑层 | 把用户输入转换为对文档的选择与修改：选择、捕捉、夹点、变换工具、栅格/正交、图层管理、线型、编组 | `selection`、`snap`、`grip_editor`、`edit`、`grid`、`layer`、`line_type`、`group` |
| 标注与注释对象层 | 独立的标注/注释数据模型与生成逻辑，可转换为 `Entity` 或绘制指令 | `dimension`、`text`、`geometric_tolerance`、`hatch`、`multileader`、`welding_symbol`、`surface_texture`、`block_attribute`、`dynamic_block`、`parameter` |
| 核心模型层 | 图纸文档模型、几何图元与算法、数学设施、约束求解、空间索引与测量 | `data_structure`、`geometry`、`math`、`constraint`、`spatial`、`measurement` |
| 数据交换与呈现层 | 文件读写、渲染与细分、布局打印、图纸集、外部参照、扩展数据、OLE | `io`、`render`、`layout`、`sheet_set`、`xref`、`xdata`、`ole` |

## 3. 模块依赖拓扑图

下图根据实际源码引用整理，展示每个模块所依赖的其他一级模块。层级越靠下越基础；`math`、`error`、`line_type`、`performance`、`group`、`sheet_set`、`xdata` 无内部模块依赖。

```mermaid
flowchart TB
    subgraph BASE["基础层（无内部模块依赖）"]
        math["math"]
        error["error"]
        line_type["line_type"]
        performance["performance"]
        group["group"]
        sheet_set["sheet_set"]
        xdata["xdata"]
    end

    subgraph CORE["核心模型"]
        geometry["geometry"]
        data_structure["data_structure"]
    end

    subgraph SUPPORT["求解 · 索引 · 交互基础"]
        constraint["constraint"]
        spatial["spatial"]
        grid["grid"]
        selection["selection"]
        edit["edit"]
        grip_editor["grip_editor"]
        history["history"]
        snap["snap"]
    end

    subgraph OBJECTS["注释与业务对象"]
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

    subgraph TOP["渲染 · I/O · 命令 · API"]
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

### 依赖要点

- **`geometry` 只依赖 `math`**：几何图元是纯形状计算，不依赖文档模型；`data_structure` 反过来依赖 `geometry` 来承载几何数据。
- **`command` 是最"重"的上层模块**：它同时引用 `data_structure`（经 `CommandContext` 访问文档）、`selection`（当前选择集）、`render`（视口类型）、`math`（UCS 矩阵）与 `error`。
- **`render` 依赖 `dimension`**：`render::tessellation` 在细分 `EntityGeometry::Dimension` 时复用 `dimension::strokes` 的矢量笔画分解。
- **`layer` 依赖 `hatch`**：仅因为 `layer::Layer` 复用 `hatch::hatch::Color` 作为颜色类型。
- **`snap` 与 `measurement` 依赖 `render`**：用于计算线段样本（`entity_segments_capped`）或包围盒等辅助数据。
- **`parameter` 依赖 `xdata`**：参数系统复用扩展数据机制描述附加信息。
- **没有循环依赖**（以上整理后的模块级依赖构成 DAG）；各层可以自下而上独立测试与演进。

## 4. 核心数据模型拓扑

`data_structure` 模块定义了文档对象模型。`Document` 持有四张以 `ObjectId` 为键的表，并通过 `layer_id` / `block_id` 建立弱引用。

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

### 模型语义

- **`Document::new(name)`** 会预置 `"ModelSpace"` 与 `"PaperSpace"` 两个图层，且 `model_space()` / `paper_space()` 返回的 `ObjectId` 分别与这两个默认图层的 id 相同。默认单位为 `Units::Millimeters`，活动空间为 `SpaceType::ModelSpace`。
- **实体归属**：`Entity::new` 生成的 `layer_id` 为 `ObjectId::nil()`（未归属图层），需要调用 `set_layer_id` 绑定到具体图层。删除图层不会自动迁移实体。
- **变更语义**：`add_entity` / `add_layer` / `add_block` / `add_block_reference` 以对象自身 id 为键插入哈希表，**同 id 会被覆盖**；它们直接返回 `ObjectId`（不是 `Result`）。
- **块与块参照**：`Block` 在自身坐标系保存实体集合与插入基点；`BlockReference` 只保存指向块定义的 `block_id`、插入点、缩放和旋转，不复制块内实体。
- **`Unit` 与 `SpaceType`** 为 `data_structure::document` 中的枚举；常用类型由 `data_structure` 模块根部再导出（`Document`、`Entity`、`EntityGeometry`、`EntityType`、`Layer`、`Block`、`BlockReference`、`ObjectId` 等）。

## 5. 实体几何数据拓扑

`Entity` = 通用属性 + `EntityGeometry`。`EntityType` 是快速分类标记，`make_*` 工厂函数负责让 `EntityType` 与 `EntityGeometry` 的变体保持一致。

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

    GEO --> G1["几何图元变体<br/>Point · Line · Circle · Arc · Ellipse<br/>Polyline · BSpline · NURBS"]
    GEO --> G2["文字与标注变体<br/>Text { content, position, height, ... }<br/>Dimension { dim_type, measurement, ... }"]
    GEO --> G3["复合对象变体<br/>BlockRef { block_name, position, scale_*, ... }<br/>Hatch { pattern_name, fill_color, boundary_paths, ... }<br/>Solid { points: [Point; 4], color }"]

    G1 --> F["make_point / make_line / make_circle / make_arc<br/>make_ellipse / make_polyline / make_spline / make_hatch"]
    F --> E
```

| `EntityType` | 对应 `EntityGeometry` 变体 | 工厂函数 |
|--------------|---------------------------|----------|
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
| `Dimension` | `Dimension { .. }` | `Entity::from(dimension)` 或 `make_entity(..)` |
| `BlockRef` | `BlockRef { .. }` | `make_entity(EntityGeometry::BlockRef { .. })` |
| `Image` | *当前无对应 `EntityGeometry` 变体* | — |

> `Entity::bounding_box()` 目前只为 `Point`、`Line`、`Circle` 返回包围盒，其余几何返回 `None`；需要完整范围时使用 `render::tessellation::document_bbox` 或 `render::tessellation::entity_polylines`。

## 6. 渲染管线拓扑

`render` 模块包含两套并行接口：

- **`Renderer` trait**（`render::renderer`）：`initialize → clear → draw_* → present`，由 `render::svg_renderer::SVGRendererImpl` 实现，输出 SVG 文本。
- **`RenderBackend` trait**（`render::render_backend`）：面向后端的初始化、尺寸、清屏、帧缓冲/呈现与能力描述，由 `SoftwareRenderer`、`SVGRenderer` 以及平台后端骨架实现；`gpu` 特性提供 `WGPURenderer`。

```mermaid
flowchart TB
    DOC["Document"]

    subgraph RENDER["render 模块"]
        direction TB
        VP["viewport::Viewport<br/>world_to_screen / screen_to_world<br/>pan / zoom_at / zoom_extents"]
        TESS["tessellation<br/>entity_polylines / entity_fills<br/>geometry_polylines / document_bbox"]
        RM["renderer<br/>RenderStyle · LinePattern<br/>RenderQueue · RenderBuffer"]
        RT["Renderer trait<br/>initialize · clear · draw_* · present"]
        RBT["RenderBackend trait<br/>BackendCapabilities · BackendType"]
        SVGIMPL["svg_renderer::SVGRendererImpl<br/>实现 Renderer"]
        SW["software_renderer::SoftwareRenderer<br/>实现 RenderBackend · CPU 帧缓冲"]
        SVGB["software_renderer::SVGRenderer<br/>实现 RenderBackend · SVG 文本"]
        RB2["render_backend 平台后端<br/>GPURenderer / Direct2DRenderer / D3D11Renderer<br/>MetalRenderer / OpenGLRenderer / VulkanRenderer / WebGLRenderer"]
        GPU["gpu_renderer::WGPURenderer<br/>#[cfg(feature = gpu)]"]
    end

    subgraph IO["io 模块"]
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
    SW --> BUF["RenderBuffer（0x00RRGGBB 像素）"]
    SVGIMPL --> SVGTXT["SVG 字符串（get_svg_content）"]
    SVGB --> SVGTXT
```

### 典型渲染流程

1. **准备视口**：`Viewport::new()` 创建 800×600、缩放 1.0 的默认视口；用 `set_view(x, y, width, height)`、`pan(dx, dy)`、`zoom_at(factor, cx, cy)` 或 `zoom_extents(rect)` 调整可见世界区域。
2. **细分**：对每个 `Entity` 调用 `tessellation::entity_polylines(&entity)` 得到折线顶点（返回 `Vec<(Vec<Point>, bool)>`，布尔值表示是否闭合）与 `entity_fills(&entity)` 得到填充多边形；文档范围用 `document_bbox(&doc)`。
3. **坐标变换**：`Viewport::world_to_screen(x, y)` 把世界坐标（y 向上）映射为屏幕像素坐标（y 向下）；`screen_to_world` 用于拾取。
4. **绘制**：
   - 使用 `Renderer` 接口时，直接调用 `SVGRendererImpl::new(w, h)` 上的 `draw_line` / `draw_circle` / `draw_arc` / `draw_polyline` / `draw_text` 等方法，最后 `get_svg_content()` 取回完整 SVG。
   - 使用 `RenderBackend` 接口时，选择 `SoftwareRenderer::with_size(w, h)` 或 `SVGRenderer::with_size(w, h)`，依次 `initialize`、`clear`、`present`，软件后端通过 `get_framebuffer()` 读取 `RenderBuffer`。
5. **导出**：`io::svg::export(&doc)` 与 `io::raster::export(&doc, RasterFormat::Png)` 内部同样复用 `render::tessellation` 的细分结果，因此标注、填充在所有输出格式中表现一致。

> 注意：`render::SoftwareRenderer` 与 `render::render_backend::SoftwareRenderer`、`render::SVGRenderer`（在 `software_renderer` 与 `render_backend` 中各有一份）是彼此独立的同名类型；`render::SVGRenderer` 与 `render::svg_renderer::SVGRendererImpl` 也不是同一个类型。使用前请确认 `use` 路径。

### 显示列表、实时预览与并行渲染

- **帧构建（`render::frame`）**：`build_frame(&doc, &FrameOptions)` 生成 `Frame`（屏幕空间的 `Stroke` / `Fill` / `Marker` 图元，按绘制顺序）。`build_frame_with_bbox(&doc, &opts, Some((min, max)))` 复用已算好的 `document_bbox`，CLI `render` / `frame`、`cadrs::preview` 与 `io::raster::export_with` 都走这条路径。
- **光栅化（`io::raster`）**：`rasterize_frame_rgb(&frame, &RasterOptions)` 返回原始 RGB `(Vec<u8>, w, h)`，`rasterize_frame` 再编码为 PNG / JPEG / WebP / BMP。描边按线段胶囊带逐行（竖线逐列）求区间，复杂度 O(长度 × 线宽)；填充使用带 holes 的奇偶扫描转换。PNG 导出先按超采样尺寸光栅化再逐行下采样。
- **实时预览接口（`cadrs::preview`，仅库 API）**：CLI 不提供实时预览命令。`render_ansi(&file, cols, rows, &PreviewOptions)` 返回一帧 ANSI 文本，`render_svg(&file, width, height, &PreviewOptions)` 返回矢量 SVG 字符串，`live_viewer_html` / `write_live_viewer_html` 生成自动刷新的 `.html` 查看页，`open_in_browser` 调用系统默认浏览器打开。`LiveSvgWatcher::poll` 轮询图纸文件指纹（mtime + 长度），变化时重新打开并渲染，原子写入 SVG（`.tmp` → 重命名），首次成功同时写出同名 `.html` 查看页（定时刷新 SVG，支持缩放/平移/复位）；`LiveSvgWatcher::run` 是带错误去重的阻塞循环。`LiveFrame` 携带 `drawing_path`、`svg_path`、`html_path`、`width`、`height`、`entities`、`svg_bytes`、`render_ms`、`html_written`、`frame_index`。
- **终端编码（`render::terminal`）**：`cadrs::preview::render_ansi` 底层的编码器。`frame_to_ansi(&frame, &TerminalOptions)` 以 `cols × (rows × 2)` 像素光栅化，每格用 `▀` 编码（前景 = 上像素、背景 = 下像素），真彩 24-bit SGR，`truecolor = false` 降级为 256 色；`render_to_ansi` 内部调用 `build_frame`；`rgb_to_ansi` 直接编码已有 RGB。
- **并行执行（`performance::parallel`）**：`ParallelBatcher` 使用 `std::thread::scope` 启动真实工作线程，`AtomicUsize` 游标动态领取分块，`Mutex<Option<R>>` 按输入下标回填结果，因此顺序与单线程一致。`num_threads()` 读取 `CADRS_THREADS`（`1` = 顺序），否则取 `available_parallelism()`。并行位置：`build_frame` 逐实体图元提取（实体 ≥ 48）、`document_bbox` 分块归并（≥ 64 实体）、`rasterize_frame_rgb` 水平分条（超采样像素 ≥ 120 000 且图元 ≥ 8）以及下采样逐行并行（输出像素 ≥ 100 000）。所有并行路径写入互不相交的行/槽位并按输入顺序合并，结果与单线程逐字节一致（有专门单测覆盖）。
- **惰性撤销快照（`app::state::SnapshotStack`）**：从磁盘读入的 `cli.undo` / `cli.redo` 快照以 `RawValue` 形式保留，只提取 `label`，直到真正 undo/redo 时才解析；`DrawingFile::save` 把内存快照冻结为紧凑原始 JSON，通过 `BufWriter` 写入临时文件后原子替换。

## 7. 数据交换（I/O）拓扑

`io` 模块由三层组成：**格式直接函数**（最快、返回 `Result<_, String>` 或直接 `String`）、**格式专用类型**（实现 `Importer` / `Exporter` trait）、**注册表分派**。

```mermaid
flowchart LR
    subgraph IMPORT["导入路径"]
        F1["文件 / 字节"] --> IR["ImporterRegistry::new()<br/>内置 DXF · SVG · DWG · IGES · STEP"]
        F1 --> GI["importer_impl::get_importer(ext)"]
        F1 --> UDE_IN["UnifiedDataExchange::import_file"]
        IR --> IMPL["Importer trait<br/>can_import · import_from_file · import_from_bytes"]
        GI --> IMPL
        UDE_IN -. "FormatRegistry 当前以 unknown 为键<br/>尚不能按扩展名分派" .-> IMPL
        IMPL --> DOC1["Document"]
    end

    subgraph EXPORT["导出路径"]
        DOC2["Document"] --> ER["ExporterRegistry::new()<br/>内置 DXF · SVG · JSON"]
        DOC2 --> GE["exporter_impl::get_exporter(ext)"]
        DOC2 --> DIRECT["格式直接函数<br/>dxf::export · svg::export · eps::export<br/>pdf::export · wmf::export · raster::export"]
        DOC2 --> SPECIAL["专用导出器<br/>IGESExporter · STEPExporter<br/>DXFExporter · SVGExporter · JSONExporter"]
        ER --> EXPL["Exporter trait<br/>can_export · export_to_file · export_to_bytes"]
        GE --> EXPL
        EXPL --> OUT["文件 / 字节"]
        DIRECT --> OUT
        SPECIAL --> OUT
    end
```

### 格式支持矩阵

| 格式 | 扩展名 | 导入 | 导出 | 导入实现 | 导出实现 |
|------|--------|:----:|:----:|----------|----------|
| DXF（ASCII） | `dxf` | ✅ | ✅ | `dxf::import`、`DXFImporter` | `dxf::export`、`DXFExporter`（R12/R2000/R2018） |
| SVG | `svg` | ✅ | ✅ | `svg::import`、`SVGImporter` | `svg::export`、`SVGExporter`、`SVGRendererImpl` |
| DWG（二进制） | `dwg` | ✅ | ❌ | `DWGImporter` | — |
| IGES | `iges`、`igs` | ✅ | ✅ | `IGESImporter` | `IGESExporter` |
| STEP | `step`、`stp` | ✅ | ✅ | `STEPImporter` | `STEPExporter` |
| EPS | `eps` | ❌ | ✅ | — | `eps::export` |
| PDF | `pdf` | ❌ | ✅ | — | `pdf::export` |
| WMF | `wmf` | ❌ | ✅ | — | `wmf::export` |
| PNG / BMP / JPEG / WebP | — | ❌ | ✅ | — | `raster::export(doc, RasterFormat)` |
| JSON | `json` | ❌ | ✅ | — | `JSONExporter` |

### 实现细节

- `DXFExporter` 直接拼接 ASCII DXF 文本，依次写出 `HEADER` / `CLASSES` / `BLOCKS` / `ENTITIES` / `OBJECTS` 段；当前实际输出直线、圆、圆弧、多段线以及细分后的标注折线，其余实体类型会跳过。
- `io::SUPPORTED_FORMATS` 是声明性清单（DXF/SVG/JSON/DWG/IGES/STEP/OBJ/FBX 及版本），**只用于展示与选择**，不代表对应导入导出器一定已注册。
- `ImporterRegistry::new()` 与 `ExporterRegistry::new()` 会预置可用实现，可直接 `import_from_file` / `export_to_file` / `export_to_bytes`。
- `UnifiedDataExchange` 是面向未来的统一入口：`new()` 后需要 `register_importer` / `register_exporter`，但当前 `FormatRegistry` 的注册键固定为占位扩展名 `"unknown"`，第二次注册就会冲突，且 `get_importer("dxf")` 查不到已注册实现。在新版本修复前，请使用直接函数或 `ImporterRegistry` / `ExporterRegistry`。

## 8. 命令、撤销与事务时序

`command` 模块提供 `Command` trait、`CommandRegistry`、`CommandManager` 与 `CommandHistory`；`history` 模块提供独立的 `HistoryManager`、`DocumentHistoryManager` 与 `OpHistory`。`CommandManager` 本身不自动写历史，撤销信息由命令实现或应用调用方记录。

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Mgr as CommandManager
    participant Reg as CommandRegistry
    participant Cmd as Command 实现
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
    alt 结果为 Success 且正在录制宏
        Mgr->>Mgr: macro_commands.push(current.clone_command())
    end
    Mgr-->>User: CommandResult
    User->>Hist: record(HistoryAction)
    User->>Hist: undo() / redo()
    Hist-->>User: Option<&HistoryAction>
    Note over Cmd,Hist: 多步命令：start_command → continue_command(input) → end_command
```

### 要点

- **命令名不区分大小写**：`CommandRegistry` 在注册、查找、注销时统一转为小写；`register_with_alias` 可同时建立别名。
- **`Command` trait 必须实现**：`name`、`description`、`execute`、`undo`、`preview`、`requires_selection`、`get_required_entity_types`、`is_undoable`，并通过 `CommandClone::clone_command` 支持复制；`receive_input` 有默认实现（返回 `Failed("命令不接受交互输入")`），交互式命令可覆盖。
- **`CommandContext`** 提供 `document: Option<&mut Document>`、`active_layer`（默认 `"0"`）、`current_ucs: Matrix4`、`selection_set: selection::SelectionSet`、`active_block`（默认 `"ModelSpace"`）、`viewport`、`current_point` 与 `user_data` 临时数据表。
- **多步命令生命周期**：`start_command(name)` → `continue_command(input)`（转发给当前命令的 `receive_input`）→ `end_command()`；`push_command` / `pop_command` 维护命令栈；`start_macro_recording` / `stop_macro_recording` 记录成功执行的命令。
- **历史记录**：`HistoryManager::new(max_actions)` 默认开始记录；`record(HistoryAction::new(action_type, entity_ids, description))`、`begin_transaction` / `commit_transaction` / `rollback_transaction` 把事务内操作合并为一步、`undo` / `redo` / `undo_n` / `redo_n`、`mark_saved` / `is_saved` 记录保存点。

## 9. 交互链路拓扑：捕捉 · 选择 · 夹点 · 编辑

```mermaid
flowchart LR
    CURSOR["鼠标位置<br/>Point（世界坐标）"] --> SNAP["snap::SnapManager::snap_point()"]
    SNAP --> SNAP_OUT["Option&lt;Snapshot&gt;<br/>point · snap_type · entity_id"]
    SNAP --> OSNAP["snap::osnap::OsnapTracker<br/>捕捉标记 / 提示文本"]
    SNAP --> INFO["snap::candidates<br/>snap_candidates · intersection_candidates"]
    SEL["selection::SelectionManager<br/>SelectionMode · SelectionFilter"] --> SEL_OUT["选中 ObjectId 列表"]
    GRIP["grip_editor::GripEditor<br/>find_grip_at_point · drag_to · end_drag"] --> GRIP_OUT["夹点位置变化"]
    EDIT["edit::TransformTool<br/>MoveTool · RotateTool · ScaleTool · MirrorTool · ArrayTool"] --> EDIT_OUT["transform_entity(&Entity) -> Entity"]
    SEL_OUT --> EDIT
    GRIP_OUT --> EDIT
    SNAP_OUT --> EDIT
    EDIT_OUT --> DOC["Document"]
    GRID["grid::Grid / Ortho<br/>snap_to_grid · constrain"] --> EDIT
```

### 要点

- **两套选择类型**：`selection::SelectionSet` 用 `Vec<ObjectId>` 保持选择顺序并记录 `SelectionMode`；`data_structure::SelectionSet` 是更早的 `HashSet<ObjectId>` 命名选择集。`CommandContext.selection_set` 使用的是 `selection::SelectionSet`。
- **`SnapManager` 默认配置**：启用端点、中点、圆心、交点捕捉，捕捉半径 `10.0`，并默认开启栅格捕捉（`snap_increment = 1.0`）。如果只想捕捉实体特征点，先调用 `enable_grid_snapping(false)`。
- **`edit` 提供两层 API**：面向工具状态的 `MoveTool` / `RotateTool` / `ScaleTool` / `MirrorTool` / `ArrayTool`（通过 `transform_entity(&entity)` 生成新实体），以及自由函数 `edit::{rotate_about, scale_about, transform_entity, mirror_entity}`。
- **栅格与对象捕捉的分工**：`grid` 只负责规则栅格点与正交约束；`snap` 负责实体特征点（端点、中点、圆心、象限点、垂足、切点、最近点等）。

## 10. 特性开关门控

`Cargo.toml` 定义了 13 个 feature，但当前版本中只有下列位置真正参与 `#[cfg(feature = ...)]` 条件编译：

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

    f_gpu --> g1["render::gpu_renderer::WGPURenderer<br/>（并引入可选依赖 wgpu）"]
    f_bool --> g2["geometry::boolean 模块<br/>BooleanEngine · point_in_polygon 等"]
    f_io --> g3["error.rs：quick_xml::Error 到 CadError 的 From 转换"]
    f_nurbs --> g4["geometry::intersection::intersect_nurbs_*"]
    f_poly --> g5["geometry::intersection::intersect_polyline_*"]
    f_ell --> g6["geometry::intersection::intersect_arc_ellipse · intersect_ellipse_ellipse"]
    f_other -. "当前未门控具体代码<br/>对应模块始终编译" .-> g7["模块照常可用"]
```

- `default = ["geometry", "math", "data_structure", "io", "render"]`。
- 即使 `default-features = false`，`api`、`performance`、`command`、`constraint`、`selection` 等模块也会被编译；规划裁剪时请以上图为准。
- `boolean` 关闭时，`geometry::intersection` 中依赖布尔引擎的代码不可用，`geometry::boolean` 模块不存在。

## 11. 源码地图

`src/` 下并非所有 `.rs` 文件都被编译：只有被 `lib.rs` 或父目录 `mod.rs` 用 `mod xxx;` 声明的文件才属于 crate。下表列出**未被任何模块声明、不参与编译**的遗留文件，修改或引用它们不会影响构建产物：

| 未编译文件 | 说明 / 对应的现行实现 |
|------------|----------------------|
| `src/mod.rs` | 早期的聚合入口（含 `initialize` / `get_config` / `shutdown` 等设计），现行入口为 `src/lib.rs` |
| `src/api/cad_api.rs` | 早期的 `CADAPI` 高层封装（`api/mod.rs` 注释明确说明其不属于公开 API）；现行公开 API 见 `api::plugin` 与各模块 |
| `src/data_structure/command_manager.rs` | 早期文档命令管理器；现行命令系统位于 `command` 模块 |
| `src/data_structure/event_system.rs` | 早期事件总线（`EventBus` / `EventEmitter`）；当前未导出事件系统 |
| `src/data_structure/Visibility.rs` | 早期 `entity.rs` 的拆分副本；现行类型定义在 `src/data_structure/entity.rs` |
| `src/dimension/dimensions.rs` | 早期标注聚合文件；现行按 `linear` / `angular` / `radial` / `ordinate` / `leader` / `strokes` 拆分 |
| `src/dimension/ordinate_dimension.rs` | 早期坐标标注副本；现行实现为 `src/dimension/ordinate.rs` |
| `src/geometry/advanced_ops.rs` | 早期高级操作（偏移、倒角、圆角、扫掠、放样等）；当前未编译 |
| `src/geometry/analysis.rs` | 早期曲线分析（曲率、Frenet 标架等）；当前未编译 |
| `src/geometry/polyline.rs` | 早期多段线；现行 `geometry::Polyline` 来自 `src/geometry/extended_geometry.rs` |
| `src/geometry/spatial_index.rs` | 早期几何空间索引；现行空间索引位于 `spatial` 模块 |
| `src/math/vector3.rs` | 早期三维向量；当前 `math` 只导出 `Vector2`、`Matrix3`、`Matrix4`、`Transform2D` |
| `src/constraint/constraint_solver.rs` | 早期约束求解器（`ConstraintSolver`）；现行公开实现为 `src/constraint.rs` 中的 `GeometricSolver` |
| `src/geometric_tolerance/geometric_tolerance.rs` | 早期几何公差副本；现行实现为 `src/geometric_tolerance.rs` |

### 已编译模块文件一览

| 模块 | 源文件 |
|------|--------|
| `lib.rs` | `src/lib.rs` |
| `error` | `src/error.rs` |
| 根级单文件模块 | `src/block_attribute.rs`、`src/constraint.rs`、`src/dynamic_block.rs`、`src/geometric_tolerance.rs`、`src/grip_editor.rs`、`src/group.rs`、`src/layout.rs`、`src/line_type.rs`、`src/measurement.rs`、`src/multileader.rs`、`src/ole.rs`、`src/parameter.rs`、`src/sheet_set.rs`、`src/surface_texture.rs`、`src/welding_symbol.rs`、`src/xdata.rs`、`src/xref.rs` |
| `api` | `api/mod.rs`、`api/error.rs`、`api/plugin.rs` |
| `command` | `command/mod.rs`、`command/command.rs`、`command/command_history.rs`、`command/command_manager.rs` |
| `data_structure` | `data_structure/mod.rs`、`document.rs`、`entity.rs`、`entity_factory.rs`、`layer.rs`、`block.rs`、`block_reference.rs`、`selection.rs`、`entity_id.rs` |
| `dimension` | `dimension/mod.rs`、`linear.rs`、`angular.rs`、`radial.rs`、`ordinate.rs`、`leader.rs`、`strokes.rs` |
| `edit` | `edit/mod.rs`、`grip.rs`、`transformation.rs`、`entity_transform.rs` |
| `geometry` | `geometry/mod.rs`、`point.rs`、`line.rs`、`circle.rs`、`arc.rs`、`ellipse.rs`、`curve.rs`、`algorithms.rs`、`intersection.rs`、`boolean.rs`（`boolean` 特性）、`extended_geometry.rs`、`bspline.rs`、`nurbs.rs` |
| `grid` / `hatch` / `history` / `layer` | 各自目录下的 `mod.rs` 与同名实现文件 |
| `io` | `io/mod.rs`、`io.rs`、`dxf.rs`、`svg.rs`、`eps.rs`、`pdf.rs`、`wmf.rs`、`raster.rs`、`dwg.rs`、`iges.rs`、`step.rs`、`iges_exporter.rs`、`step_exporter.rs`、`importer.rs`、`importer_impl.rs`、`exporter.rs`、`exporter_impl.rs` |
| `math` | `math/mod.rs`、`vector.rs`、`matrix.rs`、`matrix4.rs`、`transformation.rs` |
| `performance` | `performance/mod.rs`、`memory.rs`、`parallel.rs` |
| `render` | `render/mod.rs`、`viewport.rs`、`renderer.rs`、`software_renderer.rs`、`svg_renderer.rs`、`render_backend.rs`、`tessellation.rs`、`frame.rs`、`terminal.rs`、`gpu_renderer.rs`（`gpu` 特性） |
| `selection` / `snap` / `spatial` / `text` | 各自目录下的 `mod.rs` 与实现文件 |

## 12. 扩展指南

### 新增实体几何类型

1. 在 `data_structure/entity.rs` 的 `EntityGeometry`（以及需要时 `EntityType`）中增加变体，并补充 `bounding_box`、`get_position` 等匹配分支。
2. 在 `data_structure/entity_factory.rs` 添加 `make_xxx` 工厂函数，保持 `EntityType` 与 `EntityGeometry` 一一对应。
3. 在 `render/tessellation.rs` 的 `geometry_polylines` / `geometry_fills` 中添加细分逻辑，使渲染、拾取、DXF/SVG/光栅导出自动支持。
4. 在 `snap/snap_point.rs` 的 `SnapCalculatorImpl` 中按需补充捕捉特征点。
5. 在各 `io` 格式实现中补充读写逻辑，并更新 [API 参考](API.md) 与本文档。

### 新增命令

实现 `CommandClone` + `Command` 两个 trait，然后 `CommandManager::register_command(cmd)` 或 `CommandRegistry::register_with_alias(cmd, "别名")`；可通过 `CommandBuilder` 构建通用命令（见 `command::command`）。

### 新增导入/导出格式

1. 在 `io/` 下新建格式模块，提供 `import` / `export` 函数或结构体，并实现 `io::Importer` / `io::Exporter`。
2. 在 `io/mod.rs` 声明并 `pub use` 新模块。
3. 在 `io/importer_impl.rs`（`ImporterRegistry::register_all` 与 `get_importer`）或 `io/exporter_impl.rs`（`ExporterRegistry::register_all` 与 `get_exporter`）中登记。
4. 更新 `io::SUPPORTED_FORMATS` 与文档中的格式矩阵。

### 新增渲染后端

- 若要输出逐图元指令，实现 `render::Renderer`（参考 `svg_renderer.rs` 中的 `SVGRendererImpl`）。
- 若要输出帧缓冲/纹理，实现 `render::RenderBackend`（参考 `software_renderer.rs` 中的 `SoftwareRenderer`），并在 `render_backend.rs` 的 `BackendType` 中登记类型。

### 新增标注类型

在 `dimension/strokes.rs` 中提供构造与 `decompose` 分解逻辑，返回 `Entity`（`EntityType::Dimension`），使其自动获得细分、包围盒与各格式导出能力；独立注释类型可参考 `geometric_tolerance.rs`、`welding_symbol.rs` 的纯数据模型 + `Display` 设计。

## 13. 已知限制与注意事项

| 主题 | 说明 |
|------|------|
| 特性开关 | 多数模块始终编译，见[第 10 节](#10-特性开关门控) |
| `FormatRegistry` / `UnifiedDataExchange` | 注册键当前固定为 `"unknown"`，不能按扩展名分派；请使用直接函数或 `ImporterRegistry` / `ExporterRegistry` |
| `EntityGeometry::Image` | `EntityType::Image` 存在但无对应几何变体 |
| 包围盒 | `Entity::bounding_box` 仅支持点/直线/圆；`Document::bounding_box` 同样只累加这三类 |
| DXF 导出范围 | 仅实际写出直线、圆、圆弧、多段线及分解后的标注，其余实体被跳过 |
| 重复类型名 | `data_structure::Layer` vs `layer::Layer`、`data_structure::SelectionSet` vs `selection::SelectionSet`、`data_structure::TextStyle` vs `text::TextStyle`、`render::SoftwareRenderer` vs `render::render_backend::SoftwareRenderer` 等 |
| 角度单位 | 库内几何/文档一律弧度；`Renderer` 绘制接口使用角度制；`welding_symbol` 按原样保存角度 |
| 未编译遗留文件 | 见[第 11 节](#11-源码地图)，不要基于它们编写新代码 |
| 许可证元数据 | `Cargo.toml` 的 `license = "Apache-2.0"` 与 `LICENSE`（MIT）不一致，以 `LICENSE` 为准 |
