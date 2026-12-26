//! 建筑制图标注符号 op 与 `query.text_size` 的库级集成测试：
//! `draw.grid_bubble` / `draw.level_mark` / `draw.north_arrow` / `draw.scale_bar` /
//! `draw.index_symbol` / `draw.revision_cloud` / `query.text_size`。

use cadrs::app::{exec_op, exec_single, text_size_report, DrawingFile};
use cadrs::data_structure::{EntityGeometry, Units};
use cadrs::geometry::Point;
use serde_json::{json, Value};

fn doc_with_layers() -> DrawingFile {
    let mut f = DrawingFile::new("arch-test".to_string(), Units::Millimeters);
    exec_single(&mut f, &json!({"op":"layer.add","name":"NOTE","color":"#111827"})).unwrap();
    exec_single(&mut f, &json!({"op":"layer.add","name":"AXIS","color":"#1d4ed8"})).unwrap();
    exec_single(&mut f, &json!({"op":"layer.current","name":"NOTE"})).unwrap();
    f
}

fn op(f: &mut DrawingFile, v: Value) -> Value {
    exec_single(f, &v).unwrap_or_else(|e| panic!("op 失败 {v}: {e}"))
}

fn count(f: &DrawingFile) -> usize {
    f.doc.entities().values().count()
}

fn texts(f: &DrawingFile) -> Vec<(String, f64)> {
    f.doc
        .entities()
        .values()
        .filter_map(|e| match e.geometry() {
            EntityGeometry::Text { content, height, .. } => Some((content.clone(), *height)),
            _ => None,
        })
        .collect()
}

#[test]
fn grid_bubble_draws_circle_label_and_optional_tail() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.grid_bubble","at":[40,400],"label":"1","tail":60,"direction":[0,-1],"layer":"AXIS","as":"ax1"}));
    assert_eq!(r["type"], "grid_bubble");
    assert_eq!(r["label"], "1");
    assert_eq!(r["radius"], 5.2, "默认半径 5.2");
    assert_eq!(r["aliases"][0], "ax1", "别名赋给圆");
    assert_eq!(r["tail_end"], json!([40.0, 334.8]), "尾段从圆周 (400-5.2) 向下延伸 60");
    assert_eq!(count(&f), 3, "圆 + 文字 + 轴线尾段");
    let t = texts(&f);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].0, "1");
    // 只给 height：radius = 1.15 × height
    let r2 = op(&mut f, json!({"op":"draw.grid_bubble","center":[80,400],"label":"A","height":4,"layer":"AXIS"}));
    assert!((r2["radius"].as_f64().unwrap() - 4.6).abs() < 1e-9);
    assert_eq!(r2["tail_end"], Value::Null, "未给 tail 不画轴线");
    // 缺少 label 报错
    assert!(exec_single(&mut f, &json!({"op":"draw.grid_bubble","at":[0,0]})).is_err());
    // 别名 axis_bubble 可用
    let r3 = op(&mut f, json!({"op":"draw.axis_bubble","at":[0,0],"label":"B"}));
    assert_eq!(r3["type"], "grid_bubble");
}

#[test]
fn level_mark_builds_triangle_shelf_and_value_text() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.level_mark","at":[200,200],"value":"±0.000","height":4,"layer":"NOTE","as":"lv1"}));
    assert_eq!(r["type"], "level_mark");
    assert_eq!(r["value"], "±0.000");
    assert_eq!(r["side"], "right");
    assert_eq!(r["top"], json!([200.0, 204.0]), "顶边在顶点上方 height");
    assert_eq!(count(&f), 3, "倒三角 + 水平线 + 文字");
    assert!(texts(&f).iter().any(|(s, h)| s == "±0.000" && (*h - 4.0).abs() < 1e-9));
    // 数值自动去尾
    let r2 = op(&mut f, json!({"op":"draw.level_mark","at":[200,230],"value":12.6,"side":"left"}));
    assert_eq!(r2["value"], "12.6");
    assert_eq!(r2["side"], "left");
    assert!(texts(&f).iter().any(|(s, _)| s == "12.6"));
    // shelf_length 可覆写
    let r3 = op(&mut f, json!({"op":"draw.elevation_mark","at":[0,0],"text":"3.500","height":5,"shelf_length":40,"side":"left"}));
    assert_eq!(r3["side"], "left");
    assert_eq!(r3["value"], "3.500");
    // 非法 side
    assert!(exec_single(&mut f, &json!({"op":"draw.level_mark","at":[0,0],"value":"0","side":"up"})).is_err());
    // 非法 height
    assert!(exec_single(&mut f, &json!({"op":"draw.level_mark","at":[0,0],"value":"0","height":0})).is_err());
}

#[test]
fn north_arrow_has_circle_pointer_solid_and_label() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.north_arrow","at":[900,900],"radius":14,"layer":"NOTE","as":"n1"}));
    assert_eq!(r["type"], "north_arrow");
    assert_eq!(r["label"], "N");
    assert_eq!(count(&f), 4, "外圆 + 实心左半 + 描边右半 + N");
    let mut solids = 0;
    for e in f.doc.entities().values() {
        if let EntityGeometry::Solid { points, .. } = e.geometry() {
            solids += 1;
            assert!((3..=4).contains(&points.len()), "实心箭头应为三角形或四边形");
            let apex = points.iter().min_by(|a, b| b.y.partial_cmp(&a.y).unwrap()).unwrap();
            assert!(apex.distance_to(&Point::new2d(900.0, 900.0 + 14.0 * 0.86)) < 1e-9, "箭头尖端朝正北");
        }
    }
    assert_eq!(solids, 1);
    // 文字在圆外上方
    let n = texts(&f).into_iter().find(|(s, _)| s == "N").expect("应有 N 字母");
    assert!((n.1 - 14.0 * 0.62).abs() < 1e-9);
    // 旋转 90°（逆时针为正）：尖端朝西
    let mut f2 = doc_with_layers();
    op(&mut f2, json!({"op":"draw.north_arrow","at":[0,0],"radius":10,"angle":90}));
    let mut apex_ok = false;
    for e in f2.doc.entities().values() {
        if let EntityGeometry::Solid { points, .. } = e.geometry() {
            let apex = points.iter().min_by(|a, b| a.x.partial_cmp(&b.x).unwrap()).unwrap();
            apex_ok = apex.distance_to(&Point::new2d(-10.0 * 0.86, 0.0)) < 1e-9;
        }
    }
    assert!(apex_ok, "逆时针旋转 90° 后尖端应在西侧");
    assert!(exec_single(&mut f, &json!({"op":"draw.north_arrow","at":[0,0],"radius":-1})).is_err());
}

#[test]
fn scale_bar_draws_segments_and_labels() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.scale_bar","at":[700,60],"segment":20,"count":4,"step":10,"labels":"0,10,20,30,40 m","layer":"NOTE","as":"sb"}));
    assert_eq!(r["type"], "scale_bar");
    assert_eq!(r["count"], 4);
    assert_eq!(r["labels"], json!(["0","10","20","30","40 m"]), "逗号分隔，保留标签内空格");
    assert_eq!(r["aliases"][0], "sb");
    // 外框(1 多段线) + 2 个实心分段 + 5 个文字 = 8 实体
    assert_eq!(count(&f), 8);
    let t: Vec<String> = texts(&f).into_iter().map(|(s, _)| s).collect();
    for lbl in ["0", "10", "20", "30", "40 m"] {
        assert!(t.iter().any(|x| x == lbl), "缺少刻度 {lbl}");
    }
    // step 自动编号
    let mut f2 = doc_with_layers();
    let r2 = op(&mut f2, json!({"op":"draw.scale_bar","at":[0,0],"segment":10,"count":2,"step":5}));
    assert_eq!(r2["labels"], json!(["0", "5", "10"]));
    // 非法：数量不符 / count 非整数 / segment<=0
    assert!(exec_single(&mut f, &json!({"op":"draw.scale_bar","at":[0,0],"segment":10,"count":2,"labels":"0,1"})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.scale_bar","at":[0,0],"segment":10,"count":2.5})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.scale_bar","at":[0,0],"segment":0})).is_err());
}

#[test]
fn index_symbol_splits_circle_and_attaches_leader() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.index_symbol","at":[760,300],"top":"A","bottom":"JS-04","height":4,"points":[[700,330],[740,305]],"layer":"NOTE","as":"ix"}));
    assert_eq!(r["type"], "index_symbol");
    assert_eq!(r["top"], "A");
    assert_eq!(r["bottom"], "JS-04");
    assert_eq!(r["radius"], 4.8, "默认半径 1.2 × height");
    assert_eq!(r["aliases"][0], "ix");
    // 圆 + 分隔线 + 上下文字 + 引线折线 + 箭头实心 = 6 实体
    assert_eq!(count(&f), 6);
    let mut has_circle = false;
    let mut has_leader = false;
    for e in f.doc.entities().values() {
        match e.geometry() {
            EntityGeometry::Circle(c) => {
                has_circle = true;
                assert!((c.center.distance_to(&Point::new2d(760.0, 300.0)) - 0.0).abs() < 1e-9);
                assert!((c.radius - 4.8).abs() < 1e-9);
            }
            EntityGeometry::Polyline(p) => {
                // 引线末点吸附圆周：到圆心距离 = 半径
                let last = p.vertices.last().unwrap();
                if p.vertices.len() >= 2 && p.vertices.len() <= 3 && (((last.x - 760.0).powi(2) + (last.y - 300.0).powi(2)).sqrt() - 4.8).abs() < 1e-6 {
                    has_leader = true;
                }
            }
            _ => {}
        }
    }
    assert!(has_circle && has_leader, "应包含圆与吸附到圆周的引线");
    let mut has_solid = false;
    for e in f.doc.entities().values() {
        if let EntityGeometry::Solid { .. } = e.geometry() {
            has_solid = true;
        }
    }
    assert!(has_solid, "默认引线起点带实心箭头");
    // 无 points 且默认 bottom
    let mut f2 = doc_with_layers();
    let r2 = op(&mut f2, json!({"op":"draw.detail_index","at":[0,0],"top":"1"}));
    assert_eq!(r2["bottom"], "—");
    assert_eq!(count(&f2), 4, "圆 + 分隔线 + 2 文字");
    // 缺少 top
    assert!(exec_single(&mut f, &json!({"op":"draw.index_symbol","at":[0,0]})).is_err());
}

#[test]
fn revision_cloud_rect_and_polygon_are_closed_bumpy_polylines() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.revision_cloud","from":[620,760],"to":[760,860],"radius":5,"color":"#dc2626","as":"cl1"}));
    assert_eq!(r["type"], "revision_cloud");
    assert_eq!(r["vertices"], 4);
    assert!(r["bumps"].as_u64().unwrap() >= 4);
    let b = &r["bounds"];
    assert!((b["x"].as_f64().unwrap() - 620.0).abs() < 6.0, "凸弧略微鼓出外接矩形");
    assert!((b["width"].as_f64().unwrap() - 140.0).abs() < 12.0);
    // 每个弧 7 点 → 点数为 弧数×6 的闭合多段线（首尾相接）
    let mut cloud_ok = false;
    for e in f.doc.entities().values() {
        if let EntityGeometry::Polyline(p) = e.geometry() {
            assert!(p.is_closed, "修订云线应为闭合多段线");
            let expected = r["bumps"].as_u64().unwrap() as usize * 7;
            assert_eq!(p.vertices.len(), expected);
            cloud_ok = true;
        }
    }
    assert!(cloud_ok);
    // 多边形模式：有向面积为负（顺时针）时凸弧仍朝外
    let mut f2 = doc_with_layers();
    let r2 = op(&mut f2, json!({"op":"draw.revision_cloud","points":[[300,700],[420,700],[420,780]],"radius":8}));
    assert_eq!(r2["vertices"], 3);
    let b2 = &r2["bounds"];
    assert!(b2["y"].as_f64().unwrap() <= 700.0 + 9.0, "上边凸弧向上鼓出");
    assert!(b2["x"].as_f64().unwrap() <= 300.0 + 9.0, "左边凸弧向左鼓出");
    assert!(b2["x"].as_f64().unwrap() + b2["width"].as_f64().unwrap() >= 420.0, "右边凸弧向右鼓出");
    assert!(b2["y"].as_f64().unwrap() + b2["height"].as_f64().unwrap() <= 780.0 + 9.0, "下边凸弧向下鼓出");
    // 错误
    assert!(exec_single(&mut f, &json!({"op":"draw.revision_cloud","from":[0,0]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.revision_cloud","points":[[0,0],[10,10]]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.revision_cloud","from":[0,0],"to":[10,10],"radius":0})).is_err());
}

#[test]
fn text_size_query_matches_stroke_metrics() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"query.text_size","text":"AB\nW12","height":5}));
    assert_eq!(r["line_count"], 2);
    assert_eq!(r["text_height"], 5.0);
    assert!((r["line_step"].as_f64().unwrap() - 7.25).abs() < 1e-9);
    assert!((r["height"].as_f64().unwrap() - 12.25).abs() < 1e-9);
    assert!((r["width"].as_f64().unwrap() - 8.8).abs() < 1e-9);
    // 只读：不产生实体
    assert_eq!(count(&f), 0);
    // 宽度因子
    let wide = op(&mut f, json!({"op":"query.text_size","text":"AB\nW12","height":5,"width_factor":2}));
    assert!((wide["width"].as_f64().unwrap() - 17.6).abs() < 1e-9);
    // 直接调用公开接口
    let rep = text_size_report(&json!({"text":"T3","height":10})).unwrap();
    assert_eq!(rep["line_count"], 1);
    assert!(rep["width"].as_f64().unwrap() > 0.0);
    // 缺少 text
    assert!(exec_op(&mut f, &json!({"op":"query.text_size"})).is_err());
    // 别名
    assert!(text_size_report(&json!({"text":"A"})).is_ok());
}