# Cadrs

**A 2D CAD library written in Rust** — geometry, constraints, DXF/SVG/raster I/O, a
backend-independent display list, screen-space pick/box-select/osnap, a C ABI and a JSON CLI that AI
agents can drive.

[![CI](https://github.com/sksuii/cadrs/actions/workflows/ci.yml/badge.svg)](https://github.com/sksuii/cadrs/actions/workflows/ci.yml)
![version](https://img.shields.io/badge/version-2026.0.1227-blue)
![license](https://img.shields.io/badge/license-MIT-green)
![rust](https://img.shields.io/badge/rust-2021-orange)

English · [简体中文](README.zh-CN.md)

---

## 1. Preview

Rendered by Cadrs itself — every drawing below was created with `cadrs apply` and exported with
`cadrs render` (the last one is `examples/05_host_frame.rs` showing selection highlight, grips,
snap marker and grid):

![Gear reducer assembly sheet drawn with the Cadrs CLI at 10000x10000](docs/images/showcase-reducer-assembly-preview.png)
*Mechanical engineering sheet · 10000×10000 px — single-stage cylindrical gear reducer (JSQ-110, m=2, z1=21, z2=89, a=110 mm) assembly drawing: [`examples/gallery/reducer_assembly.py`](examples/gallery/reducer_assembly.py) derives every dimension from one parameter set and emits 847 ops over 42 `z`-ordered layers, applied in one atomic `cadrs apply` into 878 entities: front elevation (arched cover with stiffening ribs and lifting lugs, split flange with 18 M16 bolt heads/nuts, bearing caps with 6-bolt circles, inspection cover, breather, nameplate, oil sight glass, drain plug, anchor holes with `center_mark`s, dimension chains, datum features A/B, `surface_finish` Ra 3.2 and balloon 11), top view (flange with 18 hex bolt heads, inspection cover, Ø22/Ø38 shaft stubs with keyways, hidden cavity outline, section mark B–B, FCF concentricity Ø0.03 A B), full section B–B (ANSI31 cast-iron walls, oil sump with oil level, ANSI37 pinion/gear section with root and pitch lines, 6206/6208 deep-groove bearings with balls, stepped output shaft, end caps and seals, datum C, runout FCF 0.025 A, 7 balloons, dimension chains), detail C 2:1 (M16×60 bolted split joint with 45°/135° opposite hatching), gear parameter table (11 rows), technical requirements (9 clauses), 17-row parts list (BOM), kinematic diagram and revision block. Full-size `docs/images/showcase-reducer-assembly-10k.png` (10000×10000); preview `docs/images/showcase-reducer-assembly-preview.png`*

![Cloudwing International Airport T3 terminal architectural design sheet drawn with the Cadrs CLI at 10000x10000](docs/images/showcase-terminal-design-preview.png)
*Architectural design sheet · 10000×10000 px — Yunyi (Cloudwing) International Airport T3 terminal, a super-large airport building drawn on a 1000×1000 mm sheet by [`examples/gallery/terminal_design.py`](examples/gallery/terminal_design.py): 2441 ops over 57 `z`-ordered layers → 2455 entities after one atomic `cadrs apply`. Site plan (runway/taxiway/apron geometry, terminal footprint, landside traffic centre, parking, landscape), departures hall level plan (check-in islands with `draw.grid_bubble` column-grid bubbles, security lanes, boarding piers), concourse with gate seating and retail, roof plan (wave-form skylights, ANSI31/ANSI37 hatch), four elevations, two sections (roof shell, skylight, floor slabs, check-in hall), an exploded concourse detail, the new architectural annotation ops (`draw.grid_bubble`, `draw.level_mark`, `draw.north_arrow`, `draw.scale_bar`, `draw.index_symbol`, `draw.revision_cloud`), area/GFA schedule, design notes, legend, revision cloud, scale bar and title block. Full-size `docs/images/showcase-terminal-design-10k.png` (10000×10000); preview `docs/images/showcase-terminal-design-preview.png`*

![YC-2.0T inline-four turbocharged petrol engine assembly sheet drawn with the Cadrs CLI at 10000x10000](docs/images/showcase-engine-design-preview.png)
*Power-machinery sheet · 10000×10000 px — YC-2.0T 2.0 L inline-four turbocharged gasoline engine assembly drawing ([`examples/gallery/engine_design.py`](examples/gallery/engine_design.py)), dimensioned to the millimetre and driven by one parameter set (bore 86 × stroke 86 mm, 1998 mL, CR 10.5:1, 185 kW @ 5500 r/min, 380 N·m @ 1500–4000 r/min, timing chain 44/22 teeth): 2099 ops over 90 `z`-ordered layers → 2009 entities. Longitudinal section 1:1 (block, head, water jacket, 4 cylinders with pistons/rings/pins/conrods/crank/counterweights, 5 main bearings with shells, DOHC valvetrain, injectors, chain case, water pump, damper, flywheel and housing, oil pan/sump/strainer), cross-section A—A 1:2, piston–connecting-rod assembly 1:1, timing-chain layout 1:2 (cam/crank sprockets, tensioner, guides, chain links), balloons ①–⑪ matched to the parts list, technical data table, clearance & tightening-torque table, full-load torque/power curves, design notes, BOM, sign-off strip and title block. Full-size `docs/images/showcase-engine-design-10k.png` (10000×10000); preview `docs/images/showcase-engine-design-preview.png`*

![HDC-2030 ultra-dense 6-layer 1+4+1 HDI PCB design and fabrication sheet drawn with the Cadrs CLI at 10000x10000](docs/images/showcase-pcb-preview.png)
*Electronics / PCB sheet · 10000×10000 px — HDC-2030 ultra-dense wireless sensor core board: a 20×30 mm, 6-layer 1+4+1 HDI PCB drawn at 3:1 on a 260×190 mm sheet by [`examples/gallery/pcb_hdi.py`](examples/gallery/pcb_hdi.py): 3007 ops over 60 `z`-ordered layers → 6989 entities after one atomic `cadrs apply`, built entirely from the five new PCB semantic ops (`draw.pcb_footprint` ×181, `draw.pcb_via` ×888, `draw.pcb_trace` ×616, `draw.pcb_pour` ×2, `draw.pcb_pad` ×16). 195 placements (51 top + 128 bottom + 16 test points: BGA-64, QFN-24, WLCSP-16, RF QFN-40, SOT-23-5, DFN-6 ×2, crystals ×2, FPC-30, USB-C 16P, 0603/0402/0201 passives, tactile switches), 557 pads, 318 vias (152 laser microvias L1–L2/L5–L6, 28 fan-out, 25 thermal, 47 buried L2–L5, 66 through), 1089 trace/copper segments. Top view (L1 + silk: BGA/QFN fan-out with via-in-pad, RF shield fence + antenna keep-out + 2.4 GHz meander, D+/D− 90 Ω pair, VBUS/3V3 power stage, fiducials FID1–4, 20 castellations), bottom view (L6 + silk: 0201 decoupling fields, bus stubs, TP1–TP16, SW1/SW2), inner layers 1:1 four-up (L2 GND / L3 signal + impedance routing with length-matched meanders / L4 split power 0V9·1V8·3V3·RF-3V3 / L5 GND), details A 7.5:1 (BGA-64 fan-out & via-in-pad), B 6:1 (USB-C 16P), C 8:1 (castellated edge), 11-layer 1.000 mm stack-up section 28:1, material table, drill table, via legend, design rules, impedance table, DRC card, BOM (195 placements), fabrication notes and title block. Full-size `docs/images/showcase-pcb-10k.png` (10000×10000); preview `docs/images/showcase-pcb-preview.png`*

![A3 apartment floor plan drawn with the Cadrs CLI](docs/images/showcase-apartment-plan.png)
*Complex engineering sheet — an A3 residential floor plan generated by [`examples/gallery/apartment_plan.py`](examples/gallery/apartment_plan.py): 527 ops (25 furniture/fixture block definitions, 43 block inserts) applied in one atomic `cadrs apply` into 264 top-level entities — solid-filled 240/120 walls, triple-line windows, 7 swing doors + sliding door, continuous wood/tile hatch floors, a holed runner-rug border, 25 furniture & fixture blocks, dimension chains + overall dimensions, leader notes, north arrow, design notes, legend, area table and title block. `docs/images/showcase-apartment-plan.png`*

![Frame display list with selection, grips and snap marker](docs/images/host-frame.png)
*Display list — `Frame` output with selection (`SELECTION_COLOR`), grip markers, snap marker, grid, round-cornered selection and clipped hatch lines. `docs/images/host-frame.png`*

> `render::frame::build_frame` returns a display list in screen pixels — `Stroke` / `Fill` / `Marker`
> primitives in paint order — ready for any rendering backend: Direct2D / Skia / wgpu / Canvas.

---

## 2. Why Cadrs

- **Pure Rust, zero C dependencies** — `cargo add cadrs` and start building; no C toolchain or
  native libraries required. Optional `clipper2` (boolean ops) and `wgpu` (off by default) are the
  only non-trivial dependencies.
- **Three ways to use it, one core** — use the `cadrs` Rust crate directly, call the C ABI shared
  library from C/C#/Python/Node, or run the JSON CLI. All three share the same `Document`, 72-op
  JSON engine and `Frame` display list.
- **From geometry to final output in one API** — `Document` model → `render::frame::Frame` display
  list → SVG or PNG/JPEG/WebP/BMP raster, plus symmetric DXF/JSON/SVG import/export and an 18-kind
  constraint solver.
- **Drafting-grade rendering** — linetype dash patterns (DASHED / HIDDEN /
  CENTER / DASHDOT / DOTTED / PHANTOM, entity override over layer), clipped hatch patterns
  (ANSI31/ANSI37/GRID/CROSS/… + custom spacing/angle) with multi-ring `holes` (even-odd cut-outs and
  glyph counters), layer stacking order `z` (floor patterns → furniture/wall fills → openings →
  dimensions → labels → sheet), filled dimension arrows with auto text height, dimension chains and
  text overrides, leaders with solid arrowheads, rounded-rectangle drawing (`fillet`), and a
  coverage-buffer antialiased rasterizer. Latin text uses the built-in stroke font (uppercase and
  lowercase a–z, digits and engineering symbols `± × ≤ ≥ [ ]`); CJK and other scripts fall back to
  system TrueType outlines (`ttf-parser`, override via `CADRS_FONT`). Mechanical drafting symbols are
  first-class ops: `draw.center_mark` (circle + protruding CENTER-line cross),
  `draw.datum` (datum feature letter box, filled triangle and leader), `draw.surface_finish`
  (material-removal ∨ + shelf + Ra text), `draw.fcf` (feature control frame with 14 GD&T symbol
  kinds and optional leader) and `draw.balloon` (part-number balloon with leader and solid arrow).
  Architectural drafting symbols are built in too: `draw.grid_bubble` (grid-axis bubble with optional
  axis tail), `draw.level_mark` (elevation triangle + shelf + value), `draw.north_arrow`,
  `draw.scale_bar` (graphic scale bar with ticks and labels, optional 1:n step), `draw.index_symbol`
  (detail/section reference bubble with optional leader) and `draw.revision_cloud` (rectangular or
  arbitrary polyline revision cloud). PCB drafting is first-class too: five `draw.pcb_*` ops cover
  pads, vias (through/blind/buried/micro), width-controlled traces, copper pours with keep-outs and
  thermal-relief spokes, and parametric footprints (chip / dual / quad / BGA / FPC / USB-C / crystal)
  that expand into pads, silkscreen, pin-1 mark, refdes and courtyard — dense 20×30 mm boards with
  ~200 parts, hundreds of vias and >1000 trace segments are a single atomic batch.
  `cadrs query text-size` / `query.text_size` measures text
  layout (width, total height, line count) with the same glyph-width table the renderer uses, so
  generated tables and labels can be fitted without guessing.
- **Built for AI agents** — the `cadrs` CLI is JSON in / JSON out (stable `{ok, command, data|error}`
  envelope, machine-readable `cadrs ops` schema, atomic `apply` batches with rollback and
  `op_index`). An agent can design, verify and export a drawing without any GUI or screenshot loop
  (see [AGENTS.md](AGENTS.md)).
- **Interactive by design** — `interaction::{pick, pick_box, snap}` provides screen-space hit
  testing, window/crossing selection and object snap; `FrameOptions` drives selection highlight,
  grips and snap markers in the display list.

---

## 3. Quick start · CLI (30 seconds)

```powershell
cargo install --path . --bin cadrs          # or: cargo build --release --bin cadrs
cadrs doctor

cadrs doc new plan.cad.json --name "Plan A" --units mm

# One atomic batch: create layers, walls, door, furniture, text and a dimension
@'
{"ops":[
  {"op":"layer.add","name":"WALL","color":"#1e293b","line_weight":0.5},
  {"op":"layer.add","name":"DOOR","color":"#b45309"},
  {"op":"layer.add","name":"FURN","color":"#1d4ed8"},
  {"op":"layer.add","name":"RUG","color":"#94a3b8","line_weight":0.2},
  {"op":"draw.rect","from":[0,0],"to":[600,420],"layer":"WALL","as":"shell"},
  {"op":"draw.line","from":[250,0],"to":[250,110],"layer":"WALL"},
  {"op":"draw.arc","center":[250,180],"radius":70,"start":-90,"end":0,"layer":"DOOR"},
  {"op":"draw.line","from":[250,180],"to":[320,180],"layer":"DOOR"},
  {"op":"draw.hatch","boundary":[[54,114],[208,114],[208,184],[54,184]],"pattern":"ANSI31","scale":3.2,"layer":"RUG","as":"rug"},
  {"op":"draw.rect","from":[30,42],"to":[202,98],"fillet":6,"layer":"FURN","as":"sofa"},
  {"op":"draw.circle","center":[100,60],"radius":30,"layer":"FURN","as":"table"},
  {"op":"draw.text","at":[44,104],"text":"客厅 LIVING ROOM","height":11,"layer":"WALL"},
  {"op":"draw.dim_linear","p1":[0,0],"p2":[600,0],"at":[300,-42],"layer":"WALL"}
]}
'@ | Set-Content -Encoding utf8 ops.json

cadrs apply plan.cad.json ops.json
# {"ok":true,"command":"apply","data":{"applied":13,"aliases":{"shell":"e1","rug":"e2","sofa":"e3",...},...}}

cadrs render plan.cad.json -o plan.png --width 1400 --height 1000 --view extents --supersample 2 --grid
cadrs frame  plan.cad.json --width 1280 --height 800 --selection shell --grips --pretty --output frame.json
cadrs io export plan.cad.json -o plan.dxf
cadrs query measure area plan.cad.json --targets shell
```

Every command prints one JSON envelope (`{"ok":true,"command":"…","data":{…}}`, or
`{"ok":false,"command":"…","error":{"code","message","hint"?,"op_index"?}}`) and exits `0` success /
`1` domain error / `2` usage error. A failed batch never modifies the drawing file.

---

## 4. Use Cadrs in Rust

### Rust — 15 lines to a display list

```rust
use cadrs::app::{exec_single, DrawingFile};
use cadrs::data_structure::Units;
use cadrs::render::frame::{build_frame, FrameOptions};
use serde_json::json;

let mut file = DrawingFile::new("plan".to_string(), Units::Millimeters);
exec_single(&mut file, &json!({"op": "layer.add", "name": "WALL", "color": "#1e293b"})).expect("layer");
exec_single(&mut file, &json!({"op": "draw.rect", "from": [0, 0], "to": [200, 120], "layer": "WALL", "as": "room"})).expect("rect");
exec_single(&mut file, &json!({"op": "draw.circle", "center": [100, 60], "radius": 30, "as": "table"})).expect("circle");

// Fit the drawing into a 1280x800 window and build the screen-space display list.
let mut opts = FrameOptions::new(1280, 800);
opts.viewport = cadrs::app::ViewState::fit_bbox(0.0, 0.0, 200.0, 150.0, 1280.0, 800.0, 0.08)
    .viewport(1280.0, 800.0);
let frame = build_frame(&file.doc, &opts);

// Hand `frame.primitives` (Stroke / Fill / Marker in paint order) to your GPU or Skia backend:
//   Stroke { points, closed, color, width_px, layer, entity, role, dash }  // dash: screen-px dash pattern
//   Fill   { polygon, holes, color, layer, entity }                        // holes: extra rings (even-odd)
// Layers are painted bottom-up by their `z` property; within each z group all fills are emitted
// before hatch pattern lines, and all patterns before linework/text/dimension strokes.
// …or replay it into any backend implementing `cadrs::render::renderer::Renderer`:
// frame.paint(&mut my_renderer);
// …or export it directly:
// let svg = frame.to_svg();
// let png = frame.to_raster(&cadrs::io::raster::RasterOptions::with_format(cadrs::io::raster::RasterFormat::Png));
```

Mouse interaction uses the same `Viewport`:

```rust
use cadrs::interaction::{pick, pick_box, snap, BoxMode, SnapConfig};

let hit = pick(&file.doc, &vp, mouse_x, mouse_y, 8.0);                       // Option<Hit { entity, point_world, dist_px }>
let hits = pick_box(&file.doc, &vp, x1, y1, x2, y2, BoxMode::Crossing);       // Vec<Hit>
if let Some(s) = snap(&file.doc, &vp, mouse_x, mouse_y, 12.0, &SnapConfig::all().with_intersections(true)) {
    opts.snap_marker = Some(cadrs::render::frame::SnapMarker::new(
        s.point_world.x, s.point_world.y, cadrs::interaction::marker_kind_for_snap(s.snap_type)));
}
// then rebuild the frame for the next paint
```

### C ABI (C / C++ / C# / Python / Node)

```c
CadDocument* doc = cadrs_doc_new("my-plan");
char* res = cadrs_exec_batch(doc,
    "{\"ops\":[{\"op\":\"draw.rect\",\"from\":[0,0],\"to\":[200,120],\"as\":\"room\"}]}");
/* res = {"ok":true,"data":{...}} — free with cadrs_string_free(res) */
char* frame_json = cadrs_frame(doc, "{\"width\":1280,\"height\":800,\"show_grid\":true}");
cadrs_string_free(frame_json);
cadrs_doc_save(doc, "plan.cad.json");
cadrs_doc_free(doc);
```

Build the shared library with `cargo rustc --release --lib --crate-type cdylib`. Full function
reference, memory rules, C/Python examples and a complete application loop are in
[docs/USAGE.md](docs/USAGE.md).

---

## 5. CLI cheat sheet

All commands operate on a `.cad.json` drawing. `<FILE>` is the drawing path; `<T>` is an entity alias
(`e1`, `room`, …) or UUID; points are `X,Y`; angles are degrees. Full reference:
[docs/CLI.md](docs/CLI.md).

| Group | Commands |
| --- | --- |
| `doc` | `new` `info` `set` `audit` `stats` |
| `layer` | `add` `set` `del` `list` `current` |
| `draw` | `line` `polyline` `rect` `polygon` `circle` `arc` `ellipse` `point` `text` `spline` `solid` `hatch` (`--hole` repeatable) `dim linear\|aligned\|radial\|diameter\|angular\|chain` (`--text/--prefix/--suffix`) `leader` (solid arrowhead) · mechanical symbols: `center-mark` `datum` `surface-finish` `fcf` `balloon` · architectural symbols: `grid-bubble` `level-mark` `north-arrow` `scale-bar` `index-symbol` `revision-cloud` · PCB: `pcb-pad` `pcb-via` `pcb-trace` `pcb-pour` `pcb-footprint` |
| `edit` | `move` `copy` `rotate` `scale` `mirror` `offset` `trim` `extend` `fillet` `chamfer` `array` `explode` `set` `erase` |
| `block` | `define` `insert` `list` `explode` |
| `constraint` | `add` `list` `remove` `solve` (18 kinds: coincident, horizontal, vertical, parallel, perpendicular, tangent, concentric, equal-length, equal-radius, midpoint, point-on-line, point-on-circle, point-on-arc, symmetric, angle, collinear, parallel-x, parallel-y) |
| `query` | `list` `get` `bbox` `measure distance\|angle\|area\|radius\|perimeter` `pick` `snap` `text-size` |
| `view` | `set` `extents` `show` |
| `render` | `render <FILE> -o out.(png\|jpg\|jpeg\|webp\|bmp\|svg)` with `--width/--height/--bg/--padding/--line-width/--view/--grid/--grid-step/--no-layer-color/--supersample` |
| `frame` | `frame <FILE>` with `--width/--height/--view/--grid/--selection/--grips/--snap-marker/--bg/--output/--pretty` |
| `io` | `io import <in.dxf\|in.svg> -o out.cad.json [--force]` · `io export <FILE> -o out.(dxf\|svg\|json\|cadr\|png\|jpg\|webp\|bmp)` |
| `history` | `undo` `redo` `log` (20 snapshots max) |
| automation | `apply <FILE> <ops.json \| -> [--dry-run]` · `run <FILE> <script>` · `shell <FILE>` |
| meta | `ops [--pretty]` · `version` · `doctor` |

---

## 6. Agent integration

Cadrs is designed so an AI agent with only a shell can draft, edit, verify and export drawings.

1. **Discover** — `cadrs ops` returns a JSON array with the schema of all 72 ops
   (`name`, `params[{name,type,required,default,unit,example}]`, `returns`). `cadrs <group> --help`
   documents the CLI flags.
2. **Plan & apply** — write an ops JSON batch and run `cadrs apply plan.cad.json ops.json`. The batch
   is atomic: on error you get `error.code`, `error.message`, `error.hint` and `error.op_index`,
   and the file is unchanged.
3. **Verify** — `cadrs doc audit`, `cadrs query list/bbox/measure`, and a visual check via
   `cadrs render … -o preview.png` (for multimodal agents) or `-o preview.svg` (crisp vector) or
   `cadrs frame … --pretty` for exact screen coordinates. Live preview while editing is not a CLI
   command: it is the library API `cadrs::preview` (`render_ansi`, `render_svg`,
   `LiveSvgWatcher`) for host programs that keep an ANSI terminal or a browser page in sync.
4. **Deliver** — `.cad.json` + PNG/SVG preview + DXF export.

```text
plan → cadrs ops (schema) → apply (atomic) → doc audit / query / render (verify) → fix & repeat → io export
```

Prompt template (also in [AGENTS.md](AGENTS.md)):

```text
You are a CAD drafting agent driving the `cadrs` CLI (a 2D CAD library written in Rust, JSON in / JSON out).
Goal: {what to draw, units, dimensions}
1. Run `cadrs ops` to read the op schema; never guess op fields.
2. Create with `cadrs doc new <file> --units mm`; mutate with `cadrs apply <file> <ops.json>` (atomic).
3. Use aliases ("as": "room", "base", …) for every important entity; angles are degrees; points are [x, y].
4. Check "ok" after every call; on failure read error.code / error.hint / error.op_index and resubmit the fixed batch.
5. Verify with `cadrs doc audit`, `cadrs query measure`, and `cadrs render <file> -o preview.png --width 1400 --height 1000`.
6. Deliver .cad.json, preview.png and (if asked) a DXF export; report aliases and key measurements.
```

Read [AGENTS.md](AGENTS.md) for the full protocol, recipes (floor plan, parametric constraints,
queries, display list), error-code playbook and known limits.

---

## 7. Features & data exchange support

### Core capabilities

| Area | What is included |
| --- | --- |
| Geometry | Lines, polylines, polygons, rounded rectangles (`draw.rect` with `fillet`), circles, arcs, ellipses, splines (NURBS), points, text (multiline, left/center/right/middle, width factor, bold/italic/underline), solids, hatches (solid fill or clipped line patterns, multi-ring `holes` with even-odd cut-outs), dimensions (linear/aligned/radial/diameter/angular/chain; auto text height, filled arrows, `text`/`prefix`/`suffix` overrides), leaders with solid arrowheads, mechanical annotation symbols (center marks, datum features, surface finish Ra, feature control frames for 14 GD&T characteristics, balloon callouts), architectural annotation symbols (grid-axis bubbles, level marks, north arrows, scale bars, detail/section index symbols, revision clouds), blocks with references |
| PCB | Five PCB semantic ops: `draw.pcb_pad` (roundrect/rect/circle/oval pads, rotation, optional drill & outline layer), `draw.pcb_via` (kind `through`/`blind`/`buried`/`micro`: annular ring + drill cut-out + radial highlight), `draw.pcb_trace` (per-segment filled copper with width, round/square/butt caps, round/miter joints), `draw.pcb_pour` (solid or patterned pour polygon with boundary `holes`, circular `keepouts`, even-odd cut-outs and `thermals` spokes), `draw.pcb_footprint` (parametric chip/dual/quad/bga/fpc/usb_c/crystal: pad arrays, silkscreen body + pin-1 mark, refdes placement, courtyard, thermal vias, fan-out microvias, polarity band); CLI subcommands `cadrs draw pcb-pad\|pcb-via\|pcb-trace\|pcb-pour\|pcb-footprint` |
| Editing | Move, copy, rotate, scale, mirror, offset (line/circle/arc/polyline), trim, extend, fillet, chamfer, rectangular/polar array, explode, layer/color/linetype/line-weight change, erase |
| Constraints | 18 kinds, damped Gauss-Newton solver (handles parallel/perpendicular from degenerate starts), fixed entities, atomic write-back, validation on add |
| Model | Documents, units (mm/cm/m/km/in/ft/mi), layers (color, line weight, linetype, draw order `z`, visible/locked/frozen), blocks, aliases, per-document undo/redo (20), stored view |
| Rendering | `Frame` display list (screen space, colors, layer filter, grid + axes, selection, grips, snap markers, 12 marker kinds; dashed strokes + multi-ring fills), per-layer `z` groups painted bottom-up (fills → hatch pattern lines → linework), linetypes (DASHED/HIDDEN/CENTER/DASHDOT/DOTTED/PHANTOM), hatch patterns (ANSI31/ANSI37/GRID/CROSS/ISO/… or fallback 45° lines, clipped even-odd to boundary with holes), rounded-corner joins, device-space adaptive circle tessellation (12–72 segments by on-screen radius), fast even-odd span clipping for pours with many holes, bold/italic/underline/multiline text, system outline-font fallback for CJK, SVG export, PNG / JPEG / WebP / BMP raster with coverage-buffer antialiasing (padding, line width, supersampling 1–4, arbitrary output size), pluggable `Renderer` trait |
| Interaction | `pick`, `pick_box` (window / crossing), `snap` (endpoint, midpoint, center, node, quadrant, intersection, perpendicular, tangent, nearest, extension) |
| Interfaces | Rust library (`cadrs`), C ABI (`ffi`, 15 `cadrs_*` functions, `catch_unwind` protected), `cadrs` JSON CLI |

### Data exchange matrix

| Format | Export | Import |
| --- | --- | --- |
| Native `.cad.json` / `.cadr` | ✅ atomic JSON (document + aliases + undo/redo + constraints + view) | ✅ |
| DXF (R12-style ASCII) | ✅ native `LINE` `CIRCLE` `ARC` `POINT` `POLYLINE` `TEXT` `SOLID` `INSERT`; header `$INSUNITS`/`$EXTMIN`/`$EXTMAX`; `LAYER` table with ACI color, linetype (6), lineweight (370), hidden flag; entity color override (62); deterministic output. `ELLIPSE`/`SPLINE`/`DIMENSION` are decomposed to `POLYLINE`; solid `HATCH` → `SOLID` triangles | ✅ native entities round-trip; layer properties restored; `ELLIPSE`/`SPLINE`/`DIMENSION` come back as polylines, solid hatch as `SOLID`; unknown records and `HATCH`/`DIMENSION`/`3DFACE`/`VIEWPORT`/`XLINE`/`MTEXT` are skipped safely; malformed input returns an error (never panics) |
| SVG | ✅ strokes, dashed strokes (`stroke-dasharray`), fills with holes (`fill-rule="evenodd"`), clipped hatch pattern lines, markers, layer/entity colors, vector text + outline glyph paths, grid | ✅ basic shapes: `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon`, `path` (text not imported) |
| PNG / JPEG / WebP / BMP | ✅ via `render` / `io export` / `Frame::to_raster` | — |
| PDF / EPS / DWG | ❌ not supported (`E_UNSUPPORTED`, hint lists supported formats) | ❌ |

**Raster options:** width/height, background, padding, line width multiplier, supersample 1–4,
color-by-layer or contrast ink. **DXF caveat:** colors are quantized to the nearest ACI palette
index; pattern hatches are not written as native `HATCH`.

---

## 8. Examples

Run with `cargo run --example <name>`:

| Example | File | What it shows |
| --- | --- | --- |
| `quickstart` | [`examples/01_quickstart.rs`](examples/01_quickstart.rs) | Create a `DrawingFile`, run an op batch, compute bbox, export DXF text, build an 800×500 `Frame`, rasterize PNG + SVG into `target/examples-output/` |
| `dxf_roundtrip` | [`examples/02_dxf_roundtrip.rs`](examples/02_dxf_roundtrip.rs) | Build a `Document` with 6 native entity types, export DXF, re-import, verify geometry and layer idempotence |
| `render_png` | [`examples/03_render_png.rs`](examples/03_render_png.rs) | Display list with grid + fills + text → PNG, 2× supersampled PNG and SVG, with raster options |
| `constraint_solve` | [`examples/04_constraint_solve.rs`](examples/04_constraint_solve.rs) | Parallel + perpendicular constraints with a fixed base, solve, verify angles |
| `host_frame` | [`examples/05_host_frame.rs`](examples/05_host_frame.rs) | A miniature CAD application loop: ops (rounded furniture, ANSI31 hatch rug, CJK label) → `FrameOptions` (selection, grips, snap marker, grid) → custom `Renderer` replay, JSON size; pass a path to also write a preview PNG (`cargo run --example host_frame -- docs/images/host-frame.png`) |

### Example gallery · complex CLI drawing

[`examples/gallery/apartment_plan.py`](examples/gallery/apartment_plan.py) is a stdlib-only Python generator that parameterises a complete A3 residential floor plan into 527 ops ([`examples/gallery/apartment_plan.ops.json`](examples/gallery/apartment_plan.ops.json)) and lets the CLI do all the drawing — no plotting library involved:

```powershell
python examples/gallery/apartment_plan.py
cargo run --bin cadrs -- doc new examples/gallery/apartment_plan.cad.json --name "滨江公寓 A 户型 · 平面布置图" --units cm
cargo run --bin cadrs -- apply examples/gallery/apartment_plan.cad.json examples/gallery/apartment_plan.ops.json
cargo run --bin cadrs -- render examples/gallery/apartment_plan.cad.json -o docs/images/showcase-apartment-plan.png --width 1820 --height 1300 --view extents --padding 10 --supersample 2
```

The script doubles as a tour of the op vocabulary: 25 `block.define` definitions (beds, sofa, dining set, wardrobes, sanitary ware, cooktop, plants…) and 43 `block.insert` references, `layer.add` `z` stacking, `draw.hatch` with `holes` (both solid and pattern), `draw.dim_chain` continuous chains and `draw.dim_linear` text overrides, `draw.solid` walls, 7 swing-door arcs, a sliding door and triple-line windows, plus title block, legend, area table and north arrow.

[`examples/gallery/reducer_assembly.py`](examples/gallery/reducer_assembly.py) is the second full-sheet example — a single-stage gear reducer (JSQ-110) assembly drawing on a square 1000×1000 mm sheet (A0+), likewise emitting only an op JSON (847 ops, 42 layers, 878 entities after apply) that the CLI can render all the way up to 10000×10000:

```powershell
python examples/gallery/reducer_assembly.py
cargo run --bin cadrs -- doc new examples/gallery/reducer_assembly.cad.json --name "JSQ-110 单级圆柱齿轮减速器 · 装配图" --units mm
cargo run --bin cadrs -- apply examples/gallery/reducer_assembly.cad.json examples/gallery/reducer_assembly.ops.json
cargo run --bin cadrs -- render examples/gallery/reducer_assembly.cad.json -o docs/images/showcase-reducer-assembly-10k.png --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0
```

The generator keeps one parameter set as the single source of truth (m=2, z1=21, z2=89 → a=110 mm, d1/d2=42/178, da=46/182, df=37/173, i=4.238, n1=1450 → n2≈342 r/min) so the gear table, BOM, callouts, dimensions and drawn geometry always agree — 6206/6208 bearing envelopes, gear tip/root circles, shaft steps, keyways and 18 M16 flange bolts are all sized from it. It highlights mechanical-drafting composition: 42 layers stacked by `z` from bottom to top (view fills 0–3.5 → hatching 4 → oil 5–6 → gear 7–8 → bearings 9–10 → shaft 11–12 → end caps 17–18 → outlines 20–22 → centre/hidden lines 23–24 → dimensions 30 → text 40 → table headers 39.5 → balloons 42/43 → frame/title block 50–53) so the shaft hides the bearing, the bearing hides the wall hatch and the caps hide shaft and wall purely through layer stacking; `draw.hatch` `angle` turns mating-part hatching into 45°/135°; the five mechanical-symbol ops cover center marks, datum targets A/B/C, surface finishes Ra 3.2 / Ra 1.6, coaxiality Ø0.03 and circular runout 0.025 frames, and 8 numbered balloons; Chinese technical notes, gear parameter table, BOM and title block mix the TrueType fallback with the built-in stroke font (lowercase `mm`, `kW`, `r/min`, `z1=21` render true lowercase). Note: a pure-white `#ffffff` layer colour falls back to contrast ink, so white text must pass `"color": "#ffffff"` explicitly on `draw.text`.

[`examples/gallery/pcb_hdi.py`](examples/gallery/pcb_hdi.py) is a 3007-op electronics sheet — the HDC-2030 ultra-dense 6-layer 1+4+1 HDI PCB (20×30 mm board at 3:1 on a 260×190 mm sheet, 60 layers, 6989 entities after apply, rendered at 10000×10000). A small geometry model mirrors `draw.pcb_footprint` to run a zero-conflict placement checker over 195 parts, then emits only PCB ops: footprints, pads, 318 vias of five kinds, 1089 copper segments, two pours with pad/via keep-outs and thermal spokes. The sheet packs top & bottom assembly views, a 1:1 four-up inner-layer set (GND planes with antipads, a length-matched signal layer, a split power plane), three enlarged details (BGA fan-out 7.5:1, USB-C 6:1, castellated edge 8:1), via legend, drill table, design-rule & impedance tables, DRC card, 28:1 stack-up section, material table, BOM, fabrication notes and title block:

```powershell
python examples/gallery/pcb_hdi.py
cargo run --bin cadrs -- doc new examples/gallery/pcb_hdi.cad.json --name "HDC-2030 超密集无线传感核心板 · PCB 设计与制造图" --units mm
cargo run --bin cadrs -- apply examples/gallery/pcb_hdi.cad.json examples/gallery/pcb_hdi.ops.json
cargo run --bin cadrs -- render examples/gallery/pcb_hdi.cad.json -o docs/images/showcase-pcb-10k.png --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0 --bg "#ffffff"
```

[`examples/gallery/terminal_design.py`](examples/gallery/terminal_design.py) is a 2441-op architectural sheet — Yunyi (Cloudwing) International Airport T3 terminal (1000×1000 mm sheet, 57 layers, 2455 entities, rendered at 10000×10000): site plan, departures level, concourse, roof plan, four elevations, two sections and an exploded detail, all from one parameter block (grid bays, floor heights, roof shell profile); it exercises the architectural ops (`draw.grid_bubble`, `draw.level_mark`, `draw.north_arrow`, `draw.scale_bar`, `draw.index_symbol`, `draw.revision_cloud`) together with layered `z` stacking, hatched site/roof fills, multi-ring hatch `holes`, dimension chains and a full title block.

[`examples/gallery/engine_design.py`](examples/gallery/engine_design.py) is a 2099-op power-machinery sheet — the YC-2.0T 2.0 L inline-four turbocharged petrol engine assembly drawing (bore/stroke 86×86 mm, displacement 1998 mL, CR 10.5:1, 185 kW @ 5500 r/min, 380 N·m peak torque, DOHC 16 valves, timing chain 44/22 teeth). Every coordinate is derived from one parameter set (BORE, STROKE, ROD_L, CYL_PITCH, mains, head/block/deck heights, cam/chain radii, torque curve), and the four `z`-ordered paint strata — structural fills → cavity erasers → structural outlines → moving parts → annotations — let pistons, rods, crank, shells, valves and camshafts occlude the sectioned block, head and water jacket purely through layer stacking. The sheet carries a 1:1 longitudinal section, A—A cross-section 1:2, piston–connecting-rod assembly 1:1, timing-chain layout 1:2, balloons ①–⑪ matched to an 11-row BOM, a technical-data table, a clearance/tightening-torque table, full-load torque/power curves, design notes and a title block; render it at 10000×10000 with the same `cadrs render … --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0` command.

---

## 9. Architecture

```mermaid
flowchart LR
    subgraph App["Application / viewer / AI agent"]
        UI["UI / GPU / Skia / Canvas"]
        AG["AI agent / script"]
    end

    subgraph Core["Cadrs core (pure Rust)"]
        DOC["data_structure::Document<br/>entities · layers · blocks · properties"]
        OPS["app op engine<br/>72 JSON ops · atomic batch · undo ×20"]
        SESSION["app::DrawingFile<br/>.cad.json · aliases · constraints · view"]
        SOLVE["constraint solver<br/>18 kinds · Gauss-Newton"]
        TESS["render::tessellation<br/>curves → screen polylines / fills"]
        FRAME["render::frame::build_frame<br/>FrameOptions → Frame"]
        TERM["render::terminal / cadrs::preview<br/>ANSI frames · live SVG viewer (library API)"]
        INTER["interaction<br/>pick · box-select · osnap"]
        IO["io<br/>DXF · SVG · raster PNG/JPEG/WebP/BMP"]
        FFI["ffi<br/>C ABI cadrs_*"]
        CLI["bin cadrs<br/>JSON CLI"]
    end

    SESSION --> DOC
    SESSION --> OPS
    OPS --> DOC
    OPS --> SOLVE
    SOLVE --> DOC
    DOC --> TESS --> FRAME
    FRAME -- "Primitive::{Stroke, Fill, Marker}" --> UI
    FRAME --> IO
    FRAME --> TERM
    UI -- "mouse · selection · snap marker" --> INTER
    INTER --> DOC
    UI -- "edit ops" --> OPS
    AG --> CLI --> SESSION
    FFI --> SESSION
    UI -. "C ABI" .-> FFI
```

Key design points:

- **One op engine, three entry points.** The CLI, the C ABI and Rust callers all execute the same
  `app::exec_op` / `exec_single` / `exec_batch` functions against a `DrawingFile`; behavior, error
  codes and undo semantics are identical everywhere.
- **Renderer-agnostic display list.** `render::frame` produces screen-space `Stroke` / `Fill` /
  `Marker` primitives; applications choose their own back end. Built-in SVG and raster back ends
  consume the same `Frame` (`Frame::to_svg`, `Frame::to_raster`), `render::terminal` encodes the
  same raster pipeline into ANSI truecolor half-block text, and `Frame::paint` bridges to
  immediate-mode `Renderer` implementations. Live preview is a library API (`cadrs::preview`),
  not a CLI command: `render_ansi` / `render_svg` produce a frame on demand, and `LiveSvgWatcher`
  polls the drawing file, rewrites a vector SVG atomically and serves it through an
  auto-refreshing `.html` viewer page (wheel zoom, drag pan, double-click reset).
- **Multithreaded, deterministic rendering.** Frame building (≥ 48 entities), `document_bbox`
  (≥ 64 entities), horizontal-strip rasterization and per-row downsampling use every core
  (`std::thread::scope`, zero extra dependencies); `CADRS_THREADS=N` caps the worker count, and
  1-thread vs N-thread output is byte-identical.
- **Persistence cost decoupled from history depth.** Undo/redo snapshots inside `.cad.json` are
  kept as compact raw JSON and parsed lazily: opening a drawing skips history parsing, a mutating
  command re-serializes only the current document, and undo/redo hydrate one snapshot on demand.
- **Drafting-grade primitives.** `render::tessellation` turns curves into strokes and fills, clips
  hatch pattern line families to entity boundaries (even-odd rings), expands dimension arrows and
  text outlines, and consults `text::outline_font` for non-Latin glyphs; the raster back end
  accumulates a coverage buffer so strokes and joins antialias without double-blending.
- **Interaction lives beside rendering.** `interaction` takes the same `Viewport` that built the
  frame, so hit-testing, box selection and object snap match what the user sees pixel-for-pixel.
- **Atomic by default.** Batch ops run in one transaction with rollback; file writes use temp +
  rename; read-only ops never touch undo history.

More detail: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (layered topology) and
[docs/USAGE.md](docs/USAGE.md) (usage guide).

---

## 10. Documentation

| Document | Contents |
| --- | --- |
| [docs/CLI.md](docs/CLI.md) | Complete CLI reference: every command, flag, output protocol, error codes, exit codes, op catalog table, script/shell syntax |
| [docs/USAGE.md](docs/USAGE.md) | Usage guide: Rust library (object model, `DrawingFile`, `Frame` schema, custom `Renderer`, interaction), C ABI function table + C/Python examples, CLI subprocess mode, feature flags |
| [AGENTS.md](AGENTS.md) | AI-agent operating manual: golden rules, discovery, loops, recipes, error playbook, prompt template, known limits |
| [API.md](API.md) | Module-by-module public API reference ([中文](docs/zh-CN/API.md)) |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Layered architecture & Mermaid topology diagrams ([中文](docs/zh-CN/ARCHITECTURE.md)) |
| [CHANGELOG.md](CHANGELOG.md) | Release notes — `2026.0.1227` and earlier history |

---

## 11. Roadmap & known limitations

**Known limits:**

- **Scope** — Cadrs is a 2D CAD library with a CLI; windows, toolbars and drag handles are built by
  the application (`FrameOptions.grips` emits grip markers; edits are applied through ops).
- **Text needs a system outline font for non-Latin scripts** — A–Z, a–z, 0–9, `± × ≤ ≥ [ ]` and
  punctuation use the built-in single-stroke vector font. CJK and other characters are rendered as
  filled TrueType
  outlines by locating a system font at runtime (Windows `msyh.ttc`/`Deng.ttf`/`simhei.ttf`, macOS
  `PingFang.ttc`, Linux Noto CJK/WenQuanYi/DejaVu; or set `CADRS_FONT=/path/to/font.ttf|ttc`, or
  `CADRS_FONT=off` to disable). If no font is available, missing glyphs advance as blank space.
  `bold` thickens stroke-font text only; outline glyphs stay regular weight.
- **DXF is R12-style ASCII** — ELLIPSE / SPLINE / DIMENSION are written as `POLYLINE`; solid HATCH
  is written as `SOLID` triangles; pattern HATCH is not written; import skips HATCH / DIMENSION /
  3DFACE / VIEWPORT / XLINE / MTEXT. No DWG, PDF or EPS output.
- **Undo depth 20** — snapshots are stored inside `.cad.json`, so large drawings grow the file.
- **Constraint solver scope** — point / line / circle / arc entities, numerical Gauss-Newton;
  conflict or non-convergence returns `E_BAD_ARG` with residual info and leaves the document intact.
- **Feature `gpu`** — optional and off by default; `Frame` can be paired with any rendering backend.

**Roadmap ideas:** native HATCH/DIMENSION DXF entities, more constraint kinds (rigid-body rotation,
dimension constraints in ops), PDF export with text outlines, WASM build target, richer snap/grip
editing helpers, outline-glyph bold weight, dimension tolerance styles.

---

## 12. Contributing & License

- **Build & test:** `cargo build --all-targets`, `cargo test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo doc --no-deps`, `cargo check --no-default-features --lib`.
- **Try the CLI:** `cargo run --bin cadrs -- --help` · **Try the examples:** `cargo run --example quickstart`.
- **Style:** formatted Rust 2021, tests in `tests/` for integration behavior, keep CLI/C ABI behavior
  in sync through the shared op engine (`src/app/`), update `docs/CLI.md` / `AGENTS.md` when flags or
  ops change.
- **License:** [MIT](LICENSE) © skSuii. Contributions are welcome under the same license.