//! ASCII DXF (R12 / AC1009) 导入与导出。
//!
//! **导出**：HEADER（`$ACADVER`/`$INSUNITS`/`$EXTMIN`/`$EXTMAX`）、TABLES（LTYPE + LAYER 表，
//! 含颜色与可见性）、BLOCKS（全部块定义）、ENTITIES。实体覆盖：
//! - 原样写出：LINE、CIRCLE、ARC、POINT、POLYLINE、TEXT、SOLID、INSERT（块参照）；
//! - 分解写出：ELLIPSE / SPLINE / NURBS / DIMENSION 分解为 POLYLINE 笔画，实心 HATCH 扇形三角化为 SOLID。
//!
//! **导入**：解析 HEADER（$INSUNITS）、TABLES/LAYER、BLOCKS、ENTITIES 段，识别
//! LINE / CIRCLE / ARC / POINT / ELLIPSE / SOLID / LWPOLYLINE / POLYLINE / TEXT / MTEXT /
//! SPLINE / INSERT，图层表里的颜色与开关状态（负颜色）、实体颜色（组码 62）都会还原。
//!
//! 约定：DXF 角度以度为单位、SDK 内部以弧度为单位，转换在读写两侧分别完成；
//! 图层名（组码 8）缺失时归入默认图层 "0"（映射到文档的 ModelSpace 图层）；
//! 实体颜色覆盖以自定义属性 `"color"`（ACI 编号）保存在 [`Entity::properties`] 中。

use std::collections::HashMap;

use crate::data_structure::{
    make_arc, make_circle, make_ellipse, make_entity, make_line, make_point, make_polyline,
    make_solid, make_spline, Block, Document, Entity, EntityGeometry, Layer, LayerVisibility,
    ObjectId, Units,
};
use crate::geometry::{Ellipse, Point};
use crate::io::{Error as ImportError, Importer};
use crate::render::tessellation::entity_polylines;
use crate::data_structure::TextStyle;

fn num(v: f64) -> String {
    if v == 0.0 {
        "0.0".to_string()
    } else {
        format!("{v:.6}")
    }
}

fn pair(out: &mut String, code: i32, value: &str) {
    out.push_str(&code.to_string());
    out.push('\n');
    out.push_str(value);
    out.push('\n');
}

fn norm_deg(deg: f64) -> f64 {
    let d = deg % 360.0;
    if d < 0.0 {
        d + 360.0
    } else {
        d
    }
}

/// DXF ACI 颜色 → RGB 近似
/// - `aci`：AutoCAD 颜色索引；1~6 与 7 有明确映射，其余取值（含越界值）一律返回白色。
/// 返回 `(红, 绿, 蓝)`，各分量取值 0~255；用于导入图层与实体颜色。
pub fn aci_to_rgb(aci: i64) -> (u8, u8, u8) {
    match aci {
        1 => (255, 0, 0),
        2 => (255, 255, 0),
        3 => (0, 255, 0),
        4 => (0, 255, 255),
        5 => (0, 0, 255),
        6 => (255, 0, 255),
        7 => (255, 255, 255),
        _ => (255, 255, 255),
    }
}

/// DXF ACI 颜色索引近似映射
/// - `color`：`(红, 绿, 蓝)` 分量，取值 0~255。
/// 返回 1~7 的 ACI 索引，取曼哈顿距离最近的调色板项；明显偏白或远离调色板的颜色会落到 7（白）。
pub fn rgb_to_aci(color: (u8, u8, u8)) -> i64 {
    let palette: [(i64, (u8, u8, u8)); 7] = [
        (1, (255, 0, 0)),
        (2, (255, 255, 0)),
        (3, (0, 255, 0)),
        (4, (0, 255, 255)),
        (5, (0, 0, 255)),
        (6, (255, 0, 255)),
        (7, (255, 255, 255)),
    ];
    let mut best = 7;
    let mut best_d = i64::MAX;
    for (idx, (r, g, b)) in palette {
        let d = (r as i64 - color.0 as i64).abs()
            + (g as i64 - color.1 as i64).abs()
            + (b as i64 - color.2 as i64).abs();
        if d < best_d {
            best_d = d;
            best = idx;
        }
    }
    best
}

fn units_to_insunits(units: Units) -> i32 {
    match units {
        Units::Inches => 1,
        Units::Feet => 2,
        Units::Miles => 3,
        Units::Millimeters => 4,
        Units::Centimeters => 5,
        Units::Meters => 6,
        Units::Kilometers => 7,
    }
}

fn insunits_to_units(code: i32) -> Option<Units> {
    match code {
        1 => Some(Units::Inches),
        2 => Some(Units::Feet),
        3 => Some(Units::Miles),
        4 => Some(Units::Millimeters),
        5 => Some(Units::Centimeters),
        6 => Some(Units::Meters),
        7 => Some(Units::Kilometers),
        _ => None,
    }
}

/// 实体所在图层名（导出用；找不到返回 "0"）
fn layer_name(doc: &Document, layer_id: &ObjectId) -> String {
    doc.get_layer(layer_id)
        .map(|l| l.name().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "0".to_string())
}

/// 实体级颜色覆盖（自定义属性 `"color"` 存 ACI 编号）
fn entity_color_aci(entity: &Entity) -> Option<i64> {
    entity
        .get_property("color")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|c| *c > 0 && *c < 256)
}

fn write_color_override(out: &mut String, entity: &Entity) {
    if let Some(aci) = entity_color_aci(entity) {
        pair(out, 62, &aci.to_string());
    }
}

/// 写一个 SOLID（四点；DXF 渲染顺序 1-2-4-3，故 12/13 交换写入）
fn write_solid(out: &mut String, layer: &str, pts: &[Point; 4], color: (u8, u8, u8)) {
    pair(out, 0, "SOLID");
    pair(out, 8, layer);
    for (code_x, code_y, p) in [(10, 20, pts[0]), (11, 21, pts[1]), (12, 22, pts[3]), (13, 23, pts[2])] {
        pair(out, code_x, &num(p.x));
        pair(out, code_y, &num(p.y));
        pair(out, code_x + 20, "0.0");
    }
    pair(out, 62, &rgb_to_aci(color).to_string());
}

/// 多边形扇形三角化后写为多个 SOLID
fn write_solid_fan(out: &mut String, layer: &str, pts: &[Point], color: (u8, u8, u8)) {
    for i in 1..pts.len().saturating_sub(1) {
        let tri = [pts[0], pts[i], pts[i + 1], pts[i + 1]];
        write_solid(out, layer, &tri, color);
    }
}

fn write_polyline(out: &mut String, layer: &str, pts: &[Point], closed: bool) {
    pair(out, 0, "POLYLINE");
    pair(out, 8, layer);
    pair(out, 66, "1");
    pair(out, 70, if closed { "1" } else { "0" });
    for p in pts {
        pair(out, 0, "VERTEX");
        pair(out, 8, layer);
        pair(out, 10, &num(p.x));
        pair(out, 20, &num(p.y));
        pair(out, 30, "0.0");
    }
    pair(out, 0, "SEQEND");
    pair(out, 8, layer);
}

/// 写出一条实体的 DXF 记录（模型空间与块定义共用）
fn write_entity(out: &mut String, layer: &str, entity: &Entity) {
    match entity.geometry() {
        EntityGeometry::Line(l) => {
            pair(out, 0, "LINE");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 10, &num(l.start.x));
            pair(out, 20, &num(l.start.y));
            pair(out, 30, "0.0");
            pair(out, 11, &num(l.end.x));
            pair(out, 21, &num(l.end.y));
            pair(out, 31, "0.0");
        }
        EntityGeometry::Circle(c) => {
            pair(out, 0, "CIRCLE");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 10, &num(c.center.x));
            pair(out, 20, &num(c.center.y));
            pair(out, 30, "0.0");
            pair(out, 40, &num(c.radius));
        }
        EntityGeometry::Arc(a) => {
            // DXF 圆弧总是逆时针：顺时针弧交换起止角
            let (start_deg, end_deg) = if a.is_counter_clockwise {
                (a.start_angle.to_degrees(), a.end_angle.to_degrees())
            } else {
                (a.end_angle.to_degrees(), a.start_angle.to_degrees())
            };
            pair(out, 0, "ARC");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 10, &num(a.center.x));
            pair(out, 20, &num(a.center.y));
            pair(out, 30, "0.0");
            pair(out, 40, &num(a.radius));
            pair(out, 50, &num(norm_deg(start_deg)));
            pair(out, 51, &num(norm_deg(end_deg)));
        }
        EntityGeometry::Point(p) => {
            pair(out, 0, "POINT");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 10, &num(p.x));
            pair(out, 20, &num(p.y));
            pair(out, 30, "0.0");
        }
        EntityGeometry::Polyline(p) => {
            if p.vertices.len() >= 2 {
                for (pts, closed) in entity_polylines(entity) {
                    write_polyline(out, layer, &pts, closed);
                }
            }
        }
        EntityGeometry::Text {
            content,
            position,
            height,
            rotation,
            width_factor,
            font_name,
            ..
        } => {
            pair(out, 0, "TEXT");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 10, &num(position.x));
            pair(out, 20, &num(position.y));
            pair(out, 30, "0.0");
            pair(out, 40, &num(*height));
            // TEXT 为单行实体：多行内容以空格拼接
            let single_line = content.replace(['\r', '\n'], " ");
            pair(out, 1, &single_line);
            pair(out, 50, &num(norm_deg(rotation.to_degrees())));
            pair(out, 41, &num(if *width_factor > 0.0 { *width_factor } else { 1.0 }));
            pair(out, 7, if font_name.is_empty() { "STANDARD" } else { font_name.as_str() });
        }
        EntityGeometry::BlockRef {
            block_name,
            position,
            scale_x,
            scale_y,
            scale_z,
            rotation,
            column_count,
            row_count,
            column_spacing,
            row_spacing,
        } => {
            pair(out, 0, "INSERT");
            pair(out, 8, layer);
            write_color_override(out, entity);
            pair(out, 2, block_name);
            pair(out, 10, &num(position.x));
            pair(out, 20, &num(position.y));
            pair(out, 30, "0.0");
            pair(out, 41, &num(*scale_x));
            pair(out, 42, &num(*scale_y));
            pair(out, 43, &num(*scale_z));
            pair(out, 50, &num(norm_deg(rotation.to_degrees())));
            if *column_count > 1 || *row_count > 1 {
                pair(out, 70, &column_count.to_string());
                pair(out, 71, &row_count.to_string());
                pair(out, 44, &num(*column_spacing));
                pair(out, 45, &num(*row_spacing));
            }
        }
        EntityGeometry::Solid { points, color } => {
            write_solid(out, layer, points, *color);
        }
        EntityGeometry::Hatch {
            solid_fill,
            fill_color,
            boundary_paths,
            ..
        } if *solid_fill => {
            // 实心填充：边界扇形三角化为 SOLID
            for bp in boundary_paths {
                if !bp.is_polyline {
                    continue;
                }
                let pts: Vec<Point> = bp.edges.iter().map(|e| e.start_point).collect();
                if pts.len() >= 3 {
                    write_solid_fan(out, layer, &pts, *fill_color);
                }
            }
        }
        EntityGeometry::Dimension { .. }
        | EntityGeometry::Ellipse(_)
        | EntityGeometry::BSpline(_)
        | EntityGeometry::NURBS(_) => {
            // 标注 / 椭圆 / 样条：分解为折线笔画，以 POLYLINE 写出（R12 兼容）
            for (pts, closed) in entity_polylines(entity) {
                if pts.len() >= 2 {
                    write_polyline(out, layer, &pts, closed);
                }
            }
        }
        _ => {}
    }
}

fn write_ltype_table(s: &mut String) {
    // (名称, 说明, 图案长度, 虚线段序列)
    let ltypes: [(&str, &str, f64, &[f64]); 5] = [
        ("CONTINUOUS", "Solid line", 0.0, &[]),
        ("DASHED", "Dashed __ __ __", 0.75, &[0.5, -0.25]),
        ("HIDDEN", "Hidden _ _ _", 0.375, &[0.25, -0.125]),
        ("CENTER", "Center ____ _ ____", 2.0, &[1.25, -0.25, 0.25, -0.25]),
        ("DASHDOT", "Dash dot __ . __", 0.75, &[0.5, -0.25, 0.0, -0.25]),
    ];
    pair(s, 0, "TABLE");
    pair(s, 2, "LTYPE");
    pair(s, 70, &ltypes.len().to_string());
    for (name, desc, total, dashes) in ltypes {
        pair(s, 0, "LTYPE");
        pair(s, 2, name);
        pair(s, 70, "0");
        pair(s, 3, desc);
        pair(s, 72, "65");
        pair(s, 73, &dashes.len().to_string());
        pair(s, 40, &num(total));
        for d in dashes {
            pair(s, 49, &num(*d));
        }
    }
    pair(s, 0, "ENDTAB");
}

fn write_layer_table(s: &mut String, doc: &Document) {
    let mut layers: Vec<&Layer> = doc.layers().values().collect();
    layers.sort_by(|a, b| a.name().cmp(b.name()));

    pair(s, 0, "TABLE");
    pair(s, 2, "LAYER");
    pair(s, 70, &layers.len().to_string());
    for layer in layers {
        pair(s, 0, "LAYER");
        pair(s, 2, layer.name());
        pair(s, 70, "0");
        let color = layer.color();
        let aci = rgb_to_aci((color.red, color.green, color.blue));
        let aci = if layer.is_visible() { aci } else { -aci };
        pair(s, 62, &aci.to_string());
        pair(s, 6, layer.property("linetype").unwrap_or("CONTINUOUS"));
        // 线宽：组码 370，单位 0.01mm（如 0.75mm → 75）
        let lw = (layer.line_weight() * 100.0).round();
        if lw.is_finite() && lw > 0.0 {
            pair(s, 370, &(lw as i64).to_string());
        }
    }
    pair(s, 0, "ENDTAB");
}

fn write_blocks_section(s: &mut String, doc: &Document) {
    pair(s, 0, "SECTION");
    pair(s, 2, "BLOCKS");
    let mut blocks: Vec<&Block> = doc.blocks().values().collect();
    blocks.sort_by(|a, b| a.name().cmp(b.name()));
    for block in blocks {
        pair(s, 0, "BLOCK");
        pair(s, 8, "0");
        pair(s, 2, block.name());
        pair(s, 70, "0");
        let origin = block.origin();
        pair(s, 10, &num(origin.x));
        pair(s, 20, &num(origin.y));
        pair(s, 30, "0.0");
        pair(s, 3, block.name());
        pair(s, 1, "");
        for entity in block.get_entities() {
            let lname = layer_name(doc, &entity.layer_id);
            write_entity(s, &lname, entity);
        }
        pair(s, 0, "ENDBLK");
        pair(s, 8, "0");
    }
    pair(s, 0, "ENDSEC");
}

/// 导出为 ASCII DXF (R12 / AC1009)
///
/// 输出完整文本：HEADER（版本、单位 `$INSUNITS`、图形范围 `$EXTMIN`/`$EXTMAX`）、
/// TABLES（LTYPE 线型表 + LAYER 图层表，图层不可见时颜色组码取负值）、BLOCKS（全部块定义）、
/// ENTITIES 段与 EOF。
/// - `doc`：源文档，仅读取，不会被修改。
/// 返回可直接写盘的 DXF 文本；直线、圆、圆弧、多段线、点、文字、实心体与块参照按原实体写出，
/// 标注、椭圆、样条与 NURBS 会被分解为折线笔画，实心填充 Hatch 则输出为 SOLID。
///
/// # 示例
/// ```
/// use cadrs::data_structure::{make_circle, make_line, Document};
/// use cadrs::geometry::Point;
/// use cadrs::io::dxf::export;
///
/// let mut doc = Document::new("test".to_string());
/// doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0)));
/// doc.add_entity(make_circle(Point::new2d(5.0, 5.0), 2.0));
///
/// let text = export(&doc);
/// assert!(text.contains("LINE"));
/// assert!(text.contains("CIRCLE"));
/// ```
pub fn export(doc: &Document) -> String {
    let mut s = String::new();
    pair(&mut s, 0, "SECTION");
    pair(&mut s, 2, "HEADER");
    pair(&mut s, 9, "$ACADVER");
    pair(&mut s, 1, "AC1009");
    pair(&mut s, 9, "$INSUNITS");
    pair(&mut s, 70, &units_to_insunits(doc.units()).to_string());
    if let Some((min, max)) = doc.bounding_box() {
        pair(&mut s, 9, "$EXTMIN");
        pair(&mut s, 10, &num(min.x));
        pair(&mut s, 20, &num(min.y));
        pair(&mut s, 30, "0.0");
        pair(&mut s, 9, "$EXTMAX");
        pair(&mut s, 10, &num(max.x));
        pair(&mut s, 20, &num(max.y));
        pair(&mut s, 30, "0.0");
    }
    pair(&mut s, 0, "ENDSEC");

    pair(&mut s, 0, "SECTION");
    pair(&mut s, 2, "TABLES");
    write_ltype_table(&mut s);
    write_layer_table(&mut s, doc);
    pair(&mut s, 0, "ENDSEC");

    write_blocks_section(&mut s, doc);

    pair(&mut s, 0, "SECTION");
    pair(&mut s, 2, "ENTITIES");
    let mut entities: Vec<&Entity> = doc.entities().values().collect();
    entities.sort_by_key(|e| e.id.to_string());
    for entity in entities {
        let lname = layer_name(doc, &entity.layer_id);
        write_entity(&mut s, &lname, entity);
    }
    pair(&mut s, 0, "ENDSEC");
    pair(&mut s, 0, "EOF");
    s
}

struct Pair {
    code: i32,
    value: String,
}

fn parse_pairs(src: &str) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let mut lines = src.lines();
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let code: i32 = code.trim().parse().unwrap_or(-999);
        pairs.push(Pair {
            code,
            value: value.trim().to_string(),
        });
    }
    pairs
}

/// 读取从 start 开始、到下一个 code==0 之前的字段（后出现的值覆盖前面的）。
/// 数值同时写入 `map`；`strs` 则保留全部组码的原始文本（含可解析为数字的值），
/// 这样图层名 "0"、内容为 "123" 的文字等数字字符串不会丢失。
fn read_fields(pairs: &[Pair], start: usize) -> (HashMap<i32, f64>, HashMap<i32, String>, usize) {
    let mut map = HashMap::new();
    let mut strs = HashMap::new();
    let mut i = start;
    while i < pairs.len() && pairs[i].code != 0 {
        if let Ok(v) = pairs[i].value.parse::<f64>() {
            map.insert(pairs[i].code, v);
        }
        strs.insert(pairs[i].code, pairs[i].value.clone());
        i += 1;
    }
    (map, strs, i)
}

fn f(map: &HashMap<i32, f64>, code: i32) -> f64 {
    map.get(&code).copied().unwrap_or(0.0)
}

fn f_or(map: &HashMap<i32, f64>, code: i32, default: f64) -> f64 {
    map.get(&code).copied().unwrap_or(default)
}

fn layer_field(strs: &HashMap<i32, String>) -> String {
    strs.get(&8)
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "0".to_string())
}

/// 实体颜色覆盖（组码 62：1~255 为 ACI，256 为 ByLayer，0 为 ByBlock）
fn apply_common_props(entity: &mut Entity, map: &HashMap<i32, f64>) {
    if let Some(code) = map.get(&62) {
        let aci = *code as i64;
        if aci > 0 && aci < 256 {
            entity.set_property("color".to_string(), aci.to_string());
        }
    }
    if let Some(code) = map.get(&60) {
        if (*code as i64) == 1 {
            entity.set_visibility(crate::data_structure::Visibility::Hidden);
        }
    }
}

/// 按图层名查找/创建图层，返回图层 id
fn resolve_layer(
    doc: &mut Document,
    map: &mut HashMap<String, ObjectId>,
    name: &str,
) -> ObjectId {
    if let Some(id) = map.get(name) {
        return id.clone();
    }
    // 文档自带默认图层（ModelSpace / PaperSpace）与表记录同名时复用，避免导入后出现重名图层
    if let Some((id, _)) = doc.layers().iter().find(|(_, l)| l.name() == name) {
        let id = id.clone();
        map.insert(name.to_string(), id.clone());
        return id;
    }
    let layer = Layer::new(name.to_string());
    let id = doc.add_layer(layer);
    map.insert(name.to_string(), id.clone());
    id
}

fn add_to_layer(
    doc: &mut Document,
    map: &mut HashMap<String, ObjectId>,
    name: &str,
    mut entity: Entity,
) {
    let id = resolve_layer(doc, map, name);
    entity.layer_id = id;
    doc.add_entity(entity);
}

/// 构造文本实体（单行 TEXT / 多行 MTEXT 共用）
fn make_text_entity(
    content: String,
    position: Point,
    height: f64,
    rotation: f64,
    width_factor: f64,
    font_name: String,
) -> Entity {
    let height = if height > 1e-12 { height } else { 2.5 };
    let width_factor = if width_factor > 1e-12 { width_factor } else { 1.0 };
    let style = TextStyle::default();
    make_entity(EntityGeometry::Text {
        content,
        position,
        height,
        rotation,
        width_factor,
        font_name,
        style,
    })
}

/// 解析一条实体记录。`pairs[i]` 的 value 为实体类型名。
/// 返回 `(图层名, 实体, 下一个未消费下标)`；不识别时返回 `None`。
fn parse_entity(pairs: &[Pair], i: usize) -> Option<(String, Entity, usize)> {
    let n = pairs.len();
    match pairs[i].value.as_str() {
        "LINE" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let a = Point::new2d(f(&m, 10), f(&m, 20));
            let b = Point::new2d(f(&m, 11), f(&m, 21));
            if a.distance_to(&b) <= 1e-12 {
                return None;
            }
            let mut entity = make_line(a, b);
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "CIRCLE" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let c = Point::new2d(f(&m, 10), f(&m, 20));
            let r = f(&m, 40);
            if r <= 1e-12 {
                return None;
            }
            let mut entity = make_circle(c, r);
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "ARC" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let c = Point::new2d(f(&m, 10), f(&m, 20));
            let r = f(&m, 40);
            if r <= 1e-12 {
                return None;
            }
            let s = f(&m, 50).to_radians();
            let e = f(&m, 51).to_radians();
            let mut entity = make_arc(c, r, s, e);
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "POINT" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let p = Point::new2d(f(&m, 10), f(&m, 20));
            let mut entity = make_point(p);
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "ELLIPSE" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let c = Point::new2d(f(&m, 10), f(&m, 20));
            let (mx, my) = (f(&m, 11), f(&m, 21));
            let ratio = f(&m, 40);
            let t0 = f(&m, 41);
            let t1 = f_or(&m, 42, std::f64::consts::TAU);
            let a = (mx * mx + my * my).sqrt();
            let rot = my.atan2(mx);
            let b = a * ratio;
            let full = (t0.abs() < 1e-9 && (t1 - std::f64::consts::TAU).abs() < 1e-3)
                || (t0.abs() < 1e-9 && t1.abs() < 1e-9);
            if a > 1e-12 && b > 1e-12 && ratio > 0.0 && ratio <= 1.0 + 1e-9 {
                let entity = if full {
                    make_ellipse(c, a, b, rot)
                } else {
                    // 部分椭圆 → 折线近似（参数为弧度，SDK 参数 0..1 对应整椭圆）
                    let e = Ellipse::new(c, a, b, rot);
                    let steps = 64;
                    let pts: Vec<Point> = (0..=steps)
                        .map(|k| {
                            let t = t0 + (t1 - t0) * k as f64 / steps as f64;
                            e.point_at_parameter(t / std::f64::consts::TAU)
                        })
                        .collect();
                    make_polyline(&pts, false)
                };
                Some((layer_field(&ms), entity, j))
            } else {
                None
            }
        }
        "SOLID" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            // DXF 顶点 1,2,3,4 渲染顺序为 1-2-4-3 → 还原为多边形顺序 1,2,4,3
            let a = Point::new2d(f(&m, 10), f(&m, 20));
            let b = Point::new2d(f(&m, 11), f(&m, 21));
            let c = Point::new2d(f(&m, 13), f(&m, 23));
            let d = Point::new2d(f(&m, 12), f(&m, 22));
            let mut pts = vec![a, b, c, d];
            // 去掉重复尾点（三角形）
            while pts.len() > 3 && pts[pts.len() - 1].distance_to(&pts[pts.len() - 2]) < 1e-12 {
                pts.pop();
            }
            let color = aci_to_rgb(m.get(&62).copied().map(|v| v as i64).unwrap_or(7));
            let entity = make_solid(&pts, color)?;
            Some((layer_field(&ms), entity, j))
        }
        "TEXT" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let content = ms.get(&1).cloned().unwrap_or_default();
            let position = Point::new2d(f(&m, 10), f(&m, 20));
            let height = f_or(&m, 40, 2.5);
            let rotation = f(&m, 50).to_radians();
            let width_factor = f_or(&m, 41, 1.0);
            let font = ms.get(&7).cloned().unwrap_or_else(|| "STANDARD".to_string());
            let mut entity = make_text_entity(content, position, height, rotation, width_factor, font);
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "MTEXT" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            // 组码 3 为附加文本（长文本分段），1 为最后一段
            let content = format!(
                "{}{}",
                ms.get(&3).cloned().unwrap_or_default(),
                ms.get(&1).cloned().unwrap_or_default()
            )
            .replace("\\P", "\n")
            .replace("\\p", "\n");
            let position = Point::new2d(f(&m, 10), f(&m, 20));
            let height = f_or(&m, 40, 2.5);
            let rotation = if m.contains_key(&50) {
                f(&m, 50).to_radians()
            } else if m.contains_key(&11) || m.contains_key(&21) {
                f(&m, 21).atan2(f(&m, 11))
            } else {
                0.0
            };
            let mut entity = make_text_entity(
                content,
                position,
                height,
                rotation,
                f_or(&m, 41, 1.0),
                "STANDARD".to_string(),
            );
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "SPLINE" => {
            let (_m, ms, j) = read_fields(pairs, i + 1);
            let mut pts: Vec<Point> = Vec::new();
            let mut cur_x: Option<f64> = None;
            for k in (i + 1)..j {
                let pk = &pairs[k];
                match pk.code {
                    10 => cur_x = pk.value.parse::<f64>().ok(),
                    20 => {
                        if let Some(x) = cur_x.take() {
                            if let Ok(y) = pk.value.parse::<f64>() {
                                pts.push(Point::new2d(x, y));
                            }
                        }
                    }
                    _ => {}
                }
            }
            let entity = make_spline(&pts)?;
            Some((layer_field(&ms), entity, j))
        }
        "INSERT" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let name = ms.get(&2).cloned().unwrap_or_default();
            if name.is_empty() {
                return None;
            }
            let position = Point::new2d(f(&m, 10), f(&m, 20));
            let scale_x = f_or(&m, 41, 1.0);
            let scale_y = f_or(&m, 42, 1.0);
            let scale_z = f_or(&m, 43, 1.0);
            let rotation = f(&m, 50).to_radians();
            let column_count = f_or(&m, 70, 1.0).max(1.0) as u32;
            let row_count = f_or(&m, 71, 1.0).max(1.0) as u32;
            let column_spacing = f(&m, 44);
            let row_spacing = f(&m, 45);
            let mut entity = make_entity(EntityGeometry::BlockRef {
                block_name: name,
                position,
                scale_x,
                scale_y,
                scale_z,
                rotation,
                column_count,
                row_count,
                column_spacing,
                row_spacing,
            });
            apply_common_props(&mut entity, &m);
            Some((layer_field(&ms), entity, j))
        }
        "LWPOLYLINE" => {
            let mut verts: Vec<(f64, f64)> = Vec::new();
            let mut closed = false;
            let mut cur_x: Option<f64> = None;
            let mut lname = "0".to_string();
            let mut j = i + 1;
            let mut m: HashMap<i32, f64> = HashMap::new();
            while j < n && pairs[j].code != 0 {
                let pj = &pairs[j];
                match pj.code {
                    8 => lname = pj.value.clone(),
                    70 => {
                        closed = pj.value.parse::<f64>().map(|v| (v as i64) & 1 != 0).unwrap_or(false);
                    }
                    10 => cur_x = pj.value.parse::<f64>().ok(),
                    20 => {
                        if let Some(x) = cur_x.take() {
                            if let Ok(y) = pj.value.parse::<f64>() {
                                verts.push((x, y));
                            }
                        }
                    }
                    62 | 60 => {
                        if let Ok(v) = pj.value.parse::<f64>() {
                            m.insert(pj.code, v);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            if verts.len() < 2 {
                return None;
            }
            let pts: Vec<Point> = verts.iter().map(|(x, y)| Point::new2d(*x, *y)).collect();
            let mut entity = make_polyline(&pts, closed);
            apply_common_props(&mut entity, &m);
            Some((if lname.is_empty() { "0".to_string() } else { lname }, entity, j))
        }
        "POLYLINE" => {
            let (m, ms, j) = read_fields(pairs, i + 1);
            let closed = (f(&m, 70) as i64) & 1 != 0;
            let lname = layer_field(&ms);
            let mut verts: Vec<(f64, f64)> = Vec::new();
            let mut k = j;
            while k < n && pairs[k].code == 0 && pairs[k].value == "VERTEX" {
                let (vf, _vs, nk) = read_fields(pairs, k + 1);
                verts.push((f(&vf, 10), f(&vf, 20)));
                k = nk;
            }
            if verts.len() < 2 {
                return None;
            }
            let pts: Vec<Point> = verts.iter().map(|(x, y)| Point::new2d(*x, *y)).collect();
            Some((lname, make_polyline(&pts, closed), k))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Header,
    Tables,
    Blocks,
    Entities,
}

/// 从 LAYER 表记录中还原图层颜色与可见性（组码 62 为负表示图层关闭/隐藏）
fn apply_layer_record(doc: &mut Document, layer_id: &ObjectId, m: &HashMap<i32, f64>, ms: &HashMap<i32, String>) {
    if let Some(layer) = doc.layers_mut().get_mut(layer_id) {
        if let Some(code) = m.get(&62) {
            let raw = *code as i64;
            let aci = raw.abs().max(1);
            let (r, g, b) = aci_to_rgb(aci);
            layer.set_color(crate::data_structure::Color { red: r, green: g, blue: b });
            if raw < 0 {
                layer.set_visibility(LayerVisibility::Hidden);
            }
        } else if layer.is_hidden() {
            layer.set_visibility(LayerVisibility::Visible);
        }
        if let Some(flags) = m.get(&70) {
            if (*flags as i64) & 1 != 0 {
                layer.set_visibility(LayerVisibility::Frozen);
            }
        }
        // 线宽：组码 370，单位 0.01mm；负值（-1/-2/-3）表示 BYLAYER/BYBLOCK/DEFAULT，忽略
        if let Some(lw) = m.get(&370) {
            if lw.is_finite() && *lw > 0.0 {
                layer.set_line_weight(*lw / 100.0);
            }
        }
        if let Some(lt) = ms.get(&6) {
            let lt = lt.trim().to_ascii_uppercase();
            if !lt.is_empty() && lt != "CONTINUOUS" && lt != "BYLAYER" {
                layer.set_property("linetype", lt);
            }
        }
    }
}

/// 导入 ASCII DXF，返回新文档
///
/// 解析 HEADER（`$INSUNITS` → 文档单位）、TABLES/LAYER（图层名、颜色、可见性）、BLOCKS（块定义）、
/// ENTITIES（LINE / CIRCLE / ARC / POINT / ELLIPSE / SOLID / LWPOLYLINE / POLYLINE / TEXT /
/// MTEXT / SPLINE / INSERT）。图层名不存在时新建图层；DXF 默认图层 "0" 映射到 ModelSpace。
/// - `src`：完整的 ASCII DXF 文本，非 UTF-8 内容请在调用前自行解码。
/// 返回新建的 Document；文本为空或未识别出任何实体时返回错误描述。
/// 被跳过的内容：HATCH、DIMENSION、3DFACE、VIEWPORT 等未支持实体；椭圆弧以 64 段折线近似。
///
/// # 示例
/// ```
/// use cadrs::io::dxf::import;
///
/// let text = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n11\n1.0\n21\n1.0\n0\nENDSEC\n0\nEOF\n";
/// let doc = import(text).unwrap();
/// assert_eq!(doc.entity_count(), 1);
/// ```
pub fn import(src: &str) -> Result<Document, String> {
    let pairs = parse_pairs(src);
    if pairs.is_empty() {
        return Err("Empty file or not an ASCII DXF".to_string());
    }
    let mut doc = Document::new("imported".to_string());
    // DXF 默认图层 "0" 映射到 ModelSpace
    let mut layer_ids: HashMap<String, ObjectId> = HashMap::new();
    layer_ids.insert("0".to_string(), doc.model_space().clone());
    let n = pairs.len();
    let mut section = Section::None;
    // 当前正在解析的块：(名称, 基点, 实体列表)
    let mut current_block: Option<(String, Point, Vec<(String, Entity)>)> = None;
    // 是否出现过 ENTITIES 段：有该段即视为合法 DXF（允许 0 个实体，如空图纸导出后再回读）
    let mut saw_entities = false;
    let mut i = 0;

    while i < n {
        let p = &pairs[i];
        // HEADER 变量以组码 9 开头，不是 code==0 的记录，需要单独扫描
        if section == Section::Header && p.code == 9 && p.value == "$INSUNITS" {
            let mut k = i + 1;
            while k < n && pairs[k].code != 9 && pairs[k].code != 0 {
                if pairs[k].code == 70 {
                    if let Ok(code) = pairs[k].value.parse::<i32>() {
                        if let Some(units) = insunits_to_units(code) {
                            doc.set_units(units);
                        }
                    }
                }
                k += 1;
            }
            i = k;
            continue;
        }
        if p.code != 0 {
            i += 1;
            continue;
        }
        match p.value.as_str() {
            "SECTION" => {
                if i + 1 < n && pairs[i + 1].code == 2 {
                    section = match pairs[i + 1].value.as_str() {
                        "HEADER" => Section::Header,
                        "TABLES" => Section::Tables,
                        "BLOCKS" => Section::Blocks,
                        "ENTITIES" => {
                            saw_entities = true;
                            Section::Entities
                        }
                        _ => Section::None,
                    };
                    i += 2;
                    continue;
                }
            }
            "ENDSEC" => {
                section = Section::None;
                i += 1;
                continue;
            }
            "EOF" => break,
            "ENDTAB" => {
                i += 1;
                continue;
            }
            _ => {}
        }

        match section {
            Section::Tables => {
                if p.value == "LAYER" {
                    let (m, ms, j) = read_fields(&pairs, i + 1);
                    let name = ms.get(&2).cloned().unwrap_or_default();
                    if !name.is_empty() && name != "0" {
                        let id = resolve_layer(&mut doc, &mut layer_ids, &name);
                        apply_layer_record(&mut doc, &id, &m, &ms);
                    } else if name == "0" {
                        let id = doc.model_space().clone();
                        apply_layer_record(&mut doc, &id, &m, &ms);
                    }
                    i = j;
                    continue;
                }
            }
            Section::Blocks => {
                if p.value == "BLOCK" {
                    let (m, ms, j) = read_fields(&pairs, i + 1);
                    let name = ms.get(&2).cloned().unwrap_or_default();
                    let origin = Point::new2d(f(&m, 10), f(&m, 20));
                    current_block = Some((name, origin, Vec::new()));
                    i = j;
                    continue;
                }
                if p.value == "ENDBLK" {
                    let (_m, _ms, j) = read_fields(&pairs, i + 1);
                    if let Some((name, origin, items)) = current_block.take() {
                        if !name.is_empty() {
                            let mut block = Block::new(name);
                            block.set_origin(origin);
                            for (lname, mut entity) in items {
                                let id = resolve_layer(&mut doc, &mut layer_ids, &lname);
                                entity.layer_id = id;
                                block.add_entity(entity);
                            }
                            doc.add_block(block);
                        }
                    }
                    i = j;
                    continue;
                }
                if let Some((lname, entity, next)) = parse_entity(&pairs, i) {
                    if let Some((_, _, items)) = current_block.as_mut() {
                        items.push((lname, entity));
                    }
                    i = next;
                    continue;
                }
            }
            Section::Entities => {
                if let Some((lname, entity, next)) = parse_entity(&pairs, i) {
                    add_to_layer(&mut doc, &mut layer_ids, &lname, entity);
                    i = next;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if !saw_entities {
        return Err("No ENTITIES section found: not a recognizable ASCII DXF".to_string());
    }
    Ok(doc)
}

/// ASCII DXF (R12) 导入器
/// 无状态的零尺寸类型，所有导入逻辑都在 [`import`] 中；文件读取与解码由 trait 方法完成。
#[derive(Debug, Clone, Copy)]
pub struct DXFImporter;

impl DXFImporter {
    /// 创建 DXF 导入器。
    /// 无字段可初始化，返回的实例可跨线程共享并重复使用。
    pub fn new() -> Self {
        Self
    }
}

impl Default for DXFImporter {
    fn default() -> Self {
        Self::new()
    }
}

impl Importer for DXFImporter {
    fn can_import(&self, extension: &str) -> bool {
        extension.to_lowercase() == "dxf"
    }

    fn import_from_file(&self, filename: &str) -> Result<Document, ImportError> {
        let content = std::fs::read_to_string(filename)
            .map_err(|e| ImportError::Io(e.to_string()))?;
        self.import_from_bytes(content.as_bytes(), "dxf")
    }

    fn import_from_bytes(&self, data: &[u8], extension: &str) -> Result<Document, ImportError> {
        if !self.can_import(extension) {
            return Err(ImportError::UnsupportedFormat(extension.to_string()));
        }
        let content = String::from_utf8_lossy(data);
        import(&content).map_err(ImportError::ParseError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::Color;
    use crate::io::Importer;

    #[test]
    fn test_dxf_importer_can_import() {
        let importer = DXFImporter::new();
        assert!(importer.can_import("dxf"));
        assert!(importer.can_import("DXF"));
        assert!(!importer.can_import("svg"));
    }

    #[test]
    fn test_dxf_export_import_roundtrip() {
        let mut doc = Document::new("test".to_string());
        doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0)));
        doc.add_entity(make_circle(Point::new2d(5.0, 5.0), 2.0));

        let text = export(&doc);
        assert!(text.contains("LINE"));
        assert!(text.contains("CIRCLE"));
        assert!(text.contains("AC1009"));

        let imported = import(&text).unwrap();
        assert_eq!(imported.entity_count(), 2);
    }

    #[test]
    fn test_dxf_import_rejects_empty() {
        assert!(import("").is_err());
    }

    #[test]
    fn test_dxf_roundtrip_all_basic_entities() {
        let mut doc = Document::new("all".to_string());
        doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0)));
        doc.add_entity(make_circle(Point::new2d(5.0, 5.0), 3.0));
        doc.add_entity(make_arc(Point::new2d(1.0, 1.0), 2.0, 0.0, std::f64::consts::FRAC_PI_2));
        doc.add_entity(make_point(Point::new2d(7.0, 8.0)));
        doc.add_entity(make_polyline(
            &[Point::new2d(0.0, 0.0), Point::new2d(1.0, 0.0), Point::new2d(1.0, 1.0)],
            true,
        ));
        doc.add_entity(make_solid(
            &[Point::new2d(0.0, 0.0), Point::new2d(2.0, 0.0), Point::new2d(2.0, 2.0)],
            (255, 0, 0),
        ).unwrap());

        let text = export(&doc);
        let imported = import(&text).unwrap();
        assert_eq!(imported.entity_count(), 6);

        let count = |doc: &Document, ty: crate::data_structure::EntityType| {
            doc.entities().values().filter(|e| e.entity_type == ty).count()
        };
        use crate::data_structure::EntityType;
        assert_eq!(count(&imported, EntityType::Line), 1);
        assert_eq!(count(&imported, EntityType::Circle), 1);
        assert_eq!(count(&imported, EntityType::Arc), 1);
        assert_eq!(count(&imported, EntityType::Point), 1);
        assert_eq!(count(&imported, EntityType::Polyline), 1);
        assert_eq!(count(&imported, EntityType::Solid), 1);
    }

    #[test]
    fn test_dxf_roundtrip_layers_color_visibility() {
        let mut doc = Document::new("layers".to_string());
        let mut walls = Layer::new("Walls".to_string());
        walls.set_color(Color { red: 255, green: 0, blue: 0 });
        let walls_id = doc.add_layer(walls);
        let mut hidden = Layer::new("HiddenNotes".to_string());
        hidden.set_visibility(LayerVisibility::Hidden);
        let hidden_id = doc.add_layer(hidden);

        let mut l1 = make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0));
        l1.layer_id = walls_id;
        doc.add_entity(l1);
        let mut l2 = make_line(Point::new2d(0.0, 5.0), Point::new2d(10.0, 5.0));
        l2.layer_id = hidden_id;
        doc.add_entity(l2);
        // 实体级颜色覆盖
        let mut l3 = make_line(Point::new2d(0.0, 9.0), Point::new2d(10.0, 9.0));
        l3.set_property("color".to_string(), "5".to_string());
        doc.add_entity(l3);

        let text = export(&doc);
        assert!(text.contains("Walls"));
        let imported = import(&text).unwrap();

        let find = |doc: &Document, name: &str| -> Option<Layer> {
            doc.layers().values().find(|l| l.name() == name).cloned()
        };
        let walls_l = find(&imported, "Walls").expect("Walls layer");
        assert_eq!((walls_l.color().red, walls_l.color().green, walls_l.color().blue), (255, 0, 0));
        let hidden_l = find(&imported, "HiddenNotes").expect("HiddenNotes layer");
        assert!(hidden_l.is_hidden());

        let colored = imported
            .entities()
            .values()
            .find(|e| e.get_property("color").is_some())
            .expect("color override preserved");
        assert_eq!(colored.get_property("color").unwrap(), "5");
    }

    #[test]
    fn test_dxf_roundtrip_blocks_and_insert() {
        let mut doc = Document::new("blocks".to_string());
        let mut block = Block::new("Door".to_string());
        block.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(0.0, 2.0)));
        block.add_entity(make_arc(Point::new2d(0.0, 0.0), 2.0, 0.0, std::f64::consts::FRAC_PI_2));
        doc.add_block(block);

        let insert = make_entity(EntityGeometry::BlockRef {
            block_name: "Door".to_string(),
            position: Point::new2d(100.0, 50.0),
            scale_x: 1.0,
            scale_y: 1.0,
            scale_z: 1.0,
            rotation: 0.5,
            column_count: 1,
            row_count: 1,
            column_spacing: 0.0,
            row_spacing: 0.0,
        });
        doc.add_entity(insert);

        let text = export(&doc);
        assert!(text.contains("BLOCK"));
        assert!(text.contains("INSERT"));
        assert!(text.contains("Door"));

        let imported = import(&text).unwrap();
        assert_eq!(imported.block_count(), 1);
        let b = imported.blocks().values().next().unwrap();
        assert_eq!(b.name(), "Door");
        assert_eq!(b.entity_count(), 2);

        assert_eq!(imported.entity_count(), 1);
        let e = imported.entities().values().next().unwrap();
        match e.geometry() {
            EntityGeometry::BlockRef { block_name, position, rotation, .. } => {
                assert_eq!(block_name, "Door");
                assert!((position.x - 100.0).abs() < 1e-9);
                assert!((position.y - 50.0).abs() < 1e-9);
                assert!((rotation - 0.5).abs() < 1e-5, "rotation {}", rotation);
            }
            other => panic!("expected BlockRef, got {:?}", other),
        }
    }

    #[test]
    fn test_dxf_roundtrip_text() {
        let mut doc = Document::new("text".to_string());
        let entity = make_text_entity(
            "Hello CAD".to_string(),
            Point::new2d(12.5, 7.5),
            3.5,
            0.25,
            0.8,
            "Arial".to_string(),
        );
        doc.add_entity(entity);

        let text = export(&doc);
        assert!(text.contains("TEXT"));
        assert!(text.contains("Hello CAD"));

        let imported = import(&text).unwrap();
        assert_eq!(imported.entity_count(), 1);
        match imported.entities().values().next().unwrap().geometry() {
            EntityGeometry::Text { content, height, rotation, width_factor, font_name, position, .. } => {
                assert_eq!(content, "Hello CAD");
                assert!((height - 3.5).abs() < 1e-9);
                assert!((rotation - 0.25).abs() < 1e-5, "rotation {}", rotation);
                assert!((width_factor - 0.8).abs() < 1e-9);
                assert_eq!(font_name, "Arial");
                assert!((position.x - 12.5).abs() < 1e-9);
                assert!((position.y - 7.5).abs() < 1e-9);
            }
            other => panic!("expected Text, got {:?}", other),
        }
    }

    #[test]
    fn test_dxf_roundtrip_ellipse_decomposed_to_polyline() {
        let mut doc = Document::new("ellipse".to_string());
        doc.add_entity(make_ellipse(Point::new2d(0.0, 0.0), 10.0, 5.0, 0.3));
        let text = export(&doc);
        let imported = import(&text).unwrap();
        assert_eq!(imported.entity_count(), 1);
        match imported.entities().values().next().unwrap().geometry() {
            EntityGeometry::Polyline(p) => assert!(p.vertices.len() >= 32),
            other => panic!("expected decomposed polyline, got {:?}", other),
        }
    }

    #[test]
    fn test_dxf_import_lwpolyline_and_numeric_layer() {
        let src = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n1\n70\n1\n10\n0.0\n20\n0.0\n10\n5.0\n20\n0.0\n10\n5.0\n20\n4.0\n0\nENDSEC\n0\nEOF\n";
        let doc = import(src).unwrap();
        assert_eq!(doc.entity_count(), 1);
        let e = doc.entities().values().next().unwrap();
        let layer = doc.get_layer(&e.layer_id).expect("numeric layer name preserved");
        assert_eq!(layer.name(), "1");
        match e.geometry() {
            EntityGeometry::Polyline(p) => {
                assert_eq!(p.vertices.len(), 3);
                assert!(p.is_closed);
            }
            other => panic!("expected Polyline, got {:?}", other),
        }
    }

    #[test]
    fn test_dxf_import_spline_and_mtext() {
        let src = "0\nSECTION\n2\nENTITIES\n0\nSPLINE\n8\n0\n70\n0\n71\n3\n10\n0.0\n20\n0.0\n10\n1.0\n20\n2.0\n10\n3.0\n20\n2.0\n10\n4.0\n20\n0.0\n0\nMTEXT\n8\n0\n10\n1.0\n20\n2.0\n40\n2.5\n1\nLine1\\PLine2\n0\nENDSEC\n0\nEOF\n";
        let doc = import(src).unwrap();
        assert_eq!(doc.entity_count(), 2);
        let has_spline = doc.entities().values().any(|e| matches!(e.geometry(), EntityGeometry::BSpline(_)));
        let has_text = doc.entities().values().any(|e| match e.geometry() {
            EntityGeometry::Text { content, .. } => content == "Line1\nLine2",
            _ => false,
        });
        assert!(has_spline, "spline entity imported");
        assert!(has_text, "mtext converted to multiline text");
    }

    #[test]
    fn test_dxf_header_units_and_extents() {
        let mut doc = Document::new("hdr".to_string());
        doc.set_units(Units::Meters);
        doc.add_entity(make_line(Point::new2d(1.0, 2.0), Point::new2d(11.0, 22.0)));
        let text = export(&doc);
        assert!(text.contains("$INSUNITS"));
        assert!(text.contains("$EXTMIN"));
        assert!(text.contains("$EXTMAX"));

        let imported = import(&text).unwrap();
        assert_eq!(imported.units(), Units::Meters);
    }

    #[test]
    fn test_dxf_aci_roundtrip_and_helpers() {
        assert_eq!(aci_to_rgb(1), (255, 0, 0));
        assert_eq!(aci_to_rgb(5), (0, 0, 255));
        assert_eq!(aci_to_rgb(999), (255, 255, 255));
        assert_eq!(rgb_to_aci((255, 0, 0)), 1);
        assert_eq!(rgb_to_aci((0, 0, 255)), 5);
        assert_eq!(rgb_to_aci((250, 250, 250)), 7);
    }

    #[test]
    fn test_dxf_import_skips_unknown_entities() {
        let src = "0\nSECTION\n2\nENTITIES\n0\nHATCH\n8\n0\n2\nSOLID\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n3\n21\n4\n0\nENDSEC\n0\nEOF\n";
        let doc = import(src).unwrap();
        assert_eq!(doc.entity_count(), 1);
    }
}