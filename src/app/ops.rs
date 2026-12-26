//! op 引擎：CLI `apply` / `run` / `shell`、单条命令与 C ABI 共用的统一操作层。
//!
//! 每个 op 是一个带 `op` 字段的 JSON 对象，例如
//! `{"op":"draw.circle","center":[100,60],"radius":30,"as":"c1"}`。
//! [`exec_op`] 执行单条 op 并返回 `data` 载荷；[`exec_single`] 在事务中执行单条 op（失败回滚）；
//! [`exec_batch`] 执行 `{"ops":[...]}` 批量（任一步失败整批回滚并报告 `op_index`）。
//!
//! 约定：坐标单位为世界单位，角度参数一律用**度**（内部换算为弧度）；颜色接受 `#RRGGBB`、
//! 6 位十六进制、`[r,g,b]`（0~255）或 ACI 索引（1~255）；点可用 `[x,y]`、`{"x":..,"y":..}`
//! 或字符串 `"x,y"` 表示，多点还可用 `"x1,y1 x2,y2 ..."` 字符串。

use serde_json::{json, Map, Value};

use crate::constraint::constraint_solver::{
    ArcConstraint, CircleConstraint, ConstrainedEntity, ConstraintSystem, CurveConstraint,
    DimensionalConstraint, EntityType as SolverEntityType, GeometricConstraint, LineConstraint,
    PointConstraint, SolverSettings,
};
use crate::data_structure::{
    clone_with_new_id, make_arc, make_circle, make_ellipse, make_hatch, make_line, make_point,
    make_polyline, make_solid, make_spline, Block, BoundaryType, Color, Entity, EntityGeometry,
    EntityType, Layer, LayerVisibility, ObjectId, TextAlignment, TextStyle, Units,
};
use crate::geometry::algorithms::{extend_line, offset_line, trim_line_at_point};
use crate::geometry::{Line, Point};
use crate::io::dxf::{aci_to_rgb, rgb_to_aci};
use crate::math::{Transform2D, Vector2};
use crate::render::viewport::Viewport;

use super::error::{AppError, AppResult, E_NOT_FOUND, E_UNKNOWN_OP, E_UNSUPPORTED, E_USAGE};
use super::state::{ConstraintRecord, DrawingFile, ViewState};

// ============================================================================
// 参数解析辅助
// ============================================================================

fn get<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

fn num_value(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    match get(args, key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

fn req_str(args: &Value, key: &str) -> AppResult<String> {
    opt_str(args, key).ok_or_else(|| AppError::bad_arg(format!("缺少参数 '{key}'")))
}

fn opt_f64(args: &Value, key: &str) -> AppResult<Option<f64>> {
    match get(args, key) {
        None => Ok(None),
        Some(v) => match num_value(v) {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是有限数值"))),
        },
    }
}

fn req_f64(args: &Value, key: &str) -> AppResult<f64> {
    opt_f64(args, key)?.ok_or_else(|| AppError::bad_arg(format!("缺少参数 '{key}'")))
}

fn opt_usize(args: &Value, key: &str) -> AppResult<Option<usize>> {
    match opt_f64(args, key)? {
        None => Ok(None),
        Some(x) if x >= 0.0 && (x.fract()).abs() < 1e-9 => Ok(Some(x as usize)),
        Some(_) => Err(AppError::bad_arg(format!("参数 '{key}' 必须是非负整数"))),
    }
}

fn opt_bool(args: &Value, key: &str) -> AppResult<Option<bool>> {
    match get(args, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Ok(Some(true)),
            "false" | "off" | "no" | "0" => Ok(Some(false)),
            _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是布尔值（true/false/on/off）"))),
        },
        Some(Value::Number(n)) => Ok(Some(n.as_f64().unwrap_or(0.0) != 0.0)),
        _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是布尔值"))),
    }
}

fn flag(args: &Value, key: &str) -> bool {
    opt_bool(args, key).ok().flatten().unwrap_or(false)
}

fn parse_xy_str(s: &str) -> AppResult<[f64; 2]> {
    let parts: Vec<&str> = s.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).collect();
    if parts.len() < 2 {
        return Err(AppError::bad_arg(format!("无法解析坐标 '{s}'，期望 'x,y'")));
    }
    let x = parts[0].parse::<f64>().map_err(|_| AppError::bad_arg(format!("坐标 '{s}' 的 x 不是数值")))?;
    let y = parts[1].parse::<f64>().map_err(|_| AppError::bad_arg(format!("坐标 '{s}' 的 y 不是数值")))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(AppError::bad_arg(format!("坐标 '{s}' 含非有限数值")));
    }
    Ok([x, y])
}

fn parse_xy_value(v: &Value) -> AppResult<[f64; 2]> {
    match v {
        Value::String(s) => parse_xy_str(s),
        Value::Array(a) => {
            if a.len() == 2 {
                match (num_value(&a[0]), num_value(&a[1])) {
                    (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok([x, y]),
                    _ => Err(AppError::bad_arg("坐标数组必须是两个数值 [x, y]")),
                }
            } else if a.len() >= 3 && a.len() <= 4 {
                // 兼容 [x, y, w, h] 窗口之类不作为点使用
                Err(AppError::bad_arg("坐标数组必须恰好包含 2 个数值 [x, y]"))
            } else {
                Err(AppError::bad_arg("坐标数组必须恰好包含 2 个数值 [x, y]"))
            }
        }
        Value::Object(m) => {
            let x = m.get("x").and_then(num_value);
            let y = m.get("y").and_then(num_value);
            match (x, y) {
                (Some(x), Some(y)) => Ok([x, y]),
                _ => Err(AppError::bad_arg("坐标对象必须包含数值字段 x 与 y")),
            }
        }
        _ => Err(AppError::bad_arg("无法解析坐标，期望 [x,y]、{\"x\":..,\"y\":..} 或 \"x,y\"")),
    }
}

fn opt_point(args: &Value, key: &str) -> AppResult<Option<[f64; 2]>> {
    match get(args, key) {
        None => Ok(None),
        Some(v) => Ok(Some(parse_xy_value(v)?)),
    }
}

fn req_point(args: &Value, key: &str) -> AppResult<[f64; 2]> {
    opt_point(args, key)?.ok_or_else(|| AppError::bad_arg(format!("缺少坐标参数 '{key}'（如 \"10,20\" 或 [10,20]）")))
}

fn opt_points(args: &Value, keys: &[&str]) -> AppResult<Option<Vec<[f64; 2]>>> {
    let Some(v) = keys.iter().find_map(|k| get(args, k)) else { return Ok(None) };
    match v {
        Value::String(s) => {
            let tokens: Vec<&str> = s.split(|c: char| c.is_whitespace() || c == ';').filter(|t| !t.is_empty()).collect();
            let mut out = Vec::with_capacity(tokens.len());
            for t in tokens {
                out.push(parse_xy_str(t)?);
            }
            Ok(Some(out))
        }
        Value::Array(a) => {
            if a.len() == 2 && a.iter().all(|x| x.is_number()) {
                return Ok(Some(vec![parse_xy_value(v)?]));
            }
            let mut out = Vec::with_capacity(a.len());
            for item in a {
                out.push(parse_xy_value(item)?);
            }
            Ok(Some(out))
        }
        Value::Object(_) => Ok(Some(vec![parse_xy_value(v)?])),
        _ => Err(AppError::bad_arg(format!("无法解析点列表参数 '{}'", keys[0]))),
    }
}

fn req_points(args: &Value, keys: &[&str]) -> AppResult<Vec<[f64; 2]>> {
    opt_points(args, keys)?.ok_or_else(|| AppError::bad_arg(format!("缺少点列表参数 '{}'", keys[0])))
}

/// 解析字符串列表：JSON 数组（元素可为字符串或数字）或逗号分隔字符串。
fn opt_string_list(args: &Value, key: &str) -> AppResult<Option<Vec<String>>> {
    match get(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(
            s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
        )),
        Some(Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for item in a {
                match item {
                    Value::String(s) => out.push(s.clone()),
                    Value::Number(n) => out.push(n.to_string()),
                    _ => return Err(AppError::bad_arg(format!("参数 '{key}' 的元素必须是字符串"))),
                }
            }
            Ok(Some(out))
        }
        Some(Value::Number(n)) => Ok(Some(vec![n.to_string()])),
        _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是字符串数组或逗号分隔字符串"))),
    }
}


fn parse_color_str(s: &str) -> AppResult<(u8, u8, u8)> {
    let t = s.trim();
    let hex = t.strip_prefix('#').unwrap_or(t);
    if t.starts_with('#') || (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())) {
        if let Some(rgb) = crate::render::frame::parse_hex_color(t) {
            return Ok((rgb[0], rgb[1], rgb[2]));
        }
        return Err(AppError::bad_arg(format!("无法解析颜色 '{s}'，期望 #RRGGBB")));
    }
    if let Ok(aci) = t.parse::<i64>() {
        if (1..=255).contains(&aci) {
            return Ok(aci_to_rgb(aci));
        }
    }
    Err(AppError::bad_arg(format!("无法解析颜色 '{s}'，期望 #RRGGBB 或 ACI 索引 1~255")))
}

fn parse_color_value(v: &Value) -> AppResult<(u8, u8, u8)> {
    match v {
        Value::String(s) => parse_color_str(s),
        Value::Number(n) => {
            let aci = n.as_i64().unwrap_or(0);
            if (1..=255).contains(&aci) {
                Ok(aci_to_rgb(aci))
            } else {
                Err(AppError::bad_arg("ACI 颜色索引必须在 1~255 之间"))
            }
        }
        Value::Array(a) if a.len() == 3 => {
            let mut rgb = [0u8; 3];
            for (i, item) in a.iter().enumerate() {
                let v = num_value(item).ok_or_else(|| AppError::bad_arg("RGB 数组元素必须是数值"))?;
                if !(0.0..=255.0).contains(&v) {
                    return Err(AppError::bad_arg("RGB 分量必须在 0~255 之间"));
                }
                rgb[i] = v.round() as u8;
            }
            Ok((rgb[0], rgb[1], rgb[2]))
        }
        _ => Err(AppError::bad_arg("颜色必须是 #RRGGBB、ACI 索引或 [r,g,b]")),
    }
}

fn opt_color(args: &Value, key: &str) -> AppResult<Option<(u8, u8, u8)>> {
    match get(args, key) {
        None => Ok(None),
        Some(v) => Ok(Some(parse_color_value(v)?)),
    }
}

fn hex_color(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

/// 把颜色写入实体属性：`true_color` 保存精确 `#RRGGBB`，`color` 保存 DXF 兼容的 ACI 索引。
fn apply_color_props(entity: &mut Entity, rgb: (u8, u8, u8)) {
    entity.set_property("color".to_string(), rgb_to_aci(rgb).to_string());
    entity.set_property("true_color".to_string(), hex_color(rgb));
}

fn pt(p: [f64; 2]) -> Point {
    Point::new2d(p[0], p[1])
}

fn deg2rad(d: f64) -> f64 {
    d.to_radians()
}

fn geometry_kind(geometry: &EntityGeometry) -> &'static str {
    match geometry {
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

fn entity_type_kind(e: &Entity) -> &'static str {
    geometry_kind(e.geometry())
}

fn layer_name_of(file: &DrawingFile, entity: &Entity) -> String {
    file.doc
        .get_layer(&entity.layer_id)
        .map(|l| l.name().to_string())
        .unwrap_or_else(|| "0".to_string())
}

// ============================================================================
// 实体登记 / 别名
// ============================================================================

/// 为新实体设置图层（`layer` 参数或当前图层）、可选颜色覆盖，加入文档并分配别名。
fn add_new_entity(file: &mut DrawingFile, mut entity: Entity, args: &Value, skip_color: bool) -> AppResult<Value> {
    let layer_param = opt_str(args, "layer");
    let lid = file.target_layer(layer_param.as_deref())?;
    entity.set_layer_id(lid.clone());
    if !skip_color {
        if let Some(rgb) = opt_color(args, "color")? {
            apply_color_props(&mut entity, rgb);
        }
    }
    // 通用绘图属性：线型（DASHED/HIDDEN/CENTER/DASHDOT/DOTTED/PHANTOM/CONTINUOUS 等，
    // 实体级覆盖图层线型）与线宽（毫米，渲染为 0.25mm = 1px）。
    if let Some(lt) = opt_str(args, "linetype").or_else(|| opt_str(args, "line_type")) {
        let lt = lt.trim().to_ascii_uppercase();
        if !lt.is_empty() {
            entity.properties.insert("linetype".to_string(), lt);
        }
    }
    if let Some(lw) = opt_f64(args, "line_weight")? {
        if lw.is_finite() && lw > 0.0 {
            entity.properties.insert("line_weight".to_string(), lw.to_string());
        }
    }
    let kind = entity_type_kind(&entity);
    let id = file.doc.add_entity(entity);
    let as_alias = opt_str(args, "as");
    let alias = file.assign_alias(&id, as_alias.as_deref())?;
    let layer_name = file.doc.get_layer(&lid).map(|l| l.name().to_string()).unwrap_or_default();
    Ok(json!({"alias": alias, "id": id.to_string(), "type": kind, "layer": layer_name}))
}

/// 解析目标列表：`targets`（数组/逗号串）或单个 `target`。
fn targets_from_args(file: &DrawingFile, args: &Value) -> AppResult<Vec<ObjectId>> {
    let tokens: Vec<String> = if let Some(list) = opt_string_list(args, "targets")? {
        list
    } else if let Some(t) = opt_str(args, "target") {
        vec![t]
    } else {
        Vec::new()
    };
    if tokens.is_empty() {
        return Err(AppError::bad_arg("缺少目标实体参数 'targets'（别名或 UUID 列表）"));
    }
    file.resolve_many(&tokens)
}

fn remove_entity_and_aliases(file: &mut DrawingFile, id: &ObjectId) {
    file.doc.remove_entity(id);
    let id_str = id.to_string();
    file.cli.aliases.retain(|_, v| *v != id_str);
}

fn entity_ref_json(file: &DrawingFile, id: &ObjectId) -> Value {
    match file.doc.get_entity(id) {
        Some(e) => json!({
            "alias": file.alias_for(id),
            "id": id.to_string(),
            "type": entity_type_kind(e),
            "layer": layer_name_of(file, e),
        }),
        None => json!({"alias": file.alias_for(id), "id": id.to_string()}),
    }
}

// ============================================================================
// 几何辅助（编辑操作）
// ============================================================================

fn translate_entity(e: &mut Entity, dx: f64, dy: f64) {
    let t = Transform2D { translation: Vector2::new(dx, dy), rotation: 0.0, scale: Vector2::new(1.0, 1.0) };
    crate::edit::entity_transform::transform_entity(e, &t);
    if let EntityGeometry::BlockRef { position, .. } = e.geometry_mut() {
        position.x += dx;
        position.y += dy;
    }
}

fn rotate_entity(e: &mut Entity, center: [f64; 2], angle: f64) {
    let c = pt(center);
    let t = crate::edit::entity_transform::rotate_about(c, angle);
    crate::edit::entity_transform::transform_entity(e, &t);
    if let EntityGeometry::BlockRef { position, rotation, .. } = e.geometry_mut() {
        let (s, co) = angle.sin_cos();
        let (dx, dy) = (position.x - c.x, position.y - c.y);
        position.x = c.x + dx * co - dy * s;
        position.y = c.y + dx * s + dy * co;
        *rotation += angle;
    }
}

fn scale_entity(e: &mut Entity, center: [f64; 2], k: f64) {
    let c = pt(center);
    let t = crate::edit::entity_transform::scale_about(c, k);
    crate::edit::entity_transform::transform_entity(e, &t);
    if let EntityGeometry::BlockRef { position, scale_x, scale_y, scale_z, .. } = e.geometry_mut() {
        position.x = c.x + (position.x - c.x) * k;
        position.y = c.y + (position.y - c.y) * k;
        *scale_x *= k;
        *scale_y *= k;
        *scale_z *= k;
    }
}

/// 实体参考点（用于 `edit.move --to`）：点自身、直线起点、圆/弧/椭圆中心、多段线首顶点等。
fn anchor_point(e: &Entity) -> Point {
    match e.geometry() {
        EntityGeometry::Point(p) => *p,
        EntityGeometry::Line(l) => l.start,
        EntityGeometry::Circle(c) => c.center,
        EntityGeometry::Arc(a) => a.center,
        EntityGeometry::Ellipse(el) => el.center,
        EntityGeometry::Polyline(p) => p.vertices.first().map(|v| Point::new2d(v.x, v.y)).unwrap_or_else(Point::origin),
        EntityGeometry::BSpline(s) => s.control_points().first().copied().unwrap_or_else(Point::origin),
        EntityGeometry::NURBS(n) => n.control_points().first().copied().unwrap_or_else(Point::origin),
        EntityGeometry::Text { position, .. } => *position,
        EntityGeometry::Dimension { definition_point, .. } => *definition_point,
        EntityGeometry::BlockRef { position, .. } => *position,
        EntityGeometry::Solid { points, .. } => points[0],
        EntityGeometry::Hatch { boundary_paths, .. } => boundary_paths
            .first()
            .and_then(|bp| bp.edges.first())
            .map(|e| e.start_point)
            .unwrap_or_else(Point::origin),
    }
}

fn circumcenter(a: Point, b: Point, c: Point) -> Option<(Point, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.x * a.x + a.y * a.y;
    let b2 = b.x * b.x + b.y * b.y;
    let c2 = c.x * c.x + c.y * c.y;
    let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
    let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let center = Point::new2d(ux, uy);
    let r = ((a.x - ux).powi(2) + (a.y - uy).powi(2)).sqrt();
    Some((center, r))
}

fn norm_angle(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let m = a % t;
    if m < 0.0 { m + t } else { m }
}

fn seg_intersection(a1: Point, a2: Point, b1: Point, b2: Point) -> Option<Point> {
    let d1x = a2.x - a1.x;
    let d1y = a2.y - a1.y;
    let d2x = b2.x - b1.x;
    let d2y = b2.y - b1.y;
    let den = d1x * d2y - d1y * d2x;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((b1.x - a1.x) * d2y - (b1.y - a1.y) * d2x) / den;
    Some(Point::new2d(a1.x + t * d1x, a1.y + t * d1y))
}

// ============================================================================
// 约束构建
// ============================================================================

/// 18 种约束类型名（规范名）。
pub const CONSTRAINT_KINDS: &[&str] = &[
    "coincident",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "tangent",
    "concentric",
    "equal-length",
    "equal-radius",
    "midpoint",
    "point-on-line",
    "point-on-circle",
    "point-on-arc",
    "symmetric",
    "angle",
    "collinear",
    "parallel-x",
    "parallel-y",
];

fn norm_constraint_kind(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace('_', "-")
}

fn validate_constraint(file: &DrawingFile, kind: &str, ids: &[ObjectId], value: Option<f64>) -> AppResult<()> {
    let geos: Vec<&EntityGeometry> = ids
        .iter()
        .map(|id| file.doc.get_entity(id).map(|e| e.geometry()).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}"))))
        .collect::<AppResult<Vec<_>>>()?;
    let is_point = |i: usize| matches!(geos.get(i), Some(EntityGeometry::Point(_)));
    let is_line = |i: usize| matches!(geos.get(i), Some(EntityGeometry::Line(_)));
    let is_circle = |i: usize| matches!(geos.get(i), Some(EntityGeometry::Circle(_)));
    let is_arc = |i: usize| matches!(geos.get(i), Some(EntityGeometry::Arc(_)));
    let is_curve = |i: usize| is_line(i) || is_circle(i) || is_arc(i);
    let n = geos.len();
    let bad = |msg: &str| AppError::bad_arg(format!("约束 '{kind}' {msg}"));
    match kind {
        "coincident" => {
            if n != 2 || !is_point(0) || !is_point(1) {
                return Err(bad("需要 2 个 point 实体"));
            }
        }
        "horizontal" | "vertical" => {
            let ok = (n == 1 && is_line(0)) || (n == 2 && is_point(0) && is_point(1));
            if !ok {
                return Err(bad("需要 1 条 line 或 2 个 point 实体"));
            }
        }
        "parallel" | "perpendicular" | "collinear" | "equal-length" | "angle" => {
            if n != 2 || !is_line(0) || !is_line(1) {
                return Err(bad("需要 2 条 line 实体"));
            }
            if kind == "angle" && value.is_none_or(|v| !v.is_finite()) {
                return Err(bad("需要数值参数 value（角度，度）"));
            }
        }
        "tangent" => {
            if n != 2 || !is_curve(0) || !is_curve(1) || (is_line(0) && is_line(1)) {
                return Err(bad("需要 2 条曲线（line/circle/arc），且不能都是 line"));
            }
        }
        "concentric" | "equal-radius" => {
            if n != 2 || !is_circle(0) || !is_circle(1) {
                return Err(bad("需要 2 个 circle 实体"));
            }
        }
        "midpoint" | "point-on-line" => {
            if n != 2 || !is_point(0) || !is_line(1) {
                return Err(bad("需要 [point, line] 两个实体（point 在前）"));
            }
        }
        "point-on-circle" => {
            if n != 2 || !is_point(0) || !is_circle(1) {
                return Err(bad("需要 [point, circle] 两个实体（point 在前）"));
            }
        }
        "point-on-arc" => {
            if n != 2 || !is_point(0) || !is_arc(1) {
                return Err(bad("需要 [point, arc] 两个实体（point 在前）"));
            }
        }
        "symmetric" => {
            if n != 3 || !is_point(0) || !is_point(1) || !is_line(2) {
                return Err(bad("需要 [point, point, line] 三个实体（对称轴 line 在最后）"));
            }
        }
        "parallel-x" | "parallel-y" => {
            if n != 1 || !is_line(0) {
                return Err(bad("需要 1 条 line 实体"));
            }
        }
        _ => {
            return Err(AppError::bad_arg(format!("未知约束类型 '{kind}'")).with_hint(format!(
                "可用类型: {}",
                CONSTRAINT_KINDS.join(", ")
            )));
        }
    }
    Ok(())
}

fn solver_point_constraint(kind: &str, sys: &ConstraintSystem, idx: usize, role: &str) -> AppResult<PointConstraint> {
    match sys.get_entity(idx).map(|e| e.entity_type) {
        Some(SolverEntityType::Point) => Ok(PointConstraint::EntityPoint(idx, 0)),
        Some(other) => Err(AppError::bad_arg(format!(
            "约束 '{kind}' 的 {role} 需要 point 实体，实际是 {:?}",
            other
        ))),
        None => Err(AppError::bad_arg("内部错误：约束引用了未加入求解系统的实体")),
    }
}

fn solver_line_constraint(kind: &str, sys: &ConstraintSystem, idx: usize) -> AppResult<LineConstraint> {
    match sys.get_entity(idx).map(|e| e.entity_type) {
        Some(SolverEntityType::Line) => Ok(LineConstraint::EntityLine(idx)),
        Some(other) => Err(AppError::bad_arg(format!(
            "约束 '{kind}' 需要 line 实体，实际是 {:?}",
            other
        ))),
        None => Err(AppError::bad_arg("内部错误：约束引用了未加入求解系统的实体")),
    }
}

fn solver_circle_constraint(kind: &str, sys: &ConstraintSystem, idx: usize) -> AppResult<CircleConstraint> {
    match sys.get_entity(idx).map(|e| e.entity_type) {
        Some(SolverEntityType::Circle) => Ok(CircleConstraint::EntityCircle(idx)),
        Some(other) => Err(AppError::bad_arg(format!(
            "约束 '{kind}' 需要 circle 实体，实际是 {:?}",
            other
        ))),
        None => Err(AppError::bad_arg("内部错误：约束引用了未加入求解系统的实体")),
    }
}

fn solver_curve_constraint(kind: &str, sys: &ConstraintSystem, idx: usize) -> AppResult<CurveConstraint> {
    match sys.get_entity(idx).map(|e| e.entity_type) {
        Some(SolverEntityType::Line) => Ok(CurveConstraint::Line(LineConstraint::EntityLine(idx))),
        Some(SolverEntityType::Circle) => Ok(CurveConstraint::Circle(CircleConstraint::EntityCircle(idx))),
        Some(SolverEntityType::Arc) => Ok(CurveConstraint::Arc(ArcConstraint::EntityArc(idx))),
        Some(other) => Err(AppError::bad_arg(format!(
            "约束 '{kind}' 需要曲线实体（line/circle/arc），实际是 {:?}",
            other
        ))),
        None => Err(AppError::bad_arg("内部错误：约束引用了未加入求解系统的实体")),
    }
}

// ============================================================================
// 视图解析
// ============================================================================

/// 输出画面默认宽度（像素）。
pub const DEFAULT_WIDTH: f64 = 1200.0;
/// 输出画面默认高度（像素）。
pub const DEFAULT_HEIGHT: f64 = 800.0;
/// extents 适配时四周留白比例。
pub const EXTENTS_PADDING: f64 = 0.06;

/// 解析视图规格为 [`Viewport`]。
///
/// - `view`: `"stored"`（存储视图，默认）、`"extents"`（适配文档外接矩形）、
///   `"window:x,y,w,h"` 或 `"window:x1,y1,x2,y2"` 的窗口规格（见 [`Viewport::zoom_window`] 的语义）；
/// - `window`: 已解析好的窗口 `[x0, y0, x1, y1]`（优先于 `view` 字符串里的窗口）；
/// - `width`、`height`: 画面像素尺寸。
pub fn resolve_viewport(file: &DrawingFile, view: Option<&str>, window: Option<[f64; 4]>, width: f64, height: f64) -> AppResult<Viewport> {
    let w = width.max(1.0);
    let h = height.max(1.0);
    if let Some(win) = window {
        let v = ViewState::fit_bbox(win[0], win[1], win[2], win[3], w, h, 0.0);
        return Ok(v.viewport(w, h));
    }
    let spec = view.unwrap_or("stored").trim();
    let lower = spec.to_ascii_lowercase();
    match lower.as_str() {
        "stored" => Ok(file.stored_viewport(w, h)),
        "extents" => match crate::render::tessellation::document_bbox(&file.doc) {
            Some((min, max)) => Ok(ViewState::fit_bbox(min.x, min.y, max.x, max.y, w, h, EXTENTS_PADDING).viewport(w, h)),
            None => Ok(ViewState::default().viewport(w, h)),
        },
        _ => {
            if let Some(rest) = lower.strip_prefix("window:") {
                let nums: Vec<f64> = rest
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.parse::<f64>().map_err(|_| AppError::bad_arg(format!("无法解析窗口 '{spec}'，期望 window:x,y,w,h"))))
                    .collect::<AppResult<Vec<_>>>()?;
                if nums.len() == 4 {
                    let v = ViewState::fit_bbox(nums[0], nums[1], nums[0] + nums[2], nums[1] + nums[3], w, h, 0.0);
                    return Ok(v.viewport(w, h));
                }
                if nums.len() == 2 {
                    // window:cx,cy 仅改中心
                    let mut v = file.cli.view;
                    v.center = [nums[0], nums[1]];
                    return Ok(v.viewport(w, h));
                }
                return Err(AppError::bad_arg(format!("无法解析窗口 '{spec}'，期望 window:x,y,w,h")));
            }
            Err(AppError::bad_arg(format!("未知视图规格 '{spec}'")).with_hint("可用: stored | extents | window:x,y,w,h"))
        }
    }
}

// ============================================================================
// 入口：exec_op / exec_single / exec_batch
// ============================================================================

/// 执行单条 op（不做事务与保存），返回 `data` 载荷。未知 op 报 `E_UNKNOWN_OP`。
pub fn exec_op(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    if !args.is_object() {
        return Err(AppError::bad_arg("op 必须是 JSON 对象"));
    }
    let name = args
        .get("op")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match name.as_str() {
        "doc.set" => op_doc_set(file, args),
        "layer.add" => op_layer_add(file, args),
        "layer.set" => op_layer_set(file, args),
        "layer.del" | "layer.delete" => op_layer_del(file, args),
        "layer.current" => op_layer_current(file, args),
        "layer.list" => op_layer_list(file, args),
        "draw.line" => op_draw_line(file, args),
        "draw.polyline" => op_draw_polyline(file, args),
        "draw.rect" => op_draw_rect(file, args),
        "draw.polygon" => op_draw_polygon(file, args),
        "draw.circle" => op_draw_circle(file, args),
        "draw.arc" => op_draw_arc(file, args),
        "draw.ellipse" => op_draw_ellipse(file, args),
        "draw.point" => op_draw_point(file, args),
        "draw.text" => op_draw_text(file, args),
        "draw.spline" => op_draw_spline(file, args),
        "draw.solid" => op_draw_solid(file, args),
        "draw.hatch" => op_draw_hatch(file, args),
        "draw.dim_linear" | "draw.dim-linear" => op_draw_dim_linear(file, args),
        "draw.dim_aligned" | "draw.dim-aligned" => op_draw_dim_linear(file, args),
        "draw.dim_radial" | "draw.dim-radial" => op_draw_dim_radial(file, args, false),
        "draw.dim_diameter" | "draw.dim-diameter" => op_draw_dim_radial(file, args, true),
        "draw.dim_angular" | "draw.dim-angular" => op_draw_dim_angular(file, args),
        "draw.dim_chain" | "draw.dim-chain" => op_draw_dim_chain(file, args),
        "draw.leader" => op_draw_leader(file, args),
        "draw.center_mark" | "draw.center-mark" => op_draw_center_mark(file, args),
        "draw.datum" => op_draw_datum(file, args),
        "draw.surface_finish" | "draw.surface-finish" => op_draw_surface_finish(file, args),
        "draw.fcf" | "draw.tolerance_frame" | "draw.tolerance-frame" => op_draw_fcf(file, args),
        "draw.balloon" => op_draw_balloon(file, args),
        "draw.grid_bubble" | "draw.grid-bubble" | "draw.axis_bubble" => op_draw_grid_bubble(file, args),
        "draw.level_mark" | "draw.level-mark" | "draw.elevation_mark" => op_draw_level_mark(file, args),
        "draw.north_arrow" | "draw.north-arrow" => op_draw_north_arrow(file, args),
        "draw.scale_bar" | "draw.scale-bar" => op_draw_scale_bar(file, args),
        "draw.index_symbol" | "draw.index-symbol" | "draw.detail_index" => op_draw_index_symbol(file, args),
        "draw.revision_cloud" | "draw.revision-cloud" | "draw.revcloud" => op_draw_revision_cloud(file, args),
        "draw.pcb_pad" | "draw.pcb-pad" => op_draw_pcb_pad(file, args),
        "draw.pcb_via" | "draw.pcb-via" => op_draw_pcb_via(file, args),
        "draw.pcb_trace" | "draw.pcb-trace" => op_draw_pcb_trace(file, args),
        "draw.pcb_pour" | "draw.pcb-pour" => op_draw_pcb_pour(file, args),
        "draw.pcb_footprint" | "draw.pcb-footprint" => op_draw_pcb_footprint(file, args),
        "query.text_size" | "query.text-size" => text_size_report(args),
        "edit.move" => op_edit_move(file, args, false),
        "edit.copy" => op_edit_move(file, args, true),
        "edit.rotate" => op_edit_rotate(file, args),
        "edit.scale" => op_edit_scale(file, args),
        "edit.mirror" => op_edit_mirror(file, args),
        "edit.offset" => op_edit_offset(file, args),
        "edit.trim" => op_edit_trim(file, args),
        "edit.extend" => op_edit_extend(file, args),
        "edit.fillet" => op_edit_fillet(file, args),
        "edit.chamfer" => op_edit_chamfer(file, args),
        "edit.array" => op_edit_array(file, args),
        "edit.explode" => op_edit_explode(file, args),
        "edit.set" => op_edit_set(file, args),
        "edit.erase" | "edit.delete" => op_edit_erase(file, args),
        "block.define" => op_block_define(file, args),
        "block.insert" => op_block_insert(file, args),
        "block.list" => op_block_list(file, args),
        "block.explode" => op_block_explode(file, args),
        "constraint.add" => op_constraint_add(file, args),
        "constraint.remove" => op_constraint_remove(file, args),
        "constraint.list" => op_constraint_list(file, args),
        "constraint.solve" => op_constraint_solve(file, args),
        "view.set" => op_view_set(file, args),
        "view.extents" => op_view_extents(file, args),
        "view.show" => op_view_show(file, args),
        "query.list" => op_query_list(file, args),
        "query.get" => op_query_get(file, args),
        "query.bbox" => op_query_bbox(file, args),
        "query.pick" => op_query_pick(file, args),
        "query.snap" => op_query_snap(file, args),
        "" => Err(AppError::new(E_UNKNOWN_OP, "op 缺少 'op' 名称字段").with_hint("运行 cadrs ops 查看全部可用 op")),
        other => Err(AppError::new(E_UNKNOWN_OP, format!("未知 op '{other}'")).with_hint("运行 cadrs ops 查看全部可用 op")),
    }
}

/// 在单个事务中执行一条 op：成功则提交撤销记录，失败则完整回滚到执行前状态。
pub fn exec_single(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let label = args.get("op").and_then(|v| v.as_str()).unwrap_or("op").to_string();
    let before = file.checkpoint(&label);
    match exec_op(file, args) {
        Ok(data) => {
            file.commit_undo(before, &label);
            Ok(data)
        }
        Err(e) => {
            // checkpoint 压入的正是修改前状态，回滚并丢弃该条撤销记录
            file.cli.undo.pop();
            file.restore(&before);
            Err(e)
        }
    }
}

/// 解析 `{"ops":[...]}` 或裸数组 `[...]` 为 op 列表。
pub fn parse_ops_value(v: &Value) -> AppResult<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        Value::Object(m) => match m.get("ops") {
            Some(Value::Array(a)) => Ok(a.clone()),
            _ => Err(AppError::format("批量操作 JSON 必须是 {\"ops\":[...]} 或数组 [...]")),
        },
        _ => Err(AppError::format("批量操作 JSON 必须是 {\"ops\":[...]} 或数组 [...]")),
    }
}

/// 执行批量 op（事务语义）：任一步失败时整批回滚（文件保持调用前状态），
/// 错误中附带失败 op 的 `op_index`（从 0 开始）。全部成功时只压入一条撤销记录。
pub fn exec_batch(file: &mut DrawingFile, ops: &[Value]) -> AppResult<Value> {
    if ops.is_empty() {
        return Err(AppError::bad_arg("ops 为空：至少需要一条操作").with_hint("传入 {\"ops\":[...]} 或数组 [...]，例如 [{\"op\":\"query.bbox\"}]"));
    }
    let label = format!("apply {} ops", ops.len());
    let before = file.checkpoint("apply");
    let mut applied = 0usize;
    let mut named: Map<String, Value> = Map::new();
    let mut previous_aliases = file.cli.aliases.clone();
    for (i, op) in ops.iter().enumerate() {
        match exec_op(file, op) {
            Ok(data) => {
                applied += 1;
                // 收集本批新产生的显式别名（"as"）映射
                if let Some(as_name) = op.get("as").and_then(|v| v.as_str()) {
                    if let Some(id) = file.cli.aliases.get(as_name) {
                        named.insert(as_name.to_string(), Value::String(id.clone()));
                    }
                } else if let Some(alias) = data.get("alias").and_then(|v| v.as_str()) {
                    // 自动别名也报告（仅本批新增的）
                    if !previous_aliases.contains_key(alias) {
                        if let Some(id) = file.cli.aliases.get(alias) {
                            named.insert(alias.to_string(), Value::String(id.clone()));
                        }
                    }
                }
                previous_aliases = file.cli.aliases.clone();
            }
            Err(mut e) => {
                file.cli.undo.pop();
                file.restore(&before);
                e.op_index = Some(i);
                let op_name = op.get("op").and_then(|v| v.as_str()).unwrap_or("?");
                let rollback = format!("第 {i} 条 op '{op_name}' 失败，整批已回滚（文件未改动）");
                e.hint = Some(match e.hint.take() {
                    Some(specific) if !specific.is_empty() && !specific.contains("回滚") => format!("{specific}；{rollback}"),
                    Some(specific) if !specific.is_empty() => specific,
                    _ => rollback,
                });
                return Err(e);
            }
        }
    }
    file.commit_undo(before, &label);
    Ok(json!({
        "applied": applied,
        "aliases": named,
        "entities": file.doc.entity_count(),
        "layers": file.doc.layer_count(),
    }))
}

// ============================================================================
// doc / layer / view
// ============================================================================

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

/// 单位名（缩写）。
pub fn units_name(u: Units) -> &'static str {
    match u {
        Units::Millimeters => "mm",
        Units::Centimeters => "cm",
        Units::Meters => "m",
        Units::Kilometers => "km",
        Units::Inches => "in",
        Units::Feet => "ft",
        Units::Miles => "mi",
    }
}

fn op_doc_set(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    if let Some(name) = opt_str(args, "name") {
        if name.trim().is_empty() {
            return Err(AppError::bad_arg("文档名不能为空"));
        }
        file.doc.set_name(name);
    }
    if let Some(units) = opt_str(args, "units") {
        let u = parse_units(&units)?;
        file.doc.set_units(u);
    }
    Ok(json!({"name": file.doc.name(), "units": units_name(file.doc.units())}))
}

fn visibility_name(v: LayerVisibility) -> &'static str {
    match v {
        LayerVisibility::Visible => "visible",
        LayerVisibility::Hidden => "hidden",
        LayerVisibility::Frozen => "frozen",
        LayerVisibility::Locked => "locked",
    }
}

fn op_layer_add(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    if name.trim().is_empty() {
        return Err(AppError::bad_arg("图层名不能为空"));
    }
    if file.find_layer_by_name(&name).is_some() {
        return Err(AppError::bad_arg(format!("图层 '{name}' 已存在")).with_hint("用 layer.set 修改已有图层"));
    }
    let mut layer = Layer::new(name.clone());
    if let Some((r, g, b)) = opt_color(args, "color")? {
        layer.set_color(Color { red: r, green: g, blue: b });
    }
    if let Some(lw) = opt_f64(args, "line_weight")? {
        if lw < 0.0 {
            return Err(AppError::bad_arg("line_weight 不能为负"));
        }
        layer.set_line_weight(lw);
    }
    if let Some(lt) = opt_str(args, "line_type").or_else(|| opt_str(args, "linetype")) {
        layer.set_property("linetype", lt.to_ascii_uppercase());
    }
    if let Some(z) = opt_f64(args, "z")? {
        if !z.is_finite() {
            return Err(AppError::bad_arg("z 必须是有限数值"));
        }
        layer.set_property("z", z.to_string());
    }
    let id = file.doc.add_layer(layer);
    let l = file.doc.get_layer(&id).unwrap();
    Ok(json!({
        "name": name,
        "id": id.to_string(),
        "color": hex_color((l.color().red, l.color().green, l.color().blue)),
        "line_weight": l.line_weight(),
        "z": l.property("z").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0),
    }))
}

fn op_layer_set(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    let id = file.resolve_layer(&name)?;
    let mut new_name = None;
    {
        let layer = file.doc.layers_mut().get_mut(&id).ok_or_else(|| AppError::new(E_NOT_FOUND, format!("图层 '{name}' 不存在")))?;
        if let Some((r, g, b)) = opt_color(args, "color")? {
            layer.set_color(Color { red: r, green: g, blue: b });
        }
        if let Some(lw) = opt_f64(args, "line_weight")? {
            if lw < 0.0 {
                return Err(AppError::bad_arg("line_weight 不能为负"));
            }
            layer.set_line_weight(lw);
        }
        if let Some(lt) = opt_str(args, "line_type").or_else(|| opt_str(args, "linetype")) {
            layer.set_property("linetype", lt.to_ascii_uppercase());
        }
        if let Some(z) = opt_f64(args, "z")? {
            if !z.is_finite() {
                return Err(AppError::bad_arg("z 必须是有限数值"));
            }
            layer.set_property("z", z.to_string());
        }
        // 可见性：frozen / locked / visible 三个开关，按 frozen > locked > hidden 优先级生效
        let frozen = opt_bool(args, "frozen")?;
        let locked = opt_bool(args, "locked")?;
        let visible = opt_bool(args, "visible")?;
        if frozen == Some(true) {
            layer.set_visibility(LayerVisibility::Frozen);
        } else if locked == Some(true) {
            layer.set_visibility(LayerVisibility::Locked);
        } else if visible == Some(false) {
            layer.set_visibility(LayerVisibility::Hidden);
        } else if frozen == Some(false) || locked == Some(false) || visible == Some(true) {
            layer.set_visibility(LayerVisibility::Visible);
        }
        if let Some(nn) = opt_str(args, "new_name") {
            if nn.trim().is_empty() {
                return Err(AppError::bad_arg("new_name 不能为空"));
            }
            new_name = Some(nn);
        }
    }
    if let Some(nn) = new_name {
        if file.find_layer_by_name(&nn).is_some() {
            return Err(AppError::bad_arg(format!("图层 '{nn}' 已存在")));
        }
        if let Some(layer) = file.doc.layers_mut().get_mut(&id) {
            layer.set_name(nn.clone());
        }
        if file.cli.current_layer == name {
            file.cli.current_layer = nn;
        }
    }
    let layer = file.doc.get_layer(&id).unwrap();
    Ok(json!({
        "name": layer.name(),
        "id": id.to_string(),
        "color": hex_color((layer.color().red, layer.color().green, layer.color().blue)),
        "line_weight": layer.line_weight(),
        "visibility": visibility_name(layer.visibility()),
        "z": layer.property("z").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0),
    }))
}

fn op_layer_del(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    let id = file.resolve_layer(&name)?;
    if file.doc.layer_count() <= 1 {
        return Err(AppError::bad_arg("不能删除文档中的最后一个图层"));
    }
    let affected: Vec<ObjectId> = file
        .doc
        .entities()
        .iter()
        .filter(|(_, e)| e.layer_id == id)
        .map(|(eid, _)| eid.clone())
        .collect();
    let move_to = opt_str(args, "move_to");
    let force = flag(args, "force");
    if !affected.is_empty() && move_to.is_none() && !force {
        return Err(AppError::bad_arg(format!("图层 '{name}' 上还有 {} 个实体", affected.len()))
            .with_hint("用 --move-to <图层> 迁移实体，或 --force 强制删除（实体将失去图层归属）"));
    }
    let mut moved = 0usize;
    if let Some(target) = &move_to {
        if target == &name {
            return Err(AppError::bad_arg("move_to 不能是被删除的图层本身"));
        }
        let target_id = file.resolve_layer(target)?;
        for eid in &affected {
            if let Some(e) = file.doc.get_entity_mut(eid) {
                e.set_layer_id(target_id.clone());
                moved += 1;
            }
        }
    }
    file.doc.remove_layer(&id);
    if file.cli.current_layer == name {
        let fallback = file
            .doc
            .layers()
            .iter()
            .min_by_key(|(lid, _)| lid.to_string())
            .map(|(_, l)| l.name().to_string())
            .unwrap_or_else(|| "ModelSpace".to_string());
        file.cli.current_layer = fallback;
    }
    Ok(json!({"deleted": name, "moved": moved, "entities_unassigned": if force && move_to.is_none() { affected.len() } else { 0 }}))
}

fn op_layer_current(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    file.resolve_layer(&name)?;
    file.cli.current_layer = name.clone();
    Ok(json!({"current_layer": name}))
}

fn layer_json(file: &DrawingFile, id: &ObjectId) -> Value {
    match file.doc.get_layer(id) {
        Some(l) => {
            let c = l.color();
            json!({
                "name": l.name(),
                "id": id.to_string(),
                "color": hex_color((c.red, c.green, c.blue)),
                "line_weight": l.line_weight(),
                "visibility": visibility_name(l.visibility()),
                "line_type": l.property("linetype"),
                "z": l.property("z").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0),
                "entities": file.doc.entities().values().filter(|e| e.layer_id == *id).count(),
            })
        }
        None => json!({"id": id.to_string()}),
    }
}

fn op_layer_list(file: &mut DrawingFile, _args: &Value) -> AppResult<Value> {
    let mut ids: Vec<&ObjectId> = file.doc.layers().keys().collect();
    ids.sort_by_key(|id| file.doc.get_layer(id).map(|l| l.name().to_string()).unwrap_or_default());
    let layers: Vec<Value> = ids.into_iter().map(|id| layer_json(file, id)).collect();
    Ok(json!({"count": layers.len(), "current_layer": file.cli.current_layer, "layers": layers}))
}

// ============================================================================
// draw
// ============================================================================

fn op_draw_line(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let from = req_point(args, "from")?;
    let to = req_point(args, "to")?;
    if (from[0] - to[0]).abs() < 1e-12 && (from[1] - to[1]).abs() < 1e-12 {
        return Err(AppError::bad_arg("直线起点与终点重合"));
    }
    let e = make_line(pt(from), pt(to));
    add_new_entity(file, e, args, false)
}

fn op_draw_polyline(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    if pts.len() < 2 {
        return Err(AppError::bad_arg("多段线至少需要 2 个点"));
    }
    let closed = flag(args, "closed");
    let e = make_polyline(&pts.iter().map(|p| pt(*p)).collect::<Vec<_>>(), closed);
    add_new_entity(file, e, args, false)
}

fn op_draw_rect(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let from = req_point(args, "from")?;
    let to = req_point(args, "to")?;
    let (x0, x1) = (from[0].min(to[0]), from[0].max(to[0]));
    let (y0, y1) = (from[1].min(to[1]), from[1].max(to[1]));
    if (x1 - x0) < 1e-12 || (y1 - y0) < 1e-12 {
        return Err(AppError::bad_arg("矩形宽高必须大于 0"));
    }
    let w = x1 - x0;
    let h = y1 - y0;
    let mut r = opt_f64(args, "fillet")?.or(opt_f64(args, "radius")?).unwrap_or(0.0);
    if !r.is_finite() || r < 0.0 {
        return Err(AppError::bad_arg("圆角半径 fillet 不能为负"));
    }
    if r > 0.0 {
        r = r.min(w.min(h) / 2.0);
        let steps = 10usize;
        let corners = [
            (x0 + r, y0 + r, std::f64::consts::PI, 1.5 * std::f64::consts::PI),
            (x1 - r, y0 + r, 1.5 * std::f64::consts::PI, std::f64::consts::TAU),
            (x1 - r, y1 - r, 0.0, 0.5 * std::f64::consts::PI),
            (x0 + r, y1 - r, 0.5 * std::f64::consts::PI, std::f64::consts::PI),
        ];
        let mut pts: Vec<Point> = Vec::with_capacity(4 * (steps + 1));
        for (cx, cy, a0, a1) in corners {
            for i in 0..=steps {
                let a = a0 + (a1 - a0) * i as f64 / steps as f64;
                let p = Point::new2d(cx + r * a.cos(), cy + r * a.sin());
                if let Some(last) = pts.last() {
                    if (last.x - p.x).abs() < 1e-9 && (last.y - p.y).abs() < 1e-9 {
                        continue;
                    }
                }
                pts.push(p);
            }
        }
        if pts.len() >= 2 {
            let first = pts[0];
            if let Some(last) = pts.last() {
                if (last.x - first.x).abs() < 1e-9 && (last.y - first.y).abs() < 1e-9 {
                    pts.pop();
                }
            }
        }
        let e = make_polyline(&pts, true);
        return add_new_entity(file, e, args, false);
    }
    let pts = [pt([x0, y0]), pt([x1, y0]), pt([x1, y1]), pt([x0, y1])];
    let e = make_polyline(&pts, true);
    add_new_entity(file, e, args, false)
}

fn op_draw_polygon(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let center = req_point(args, "center")?;
    let radius = req_f64(args, "radius")?;
    if radius <= 0.0 {
        return Err(AppError::bad_arg("radius 必须大于 0"));
    }
    let sides = opt_usize(args, "sides")?.ok_or_else(|| AppError::bad_arg("缺少参数 'sides'"))?;
    if sides < 3 {
        return Err(AppError::bad_arg("sides 必须 >= 3"));
    }
    if sides > 1024 {
        return Err(AppError::bad_arg("sides 过大（上限 1024）"));
    }
    let rot = deg2rad(opt_f64(args, "rotation")?.unwrap_or(0.0));
    let pts: Vec<Point> = (0..sides)
        .map(|i| {
            let a = rot + i as f64 * std::f64::consts::TAU / sides as f64;
            Point::new2d(center[0] + radius * a.cos(), center[1] + radius * a.sin())
        })
        .collect();
    let e = make_polyline(&pts, true);
    add_new_entity(file, e, args, false)
}

fn op_draw_circle(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let center = req_point(args, "center")?;
    let radius = if let Some(r) = opt_f64(args, "radius")? {
        r
    } else if let Some(d) = opt_f64(args, "diameter")? {
        d / 2.0
    } else {
        return Err(AppError::bad_arg("缺少半径参数：请提供 radius 或 diameter"));
    };
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("圆的半径必须大于 0"));
    }
    let e = make_circle(pt(center), radius);
    add_new_entity(file, e, args, false)
}

fn op_draw_arc(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    // 三点弧：p1, p2, p3（p2 在弧上）
    if let (Some(p1), Some(p2), Some(p3)) = (opt_point(args, "p1")?, opt_point(args, "p2")?, opt_point(args, "p3")?) {
        let (a, b, c) = (pt(p1), pt(p2), pt(p3));
        let (center, r) = circumcenter(a, b, c).ok_or_else(|| AppError::bad_arg("三点共线，无法确定圆弧"))?;
        let a1 = norm_angle((a.y - center.y).atan2(a.x - center.x));
        let a2 = norm_angle((b.y - center.y).atan2(b.x - center.x));
        let a3 = norm_angle((c.y - center.y).atan2(c.x - center.x));
        let ccw_to_end = norm_angle(a3 - a1);
        let ccw_to_mid = norm_angle(a2 - a1);
        let ccw = ccw_to_mid <= ccw_to_end + 1e-12;
        let mut e = make_arc(center, r, a1, a3);
        if let EntityGeometry::Arc(arc) = e.geometry_mut() {
            arc.is_counter_clockwise = ccw;
        }
        return add_new_entity(file, e, args, false);
    }
    // 圆心 + 半径 + 起止角（度）
    let center = req_point(args, "center")?;
    let radius = req_f64(args, "radius")?;
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("圆弧半径必须大于 0"));
    }
    let start = req_f64(args, "start")?;
    let end = req_f64(args, "end")?;
    let cw = flag(args, "cw");
    let mut e = make_arc(pt(center), radius, deg2rad(start), deg2rad(end));
    if let EntityGeometry::Arc(arc) = e.geometry_mut() {
        arc.is_counter_clockwise = !cw;
    }
    if let EntityGeometry::Arc(arc) = e.geometry() {
        if arc.angle_span() < 1e-12 {
            return Err(AppError::bad_arg("圆弧起止角相同，扫掠角为 0"));
        }
    }
    add_new_entity(file, e, args, false)
}

fn op_draw_ellipse(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let center = req_point(args, "center")?;
    let rx = opt_f64(args, "rx")?.ok_or_else(|| AppError::bad_arg("缺少参数 'rx'（半长轴，X 方向）"))?;
    let ry = opt_f64(args, "ry")?.ok_or_else(|| AppError::bad_arg("缺少参数 'ry'（半短轴，Y 方向）"))?;
    if !(rx > 0.0) || !(ry > 0.0) {
        return Err(AppError::bad_arg("椭圆半轴必须大于 0"));
    }
    let mut rotation = deg2rad(opt_f64(args, "rotation")?.unwrap_or(0.0));
    let (a, b) = if rx >= ry { (rx, ry) } else { rotation += std::f64::consts::FRAC_PI_2; (ry, rx) };
    let e = make_ellipse(pt(center), a, b, rotation);
    add_new_entity(file, e, args, false)
}

fn op_draw_point(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let e = make_point(pt(at));
    add_new_entity(file, e, args, false)
}

fn op_draw_text(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let content = req_str(args, "text")?;
    let height = opt_f64(args, "height")?.unwrap_or(2.5);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("文字高度必须大于 0"));
    }
    let rotation = deg2rad(opt_f64(args, "rotation")?.unwrap_or(0.0));
    let width_factor = opt_f64(args, "width_factor")?.unwrap_or(1.0);
    if !(width_factor > 0.0) {
        return Err(AppError::bad_arg("width_factor 必须大于 0"));
    }
    let align = opt_str(args, "align").unwrap_or_else(|| "left".to_string());
    let alignment = match align.to_ascii_lowercase().as_str() {
        "left" => TextAlignment::Left,
        "center" => TextAlignment::Center,
        "right" => TextAlignment::Right,
        "middle" => TextAlignment::Middle,
        other => return Err(AppError::bad_arg(format!("未知对齐方式 '{other}'，可用: left, center, right, middle"))),
    };
    let style = TextStyle {
        bold: flag(args, "bold"),
        italic: flag(args, "italic"),
        underline: flag(args, "underline"),
        alignment,
    };
    let e = Entity::new(
        EntityType::Text,
        EntityGeometry::Text {
            content,
            position: pt(at),
            height,
            rotation,
            width_factor,
            font_name: opt_str(args, "font").unwrap_or_else(|| "STANDARD".to_string()),
            style,
        },
    );
    add_new_entity(file, e, args, false)
}

fn op_draw_spline(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    if pts.len() < 3 {
        return Err(AppError::bad_arg("样条曲线至少需要 3 个控制点"));
    }
    let e = make_spline(&pts.iter().map(|p| pt(*p)).collect::<Vec<_>>())
        .ok_or_else(|| AppError::bad_arg("无法由给定点构造样条曲线（至少需要 3 个不同点）"))?;
    add_new_entity(file, e, args, false)
}

fn op_draw_solid(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    let color = opt_color(args, "color")?.unwrap_or((100, 100, 100));
    let e = make_solid(&pts.iter().map(|p| pt(*p)).collect::<Vec<_>>(), color)
        .ok_or_else(|| AppError::bad_arg("实心四边形需要 3 或 4 个顶点"))?;
    add_new_entity(file, e, args, true)
}

/// 解析 `draw.hatch` 的 `holes` 参数：边界环数组，每个环可以是点数组或 `"x,y x,y ..."` 点串。
fn opt_hatch_holes(args: &Value) -> AppResult<Vec<Vec<[f64; 2]>>> {
    let Some(v) = get(args, "holes") else { return Ok(Vec::new()) };
    let Value::Array(items) = v else {
        return Err(AppError::bad_arg("参数 'holes' 必须是边界环数组：[[x,y], ...] 的数组，或点串数组"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let wrapper = json!({ "points": item });
        let ring = req_points(&wrapper, &["points"])
            .map_err(|_| AppError::bad_arg("参数 'holes' 的每个元素必须是一个边界环（≥3 个 [x,y] 点或 \"x,y ...\" 点串）"))?;
        if ring.len() < 3 {
            return Err(AppError::bad_arg("填充孔洞边界至少需要 3 个顶点"));
        }
        out.push(ring);
    }
    Ok(out)
}

fn op_draw_hatch(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["boundary", "points"])?;
    let color = opt_color(args, "color")?.unwrap_or((255, 200, 0));
    let mut e = make_hatch(&pts.iter().map(|p| pt(*p)).collect::<Vec<_>>(), color)
        .ok_or_else(|| AppError::bad_arg("填充边界至少需要 3 个顶点"))?;
    let pattern = opt_str(args, "pattern").unwrap_or_else(|| "SOLID".to_string());
    let scale = opt_f64(args, "scale")?.unwrap_or(1.0);
    let angle = deg2rad(opt_f64(args, "angle")?.unwrap_or(0.0));
    let holes = opt_hatch_holes(args)?;
    if let EntityGeometry::Hatch { pattern_name, pattern_scale, pattern_angle, solid_fill, boundary_paths, .. } = e.geometry_mut() {
        *pattern_name = pattern.to_ascii_uppercase();
        *pattern_scale = scale.max(1e-6);
        *pattern_angle = angle;
        *solid_fill = pattern.eq_ignore_ascii_case("SOLID");
        // 孔洞边界：实心填充按偶奇规则挖空，图案填充裁剪时自动排除孔洞区域。
        for ring in holes {
            let boundary = crate::data_structure::entity_factory::make_hatch_boundary(
                &ring.iter().map(|p| pt(*p)).collect::<Vec<_>>(),
                BoundaryType::Hole,
                false,
            )
            .ok_or_else(|| AppError::bad_arg("填充孔洞边界至少需要 3 个顶点"))?;
            boundary_paths.push(boundary);
        }
    }
    add_new_entity(file, e, args, true)
}

/// 标注文字覆写：`text` 直接替换测量文字，`prefix` / `suffix` 在其前后追加（可组合）。
fn apply_dim_text_override(e: &mut Entity, args: &Value) -> AppResult<()> {
    let text_override = opt_str(args, "text");
    let prefix = opt_str(args, "prefix");
    let suffix = opt_str(args, "suffix");
    if text_override.is_none() && prefix.is_none() && suffix.is_none() {
        return Ok(());
    }
    if let EntityGeometry::Dimension { text, .. } = e.geometry_mut() {
        let base = text_override.unwrap_or_else(|| text.clone());
        *text = format!("{}{}{}", prefix.unwrap_or_default(), base, suffix.unwrap_or_default());
    }
    Ok(())
}

/// 标注文字高度：显式给出 `text_height`/`height` 时校验并使用；省略时按被标注几何的
/// 尺寸自适应（`auto`，下限 2.5 个图形单位），保证大尺寸图纸里的标注文字依然清晰可读。
fn resolve_dim_height(args: &Value, auto: f64) -> AppResult<f64> {
    let h = match opt_f64(args, "text_height")?.or(opt_f64(args, "height")?) {
        Some(h) => h,
        None => auto.max(2.5),
    };
    if !(h > 0.0) || !h.is_finite() {
        return Err(AppError::bad_arg("标注文字高度必须为大于 0 的有限数"));
    }
    Ok(h)
}

fn op_draw_dim_linear(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let p1 = req_point(args, "p1")?;
    let p2 = req_point(args, "p2")?;
    let len = ((p2[0] - p1[0]).powi(2) + (p2[1] - p1[1]).powi(2)).sqrt();
    let h = resolve_dim_height(args, len * 0.025)?;
    let (a, b) = (pt(p1), pt(p2));
    let placement = match opt_point(args, "at")? {
        Some(at) => pt(at),
        None => {
            let ux = (p2[0] - p1[0]) / len.max(1e-12);
            let uy = (p2[1] - p1[1]) / len.max(1e-12);
            let mid = Point::new2d((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            Point::new2d(mid.x - uy * len * 0.15, mid.y + ux * len * 0.15)
        }
    };
    let mut e = crate::dimension::make_linear(a, b, placement, h).ok_or_else(|| AppError::bad_arg("无法构造线性标注（两点重合或高度非法）"))?;
    apply_dim_text_override(&mut e, args)?;
    add_new_entity(file, e, args, false)
}

/// 连续标注（dim chain）：沿一条基线依次标注相邻测量点之间的距离，每个分段生成一个线性标注。
///
/// - `points`：≥2 个测量点（通常共线；第一段方向作为标注轴）；
/// - `at`：尺寸线经过的点（只取相对基线的法向偏移）；省略时用 `offset`，再省略取总跨度 15%；
/// - `offset`：尺寸线相对测量点连线的有符号法向偏移（正值在轴前进方向左侧）；
/// - `text_height` / `prefix` / `suffix` / `layer` / `color` 对所有分段生效。
fn op_draw_dim_chain(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    if pts.len() < 2 {
        return Err(AppError::bad_arg("连续标注至少需要 2 个测量点"));
    }
    let (dx, dy) = (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]);
    let len0 = (dx * dx + dy * dy).sqrt();
    if len0 < 1e-9 {
        return Err(AppError::bad_arg("连续标注的前两个测量点不能重合"));
    }
    let (ux, uy) = (dx / len0, dy / len0);
    let (nx, ny) = (-uy, ux);
    let mut tmin = f64::INFINITY;
    let mut tmax = f64::NEG_INFINITY;
    for p in &pts {
        let t = (p[0] - pts[0][0]) * ux + (p[1] - pts[0][1]) * uy;
        tmin = tmin.min(t);
        tmax = tmax.max(t);
    }
    let span = (tmax - tmin).max(len0);
    let offset = if let Some(at) = opt_point(args, "at")? {
        (at[0] - pts[0][0]) * nx + (at[1] - pts[0][1]) * ny
    } else if let Some(off) = opt_f64(args, "offset")? {
        off
    } else {
        span * 0.15
    };
    if !offset.is_finite() {
        return Err(AppError::bad_arg("连续标注偏移量必须为有限数"));
    }
    let mut shared = args.clone();
    if let Value::Object(m) = &mut shared {
        for k in ["as", "points", "at", "offset", "text", "prefix", "suffix", "text_height", "height"] {
            m.remove(k);
        }
    }
    let mut aliases: Vec<Value> = Vec::new();
    for w in pts.windows(2) {
        let seg_len = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        if seg_len < 1e-9 {
            return Err(AppError::bad_arg("连续标注的相邻测量点不能重合"));
        }
        let (a, b) = (pt(w[0]), pt(w[1]));
        let mid = Point::new2d((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
        let placement = Point::new2d(mid.x + nx * offset, mid.y + ny * offset);
        let h = resolve_dim_height(args, seg_len * 0.025)?;
        let mut e = crate::dimension::make_linear(a, b, placement, h)
            .ok_or_else(|| AppError::bad_arg("无法构造连续标注（相邻测量点重合或文字高度非法）"))?;
        apply_dim_text_override(&mut e, args)?;
        let data = add_new_entity(file, e, &shared, false)?;
        aliases.push(data.get("alias").cloned().unwrap_or(Value::Null));
    }
    Ok(json!({"type": "dim_chain", "count": aliases.len(), "aliases": aliases, "offset": offset}))
}

fn op_draw_dim_radial(file: &mut DrawingFile, args: &Value, force_diameter: bool) -> AppResult<Value> {
    let center = req_point(args, "center")?;
    let c = pt(center);
    let (radius, aim) = if let Some(p) = opt_point(args, "point")? {
        let aim = pt(p);
        (aim.distance_to(&c), aim)
    } else if let Some(r) = opt_f64(args, "radius")? {
        (r, pt([center[0] + r, center[1]]))
    } else {
        return Err(AppError::bad_arg("缺少标注点参数 'point'（或半径 radius）"));
    };
    if !(radius > 1e-9) {
        return Err(AppError::bad_arg("半径标注需要 radius > 0（point 不能与 center 重合）"));
    }
    let diameter = force_diameter || flag(args, "diameter");
    let h = resolve_dim_height(args, radius * 0.08)?;
    let mut e = crate::dimension::make_radial(c, radius, aim, diameter, h).ok_or_else(|| AppError::bad_arg("无法构造半径/直径标注"))?;
    apply_dim_text_override(&mut e, args)?;
    add_new_entity(file, e, args, false)
}

fn op_draw_dim_angular(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let vertex = req_point(args, "vertex")?;
    let p1 = req_point(args, "p1")?;
    let p2 = req_point(args, "p2")?;
    let r = ((p1[0] - vertex[0]).powi(2) + (p1[1] - vertex[1]).powi(2)).sqrt();
    let h = resolve_dim_height(args, r * 0.06)?;
    let mut e = crate::dimension::make_angular(pt(vertex), pt(p1), pt(p2), h)
        .ok_or_else(|| AppError::bad_arg("无法构造角度标注（顶点与端点重合，或夹角为 0）"))?;
    apply_dim_text_override(&mut e, args)?;
    add_new_entity(file, e, args, false)
}

fn op_draw_leader(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    if pts.len() < 2 {
        return Err(AppError::bad_arg("引线至少需要 2 个点"));
    }
    let text = req_str(args, "text")?;
    let total_len: f64 = pts
        .windows(2)
        .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
        .sum();
    let height = resolve_dim_height(args, total_len * 0.12)?;
    let layer = opt_str(args, "layer");
    let lid = file.target_layer(layer.as_deref())?;

    let mut line_args = args.clone();
    if let Value::Object(m) = &mut line_args {
        m.remove("as");
    }
    let poly = make_polyline(&pts.iter().map(|p| pt(*p)).collect::<Vec<_>>(), false);
    let poly_data = add_new_entity(file, poly, &line_args, false)?;

    // 起点实心箭头：尖端位于第一点（指向被标注对象），沿首段方向按字高等比缩放。
    let mut arrow_id: Option<String> = None;
    let tip = pt(pts[0]);
    let next = pt(pts[1]);
    let seg_len = tip.distance_to(&next);
    if seg_len > 1e-9 {
        let (ux, uy) = ((next.x - tip.x) / seg_len, (next.y - tip.y) / seg_len);
        let u = Point::new2d(ux, uy);
        let n = Point::new2d(-uy, ux);
        let alen = height * 0.95;
        let awid = height * 0.36;
        let base = tip + u * alen;
        let tri = [tip, base + n * (awid / 2.0), base - n * (awid / 2.0)];
        let arrow_color = match opt_color(args, "color")? {
            Some(c) => c,
            None => match file.doc.get_layer(&lid).map(|l| l.color()) {
                Some(c) if (c.red, c.green, c.blue) != (255, 255, 255) => (c.red, c.green, c.blue),
                _ => (17, 24, 39),
            },
        };
        if let Some(arrow) = make_solid(&tri, arrow_color) {
            let mut ae = arrow;
            ae.set_layer_id(lid.clone());
            let aid = file.doc.add_entity(ae);
            arrow_id = Some(aid.to_string());
        }
    }

    let last = pts[pts.len() - 1];
    let text_entity = Entity::new(
        EntityType::Text,
        EntityGeometry::Text {
            content: text,
            position: Point::new2d(last[0] + height * 0.6, last[1] + height * 0.6),
            height,
            rotation: 0.0,
            width_factor: 1.0,
            font_name: "STANDARD".to_string(),
            style: TextStyle::default(),
        },
    );
    // 文字与引线同图层：直接指定图层 id，避免当前图层不同
    let mut te = text_entity;
    te.set_layer_id(lid);
    let text_id = file.doc.add_entity(te);
    let text_alias = file.assign_alias(&text_id, None)?;
    let poly_alias = poly_data.get("alias").cloned().unwrap_or(Value::Null);
    let poly_id = poly_data.get("id").cloned().unwrap_or(Value::Null);
    Ok(json!({
        "alias": poly_alias,
        "id": poly_id,
        "type": "leader",
        "text_alias": text_alias,
        "text_id": text_id.to_string(),
        "arrow_id": arrow_id,
        "aliases": [poly_alias, text_alias],
        "segments": pts.len() - 1,
    }))
}

// ============================================================================
// 机械制图标注符号（中心标记 / 基准 / 表面粗糙度 / 形位公差框格 / 零件序号）
// ============================================================================

/// 复制参数并去掉指定键（用于同一 op 派生的多个子实体，避免重复占用用户别名/样式）。
fn args_without(args: &Value, keys: &[&str]) -> Value {
    let mut a = args.clone();
    if let Value::Object(m) = &mut a {
        for k in keys {
            m.remove(*k);
        }
    }
    a
}

/// 符号墨色：优先实体 color，其次图层颜色（图层默认白视为对比色），否则深墨色。
fn layer_ink(file: &DrawingFile, args: &Value, lid: &ObjectId) -> AppResult<(u8, u8, u8)> {
    if let Some(c) = opt_color(args, "color")? {
        return Ok(c);
    }
    Ok(match file.doc.get_layer(lid).map(|l| l.color()) {
        Some(c) if (c.red, c.green, c.blue) != (255, 255, 255) => (c.red, c.green, c.blue),
        _ => (17, 24, 39),
    })
}

/// 追加一个符号子实体：设置图层/线型/线宽/颜色并分配自动别名。
fn add_sub_entity(
    file: &mut DrawingFile,
    entity: Entity,
    args: &Value,
    layer_id: &ObjectId,
    aliases: &mut Vec<Value>,
    ids: &mut Vec<Value>,
) -> AppResult<()> {
    let mut e = entity;
    e.set_layer_id(layer_id.clone());
    if let Some(rgb) = opt_color(args, "color")? {
        apply_color_props(&mut e, rgb);
    }
    if let Some(lt) = opt_str(args, "linetype").or_else(|| opt_str(args, "line_type")) {
        let lt = lt.trim().to_ascii_uppercase();
        if !lt.is_empty() {
            e.properties.insert("linetype".to_string(), lt);
        }
    }
    if let Some(lw) = opt_f64(args, "line_weight")? {
        if lw.is_finite() && lw > 0.0 {
            e.properties.insert("line_weight".to_string(), lw.to_string());
        }
    }
    let id = file.doc.add_entity(e);
    let alias = file.assign_alias(&id, None)?;
    aliases.push(json!(alias));
    ids.push(json!(id.to_string()));
    Ok(())
}

/// 生成 STANDARD 文字实体（带对齐方式）。
fn make_std_text(content: String, anchor: Point, height: f64, rotation: f64, align: TextAlignment) -> Entity {
    Entity::new(
        EntityType::Text,
        EntityGeometry::Text {
            content,
            position: anchor,
            height,
            rotation,
            width_factor: 1.0,
            font_name: "STANDARD".to_string(),
            style: TextStyle { bold: false, italic: false, underline: false, alignment: align },
        },
    )
}

/// 射线 (px,py)+t*(wx,wy) 进入轴对齐正方形 [cx±h, cy±h] 的最近交点参数 t（起点须在框外）。
fn ray_box_entry(px: f64, py: f64, wx: f64, wy: f64, cx: f64, cy: f64, h: f64) -> Option<f64> {
    let (minx, maxx, miny, maxy) = (cx - h, cx + h, cy - h, cy + h);
    if px > minx && px < maxx && py > miny && py < maxy {
        return None;
    }
    let mut t_enter = f64::NEG_INFINITY;
    let mut t_exit = f64::INFINITY;
    for (p, w, lo, hi) in [(px, wx, minx, maxx), (py, wy, miny, maxy)] {
        if w.abs() < 1e-12 {
            if p < lo || p > hi {
                return None;
            }
        } else {
            let t1 = (lo - p) / w;
            let t2 = (hi - p) / w;
            let (tmin, tmax) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
            t_enter = t_enter.max(tmin);
            t_exit = t_exit.min(tmax);
        }
    }
    if t_enter <= t_exit && t_enter >= 0.0 {
        Some(t_enter)
    } else {
        None
    }
}

/// 引线实心箭头：尖端 tip，沿 tip→next 方向，按字高等比缩放。
fn leader_arrow_solid(tip: [f64; 2], next: [f64; 2], height: f64, ink: (u8, u8, u8)) -> Option<Entity> {
    let (tx, ty) = (tip[0], tip[1]);
    let (dx, dy) = (next[0] - tx, next[1] - ty);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-9 {
        return None;
    }
    let (ux, uy) = (dx / l, dy / l);
    let alen = height * 0.9;
    let awid = height * 0.34;
    let (bx, by) = (tx + ux * alen, ty + uy * alen);
    let (nx, ny) = (-uy * awid, ux * awid);
    let tri = [Point::new2d(tx, ty), Point::new2d(bx + nx, by + ny), Point::new2d(bx - nx, by - ny)];
    make_solid(&tri, ink)
}

fn op_draw_center_mark(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let center = req_point(args, "center")?;
    let radius = opt_f64(args, "radius")?;
    let size = opt_f64(args, "size")?;
    let half = if let Some(r) = radius {
        if !(r > 0.0) {
            return Err(AppError::bad_arg("中心标记 radius 必须大于 0"));
        }
        let ext = opt_f64(args, "extend")?.unwrap_or(r * 0.15);
        r + ext.max(0.0)
    } else if let Some(s) = size {
        if !(s > 0.0) {
            return Err(AppError::bad_arg("中心标记 size 必须大于 0"));
        }
        s + opt_f64(args, "extend")?.unwrap_or(0.0).max(0.0)
    } else {
        return Err(AppError::bad_arg("中心标记需要 radius 或 size 参数")
            .with_hint("例如 {\"op\":\"draw.center_mark\",\"center\":[50,50],\"radius\":18}"));
    };
    let mut a = args.clone();
    if let Value::Object(m) = &mut a {
        if !m.contains_key("linetype") && !m.contains_key("line_type") {
            m.insert("linetype".into(), json!("CENTER"));
        }
    }
    let (cx, cy) = (center[0], center[1]);
    let h_line = make_line(Point::new2d(cx - half, cy), Point::new2d(cx + half, cy));
    let r = add_new_entity(file, h_line, &a, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let v_line = make_line(Point::new2d(cx, cy - half), Point::new2d(cx, cy + half));
    add_sub_entity(file, v_line, &a, &lid, &mut aliases, &mut ids)?;
    Ok(json!({"type": "center_mark", "center": center, "half": half, "aliases": aliases, "ids": ids}))
}

fn op_draw_datum(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let letter = req_str(args, "letter")?.trim().to_string();
    if letter.is_empty() {
        return Err(AppError::bad_arg("基准符号 letter 不能为空"));
    }
    let point = req_point(args, "point")?;
    let height = opt_f64(args, "height")?.unwrap_or(5.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("基准符号 height 必须大于 0"));
    }
    let dir_raw = opt_point(args, "direction")?.unwrap_or([0.0, -1.0]);
    let dlen = (dir_raw[0] * dir_raw[0] + dir_raw[1] * dir_raw[1]).sqrt();
    if dlen < 1e-9 {
        return Err(AppError::bad_arg("基准符号 direction 不能为零向量"));
    }
    let (ux, uy) = (dir_raw[0] / dlen, dir_raw[1] / dlen);
    let box_size = opt_f64(args, "box_size")?.unwrap_or(height * 1.6);
    if !(box_size > height * 0.5) {
        return Err(AppError::bad_arg("基准符号 box_size 过小：至少为 height 的 0.5 倍"));
    }
    let tri_h = height * 0.9;
    let tri_half = height * 0.5;
    let apex = pt(point);
    let base_c = Point::new2d(apex.x + ux * tri_h, apex.y + uy * tri_h);
    let half_box = box_size / 2.0;
    let fc = if let Some(f) = opt_point(args, "frame_at")? {
        pt(f)
    } else {
        let dist = opt_f64(args, "distance")?
            .unwrap_or(height * 4.8)
            .max(tri_h + half_box + height * 0.3);
        Point::new2d(apex.x + ux * dist, apex.y + uy * dist)
    };
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let mut aliases: Vec<Value> = Vec::new();
    let mut ids: Vec<Value> = Vec::new();
    // 1) 基准三角形（实心，顶点落在被标注要素表面）
    let (px, py) = (-uy, ux);
    let tri = [
        apex,
        Point::new2d(base_c.x + px * tri_half, base_c.y + py * tri_half),
        Point::new2d(base_c.x - px * tri_half, base_c.y - py * tri_half),
    ];
    let ink = layer_ink(file, args, &lid)?;
    if let Some(t) = make_solid(&tri, ink) {
        let r = add_new_entity(file, t, args, false)?;
        aliases.push(r.get("alias").cloned().unwrap_or(Value::Null));
        ids.push(r.get("id").cloned().unwrap_or(Value::Null));
    }
    // 2) 引线：三角形底边中点 → 方框边缘
    let (dx, dy) = (fc.x - base_c.x, fc.y - base_c.y);
    let dist_fc = (dx * dx + dy * dy).sqrt();
    if dist_fc > half_box + 1e-6 {
        let (wx, wy) = (dx / dist_fc, dy / dist_fc);
        if let Some(t) = ray_box_entry(base_c.x, base_c.y, wx, wy, fc.x, fc.y, half_box) {
            let end = Point::new2d(base_c.x + wx * t, base_c.y + wy * t);
            if base_c.distance_to(&end) > 1e-6 {
                add_sub_entity(file, make_line(base_c, end), args, &lid, &mut aliases, &mut ids)?;
            }
        }
    }
    // 3) 方框
    let box_pts = vec![
        Point::new2d(fc.x - half_box, fc.y - half_box),
        Point::new2d(fc.x + half_box, fc.y - half_box),
        Point::new2d(fc.x + half_box, fc.y + half_box),
        Point::new2d(fc.x - half_box, fc.y + half_box),
    ];
    add_sub_entity(file, make_polyline(&box_pts, true), args, &lid, &mut aliases, &mut ids)?;
    // 4) 基准字母
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let txt = make_std_text(letter.clone(), fc, height, 0.0, TextAlignment::Middle);
    add_sub_entity(file, txt, &t_args, &lid, &mut aliases, &mut ids)?;
    Ok(json!({
        "type": "datum",
        "letter": letter,
        "frame": {"x": fc.x, "y": fc.y, "size": box_size},
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_surface_finish(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let height = opt_f64(args, "height")?.unwrap_or(5.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("表面粗糙度 height 必须大于 0"));
    }
    let value: Option<String> = if let Some(s) = get(args, "value").or_else(|| get(args, "ra")) {
        match s {
            Value::Number(n) => Some(format!("Ra {}", n.as_f64().unwrap_or(0.0))),
            Value::String(text) => {
                let t = text.trim();
                if t.is_empty() {
                    None
                } else if let Ok(v) = t.parse::<f64>() {
                    Some(format!("Ra {v}"))
                } else {
                    Some(t.to_string())
                }
            }
            _ => return Err(AppError::bad_arg("表面粗糙度 value 必须是字符串或数值（如 \"Ra 3.2\" 或 3.2）")),
        }
    } else {
        None
    };
    let removed = flag(args, "removed");
    let shelf_flag = opt_bool(args, "shelf")?.unwrap_or(true);
    let angle = deg2rad(opt_f64(args, "angle")?.unwrap_or(0.0));
    let (sa, ca) = angle.sin_cos();
    let apex = pt(at);
    let rot = |dx: f64, dy: f64| Point::new2d(apex.x + dx * ca - dy * sa, apex.y + dx * sa + dy * ca);
    const SIN60: f64 = 0.866_025_403_784_438_6;
    let l1 = 1.5 * height;
    let l2 = 3.4 * height;
    let left = rot(-0.5 * l1, SIN60 * l1);
    let right = rot(0.5 * l2, SIN60 * l2);
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    // 主符号：左短臂远端 → 顶点 → 右长臂远端
    let main_pts = vec![left, apex, right];
    let r = add_new_entity(file, make_polyline(&main_pts, false), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    if removed {
        // 去除材料符号：水平短横连接左臂顶端与右臂等高位置，闭合出正三角形
        let q = rot(0.5 * l1, SIN60 * l1);
        add_sub_entity(file, make_line(left, q), args, &lid, &mut aliases, &mut ids)?;
    }
    if let Some(val) = value.clone() {
        let tw = crate::dimension::strokes::text_width(&val, height);
        if shelf_flag {
            let shelf_len = 0.5 * height + tw + 0.5 * height;
            let shelf_end = rot(0.5 * l2 + shelf_len, SIN60 * l2);
            add_sub_entity(file, make_line(right, shelf_end), args, &lid, &mut aliases, &mut ids)?;
        }
        // 文字基线：横线上方 0.24 字高处，左端距长臂顶端 0.35 字高
        let text_pos = rot(0.5 * l2 + 0.35 * height, SIN60 * l2 + 0.24 * height);
        let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
        let txt = make_std_text(val.clone(), text_pos, height, angle, TextAlignment::Left);
        add_sub_entity(file, txt, &t_args, &lid, &mut aliases, &mut ids)?;
    }
    Ok(json!({
        "type": "surface_finish",
        "value": value.unwrap_or_default(),
        "removed": removed,
        "at": at,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn sym_circle(cx: f64, cy: f64, r: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            (cx + r * t.cos(), cy + r * t.sin())
        })
        .collect()
}

/// 在归一化坐标（[-1,1]）追加一个实心箭头线（箭杆 + 三角箭头轮廓）。
fn push_arrow_stroke(strokes: &mut Vec<(Vec<(f64, f64)>, bool)>, from: (f64, f64), tip: (f64, f64), head: f64) {
    strokes.push((vec![from, tip], false));
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let l = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (ux, uy) = (dx / l, dy / l);
    let (bx, by) = (tip.0 - ux * head, tip.1 - uy * head);
    let (nx, ny) = (-uy * head * 0.45, ux * head * 0.45);
    strokes.push((vec![tip, (bx + nx, by + ny), (bx - nx, by - ny)], true));
}

/// 形位公差特征符号 → (规范名, 归一化笔画集合)。
fn fcf_symbol_strokes(raw: &str) -> AppResult<(&'static str, Vec<(Vec<(f64, f64)>, bool)>)> {
    let key = raw.trim().to_ascii_lowercase().replace('-', "_").replace(' ', "_");
    let (name, strokes): (&'static str, Vec<(Vec<(f64, f64)>, bool)>) = match key.as_str() {
        "straightness" | "—" | "–" | "-" => ("straightness", vec![(vec![(-1.0, 0.0), (1.0, 0.0)], false)]),
        "flatness" | "▱" | "⏥" => (
            "flatness",
            vec![(vec![(-0.85, -0.45), (0.35, -0.45), (0.85, 0.45), (-0.35, 0.45)], true)],
        ),
        "circularity" | "roundness" | "○" => ("circularity", vec![(sym_circle(0.0, 0.0, 0.85, 28), true)]),
        "cylindricity" | "⌭" => {
            let c = sym_circle(0.0, 0.0, 0.72, 28);
            let (ux, uy) = (0.5_f64, 0.866_025_403_784_438_6);
            let (nx, ny) = (-uy, ux);
            let t = 0.78;
            let (ox, oy) = (nx * 0.72, ny * 0.72);
            (
                "cylindricity",
                vec![
                    (c, true),
                    (vec![(ox - ux * t, oy - uy * t), (ox + ux * t, oy + uy * t)], false),
                    (vec![(-ox - ux * t, -oy - uy * t), (-ox + ux * t, -oy + uy * t)], false),
                ],
            )
        }
        "profile_line" | "line_profile" | "⌒" => {
            let arc: Vec<(f64, f64)> = (0..=16)
                .map(|i| {
                    let t = std::f64::consts::PI * i as f64 / 16.0;
                    (0.95 * t.cos(), -0.35 + 0.95 * t.sin())
                })
                .collect();
            ("profile_line", vec![(arc, false)])
        }
        "profile_surface" | "profile" | "⌓" => {
            let mut arc: Vec<(f64, f64)> = (0..=16)
                .map(|i| {
                    let t = std::f64::consts::PI * i as f64 / 16.0;
                    (0.95 * t.cos(), -0.35 + 0.95 * t.sin())
                })
                .collect();
            arc.push((-0.95, -0.35));
            ("profile_surface", vec![(arc, true)])
        }
        "parallelism" | "∥" => (
            "parallelism",
            vec![
                (vec![(-0.80, -0.78), (0.10, 0.78)], false),
                (vec![(-0.10, -0.78), (0.80, 0.78)], false),
            ],
        ),
        "perpendicularity" | "⊥" => (
            "perpendicularity",
            vec![
                (vec![(-0.90, -0.75), (0.90, -0.75)], false),
                (vec![(0.0, -0.75), (0.0, 0.90)], false),
            ],
        ),
        "angularity" | "∠" => (
            "angularity",
            vec![
                (vec![(-0.90, -0.60), (0.90, -0.60)], false),
                (vec![(-0.20, -0.60), (0.55, 0.85)], false),
            ],
        ),
        "position" | "⌖" => (
            "position",
            vec![
                (sym_circle(0.0, 0.0, 0.55, 24), true),
                (vec![(-0.95, 0.0), (0.95, 0.0)], false),
                (vec![(0.0, -0.95), (0.0, 0.95)], false),
            ],
        ),
        "concentricity" | "◎" => ("concentricity", vec![(sym_circle(0.0, 0.0, 0.88, 28), true), (sym_circle(0.0, 0.0, 0.48, 24), true)]),
        "symmetry" | "⌯" => (
            "symmetry",
            vec![
                (vec![(-0.90, 0.55), (0.90, 0.55)], false),
                (vec![(-0.90, 0.0), (0.90, 0.0)], false),
                (vec![(-0.90, -0.55), (0.90, -0.55)], false),
            ],
        ),
        "runout" | "circular_runout" | "↗" => {
            let mut s = Vec::new();
            push_arrow_stroke(&mut s, (-0.75, -0.75), (0.80, 0.80), 0.42);
            ("runout", s)
        }
        "total_runout" | "total-runout" | "⌰" => {
            let mut s = Vec::new();
            push_arrow_stroke(&mut s, (-0.90, -0.55), (0.55, 0.90), 0.36);
            push_arrow_stroke(&mut s, (-0.45, -0.95), (0.95, 0.45), 0.36);
            ("total_runout", s)
        }
        _ => {
            return Err(AppError::bad_arg(format!("未知形位公差符号 '{raw}'")).with_hint(
                "可用：straightness / flatness / circularity / cylindricity / profile_line / profile_surface / parallelism / perpendicularity / angularity / position / concentricity / symmetry / runout / total_runout（或对应 Unicode 符号）",
            ));
        }
    };
    Ok((name, strokes))
}

fn op_draw_fcf(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let symbol_raw = req_str(args, "symbol")?;
    let (symbol_name, strokes) = fcf_symbol_strokes(&symbol_raw)?;
    let tolerance = opt_str(args, "tolerance")
        .or_else(|| opt_str(args, "text"))
        .ok_or_else(|| AppError::bad_arg("形位公差框格需要 tolerance 参数（如 \"0.02\" 或 \"Ø0.02\"）"))?;
    let height = opt_f64(args, "height")?.unwrap_or(5.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("形位公差框格 height 必须大于 0"));
    }
    let datums: Vec<String> = match get(args, "datums") {
        None => Vec::new(),
        Some(Value::String(s)) => s
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .map(|t| t.to_string())
            .collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| match v {
                Value::String(s) => {
                    let t = s.trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                }
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect(),
        _ => return Err(AppError::bad_arg("datums 必须是字符串数组或 \"A B\" 形式的字符串")),
    };
    let cell_h = height * 1.9;
    let sym_w = cell_h;
    let tol_w = (crate::dimension::strokes::text_width(&tolerance, height) + height * 1.0).max(cell_h);
    let datum_ws: Vec<f64> = datums
        .iter()
        .map(|d| (crate::dimension::strokes::text_width(d, height) + height * 0.8).max(height * 1.5))
        .collect();
    let total_w: f64 = sym_w + tol_w + datum_ws.iter().sum::<f64>();
    let (x0, y1) = (at[0], at[1]);
    let y0 = y1 - cell_h;
    let x1 = x0 + total_w;
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    // 框格外框（首个实体占用用户别名）
    let frame_pts = vec![
        Point::new2d(x0, y0),
        Point::new2d(x1, y0),
        Point::new2d(x1, y1),
        Point::new2d(x0, y1),
    ];
    let r = add_new_entity(file, make_polyline(&frame_pts, true), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    // 分隔竖线
    let mut x = x0 + sym_w;
    add_sub_entity(file, make_line(Point::new2d(x, y0), Point::new2d(x, y1)), args, &lid, &mut aliases, &mut ids)?;
    x += tol_w;
    for w in &datum_ws {
        add_sub_entity(file, make_line(Point::new2d(x, y0), Point::new2d(x, y1)), args, &lid, &mut aliases, &mut ids)?;
        x += *w;
    }
    // 特征符号（归一化坐标 → 符号格中心）
    let scx = x0 + sym_w / 2.0;
    let scy = y0 + cell_h / 2.0;
    let unit = cell_h * 0.30;
    for (pts, closed) in &strokes {
        let p: Vec<Point> = pts.iter().map(|&(nx, ny)| Point::new2d(scx + nx * unit, scy + ny * unit)).collect();
        if p.len() >= 2 {
            add_sub_entity(file, make_polyline(&p, *closed), args, &lid, &mut aliases, &mut ids)?;
        }
    }
    // 公差值 & 基准字母
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let cy = y0 + cell_h / 2.0;
    let tol_cx = x0 + sym_w + tol_w / 2.0;
    add_sub_entity(
        file,
        make_std_text(tolerance.clone(), Point::new2d(tol_cx, cy), height, 0.0, TextAlignment::Middle),
        &t_args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    let mut dx_cursor = x0 + sym_w + tol_w;
    for (d, w) in datums.iter().zip(datum_ws.iter()) {
        add_sub_entity(
            file,
            make_std_text(d.clone(), Point::new2d(dx_cursor + w / 2.0, cy), height, 0.0, TextAlignment::Middle),
            &t_args,
            &lid,
            &mut aliases,
            &mut ids,
        )?;
        dx_cursor += *w;
    }
    // 可选引线（最多 6 段折线：箭头尖端在 points[0]，末端接入框格左边线中点）
    let mut leader_pts: Vec<[f64; 2]> = Vec::new();
    if let Some(mut pts) = opt_points(args, &["points"])? {
        if pts.len() >= 2 {
            let attach = [x0, cy];
            let last = pts[pts.len() - 1];
            if (last[0] - attach[0]).abs() > 1e-6 || (last[1] - attach[1]).abs() > 1e-6 {
                pts.push(attach);
            }
            let lp: Vec<Point> = pts.iter().map(|p| pt(*p)).collect();
            add_sub_entity(file, make_polyline(&lp, false), args, &lid, &mut aliases, &mut ids)?;
            if opt_bool(args, "arrow")?.unwrap_or(true) {
                let ink = layer_ink(file, args, &lid)?;
                if let Some(a) = leader_arrow_solid(pts[0], pts[1], height, ink) {
                    add_sub_entity(file, a, &args_without(args, &["as"]), &lid, &mut aliases, &mut ids)?;
                }
            }
            leader_pts = pts;
        }
    }
    Ok(json!({
        "type": "fcf",
        "symbol": symbol_name,
        "tolerance": tolerance,
        "datums": datums,
        "frame": {"x": x0, "y": y0, "width": total_w, "height": cell_h},
        "leader": !leader_pts.is_empty(),
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_balloon(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let height = opt_f64(args, "height")?.unwrap_or(5.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("零件序号 height 必须大于 0"));
    }
    let radius = opt_f64(args, "radius")?.unwrap_or(height * 1.15);
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("零件序号 radius 必须大于 0"));
    }
    let label = opt_str(args, "number")
        .or_else(|| opt_str(args, "text"))
        .ok_or_else(|| AppError::bad_arg("零件序号需要 number 或 text 参数"))?;
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let r = add_new_entity(file, make_circle(pt(at), radius), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    add_sub_entity(
        file,
        make_std_text(label.clone(), pt(at), height, 0.0, TextAlignment::Middle),
        &t_args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    if let Some(mut leader_pts) = opt_points(args, &["points"])? {
        if leader_pts.len() < 2 {
            return Err(AppError::bad_arg("零件序号引线至少需要 2 个点"));
        }
        // 末点吸附到圆周（保持引线与序号圈精确相接）
        let last = leader_pts[leader_pts.len() - 1];
        let (dx, dy) = (at[0] - last[0], at[1] - last[1]);
        let dl = (dx * dx + dy * dy).sqrt();
        if dl > radius + 1e-6 {
            leader_pts.pop();
            leader_pts.push([at[0] - dx / dl * radius, at[1] - dy / dl * radius]);
        }
        let lp: Vec<Point> = leader_pts.iter().map(|p| pt(*p)).collect();
        add_sub_entity(file, make_polyline(&lp, false), args, &lid, &mut aliases, &mut ids)?;
        if opt_bool(args, "arrow")?.unwrap_or(true) {
            let ink = layer_ink(file, args, &lid)?;
            if let Some(a) = leader_arrow_solid(leader_pts[0], leader_pts[1], height, ink) {
                add_sub_entity(file, a, &args_without(args, &["as"]), &lid, &mut aliases, &mut ids)?;
            }
        }
    }
    Ok(json!({
        "type": "balloon",
        "number": label,
        "center": at,
        "radius": radius,
        "aliases": aliases,
        "ids": ids,
    }))
}

// ============================================================================
// 建筑制图标注符号（轴号气泡 / 标高符号 / 指北针 / 比例尺 / 索引符号 / 修订云线）
// ============================================================================

fn fmt_trimmed(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// 按可用宽度自适应文字字高（不放大，只缩小）。
fn fit_text_height(text: &str, height: f64, max_width: f64) -> f64 {
    let w = crate::dimension::strokes::text_width(text, 1.0);
    if w <= 1e-9 || max_width <= 1e-9 {
        return height;
    }
    height.min(max_width / w).max(0.5)
}

fn op_draw_grid_bubble(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = match opt_point(args, "at")? {
        Some(p) => p,
        None => req_point(args, "center")?,
    };
    let label = req_str(args, "label")?.trim().to_string();
    if label.is_empty() {
        return Err(AppError::bad_arg("轴号气泡 label 不能为空"));
    }
    let (height, radius) = match (opt_f64(args, "height")?, opt_f64(args, "radius")?) {
        (Some(h), Some(r)) => (h, r),
        (Some(h), None) => (h, h * 1.15),
        (None, Some(r)) => (r * 0.85, r),
        (None, None) => (4.5, 5.2),
    };
    if !(height > 0.0) || !(radius > 0.0) {
        return Err(AppError::bad_arg("轴号气泡 height / radius 必须大于 0"));
    }
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let mut aliases: Vec<Value> = Vec::new();
    let mut ids: Vec<Value> = Vec::new();
    let r = add_new_entity(file, make_circle(pt(at), radius), args, false)?;
    aliases.push(r.get("alias").cloned().unwrap_or(Value::Null));
    ids.push(r.get("id").cloned().unwrap_or(Value::Null));
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let th = fit_text_height(&label, height, radius * 1.55);
    add_sub_entity(
        file,
        make_std_text(label.clone(), Point::new2d(at[0], at[1]), th, 0.0, TextAlignment::Middle),
        &t_args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    let mut tail_end = None;
    if let Some(tail) = opt_f64(args, "tail")? {
        if tail > 0.0 {
            let d = opt_point(args, "direction")?.unwrap_or([0.0, -1.0]);
            let dl = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if dl < 1e-9 {
                return Err(AppError::bad_arg("轴号气泡 direction 不能为零向量"));
            }
            let (ux, uy) = (d[0] / dl, d[1] / dl);
            let start = Point::new2d(at[0] + ux * radius, at[1] + uy * radius);
            let end = Point::new2d(at[0] + ux * (radius + tail), at[1] + uy * (radius + tail));
            add_sub_entity(file, make_line(start, end), args, &lid, &mut aliases, &mut ids)?;
            tail_end = Some(json!([end.x, end.y]));
        }
    }
    Ok(json!({
        "type": "grid_bubble",
        "label": label,
        "center": at,
        "radius": radius,
        "text_height": th,
        "tail_end": tail_end,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_level_mark(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let value = match get(args, "value").or_else(|| get(args, "text")) {
        Some(Value::Number(n)) => fmt_trimmed(n.as_f64().unwrap_or(0.0)),
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return Err(AppError::bad_arg("标高符号需要 value（如 \"±0.000\" 或 3.6）")),
    };
    let height = opt_f64(args, "height")?.unwrap_or(4.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("标高符号 height 必须大于 0"));
    }
    let dir_sign = match opt_str(args, "side").as_deref().map(|s| s.trim().to_ascii_lowercase()) {
        Some(ref s) if s == "left" || s == "l" => -1.0,
        Some(ref s) if s == "right" || s == "r" || s.is_empty() => 1.0,
        Some(other) => return Err(AppError::bad_arg(format!("标高符号 side 只接受 right / left，得到 '{other}'"))),
        None => 1.0,
    };
    let shelf_len = opt_f64(args, "shelf_length")?.unwrap_or(height * 5.4);
    if !(shelf_len > height) {
        return Err(AppError::bad_arg("标高符号 shelf_length 必须大于 height"));
    }
    let half = 0.62 * height;
    let top_y = at[1] + height;
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    // 1) 倒三角：顶点落在被标注表面 at
    let tri_pts = vec![
        Point::new2d(at[0], at[1]),
        Point::new2d(at[0] - half, top_y),
        Point::new2d(at[0] + half, top_y),
    ];
    let r = add_new_entity(file, make_polyline(&tri_pts, true), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    // 2) 水平标注线
    let (x_start, x_end) = if dir_sign >= 0.0 {
        (at[0] - half, at[0] + shelf_len)
    } else {
        (at[0] + half, at[0] - shelf_len)
    };
    add_sub_entity(
        file,
        make_line(Point::new2d(x_start, top_y), Point::new2d(x_end, top_y)),
        args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    // 3) 标高数值（横线上方）
    let th = fit_text_height(&value, height, shelf_len - half - height * 0.5);
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let tx = at[0] + dir_sign * height * 0.42;
    let (align, tx) = if dir_sign >= 0.0 {
        (TextAlignment::Left, tx)
    } else {
        (TextAlignment::Right, tx)
    };
    add_sub_entity(
        file,
        make_std_text(value.clone(), Point::new2d(tx, top_y + height * 0.30), th, 0.0, align),
        &t_args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    Ok(json!({
        "type": "level_mark",
        "value": value,
        "at": at,
        "top": [at[0], top_y],
        "side": if dir_sign >= 0.0 { "right" } else { "left" },
        "text_height": th,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_north_arrow(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = match opt_point(args, "at")? {
        Some(p) => p,
        None => req_point(args, "center")?,
    };
    let radius = opt_f64(args, "radius")?.unwrap_or(12.0);
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("指北针 radius 必须大于 0"));
    }
    let height = opt_f64(args, "height")?.unwrap_or(radius * 0.62);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("指北针 height 必须大于 0"));
    }
    let angle_deg = opt_f64(args, "angle")?.unwrap_or(0.0);
    let angle = deg2rad(angle_deg);
    let (sa, ca) = angle.sin_cos();
    let label = opt_str(args, "label").unwrap_or_else(|| "N".to_string());
    let rot = |dx: f64, dy: f64| Point::new2d(at[0] + dx * ca - dy * sa, at[1] + dx * sa + dy * ca);
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let r = add_new_entity(file, make_circle(pt(at), radius), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    // 指针：左半实心箭头 + 右半空心（闭合描边）
    let apex = rot(0.0, radius * 0.86);
    let left = rot(-radius * 0.24, -radius * 0.58);
    let notch = rot(0.0, -radius * 0.30);
    let right = rot(radius * 0.24, -radius * 0.58);
    let ink = layer_ink(file, args, &lid)?;
    if let Some(solid) = make_solid(&[apex, left, notch], ink) {
        add_sub_entity(file, solid, args, &lid, &mut aliases, &mut ids)?;
    }
    add_sub_entity(file, make_polyline(&[apex, right, notch, apex], false), args, &lid, &mut aliases, &mut ids)?;
    // 标注 N（随指针旋转）
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let tpos = rot(0.0, radius + height * 1.0);
    add_sub_entity(
        file,
        make_std_text(label.clone(), tpos, height, angle, TextAlignment::Middle),
        &t_args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    Ok(json!({
        "type": "north_arrow",
        "center": at,
        "radius": radius,
        "angle": angle_deg,
        "label": label,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_scale_bar(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let segment = req_f64(args, "segment")?;
    if !(segment > 0.0) {
        return Err(AppError::bad_arg("比例尺 segment 必须大于 0"));
    }
    let count_f = opt_f64(args, "count")?.unwrap_or(4.0);
    if !(count_f >= 1.0) || count_f.fract().abs() > 1e-9 || count_f > 64.0 {
        return Err(AppError::bad_arg("比例尺 count 必须是 1..64 的整数"));
    }
    let count = count_f.round() as usize;
    let height = opt_f64(args, "height")?.unwrap_or(1.8);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("比例尺 height 必须大于 0"));
    }
    let text_height = opt_f64(args, "text_height")?.unwrap_or(height * 0.95);
    if !(text_height > 0.0) {
        return Err(AppError::bad_arg("比例尺 text_height 必须大于 0"));
    }
    let step = opt_f64(args, "step")?.unwrap_or(1.0);
    let mut labels: Vec<String> = Vec::new();
    match get(args, "labels") {
        Some(Value::Array(a)) => {
            for v in a {
                match v {
                    Value::String(s) => labels.push(s.clone()),
                    Value::Number(n) => labels.push(fmt_trimmed(n.as_f64().unwrap_or(0.0))),
                    _ => return Err(AppError::bad_arg("比例尺 labels 只能包含字符串或数字")),
                }
            }
        }
        Some(Value::String(s)) => {
            // 逗号/分号分隔，保留标签内部的空格（如 "40 m"）
            labels = s.split(|c: char| c == ',' || c == ';').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        }
        Some(_) => return Err(AppError::bad_arg("比例尺 labels 必须是数组或逗号分隔字符串")),
        None => {
            for i in 0..=count {
                labels.push(fmt_trimmed(i as f64 * step));
            }
        }
    }
    if labels.len() != count + 1 {
        return Err(AppError::bad_arg(format!(
            "比例尺 labels 数量应为 count+1 = {}，实际为 {}",
            count + 1,
            labels.len()
        )));
    }
    let (x0, y0) = (at[0], at[1]);
    let y1 = y0 + height;
    let x1 = x0 + segment * count as f64;
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let outline = vec![
        Point::new2d(x0, y0),
        Point::new2d(x1, y0),
        Point::new2d(x1, y1),
        Point::new2d(x0, y1),
    ];
    let r = add_new_entity(file, make_polyline(&outline, true), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    let ink = layer_ink(file, args, &lid)?;
    // 交替实心分段（第 0、2、4… 段填充）
    for i in (0..count).step_by(2) {
        let xa = x0 + segment * i as f64;
        let xb = xa + segment;
        let quad = [
            Point::new2d(xa, y0),
            Point::new2d(xb, y0),
            Point::new2d(xb, y1),
            Point::new2d(xa, y1),
        ];
        if let Some(solid) = make_solid(&quad, ink) {
            add_sub_entity(file, solid, args, &lid, &mut aliases, &mut ids)?;
        }
    }
    // 刻度文字（位于每段分界正下方，居中对齐）
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    for (i, label) in labels.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        let tx = x0 + segment * i as f64;
        let th = fit_text_height(label, text_height, segment * 1.6);
        add_sub_entity(
            file,
            make_std_text(label.clone(), Point::new2d(tx, y0 - th * 1.35), th, 0.0, TextAlignment::Center),
            &t_args,
            &lid,
            &mut aliases,
            &mut ids,
        )?;
    }
    Ok(json!({
        "type": "scale_bar",
        "at": at,
        "segment": segment,
        "count": count,
        "height": height,
        "labels": labels,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_index_symbol(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let top = req_str(args, "top")?.trim().to_string();
    if top.is_empty() {
        return Err(AppError::bad_arg("索引符号 top 不能为空"));
    }
    let bottom = opt_str(args, "bottom").unwrap_or_else(|| "—".to_string());
    let height = opt_f64(args, "height")?.unwrap_or(4.0);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("索引符号 height 必须大于 0"));
    }
    let radius = opt_f64(args, "radius")?.unwrap_or(height * 1.2);
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("索引符号 radius 必须大于 0"));
    }
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let r = add_new_entity(file, make_circle(pt(at), radius), args, false)?;
    let mut aliases = vec![r.get("alias").cloned().unwrap_or(Value::Null)];
    let mut ids = vec![r.get("id").cloned().unwrap_or(Value::Null)];
    // 水平分隔线
    add_sub_entity(
        file,
        make_line(Point::new2d(at[0] - radius, at[1]), Point::new2d(at[0] + radius, at[1])),
        args,
        &lid,
        &mut aliases,
        &mut ids,
    )?;
    let t_args = args_without(args, &["linetype", "line_type", "line_weight", "as"]);
    let max_w = radius * 1.62;
    let bottom_txt = bottom.trim().to_string();
    for (label, cy) in [(&top, at[1] + radius * 0.42), (&bottom_txt, at[1] - radius * 0.42)] {
        if label.is_empty() {
            continue;
        }
        let th = fit_text_height(label, height * 0.86, max_w);
        add_sub_entity(
            file,
            make_std_text(label.clone(), Point::new2d(at[0], cy), th, 0.0, TextAlignment::Middle),
            &t_args,
            &lid,
            &mut aliases,
            &mut ids,
        )?;
    }
    // 可选引线（同 balloon：末点吸附圆周）
    if let Some(mut leader_pts) = opt_points(args, &["points"])? {
        if leader_pts.len() < 2 {
            return Err(AppError::bad_arg("索引符号引线至少需要 2 个点"));
        }
        let last = leader_pts[leader_pts.len() - 1];
        let (dx, dy) = (at[0] - last[0], at[1] - last[1]);
        let dl = (dx * dx + dy * dy).sqrt();
        if dl > radius + 1e-6 {
            leader_pts.pop();
            leader_pts.push([at[0] - dx / dl * radius, at[1] - dy / dl * radius]);
        }
        let lp: Vec<Point> = leader_pts.iter().map(|p| pt(*p)).collect();
        add_sub_entity(file, make_polyline(&lp, false), args, &lid, &mut aliases, &mut ids)?;
        if opt_bool(args, "arrow")?.unwrap_or(true) {
            let ink = layer_ink(file, args, &lid)?;
            if let Some(a) = leader_arrow_solid(leader_pts[0], leader_pts[1], height, ink) {
                add_sub_entity(file, a, &args_without(args, &["as"]), &lid, &mut aliases, &mut ids)?;
            }
        }
    }
    Ok(json!({
        "type": "index_symbol",
        "top": top,
        "bottom": bottom_txt,
        "center": at,
        "radius": radius,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn op_draw_revision_cloud(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let bump_f = opt_f64(args, "radius")?.unwrap_or(3.0);
    if !(bump_f > 0.0) {
        return Err(AppError::bad_arg("修订云线 radius 必须大于 0"));
    }
    let verts: Vec<[f64; 2]> = if let Some(pts) = opt_points(args, &["points"])? {
        if pts.len() < 3 {
            return Err(AppError::bad_arg("修订云线 points 至少需要 3 个顶点"));
        }
        pts
    } else {
        let a = req_point(args, "from")?;
        let b = req_point(args, "to")?;
        let (x0, x1) = if a[0] <= b[0] { (a[0], b[0]) } else { (b[0], a[0]) };
        let (y0, y1) = if a[1] <= b[1] { (a[1], b[1]) } else { (b[1], a[1]) };
        if (x1 - x0) < 1e-6 || (y1 - y0) < 1e-6 {
            return Err(AppError::bad_arg("修订云线 from/to 不能重合或退化"));
        }
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    };
    // 多边形有向面积：>0 逆时针（外法线在右侧），<0 顺时针（外法线在左侧）
    let mut area2 = 0.0;
    for i in 0..verts.len() {
        let p = verts[i];
        let q = verts[(i + 1) % verts.len()];
        area2 += p[0] * q[1] - q[0] * p[1];
    }
    if area2.abs() < 1e-9 {
        return Err(AppError::bad_arg("修订云线多边形面积为零"));
    }
    let ccw = area2 > 0.0;
    const SUB: usize = 7; // 每个凸弧的采样段数
    let mut pts: Vec<Point> = Vec::new();
    let mut bumps = 0usize;
    let n_v = verts.len();
    for i in 0..n_v {
        let a = verts[i];
        let b = verts[(i + 1) % n_v];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (nx, ny) = if ccw { (uy, -ux) } else { (-uy, ux) };
        let n = ((len / bump_f).round() as usize).max(1);
        let chord = len / n as f64;
        let amp = chord * 0.5;
        for j in 0..n {
            for k in 0..SUB {
                let f = (j as f64 + k as f64 / SUB as f64) * chord;
                let local = k as f64 / SUB as f64;
                // 每个凸弧的半圆状正弦包络：两端落回基线（云线尖点），中间向外鼓出 amp
                let bump_sin = (std::f64::consts::PI * local).sin();
                pts.push(Point::new2d(a[0] + ux * f + nx * amp * bump_sin, a[1] + uy * f + ny * amp * bump_sin));
            }
            bumps += 1;
        }
    }
    if pts.len() < 3 {
        return Err(AppError::bad_arg("修订云线顶点过少"));
    }
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &pts {
        minx = minx.min(p.x);
        maxx = maxx.max(p.x);
        miny = miny.min(p.y);
        maxy = maxy.max(p.y);
    }
    let r = add_new_entity(file, make_polyline(&pts, true), args, false)?;
    Ok(json!({
        "type": "revision_cloud",
        "vertices": n_v,
        "bumps": bumps,
        "points": pts.len(),
        "bounds": {"x": minx, "y": miny, "width": maxx - minx, "height": maxy - miny},
        "aliases": [r.get("alias").cloned().unwrap_or(Value::Null)],
        "ids": [r.get("id").cloned().unwrap_or(Value::Null)],
    }))
}

// ============================================================================
// PCB 语义 op（焊盘 / 过孔 / 走线 / 铺铜 / 封装）
// ============================================================================
//
// 所有尺寸为图纸世界单位（mm）。焊盘/过孔/铺铜/走线生成 Hatch 实体（SOLID 或图案填充），
// 过孔钻孔与热焊盘/禁布圆通过 even-odd 孔环挖空，因此对 frame/render/bbox/query 全透明。
// 颜色规则：显式 `color` > 图层颜色（图层默认白视为未着色，用 op 的默认铜/绿油色）。

type PcbColor = (u8, u8, u8);

fn pcb_parse_size_value(v: &Value) -> AppResult<[f64; 2]> {
    match v {
        Value::Array(a) if a.len() == 2 => {
            let w = num_value(&a[0]).ok_or_else(|| AppError::bad_arg("尺寸数组必须是两个数值 [w, h]"))?;
            let h = num_value(&a[1]).ok_or_else(|| AppError::bad_arg("尺寸数组必须是两个数值 [w, h]"))?;
            Ok([w, h])
        }
        Value::String(s) => {
            let parts: Vec<&str> = s
                .split(|c: char| c == ',' || c == 'x' || c == 'X' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .collect();
            if parts.len() == 2 {
                let w = parts[0].parse::<f64>().map_err(|_| AppError::bad_arg(format!("尺寸 '{s}' 的 w 不是数值")))?;
                let h = parts[1].parse::<f64>().map_err(|_| AppError::bad_arg(format!("尺寸 '{s}' 的 h 不是数值")))?;
                Ok([w, h])
            } else {
                Err(AppError::bad_arg(format!("无法解析尺寸 '{s}'，期望 [w,h] 或 \"w,h\"")))
            }
        }
        _ => Err(AppError::bad_arg("尺寸必须是 [w,h] 或 \"w,h\"")),
    }
}

fn opt_size(args: &Value, key: &str) -> AppResult<Option<[f64; 2]>> {
    match get(args, key) {
        None => Ok(None),
        Some(v) => Ok(Some(pcb_parse_size_value(v)?)),
    }
}

fn req_size(args: &Value, key: &str) -> AppResult<[f64; 2]> {
    opt_size(args, key)?.ok_or_else(|| AppError::bad_arg(format!("缺少尺寸参数 '{key}'（[w,h] 或 \"w,h\"）")))
}

/// 数值参数：接受数字、数字字符串，或数组（取首个元素，如 bga 的 `pad: [0.3,0.3]`）。
fn pcb_number_arg(args: &Value, key: &str) -> AppResult<Option<f64>> {
    match get(args, key) {
        None => Ok(None),
        Some(Value::Array(a)) if !a.is_empty() => match num_value(&a[0]) {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是数值"))),
        },
        Some(v) => match num_value(v) {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(AppError::bad_arg(format!("参数 '{key}' 必须是数值"))),
        },
    }
}

fn rot_xy(x: f64, y: f64, deg: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (x * c - y * s, x * s + y * c)
}

fn xf_point(at: [f64; 2], rot_deg: f64, p: [f64; 2]) -> [f64; 2] {
    let (rx, ry) = rot_xy(p[0], p[1], rot_deg);
    [at[0] + rx, at[1] + ry]
}

fn xf_poly(at: [f64; 2], rot_deg: f64, poly: &[[f64; 2]]) -> Vec<[f64; 2]> {
    poly.iter().map(|p| xf_point(at, rot_deg, *p)).collect()
}

fn circle_poly(cx: f64, cy: f64, r: f64, n: usize) -> Vec<[f64; 2]> {
    let n = n.max(6);
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// 圆角矩形（`r=0` 退化为普通矩形），先按局部坐标构造再绕中心旋转 `rot_deg`。
fn round_rect_poly(cx: f64, cy: f64, w: f64, h: f64, r: f64, rot_deg: f64) -> Vec<[f64; 2]> {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let rr = r.clamp(0.0, hx.min(hy));
    let mut local: Vec<(f64, f64)> = Vec::new();
    if rr <= 1e-9 {
        local.extend_from_slice(&[(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)]);
    } else {
        let n = 6usize;
        let arcs = [
            (hx - rr, -hy + rr, -90.0f64, 0.0f64),
            (hx - rr, hy - rr, 0.0, 90.0),
            (-hx + rr, hy - rr, 90.0, 180.0),
            (-hx + rr, -hy + rr, 180.0, 270.0),
        ];
        for (acx, acy, a0, a1) in arcs {
            for i in 0..=n {
                let a = (a0 + (a1 - a0) * i as f64 / n as f64).to_radians();
                local.push((acx + rr * a.cos(), acy + rr * a.sin()));
            }
        }
    }
    local
        .into_iter()
        .map(|(x, y)| {
            let (rx, ry) = rot_xy(x, y, rot_deg);
            [cx + rx, cy + ry]
        })
        .collect()
}

/// 椭圆长圆（stadium）：直边 + 两端半圆。
fn oval_poly(cx: f64, cy: f64, w: f64, h: f64, rot_deg: f64) -> Vec<[f64; 2]> {
    let n = 10usize;
    let mut local: Vec<(f64, f64)> = Vec::new();
    if w >= h {
        let r = h * 0.5;
        let cr = (w - h) * 0.5;
        for i in 0..=n {
            let a = (-90.0 + 180.0 * i as f64 / n as f64).to_radians();
            local.push((cr + r * a.cos(), r * a.sin()));
        }
        for i in 0..=n {
            let a = (90.0 + 180.0 * i as f64 / n as f64).to_radians();
            local.push((-cr + r * a.cos(), r * a.sin()));
        }
    } else {
        let r = w * 0.5;
        let cr = (h - w) * 0.5;
        for i in 0..=n {
            let a = (180.0 * i as f64 / n as f64).to_radians();
            local.push((r * a.cos(), cr + r * a.sin()));
        }
        for i in 0..=n {
            let a = (180.0 + 180.0 * i as f64 / n as f64).to_radians();
            local.push((r * a.cos(), -cr + r * a.sin()));
        }
    }
    local
        .into_iter()
        .map(|(x, y)| {
            let (rx, ry) = rot_xy(x, y, rot_deg);
            [cx + rx, cy + ry]
        })
        .collect()
}

fn pcb_pad_poly(cx: f64, cy: f64, w: f64, h: f64, shape: &str, radius: f64, rot: f64) -> Vec<[f64; 2]> {
    match shape {
        "circle" => circle_poly(cx, cy, w * 0.5, 32),
        "rect" => round_rect_poly(cx, cy, w, h, 0.0, rot),
        "oval" => oval_poly(cx, cy, w, h, rot),
        _ => round_rect_poly(cx, cy, w, h, radius, rot),
    }
}

fn scaled_size(a: [f64; 2], s: f64) -> [f64; 2] {
    [a[0] * s, a[1] * s]
}

fn poly_area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s * 0.5
}

fn poly_bbox(poly: &[[f64; 2]]) -> Option<[f64; 4]> {
    let mut it = poly.iter();
    let first = it.next()?;
    let mut b = [first[0], first[1], first[0], first[1]];
    for p in it {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].min(p[1]);
        b[2] = b[2].max(p[0]);
        b[3] = b[3].max(p[1]);
    }
    Some(b)
}

fn bbox_union(acc: &mut Option<[f64; 4]>, b: Option<[f64; 4]>) {
    if let Some(b) = b {
        *acc = Some(match *acc {
            None => b,
            Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
        });
    }
}

fn bbox_json(b: Option<[f64; 4]>) -> Value {
    match b {
        Some(b) => json!({"x": b[0], "y": b[1], "width": b[2] - b[0], "height": b[3] - b[1]}),
        None => Value::Null,
    }
}

/// 图层颜色（图层默认白视为未着色，回退到 fallback）。
fn pcb_layer_rgb(file: &DrawingFile, lid: &ObjectId, fallback: PcbColor) -> PcbColor {
    match file.doc.get_layer(lid).map(|l| l.color()) {
        Some(c) if (c.red, c.green, c.blue) != (255, 255, 255) => (c.red, c.green, c.blue),
        _ => fallback,
    }
}

/// 填充色：显式 `color` > 图层颜色 > fallback。
fn pcb_fill_color(file: &DrawingFile, args: &Value, lid: &ObjectId, fallback: PcbColor) -> AppResult<PcbColor> {
    if let Some(c) = opt_color(args, "color")? {
        return Ok(c);
    }
    Ok(pcb_layer_rgb(file, lid, fallback))
}

/// 构造 PCB 填充实体（Hatch）：`pattern` 为 SOLID 时实心并按 even-odd 挖孔；
/// 其他图案名（ANSI31/GRID/...）由渲染器裁剪到边界内并避开孔环。
fn make_pcb_fill(
    poly: &[[f64; 2]],
    holes: &[Vec<[f64; 2]>],
    color: PcbColor,
    pattern: &str,
    scale: f64,
    angle_deg: f64,
) -> AppResult<Entity> {
    let pts: Vec<Point> = poly.iter().map(|p| pt(*p)).collect();
    let mut e = make_hatch(&pts, color).ok_or_else(|| AppError::bad_arg("PCB 填充边界至少需要 3 个顶点"))?;
    let pat = pattern.trim().to_ascii_uppercase();
    if let EntityGeometry::Hatch { pattern_name, pattern_scale, pattern_angle, solid_fill, boundary_paths, .. } = e.geometry_mut() {
        *pattern_name = if pat.is_empty() { "SOLID".to_string() } else { pat.clone() };
        *pattern_scale = scale.max(1e-6);
        *pattern_angle = deg2rad(angle_deg);
        *solid_fill = pat.is_empty() || pat == "SOLID";
        for ring in holes {
            if ring.len() < 3 {
                continue;
            }
            let rp: Vec<Point> = ring.iter().map(|p| pt(*p)).collect();
            if let Some(b) = crate::data_structure::entity_factory::make_hatch_boundary(&rp, BoundaryType::Hole, false) {
                boundary_paths.push(b);
            }
        }
    }
    Ok(e)
}

/// 把实体加入指定图层（不套用实体的 color/line 属性），分配别名并记录到 aliases/ids。
fn add_pcb_entity(
    file: &mut DrawingFile,
    mut entity: Entity,
    lid: &ObjectId,
    user_alias: Option<&str>,
    aliases: &mut Vec<Value>,
    ids: &mut Vec<Value>,
) -> AppResult<String> {
    entity.set_layer_id(lid.clone());
    let id = file.doc.add_entity(entity);
    let alias = file.assign_alias(&id, user_alias)?;
    aliases.push(json!(alias));
    ids.push(json!(id.to_string()));
    Ok(alias)
}

#[allow(clippy::too_many_arguments)]
fn add_pcb_fill(
    file: &mut DrawingFile,
    poly: &[[f64; 2]],
    holes: &[Vec<[f64; 2]>],
    lid: &ObjectId,
    color: PcbColor,
    pattern: &str,
    scale: f64,
    angle_deg: f64,
    user_alias: Option<&str>,
    aliases: &mut Vec<Value>,
    ids: &mut Vec<Value>,
) -> AppResult<String> {
    if poly.len() < 3 {
        return Err(AppError::bad_arg("PCB 填充多边形至少需要 3 个顶点"));
    }
    let e = make_pcb_fill(poly, holes, color, pattern, scale, angle_deg)?;
    add_pcb_entity(file, e, lid, user_alias, aliases, ids)
}

fn add_pcb_stroke(
    file: &mut DrawingFile,
    pts: &[[f64; 2]],
    closed: bool,
    lid: &ObjectId,
    aliases: &mut Vec<Value>,
    ids: &mut Vec<Value>,
) -> AppResult<String> {
    let p: Vec<Point> = pts.iter().map(|p| pt(*p)).collect();
    let e = make_polyline(&p, closed);
    add_pcb_entity(file, e, lid, None, aliases, ids)
}

/// 凸多边形（简单四边形）按逆时针/顺时针统一填充，用于走线线段、斜接角与辐条。
fn quad_poly(a: [f64; 2], b: [f64; 2], half_w: f64, dir: [f64; 2]) -> Vec<[f64; 2]> {
    let nx = -dir[1] * half_w;
    let ny = dir[0] * half_w;
    vec![[a[0] - nx, a[1] - ny], [b[0] - nx, b[1] - ny], [b[0] + nx, b[1] + ny], [a[0] + nx, a[1] + ny]]
}

// ----------------------------------------------------------------------------
// draw.pcb_pad
// ----------------------------------------------------------------------------

fn op_draw_pcb_pad(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let size = req_size(args, "size")?;
    let (w, h) = (size[0], size[1]);
    if !(w > 0.0 && h > 0.0) || !w.is_finite() || !h.is_finite() {
        return Err(AppError::bad_arg("draw.pcb_pad 的 size 宽高必须大于 0"));
    }
    let shape_raw = opt_str(args, "shape").unwrap_or_else(|| "roundrect".to_string()).to_ascii_lowercase().replace('-', "");
    let shape: &'static str = match shape_raw.as_str() {
        "" | "roundrect" | "rounded" | "rrect" | "round_rect" => "roundrect",
        "rect" | "rectangle" | "square" => "rect",
        "circle" | "round" | "disc" => "circle",
        "oval" | "obround" | "stadium" | "slot" => "oval",
        other => return Err(AppError::bad_arg(format!("draw.pcb_pad 不支持的 shape '{other}'（roundrect/rect/circle/oval）"))),
    };
    let rotation = opt_f64(args, "rotation")?.unwrap_or(0.0);
    let radius = match shape {
        "roundrect" => opt_f64(args, "radius")?.unwrap_or(0.25 * w.min(h)).clamp(0.0, 0.5 * w.min(h)),
        _ => 0.0,
    };
    let drill = opt_f64(args, "drill")?.unwrap_or(0.0);
    if drill < 0.0 || !drill.is_finite() {
        return Err(AppError::bad_arg("draw.pcb_pad 的 drill 不能为负"));
    }
    if drill > 0.0 && drill >= w.min(h) {
        return Err(AppError::bad_arg("draw.pcb_pad 的 drill 必须小于焊盘短边"));
    }
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let color = pcb_fill_color(file, args, &lid, (245, 158, 11))?;
    let poly = pcb_pad_poly(at[0], at[1], w, h, shape, radius, rotation);
    let mut holes: Vec<Vec<[f64; 2]>> = Vec::new();
    if drill > 0.0 {
        holes.push(circle_poly(at[0], at[1], drill * 0.5, 20));
    }
    let mut aliases = Vec::new();
    let mut ids = Vec::new();
    let alias = add_pcb_fill(file, &poly, &holes, &lid, color, "SOLID", 1.0, 0.0, opt_str(args, "as").as_deref(), &mut aliases, &mut ids)?;
    if let Some(ol) = opt_str(args, "outline_layer") {
        let olid = file.target_layer(Some(&ol))?;
        add_pcb_stroke(file, &poly, true, &olid, &mut aliases, &mut ids)?;
    }
    let outer_area = poly_area(&poly).abs();
    let area = outer_area - if drill > 0.0 { std::f64::consts::PI * drill * drill * 0.25 } else { 0.0 };
    let bb = poly_bbox(&poly);
    Ok(json!({
        "type": "pcb_pad",
        "shape": shape,
        "center": at,
        "size": [w, h],
        "radius": radius,
        "rotation": rotation,
        "drill": drill,
        "area": area,
        "bounds": bbox_json(bb),
        "alias": alias,
        "aliases": aliases,
        "ids": ids,
    }))
}

// ----------------------------------------------------------------------------
// draw.pcb_via
// ----------------------------------------------------------------------------

fn op_draw_pcb_via(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let pad = opt_f64(args, "pad")?.unwrap_or(0.45);
    let drill = opt_f64(args, "drill")?.unwrap_or(0.20);
    if !(pad > 0.0) || !(drill > 0.0) {
        return Err(AppError::bad_arg("draw.pcb_via 的 pad 与 drill 必须大于 0"));
    }
    if drill >= pad {
        return Err(AppError::bad_arg("draw.pcb_via 的 drill 必须小于 pad 外径"));
    }
    let kind_raw = opt_str(args, "kind").unwrap_or_else(|| "through".to_string()).to_ascii_lowercase();
    let kind: &'static str = match kind_raw.as_str() {
        "" | "through" | "thru" | "th" => "through",
        "blind" | "bl" => "blind",
        "buried" | "bu" => "buried",
        "micro" | "u" | "laser" | "microvia" => "micro",
        other => return Err(AppError::bad_arg(format!("draw.pcb_via 不支持的 kind '{other}'（through/blind/buried/micro）"))),
    };
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let color = pcb_fill_color(file, args, &lid, (100, 116, 139))?;
    let outer = circle_poly(at[0], at[1], pad * 0.5, 32);
    let hole = circle_poly(at[0], at[1], drill * 0.5, 20);
    let mut aliases = Vec::new();
    let mut ids = Vec::new();
    let alias = add_pcb_fill(file, &outer, &[hole], &lid, color, "SOLID", 1.0, 0.0, opt_str(args, "as").as_deref(), &mut aliases, &mut ids)?;
    if let Some(ol) = opt_str(args, "outline_layer") {
        let olid = file.target_layer(Some(&ol))?;
        add_pcb_stroke(file, &outer, true, &olid, &mut aliases, &mut ids)?;
    }
    let area = std::f64::consts::PI * (pad * pad - drill * drill) * 0.25;
    let bb = poly_bbox(&outer);
    Ok(json!({
        "type": "pcb_via",
        "kind": kind,
        "center": at,
        "pad": pad,
        "drill": drill,
        "annular": (pad - drill) * 0.5,
        "area": area,
        "bounds": bbox_json(bb),
        "alias": alias,
        "aliases": aliases,
        "ids": ids,
    }))
}

// ----------------------------------------------------------------------------
// draw.pcb_trace
// ----------------------------------------------------------------------------

fn op_draw_pcb_trace(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let pts = req_points(args, &["points"])?;
    if pts.len() < 2 {
        return Err(AppError::bad_arg("draw.pcb_trace 至少需要 2 个折点"));
    }
    let width = req_f64(args, "width")?;
    if !(width > 0.0) {
        return Err(AppError::bad_arg("draw.pcb_trace 的 width 必须大于 0"));
    }
    let closed = flag(args, "closed");
    let cap = opt_str(args, "cap").unwrap_or_else(|| "round".to_string()).to_ascii_lowercase();
    let cap: &'static str = match cap.as_str() {
        "" | "round" => "round",
        "square" | "extend" | "extended" => "square",
        "butt" | "flat" | "none" => "butt",
        other => return Err(AppError::bad_arg(format!("draw.pcb_trace 不支持的 cap '{other}'（round/square/butt）"))),
    };
    let joint = opt_str(args, "joint").unwrap_or_else(|| "round".to_string()).to_ascii_lowercase();
    let joint: &'static str = match joint.as_str() {
        "" | "round" => "round",
        "miter" | "sharp" => "miter",
        other => return Err(AppError::bad_arg(format!("draw.pcb_trace 不支持的 joint '{other}'（round/miter）"))),
    };
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let color = pcb_fill_color(file, args, &lid, (185, 28, 28))?;
    let r = width * 0.5;
    let n = pts.len();
    let seg_count = if closed { n } else { n - 1 };
    let mut polys: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut length = 0.0f64;
    let mut segments = 0usize;
    let mut dirs: Vec<[f64; 2]> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-12 {
            dirs.push([0.0, 0.0]);
            continue;
        }
        length += l;
        segments += 1;
        let u = [dx / l, dy / l];
        dirs.push(u);
        let mut aa = a;
        let mut bb = b;
        if cap == "square" && !closed {
            if i == 0 {
                aa = [a[0] - u[0] * r, a[1] - u[1] * r];
            }
            if i == seg_count - 1 {
                bb = [b[0] + u[0] * r, b[1] + u[1] * r];
            }
        }
        polys.push(quad_poly(aa, bb, r, u));
    }
    let mut discs: Vec<[f64; 2]> = Vec::new();
    if cap == "round" && !closed {
        discs.push(pts[0]);
        discs.push(pts[n - 1]);
    }
    if joint == "round" {
        if closed {
            for p in &pts {
                discs.push(*p);
            }
        } else {
            for p in &pts[1..n - 1] {
                discs.push(*p);
            }
        }
    } else {
        // 斜接：在拐点外侧补三角形 [p, o1, m, o2]
        let vertex_count = if closed { n } else { n.saturating_sub(2) };
        for k in 0..vertex_count {
            let (i, ip, inx) = if closed { (k, (k + n - 1) % n, (k + 1) % n) } else { (k + 1, k, k + 2) };
            // 用实际方向向量（跳过零长度段时保守退化）
            let d1 = dir_of(pts[ip], pts[i]);
            let d2 = dir_of(pts[i], pts[inx]);
            let (Some(d1), Some(d2)) = (d1, d2) else { continue };
            let cross = d1[0] * d2[1] - d1[1] * d2[0];
            if cross.abs() < 1e-6 {
                continue;
            }
            // 左法向 nL=(-uy, ux)；左转时外侧为右法向（乘 -1）
            let side = if cross > 0.0 { -1.0 } else { 1.0 };
            let n1 = [-d1[1], d1[0]];
            let n2 = [-d2[1], d2[0]];
            let bx = side * (n1[0] + n2[0]);
            let by = side * (n1[1] + n2[1]);
            let bl = (bx * bx + by * by).sqrt();
            if bl < 1e-9 {
                continue;
            }
            let cos_half = ((bx / bl) * n1[0] + (by / bl) * n1[1]) * side;
            if cos_half <= 0.05 {
                continue;
            }
            let miter_len = (r / cos_half).min(r * 6.0);
            let p = pts[i];
            let o1 = [p[0] + side * n1[0] * r, p[1] + side * n1[1] * r];
            let o2 = [p[0] + side * n2[0] * r, p[1] + side * n2[1] * r];
            let m = [p[0] + (bx / bl) * miter_len, p[1] + (by / bl) * miter_len];
            polys.push(vec![p, o1, m, o2]);
        }
    }
    for c in &discs {
        polys.push(circle_poly(c[0], c[1], r, 14));
    }
    let mut aliases = Vec::new();
    let mut ids = Vec::new();
    let mut first_alias: Option<String> = None;
    let user_alias = opt_str(args, "as");
    for (idx, poly) in polys.iter().enumerate() {
        let ua = if idx == 0 { user_alias.as_deref() } else { None };
        let a = add_pcb_fill(file, poly, &[], &lid, color, "SOLID", 1.0, 0.0, ua, &mut aliases, &mut ids)?;
        if first_alias.is_none() {
            first_alias = Some(a);
        }
    }
    let alias = first_alias.map(Value::String).unwrap_or(Value::Null);
    Ok(json!({
        "type": "pcb_trace",
        "points": n,
        "segments": segments,
        "pieces": polys.len(),
        "length": length,
        "width": width,
        "cap": cap,
        "joint": joint,
        "closed": closed,
        "alias": alias,
        "aliases": aliases,
        "ids": ids,
    }))
}

fn dir_of(a: [f64; 2], b: [f64; 2]) -> Option<[f64; 2]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-12 {
        None
    } else {
        Some([dx / l, dy / l])
    }
}

// ----------------------------------------------------------------------------
// draw.pcb_pour
// ----------------------------------------------------------------------------

struct PcbThermal {
    at: [f64; 2],
    r: f64,
    spokes: usize,
    width: f64,
    rot: f64,
    clearance: Option<f64>,
}

fn parse_pcb_circles(args: &Value, key: &str) -> AppResult<Vec<[f64; 3]>> {
    let Some(v) = get(args, key) else { return Ok(Vec::new()) };
    let Value::Array(items) = v else {
        return Err(AppError::bad_arg(format!("参数 '{key}' 必须是数组 [{{at,r}}] 或 [x,y,r]")));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let (at, r) = match item {
            Value::Object(m) => {
                let atv = m.get("at").ok_or_else(|| AppError::bad_arg(format!("'{key}' 的元素对象需要 at")))?;
                let at = parse_xy_value(atv)?;
                let r = m
                    .get("r")
                    .or_else(|| m.get("radius"))
                    .and_then(num_value)
                    .ok_or_else(|| AppError::bad_arg(format!("'{key}' 的元素对象需要数值 r")))?;
                (at, r)
            }
            Value::Array(a) if a.len() >= 3 => {
                let x = num_value(&a[0]).ok_or_else(|| AppError::bad_arg(format!("'{key}' 的 x 不是数值")))?;
                let y = num_value(&a[1]).ok_or_else(|| AppError::bad_arg(format!("'{key}' 的 y 不是数值")))?;
                let r = num_value(&a[2]).ok_or_else(|| AppError::bad_arg(format!("'{key}' 的 r 不是数值")))?;
                ([x, y], r)
            }
            _ => return Err(AppError::bad_arg(format!("'{key}' 的元素必须是 {{\"at\":[x,y],\"r\":r}} 或 [x,y,r]"))),
        };
        if !(r > 0.0) || !r.is_finite() {
            return Err(AppError::bad_arg(format!("'{key}' 的 r 必须大于 0")));
        }
        out.push([at[0], at[1], r]);
    }
    Ok(out)
}

fn parse_pcb_thermals(args: &Value) -> AppResult<Vec<PcbThermal>> {
    let Some(v) = get(args, "thermals") else { return Ok(Vec::new()) };
    let Value::Array(items) = v else {
        return Err(AppError::bad_arg("参数 'thermals' 必须是数组 [{at,r,spokes,width,rot,clearance}]"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Value::Object(m) = item else {
            return Err(AppError::bad_arg("'thermals' 的每个元素必须是对象 {at,r,spokes,width,rot,clearance}"));
        };
        let atv = m.get("at").ok_or_else(|| AppError::bad_arg("'thermals' 元素需要 at"))?;
        let at = parse_xy_value(atv)?;
        let r = m
            .get("r")
            .or_else(|| m.get("radius"))
            .and_then(num_value)
            .ok_or_else(|| AppError::bad_arg("'thermals' 元素需要数值 r"))?;
        if !(r > 0.0) || !r.is_finite() {
            return Err(AppError::bad_arg("'thermals' 的 r 必须大于 0"));
        }
        let spokes = match m.get("spokes").and_then(num_value) {
            Some(x) if x >= 1.0 && (x.fract()).abs() < 1e-9 => x as usize,
            None => 4,
            _ => return Err(AppError::bad_arg("'thermals' 的 spokes 必须是 ≥1 的整数")),
        };
        let width = match m.get("width").and_then(num_value) {
            Some(x) if x > 0.0 => x,
            None => 0.25,
            _ => return Err(AppError::bad_arg("'thermals' 的 width 必须大于 0")),
        };
        let rot = match m.get("rot").and_then(num_value) {
            Some(x) => x,
            None => 0.0,
        };
        let clearance = match m.get("clearance").and_then(num_value) {
            Some(x) if x >= 0.0 => Some(x),
            None => None,
            _ => return Err(AppError::bad_arg("'thermals' 的 clearance 不能为负")),
        };
        out.push(PcbThermal { at, r, spokes, width, rot, clearance });
    }
    Ok(out)
}

fn op_draw_pcb_pour(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let boundary = req_points(args, &["boundary", "points"])?;
    if boundary.len() < 3 {
        return Err(AppError::bad_arg("draw.pcb_pour 的 boundary 至少需要 3 个顶点"));
    }
    if poly_area(&boundary).abs() < 1e-12 {
        return Err(AppError::bad_arg("draw.pcb_pour 的 boundary 面积必须大于 0"));
    }
    let pattern = opt_str(args, "pattern").unwrap_or_else(|| "SOLID".to_string());
    let scale = opt_f64(args, "scale")?.unwrap_or(1.0);
    let angle = opt_f64(args, "angle")?.unwrap_or(0.0);
    let clearance = opt_f64(args, "clearance")?.unwrap_or(0.25);
    if clearance < 0.0 {
        return Err(AppError::bad_arg("draw.pcb_pour 的 clearance 不能为负"));
    }
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let color = pcb_fill_color(file, args, &lid, (253, 230, 138))?;
    let mut holes = opt_hatch_holes(args)?;
    let keepouts = parse_pcb_circles(args, "keepouts")?;
    for k in &keepouts {
        holes.push(circle_poly(k[0], k[1], k[2] + clearance, 16));
    }
    let thermals = parse_pcb_thermals(args)?;
    let mut spoke_polys: Vec<Vec<[f64; 2]>> = Vec::new();
    for t in &thermals {
        let cl = t.clearance.unwrap_or(clearance);
        let r_clear = t.r + cl;
        holes.push(circle_poly(t.at[0], t.at[1], r_clear, 20));
        let r_in = t.r * 0.85;
        let r_out = r_clear + (cl * 0.75).max(0.08);
        let half_w = t.width * 0.5;
        for k in 0..t.spokes {
            let a = (t.rot + (k as f64) * 360.0 / (t.spokes as f64)).to_radians();
            let dir = [a.cos(), a.sin()];
            let p1 = [t.at[0] + dir[0] * r_in, t.at[1] + dir[1] * r_in];
            let p2 = [t.at[0] + dir[0] * r_out, t.at[1] + dir[1] * r_out];
            spoke_polys.push(quad_poly(p1, p2, half_w, dir));
        }
    }
    let mut aliases = Vec::new();
    let mut ids = Vec::new();
    let alias = add_pcb_fill(
        file,
        &boundary,
        &holes,
        &lid,
        color,
        &pattern,
        scale,
        angle,
        opt_str(args, "as").as_deref(),
        &mut aliases,
        &mut ids,
    )?;
    let mut spoke_count = 0usize;
    for sp in &spoke_polys {
        add_pcb_fill(file, sp, &[], &lid, color, "SOLID", 1.0, 0.0, None, &mut aliases, &mut ids)?;
        spoke_count += 1;
    }
    let bb = poly_bbox(&boundary);
    Ok(json!({
        "type": "pcb_pour",
        "pattern": pattern.to_ascii_uppercase(),
        "scale": scale,
        "angle": angle,
        "clearance": clearance,
        "hole_count": holes.len(),
        "keepout_count": keepouts.len(),
        "thermal_count": thermals.len(),
        "spoke_count": spoke_count,
        "bounds": bbox_json(bb),
        "alias": alias,
        "aliases": aliases,
        "ids": ids,
    }))
}

// ----------------------------------------------------------------------------
// draw.pcb_footprint
// ----------------------------------------------------------------------------

/// 解析 `thermal_vias`：{rows,cols,pitch,pad,drill} → (rows, cols, pitch, pad, drill)。
fn parse_thermal_vias(args: &Value) -> AppResult<Option<(usize, usize, f64, f64, f64)>> {
    let Some(v) = get(args, "thermal_vias") else { return Ok(None) };
    match v {
        Value::Bool(false) => Ok(None),
        Value::Object(m) => {
            let rows = m.get("rows").and_then(num_value).unwrap_or(1.0);
            let cols = m.get("cols").and_then(num_value).unwrap_or(1.0);
            if !(rows >= 1.0) || (rows.fract()).abs() > 1e-9 || !(cols >= 1.0) || (cols.fract()).abs() > 1e-9 {
                return Err(AppError::bad_arg("thermal_vias 的 rows/cols 必须是 ≥1 的整数"));
            }
            let pitch = m.get("pitch").and_then(num_value).unwrap_or(0.9);
            let pad = m.get("pad").and_then(num_value).unwrap_or(0.3);
            let drill = m.get("drill").and_then(num_value).unwrap_or(0.15);
            if !(pitch > 0.0) || !(pad > drill) || drill <= 0.0 {
                return Err(AppError::bad_arg("thermal_vias 需要 pitch>0 且 0<drill<pad"));
            }
            Ok(Some((rows as usize, cols as usize, pitch, pad, drill)))
        }
        _ => Err(AppError::bad_arg("thermal_vias 必须是对象 {rows,cols,pitch,pad,drill} 或 false")),
    }
}

struct PcbFanout {
    pad: f64,
    drill: f64,
    stub: f64,
    offset: f64,
    layer: Option<String>,
    via_layer: Option<String>,
}

fn parse_fanout(args: &Value, pitch: f64, pad_d: f64) -> AppResult<Option<PcbFanout>> {
    let Some(v) = get(args, "fanout") else { return Ok(None) };
    match v {
        Value::Bool(false) => Ok(None),
        Value::Bool(true) | Value::Object(_) => {
            let m = v.as_object();
            let g = |k: &str| m.and_then(|mm| mm.get(k)).and_then(num_value);
            let pad = g("pad").unwrap_or(0.25);
            let drill = g("drill").unwrap_or(0.10);
            let stub = g("stub").unwrap_or(pad_d * 0.35);
            let offset = g("offset").unwrap_or(pitch * 0.8);
            let layer = m.and_then(|mm| mm.get("layer")).and_then(|x| x.as_str()).map(|s| s.to_string());
            let via_layer = m.and_then(|mm| mm.get("via_layer")).and_then(|x| x.as_str()).map(|s| s.to_string());
            if !(offset > pad_d * 0.5 + pad * 0.5) {
                return Err(AppError::bad_arg("fanout.offset 必须大于球径一半 + 过孔半径"));
            }
            if !(pad > drill) || drill <= 0.0 || !(stub > 0.0) {
                return Err(AppError::bad_arg("fanout 需要 0<drill<pad 且 stub>0"));
            }
            Ok(Some(PcbFanout { pad, drill, stub, offset, layer, via_layer }))
        }
        _ => Err(AppError::bad_arg("fanout 必须是对象 {pad,drill,stub,offset,layer,via_layer} 或 false")),
    }
}

fn op_draw_pcb_footprint(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let kind_raw = req_str(args, "kind")?.to_ascii_lowercase().replace('-', "_");
    let kind: &'static str = match kind_raw.as_str() {
        "chip" | "passive" | "r" | "c" | "l" => "chip",
        "dual" | "sop" | "soic" | "tssop" | "msop" => "dual",
        "quad" | "qfp" | "qfn" | "lqfp" | "tqfp" => "quad",
        "bga" | "fbga" | "tfbga" | "csp" | "wlcsp" => "bga",
        "fpc" | "connector" | "fpc_connector" => "fpc",
        "usb_c" | "usbc" | "type_c" | "usb" => "usb_c",
        "crystal" | "xtal" => "crystal",
        other => {
            return Err(AppError::bad_arg(format!(
                "draw.pcb_footprint 不支持的 kind '{other}'（chip/dual/quad/bga/fpc/usb_c/crystal）"
            )))
        }
    };
    let at = req_point(args, "at")?;
    let rotation = opt_f64(args, "rotation")?.unwrap_or(0.0);
    let s = opt_f64(args, "scale")?.unwrap_or(1.0);
    if !(s > 0.0) {
        return Err(AppError::bad_arg("draw.pcb_footprint 的 scale 必须大于 0"));
    }
    let lid = file.target_layer(opt_str(args, "layer").as_deref())?;
    let pad_color = pcb_fill_color(file, args, &lid, (245, 158, 11))?;
    let outline_lid = match opt_str(args, "outline_layer") {
        Some(n) => Some(file.target_layer(Some(&n))?),
        None => None,
    };
    let silk_lid = match opt_str(args, "silk_layer") {
        Some(n) => Some(file.target_layer(Some(&n))?),
        None => None,
    };
    let court_lid = match opt_str(args, "courtyard_layer") {
        Some(n) => Some(file.target_layer(Some(&n))?),
        None => None,
    };
    let via_lid_opt = match opt_str(args, "via_layer") {
        Some(n) => Some(file.target_layer(Some(&n))?),
        None => None,
    };
    let via_color_default = match &via_lid_opt {
        Some(l) => pcb_layer_rgb(file, l, pad_color),
        None => pad_color,
    };
    let courtyard_margin = opt_f64(args, "courtyard_margin")?.unwrap_or(0.25 * s);
    if courtyard_margin < 0.0 {
        return Err(AppError::bad_arg("courtyard_margin 不能为负"));
    }
    let dots_scale = s;

    // ---- 局部几何收集（单位：图纸 mm，已乘 scale） ----
    let mut pad_polys: Vec<(Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>)> = Vec::new(); // 已转换到全局
    let mut stub_polys: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut thermal_vias: Vec<([f64; 2], f64, f64)> = Vec::new(); // 全局中心, pad_d, drill
    let mut fanout_vias: Vec<([f64; 2], f64, f64)> = Vec::new();
    let mut silk_dots: Vec<[f64; 2]> = Vec::new(); // 全局中心
    let mut silk_bar: Option<[f64; 4]> = None; // 局部 (cx,cy,w,h)
    let court_rect: Option<[f64; 4]>; // 局部 (cx,cy,w,h)
    let mut body_rect: Option<[f64; 4]> = None; // 局部 (cx,cy,w,h)
    let mut pin1_local: Option<[f64; 2]> = None;
    let mut bbox: Option<[f64; 4]> = None;
    let mut refdes_auto_local: Option<[f64; 2]> = None;

    // 向全局焊盘集合追加一个局部焊盘（局部坐标经 footprint 旋转/平移）
    let mut push_pad = |local_poly: &[[f64; 2]], local_holes: &[Vec<[f64; 2]>], bbox: &mut Option<[f64; 4]>| {
        let g = xf_poly(at, rotation, local_poly);
        let gh: Vec<Vec<[f64; 2]>> = local_holes.iter().map(|h| xf_poly(at, rotation, h)).collect();
        bbox_union(bbox, poly_bbox(&g));
        pad_polys.push((g, gh));
    };

    // 通用：局部圆角矩形轮廓 → 丝印；矩形四角
    let rect_stroke = |cx: f64, cy: f64, w: f64, h: f64, radial: f64| -> Vec<[f64; 2]> {
        let c = [
            [cx - w * 0.5 + radial, cy - h * 0.5 + radial],
            [cx + w * 0.5 - radial, cy - h * 0.5 + radial],
            [cx + w * 0.5 - radial, cy + h * 0.5 - radial],
            [cx - w * 0.5 + radial, cy + h * 0.5 - radial],
        ];
        c.iter().map(|p| xf_point(at, rotation, *p)).collect()
    };

    let preset = opt_str(args, "preset").map(|x| x.to_ascii_lowercase());
    let mut pin_count_effective: usize;
    let mut fanout_layer_name: Option<String> = None;
    let mut fanout_via_layer_name: Option<String> = None;
    let mut thermal_via_count = 0usize;
    let mut fanout_via_count = 0usize;

    match kind {
        "chip" => {
            let (def_body, def_pad, def_gap): ([f64; 2], [f64; 2], f64) = match preset.as_deref() {
                Some("0201") => ([0.6, 0.3], [0.30, 0.30], 0.22),
                Some("0402") => ([1.0, 0.5], [0.50, 0.50], 0.50),
                Some("0603") => ([1.6, 0.8], [0.80, 0.80], 0.70),
                Some("0805") => ([2.0, 1.25], [1.00, 1.30], 0.90),
                Some("1206") => ([3.2, 1.6], [1.10, 1.70], 1.30),
                Some(other) if !other.is_empty() => {
                    return Err(AppError::bad_arg(format!("draw.pcb_footprint chip 不支持的 preset '{other}'（0201/0402/0603/0805/1206）")))
                }
                _ => ([1.0, 0.5], [0.50, 0.50], 0.50),
            };
            let body = opt_size(args, "body")?.map(|b| [b[0] * s, b[1] * s]).unwrap_or([def_body[0] * s, def_body[1] * s]);
            let pad = opt_size(args, "pad")?.map(|b| [b[0] * s, b[1] * s]).unwrap_or([def_pad[0] * s, def_pad[1] * s]);
            let gap = opt_f64(args, "gap")?.map(|g| g * s).unwrap_or(def_gap * s);
            if !(gap > 0.0) || !(body[0] > 0.0) || !(body[1] > 0.0) || !(pad[0] > 0.0) || !(pad[1] > 0.0) {
                return Err(AppError::bad_arg("chip 封装的 body/pad/gap 必须大于 0"));
            }
            let px = gap * 0.5 + pad[0] * 0.5;
            let r = 0.25 * pad[0].min(pad[1]);
            for sgn in [-1.0f64, 1.0] {
                let poly = pcb_pad_poly(sgn * px, 0.0, pad[0], pad[1], "roundrect", r, 0.0);
                push_pad(&poly, &[], &mut bbox);
            }
            pin_count_effective = 2;
            body_rect = Some([0.0, 0.0, body[0], body[1]]);
            court_rect = Some([0.0, 0.0, gap + 2.0 * pad[0] + 2.0 * courtyard_margin + 0.0, pad[1].max(body[1]) + 2.0 * courtyard_margin]);
            if flag(args, "polarity") {
                silk_bar = Some([-(gap * 0.5 + pad[0]), 0.0, pad[0].clamp(0.08 * s, 0.16 * s), pad[1] * 0.9]);
            }
            refdes_auto_local = Some([0.0, body[1] * 0.5 + courtyard_margin + 0.2 * s]);
        }
        "dual" => {
            let body = scaled_size(req_size(args, "body")?, s);
            let pad = scaled_size(req_size(args, "pad")?, s);
            let pitch = opt_f64(args, "pitch")?.unwrap_or(1.27) * s;
            if !(pitch > 0.0) {
                return Err(AppError::bad_arg("dual 封装的 pitch 必须大于 0"));
            }
            let pins = opt_usize(args, "pins")?.unwrap_or(8).max(1);
            let left_n = opt_usize(args, "pins_left")?.unwrap_or(pins).max(1);
            let right_n = opt_usize(args, "pins_right")?.unwrap_or(pins).max(1);
            let row_gap = opt_f64(args, "row_gap")?.map(|g| g * s).unwrap_or(body[0] + pad[1] * 0.8);
            let r = 0.25 * pad[0].min(pad[1]);
            // pad = [引脚宽度(沿排列方向), 引脚长度(沿伸出方向)]：左右两列焊盘长边沿 X
            for i in 0..left_n {
                let y = (left_n as f64 - 1.0) * 0.5 * pitch - i as f64 * pitch;
                let poly = pcb_pad_poly(-row_gap * 0.5, y, pad[1], pad[0], "roundrect", r, 0.0);
                push_pad(&poly, &[], &mut bbox);
            }
            for i in 0..right_n {
                let y = (right_n as f64 - 1.0) * 0.5 * pitch - i as f64 * pitch;
                let poly = pcb_pad_poly(row_gap * 0.5, y, pad[1], pad[0], "roundrect", r, 0.0);
                push_pad(&poly, &[], &mut bbox);
            }
            pin_count_effective = left_n + right_n;
            body_rect = Some([0.0, 0.0, body[0], body[1]]);
            let span_y = (left_n.max(right_n) as f64 - 1.0) * pitch + pad[0];
            let full_w = row_gap + pad[1] + 2.0 * courtyard_margin;
            let full_h = body[1].max(span_y) + 2.0 * courtyard_margin;
            court_rect = Some([0.0, 0.0, full_w, full_h]);
            let dot_r = (body[1].min(body[0]) * 0.07).clamp(0.05 * s, 0.16 * s);
            pin1_local = Some([-body[0] * 0.5 + dot_r * 1.8, body[1] * 0.5 - dot_r * 1.8]);
            if let Some((rows, cols, vp, vpad, vdrill)) = parse_thermal_vias(args)? {
                for rr in 0..rows {
                    for cc in 0..cols {
                        let x = (cc as f64 - (cols as f64 - 1.0) * 0.5) * vp * s;
                        let y = (rr as f64 - (rows as f64 - 1.0) * 0.5) * vp * s;
                        thermal_vias.push((xf_point(at, rotation, [x, y]), vpad * s, vdrill * s));
                        thermal_via_count += 1;
                    }
                }
            }
            refdes_auto_local = Some([0.0, full_h * 0.5 + 0.2 * s]);
        }
        "quad" => {
            let body = scaled_size(req_size(args, "body")?, s);
            let pad = scaled_size(req_size(args, "pad")?, s);
            let pitch = req_f64(args, "pitch")? * s;
            if !(pitch > 0.0) {
                return Err(AppError::bad_arg("quad 封装的 pitch 必须大于 0"));
            }
            let n = opt_usize(args, "pins")?.unwrap_or(10).max(1);
            let r = 0.25 * pad[0].min(pad[1]);
            // pad = [引脚宽度(沿排列方向), 引脚长度(沿伸出方向)]：四边焊盘长边都指向本体外侧
            let x_off = body[0] * 0.5 + pad[1] * 0.15;
            let y_off = body[1] * 0.5 + pad[1] * 0.15;
            for i in 0..n {
                let d = (n as f64 - 1.0) * 0.5 * pitch - i as f64 * pitch;
                // 左侧（第 1 脚在左上）与右侧：长边沿 X
                let pl = pcb_pad_poly(-x_off, d, pad[1], pad[0], "roundrect", r, 0.0);
                push_pad(&pl, &[], &mut bbox);
                let pr = pcb_pad_poly(x_off, d, pad[1], pad[0], "roundrect", r, 0.0);
                push_pad(&pr, &[], &mut bbox);
                // 上侧与下侧：长边沿 Y
                let pt_ = pcb_pad_poly(d, y_off, pad[0], pad[1], "roundrect", r, 0.0);
                push_pad(&pt_, &[], &mut bbox);
                let pb = pcb_pad_poly(d, -y_off, pad[0], pad[1], "roundrect", r, 0.0);
                push_pad(&pb, &[], &mut bbox);
            }
            pin_count_effective = n * 4;
            body_rect = Some([0.0, 0.0, body[0], body[1]]);
            let vias = parse_thermal_vias(args)?;
            let mut via_local_centers: Vec<([f64; 2], f64)> = Vec::new();
            if let Some((rows, cols, vp, vpad, vdrill)) = vias {
                for rr in 0..rows {
                    for cc in 0..cols {
                        let x = (cc as f64 - (cols as f64 - 1.0) * 0.5) * vp * s;
                        let y = (rr as f64 - (rows as f64 - 1.0) * 0.5) * vp * s;
                        via_local_centers.push(([x, y], vdrill * s));
                        thermal_vias.push((xf_point(at, rotation, [x, y]), vpad * s, vdrill * s));
                        thermal_via_count += 1;
                    }
                }
            }
            if let Some(cp) = opt_size(args, "center_pad")? {
                let cw = cp[0] * s;
                let ch = cp[1] * s;
                if !(cw > 0.0 && ch > 0.0) {
                    return Err(AppError::bad_arg("quad 封装的 center_pad 宽高必须大于 0"));
                }
                let cpoly = pcb_pad_poly(0.0, 0.0, cw, ch, "roundrect", cw.min(ch) * 0.15, 0.0);
                let choles: Vec<Vec<[f64; 2]>> = via_local_centers
                    .iter()
                    .map(|(c, drill)| circle_poly(c[0], c[1], drill * 0.5, 14))
                    .collect();
                push_pad(&cpoly, &choles, &mut bbox);
            }
            let half_w = ((n as f64 - 1.0) * 0.5 * pitch + pad[0] * 0.5).max(body[0] * 0.5 + pad[1] * 0.65);
            let half_h = ((n as f64 - 1.0) * 0.5 * pitch + pad[0] * 0.5).max(body[1] * 0.5 + pad[1] * 0.65);
            court_rect = Some([0.0, 0.0, 2.0 * half_w + 2.0 * courtyard_margin, 2.0 * half_h + 2.0 * courtyard_margin]);
            let dot_r = (body[0].min(body[1]) * 0.055).clamp(0.05 * s, 0.16 * s);
            pin1_local = Some([-body[0] * 0.5 + dot_r * 1.9, body[1] * 0.5 - dot_r * 1.9]);
            refdes_auto_local = Some([0.0, court_rect.unwrap()[3] * 0.5 + 0.2 * s]);
        }
        "bga" => {
            let rows = opt_usize(args, "rows")?.unwrap_or(8).max(1);
            let cols = opt_usize(args, "cols")?.unwrap_or(8).max(1);
            let pitch = req_f64(args, "pitch")? * s;
            if !(pitch > 0.0) {
                return Err(AppError::bad_arg("bga 封装的 pitch 必须大于 0"));
            }
            let pad_d = pcb_number_arg(args, "pad")?.unwrap_or(pitch * 0.45 / s) * s;
            if !(pad_d > 0.0) || pad_d >= pitch * 1.2 {
                return Err(AppError::bad_arg("bga 的 pad 球径必须大于 0 且不超过 1.2×pitch"));
            }
            let body = opt_size(args, "body")?.map(|b| [b[0] * s, b[1] * s]);
            let mut depop_rc: Vec<(usize, usize)> = Vec::new(); // 0-based
            if let Some(v) = get(args, "depopulate") {
                if let Value::Array(items) = v {
                    for it in items {
                        match it {
                            Value::String(t) => {
                                let parts: Vec<&str> = t.split(|c: char| c == ',' || c == ':').map(|x| x.trim()).collect();
                                if parts.len() == 2 {
                                    if let (Ok(a), Ok(b)) = (parts[0].parse::<usize>(), parts[1].parse::<usize>()) {
                                        if a >= 1 && b >= 1 && a <= rows && b <= cols {
                                            depop_rc.push((a - 1, b - 1));
                                        } else {
                                            return Err(AppError::bad_arg(format!("depopulate '{t}' 超出 bga 行列范围")));
                                        }
                                    } else {
                                        return Err(AppError::bad_arg(format!("depopulate '{t}' 无法解析（形如 \"4,4\"）")));
                                    }
                                } else {
                                    return Err(AppError::bad_arg(format!("depopulate '{t}' 无法解析（形如 \"4,4\"）")));
                                }
                            }
                            Value::Array(a) if a.len() == 2 => {
                                let (Some(x), Some(y)) = (num_value(&a[0]), num_value(&a[1])) else {
                                    return Err(AppError::bad_arg("depopulate 数组元素必须是 [row, col]"));
                                };
                                if x >= 1.0 && y >= 1.0 && x <= rows as f64 && y <= cols as f64 {
                                    depop_rc.push((x as usize - 1, y as usize - 1));
                                } else {
                                    return Err(AppError::bad_arg("depopulate [row,col] 超出 bga 行列范围"));
                                }
                            }
                            _ => return Err(AppError::bad_arg("depopulate 元素必须是 \"r,c\" 或 [r,c]")),
                        }
                    }
                } else {
                    return Err(AppError::bad_arg("depopulate 必须是数组"));
                }
            }
            let mut center_removed: Option<(usize, usize, usize, usize)> = None; // r0,r1,c0,c1
            if let Some(v) = get(args, "depop_center") {
                if let Value::Array(a) = v {
                    if a.len() == 2 {
                        if let (Some(dr), Some(dc)) = (num_value(&a[0]), num_value(&a[1])) {
                            let dr = dr as usize;
                            let dc = dc as usize;
                            if dr <= rows && dc <= cols {
                                let r0 = (rows - dr) / 2;
                                let c0 = (cols - dc) / 2;
                                center_removed = Some((r0, r0 + dr, c0, c0 + dc));
                            }
                        }
                    }
                }
            }
            let fan = parse_fanout(args, pitch, pad_d)?;
            if let Some(f) = &fan {
                fanout_layer_name = f.layer.clone();
                fanout_via_layer_name = f.via_layer.clone();
            }
            let pad_r = pad_d * 0.5;
            let mut ball_count = 0usize;
            for rr in 0..rows {
                for cc in 0..cols {
                    if depop_rc.contains(&(rr, cc)) {
                        continue;
                    }
                    if let Some((r0, r1, c0, c1)) = center_removed {
                        if rr >= r0 && rr < r1 && cc >= c0 && cc < c1 {
                            continue;
                        }
                    }
                    let x = (cc as f64 - (cols as f64 - 1.0) * 0.5) * pitch;
                    let y = ((rows as f64 - 1.0) * 0.5 - rr as f64) * pitch;
                    let poly = circle_poly(x, y, pad_r, 28);
                    push_pad(&poly, &[], &mut bbox);
                    ball_count += 1;
                    if let Some(f) = &fan {
                        let perimeter = rr == 0 || rr == rows - 1 || cc == 0 || cc == cols - 1;
                        if perimeter {
                            let dir = if rr == 0 {
                                [0.0, 1.0]
                            } else if rr == rows - 1 {
                                [0.0, -1.0]
                            } else if cc == 0 {
                                [-1.0, 0.0]
                            } else {
                                [1.0, 0.0]
                            };
                            let vx = x + dir[0] * f.offset;
                            let vy = y + dir[1] * f.offset;
                            // 短桩：从球心到过孔中心
                            let quad = quad_poly([x, y], [vx, vy], f.stub * 0.5, dir);
                            stub_polys.push(xf_poly(at, rotation, &quad));
                            bbox_union(&mut bbox, poly_bbox(&stub_polys.last().unwrap()));
                            fanout_vias.push((xf_point(at, rotation, [vx, vy]), f.pad, f.drill));
                            fanout_via_count += 1;
                        }
                    }
                }
            }
            pin_count_effective = ball_count;
            if let Some(b) = body {
                body_rect = Some([0.0, 0.0, b[0], b[1]]);
                court_rect = Some([0.0, 0.0, b[0] + 2.0 * courtyard_margin, b[1] + 2.0 * courtyard_margin]);
                refdes_auto_local = Some([0.0, (b[1] + 2.0 * courtyard_margin) * 0.5 + 0.2 * s]);
                let dot_r = (b[0].min(b[1]) * 0.03).clamp(0.05 * s, 0.16 * s);
                pin1_local = Some([-b[0] * 0.5 + dot_r * 2.2, b[1] * 0.5 - dot_r * 2.2]);
            } else {
                let half = ((rows as f64 - 1.0) * 0.5 * pitch + pad_r) + 0.05 * s;
                court_rect = Some([0.0, 0.0, 2.0 * half + 2.0 * courtyard_margin, 2.0 * half + 2.0 * courtyard_margin]);
                bbox_union(&mut bbox, poly_bbox(&court_rect.map(|c| rect_stroke(c[0], c[1], c[2], c[3], 0.0)).unwrap()));
            }
        }
        "fpc" => {
            let pins = opt_usize(args, "pins")?.unwrap_or(30).max(1);
            let pitch = req_f64(args, "pitch")? * s;
            if !(pitch > 0.0) {
                return Err(AppError::bad_arg("fpc 封装的 pitch 必须大于 0"));
            }
            let pad = scaled_size(req_size(args, "pad")?, s);
            let depth = opt_f64(args, "body_depth")?.map(|d| d * s).unwrap_or(3.0 * s);
            if !(depth > 0.0) {
                return Err(AppError::bad_arg("fpc 封装的 body_depth 必须大于 0"));
            }
            let span = (pins as f64 - 1.0) * pitch;
            let r = 0.25 * pad[0].min(pad[1]);
            for i in 0..pins {
                let x = (i as f64 - (pins as f64 - 1.0) * 0.5) * pitch;
                let poly = pcb_pad_poly(x, 0.0, pad[0], pad[1], "roundrect", r, 0.0);
                push_pad(&poly, &[], &mut bbox);
            }
            pin_count_effective = pins;
            let anchor = opt_size(args, "anchor")?.map(|b| [b[0] * s, b[1] * s]);
            let mut total_w = span + (pitch * 2.2).max(pad[0] * 2.5);
            if let Some(anc) = anchor {
                let ax = span * 0.5 + pitch * 1.8;
                for sgn in [-1.0f64, 1.0] {
                    let poly = pcb_pad_poly(sgn * ax, 0.0, anc[0], anc[1], "roundrect", 0.2 * anc[0].min(anc[1]), 0.0);
                    push_pad(&poly, &[], &mut bbox);
                }
                total_w = (total_w).max(2.0 * (span * 0.5 + pitch * 1.8 + anc[0] * 0.5) + 0.6 * s);
                pin_count_effective += 2;
            }
            let y_bot = -pad[1] * 0.55;
            let body_c = [0.0, y_bot + depth * 0.5, total_w, depth];
            body_rect = Some(body_c);
            court_rect = Some([0.0, y_bot + depth * 0.5, total_w + 2.0 * courtyard_margin, depth + pad[1] * 0.55 + 2.0 * courtyard_margin]);
            let dot_r = (pad[1] * 0.12).clamp(0.05 * s, 0.16 * s);
            pin1_local = Some([-span * 0.5 - pad[0] * 0.75, y_bot + depth - dot_r * 2.0]);
            refdes_auto_local = Some([0.0, y_bot + depth + courtyard_margin + 0.2 * s]);
        }
        "usb_c" => {
            let pad = [0.30 * s, 0.90 * s];
            let pins = 12usize;
            let ppitch = 0.50 * s;
            let ph = 7.30 * s;
            let pw = 8.94 * s;
            let y_pad = -ph * 0.5 + 1.55 * s;
            for i in 0..pins {
                let x = (i as f64 - (pins as f64 - 1.0) * 0.5) * ppitch;
                let poly = pcb_pad_poly(x, y_pad, pad[0], pad[1], "roundrect", 0.25 * pad[0].min(pad[1]), 0.0);
                push_pad(&poly, &[], &mut bbox);
            }
            pin_count_effective = pins;
            // 4 个外壳加固槽孔焊盘（oval + 长圆挖空）
            for sx in [-1.0f64, 1.0] {
                for sy in [-1.0f64, 1.0] {
                    let cx = sx * 3.75 * s;
                    let cy = sy * 1.90 * s;
                    let outer = oval_poly(cx, cy, 0.55 * s, 1.90 * s, 0.0);
                    let hole = oval_poly(cx, cy, 0.32 * s, 1.50 * s, 0.0);
                    let outer_g = xf_poly(at, rotation, &outer);
                    let hole_g = xf_poly(at, rotation, &hole);
                    bbox_union(&mut bbox, poly_bbox(&outer_g));
                    pad_polys.push((outer_g, vec![hole_g]));
                    pin_count_effective += 1;
                }
            }
            body_rect = Some([0.0, 0.0, pw, ph]);
            court_rect = Some([0.0, 0.0, pw + 0.5 * s, ph + 0.5 * s]);
            pin1_local = Some([-ppitch * 5.5 - 0.42 * s, y_pad + 0.62 * s]);
            refdes_auto_local = Some([0.0, (ph + 0.5 * s) * 0.5 + 0.2 * s]);
        }
        "crystal" => {
            let body = scaled_size(req_size(args, "body")?, s);
            let pad = scaled_size(req_size(args, "pad")?, s);
            let n = opt_usize(args, "pads")?.or(opt_usize(args, "pins")?).unwrap_or(4);
            if n != 2 && n != 4 {
                return Err(AppError::bad_arg("crystal 封装的 pads 只能是 2 或 4"));
            }
            let px = opt_f64(args, "pitch_x")?.map(|v| v * s).unwrap_or(body[0] - pad[0] * 0.6);
            let py = opt_f64(args, "pitch_y")?.map(|v| v * s).unwrap_or(if n == 4 { (body[1] - pad[1] * 0.6).max(0.0) } else { 0.0 });
            let r = 0.25 * pad[0].min(pad[1]);
            if n == 2 {
                for sgn in [-1.0f64, 1.0] {
                    let poly = pcb_pad_poly(sgn * px * 0.5, 0.0, pad[0], pad[1], "roundrect", r, 0.0);
                    push_pad(&poly, &[], &mut bbox);
                }
            } else {
                for sy in [-1.0f64, 1.0] {
                    for sx in [-1.0f64, 1.0] {
                        let poly = pcb_pad_poly(sx * px * 0.5, sy * py * 0.5, pad[0], pad[1], "roundrect", r, 0.0);
                        push_pad(&poly, &[], &mut bbox);
                    }
                }
            }
            pin_count_effective = n;
            body_rect = Some([0.0, 0.0, body[0], body[1]]);
            court_rect = Some([0.0, 0.0, body[0].max(px + pad[0]) + 2.0 * courtyard_margin, body[1].max(py + pad[1]) + 2.0 * courtyard_margin]);
            let dot_r = (body[0].min(body[1]) * 0.09).clamp(0.05 * s, 0.16 * s);
            pin1_local = Some([-body[0] * 0.5 + dot_r * 1.9, body[1] * 0.5 - dot_r * 1.9]);
            refdes_auto_local = Some([0.0, court_rect.unwrap()[3] * 0.5 + 0.2 * s]);
        }
        _ => unreachable!(),
    }

    // courtyard / body 局部矩形轮廓转换到全局
    let mut court_stroke: Option<Vec<[f64; 2]>> = None;
    if let Some(c) = court_rect {
        let pts = rect_stroke(c[0], c[1], c[2], c[3], 0.0);
        bbox_union(&mut bbox, poly_bbox(&pts));
        court_stroke = Some(pts);
    }
    let mut body_stroke: Option<Vec<[f64; 2]>> = None;
    if let Some(b) = body_rect {
        let pts = rect_stroke(b[0], b[1], b[2], b[3], 0.0);
        bbox_union(&mut bbox, poly_bbox(&pts));
        body_stroke = Some(pts);
    }
    if let Some(p) = pin1_local {
        let g = xf_point(at, rotation, p);
        silk_dots.push(g);
        bbox_union(&mut bbox, Some([g[0] - 0.1 * s, g[1] - 0.1 * s, g[0] + 0.1 * s, g[1] + 0.1 * s]));
    }

    // ---- 发射实体 ----
    let mut aliases = Vec::new();
    let mut ids = Vec::new();
    let user_alias = opt_str(args, "as");
    let mut first_alias: Value = Value::Null;
    let mut draws = 0usize;
    for (idx, (poly, holes)) in pad_polys.iter().enumerate() {
        let ua = if idx == 0 { user_alias.as_deref() } else { None };
        let a = add_pcb_fill(file, poly, holes, &lid, pad_color, "SOLID", 1.0, 0.0, ua, &mut aliases, &mut ids)?;
        draws += 1;
        if idx == 0 {
            first_alias = json!(a);
        }
        if let Some(ol) = &outline_lid {
            add_pcb_stroke(file, poly, true, ol, &mut aliases, &mut ids)?;
            draws += 1;
        }
    }
    // 扇出短桩（默认在焊盘层同色；fanout.layer 可指定独立图层）
    let stub_lid = match &fanout_layer_name {
        Some(n) => file.target_layer(Some(n))?,
        None => lid.clone(),
    };
    let stub_color = if fanout_layer_name.is_some() { pcb_layer_rgb(file, &stub_lid, pad_color) } else { pad_color };
    for sp in &stub_polys {
        add_pcb_fill(file, sp, &[], &stub_lid, stub_color, "SOLID", 1.0, 0.0, None, &mut aliases, &mut ids)?;
        draws += 1;
    }
    // 散热过孔（via_layer/同 layer）与扇出过孔（fanout.via_layer 优先）
    let fan_via_lid_resolved: Option<ObjectId> = match &fanout_via_layer_name {
        Some(n) => Some(file.target_layer(Some(n))?),
        None => None,
    };
    for (is_fanout, (c, vpad, vdrill)) in fanout_vias.iter().map(|v| (true, v)).chain(thermal_vias.iter().map(|v| (false, v))) {
        let outer = circle_poly(c[0], c[1], vpad * 0.5, 24);
        let hole = circle_poly(c[0], c[1], vdrill * 0.5, 16);
        let target = if is_fanout { fan_via_lid_resolved.as_ref().or(via_lid_opt.as_ref()).unwrap_or(&lid) } else { via_lid_opt.as_ref().unwrap_or(&lid) };
        let color = if is_fanout && fan_via_lid_resolved.is_some() { pcb_layer_rgb(file, target, pad_color) } else { via_color_default };
        add_pcb_fill(file, &outer, &[hole], target, color, "SOLID", 1.0, 0.0, None, &mut aliases, &mut ids)?;
        draws += 1;
        if let Some(ol) = &outline_lid {
            add_pcb_stroke(file, &outer, true, ol, &mut aliases, &mut ids)?;
            draws += 1;
        }
    }
    // 丝印
    if let Some(sl) = &silk_lid {
        if let Some(bs) = &body_stroke {
            add_pcb_stroke(file, bs, true, sl, &mut aliases, &mut ids)?;
            draws += 1;
        }
        if let Some(b) = silk_bar {
            let rect_local = [
                [b[0] - b[2] * 0.5, b[1] - b[3] * 0.5],
                [b[0] + b[2] * 0.5, b[1] - b[3] * 0.5],
                [b[0] + b[2] * 0.5, b[1] + b[3] * 0.5],
                [b[0] - b[2] * 0.5, b[1] + b[3] * 0.5],
            ];
            let gp = xf_poly(at, rotation, &rect_local);
            let col = pcb_layer_rgb(file, sl, (15, 23, 42));
            add_pcb_fill(file, &gp, &[], sl, col, "SOLID", 1.0, 0.0, None, &mut aliases, &mut ids)?;
            draws += 1;
        }
        let dot_r = (0.045 * dots_scale).max(0.02);
        let col = pcb_layer_rgb(file, sl, (15, 23, 42));
        for d in &silk_dots {
            let poly = circle_poly(d[0], d[1], dot_r, 12);
            add_pcb_fill(file, &poly, &[], sl, col, "SOLID", 1.0, 0.0, None, &mut aliases, &mut ids)?;
            draws += 1;
        }
    }
    // courtyard
    if let (Some(cl), Some(cs)) = (&court_lid, &court_stroke) {
        add_pcb_stroke(file, cs, true, cl, &mut aliases, &mut ids)?;
        draws += 1;
    }
    // 位号文字
    let mut refdes_alias: Value = Value::Null;
    if let Some(rd) = opt_str(args, "refdes") {
        if !rd.trim().is_empty() {
            let rd_lid = match opt_str(args, "refdes_layer") {
                Some(n) => Some(file.target_layer(Some(&n))?),
                None => silk_lid.clone(),
            };
            if let Some(rl) = rd_lid {
                let h = opt_f64(args, "refdes_height")?.unwrap_or(0.6 * s);
                if !(h > 0.0) {
                    return Err(AppError::bad_arg("refdes_height 必须大于 0"));
                }
                let (anchor, trot) = if let Some(p) = opt_point(args, "refdes_at")? {
                    let r = opt_f64(args, "refdes_rotation")?.unwrap_or(0.0);
                    (p, r)
                } else {
                    let side = opt_str(args, "refdes_side").unwrap_or_else(|| "top".to_string()).to_ascii_lowercase();
                    let local = refdes_auto_local.unwrap_or([0.0, 0.0]);
                    let cw = court_rect.map(|c| c[2]).unwrap_or(0.0);
                    let lift = h * 0.62;
                    let (lx, ly, lrot) = match side.as_str() {
                        "bottom" => (local[0], -(local[1] + lift), 0.0),
                        "left" => (-(cw * 0.5 + 0.25 * s + lift), 0.0, 90.0),
                        "right" => (cw * 0.5 + 0.25 * s + lift, 0.0, 90.0),
                        _ => (local[0], local[1] + lift, 0.0),
                    };
                    let g = xf_point(at, rotation, [lx, ly]);
                    // 让位号始终水平可读：底/顶随封装角，左右固定竖排在侧边
                    let r = match side.as_str() {
                        "left" | "right" => 90.0,
                        _ => normalize_text_deg(rotation + lrot),
                    };
                    (g, r)
                };
                let txt = make_std_text(rd, pt(anchor), h, deg2rad(trot), TextAlignment::Middle);
                let a = add_pcb_entity(file, txt, &rl, None, &mut aliases, &mut ids)?;
                refdes_alias = json!(a);
                draws += 1;
            }
        }
    }

    Ok(json!({
        "type": "pcb_footprint",
        "kind": kind,
        "at": at,
        "rotation": rotation,
        "scale": s,
        "pin_count": pin_count_effective,
        "pad_count": pad_polys.len(),
        "via_count": thermal_via_count + fanout_via_count,
        "thermal_via_count": thermal_via_count,
        "fanout_via_count": fanout_via_count,
        "draws": draws,
        "bounds": bbox_json(bbox),
        "alias": first_alias,
        "refdes_alias": refdes_alias,
        "aliases": aliases,
        "ids": ids,
    }))
}

/// 把文字角度归一到 (-90, 90] 避免倒置。
fn normalize_text_deg(deg: f64) -> f64 {
    let mut d = deg % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    if d > 90.0 {
        d -= 180.0;
    }
    if d <= -90.0 {
        d += 180.0;
    }
    d
}

/// 查询文字排版尺寸（不依赖图纸内容；只读）。
pub fn text_size_report(args: &Value) -> AppResult<Value> {
    let text = opt_str(args, "text")
        .or_else(|| opt_str(args, "content"))
        .ok_or_else(|| AppError::bad_arg("query.text_size 需要 text 参数"))?;
    let height = opt_f64(args, "height")?.unwrap_or(2.5);
    if !(height > 0.0) {
        return Err(AppError::bad_arg("query.text_size height 必须大于 0"));
    }
    let width_factor = opt_f64(args, "width_factor")?.unwrap_or(1.0);
    if !(width_factor > 0.0) {
        return Err(AppError::bad_arg("query.text_size width_factor 必须大于 0"));
    }
    let m = crate::dimension::strokes::measure_text(&text, height, width_factor);
    Ok(json!({
        "text": text,
        "height": m.height,
        "text_height": height,
        "width": m.width,
        "line_count": m.line_count,
        "line_step": m.line_step,
        "line_widths": m.line_widths,
        "width_factor": width_factor,
    }))
}

// ============================================================================
// edit
// ============================================================================

fn op_edit_move(file: &mut DrawingFile, args: &Value, copy: bool) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let by = opt_point(args, "by")?;
    let to = opt_point(args, "to")?;
    if by.is_none() && to.is_none() {
        return Err(AppError::bad_arg("需要位移参数 'by': [dx,dy] 或目标点 'to': [x,y]"));
    }
    let as_alias = if copy && ids.len() == 1 { opt_str(args, "as") } else { None };
    let mut created: Vec<Value> = Vec::new();
    let mut moved: Vec<Value> = Vec::new();
    for id in &ids {
        let (dx, dy) = if let Some(b) = by {
            (b[0], b[1])
        } else {
            let target = to.unwrap();
            let anchor = file.doc.get_entity(id).map(anchor_point).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
            (target[0] - anchor.x, target[1] - anchor.y)
        };
        if copy {
            let src = file.doc.get_entity(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
            let mut cloned = clone_with_new_id(src);
            translate_entity(&mut cloned, dx, dy);
            let kind = entity_type_kind(&cloned);
            let layer = layer_name_of(file, &cloned);
            let new_id = file.doc.add_entity(cloned);
            let alias = file.assign_alias(&new_id, as_alias.as_deref())?;
            created.push(json!({"alias": alias, "id": new_id.to_string(), "type": kind, "layer": layer, "source": file.display_name(id)}));
        } else {
            let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
            translate_entity(e, dx, dy);
            moved.push(Value::String(file.display_name(id)));
        }
    }
    if copy {
        Ok(json!({"created": created, "count": created.len()}))
    } else {
        Ok(json!({"moved": moved, "by": [by.map(|b| b[0]).unwrap_or(0.0), by.map(|b| b[1]).unwrap_or(0.0)]}))
    }
}

fn op_edit_rotate(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let center = req_point(args, "center")?;
    let angle = deg2rad(req_f64(args, "angle")?);
    for id in &ids {
        let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        rotate_entity(e, center, angle);
    }
    Ok(json!({"rotated": ids.len(), "angle": angle.to_degrees(), "center": center}))
}

fn op_edit_scale(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let center = req_point(args, "center")?;
    let factor = req_f64(args, "factor")?;
    if !(factor > 0.0) {
        return Err(AppError::bad_arg("缩放因子 factor 必须大于 0"));
    }
    for id in &ids {
        let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        scale_entity(e, center, factor);
    }
    Ok(json!({"scaled": ids.len(), "factor": factor, "center": center}))
}

fn parse_axis_points(args: &Value) -> AppResult<(Point, Point)> {
    if let Some(axis) = get(args, "axis") {
        match axis {
            Value::String(s) => {
                let nums: Vec<f64> = s
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.parse::<f64>().map_err(|_| AppError::bad_arg("axis 必须是 'x1,y1,x2,y2'")))
                    .collect::<AppResult<Vec<_>>>()?;
                if nums.len() != 4 {
                    return Err(AppError::bad_arg("axis 必须是 'x1,y1,x2,y2'"));
                }
                Ok((Point::new2d(nums[0], nums[1]), Point::new2d(nums[2], nums[3])))
            }
            Value::Array(a) if a.len() == 2 => Ok((pt(parse_xy_value(&a[0])?), pt(parse_xy_value(&a[1])?))),
            _ => Err(AppError::bad_arg("axis 必须是 'x1,y1,x2,y2' 或 [[x1,y1],[x2,y2]]")),
        }
    } else if let (Some(a), Some(b)) = (opt_point(args, "p1")?, opt_point(args, "p2")?) {
        Ok((pt(a), pt(b)))
    } else {
        Err(AppError::bad_arg("缺少镜像轴参数 'axis'（如 \"0,0,100,0\"）"))
    }
}

fn op_edit_mirror(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let (p1, p2) = parse_axis_points(args)?;
    if (p2.x - p1.x).abs() < 1e-12 && (p2.y - p1.y).abs() < 1e-12 {
        return Err(AppError::bad_arg("镜像轴两点不能重合"));
    }
    for id in &ids {
        let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        crate::edit::entity_transform::mirror_entity(e, p1, p2);
    }
    Ok(json!({"mirrored": ids.len(), "axis": [p1.x, p1.y, p2.x, p2.y]}))
}

fn op_edit_offset(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let distance = req_f64(args, "distance")?;
    if !(distance > 0.0) {
        return Err(AppError::bad_arg("offset distance 必须大于 0"));
    }
    let side = opt_str(args, "side").unwrap_or_else(|| "left".to_string()).to_ascii_lowercase();
    let sign: f64 = match side.as_str() {
        "left" | "out" | "outside" => 1.0,
        "right" | "in" | "inside" => -1.0,
        other => return Err(AppError::bad_arg(format!("未知 side '{other}'，可用: left, right"))),
    };
    let mut done: Vec<String> = Vec::new();
    for id in &ids {
        let name = file.display_name(id);
        let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        match e.geometry_mut() {
            EntityGeometry::Line(l) => {
                *l = offset_line(*l, distance, if sign > 0.0 { 1 } else { -1 });
            }
            EntityGeometry::Circle(c) => {
                let nr = c.radius + sign * distance;
                if !(nr > 1e-9) {
                    return Err(AppError::bad_arg(format!("实体 {name} 向内偏移 {distance} 后半径 <= 0")));
                }
                c.radius = nr;
            }
            EntityGeometry::Arc(a) => {
                let nr = a.radius + sign * distance;
                if !(nr > 1e-9) {
                    return Err(AppError::bad_arg(format!("实体 {name} 向内偏移 {distance} 后半径 <= 0")));
                }
                a.radius = nr;
            }
            EntityGeometry::Polyline(p) => {
                let n = p.vertices.len();
                if n < 2 {
                    return Err(AppError::bad_arg(format!("实体 {name} 顶点不足，无法偏移")));
                }
                let pts: Vec<(f64, f64)> = p.vertices.iter().map(|v| (v.x, v.y)).collect();
                let mut out: Vec<(f64, f64)> = Vec::with_capacity(n);
                for i in 0..n {
                    // 相邻边法向的平均（斜接）
                    let mut nx = 0.0;
                    let mut ny = 0.0;
                    let mut count = 0.0;
                    let seg_normal = |a: (f64, f64), b: (f64, f64)| -> Option<(f64, f64)> {
                        let dx = b.0 - a.0;
                        let dy = b.1 - a.1;
                        let len = (dx * dx + dy * dy).sqrt();
                        if len < 1e-12 {
                            None
                        } else {
                            Some((-dy / len, dx / len))
                        }
                    };
                    if i > 0 || p.is_closed {
                        if let Some((ax, ay)) = seg_normal(pts[(i + n - 1) % n], pts[i]) {
                            nx += ax;
                            ny += ay;
                            count += 1.0;
                        }
                    }
                    if i + 1 < n || p.is_closed {
                        if let Some((bx, by)) = seg_normal(pts[i], pts[(i + 1) % n]) {
                            nx += bx;
                            ny += by;
                            count += 1.0;
                        }
                    }
                    if count == 0.0 {
                        out.push(pts[i]);
                        continue;
                    }
                    let (ux, uy) = (nx / count, ny / count);
                    let ul = (ux * ux + uy * uy).sqrt();
                    if ul < 1e-12 {
                        out.push(pts[i]);
                        continue;
                    }
                    // 斜接放大：1/cos(半角) ≈ 1 / (u·n)（用相邻边法向与平均法向的点积近似）
                    let (ux, uy) = (ux / ul, uy / ul);
                    let mut cos_half = 1.0;
                    let mut ref_n: Option<(f64, f64)> = None;
                    if i + 1 < n || p.is_closed {
                        ref_n = seg_normal(pts[i], pts[(i + 1) % n]);
                    } else if i > 0 {
                        ref_n = seg_normal(pts[i - 1], pts[i]);
                    }
                    if let Some((rx, ry)) = ref_n {
                        let d = (rx * ux + ry * uy).abs();
                        if d > 0.2 {
                            cos_half = d;
                        }
                    }
                    let off = sign * distance / cos_half;
                    out.push((pts[i].0 + ux * off, pts[i].1 + uy * off));
                }
                for (v, q) in p.vertices.iter_mut().zip(out) {
                    v.x = q.0;
                    v.y = q.1;
                }
            }
            _ => {
                return Err(AppError::new(E_UNSUPPORTED, format!("实体 {name} 的类型不支持偏移（支持 line/circle/arc/polyline）")));
            }
        }
        done.push(name);
    }
    Ok(json!({"offset": done, "distance": distance, "side": side}))
}

fn op_edit_trim(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let id = single_target(args)?;
    let at = req_point(args, "at")?;
    let resolved = file.resolve(&id)?;
    let name = file.display_name(&resolved);
    let entity = file.doc.get_entity_mut(&resolved).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
    match entity.geometry_mut() {
        EntityGeometry::Line(l) => {
            let p = pt(at);
            let d_end = ((p.x - l.end.x).powi(2) + (p.y - l.end.y).powi(2)).sqrt();
            let d_start = ((p.x - l.start.x).powi(2) + (p.y - l.start.y).powi(2)).sqrt();
            // 裁掉靠近 at 的那一端
            let keep_start = d_end <= d_start;
            let trimmed = trim_line_at_point(*l, p, keep_start);
            if ((trimmed.end.x - trimmed.start.x).powi(2) + (trimmed.end.y - trimmed.start.y).powi(2)).sqrt() < 1e-9 {
                return Err(AppError::bad_arg("裁剪点不在直线范围内（投影落在端点），裁剪后长度为 0"));
            }
            *l = trimmed;
        }
        _ => return Err(AppError::new(E_UNSUPPORTED, format!("实体 {name} 不支持 trim（仅支持 line）"))),
    }
    Ok(entity_ref_json(file, &resolved))
}

fn op_edit_extend(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let id = single_target(args)?;
    let by = opt_f64(args, "by")?.or(opt_f64(args, "length")?).unwrap_or(10.0);
    if by < 0.0 {
        return Err(AppError::bad_arg("extend 长度不能为负"));
    }
    let which = opt_str(args, "end").unwrap_or_else(|| "end".to_string()).to_ascii_lowercase();
    let (ext_start, ext_end) = match which.as_str() {
        "start" => (true, false),
        "end" => (false, true),
        "both" => (true, true),
        other => return Err(AppError::bad_arg(format!("未知端点 '{other}'，可用: start, end, both"))),
    };
    let resolved = file.resolve(&id)?;
    let name = file.display_name(&resolved);
    let entity = file.doc.get_entity_mut(&resolved).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
    match entity.geometry_mut() {
        EntityGeometry::Line(l) => *l = extend_line(*l, by, ext_start, ext_end),
        _ => return Err(AppError::new(E_UNSUPPORTED, format!("实体 {name} 不支持 extend（仅支持 line）"))),
    }
    Ok(entity_ref_json(file, &resolved))
}

/// 两条直线求圆角/倒角的共同前置：返回交点 P、远端点方向、需要被改写的端点索引（0=start,1=end）。
fn corner_geometry(l1: &Line, l2: &Line) -> AppResult<(Point, Point, Point, usize, usize)> {
    let p = seg_intersection(l1.start, l1.end, l2.start, l2.end)
        .ok_or_else(|| AppError::bad_arg("两条直线平行，无法倒圆角/倒角"))?;

    let pick = |l: &Line| -> (Point, usize) {
        let ds = ((l.start.x - p.x).powi(2) + (l.start.y - p.y).powi(2)).sqrt();
        let de = ((l.end.x - p.x).powi(2) + (l.end.y - p.y).powi(2)).sqrt();
        if ds <= de { (l.end, 0) } else { (l.start, 1) }
    };
    let (far1, idx1) = pick(l1);
    let (far2, idx2) = pick(l2);
    Ok((p, far1, far2, idx1, idx2))
}

fn unit_from(p: Point, to: Point) -> (f64, f64, f64) {
    let dx = to.x - p.x;
    let dy = to.y - p.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-12 {
        (1.0, 0.0, 0.0)
    } else {
        (dx / len, dy / len, len)
    }
}

fn shorten_line_at_corner(l: &mut Line, idx: usize, new_point: Point) {
    if idx == 0 {
        l.start = new_point;
    } else {
        l.end = new_point;
    }
}

fn op_edit_fillet(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let t1 = opt_str(args, "t1").ok_or_else(|| AppError::bad_arg("缺少第一条直线参数 't1'"))?;
    let t2 = opt_str(args, "t2").ok_or_else(|| AppError::bad_arg("缺少第二条直线参数 't2'"))?;
    let radius = req_f64(args, "radius")?;
    if !(radius > 0.0) {
        return Err(AppError::bad_arg("fillet radius 必须大于 0"));
    }
    let id1 = file.resolve(&t1)?;
    let id2 = file.resolve(&t2)?;
    if id1 == id2 {
        return Err(AppError::bad_arg("fillet 需要两条不同的直线"));
    }
    let (l1, l2) = {
        let e1 = file.doc.get_entity(&id1).ok_or_else(|| AppError::not_found(format!("实体不存在: {t1}")))?;
        let e2 = file.doc.get_entity(&id2).ok_or_else(|| AppError::not_found(format!("实体不存在: {t2}")))?;
        match (e1.geometry(), e2.geometry()) {
            (EntityGeometry::Line(a), EntityGeometry::Line(b)) => (*a, *b),
            _ => return Err(AppError::new(E_UNSUPPORTED, "fillet 目前仅支持两条直线（line）")),
        }
    };
    let (p, far1, far2, idx1, idx2) = corner_geometry(&l1, &l2)?;
    let (u1x, u1y, _) = unit_from(p, far1);
    let (u2x, u2y, _) = unit_from(p, far2);
    let cos_a = (u1x * u2x + u1y * u2y).clamp(-1.0, 1.0);
    let angle = cos_a.acos();
    if angle < 1e-6 || (std::f64::consts::PI - angle).abs() < 1e-6 {
        return Err(AppError::bad_arg("两条直线共线，无法倒圆角"));
    }
    let half = angle / 2.0;
    let tan_len = radius / half.tan();
    let t1p = Point::new2d(p.x + u1x * tan_len, p.y + u1y * tan_len);
    let t2p = Point::new2d(p.x + u2x * tan_len, p.y + u2y * tan_len);
    // 圆心：沿角平分线方向，距交点 R / sin(θ/2)
    let mut bx = u1x + u2x;
    let mut by = u1y + u2y;
    let bl = (bx * bx + by * by).sqrt();
    if bl < 1e-12 {
        return Err(AppError::bad_arg("两条直线方向相反，无法倒圆角"));
    }
    bx /= bl;
    by /= bl;
    let dist_c = radius / half.sin();
    let center = Point::new2d(p.x + bx * dist_c, p.y + by * dist_c);
    let a1 = norm_angle((t1p.y - center.y).atan2(t1p.x - center.x));
    let a2 = norm_angle((t2p.y - center.y).atan2(t2p.x - center.x));
    // 弧方向：从 T1 沿短弧到 T2。叉积 (T1-O)×(T2-O) > 0 表示 T2 在 T1 逆时针方向
    let cross = (t1p.x - center.x) * (t2p.y - center.y) - (t1p.y - center.y) * (t2p.x - center.x);
    let ccw = cross > 0.0;
    let mut arc_entity = make_arc(center, radius, a1, a2);
    if let EntityGeometry::Arc(a) = arc_entity.geometry_mut() {
        a.is_counter_clockwise = ccw;
    }
    // 改写两条直线
    for (id, idx, tp) in [(&id1, idx1, t1p), (&id2, idx2, t2p)] {
        if let Some(e) = file.doc.get_entity_mut(id) {
            if let EntityGeometry::Line(l) = e.geometry_mut() {
                shorten_line_at_corner(l, idx, tp);
            }
        }
    }
    let layer = file.doc.get_entity(&id1).map(|e| e.layer_id.clone());
    if let Some(lid) = layer {
        arc_entity.set_layer_id(lid);
    }
    let arc_id = file.doc.add_entity(arc_entity);
    let alias = file.assign_alias(&arc_id, opt_str(args, "as").as_deref())?;
    Ok(json!({
        "arc": {"alias": alias, "id": arc_id.to_string(), "type": "arc"},
        "tangent_points": [[t1p.x, t1p.y], [t2p.x, t2p.y]],
        "radius": radius,
    }))
}

fn op_edit_chamfer(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let t1 = opt_str(args, "t1").ok_or_else(|| AppError::bad_arg("缺少第一条直线参数 't1'"))?;
    let t2 = opt_str(args, "t2").ok_or_else(|| AppError::bad_arg("缺少第二条直线参数 't2'"))?;
    let d1 = opt_f64(args, "d1")?.or(opt_f64(args, "distance")?);
    let d2 = opt_f64(args, "d2")?.or(d1);
    let (Some(d1), Some(d2)) = (d1, d2) else {
        return Err(AppError::bad_arg("chamfer 需要参数 'd1'（或 'distance'）"));
    };
    if d1 <= 0.0 || d2 <= 0.0 {
        return Err(AppError::bad_arg("chamfer 距离必须大于 0"));
    }
    let id1 = file.resolve(&t1)?;
    let id2 = file.resolve(&t2)?;
    if id1 == id2 {
        return Err(AppError::bad_arg("chamfer 需要两条不同的直线"));
    }
    let (l1, l2) = {
        let e1 = file.doc.get_entity(&id1).ok_or_else(|| AppError::not_found(format!("实体不存在: {t1}")))?;
        let e2 = file.doc.get_entity(&id2).ok_or_else(|| AppError::not_found(format!("实体不存在: {t2}")))?;
        match (e1.geometry(), e2.geometry()) {
            (EntityGeometry::Line(a), EntityGeometry::Line(b)) => (*a, *b),
            _ => return Err(AppError::new(E_UNSUPPORTED, "chamfer 目前仅支持两条直线（line）")),
        }
    };
    let (p, far1, far2, idx1, idx2) = corner_geometry(&l1, &l2)?;
    let (u1x, u1y, len1) = unit_from(p, far1);
    let (u2x, u2y, len2) = unit_from(p, far2);
    if d1 >= len1 || d2 >= len2 {
        return Err(AppError::bad_arg(format!("倒角距离超过直线长度（直线长度 {:.3} / {:.3}）", len1, len2)));
    }
    let q1 = Point::new2d(p.x + u1x * d1, p.y + u1y * d1);
    let q2 = Point::new2d(p.x + u2x * d2, p.y + u2y * d2);
    for (id, idx, tp) in [(&id1, idx1, q1), (&id2, idx2, q2)] {
        if let Some(e) = file.doc.get_entity_mut(id) {
            if let EntityGeometry::Line(l) = e.geometry_mut() {
                shorten_line_at_corner(l, idx, tp);
            }
        }
    }
    let mut bevel = make_line(q1, q2);
    if let Some(e) = file.doc.get_entity(&id1) {
        bevel.set_layer_id(e.layer_id.clone());
    }
    let bid = file.doc.add_entity(bevel);
    let alias = file.assign_alias(&bid, opt_str(args, "as").as_deref())?;
    Ok(json!({
        "line": {"alias": alias, "id": bid.to_string(), "type": "line"},
        "points": [[q1.x, q1.y], [q2.x, q2.y]],
    }))
}

fn op_edit_array(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let polar = flag(args, "polar");
    let mut created: Vec<Value> = Vec::new();
    if polar {
        let center = req_point(args, "center")?;
        let count = opt_usize(args, "count")?.ok_or_else(|| AppError::bad_arg("环形阵列缺少参数 'count'"))?;
        if count < 2 {
            return Err(AppError::bad_arg("环形阵列 count 必须 >= 2"));
        }
        if count > 2000 {
            return Err(AppError::bad_arg("环形阵列 count 过大（上限 2000）"));
        }
        let angle = opt_f64(args, "angle")?.unwrap_or(360.0);
        let step = if (angle.abs() - 360.0).abs() < 1e-9 { angle / count as f64 } else { angle / (count - 1) as f64 };
        for id in &ids {
            let src = file.doc.get_entity(id).cloned().ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
            let source_name = file.display_name(id);
            for i in 1..count {
                let mut c = clone_with_new_id(&src);
                rotate_entity(&mut c, center, deg2rad(step * i as f64));
                let kind = entity_type_kind(&c);
                let layer = layer_name_of(file, &c);
                let nid = file.doc.add_entity(c);
                let alias = file.assign_alias(&nid, None)?;
                created.push(json!({"alias": alias, "id": nid.to_string(), "type": kind, "layer": layer, "source": source_name}));
            }
        }
    } else {
        let rows = opt_usize(args, "rows")?.unwrap_or(1);
        let cols = opt_usize(args, "cols")?.unwrap_or(1);
        if rows == 0 || cols == 0 {
            return Err(AppError::bad_arg("阵列 rows / cols 必须 >= 1"));
        }
        if rows * cols == 1 {
            return Err(AppError::bad_arg("矩形阵列 rows * cols 必须 >= 2（否则不会产生副本）"));
        }
        if rows * cols > 5000 {
            return Err(AppError::bad_arg("矩形阵列数量过大（上限 5000）"));
        }
        let spacing = opt_point(args, "spacing")?.or(opt_point(args, "by")?).unwrap_or([10.0, 10.0]);
        for id in &ids {
            let src = file.doc.get_entity(id).cloned().ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
            let source_name = file.display_name(id);
            for r in 0..rows {
                for c_idx in 0..cols {
                    if r == 0 && c_idx == 0 {
                        continue;
                    }
                    let mut c = clone_with_new_id(&src);
                    translate_entity(&mut c, spacing[0] * c_idx as f64, spacing[1] * r as f64);
                    let kind = entity_type_kind(&c);
                    let layer = layer_name_of(file, &c);
                    let nid = file.doc.add_entity(c);
                    let alias = file.assign_alias(&nid, None)?;
                    created.push(json!({"alias": alias, "id": nid.to_string(), "type": kind, "layer": layer, "source": source_name}));
                }
            }
        }
    }
    Ok(json!({"created": created, "count": created.len()}))
}

/// 展开块参照（单个实例），返回新创建的实体（不含位置平移）。
fn instantiate_block(file: &mut DrawingFile, ref_args: &BlockRefArgs) -> AppResult<Vec<Value>> {
    let block = find_block_by_name(file, &ref_args.block_name)
        .ok_or_else(|| AppError::not_found(format!("块 '{}' 不存在", ref_args.block_name)).with_hint("用 block define 定义块，或 block list 查看可用块"))?;
    let block = block.clone();
    let thickness_x = ref_args.column_count.max(1);
    let thickness_y = ref_args.row_count.max(1);
    let mut created = Vec::new();
    let items: Vec<Entity> = block.get_entities().to_vec();
    for ci in 0..thickness_x {
        for ri in 0..thickness_y {
            let ox = ci as f64 * ref_args.column_spacing;
            let oy = ri as f64 * ref_args.row_spacing;
            for be in &items {
                let mut e = clone_with_new_id(be);
                if (ref_args.scale_x - 1.0).abs() > 1e-12 || (ref_args.scale_y - 1.0).abs() > 1e-12 {
                    if (ref_args.scale_x - ref_args.scale_y).abs() < 1e-12 {
                        scale_entity(&mut e, [0.0, 0.0], ref_args.scale_x);
                    } else {
                        // 非均匀缩放：仅支持通过点变换近似的类型，统一使用 x 比例并提示
                        scale_entity(&mut e, [0.0, 0.0], ref_args.scale_x);
                    }
                }
                if ref_args.rotation.abs() > 1e-15 {
                    rotate_entity(&mut e, [0.0, 0.0], ref_args.rotation);
                }
                translate_entity(&mut e, ref_args.position[0] + ox, ref_args.position[1] + oy);
                let kind = entity_type_kind(&e);
                let layer = layer_name_of(file, &e);
                let nid = file.doc.add_entity(e);
                let alias = file.assign_alias(&nid, None)?;
                created.push(json!({"alias": alias, "id": nid.to_string(), "type": kind, "layer": layer}));
            }
        }
    }
    Ok(created)
}

struct BlockRefArgs {
    block_name: String,
    position: [f64; 2],
    scale_x: f64,
    scale_y: f64,
    rotation: f64,
    column_count: u32,
    row_count: u32,
    column_spacing: f64,
    row_spacing: f64,
}

fn find_block_by_name<'a>(file: &'a DrawingFile, name: &str) -> Option<&'a Block> {
    file.doc.blocks().values().find(|b| b.name() == name)
}

fn op_edit_explode(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let mut created: Vec<Value> = Vec::new();
    let mut exploded = 0usize;
    for id in &ids {
        let src_name = file.display_name(id);
        let geom = match file.doc.get_entity(id) {
            Some(e) => e.geometry().clone(),
            None => return Err(AppError::not_found(format!("实体不存在: {id}"))),
        };
        let layer_id = file.doc.get_entity(id).map(|e| e.layer_id.clone());
        match geom {
            EntityGeometry::Polyline(p) => {
                let n = p.vertices.len();
                if n < 2 {
                    return Err(AppError::bad_arg(format!("多段线 {src_name} 顶点不足，无法分解")));
                }
                let seg_count = if p.is_closed && n > 2 { n } else { n - 1 };
                let mut new_ids = Vec::new();
                for i in 0..seg_count {
                    let a = &p.vertices[i];
                    let b = &p.vertices[(i + 1) % n];
                    let mut line = make_line(Point::new2d(a.x, a.y), Point::new2d(b.x, b.y));
                    if let Some(lid) = &layer_id {
                        line.set_layer_id(lid.clone());
                    }
                    new_ids.push(line);
                }
                remove_entity_and_aliases(file, id);
                for line in new_ids {
                    let nid = file.doc.add_entity(line);
                    let alias = file.assign_alias(&nid, None)?;
                    created.push(json!({"alias": alias, "id": nid.to_string(), "type": "line"}));
                }
                exploded += 1;
            }
            EntityGeometry::BlockRef { block_name, position, scale_x, scale_y, rotation, column_count, row_count, column_spacing, row_spacing, .. } => {
                let ref_args = BlockRefArgs {
                    block_name,
                    position: [position.x, position.y],
                    scale_x,
                    scale_y,
                    rotation,
                    column_count,
                    row_count,
                    column_spacing,
                    row_spacing,
                };
                let new_ones = instantiate_block(file, &ref_args)?;
                remove_entity_and_aliases(file, id);
                created.extend(new_ones);
                exploded += 1;
            }
            _ => return Err(AppError::new(E_UNSUPPORTED, format!("实体 {src_name} 不支持 explode（仅支持 polyline / block_ref）"))),
        }
    }
    Ok(json!({"exploded": exploded, "created": created, "count": created.len()}))
}

fn op_edit_set(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let layer = opt_str(args, "layer");
    let color = opt_color(args, "color")?;
    let linetype = opt_str(args, "linetype").or_else(|| opt_str(args, "line_type"));
    let layer_id = match &layer {
        Some(n) => Some(file.resolve_layer(n)?),
        None => None,
    };
    for id in &ids {
        let e = file.doc.get_entity_mut(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        if let Some(lid) = &layer_id {
            e.set_layer_id(lid.clone());
        }
        if let Some(rgb) = color {
            apply_color_props(e, rgb);
        }
        if let Some(lt) = &linetype {
            e.set_property("linetype".to_string(), lt.to_ascii_uppercase());
        }
    }
    Ok(json!({"updated": ids.len(), "targets": ids.iter().map(|id| file.display_name(id)).collect::<Vec<_>>()}))
}

fn op_edit_erase(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let ids = targets_from_args(file, args)?;
    let mut erased = Vec::new();
    for id in &ids {
        let name = file.display_name(id);
        let id_str = id.to_string();
        remove_entity_and_aliases(file, id);
        // 清理引用了被删实体的约束
        file.cli.constraints.retain(|c| {
            !c.entities.iter().any(|t| t == &name || t == &id_str) && !c.fix.iter().any(|t| t == &name || t == &id_str)
        });
        erased.push(name);
    }
    Ok(json!({"erased": erased, "count": erased.len()}))
}

// ============================================================================
// block
// ============================================================================

fn op_block_define(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    if name.trim().is_empty() {
        return Err(AppError::bad_arg("块名不能为空"));
    }
    let ids = targets_from_args(file, args)?;
    let base = opt_point(args, "base")?.unwrap_or([0.0, 0.0]);
    // 同名块替换：先收集旧块删除
    let old_ids: Vec<ObjectId> = file.doc.blocks().iter().filter(|(_, b)| b.name() == name).map(|(id, _)| id.clone()).collect();
    let replaced = !old_ids.is_empty();
    for oid in old_ids {
        file.doc.remove_block(&oid);
    }
    let mut block = Block::new(name.clone());
    block.set_origin(pt(base));
    let mut count = 0;
    for id in &ids {
        let src = file.doc.get_entity(id).ok_or_else(|| AppError::not_found(format!("实体不存在: {id}")))?;
        let mut e = clone_with_new_id(src);
        translate_entity(&mut e, -base[0], -base[1]);
        block.add_entity(e);
        count += 1;
    }
    let bid = file.doc.add_block(block);
    for id in &ids {
        remove_entity_and_aliases(file, id);
    }
    Ok(json!({"name": name, "block_id": bid.to_string(), "entities": count, "base": base, "replaced": replaced}))
}

fn op_block_insert(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let name = req_str(args, "name")?;
    if find_block_by_name(file, &name).is_none() {
        return Err(AppError::not_found(format!("块 '{name}' 不存在")).with_hint("用 block define 定义块，或 block list 查看可用块"));
    }
    let at = req_point(args, "at")?;
    let scale = opt_f64(args, "scale")?.unwrap_or(1.0);
    let sx = opt_f64(args, "scale_x")?.unwrap_or(scale);
    let sy = opt_f64(args, "scale_y")?.unwrap_or(scale);
    if sx == 0.0 || sy == 0.0 {
        return Err(AppError::bad_arg("块插入缩放不能为 0"));
    }
    let rotation = deg2rad(opt_f64(args, "rotation")?.unwrap_or(0.0));
    let e = Entity::new(
        EntityType::BlockRef,
        EntityGeometry::BlockRef {
            block_name: name,
            position: pt(at),
            scale_x: sx,
            scale_y: sy,
            scale_z: 1.0,
            rotation,
            column_count: 1,
            row_count: 1,
            column_spacing: 0.0,
            row_spacing: 0.0,
        },
    );
    add_new_entity(file, e, args, false)
}

fn op_block_list(file: &mut DrawingFile, _args: &Value) -> AppResult<Value> {
    let mut blocks: Vec<Value> = file
        .doc
        .blocks()
        .values()
        .map(|b| {
            let o = b.origin();
            json!({"name": b.name(), "entities": b.entity_count(), "base": [o.x, o.y], "description": b.description()})
        })
        .collect();
    blocks.sort_by_key(|v| v.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string());
    Ok(json!({"count": blocks.len(), "blocks": blocks}))
}

fn op_block_explode(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let token = single_target(args)?;
    let id = file.resolve(&token)?;
    let geom = match file.doc.get_entity(&id) {
        Some(e) => e.geometry().clone(),
        None => return Err(AppError::not_found(format!("实体不存在: {token}"))),
    };
    let EntityGeometry::BlockRef { block_name, position, scale_x, scale_y, rotation, column_count, row_count, column_spacing, row_spacing, .. } = geom else {
        return Err(AppError::bad_arg(format!("实体 {token} 不是块参照（block_ref）")));
    };
    let ref_args = BlockRefArgs {
        block_name,
        position: [position.x, position.y],
        scale_x,
        scale_y,
        rotation,
        column_count,
        row_count,
        column_spacing,
        row_spacing,
    };
    let created = instantiate_block(file, &ref_args)?;
    remove_entity_and_aliases(file, &id);
    Ok(json!({"created": created, "count": created.len()}))
}

// ============================================================================
// constraint
// ============================================================================

fn op_constraint_add(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let kind = norm_constraint_kind(&req_str(args, "type")?);
    let entities = opt_string_list(args, "entities")?.unwrap_or_default();
    if entities.is_empty() {
        return Err(AppError::bad_arg("constraint.add 缺少参数 'entities'（实体别名或 UUID 列表）"));
    }
    let ids = file.resolve_many(&entities)?;
    let value = opt_f64(args, "value")?;
    let fix = opt_string_list(args, "fix")?.unwrap_or_default();
    // 校验 fix 引用存在
    for f in &fix {
        file.resolve(f)?;
    }
    validate_constraint(file, &kind, &ids, value)?;
    let rec = ConstraintRecord {
        kind: kind.clone(),
        entities,
        value,
        fix,
    };
    file.cli.constraints.push(rec.clone());
    let index = file.cli.constraints.len() - 1;
    Ok(json!({"index": index, "count": file.cli.constraints.len(), "constraint": rec}))
}

fn op_constraint_remove(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let index = opt_usize(args, "index")?.ok_or_else(|| AppError::bad_arg("缺少参数 'index'"))?;
    if index >= file.cli.constraints.len() {
        return Err(AppError::not_found(format!("约束下标 {index} 越界（共 {} 条）", file.cli.constraints.len())));
    }
    let removed = file.cli.constraints.remove(index);
    Ok(json!({"removed": removed, "index": index, "count": file.cli.constraints.len()}))
}

fn op_constraint_list(file: &mut DrawingFile, _args: &Value) -> AppResult<Value> {
    let items: Vec<Value> = file
        .cli
        .constraints
        .iter()
        .enumerate()
        .map(|(i, c)| {
            json!({"index": i, "type": c.kind, "entities": c.entities, "value": c.value, "fix": c.fix})
        })
        .collect();
    Ok(json!({"count": items.len(), "constraints": items}))
}

fn solver_entity_from_geometry(g: &EntityGeometry) -> AppResult<(SolverEntityType, Vec<f64>)> {
    match g {
        EntityGeometry::Point(p) => Ok((SolverEntityType::Point, vec![p.x, p.y])),
        EntityGeometry::Line(l) => Ok((SolverEntityType::Line, vec![l.start.x, l.start.y, l.end.x, l.end.y])),
        EntityGeometry::Circle(c) => Ok((SolverEntityType::Circle, vec![c.center.x, c.center.y, c.radius])),
        EntityGeometry::Arc(a) => Ok((SolverEntityType::Arc, vec![a.center.x, a.center.y, a.radius, a.start_angle, a.end_angle])),
        _ => Err(AppError::new(E_UNSUPPORTED, "约束求解仅支持 point / line / circle / arc 实体")),
    }
}

fn write_back_solved(g: &mut EntityGeometry, params: &[f64]) {
    match g {
        EntityGeometry::Point(p) => {
            p.x = params[0];
            p.y = params[1];
        }
        EntityGeometry::Line(l) => {
            l.start = Point::new2d(params[0], params[1]);
            l.end = Point::new2d(params[2], params[3]);
        }
        EntityGeometry::Circle(c) => {
            c.center = Point::new2d(params[0], params[1]);
            c.radius = params[2].abs().max(1e-9);
        }
        EntityGeometry::Arc(a) => {
            a.center = Point::new2d(params[0], params[1]);
            a.radius = params[2].abs().max(1e-9);
            a.start_angle = params[3];
            a.end_angle = params[4];
        }
        _ => {}
    }
}

fn build_solver_constraint(kind: &str, sys: &ConstraintSystem, idxs: &[usize], value: Option<f64>) -> AppResult<Result<GeometricConstraint, DimensionalConstraint>> {
    let g = |c: GeometricConstraint| Ok(Ok(c));
    match kind {
        "coincident" => {
            let a = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            let b = solver_point_constraint(kind, sys, idxs[1], "第 2 个实体")?;
            g(GeometricConstraint::Coincident(a, b))
        }
        "horizontal" | "vertical" => {
            let (a, b) = if idxs.len() == 1 {
                (PointConstraint::EntityPoint(idxs[0], 0), PointConstraint::EntityPoint(idxs[0], 1))
            } else {
                (
                    solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?,
                    solver_point_constraint(kind, sys, idxs[1], "第 2 个实体")?,
                )
            };
            if kind == "horizontal" {
                g(GeometricConstraint::Horizontal(a, b))
            } else {
                g(GeometricConstraint::Vertical(a, b))
            }
        }
        "parallel" => g(GeometricConstraint::Parallel(solver_line_constraint(kind, sys, idxs[0])?, solver_line_constraint(kind, sys, idxs[1])?)),
        "perpendicular" => g(GeometricConstraint::Perpendicular(solver_line_constraint(kind, sys, idxs[0])?, solver_line_constraint(kind, sys, idxs[1])?)),
        "collinear" => g(GeometricConstraint::Collinear(solver_line_constraint(kind, sys, idxs[0])?, solver_line_constraint(kind, sys, idxs[1])?)),
        "equal-length" => g(GeometricConstraint::EqualLength(solver_line_constraint(kind, sys, idxs[0])?, solver_line_constraint(kind, sys, idxs[1])?)),
        "tangent" => g(GeometricConstraint::Tangent(solver_curve_constraint(kind, sys, idxs[0])?, solver_curve_constraint(kind, sys, idxs[1])?)),
        "concentric" => g(GeometricConstraint::Concentric(solver_circle_constraint(kind, sys, idxs[0])?, solver_circle_constraint(kind, sys, idxs[1])?)),
        "equal-radius" => g(GeometricConstraint::EqualRadius(solver_circle_constraint(kind, sys, idxs[0])?, solver_circle_constraint(kind, sys, idxs[1])?)),
        "midpoint" => {
            let p = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            g(GeometricConstraint::Midpoint(p, solver_line_constraint(kind, sys, idxs[1])?))
        }
        "point-on-line" => {
            let p = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            g(GeometricConstraint::PointOnLine(p, solver_line_constraint(kind, sys, idxs[1])?))
        }
        "point-on-circle" => {
            let p = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            g(GeometricConstraint::PointOnCircle(p, solver_circle_constraint(kind, sys, idxs[1])?))
        }
        "point-on-arc" => {
            let p = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            match sys.get_entity(idxs[1]).map(|e| e.entity_type) {
                Some(SolverEntityType::Arc) => g(GeometricConstraint::PointOnArc(p, ArcConstraint::EntityArc(idxs[1]))),
                _ => Err(AppError::bad_arg("约束 'point-on-arc' 需要 [point, arc] 两个实体")),
            }
        }
        "symmetric" => {
            let p1 = solver_point_constraint(kind, sys, idxs[0], "第 1 个实体")?;
            let p2 = solver_point_constraint(kind, sys, idxs[1], "第 2 个实体")?;
            let l = solver_line_constraint(kind, sys, idxs[2])?;
            g(GeometricConstraint::Symmetry(p1, p2, l))
        }
        "parallel-x" => g(GeometricConstraint::ParallelX(solver_line_constraint(kind, sys, idxs[0])?)),
        "parallel-y" => g(GeometricConstraint::ParallelY(solver_line_constraint(kind, sys, idxs[0])?)),
        "angle" => {
            let a = solver_line_constraint(kind, sys, idxs[0])?;
            let b = solver_line_constraint(kind, sys, idxs[1])?;
            let v = value.ok_or_else(|| AppError::bad_arg("约束 'angle' 需要数值参数 value（角度，度）"))?;
            Ok(Err(DimensionalConstraint::Angle(a, b, deg2rad(v))))
        }
        _ => Err(AppError::bad_arg(format!("未知约束类型 '{kind}'"))),
    }
}

fn op_constraint_solve(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    if file.cli.constraints.is_empty() {
        return Ok(json!({"success": true, "iterations": 0, "residual_error": 0.0, "updated": [], "entities": 0, "message": "没有约束需要求解"}));
    }
    let max_iter = opt_usize(args, "max_iterations")?.or(opt_usize(args, "max_iter")?).unwrap_or(100).clamp(1, 10000);

    let records = file.cli.constraints.clone();
    // 收集参与实体：token -> (solver idx, doc id)
    let mut order: Vec<String> = Vec::new();
    let mut id_of: Vec<ObjectId> = Vec::new();
    let mut index_of_token: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut fixed_doc_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for rec in &records {
        for t in rec.entities.iter().chain(rec.fix.iter()) {
            let doc_id = file.resolve(t)?;
            if !index_of_token.contains_key(t) {
                order.push(t.clone());
                id_of.push(doc_id.clone());
                index_of_token.insert(t.clone(), order.len() - 1);
            }
            if rec.fix.iter().any(|f| f == t) {
                fixed_doc_ids.insert(doc_id.to_string());
            }
        }
    }
    // 同一文档实体的不同写法（别名 vs UUID）合并到同一求解实体
    let mut canonical: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut unique_doc: Vec<ObjectId> = Vec::new();
    let mut token_to_idx: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, doc_id) in id_of.iter().enumerate() {
        let key = doc_id.to_string();
        let ci = *canonical.entry(key).or_insert_with(|| {
            unique_doc.push(doc_id.clone());
            unique_doc.len() - 1
        });
        token_to_idx.insert(order[i].clone(), ci);
    }

    let mut sys = ConstraintSystem::new();
    let mut touched = Vec::new();
    for (ci, doc_id) in unique_doc.iter().enumerate() {
        let ent = file.doc.get_entity(doc_id).ok_or_else(|| AppError::not_found(format!("实体不存在: {doc_id}")))?;
        let (etype, params) = solver_entity_from_geometry(ent.geometry())?;
        let mut ce = ConstrainedEntity::new(0, etype);
        ce.parameters = params;
        ce.is_fixed = fixed_doc_ids.contains(&doc_id.to_string());
        let added = sys.add_entity(ce);
        if added != ci {
            return Err(AppError::bad_arg("内部错误：求解实体下标不一致"));
        }
        touched.push((file.display_name(doc_id), doc_id.clone()));
    }

    for rec in &records {
        let idxs: Vec<usize> = rec
            .entities
            .iter()
            .map(|t| token_to_idx.get(t).copied().ok_or_else(|| AppError::bad_arg(format!("约束引用了未知实体 '{t}'"))))
            .collect::<AppResult<Vec<_>>>()?;
        match build_solver_constraint(&rec.kind, &sys, &idxs, rec.value)? {
            Ok(g) => sys.add_geometric_constraint(g),
            Err(d) => sys.add_dimensional_constraint(d),
        }
    }
    sys.solver_settings = SolverSettings::new().with_max_iterations(max_iter).with_tolerance(1e-6);
    let res = sys.solve();
    if !res.success {
        return Err(AppError::bad_arg(format!("约束求解未收敛: {}", res.message))
            .with_hint("检查是否存在冲突约束，或用 constraint list / remove 调整；也可给部分实体加 fix 固定"));
    }
    // 回写几何
    let mut updated: Vec<Value> = Vec::new();
    for (ci, (_name, doc_id)) in touched.iter().enumerate() {
        let params = match sys.get_entity(ci) {
            Some(e) => e.parameters.clone(),
            None => continue,
        };
        if let Some(ent) = file.doc.get_entity_mut(doc_id) {
            write_back_solved(ent.geometry_mut(), &params);
        }
        updated.push(Value::String(_name.clone()));
    }
    Ok(json!({
        "success": true,
        "iterations": res.iterations,
        "residual_error": res.residual_error,
        "converged": res.converged,
        "updated": updated,
        "entities": touched.len(),
        "constraints": records.len(),
    }))
}

// ============================================================================
// view / query
// ============================================================================

fn op_view_set(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    if let Some(win) = get(args, "window") {
        let nums: Vec<f64> = match win {
            Value::Array(a) if a.len() == 4 => a.iter().filter_map(num_value).collect(),
            Value::String(s) => s
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .filter_map(|t| t.parse::<f64>().ok())
                .collect(),
            _ => Vec::new(),
        };
        if nums.len() != 4 {
            return Err(AppError::bad_arg("view.set 的 window 必须是 [x,y,w,h]（左下角 + 宽高）"));
        }
        if !(nums[2] > 0.0) || !(nums[3] > 0.0) {
            return Err(AppError::bad_arg("window 宽高必须大于 0"));
        }
        file.cli.view = ViewState::from_window(nums[0], nums[1], nums[0] + nums[2], nums[1] + nums[3]);
    } else {
        let center = opt_point(args, "center")?;
        let scale = opt_f64(args, "scale")?;
        if center.is_none() && scale.is_none() {
            return Err(AppError::bad_arg("view.set 需要 center+scale 或 window"));
        }
        if let Some(s) = scale {
            if !(s > 0.0) {
                return Err(AppError::bad_arg("view scale 必须大于 0（像素/世界单位）"));
            }
            file.cli.view.scale = s;
        }
        if let Some(c) = center {
            file.cli.view.center = c;
        }
    }
    op_view_show(file, args)
}

fn op_view_extents(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let w = opt_f64(args, "width")?.unwrap_or(DEFAULT_WIDTH);
    let h = opt_f64(args, "height")?.unwrap_or(DEFAULT_HEIGHT);
    let pad = opt_f64(args, "padding")?.map(|p| p / w.min(h)).unwrap_or(super::ops::EXTENTS_PADDING);
    let v = file.fit_view(w, h, pad);
    Ok(json!({"center": v.center, "scale": v.scale}))
}

fn op_view_show(file: &mut DrawingFile, _args: &Value) -> AppResult<Value> {
    let v = file.cli.view;
    Ok(json!({"center": v.center, "scale": v.scale}))
}

fn op_query_list(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let layer_filter = opt_str(args, "layer");
    let type_filter = opt_str(args, "type").map(|s| s.to_ascii_lowercase());
    if let Some(l) = &layer_filter {
        if file.find_layer_by_name(l).is_none() {
            return Err(file.resolve_layer(l).unwrap_err());
        }
    }
    let mut items: Vec<(String, Value)> = Vec::new();
    for (id, e) in file.doc.entities() {
        let kind = entity_type_kind(e);
        if let Some(t) = &type_filter {
            if t != kind {
                continue;
            }
        }
        let layer = layer_name_of(file, e);
        if let Some(l) = &layer_filter {
            if &layer != l {
                continue;
            }
        }
        let alias = file.alias_for(id).unwrap_or_else(|| id.to_string());
        items.push((
            alias.clone(),
            json!({
                "alias": alias,
                "id": id.to_string(),
                "type": kind,
                "layer": layer,
                "color": e.properties.get("true_color").cloned(),
            }),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let entities: Vec<Value> = items.into_iter().map(|(_, v)| v).collect();
    Ok(json!({"count": entities.len(), "entities": entities}))
}

fn op_query_get(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let token = req_str(args, "target")?;
    let id = file.resolve(&token)?;
    let e = file.doc.get_entity(&id).ok_or_else(|| AppError::not_found(format!("实体不存在: {token}")))?;
    let bbox = entity_bbox(file, e);
    let geometry = serde_json::to_value(e.geometry()).map_err(|err| AppError::format(format!("序列化几何失败: {err}")))?;
    Ok(json!({
        "alias": file.alias_for(&id),
        "id": id.to_string(),
        "type": entity_type_kind(e),
        "layer": layer_name_of(file, e),
        "color": e.properties.get("true_color"),
        "properties": e.properties,
        "bbox": bbox.map(|(mn, mx)| json!({"min": [mn.x, mn.y], "max": [mx.x, mx.y]})),
        "geometry": geometry,
    }))
}

fn entity_bbox(file: &DrawingFile, e: &Entity) -> Option<(Point, Point)> {
    let mut min = Point::new2d(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new2d(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for (pts, _) in crate::render::tessellation::entity_polylines_in(&file.doc, e) {
        for p in pts {
            any = true;
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
    }
    for (pts, _) in crate::render::tessellation::entity_fills_in(&file.doc, e) {
        for p in pts {
            any = true;
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
    }
    if any { Some((min, max)) } else { None }
}

fn op_query_bbox(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let tokens = opt_string_list(args, "targets")?.unwrap_or_default();
    let bbox = if tokens.is_empty() {
        crate::render::tessellation::document_bbox(&file.doc)
    } else {
        let ids = file.resolve_many(&tokens)?;
        let mut acc: Option<(Point, Point)> = None;
        for id in ids {
            if let Some(e) = file.doc.get_entity(&id) {
                if let Some((mn, mx)) = entity_bbox(file, e) {
                    acc = Some(match acc {
                        None => (mn, mx),
                        Some((a, b)) => (
                            Point::new2d(a.x.min(mn.x), a.y.min(mn.y)),
                            Point::new2d(b.x.max(mx.x), b.y.max(mx.y)),
                        ),
                    });
                }
            }
        }
        acc
    };
    match bbox {
        Some((mn, mx)) => Ok(json!({
            "min": [mn.x, mn.y],
            "max": [mx.x, mx.y],
            "width": mx.x - mn.x,
            "height": mx.y - mn.y,
        })),
        None => Err(AppError::new(super::error::E_EMPTY, "文档为空，没有包围盒").with_hint("先用 draw.* 添加实体")),
    }
}

fn default_viewport_from_args(file: &DrawingFile, args: &Value) -> AppResult<Viewport> {
    let width = opt_f64(args, "width")?.unwrap_or(DEFAULT_WIDTH);
    let height = opt_f64(args, "height")?.unwrap_or(DEFAULT_HEIGHT);
    let view = opt_str(args, "view");
    resolve_viewport(file, view.as_deref(), None, width, height)
}

fn op_query_pick(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let tol = opt_f64(args, "tol")?.unwrap_or(8.0);
    let vp = default_viewport_from_args(file, args)?;
    let (sx, sy) = vp.world_to_screen(at[0], at[1]);
    match crate::interaction::pick(&file.doc, &vp, sx, sy, tol) {
        Some(hit) => Ok(json!({
            "hit": true,
            "alias": file.alias_for(&hit.entity),
            "id": hit.entity.to_string(),
            "point": [hit.point_world.x, hit.point_world.y],
            "dist_px": hit.dist_px,
        })),
        None => Ok(json!({"hit": false})),
    }
}

fn parse_snap_types(s: &str) -> AppResult<Vec<crate::snap::SnapType>> {
    use crate::snap::SnapType;
    let mut out = Vec::new();
    for raw in s.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let t = match raw.to_ascii_lowercase().replace('_', "-").as_str() {
            "endpoint" | "end" => SnapType::EndPoint,
            "midpoint" | "mid" => SnapType::MidPoint,
            "center" => SnapType::Center,
            "node" => SnapType::Node,
            "quadrant" => SnapType::Quadrant,
            "intersection" => SnapType::Intersection,
            "perpendicular" | "perp" => SnapType::Perpendicular,
            "tangent" => SnapType::Tangent,
            "nearest" => SnapType::Nearest,
            "extension" => SnapType::Extension,
            other => return Err(AppError::bad_arg(format!("未知捕捉类型 '{other}'")).with_hint("可用: endpoint, midpoint, center, node, quadrant, intersection, perpendicular, tangent, nearest, extension")),
        };
        out.push(t);
    }
    Ok(out)
}

fn snap_type_name(t: crate::snap::SnapType) -> &'static str {
    use crate::snap::SnapType::*;
    match t {
        EndPoint => "endpoint",
        MidPoint => "midpoint",
        Center => "center",
        Node => "node",
        Quadrant => "quadrant",
        Intersection => "intersection",
        Perpendicular => "perpendicular",
        Tangent => "tangent",
        Nearest => "nearest",
        Extension => "extension",
        Parallel => "parallel",
        Horizontal => "horizontal",
        Vertical => "vertical",
        None => "none",
    }
}

fn op_query_snap(file: &mut DrawingFile, args: &Value) -> AppResult<Value> {
    let at = req_point(args, "at")?;
    let radius = opt_f64(args, "radius")?.unwrap_or(12.0);
    let vp = default_viewport_from_args(file, args)?;
    let mut cfg = if let Some(types) = opt_str(args, "types") {
        let list = parse_snap_types(&types)?;
        crate::interaction::SnapConfig::only(list)
    } else {
        crate::interaction::SnapConfig::all()
    };
    cfg.include_intersections = flag(args, "intersections");
    let (sx, sy) = vp.world_to_screen(at[0], at[1]);
    match crate::interaction::snap(&file.doc, &vp, sx, sy, radius, &cfg) {
        Some(hit) => Ok(json!({
            "hit": true,
            "point": [hit.point_world.x, hit.point_world.y],
            "type": snap_type_name(hit.snap_type),
            "alias": hit.entity.as_ref().and_then(|id| file.alias_for(id)),
            "id": hit.entity.map(|id| id.to_string()),
            "dist_px": hit.dist_px,
        })),
        None => Ok(json!({"hit": false})),
    }
}

/// 单目标参数解析：`target` 或 `targets` 的第一个元素。
fn single_target(args: &Value) -> AppResult<String> {
    if let Some(t) = opt_str(args, "target") {
        return Ok(t);
    }
    if let Some(list) = opt_string_list(args, "targets")? {
        if let Some(first) = list.into_iter().next() {
            return Ok(first);
        }
    }
    Err(AppError::new(E_USAGE, "缺少目标实体参数 'target'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::catalog::{op_catalog, op_names, OP_SPECS};
    use crate::app::E_UNKNOWN_LAYER;

    fn new_file() -> DrawingFile {
        DrawingFile::new("t", Units::Millimeters)
    }

    fn run(file: &mut DrawingFile, v: Value) -> Value {
        exec_op(file, &v).unwrap_or_else(|e| panic!("op failed: {e} ({v})"))
    }

    fn line_of(file: &DrawingFile, alias: &str) -> crate::geometry::Line {
        let id = file.resolve(alias).unwrap();
        match file.doc.get_entity(&id).unwrap().geometry() {
            EntityGeometry::Line(l) => *l,
            other => panic!("expected line, got {other:?}"),
        }
    }

    #[test]
    fn catalog_covers_dispatch() {
        assert!(OP_SPECS.len() >= 50);
        for spec in OP_SPECS {
            assert!(spec.name.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'), "bad op name {}", spec.name);
            let mut f = new_file();
            if let Err(err) = exec_op(&mut f, &json!({"op": spec.name})) {
                assert_ne!(err.code, E_UNKNOWN_OP, "catalog op not dispatched: {}", spec.name);
            }
        }
        // 目录里声明的每一项都被覆盖
        let cat = op_catalog();
        assert_eq!(cat.as_array().unwrap().len(), OP_SPECS.len());
        let mut names = op_names();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), OP_SPECS.len());
        // 未知 op
        let mut f = new_file();
        let err = exec_op(&mut f, &json!({"op": "nope.none"})).unwrap_err();
        assert_eq!(err.code, E_UNKNOWN_OP);
        assert!(err.hint.unwrap().contains("cadrs ops"));
    }

    #[test]
    fn draw_line_and_query() {
        let mut f = new_file();
        let r = run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[100,0],"as":"wall1","color":"#FF0000"}));
        assert_eq!(r["alias"], "wall1");
        assert_eq!(r["type"], "line");
        let l = line_of(&f, "wall1");
        assert!((l.end.x - 100.0).abs() < 1e-9);
        let g = run(&mut f, json!({"op":"query.get","target":"wall1"}));
        assert_eq!(g["alias"], "wall1");
        assert_eq!(g["type"], "line");
        assert_eq!(g["color"], "#FF0000");
        assert!((g["bbox"]["max"][0].as_f64().unwrap() - 100.0).abs() < 1e-9);
        let list = run(&mut f, json!({"op":"query.list","type":"line"}));
        assert_eq!(list["count"], 1);
        let empty = run(&mut f, json!({"op":"query.list","type":"circle"}));
        assert_eq!(empty["count"], 0);
        // 重合点直线报错
        let err = exec_op(&mut f, &json!({"op":"draw.line","from":[1,1],"to":"1,1"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        // 未知别名
        let err = exec_op(&mut f, &json!({"op":"query.get","target":"ghost"})).unwrap_err();
        assert_eq!(err.code, "E_NOT_FOUND");
        // 别名冲突
        let err = exec_op(&mut f, &json!({"op":"draw.circle","center":[0,0],"radius":5,"as":"wall1"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
    }

    #[test]
    fn batch_rolls_back_on_error() {
        let mut f = new_file();
        // 预热一条已存在实体，确认回滚到调用前状态而非清空
        exec_single(&mut f, &json!({"op":"draw.point","at":[1,2],"as":"keep"})).unwrap();
        let before = serde_json::to_string(&f.doc).unwrap();
        let err = exec_batch(
            &mut f,
            &[
                json!({"op":"layer.add","name":"A"}),
                json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"a1","layer":"A"}),
                json!({"op":"draw.line","from":[1,1],"to":[1,1]}),
            ],
        )
        .unwrap_err();
        assert_eq!(err.op_index, Some(2));
        assert_eq!(serde_json::to_string(&f.doc).unwrap(), before);
        assert!(f.find_layer_by_name("A").is_none());
        assert!(f.resolve("a1").is_err());
        assert!(f.resolve("keep").is_ok());
        assert_eq!(f.cli.undo.len(), 1, "failed batch must not leave an undo entry");
    }

    #[test]
    fn batch_success_alias_map() {
        let mut f = new_file();
        let data = exec_batch(
            &mut f,
            &[
                json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"bottom"}),
                json!({"op":"draw.line","from":[10,0],"to":[10,5],"as":"right"}),
                json!({"op":"draw.rect","from":[0,0],"to":[10,5],"as":"room"}),
            ],
        )
        .unwrap();
        assert_eq!(data["applied"], 3);
        assert_eq!(data["entities"], 3);
        assert!(data["aliases"]["bottom"].is_string());
        assert!(data["aliases"]["room"].is_string());
        // 撤销整批：实体清空但文档仍保留两个默认图层
        assert_eq!(f.undo(1), 1);
        assert_eq!(f.doc.entity_count(), 0);
        assert_eq!(f.redo(1), 1);
        assert_eq!(f.doc.entity_count(), 3);
        // 解析 {"ops":[...]} 包装
        let ops = parse_ops_value(&json!({"ops":[{"op":"view.show"}]})).unwrap();
        assert_eq!(ops.len(), 1);
        assert!(parse_ops_value(&json!(42)).is_err());
    }

    #[test]
    fn edit_transforms_work() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
        // move by
        run(&mut f, json!({"op":"edit.move","targets":["l1"],"by":[5,5]}));
        let l = line_of(&f, "l1");
        assert!((l.start.x - 5.0).abs() < 1e-9 && (l.start.y - 5.0).abs() < 1e-9);
        // move to
        run(&mut f, json!({"op":"edit.move","targets":"l1","to":[0,0]}));
        let l = line_of(&f, "l1");
        assert!(l.start.x.abs() < 1e-9 && l.start.y.abs() < 1e-9);
        // rotate 90 → 终点 (0,10)
        run(&mut f, json!({"op":"edit.rotate","targets":["l1"],"center":[0,0],"angle":90}));
        let l = line_of(&f, "l1");
        assert!(l.end.x.abs() < 1e-9 && (l.end.y - 10.0).abs() < 1e-9, "end={:?}", l.end);
        // scale 2 → 终点 (0,20)
        run(&mut f, json!({"op":"edit.scale","targets":["l1"],"center":[0,0],"factor":2}));
        let l = line_of(&f, "l1");
        assert!((l.end.y - 20.0).abs() < 1e-9);
        // copy + as
        let c = run(&mut f, json!({"op":"edit.copy","targets":["l1"],"by":[10,0],"as":"l1b"}));
        assert_eq!(c["created"][0]["alias"], "l1b");
        let lb = line_of(&f, "l1b");
        assert!((lb.start.x - 10.0).abs() < 1e-9);
        // mirror about y axis: x -> -x
        run(&mut f, json!({"op":"draw.point","at":[5,3],"as":"p1"}));
        run(&mut f, json!({"op":"edit.mirror","targets":["p1"],"axis":"0,0,0,100"}));
        let id = f.resolve("p1").unwrap();
        let pid = f.doc.get_entity(&id).unwrap();
        if let EntityGeometry::Point(p) = pid.geometry() {
            assert!((p.x + 5.0).abs() < 1e-9 && (p.y - 3.0).abs() < 1e-9);
        } else {
            panic!("point expected");
        }
        let err = exec_op(&mut f, &json!({"op":"edit.scale","targets":["p1"],"center":[0,0],"factor":0})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
    }

    #[test]
    fn offset_trim_extend() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l"}));
        // trim 靠终点的一段
        run(&mut f, json!({"op":"edit.trim","target":"l","at":[8,0]}));
        let l = line_of(&f, "l");
        assert!((l.end.x - 8.0).abs() < 1e-9, "end={:?}", l.end);
        // extend end by 2
        run(&mut f, json!({"op":"edit.extend","target":"l","by":2}));
        let l = line_of(&f, "l");
        assert!((l.end.x - 10.0).abs() < 1e-9, "end={:?}", l.end);
        // offset left → y = +3
        run(&mut f, json!({"op":"edit.offset","targets":["l"],"distance":3,"side":"left"}));
        let l = line_of(&f, "l");
        assert!((l.start.y - 3.0).abs() < 1e-9 && (l.end.y - 3.0).abs() < 1e-9);
        // circle offset out/in
        run(&mut f, json!({"op":"draw.circle","center":[0,0],"radius":10,"as":"c"}));
        run(&mut f, json!({"op":"edit.offset","targets":["c"],"distance":2,"side":"left"}));
        if let EntityGeometry::Circle(c) = f.doc.get_entity(&f.resolve("c").unwrap()).unwrap().geometry() {
            assert!((c.radius - 12.0).abs() < 1e-9);
        }
        let err = exec_op(&mut f, &json!({"op":"edit.offset","targets":["c"],"distance":50,"side":"right"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        // unsupported target type
        run(&mut f, json!({"op":"draw.point","at":[0,0],"as":"pt"}));
        let err = exec_op(&mut f, &json!({"op":"edit.offset","targets":["pt"],"distance":1})).unwrap_err();
        assert_eq!(err.code, E_UNSUPPORTED);
    }

    #[test]
    fn fillet_and_chamfer() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[0,10],"as":"l2"}));
        let r = run(&mut f, json!({"op":"edit.fillet","t1":"l1","t2":"l2","radius":2,"as":"f1"}));
        assert!((r["tangent_points"][0][0].as_f64().unwrap() - 2.0).abs() < 1e-9);
        assert!((r["tangent_points"][1][1].as_f64().unwrap() - 2.0).abs() < 1e-9);
        let l1 = line_of(&f, "l1");
        assert!((l1.start.x - 2.0).abs() < 1e-9 && l1.start.y.abs() < 1e-9);
        let id = f.resolve("f1").unwrap();
        if let EntityGeometry::Arc(a) = f.doc.get_entity(&id).unwrap().geometry() {
            assert!((a.center.x - 2.0).abs() < 1e-9 && (a.center.y - 2.0).abs() < 1e-9);
            assert!((a.radius - 2.0).abs() < 1e-9);
            // 从 (2,0) 到 (0,2) 沿内凹的短弧（顺时针 90°）
            assert!(!a.is_counter_clockwise);
        } else {
            panic!("arc expected");
        }
        // chamfer 独立场景
        let mut f2 = new_file();
        run(&mut f2, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
        run(&mut f2, json!({"op":"draw.line","from":[0,0],"to":[0,10],"as":"l2"}));
        let r = run(&mut f2, json!({"op":"edit.chamfer","t1":"l1","t2":"l2","d1":2,"as":"ch"}));
        let p = &r["points"];
        assert!((p[0][0].as_f64().unwrap() - 2.0).abs() < 1e-9);
        assert!((p[1][1].as_f64().unwrap() - 2.0).abs() < 1e-9);
        let ch = line_of(&f2, "ch");
        let len = ((ch.end.x - ch.start.x).powi(2) + (ch.end.y - ch.start.y).powi(2)).sqrt();
        assert!((len - 8.0f64.sqrt()).abs() < 1e-9);
        let l2 = line_of(&f2, "l2");
        assert!((l2.start.y - 2.0).abs() < 1e-9);
        // 平行线报错
        run(&mut f2, json!({"op":"draw.line","from":[0,5],"to":[10,5],"as":"l3"}));
        let err = exec_op(&mut f2, &json!({"op":"edit.fillet","t1":"l1","t2":"l3","radius":1})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
    }

    #[test]
    fn array_and_explode_polyline() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.circle","center":[0,0],"radius":1,"as":"c"}));
        let r = run(&mut f, json!({"op":"edit.array","targets":["c"],"rows":2,"cols":3,"spacing":[10,20]}));
        assert_eq!(r["count"], 5);
        assert_eq!(f.doc.entity_count(), 6);
        let r = run(&mut f, json!({"op":"edit.array","targets":["c"],"polar":true,"count":4,"center":[0,0],"angle":360}));
        assert_eq!(r["count"], 3);
        let total = f.doc.entity_count();
        // polyline → 线段
        run(&mut f, json!({"op":"draw.rect","from":[0,0],"to":[5,5],"as":"box"}));
        let r = run(&mut f, json!({"op":"edit.explode","targets":["box"]}));
        assert_eq!(r["count"], 4);
        assert_eq!(f.doc.entity_count(), total + 4);
        assert!(f.resolve("box").is_err());
        // 不支持的 explode
        let err = exec_op(&mut f, &json!({"op":"edit.explode","targets":["c"]})).unwrap_err();
        assert_eq!(err.code, E_UNSUPPORTED);
        // 矩形阵列 rows*cols==1 报错
        let err = exec_op(&mut f, &json!({"op":"edit.array","targets":["c"],"rows":1,"cols":1})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
    }

    #[test]
    fn block_define_insert_render_explode() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"a"}));
        run(&mut f, json!({"op":"draw.circle","center":[5,3],"radius":1,"as":"b"}));
        let r = run(&mut f, json!({"op":"block.define","name":"widget","targets":["a","b"],"base":[0,0]}));
        assert_eq!(r["entities"], 2);
        assert_eq!(f.doc.entity_count(), 0);
        assert!(f.resolve("a").is_err());
        let list = run(&mut f, json!({"op":"block.list"}));
        assert_eq!(list["count"], 1);
        assert_eq!(list["blocks"][0]["name"], "widget");
        let ins = run(&mut f, json!({"op":"block.insert","name":"widget","at":[100,0],"scale":2,"rotation":0,"as":"w1"}));
        assert_eq!(ins["type"], "block_ref");
        assert_eq!(ins["alias"], "w1");
        // tessellation 展开块参照
        let id = f.resolve("w1").unwrap();
        let ent = f.doc.get_entity(&id).unwrap();
        let polys = crate::render::tessellation::entity_polylines_in(&f.doc, ent);
        assert_eq!(polys.len(), 2);
        let first = &polys[0].0;
        assert!((first[0].x - 100.0).abs() < 1e-9, "first={:?}", first[0]);
        assert!((first[1].x - 120.0).abs() < 1e-9);
        let bbox = crate::render::tessellation::document_bbox(&f.doc).unwrap();
        assert!(bbox.0.x >= 99.0 && bbox.1.x <= 121.0, "bbox={:?}", bbox);
        // Frame 含块几何
        let frame = crate::render::frame::build_frame(&f.doc, &crate::render::frame::FrameOptions::new(800, 600));
        assert!(frame.counts().0 >= 2, "block geometry must appear in frame");
        // 未知块
        let err = exec_op(&mut f, &json!({"op":"block.insert","name":"ghost","at":[0,0]})).unwrap_err();
        assert_eq!(err.code, E_NOT_FOUND);
        // 展开块参照
        let r = run(&mut f, json!({"op":"block.explode","target":"w1"}));
        assert_eq!(r["count"], 2);
        assert!(f.resolve("w1").is_err());
        assert_eq!(f.doc.entity_count(), 2);
        // 展开后第一个实体平移到了 (100,0)
        let any_line_at_100 = f.doc.entities().values().any(|e| match e.geometry() {
            EntityGeometry::Line(l) => (l.start.x - 100.0).abs() < 1e-9 && (l.end.x - 120.0).abs() < 1e-9,
            _ => false,
        });
        assert!(any_line_at_100);
    }

    #[test]
    fn constraints_add_validate_and_solve() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.point","at":[0,0],"as":"p1"}));
        run(&mut f, json!({"op":"draw.point","at":[10,5],"as":"p2"}));
        // 类型校验失败
        let err = exec_op(&mut f, &json!({"op":"constraint.add","type":"coincident","entities":["p1","p2","p1"]})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        let err = exec_op(&mut f, &json!({"op":"constraint.add","type":"bogus","entities":["p1"]})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        // 水平约束 + 固定 p1
        let r = run(&mut f, json!({"op":"constraint.add","type":"horizontal","entities":["p1","p2"],"fix":["p1"]}));
        assert_eq!(r["index"], 0);
        let list = run(&mut f, json!({"op":"constraint.list"}));
        assert_eq!(list["count"], 1);
        let solved = run(&mut f, json!({"op":"constraint.solve"}));
        assert_eq!(solved["success"], true);
        let id2 = f.resolve("p2").unwrap();
        if let EntityGeometry::Point(p) = f.doc.get_entity(&id2).unwrap().geometry() {
            assert!(p.y.abs() < 1e-4, "p2 should be horizontal with p1, got {:?}", p);
            assert!((p.x - 10.0).abs() < 1e-3, "p2 x should not drift much, got {:?}", p);
        } else {
            panic!("point expected");
        }
        // 角度约束
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[10,1],"as":"l2"}));
        run(&mut f, json!({"op":"constraint.add","type":"angle","entities":["l1","l2"],"value":45,"fix":["l1"]}));
        let solved = run(&mut f, json!({"op":"constraint.solve","max_iterations":200}));
        assert_eq!(solved["success"], true);
        let l2 = line_of(&f, "l2");
        let ang = (l2.end.y - l2.start.y).atan2(l2.end.x - l2.start.x).to_degrees().abs();
        assert!((ang - 45.0).abs() < 0.5, "expected 45 deg, got {ang}");
        // remove
        let r = run(&mut f, json!({"op":"constraint.remove","index":0}));
        assert_eq!(r["count"], 1);
        let err = exec_op(&mut f, &json!({"op":"constraint.remove","index":9})).unwrap_err();
        assert_eq!(err.code, E_NOT_FOUND);
        // erase 清理约束
        run(&mut f, json!({"op":"edit.erase","targets":["l2"]}));
        let list = run(&mut f, json!({"op":"constraint.list"}));
        assert_eq!(list["count"], 0);
    }

    #[test]
    fn layers_lifecycle() {
        let mut f = new_file();
        let r = run(&mut f, json!({"op":"layer.add","name":"WALL","color":"#CC3333","line_weight":0.5,"line_type":"dashed"}));
        assert_eq!(r["name"], "WALL");
        let dup = exec_op(&mut f, &json!({"op":"layer.add","name":"WALL"})).unwrap_err();
        assert_eq!(dup.code, "E_BAD_ARG");
        let err = exec_op(&mut f, &json!({"op":"draw.line","from":[0,0],"to":[1,0],"layer":"NOPE"})).unwrap_err();
        assert_eq!(err.code, E_UNKNOWN_LAYER);
        assert!(err.hint.unwrap().contains("layer.add"));
        run(&mut f, json!({"op":"layer.current","name":"WALL"}));
        let d = run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[1,0],"as":"a"}));
        assert_eq!(d["layer"], "WALL");
        // 隐藏图层仍可写入颜色/可见性
        let s = run(&mut f, json!({"op":"layer.set","name":"WALL","locked":true}));
        assert_eq!(s["visibility"], "locked");
        // 删除有实体的图层（不带 move_to）报错
        let err = exec_op(&mut f, &json!({"op":"layer.del","name":"WALL"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        run(&mut f, json!({"op":"layer.add","name":"ARCH"}));
        let d = run(&mut f, json!({"op":"layer.del","name":"WALL","move_to":"ARCH"}));
        assert_eq!(d["moved"], 1);
        assert!(f.find_layer_by_name("WALL").is_none());
        // 当前图层被删 → 回退到其它图层
        let list = run(&mut f, json!({"op":"layer.list"}));
        assert!(list["current_layer"].is_string());
        let cur = list["current_layer"].as_str().unwrap();
        assert!(f.find_layer_by_name(cur).is_some());
        // 重命名
        run(&mut f, json!({"op":"layer.set","name":"ARCH","new_name":"STRUCT"}));
        assert!(f.find_layer_by_name("STRUCT").is_some());
        let id = f.resolve("a").unwrap();
        let layer_name = f.doc.get_layer(&f.doc.get_entity(&id).unwrap().layer_id).unwrap().name().to_string();
        assert_eq!(layer_name, "STRUCT");
        // erase 清理别名
        run(&mut f, json!({"op":"edit.erase","targets":["a"]}));
        assert!(f.resolve("a").is_err());
    }

    #[test]
    fn view_and_query_pick_snap() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.line","from":[0,0],"to":[100,0],"as":"l1"}));
        let v = run(&mut f, json!({"op":"view.extents"}));
        assert!(v["scale"].as_f64().unwrap() > 0.0);
        // from_window 按 800×600 适配：min(800/100, 600/50) = 8，中心 (50,25)
        let v = run(&mut f, json!({"op":"view.set","window":[0,0,100,50]}));
        assert!((v["scale"].as_f64().unwrap() - 8.0).abs() < 1e-6, "v={v}");
        assert_eq!(v["center"][0].as_f64().unwrap(), 50.0);
        assert_eq!(v["center"][1].as_f64().unwrap(), 25.0);
        let s = run(&mut f, json!({"op":"view.set","center":[50,0],"scale":4}));
        assert_eq!(s["center"][0].as_f64().unwrap(), 50.0);
        assert_eq!(s["center"][1].as_f64().unwrap(), 0.0);
        assert_eq!(s["scale"].as_f64().unwrap(), 4.0);
        let show = run(&mut f, json!({"op":"view.show"}));
        assert_eq!(show["scale"], 4.0);
        let err = exec_op(&mut f, &json!({"op":"view.set"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        // 通过 world→screen 反推：视口 1200×800、center (50,0)、scale 4 → 世界 (100,0) 在屏幕 (50+200, 400)
        // 用 extents 视图查询更容易：pick 点 (99,0)，tol 8 命中 l1
        let hit = run(&mut f, json!({"op":"query.pick","at":[99,0],"tol":8,"view":"extents"}));
        assert_eq!(hit["hit"], true, "hit={hit}");
        assert_eq!(hit["alias"], "l1");
        let miss = run(&mut f, json!({"op":"query.pick","at":[50,50],"tol":3,"view":"extents"}));
        assert_eq!(miss["hit"], false);
        let sn = run(&mut f, json!({"op":"query.snap","at":[99.5,0.5],"radius":20,"view":"extents"}));
        assert_eq!(sn["hit"], true, "snap={sn}");
        assert_eq!(sn["type"], "endpoint");
        assert!((sn["point"][0].as_f64().unwrap() - 100.0).abs() < 1e-6);
        assert!((sn["point"][1].as_f64().unwrap()).abs() < 1e-6);
        assert_eq!(sn["alias"], "l1");
        let bb = run(&mut f, json!({"op":"query.bbox"}));
        assert!((bb["width"].as_f64().unwrap() - 100.0).abs() < 1e-6);
        // 空文档 bbox → E_EMPTY
        let mut empty = new_file();
        let err = exec_op(&mut empty, &json!({"op":"query.bbox"})).unwrap_err();
        assert_eq!(err.code, crate::app::E_EMPTY);
    }

    #[test]
    fn misc_draw_ops() {
        let mut f = new_file();
        run(&mut f, json!({"op":"draw.polyline","points":"0,0 10,0 10,10","as":"pl"}));
        run(&mut f, json!({"op":"draw.polygon","center":[0,0],"radius":10,"sides":6,"as":"hex"}));
        run(&mut f, json!({"op":"draw.arc","center":[0,0],"radius":5,"start":0,"end":90,"as":"arc1"}));
        run(&mut f, json!({"op":"draw.arc","p1":[10,0],"p2":[0,10],"p3":[-10,0],"as":"arc2"}));
        run(&mut f, json!({"op":"draw.ellipse","center":[0,0],"rx":4,"ry":8,"as":"el"}));
        run(&mut f, json!({"op":"draw.text","at":[0,0],"text":"客厅","height":5,"align":"center","bold":true,"as":"t"}));
        run(&mut f, json!({"op":"draw.spline","points":[[0,0],[10,10],[20,0],[30,10]],"as":"sp"}));
        run(&mut f, json!({"op":"draw.solid","points":[[0,0],[10,0],[10,10],[0,10]]}));
        run(&mut f, json!({"op":"draw.hatch","boundary":[[0,0],[20,0],[20,10]],"pattern":"ANSI31","scale":2,"angle":45}));
        run(&mut f, json!({"op":"draw.hatch","boundary":"0,0 5,0 5,5 0,5","color":"#00FF00"}));
        run(&mut f, json!({"op":"draw.dim_linear","p1":[0,0],"p2":[100,0],"as":"dim1"}));
        run(&mut f, json!({"op":"draw.dim_aligned","p1":[0,0],"p2":[30,40],"at":[0,60],"as":"dim2"}));
        run(&mut f, json!({"op":"draw.dim_radial","center":[0,0],"point":[10,0],"as":"dimr"}));
        run(&mut f, json!({"op":"draw.dim_diameter","center":[0,0],"radius":10,"as":"dimd"}));
        run(&mut f, json!({"op":"draw.dim_angular","vertex":[0,0],"p1":[10,0],"p2":[0,10],"as":"dima"}));
        let led = run(&mut f, json!({"op":"draw.leader","points":"40,40 55,55 70,55","text":"C30","as":"ld"}));
        assert_eq!(led["aliases"].as_array().unwrap().len(), 2);
        let all = run(&mut f, json!({"op":"query.list"}));
        let n = all["count"].as_u64().unwrap();
        assert_eq!(n, 18, "expected 15 draws + leader(polyline+arrow+text) = 18 entities");
        assert!(led["arrow_id"].is_string(), "leader returns arrow_id: {led}");

        // 三点弧：p2 在 p1→p3 逆时针路径上（10,0 → 0,10 → -10,0）→ CCW
        let id = f.resolve("arc2").unwrap();
        if let EntityGeometry::Arc(a) = f.doc.get_entity(&id).unwrap().geometry() {
            assert!(a.is_counter_clockwise, "arc2 should be CCW");
            assert!((a.radius - 10.0).abs() < 1e-6);
            assert!(a.center.x.abs() < 1e-6 && a.center.y.abs() < 1e-6);
        } else {
            panic!("arc expected");
        }
        // 椭圆 rx<ry 归一：semi_major=8, rotation=90°, semi_minor=4
        let id = f.resolve("el").unwrap();
        if let EntityGeometry::Ellipse(el) = f.doc.get_entity(&id).unwrap().geometry() {
            assert!((el.semi_major - 8.0).abs() < 1e-9);
            assert!((el.semi_minor - 4.0).abs() < 1e-9);
            assert!((el.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        } else {
            panic!("ellipse expected");
        }
        // hatch 非 SOLID 时 solid_fill=false
        let hatches: Vec<&Entity> = f.doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Hatch { .. })).collect();
        assert_eq!(hatches.len(), 2);
        assert!(hatches.iter().any(|e| matches!(e.geometry(), EntityGeometry::Hatch { solid_fill: false, .. })));
        assert!(hatches.iter().any(|e| matches!(e.geometry(), EntityGeometry::Hatch { solid_fill: true, .. })));
        // 文本属性
        let id = f.resolve("t").unwrap();
        if let EntityGeometry::Text { content, height, style, .. } = f.doc.get_entity(&id).unwrap().geometry() {
            assert_eq!(content, "客厅");
            assert!((*height - 5.0).abs() < 1e-9);
            assert!(style.bold);
            assert_eq!(style.alignment, TextAlignment::Center);
        } else {
            panic!("text expected");
        }
        // solid 默认灰色/指定色（另有 leader 箭头 1 个 Solid）
        let solids: Vec<&Entity> = f.doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Solid { .. })).collect();
        assert_eq!(solids.len(), 2);
        // 错误分支
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.polygon","center":[0,0],"radius":5,"sides":2})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.spline","points":[[0,0],[1,1]]})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.text","at":[0,0],"text":"x","align":"bogus"})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.arc","center":[0,0],"radius":5,"start":30,"end":30})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.hatch","boundary":[[0,0],[1,0]]})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.dim_radial","center":[0,0]})).unwrap_err().code, "E_BAD_ARG");
    }

    fn dim_fields(f: &DrawingFile, alias: &str) -> (f64, String, f64) {
        let id = f.resolve(alias).unwrap();
        match f.doc.get_entity(&id).unwrap().geometry() {
            EntityGeometry::Dimension { measurement, text, text_height, .. } => (*measurement, text.clone(), *text_height),
            other => panic!("expected dimension, got {other:?}"),
        }
    }

    fn point_seg_dist(p: Point, a: Point, b: Point) -> f64 {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-18 {
            return p.distance_to(&a);
        }
        let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
        let q = Point::new2d(a.x + t * dx, a.y + t * dy);
        p.distance_to(&q)
    }

    #[test]
    fn hatch_holes_dim_chain_text_override_and_leader_arrow() {
        let mut f = new_file();
        // 实心填充挖孔：外框 100×60，孔洞 40×20
        run(&mut f, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],
            "holes":[[[30,20],[70,20],[70,40],[30,40]]],"color":"#336699","as":"h_solid"}));
        // 图案填充挖孔：孔洞用点串给出
        run(&mut f, json!({"op":"draw.hatch","boundary":[[0,0],[100,0],[100,60],[0,60]],
            "holes":["30,20 70,20 70,40 30,40"],"pattern":"ANSI31","scale":2,"as":"h_pat"}));

        let sid = f.resolve("h_solid").unwrap();
        let solid = f.doc.get_entity(&sid).unwrap();
        if let EntityGeometry::Hatch { boundary_paths, .. } = solid.geometry() {
            assert_eq!(boundary_paths.len(), 2, "outer + 1 hole");
            assert!(matches!(boundary_paths[1].boundary_type, BoundaryType::Hole));
            assert!(!boundary_paths[1].is_outer);
        } else {
            panic!("hatch expected");
        }
        // 实心填充合并成单个多环 Fill（rings[0] 外框 + rings[1] 孔洞）
        let fills = crate::render::tessellation::geometry_fill_rings(solid.geometry());
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].0.len(), 2);
        assert_eq!(fills[0].1, Some((0x33, 0x66, 0x99)));
        // 图案填充裁剪时排除孔洞：孔洞中心附近不应有图案线
        let pid = f.resolve("h_pat").unwrap();
        let pat = f.doc.get_entity(&pid).unwrap();
        let lines = crate::render::tessellation::entity_hatch_patterns_in(&f.doc, pat);
        assert!(!lines.is_empty());
        let center = Point::new2d(50.0, 30.0);
        for (pts, _) in &lines {
            for w in pts.windows(2) {
                let d = point_seg_dist(center, w[0], w[1]);
                assert!(d > 1.0, "pattern line enters hatch hole, distance {d}");
            }
        }
        // 孔洞参数校验
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.hatch","boundary":[[0,0],[10,0],[10,10]],
            "holes":[[[1,1],[2,2]]]})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.hatch","boundary":[[0,0],[10,0],[10,10]],
            "holes":"nope"})).unwrap_err().code, "E_BAD_ARG");

        // 连续标注：水平尺寸链（偏移 -40 → 尺寸线在下方）
        let chain = run(&mut f, json!({"op":"draw.dim_chain",
            "points":[[0,0],[560,0],[912,0],[1320,0]],"offset":-40,"text_height":12,"as":"chain_should_ignore"}));
        assert_eq!(chain["type"], "dim_chain");
        assert_eq!(chain["count"], 3);
        assert!((chain["offset"].as_f64().unwrap() + 40.0).abs() < 1e-9);
        let aliases: Vec<String> = chain["aliases"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(aliases.len(), 3);
        for (alias, expect) in aliases.iter().zip([560.0, 352.0, 408.0]) {
            let (m, text, h) = dim_fields(&f, alias);
            assert!((m - expect).abs() < 1e-6, "measurement {m} != {expect}");
            assert_eq!(text, format!("{expect}"));
            assert!((h - 12.0).abs() < 1e-9);
        }
        // 连续标注：at 决定偏移 + prefix/suffix 生效（竖直方向的链）
        let chain_v = run(&mut f, json!({"op":"draw.dim_chain",
            "points":[[0,0],[0,470],[0,732],[0,960]],"at":[-30,0],"text_height":10,"prefix":"L=","suffix":" mm"}));
        assert_eq!(chain_v["count"], 3);
        assert!((chain_v["offset"].as_f64().unwrap() - 30.0).abs() < 1e-9);
        let valias: Vec<String> = chain_v["aliases"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let (m0, t0, _) = dim_fields(&f, &valias[0]);
        assert!((m0 - 470.0).abs() < 1e-6);
        assert_eq!(t0, "L=470 mm");
        let (m2, t2, _) = dim_fields(&f, &valias[2]);
        assert!((m2 - 228.0).abs() < 1e-6, "m2={m2}");
        assert_eq!(t2, "L=228 mm");
        // 默认偏移 = 总跨度 15%
        let chain_default = run(&mut f, json!({"op":"draw.dim_chain","points":[[0,0],[100,0],[200,0]],"text_height":5}));
        assert!((chain_default["offset"].as_f64().unwrap() - 30.0).abs() < 1e-9);
        // 错误分支
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.dim_chain","points":[[0,0]]})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.dim_chain","points":[[0,0],[0,0]]})).unwrap_err().code, "E_BAD_ARG");
        assert_eq!(exec_op(&mut f, &json!({"op":"draw.dim_chain","points":[[0,0],[10,0],[10,0]]})).unwrap_err().code, "E_BAD_ARG");

        // 标注文字覆写：text 完整替换；prefix/suffix 追加在自动文字（含 R/Ø）前后
        run(&mut f, json!({"op":"draw.dim_linear","p1":[0,500],"p2":[80,500],"text":"6X Ø18","as":"d_ov"}));
        assert_eq!(dim_fields(&f, "d_ov").1, "6X Ø18");
        run(&mut f, json!({"op":"draw.dim_linear","p1":[0,600],"p2":[90,600],"prefix":"≈","suffix":" mm","as":"d_ps"}));
        assert_eq!(dim_fields(&f, "d_ps").1, "≈90 mm");
        run(&mut f, json!({"op":"draw.dim_radial","center":[300,500],"point":[320,500],"radius":20,"prefix":"6X ","suffix":" 通孔","as":"d_r"}));
        assert_eq!(dim_fields(&f, "d_r").1, "6X R20 通孔");
        run(&mut f, json!({"op":"draw.dim_angular","vertex":[0,700],"p1":[10,700],"p2":[10,710],"text":"直角","as":"d_a"}));
        assert_eq!(dim_fields(&f, "d_a").1, "直角");

        // 引线箭头：实心三角形，尖端位于引线起点、颜色取自图层
        run(&mut f, json!({"op":"layer.add","name":"NOTE","color":"#b45309"}));
        let ld = run(&mut f, json!({"op":"draw.leader","points":[[50,50],[70,70],[100,70]],"text":"C30","height":8,"layer":"NOTE","as":"ld1"}));
        let aid = ld["arrow_id"].as_str().expect("arrow_id");
        let arrow = f.doc.entities().values().find(|e| e.id.to_string() == aid).expect("arrow entity");
        match arrow.geometry() {
            EntityGeometry::Solid { points, color } => {
                assert_eq!(*color, (0xb4, 0x53, 0x09));
                assert!((points[0].x - 50.0).abs() < 1e-9 && (points[0].y - 50.0).abs() < 1e-9, "tip at start point");
                // 箭头长度 ≈ 0.95×8 = 7.6，沿首段 45° 方向
                let len = points[0].distance_to(&points[1]);
                assert!(len > 0.0 && len < 10.0, "arrow span {len}");
            }
            other => panic!("arrow should be Solid, got {other:?}"),
        }
        assert_eq!(arrow.layer_id, f.resolve_layer("NOTE").unwrap());
    }

    #[test]
    fn doc_set_and_units() {
        let mut f = new_file();
        let r = run(&mut f, json!({"op":"doc.set","name":"平面图","units":"cm"}));
        assert_eq!(r["name"], "平面图");
        assert_eq!(r["units"], "cm");
        assert_eq!(f.doc.units(), Units::Centimeters);
        let err = exec_op(&mut f, &json!({"op":"doc.set","units":"lightyear"})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
    }

    #[test]
    fn exec_single_rollback_keeps_undo_clean() {
        let mut f = new_file();
        let _ = exec_single(&mut f, &json!({"op":"draw.circle","center":[0,0],"radius":5,"as":"ok"})).unwrap();
        let err = exec_single(&mut f, &json!({"op":"draw.polygon","center":[0,0],"radius":5,"sides":2})).unwrap_err();
        assert_eq!(err.code, "E_BAD_ARG");
        assert_eq!(f.doc.entity_count(), 1);
        assert_eq!(f.cli.undo.len(), 1);
        assert!(f.resolve("ok").is_ok());
        // undo 掉唯一成功的 op
        assert_eq!(f.undo(1), 1);
        assert_eq!(f.doc.entity_count(), 0);
    }
}