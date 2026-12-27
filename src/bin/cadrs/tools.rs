//! CLI 中不直接走 op 引擎的命令实现：doc new/info/audit/stats、render、frame、io、query measure、doctor。

use std::path::Path;

use cadrs::app::{units_name, AppError, AppResult, DrawingFile, ViewState, FORMAT};
use cadrs::data_structure::{EntityGeometry, LayerVisibility, Units};
use cadrs::geometry::Point;
use cadrs::io::raster::{rasterize_frame, RasterFormat, RasterOptions};
use cadrs::render::frame::{build_frame_with_bbox, FrameOptions, MarkerKind, SnapMarker};
use cadrs::render::tessellation::{document_bbox, entity_polylines_in};
use cadrs::render::viewport::Viewport;
use serde_json::{json, Map, Value};

use crate::exec::{exec_cmd, CmdOut};
use crate::{FrameArgs, IoArgs, IoCmd, MeasureCmd, RenderArgs};

// ============================================================================
// 基础辅助
// ============================================================================

fn write_bytes(path: &Path, bytes: &[u8]) -> AppResult<()> {
    std::fs::write(path, bytes).map_err(|e| AppError::io(format!("写入 '{}' 失败: {e}", path.display())))
}

fn parse_units(s: &str) -> AppResult<Units> {
    match s.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" => Ok(Units::Millimeters),
        "cm" | "centimeter" | "centimeters" => Ok(Units::Centimeters),
        "m" | "meter" | "meters" => Ok(Units::Meters),
        "km" | "kilometer" | "kilometers" => Ok(Units::Kilometers),
        "in" | "inch" | "inches" => Ok(Units::Inches),
        "ft" | "foot" | "feet" => Ok(Units::Feet),
        "mi" | "mile" | "miles" => Ok(Units::Miles),
        _ => Err(AppError::bad_arg(format!("未知单位 '{s}'")).with_hint("可用: mm, cm, m, km, in, ft, mi")),
    }
}

fn parse_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let t = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(t, 16).ok()?;
    Some((((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8))
}

fn parse_xy(s: &str) -> AppResult<[f64; 2]> {
    let parts: Vec<&str> = s.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).collect();
    if parts.len() != 2 {
        return Err(AppError::bad_arg(format!("无法解析坐标 '{s}'，期望 'x,y'")));
    }
    let x = parts[0].parse::<f64>().map_err(|_| AppError::bad_arg(format!("坐标 '{s}' 的 x 不是数值")))?;
    let y = parts[1].parse::<f64>().map_err(|_| AppError::bad_arg(format!("坐标 '{s}' 的 y 不是数值")))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(AppError::bad_arg(format!("坐标 '{s}' 含非有限数值")));
    }
    Ok([x, y])
}

fn parse_points(s: &str) -> AppResult<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for tok in s.split(|c: char| c.is_whitespace() || c == ';').filter(|t| !t.is_empty()) {
        out.push(parse_xy(tok)?);
    }
    if out.is_empty() {
        return Err(AppError::bad_arg("点列表为空"));
    }
    Ok(out)
}

fn polygon_area(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut acc = 0.0;
    for i in 0..n {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % n];
        acc += x1 * y2 - x2 * y1;
    }
    (acc / 2.0).abs()
}

fn polyline_length(pts: &[Point], closed: bool) -> f64 {
    if pts.len() < 2 {
        return 0.0;
    }
    let mut len = 0.0;
    for i in 0..pts.len() - 1 {
        len += ((pts[i + 1].x - pts[i].x).powi(2) + (pts[i + 1].y - pts[i].y).powi(2)).sqrt();
    }
    if closed {
        let a = pts[0];
        let b = pts[pts.len() - 1];
        len += ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    }
    len
}

// ============================================================================
// doc new / info / audit / stats
// ============================================================================

pub fn doc_new(file: &Path, name: Option<&str>, units: Option<&str>) -> AppResult<CmdOut> {
    if file.exists() {
        return Err(AppError::io(format!("文件 '{}' 已存在", file.display())).with_hint("换一个路径；要修改已有图纸请用 doc set / apply"));
    }
    let doc_name = match name {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".to_string()),
    };
    let u = match units {
        Some(s) => parse_units(s)?,
        None => Units::Millimeters,
    };
    let mut f = DrawingFile::new(doc_name.clone(), u);
    f.save(file)?;
    let data = json!({
        "name": doc_name,
        "units": units_name(u),
        "entities": f.doc.entity_count(),
        "layers": f.doc.layer_count(),
        "blocks": f.doc.block_count(),
        "layers_default": ["ModelSpace", "PaperSpace"],
        "format": FORMAT,
        "file": file.display().to_string(),
    });
    Ok(CmdOut { command: "doc.new".into(), data, dirty: false })
}

pub fn doc_info(f: &DrawingFile, path: &Path) -> Value {
    let bbox = document_bbox(&f.doc).map(|(mn, mx)| json!({"min": [mn.x, mn.y], "max": [mx.x, mx.y], "width": mx.x - mn.x, "height": mx.y - mn.y}));
    json!({
        "name": f.doc.name(),
        "units": units_name(f.doc.units()),
        "entities": f.doc.entity_count(),
        "layers": f.doc.layer_count(),
        "blocks": f.doc.block_count(),
        "aliases": f.cli.aliases.len(),
        "current_layer": f.cli.current_layer,
        "view": {"center": f.cli.view.center, "scale": f.cli.view.scale},
        "constraints": f.cli.constraints.len(),
        "undo_depth": f.cli.undo.len(),
        "redo_depth": f.cli.redo.len(),
        "bbox": bbox,
        "format": FORMAT,
        "version": env!("CARGO_PKG_VERSION"),
        "file": path.display().to_string(),
    })
}

fn finite(p: &Point) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.z.is_finite()
}

fn audit_geometry(doc: &cadrs::data_structure::Document, g: &EntityGeometry, issues: &mut Vec<String>) {
    match g {
        EntityGeometry::Point(p) => {
            if !finite(p) {
                issues.push("点坐标含 NaN/Inf".into());
            }
        }
        EntityGeometry::Line(l) => {
            if !finite(&l.start) || !finite(&l.end) {
                issues.push("直线端点含 NaN/Inf".into());
            } else if ((l.end.x - l.start.x).powi(2) + (l.end.y - l.start.y).powi(2)).sqrt() < 1e-12 {
                issues.push("直线长度为零".into());
            }
        }
        EntityGeometry::Circle(c) => {
            if !finite(&c.center) {
                issues.push("圆心含 NaN/Inf".into());
            }
            if !(c.radius.is_finite() && c.radius > 0.0) {
                issues.push(format!("圆半径非法: {}", c.radius));
            }
        }
        EntityGeometry::Arc(a) => {
            if !finite(&a.center) {
                issues.push("圆弧圆心含 NaN/Inf".into());
            }
            if !(a.radius.is_finite() && a.radius > 0.0) {
                issues.push(format!("圆弧半径非法: {}", a.radius));
            }
            if !a.start_angle.is_finite() || !a.end_angle.is_finite() {
                issues.push("圆弧角度含 NaN/Inf".into());
            } else if a.angle_span() < 1e-12 {
                issues.push("圆弧扫掠角为零".into());
            }
        }
        EntityGeometry::Ellipse(e) => {
            if !finite(&e.center) {
                issues.push("椭圆中心含 NaN/Inf".into());
            }
            if !(e.semi_major.is_finite() && e.semi_major > 0.0 && e.semi_minor.is_finite() && e.semi_minor > 0.0) {
                issues.push(format!("椭圆半轴非法: major={} minor={}", e.semi_major, e.semi_minor));
            }
            if e.semi_major + 1e-12 < e.semi_minor {
                issues.push("椭圆半长轴小于半短轴".into());
            }
        }
        EntityGeometry::Polyline(p) => {
            if p.vertices.len() < 2 {
                issues.push(format!("多段线顶点不足: {}", p.vertices.len()));
            }
            if p.vertices.iter().any(|v| !v.x.is_finite() || !v.y.is_finite()) {
                issues.push("多段线顶点含 NaN/Inf".into());
            }
        }
        EntityGeometry::BSpline(s) => {
            let pts = s.control_points();
            if pts.len() < 3 {
                issues.push(format!("样条控制点不足: {}", pts.len()));
            }
            if pts.iter().any(|p| !finite(p)) {
                issues.push("样条控制点含 NaN/Inf".into());
            }
        }
        EntityGeometry::NURBS(n) => {
            let pts = n.control_points();
            if pts.len() < 3 {
                issues.push(format!("NURBS 控制点不足: {}", pts.len()));
            }
            if pts.iter().any(|p| !finite(p)) {
                issues.push("NURBS 控制点含 NaN/Inf".into());
            }
        }
        EntityGeometry::Text { position, height, rotation, width_factor, .. } => {
            if !finite(position) {
                issues.push("文字位置含 NaN/Inf".into());
            }
            if !(height.is_finite() && *height > 0.0) {
                issues.push(format!("文字高度非法: {height}"));
            }
            if !rotation.is_finite() || !width_factor.is_finite() || *width_factor <= 0.0 {
                issues.push("文字旋转角或宽度系数非法".into());
            }
        }
        EntityGeometry::Dimension { text_height, definition_point, def_point_1, def_point_2, text_position, .. } => {
            if !(*text_height > 0.0 && text_height.is_finite()) {
                issues.push(format!("标注文字高度非法: {text_height}"));
            }
            if ![definition_point, def_point_1, def_point_2, text_position].iter().all(|p| finite(p)) {
                issues.push("标注定义点含 NaN/Inf".into());
            }
        }
        EntityGeometry::BlockRef { block_name, position, scale_x, scale_y, rotation, column_count, row_count, .. } => {
            if !finite(position) {
                issues.push("块参照插入点含 NaN/Inf".into());
            }
            if !scale_x.is_finite() || !scale_y.is_finite() || *scale_x == 0.0 || *scale_y == 0.0 {
                issues.push(format!("块参照缩放非法: scale_x={scale_x} scale_y={scale_y}"));
            }
            if !rotation.is_finite() {
                issues.push("块参照旋转角非法".into());
            }
            if *column_count == 0 || *row_count == 0 {
                issues.push("块参照阵列数量为 0".into());
            }
            if !doc.blocks().values().any(|b| b.name() == block_name) {
                issues.push(format!("块参照引用了不存在的块 '{block_name}'"));
            }
        }
        EntityGeometry::Solid { points, .. } => {
            if points.iter().any(|p| !finite(p)) {
                issues.push("实心体顶点含 NaN/Inf".into());
            }
        }
        EntityGeometry::Hatch { boundary_paths, pattern_scale, .. } => {
            if boundary_paths.is_empty() {
                issues.push("填充没有边界".into());
            }
            if !(pattern_scale.is_finite() && *pattern_scale > 0.0) {
                issues.push(format!("填充图案比例非法: {pattern_scale}"));
            }
            for bp in boundary_paths {
                if bp.edges.iter().any(|e| !finite(&e.start_point) || !finite(&e.end_point)) {
                    issues.push("填充边界含 NaN/Inf".into());
                    break;
                }
            }
        }
    }
}

pub fn doc_audit(f: &DrawingFile) -> Value {
    let mut issues_out: Vec<Value> = Vec::new();
    let mut ids: Vec<&cadrs::data_structure::ObjectId> = f.doc.entities().keys().collect();
    ids.sort_by_key(|id| id.to_string());
    for id in ids {
        let Some(e) = f.doc.get_entity(id) else { continue };
        let mut probs: Vec<String> = Vec::new();
        audit_geometry(&f.doc, e.geometry(), &mut probs);
        // 图层存在性
        if f.doc.get_layer(&e.layer_id).is_none() {
            probs.push("引用了不存在的图层".into());
        }
        if !probs.is_empty() {
            issues_out.push(json!({
                "alias": f.alias_for(id),
                "id": id.to_string(),
                "type": geometry_type_name(e.geometry()),
                "problems": probs,
            }));
        }
    }
    // 悬空约束
    for (i, c) in f.cli.constraints.iter().enumerate() {
        let missing: Vec<&String> = c.entities.iter().filter(|t| f.resolve(t).is_err()).collect();
        if !missing.is_empty() {
            issues_out.push(json!({
                "constraint_index": i,
                "type": c.kind,
                "problems": [format!("约束引用了不存在的实体: {missing:?}")],
            }));
        }
    }
    // 悬空别名
    for alias in f.cli.aliases.keys() {
        let dangling = match f.resolve(alias) {
            Ok(id) => f.doc.get_entity(&id).is_none(),
            Err(_) => true,
        };
        if dangling {
            issues_out.push(json!({"alias": alias, "problems": ["别名指向不存在的实体"]}));
        }
    }
    json!({
        "ok": issues_out.is_empty(),
        "entities_checked": f.doc.entity_count(),
        "issues": issues_out,
        "count": issues_out.len(),
    })
}

fn geometry_type_name(g: &EntityGeometry) -> &'static str {
    match g {
        EntityGeometry::Point(_) => "point",
        EntityGeometry::Line(_) => "line",
        EntityGeometry::Circle(_) => "circle",
        EntityGeometry::Arc(_) => "arc",
        EntityGeometry::Ellipse(_) => "ellipse",
        EntityGeometry::Polyline(_) => "polyline",
        EntityGeometry::BSpline(_) => "spline",
        EntityGeometry::NURBS(_) => "nurbs",
        EntityGeometry::Text { .. } => "text",
        EntityGeometry::Dimension { .. } => "dimension",
        EntityGeometry::BlockRef { .. } => "block_ref",
        EntityGeometry::Hatch { .. } => "hatch",
        EntityGeometry::Solid { .. } => "solid",
    }
}

pub fn doc_stats(f: &DrawingFile) -> Value {
    let mut by_type: Map<String, Value> = Map::new();
    let mut by_layer: Map<String, Value> = Map::new();
    for e in f.doc.entities().values() {
        let t = geometry_type_name(e.geometry());
        let c = by_type.get(t).and_then(|v| v.as_u64()).unwrap_or(0);
        by_type.insert(t.to_string(), json!(c + 1));
        let layer = f.doc.get_layer(&e.layer_id).map(|l| l.name().to_string()).unwrap_or_else(|| "(none)".to_string());
        let c = by_layer.get(&layer).and_then(|v| v.as_u64()).unwrap_or(0);
        by_layer.insert(layer, json!(c + 1));
    }
    let bbox = document_bbox(&f.doc).map(|(mn, mx)| json!({"min": [mn.x, mn.y], "max": [mx.x, mx.y], "width": mx.x - mn.x, "height": mx.y - mn.y}));
    json!({
        "entities": f.doc.entity_count(),
        "layers": f.doc.layer_count(),
        "blocks": f.doc.block_count(),
        "constraints": f.cli.constraints.len(),
        "by_type": Value::Object(by_type),
        "by_layer": Value::Object(by_layer),
        "bbox": bbox,
    })
}

// ============================================================================
// render / frame
// ============================================================================

/// 解析视图规格并返回 `(视口, 文档包围盒)`；包围盒只在 `extents` 时计算一次，
/// 供 `build_frame_with_bbox` 复用，避免建帧时再遍历细分所有实体。
fn viewport_for(f: &DrawingFile, view: Option<&str>, w: f64, h: f64, pad_px: f64) -> AppResult<(Viewport, Option<(Point, Point)>)> {
    let spec = view.unwrap_or("extents").trim().to_ascii_lowercase();
    match spec.as_str() {
        "stored" => Ok((f.stored_viewport(w, h), None)),
        "extents" => {
            let pad = (pad_px / w.min(h)).clamp(0.0, 0.45);
            Ok(match document_bbox(&f.doc) {
                Some((min, max)) => {
                    let vp = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w, h, pad).viewport(w, h);
                    (vp, Some((min, max)))
                }
                None => (f.stored_viewport(w, h), None),
            })
        }
        other => {
            if let Some(rest) = other.strip_prefix("window:") {
                let nums: Vec<f64> = rest
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.parse::<f64>().map_err(|_| AppError::bad_arg(format!("无法解析 view 窗口 '{other}'，期望 window:x,y,w,h"))))
                    .collect::<AppResult<Vec<_>>>()?;
                if nums.len() != 4 {
                    return Err(AppError::bad_arg("view 窗口需要 4 个数：x,y,w,h（左下角 + 宽高）"));
                }
                if nums[2].is_nan() || nums[3].is_nan() || nums[2] <= 0.0 || nums[3] <= 0.0 {
                    return Err(AppError::bad_arg("view 窗口宽高必须大于 0"));
                }
                Ok((ViewState::fit_bbox(nums[0], nums[1], nums[0] + nums[2], nums[1] + nums[3], w, h, 0.0).viewport(w, h), None))
            } else {
                Err(AppError::bad_arg(format!("未知视图规格 '{spec}'")).with_hint("可用: extents | stored | window:x,y,w,h"))
            }
        }
    }
}

fn with_ro<R>(file_arg: &Path, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>, f: impl FnOnce(&mut DrawingFile, &Path) -> AppResult<R>) -> AppResult<R> {
    let path = forced_path.unwrap_or(file_arg).to_path_buf();
    match cached {
        Some(d) => f(d, &path),
        None => {
            let mut d = DrawingFile::open(&path)?;
            f(&mut d, &path)
        }
    }
}

/// 渲染管线：extents 视图 → Frame → SVG 或位图字节。
#[allow(clippy::too_many_arguments)]
fn render_to_bytes(f: &DrawingFile, output: &Path, width: u32, height: u32, bg: Option<(u8, u8, u8)>, padding: f64, line_width: f64, view: Option<&str>, grid: bool, grid_step: Option<f64>, color_by_layer: bool, supersample: u32) -> AppResult<(String, usize, (usize, usize, usize))> {
    let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let w = width.clamp(1, 10000);
    let h = height.clamp(1, 10000);
    let (vp, bbox) = viewport_for(f, view, w as f64, h as f64, padding)?;
    let mut opts = FrameOptions::new(w, h);
    opts.viewport = vp;
    opts.background = bg.or(Some((255, 255, 255)));
    opts.show_grid = grid;
    if let Some(gs) = grid_step {
        if gs > 0.0 {
            opts.grid_step = gs;
        }
    }
    opts.color_by_layer = color_by_layer;
    let frame = build_frame_with_bbox(&f.doc, &opts, bbox);
    let counts = frame.counts();
    let bytes: Vec<u8> = if ext == "svg" {
        frame.to_svg().into_bytes()
    } else {
        let format = RasterFormat::from_extension(&ext).ok_or_else(|| {
            AppError::unsupported(format!("不支持的输出格式 '.{ext}'")).with_hint("可用输出：.png / .jpg / .jpeg / .webp / .bmp / .svg")
        })?;
        let ropts = RasterOptions {
            format,
            width: 0,
            height: 0,
            background: None,
            padding_px: 0,
            line_width: if line_width > 0.0 { line_width as f32 } else { 1.0 },
            supersample: supersample.clamp(1, 4),
            color_by_layer,
        };
        rasterize_frame(&frame, &ropts).map_err(AppError::render)?
    };
    write_bytes(output, &bytes)?;
    Ok((ext, bytes.len(), counts))
}

pub fn render_exec(a: &RenderArgs, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let bg = match &a.bg {
        Some(s) => Some(parse_rgb(s).ok_or_else(|| AppError::bad_arg(format!("--bg 无法解析 '{s}'，期望 #RRGGBB")))?),
        None => None,
    };
    let is_cached = cached.is_some();
    with_ro(&a.file, cached, forced_path, |f, _| {
        let w = a.width.unwrap_or(1200);
        let h = a.height.unwrap_or(800);
        let (ext, bytes, counts) = render_to_bytes(
            f,
            &a.output,
            w,
            h,
            bg,
            a.padding.unwrap_or(24.0),
            a.line_width.unwrap_or(1.0),
            a.view.as_deref().or(Some("extents")),
            a.grid,
            a.grid_step,
            !a.no_layer_color,
            a.supersample.unwrap_or(2),
        )?;
        let mut data = json!({
            "output": a.output.display().to_string(),
            "format": ext,
            "width": w,
            "height": h,
            "bytes": bytes,
            "entities": f.doc.entity_count(),
            "primitives": {"strokes": counts.0, "fills": counts.1, "markers": counts.2},
        });
        if is_cached {
            data["file"] = json!(a.file.display().to_string());
        }
        Ok(CmdOut { command: "render".into(), data, dirty: false })
    })
}

fn parse_marker_kind(s: &str) -> AppResult<MarkerKind> {
    let norm: String = s.chars().filter(|c| *c != '-' && *c != '_').collect::<String>().to_ascii_lowercase();
    Ok(match norm.as_str() {
        "grip" => MarkerKind::Grip,
        "pickbox" | "pick" => MarkerKind::PickBox,
        "endpoint" | "snapendpoint" => MarkerKind::SnapEndpoint,
        "midpoint" | "snapmidpoint" => MarkerKind::SnapMidpoint,
        "center" | "snapcenter" => MarkerKind::SnapCenter,
        "node" | "snapnode" => MarkerKind::SnapNode,
        "quadrant" | "snapquadrant" => MarkerKind::SnapQuadrant,
        "intersection" | "snapintersection" => MarkerKind::SnapIntersection,
        "perpendicular" | "snapperpendicular" => MarkerKind::SnapPerpendicular,
        "tangent" | "snaptangent" => MarkerKind::SnapTangent,
        "nearest" | "snapnearest" => MarkerKind::SnapNearest,
        "extension" | "snapextension" => MarkerKind::SnapExtension,
        other => {
            return Err(AppError::bad_arg(format!("未知捕捉标记类型 '{other}'"))
                .with_hint("可用: endpoint, midpoint, center, node, quadrant, intersection, perpendicular, tangent, nearest, extension, pickbox, grip"));
        }
    })
}

fn parse_snap_marker(spec: &str) -> AppResult<SnapMarker> {
    let body = spec.trim().strip_prefix("at:").unwrap_or(spec.trim());
    let parts: Vec<&str> = body.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(AppError::bad_arg(format!("无法解析 --snap-marker '{spec}'，期望 x,y[,kind] 或 at:x,y[,kind]")));
    }
    let x = parts[0].parse::<f64>().map_err(|_| AppError::bad_arg("snap-marker 的 x 不是数值"))?;
    let y = parts[1].parse::<f64>().map_err(|_| AppError::bad_arg("snap-marker 的 y 不是数值"))?;
    let kind = match parts.get(2) {
        Some(k) => parse_marker_kind(k)?,
        None => MarkerKind::SnapEndpoint,
    };
    Ok(SnapMarker::new(x, y, kind))
}

pub fn frame_exec(a: &FrameArgs, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let bg = match &a.bg {
        Some(s) => Some(parse_rgb(s).ok_or_else(|| AppError::bad_arg(format!("--bg 无法解析 '{s}'，期望 #RRGGBB")))?),
        None => None,
    };
    with_ro(&a.file, cached, forced_path, |f, _| {
        let w = a.width.unwrap_or(800).clamp(1, 10000);
        let h = a.height.unwrap_or(600).clamp(1, 10000);
        let (vp, bbox) = viewport_for(f, a.view.as_deref().or(Some("extents")), w as f64, h as f64, 24.0)?;
        let mut opts = FrameOptions::new(w, h);
        opts.viewport = vp;
        if let Some(c) = bg {
            opts.background = Some(c);
        }
        opts.show_grid = a.grid;
        if let Some(gs) = a.grid_step {
            if gs > 0.0 {
                opts.grid_step = gs;
            }
        }
        opts.color_by_layer = !a.no_layer_color;
        if let Some(sel) = &a.selection {
            let tokens: Vec<String> = sel.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
            opts.selection = f.resolve_many(&tokens)?;
        }
        opts.grips = a.grips;
        if let Some(spec) = &a.snap_marker {
            opts.snap_marker = Some(parse_snap_marker(spec)?);
        }
        let frame = build_frame_with_bbox(&f.doc, &opts, bbox);
        if let Some(out) = &a.output {
            // 直接对 Frame 做 pretty 序列化，省去先转 Value 再转字符串的二次开销
            let text = serde_json::to_string_pretty(&frame).unwrap_or_else(|_| "{}".to_string());
            write_bytes(out, text.as_bytes())?;
        }
        let value = serde_json::to_value(&frame).map_err(|e| AppError::render(format!("Frame 序列化失败: {e}")))?;
        Ok(CmdOut { command: "frame".into(), data: value, dirty: false })
    })
}

// ============================================================================
// io import / export
// ============================================================================

pub fn io_import_exec(i: &IoArgs, _cached: Option<&mut DrawingFile>, _forced: Option<&Path>) -> AppResult<CmdOut> {
    let IoCmd::Import { input, output, force } = &i.cmd else { unreachable!() };
    if output.exists() && !*force {
        return Err(AppError::io(format!("输出文件 '{}' 已存在", output.display())).with_hint("加 --force 覆盖已有文件"));
    }
    let mut f = DrawingFile::open(input)?;
    f.save(output)?;
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let format = match ext.as_str() {
        "dxf" => "dxf",
        "svg" => "svg",
        _ => FORMAT,
    };
    let data = json!({
        "input": input.display().to_string(),
        "output": output.display().to_string(),
        "format": format,
        "entities": f.doc.entity_count(),
        "layers": f.doc.layer_count(),
        "blocks": f.doc.block_count(),
    });
    Ok(CmdOut { command: "io.import".into(), data, dirty: false })
}

pub fn io_export_exec(i: &IoArgs, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let IoCmd::Export { file, output, width, height } = &i.cmd else { unreachable!() };
    with_ro(file, cached, forced_path, |f, _| {
        let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let bytes: usize = match ext.as_str() {
            "dxf" => {
                let text = cadrs::io::dxf::export(&f.doc);
                write_bytes(output, text.as_bytes())?;
                text.len()
            }
            "svg" => {
                let text = cadrs::io::svg::export(&f.doc).map_err(AppError::render)?;
                write_bytes(output, text.as_bytes())?;
                text.len()
            }
            "json" | "cadr" => {
                f.save(output)?;
                std::fs::metadata(output).map(|m| m.len() as usize).unwrap_or(0)
            }
            other if RasterFormat::from_extension(other).is_some() => {
                let w = width.unwrap_or(1200);
                let h = height.unwrap_or(800);
                let (_ext, n, _counts) = render_to_bytes(f, output, w, h, None, 24.0, 1.0, Some("extents"), false, None, true, 2)?;
                n
            }
            "" => return Err(AppError::bad_arg("输出路径缺少扩展名")),
            other => {
                return Err(AppError::unsupported(format!("不支持导出为 '.{other}'"))
                    .with_hint("可用导出：.dxf / .svg / .json / .cadr / .png / .jpg / .jpeg / .webp / .bmp"));
            }
        };
        let data = json!({
            "output": output.display().to_string(),
            "format": ext,
            "bytes": bytes,
            "entities": f.doc.entity_count(),
        });
        Ok(CmdOut { command: "io.export".into(), data, dirty: false })
    })
}

// ============================================================================
// query measure
// ============================================================================

fn polyline_area_from_tess(f: &DrawingFile, target: &str) -> AppResult<(f64, Value)> {
    let id = f.resolve(target)?;
    let e = f.doc.get_entity(&id).ok_or_else(|| AppError::not_found(format!("实体不存在: {target}")))?;
    let alias = f.alias_for(&id);
    match e.geometry() {
        EntityGeometry::Circle(c) => Ok((std::f64::consts::PI * c.radius * c.radius, json!({"alias": alias, "type": "circle", "radius": c.radius}))),
        EntityGeometry::Ellipse(el) => Ok((std::f64::consts::PI * el.semi_major * el.semi_minor, json!({"alias": alias, "type": "ellipse"}))),
        EntityGeometry::Polyline(p) => {
            let pts: Vec<(f64, f64)> = p.vertices.iter().map(|v| (v.x, v.y)).collect();
            Ok((polygon_area(&pts), json!({"alias": alias, "type": "polyline", "closed": p.is_closed})))
        }
        EntityGeometry::Solid { points, .. } => {
            let pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, p.y)).collect();
            Ok((polygon_area(&pts), json!({"alias": alias, "type": "solid"})))
        }
        EntityGeometry::Hatch { boundary_paths, .. } => {
            let mut total = 0.0;
            for bp in boundary_paths {
                let pts: Vec<(f64, f64)> = bp.edges.iter().map(|e| (e.start_point.x, e.start_point.y)).collect();
                total += polygon_area(&pts);
            }
            Ok((total, json!({"alias": alias, "type": "hatch"})))
        }
        other => Err(AppError::unsupported(format!("实体 {target} 的类型 {} 不支持面积计算", geometry_type_name(other)))),
    }
}

pub fn measure_exec(kind: &MeasureCmd, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    match kind {
        MeasureCmd::Distance { file, from, to, target } => with_ro(file, cached, forced_path, |f, _| {
            let (dist, data) = if let (Some(a), Some(b)) = (from, to) {
                let pa = parse_xy(a)?;
                let pb = parse_xy(b)?;
                (((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2)).sqrt(), json!({"from": pa, "to": pb}))
            } else if let Some(t) = target {
                let id = f.resolve(t)?;
                let e = f.doc.get_entity(&id).ok_or_else(|| AppError::not_found(format!("实体不存在: {t}")))?;
                match e.geometry() {
                    EntityGeometry::Line(l) => (((l.end.x - l.start.x).powi(2) + (l.end.y - l.start.y).powi(2)).sqrt(), json!({"alias": f.alias_for(&id), "type": "line"})),
                    other => {
                        return Err(AppError::unsupported(format!(
                            "distance --target 仅支持 line 实体（当前为 {}）",
                            geometry_type_name(other)
                        )));
                    }
                }
            } else {
                return Err(AppError::bad_arg("measure distance 需要 --from X,Y --to X,Y 或 --target <直线别名>"));
            };
            Ok(CmdOut { command: "query.measure.distance".into(), data: json!({"distance": dist, "detail": data}), dirty: false })
        }),
        MeasureCmd::Angle { file, vertex, p1, p2, targets } => with_ro(file, cached, forced_path, |f, _| {
            if let (Some(v), Some(a), Some(b)) = (vertex, p1, p2) {
                let pv = parse_xy(v)?;
                let pa = parse_xy(a)?;
                let pb = parse_xy(b)?;
                let u = (pa[0] - pv[0], pa[1] - pv[1]);
                let w = (pb[0] - pv[0], pb[1] - pv[1]);
                let lu = (u.0 * u.0 + u.1 * u.1).sqrt();
                let lw = (w.0 * w.0 + w.1 * w.1).sqrt();
                if lu < 1e-12 || lw < 1e-12 {
                    return Err(AppError::bad_arg("角度测量的点不能与顶点重合"));
                }
                let cos = ((u.0 * w.0 + u.1 * w.1) / (lu * lw)).clamp(-1.0, 1.0);
                let deg = cos.acos().to_degrees();
                return Ok(CmdOut { command: "query.measure.angle".into(), data: json!({"angle": deg, "unit": "deg", "vertex": pv}), dirty: false });
            }
            if let Some(ts) = targets {
                let toks: Vec<String> = ts.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                let ids = f.resolve_many(&toks)?;
                if ids.len() != 2 {
                    return Err(AppError::bad_arg("measure angle --targets 需要恰好 2 条直线"));
                }
                let mut dirs = Vec::new();
                for id in &ids {
                    let e = f.doc.get_entity(id).ok_or_else(|| AppError::not_found("实体不存在"))?;
                    match e.geometry() {
                        EntityGeometry::Line(l) => dirs.push((l.end.x - l.start.x, l.end.y - l.start.y)),
                        other => return Err(AppError::unsupported(format!("measure angle 仅支持直线（当前为 {}）", geometry_type_name(other)))),
                    }
                }
                let lu = (dirs[0].0.powi(2) + dirs[0].1.powi(2)).sqrt();
                let lw = (dirs[1].0.powi(2) + dirs[1].1.powi(2)).sqrt();
                let cos = ((dirs[0].0 * dirs[1].0 + dirs[0].1 * dirs[1].1) / (lu * lw)).clamp(-1.0, 1.0);
                let mut deg = cos.acos().to_degrees();
                if deg > 90.0 + 1e-9 {
                    deg = 180.0 - deg;
                }
                return Ok(CmdOut { command: "query.measure.angle".into(), data: json!({"angle": deg, "unit": "deg", "acute": true}), dirty: false });
            }
            Err(AppError::bad_arg("measure angle 需要 --vertex/--p1/--p2 或 --targets l1,l2"))
        }),
        MeasureCmd::Area { file, targets, points } => with_ro(file, cached, forced_path, |f, _| {
            if let Some(pts_s) = points {
                let pts = parse_points(pts_s)?;
                if pts.len() < 3 {
                    return Err(AppError::bad_arg("多边形至少需要 3 个点"));
                }
                let xy: Vec<(f64, f64)> = pts.iter().map(|p| (p[0], p[1])).collect();
                return Ok(CmdOut { command: "query.measure.area".into(), data: json!({"area": polygon_area(&xy), "vertices": pts.len()}), dirty: false });
            }
            let Some(ts) = targets else {
                return Err(AppError::bad_arg("measure area 需要 --targets T 或 --points \"X,Y ...\""));
            };
            let tokens: Vec<String> = ts.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
            let mut total = 0.0;
            let mut details = Vec::new();
            for t in &tokens {
                let (a, d) = polyline_area_from_tess(f, t)?;
                total += a;
                details.push(d);
            }
            Ok(CmdOut { command: "query.measure.area".into(), data: json!({"area": total, "targets": details}), dirty: false })
        }),
        MeasureCmd::Radius { file, target } => with_ro(file, cached, forced_path, |f, _| {
            let id = f.resolve(target)?;
            let e = f.doc.get_entity(&id).ok_or_else(|| AppError::not_found(format!("实体不存在: {target}")))?;
            let r = match e.geometry() {
                EntityGeometry::Circle(c) => c.radius,
                EntityGeometry::Arc(a) => a.radius,
                other => return Err(AppError::unsupported(format!("radius 仅支持 circle / arc（当前为 {}）", geometry_type_name(other)))),
            };
            Ok(CmdOut { command: "query.measure.radius".into(), data: json!({"radius": r, "diameter": r * 2.0, "alias": f.alias_for(&id)}), dirty: false })
        }),
        MeasureCmd::Perimeter { file, target } => with_ro(file, cached, forced_path, |f, _| {
            let id = f.resolve(target)?;
            let e = f.doc.get_entity(&id).ok_or_else(|| AppError::not_found(format!("实体不存在: {target}")))?;
            // 用细分的折线长度统一计算（圆/椭圆/样条/文字均可用），多段线按闭合标志闭合
            let (len, kind, closed) = match e.geometry() {
                EntityGeometry::Polyline(p) => {
                    let pts: Vec<Point> = p.vertices.iter().map(|v| Point::new2d(v.x, v.y)).collect();
                    (polyline_length(&pts, p.is_closed), "polyline", p.is_closed)
                }
                EntityGeometry::Line(l) => (((l.end.x - l.start.x).powi(2) + (l.end.y - l.start.y).powi(2)).sqrt(), "line", false),
                EntityGeometry::Circle(_) => {
                    let sum: f64 = entity_polylines_in(&f.doc, e).iter().map(|(pts, _)| polyline_length(pts, false)).sum();
                    (sum, "circle", true)
                }
                EntityGeometry::Arc(_) => {
                    let sum: f64 = entity_polylines_in(&f.doc, e).iter().map(|(pts, _)| polyline_length(pts, false)).sum();
                    (sum, "arc", false)
                }
                EntityGeometry::Ellipse(_) => {
                    let sum: f64 = entity_polylines_in(&f.doc, e).iter().map(|(pts, _)| polyline_length(pts, false)).sum();
                    (sum, "ellipse", true)
                }
                _ => {
                    let sum: f64 = entity_polylines_in(&f.doc, e).iter().map(|(pts, closed)| polyline_length(pts, *closed)).sum();
                    (sum, geometry_type_name(e.geometry()), false)
                }
            };
            Ok(CmdOut {
                command: "query.measure.perimeter".into(),
                data: json!({"perimeter": len, "length": len, "alias": f.alias_for(&id), "entity_type": kind, "closed": closed}),
                dirty: false,
            })
        }),
    }
}

// ============================================================================
// doctor
// ============================================================================

pub fn doctor_data() -> Value {
    json!({
        "name": "cadrs",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "features": {
            "cli": cfg!(feature = "cli"),
            "ffi": cfg!(feature = "ffi"),
            "boolean": cfg!(feature = "boolean"),
            "nurbs": cfg!(feature = "nurbs"),
            "constraint": cfg!(feature = "constraint"),
            "gpu": cfg!(feature = "gpu"),
        },
        "ops": cadrs::app::op_names().len(),
        "formats": {
            "read": ["cadr", "json", "dxf", "svg"],
            "write": ["cadr", "json", "dxf", "svg", "png", "jpg", "jpeg", "webp", "bmp"],
            "render": ["png", "jpg", "jpeg", "webp", "bmp", "svg"],
        },
        "binary": std::env::current_exe().ok().map(|p| p.display().to_string()),
        "ok": true,
    })
}

/// 保留：让 `LayerVisibility` 的导入不告警（图层可见性名称在 layer.list 输出中由 app 层处理）。
#[allow(dead_code)]
fn _vis_name(v: LayerVisibility) -> &'static str {
    match v {
        LayerVisibility::Visible => "visible",
        LayerVisibility::Hidden => "hidden",
        LayerVisibility::Frozen => "frozen",
        LayerVisibility::Locked => "locked",
    }
}

/// 保留：供 shell 中 `exec_cmd` 引用（避免未使用导入告警）。
#[allow(dead_code)]
fn _reexport_use(c: &cadrs::app::CliState) -> usize {
    let _ = c;
    let _ = exec_cmd;
    std::mem::size_of::<CommandPlaceholder>()
}

#[allow(dead_code)]
struct CommandPlaceholder;