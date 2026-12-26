//! 02 · DXF round-trip —— 构造文档 → 导出 DXF → 重新导入 → 校验几何保持一致。
//!
//! 运行：`cargo run --example dxf_roundtrip`

use cadrs::data_structure::{make_arc, make_circle, make_entity, make_line, make_point, make_polyline, Document, EntityGeometry, TextStyle, Units};
use cadrs::geometry::Point;
use cadrs::io::dxf::{export, import};

fn p(x: f64, y: f64) -> Point {
    Point::new2d(x, y)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc = Document::new("roundtrip".to_string());
    doc.set_units(Units::Millimeters);
    doc.add_entity(make_line(p(0.0, 0.0), p(100.0, 0.0)));
    doc.add_entity(make_circle(p(50.0, 30.0), 20.0));
    doc.add_entity(make_arc(p(0.0, 0.0), 10.0, 0.0, std::f64::consts::FRAC_PI_2));
    doc.add_entity(make_point(p(7.5, -2.5)));
    doc.add_entity(make_polyline(&[p(0.0, 0.0), p(10.0, 0.0), p(10.0, 5.0), p(0.0, 5.0)], true));
    doc.add_entity(make_entity(EntityGeometry::Text {
        content: "HELLO 42".to_string(),
        position: p(3.0, 4.0),
        height: 2.5,
        rotation: 0.0,
        width_factor: 1.0,
        font_name: "Arial".to_string(),
        style: TextStyle::default(),
    }));

    let dxf = export(&doc);
    println!("exported {} entities → {} bytes of ASCII DXF", doc.entity_count(), dxf.len());

    let back = import(&dxf)?;
    println!("imported {} entities, units {:?}", back.entity_count(), back.units());
    assert_eq!(back.entity_count(), doc.entity_count(), "原生实体数量应在往返后保持不变");

    let circle = back
        .entities()
        .values()
        .find_map(|e| match e.geometry() {
            EntityGeometry::Circle(c) => Some(c),
            _ => None,
        })
        .expect("circle survives round-trip");
    assert!((circle.radius - 20.0).abs() < 1e-9);
    println!("circle center=({:.2}, {:.2}) radius={:.2}", circle.center.x, circle.center.y, circle.radius);

    // 同一文档重复导出应逐字节一致（确定性输出）
    assert_eq!(dxf, export(&doc), "同一文档重复导出应完全一致");
    // 再往返一次：实体数量与几何保持稳定，且不会产生重名图层
    let again = import(&export(&back))?;
    assert_eq!(again.entity_count(), doc.entity_count());
    let mut names: Vec<String> = again.layers().values().map(|l| l.name().to_string()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), again.layer_count(), "图层名不应重复");
    println!("second round-trip stable ✔ (layers: {})", names.join(", "));
    Ok(())
}