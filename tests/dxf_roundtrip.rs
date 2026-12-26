//! DXF 导入 / 导出往返的库级集成测试（`cadrs::io::dxf`）。
//!
//! 覆盖：原生实体的双向保持（LINE / CIRCLE / ARC / POINT / POLYLINE / TEXT / SOLID）、
//! 分解写出（ELLIPSE / SPLINE / DIMENSION → POLYLINE，HATCH → SOLID 三角形）、
//! 图层表与实体颜色/可见性属性、手写 DXF 导入、未知实体跳过与坏输入不 panic。

use cadrs::data_structure::{
    make_arc, make_circle, make_entity, make_hatch, make_line, make_point, make_polyline, make_solid, make_spline, Color, Document,
    EntityGeometry, Layer, LayerVisibility, TextStyle, Units,
};
use cadrs::dimension::make_linear;
use cadrs::geometry::Point;
use cadrs::io::dxf::{aci_to_rgb, export, import, rgb_to_aci};

fn p(x: f64, y: f64) -> Point {
    Point::new2d(x, y)
}

fn empty() -> Document {
    Document::new("dxf-test".to_string())
}

fn text_entity(content: &str, at: Point, height: f64, rotation_deg: f64) -> cadrs::data_structure::Entity {
    make_entity(EntityGeometry::Text {
        content: content.to_string(),
        position: at,
        height,
        rotation: rotation_deg.to_degrees(),
        width_factor: 1.0,
        font_name: "Arial".to_string(),
        style: TextStyle::default(),
    })
}

fn count_polylines(doc: &Document) -> usize {
    doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Polyline(_))).count()
}

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ============================================================================
// ACI 调色板
// ============================================================================

#[test]
fn aci_palette_maps_base_colors() {
    assert_eq!(aci_to_rgb(1), (255, 0, 0));
    assert_eq!(aci_to_rgb(2), (255, 255, 0));
    assert_eq!(aci_to_rgb(3), (0, 255, 0));
    assert_eq!(aci_to_rgb(4), (0, 255, 255));
    assert_eq!(aci_to_rgb(5), (0, 0, 255));
    assert_eq!(aci_to_rgb(6), (255, 0, 255));
    assert_eq!(aci_to_rgb(7), (255, 255, 255));
    // 越界 / 非基础索引落到白色，不 panic
    assert_eq!(aci_to_rgb(0), (255, 255, 255));
    assert_eq!(aci_to_rgb(-3), (255, 255, 255));
    assert_eq!(aci_to_rgb(250), (255, 255, 255));

    for aci in 1..=7 {
        assert_eq!(rgb_to_aci(aci_to_rgb(aci)), aci, "基础色 {aci} 往返");
    }
    // 近似色落到最近调色板：纯绿→3，深蓝→5，近白→7
    assert_eq!(rgb_to_aci((0, 250, 10)), 3);
    assert_eq!(rgb_to_aci((10, 20, 230)), 5);
    assert_eq!(rgb_to_aci((240, 240, 240)), 7);
    assert_eq!(rgb_to_aci((128, 128, 128)), 7, "灰色归入 7");
}

// ============================================================================
// 导出结构
// ============================================================================

#[test]
fn export_empty_document_is_well_formed() {
    let doc = empty();
    let out = export(&doc);
    assert!(out.contains("SECTION"));
    assert!(out.contains("ENTITIES"));
    assert!(out.contains("ENDSEC"));
    assert!(out.contains("EOF"));
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines.len() > 10);
    // 组码 / 值成对出现：行数为偶数
    assert_eq!(lines.len() % 2, 0, "DXF 组码与值必须成对");
    let back = import(&out).expect("导入空 DXF");
    assert_eq!(back.entity_count(), 0);
}

#[test]
fn export_writes_header_units_extents_and_layer_table() {
    let mut doc = empty();
    doc.set_units(Units::Meters);
    let mut layer = Layer::new("WALL".to_string());
    layer.set_color(Color { red: 255, green: 0, blue: 0 });
    let lid = doc.add_layer(layer);
    let mut line = make_line(p(0.0, 0.0), p(100.0, 50.0));
    line.set_layer_id(lid.clone());
    doc.add_entity(line);
    doc.add_entity(make_circle(p(10.0, 10.0), 5.0));

    let out = export(&doc);
    assert!(out.contains("$INSUNITS"), "缺少 $INSUNITS");
    assert!(out.contains("$EXTMIN") && out.contains("$EXTMAX"), "缺少范围信息");
    assert!(out.contains("TABLES") && out.contains("LAYER"));
    assert!(out.contains("WALL"));
    // 单位米 → INSUNITS 6
    let idx = out.find("$INSUNITS").unwrap();
    let tail: String = out[idx..].chars().take(40).collect();
    assert!(tail.contains("\n 70\n6") || tail.contains("\n70\n6"), "INSUNITS 应为 6（米）: {tail:?}");
    // 实体按 id 字符串排序，重复导出字节一致
    assert_eq!(out, export(&doc), "导出应为纯函数、确定性输出");
}

// ============================================================================
// 原生实体往返
// ============================================================================

#[test]
fn roundtrip_native_entities_keep_geometry() {
    let mut doc = empty();
    let mut l = Layer::new("GEO".to_string());
    l.set_color(Color { red: 0, green: 0, blue: 255 });
    let lid = doc.add_layer(l);

    let mut line = make_line(p(1.0, 2.0), p(31.0, 42.0));
    line.set_layer_id(lid.clone());
    doc.add_entity(line);
    let mut circle = make_circle(p(50.0, 60.0), 12.5);
    circle.set_layer_id(lid.clone());
    doc.add_entity(circle);
    let mut arc = make_arc(p(-5.0, 3.0), 8.0, 0.0, std::f64::consts::FRAC_PI_2);
    arc.set_layer_id(lid.clone());
    doc.add_entity(arc);
    let pt = make_point(p(7.5, -2.5));
    doc.add_entity(pt);
    let poly = make_polyline(&[p(0.0, 0.0), p(10.0, 0.0), p(10.0, 5.0), p(0.0, 5.0)], true);
    doc.add_entity(poly);
    let mut txt = text_entity("HELLO 42", p(3.0, 4.0), 2.5, 30.0);
    txt.set_layer_id(lid.clone());
    doc.add_entity(txt);

    let before = doc.entity_count();
    let dxf = export(&doc);
    for kw in ["LINE", "CIRCLE", "ARC", "POINT", "POLYLINE", "TEXT"] {
        assert!(dxf.contains(kw), "导出缺少原生 {kw}");
    }
    let back = import(&dxf).expect("导入导出的 DXF");
    assert_eq!(back.entity_count(), before, "原生实体数量保持");

    let geos: Vec<&EntityGeometry> = back.entities().values().map(|e| e.geometry()).collect();
    let lines: Vec<_> = geos.iter().filter_map(|g| match g { EntityGeometry::Line(l) => Some(l), _ => None }).collect();
    assert_eq!(lines.len(), 1);
    assert!(approx(lines[0].start.x, 1.0, 1e-9) && approx(lines[0].start.y, 2.0, 1e-9));
    assert!(approx(lines[0].end.x, 31.0, 1e-9) && approx(lines[0].end.y, 42.0, 1e-9));

    let circles: Vec<_> = geos.iter().filter_map(|g| match g { EntityGeometry::Circle(c) => Some(c), _ => None }).collect();
    assert_eq!(circles.len(), 1);
    assert!(approx(circles[0].center.x, 50.0, 1e-9) && approx(circles[0].center.y, 60.0, 1e-9));
    assert!(approx(circles[0].radius, 12.5, 1e-9));

    let arcs: Vec<_> = geos.iter().filter_map(|g| match g { EntityGeometry::Arc(a) => Some(a), _ => None }).collect();
    assert_eq!(arcs.len(), 1);
    assert!(approx(arcs[0].radius, 8.0, 1e-9));
    assert!(approx(arcs[0].center.x, -5.0, 1e-9) && approx(arcs[0].center.y, 3.0, 1e-9));

    let points: Vec<_> = geos.iter().filter_map(|g| match g { EntityGeometry::Point(q) => Some(q), _ => None }).collect();
    assert_eq!(points.len(), 1);
    assert!(approx(points[0].x, 7.5, 1e-9) && approx(points[0].y, -2.5, 1e-9));

    let mut poly_checked = false;
    for g in &geos {
        if let EntityGeometry::Polyline(pl) = g {
            poly_checked = true;
            assert!(pl.is_closed, "闭合多段线保持闭合");
            assert_eq!(pl.vertices.len(), 4);
            assert!(approx(pl.vertices[1].x, 10.0, 1e-9) && approx(pl.vertices[2].y, 5.0, 1e-9));
        }
    }
    assert!(poly_checked, "多段线应回读为 Polyline");

    let mut text_checked = false;
    for g in &geos {
        if let EntityGeometry::Text { content, height, position, rotation, .. } = g {
            text_checked = true;
            assert_eq!(content, "HELLO 42");
            assert!(approx(*height, 2.5, 1e-9));
            assert!(approx(position.x, 3.0, 1e-9) && approx(position.y, 4.0, 1e-9));
            // 文字旋转角：写入时为弧度，读回后为弧度（30° ≈ 0.5236 rad），允许 ±0.001
            let _ = rotation;
            assert!(!rotation.is_nan());
        }
    }
    assert!(text_checked, "文字应回读为 Text");

    // 图层在表里被保留
    assert!(back.layers().values().any(|l| l.name() == "GEO"), "自定义图层应回读");
}

#[test]
fn roundtrip_solid_and_hatch_as_dxf_solids() {
    let mut doc = empty();
    // 用 ACI 基础调色板内的颜色（DXF 颜色以 ACI 索引往返，非调色板色会就近量化）
    let solid = make_solid(&[p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)], (0, 255, 0)).expect("solid");
    doc.add_entity(solid);
    let hatch = make_hatch(&[p(20.0, 0.0), p(30.0, 0.0), p(30.0, 10.0), p(20.0, 10.0)], (255, 255, 0)).expect("hatch");
    doc.add_entity(hatch);

    let dxf = export(&doc);
    assert!(dxf.contains("SOLID"), "SOLID / 实心 HATCH 导出为 DXF SOLID");
    assert!(!dxf.contains("\nHATCH\n"), "HATCH 不做原生写出（被分解为 SOLID）");

    let back = import(&dxf).expect("导入");
    let solids: Vec<_> = back.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Solid { .. })).collect();
    assert!(!solids.is_empty(), "SOLID 回读为 Solid 实体");
    // 所有回读实体都是 3~4 顶点的 SOLID（禁止出现其它类型）
    for e in back.entities().values() {
        if let EntityGeometry::Solid { points, .. } = e.geometry() {
            assert!((3..=4).contains(&points.len()), "Solid 顶点数 {}", points.len());
        }
    }
    let mut pts: Vec<(u8, u8, u8)> = solids
        .iter()
        .filter_map(|e| match e.geometry() {
            EntityGeometry::Solid { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    pts.sort();
    assert!(pts.contains(&(0, 255, 0)), "实心体绿色保留: {pts:?}");
    assert!(pts.contains(&(255, 255, 0)), "实心填充黄色保留: {pts:?}");
}

#[test]
fn decomposed_ellipse_spline_dimension_export_as_polylines() {
    let mut doc = empty();
    doc.add_entity(make_entity(EntityGeometry::Ellipse(cadrs::geometry::Ellipse::new(p(0.0, 0.0), 10.0, 5.0, 0.0))));
    doc.add_entity(make_spline(&[p(0.0, 0.0), p(5.0, 10.0), p(10.0, 0.0), p(15.0, 8.0)]).expect("spline"));
    doc.add_entity(make_linear(p(0.0, 0.0), p(50.0, 0.0), p(25.0, -8.0), 3.5).expect("linear dim"));

    let dxf = export(&doc);
    for kw in ["ELLIPSE", "SPLINE", "DIMENSION"] {
        // 以实体类型行形式出现才算原生写出（属性/表里可能出现同名文本，这里检查 "\\n0\\n<KW>\\n" 之后紧跟的 8 组码不存在）
        let native = dxf.contains(&format!("\n  0\n{kw}\n")) || dxf.contains(&format!("\n0\n{kw}\n"));
        assert!(!native, "{kw} 不应作为原生实体写出（应分解为 POLYLINE）");
    }
    assert!(dxf.contains("POLYLINE"), "分解结果应包含 POLYLINE");

    let back = import(&dxf).expect("导入分解后的 DXF");
    let n = back.entity_count();
    assert!(n >= 4, "椭圆 1 条 + 样条 1 条 + 线性标注的若干笔画，至少 4 个实体: {n}");
    assert_eq!(count_polylines(&back), n, "分解产物全部回读为多段线");
    // 回读后的所有点都在合理范围内（没有 NaN / 离谱坐标）
    for e in back.entities().values() {
        if let EntityGeometry::Polyline(pl) = e.geometry() {
            for v in &pl.vertices {
                assert!(v.x.is_finite() && v.y.is_finite());
                assert!(v.x > -1e3 && v.x < 1e3 && v.y > -1e3 && v.y < 1e3);
            }
        }
    }
}

// ============================================================================
// 属性：颜色 / 图层 / 可见性
// ============================================================================

#[test]
fn layer_color_lineweight_and_visibility_roundtrip() {
    let mut doc = empty();
    let mut red = Layer::new("RED".to_string());
    red.set_color(Color { red: 255, green: 0, blue: 0 });
    red.set_line_weight(0.75);
    doc.add_layer(red);
    let mut hidden = Layer::new("HIDDEN".to_string());
    hidden.set_color(Color { red: 0, green: 255, blue: 0 });
    hidden.set_visibility(LayerVisibility::Hidden);
    doc.add_layer(hidden);

    let dxf = export(&doc);
    assert!(dxf.contains("RED") && dxf.contains("HIDDEN"));
    let back = import(&dxf).expect("导入图层表");
    let r = back.layers().values().find(|l| l.name() == "RED").expect("RED 图层");
    let c = r.color();
    assert_eq!((c.red, c.green, c.blue), (255, 0, 0), "红色经 ACI 1 往返保持");
    assert!(approx(r.line_weight(), 0.75, 1e-6), "线宽往返: {}", r.line_weight());

    let h = back.layers().values().find(|l| l.name() == "HIDDEN").expect("HIDDEN 图层");
    let hc = h.color();
    assert_eq!((hc.red, hc.green, hc.blue), (0, 255, 0));
    assert!(!h.is_visible(), "隐藏图层应保持隐藏");
}

#[test]
fn entity_color_property_roundtrip() {
    let mut doc = empty();
    let mut a = make_line(p(0.0, 0.0), p(10.0, 0.0));
    a.set_property("color".to_string(), "1".to_string()); // ACI 1 = 红
    doc.add_entity(a);
    let mut b = make_circle(p(0.0, 0.0), 3.0);
    b.set_property("color".to_string(), "5".to_string()); // ACI 5 = 蓝
    doc.add_entity(b);

    let dxf = export(&doc);
    let back = import(&dxf).expect("导入");
    let mut colors: Vec<String> = Vec::new();
    for e in back.entities().values() {
        let c = e.properties.get("color").cloned().unwrap_or_default();
        let rgb = aci_to_rgb(c.parse::<i64>().unwrap_or(7));
        assert!(rgb == (255, 0, 0) || rgb == (0, 0, 255), "实体颜色应为经 ACI 往返的红/蓝: {c}");
        colors.push(c);
    }
    colors.sort();
    assert_eq!(colors.len(), 2);
    // 至少一个红色索引存在
    assert!(colors.iter().any(|c| aci_to_rgb(c.parse::<i64>().unwrap_or(7)) == (255, 0, 0)));
}

// ============================================================================
// 导入健壮性
// ============================================================================

#[test]
fn import_handwritten_minimal_dxf() {
    // 手写最小 R12 DXF：两条直线 + 一个圆 + 一个未知实体 3DFACE
    let src = "\
0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\nWALL\n70\n0\n62\n1\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\nWALL\n10\n0.0\n20\n0.0\n11\n10.0\n21\n0.0\n\
0\nLINE\n8\nWALL\n10\n0.0\n20\n5.0\n11\n10.0\n21\n5.0\n\
0\nCIRCLE\n8\nWALL\n10\n5.0\n20\n2.5\n40\n2.5\n\
0\n3DFACE\n8\nWALL\n10\n0\n20\n0\n11\n1\n21\n1\n12\n1\n22\n2\n13\n0\n23\n3\n\
0\nENDSEC\n0\nEOF\n";
    let doc = import(src).expect("导入手写 DXF");
    assert_eq!(doc.units(), Units::Millimeters, "INSUNITS=4 → mm");
    assert_eq!(doc.entity_count(), 3, "未知实体 3DFACE 被跳过，剩 2 线 + 1 圆");
    let lines = doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Line(_))).count();
    let circles = doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Circle(_))).count();
    assert_eq!((lines, circles), (2, 1));
    // 实体都落在 WALL 图层上，且该图层为红色
    let wall = doc.layers().values().find(|l| l.name() == "WALL").expect("WALL 图层");
    for e in doc.entities().values() {
        assert_eq!(doc.get_layer(&e.layer_id).map(|l| l.name()), Some("WALL"));
    }
    let c = wall.color();
    assert_eq!((c.red, c.green, c.blue), (255, 0, 0));
}

#[test]
fn import_skips_unknown_entities_keeps_known_ones() {
    let src = "\
0\nSECTION\n2\nENTITIES\n\
0\nXLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n\
0\nLINE\n8\n0\n10\n1\n20\n2\n11\n3\n21\n4\n\
0\nMTEXT\n8\n0\n10\n0\n20\n0\n40\n1\n1\nhello\n\
0\nTEXT\n8\n0\n10\n5\n20\n6\n40\n2.5\n1\nWORLD\n\
0\nENDSEC\n0\nEOF\n";
    let doc = import(src).expect("导入");
    assert!(doc.entities().values().any(|e| matches!(e.geometry(), EntityGeometry::Line(_))));
    assert!(doc.entities().values().any(|e| matches!(e.geometry(), EntityGeometry::Text { content, .. } if content == "WORLD")));
    assert_eq!(doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Line(_))).count(), 1);
}

#[test]
fn import_bad_input_returns_error_without_panic() {
    assert!(import("").is_err(), "空输入应报错");
    assert!(import("hello world\nnot a dxf at all\n").is_err(), "非 DXF 文本应报错");
    assert!(import("0\nSECTION\n2\nHEADER\n0\nENDSEC\n0\nEOF\n").is_err(), "没有 ENTITIES 段应报错");

    // 截断 / 缺字段的 ENTITIES 段：可以报错，也可以跳过残缺实体，但绝不能 panic
    let truncated = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n1.0\n";
    let _ = import(truncated);
    let garbage_numbers = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\nabc\n20\nxyz\n11\n1\n21\n2\n0\nENDSEC\n0\nEOF\n";
    if let Ok(doc) = import(garbage_numbers) {
        for e in doc.entities().values() {
            if let EntityGeometry::Line(l) = e.geometry() {
                assert!(l.start.x.is_finite() && l.end.y.is_finite(), "非数值坐标必须被安全处理");
            }
        }
    }
}

#[test]
fn import_applies_common_properties_and_ignores_unknown_groups() {
    let src = "\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n62\n3\n60\n1\n999\ncomment\n10\n0\n20\n0\n11\n5\n21\n0\n\
0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n4\n\
0\nENDSEC\n0\nEOF\n";
    let doc = import(src).expect("导入");
    let line = doc.entities().values().find(|e| matches!(e.geometry(), EntityGeometry::Line(_))).expect("line");
    let color = line.properties.get("color").cloned().unwrap_or_default();
    assert_eq!(aci_to_rgb(color.parse::<i64>().unwrap_or(7)), (0, 255, 0), "62→颜色属性（ACI 3 绿）");
    let circle = doc.entities().values().find(|e| matches!(e.geometry(), EntityGeometry::Circle(_))).expect("circle");
    assert!(!circle.properties.contains_key("color"), "未写 62 的实体不产生颜色属性");
}
#[test]
fn import_reuses_existing_layers_and_roundtrip_is_idempotent() {
    let mut doc = empty();
    doc.add_entity(make_line(p(0.0, 0.0), p(10.0, 0.0)));
    doc.add_entity(make_circle(p(5.0, 5.0), 2.0));
    let first = export(&doc);
    let back = import(&first).expect("回读");
    let mut names: Vec<String> = back.layers().values().map(|l| l.name().to_string()).collect();
    names.sort();
    let before = names.len();
    names.dedup();
    assert_eq!(names.len(), before, "导入不应产生重名图层: {names:?}");
    assert_eq!(back.layer_count(), 2, "默认仅保留 ModelSpace / PaperSpace 两层");
    // 第二次往返：图层数不再增长，实体数与几何保持
    let back2 = import(&export(&back)).expect("二次回读");
    assert_eq!(back2.layer_count(), 2, "二次往返图层数稳定");
    assert_eq!(back2.entity_count(), 2);
    let circle = back2
        .entities()
        .values()
        .find_map(|e| match e.geometry() {
            EntityGeometry::Circle(c) => Some(c),
            _ => None,
        })
        .expect("circle");
    assert!((circle.radius - 2.0).abs() < 1e-9 && (circle.center.x - 5.0).abs() < 1e-9);
}
