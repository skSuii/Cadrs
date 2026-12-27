# Cadrs usage guide — Rust API, C ABI and CLI

Cadrs is a 2D CAD library written in Rust. It gives you the model (documents, layers, blocks,
constraints), the editing engine (JSON ops used identically from Rust, C and the CLI), and a
backend-independent presentation layer (`render::frame::Frame` display list + screen-space
pick/box-select/osnap).

```text
                 ┌──────────────────────────── Cadrs core ────────────────────────────┐
  Rust app ─────▶│ data_structure::Document ──▶ render::frame::build_frame ──▶ Frame   │
  (crate)        │        ▲   │                       ▲                        │         │
                 │   app::DrawingFile           app::exec_* ops            interaction::   │
  C/C#/Py app ──▶│   (aliases, undo, view)       (72 ops, atomic)        pick / snap     │
  (C ABI)        │        ▲                                                  │            │
  agent / CLI ──▶│  ffi.rs (`cadrs_*`)            bin `cadrs` JSON CLI ◀────┘            │
                 └───────────────────────────────────────────────────────────────────────┘
```

Pick the interface that fits your project — all three share the same op engine and display list:

| Surface | Feature flag | Use when |
| --- | --- | --- |
| [Rust crate](#1-rust-api-recommended) | default | Your project is written in Rust and wants direct control: custom GPU/Skia/Canvas renderer, own event loop, low-latency interaction. |
| [C ABI](#2-c-abi-for-c-c-c-python-node) | `ffi` (default on) | Your project is in C/C++/C#/Python/Node. Drive documents through JSON ops and receive `Frame` JSON for rendering. |
| [CLI JSON](#3-cli-as-a-subprocess-any-language) | `cli` (default on) | You want to drive Cadrs as a subprocess: batch automation, server-side rendering, or AI-agent tooling (`cadrs` binary). |

---

## 1. Rust API (recommended)

### 1.1 Add the dependency

```toml
[dependencies]
cadrs = { path = "../cadrs" }            # or git = "https://github.com/sksuii/cadrs"
# optional: trim build time
# cadrs = { path = "../cadrs", default-features = false, features = ["io", "render", "ffi"] }
```

Default features: `geometry math data_structure io render constraint boolean nurbs ellipse polyline ffi cli`
(everything except the optional `gpu` feature). The library target is `cadrs` (`use cadrs::…`).

### 1.2 Layer 1 — the object model (`Document`)

Use the low-level model if you already have your own document/session system:

```rust
use cadrs::data_structure::{Document, Units, make_line, make_circle};
use cadrs::geometry::Point;

let mut doc = Document::new("plan".to_string());
doc.set_units(Units::Millimeters);
doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(200.0, 0.0)));
doc.add_entity(make_circle(Point::new2d(100.0, 50.0), 30.0));
// Access entities by ObjectId: doc.entities(), doc.get_entity(&id), doc.layers(), doc.blocks()
```

Key modules:

| Module | What you get |
| --- | --- |
| `cadrs::data_structure` | `Document`, `Entity`, `EntityGeometry`, `Layer`, `Block`, `ObjectId`, `Color`, `Units`, `make_*` constructors. |
| `cadrs::geometry` | `Point`, curves, intersections, distance/area helpers. |
| `cadrs::constraint` | `ConstraintSystem`, 18 geometric constraint kinds, damped Gauss-Newton solver (`solve()`), plus `ConstraintBuilder`. |
| `cadrs::edit` / `cadrs::command` / `cadrs::history` | Programmatic transforms (move/rotate/scale/mirror/offset/trim/fillet…) and the command/history primitives. |
| `cadrs::dimension` / `hatch` / `text` / `line_type` | Dimension entities, hatch patterns, text model, linetype definitions. |
| `cadrs::io` | `io::dxf::{export, import}`, `io::svg::{export, import}`, `io::raster::{RasterFormat, RasterOptions, rasterize_frame, export_with, export}`. |
| `cadrs::measurement` | Distance, angle, area, radius, perimeter helpers. |

### 1.3 Layer 2 — the session + op engine (`app`)

When you want *adding entities, aliases, undo/redo, constraints, a stored view, atomic save*
without extra code — the same semantics as the CLI:

```rust
use cadrs::app::{exec_single, exec_batch, DrawingFile, op_catalog};
use cadrs::data_structure::Units;
use serde_json::json;

let mut file = DrawingFile::new("plan".to_string(), Units::Millimeters);
let ops = json!([
    {"op": "layer.add", "name": "WALL", "color": "#1e293b"},
    {"op": "draw.rect", "from": [0, 0], "to": [200, 120], "layer": "WALL", "as": "room"},
    {"op": "draw.arc", "center": [200, 40], "radius": 40, "start": 90, "end": 180, "layer": "WALL"}
]);
exec_batch(&mut file, ops.as_array().unwrap())?;     // one transaction + one undo entry
let r = exec_single(&mut file, &json!({"op": "edit.move", "targets": ["room"], "by": [10, 0]}))?;
let id = file.resolve("room")?;                     // alias → ObjectId
file.save("plan.cad.json")?;                        // atomic write (temp + rename)
// `?` propagates cadrs::app::AppError (code / message / hint / op_index)
```

| API | Purpose |
| --- | --- |
| `DrawingFile::new(name, Units)` / `open(path)` / `save(path)` | `.cad.json` session file: `{format, document, cli:{aliases, next_alias, current_layer, view, constraints, undo, redo}}`. |
| `exec_single(&mut file, &Value)` | Run one op atomically; mutating ops push undo. Returns op `data` JSON. |
| `exec_batch(&mut file, &[Value])` | Run a batch atomically; on failure everything rolls back with `AppError{code,message,hint,op_index}`. |
| `exec_op(&mut file, &Value)` | Run an op without transactional wrapper (no undo entry). |
| `file.resolve("e1")` / `resolve_many` / `alias_for(id)` / `display_name(id)` | Alias ↔ UUID resolution. |
| `file.undo(n)` / `file.redo(n)` | Undo/redo stacks (max `MAX_UNDO` = 20 snapshots). |
| `file.fit_view(w, h, padding)` / `stored_viewport(w, h)` / `resolve_viewport` | Stored view state ↔ `Viewport`. |
| `op_catalog()` / `catalog_json(pretty)` / `op_names()` / `OP_SPECS` | The 72-op machine-readable catalog (`cadrs ops`), including the six mechanical annotation ops (`draw.center_mark`, `draw.datum`, `draw.surface_finish`, `draw.fcf`, `draw.balloon`), the six architectural annotation ops (`draw.grid_bubble`, `draw.level_mark`, `draw.north_arrow`, `draw.scale_bar`, `draw.index_symbol`, `draw.revision_cloud`), the five PCB ops (`draw.pcb_pad`, `draw.pcb_via`, `draw.pcb_trace`, `draw.pcb_pour`, `draw.pcb_footprint`) and `query.text_size`. |
| `text_size_report(&op)` | Measure text layout (`text`, `height`, `width_factor`) with the renderer's glyph-width table → `{width, height, line_count, line_widths[]}` (backs `cadrs query text-size`). |
| `AppError { code, message, hint, op_index }` + `exit_code()` | Stable error codes: `E_USAGE`, `E_IO`, `E_FORMAT`, `E_NOT_FOUND`, `E_BAD_ARG`, `E_UNKNOWN_LAYER`, `E_UNKNOWN_OP`, `E_UNSUPPORTED`, `E_RENDER`, `E_EMPTY`. |

`file.doc` is the public `Document` used by the low-level API, so both layers mix freely.

### 1.4 Rendering: the `Frame` display list

Cadrs is independent of any windowing system. `render::frame::build_frame(&doc, &opts)` tessellates the
document into **screen-space primitives** with viewport transform, colors, selection highlight,
grips, grid, and snap markers already applied. Paint those primitives with any rendering backend —
Direct2D, Skia, wgpu, HTML Canvas, Avalonia, Qt, …

```rust
use cadrs::app::{DrawingFile, ViewState};
use cadrs::render::frame::{build_frame, FrameOptions, MarkerKind, SnapMarker};
use cadrs::render::tessellation::document_bbox;

// Given `file: DrawingFile`, window pixel size (w, h) and a selection:
let (w, h) = (960u32, 640u32);
let (min, max) = document_bbox(&file.doc).unwrap();
let id = file.resolve("room")?;

let mut opts = FrameOptions::new(w, h);
opts.viewport = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w as f64, h as f64, 0.08) // 8% padding
    .viewport(w as f64, h as f64);
opts.show_grid = true;
opts.grid_step = 50.0;
opts.selection = vec![id];
opts.grips = true;
opts.snap_marker = Some(SnapMarker::new(200.0, 0.0, MarkerKind::SnapEndpoint));

let frame = build_frame(&file.doc, &opts);
// `?` propagates cadrs::app::AppError
```

#### FrameOptions

| Field | Default | Meaning |
| --- | --- | --- |
| `width: u32`, `height: u32` | 800 × 600 | Output surface size in pixels. |
| `viewport: Viewport` | `(0,0)-(w,h)` | World ↔ screen mapping; `size` is overwritten to `(width, height)`. Build it with `Viewport::new()` + `set_view(x,y,w,h)` / `pan` / `zoom_at` / `zoom_window` / `from_extents(ViewRect, w, h, padding)`. |
| `background: Option<(u8,u8,u8)>` | `Some((255,255,255))` | Background color; `None` = the caller clears the surface. |
| `layer_filter: Option<Vec<String>>` | `None` | Whitelist of layer names to draw (hidden/frozen layers are always skipped). |
| `color_by_layer: bool` | `true` | Use layer colors + entity color overrides; `false` = contrast ink (black on light / white on dark). |
| `show_grid: bool`, `grid_step: f64` | `false`, `10.0` | Background grid + axis lines (`PrimitiveRole::Grid` / `Axis`). |
| `selection: Vec<ObjectId>` | empty | Entities to highlight (`SELECTION_COLOR = [0,120,215]`, `PrimitiveRole::Selection`). |
| `grips: bool` | `false` | Emit grip markers on selected entities (`GRIP_COLOR = [30,144,255]`). |
| `snap_marker: Option<SnapMarker>` | `None` | World-space snap glyph (`SNAP_COLOR = [0,170,0]`). |

`FrameOptions` implements `Serialize`/`Deserialize` (serde field names are snake_case, e.g.
`"show_grid"`, `"grid_step"`, `"selection"`), so options can arrive as JSON from a UI layer or from
the C ABI (`cadrs_frame`).

#### Frame

```json
{
  "width": 960,
  "height": 640,
  "viewport": { "origin": [0.0, 0.0], "size": [960.0, 640.0], "zoom": 2.1, "rotation": 0.0, "view_rect": { … } },
  "bbox_world": [{ "x": 0.0, "y": 0.0, "z": 0.0 }, { "x": 400.0, "y": 300.0, "z": 0.0 }],
  "background": [248, 250, 252],
  "primitives": [
    { "type": "stroke", "points": [[100.0, 200.0], [200.0, 200.0]], "closed": false,
      "color": [31, 41, 55], "width_px": 1.2, "layer": "WALL", "entity": "…uuid…", "role": "geometry",
      "dash": [16.0, 4.0, 3.0, 4.0] },
    { "type": "fill", "polygon": [[…]], "holes": [[[…]]], "color": [191, 219, 254], "layer": "FURN", "entity": "…uuid…" },
    { "type": "marker", "at": [540.0, 300.0], "kind": "snapEndpoint", "entity": null }
  ]
}
```

- Primitives are in **paint order**. Layers are grouped by their `z` property (`Layer::property("z")`, default `0`, set through `layer.add`/`layer.set`) and groups are painted from lowest to highest `z`; within each group all `fill` primitives come first (entity fills, multi-ring hatch solid fills with even-odd holes, dimension arrowheads, outline glyphs), then clipped hatch pattern lines, then all linework (geometry outlines, text, dimensions, selection highlight). If no layer sets a `z`, every layer is in the single `z = 0` group and all fills precede all strokes, so fills never cover linework. With explicit `z` values, a floor pattern on a low-`z` layer stays underneath furniture fills on a higher-`z` layer, while linework on a layer always sits above the fills of that same layer.
- Optional `stroke.dash: Option<Vec<f64>>` is a screen-pixel on/off pattern (for `DASHED`,
  `HIDDEN`, `CENTER`, `DASHDOT`, `DOTTED`, `PHANTOM`; entity `linetype` overrides layer; dash
  segments are scaled by `max(width_px, 1.0)`). Optional `fill.holes: Vec<Vec<[f64; 2]>>` holds
  extra rings evaluated with `polygon` under the **even-odd** rule (used for hollow hatch
  boundaries, solid hatch holes, dimension arrows and CJK glyph counters). Both fields are omitted from JSON when
  unused, so older Frame consumers stay compatible.
- `Primitive` is serde-tagged with `"type": "stroke" | "fill" | "marker"`.
- `role` (`stroke` only): `geometry`, `selection`, `grip`, `grid`, `axis`, `snap`, `overlay`.
- `kind` (`marker`): `grip`, `pickBox`, `snapEndpoint`, `snapMidpoint`, `snapCenter`, `snapNode`,
  `snapQuadrant`, `snapIntersection`, `snapPerpendicular`, `snapTangent`, `snapNearest`,
  `snapExtension`.
- `entity` is the owning entity UUID (`None`/`null` for grid, snap marker, …).
- Single-point entities (POINT) are emitted as a tiny diamond `fill` (2.2 px radius) so they are
  visible and pickable in every backend and in raster output.

`Frame` methods:

| Method | Purpose |
| --- | --- |
| `frame.to_json()` / `to_json_pretty()` | Serialize to JSON (what `cadrs frame` and `cadrs_frame` return). |
| `frame.to_svg() -> String` | Vector export: strokes (dashed linetypes via `stroke-dasharray`), multi-ring fills (`fill-rule="evenodd"`), clipped hatch pattern lines, markers, grid, and outlined CJK glyph paths. |
| `frame.to_raster(&RasterOptions) -> Result<Vec<u8>, String>` | Encode PNG / JPEG / WebP / BMP. `RasterOptions { format, width, height, background, padding_px, line_width, supersample, color_by_layer }`; `width/height = 0` keeps the frame size, otherwise primitives are scaled to the requested pixels. |
| `frame.counts() -> (strokes, fills, markers)` | Quick statistics. |
| `frame.paint(&mut dyn Renderer)` | Immediate-mode replay into any backend implementing the `render::renderer::Renderer` trait (`initialize`, `clear`, `draw_line`, `draw_circle`, `draw_arc`, `draw_polyline`, `draw_point`, `draw_text`, `draw_text_enhanced`, `present`, `flush`). |
| `frame.primitives` | Direct access for retained-mode / GPU batch upload. |

#### Live preview (`cadrs::preview`), terminal frames (`render::terminal`) and multithreaded rendering

Live preview is a **library API**, not a CLI command (the CLI only writes static frames via
`cadrs render` / `cadrs frame`). `cadrs::preview` builds on the same `Frame` → software rasterizer
pipeline as PNG export and gives host programs two options:

```rust
use cadrs::preview::{open_in_browser, render_ansi, LiveSvgWatcher, PreviewOptions};

// One-shot ANSI frame (100 cols × 30 rows = 100×60 pixels) for terminal UIs or CI logs.
let ansi = render_ansi(&file, 100, 30, &PreviewOptions::default())?;

// Live vector SVG: every change of the drawing file rewrites `plan.live.svg` atomically and is
// shown by `plan.live.html` (auto-refresh, wheel zoom, drag pan, double-click reset).
let mut watcher = LiveSvgWatcher::new("plan.cad.json", "plan.live.svg", PreviewOptions::default())
    .with_size(1680, 1200)   // default 1680×1200
    .with_interval_ms(200);  // default 200 ms, min 20 ms
if watcher.poll()?.is_some() {
    let _ = open_in_browser(watcher.html_path()); // system default browser, needs a desktop session
}
watcher.run(
    |frame| println!("frame #{} · {} entities · {:.1} ms", frame.frame_index, frame.entities, frame.render_ms),
    |err| eprintln!("preview error: {}", err.message),
    || true, // return false from your host loop to stop
);
```

- `PreviewOptions { view, background, padding, grid, grid_step, color_by_layer, truecolor, line_width, clear_eol }`
  (`Default`: white background, padding 12, extents view, layer colours, 24-bit colour, no grid).
  `view: Some("window:x,y,w,h")` reuses the same view strings as `--view`.
- `render_svg(&file, width, height, &opts)` returns a crisp vector SVG string for one frame;
  `live_viewer_html` / `write_live_viewer_html` build the auto-refreshing `.html` viewer page by
  hand, and `open_in_browser(html_path)` launches the system default browser.
- `LiveSvgWatcher::poll()` is non-blocking: it returns `Ok(None)` when the drawing is missing or
  unchanged, `Ok(Some(LiveFrame))` after re-rendering (first success also writes the HTML page),
  and `Err` on read/render/write failure (the previous SVG is kept and the same file revision is
  not retried until the file changes again). `LiveFrame` carries `drawing_path`, `svg_path`,
  `html_path`, `width`, `height`, `entities`, `svg_bytes`, `render_ms`, `html_written` and
  `frame_index`. `run(on_frame, on_error, keep_running)` is the blocking loop (errors are
  deduplicated until the next successful frame).
- `cadrs::render::terminal` remains the low-level ANSI encoder: `frame_to_ansi(&frame, &topts)` /
  `render_to_ansi(&doc, &fopts, &topts)` / `rgb_to_ansi(...)`, configured by
  `TerminalOptions { cols, rows, background, truecolor, supersample, line_width, clear_eol }`.
  Each character cell is `▀` (upper half block): foreground = upper pixel, background = lower
  pixel, so `cols × rows` cells show `cols × (rows × 2)` pixels. `truecolor: true` emits 24-bit
  SGR (`38;2;r;g;b` / `48;2;r;g;b`); `false` falls back to 256-color (`38;5;n` / `48;5;n`,
  grayscale ramp 232..255 + 6×6×6 cube). Identical neighbouring colors are emitted once per row;
  each row ends with `\x1b[0m` (plus `\x1b[K` when `clear_eol` is set for in-place refreshes).
  `TerminalOptions::pixel_size()` gives the `(width, height)` to pass to `FrameOptions::new`.

**Multithreading.** `Frame` construction, `document_bbox`, rasterization and downsampling run in
parallel on all available cores by default (`std::thread::scope`, no extra dependencies):

- `cadrs::performance::parallel::num_threads()` — worker count: `CADRS_THREADS=N` overrides it
  (`1` = single-threaded); otherwise `std::thread::available_parallelism()`.
- `build_frame` parallelizes per-entity primitive extraction once a frame has ≥ 48 entities;
  `document_bbox` parallelizes above ≥ 64 entities; the rasterizer splits the canvas into
  horizontal strips (≥ 120 000 supersampled pixels and ≥ 8 primitives) and the downsampler works
  per output row (≥ 100 000 output pixels).
- The parallel pipeline is **deterministic**: `CADRS_THREADS=1` and `CADRS_THREADS=16` produce
  byte-identical RGB buffers and PNG files (covered by unit tests).
- Use `build_frame_with_bbox(&doc, &opts, Some((min, max)))` (from `cadrs::render::frame`) when
  you already computed `document_bbox`, to avoid a second traversal.
- Persistent files store undo/redo snapshots lazily: opening a drawing does not parse history
  snapshots, and each mutating command re-serializes only the current document (`SnapshotStack`
  in `cadrs::app`).

#### Interaction (screen-space pick / box-select / osnap)

`cadrs::interaction` works in **screen pixels** using the same `Viewport` you passed to `FrameOptions`:

```rust
use cadrs::interaction::{pick, pick_box, snap, BoxMode, SnapConfig};
use cadrs::render::Viewport;

// Mouse at screen pixel (sx, sy):
if let Some(hit) = pick(&file.doc, &vp, sx, sy, 8.0) {          // 8 px tolerance
    let id = hit.entity;                                        // ObjectId
    let world = (hit.point_world.x, hit.point_world.y);         // nearest point on entity
    let px = hit.dist_px;
}
// Window / crossing selection:
let hits = pick_box(&file.doc, &vp, x1, y1, x2, y2, BoxMode::Crossing);
// Object snap while drawing:
if let Some(s) = snap(&file.doc, &vp, sx, sy, 12.0, &SnapConfig::all().with_intersections(true)) {
    let (wx, wy) = (s.point_world.x, s.point_world.y);
    let marker = cadrs::interaction::marker_kind_for_snap(s.snap_type); // → FrameOptions.snap_marker
}
// World ↔ screen:
let (sx, sy) = vp.world_to_screen(100.0, 50.0);
let (wx, wy) = vp.screen_to_world(sx, sy);
```

Snap kinds: endpoint, midpoint, center, node, quadrant, intersection, perpendicular, tangent,
nearest, extension. Box modes: `Window` (fully inside) and `Crossing` (touching).

A complete application loop lives in [`examples/05_host_frame.rs`](../examples/05_host_frame.rs): it builds a
drawing via ops (rounded furniture, an ANSI31 hatch-pattern rug and a Chinese + English label),
creates a frame with selection + grips + snap marker, replays it into a custom `Renderer`,
serializes it to JSON, and optionally rasterizes a preview PNG.

Other examples: [`01_quickstart.rs`](../examples/01_quickstart.rs) (ops → DXF/PNG/SVG),
[`02_dxf_roundtrip.rs`](../examples/02_dxf_roundtrip.rs) (DXF export/import),
[`03_render_png.rs`](../examples/03_render_png.rs) (raster/SVG options),
[`04_constraint_solve.rs`](../examples/04_constraint_solve.rs) (constraint solve).

---

## 2. C ABI (for C, C++, C#, Python, Node…)

Feature `ffi` is enabled by default and exports the C symbols in `src/ffi.rs` (callable from Rust as
`cadrs::ffi::*`). Build a shared library:

```powershell
# Windows: target/release/cadrs.dll (+ cadrs.lib import lib via MSVC)
cargo rustc --release --lib --crate-type cdylib
# Linux/macOS: target/release/libcadrs.so / libcadrs.dylib
cargo rustc --release --lib --crate-type cdylib
```

`Cargo.toml` sets `crate-type = ["lib", "staticlib"]` for normal builds (`cadrs.lib` / `libcadrs.a`);
the `cdylib` is produced on demand with the command above (this avoids a Windows PDB name clash
with the `cadrs` executable).

### 2.1 Function reference

```c
/* Lifecycle */
const char*        cadrs_version(void);                                  /* static string, do NOT free */
void               cadrs_string_free(char* s);                           /* free any JSON string returned below */
CadDocument*       cadrs_doc_new(const char* name);                      /* NULL on failure; unit = mm */
CadDocument*       cadrs_doc_open(const char* path);                     /* .cad.json; NULL on failure */
int                cadrs_doc_save(CadDocument* doc, const char* path);   /* 0 = ok; .dxf/.svg export by extension, else .cad.json */
void               cadrs_doc_free(CadDocument* doc);
char*              cadrs_doc_info(CadDocument* doc);                     /* {"name","units","entities","layers","blocks","path"} */
char*              cadrs_doc_undo(CadDocument* doc, uint32_t steps);     /* {"ok":true,"data":{"undone":n}} */
char*              cadrs_doc_redo(CadDocument* doc, uint32_t steps);     /* {"ok":true,"data":{"redone":n}} */

/* Ops (JSON in, JSON out) */
char*              cadrs_exec(CadDocument* doc, const char* op_json);        /* {"ok":true,"data":…} | {"ok":false,"error":{…}} */
char*              cadrs_exec_batch(CadDocument* doc, const char* ops_json); /* {"ops":[…]} or […]; atomic */
char*              cadrs_ops(void);                                          /* op catalog JSON array (same as `cadrs ops`) */

/* Rendering / interaction (screen coordinates in pixels) */
char*              cadrs_frame(CadDocument* doc, const char* options_json);  /* raw Frame JSON; "" or NULL = 800×600 extents */
char*              cadrs_pick(CadDocument* doc, const char* view_json, double x, double y, double tol_px);
char*              cadrs_snap(CadDocument* doc, const char* view_json, double x, double y, double radius_px);
```

Rules:

- Every returned `char*` (except `cadrs_version`) is a heap UTF-8 JSON string owned by the caller —
  release it with `cadrs_string_free`. A `NULL` return means allocation/panic failure.
- `cadrs_exec` / `cadrs_exec_batch` / `cadrs_doc_info` / `cadrs_doc_undo` / `cadrs_doc_redo` use the
  envelope `{"ok":true,"data":…}` / `{"ok":false,"error":{"code","message","hint"?,"op_index"?}}`.
  `cadrs_frame` returns the raw `Frame` object; `cadrs_pick` returns
  `{"hit":true,"alias":…,"entity":…,"point":[wx,wy],"dist_px":…}` or `{"hit":false}`; `cadrs_snap`
  returns `{"hit":true,"point":[wx,wy],"type":"endPoint","alias":…,"entity":…,"dist_px":…}` or
  `{"hit":false}`.
- `options_json` for `cadrs_frame` is a `FrameOptions` JSON object. If `viewport` is omitted (or
  `"auto_viewport": false` is not set), Cadrs fits the document extents automatically. Example:
  `{"width":1280,"height":800,"show_grid":true,"grid_step":50,"grips":true}`.
- `view_json` for `cadrs_pick` / `cadrs_snap` is a serialized `Viewport`
  (`{"origin":[0,0],"size":[800,600],"zoom":2.0,"rotation":0.0,"view_rect":{…}}`); pass `NULL`/`""`
  to use an automatic 800×600 extents viewport. In Rust you can produce it with
  `serde_json::to_string(&viewport)`; the CLI exposes the same viewport under
  `cadrs frame`'s `data.viewport`.
- Mutations are **in-memory only** until `cadrs_doc_save`; batch/single ops are transactional (a
  failed op leaves the document unchanged).
- All entry points are wrapped in `catch_unwind`: a Rust panic never unwinds across the FFI boundary.
- `CadDocument` is not thread-safe. Keep one handle per thread (or guard it with a mutex).

### 2.2 C example

```c
#include <stdio.h>
#include <stdlib.h>

typedef struct CadDocument CadDocument;
extern const char* cadrs_version(void);
extern void        cadrs_string_free(char* s);
extern CadDocument* cadrs_doc_new(const char* name);
extern CadDocument* cadrs_doc_open(const char* path);
extern int         cadrs_doc_save(CadDocument* doc, const char* path);
extern void        cadrs_doc_free(CadDocument* doc);
extern char*       cadrs_exec(CadDocument* doc, const char* op_json);
extern char*       cadrs_exec_batch(CadDocument* doc, const char* ops_json);
extern char*       cadrs_frame(CadDocument* doc, const char* options_json);

int main(void) {
    printf("Cadrs %s\n", cadrs_version());

    CadDocument* doc = cadrs_doc_new("my-plan");
    if (!doc) return 1;

    const char* ops =
        "{\"ops\":["
        "{\"op\":\"layer.add\",\"name\":\"WALL\",\"color\":\"#1e293b\"},"
        "{\"op\":\"draw.rect\",\"from\":[0,0],\"to\":[200,120],\"layer\":\"WALL\",\"as\":\"room\"},"
        "{\"op\":\"draw.circle\",\"center\":[100,60],\"radius\":30,\"as\":\"table\"}"
        "]}";
    char* res = cadrs_exec_batch(doc, ops);
    printf("batch: %s\n", res);
    cadrs_string_free(res);

    char* frame = cadrs_frame(doc, "{\"width\":1280,\"height\":800,\"show_grid\":true}");
    printf("frame bytes: %zu\n", strlen(frame));
    cadrs_string_free(frame);

    cadrs_doc_save(doc, "plan.cad.json");
    cadrs_doc_save(doc, "plan.dxf");
    cadrs_doc_free(doc);
    return 0;
}
```

**Python (ctypes) sketch** — no compilation beyond the shared library:

```python
import ctypes, json
lib = ctypes.CDLL("./target/release/cadrs.dll")          # libcadrs.so on Linux
lib.cadrs_doc_new.restype = ctypes.c_void_p
lib.cadrs_exec.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
lib.cadrs_exec.restype = ctypes.c_void_p
lib.cadrs_string_free.argtypes = [ctypes.c_void_p]

doc = lib.cadrs_doc_new(b"plan")
ptr = lib.cadrs_exec(doc, json.dumps({"op": "draw.circle", "center": [0, 0], "radius": 10}).encode())
print(ctypes.string_at(ptr).decode()); lib.cadrs_string_free(ptr)
```

For **C#** use `[DllImport("cadrs")]` with `IntPtr` for `CadDocument*` / returned strings; for
**Node** use `koffi`/`ffi-napi` the same way. Always call `cadrs_string_free` on returned strings.

---

## 3. CLI as a subprocess (any language)

If you don't want to link anything, run the `cadrs` binary and talk JSON:

```text
cadrs apply plan.cad.json ops.json      # atomic edits
cadrs frame plan.cad.json --width 1280 --height 800 --selection room --grips --output frame.json
cadrs render plan.cad.json -o preview.png --width 1400 --height 1000 --view extents --grid
cadrs query pick plan.cad.json --at 100,60 --tol 10
cadrs query snap plan.cad.json --at 100,60 --radius 12
```

- `cadrs frame … --output frame.json` writes the **raw Frame JSON** (identical to `cadrs_frame`),
  which your UI can draw directly; stdout still carries the usual envelope.
- See [docs/CLI.md](CLI.md) for every command and flag, and [AGENTS.md](../AGENTS.md) for the
  AI-agent protocol (discover → apply → render/frame → verify).

---

## 4. Implementation notes

- **Coordinates & units**: documents carry a `Units` tag (`mm` default); world coordinates are plain
  `f64` pairs. Angles in ops/CLI are **degrees**; DXF TEXT rotation is stored in radians.
- **Paint order / layer `z`**: each `Layer` may carry a `"z"` property (set with `layer.add` / `layer.set`). `build_frame` sorts layers by `z` and paints each group in three passes (fills → hatch pattern lines → linework/text/dimensions); applications that batch `frame.primitives` in order get the stacking for free. A complete full-sheet drawing built this way is in [`examples/gallery/apartment_plan.py`](../examples/gallery/apartment_plan.py) (527 ops, 20 layered groups from floor patterns at `z=-10` to sheet annotations at `z=63`) — and a
dense electronics sheet in [`examples/gallery/pcb_hdi.py`](../examples/gallery/pcb_hdi.py) (3007
ops, 60 layers; 195 footprints, 557 pads, 318 vias, 1089 traces drawn with `draw.pcb_footprint` /
`draw.pcb_pad` / `draw.pcb_via` / `draw.pcb_trace` / `draw.pcb_pour`).
- **Selection**: `FrameOptions.selection` takes `ObjectId`s; select with `interaction::pick` /
  `pick_box`, or resolve aliases via `DrawingFile::resolve`.
- **Grips**: Cadrs highlights selected entities and can emit grip markers (`grips: true`) with
  `entity` + `at`; dragging is handled by the application — apply the edit through ops
  (`edit.move`, `edit.rotate`, …) and rebuild the frame.
- **Own renderer / GPU**: implement `render::renderer::Renderer` for immediate-mode replay, or batch
  `frame.primitives` (stroke polylines, fill polygons, markers) into your own vertex buffers. Two
  optional fields need handling in custom 2D back ends: `Stroke.dash` (split the polyline into
  on/off runs) and `Fill.holes` (fill `polygon` + `holes` together with the even-odd rule; on GPU
  use stencil or tessellate rings into triangles). Everything else — curves, dimension arrowheads,
  hatch pattern clipping, text (Latin strokes and CJK outline glyphs) — is already tessellated
  into plain screen-space strokes/fills by `build_frame`.
- **Text & fonts**: A–Z/a–z/0–9/punctuation use the built-in single-stroke vector font and need no
  font files. Other characters (CJK, etc.) are looked up at `build_frame` time from a system
  TrueType font via `ttf-parser` (`C:\Windows\Fonts\msyh.ttc|Deng.ttf|simhei.ttf|simsun.ttc`,
  macOS `PingFang.ttc|STHeiti Light.ttc|Arial Unicode.ttf`, Linux Noto Sans CJK/WenQuanYi/
  DroidSansFallbackFull/DejaVuSans); set `CADRS_FONT=/path/to/font.ttf|ttc` to force one, or
  `CADRS_FONT=off` to disable fallback. Glyph outlines arrive as `Fill` primitives, so
  the renderer does not need any font rasterizer. `bold` thickens stroke-font text only.
- **Rasterizer**: the built-in `Frame::to_raster` path renders strokes into a coverage buffer
  (max-blended per pixel for round caps/joins without double-blending), supports dashed strokes,
  even-odd multi-ring fills and supersampling 1–4; it is deterministic and dependency-free.
- **I/O**: `io::dxf::{export, import}` is an R12-style ASCII DXF reader/writer (see the exchange
  matrix in [CLI.md §4.11](CLI.md#411-io--import--export)); `io::svg::export` produces complete
  vector output, `io::svg::import` reads basic shapes.
- **Threading & determinism**: one `DrawingFile`/`CadDocument` per thread; batch ops and file writes
  are atomic; `Frame` building is pure (same document + options ⇒ identical display list geometry).

### Feature flags

| Feature | Default | Effect |
| --- | --- | --- |
| `ffi` | on | Compiles `src/ffi.rs` (`cadrs_*` C ABI). |
| `cli` | on | Compiles the `cadrs` binary (`required-features = ["cli"]`) and pulls `clap`. |
| `boolean` | on | Polygon boolean ops via `clipper2`. |
| `constraint`, `nurbs`, `polyline`, `ellipse` | on | Enable the corresponding geometry/constraint capabilities. |
| `geometry`, `math`, `data_structure`, `io`, `render`, `api`, `performance` | on | Compatibility names; core is always compiled. |
| `gpu` | **off** | Optional `wgpu` backend dependency; not needed for `Frame` / raster output. |

For a minimal build: `default-features = false, features = ["render", "io"]` (plus `"ffi"` if you
need C exports or `"cli"` for the binary).