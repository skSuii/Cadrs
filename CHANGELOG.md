# Changelog

All notable changes to **Cadrs** are documented here.

Cadrs uses a date-based version (`YYYY.M.DD`): `2026.0.1227` is the 2026-12-27 release.

---

## [2026.0.1227] — 2026-12-27

Live preview as a library API, multi-threaded rendering, faster CLI persistence and deeper
mechanical / architectural / PCB drafting support.

#### Added

- **Terminal preview library API (`cadrs::render::terminal`, `src/render/terminal.rs`)**:
  - `TerminalOptions { cols, rows, background, truecolor, supersample, line_width, clear_eol }`
    (`TerminalOptions::new(cols, rows)`, `pixel_size() -> (cols, rows·2)`; defaults 80×24,
    truecolor, supersample 2).
  - `frame_to_ansi(&Frame, &TerminalOptions) -> Result<String, String>` — rasterizes the frame to
    `cols × (rows·2)` pixels and encodes each character cell as `▀` (upper pixel = foreground,
    lower pixel = background) with 24-bit SGR `38;2;r;g;b` / `48;2;r;g;b`; consecutive equal
    colors emit one SGR, every line ends with `\x1b[0m` (plus `\x1b[K` when `clear_eol`).
    `truecolor = false` falls back to 256-color SGR (`38;5;n` / `48;5;n`: grayscale ramp 232–255,
    6×6×6 color cube 16–231).
  - `render_to_ansi(&Document, &FrameOptions, &TerminalOptions)` — builds the frame and encodes it
    in one call; `rgb_to_ansi(pixels, width, height, background, truecolor, clear_eol)` encodes an
    existing RGB buffer. Re-exported from `render` root along with `TerminalOptions`.
- **Live preview library API (`cadrs::preview`, `src/preview.rs`)** — real-time preview is
  exposed to host programs as a public library API only; the CLI has no live preview command:
  - `PreviewOptions { view, background, padding, grid, grid_step, color_by_layer, truecolor, line_width, clear_eol }`
    (`Default`: white background, padding 12, extents view, layer colours, 24-bit colour, no grid).
  - `render_ansi(&DrawingFile, cols, rows, &PreviewOptions) -> AppResult<String>` — one ANSI frame:
    `cols × rows` character cells = `cols × (rows·2)` pixels via `▀` (upper pixel = foreground,
    lower pixel = background), 24-bit SGR `38;2;r;g;b` / `48;2;r;g;b`, 256-colour fallback when
    `truecolor = false`; `clear_eol` appends `\x1b[K` to every row for in-place refreshes.
  - `render_svg(&DrawingFile, width, height, &PreviewOptions) -> AppResult<String>` — crisp vector
    SVG frame; `live_viewer_html` / `write_live_viewer_html` generate the auto-refreshing `.html`
    viewer page (dark status bar, the SVG in an `<img>` re-fetched on a timer with a cache-busting
    `?t=` query, mouse-wheel zoom, drag pan, double-click reset), and `open_in_browser(html_path)`
    launches it in the system default browser (Windows `cmd /C start`, macOS `open`, Linux `xdg-open`).
  - `LiveSvgWatcher::new(drawing, svg, PreviewOptions)` with `.with_size(w, h)` (default 1680×1200)
    and `.with_interval_ms(ms)` (default 200, min 20) — `poll()` checks the drawing fingerprint
    (mtime + length), re-renders on change, writes the SVG atomically (`.tmp` → rename) and writes
    the `.html` viewer on first success (refresh ≥ 100 ms; `html_written` flags it). A temporarily
    unreadable drawing keeps the previous SVG, returns the error once and is not retried until the
    file changes again. Each refreshed frame is a `LiveFrame { drawing_path, svg_path, html_path,
    width, height, entities, svg_bytes, render_ms, html_written, frame_index }`.
    `run(on_frame, on_error, keep_running)` is the blocking poll loop (errors deduplicated until the
    next successful frame).
- **True parallel `ParallelBatcher` (`performance::parallel`)** — rewritten on `std::thread::scope`
  with dynamic chunk claiming (`AtomicUsize` cursor) and in-order result slots; new
  `num_threads()` (reads `CADRS_THREADS`, `1` = sequential, default `available_parallelism()`),
  `with_threads(n)`, `batch_size()`, `threads()`.

#### Changed

- **Multi-threaded rendering pipeline** — `build_frame` extracts per-entity primitives in parallel
  (≥ 48 entities) and assembles by `z`; `tessellation::document_bbox` merges chunks in parallel
  (≥ 64 entities); the new `build_frame_with_bbox` reuses a precomputed bbox (CLI `render` /
  `frame`, `cadrs::preview` and `io::raster::export_with` use it); `io::raster::rasterize_frame_rgb`
  rasterizes horizontal strips in parallel (≥ 120 000 supersampled pixels and ≥ 8 primitives) and
  downsamples output rows in parallel (≥ 100 000 output pixels). Every parallel path writes
  disjoint rows/slots and merges in input order, so results are bit-identical to single-threaded
  runs (`CADRS_THREADS=1`); unit tests assert pixel-exact equality between 1 and 16 threads and
  between strip-split and full-image renders. Stroke rasterization now uses capsule bands; a
  fill pre-culling bug affecting fills with holes was fixed (was non-deterministic across strips).
- **Faster CLI persistence (`app::state::SnapshotStack`, `serde_json` `raw_value`)** — undo/redo
  snapshots loaded from disk stay as raw JSON (`RawValue`) with only the `label` extracted and are
  hydrated on demand; `DrawingFile::save` freezes in-memory snapshots to compact raw JSON and
  streams through `BufWriter` to a temp file + rename; `Drawing::apply` tracks `known_aliases` in a
  `HashSet` instead of cloning the alias map, and `cadrs run` saves the drawing once at the end
  (and once on error) instead of after every command; `history.log` uses `SnapshotStack::labels()`.
  The `.cad.json` on-disk format is unchanged (old files open as before).

#### Performance (release, same machine, 1 thread → all 16 threads)

| Drawing | Frame build | RGB raster (ss×1) | RGB raster (ss×2) |
|---------|-------------|-------------------|-------------------|
| `fresh` — 1316 entities, 1200×800 | 9.4 → 11.3 ms | — | 79.8 → 32.2 ms |
| `engine_design` — 2009 entities, 1600×1200 | 48.1 → 30.5 ms | 105.6 → 24.6 ms | 196.1 → 64.0 ms |
| `pcb_hdi` — 6989 entities, 3000×3000 | 70.6 → 61.8 ms | 367 → 100.7 ms | 852 → 374.2 ms |

---

### Documentation positioning update

#### Changed

- **Docs repositioned around "a 2D CAD library written in Rust"** — README (EN/ZH), `docs/CLI.md`,
  `AGENTS.md`, `docs/USAGE.md`, `Cargo.toml` description and the crate-level rustdoc now present
  Cadrs as a 2D CAD library written in Rust, with the Rust API, C ABI and JSON CLI described as
  three ways to use it. Self-deprecating and comparative wording was replaced with neutral,
  positive descriptions; feature scope and limitations are stated plainly.
- `docs/EMBEDDING.md` renamed to `docs/USAGE.md` ("Usage guide — Rust API, C ABI and CLI"); links
  and references updated across the docs.

---

### High-density PCB & HDI drafting depth

#### Added

- **Five PCB semantic ops** (op catalog now **72 ops**; `src/app/ops.rs`, `src/app/catalog.rs`,
  `src/bin/cadrs/main.rs`, `src/bin/cadrs/exec.rs`, `tests/pcb_ops.rs` — 8 integration tests; each
  op emits plain fill/stroke entities on ordinary layers, so layer `z` order, `edit.*`, `query.*`,
  `frame`, `render` and DXF export work on the result unchanged):
  - `draw.pcb_pad` (CLI `cadrs draw pcb-pad`) — copper pad: `roundrect` / `rect` / `circle` /
    `oval`, optional `rotation`, optional `drill` cut-out, optional `outline_layer` stroke.
  - `draw.pcb_via` (`pcb-via`) — via: annular pad + drill cut-out + radial highlight, `pad` 0.45 /
    `drill` 0.20 defaults, `kind` = `through` / `blind` / `buried` / `micro`.
  - `draw.pcb_trace` (`pcb-trace`) — constant-width copper ribbon along a polyline: round / square /
    butt caps, round / mitred corners, closed loops.
  - `draw.pcb_pour` (`pcb-pour`) — solid or pattern copper pour with even-odd `holes`, circular
    `keepouts` and thermal-relief pads (`thermals`: annular clearance + solid spokes); `clearance`
    defaults the anti-pad gaps.
  - `draw.pcb_footprint` (`pcb-footprint`) — parametric land patterns for `chip` (0201–1206 presets,
    polarity band), `dual`, `quad` (centre pad + thermal vias), `bga` (depopulate, centre void,
    peripheral fan-out vias), `fpc`, `usb_c` and `crystal`: pads, silk body + pin-1 marker,
    reference designator (auto or `refdes_at`), courtyard, optional outlines, `scale` for drawing
    real-mm parts on scaled views.
- **New 10000×10000 gallery sheet**: `examples/gallery/pcb_hdi.py` — HDC-2030 ultra-dense 6-layer
  1+4+1 HDI wireless sensor core board (20×30 mm board drawn 3:1 on a 260×190 mm sheet): 3007 ops
  over 60 `z`-ordered layers → 6989 entities: 195 placements (51 top + 128 bottom + 16 test points),
  557 pads, 318 vias (152 micro, 28 fan-out, 25 thermal, 47 buried, 66 through) and 1089 traces;
  top and bottom assembly views with silkscreen, four 1:1 inner-layer views (GND planes with
  anti-pads, serpentine length-matched signal layer, split power plane), detail A/B/C (7.5:1 BGA
  fan-out, 6:1 USB-C, 8:1 castellation), via legend, drill table, design-rule and impedance tables,
  DRC card, 28:1 stack-up section (11 layers, 1.000 mm), material table, BOM, fabrication notes and
  title block. Renders to `docs/images/showcase-pcb-10k.png` (+ 1800² preview).

#### Changed

- **Rendering**: circle tessellation is now device-space adaptive (12–72 segments depending on the
  on-screen radius, so pad/via drill circles stay smooth at 10k while tiny circles cost fewer
  segments); even-odd clipping for solid fills with many holes (pours with hundreds of anti-pads)
  now uses a sorted span sweep instead of per-cell re-testing.
- `render::frame` unit test expectation updated for the adaptive segment count (73 → 38 for the
  test circle).
- README (EN/ZH), `docs/CLI.md`, `docs/USAGE.md`, `AGENTS.md` and `docs/design/pcb-hdi-design.md`
  updated for the 72-op catalog, the PCB subcommands and the example.

---

### Architectural & power-machinery drafting depth

#### Added

- **Six architectural annotation ops** (op catalog now **67 ops**; `src/app/ops.rs`, `src/app/catalog.rs`,
  `src/bin/cadrs/main.rs`, `src/bin/cadrs/exec.rs`, `tests/arch_ops.rs` — 7 integration tests):
  - `draw.grid_bubble` (aliases `draw.axis_bubble`, `cadrs draw grid-bubble`) — grid-axis bubble:
    circle + centred label + optional axis tail (`tail`, `direction`, default down).
  - `draw.level_mark` (alias `draw.elevation_mark`, `cadrs draw level-mark`) — elevation mark:
    inverted triangle at `at`, horizontal shelf, value text on `side` (`right` / `left`).
  - `draw.north_arrow` (`cadrs draw north-arrow`) — outer circle, rotated pointer (solid north half,
    hollow south half) and label (`N` by default).
  - `draw.scale_bar` (`cadrs draw scale-bar`) — graphic scale bar: alternating solid/open segments,
    outline box, tick labels (`labels` or automatic) and optional `1:n` step text.
  - `draw.index_symbol` (aliases `draw.detail_index`, `cadrs draw index-symbol`) — detail/section
    reference bubble split by a diameter, upper/lower text, optional leader snapped to the rim.
  - `draw.revision_cloud` (alias `draw.revcloud`, `cadrs draw revision-cloud`) — revision cloud from
    a rectangle (`from`/`to`) or polygon (`points`), closed polyline of outward convex arcs (`radius`).
- **`query.text_size`** (CLI `cadrs query text-size [FILE] --text "…" [--height H] [--width-factor F]`):
  measures multiline text with the renderer's glyph-width table → `{width, height, line_count,
  line_widths[]}`; the drawing argument is optional, so agents can size table cells and labels
  before drawing.
- **New 10000×10000 gallery sheets**:
  - `examples/gallery/terminal_design.py` — Yunyi (Cloudwing) International Airport T3 terminal
    architectural design sheet: 2441 ops over 57 `z`-ordered layers → 2455 entities (site plan,
    departures level, concourse, roof plan, four elevations, two sections, exploded detail, area
    schedule, notes, legend, revision cloud, scale bar, title block). Renders to
    `docs/images/showcase-terminal-design-10k.png` (+ 1800² preview).
  - `examples/gallery/engine_design.py` — YC-2.0T 2.0 L inline-four turbocharged petrol engine
    assembly drawing dimensioned to the millimetre: 2099 ops over 90 `z`-ordered layers → 2009
    entities (longitudinal section 1:1, cross-section A—A 1:2, piston–connecting-rod assembly 1:1,
    timing-chain layout 1:2, balloons ①–⑪ with BOM, technical-data table, clearance/tightening-torque
    table, full-load torque/power curves, design notes, sign-off strip, title block). Renders to
    `docs/images/showcase-engine-design-10k.png` (+ 1800² preview).

---

### Mechanical drafting depth

#### Added

- **True lowercase + engineering symbols in the built-in stroke font** (`src/dimension/strokes.rs`):
  the glyph table no longer folds a–z onto A–Z — every lowercase letter has its own vector glyph, and
  `± × ≤ ≥ [ ]` were added (plus unit tests for case distinctness and symbol coverage). Technical
  text such as `mm`, `kW`, `r/min`, `z1=21`, `110 ±0.03 mm` now renders as written without falling
  back to outlines.
- **Five mechanical annotation ops** (op catalog grew from 55 to **60 ops** at this step; `src/app/ops.rs`, `src/app/catalog.rs`,
  `src/bin/cadrs/main.rs`, `src/bin/cadrs/exec.rs`, `tests/mech_ops.rs` — 8 integration tests):
  - `draw.center_mark` (`cadrs draw center-mark`) — CENTER-linetype cross at a hole/axis centre;
    `radius` mode extends `extend` (default 15 %) past the circle, `size` mode takes an explicit half
    length; returns `{type:"center_mark", center, half, aliases[], ids[]}`.
  - `draw.datum` (`cadrs draw datum`) — GB/T 1182 datum feature symbol: filled triangle, leader,
    frame and letter (4 entities); `direction` (default down), `height`, `box_size`, `distance` or
    explicit `frame_at`.
  - `draw.surface_finish` (`cadrs draw surface-finish`) — GB/T 131 surface texture symbol: 60° check
    mark, optional closed material-removal bar (`removed`), shelf (`shelf`, default true) and
    `Ra …` text; `value` or numeric `ra`, `height`, `angle`.
  - `draw.fcf` (alias `draw.tolerance_frame`, `cadrs draw fcf`) — feature control frame
    `[symbol│tolerance│datum…]` with 14 vector GD&T symbols (`straightness`, `flatness`,
    `circularity`, `cylindricity`, `profile_line`, `profile_surface`, `parallelism`,
    `perpendicularity`, `angularity`, `position`, `concentricity`, `symmetry`, `runout`,
    `total_runout`; Unicode symbols accepted too), optional `datums`, optional leader `points` with
    solid arrow whose last point joins the frame's left mid-edge.
  - `draw.balloon` (`cadrs draw balloon`) — part-number balloon: circle + centred number + optional
    leader with solid arrow at the first point and last point snapped to the rim.
- **Redone mechanical gallery example — JSQ-110 reducer assembly** (`examples/gallery/reducer_assembly.py`):
  one parameter set is the single source of truth (m=2, z1=21, z2=89 → a=110 mm, d1/d2=42/178,
  da=46/182, df=37/173, i=4.238, n1=1450 → n2≈342 r/min, 6206/6208 bearings, 18×M16 flange bolts,
  M8/M6 cap bolts, oil seals, keys, breather, oil gauge, drain plug), so gear table, BOM, callouts,
  dimensions and drawn geometry agree. Emits 847 ops over 42 `z`-ordered layers → 878 entities:
  front elevation (arched cover with ribs and lifting lugs, 18-bolt split flange, 6-bolt bearing
  caps, inspection cover, nameplate, oil sight glass with oil level, drain plug, anchor holes with
  center marks, dimension chains, datum A/B, Ra 3.2, balloon), top view (18 hex bolt heads, shaft
  stubs with keyways, hidden cavity, section mark B–B, concentricity FCF Ø0.03 A B), full section
  B–B (ANSI31 casing walls with cavity hole, oil sump + level, ANSI37 gear section with root/pitch
  lines, bearings with balls, stepped output shaft, caps and seals, datum C, runout FCF 0.025 A,
  7 balloons, chain dimensions), detail C 2:1 (M16×60 split joint, 45°/135° opposite hatching),
  11-row gear parameter table, 9 technical requirements, 17-row BOM, kinematic diagram, revision
  block, 8×8 zone frame and title block. Final renders: `docs/images/showcase-reducer-assembly-10k.png`
  (10000×10000, `--supersample 1 --line-width 2.0`, ~62 s) and
  `docs/images/showcase-reducer-assembly-preview.png` (1800 px, `--supersample 2`).
- `tests/mech_ops.rs` covers all five ops plus lowercase/symbol stroke rendering.

#### Fixed

- **CLI debug-build stack overflow** — clap's large debug command definition could overflow the main
  thread stack before parsing; `src/bin/cadrs/main.rs` now runs `run_cli()` on a 16 MB stack thread.

#### Changed

- `README.md`, `README.zh-CN.md`, `docs/CLI.md`, `docs/USAGE.md` and `AGENTS.md` updated for the
  60-op catalog, the five new `draw` subcommands, lowercase/symbol stroke-font support and the
  new showcase statistics.

---

## [2026.0.1226] — 2026-12-26

The 2D CAD library release: Cadrs grows from a geometry library into a complete 2D CAD library
written in Rust (Rust crate, C ABI, JSON CLI) that can also be driven by AI agents.

### Added

#### Presentation layer — display list (`render::frame`)

- `Frame` / `FrameOptions` / `build_frame(&Document, &FrameOptions)` — backend-agnostic,
  screen-space display list with viewport transform, background, `bbox_world`, layer filter, color
  handling (layer colors, entity color overrides, contrast ink on dark backgrounds), optional grid
  and axes, selection highlight, grip markers and snap markers.
- `Primitive::{Stroke, Fill, Marker}` and `PrimitiveRole::{Geometry, Selection, Grip, Grid, Axis,
  Snap, Overlay}`; 12 `MarkerKind`s (`grip`, `pickBox`, `snapEndpoint`, `snapMidpoint`,
  `snapCenter`, `snapNode`, `snapQuadrant`, `snapIntersection`, `snapPerpendicular`, `snapTangent`,
  `snapNearest`, `snapExtension`).
- `Frame::{to_json, to_json_pretty, to_svg, to_raster, paint, counts}`; `SnapMarker::new(x, y, kind)`;
  `SELECTION_COLOR`, `GRIP_COLOR`, `SNAP_COLOR`.
- `Frame::paint(&mut dyn Renderer)` replays a frame into the existing immediate-mode `Renderer` trait
  so applications can keep their own back end.
- Block references are expanded in frames (with scale / rotation); hidden and frozen layers are
  skipped; point entities render as a 2.2 px diamond so they are visible, pickable and exportable.
- `render::viewport`: `Viewport::world_to_screen` / `screen_to_world`, `from_extents`,
  `zoom_extents`, `zoom_window`, `zoom_at`, `pan_pixels`, `ViewRect` helpers.

#### Drafting-depth upgrade — linetypes, hatch patterns, typography, antialiasing

- **Linetype dash patterns**: `build_frame` resolves `linetype` per entity over layer (`BYLAYER`/
  empty falls back) — `DASHED` `[8,4]`, `HIDDEN` `[4,4]`, `CENTER` `[16,4,3,4]`, `DASHDOT`
  `[10,4,2,4]`, `DOTTED` `[2,4]`, `PHANTOM` `[16,4,3,4,3,4]` (screen px, scaled by
  `max(width_px, 1.0)`). Emitted as optional `dash` on `Primitive::Stroke` (serde default /
  skipped when `None`), written as `stroke-dasharray` in SVG and drawn as exact-length runs in the
  rasterizer. Text, dimensions, hatch/solid fills and pattern lines stay solid.
- **Hatch patterns**: non-solid `Hatch` entities render as real clipped line families
  (`render::tessellation::geometry_hatch_patterns` / `entity_hatch_patterns_in`): any
  `PatternLibrary` pattern (`ANSI31`, `ANSI37`, `GRID`, `CROSS`, `BRICK`, `DASH`, `DIAGONAL`,
  `HOUND`, `PLASTIC`, `STEEL`, `ZIGZAG`, `ISO01…10`), aliases `LINE`/`HORIZONTAL`/`VERTICAL`,
  double-line patterns, custom `pattern_scale` (spacing) and `pattern_angle` (rotation); unknown
  names fall back to 45° lines. Families are clipped against all boundary rings with the even-odd
  rule (line count capped at 3000/family and 20 000 segments total), expanded through block
  references, exported as `<polyline>` in both `Frame::to_svg` and legacy `io export .svg`.
- **Multi-ring fills**: `Primitive::Fill` gained optional `holes: Vec<Vec<[f64;2]>>` (even-odd);
  `Frame::to_svg` writes `<path fill-rule="evenodd">`, `Frame::paint` uses multi-ring scanline
  conversion, rasterizer fills polygon + holes with the even-odd rule. `build_frame` paints each
  fill before strokes inside a `z` group (solid fills, hatch solid fills, dimension arrowheads,
  outline glyphs — then outlines, selection highlight, pattern lines) so fills never cover
  linework; see the layer-`z` paint order below.
- **Typography**: `dimension::strokes` gained full styled layout — `\n` multiline (line step
  1.45×height), `align: left|center|right|middle` (Middle centers horizontally and vertically),
  `width_factor`, italic shear, underline, bold stroke thickness; new public
  `text_strokes_styled` / `text_fills_styled`. `draw.text` now honors all style fields end to end.
- **CJK / TrueType outline fallback**: new `cadrs::text::outline_font` (dependency
  `ttf-parser = "0.25"`, `default-features = false`, feature `std`) locates a system font at
  runtime — Windows `msyh.ttc`/`msyh.ttf`/`Deng.ttf`/`simhei.ttf`/`simsun.ttc`, macOS
  `PingFang.ttc`/`STHeiti Light.ttc`/`Arial Unicode.ttf`, Linux Noto Sans CJK / WenQuanYi /
  DroidSansFallbackFull / DejaVuSans — or `CADRS_FONT=/path/to/font.ttf|ttc` (`off`/`none`/`0`
  disables). Missing glyphs fall back to filled outline rings (even-odd holes, e.g. 口 in 客)
  normalized to cap height (CJK scaled 0.86× so it matches Latin strokes), cached per glyph. Works
  in `render`, `frame`, SVG, raster, legacy `io export .svg` and block references.
- **Dimension quality**: slimmer filled arrowheads (`1.0×height` long, `0.35×height` wide) emitted
  as fill triangles (`dimension::strokes::arrow_fills`) plus text outline fills
  (`dimension_text_fills`); linear/aligned text baseline lifted 0.22×height above the dimension
  line and centered along the readable text direction (no more line-through text); auto text
  height when `text_height`/`height` is omitted — linear/aligned `0.025×length`, radial
  `0.08×radius`, angular `0.06×radius`, leader `0.12×total length`, floor `2.5` (invalid explicit
  heights return `E_BAD_ARG`).
- **Drawing ergonomics**: `draw.rect` accepts `fillet` (alias `radius`) — clamped to half the
  short side, 10 arc segments per corner, closed polyline; every draw op accepts entity-level
  `linetype` (alias `line_type`) and `line_weight` (> 0, stored as string property); CLI gained
  `--linetype` (alias `--line-type`) and `--line-weight` common flags on all `draw` commands and
  `--fillet R` on `draw rect`.
- **Coverage-buffer rasterizer**: `src/io/raster.rs` rewritten — strokes accumulate per-pixel
  coverage with `max` before blending (round caps/joins, no double-blending at joints), dashed
  strokes, even-odd multi-ring fills; supersampling 1–4 and arbitrary output sizes unchanged.
- **Complex-sheet drafting depth** (engine additions made while building the A3 apartment plan):
  - **Hatch holes**: `draw.hatch` accepts `holes` — interior rings (each `[[x,y], …]` or a
    `"x,y x,y …"` string) that cut openings out of the fill. Solid hatches merge into a single
    multi-ring `Fill` (`geometry_fill_rings`: outer ring + holes, even-odd); pattern line families
    are clipped against all rings, so holes stay empty; `Hole` geometry is skipped for fills.
    CLI: repeatable `draw hatch --hole "X,Y X,Y ..."`.
  - **Continuous dimensions**: new op `draw.dim_chain` (CLI `draw dim chain --points … [--at X,Y |
    --offset D] [--text-height H] [--prefix S] [--suffix S]`) emits one linear dimension per
    adjacent point pair (≥ 2 points, first segment defines the axis) at a signed normal offset
    (`n = (-uy, ux)`, positive = left of travel, default 15 % of span) and returns
    `{type:"dim_chain", count, aliases[], offset}`.
  - **Dimension text overrides**: every `draw.dim_*` op accepts `text` (full replacement, e.g.
    `"6X Ø18"`), `prefix` and `suffix` (wrapped around the measured value); CLI `--text`,
    `--prefix`, `--suffix`.
  - **Leader arrowheads**: `draw.leader` now emits a solid triangular arrowhead at the first point
    (tip = `points[0]`, direction `points[0] → points[1]`, ≈ 0.95×height long, 0.36×height wide)
    in addition to the polyline and text (3 entities; return value adds `arrow_id`).
  - **Layer paint order `z`**: `layer.add` / `layer.set` accept `z` (finite number, default `0`;
    CLI `--z`), stored on the layer as property `"z"` and reported by `layer.list`. `build_frame`
    groups frames by layer `z` (low → high, stable by `(z, uuid)`), and paints each group in three
    passes: all fills → clipped hatch pattern lines → all linework, text, dimensions and selection
    highlight. Floor patterns on `z=-10` therefore sit under furniture fills on `z=20`, while
    linework on any layer stays above the fills of that layer; without explicit `z` the output
    matches the previous all-fills-first order. `tests/frame.rs`:
    `layer_z_orders_patterns_objfills_and_linework`.
  - **Complex gallery example**: `examples/gallery/apartment_plan.py` (stdlib-only generator) →
    `apartment_plan.ops.json` (527 ops: 20 layers, 25 blocks, 43 inserts, 16 hatches incl. holes,
    3 dim chains, 7 arcs, 59 circles, 75 rounded rects, 79 solids, 78 texts) →
    `apartment_plan.cad.json` (264 top-level entities, cm) → `docs/images/showcase-apartment-plan.png`
    (1820×1300 A3 sheet: north arrow, notes, legend, area schedule, title block, dimension chains).
  - **Mechanical gallery example (10k render)**: `examples/gallery/reducer_assembly.py` (stdlib-only
    generator) → `reducer_assembly.ops.json` (714 ops: 40 layers stacked by `z`, 115 hatches incl.
    holed solid/pattern fills and 45°/135° opposite hatching, 138 texts, 111 circles, 215 lines,
    39 polylines, 26 solids, 4 dim chains, 4 linear dims, 5 arcs) → `reducer_assembly.cad.json`
    (680 entities, mm) → `docs/images/showcase-reducer-assembly-10k.png` (10000×10000 px, 4.2 MB,
    ~59 s, `--supersample 1 --line-width 2.0`) and 1800 px preview
    `docs/images/showcase-reducer-assembly-preview.png`. The square 1000 mm sheet carries a JSQ-100
    single-stage gear reducer assembly: front elevation, top view, full section B-B, 2:1 detail C
    (M16 bolted joint), technical requirements, 12-row BOM, main parameters, kinematic diagram and
    title block.
- **Previews & docs**: `docs/images/hero-room-plan.png` (ANSI31 rug, CJK labels, rounded
  furniture, filled dims), `mechanical-part.png` (dash-dot center lines, hatched A-A section view,
  Chinese technical notes), `host-frame.png` (`examples/05_host_frame.rs` updated with rounded
  sofa, hatch rug, CJK label) and `showcase-apartment-plan.png` regenerated by Cadrs itself;
  README (EN/ZH), `docs/CLI.md`, `docs/USAGE.md`, `AGENTS.md` updated for the new ops, fields,
  flags, layer `z` and font behavior.

#### Interaction layer (`interaction`)

- `pick(doc, viewport, sx, sy, tol_px)` — nearest entity under the cursor (screen-pixel tolerance),
  honoring layer visibility.
- `pick_box(doc, viewport, x1, y1, x2, y2, BoxMode::{Window, Crossing})` — window / crossing box
  selection.
- `snap(doc, viewport, sx, sy, radius_px, &SnapConfig)` — object snap with endpoint, midpoint,
  center, node, quadrant, intersection, perpendicular, tangent, nearest and extension kinds;
  `SnapConfig::{all, only, with_intersections}`; `marker_kind_for_snap`.
- `Hit`, `SnapHit`, `BoxMode`.

#### Application layer (`app`) — drawing session + JSON op engine

- `DrawingFile` — `.cad.json` session with document, persistent aliases (`e1…` or user names),
  current layer, stored view, constraints, undo and redo stacks (up to 20 snapshots), atomic
  temp-file + rename saves, `open` / `save` / `resolve` / `resolve_many` / `alias_for` /
  `display_name` / `undo` / `redo` / `stored_viewport` / `fit_view`.
- `exec_single` / `exec_batch` / `exec_op` / `parse_ops_value` — transactional op execution with
  full rollback on failure and `op_index` reporting; read-only ops never push undo.
- `op_catalog()` / `catalog_json(pretty)` / `op_names()` / `OP_SPECS` — machine-readable catalog of
  **55 ops**: `doc.set`, `layer.*` (5), `draw.*` (19, incl. `dim_linear/aligned/radial/diameter/
  angular/chain` and `leader`), `edit.*` (14), `block.*` (4), `constraint.*` (4), `view.*` (3),
  `query.*` (5).
- `AppError { code, message, hint, op_index }` with stable codes `E_USAGE`, `E_IO`, `E_FORMAT`,
  `E_NOT_FOUND`, `E_BAD_ARG`, `E_UNKNOWN_LAYER`, `E_UNKNOWN_OP`, `E_UNSUPPORTED`, `E_RENDER`,
  `E_EMPTY` and `exit_code()` (0 / 1 / 2).
- `ViewState` (`center`, `scale`), `fit_bbox`, `from_window`, `stored_viewport`, `resolve_viewport`,
  `units_name`; native format tag `cadrs-drawing/1`.
- `constraint.add` validates all 18 kinds (`coincident`, `horizontal`, `vertical`, `parallel`,
  `perpendicular`, `tangent`, `concentric`, `equal-length`, `equal-radius`, `midpoint`,
  `point-on-line`, `point-on-circle`, `point-on-arc`, `symmetric`, `angle`, `collinear`,
  `parallel-x`, `parallel-y`; underscore spellings normalized), entity count/type and `--value`
  for `angle`; `constraint.solve` writes solved geometry back atomically.

#### C ABI (`ffi`, feature `ffi` on by default)

- `cadrs_version`, `cadrs_string_free`, `cadrs_doc_new`, `cadrs_doc_open`, `cadrs_doc_save`,
  `cadrs_doc_free`, `cadrs_doc_info`, `cadrs_doc_undo`, `cadrs_doc_redo`, `cadrs_exec`,
  `cadrs_exec_batch`, `cadrs_ops`, `cadrs_frame`, `cadrs_pick`, `cadrs_snap`.
- Opaque `CadDocument` handle, JSON in / JSON out, unified `{"ok":…,"data":…}` /
  `{"ok":false,"error":…}` envelope for ops, every entry point wrapped in `catch_unwind`.
- Build a shared library on demand with `cargo rustc --release --lib --crate-type cdylib`
  (`[lib] crate-type = ["lib", "staticlib"]` stays the default to avoid a Windows PDB clash with
  the `cadrs` executable).

#### CLI (`cadrs` binary, feature `cli`)

- Full command surface: `doc` (new/info/set/audit/stats), `layer` (add/set/del/list/current, with
  `--z` paint order), `draw` (line/polyline/rect/polygon/circle/arc/ellipse/point/text/spline/
  solid/hatch/dim/leader), `edit` (move/copy/rotate/scale/mirror/offset/trim/extend/fillet/
  chamfer/array/explode/set/erase), `block` (define/insert/list/explode), `constraint` (add/list/
  remove/solve), `query` (list/get/bbox/measure/pick/snap), `view` (set/extents/show), `render`,
  `frame`, `io` (import/export), `history` (undo/redo/log), `apply`, `run`, `shell`, `ops`,
  `version`, `doctor`. `draw hatch --hole` (repeatable), `draw dim chain`, and `--text`/`--prefix`/
  `--suffix` text overrides on all `draw dim` subcommands are available on the CLI too.
- Uniform JSON envelope on stdout (`{"ok":true,"command":…,"data":…}` /
  `{"ok":false,"command":…,"error":{…}}`), exit codes 0/1/2; missing subcommands (e.g. `cadrs draw`)
  print help to stderr plus a JSON `E_USAGE` on stdout with exit 2.
- `apply <FILE> <ops.json | -> [--dry-run]` — atomic batch execution, bare array or `{"ops":[…]}`,
  stdin support, rollback hint + `op_index`; empty batch rejected.
- `run <FILE> <SCRIPT>` — line-oriented scripts with `#` comments, quoting, line-numbered errors,
  nested script commands rejected.
- `shell <FILE>` — REPL on stderr prompt `cadrs> ` with `help/?`, `quit/exit`, `echo <text>` and
  `!{json}` single-op or batch execution.
- `render <FILE> -o out.(png|jpg|jpeg|webp|bmp|svg)` with `--width/--height/--bg/--padding/
  --line-width/--view extents|stored|window:x,y,w,h/--grid/--grid-step/--no-layer-color/
  --supersample`.
- `frame <FILE>` with `--width/--height/--view/--grid/--grid-step/--selection/--grips/
  --snap-marker/--bg/--no-layer-color/--output/--pretty` (stdout envelope `data` is the `Frame`;
  `--output` writes the raw pretty `Frame` JSON).
- `query pick` / `query snap` accept `--at`, `--tol` / `--radius`, `--types`, `--intersections`,
  `--view`, `--width`, `--height`; defaults: pick tolerance 8 px, snap radius 12 px.
- `cadrs ops [--json] [--pretty]` prints the bare op catalog JSON array (no envelope).

#### I/O and rendering back ends

- `io::raster`: `RasterFormat::{Png, Bmp, Jpeg, WebP}` (+ `extension`, `from_extension`),
  `RasterOptions` (`format`, `width`, `height`, `background`, `padding_px`, `line_width`,
  `supersample`, `color_by_layer`), `rasterize_frame`, `export_with`, `export`. Requested output
  size different from the frame size is now scaled instead of ignored.
- `io::svg::export` emits layer/entity colors, fills, strokes, markers and grid; `io::svg::import`
  parses `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon`, `path`.
- `io::dxf` rewritten as a symmetric R12-style ASCII reader/writer:
  - Export: HEADER (`$ACADVER`, `$INSUNITS`, `$EXTMIN`, `$EXTMAX`), LTYPE table (CONTINUOUS,
    DASHED, HIDDEN, CENTER, DASHDOT), LAYER table with ACI color (negative = hidden), linetype (6)
    and lineweight (370, 0.01 mm), BLOCKS section with INSERT, ENTITIES with native LINE / CIRCLE /
    ARC / POINT / POLYLINE + VERTEX / TEXT / SOLID. ELLIPSE, SPLINE and DIMENSION are decomposed to
    `POLYLINE`; solid HATCH becomes `SOLID` triangles; entity color overrides use ACI 62.
    Deterministic output for the same document.
  - Import: native entities round-trip; layer properties (62 / 6 / 370) restored; `"0"` maps to the
    default model-space layer; unknown records skipped; bad input returns `Err` (never panics);
    documents without an ENTITIES section are accepted when another valid section exists.
- `io::exporter_impl` — format detection / dispatch by extension.

#### Examples and documentation

- `examples/01_quickstart.rs`, `02_dxf_roundtrip.rs`, `03_render_png.rs`, `04_constraint_solve.rs`,
  `05_host_frame.rs` (with Cargo `[[example]]` entries named `quickstart`, `dxf_roundtrip`,
  `render_png`, `constraint_solve`, `host_frame`).
- Rewritten English `README.md` and Chinese `README.zh-CN.md`; new `docs/CLI.md`,
  `docs/USAGE.md`, `AGENTS.md`, `CHANGELOG.md`; preview renders under `docs/images/`
  (`hero-room-plan.png`, `mechanical-part.png`, `host-frame.png`, `showcase-apartment-plan.png`)
  generated by Cadrs itself.
- `examples/gallery/apartment_plan.py` + `apartment_plan.ops.json` + `apartment_plan.cad.json` —
  full A3 residential floor-plan sheet built only through `cadrs apply` (20 z-ordered layers,
  reusable furniture blocks, hatch holes, dimension chains, title block, notes, legend, area
  schedule).

### Changed

- **Version** bumped to `2026.0.1226`; **license** set to `MIT` (`LICENSE`).
- Crate metadata: description, keywords, categories, readme, repository.
- Default features enable everything except `gpu`: `geometry math data_structure io render
  constraint boolean nurbs ellipse polyline ffi cli`.
- `render::tessellation::geometry_polylines` now yields points for `Point` entities; snap candidates
  include point entities (`SnapType::Node`) and interior polyline vertices (Node in addition to
  endpoints).
- `render::frame::build_frame` groups layers by their `z` property (default `0`, stable by
  `(z, uuid)`) and paints each group in three passes — fills, clipped hatch pattern lines, then
  linework/text/dimensions; with all layers at `z=0` this keeps the previous fills-before-strokes
  guarantee. `Primitive::Stroke`/`Fill` new fields `dash`/`holes` are optional and
  skipped when empty, keeping old Frame JSON compatible. `Frame::paint` maps `dash` to
  `LinePattern::Custom` and multi-ring fills to `paint_filled_rings`.
- Crate dependency added: `ttf-parser 0.25` (no default features, `std`) for outline-glyph
  fallback; builds cleanly with `--no-default-features --lib`.
- `dimension::strokes::decompose` refactored around `build_dimension` returning strokes + solid
  arrow triangles; `arrow_fills` / `dimension_text_fills` / `text_strokes_styled` /
  `text_fills_styled` are public.
- New public helpers: `render::tessellation::{entity_fill_rings_in, entity_hatch_patterns_in,
  document_bbox, ...}` and `text::outline_font` (`available`, `glyph`).
- `src/app/ops.rs` `add_new_entity` centralizes `linetype`/`line_type`/`line_weight` properties;
  `src/app/catalog.rs` param lists and summaries updated (55 ops, incl. `draw.dim_chain`,
  `hatch.holes`, `layer.add/set.z`, dimension text overrides).
- `dimension::strokes` glyph set extended to full `A–Z` (lowercase reuses uppercase) plus
  `_ / \ : ; , + = ( ) [ ] ! ? % *`; previously only digits, `.`, `-`, `R`, `Ø`, `°` and space were
  drawable.
- `lib.rs` crate docs rewritten for the Cadrs brand and the three integration surfaces (Rust / C ABI
  / CLI).
- Removed orphan `src/mod.rs`; fixed duplicate exports and compiler warnings; CI workflow
  (`.github/workflows/ci.yml`) runs build, tests, `--no-default-features --lib` check, clippy
  (`-D warnings`), docs and the quickstart example.

### Fixed

- **Constraint solver singular configurations**: pure cross-product residual for `parallel` /
  `collinear` and pure dot-product residual for `perpendicular` have a stationary point (residual
  ±1, zero gradient) when the lines start perpendicular/parallel respectively, so Gauss-Newton
  stalled. Residuals are now multiplied by a strictly positive factor (`1 + 0.5·dot` / `1 + 0.5·cross`)
  that preserves the zeros while keeping a non-zero gradient at the degenerate start. `parallel-x` /
  `parallel-y` receive the analogous fix (`dir.y·(1+0.5·dir.x)` / `dir.x·(1+0.5·dir.y)`).
- **DXF layer duplication on import**: re-importing an exported DXF created duplicate
  `ModelSpace` / `PaperSpace` layers because `resolve_layer` did not reuse layers already present in
  the `Document`; it now matches by name first, making repeated round-trips idempotent.
- **DXF export/import fidelity**: layer lineweight (370) and real linetype (6) are now exported and
  imported; importing a DXF with an empty ENTITIES section no longer fails; entity color overrides
  survive the round-trip.
- **Point entities were invisible and unpickable** in `render` / `frame` / SVG / raster; they are now
  drawn as a small diamond fill and participate in snapping.
- **Raster output ignored requested size**: `RasterOptions.width` / `height` now scale the display
  list (`render_into` accepts scale factors), so `render --width/--height` / `to_raster` produce the
  requested pixel dimensions.
- **Empty `apply` batches** now return `E_BAD_ARG`; failed batches append the rollback note to any
  existing hint instead of dropping it.
- **Read-only ops no longer pollute the undo stack** in `apply` / `exec_single`.
- `cadrs draw` (missing subcommand) exits with code 2 and a JSON `E_USAGE` envelope instead of 0.
- English text was previously unrenderable; the vector glyph table now covers the full ASCII
  alphabet and common punctuation.
- Fixed the pre-existing 12 failing unit tests, duplicate symbol re-exports, unused-code warnings and
  broken doc links.

### Removed

- Orphan `src/mod.rs`.
- No PDF / EPS export (not implemented; `io export` rejects unsupported extensions with
  `E_UNSUPPORTED` and lists the supported ones).

### Tests

- `tests/cli.rs` — 41 end-to-end CLI integration tests (JSON envelope, every command group, apply
  rollback byte-equality, run/shell, render formats, frame options, DXF import/export, e2e floor
  plan, plus CLI `--fillet`/`--linetype`/`--line-weight`/styled text/hatch params, and
  `draw_cli_hatch_holes_dim_chain_overrides_and_leader_arrow` covering `--hole`, `draw dim chain`,
  `--text/--prefix/--suffix`, and the leader `arrow_id`).
- `tests/frame.rs` — 25 display-list tests (screen mapping, circles/arcs, point diamonds, text,
  solid fills, colors/dark background, layer filter, grid/axis, selection/grips/snap markers, block
  expansion, serde round-trip, SVG and raster output including size scaling, linetype dashes
  from layer/entity override, clipped hatch patterns, fills-before-strokes ordering, styled text
  with CJK fills + SVG evenodd, rounded rect & auto dimension height, plus
  `layer_z_orders_patterns_objfills_and_linework`).
- `tests/dimension_integration.rs` — 6 dimension integration tests.
- `tests/dxf_roundtrip.rs` — 13 DXF round-trip tests (ACI colors, header, layer table, native
  entities, decomposed geometry, empty/partial/malformed inputs, layer-reuse idempotence).
- `tests/constraints.rs` — 9 constraint tests (all 18 kinds via ops, error cases, singular-start
  convergence, constraint listing).
- Unit tests: 454 in the library (including styled text alignment/width/italic/underline/
  multiline, filled dimension arrows, CJK outline fallback, raster holes + dashed strokes, hatch
  holes, dimension overrides/text, leader arrowhead); doc tests: 29 passed, 6 ignored.

---

## Earlier history

Commits before `2026.0.1226` were development snapshots of the geometry/DXF/SVG core without formal
release notes; see `git log` for details.