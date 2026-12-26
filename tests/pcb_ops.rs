//! PCB 语义 op 的库级集成测试：`draw.pcb_pad` / `draw.pcb_via` / `draw.pcb_trace` /
//! `draw.pcb_pour` / `draw.pcb_footprint`，以及 op 目录与 CLI 子命令覆盖。

use cadrs::app::{exec_single, op_names, DrawingFile};
use cadrs::data_structure::{EntityGeometry, Units};
use serde_json::{json, Value};

fn doc_with_layers() -> DrawingFile {
    let mut f = DrawingFile::new("pcb-test".to_string(), Units::Millimeters);
    for (name, color) in [
        ("PAD", "#f59e0b"),
        ("TRACE", "#b91c1c"),
        ("VIA", "#64748b"),
        ("PLANE", "#fde68a"),
        ("SILK", "#111827"),
        ("COURT", "#94a3b8"),
        ("OUTLINE", "#0f172a"),
    ] {
        exec_single(&mut f, &json!({"op":"layer.add","name":name,"color":color})).unwrap();
    }
    exec_single(&mut f, &json!({"op":"layer.current","name":"PAD"})).unwrap();
    f
}

fn op(f: &mut DrawingFile, v: Value) -> Value {
    exec_single(f, &v).unwrap_or_else(|e| panic!("op 失败 {v}: {e}"))
}

fn count(f: &DrawingFile) -> usize {
    f.doc.entities().values().count()
}

fn hatches(f: &DrawingFile) -> Vec<(usize, bool, String)> {
    // (孔环数, 是否实心, 图案名)
    f.doc.entities()
        .values()
        .filter_map(|e| match e.geometry() {
            EntityGeometry::Hatch { boundary_paths, solid_fill, pattern_name, .. } => {
                Some((boundary_paths.len(), *solid_fill, pattern_name.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn catalog_lists_five_pcb_ops() {
    let names = op_names();
    for n in ["draw.pcb_pad", "draw.pcb_via", "draw.pcb_trace", "draw.pcb_pour", "draw.pcb_footprint"] {
        assert!(names.contains(&n), "op 目录缺少 {n}");
    }
    assert!(names.len() >= 72, "op 数量应 ≥72，实际 {}", names.len());
}

#[test]
fn pcb_pad_area_and_hole() {
    let mut f = doc_with_layers();
    let r = op(
        &mut f,
        json!({"op":"draw.pcb_pad","at":[10,20],"size":[2.0,1.0],"shape":"rect","layer":"PAD","as":"p1","outline_layer":"OUTLINE"}),
    );
    assert_eq!(r["type"], "pcb_pad");
    let area = r["area"].as_f64().unwrap();
    assert!((area - 2.0).abs() < 1e-6, "矩形面积应为 2.0，实际 {area}");
    assert_eq!(r["aliases"].as_array().unwrap().len(), 2, "焊盘 + 外轮廓描边");
    assert_eq!(count(&f), 2);

    let r2 = op(
        &mut f,
        json!({"op":"draw.pcb_pad","at":[14,20],"size":[2.0,2.0],"shape":"circle","drill":0.8,"layer":"PAD"}),
    );
    let area2 = r2["area"].as_f64().unwrap();
    let expect = std::f64::consts::PI * (1.0 - 0.16);
    assert!((area2 - expect).abs() < 0.05, "圆环面积应约 {expect}，实际 {area2}");
    let hs = hatches(&f);
    assert_eq!(hs.len(), 2, "2 个填充（焊盘）+ 1 条描边多段线");
    assert_eq!(hs.iter().filter(|h| h.0 == 2).count(), 1, "钻孔焊盘应有 1 个孔环");

    // 非法参数
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_pad","at":[0,0],"size":[1.0,1.0],"drill":1.2})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_pad","at":[0,0],"size":[1.0,1.0],"shape":"hex"})).is_err());
}

#[test]
fn pcb_via_ring_area() {
    let mut f = doc_with_layers();
    let r = op(&mut f, json!({"op":"draw.pcb_via","at":[5,5],"pad":0.45,"drill":0.20,"kind":"micro","layer":"VIA","as":"v1"}));
    assert_eq!(r["kind"], "micro");
    let area = r["area"].as_f64().unwrap();
    let expect = std::f64::consts::PI * (0.45 * 0.45 - 0.20 * 0.20) * 0.25;
    assert!((area - expect).abs() < 1e-9, "焊环面积 {expect}，实际 {area}");
    assert_eq!(hatches(&f).len(), 1);
    assert_eq!(hatches(&f)[0].0, 2, "过孔 = 外环 + 钻孔 1 个孔环");
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_via","at":[5,5],"pad":0.2,"drill":0.3})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_via","at":[5,5],"kind":"bogus"})).is_err());
}

#[test]
fn pcb_trace_length_segments_and_caps() {
    let mut f = doc_with_layers();
    let r = op(
        &mut f,
        json!({"op":"draw.pcb_trace","points":[[0,0],[10,0],[10,5]],"width":0.2,"layer":"TRACE","as":"t1"}),
    );
    assert_eq!(r["segments"], 2);
    assert!((r["length"].as_f64().unwrap() - 15.0).abs() < 1e-9);
    // 2 段实心四边形 + 2 端点圆盘 + 1 拐点圆盘 = 5 块
    assert_eq!(r["pieces"], 5);
    assert_eq!(hatches(&f).len(), 5);

    // 平头 + 斜接：2 段 + 1 斜接三角 = 3 块，无圆盘
    let mut f2 = doc_with_layers();
    let r2 = op(
        &mut f2,
        json!({"op":"draw.pcb_trace","points":[[0,0],[10,0],[10,10]],"width":0.2,"cap":"butt","joint":"miter","layer":"TRACE"}),
    );
    assert_eq!(r2["pieces"], 3);
    assert_eq!(hatches(&f2).len(), 3);

    // 闭合方环：4 段 + 4 圆角 = 8 块
    let mut f3 = doc_with_layers();
    let r3 = op(
        &mut f3,
        json!({"op":"draw.pcb_trace","points":[[0,0],[10,0],[10,10],[0,10]],"width":0.3,"closed":true,"square":true,"layer":"TRACE"}),
    );
    assert_eq!(r3["pieces"], 8);
    assert_eq!(r3["segments"], 4);

    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_trace","points":[[0,0]],"width":0.2})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_trace","points":[[0,0],[1,0]],"width":0.0})).is_err());
}

#[test]
fn pcb_pour_holes_keepouts_thermals() {
    let mut f = doc_with_layers();
    let r = op(
        &mut f,
        json!({
            "op":"draw.pcb_pour",
            "boundary":[[0,0],[20,0],[20,10],[0,10]],
            "clearance":0.25,
            "keepouts":[{"at":[5,5],"r":0.45},{"at":[8,5],"r":0.3}],
            "thermals":[{"at":[15,5],"r":0.6,"spokes":4,"width":0.3}],
            "holes":[[[1,1],[2,1],[2,2],[1,2]]],
            "layer":"PLANE","as":"gnd"
        }),
    );
    assert_eq!(r["type"], "pcb_pour");
    assert_eq!(r["keepout_count"], 2);
    assert_eq!(r["thermal_count"], 1);
    assert_eq!(r["spoke_count"], 4);
    assert_eq!(r["hole_count"], 1 + 2 + 1, "显式 1 + keepouts 2 + thermal 反焊盘 1");
    assert_eq!(r["aliases"].as_array().unwrap().len(), 5, "铜皮 + 4 根辐条");
    let hs = hatches(&f);
    let copper = hs.iter().find(|h| h.0 == 5).expect("铜皮实体: 外部边界 + 4 个孔环");
    assert!(copper.1, "SOLID 默认实心");
    assert_eq!(hs.iter().filter(|h| h.0 == 1).count(), 4, "4 根实心辐条");
    assert_eq!(hs.len(), 5);

    // 图案填充：非实心，无辐条也可独立使用
    let mut f2 = doc_with_layers();
    let r2 = op(
        &mut f2,
        json!({"op":"draw.pcb_pour","boundary":[[0,0],[10,0],[10,10],[0,10]],"pattern":"ANSI31","scale":1.5,"angle":45,"layer":"PLANE"}),
    );
    assert_eq!(r2["pattern"], "ANSI31");
    let h2 = hatches(&f2);
    assert_eq!(h2.len(), 1);
    assert!(!h2[0].1);

    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_pour","boundary":[[0,0],[1,0]],"layer":"PLANE"})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_pour","boundary":[[0,0],[1,0],[1,1]],"keepouts":[{"at":[0,0],"r":0}],"layer":"PLANE"})).is_err());
}

#[test]
fn pcb_footprint_pad_counts() {
    // (参数, pad_count 焊盘数, pin_count 引脚/球数；quad 的 pin_count 不含中心散热焊盘)
    let cases: Vec<(Value, usize, usize)> = vec![
        (json!({"kind":"chip","preset":"0402"}), 2, 2),
        (json!({"kind":"dual","pins":8,"pitch":1.27,"body":[5.0,4.0],"pad":[1.5,0.5]}), 16, 16),
        (
            json!({"kind":"quad","pins":10,"pitch":0.5,"body":[5.0,5.0],"pad":[0.3,0.9],"center_pad":[3.2,3.2]}),
            41,
            40,
        ),
        (json!({"kind":"bga","rows":8,"cols":8,"pitch":0.65,"pad":0.3,"body":[6.0,6.0],"depop_center":[4,4]}), 48, 48),
        (json!({"kind":"fpc","pins":30,"pitch":0.4,"pad":[0.25,1.0],"anchor":[0.8,1.6]}), 32, 32),
        (json!({"kind":"usb_c"}), 16, 16),
        (json!({"kind":"crystal","pads":4,"body":[2.5,2.0],"pad":[0.7,0.6]}), 4, 4),
    ];
    for (extra, expect, expect_pins) in cases {
        let mut f = doc_with_layers();
        let mut args = json!({
            "op":"draw.pcb_footprint","at":[50,50],"scale":3.0,
            "layer":"PAD","outline_layer":"OUTLINE","silk_layer":"SILK","courtyard_layer":"COURT",
            "refdes":"U1","refdes_height":1.6
        });
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        let r = op(&mut f, args.clone());
        assert_eq!(r["type"], "pcb_footprint", "case {extra}");
        assert_eq!(r["pad_count"].as_u64().unwrap() as usize, expect, "焊盘数 {extra}");
        assert_eq!(r["pin_count"].as_u64().unwrap() as usize, expect_pins, "pin_count {extra}");
        // 至少包含: 焊盘 + 本体框 + courtyard 框 + 位号文字
        assert!(count(&f) >= expect + 2, "实体数 {extra}");
        assert!(!r["aliases"].as_array().unwrap().is_empty());
        let has_text = f.doc.entities().values().any(|e| matches!(e.geometry(), EntityGeometry::Text { content, .. } if content == "U1"));
        assert!(has_text, "位号 U1 应生成文字实体 ({extra})");
    }
}

#[test]
fn pcb_footprint_bga_fanout_and_thermal_vias() {
    // bga 外围球扇出：8x8 外围 28 球，每球 1 过孔；另有 1 个本体框 + 1 courtyard + 位号 + 28 焊盘 + 28 短桩 + 28 过孔 + 1 脚点
    let mut f = doc_with_layers();
    let r = op(
        &mut f,
        json!({
            "op":"draw.pcb_footprint","kind":"bga","at":[50,50],"scale":3.0,
            "rows":8,"cols":8,"pitch":0.65,"pad":0.3,"body":[6.0,6.0],"depop_center":[4,4],
            "fanout":{"pad":0.25,"drill":0.10,"via_layer":"VIA","layer":"TRACE"},
            "layer":"PAD","outline_layer":"OUTLINE","silk_layer":"SILK","courtyard_layer":"COURT","refdes":"U1"
        }),
    );
    assert_eq!(r["fanout_via_count"], 28);
    assert_eq!(r["via_count"], 28);
    // 28 焊盘 + 28 短桩 + 28 过孔 + 本体框 + courtyard + 位号 + 1 脚点
    assert!(count(&f) >= 28 * 3 + 4, "实体数 {}", count(&f));

    // quad 中心焊盘 + 3x3 散热过孔：中心焊盘实体应带 9 个孔环
    let mut f2 = doc_with_layers();
    let r2 = op(
        &mut f2,
        json!({
            "op":"draw.pcb_footprint","kind":"quad","at":[30,30],"scale":2.0,
            "pins":4,"pitch":0.5,"body":[4.0,4.0],"pad":[0.3,0.8],"center_pad":[2.4,2.4],
            "thermal_vias":{"rows":3,"cols":3,"pitch":0.7,"pad":0.3,"drill":0.15},
            "layer":"PAD","via_layer":"VIA","silk_layer":"SILK","courtyard_layer":"COURT","refdes":"U2"
        }),
    );
    assert_eq!(r2["pad_count"], 17, "4 边 x4 + 中心焊盘");
    assert_eq!(r2["thermal_via_count"], 9);
    let center_pad_holes = hatches(&f2).iter().filter(|h| h.0 == 10).count();
    assert_eq!(center_pad_holes, 1, "中心焊盘 = 外边界 + 9 个过孔孔环");
}

#[test]
fn pcb_footprint_rejects_bad_args() {
    let mut f = doc_with_layers();
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_footprint","kind":"bogus","at":[0,0]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_footprint","kind":"quad","at":[0,0],"pitch":0.0,"body":[4,4],"pad":[0.3,0.8]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_footprint","kind":"bga","at":[0,0],"pitch":0.65,"depopulate":["9,9"]})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_footprint","kind":"chip","at":[0,0],"preset":"9999"})).is_err());
    assert!(exec_single(&mut f, &json!({"op":"draw.pcb_footprint","kind":"quad","at":[0,0],"scale":0.0,"pitch":0.5,"body":[4,4],"pad":[0.3,0.8]})).is_err());
}