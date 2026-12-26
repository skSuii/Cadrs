//! 机械制图标注符号 op 的库级集成测试：
//! `draw.center_mark` / `draw.datum` / `draw.surface_finish` / `draw.fcf` / `draw.balloon`。

use cadrs::app::{exec_batch, exec_single, DrawingFile};
use cadrs::data_structure::{EntityGeometry, Units};
use cadrs::geometry::Point;
use serde_json::{json, Value};

fn doc_with_note_layer() -> DrawingFile {
    let mut f = DrawingFile::new("mech-test".to_string(), Units::Millimeters);
    exec_single(&mut f, &json!({"op":"layer.add","name":"NOTE","color":"#111827"})).unwrap();
    exec_single(&mut f, &json!({"op":"layer.current","name":"NOTE"})).unwrap();
    f
}

fn op(f: &mut DrawingFile, v: Value) -> Value {
    exec_single(f, &v).unwrap_or_else(|e| panic!("op 失败 {v}: {e}"))
}

fn text_contents(f: &DrawingFile) -> Vec<String> {
    f.doc
        .entities()
        .values()
        .filter_map(|e| match e.geometry() {
            EntityGeometry::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn center_mark_creates_cross_with_center_linetype() {
    let mut f = doc_with_note_layer();
    let r = op(&mut f, json!({"op":"draw.center_mark","center":[50,60],"radius":20,"as":"cm1"}));
    assert_eq!(r["type"], "center_mark");
    assert_eq!(r["half"], 23.0, "半径 20 + 默认伸出 15% = 23");
    assert_eq!(f.doc.entities().values().count(), 2);
    assert_eq!(r["aliases"][0], "cm1");
    for e in f.doc.entities().values() {
        match e.geometry() {
            EntityGeometry::Line(l) => {
                let len = l.start.distance_to(&l.end);
                assert!((len - 46.0).abs() < 1e-9, "中心线全长应为 2×(20+3)=46，实际 {len}");
            }
            other => panic!("应为直线，实际 {other:?}"),
        }
        assert_eq!(e.get_property("linetype").map(|s| s.as_str()), Some("CENTER"));
    }
    // size 模式直接给半长
    let r2 = op(&mut f, json!({"op":"draw.center_mark","center":[0,0],"size":10}));
    assert_eq!(r2["half"], 10.0);
    // 错误：既无 radius 也无 size
    assert!(exec_single(&mut f, &json!({"op":"draw.center_mark","center":[0,0]})).is_err());
}

#[test]
fn datum_builds_triangle_stem_box_and_letter() {
    let mut f = doc_with_note_layer();
    let r = op(&mut f, json!({"op":"draw.datum","letter":"A","point":[250,710],"height":6,"as":"datumA"}));
    assert_eq!(r["type"], "datum");
    assert_eq!(r["letter"], "A");
    // 三角形(实心) + 引线 + 方框 + 文字 = 4 个实体
    assert_eq!(f.doc.entities().values().count(), 4, "基准符号应生成 4 个实体");
    let mut has_solid = false;
    let mut has_box = false;
    for e in f.doc.entities().values() {
        match e.geometry() {
            EntityGeometry::Solid { points, .. } => {
                has_solid = true;
                assert!((3..=4).contains(&points.len()), "实心三角顶点数应为 3 或 4，实际 {}", points.len());
                assert!(points[0].distance_to(&Point::new2d(250.0, 710.0)) < 1e-9, "三角形顶点应落在接触点");
            }
            EntityGeometry::Polyline(p) => {
                has_box = true;
                assert!(p.is_closed);
                assert_eq!(p.vertices.len(), 4);
            }
            _ => {}
        }
    }
    assert!(has_solid && has_box);
    assert_eq!(text_contents(&f), vec!["A".to_string()]);
    // 方框中心默认在接触点下方 4.8×字高 = 28.8，方框边长 1.6×6=9.6
    let fc = &r["frame"];
    let (fx, fy) = (fc["x"].as_f64().unwrap(), fc["y"].as_f64().unwrap());
    assert!((fx - 250.0).abs() < 1e-9);
    assert!((fy - (710.0 - 28.8)).abs() < 1e-9);
    assert!((fc["size"].as_f64().unwrap() - 9.6).abs() < 1e-9);
    // 自定义 frame_at：方框落在指定坐标
    let r2 = op(
        &mut f,
        json!({"op":"draw.datum","letter":"B","point":[100,100],"direction":[1,0],"frame_at":[130,100],"height":5}),
    );
    assert!((r2["frame"]["x"].as_f64().unwrap() - 130.0).abs() < 1e-9);
    // 错误：空字母 / 零方向
    assert!(exec_single(&mut f, &json!({"op":"draw.datum","letter":"","point":[0,0]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.datum","letter":"A","point":[0,0],"direction":[0,0]})).is_err());
}

#[test]
fn surface_finish_symbols_and_value_text() {
    let mut f = doc_with_note_layer();
    let r = op(
        &mut f,
        json!({"op":"draw.surface_finish","at":[130,584],"value":"Ra 3.2","height":6,"removed":true,"as":"ra1"}),
    );
    assert_eq!(r["type"], "surface_finish");
    assert_eq!(r["value"], "Ra 3.2");
    assert_eq!(r["removed"], true);
    // 主符号 + 去除材料横线 + 横线托字 + 文字 = 4 个实体
    assert_eq!(f.doc.entities().values().count(), 4);
    assert_eq!(text_contents(&f), vec!["Ra 3.2".to_string()]);
    // 纯数值自动补 Ra 前缀；无 value 时仅主符号
    let r2 = op(&mut f, json!({"op":"draw.surface_finish","at":[0,0],"ra":1.6}));
    assert_eq!(r2["value"], "Ra 1.6");
    let before = f.doc.entities().values().count();
    let r3 = op(&mut f, json!({"op":"draw.surface_finish","at":[0,0],"height":5,"shelf":false}));
    assert_eq!(r3["value"], "");
    assert_eq!(f.doc.entities().values().count(), before + 1, "无值时只画主符号");
    // 旋转角：angle=90 时主符号仍在 at 处起步
    let r4 = op(&mut f, json!({"op":"draw.surface_finish","at":[10,20],"value":"3.2","angle":90}));
    assert_eq!(r4["at"][0].as_f64(), Some(10.0));
    assert_eq!(r4["at"][1].as_f64(), Some(20.0));
    assert!(exec_single(&mut f, &json!({"op":"draw.surface_finish","at":[0,0],"height":0})).is_err());
}

#[test]
fn fcf_all_symbols_build_frame_with_cells() {
    let symbols = [
        "straightness",
        "flatness",
        "circularity",
        "cylindricity",
        "profile_line",
        "profile_surface",
        "parallelism",
        "perpendicularity",
        "angularity",
        "position",
        "concentricity",
        "symmetry",
        "runout",
        "total_runout",
    ];
    let mut f = doc_with_note_layer();
    for (i, sym) in symbols.iter().enumerate() {
        let before = f.doc.entities().values().count();
        let y = 1000.0 - i as f64 * 40.0;
        let r = op(
            &mut f,
            json!({"op":"draw.fcf","at":[100,y],"symbol":sym,"tolerance":"0.02","datums":"A B","height":5}),
        );
        assert_eq!(r["type"], "fcf");
        assert_eq!(r["symbol"], *sym);
        assert_eq!(r["datums"], json!(["A", "B"]));
        assert!(f.doc.entities().values().count() > before + 6, "符号 {sym} 应生成框格+分隔线+符号笔画+文字");
        let frame = &r["frame"];
        assert_eq!(frame["height"].as_f64().unwrap(), 9.5);
        assert!(frame["width"].as_f64().unwrap() > 9.5 * 2.5);
    }
    // 未知符号 → 报错并提示可用符号
    let err = exec_single(&mut f, &json!({"op":"draw.fcf","at":[0,0],"symbol":"nope","tolerance":"0.1"})).unwrap_err();
    assert!(err.message.contains("未知形位公差符号") || format!("{err:?}").contains("未知形位公差符号"));
    // 缺少 tolerance → 报错
    assert!(exec_single(&mut f, &json!({"op":"draw.fcf","at":[0,0],"symbol":"position"})).is_err());
}

#[test]
fn fcf_with_leader_arrow_attaches_to_frame() {
    let mut f = doc_with_note_layer();
    let r = op(
        &mut f,
        json!({
            "op":"draw.fcf","at":[200,300],"symbol":"perpendicularity","tolerance":"Ø0.02",
            "datums":["A"],"height":5,"points":[[250,350],[180,300]],"as":"fcf1"
        }),
    );
    assert_eq!(r["leader"], true);
    assert_eq!(r["aliases"][0], "fcf1");
    // 应包含一条带箭头的实心体
    let solid = f.doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Solid { .. })).count();
    assert_eq!(solid, 1, "引线起点应生成 1 个实心箭头");
    // arrow=false 不生成箭头
    let before = f.doc.entities().values().count();
    let r2 = op(
        &mut f,
        json!({"op":"draw.fcf","at":[200,250],"symbol":"position","tolerance":"0.1","points":[[260,270],[160,255]],"arrow":false}),
    );
    assert_eq!(r2["leader"], true);
    let solid_after = f.doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Solid { .. })).count();
    assert_eq!(solid_after, 1, "arrow=false 不应再生成箭头");
    assert!(f.doc.entities().values().count() >= before + 6);
}

#[test]
fn balloon_circle_number_and_leader_snaps_to_circle() {
    let mut f = doc_with_note_layer();
    let r = op(
        &mut f,
        json!({"op":"draw.balloon","at":[600,800],"number":5,"points":[[300,760],[540,800]],"height":6,"as":"b1"}),
    );
    assert_eq!(r["type"], "balloon");
    assert_eq!(r["number"], "5");
    assert_eq!(r["aliases"][0], "b1");
    let radius = r["radius"].as_f64().unwrap();
    assert!((radius - 6.9).abs() < 1e-9, "默认半径 1.15×字高");
    let mut has_circle = false;
    let mut polyline_end: Option<Point> = None;
    for e in f.doc.entities().values() {
        match e.geometry() {
            EntityGeometry::Circle(c) => {
                has_circle = true;
                assert!((c.radius - radius).abs() < 1e-9);
                assert!(c.center.distance_to(&Point::new2d(600.0, 800.0)) < 1e-9);
            }
            EntityGeometry::Polyline(p) => {
                polyline_end = p.vertices.last().map(|v| Point::new2d(v.x, v.y));
            }
            _ => {}
        }
    }
    assert!(has_circle);
    let end = polyline_end.expect("引线多段线存在");
    assert!((end.distance_to(&Point::new2d(600.0, 800.0)) - radius).abs() < 1e-6, "引线末点应吸附到圆周");
    assert_eq!(text_contents(&f), vec!["5".to_string()]);
    // 引线起点实心箭头
    let solid = f.doc.entities().values().filter(|e| matches!(e.geometry(), EntityGeometry::Solid { .. })).count();
    assert_eq!(solid, 1);
    // 单点引线报错
    assert!(exec_single(&mut f, &json!({"op":"draw.balloon","at":[0,0],"number":1,"points":[[1,1]]})).is_err());
    // 缺少序号报错
    assert!(exec_single(&mut f, &json!({"op":"draw.balloon","at":[0,0]})).is_err());
}

#[test]
fn batch_of_all_mech_ops_is_atomic_and_catalog_lists_them() {
    let mut f = doc_with_note_layer();
    let ops = json!({"ops": [
        {"op":"draw.center_mark","center":[50,50],"radius":12},
        {"op":"draw.datum","letter":"A","point":[50,38]},
        {"op":"draw.surface_finish","at":[20,50],"value":"Ra 1.6","removed":true},
        {"op":"draw.fcf","at":[80,60],"symbol":"flatness","tolerance":"0.01","datums":"A"},
        {"op":"draw.balloon","at":[120,60],"number":"3","points":[[90,55],[113,60]]}
    ]});
    let r = exec_batch(&mut f, ops["ops"].as_array().unwrap()).unwrap();
    assert_eq!(r["applied"], 5);
    let cat = cadrs::app::catalog_json(false);
    for name in ["draw.center_mark", "draw.datum", "draw.surface_finish", "draw.fcf", "draw.balloon"] {
        assert!(cat.contains(name), "op 目录缺少 {name}");
    }
    // 批量含失败 op 时整批回滚
    let before = f.doc.entities().values().count();
    let bad = json!([
        {"op":"draw.center_mark","center":[0,0],"radius":5},
        {"op":"draw.fcf","at":[0,0],"symbol":"bogus","tolerance":"0.1"}
    ]);
    let err = exec_batch(&mut f, bad.as_array().unwrap()).unwrap_err();
    assert!(err.op_index == Some(1));
    assert_eq!(f.doc.entities().values().count(), before, "失败批次应完整回滚");
}
#[test]
fn cli_draw_mech_subcommands_work() {
    use std::process::Command;
    let bin = env!("CARGO_BIN_EXE_cadrs");
    let dir = std::env::temp_dir().join(format!("cadrs_mech_cli_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.cad.json");
    let fs = file.to_str().unwrap().to_string();
    let run = |args: &[&str]| -> Value {
        let out = Command::new(bin).args(args).output().expect("run cadrs");
        let s = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(s.trim()).unwrap_or_else(|_| {
            panic!("非 JSON 输出: {s} | stderr: {}", String::from_utf8_lossy(&out.stderr))
        })
    };
    assert_eq!(run(&["doc", "new", &fs, "--units", "mm"])["ok"], true);
    assert_eq!(run(&["draw", "center-mark", &fs, "--center", "50,50", "--radius", "12"])["ok"], true);
    assert_eq!(run(&["draw", "datum", &fs, "--letter", "A", "--point", "50,38", "--height", "5"])["ok"], true);
    assert_eq!(
        run(&["draw", "surface-finish", &fs, "--at", "20,50", "--value", "Ra 1.6", "--removed"])["ok"],
        true
    );
    assert_eq!(
        run(&["draw", "fcf", &fs, "--at", "80,60", "--symbol", "flatness", "--tolerance", "0.01", "--datums", "A"])["ok"],
        true
    );
    assert_eq!(
        run(&["draw", "fcf", &fs, "--at", "80,40", "--symbol", "perpendicularity", "--tolerance", "0.02", "--points", "50,50 80,45"])["ok"],
        true
    );
    assert_eq!(
        run(&["draw", "balloon", &fs, "--at", "120,60", "--number", "3", "--points", "90,55 113,60"])["ok"],
        true
    );
    let list = run(&["query", "list", &fs]);
    assert_eq!(list["ok"], true);
    let n = list["data"]["count"].as_u64().unwrap();
    assert!(n >= 25, "CLI 应生成全部机械标注实体，实际 {n}");
    // 不存在的符号 → JSON 错误信封（退出码非 0）
    let out = Command::new(bin)
        .args(["draw", "fcf", &fs, "--at", "0,0", "--symbol", "bad", "--tolerance", "0.1"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let v: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    assert_eq!(v["ok"], false);
    let _ = std::fs::remove_dir_all(&dir);
}
