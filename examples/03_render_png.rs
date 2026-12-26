//! 03 · Render PNG & SVG —— 用显示列表（Frame）输出位图 / 矢量图，并演示栅格选项。
//!
//! 运行：`cargo run --example render_png`

use cadrs::app::{exec_batch, DrawingFile, ViewState};
use cadrs::data_structure::Units;
use cadrs::io::raster::{RasterFormat, RasterOptions};
use cadrs::render::frame::{build_frame, FrameOptions};
use cadrs::render::tessellation::document_bbox;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut file = DrawingFile::new("render".to_string(), Units::Millimeters);
    let ops = json!([
        {"op": "layer.add", "name": "OUTLINE", "color": "#1f4e79", "line_weight": 0.5},
        {"op": "layer.add", "name": "DIM", "color": "#b45309"},
        {"op": "draw.circle", "center": [0, 0], "radius": 40, "layer": "OUTLINE", "as": "outer"},
        {"op": "draw.circle", "center": [0, 0], "radius": 18, "layer": "OUTLINE", "as": "bore"},
        {"op": "draw.polygon", "center": [0, 0], "radius": 52, "sides": 6, "rotation": 30, "layer": "OUTLINE", "as": "hex"},
        {"op": "draw.solid", "points": [[-6, 10], [6, 10], [6, 22], [-6, 22]], "color": "#f59e0b"},
        {"op": "draw.dim_linear", "p1": [-40, -62], "p2": [40, -62], "at": [0, -72], "layer": "DIM"},
        {"op": "draw.text", "at": [-38, -92], "text": "FLANGE 80", "height": 9, "layer": "DIM"}
    ]);
    exec_batch(&mut file, ops.as_array().unwrap())?;

    let (w, h) = (900u32, 640u32);
    let (min, max) = document_bbox(&file.doc).expect("non-empty");
    let mut opts = FrameOptions::new(w, h);
    opts.viewport = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w as f64, h as f64, 0.08).viewport(w as f64, h as f64);
    opts.show_grid = true;
    opts.grid_step = 10.0;
    opts.background = Some((252, 252, 250));
    let frame = build_frame(&file.doc, &opts);
    println!("frame counts (strokes, fills, markers) = {:?}", frame.counts());

    let out_dir = std::path::Path::new("target").join("examples-output");
    std::fs::create_dir_all(&out_dir).ok();

    // 默认尺寸 PNG
    let png = frame.to_raster(&RasterOptions::with_format(RasterFormat::Png))?;
    std::fs::write(out_dir.join("render_png.png"), &png)?;
    // 2× 输出 + 2× 超采样 + 加粗线宽
    let hi = RasterOptions { format: RasterFormat::Png, width: w * 2, height: h * 2, supersample: 2, line_width: 1.6, ..RasterOptions::with_format(RasterFormat::Png) };
    let png2 = frame.to_raster(&hi)?;
    std::fs::write(out_dir.join("render_png@2x.png"), &png2)?;
    // SVG 矢量
    let svg = frame.to_svg();
    std::fs::write(out_dir.join("render_png.svg"), svg.as_bytes())?;

    println!("wrote target/examples-output/render_png.png ({} B), @2x ({} B), render_png.svg ({} B)", png.len(), png2.len(), svg.len());
    Ok(())
}