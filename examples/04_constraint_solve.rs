//! 04 · Constraint solve —— 给几何加上约束、求解、读回几何验证。
//!
//! 运行：`cargo run --example constraint_solve`

use cadrs::app::{exec_single, DrawingFile};
use cadrs::data_structure::{EntityGeometry, Units};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut file = DrawingFile::new("bar".to_string(), Units::Millimeters);
    exec_single(&mut file, &json!({"op": "draw.line", "from": [0, 0], "to": [100, 0], "as": "base"}))?;
    exec_single(&mut file, &json!({"op": "draw.line", "from": [0, 20], "to": [80, 28], "as": "arm"}))?;
    exec_single(&mut file, &json!({"op": "draw.line", "from": [0, 40], "to": [70, 40], "as": "cap"}))?;

    // 底边固定；arm 与 base 平行；cap 与 base 垂直
    exec_single(&mut file, &json!({"op": "constraint.add", "type": "parallel", "entities": ["base", "arm"], "fix": ["base"]}))?;
    exec_single(&mut file, &json!({"op": "constraint.add", "type": "perpendicular", "entities": ["base", "cap"], "fix": ["base"]}))?;

    let solved = exec_single(&mut file, &json!({"op": "constraint.solve", "max_iterations": 300}))?;
    println!("solver: success={} iterations={} residual={:.3e}", solved["success"], solved["iterations"], solved["residual_error"].as_f64().unwrap_or(0.0));

    let mut angles = Vec::new();
    for alias in ["base", "arm", "cap"] {
        let id = file.resolve(alias)?;
        if let Some(entity) = file.doc.get_entity(&id) {
            if let EntityGeometry::Line(l) = entity.geometry() {
                let deg = (l.end.y - l.start.y).atan2(l.end.x - l.start.x).to_degrees();
                println!("  {alias:>4}: ({:.2}, {:.2}) → ({:.2}, {:.2})  angle={:.2}°", l.start.x, l.start.y, l.end.x, l.end.y, deg);
                angles.push(deg);
            }
        }
    }
    let diff = (angles[2] - angles[0]).abs();
    println!("cap ⊥ base: {:.2}° (should be ≈ 90°)", diff.min((180.0 - diff).abs()));

    let listed = exec_single(&mut file, &json!({"op": "constraint.list"}))?;
    println!("constraints: {}", listed["count"]);
    Ok(())
}