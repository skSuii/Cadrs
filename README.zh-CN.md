# Cadrs

**用 Rust 语言编写的 2D CAD 库** —— 几何、约束、DXF/SVG/位图 I/O、与后端无关的显示列表、屏幕空间拾取/框选/对象捕捉、C ABI，以及一套 AI Agent 可直接驱动的 JSON CLI。

[![CI](https://github.com/sksuii/cadrs/actions/workflows/ci.yml/badge.svg)](https://github.com/sksuii/cadrs/actions/workflows/ci.yml)
![version](https://img.shields.io/badge/version-2026.0.1227-blue)
![license](https://img.shields.io/badge/license-MIT-green)
![rust](https://img.shields.io/badge/rust-2021-orange)

[English](README.md) · 简体中文

---

## 1. 效果预览

下面几张图全部由 Cadrs 自己生成 —— 前几张用 `cadrs apply` 绘制、`cadrs render` 渲染；最后一张来自 `examples/05_host_frame.rs`，展示选中高亮、夹点、捕捉标记与栅格：

![Cadrs CLI 绘制的减速器装配图（10000×10000）](docs/images/showcase-reducer-assembly-preview.png)
*机械工程图 · 10000×10000 像素 —— 单级圆柱齿轮减速器（JSQ-110，m=2，z1=21，z2=89，a=110 mm）装配图：`examples/gallery/reducer_assembly.py` 以同一组参数为唯一真源推导全部尺寸，生成 847 条 op、42 个分层（`z` 控制遮挡关系），一次 `cadrs apply` 落地为 878 个实体：主视图（拱形箱盖与加强筋、吊耳、剖分凸缘与 18 组 M16 螺栓头/螺母、轴承端盖与 6 螺栓圈、观察孔盖、通气器、铭牌、油标、放油螺塞、地脚孔与 `center_mark` 中心标记、尺寸链、基准 A/B、`surface_finish` Ra 3.2、序号 11）、俯视图（凸缘 18 个六角螺栓头、观察孔盖、带键槽的 Ø22/Ø38 轴伸、隐藏内腔虚线、B—B 剖切符号、同轴度 FCF Ø0.03 A B）、B—B 全剖视图（ANSI31 铸铁壁剖面、油池与油面、ANSI37 齿轮啮合剖面与齿根/分度线、6206/6208 深沟球轴承滚珠、阶梯输出轴、端盖与油封、基准 C、圆跳动 FCF 0.025 A、7 个序号气泡与尺寸链）、C 2:1 局部放大（M16×60 剖分面螺栓连接，45°/135° 反向剖面线）、11 行齿轮参数表、9 条技术要求、17 行零件明细表、传动示意图与更改栏。成品 `docs/images/showcase-reducer-assembly-10k.png`（10000×10000），缩略预览 `docs/images/showcase-reducer-assembly-preview.png`*

![Cadrs CLI 绘制的云翼国际机场 T3 航站楼建筑设计图（10000×10000）](docs/images/showcase-terminal-design-preview.png)
*建筑设计图 · 10000×10000 像素 —— 云翼国际机场 T3 航站楼，一张 1000×1000 mm 图幅上的超大面积机场建筑方案设计图：`examples/gallery/terminal_design.py` 生成 2441 条 op、57 个 `z` 分层，一次 `cadrs apply` 落地为 2455 个实体。总平面（跑道/滑行道/机坪几何、航站楼轮廓、陆侧交通中心、停车与绿化）、出发大厅层平面（值机岛与 `draw.grid_bubble` 轴号气泡、安检通道、指廊）、候机指廊（登机口座椅与商业）、屋面平面（波浪形天窗、ANSI31/ANSI37 填充）、四个立面、两个剖面（屋壳、天窗、楼板、值机大厅）、指廊局部轴测详图，以及 6 个新增建筑标注 op（`draw.grid_bubble`、`draw.level_mark`、`draw.north_arrow`、`draw.scale_bar`、`draw.index_symbol`、`draw.revision_cloud`）、面积指标表、设计说明、图例、修订云线、比例尺与标题栏。成品 `docs/images/showcase-terminal-design-10k.png`（10000×10000），缩略预览 `docs/images/showcase-terminal-design-preview.png`*

![Cadrs CLI 绘制的 YC-2.0T 直列四缸涡轮增压发动机总装配图（10000×10000）](docs/images/showcase-engine-design-preview.png)
*动力机械图 · 10000×10000 像素 —— YC-2.0T 2.0 L 直列四缸涡轮增压汽油发动机总装配图（`examples/gallery/engine_design.py`），全部尺寸由一组参数按 mm 推导（缸径×行程 86×86 mm、排量 1998 mL、压缩比 10.5:1、最大功率 185 kW @ 5500 r/min、最大扭矩 380 N·m @ 1500–4000 r/min、正时链 44/22 齿）：2099 条 op、90 个 `z` 分层，落地为 2009 个实体。纵剖视图 1:1（缸体、缸盖、水套、四缸活塞/活塞环/活塞销/连杆/曲轴/平衡重、五道主轴瓦、DOHC 配气机构、喷油器、正时罩、水泵、减振皮带轮、飞轮与飞轮壳、油底壳/集滤器），横剖 A—A 1:2，活塞连杆组件 1:1，正时链系布置 1:2（凸轮轴/曲轴链轮、张紧器、导轨、链节），序号气泡 ①–⑪ 与明细栏一一对应，另有主要技术参数表、配合间隙与紧固力矩表、外特性（扭矩/功率）曲线、设计说明、明细栏、签审条与标题栏。成品 `docs/images/showcase-engine-design-10k.png`（10000×10000），缩略预览 `docs/images/showcase-engine-design-preview.png`*

![Cadrs CLI 绘制的 HDC-2030 超密集 6 层 1+4+1 HDI PCB 设计与制造图（10000×10000）](docs/images/showcase-pcb-preview.png)
*电子 / PCB 工程图 · 10000×10000 像素 —— HDC-2030 超密集无线传感核心板：一块 20×30 mm、6 层 1+4+1 HDI 的 PCB，以 3:1 画在 260×190 mm 图幅上（`examples/gallery/pcb_hdi.py`）：3007 条 op、60 个 `z` 分层，一次 `cadrs apply` 落地为 6989 个实体，全部由 5 个新增 PCB 语义 op 构建（`draw.pcb_footprint` ×181、`draw.pcb_via` ×888、`draw.pcb_trace` ×616、`draw.pcb_pour` ×2、`draw.pcb_pad` ×16）。195 个贴装位（顶层 51 + 底层 128 + 16 个测试点：BGA-64、QFN-24、WLCSP-16、RF QFN-40、SOT-23-5、DFN-6 ×2、晶振 ×2、FPC-30、USB-C 16P、0603/0402/0201 阻容、轻触开关）、557 个焊盘、318 个过孔（激光盲孔 152 个 L1–L2/L5–L6、扇出 28、散热 25、埋孔 47 个 L2–L5、通孔 66）、1089 段走线/铜皮。顶层装配图（L1 + 丝印：BGA/QFN 扇出与盘中孔、RF 屏蔽框 + 天线净空 + 2.4 GHz 蛇形天线、D+/D− 90 Ω 差分、VBUS/3V3 电源级、FID1–4 基准点、20 处邮票孔），底层视图（L6 + 丝印：0201 去耦阵列、母线短桩、TP1–TP16、SW1/SW2），内层 1:1 四联图（L2 GND / L3 信号与阻抗布线含蛇形等长 / L4 电源分割 0V9·1V8·3V3·RF-3V3 / L5 GND），详图 A 7.5:1（BGA-64 扇出与盘中孔）、详图 B 6:1（USB-C 16P）、详图 C 8:1（邮票孔边缘），11 层 1.000 mm 叠层剖面 28:1，以及材质表、钻孔表、过孔图例、设计规则表、阻抗表、DRC 卡、BOM（195 个位号）、制造说明与标题栏。成品 `docs/images/showcase-pcb-10k.png`（10000×10000），缩略预览 `docs/images/showcase-pcb-preview.png`*

![Cadrs CLI 绘制的 A3 住宅平面布置图](docs/images/showcase-apartment-plan.png)
*复杂工程图 —— 一张 A3 横版住宅平面布置图：`examples/gallery/apartment_plan.py` 生成 527 条 op（25 个家具/洁具块定义、43 次块插入），一次 `cadrs apply` 落地为 264 个顶层实体：240/120 墙体实体填充、三线窗、7 扇平开门与推拉门、按房间连续的木地板/地砖图案填充、带孔洞的走廊地毯边框、25 种家具与洁具、连续尺寸链与总尺寸、引线注记、指北针、设计说明、图例、面积指标表与标题栏。`docs/images/showcase-apartment-plan.png`*

![带选中高亮、夹点与捕捉标记的显示列表](docs/images/host-frame.png)
*显示列表 —— `Frame` 输出，包含选中高亮（`SELECTION_COLOR`）、夹点（grips）、捕捉标记、栅格、圆角矩形选中高亮与裁剪后的图案填充线。`docs/images/host-frame.png`*

> `render::frame::build_frame` 返回屏幕像素坐标下的显示列表——按绘制顺序排列的 `Stroke` / `Fill` / `Marker` 图元，可直接交给 Direct2D / Skia / wgpu / Canvas 等任意渲染后端。

---

## 2. 为什么是 Cadrs

- **纯 Rust 实现、零 C 依赖** —— `cargo add cadrs` 即可开始使用，无需 C 工具链或外部库；可选的 `clipper2`（布尔运算）与 `wgpu`（默认关闭）是仅有的额外依赖。
- **三种使用方式、同一套核心** —— 直接使用 Rust 库（`cadrs` crate）、调用 C ABI 动态库（C / C# / Python / Node），或运行 JSON CLI；三者共用同一个 `Document`、72 个 op 的 JSON 引擎与 `Frame` 显示列表。
- **一套 API 从几何到出图** —— `Document` 模型 → `render::frame::Frame` 显示列表 → SVG 或 PNG/JPEG/WebP/BMP 位图，加上对称的 DXF/JSON/SVG 导入导出与 18 种约束求解器。
- **工程级渲染** —— 线型虚线（DASHED / HIDDEN / CENTER / DASHDOT / DOTTED / PHANTOM，实体可覆盖图层）、按边界裁剪的图案填充（ANSI31/ANSI37/GRID/CROSS/… 及自定义间距/角度）、多环偶奇填充（孔洞与挖空字形）、图层绘制次序 `z`（地板花纹 → 家具/墙体填充 → 门窗 → 标注 → 文字 → 图框逐层压叠）、实心箭头标注与自适应字高、连续标注与标注文字覆写、带实心箭头的引线、圆角矩形（`draw.rect` 的 `fillet`）、覆盖率缓冲抗锯齿光栅器。拉丁字符使用内置单线字体（含大小写 a–z、数字与工程符号 `± × ≤ ≥ [ ]`），中文等字符自动回退到系统 TrueType 轮廓字体（`ttf-parser`，可用 `CADRS_FONT` 指定字体或关闭）。机械制图符号是一等 op：`draw.center_mark`（中心标记：圆 + 伸出圆外的 CENTER 线十字）、`draw.datum`（基准代号：字母框 + 实心三角 + 引线）、`draw.surface_finish`（去除材料 ∨ + 横线 + Ra 文字）、`draw.fcf`（形位公差框格，14 种公差符号，可带引线）与 `draw.balloon`（零件序号气泡 + 引线 + 实心箭头）。建筑制图符号同样内置：`draw.grid_bubble`（轴号气泡，可带轴线尾段）、`draw.level_mark`（标高三角 + 标注线 + 数值）、`draw.north_arrow`（指北针）、`draw.scale_bar`（图示比例尺，带分段刻度与 1:n 步长标注）、`draw.index_symbol`（详图/剖切索引符号，可带引线）与 `draw.revision_cloud`（矩形或任意多段线修订云线）。PCB 制图同样是一等能力：5 个 `draw.pcb_*` op 覆盖焊盘、过孔（通孔/盲孔/埋孔/微孔）、带线宽的走线、带避让孔与热焊盘辐条的铺铜，以及参数化封装（chip / dual / quad / BGA / FPC / USB-C / crystal，自动展开焊盘阵、丝印框、1 脚标记、位号与 courtyard）—— 20×30 mm 板子上约 200 个元件、数百过孔、上千段走线可以一次原子批处理完成。`cadrs query text-size` / `query.text_size` 用与渲染同一套字宽表测量文字排版尺寸（宽度、总高、行数），生成表格和标注时无需靠猜。
- **为 AI Agent 而生** —— `cadrs` CLI 全面 JSON 输入 / JSON 输出（稳定的 `{ok, command, data|error}` 信封、机器可读的 `cadrs ops` 目录、带回滚与 `op_index` 的原子 `apply` 批处理）。Agent 无需 GUI 或截图循环即可完成设计、验证与导出（见 [AGENTS.md](AGENTS.md)）。
- **原生可交互** —— `interaction::{pick, pick_box, snap}` 提供屏幕空间点选、窗口/交叉框选与对象捕捉；`FrameOptions` 可直接渲染选中高亮、夹点与捕捉标记。

---

## 3. 快速上手 · CLI（30 秒）

```powershell
cargo install --path . --bin cadrs          # 或：cargo build --release --bin cadrs
cadrs doctor

cadrs doc new plan.cad.json --name "Plan A" --units mm

# 原子批处理：一次建图层、墙、门、家具、文字与尺寸标注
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

每条命令在 stdout 输出一个 JSON 信封（`{"ok":true,"command":"…","data":{…}}`，或 `{"ok":false,"command":"…","error":{"code","message","hint"?,"op_index"?}}`），退出码 `0` 成功 / `1` 业务错误 / `2` 用法错误。批处理任一条失败都不会改动图纸文件。

---

## 4. 在 Rust 中使用 Cadrs

### Rust —— 15 行拿到显示列表

```rust
use cadrs::app::{exec_single, DrawingFile};
use cadrs::data_structure::Units;
use cadrs::render::frame::{build_frame, FrameOptions};
use serde_json::json;

let mut file = DrawingFile::new("plan".to_string(), Units::Millimeters);
exec_single(&mut file, &json!({"op": "layer.add", "name": "WALL", "color": "#1e293b"})).expect("layer");
exec_single(&mut file, &json!({"op": "draw.rect", "from": [0, 0], "to": [200, 120], "layer": "WALL", "as": "room"})).expect("rect");
exec_single(&mut file, &json!({"op": "draw.circle", "center": [100, 60], "radius": 30, "as": "table"})).expect("circle");

// 把图纸适配到 1280x800 窗口，生成屏幕空间显示列表
let mut opts = FrameOptions::new(1280, 800);
opts.viewport = cadrs::app::ViewState::fit_bbox(0.0, 0.0, 200.0, 150.0, 1280.0, 800.0, 0.08)
    .viewport(1280.0, 800.0);
let frame = build_frame(&file.doc, &opts);

// 把 frame.primitives（按绘制顺序的 Stroke / Fill / Marker）交给你的 GPU 或 Skia 后端：
//   Stroke { points, closed, color, width_px, layer, entity, role, dash }  // dash：屏幕 px 虚线节距
//   Fill   { polygon, holes, color, layer, entity }                        // holes：偶奇规则附加环（孔洞）
// 所有 Fill 永远排在线稿之前，填充不会盖住线条。
// ……或者回放到任何实现了 cadrs::render::renderer::Renderer 的后端：
// frame.paint(&mut my_renderer);
// ……也可以直接导出：
// let svg = frame.to_svg();
// let png = frame.to_raster(&cadrs::io::raster::RasterOptions::with_format(cadrs::io::raster::RasterFormat::Png));
```

鼠标交互使用同一个 `Viewport`：

```rust
use cadrs::interaction::{pick, pick_box, snap, BoxMode, SnapConfig};

let hit = pick(&file.doc, &vp, mouse_x, mouse_y, 8.0);                       // Option<Hit { entity, point_world, dist_px }>
let hits = pick_box(&file.doc, &vp, x1, y1, x2, y2, BoxMode::Crossing);       // Vec<Hit>
if let Some(s) = snap(&file.doc, &vp, mouse_x, mouse_y, 12.0, &SnapConfig::all().with_intersections(true)) {
    opts.snap_marker = Some(cadrs::render::frame::SnapMarker::new(
        s.point_world.x, s.point_world.y, cadrs::interaction::marker_kind_for_snap(s.snap_type)));
}
// 下一帧重新 build_frame 即可
```

### C ABI（C / C++ / C# / Python / Node）

```c
CadDocument* doc = cadrs_doc_new("my-plan");
char* res = cadrs_exec_batch(doc,
    "{\"ops\":[{\"op\":\"draw.rect\",\"from\":[0,0],\"to\":[200,120],\"as\":\"room\"}]}");
/* res = {"ok":true,"data":{...}} —— 用完调用 cadrs_string_free(res) */
char* frame_json = cadrs_frame(doc, "{\"width\":1280,\"height\":800,\"show_grid\":true}");
cadrs_string_free(frame_json);
cadrs_doc_save(doc, "plan.cad.json");
cadrs_doc_free(doc);
```

动态库构建命令：`cargo rustc --release --lib --crate-type cdylib`。完整函数表、内存规则、C/Python 示例与完整应用循环见 [docs/USAGE.md](docs/USAGE.md)。

---

## 5. CLI 速查表

所有命令都作用于 `.cad.json` 图纸。`<FILE>` 是图纸路径；`<T>` 是实体别名（`e1`、`room`…）或 UUID；点写作 `X,Y`；角度单位为度。完整参考见 [docs/CLI.md](docs/CLI.md)。

| 分组 | 命令 |
| --- | --- |
| `doc` | `new` `info` `set` `audit` `stats` |
| `layer` | `add` `set` `del` `list` `current` |
| `draw` | `line` `polyline` `rect` `polygon` `circle` `arc` `ellipse` `point` `text` `spline` `solid` `hatch`（`--hole` 可重复挖孔） `dim linear\|aligned\|radial\|diameter\|angular\|chain`（支持 `--text/--prefix/--suffix`） `leader`（实心箭头）· 机械符号：`center-mark` `datum` `surface-finish` `fcf` `balloon` · 建筑符号：`grid-bubble` `level-mark` `north-arrow` `scale-bar` `index-symbol` `revision-cloud` · PCB：`pcb-pad` `pcb-via` `pcb-trace` `pcb-pour` `pcb-footprint` |
| `edit` | `move` `copy` `rotate` `scale` `mirror` `offset` `trim` `extend` `fillet` `chamfer` `array` `explode` `set` `erase` |
| `block` | `define` `insert` `list` `explode` |
| `constraint` | `add` `list` `remove` `solve`（18 种：coincident、horizontal、vertical、parallel、perpendicular、tangent、concentric、equal-length、equal-radius、midpoint、point-on-line、point-on-circle、point-on-arc、symmetric、angle、collinear、parallel-x、parallel-y） |
| `query` | `list` `get` `bbox` `measure distance\|angle\|area\|radius\|perimeter` `pick` `snap` `text-size` |
| `view` | `set` `extents` `show` |
| `render` | `render <FILE> -o out.(png\|jpg\|jpeg\|webp\|bmp\|svg)`，支持 `--width/--height/--bg/--padding/--line-width/--view/--grid/--grid-step/--no-layer-color/--supersample` |
| `frame` | `frame <FILE>`，支持 `--width/--height/--view/--grid/--selection/--grips/--snap-marker/--bg/--output/--pretty` |
| `io` | `io import <in.dxf\|in.svg> -o out.cad.json [--force]` · `io export <FILE> -o out.(dxf\|svg\|json\|cadr\|png\|jpg\|webp\|bmp)` |
| `history` | `undo` `redo` `log`（最多 20 级快照） |
| 自动化 | `apply <FILE> <ops.json \| -> [--dry-run]` · `run <FILE> <script>` · `shell <FILE>` |
| 元信息 | `ops [--pretty]` · `version` · `doctor` |

---

## 6. Agent 接入

Cadrs 让只有 shell 权限的 AI Agent 也能完成起草、编辑、验证与导出：

1. **发现能力** —— `cadrs ops` 返回全部 72 个 op 的 JSON Schema 数组（`name`、`params[{name,type,required,default,unit,example}]`、`returns`）；`cadrs <group> --help` 给出 CLI 标志。
2. **规划并提交** —— 写一个 ops JSON 批处理，执行 `cadrs apply plan.cad.json ops.json`。批处理是原子的：失败时返回 `error.code`、`error.message`、`error.hint`、`error.op_index`，文件保持不变。
3. **验证** —— `cadrs doc audit`、`cadrs query list/bbox/measure`，再用 `cadrs render … -o preview.png` 做视觉检查（多模态 Agent 可直接看图），或 `-o preview.svg`（矢量清晰版），或 `cadrs frame … --pretty` 读取精确屏幕坐标。编辑时的实时预览不是 CLI 命令，而是库接口 `cadrs::preview`（`render_ansi`、`render_svg`、`LiveSvgWatcher`），供宿主程序把 ANSI 终端或浏览器查看页与图纸保持同步。
4. **交付** —— `.cad.json` + PNG/SVG 预览 + DXF 导出。

```text
规划 → cadrs ops（查 schema） → apply（原子批处理） → doc audit / query / render（验证） → 修正重试 → io export（交付）
```

提示词模板（同样收录在 [AGENTS.md](AGENTS.md)）：

```text
你是一个通过 `cadrs` CLI 工作的 CAD 制图 Agent（用 Rust 语言编写的 2D CAD 库，JSON 进 / JSON 出）。
目标：{描述要画的内容、单位与尺寸}
1. 先运行 `cadrs ops` 读取 op 的字段定义，不要猜字段名。
2. 用 `cadrs doc new <file> --units mm` 建图；用 `cadrs apply <file> <ops.json>` 批量修改（原子提交）。
3. 给关键实体起别名（"as": "room"、"base"…）；角度用度，点写作 [x, y]。
4. 每次调用都检查 "ok"；失败时读取 error.code / error.hint / error.op_index，修正整批后重试。
5. 用 `cadrs doc audit`、`cadrs query measure` 和 `cadrs render <file> -o preview.png --width 1400 --height 1000` 验证结果。
6. 交付 .cad.json、preview.png，必要时导出 DXF，并向用户汇报别名与关键尺寸。
```

完整协议、实战配方（平面图、参数化约束、查询、显示列表）、错误码手册与已知限制见 [AGENTS.md](AGENTS.md)。

---

## 7. 特性与数据交换支持

### 核心能力

| 领域 | 包含内容 |
| --- | --- |
| 几何 | 直线、多段线、正多边形、圆角矩形（`draw.rect` + `fillet`）、圆、圆弧、椭圆、样条（NURBS）、点、文字（多行，左/中/右/居中，宽度因子，粗体/斜体/下划线）、实心四边形、填充（实心填色/图案线，支持多环 `holes` 偶奇挖孔）、标注（线性/对齐/半径/直径/角度/连续尺寸链；自适应字高、实心箭头、`text`/`prefix`/`suffix` 文字覆写）、带实心箭头的引线、机械标注符号（中心标记、基准代号、表面粗糙度 Ra、14 种形位公差框格、零件序号气泡）、块与块参照 |
| PCB | 5 个 PCB 语义 op：`draw.pcb_pad`（圆角矩形/矩形/圆形/椭圆焊盘，可旋转、带钻孔、可描边）、`draw.pcb_via`（`through`/`blind`/`buried`/`micro`：环形焊盘 + 钻孔挖空 + 径向高光）、`draw.pcb_trace`（按线宽生成实心铜皮，圆/方/平头，圆角/斜接拐角）、`draw.pcb_pour`（实心或图案铺铜，支持边界 `holes`、圆形 `keepouts` 避让、偶奇挖空与 `thermals` 热焊盘辐条）、`draw.pcb_footprint`（参数化 chip/dual/quad/bga/fpc/usb_c/crystal：焊盘阵、丝印框 + 1 脚标记、位号、courtyard、散热过孔、扇出微孔、极性带）；CLI 子命令 `cadrs draw pcb-pad\|pcb-via\|pcb-trace\|pcb-pour\|pcb-footprint` |
| 编辑 | 移动、复制、旋转、缩放、镜像、偏移（直线/圆/弧/多段线）、裁剪、延长、倒圆角、倒角、矩形/环形阵列、分解、图层/颜色/线型/线宽修改、删除 |
| 约束 | 18 种约束、阻尼高斯-牛顿求解器（解决平行/垂直从退化构型出发的驻点问题）、固定实体、原子回写、添加时校验 |
| 模型 | 文档、单位（mm/cm/m/km/in/ft/mi）、图层（颜色、线宽、线型、绘制次序 `z`、可见/锁定/冻结）、块、别名、每文档撤销/重做（20 级）、存储视图 |
| 渲染 | `Frame` 显示列表（屏幕空间、颜色、图层过滤、栅格+坐标轴、选中高亮、夹点、捕捉标记、12 种标记形状；虚线描边 + 多环填充）、按图层 `z` 分组三遍绘制（填充 → 图案线 → 线稿）、线型（DASHED/HIDDEN/CENTER/DASHDOT/DOTTED/PHANTOM）、图案填充（ANSI31/ANSI37/GRID/CROSS/ISO/… 或 45° 回退，按边界偶奇裁剪并自动挖孔）、圆角接头、按屏幕半径自适应的圆细分（12–72 段）、多孔铺铜的快速偶奇区间裁剪、粗体/斜体/下划线/多行文字、中文系统轮廓字体回退、SVG 导出、PNG/JPEG/WebP/BMP 位图（覆盖率缓冲抗锯齿、留白、线宽、1–4 倍超采样、任意输出尺寸）、可插拔 `Renderer` trait |
| 交互 | `pick`、`pick_box`（窗口/交叉框选）、`snap`（endpoint、midpoint、center、node、quadrant、intersection、perpendicular、tangent、nearest、extension） |
| 使用方式 | Rust 库（`cadrs`）、C ABI（`ffi`，15 个 `cadrs_*` 函数，全部 `catch_unwind` 保护）、`cadrs` JSON CLI |

### 数据交换支持矩阵

| 格式 | 导出 | 导入 |
| --- | --- | --- |
| 原生 `.cad.json` / `.cadr` | ✅ 原子写入的 JSON（document + 别名 + 撤销/重做 + 约束 + 视图） | ✅ |
| DXF（R12 风格 ASCII） | ✅ 原生 `LINE` `CIRCLE` `ARC` `POINT` `POLYLINE` `TEXT` `SOLID` `INSERT`；HEADER 写 `$INSUNITS`/`$EXTMIN`/`$EXTMAX`；`LAYER` 表带 ACI 颜色、线型（组码 6）、线宽（组码 370）、隐藏标记；实体颜色覆盖（62）；同一文档确定性输出。`ELLIPSE`/`SPLINE`/`DIMENSION` 分解为 `POLYLINE`；实心 `HATCH` 分解为 `SOLID` 三角形 | ✅ 原生实体往返保持；图层属性还原；`ELLIPSE`/`SPLINE`/`DIMENSION` 读回为多段线、实心填充读回为 `SOLID`；未知记录与 `HATCH`/`DIMENSION`/`3DFACE`/`VIEWPORT`/`XLINE`/`MTEXT` 安全跳过；坏输入返回错误（不 panic） |
| SVG | ✅ 描边、虚线描边（`stroke-dasharray`）、带孔洞填充（`fill-rule="evenodd"`）、裁剪后的图案填充线、标记、图层/实体颜色、矢量文字 + 轮廓字形路径、栅格 | ✅ 基本图元：`line`、`rect`、`circle`、`ellipse`、`polyline`、`polygon`、`path`（不导入文字） |
| PNG / JPEG / WebP / BMP | ✅ 通过 `render` / `io export` / `Frame::to_raster` | — |
| PDF / EPS / DWG | ❌ 不支持（返回 `E_UNSUPPORTED`，hint 列出可用格式） | ❌ |

**位图选项：** 宽高、背景色、留白、线宽倍率、1–4 倍超采样、按图层着色或对比色单色。**DXF 注意：** 颜色会量化到最近的 ACI 调色板索引；图案填充不会写成原生 `HATCH`。

---

## 8. Examples

用 `cargo run --example <name>` 运行：

| Example | 文件 | 内容 |
| --- | --- | --- |
| `quickstart` | [`examples/01_quickstart.rs`](examples/01_quickstart.rs) | 创建 `DrawingFile`、运行 op 批处理、计算包围盒、导出 DXF 文本、构建 800×500 `Frame`、输出 PNG + SVG 到 `target/examples-output/` |
| `dxf_roundtrip` | [`examples/02_dxf_roundtrip.rs`](examples/02_dxf_roundtrip.rs) | 用 6 种原生实体构造 `Document`，导出 DXF → 回读 → 校验几何与图层幂等性 |
| `render_png` | [`examples/03_render_png.rs`](examples/03_render_png.rs) | 带栅格 + 填充 + 文字的显示列表 → PNG、2 倍超采样 PNG 与 SVG，演示栅格选项 |
| `constraint_solve` | [`examples/04_constraint_solve.rs`](examples/04_constraint_solve.rs) | 固定底边 + 平行/垂直约束，求解并验证角度 |
| `host_frame` | [`examples/05_host_frame.rs`](examples/05_host_frame.rs) | 迷你 CAD 应用主循环：ops（圆角家具、ANSI31 图案填充地毯、中文标签）→ `FrameOptions`（选中、夹点、捕捉标记、栅格）→ 自定义 `Renderer` 回放、JSON 大小；传路径可同时输出预览 PNG（`cargo run --example host_frame -- docs/images/host-frame.png`） |

### 示例画廊 · CLI 复杂工程图

[`examples/gallery/apartment_plan.py`](examples/gallery/apartment_plan.py) 是一个纯标准库 Python 生成器：它把一套完整的 A3 住宅平面布置图参数化为 527 条 op 写入 [`examples/gallery/apartment_plan.ops.json`](examples/gallery/apartment_plan.ops.json)，再由 CLI 原生能力落地，不依赖任何图像库：

```powershell
python examples/gallery/apartment_plan.py
cargo run --bin cadrs -- doc new examples/gallery/apartment_plan.cad.json --name "滨江公寓 A 户型 · 平面布置图" --units cm
cargo run --bin cadrs -- apply examples/gallery/apartment_plan.cad.json examples/gallery/apartment_plan.ops.json
cargo run --bin cadrs -- render examples/gallery/apartment_plan.cad.json -o docs/images/showcase-apartment-plan.png --width 1820 --height 1300 --view extents --padding 10 --supersample 2
```

生成器脚本同时是一份 op 用法大全：25 个 `block.define`（床/沙发/餐桌椅/衣柜/洁具/灶台/绿植等）与 43 次 `block.insert`、`layer.add` 的 `z` 叠放次序、带孔洞的实心与图案 `draw.hatch`、`draw.dim_chain` 连续尺寸链 + `draw.dim_linear` 文字覆写、`draw.solid` 墙体、7 扇平开门弧线、推拉门与三线窗，以及标题栏/图例/面积表/指北针等整张图纸要素。

[`examples/gallery/reducer_assembly.py`](examples/gallery/reducer_assembly.py) 是第二张整图示例 —— 一张 1000×1000 mm 方形图幅（A0+）的单级圆柱齿轮减速器（JSQ-110）装配图，同样只输出 op JSON（847 条 op、42 个图层，apply 后 878 个实体），可以由 CLI 直接渲染到 10000×10000：

```powershell
python examples/gallery/reducer_assembly.py
cargo run --bin cadrs -- doc new examples/gallery/reducer_assembly.cad.json --name "JSQ-110 单级圆柱齿轮减速器 · 装配图" --units mm
cargo run --bin cadrs -- apply examples/gallery/reducer_assembly.cad.json examples/gallery/reducer_assembly.ops.json
cargo run --bin cadrs -- render examples/gallery/reducer_assembly.cad.json -o docs/images/showcase-reducer-assembly-10k.png --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0
```

生成器把参数作为唯一真源（m=2、z1=21、z2=89 → a=110 mm、d1/d2=42/178、da=46/182、df=37/173、i=4.238、n1=1450 → n2≈342 r/min），齿轮参数表、明细表、引出标注、尺寸与画出的几何彼此自洽 —— 6206/6208 轴承外廓、齿轮齿顶圆/齿根圆、阶梯轴轴段、键槽与 18 个 M16 凸缘螺栓全部由它推出。它重点演示机械制图的组合方式：42 个图层按 `z` 从底到顶排布（视图底色 0–3.5 → 剖面线 4 → 油池 5–6 → 齿轮 7–8 → 轴承 9–10 → 轴 11–12 → 端盖 17–18 → 轮廓线 20–22 → 中心线/虚线 23–24 → 尺寸 30 → 表头底纹 39.5 → 文字 40 → 序号气泡 42/43 → 图纸框/标题栏 50–53），使轴压住轴承、轴承压住箱壁剖面线、端盖压住轴与壁，全部靠图层叠放实现；`draw.hatch` 的 `angle` 让配合件剖面线呈 45°/135° 反向；5 个机械符号 op 覆盖中心标记、基准 A/B/C、表面粗糙度 Ra 3.2 / Ra 1.6、同轴度 Ø0.03 与圆跳动 0.025 公差框格以及 8 个零件序号气泡；中文技术要求、齿轮参数表、零件明细表与标题栏混排 TrueType 回退字体与内置单线字体（`mm`、`kW`、`r/min`、`z1=21` 正常显示为小写）。注意：图层色为纯白 `#ffffff` 时渲染会回退为对比色，需要白色文字时请给 `draw.text` 显式传 `"color": "#ffffff"`。

[`examples/gallery/terminal_design.py`](examples/gallery/terminal_design.py) 是一张 2441 条 op 的建筑整图 —— 云翼国际机场 T3 航站楼（1000×1000 mm 图幅、57 个图层、2455 个实体，可渲染到 10000×10000）：总平面、出发层、候机指廊、屋面、四个立面、两个剖面与局部详图全部由同一组参数（柱网开间、层高、屋壳曲线）推出；演示建筑标注 op（`draw.grid_bubble`、`draw.level_mark`、`draw.north_arrow`、`draw.scale_bar`、`draw.index_symbol`、`draw.revision_cloud`）与分层 `z` 压叠、场地/屋面图案填充、多环挖孔填充、尺寸链和完整标题栏的组合用法。

[`examples/gallery/pcb_hdi.py`](examples/gallery/pcb_hdi.py) 是一张 3007 条 op 的电子工程图 —— HDC-2030 超密集 6 层 1+4+1 HDI PCB（20×30 mm 板子按 3:1 画在 260×190 mm 图幅，60 个图层，apply 后 6989 个实体，渲染 10000×10000）。生成器内嵌一份与 `draw.pcb_footprint` 一致的几何模型，对 195 个贴装位做零冲突布局检查，然后只发 PCB op：封装、焊盘、5 种共 318 个过孔、1089 段铜皮、2 块带焊盘/过孔避让与热焊盘辐条的铺铜。图幅包含顶层装配图（L1 + 丝印）、底层视图（L6 + 丝印）、1:1 内层四联图（带反焊盘的 GND 平面、蛇形等长的信号层、分割电源平面）、三个放大详图（BGA 扇出 7.5:1、USB-C 6:1、邮票孔边缘 8:1）、过孔图例、钻孔表、设计规则与阻抗表、DRC 卡、28:1 叠层剖面、材质表、BOM、制造说明与标题栏：

```powershell
python examples/gallery/pcb_hdi.py
cargo run --bin cadrs -- doc new examples/gallery/pcb_hdi.cad.json --name "HDC-2030 超密集无线传感核心板 · PCB 设计与制造图" --units mm
cargo run --bin cadrs -- apply examples/gallery/pcb_hdi.cad.json examples/gallery/pcb_hdi.ops.json
cargo run --bin cadrs -- render examples/gallery/pcb_hdi.cad.json -o docs/images/showcase-pcb-10k.png --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0 --bg "#ffffff"
```

[`examples/gallery/engine_design.py`](examples/gallery/engine_design.py) 是一张 2099 条 op 的动力机械整图 —— YC-2.0T 2.0 L 直列四缸涡轮增压汽油发动机总装配图（缸径/行程 86×86 mm、排量 1998 mL、压缩比 10.5:1、最大功率 185 kW @ 5500 r/min、最大扭矩 380 N·m、DOHC 16 气门、正时链 44/22 齿）。所有坐标都由顶部同一组参数（BORE、STROKE、ROD_L、CYL_PITCH、主轴颈位置、缸盖/缸体/缸垫高度、凸轮与链轮半径、扭矩曲线）推导；全图按四层 `z` 次序绘制 —— 结构填充 → 空腔擦除 → 结构轮廓 → 运动件 → 标注 —— 活塞、连杆、曲轴、轴瓦、气门与凸轮轴完全靠图层叠放压住剖开的缸体、缸盖与水套。图幅包含 1:1 纵剖视图、1:2 横剖 A—A、1:1 活塞连杆组件、1:2 正时链系布置、与 11 行明细栏一一对应的序号气泡 ①–⑪，以及主要技术参数表、配合间隙/紧固力矩表、外特性扭矩/功率曲线、设计说明和标题栏；用同一条 `cadrs render … --width 10000 --height 10000 --view extents --padding 40 --supersample 1 --line-width 2.0` 命令即可渲染 10000×10000 成品。

---

## 9. 架构

```mermaid
flowchart LR
    subgraph App["应用 / 查看器 / AI Agent"]
        UI["UI / GPU / Skia / Canvas"]
        AG["AI Agent / 脚本"]
    end

    subgraph Core["Cadrs 核心（纯 Rust）"]
        DOC["data_structure::Document<br/>实体 · 图层 · 块 · 属性"]
        OPS["app op 引擎<br/>72 个 JSON op · 原子批处理 · 撤销×20"]
        SESSION["app::DrawingFile<br/>.cad.json · 别名 · 约束 · 视图"]
        SOLVE["约束求解器<br/>18 种 · 高斯-牛顿"]
        TESS["render::tessellation<br/>曲线 → 屏幕折线 / 填充"]
        FRAME["render::frame::build_frame<br/>FrameOptions → Frame"]
        TERM["render::terminal / cadrs::preview<br/>ANSI 帧 · 实时 SVG 查看页（库接口）"]
        INTER["interaction<br/>pick · 框选 · osnap"]
        IO["io<br/>DXF · SVG · 位图 PNG/JPEG/WebP/BMP"]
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
    UI -- "鼠标 · 选择 · 捕捉标记" --> INTER
    INTER --> DOC
    UI -- "编辑 ops" --> OPS
    AG --> CLI --> SESSION
    FFI --> SESSION
    UI -. "C ABI 调用" .-> FFI
```

设计要点：

- **一套 op 引擎、三个入口。** CLI、C ABI 与 Rust 调用方执行的都是同一组 `app::exec_op` / `exec_single` / `exec_batch`，作用于 `DrawingFile`；行为、错误码与撤销语义完全一致。
- **显示列表，与渲染器解耦。** `render::frame` 产出屏幕空间的 `Stroke` / `Fill` / `Marker` 图元，应用可自由选择后端；内置的 SVG 与位图后端消费同一个 `Frame`（`Frame::to_svg`、`Frame::to_raster`），`render::terminal` 把同一条光栅管线编码为 ANSI 真彩色半块字符，`Frame::paint` 负责桥接既有的立即模式 `Renderer` 实现。实时预览不是 CLI 命令，而是公开库接口 `cadrs::preview`：`render_ansi` / `render_svg` 按需渲染一帧，`LiveSvgWatcher` 轮询图纸文件、原子改写矢量 SVG 并通过自动刷新的 `.html` 查看页展示（滚轮缩放、拖拽平移、双击复位）。
- **多线程渲染，结果确定。** 建帧（实体 ≥ 48）、包围盒（≥ 64 实体）、水平分条光栅化与逐行下采样默认用满全部核心（`std::thread::scope`，无额外依赖）；`CADRS_THREADS=N` 可限定线程数，`1` 与 `N` 线程输出逐字节一致。
- **持久化开销与历史深度解耦。** `.cad.json` 中的撤销/重做快照以紧凑原始 JSON 惰性保存：打开图纸不解析历史，单条命令只重新序列化当前文档，撤销/重做时才按需解析。
- **工程级图元细分。** `render::tessellation` 把曲线细分成折线与填充，把图案填充的平行线族按实体边界（偶奇规则，天然支持孔洞）裁剪，展开标注的实心箭头与文字轮廓，并让非拉丁字形走 `text::outline_font`；位图后端用覆盖率缓冲累加描边，接头与虚线抗锯齿且不重复叠色。
- **交互与渲染同行。** `interaction` 复用生成 `Frame` 的同一个 `Viewport`，点选、框选与对象捕捉和用户看到的像素严格一致。
- **默认原子。** 批处理在一个事务中执行、失败完整回滚；文件写入使用临时文件 + 重命名；只读 op 不进入撤销栈。

更多细节：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)（分层拓扑图）与 [docs/USAGE.md](docs/USAGE.md)（使用指南）。

---

## 10. 文档索引

| 文档 | 内容 |
| --- | --- |
| [docs/CLI.md](docs/CLI.md) | 完整 CLI 参考：每条命令、选项、输出协议、错误码、退出码、op 目录表、脚本/Shell 语法 |
| [docs/USAGE.md](docs/USAGE.md) | 使用指南：Rust 库（对象模型、`DrawingFile`、`Frame` schema、自定义 `Renderer`、交互）、C ABI 函数表 + C/Python 示例、CLI 子进程模式、feature 说明 |
| [AGENTS.md](AGENTS.md) | AI Agent 操作手册：黄金规则、能力发现、循环、实战配方、错误码手册、提示词模板、已知限制 |
| [API.md](API.md) | 逐模块公开 API 参考（[中文](docs/zh-CN/API.md)） |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 分层架构与 Mermaid 拓扑图（[中文](docs/zh-CN/ARCHITECTURE.md)） |
| [CHANGELOG.md](CHANGELOG.md) | 版本说明 —— `2026.0.1227` 及更早历史 |
| `cadrs --help` / `cadrs ops` | 运行时自省参考（永远与二进制同步） |

---

## 11. 路线图与已知限制

**已知限制：**

- **功能范围** —— Cadrs 是 2D CAD 库并附带 CLI；窗口、工具栏、拖拽手柄由应用层实现（`FrameOptions.grips` 输出夹点标记，编辑通过 op 提交）。
- **非拉丁文字依赖系统轮廓字体** —— A–Z、a–z、0–9、`± × ≤ ≥ [ ]` 与常用标点使用内置单线矢量字体；中文等字符在运行时查找系统 TrueType 字体（Windows `msyh.ttc`/`Deng.ttf`/`simhei.ttf`，macOS `PingFang.ttc`，Linux Noto CJK/WenQuanYi/DejaVu；也可用 `CADRS_FONT=/path/to/font.ttf|ttc` 指定，或 `CADRS_FONT=off` 关闭）并以轮廓填充绘制。若系统没有可用字体，缺字会按空白步进占位。`bold` 只加粗细线字体文字，轮廓字形保持常规字重。
- **DXF 为 R12 风格 ASCII** —— ELLIPSE / SPLINE / DIMENSION 导出为 `POLYLINE`；实心 HATCH 写成 `SOLID` 三角形；不写图案 HATCH；导入跳过 HATCH / DIMENSION / 3DFACE / VIEWPORT / XLINE / MTEXT。不支持 DWG、PDF、EPS 输出。
- **撤销深度 20 级** —— 快照存在 `.cad.json` 内部，大图纸会让文件变大。
- **约束求解范围** —— 支持 point / line / circle / arc 实体，数值高斯-牛顿法；冲突或不收敛时返回 `E_BAD_ARG` 并附残差信息，文档保持不变。
- **`gpu` feature** 为可选特性、默认关闭；`Frame` 可配合任意渲染后端使用。

**路线图想法：** 原生 HATCH/DIMENSION DXF 实体、更多约束类型（刚体旋转、op 层尺寸约束）、支持文字轮廓的 PDF 导出、WASM 构建目标、更丰富的捕捉/夹点编辑辅助、轮廓字形加粗、尺寸公差样式。

---

## 12. 贡献与许可

- **构建与测试：** `cargo build --all-targets`、`cargo test`、`cargo clippy --all-targets -- -D warnings`、`cargo doc --no-deps`、`cargo check --no-default-features --lib`。
- **试用 CLI：** `cargo run --bin cadrs -- --help` · **运行示例：** `cargo run --example quickstart`。
- **风格：** Rust 2021 标准格式；集成行为放 `tests/`；CLI / C ABI 行为通过共享 op 引擎（`src/app/`）保持一致；修改标志或 op 时同步更新 `docs/CLI.md` / `AGENTS.md`。
- **许可：** [MIT](LICENSE) © skSuii。欢迎以相同许可贡献代码。