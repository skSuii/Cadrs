//! 应用层约束（`constraint.add` / `constraint.solve` / `constraint.remove`）的集成测试：
//! 通过 op 引擎建立约束并求解，再从文档几何验证求解结果满足几何关系。

use cadrs::app::{exec_single, AppError, DrawingFile};
use cadrs::data_structure::{EntityGeometry, Units};
use serde_json::{json, Value};

fn doc() -> DrawingFile {
    DrawingFile::new("constraint-test".to_string(), Units::Millimeters)
}

fn op(f: &mut DrawingFile, v: Value) -> Value {
    exec_single(f, &v).unwrap_or_else(|e| panic!("op 失败 {v}: {e}"))
}

fn add(f: &mut DrawingFile, kind: &str, entities: &[&str], value: Option<f64>, fix: &[&str]) {
    let mut v = json!({"op": "constraint.add", "type": kind, "entities": entities});
    if let Some(val) = value {
        v["value"] = json!(val);
    }
    if !fix.is_empty() {
        v["fix"] = json!(fix);
    }
    op(f, v);
}

fn solve(f: &mut DrawingFile) -> Value {
    let r = op(f, json!({"op": "constraint.solve", "max_iterations": 300}));
    assert_eq!(r["success"], true, "求解失败: {r}");
    r
}

fn point_of(f: &DrawingFile, alias: &str) -> (f64, f64) {
    let id = f.resolve(alias).unwrap();
    match f.doc.get_entity(&id).unwrap().geometry() {
        EntityGeometry::Point(p) => (p.x, p.y),
        other => panic!("{alias} 不是点: {other:?}"),
    }
}

fn line_of(f: &DrawingFile, alias: &str) -> ((f64, f64), (f64, f64)) {
    let id = f.resolve(alias).unwrap();
    match f.doc.get_entity(&id).unwrap().geometry() {
        EntityGeometry::Line(l) => ((l.start.x, l.start.y), (l.end.x, l.end.y)),
        other => panic!("{alias} 不是直线: {other:?}"),
    }
}

fn circle_of(f: &DrawingFile, alias: &str) -> ((f64, f64), f64) {
    let id = f.resolve(alias).unwrap();
    match f.doc.get_entity(&id).unwrap().geometry() {
        EntityGeometry::Circle(c) => ((c.center.x, c.center.y), c.radius),
        other => panic!("{alias} 不是圆: {other:?}"),
    }
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn len(l: ((f64, f64), (f64, f64))) -> f64 {
    dist(l.0, l.1)
}

fn cross(u: (f64, f64), v: (f64, f64)) -> f64 {
    u.0 * v.1 - u.1 * v.0
}

fn dir(l: ((f64, f64), (f64, f64))) -> (f64, f64) {
    (l.1 .0 - l.0 .0, l.1 .1 - l.0 .1)
}

// ============================================================================

#[test]
fn coincident_points_meet() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.point","at":[0,0],"as":"p1"}));
    op(&mut d, json!({"op":"draw.point","at":[3,4],"as":"p2"}));
    add(&mut d, "coincident", &["p1", "p2"], None, &["p1"]);
    let r = solve(&mut d);
    assert_eq!(r["success"], true);
    assert!(r["iterations"].as_u64().unwrap() >= 1);
    assert!(r["residual_error"].as_f64().unwrap() < 1e-5, "残差应接近 0: {r}");
    let (a, b) = (point_of(&d, "p1"), point_of(&d, "p2"));
    assert!(dist(a, b) < 1e-5, "重合约束后两点应重合: {a:?} vs {b:?}");
    // p1 被 fix，不应移动
    assert!(dist(a, (0.0, 0.0)) < 1e-9, "fix 的实体保持不动: {a:?}");
}

#[test]
fn horizontal_and_vertical_lines() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,5],"as":"h"}));
    op(&mut d, json!({"op":"draw.line","from":[2,0],"to":[7,10],"as":"v"}));
    // 单实体约束（只旋转直线）不需要 fix；全部实体都 fix 时没有可动实体可改
    add(&mut d, "horizontal", &["h"], None, &[]);
    add(&mut d, "vertical", &["v"], None, &[]);
    solve(&mut d);
    let lh = line_of(&d, "h");
    let lv = line_of(&d, "v");
    assert!((lh.0 .1 - lh.1 .1).abs() < 1e-5, "水平线两端 y 相等: {lh:?}");
    assert!((lv.0 .0 - lv.1 .0).abs() < 1e-5, "竖直线两端 x 相等: {lv:?}");
    // 求解器可自由移动端点，只要求最终水平（y 相等）且仍是一条非退化线段
    assert!((lh.1 .0 - lh.0 .0).abs() > 1.0, "水平线仍有长度: {lh:?}");
}

#[test]
fn parallel_and_perpendicular_lines() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"base"}));
    op(&mut d, json!({"op":"draw.line","from":[0,5],"to":[8,9],"as":"par"}));
    op(&mut d, json!({"op":"draw.line","from":[0,9],"to":[8,7],"as":"perp"}));
    add(&mut d, "parallel", &["base", "par"], None, &["base"]);
    add(&mut d, "perpendicular", &["base", "perp"], None, &["base"]);
    solve(&mut d);

    let lb = line_of(&d, "base");
    let lp = line_of(&d, "par");
    let lq = line_of(&d, "perp");
    let ub = dir(lb);
    let up = dir(lp);
    let uq = dir(lq);
    let sin_par = cross(ub, up).abs() / (len(lb) * len(lp));
    assert!(sin_par < 1e-4, "平行线叉积应≈0: sin={sin_par}");
    let dot = ub.0 * uq.0 + ub.1 * uq.1;
    let cos_perp = dot.abs() / (len(lb) * len(lq));
    assert!(cos_perp < 1e-4, "垂直线点积应≈0: cos={cos_perp}");
}

#[test]
fn concentric_and_equal_radius_circles() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.circle","center":[0,0],"radius":5,"as":"c1"}));
    op(&mut d, json!({"op":"draw.circle","center":[10,3],"radius":8,"as":"c2"}));
    add(&mut d, "concentric", &["c1", "c2"], None, &["c1"]);
    add(&mut d, "equal-radius", &["c1", "c2"], None, &["c1"]);
    solve(&mut d);
    let (p1, r1) = circle_of(&d, "c1");
    let (p2, r2) = circle_of(&d, "c2");
    assert!(dist(p1, p2) < 1e-5, "同心: {p1:?} vs {p2:?}");
    assert!((r1 - r2).abs() < 1e-5, "等半径: {r1} vs {r2}");
    assert!((r1 - 5.0).abs() < 1e-9, "被 fix 的 c1 半径不变");
}

#[test]
fn midpoint_and_point_on_line() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
    op(&mut d, json!({"op":"draw.point","at":[2,7],"as":"p1"}));
    add(&mut d, "midpoint", &["p1", "l1"], None, &["l1"]);
    solve(&mut d);
    let l = line_of(&d, "l1");
    let p = point_of(&d, "p1");
    let mid = ((l.0 .0 + l.1 .0) / 2.0, (l.0 .1 + l.1 .1) / 2.0);
    assert!(dist(p, mid) < 1e-4, "点应位于直线中点: p={p:?} mid={mid:?}");

    // point-on-line：点落到直线所在直线上
    let mut d2 = doc();
    op(&mut d2, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
    op(&mut d2, json!({"op":"draw.point","at":[4,6],"as":"p1"}));
    add(&mut d2, "point-on-line", &["p1", "l1"], None, &["l1"]);
    solve(&mut d2);
    let p2 = point_of(&d2, "p1");
    assert!(p2.1.abs() < 1e-4, "点应落在线所在直线上（y≈0）: {p2:?}");
}

#[test]
fn equal_length_and_angle_constraints() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"a"}));
    op(&mut d, json!({"op":"draw.line","from":[0,5],"to":[20,5],"as":"b"}));
    add(&mut d, "equal-length", &["a", "b"], None, &["a"]);
    solve(&mut d);
    let la = line_of(&d, "a");
    let lb = line_of(&d, "b");
    assert!((len(la) - len(lb)).abs() < 1e-3, "等长约束后长度相等: {} vs {}", len(la), len(lb));
    assert!((len(la) - 10.0).abs() < 1e-6, "被 fix 的 a 长度不变");

    // 角度约束：两线夹角 45°
    let mut d2 = doc();
    op(&mut d2, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"ax"}));
    op(&mut d2, json!({"op":"draw.line","from":[0,0],"to":[5,1],"as":"bx"}));
    add(&mut d2, "angle", &["ax", "bx"], Some(45.0), &["ax"]);
    solve(&mut d2);
    let ux = dir(line_of(&d2, "ax"));
    let vx = dir(line_of(&d2, "bx"));
    let cos = (ux.0 * vx.0 + ux.1 * vx.1).abs() / (ux.0.hypot(ux.1) * vx.0.hypot(vx.1));
    let deg = cos.clamp(-1.0, 1.0).acos().to_degrees();
    assert!((deg - 45.0).abs() < 0.2, "夹角应≈45°: {deg}");
}

#[test]
fn unknown_kinds_shapes_and_dangling_references_are_bad_arg() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,0],"as":"l1"}));
    op(&mut d, json!({"op":"draw.circle","center":[0,0],"radius":5,"as":"c1"}));

    let e = exec_single(&mut d, &json!({"op":"constraint.add","type":"telepathy","entities":["l1"]})).unwrap_err();
    assert_eq!(e.code, "E_BAD_ARG");
    let e = exec_single(&mut d, &json!({"op":"constraint.add","type":"coincident","entities":["l1","c1"]})).unwrap_err();
    assert_eq!(e.code, "E_BAD_ARG");
    let e = exec_single(&mut d, &json!({"op":"constraint.add","type":"parallel","entities":["l1"]})).unwrap_err();
    assert_eq!(e.code, "E_BAD_ARG");
    let e = exec_single(&mut d, &json!({"op":"constraint.add","type":"angle","entities":["l1","l1"]})).unwrap_err();
    assert_eq!(e.code, "E_BAD_ARG", "angle 缺少 value 应报参数错误");
    let e = exec_single(&mut d, &json!({"op":"constraint.add","type":"horizontal","entities":["ghost"]})).unwrap_err();
    assert_eq!(e.code, "E_NOT_FOUND");
    let _: &AppError = &e;

    // 下划线写法归一为连字符
    let r = op(&mut d, json!({"op":"constraint.add","type":"equal_length","entities":["l1","l1"]}));
    assert_eq!(r["constraint"]["type"], "equal-length");
    assert_eq!(r["count"], 1);

    // 求解空约束 / 移除越界
    op(&mut d, json!({"op":"constraint.remove","index":0}));
    let none = op(&mut d, json!({"op":"constraint.solve"}));
    assert_eq!(none["success"], true);
    assert_eq!(none["iterations"], 0);
    let oob = exec_single(&mut d, &json!({"op":"constraint.remove","index":3})).unwrap_err();
    assert_eq!(oob.code, "E_NOT_FOUND");
}

#[test]
fn solve_without_constraints_and_constraints_survive_document_listing() {
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[10,2],"as":"l1"}));
    add(&mut d, "horizontal", &["l1"], None, &[]);
    let listed = op(&mut d, json!({"op":"constraint.list"}));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["constraints"][0]["type"], "horizontal");
    assert_eq!(listed["constraints"][0]["entities"][0], "l1");
    let r = solve(&mut d);
    assert_eq!(r["success"], true);
    assert_eq!(r["updated"][0], "l1");
    let l = line_of(&d, "l1");
    assert!((l.0 .1 - l.1 .1).abs() < 1e-4, "求解后水平: {l:?}");
}
#[test]
fn singular_start_configurations_still_converge() {
    // 垂直约束从“两线平行”出发：点积残差在此处是驻点（±1，梯度为 0），必须仍能收敛。
    let mut d = doc();
    op(&mut d, json!({"op":"draw.line","from":[0,0],"to":[100,0],"as":"base"}));
    op(&mut d, json!({"op":"draw.line","from":[0,40],"to":[70,40],"as":"cap"}));
    add(&mut d, "perpendicular", &["base","cap"], None, &["base"]);
    solve(&mut d);
    let (b0, b1) = line_of(&d, "base");
    let (c0, c1) = line_of(&d, "cap");
    let v1 = (b1.0 - b0.0, b1.1 - b0.1);
    let v2 = (c1.0 - c0.0, c1.1 - c0.1);
    let n1 = (v1.0 * v1.0 + v1.1 * v1.1).sqrt();
    let n2 = (v2.0 * v2.0 + v2.1 * v2.1).sqrt();
    assert!((v1.0 * v2.0 + v1.1 * v2.1).abs() / (n1 * n2) < 1e-4, "应垂直: {v1:?} vs {v2:?}");

    // 平行约束从“两线垂直”出发：叉积残差在此处是驻点（±1，梯度为 0），必须仍能收敛。
    let mut d2 = doc();
    op(&mut d2, json!({"op":"draw.line","from":[0,0],"to":[100,0],"as":"base"}));
    op(&mut d2, json!({"op":"draw.line","from":[20,0],"to":[20,60],"as":"post"}));
    add(&mut d2, "parallel", &["base","post"], None, &["base"]);
    solve(&mut d2);
    let (b0, b1) = line_of(&d2, "base");
    let (c0, c1) = line_of(&d2, "post");
    let v1 = (b1.0 - b0.0, b1.1 - b0.1);
    let v2 = (c1.0 - c0.0, c1.1 - c0.1);
    let n1 = (v1.0 * v1.0 + v1.1 * v1.1).sqrt();
    let n2 = (v2.0 * v2.0 + v2.1 * v2.1).sqrt();
    assert!((v1.0 * v2.1 - v1.1 * v2.0).abs() / (n1 * n2) < 1e-4, "应平行: {v1:?} vs {v2:?}");
}
