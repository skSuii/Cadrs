//! 01 · Quick start —— 用 op 引擎 5 步画出一张图，再导出 DXF / PNG 并统计显示列表。
//!
//! 运行：`cargo run --example quickstart`

use cadrs::app::{exec_batch, DrawingFile, ViewState};
use cadrs::data_structure::Units;
use cadrs::render::frame::{build_frame, FrameOptions};
use cadrs::render::tessellation::document_bbox;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1) 新建图纸 + 批量 op（任一步失败整批回滚）
    let mut file = DrawingFile::new("quickstart".to_string(), Units::Millimeters);
    let ops = json!([
        {"op": "layer.add", "name": "WALL", "color": "#333333", "line_weight": 0.5},
        {"op": "layer.add", "name": "DETAIL", "color": "#cc8833"},
        {"op": "draw.rect", "from": [0, 0], "to": [200, 120], "layer": "WALL", "as": "room"},
        {"op": "draw.circle", "center": [100, 60], "radius": 30, "layer": "DETAIL", "as": "table"},
        {"op": "draw.line", "from": [0, 0], "to": [200, 120], "layer": "DETAIL", "as": "diag"},
        {"op": "draw.text", "at": [76, 128], "text": "ROOM A", "height": 10, "as": "title"}
    ]);
    let result = exec_batch(&mut file, ops.as_array().unwrap())?;
    println!("apply: {result}");

    // 2) 文档统计
    println!("entities: {}, layers: {}", file.doc.entity_count(), file.doc.layer_count());
    let (min, max) = document_bbox(&file.doc).expect("non-empty drawing");
    println!("bbox: ({:.1}, {:.1}) .. ({:.1}, {:.1})", min.x, min.y, max.x, max.y);

    // 3) 导出一份 DXF 文本
    let dxf = cadrs::io::dxf::export(&file.doc);
    println!("dxf bytes: {}", dxf.len());

    // 4) 生成一份 800×500 白底显示列表（extents 适配 + 10% 留白）
    let (w, h) = (800u32, 500u32);
    let mut opts = FrameOptions::new(w, h);
    opts.viewport = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w as f64, h as f64, 0.1).viewport(w as f64, h as f64);
    let frame = build_frame(&file.doc, &opts);
    let (strokes, fills, markers) = frame.counts();
    println!("frame: {strokes} strokes, {fills} fills, {markers} markers");

    // 5) 同一份 Frame 直接光栅化为 PNG / 矢量化为 SVG
    let png = frame.to_raster(&cadrs::io::raster::RasterOptions::with_format(cadrs::io::raster::RasterFormat::Png))?;
    let svg = frame.to_svg();
    let out_dir = std::path::Path::new("target").join("examples-output");
    std::fs::create_dir_all(&out_dir).ok();
    std::fs::write(out_dir.join("quickstart.png"), &png)?;
    std::fs::write(out_dir.join("quickstart.svg"), svg.as_bytes())?;
    println!("wrote {} ({} bytes PNG, {} bytes SVG)", out_dir.display(), png.len(), svg.len());
    println!("json preview: {}", &frame.to_json()[..160.min(frame.to_json().len())]);
    Ok(())
}