//! 05 · Frame display list integration —— 演示应用如何消费 `render::frame::Frame` 显示列表：
//! 选中高亮、夹点、捕捉标记、栅格、自定义立即模式后端（`Renderer`）与可选的 PNG 导出。
//!
//! 运行：`cargo run --example host_frame`
//! 生成预览图：`cargo run --example host_frame -- docs/images/host-frame.png`

use cadrs::app::{exec_batch, DrawingFile, ViewState};
use cadrs::data_structure::Units;
use cadrs::io::raster::RasterFormat;
use cadrs::render::frame::{build_frame, FrameOptions, MarkerKind, Primitive, SnapMarker};
use cadrs::render::renderer::{LinePattern, RenderStyle, Renderer};
use cadrs::render::tessellation::document_bbox;
use serde_json::json;

/// 一个极简的立即模式后端：只统计收到的 draw 调用，可替换为 Direct2D / Skia / wgpu。
#[derive(Default)]
struct CountingBackend {
    clear_color: Option<(u8, u8, u8)>,
    lines: usize,
    polylines: usize,
    points: usize,
    presented: bool,
}

impl Renderer for CountingBackend {
    fn initialize(&mut self) -> Result<(), String> { Ok(()) }
    fn clear(&mut self, color: (u8, u8, u8)) { self.clear_color = Some(color); }
    fn draw_line(&mut self, _x1: f64, _y1: f64, _x2: f64, _y2: f64, _style: &RenderStyle) { self.lines += 1; }
    fn draw_circle(&mut self, _cx: f64, _cy: f64, _r: f64, _style: &RenderStyle) {}
    fn draw_arc(&mut self, _cx: f64, _cy: f64, _r: f64, _a0: f64, _a1: f64, _style: &RenderStyle) {}
    fn draw_polyline(&mut self, _points: &[(f64, f64)], _style: &RenderStyle) { self.polylines += 1; }
    fn draw_point(&mut self, _x: f64, _y: f64, _size: f64, _style: &RenderStyle) { self.points += 1; }
    fn draw_text(&mut self, _x: f64, _y: f64, _text: &str, _size: f64, _rot: f64, _style: &RenderStyle) {}
    fn draw_text_enhanced(&mut self, _x: f64, _y: f64, _text: &str, _font: &str, _size: f64, _rot: f64, _wf: f64, _style: &RenderStyle, _b: bool, _i: bool, _u: bool, _a: i32) {}
    fn present(&mut self) { self.presented = true; }
    fn flush(&mut self) {}
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let png_path = std::env::args().nth(1).filter(|a| a != "--");
    let _ = LinePattern::Solid;

    // 1) 用 op 引擎准备一张小图纸（含线型、圆角矩形、图案填充与中文轮廓文字）
    let mut file = DrawingFile::new("host-demo".to_string(), Units::Millimeters);
    let ops = json!([
        {"op": "layer.add", "name": "WALL", "color": "#1f2937", "line_weight": 0.5},
        {"op": "layer.add", "name": "FURN", "color": "#2563eb"},
        {"op": "layer.add", "name": "RUG", "color": "#94a3b8", "line_weight": 0.16},
        {"op": "draw.rect", "from": [0, 0], "to": [400, 300], "layer": "WALL", "as": "room"},
        {"op": "draw.arc", "center": [400, 70], "radius": 70, "start": 90, "end": 180, "layer": "WALL", "as": "door"},
        {"op": "draw.hatch", "boundary": [[250, 100], [388, 100], [388, 240], [250, 240]], "pattern": "ANSI31", "scale": 5.0, "layer": "RUG", "as": "rug"},
        {"op": "draw.rect", "from": [60, 60], "to": [220, 160], "fillet": 8, "layer": "FURN", "as": "sofa"},
        {"op": "draw.circle", "center": [315, 180], "radius": 40, "layer": "FURN", "as": "table"},
        {"op": "draw.text", "at": [20, 315], "text": "客厅 LIVING ROOM", "height": 20, "layer": "WALL", "as": "label"}
    ]);
    exec_batch(&mut file, ops.as_array().unwrap())?;

    // 2) 窗口尺寸 & 视口（extents 适配），并带上交互叠加层
    let (w, h) = (960u32, 640u32);
    let (min, max) = document_bbox(&file.doc).expect("non-empty");
    let selected = file.resolve("sofa")?;
    let mut opts = FrameOptions::new(w, h);
    opts.viewport = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w as f64, h as f64, 0.08).viewport(w as f64, h as f64);
    opts.show_grid = true;
    opts.grid_step = 50.0;
    opts.background = Some((248, 250, 252));
    opts.selection = vec![selected.clone()];
    opts.grips = true;
    opts.snap_marker = Some(SnapMarker::new(400.0, 300.0, MarkerKind::SnapEndpoint));

    // 3) 生成显示列表（与语言/后端无关；JSON 可直接发给前端或 C ABI 调用方）
    let frame = build_frame(&file.doc, &opts);
    let (strokes, fills, markers) = frame.counts();
    println!("Frame {w}×{h}: {strokes} strokes, {fills} fills, {markers} markers");
    for prim in &frame.primitives {
        match prim {
            Primitive::Marker { kind, at, .. } => println!("  marker {kind:?} @ ({:.1}, {:.1})", at[0], at[1]),
            Primitive::Fill { polygon, .. } => println!("  fill   {} vertices", polygon.len()),
            Primitive::Stroke { points, closed, role, layer, .. } => {
                println!("  stroke {} pts closed={closed} role={role:?} layer={:?}", points.len(), layer)
            }
        }
    }

    // 4) 路线 A：用应用自己的后端立即模式绘制（Frame::paint）
    let mut backend = CountingBackend::default();
    frame.paint(&mut backend);
    println!(
        "paint(): clear={:?} polylines={} points={} lines={} presented={}",
        backend.clear_color, backend.polylines, backend.points, backend.lines, backend.presented
    );

    // 5) 路线 B：保留模式 —— 直接把 Frame JSON 序列化给 UI 层
    println!("frame JSON bytes: {}", frame.to_json().len());

    // 6) 可选：把同一帧光栅化为 PNG 预览
    if let Some(path) = png_path {
        let mut ro = cadrs::io::raster::RasterOptions::with_format(RasterFormat::Png);
        ro.supersample = 2;
        ro.line_width = 1.2;
        let png = frame.to_raster(&ro)?;
        if let Some(parent) = std::path::Path::new(&path).parent() {
            std::fs::create_dir_all(parent).ok();
        }
        std::fs::write(&path, &png)?;
        println!("wrote {path} ({} bytes)", png.len());
    }
    Ok(())
}