//! 显示列表（`render::frame`）与位图/矢量出口的库级集成测试。
//!
//! 通过 `cadrs::app::exec_single` 用 op 构造真实图纸，再直接调用 `build_frame`、
//! `Frame::to_json / to_svg / to_raster` 与 `rasterize_frame`，验证应用使用显示列表时
//! 拿到的内容、叠加层语义与各出口的一致性。

use cadrs::app::{exec_single, DrawingFile};
use cadrs::data_structure::Units;
use cadrs::io::raster::{rasterize_frame, RasterFormat, RasterOptions};
use cadrs::render::frame::{
    build_frame, Frame, FrameOptions, MarkerKind, Primitive, PrimitiveRole, SnapMarker, GRIP_COLOR, SELECTION_COLOR, SNAP_COLOR,
};
use cadrs::render::viewport::{ViewRect, Viewport};
use serde_json::{json, Value};

fn doc() -> DrawingFile {
    DrawingFile::new("frame-test".to_string(), Units::Millimeters)
}

fn op(f: &mut DrawingFile, v: Value) -> Value {
    exec_single(f, &v).unwrap_or_else(|e| panic!("op 失败 {v}: {e}"))
}

/// 世界矩形 (-10,-10)..(110,60) 映射到 240×140 像素的帧选项。
fn opts_rect(w: u32, h: u32, x0: f64, y0: f64, x1: f64, y1: f64) -> FrameOptions {
    let mut o = FrameOptions::new(w, h);
    let mut vp = Viewport::new();
    vp.view_rect = ViewRect::new(x0, y0, x1, y1);
    o.viewport = vp;
    o
}

fn strokes(frame: &Frame) -> Vec<&Primitive> {
    frame.primitives.iter().filter(|p| matches!(p, Primitive::Stroke { .. })).collect()
}

fn role_strokes(frame: &Frame, role: PrimitiveRole) -> Vec<&Primitive> {
    frame
        .primitives
        .iter()
        .filter(|p| matches!(p, Primitive::Stroke { role: r, .. } if *r == role))
        .collect()
}

fn fills(frame: &Frame) -> Vec<&Primitive> {
    frame.primitives.iter().filter(|p| matches!(p, Primitive::Fill { .. })).collect()
}

fn markers(frame: &Frame) -> Vec<&Primitive> {
    frame.primitives.iter().filter(|p| matches!(p, Primitive::Marker { .. })).collect()
}

// ============================================================================
// 基本帧语义
// ============================================================================

#[test]
fn empty_document_produces_empty_frame() {
    let d = doc();
    let frame = build_frame(&d.doc, &FrameOptions::new(320, 200));
    assert_eq!(frame.width, 320);
    assert_eq!(frame.height, 200);
    assert_eq!(frame.viewport.size, (320.0, 200.0), "帧构建时视口尺寸同步为像素尺寸");
    assert!(frame.bbox_world.is_none());
    assert_eq!(frame.background, Some((255, 255, 255)));
    assert!(frame.primitives.is_empty());
    assert_eq!(frame.counts(), (0, 0, 0));
}

#[test]
fn line_becomes_screen_space_stroke() {
    let mut d = doc();
    let r = op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[100,50],"as":"l1"}));
    let id = d.resolve("l1").unwrap();
    let frame = build_frame(&d.doc, &opts_rect(240, 140, -10.0, -10.0, 110.0, 60.0));
    let s = strokes(&frame);
    assert_eq!(s.len(), 1);
    match s[0] {
        Primitive::Stroke { points, closed, layer, entity, role, .. } => {
            assert!(!closed);
            assert_eq!(points.len(), 2);
            // 端点映射到屏幕内，且屏幕 y 向下：世界 y 大的点在屏幕上更靠上（y 更小）
            for p in points {
                assert!(p[0] >= -1e-6 && p[0] <= 240.0 + 1e-6, "屏幕 x 越界: {p:?}");
                assert!(p[1] >= -1e-6 && p[1] <= 140.0 + 1e-6, "屏幕 y 越界: {p:?}");
            }
            assert!(points[0][0] < points[1][0]);
            assert!(points[0][1] > points[1][1], "世界 y 向上 → 屏幕 y 向下");
            assert_eq!(layer.as_deref(), Some("ModelSpace"));
            assert_eq!(entity, &Some(id.clone()));
            assert_eq!(*role, PrimitiveRole::Geometry);
        }
        _ => unreachable!(),
    }
    // 与视口换算严格一致
    let (ex0, ey0) = frame.viewport.world_to_screen(0.0, 0.0);
    match s[0] {
        Primitive::Stroke { points, .. } => {
            assert!((points[0][0] - ex0).abs() < 1e-9 && (points[0][1] - ey0).abs() < 1e-9);
        }
        _ => unreachable!(),
    }
    let _ = r;
    let (min, max) = frame.bbox_world.expect("bbox");
    assert!((min.x - 0.0).abs() < 1e-9 && (min.y - 0.0).abs() < 1e-9);
    assert!((max.x - 100.0).abs() < 1e-9 && (max.y - 50.0).abs() < 1e-9);
}

#[test]
fn circle_and_arc_become_closed_or_open_strokes() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.circle","center":[50,25],"radius":20,"as":"c1"}));
    op(&mut d, json!({"op":"draw.arc","center":[50,25],"radius":10,"start":0,"end":90,"as":"a1"}));
    let frame = build_frame(&d.doc, &opts_rect(300, 200, 0.0, 0.0, 100.0, 60.0));
    let s = strokes(&frame);
    assert_eq!(s.len(), 2);
    let mut closed_count = 0;
    for p in &s {
        if let Primitive::Stroke { points, closed, .. } = p {
            assert!(points.len() >= 8, "曲线应细分为足够多的屏幕点: {}", points.len());
            for q in points {
                assert!(q[0].is_finite() && q[1].is_finite());
                assert!(q[0] >= -1.0 && q[0] <= 301.0 && q[1] >= -1.0 && q[1] <= 201.0, "越界 {q:?}");
            }
            if *closed {
                closed_count += 1;
            }
        }
    }
    assert_eq!(closed_count, 1, "圆闭合、圆弧不闭合");
}

#[test]
fn point_entity_renders_as_visible_dot() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.point","at":[50,30],"as":"p1"}));
    let frame = build_frame(&d.doc, &opts_rect(200, 120, 0.0, 0.0, 100.0, 60.0));
    assert!(strokes(&frame).is_empty(), "点不用 stroke 表达");
    let f = fills(&frame);
    assert_eq!(f.len(), 1, "点应输出一个可见的实心菱点");
    if let Primitive::Fill { polygon, .. } = f[0] {
        assert_eq!(polygon.len(), 4);
        let (ex, ey) = frame.viewport.world_to_screen(50.0, 30.0);
        let cx = polygon.iter().map(|p| p[0]).sum::<f64>() / 4.0;
        let cy = polygon.iter().map(|p| p[1]).sum::<f64>() / 4.0;
        assert!((cx - ex).abs() < 1e-6 && (cy - ey).abs() < 1e-6);
        // 半径约 2.2px：不会退化成不可见
        let span = polygon.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - polygon.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!(span >= 4.0, "点直径应约 4.4px: {span}");
    }
}

#[test]
fn text_entity_is_tessellated_to_polylines() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.text","at":[10,10],"text":"AB","height":10,"as":"t1"}));
    let frame = build_frame(&d.doc, &opts_rect(400, 200, 0.0, 0.0, 80.0, 40.0));
    let s = strokes(&frame);
    assert!(!s.is_empty(), "文字应被细分为笔划折线");
    let mut points = 0usize;
    for p in &s {
        if let Primitive::Stroke { points: pts, .. } = p {
            points += pts.len();
        }
    }
    assert!(points >= 8, "两个字符至少有若干折线顶点: {points}");
}

#[test]
fn solid_produces_fill_primitive_with_entity_color() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.solid","points":[[0,0],[20,0],[20,10],[0,10]],"color":"#00aa00","as":"s1"}));
    let frame = build_frame(&d.doc, &opts_rect(220, 140, -5.0, -5.0, 25.0, 15.0));
    let f = fills(&frame);
    assert_eq!(f.len(), 1);
    match f[0] {
        Primitive::Fill { polygon, color, layer, .. } => {
            assert_eq!(*color, [0, 170, 0], "实体真彩色优先于图层色");
            assert_eq!(polygon.len(), 4);
            assert_eq!(layer.as_deref(), Some("ModelSpace"));
        }
        _ => unreachable!(),
    }
    // 实心体在显示列表中只输出填充图元（不做描边）
    assert!(strokes(&frame).is_empty());
}

// ============================================================================
// 颜色 / 图层过滤
// ============================================================================

#[test]
fn layer_color_and_entity_override() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"WALL","color":"#3366cc"}));
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"layer":"WALL","as":"l1"}));
    op(&mut d, json!({"op":"draw.line","from":[0,5],"to":[10,5],"layer":"WALL","as":"l2"}));
    op(&mut d, json!({"op":"edit.set","targets":["l2"],"color":"#ff0000"}));

    let opts = opts_rect(200, 100, -1.0, -1.0, 11.0, 6.0);
    let frame = build_frame(&d.doc, &opts);
    let mut colors = Vec::new();
    for p in strokes(&frame) {
        if let Primitive::Stroke { color, .. } = p {
            colors.push(*color);
        }
    }
    assert_eq!(colors.len(), 2);
    assert!(colors.contains(&[0x33, 0x66, 0xcc]), "l1 继承图层色: {colors:?}");
    assert!(colors.contains(&[255, 0, 0]), "l2 的实体真彩色覆盖图层色: {colors:?}");
}

#[test]
fn color_by_layer_off_uses_contrast_ink() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"WALL","color":"#3366cc"}));
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"layer":"WALL","as":"l1"}));

    let mut light = opts_rect(120, 80, -1.0, -1.0, 11.0, 2.0);
    light.color_by_layer = false;
    light.background = Some((255, 255, 255));
    let lf = build_frame(&d.doc, &light);
    let light_ink = match strokes(&lf)[0] {
        Primitive::Stroke { color, .. } => *color,
        _ => unreachable!(),
    };
    assert_ne!(light_ink, [0x33, 0x66, 0xcc], "关闭图层着色后不应使用图层色");

    let mut dark = light.clone();
    dark.background = Some((18, 24, 32));
    let df = build_frame(&d.doc, &dark);
    let dark_ink = match strokes(&df)[0] {
        Primitive::Stroke { color, .. } => *color,
        _ => unreachable!(),
    };
    assert_eq!(df.background, Some((18, 24, 32)));
    let sum_light: u16 = light_ink.iter().map(|c| *c as u16).sum();
    let sum_dark: u16 = dark_ink.iter().map(|c| *c as u16).sum();
    assert!(sum_light < 200, "浅底应使用深色墨: {light_ink:?}");
    assert!(sum_dark > 500, "深底应使用浅色墨: {dark_ink:?}");
}

#[test]
fn hidden_layer_excluded_and_filter_is_whitelist() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"A"}));
    op(&mut d, json!({"op":"layer.add","name":"B"}));
    op(&mut d, json!({"op":"layer.add","name":"H"}));
    op(&mut d, json!({"op":"layer.set","name":"H","visible":false}));
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"layer":"A","as":"a"}));
    op(&mut d, json!({"op":"draw.line","from":[0,1],"to":[10,1],"layer":"B","as":"b"}));
    op(&mut d, json!({"op":"draw.line","from":[0,2],"to":[10,2],"layer":"H","as":"h"}));

    let base = opts_rect(200, 100, -1.0, -1.0, 11.0, 3.0);
    let all = build_frame(&d.doc, &base);
    assert_eq!(strokes(&all).len(), 2, "隐藏图层 H 不参与显示，A/B 各一条");

    let mut only_a = base.clone();
    only_a.layer_filter = Some(vec!["A".into()]);
    let fa = build_frame(&d.doc, &only_a);
    assert_eq!(strokes(&fa).len(), 1);
    match strokes(&fa)[0] {
        Primitive::Stroke { layer, .. } => assert_eq!(layer.as_deref(), Some("A")),
        _ => unreachable!(),
    }

    let mut only_h = base.clone();
    only_h.layer_filter = Some(vec!["H".into()]);
    assert!(strokes(&build_frame(&d.doc, &only_h)).is_empty(), "白名单不能绕过隐藏图层");

    let mut none = base;
    none.layer_filter = Some(vec!["NoSuchLayer".into()]);
    assert!(strokes(&build_frame(&d.doc, &none)).is_empty());
}

// ============================================================================
// 叠加层：栅格 / 坐标轴 / 选中 / 夹点 / 捕捉
// ============================================================================

#[test]
fn grid_and_axes_are_lower_layers() {
    let d = doc();
    let mut o = opts_rect(400, 300, -50.0, -50.0, 50.0, 50.0);
    o.show_grid = true;
    o.grid_step = 25.0;
    let frame = build_frame(&d.doc, &o);
    let grid = role_strokes(&frame, PrimitiveRole::Grid);
    let axis = role_strokes(&frame, PrimitiveRole::Axis);
    assert!(!grid.is_empty(), "应输出栅格线");
    assert_eq!(axis.len(), 2, "x=0 与 y=0 两条坐标轴");
    // 栅格、坐标轴排在所有图元最前
    assert!(matches!(frame.primitives.first(), Some(Primitive::Stroke { role: PrimitiveRole::Grid, .. })));
    // 关了栅格就没有这些叠加层
    let plain = build_frame(&d.doc, &opts_rect(400, 300, -50.0, -50.0, 50.0, 50.0));
    assert!(role_strokes(&plain, PrimitiveRole::Grid).is_empty());
    assert!(role_strokes(&plain, PrimitiveRole::Axis).is_empty());
}

#[test]
fn selection_highlight_and_grips() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,10],"as":"l1"}));
    op(&mut d, json!({"op":"draw.circle","center":[5,5],"radius":2,"as":"c1"}));
    let line_id = d.resolve("l1").unwrap();
    let circle_id = d.resolve("c1").unwrap();

    let mut o = opts_rect(240, 160, -2.0, -2.0, 12.0, 12.0);
    o.selection = vec![line_id.clone()];
    o.grips = true;
    let frame = build_frame(&d.doc, &o);

    let sel = role_strokes(&frame, PrimitiveRole::Selection);
    assert_eq!(sel.len(), 1, "仅选中的直线有高亮描边");
    match sel[0] {
        Primitive::Stroke { color, entity, role, .. } => {
            assert_eq!(*color, SELECTION_COLOR);
            assert_eq!(entity, &Some(line_id.clone()));
            assert_eq!(*role, PrimitiveRole::Selection);
        }
        _ => unreachable!(),
    }
    // 几何描边仍然保留：直线 1 + 圆 1
    assert_eq!(role_strokes(&frame, PrimitiveRole::Geometry).len(), 2);

    let grip_markers = markers(&frame);
    assert!(grip_markers.len() >= 2, "直线至少有 2 个夹点: {}", grip_markers.len());
    for m in &grip_markers {
        if let Primitive::Marker { kind, entity, .. } = m {
            assert_eq!(*kind, MarkerKind::Grip);
            assert_eq!(entity, &Some(line_id.clone()), "夹点只属于选中实体");
        }
    }
    // 夹点位置与直线端点屏幕坐标一致
    let (x0, y0) = frame.viewport.world_to_screen(0.0, 0.0);
    assert!(
        grip_markers.iter().any(|m| matches!(m, Primitive::Marker { at, .. } if (at[0] - x0).abs() < 1e-6 && (at[1] - y0).abs() < 1e-6)),
        "应有位于 (0,0) 端点的夹点"
    );

    // 不选 c1 → 无 c1 高亮
    assert!(!sel.iter().any(|p| matches!(p, Primitive::Stroke { entity, .. } if entity == &Some(circle_id.clone()))));
    // 关掉 grips 后没有 Marker
    o.grips = false;
    assert!(markers(&build_frame(&d.doc, &o)).is_empty());
}

#[test]
fn snap_marker_uses_supplied_world_point_and_kind() {
    let d = doc();
    let mut o = opts_rect(200, 120, 0.0, 0.0, 100.0, 60.0);
    o.snap_marker = Some(SnapMarker::new(25.0, 15.0, MarkerKind::SnapMidpoint));
    let frame = build_frame(&d.doc, &o);
    let m = markers(&frame);
    assert_eq!(m.len(), 1);
    if let Primitive::Marker { at, kind, entity } = m[0] {
        let (ex, ey) = frame.viewport.world_to_screen(25.0, 15.0);
        assert!((at[0] - ex).abs() < 1e-9 && (at[1] - ey).abs() < 1e-9);
        assert_eq!(*kind, MarkerKind::SnapMidpoint);
        assert!(entity.is_none());
    }
}

// ============================================================================
// 块参照展开
// ============================================================================

#[test]
fn block_reference_is_expanded_in_frame() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.circle","center":[0,0],"radius":5,"as":"c0"}));
    op(&mut d, json!({"op":"block.define","name":"BOLT","targets":["c0"],"base":[0,0]}));
    op(&mut d, json!({"op":"block.insert","name":"BOLT","at":[100,100],"scale":2,"as":"b1"}));

    // 视图正好框住 100±10 → 块内圆半径 5×2=10 应贴满视口
    let mut o = opts_rect(200, 200, 90.0, 90.0, 110.0, 110.0);
    let frame = build_frame(&d.doc, &o);
    let s = strokes(&frame);
    assert_eq!(s.len(), 1, "块参照展开后只有圆的描边（定义里的原实体不再直接出现在模型空间）");
    if let Primitive::Stroke { points, .. } = s[0] {
        for p in points {
            assert!(p[0] >= -0.5 && p[0] <= 200.5 && p[1] >= -0.5 && p[1] <= 200.5, "展开后的圆应落在视口内: {p:?}");
        }
    }
    let (min, max) = frame.bbox_world.expect("bbox");
    assert!((min.x - 90.0).abs() < 1e-6 && (max.x - 110.0).abs() < 1e-6, "包围盒按缩放展开: {min:?}..{max:?}");
    assert!(o.selection.is_empty());
    o.selection = vec![d.resolve("b1").unwrap()];
    let sf = build_frame(&d.doc, &o);
    assert_eq!(role_strokes(&sf, PrimitiveRole::Selection).len(), 1, "选中块参照也能高亮");
}

// ============================================================================
// JSON / SVG / 位图出口
// ============================================================================

#[test]
fn frame_json_roundtrip_and_camel_case_tags() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
    op(&mut d, json!({"op":"draw.point","at":[5,5],"as":"p1"}));
    let mut o = opts_rect(160, 100, -1.0, -1.0, 11.0, 6.0);
    o.selection = vec![d.resolve("l1").unwrap()];
    o.grips = true;
    o.snap_marker = Some(SnapMarker::new(10.0, 0.0, MarkerKind::SnapEndpoint));
    let frame = build_frame(&d.doc, &o);

    let v: Value = serde_json::from_str(&frame.to_json()).unwrap();
    assert_eq!(v["width"], 160);
    assert_eq!(v["height"], 100);
    let prims = v["primitives"].as_array().unwrap();
    assert!(prims.iter().any(|p| p["type"] == "stroke" && p["role"] == "geometry"));
    assert!(prims.iter().any(|p| p["type"] == "stroke" && p["role"] == "selection"));
    assert!(prims.iter().any(|p| p["type"] == "fill"), "点实体 → fill 菱点");
    assert!(prims.iter().any(|p| p["type"] == "marker" && p["kind"] == "grip"));
    assert!(prims.iter().any(|p| p["type"] == "marker" && p["kind"] == "snapEndpoint"));
    // role 为 camelCase
    assert!(role_strokes(&frame, PrimitiveRole::Selection).len() == 1);

    // pretty 输出是合法 JSON 且语义相同
    let pretty = frame.to_json_pretty();
    assert!(pretty.contains('\n'));
    let pv: Value = serde_json::from_str(&pretty).unwrap();
    assert_eq!(pv, v);

    // 反序列化回来与原 Frame 完全相等
    let back: Frame = serde_json::from_str(&frame.to_json()).unwrap();
    assert_eq!(back, frame);

    // counts 与遍历一致
    let (s, f, m) = frame.counts();
    assert_eq!(s, strokes(&frame).len());
    assert_eq!(f, fills(&frame).len());
    assert_eq!(m, markers(&frame).len());
}

#[test]
fn marker_kind_serde_names_are_camel_case() {
    let cases = [
        (MarkerKind::Grip, "\"grip\""),
        (MarkerKind::PickBox, "\"pickBox\""),
        (MarkerKind::SnapEndpoint, "\"snapEndpoint\""),
        (MarkerKind::SnapMidpoint, "\"snapMidpoint\""),
        (MarkerKind::SnapCenter, "\"snapCenter\""),
        (MarkerKind::SnapNode, "\"snapNode\""),
        (MarkerKind::SnapQuadrant, "\"snapQuadrant\""),
        (MarkerKind::SnapIntersection, "\"snapIntersection\""),
        (MarkerKind::SnapPerpendicular, "\"snapPerpendicular\""),
        (MarkerKind::SnapTangent, "\"snapTangent\""),
        (MarkerKind::SnapNearest, "\"snapNearest\""),
        (MarkerKind::SnapExtension, "\"snapExtension\""),
    ];
    for (kind, expected) in cases {
        assert_eq!(serde_json::to_string(&kind).unwrap(), expected);
        let back: MarkerKind = serde_json::from_str(expected).unwrap();
        assert_eq!(back, kind);
    }
}

#[test]
fn frame_to_svg_contains_vector_output_and_background() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"WALL","color":"#3366cc"}));
    op(&mut d, json!({"op":"draw.rect","from":[0,0],"to":[100,60],"layer":"WALL","as":"r1"}));
    op(&mut d, json!({"op":"draw.solid","points":[[10,10],[20,10],[20,20],[10,20]],"color":"#00aa00"}));
    op(&mut d, json!({"op":"draw.point","at":[50,30],"as":"p1"}));

    let frame = build_frame(&d.doc, &opts_rect(400, 300, -5.0, -5.0, 105.0, 65.0));
    let svg = frame.to_svg();
    assert!(svg.starts_with("<svg"), "{}", &svg[..svg.len().min(80)]);
    assert!(svg.contains("width=\"400\"") && svg.contains("height=\"300\""));
    assert!(svg.to_lowercase().contains("#3366cc"), "矩形使用图层色");
    assert!(svg.to_lowercase().contains("#00aa00"), "实心体使用实体色");
    assert!(svg.contains("<polyline") || svg.contains("<path") || svg.contains("<polygon"));
    assert!(svg.contains("</svg>"));

    // 深色背景反映在 SVG 背景矩形里
    let mut o = opts_rect(200, 100, -5.0, -5.0, 105.0, 65.0);
    o.background = Some((16, 24, 32));
    let dark_svg = build_frame(&d.doc, &o).to_svg();
    assert!(dark_svg.to_lowercase().contains("#101820"), "背景色 #101820 应写入 SVG");
}

#[test]
fn frame_to_raster_all_formats_and_rasterize_frame() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[100,60],"as":"l1"}));
    let mut o = opts_rect(180, 120, -10.0, -10.0, 110.0, 70.0);
    o.background = Some((255, 255, 255));
    let frame = build_frame(&d.doc, &o);

    let base = || RasterOptions {
        format: RasterFormat::Png,
        width: 0,
        height: 0,
        background: None,
        padding_px: 0,
        line_width: 1.0,
        supersample: 1,
        color_by_layer: true,
    };

    // PNG：魔数 + IHDR 尺寸 = frame 尺寸
    let png = frame.to_raster(&base()).expect("png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert_eq!((w, h), (180, 120));

    // 显式指定输出像素尺寸（与 frame 不同）
    let mut sized = base();
    sized.width = 90;
    sized.height = 60;
    let small = frame.to_raster(&sized).expect("small png");
    let sw = u32::from_be_bytes([small[16], small[17], small[18], small[19]]);
    let sh = u32::from_be_bytes([small[20], small[21], small[22], small[23]]);
    assert_eq!((sw, sh), (90, 60));

    // 其它格式魔数
    for (fmt, magic) in [
        (RasterFormat::Bmp, b"BM".to_vec()),
        (RasterFormat::Jpeg, vec![0xFF, 0xD8]),
        (RasterFormat::WebP, b"RIFF".to_vec()),
    ] {
        let mut ro = base();
        ro.format = fmt;
        let bytes = frame.to_raster(&ro).unwrap_or_else(|e| panic!("{fmt:?}: {e}"));
        assert!(bytes.starts_with(&magic), "{fmt:?} 魔数不符: {:?}", &bytes[..4.min(bytes.len())]);
        assert!(!bytes.is_empty());
    }

    // rasterize_frame 独立入口与 to_raster 等价；extension/from_extension 互逆
    let bytes = rasterize_frame(&frame, &base()).expect("rasterize_frame");
    assert!(bytes.starts_with(b"\x89PNG"));
    for fmt in [RasterFormat::Png, RasterFormat::Bmp, RasterFormat::Jpeg, RasterFormat::WebP] {
        let ext = fmt.extension();
        assert_eq!(RasterFormat::from_extension(ext), Some(fmt));
    }
    assert!(RasterFormat::from_extension("jpeg").is_some(), "jpeg 别名");
    assert!(RasterFormat::from_extension("tiff").is_none());
    // 无背景色的帧也能出图（默认白底）
    let mut no_bg = o.clone();
    no_bg.background = None;
    let nb = build_frame(&d.doc, &no_bg);
    assert_eq!(nb.background, None);
    assert!(nb.to_raster(&RasterOptions { background: None, ..base() }).is_ok());
}

#[test]
fn linetype_dash_from_layer_and_entity_override() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"CENTERL","color":"#cc0000","linetype":"CENTER"}));
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[100,0],"layer":"CENTERL","as":"l_layer"}));
    op(&mut d, json!({"op":"draw.line","from":[0,10],"to":[100,10],"linetype":"HIDDEN","as":"l_hidden"}));
    op(&mut d, json!({"op":"draw.line","from":[0,20],"to":[100,20],"layer":"CENTERL","linetype":"CONTINUOUS","as":"l_cont"}));
    op(&mut d, json!({"op":"draw.line","from":[0,40],"to":[100,40],"layer":"CENTERL","linetype":"BYLAYER","as":"l_bylayer"}));
    op(&mut d, json!({"op":"draw.text","at":[0,50],"text":"NOTE","height":8,"layer":"CENTERL","as":"t_dash"}));
    op(&mut d, json!({"op":"draw.rect","from":[0,0],"to":[20,5],"linetype":"DASHED","as":"rect"}));
    let frame = build_frame(&d.doc, &opts_rect(240, 160, -10.0, -10.0, 110.0, 70.0));

    let dash_of = |alias: &str| -> Option<Vec<f64>> {
        let id = d.resolve(alias).unwrap();
        strokes(&frame).into_iter().find_map(|p| match p {
            Primitive::Stroke { entity, dash, .. } if entity.as_ref() == Some(&id) => dash.clone(),
            _ => None,
        })
    };
    // 实体 linetype 覆盖图层；线宽 0.25mm → 1px，节距不放大
    assert_eq!(dash_of("l_layer"), Some(vec![16.0, 4.0, 3.0, 4.0]));
    assert_eq!(dash_of("l_hidden"), Some(vec![4.0, 4.0]));
    assert_eq!(dash_of("l_cont"), None, "CONTINUOUS 覆盖图层线型为实线");
    assert_eq!(dash_of("l_bylayer"), Some(vec![16.0, 4.0, 3.0, 4.0]));
    assert_eq!(dash_of("rect"), Some(vec![8.0, 4.0]));
    // 文字不应用虚线（即使所在图层线型为 CENTER）
    let text_id = d.resolve("t_dash").unwrap();
    let text_strokes: Vec<_> = strokes(&frame)
        .into_iter()
        .filter(|p| matches!(p, Primitive::Stroke { entity, .. } if entity.as_ref() == Some(&text_id)))
        .collect();
    assert!(!text_strokes.is_empty());
    for s in text_strokes {
        assert!(matches!(s, Primitive::Stroke { dash: None, .. }), "文字笔画不应带虚线");
    }

    let svg = frame.to_svg();
    assert!(svg.contains("stroke-dasharray=\"16.00 4.00 3.00 4.00\""), "SVG 应写入点划线节距");
    assert!(svg.contains("stroke-dasharray=\"4.00 4.00\""), "SVG 应写入虚线节距");
}

#[test]
fn hatch_patterns_render_as_clipped_strokes() {
    let mut d = doc();
    op(&mut d, json!({"op":"layer.add","name":"HATCH","color":"#64748b","line_weight":0.25}));
    // 图案填充（ANSI31）与实心填充使用同一边界
    op(&mut d, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],"pattern":"ANSI31","scale":4.0,"layer":"HATCH","as":"h_pat"}));
    op(&mut d, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],"pattern":"GRID","scale":4.0,"layer":"HATCH","as":"h_grid"}));
    op(&mut d, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],"pattern":"SOLID","color":"#112233","layer":"HATCH","as":"h_solid"}));
    let frame = build_frame(&d.doc, &opts_rect(240, 160, -10.0, -10.0, 110.0, 70.0));

    let id_pat = d.resolve("h_pat").unwrap();
    let id_grid = d.resolve("h_grid").unwrap();
    let id_solid = d.resolve("h_solid").unwrap();

    // 非实心填充不产生 Fill，而是裁剪后的图案线段（每段 2 个点，且都落在边界内）
    let pat_strokes: Vec<_> = strokes(&frame)
        .into_iter()
        .filter(|p| matches!(p, Primitive::Stroke { entity, .. } if entity.as_ref() == Some(&id_pat)))
        .collect();
    assert!(pat_strokes.len() >= 8, "ANSI31 应生成多条斜线，实际 {}", pat_strokes.len());
    // 边界屏幕矩形（容差 0.01px）
    let vp = frame.viewport;
    let p0 = vp.world_to_screen(0.0, 0.0);
    let p1 = vp.world_to_screen(100.0, 60.0);
    let (xmin, xmax) = (p0.0.min(p1.0), p0.0.max(p1.0));
    let (ymin, ymax) = (p0.1.min(p1.1), p0.1.max(p1.1));
    for s in &pat_strokes {
        match s {
            Primitive::Stroke { points, closed, dash, width_px, .. } => {
                assert_eq!(points.len(), 2);
                assert!(!closed);
                assert!(dash.is_none(), "图案线为实线");
                assert!(*width_px <= 1.5);
                for p in points {
                    assert!(p[0] >= xmin - 0.01 && p[0] <= xmax + 0.01, "x 越界 {p:?} in [{xmin},{xmax}]");
                    assert!(p[1] >= ymin - 0.01 && p[1] <= ymax + 0.01, "y 越界 {p:?} in [{ymin},{ymax}]");
                }
            }
            _ => unreachable!(),
        }
    }
    let grid_strokes: Vec<_> = strokes(&frame)
        .into_iter()
        .filter(|p| matches!(p, Primitive::Stroke { entity, .. } if entity.as_ref() == Some(&id_grid)))
        .collect();
    assert!(grid_strokes.len() >= 6, "GRID 应生成横竖两族图案线，实际 {}", grid_strokes.len());
    let (mut has_h, mut has_v) = (false, false);
    for s in &grid_strokes {
        if let Primitive::Stroke { points, .. } = s {
            let dx = (points[1][0] - points[0][0]).abs();
            let dy = (points[1][1] - points[0][1]).abs();
            if dx > dy * 10.0 {
                has_h = true;
            }
            if dy > dx * 10.0 {
                has_v = true;
            }
        }
    }
    assert!(has_h && has_v, "GRID 应同时包含水平线与竖直线 (h={has_h}, v={has_v})");
    assert!(
        !fills(&frame).iter().any(|p| matches!(p, Primitive::Fill { entity, .. } if entity.as_ref() == Some(&id_pat))),
        "图案填充不产生实心 Fill"
    );

    // 实心填充：1 个 Fill，无描边
    let solid_fills: Vec<_> = fills(&frame)
        .into_iter()
        .filter(|p| matches!(p, Primitive::Fill { entity, .. } if entity.as_ref() == Some(&id_solid)))
        .collect();
    assert_eq!(solid_fills.len(), 1);
    match solid_fills[0] {
        Primitive::Fill { color, holes, .. } => {
            assert_eq!(*color, [0x11, 0x22, 0x33]);
            assert!(holes.is_empty());
        }
        _ => unreachable!(),
    }
    assert!(!strokes(&frame).iter().any(|p| matches!(p, Primitive::Stroke { entity, .. } if entity.as_ref() == Some(&id_solid))));

    // 未知图案名回退为 45° 斜线而不是静默消失
    op(&mut d, json!({"op":"draw.hatch","boundary":[[0,0],[40,0],[40,20],[0,20]],"pattern":"MY_CUSTOM","scale":5.0,"as":"h_unknown"}));
    let id_unknown = d.resolve("h_unknown").unwrap();
    let frame2 = build_frame(&d.doc, &opts_rect(240, 160, -10.0, -10.0, 110.0, 70.0));
    assert!(
        strokes(&frame2).iter().any(|p| matches!(p, Primitive::Stroke { entity, .. } if entity.as_ref() == Some(&id_unknown))),
        "未知图案应回退为斜线"
    );

    let svg = frame.to_svg();
    assert!(svg.matches("<polyline").count() > 10, "SVG 应输出图案线");
}

#[test]
fn fills_are_drawn_before_all_strokes() {
    let mut d = doc();
    // 先建直线再建实心块，且不依赖 id 排序：所有填充都必须排在线稿之前
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[100,60],"as":"ln"}));
    op(&mut d, json!({"op":"draw.solid","points":[[10,10],[50,10],[30,40]],"color":"#aa0000","as":"sol"}));
    op(&mut d, json!({"op":"draw.circle","center":[70,30],"radius":10,"as":"c"}));
    let frame = build_frame(&d.doc, &opts_rect(240, 140, -10.0, -10.0, 110.0, 70.0));
    let first_fill = frame.primitives.iter().position(|p| matches!(p, Primitive::Fill { .. })).expect("fill");
    let first_geom_stroke = frame
        .primitives
        .iter()
        .position(|p| matches!(p, Primitive::Stroke { role: PrimitiveRole::Geometry, .. }))
        .expect("stroke");
    assert!(first_fill < first_geom_stroke, "全部填充应先于任何几何描边");
    let last_fill = frame.primitives.iter().rposition(|p| matches!(p, Primitive::Fill { .. })).unwrap();
    assert!(last_fill < first_geom_stroke);
}

#[test]
fn styled_text_alignment_cjk_fills_and_svg_evenodd() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.text","at":[50,30],"text":"AB","height":10,"align":"center","as":"t_center","layer":"ModelSpace"}));
    op(&mut d, json!({"op":"draw.text","at":[50,30],"text":"AB","height":10,"align":"left","as":"t_left","layer":"ModelSpace"}));
    op(&mut d, json!({"op":"draw.text","at":[50,30],"text":"AB","height":10,"align":"center","width_factor":2.0,"as":"t_wide","layer":"ModelSpace"}));
    op(&mut d, json!({"op":"draw.text","at":[50,30],"text":"A\nB","height":10,"align":"left","as":"t_multi","layer":"ModelSpace"}));
    op(&mut d, json!({"op":"draw.text","at":[50,30],"text":"AB","height":10,"underline":true,"as":"t_under","layer":"ModelSpace"}));
    let frame = build_frame(&d.doc, &opts_rect(240, 140, -10.0, -10.0, 110.0, 70.0));

    let bbox_x = |alias: &str| -> (f64, f64) {
        let id = d.resolve(alias).unwrap();
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for p in strokes(&frame) {
            if let Primitive::Stroke { points, entity, .. } = p {
                if entity.as_ref() == Some(&id) {
                    for pt in points {
                        mn = mn.min(pt[0]);
                        mx = mx.max(pt[0]);
                    }
                }
            }
        }
        (mn, mx)
    };
    let (l0, l1) = bbox_x("t_left");
    let (c0, _c1) = bbox_x("t_center");
    let (w0, w1) = bbox_x("t_wide");
    let (origin_x, _) = frame.viewport.world_to_screen(50.0, 30.0);
    let (left_edge_x, _) = frame.viewport.world_to_screen(40.0, 30.0);
    let px_per_unit = (origin_x - left_edge_x) / 10.0;
    // 对齐按步进宽度计算：A=0.6、B=0.6 → "AB" 总宽 1.2×字高 = 12 世界单位
    assert!((l0 - origin_x).abs() < 0.01, "左对齐起点应在定位点: l0={l0} origin={origin_x}");
    assert!((c0 - (origin_x - 6.0 * px_per_unit)).abs() < 0.01, "居中起点应左移总宽一半: c0={c0}");
    assert!(((w1 - w0) / (l1 - l0) - 2.0).abs() < 0.05, "width_factor=2 应使宽度翻倍");
    let under_id = d.resolve("t_under").unwrap();
    let mut under_y_max = f64::NEG_INFINITY;
    for p in strokes(&frame) {
        if let Primitive::Stroke { points, entity, .. } = p {
            if entity.as_ref() == Some(&under_id) {
                for pt in points {
                    under_y_max = under_y_max.max(pt[1]);
                }
            }
        }
    }
    let multi_id = d.resolve("t_multi").unwrap();
    let mut multi_y_max = f64::NEG_INFINITY;
    for p in strokes(&frame) {
        if let Primitive::Stroke { points, entity, .. } = p {
            if entity.as_ref() == Some(&multi_id) {
                for pt in points {
                    multi_y_max = multi_y_max.max(pt[1]);
                }
            }
        }
    }
    assert!(multi_y_max > under_y_max, "换行文字第二行应向下延伸（屏幕 y 更大）");

    // 中文（系统字体轮廓回退）：存在字体时生成带孔洞的 Fill 与 SVG evenodd 路径
    if cadrs::text::outline_font::available() {
        op(&mut d, json!({"op":"draw.text","at":[50,50],"text":"客厅 120","height":12,"align":"center","as":"t_cjk","layer":"ModelSpace"}));
        let id_cjk = d.resolve("t_cjk").unwrap();
        let frame_cjk = build_frame(&d.doc, &opts_rect(240, 140, -10.0, -10.0, 110.0, 70.0));
        let cjk_fills: Vec<_> = fills(&frame_cjk)
            .into_iter()
            .filter(|p| matches!(p, Primitive::Fill { entity, .. } if entity.as_ref() == Some(&id_cjk)))
            .collect();
        assert_eq!(cjk_fills.len(), 2, "汉字 客/厅 各产生一个轮廓填充，数字 120 仍走笔画字体");
        assert!(cjk_fills.iter().any(|p| matches!(p, Primitive::Fill { holes, .. } if !holes.is_empty())), "含包围结构（口）的汉字应带孔洞环");
        let svg = frame_cjk.to_svg();
        assert!(svg.contains("fill-rule=\"evenodd\""), "多环字形应导出 evenodd 路径");
    }
}

#[test]
fn rounded_rect_and_auto_dimension_height() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.rect","from":[0,0],"to":[100,60],"fillet":12,"as":"rr"}));
    let id = d.resolve("rr").unwrap();
    {
        let ent = d.doc.get_entity(&id).unwrap();
        match ent.geometry() {
            cadrs::data_structure::EntityGeometry::Polyline(p) => {
                assert!(p.is_closed);
                assert!(p.vertices.len() > 20, "圆角矩形由多段圆弧近似: {}", p.vertices.len());
                let xs: Vec<f64> = p.vertices.iter().map(|v| v.x).collect();
                let ys: Vec<f64> = p.vertices.iter().map(|v| v.y).collect();
                let (xmin, xmax) = (xs.iter().cloned().fold(f64::INFINITY, f64::min), xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
                let (ymin, ymax) = (ys.iter().cloned().fold(f64::INFINITY, f64::min), ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
                assert!((xmin - 0.0).abs() < 1e-6 && (xmax - 100.0).abs() < 1e-6);
                assert!((ymin - 0.0).abs() < 1e-6 && (ymax - 60.0).abs() < 1e-6);
                // 直角顶点 (0,0) 不应出现在圆角矩形上
                assert!(!p.vertices.iter().any(|v| v.x.abs() < 1e-6 && v.y.abs() < 1e-6));
            }
            _ => panic!("expected polyline"),
        }
    }

    // 标注字高默认按测量长度自适应：线性 max(2.5, len*0.025)，径向 max(2.5, r*0.08)，引线 max(2.5, total*0.12)
    op(&mut d, json!({"op":"draw.dim_linear","p1":[0,0],"p2":[600,0],"at":[300,-40],"as":"d_big"}));
    op(&mut d, json!({"op":"draw.dim_linear","p1":[0,0],"p2":[100,0],"at":[50,-20],"as":"d_small"}));
    op(&mut d, json!({"op":"draw.dim_linear","p1":[0,0],"p2":[600,0],"at":[300,-80],"text_height":4,"as":"d_explicit"}));
    op(&mut d, json!({"op":"draw.dim_radial","center":[0,0],"radius":100,"as":"d_rad"}));
    op(&mut d, json!({"op":"draw.leader","points":"0,0 100,0","text":"NOTE","as":"ld"}));
    let h_of = |alias: &str| -> f64 {
        let id = d.resolve(alias).unwrap();
        match d.doc.get_entity(&id).unwrap().geometry() {
            cadrs::data_structure::EntityGeometry::Dimension { text_height, .. } => *text_height,
            _ => panic!("dim expected"),
        }
    };
    assert!((h_of("d_big") - 15.0).abs() < 1e-9);
    assert!((h_of("d_small") - 2.5).abs() < 1e-9, "小尺寸取下限 2.5");
    assert!((h_of("d_explicit") - 4.0).abs() < 1e-9, "显式 text_height 优先");
    assert!((h_of("d_rad") - 8.0).abs() < 1e-9);
    // 引线文字高度在返回结果的独立实体上
    let leader = op(&mut d, json!({"op":"draw.leader","points":"200,0 300,0","text":"NOTE2","as":"ld2"}));
    let text_id = leader["text_alias"].as_str().unwrap().to_string();
    let tid = d.resolve(&text_id).unwrap();
    match d.doc.get_entity(&tid).unwrap().geometry() {
        cadrs::data_structure::EntityGeometry::Text { height, .. } => assert!((*height - 12.0).abs() < 1e-9),
        _ => panic!("leader text expected"),
    }

    // 标注的实心箭头：线性标注 2 个 Fill（3 点三角形），带实体 id
    let frame = build_frame(&d.doc, &opts_rect(320, 220, -60.0, -100.0, 640.0, 100.0));
    let id_big = d.resolve("d_big").unwrap();
    let arrow_fills: Vec<_> = fills(&frame)
        .into_iter()
        .filter(|p| matches!(p, Primitive::Fill { entity, .. } if entity.as_ref() == Some(&id_big)))
        .collect();
    assert_eq!(arrow_fills.len(), 2, "线性标注应有 2 个实心箭头");
    for f in arrow_fills {
        if let Primitive::Fill { polygon, .. } = f {
            assert_eq!(polygon.len(), 3, "箭头三角形 3 个顶点");
        }
    }
}

#[test]
fn frame_options_deserialize_with_defaults() {
    let o: FrameOptions = serde_json::from_value(json!({"width": 320, "height": 240})).unwrap();
    assert_eq!(o.width, 320);
    assert_eq!(o.height, 240);
    assert_eq!(o.background, Some((255, 255, 255)));
    assert!(o.color_by_layer);
    assert!(!o.show_grid);
    assert!(o.layer_filter.is_none());
    assert!(o.selection.is_empty());
    assert!(!o.grips);
    assert!(o.snap_marker.is_none());

    // 完整选项可 JSON 往返
    let mut full = FrameOptions::new(640, 480);
    full.show_grid = true;
    full.grid_step = 5.0;
    full.snap_marker = Some(SnapMarker::new(1.0, 2.0, MarkerKind::SnapCenter));
    full.background = Some((10, 20, 30));
    let text = serde_json::to_string(&full).unwrap();
    let back: FrameOptions = serde_json::from_str(&text).unwrap();
    assert_eq!(back, full);

    // 默认选项：白底 800×600
    let def = FrameOptions::default();
    assert_eq!((def.width, def.height), (800, 600));
    assert_eq!(def.background, Some((255, 255, 255)));
    let _ = GRIP_COLOR;
    let _ = SNAP_COLOR;
}

#[test]
fn viewport_new_maps_world_rect_into_frame_pixels() {
    let d = doc();
    let frame = build_frame(&d.doc, &opts_rect(200, 100, 0.0, 0.0, 100.0, 50.0));
    let (cx, cy) = frame.viewport.world_to_screen(50.0, 25.0);
    assert!((cx - 100.0).abs() < 1e-6 && (cy - 50.0).abs() < 1e-6, "中心映射到像素中心: {cx},{cy}");
    // 四角都在画布内（含边界）
    let (x0, y0) = frame.viewport.world_to_screen(0.0, 0.0);
    let (x1, y1) = frame.viewport.world_to_screen(100.0, 50.0);
    assert!(x0 >= -1e-6 && y0 <= 100.0 + 1e-6 && x1 <= 200.0 + 1e-6 && y1 >= -1e-6);
}

#[test]
fn layer_z_orders_patterns_objfills_and_linework() {
    let mut d = doc();
    // 底层：地板纹理（z=-5），图案线应压在最底下
    op(&mut d, json!({"op":"layer.add","name":"FLOOR","color":"#e0d0b8","line_weight":0.25,"z":-5}));
    op(&mut d, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],"pattern":"LINE","scale":4.0,"layer":"FLOOR","as":"floor"}));
    // 中层：家具（z=10）实心填充 + 轮廓线，应盖住地板图案
    op(&mut d, json!({"op":"layer.add","name":"FURN","color":"#1d4ed8","line_weight":0.5,"z":10}));
    op(&mut d, json!({"op":"draw.solid","points":[[20,20],[60,20],[60,40],[20,40]],"color":"#dbeafe","layer":"FURN","as":"sofa_fill"}));
    op(&mut d, json!({"op":"draw.rect","from":[20,20],"to":[60,40],"layer":"FURN","as":"sofa"}));
    // 顶层：标注文字（z=20）
    op(&mut d, json!({"op":"layer.add","name":"TEXT","color":"#111827","line_weight":0.35,"z":20}));
    op(&mut d, json!({"op":"draw.text","at":[10,50],"text":"LIVING","height":8,"layer":"TEXT","as":"t"}));

    let frame = build_frame(&d.doc, &opts_rect(300, 200, -10.0, -10.0, 110.0, 70.0));
    let id_floor = d.resolve("floor").unwrap();
    let id_fill = d.resolve("sofa_fill").unwrap();
    let id_sofa = d.resolve("sofa").unwrap();
    let id_text = d.resolve("t").unwrap();
    let idx = |id: &cadrs::data_structure::ObjectId, fill: bool| -> (usize, usize) {
        let mut last = 0;
        let mut count = 0;
        for (i, p) in frame.primitives.iter().enumerate() {
            let hit = match p {
                Primitive::Fill { entity, .. } if fill => entity.as_ref() == Some(id),
                Primitive::Stroke { entity, .. } if !fill => entity.as_ref() == Some(id),
                _ => false,
            };
            if hit {
                last = i;
                count += 1;
            }
        }
        (last, count)
    };
    let (floor_last, floor_n) = idx(&id_floor, false);
    let (fill_last, fill_n) = idx(&id_fill, true);
    let (sofa_last, sofa_n) = idx(&id_sofa, false);
    let (text_last, text_n) = idx(&id_text, false);
    assert!(floor_n >= 4 && fill_n == 1 && sofa_n >= 1 && text_n >= 1);
    assert!(floor_last < fill_last, "地板图案({floor_last}) 必须在家具填充({fill_last}) 之下");
    assert!(fill_last < sofa_last, "家具填充({fill_last}) 必须在同层轮廓({sofa_last}) 之下");
    assert!(sofa_last < text_last, "标注({text_last}) 在最高层");
}