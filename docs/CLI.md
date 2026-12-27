# Cadrs CLI Reference

`cadrs` is the command-line front end of the Cadrs 2D CAD library. Every command reads and writes a
`.cad.json` drawing file and prints **one JSON envelope to stdout**, which makes it usable both by
humans in a terminal and by AI agents / scripts that need stable, parseable results.

- Version: `2026.0.1227` (`cadrs version`, `cadrs --version`)
- Install from source: `cargo install --path . --bin cadrs`
- Machine-readable op catalog: `cadrs ops` (JSON array of 72 ops with parameter schemas)
- Health check: `cadrs doctor`

> 中文版速查见 [README.zh-CN.md](../README.zh-CN.md)。本文件是完整命令参考（英文）。

---

## 1. Conventions

| Notation | Meaning |
| --- | --- |
| `<FILE>` | Path to a drawing file (`.cad.json`, the native Cadrs format). Created by `doc new` or `io import`. |
| `<T>`, `<T>...` | Entity target: a short alias (`e1`, `wall1`, …) **or** a full UUID. Aliases are stored inside the drawing and stay stable across invocations. |
| `X,Y` | A 2D point in world units: `100,60`, `-5.5,12`. |
| `X,Y ...` | A space-separated point list inside one argument: `"0,0 100,0 100,50"`. |
| `DEG` | Angles are in **degrees** (counter-clockwise positive). DXF TEXT rotation is stored in radians internally and converted on input/output. |
| `#RRGGBB` | Color. Draw/edit flags also accept `[r,g,b]` or an AutoCAD Color Index `1~255`. |
| `<NAME>` | Layer / block name. The drawing always starts with `ModelSpace` and `PaperSpace` layers; current layer defaults to `ModelSpace`. |

Behavior guarantees:

- **Atomic writes** — the drawing file is written via temp file + rename; a failed command never leaves a half-written file.
- **Transactions** — mutating commands and `apply` run as one transaction. On failure the in-memory state and the file are rolled back byte-for-byte.
- **Aliases** — `--as NAME` (or `"as": "NAME"` in ops) assigns a readable alias; otherwise `eN` is allocated. `edit erase` also removes aliases and any constraints referencing removed entities.
- **Undo** — mutating commands push a snapshot (up to 20 levels) to the undo stack. Read-only commands (`query.*`, `layer list`, `block list`, `constraint list`, `view show`, `doc info/audit/stats`, `history log`) never touch the stack.
- **Library + CLI** — Cadrs is a 2D CAD library written in Rust with a command-line front end; `render` and `frame` are the CLI presentation endpoints, and the Rust crate or the C ABI can be used directly from your application (see [USAGE.md](USAGE.md)). Live preview (ANSI frames or a live vector SVG page) is a library API (`cadrs::preview`), not a CLI command. Rendering is multithreaded by default (`CADRS_THREADS=N` overrides the worker count; `CADRS_THREADS=1` forces single-threaded rendering, which is pixel-identical to the parallel path).

---

## 2. Output protocol

### 2.1 Success

```json
{"ok": true, "command": "draw.line", "data": {"alias": "e3", "id": "…uuid…", "file": "plan.cad.json"}}
```

Every command returns `{"ok": true, "command": "<dotted name>", "data": { … }}` with exit code `0`.
Two intentional exceptions:

- `cadrs ops [--json] [--pretty]` prints the **bare op catalog JSON array** (no envelope) so tools can pipe it directly into `jq` or another program.
- `cadrs --help` / `cadrs help` / `cadrs version` / `cadrs --version` use normal CLI text output.

### 2.2 Failure

```json
{
  "ok": false,
  "command": "apply",
  "error": {
    "code": "E_UNKNOWN_LAYER",
    "message": "layer 'foo' not found",
    "hint": "先用 {\"op\":\"layer.add\",\"name\":\"foo\"} 创建图层；第 2 条 op 'draw.rect' 失败，整批已回滚（文件未改动）",
    "op_index": 2
  }
}
```

- `error.code` — stable machine-readable code (table below).
- `error.message` — human-readable reason (Chinese; details include offending names/indices).
- `error.hint` — optional actionable suggestion.
- `error.op_index` — present when a batch op failed; 0-based index into the `ops` array.
- Errors go to **stdout** as the same JSON envelope (so `cadrs … | jq .ok` always works); clap usage errors also print a short message to stderr.

### 2.3 Error codes & exit codes

| Code | Exit | Meaning |
| --- | --- | --- |
| `E_USAGE` | 2 | Invalid CLI usage: unknown flag / missing subcommand / malformed coordinate or script line. |
| `E_IO` | 1 | File cannot be read/written, or `io import` output exists without `--force`. |
| `E_FORMAT` | 1 | Malformed drawing file / ops JSON / unsupported file format. |
| `E_NOT_FOUND` | 1 | Drawing file, alias/UUID, layer, block, constraint index or view does not exist. |
| `E_BAD_ARG` | 1 | Argument out of range, wrong shape, solver did not converge, etc. |
| `E_UNKNOWN_LAYER` | 1 | Entity referenced a layer that is not defined. |
| `E_UNKNOWN_OP` | 1 | `apply` / `run` / C ABI received an unknown `op` name. |
| `E_UNSUPPORTED` | 1 | Requested capability is not supported for this entity/format. |
| `E_RENDER` | 1 | Rasterization / image encoding failed. |
| `E_EMPTY` | 1 | Operation needs geometry but the drawing (or selection) is empty. |

Exit code `0` = success, `1` = domain error, `2` = usage error.

---

## 3. Five-minute tour

```powershell
cadrs doctor
cadrs doc new plan.cad.json --name "Apartment A" --units mm

cadrs layer add plan.cad.json WALL --color "#1e293b" --line-weight 0.5
cadrs draw rect plan.cad.json --from 0,0 --to 200,120 --layer WALL --as room
cadrs draw circle plan.cad.json --center 100,60 --radius 30 --layer WALL --as table
cadrs draw text plan.cad.json --at 78,128 --text "ROOM A" --height 10

cadrs render plan.cad.json -o plan.png --width 1200 --height 800 --view extents --grid
cadrs frame  plan.cad.json --width 800 --height 600 --selection room --grips

cadrs io export plan.cad.json -o plan.dxf
cadrs io import plan.dxf -o plan-from-dxf.cad.json
cadrs query measure area plan-from-dxf.cad.json --targets e1
```

Batch mode is the preferred way for agents — one file, one transaction, one JSON array:

```json
{
  "ops": [
    {"op": "layer.add", "name": "walls", "color": "#ff6600"},
    {"op": "draw.polyline", "points": [[0,0],[200,0],[200,120],[0,120]], "closed": true, "layer": "walls", "as": "room"},
    {"op": "draw.circle", "center": [100,60], "radius": 30, "as": "c1"},
    {"op": "draw.text", "at": [95,125], "text": "Plan A", "height": 8},
    {"op": "draw.dim_linear", "p1": [0,0], "p2": [200,0], "at": [100,-15]},
    {"op": "edit.move", "targets": ["c1"], "by": [10, 0]}
  ]
}
```

```powershell
cadrs apply plan.cad.json ops.json          # atomic batch
cadrs apply plan.cad.json -                 # read ops JSON from stdin
cadrs apply plan.cad.json ops.json --dry-run
```

Success returns `{"ok":true,"command":"apply","data":{"applied":6,"aliases":{…},"entities":…,"layers":…}}`.
If op #N fails nothing is written: `error.op_index = N - 1`, `hint` states the batch was rolled back, and the file bytes are unchanged.

---

## 4. Command reference

Run `cadrs <group> --help` or `cadrs <group> <cmd> --help` for the built-in help at any time.

### 4.1 `doc` — drawing file lifecycle

| Command | Description |
| --- | --- |
| `cadrs doc new <FILE> [--name NAME] [--units mm\|cm\|m\|km\|in\|ft\|mi]` | Create a new empty `.cad.json` drawing (default unit `mm`). |
| `cadrs doc info <FILE>` | Summary: name, units, entity / layer / block / constraint counts, extents, file size. |
| `cadrs doc set <FILE> [--name NAME] [--units UNIT]` | Rename the document or change its unit tag (geometry coordinates are not rescaled). |
| `cadrs doc audit <FILE>` | Scan for bad entities: NaN/inf coordinates, radius ≤ 0, empty polylines, dangling layer references, invalid constraint references. |
| `cadrs doc stats <FILE>` | Entity counts grouped by type and by layer. |

### 4.2 `layer` — layers

| Command | Description |
| --- | --- |
| `cadrs layer add <FILE> <NAME> [--color C] [--line-weight MM] [--line-type T] [--z Z]` | Add a layer. `--line-type` accepts `CONTINUOUS`, `DASHED`, `HIDDEN`, `CENTER`, `DASHDOT` (stored uppercase, DXF compatible). `--z` sets the layer paint order (larger `z` paints on top, negative allowed, default `0`); `frame`/`render` paint each `z` group bottom-up in three passes (fills → hatch pattern lines → linework), so floor patterns at `z=-10` never cover furniture fills at `z=20`. |
| `cadrs layer set <FILE> <NAME> [--color C] [--line-weight MM] [--line-type T] [--z Z] [--visible on\|off] [--locked on\|off] [--frozen on\|off] [--new-name NAME]` | Change layer properties, paint order `z`, or rename. |
| `cadrs layer del <FILE> <NAME> [--move-to LAYER] [--force]` | Delete a layer. If it still has entities, either migrate them with `--move-to` or force (`--force`) to reassign them to the current layer. Default layers cannot be removed. |
| `cadrs layer list <FILE>` | List layers with color, line weight, linetype, paint order `z` (default `0`), `visibility` (`"visible"` / `"hidden"` / `"frozen"` / `"locked"`), entity count. |
| `cadrs layer current <FILE> <NAME>` | Set the layer used when a draw op omits `layer`. |

### 4.3 `draw` — create geometry

All `draw` commands accept the common trailing options `--as NAME` (alias), `--layer L` (default
current layer), `--color C`, `--linetype LT` (alias `--line-type`; `CONTINUOUS` / `DASHED` /
`HIDDEN` / `CENTER` / `DASHDOT` / `DOTTED` / `PHANTOM` / `BYLAYER`) and `--line-weight MM` (> 0).
`--linetype`/`--line-weight` write entity-level property overrides (taken uppercase/string); an
omitted linetype follows the layer. Every command returns `{"alias", "id", "type", …}` in `data`.

| Command | Options |
| --- | --- |
| `draw line <FILE>` | `--from X,Y --to X,Y` |
| `draw polyline <FILE>` | `--points "X,Y X,Y ..." [--closed]` |
| `draw rect <FILE>` | `--from X,Y --to X,Y [--fillet R]` (axis-aligned closed polyline; `R > 0` produces a rounded rectangle, clamped to half the short side, 10 arc segments per corner) |
| `draw polygon <FILE>` | `--center X,Y --radius R --sides N [--rotation DEG]` |
| `draw circle <FILE>` | `--center X,Y (--radius R \| --diameter D)` |
| `draw arc <FILE>` | `--center X,Y --radius R --start DEG --end DEG [--cw]` **or** `--3p X1,Y1 X2,Y2 X3,Y3` |
| `draw ellipse <FILE>` | `--center X,Y --rx A --ry B [--rotation DEG]` (`rx ≥ ry` is normalized) |
| `draw point <FILE>` | `--at X,Y` |
| `draw text <FILE>` | `--at X,Y --text "..." [--height H] [--rotation DEG] [--align left\|center\|right\|middle] [--width-factor F] [--bold] [--italic] [--underline]` — default height `2.5`; `\n` breaks lines (line step 1.45×height); `middle` centers both horizontally and vertically; A–Z/a–z/0–9 and `± × ≤ ≥ [ ]` use the built-in stroke font (lowercase letters render as true lowercase), other characters (e.g. Chinese) render as system TrueType outlines when a font is available (see `CADRS_FONT`). |
| `draw spline <FILE>` | `--points "X,Y ..."` (≥ 3 control points) |
| `draw solid <FILE>` | `--points "X,Y ..."` (3 or 4 vertices; filled quadrilateral/triangle) `[--color C]` |
| `draw hatch <FILE>` | `--boundary "X,Y ..." [--hole "X,Y ..."]... [--pattern P] [--scale S] [--angle DEG] [--color C]` — `SOLID` (default) fills solid with `--color`; pattern names such as `ANSI31`, `ANSI37`, `GRID`, `CROSS`, `BRICK`, `DASH`, `DIAGONAL`, `ISO01`… or aliases `LINE`/`HORIZONTAL`/`VERTICAL` are clipped to the boundary and drawn as strokes (color from layer/`color` override); `--scale` multiplies spacing, `--angle` rotates; unknown pattern falls back to 45° lines. Each repeatable `--hole` adds an interior ring (≥ 3 points): solid fills cut it out via even-odd, pattern lines clip around it. |
| `draw dim linear\|aligned <FILE>` | `--p1 X,Y --p2 X,Y [--at X,Y] [--text-height H] [--text S] [--prefix S] [--suffix S]` — omit `--text-height` to auto-size (`2.5…`, linear/aligned ≈ 0.025×length); filled arrowheads, text lifted 0.22×height above the dimension line. `--text` replaces the measured number, `--prefix`/`--suffix` wrap it. |
| `draw dim radial\|diameter <FILE>` | `--center X,Y --point X,Y` (or `--radius R`) `[--text-height H] [--text S] [--prefix S] [--suffix S]` — auto height ≈ 0.08×radius; same text overrides. |
| `draw dim angular <FILE>` | `--vertex V --p1 P1 --p2 P2 [--text-height H] [--text S] [--prefix S] [--suffix S]` — auto height ≈ 0.06×radius; same text overrides. |
| `draw dim chain <FILE>` | `--points "X,Y X,Y ..." [--at X,Y \| --offset D] [--text-height H] [--prefix S] [--suffix S]` — one op emits a linear dimension for every adjacent point pair (≥ 2 points, usually collinear; the first segment defines the axis). The offset is signed along the left normal `n = (-uy, ux)`: positive = left of the travel direction (up for left→right chains, west for bottom→top chains); defaults to 15 % of the chain span. Returns `{type:"dim_chain", count, aliases[], offset}`. |
| `draw leader <FILE>` | `--points "X,Y ..." --text "..." [--height H]` — creates three entities: a solid triangular arrowhead at the first point, the leader polyline, and the text; returns `{alias, text_alias, text_id, arrow_id, segments}` (auto height ≈ 0.12×total length). |
| `draw center-mark <FILE>` | `--center X,Y (--radius R \| --size S) [--extend E]` — mechanical center mark: horizontal + vertical CENTER-linetype strokes; with `--radius` the cross half-length is `radius + extend` (default `extend = 0.15×radius`), returns `{type:"center_mark", center, half, aliases[], ids[]}`. Alias: `center_mark`. |
| `draw datum <FILE>` | `--letter A --point X,Y [--direction "dx,dy"] [--height H] [--distance D] [--box-size B] [--frame-at X,Y]` — GB/T 1182 datum feature symbol: filled triangle at the contact point, leader, letter frame (4 entities). Default direction `0,-1`, height `5`, box edge `1.6×height`, distance `4.8×height`. |
| `draw surface-finish <FILE>` | `--at X,Y (--value "Ra 3.2" \| --ra 3.2) [--height H] [--angle DEG] [--removed] [--no-shelf]` — GB/T 131 surface texture symbol: 60° check mark, optional material-removal closed bar, shelf line and Ra text (default height `5`). Alias: `surface_finish`. |
| `draw fcf <FILE>` | `--at X,Y --symbol <kind> --tolerance "Ø0.02" [--datums "A B"] [--height H] [--points "X,Y X,Y ..."] [--no-arrow]` — feature control frame `[symbol│tolerance│datum│…]`, 14 symbol kinds: `straightness flatness circularity cylindricity profile_line profile_surface parallelism perpendicularity angularity position concentricity symmetry runout total_runout` (Unicode symbols such as `◎`/`⌭`/`↗` also accepted); optional leader polyline with solid arrow at the first point, auto-joined to the frame's left mid-edge. |
| `draw balloon <FILE>` | `--at X,Y --number 5 [--points "X,Y ..."] [--height H] [--radius R] [--no-arrow]` — part-number balloon: circle (default radius `1.15×height`), centred number, optional leader whose last point snaps to the circle rim and a solid arrow at the first point. |
| `draw grid-bubble <FILE>` | `--at X,Y --label A [--radius R] [--height H] [--tail L] [--direction "dx,dy"]` — architectural grid-axis bubble: circle (default radius `1.35×height`, height default 4), centred label, optional axis tail line of length `--tail` leaving the circle along `--direction` (default `0,-1`). Alias: `grid_bubble`, plus generic `draw.axis_bubble`. |
| `draw level-mark <FILE>` | `--at X,Y --value "±0.000" [--height H] [--side right\|left] [--shelf-length L]` — elevation mark: inverted triangle with its apex at `at`, horizontal shelf and value text on the chosen side (default `right`). Alias: `level_mark`, plus `draw.elevation_mark`. |
| `draw north-arrow <FILE>` | `--at X,Y [--radius R] [--angle DEG] [--label N] [--height H]` — north arrow: outer circle, filled/hollow pointer rotated by `--angle` (degrees CCW from north) and the `N` (or custom) letter. Alias: `north_arrow`. |
| `draw scale-bar <FILE>` | `--at X,Y --segment L [--count N] [--height H] [--text-height H] [--labels "0,10,20"] [--step S]` — graphic scale bar: alternating solid/open segments starting at `at` to the right, outline box, tick labels (`--labels` comma-separated, or auto `0…N×segment`; `--step S` appends the scale ratio `1:S`). Alias: `scale_bar`. |
| `draw index-symbol <FILE>` | `--at X,Y --top A [--bottom "JS-04"] [--radius R] [--height H] [--points "X,Y ..."] [--no-arrow]` — detail/section index symbol: circle split by a horizontal diameter, reference in the upper half and sheet/detail number in the lower half, optional leader whose last point snaps to the rim with a solid arrow at the first point. Alias: `index_symbol`, plus `draw.detail_index`. |
| `draw revision-cloud <FILE>` | `--from X,Y --to X,Y` **or** `--points "X,Y ..."` `[--radius R]` — revision cloud: closed polyline whose edges are replaced by outward convex arcs (arc radius default 3) around a rectangle or arbitrary polygon. Alias: `revision_cloud`, plus `draw.revcloud`. |
| `draw pcb-pad <FILE>` | `--at X,Y --size W,H [--shape roundrect\|rect\|circle\|oval] [--radius R] [--rotation DEG] [--drill D] [--outline-layer L]` — copper pad: solid rounded-rectangle (default corner radius 0.25×short side) / rectangle / circle / oval, optional rotation and a circular drill cut-out at the centre (through-hole pads). Emits fill (+ outline stroke on `outline_layer`, + drill fill on the pad layer). Alias: `pcb_pad`. |
| `draw pcb-via <FILE>` | `--at X,Y [--pad 0.45] [--drill 0.20] [--kind through\|blind\|buried\|micro] [--outline-layer L]` — via: annular pad fill with a concentric drill cut-out and a small radial highlight ring; `kind` only labels/colours the via in reports and picks the default appearance. Alias: `pcb_via`. |
| `draw pcb-trace <FILE>` | `--points "X,Y ..." --width W [--closed] [--cap round\|square\|butt] [--joint round\|miter]` — PCB trace: solid copper ribbon of width `W` following the polyline (≥ 2 points) with capped ends and joined corners (round by default; `miter` gives 45°/90° mitred corners), emitted as one fill per segment/cap/joint. Alias: `pcb_trace`. |
| `draw pcb-pour <FILE>` | `--boundary "X,Y ..." [--pattern SOLID\|ANSI31\|…] [--scale S] [--angle DEG] [--clearance C] [--holes JSON] [--keepouts JSON] [--thermals JSON]` — copper pour: solid or pattern fill clipped to the boundary with even-odd holes, circular keep-outs and thermal-relief pads. `--holes` is a JSON array of rings (`[[x,y],…]`, or a single ring string); `--keepouts` is `[{"at":[x,y],"r":R},…]` (also accepts `[[x,y,r],…]`; hole radius `r + clearance`); `--thermals` is `[{"at":[x,y],"r":R,"spokes":4,"width":0.25,"rot":0,"clearance":…},…]` (annular hole `r + clearance` plus solid spokes bridging from 0.85 r outward). `--clearance` (default 0.25) is the default gap for keep-outs and thermals. Alias: `pcb_pour`. |
| `draw pcb-footprint <FILE>` | `--kind chip\|dual\|quad\|bga\|fpc\|usb_c\|crystal --at X,Y [--rotation DEG] [--scale S] [--body W,H] [--pad W,H] [--pitch P] [--refdes U1] [--silk-layer L] [--courtyard-layer L] [--outline-layer L] [--via-layer L]` plus kind-specific options (see below) — parametric footprint that emits the whole land pattern in one op: pads, optional outlines, silk body outline + pin-1 marker + polarity band, reference designator, courtyard rectangle, thermal vias / BGA fan-out vias. `--scale` multiplies every local dimension (pass `3.0` to draw a 1:1 mm part on a 3:1 board view). Alias: `pcb_footprint`. |

PCB footprint kinds and their extra options:

| Kind | Options |
| --- | --- |
| `chip` | `--preset 0201\|0402\|0603\|0805\|1206` (fills `body`/`pad`/`gap` defaults), `--gap G`, `--polarity` (draw polarity band). 2-pad passive. |
| `dual` | `--pins N` per side (`--pins-left`, `--pins-right` override), `--row-gap G`, `--center-pad W,H`, `--thermal-vias JSON` (`{rows,cols,pitch,pad,drill}`). SOT-23 / SOIC / TSSOP style. |
| `quad` | `--pins N` per side, `--center-pad W,H`, `--thermal-vias JSON`. QFP / QFN style. |
| `bga` | `--rows N --cols N`, `--depopulate "[\"r,c\",…]"` (or `[[r,c],…]`), `--depop-center "[rows,cols]"`, `--fanout JSON` (`{pad,drill,offset,stub,via_layer}` — peripheral fan-out vias + stubs), `--pad D` (ball diameter). |
| `fpc` | `--pins N` total, `--body-depth D`, `--anchor W,H` (2 mechanical anchor pads). |
| `usb_c` | `--body W,H` — 16-pin USB-C receptacle land pattern (12 fine-pitch SMD + 4 through-hole shield slots). |
| `crystal` | `--pins 2\|4`, `--pitch P` — 2-pad or 4-pad crystal with auto pad sizing from `body`. |

`pcb-footprint` also accepts `--refdes-height H`, `--refdes-side top\|bottom\|left\|right`, `--refdes-at X,Y`, `--refdes-layer L`, `--courtyard-margin M` (default 0.25×scale). It returns `{type:"pcb_footprint", kind, at, rotation, scale, pin_count, pad_count, via_count, thermal_via_count, fanout_via_count, draws, bounds, alias, refdes_alias, aliases[], ids[]}` (`aliases` lists every created entity's alias in creation order, first pad first).

### 4.4 `edit` — modify geometry

Targets (`<T>...`) are existing aliases or UUIDs. Commands return the affected aliases.

| Command | Options / behavior |
| --- | --- |
| `edit move <FILE> <T>...` | `--by DX,DY` or `--to X,Y` |
| `edit copy <FILE> <T>...` | `--by DX,DY` (or `--to`) `[--as NAME]` — copies entities and returns new aliases |
| `edit rotate <FILE> <T>...` | `--center X,Y --angle DEG` |
| `edit scale <FILE> <T>...` | `--center X,Y --factor F` (`F > 0`) |
| `edit mirror <FILE> <T>...` | `--axis X1,Y1,X2,Y2` |
| `edit offset <FILE> <T>...` | `--distance D [--side left\|right]` — line / circle / arc / polyline; modifies in place |
| `edit trim <FILE> <T>` | `--at X,Y` — trims the segment of a line closest to the pick point |
| `edit extend <FILE> <T>` | `--by LEN [--end start\|end\|both]` |
| `edit fillet <FILE> <T1> <T2>` | `--radius R [--as NAME]` — trims two lines and creates the fillet arc |
| `edit chamfer <FILE> <T1> <T2>` | `--d1 D [--d2 D] [--distance D] [--as NAME]` — trims two lines and creates the connecting segment |
| `edit array <FILE> <T>...` | Rectangular: `--rows R --cols C --spacing DX,DY`; polar: `--polar --center X,Y --count N [--angle DEG]` (full circle if `--angle` omitted) |
| `edit explode <FILE> <T>...` | Polylines → line segments; block references → independent entities |
| `edit set <FILE> <T>...` | `[--layer L] [--color C] [--linetype LT]` (stored uppercase, e.g. `"DASHED"`) |
| `edit erase <FILE> <T>...` | Delete entities, their aliases and constraints that reference them |

### 4.5 `block` — reusable block definitions

| Command | Description |
| --- | --- |
| `cadrs block define <FILE> <NAME> <T>... [--base X,Y]` | Move existing entities into a block definition (replaces same-named block). |
| `cadrs block insert <FILE> <NAME> --at X,Y [--scale S] [--scale-x SX] [--scale-y SY] [--rotation DEG] [--as NAME] [--layer L]` | Insert a block reference. |
| `cadrs block list <FILE>` | List block definitions, entity counts, origins. |
| `cadrs block explode <FILE> <T>` | Expand a block reference into transformed entities (or use `edit explode`). |

### 4.6 `constraint` — parametric constraints (18 kinds)

Supported kinds: `coincident`, `horizontal`, `vertical`, `parallel`, `perpendicular`, `tangent`,
`concentric`, `equal-length`, `equal-radius`, `midpoint`, `point-on-line`, `point-on-circle`,
`point-on-arc`, `symmetric`, `angle`, `collinear`, `parallel-x`, `parallel-y`.
Underscore spellings (`equal_length`, `point_on_line`) are normalized to hyphens.

| Command | Description |
| --- | --- |
| `cadrs constraint add <FILE> <TYPE> --entities e1,e2 [--value V] [--fix e1,e2]` | Add a constraint. `--value` is required for `angle` (degrees). `--fix` pins entities so the solver may not move them. Entity count / types are validated on add. |
| `cadrs constraint list <FILE>` | List constraints (`index`, `type`, `entities`, `value`, `fix`). |
| `cadrs constraint remove <FILE> <INDEX>` | Remove constraint by 0-based index. |
| `cadrs constraint solve <FILE> [--max-iterations N]` | Solve all constraints (damped Gauss-Newton, default 100, max 10000) and write solved geometry back. On non-convergence returns `E_BAD_ARG` and leaves the drawing unchanged. |

Example: make a slanted arm parallel to a fixed base and a cap perpendicular to it:

```powershell
cadrs constraint add bar.cad.json parallel --entities base,arm --fix base
cadrs constraint add bar.cad.json perpendicular --entities base,cap --fix base
cadrs constraint solve bar.cad.json --max-iterations 300
# data: {"success":true,"iterations":92,"residual_error":9.3e-7,"updated":["base","arm","cap"],…}
```

### 4.7 `query` — read-only inspection

| Command | Description |
| --- | --- |
| `query list <FILE> [--layer L] [--type line\|circle\|arc\|…]` | List entities (`alias`, `id`, `type`, `layer`, `color`). |
| `query get <FILE> <T>` | Full entity record: geometry, bbox, color, layer, properties. |
| `query bbox <FILE> [<T>...]` | Bounding box of the whole drawing or selected entities → `{min:[x,y], max:[x,y], width, height}`. |
| `query measure distance <FILE> ...` | `--from X,Y --to X,Y` **or** `--target <line>` |
| `query measure angle <FILE> ...` | `--vertex V --p1 P1 --p2 P2` **or** `--targets l1,l2` |
| `query measure area <FILE> ...` | `--targets T` (closed polyline / circle / ellipse / solid / hatch) **or** `--points "X,Y ..."` (shoelace) |
| `query measure radius <FILE> <T>` | Radius of a circle or arc |
| `query measure perimeter <FILE> <T>` | Length / perimeter / circumference of line, polyline, circle, arc, ellipse, spline |
| `query pick <FILE> --at X,Y [--tol PX] [--view VIEW] [--width W --height H]` | Hit-test at a world point using screen-pixel tolerance (`--tol`, default 8). `--view` uses the same syntax as `render`: `extents` (default), `stored`, `window:x,y,w,h`. |
| `query snap <FILE> --at X,Y [--radius PX] [--types endpoint,midpoint,center,…] [--intersections] [--view VIEW] [--width W --height H]` | Object snap: returns the nearest snap point and its kind (`endpoint`, `midpoint`, `center`, `node`, `quadrant`, `intersection`, `perpendicular`, `tangent`, `nearest`, `extension`). `--radius` defaults to 12 px. |
| `query text-size [FILE] --text "..." [--height H] [--width-factor F]` | Measure text layout with the same glyph-width table the renderer uses (the file argument is optional — no drawing is read or modified): returns `{width, height, line_count, line_widths[]}`; default text height `3.5`, width factor `1.0`. Handy for fitting table cells and labels before drawing. Also accepts `text_size` as an alias, and works as op `query.text_size`. |

Snap kinds: `endpoint`, `midpoint`, `center`, `node`, `quadrant`, `intersection`, `perpendicular`, `tangent`, `nearest`, `extension`.

### 4.8 `view` — stored viewport

| Command | Description |
| --- | --- |
| `view set <FILE> --center X,Y --scale PX_PER_UNIT` | Store a view by center + zoom. |
| `view set <FILE> --window X,Y,W,H` | Store a view that fits the given world rectangle. |
| `view extents <FILE> [--width W --height H]` | Fit the stored view to the drawing extents. |
| `view show <FILE>` | Read the stored view (`center`, `scale`). |

`render --view stored` and `frame --view stored` use this view; `query pick/snap` default to `extents` unless `--view stored` is passed.

### 4.9 `render` — raster / SVG output

```
cadrs render <FILE> -o <OUTPUT> [options]
```

| Option | Default | Description |
| --- | --- | --- |
| `-o, --output <OUTPUT>` | required | Extension selects the encoder: `.png` `.jpg` `.jpeg` `.webp` `.bmp` `.svg` |
| `--width <W>` / `--height <H>` | `1200` × `800` | Output pixel size (SVG uses the same logical size). |
| `--view <VIEW>` | `extents` | `extents` \| `stored` \| `window:x,y,w,h` |
| `--bg <#RRGGBB>` | `#FFFFFF` | Background color. |
| `--padding <PX>` | `24` | Margin around the fitted extents. |
| `--line-width <MULT>` | `1.0` | Line-width multiplier. |
| `--grid` / `--grid-step <WORLD_UNIT>` | off / auto | Overlay a background grid (plus X/Y axes). |
| `--no-layer-color` | off | Ignore layer/entity colors; use a contrast ink color on the background. |
| `--supersample <1..4>` | `2` | Anti-aliasing factor for raster output. |

Returned data includes output path, format, width, height and primitive statistics. The same
pipeline powers `Frame::to_svg()` / `Frame::to_raster()` in the library. Raster output uses a
coverage-buffer antialiased stroke rasterizer (smooth joins/caps and dashes, supersampled 2× by
default); SVG writes `stroke-dasharray` for linetypes, `fill-rule="evenodd"` for multi-ring fills
(including CJK outline glyphs) and `<polyline>` elements for clipped hatch pattern lines. Frame
construction emits every `Fill` before any `Stroke`, so hatches/fills never cover linework.

### 4.10 `frame` — display list JSON (rendering integration)

```
cadrs frame <FILE> [--width W] [--height H] [--view VIEW] [--grid] [--grid-step S]
             [--selection e1,e2] [--grips] [--snap-marker x,y[,kind]|at:x,y[,kind]]
             [--bg #RRGGBB] [--no-layer-color] [--output FILE] [--pretty]
```

Prints the standard JSON envelope whose `data` field is a `Frame` object (default `800×600`):
viewport/transform, `bbox_world`, background and a flat list of screen-space primitives. With
`--output <FILE>`, the raw `Frame` object (pretty-printed, *without* the envelope) is also written to
that file — ready to feed to a UI or a `frame` renderer.

- `{"type":"stroke","points":[[x,y],…],"closed":false,"color":[r,g,b],"width_px":1.2,"layer":"WALL","entity":"…uuid…","role":"geometry","dash":[16.0,4.0,3.0,4.0]}`
- `{"type":"fill","polygon":[[x,y],…],"holes":[[[x,y],…]],"color":[r,g,b],"layer":"WALL","entity":"…uuid…"}`
- `{"type":"marker","at":[x,y],"kind":"snapEndpoint","entity":null}`

Optional fields are omitted when unused: `dash` (screen-pixel on/off lengths for `DASHED`/`HIDDEN`/`CENTER`/`DASHDOT`/`DOTTED`/`PHANTOM`; scaled by line width; never set on text, dimensions, hatch/solid fills or pattern lines) and `holes` (extra rings evaluated with the even-odd rule together with `polygon`; used for glyph counters such as 口 in CJK outlines, hollow hatch rings and dimension arrowheads). Primitives are in paint order: layers are grouped by their `z` property (low → high) and each group is painted fills first, then clipped hatch pattern lines, then all linework (entity outlines, text, dimensions, selection highlight); with default `z = 0` this is simply **all fills first**, then strokes. `role` ∈ `geometry | selection | grip | grid | axis | snap | overlay`. `kind` ∈ `grip`, `pickBox`,
`snapEndpoint`, `snapMidpoint`, `snapCenter`, `snapNode`, `snapQuadrant`, `snapIntersection`,
`snapPerpendicular`, `snapTangent`, `snapNearest`, `snapExtension`.

`--selection` highlights entities (in `SELECTION_COLOR`), `--grips` adds grip markers on selected
entities, `--snap-marker` places a snap glyph (default kind `snapEndpoint`), `--grid` adds grid/axis
strokes, and `--output` also writes the JSON to a file. See [USAGE.md](USAGE.md) for the
full `FrameOptions` / `Frame` schema and how an application consumes it. For interactive live
preview (ANSI frame strings or a live vector SVG page) call the library API `cadrs::preview`
(see [USAGE.md](USAGE.md)); the CLI itself provides static `render` / `frame` output only.

### 4.11 `io` — import / export

| Command | Description |
| --- | --- |
| `cadrs io import <IN.dxf\|IN.svg> -o <OUT.cad.json> [--force]` | Convert DXF (R12-style ASCII) or SVG into a native drawing file. Fails with `E_IO` if `OUT` exists unless `--force`. |
| `cadrs io export <FILE> -o <OUT.(dxf\|svg\|json\|cadr\|png\|jpg\|jpeg\|webp\|bmp)> [--width W --height H]` | Export. `json`/`cadr` write the native drawing JSON; raster formats render using the same options as `render` defaults (width/height configurable). Other extensions return `E_UNSUPPORTED` with the supported list in `hint`. |

**DXF exchange matrix:**

| Geometry | DXF export | DXF import |
| --- | --- | --- |
| LINE, CIRCLE, ARC, POINT, POLYLINE (closed flag), TEXT, SOLID, INSERT | native R12 entities | native round-trip |
| ELLIPSE, SPLINE, DIMENSION, pattern HATCH, polyline-derived shapes | **decomposed** to `POLYLINE` (solid HATCH → `SOLID` triangles) | read back as `polyline` / `solid` (not restored as native types) |
| LAYER table | name, ACI color (62, negative = hidden), linetype (6), lineweight (370, 0.01 mm) | same fields restored; `"0"` maps to the default model-space layer |
| Entity color override | ACI 62 (nearest palette index) | restored as `color` property |
| Unsupported on import | — | `HATCH`, `DIMENSION`, `3DFACE`, `VIEWPORT`, `XLINE`, `MTEXT` are skipped; unknown records are skipped safely; malformed input returns `Err` (never panics). |

**SVG exchange:** SVG export is complete (strokes, dashed linetypes via `stroke-dasharray`,
multi-ring even-odd fills, clipped hatch pattern lines, solid dimension arrows, layer/entity
colors, text as vector strokes and outlined glyph paths, plus CJK outline paths). SVG import
parses `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon` and `path` elements only; text is
not imported.

**Native formats:** `.cad.json` (pretty JSON, human-editable — `document` is a plain `Document`
object and `cli` holds aliases, undo/redo, constraints and the stored view) and `.cadr` (compact
native export alias accepted by `io export`).

### 4.12 `history` — undo / redo

| Command | Description |
| --- | --- |
| `cadrs history undo <FILE> [--steps N]` | Revert the last `N` (default 1) mutating commands. |
| `cadrs history redo <FILE> [--steps N]` | Re-apply reverted commands. |
| `cadrs history log <FILE>` | Show undo stack labels (newest first), redo stack and sizes. |

History is capped at 20 snapshots per drawing (`MAX_UNDO`), persisted inside `.cad.json`.

### 4.13 `apply` — batch JSON ops

```
cadrs apply [--dry-run] <FILE> <OPS.json | ->
```

- Accepts either `{"ops":[…]}` or a bare JSON array `[…]`. `-` reads the JSON from stdin.
- All ops execute inside **one** undo entry and one transaction; a failure rolls everything back and reports `op_index`.
- `--dry-run` validates and executes in memory without writing the file (still checks all ops).
- An empty `ops` list returns `E_BAD_ARG`.
- Returns `{"applied": N, "aliases": {"name": "eN", …}, "entities": …, "layers": …}`.

### 4.14 `run` — script files

```
cadrs run <FILE> <SCRIPT.scr>
```

Each non-empty line is one `cadrs` subcommand **without** the leading binary and **without** `<FILE>`
(the drawing path is supplied once on the command line). `#` starts a comment; lines support
double/single quotes; an unclosed quote returns `E_USAGE`. On error the message includes
`第 N 行` and the script stops at the first failing line.

```text
# walls.scr
layer add WALL --color "#1e293b" --line-weight 0.5
layer add FURN --color "#2563eb"
draw rect --from 0,0 --to 400,300 --layer WALL --as room
draw circle --center 200,150 --radius 40 --layer FURN --as table
draw text --at 20,315 --text "LIVING ROOM" --height 18
```

```powershell
cadrs run room.cad.json walls.scr
```

### 4.15 `shell` — interactive REPL

```
cadrs shell <FILE>
```

- Prints a banner to stderr (`cadrs shell <file> — 版本 2026.0.1227`) and prompts with `cadrs> `.
- Every line is a CLI subcommand without `<FILE>` (same syntax as `run`).
- `help` / `?` / `.help` print command help to stderr; `quit` / `exit` / `.quit` / `.exit` leave.
- `!<json>` executes a single op object or `{"ops":[…]}` directly in the drawing, e.g.
  `!{"op":"draw.circle","center":[50,50],"radius":10,"as":"c1"}`.
- `echo <text>` prints text back; nested `shell`/`run` are rejected with `E_USAGE`.

### 4.16 `ops`, `version`, `doctor`

| Command | Description |
| --- | --- |
| `cadrs ops [--json] [--pretty]` | Print the machine-readable catalog of all 72 ops: `name`, `summary`, `params[{name,type,required,default,unit,example,description}]`, `returns`. Always JSON; `--pretty` indents. |
| `cadrs version` (or `--version`) | Print version (`cadrs 2026.0.1227`). |
| `cadrs doctor` | Self-check: version, enabled features, supported import/export formats, render formats, optional checks. |

---

## 5. JSON op catalog (`apply` / `run` / `shell` / C ABI / Rust `exec_single`)

Ops are the dotted form of the CLI commands; parameter names match CLI flags (`--line-weight` → `line_weight`).
All ops share the optional fields `"as"` (alias), `"layer"` (layer name), and draw ops accept
`"color"`, `"linetype"` (alias `"line_type"`) and `"line_weight"` (number > 0, stored as string) as
entity-level overrides. Run `cadrs ops --pretty` for the full schema of each op.

| Group | Ops |
| --- | --- |
| doc | `doc.set` |
| layer | `layer.add`, `layer.set`, `layer.del`, `layer.current`, `layer.list` |
| draw | `draw.line`, `draw.polyline`, `draw.rect`, `draw.polygon`, `draw.circle`, `draw.arc`, `draw.ellipse`, `draw.point`, `draw.text`, `draw.spline`, `draw.solid`, `draw.hatch`, `draw.dim_linear`, `draw.dim_aligned`, `draw.dim_radial`, `draw.dim_diameter`, `draw.dim_angular`, `draw.dim_chain`, `draw.leader`, `draw.center_mark`, `draw.datum`, `draw.surface_finish`, `draw.fcf`, `draw.balloon`, `draw.grid_bubble` (alias `draw.axis_bubble`), `draw.level_mark` (alias `draw.elevation_mark`), `draw.north_arrow`, `draw.scale_bar`, `draw.index_symbol` (alias `draw.detail_index`), `draw.revision_cloud` (alias `draw.revcloud`), `draw.pcb_pad`, `draw.pcb_via`, `draw.pcb_trace`, `draw.pcb_pour`, `draw.pcb_footprint` |
| edit | `edit.move`, `edit.copy`, `edit.rotate`, `edit.scale`, `edit.mirror`, `edit.offset`, `edit.trim`, `edit.extend`, `edit.fillet`, `edit.chamfer`, `edit.array`, `edit.explode`, `edit.set`, `edit.erase` |
| block | `block.define`, `block.insert`, `block.list`, `block.explode` |
| constraint | `constraint.add`, `constraint.remove`, `constraint.list`, `constraint.solve` |
| view | `view.set`, `view.extents`, `view.show` |
| query | `query.list`, `query.get`, `query.bbox`, `query.pick`, `query.snap`, `query.text_size` |

Notes:

- Operations that are CLI-only helpers and not ops: `doc new/info/audit/stats`, `query.measure*`, `render`, `frame`, `io import/export`, `history`, `apply`, `run`, `shell`, `ops`, `doctor`.
- `draw.dim_linear` / `draw.dim_aligned` accept a point pair plus optional `at`; `text_height` is optional and auto-sized from the measured length when omitted (linear/aligned 0.025×length, radial 0.08×radius, angular 0.06×radius, leader 0.12×total length, floor 2.5); arrows are filled triangles in the display list and the text baseline is lifted 0.22×height above the dimension line. All five `draw.dim_*` ops accept optional `text` (replace the automatic value, e.g. `"6X Ø18"`), `prefix` and `suffix` (wrapped around the automatic value). `draw.rect` takes `from`/`to` plus optional `fillet` (or `radius`) for rounded corners; arc takes either `center/radius/start/end` or `p1/p2/p3`; circle takes `radius` or `diameter`; ellipse takes `center/rx/ry`.
- `draw.dim_chain` takes `points` (≥ 2, usually collinear), optional `at` or `offset` (signed offset along the left normal `(-uy, ux)` of the first segment; positive = left of travel, default 15 % of span), `text_height`, `prefix`, `suffix`, `layer` and paint options; it emits one linear dimension per adjacent pair and returns `{type:"dim_chain", count, aliases[], offset}`. `"as"` is ignored because several entities are created.
- `draw.leader` creates a solid arrowhead (tip at the first point, pointing along `points[0] → points[1]`, length ≈ 0.95×height, width ≈ 0.36×height) on the same layer ahead of the polyline and text; the return value adds `arrow_id`. Leader text is lifted/placed next to the last polyline point as before.
- **Mechanical annotation ops** (all accept `layer`, `color`, `as`; multi-entity ops assign `as` to the first entity and list every created entity in `aliases[]` / `ids[]`):
  - `draw.center_mark`: `center`* + (`radius` | `size`) + `extend` — two CENTER-linetype strokes forming a cross; `radius` mode auto-extends `extend` (default 15 % of radius) past the circle.
  - `draw.datum`: `letter`*, `point`*, `direction` (default `[0,-1]`), `height` (default 5), `box_size`, `distance`, `frame_at` — filled triangle + leader + frame + letter (4 entities).
  - `draw.surface_finish`: `at`*, `value` | `ra`, `height`, `angle`, `removed` (closed material-removal check mark), `shelf` (default true) — polyline symbol + shelf + text.
  - `draw.fcf` (alias `draw.tolerance_frame`): `at`*, `symbol`*, `tolerance`*, `datums`, `height`, optional `points` + `arrow` — segments of equal height; leader attaches automatically to the left mid-edge of the frame. `at` is the top-left corner of the frame.
  - `draw.balloon`: `at`* (circle centre), `number`/`text`, `radius`, `height`, optional `points` + `arrow` — circle + centred number + leader whose last point snaps to the rim.
- **Architectural annotation ops** (same conventions: all accept `layer`, `color`, `as`; multi-entity ops return `aliases[]` / `ids[]`):
  - `draw.grid_bubble` (aliases `draw.axis_bubble`): `at`*, `label`*, `radius`, `height`, `tail` (axis-tail length, 0 = none), `direction` (default `[0,-1]`) — circle + centred label + optional axis tail.
  - `draw.level_mark` (alias `draw.elevation_mark`): `at`* (triangle apex), `value`*, `height`, `side` (`"right"` default \| `"left"`), `shelf_length` — inverted triangle + horizontal shelf + value text.
  - `draw.north_arrow`: `at`*, `radius`, `angle`, `label` (default `"N"`), `height` — outer circle + pointer (solid north half, hollow south half) + letter.
  - `draw.scale_bar`: `at`* (left end), `segment`*, `count`, `height` (bar thickness), `text_height`, `labels` (comma string or array), `step` (appends `1:n` scale text) — alternating filled/open segments, outline box and tick labels.
  - `draw.index_symbol` (alias `draw.detail_index`): `at`*, `top`*, `bottom`, `height`, `radius`, optional `points` + `arrow` — circle split by a diameter with upper/lower labels; leader snaps to the rim, solid arrow at the first point.
  - `draw.revision_cloud` (alias `draw.revcloud`): `from`*+`to`* (rectangle) or `points`* (polygon, ≥ 3), `radius` (arc bulge radius, default 3) — closed polyline of outward convex arcs.
- **PCB ops** (all accept `layer`, `color`, `outline_layer`, `as`; they emit ordinary fill/stroke entities on the named layers, so layers/z-order, `edit.*`, `query.*`, `frame`, `render` and DXF export all work on the result unchanged):
  - `draw.pcb_pad`: `at`*, `size`* (`[w,h]` or `"w,h"`), `shape` (`roundrect` default | `rect` | `circle` | `oval`), `radius` (roundrect corner radius, default 0.25×short side), `rotation`, `drill` (> 0 cuts a circular hole at the centre), `outline_layer` — solid pad fill, optional outline stroke, optional drill fill.
  - `draw.pcb_via`: `at`*, `pad` (annular pad diameter, default 0.45), `drill` (default 0.20), `kind` (`through` default | `blind` | `buried` | `micro`), `outline_layer` — annular pad fill + drill cut-out + radial highlight ring; `kind` is recorded for reports.
  - `draw.pcb_trace`: `points`* (≥ 2), `width`* (> 0), `closed`, `cap` (`round` default | `square` | `butt`), `joint` (`round` default | `miter`) — one solid fill per straight segment plus caps and round/mitre corner fillers, so bends are seamless and the ribbon has constant width.
  - `draw.pcb_pour`: `boundary`* (≥ 3 points), `pattern` (`SOLID` default or any hatch pattern), `scale`, `angle`, `clearance` (default 0.25), `holes` (extra rings), `keepouts` (`[{at,r}]` → circular hole of radius `r+clearance`), `thermals` (`[{at,r,spokes=4,width=0.25,rot=0,clearance}]` → annular hole `r+clearance` plus `spokes` solid bars bridging the gap) — solid pour becomes one multi-ring fill clipped by even-odd; pattern pours clip their line families around every hole. `clearance` is the default gap for keep-outs and thermals.
  - `draw.pcb_footprint`: `kind`* (`chip` | `dual` | `quad` | `bga` | `fpc` | `usb_c` | `crystal`), `at`*, `rotation`, `scale`, `body`*, `pad`*, `pitch`, `gap`, `preset`, `pins` / `pins_left` / `pins_right`, `row_gap`, `center_pad`, `thermal_vias`, `rows`, `cols`, `depopulate`, `depop_center`, `fanout`, `anchor`, `body_depth`, `polarity`, `courtyard_margin`, `refdes`, `refdes_layer`, `refdes_height`, `refdes_side` (`top`/`bottom`/`left`/`right`), `refdes_at`, `silk_layer`, `courtyard_layer`, `outline_layer`, `via_layer` — expands the complete land pattern (pads, silk body + pin-1 marker, reference designator, courtyard, thermal/fan-out vias) in one op. See the CLI table in §4.3 for per-kind options.
- `query.text_size` (CLI `cadrs query text-size [FILE] --text "..."`) takes `text`*, optional `height` (default 3.5) and `width_factor` (default 1.0) and returns `{width, height, line_count, line_widths[]}` using the renderer's glyph-width table.
- `layer.add` / `layer.set` accept `z` (finite number, default `0`): layers with larger `z` paint on top of smaller ones. Within one `z` group the display list still guarantees all fills before any hatch pattern line, and all patterns before any linework/text/dimension stroke; `layer.list` reports each layer's `z` (layers without an explicit value report `0`).
- `draw.text` supports `\n` multiline (line step 1.45×height), `align` = `left` / `center` / `right` / `middle` (horizontal + vertical center), `width_factor`, `bold`, `italic`, `underline`. ASCII characters use the built-in stroke font; other characters (CJK, symbols) fall back to a system TrueType outline font (`CADRS_FONT` overrides; `CADRS_FONT=off` disables) and become multi-ring fills.
- `draw.hatch`: `pattern: "SOLID"` (default) is a solid fill using `color`; any other pattern name is rendered as clipped pattern-line strokes (`ANSI31`, `ANSI37`, `GRID`, `CROSS`, `BRICK`, `DASH`, `DIAGONAL`, `HOUND`, `PLASTIC`, `STEEL`, `ZIGZAG`, `ISO01`…`ISO10`, aliases `LINE`/`HORIZONTAL`/`VERTICAL`; unknown names fall back to 45° lines). `scale` multiplies spacing, `angle` rotates the pattern; pattern-line color uses layer/entity color (`color` is ignored for non-solid patterns). `holes` (array of rings, each an array of `[x,y]` points or one `"x,y x,y …"` string) adds interior boundaries: solid fills become one multi-ring Fill with even-odd holes, pattern families are clipped to all rings so holes stay empty. Rings with fewer than 3 points return `E_BAD_ARG`.
- `edit.offset` modifies in place and returns `{offset:[alias], distance, side}`; `edit.trim`/`edit.extend` return `entity_ref`; `edit.erase` returns `{erased:[…], count}`; `edit.array` returns `{created, count}`.
- `block.define` targets are `"targets":[…]` (entity aliases/UUIDs).
- `query.measure` is a CLI command; the equivalent library helper lives in `cadrs::measurement`.
- `exec_single` / `apply` create undo entries for mutating ops; read-only ops (`query.*`, `layer.list`, `block.list`, `constraint.list`, `view.show`) never push undo.

### Op parameter quick reference

Common coordinate shapes: point = `[x, y]`, point list = `[[x,y], …]`, color = `"#RRGGBB"` / `[r,g,b]` / ACI integer.

| Op | Key parameters |
| --- | --- |
| `layer.add` | `name`*, `color`, `line_weight`, `line_type` (alias `linetype`), `z` |
| `draw.line` | `from`*, `to`* |
| `draw.polyline` | `points`*, `closed` |
| `draw.rect` | `from`*, `to`*, `fillet` \| `radius` |
| `draw.polygon` | `center`*, `radius`*, `sides`*, `rotation` |
| `draw.circle` | `center`*, `radius` \| `diameter` |
| `draw.arc` | (`center`,`radius`,`start`,`end`,`cw`) \| (`p1`,`p2`,`p3`) |
| `draw.ellipse` | `center`*, `rx`*, `ry`*, `rotation` |
| `draw.text` | `at`*, `text`*, `height`, `rotation`, `align` (`left`/`center`/`right`/`middle`), `width_factor`, `bold`, `italic`, `underline` |
| `draw.spline` | `points`* |
| `draw.solid` | `points`* (3–4 vertices), `color` |
| `draw.hatch` | `boundary`*, `holes`, `color`, `pattern`, `scale`, `angle` |
| `draw.dim_linear` / `draw.dim_aligned` | `p1`*, `p2`*, `at`, `text_height` (optional, auto), `text`, `prefix`, `suffix` |
| `draw.dim_radial` / `draw.dim_diameter` | `center`*, `point` \| `radius`, `diameter`, `text_height` (optional, auto), `text`, `prefix`, `suffix` |
| `draw.dim_angular` | `vertex`*, `p1`*, `p2`*, `text_height` (optional, auto), `text`, `prefix`, `suffix` |
| `draw.dim_chain` | `points`* (≥ 2), `at` \| `offset`, `text_height` (optional, auto), `prefix`, `suffix` |
| `draw.leader` | `points`*, `text`*, `height` (optional, auto) — emits solid arrow + polyline + text, returns `arrow_id` |
| `draw.center_mark` | `center`*, `radius` \| `size`, `extend` — returns `{type:"center_mark", center, half, aliases[], ids[]}` |
| `draw.datum` | `letter`*, `point`*, `direction`, `height`, `box_size`, `distance`, `frame_at` — 4 entities |
| `draw.surface_finish` | `at`*, `value` \| `ra`, `height`, `angle`, `removed`, `shelf` |
| `draw.fcf` | `at`*, `symbol`*, `tolerance`*, `datums`, `height`, `points`, `arrow` |
| `draw.balloon` | `at`*, `number` \| `text`, `radius`, `height`, `points`, `arrow` |
| `draw.grid_bubble` | `at`*, `label`*, `radius`, `height`, `tail`, `direction` |
| `draw.level_mark` | `at`*, `value`*, `height`, `side` (`right`/`left`), `shelf_length` |
| `draw.north_arrow` | `at`*, `radius`, `angle`, `label`, `height` |
| `draw.scale_bar` | `at`*, `segment`*, `count`, `height`, `text_height`, `labels`, `step` |
| `draw.index_symbol` | `at`*, `top`*, `bottom`, `height`, `radius`, `points`, `arrow` |
| `draw.revision_cloud` | `from`+`to` \| `points`* (≥ 3), `radius` |
| `draw.pcb_pad` | `at`*, `size`*, `shape` (`roundrect`/`rect`/`circle`/`oval`), `radius`, `rotation`, `drill`, `outline_layer` |
| `draw.pcb_via` | `at`*, `pad` (0.45), `drill` (0.20), `kind` (`through`/`blind`/`buried`/`micro`), `outline_layer` |
| `draw.pcb_trace` | `points`* (≥ 2), `width`*, `closed`, `cap` (`round`/`square`/`butt`), `joint` (`round`/`miter`) |
| `draw.pcb_pour` | `boundary`*, `pattern`, `scale`, `angle`, `clearance`, `holes`, `keepouts`, `thermals` |
| `draw.pcb_footprint` | `kind`*, `at`*, `rotation`, `scale`, `body`*, `pad`*, `pitch`, `gap`, `preset`, `pins`/`pins_left`/`pins_right`, `row_gap`, `center_pad`, `thermal_vias`, `rows`, `cols`, `depopulate`, `depop_center`, `fanout`, `anchor`, `body_depth`, `polarity`, `courtyard_margin`, `refdes`, `refdes_layer`, `refdes_height`, `refdes_side`, `refdes_at`, `silk_layer`, `courtyard_layer`, `outline_layer`, `via_layer` |
| `edit.move` / `edit.copy` | `targets`*, `by` \| `to` |
| `edit.rotate` | `targets`*, `center`*, `angle`* |
| `edit.scale` | `targets`*, `center`*, `factor`* |
| `edit.mirror` | `targets`*, `axis`* (`[x1,y1,x2,y2]` or `"x1,y1,x2,y2"`) |
| `edit.offset` | `targets`*, `distance`*, `side` |
| `edit.trim` | `target`*, `at`* |
| `edit.extend` | `target`*, `by`*, `end` |
| `edit.fillet` | `t1`*, `t2`*, `radius`*, `as` |
| `edit.chamfer` | `t1`*, `t2`*, `d1` \| `distance`, `d2`, `as` |
| `edit.array` | `targets`*, `rows`, `cols`, `spacing` \| `polar`, `center`, `count`, `angle` |
| `edit.explode` | `targets`* |
| `edit.set` | `targets`*, `layer`, `color`, `linetype` |
| `edit.erase` | `targets`* |
| `block.define` | `name`*, `targets`*, `base` |
| `block.insert` | `name`*, `at`*, `scale`, `scale_x`, `scale_y`, `rotation` |
| `block.list` / `block.explode` | — / `target`* |
| `constraint.add` | `type`*, `entities`*, `value`, `fix` |
| `constraint.remove` | `index`* |
| `constraint.list` | — |
| `constraint.solve` | `max_iterations` (alias `max_iter`), default 100 |
| `view.set` | `center`+`scale` \| `window` |
| `view.extents` / `view.show` | — |
| `query.list` | `layer`, `type` |
| `query.get` | `target`* |
| `query.bbox` | `targets` (optional) |
| `query.pick` | `at`*, `tol`, `view`, `width`, `height` |
| `query.snap` | `at`*, `radius`, `types`, `intersections`, `view`, `width`, `height` |
| `query.text_size` | `text`*, `height`, `width_factor` |
| `doc.set` | `name`, `units` |

`*` = required.

---

## 6. Agent integration (short version)

Full guide: [AGENTS.md](../AGENTS.md).

1. Discover capabilities: `cadrs ops` → JSON schema for all ops; `cadrs --help` for top-level commands.
2. Create or open the drawing: `cadrs doc new plan.cad.json` / `cadrs doc info plan.cad.json` (read aliases & stats).
3. Send work as one `apply` batch. Parse `{"ok": …}` and branch on `ok` / `error.code` / `error.op_index`.
4. Verify with `query list`, `query bbox`, `query measure area`, `doc audit`, and `render … -o preview.png` (then view the image if you are multimodal) or `frame … --pretty` for exact screen coordinates.
5. Iterate using aliases, `history undo`, or a corrected `apply` batch. Never hand-edit `.cad.json` while a transaction could be in flight.

Minimal agent loop:

```text
plan → cadrs ops (discover) → apply (atomic) → render/frame (verify) → fix & repeat → io export (deliver)
```

Every command is deterministic JSON on stdout; exit code 0/1/2 plus `error.code` is enough for retry logic.

---

## 7. Tips & troubleshooting

- **Use `--as` aliases** like `room`, `bolt1`: UUIDs change per entity but aliases stay in `plan.cad.json` across commands.
- **Check units first**: coordinates are in the document's unit (`mm` by default). Dimensions/hatch scale follow world units.
- **`query pick` / `query snap` are pixel-tolerance based**: they convert your world point through the viewport (`--view`, `--width`, `--height`) and use `--tol`/`--radius` in pixels; use it for GUI-like hit tests.
- **Raster output looks soft or thin?** raise `--supersample` (1–4) or `--width/--height`; stroke sharpness comes from layer `line_weight` and `--line-width`. Linetype dashes scale with line width (`k = max(width_px, 1)`).
- **Text missing glyphs (e.g. Chinese shows blanks)?** Latin/digits/punctuation always work via the built-in stroke font; other characters need a system outline font. Cadrs auto-detects `msyh.ttc`/`Deng.ttf`/`simhei.ttf`/`simsun.ttc` (Windows), `PingFang.ttc`/`STHeiti Light.ttc`/`Arial Unicode.ttf` (macOS), Noto Sans CJK / WenQuanYi / DroidSansFallbackFull / DejaVuSans (Linux). Set `CADRS_FONT=/path/to/font.ttf` (or `.ttc`) to use a specific font, or `CADRS_FONT=off` to disable fallback. `bold` only thickens stroke-font text.
- **DXF fidelity**: curved non-native types (ELLIPSE/SPLINE/DIMENSION) are exported as polylines; import restores them as polylines. Round-trip tests for native entities live in `tests/dxf_roundtrip.rs`.
- **Exit code 2 on `cadrs draw`?** A missing subcommand prints help to stderr and a JSON `E_USAGE` envelope to stdout with exit 2 — check `error.message`.
- Run `cadrs doctor` to confirm features (boolean / constraint / ffi / cli) and supported formats in your build.