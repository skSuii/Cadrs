# AGENTS.md — using Cadrs from an AI agent

Cadrs is a 2D CAD library written in Rust; its CLI (`cadrs`) turns a `.cad.json` drawing into JSON
results on stdout. This file is the operating manual for an AI agent (Claude Code, Codex, Cursor,
OpenClaw, a custom tool-using loop, …) that needs to **draw, edit, constrain, render or export CAD
drawings** by calling shell commands. Everything works from the command line — every result is
structured JSON.

> Human-facing docs: [README.md](README.md) · [docs/CLI.md](docs/CLI.md) ·
> [docs/USAGE.md](docs/USAGE.md)

---

## 1. Golden rules

1. **Work through the CLI or op engine — never hand-edit `.cad.json`** while a command could run.
   The file contains UUIDs, alias tables, undo snapshots and constraints.
2. **Always use aliases** (`--as room`, `"as": "bolt1"`). UUIDs are opaque; aliases are stable across
   commands and returned by every mutating command.
3. **Batch related edits into one `apply`** (atomic): if any op fails, `error.op_index` tells you
   which one and the drawing file is left byte-for-byte unchanged.
4. **Never guess flags or op fields** — run `cadrs ops` (machine-readable JSON schema for all 72
   ops) or `cadrs <group> --help` first. Example: `cadrs draw --help`, `cadrs query measure --help`.
5. **Check `"ok"` on every response.** On failure branch on `error.code` (see §6); exit code is
   `0` success, `1` domain error, `2` usage error (also a JSON error on stdout for missing
   subcommand/invalid usage).
6. **Verify visually or numerically before claiming success**:
   - numeric: `cadrs doc audit <file>`, `cadrs query list <file>`, `cadrs query bbox <file>`,
     `cadrs query measure …`;
   - visual: `cadrs render <file> -o preview.png --width 1200 --height 900 --supersample 2`, then
     open the PNG if you are multimodal; or inspect the display list via
     `cadrs frame <file> --pretty --output frame.json`.
7. **Undo instead of hacking**: `cadrs history undo <file> --steps N` reverts mutating commands;
   `cadrs history log <file>` shows what happened.
8. Keep coordinates in the drawing's units (default `mm`). Angles in commands are **degrees**.
   Points are `X,Y`; point lists are space-separated inside one quoted argument: `"0,0 100,0 100,50"`.

---

## 2. Capability discovery

```powershell
cadrs version          # cadrs 2026.0.1227
cadrs doctor           # features + formats supported by this build
cadrs --help           # groups: doc layer draw edit block constraint query view render frame io history apply run shell ops
cadrs ops              # JSON array: every op with params[{name,type,required,default,unit,example,description}], returns
cadrs ops --pretty     # same, indented (use when reading the schema yourself)
cadrs draw --help      # per-group flags
cadrs draw dim --help  # sub-commands: linear | aligned | radial | diameter | angular | chain
cadrs layer --help     # layer add/set accept --z (paint order)
```

The op catalog is the source of truth for `apply` JSON: the `name` is the dotted op, `params` give
field names (CLI flags become snake_case: `--line-weight` → `line_weight`, `--text-height` →
`text_height`). Shapes are `[x, y]`; color is `"#RRGGBB"` / `[r,g,b]` / ACI `1..255`.

Capabilities that matter for complex sheets (all exposed both as CLI flags and JSON ops):

- **Layer paint order `z`** (`layer.add` / `layer.set`, `--z`): layers with larger `z` paint on top;
  within one `z` group the frame is emitted fills → hatch pattern lines → linework/text/dimensions.
- **Hatch holes** (`draw.hatch` `holes`, CLI `--hole` repeatable): interior rings cut out of solid
  fills (even-odd) and kept clear of pattern lines.
- **Continuous dimensions** (`draw.dim_chain`, CLI `draw dim chain`): one chain = one linear
  dimension per adjacent point pair, with signed `offset` / `at`, `prefix`, `suffix`.
- **Dimension text override** (`text`, `prefix`, `suffix` on every `draw.dim_*`): e.g. `"6X Ø18"` or
  `"C1 270"`.
- **Leader arrowheads** (`draw.leader`): solid triangle at the first point + polyline + text
  (3 entities; return value includes `arrow_id`).
- **Drafting symbols as first-class ops** — mechanical: `draw.center_mark`, `draw.datum`,
  `draw.surface_finish`, `draw.fcf`, `draw.balloon`; architectural: `draw.grid_bubble`
  (alias `draw.axis_bubble`), `draw.level_mark` (alias `draw.elevation_mark`), `draw.north_arrow`,
  `draw.scale_bar`, `draw.index_symbol` (alias `draw.detail_index`), `draw.revision_cloud`
  (alias `draw.revcloud`). Prefer these built-in ops.
- **Text metrics before layout** — `cadrs query text-size --text "…" --height H` (op
  `query.text_size`, no drawing needed) returns `{width, height, line_count, line_widths[]}` with
  the renderer's glyph-width table, so table cells and labels can be sized and centred without
  guessing.
- **Structured paint strata for complex sheets** — give every layer an explicit `z` and pair a
  solid fill layer with its outline layer per part, so parts occlude each other purely by paint
  order (see §4.8 and the gallery generators `reducer_assembly.py`, `terminal_design.py`,
  `engine_design.py`, `pcb_hdi.py`).
- **Live preview is a library API, not a CLI command** — the CLI has no `watch`/`preview`
  subcommand and `cadrs shell` has no preview toggle. Host programs (and agents with shell access)
  can get a static check from `cadrs render … -o out.svg` / `-o out.png`; for live preview call
  `cadrs::preview` from Rust: `render_ansi(&file, cols, rows, &opts)` returns one ANSI frame,
  `render_svg(&file, w, h, &opts)` returns a vector SVG string, and
  `LiveSvgWatcher::new(&drawing, &svg).with_size(1680, 1200).poll()` / `.run(...)` rewrites a
  vector SVG (atomic `.tmp` → rename), generates an auto-refreshing `.html` viewer page (wheel
  zoom, drag pan, double-click reset) and optionally opens it with `open_in_browser`. The lower
  level `render::terminal::{frame_to_ansi, render_to_ansi}` and `Frame::to_svg` remain available.
- **Multi-threaded rendering** — frame building, document bbox, rasterization and downsampling
  automatically run across all cores (`CADRS_THREADS=N` overrides; `1` = single-threaded).
  Output is byte-for-byte identical to single-threaded runs, so no flags are needed.

---

## 3. Standard agent loop

```text
0. cadrs doctor                                   (once per environment)
1. cadrs doc new plan.cad.json --units mm         (or: cadrs doc info existing.cad.json)
2. cadrs ops                                      (look up exact op params; keep the JSON)
3. write ops.json  →  cadrs apply plan.cad.json ops.json
4. verify: cadrs doc audit plan.cad.json
           cadrs query list plan.cad.json
           cadrs query bbox plan.cad.json
           cadrs render plan.cad.json -o preview.png --width 1400 --height 1000 --view extents
           (multimodal: view preview.png; inspect and fix; SVG: -o preview.svg)
5. on failure: read error.code / error.op_index / error.hint → correct ops.json → repeat from 3
6. deliver: plan.cad.json, preview.png, and/or plan.dxf (cadrs io export plan.cad.json -o plan.dxf)
```

If the user asks a question about an existing drawing, read it first:

```powershell
cadrs doc info plan.cad.json
cadrs query list plan.cad.json
cadrs query bbox plan.cad.json
cadrs query get plan.cad.json room
```

### Output protocol (every CLI command)

Success (exit 0):

```json
{"ok": true, "command": "draw.line", "data": {"alias": "e3", "id": "…uuid…", "file": "plan.cad.json"}}
```

Failure (exit 1, or 2 for `E_USAGE`):

```json
{"ok": false, "command": "apply", "error": {"code": "E_UNKNOWN_LAYER", "message": "layer 'foo' not found",
  "hint": "…", "op_index": 2}}
```

`error.op_index` is 0-based when a batch op failed; `hint` often contains the exact fix (e.g. the
`layer.add` op to run, or “整批已回滚（文件未改动）”).

Exceptions to the envelope: `cadrs ops` prints a bare JSON array; `--help` / `version` print plain
text. Everything else — including errors — is JSON on stdout.

---

## 4. Recipes

### 4.1 Draw a floor plan (one atomic batch)

`ops.json`:

```json
{
  "ops": [
    {"op": "layer.add", "name": "WALL", "color": "#1e293b", "line_weight": 0.5},
    {"op": "layer.add", "name": "DOOR", "color": "#b45309"},
    {"op": "layer.add", "name": "FURN", "color": "#1d4ed8"},
    {"op": "layer.add", "name": "DIM", "color": "#475569"},
    {"op": "layer.add", "name": "RUG", "color": "#94a3b8", "line_weight": 0.16},
    {"op": "draw.rect", "from": [0, 0], "to": [600, 420], "layer": "WALL", "as": "shell"},
    {"op": "draw.line", "from": [250, 0], "to": [250, 110], "layer": "WALL"},
    {"op": "draw.arc", "center": [250, 180], "radius": 70, "start": -90, "end": 0, "layer": "DOOR"},
    {"op": "draw.line", "from": [250, 180], "to": [320, 180], "layer": "DOOR"},
    {"op": "draw.hatch", "boundary": [[54, 114], [208, 114], [208, 184], [54, 184]], "pattern": "ANSI31", "scale": 3.2, "layer": "RUG", "as": "rug"},
    {"op": "draw.rect", "from": [30, 42], "to": [202, 98], "fillet": 6, "layer": "FURN", "as": "sofa"},
    {"op": "draw.circle", "center": [100, 60], "radius": 30, "layer": "FURN", "as": "table"},
    {"op": "draw.text", "at": [44, 104], "text": "客厅 LIVING ROOM", "height": 11, "layer": "DIM"},
    {"op": "draw.dim_linear", "p1": [0, 0], "p2": [600, 0], "at": [300, -42], "layer": "DIM"}
  ]
}
```

```powershell
cadrs doc new plan.cad.json --name "Plan A" --units mm
cadrs apply plan.cad.json ops.json
cadrs render plan.cad.json -o plan.png --width 1400 --height 1000 --view extents --supersample 2
cadrs io export plan.cad.json -o plan.dxf
```

Tips:

- Text: **A–Z/a–z/0–9/punctuation** use the built-in single-stroke font. **Chinese and other
  non-ASCII characters** automatically fall back to a system TrueType outline font at render/frame
  time (Windows `msyh.ttc`/`simhei.ttf`, macOS `PingFang.ttc`, Linux Noto CJK; set
  `CADRS_FONT=/path/to/font.ttf|ttc` to pick one, `CADRS_FONT=off` to disable). Text supports
  `\n` multiline, `align: left|center|right|middle`, `width_factor`, `bold`, `italic`, `underline`.
- `draw.solid` accepts 3 or 4 vertices (quad/triangle). `draw.hatch` accepts an arbitrary boundary
  polygon: `pattern: "SOLID"` (default) fills solid with `color`; any other pattern (`ANSI31`,
  `ANSI37`, `GRID`, `CROSS`, `BRICK`, `ISO01`… or aliases `LINE`/`VERTICAL`) is clipped to the
  boundary and drawn as strokes colored by layer/`color`, with `scale` (spacing multiplier) and
  `angle` (rotation). Unknown pattern names fall back to 45° lines. `holes` (rings of ≥ 3 points,
  each `[[x,y], …]` or a `"x,y x,y …"` string; CLI `--hole` repeatable) cuts interior openings out
  of both solid and pattern fills via the even-odd rule (e.g. a rug with a border ring and a
  patterned core, or a frame).
- `draw.dim linear|aligned|radial|diameter|angular|chain` and `draw.leader` create annotation
  entities automatically. `text_height` is optional: when omitted it is auto-sized from the measured
  geometry (linear/aligned 0.025×length, radial 0.08×radius, angular 0.06×radius, leader
  0.12×length, floor 2.5). Arrows are filled triangles. All `draw.dim_*` ops accept `text`
  (replaces the measured value), `prefix` and `suffix` (wrap it). `draw.dim_chain` takes
  `points` (≥ 2, usually collinear) plus `at` or `offset` (signed along the left normal
  `(-uy, ux)` of the first segment; positive = left of travel = up for left→right chains, west for
  bottom→top chains; default 15 % of the span) and returns `{type:"dim_chain", count, aliases[], offset}`.
  `draw.leader` creates 3 entities (solid arrowhead, polyline, text) and returns `arrow_id`.
- `draw.rect` is stored as a closed polyline, so `query measure area --targets room` works on it.
  Pass `fillet` (or `radius`) for a rounded rectangle (clamped to half the short side).
- Every draw op accepts optional `linetype` (alias `line_type`: `DASHED`, `HIDDEN`, `CENTER`,
  `DASHDOT`, `DOTTED`, `PHANTOM`, `CONTINUOUS`, `BYLAYER`) and `line_weight` (> 0, mm) as
  entity-level overrides; layers carry defaults via `layer.add`/`layer.set`. CLI flags:
  `--linetype` / `--line-type` and `--line-weight` (plus `--fillet R` on `draw rect`).

### 4.2 Parametric edit + constraint solve

```powershell
cadrs draw line bar.cad.json --from 0,0 --to 100,0 --as base
cadrs draw line bar.cad.json --from 0,20 --to 80,28 --as arm
cadrs draw line bar.cad.json --from 0,40 --to 70,40 --as cap
cadrs constraint add bar.cad.json parallel --entities base,arm --fix base
cadrs constraint add bar.cad.json perpendicular --entities base,cap --fix base
cadrs constraint solve bar.cad.json --max-iterations 300
# → {"ok":true,"command":"constraint.solve","data":{"success":true,"iterations":92,…}}
# On success geometry is written back and saved. On non-convergence: E_BAD_ARG, file unchanged.
```

Supported constraint types (18): `coincident`, `horizontal`, `vertical`, `parallel`,
`perpendicular`, `tangent`, `concentric`, `equal-length`, `equal-radius`, `midpoint`,
`point-on-line`, `point-on-circle`, `point-on-arc`, `symmetric`, `angle` (needs `--value DEG`),
`collinear`, `parallel-x`, `parallel-y`. `--fix e1,e2` pins entities; a constraint where every
entity is fixed and unsatisfied returns `E_BAD_ARG` (“没有可动实体”).

### 4.3 Query & measurement

```powershell
cadrs query measure area plan.cad.json --targets room
cadrs query measure area plan.cad.json --points "0,0 200,0 200,120 0,120"
cadrs query measure distance plan.cad.json --from 0,0 --to 200,0
cadrs query measure distance plan.cad.json --target base
cadrs query measure angle plan.cad.json --targets base,arm
cadrs query measure radius plan.cad.json table
cadrs query measure perimeter plan.cad.json room
cadrs query pick plan.cad.json --at 100,60 --tol 10          # world point + pixel tolerance
cadrs query snap plan.cad.json --at 200,0 --radius 12        # osnap candidates
```

`query pick` / `query snap` project from the **screen** with a viewport: pass `--view stored` or
`--view "window:x,y,w,h"`, plus `--width/--height` if your surface isn't 800×600.

### 4.4 Screen display list for a UI

```powershell
cadrs frame plan.cad.json --width 1280 --height 800 --view extents --grid --selection room --grips --pretty --output frame.json
```

- stdout: `{"ok":true,"command":"frame","data":{…Frame…}}`
- `--output frame.json`: raw `Frame` object (pretty), ready for a Canvas/GPU renderer.
- `Frame.primitives` are in screen pixels, paint order: `{"type":"stroke","points":[[x,y],…],"closed":false,"color":[r,g,b],"width_px":1.2,"layer":…,"entity":…,"role":…}`, `{"type":"fill","polygon":[[x,y],…],"color":[r,g,b],…}`, `{"type":"marker","at":[x,y],"kind":"grip"|"snapEndpoint"|…,"entity":…}`.
- `--snap-marker "x,y[,kind]"` accepts kinds like `snapEndpoint`, `snapMidpoint`, `snapCenter`.
- `--selection` accepts aliases or UUIDs; `--grips` adds grip markers for selected entities.

### 4.5 Existing DXF / SVG

```powershell
cadrs io import drawing.dxf -o drawing.cad.json --force
cadrs doc audit drawing.cad.json
cadrs query list drawing.cad.json --type line
cadrs render drawing.cad.json -o drawing.png --width 1400 --height 1000 --bg "#ffffff"
```

DXF import is an R12-style ASCII reader: LINE, CIRCLE, ARC, POINT, POLYLINE, TEXT, SOLID, INSERT
and layer properties are restored; ELLIPSE/SPLINE/DIMENSION come back as polylines; HATCH, 3DFACE,
VIEWPORT, XLINE, MTEXT are skipped. SVG import reads `line`, `rect`, `circle`, `ellipse`,
`polyline`, `polygon`, `path` (no text).

### 4.6 Scripts and interactive shell

```powershell
cadrs run plan.cad.json walls.scr    # one subcommand per line, without cadrs & <FILE>, # comments
cadrs shell plan.cad.json            # REPL on stderr prompt "cadrs> "; supports !{json} single op
```

Useful for long deterministic edits; batch `apply` is easier for programmatic agents.

### 4.7 Drafting-quality features (linetype, pattern hatch, rounded rect, styled text, auto dims)

```json
[
  {"op": "layer.add", "name": "CENTER", "color": "#dc2626", "line_weight": 0.18, "linetype": "CENTER"},
  {"op": "draw.line", "from": [0, 50], "to": [120, 50], "layer": "CENTER"},
  {"op": "draw.line", "from": [0, 10], "to": [120, 10], "linetype": "HIDDEN", "line_weight": 0.35},
  {"op": "draw.rect", "from": [10, 70], "to": [110, 110], "fillet": 12},
  {"op": "draw.hatch", "boundary": [[10, 20], [110, 20], [110, 40], [10, 40]], "pattern": "ANSI31", "scale": 3.0},
  {"op": "draw.text", "at": [60, 130], "text": "客厅\nLIVING ROOM", "height": 9, "align": "middle", "italic": false, "underline": false},
  {"op": "draw.dim_linear", "p1": [0, 0], "p2": [120, 0], "at": [60, -15]}
]
```

- Linetypes resolve per entity, then layer (`BYLAYER`/empty falls back); patterns are `DASHED`
  `[8,4]`, `HIDDEN` `[4,4]`, `CENTER` `[16,4,3,4]`, `DASHDOT` `[10,4,2,4]`, `DOTTED` `[2,4]`,
  `PHANTOM` `[16,4,3,4,3,4]` (screen px, scaled by line width). Text, dimensions and hatch pattern
  lines stay solid.
- Paint order: layers are grouped by their `z` property (default `0`, higher = on top) from low to
  high; inside each `z` group all fills (solid/hatch fill, arrowheads, outline glyphs) are emitted
  first, then clipped hatch pattern lines, then all linework/text/dimensions. Without explicit `z`
  there is a single group, so fills still never cover linework. In `frame` JSON a dashed stroke
  carries `"dash":[…]`, a fill with holes carries `"holes":[[[x,y],…]]`.
- To visually verify a drawing, render PNG at a decent size:
  `cadrs render file.cad.json -o preview.png --width 1400 --height 1000 --view extents --supersample 2`.
  Then inspect the image if multimodal; raise `--supersample` for cleaner edges.
- Chinese text depends on a system outline font being present at render time; on a machine without
  any CJK font, characters render as blank advances. `CADRS_FONT=/path/to/font.ttf` forces a font.

### 4.8 Composing a full complex sheet (worked example)

For multi-layer A3-style drawings (floor plans, title blocks, area tables) generate ops from a
script, give every layer a `z`, and keep floor patterns below furniture fills:

```json
[
  {"op": "layer.add", "name": "FLOOR_PAT", "color": "#cbd5e1", "z": -10},
  {"op": "layer.add", "name": "FLOOR_BASE", "color": "#f1f5f9", "z": -10},
  {"op": "layer.add", "name": "FURN", "color": "#334155", "z": 20},
  {"op": "layer.add", "name": "WALL", "color": "#0f172a", "line_weight": 0.5, "z": 30},
  {"op": "layer.add", "name": "DIM", "color": "#475569", "z": 40},
  {"op": "draw.rect", "from": [0, 0], "to": [400, 300], "layer": "FLOOR_BASE"},
  {"op": "draw.hatch", "boundary": [[0,0],[400,0],[400,300],[0,300]],
   "holes": [[[60,60],[340,60],[340,240],[60,240]]], "pattern": "ANSI31", "scale": 4, "layer": "FLOOR_PAT"},
  {"op": "draw.rect", "from": [80, 80], "to": [320, 200], "fillet": 8, "layer": "FURN"},
  {"op": "draw.dim_chain", "points": [[0,0],[140,0],[260,0],[400,0]], "offset": -45, "layer": "DIM"},
  {"op": "draw.dim_chain", "points": [[140,0],[140,300]], "at": [90,150], "prefix": "C1 ", "layer": "DIM"},
  {"op": "draw.leader", "points": [[200,100],[240,160],[300,160]], "text": "Sofa 2400", "layer": "DIM"}
]
```

- `offset` for the bottom chain is negative because the left normal of a left→right chain points up;
  the vertical chain uses `at` (any point at the desired normal distance) with a `prefix` override.
- The full reference is [`examples/gallery/apartment_plan.py`](examples/gallery/apartment_plan.py):
  a 527-op A3 residential plan (20 layers `z=-10…63`, 25 blocks, 3 dimension chains, 16 hatches
  with holes, title block, north arrow, notes, legend and area schedule) rendered to
  [`docs/images/showcase-apartment-plan.png`](docs/images/showcase-apartment-plan.png). Build
  workflow: run the Python generator → `cadrs doc new plan.cad.json --name "…" --units cm` →
  `cadrs apply plan.cad.json plan.ops.json` → `cadrs render … --width 1820 --height 1300 --view extents --padding 10 --supersample 2`.
- Keep important labels clear of furniture fills (they are painted at whatever layer `z` they sit
  on); inspect crops of the rendered PNG when the sheet is dense.
- **Mechanical assembly sheet (1000×1000 mm, 10000×10000 px)**: [`examples/gallery/reducer_assembly.py`](examples/gallery/reducer_assembly.py)
  derives everything from one parameter set (m=2, z1=21, z2=89 → a=110 mm, d1/d2=42/178, da=46/182,
  df=37/173, i=4.238; bearings 6206/6208; 18×M16 flange bolts) and emits 847 ops over 42 `z`-ordered
  layers (view fills 0–3.5, hatch 4, oil 5–6, gear 7–8, bearings 9–10, shaft 11–12, caps 17–18,
  outlines 20–22, centre/hidden 23–24, dims 30, table header fills 39.5, text 40, balloons 42–43,
  frame/title 50–53) → `reducer_assembly.ops.json` → `reducer_assembly.cad.json` (878 entities) →
  `docs/images/showcase-reducer-assembly-10k.png` (10000×10000, ~62 s with `supersample 1`;
  use `--line-width 2.0` at this size) and `showcase-reducer-assembly-preview.png` (1800 px downscale).
  Techniques worth copying: keep parameters in one place and compute every drawn coordinate from
  them; pair a solid fill layer (`z`) with its outline layer (`z+1`) per part so parts occlude each
  other (shaft over bearing over wall hatch, caps over shaft); `draw.hatch` with `angle` gives
  opposite 45°/135° hatching on mating parts; holes are white discs on a high fill layer; use the
  mechanical ops instead of hand-drawing symbols — `draw.center_mark` for anchor holes,
  `draw.datum` for datum features A/B/C, `draw.surface_finish` for Ra 3.2/1.6, `draw.fcf` for
  coaxiality Ø0.03 A B and runout 0.025 A, `draw.balloon` for numbered parts (8 balloons); table
  cells use `draw.text` with `align: "middle"` (centre) or a manual baseline such as
  `cy - 0.34*height` (left/right); put table header band fills on a layer *below* 40 so header text
  (z 40) stays visible. Gotchas: a `#ffffff` layer colour is treated as "default white" and renders
  as contrast ink — pass `"color": "#ffffff"` on `draw.text` for white-on-dark title blocks;
  built-in stroke text now renders lowercase a–z (and `± × ≤ ≥ [ ]`) as true glyphs, so write `mm`,
  `kW`, `r/min`, `z1=21` normally.
- **PCB / HDI sheet (20×30 mm board, 3:1, 10000×10000 px)**: [`examples/gallery/pcb_hdi.py`](examples/gallery/pcb_hdi.py)
  builds a 6-layer 1+4+1 HDI board (HDC-2030) on a 260×190 mm sheet with 3007 ops over 60 `z`
  layers → 6989 entities (`195` placements, `557` pads, `318` vias, `1089` traces) → `pcb_hdi.ops.json`
  → `pcb_hdi.cad.json` → `docs/images/showcase-pcb-10k.png` + `showcase-pcb-preview.png`. Use the
  five PCB ops instead of hand-drawing copper: `draw.pcb_footprint` (`kind` = `chip` with
  `preset: "0201"…"1206"` / `dual` / `quad` / `bga` / `fpc` / `usb_c` / `crystal`; `scale: 3` draws
  real-mm parts on a 3:1 view; pads, silk body + pin-1 dot, refdes, courtyard, thermal vias and
  BGA fan-out vias come out in one op; returns `aliases[]`), `draw.pcb_pad`, `draw.pcb_via`
  (`kind`: `through`/`blind`/`buried`/`micro`), `draw.pcb_trace` (`width`, `cap`, `joint`),
  `draw.pcb_pour` (`boundary`, `holes`, `keepouts`, `thermals` with `spokes`/`width`/`rot`).
  Gotchas learned from this sheet: give every layer an explicit `z` and keep copper fills below
  silk/text; check each view with `render --view "window:x,y,w,h"` crops; a fill layer colour is
  used as-is (pass `color` on the op to override per part); drill holes are opaque fills in the
  board colour, so a via drawn later on a higher `z` layer hides the drill of one below — draw
  vias/pads/text in ascending `z` order and verify with zoomed crops.

---

## 5. Response handling & retries

- Parse stdout as JSON **even when exit code ≠ 0** (Cadrs writes its error envelope to stdout).
- If stdout is not valid JSON, the process failed before Cadrs ran (binary missing, wrong working
  directory, PowerShell quoting). Check `cadrs version` first.
- Quoting on Windows PowerShell: wrap point lists / JSON-ish strings in double quotes:
  `--points "0,0 100,0 100,50"`, `--color "#ff6600"`. Passing ops JSON via a file avoids shell
  quoting entirely; `-` reads from stdin: `Get-Content ops.json -Raw | cadrs apply plan.cad.json -`.
- Never call `apply` blindly twice on failure — fix the offending op first (the previous batch was
  fully rolled back, so re-submitting the corrected full batch is safe).
- Read-only commands (`query.*`, `layer list`, `block list`, `constraint list`, `view show`) never
  touch undo history, so polling them is safe.

---

## 6. Error codes → what to do

| `error.code` | Typical cause | Fix |
| --- | --- | --- |
| `E_USAGE` (exit 2) | missing subcommand / bad flag / unclosed quote / malformed coordinate | read `--help`; fix command syntax |
| `E_IO` | drawing file or output path missing; `io import` output exists | `doc new`/check path; add `--force` to overwrite import output |
| `E_FORMAT` | corrupt `.cad.json` / invalid ops JSON / unsupported extension | validate JSON; check supported extensions in `error.hint` |
| `E_NOT_FOUND` | unknown alias/UUID, layer, block, constraint index, view | `query list` / `layer list` / `block list` / `constraint list` |
| `E_UNKNOWN_LAYER` | op referenced a layer that doesn't exist | add `{"op":"layer.add","name":…}` before drawing on it |
| `E_UNKNOWN_OP` | typo or missing `"op"` field | `cadrs ops` and copy the exact name |
| `E_BAD_ARG` | wrong shape/range, both entities fixed, constraint solve not converged | read `message`/`hint`; adjust op params, relax constraints or give fewer `--fix` |
| `E_UNSUPPORTED` | geometry type not supported for this command (e.g. offset on unsupported entity, non-DXF export extension) | adjust target or output format |
| `E_RENDER` | raster encoder failed (bad size/format) | check `--width/--height` (1..10000) and extension |
| `E_EMPTY` | operation requires geometry but drawing/selection is empty | draw something first or pass targets |

For `apply` failures also read `error.op_index`: the batch was rolled back, so change that op and
re-submit the whole batch.

---

## 7. Prompt template for an agent

Copy/paste this as the system (or task) prompt for an LLM agent that has shell access:

```text
You are a CAD drafting agent driving the `cadrs` CLI (a 2D CAD library written in Rust, JSON in / JSON out).
Environment: shell with `cadrs` on PATH (verify with `cadrs version`).

Goal: {describe the drawing or analysis the user wants, with units and approximate dimensions}

Rules:
1. Discover capabilities first: run `cadrs ops` (machine-readable op schema) and `cadrs --help`.
2. Never edit .cad.json by hand. Create with `cadrs doc new <file> --units mm`, mutate with
   `cadrs apply <file> <ops.json>` (atomic batches), inspect with `cadrs query …` / `cadrs doc audit`.
3. Give every important entity an alias with "as": "room" / "bolt1" / "base"; reuse aliases in
   later ops. Angles are degrees; points are [x, y]; colors are "#RRGGBB".
4. After every apply check `"ok"`. On failure read error.code, error.message, error.hint and
   error.op_index; fix the batch and resubmit (a failed batch leaves the file unchanged).
5. Verify the result: run `cadrs doc audit <file>`, list entities (`cadrs query list <file>`), and
   render a preview (`cadrs render <file> -o preview.png --width 1400 --height 1000 --view extents
   --supersample 2`). If you can view images, inspect preview.png and fix visual issues; otherwise
   check geometry numerically with `query measure` and `frame`.
6. Deliver: the .cad.json file, preview.png, and if useful a DXF export (`cadrs io export <file> -o
   out.dxf`). Report the exact alias names and key measurements back to the user.
7. Use Unicode/CJK freely in draw.text when a system CJK font exists (Windows/macOS/Linux default);
   ASCII uses the built-in vector font, other scripts need the fallback font (see CADRS_FONT).
```

Small task prompt example:

```text
Draw an 800 x 500 mm bracket plate with two mounting holes (r=12) centered at (60,250) and
(740,250), a central bore (r=90) at (400,250), overall dimensions on the bottom and right, and a
title "BRACKET PLATE". Render preview.png at 1400x1000 and export bracket.dxf. Verify hole count
and plate area.
```

An agent following this file should answer with the expected tool loop:

```text
cadrs doc new bracket.cad.json --name "Bracket" --units mm
→ write ops.json (layers, rounded plate polyline, 3 circles, dimensions, title) → cadrs apply …
cadrs render bracket.cad.json -o preview.png --width 1400 --height 1000
cadrs query measure area bracket.cad.json --targets plate
cadrs io export bracket.cad.json -o bracket.dxf
```

---

## 8. Known limits

- **Library + CLI**: Cadrs is a 2D CAD library written in Rust with a CLI. Static previews come from
  `render` (PNG/JPEG/WebP/BMP/SVG) or `frame` (JSON display list). Live preview is exposed only as
  the library API `cadrs::preview` (`render_ansi` terminal frame text at `width × (height·2)` pixels
  via `▀`; `render_svg`; `LiveSvgWatcher` polling loop writing a vector SVG plus auto-refreshing
  `.html` viewer; `open_in_browser` launches the default browser and needs a desktop session).
  There is no CLI command for live preview.
- **Threads**: parallel paths only engage above their size thresholds (see `docs/USAGE.md`);
  `CADRS_THREADS=1` disables them. Results are deterministic and identical across thread counts.
- **Text font**: Latin letters (A–Z and lowercase a–z), digits, punctuation and engineering symbols
  (`± × ≤ ≥ [ ]`) use a built-in single-stroke vector font.
  Non-Latin scripts (e.g. CJK) rely on a system TrueType outline font found at runtime
  (`msyh.ttc`/`Deng.ttf`/`simhei.ttf`/`simsun.ttc` on Windows, `PingFang.ttc` on macOS, Noto
  CJK/WenQuanYi/DejaVu on Linux, or `CADRS_FONT=/path/to/font`); if none exists, missing glyphs
  render blank. `bold` only thickens stroke-font text.
- **Hatch patterns + holes** render as clipped line families (and even-odd cut-outs for `holes`) in
  `render`, `frame`, SVG and raster; DXF export does not write native `HATCH` entities (solid hatch
  → `SOLID` triangles, pattern hatch and holes skipped). DXF is R12-style ASCII: ELLIPSE/SPLINE/
  DIMENSION export as POLYLINE; pattern HATCH, 3DFACE, VIEWPORT, XLINE and MTEXT are skipped on
  import. No PDF/EPS/DWG output.
- **Layer `z`** is a Cadrs layer property (not part of DXF); DXF round-trips ignore it and fall back
  to the single-group fills-before-strokes order. `draw.dim_chain` returns multiple aliases; it does
  not accept `"as"` for that reason. `draw.leader` creates three entities (arrow + polyline + text).
- **History**: undo stack holds at most 20 snapshots per drawing (`MAX_UNDO`), persisted inside
  `.cad.json` (file size grows accordingly).
- **Constraint solver**: damped Gauss-Newton numerical solver for point/line/circle/arc; it moves
  endpoints/centers rather than rotating rigid bodies; degenerate or conflicting systems return
  `E_BAD_ARG` with residual information and leave the file unchanged.
- **Version**: `2026.0.1227`, license MIT, repository <https://github.com/sksuii/cadrs>.