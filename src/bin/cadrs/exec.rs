//! 命令分发：把 clap 解析出的子命令翻译为 op / 调用 tools，并在 `run` / `shell` 中复用同一套逻辑。

use std::io::{BufRead, Read, Write};
use std::path::Path;

use cadrs::app::{
    exec_batch, exec_single, parse_ops_value, AppError, AppResult, DrawingFile, E_IO, E_USAGE,
};
use clap::{CommandFactory, Parser};
use serde_json::{json, Map, Value};

use crate::{
    ApplyArgs, BlockCmd, Cli, Cmd, Common, ConstraintCmd, DimCmd, DocCmd, DrawCmd, EditCmd,
    HistoryCmd, IoCmd, LayerCmd, MeasureCmd, QueryCmd, RunArgs, ShellArgs, ViewCmd,
};
use crate::tools;

/// 单条命令的执行结果。
pub struct CmdOut {
    /// 点号命令名（如 `draw.line`、`apply`）。
    pub command: String,
    /// 信封中的 `data` 载荷。
    pub data: Value,
    /// 是否修改了内存中的文档（`run`/`shell` 据此保存）。
    pub dirty: bool,
}

/// 打印成功信封（一行 JSON）。
pub fn print_envelope(out: &CmdOut) {
    let env = json!({"ok": true, "command": out.command, "data": out.data});
    println!("{env}");
}

// ============================================================================
// 顶层入口
// ============================================================================

pub fn run_top(cli: &Cli) -> AppResult<()> {
    match &cli.cmd {
        Cmd::Run(a) => cmd_run(a),
        Cmd::Shell(a) => cmd_shell(a),
        Cmd::Ops(a) => {
            println!("{}", cadrs::app::catalog_json(a.pretty));
            Ok(())
        }
        Cmd::Version => {
            println!("{}", json!({"ok": true, "command": "version", "data": {"name": "cadrs", "version": env!("CARGO_PKG_VERSION")}}));
            Ok(())
        }
        Cmd::Doctor => {
            println!("{}", json!({"ok": true, "command": "doctor", "data": tools::doctor_data()}));
            Ok(())
        }
        Cmd::Frame(a) => {
            let out = tools::frame_exec(a, None, None)?;
            if a.pretty {
                let text = serde_json::to_string_pretty(&out.data).unwrap_or_else(|_| "null".to_string());
                println!("{{\"ok\":true,\"command\":\"frame\",\"data\":{text}}}");
            } else {
                print_envelope(&out);
            }
            Ok(())
        }
        other => {
            let out = exec_cmd(other, None, None)?;
            print_envelope(&out);
            Ok(())
        }
    }
}

/// 点号形式的命令名（用于信封 `command` 字段与错误报告）。
pub fn command_name(cmd: &Cmd) -> String {
    let name: &str = match cmd {
        Cmd::Doc(d) => match &d.cmd {
            DocCmd::New { .. } => "doc.new",
            DocCmd::Info { .. } => "doc.info",
            DocCmd::Set { .. } => "doc.set",
            DocCmd::Audit { .. } => "doc.audit",
            DocCmd::Stats { .. } => "doc.stats",
        },
        Cmd::Layer(l) => match &l.cmd {
            LayerCmd::Add { .. } => "layer.add",
            LayerCmd::Set { .. } => "layer.set",
            LayerCmd::Del { .. } => "layer.del",
            LayerCmd::List { .. } => "layer.list",
            LayerCmd::Current { .. } => "layer.current",
        },
        Cmd::Draw(d) => return draw_name(&d.cmd),
        Cmd::Edit(e) => match &e.cmd {
            EditCmd::Move { .. } => "edit.move",
            EditCmd::Copy { .. } => "edit.copy",
            EditCmd::Rotate { .. } => "edit.rotate",
            EditCmd::Scale { .. } => "edit.scale",
            EditCmd::Mirror { .. } => "edit.mirror",
            EditCmd::Offset { .. } => "edit.offset",
            EditCmd::Trim { .. } => "edit.trim",
            EditCmd::Extend { .. } => "edit.extend",
            EditCmd::Fillet { .. } => "edit.fillet",
            EditCmd::Chamfer { .. } => "edit.chamfer",
            EditCmd::Array { .. } => "edit.array",
            EditCmd::Explode { .. } => "edit.explode",
            EditCmd::Set { .. } => "edit.set",
            EditCmd::Erase { .. } => "edit.erase",
        },
        Cmd::Block(b) => match &b.cmd {
            BlockCmd::Define { .. } => "block.define",
            BlockCmd::Insert { .. } => "block.insert",
            BlockCmd::List { .. } => "block.list",
            BlockCmd::Explode { .. } => "block.explode",
        },
        Cmd::Constraint(c) => match &c.cmd {
            ConstraintCmd::Add { .. } => "constraint.add",
            ConstraintCmd::List { .. } => "constraint.list",
            ConstraintCmd::Remove { .. } => "constraint.remove",
            ConstraintCmd::Solve { .. } => "constraint.solve",
        },
        Cmd::Query(q) => match &q.cmd {
            QueryCmd::List { .. } => "query.list",
            QueryCmd::Get { .. } => "query.get",
            QueryCmd::Bbox { .. } => "query.bbox",
            QueryCmd::Measure { kind } => match kind {
                MeasureCmd::Distance { .. } => "query.measure.distance",
                MeasureCmd::Angle { .. } => "query.measure.angle",
                MeasureCmd::Area { .. } => "query.measure.area",
                MeasureCmd::Radius { .. } => "query.measure.radius",
                MeasureCmd::Perimeter { .. } => "query.measure.perimeter",
            },
            QueryCmd::Pick { .. } => "query.pick",
            QueryCmd::Snap { .. } => "query.snap",
            QueryCmd::TextSize { .. } => "query.text_size",
        },
        Cmd::View(v) => match &v.cmd {
            ViewCmd::Set { .. } => "view.set",
            ViewCmd::Extents { .. } => "view.extents",
            ViewCmd::Show { .. } => "view.show",
        },
        Cmd::Render(_) => "render",
        Cmd::Frame(_) => "frame",
        Cmd::Io(i) => match &i.cmd {
            IoCmd::Import { .. } => "io.import",
            IoCmd::Export { .. } => "io.export",
        },
        Cmd::History(h) => match &h.cmd {
            HistoryCmd::Undo { .. } => "history.undo",
            HistoryCmd::Redo { .. } => "history.redo",
            HistoryCmd::Log { .. } => "history.log",
        },
        Cmd::Apply(_) => "apply",
        Cmd::Run(_) => "run",
        Cmd::Shell(_) => "shell",
        Cmd::Ops(_) => "ops",
        Cmd::Version => "version",
        Cmd::Doctor => "doctor",
    };
    name.to_string()
}

fn draw_name(d: &DrawCmd) -> String {
    match d {
        DrawCmd::Line { .. } => "draw.line".into(),
        DrawCmd::Polyline { .. } => "draw.polyline".into(),
        DrawCmd::Rect { .. } => "draw.rect".into(),
        DrawCmd::Polygon { .. } => "draw.polygon".into(),
        DrawCmd::Circle { .. } => "draw.circle".into(),
        DrawCmd::Arc { .. } => "draw.arc".into(),
        DrawCmd::Ellipse { .. } => "draw.ellipse".into(),
        DrawCmd::Point { .. } => "draw.point".into(),
        DrawCmd::Text { .. } => "draw.text".into(),
        DrawCmd::Spline { .. } => "draw.spline".into(),
        DrawCmd::Solid { .. } => "draw.solid".into(),
        DrawCmd::Hatch { .. } => "draw.hatch".into(),
        DrawCmd::Dim { cmd } => match cmd {
            DimCmd::Linear(_) => "draw.dim_linear".into(),
            DimCmd::Aligned(_) => "draw.dim_aligned".into(),
            DimCmd::Radial(_) => "draw.dim_radial".into(),
            DimCmd::Diameter(_) => "draw.dim_diameter".into(),
            DimCmd::Angular(_) => "draw.dim_angular".into(),
            DimCmd::Chain(_) => "draw.dim_chain".into(),
        },
        DrawCmd::Leader { .. } => "draw.leader".into(),
        DrawCmd::CenterMark { .. } => "draw.center_mark".into(),
        DrawCmd::Datum { .. } => "draw.datum".into(),
        DrawCmd::SurfaceFinish { .. } => "draw.surface_finish".into(),
        DrawCmd::Fcf { .. } => "draw.fcf".into(),
        DrawCmd::Balloon { .. } => "draw.balloon".into(),
        DrawCmd::GridBubble { .. } => "draw.grid_bubble".into(),
        DrawCmd::LevelMark { .. } => "draw.level_mark".into(),
        DrawCmd::NorthArrow { .. } => "draw.north_arrow".into(),
        DrawCmd::ScaleBar { .. } => "draw.scale_bar".into(),
        DrawCmd::IndexSymbol { .. } => "draw.index_symbol".into(),
        DrawCmd::RevisionCloud { .. } => "draw.revision_cloud".into(),
        DrawCmd::PcbPad { .. } => "draw.pcb_pad".into(),
        DrawCmd::PcbVia { .. } => "draw.pcb_via".into(),
        DrawCmd::PcbTrace { .. } => "draw.pcb_trace".into(),
        DrawCmd::PcbPour { .. } => "draw.pcb_pour".into(),
        DrawCmd::PcbFootprint { .. } => "draw.pcb_footprint".into(),
    }
}

/// 把 JSON 文本参数解析后写入 op 参数表。
fn put_json_str(m: &mut Map<String, Value>, k: &str, v: &Option<String>) -> AppResult<()> {
    if let Some(s) = v {
        let val: Value = serde_json::from_str(s)
            .map_err(|e| AppError::bad_arg(format!("参数 '{k}' 不是合法 JSON：{e}（示例：{s}）")))?;
        m.insert(k.to_string(), val);
    }
    Ok(())
}

fn put_u32(m: &mut Map<String, Value>, k: &str, v: Option<u32>) {
    if let Some(x) = v {
        m.insert(k.to_string(), json!(x));
    }
}

// ============================================================================
// 执行上下文：文件打开 / 复用缓存文档
// ============================================================================

fn common_map(c: &Common) -> Map<String, Value> {
    let mut m = Map::new();
    c.apply(&mut m);
    m
}

fn put_str(m: &mut Map<String, Value>, k: &str, v: &Option<String>) {
    if let Some(x) = v {
        m.insert(k.to_string(), json!(x));
    }
}

fn put_f64(m: &mut Map<String, Value>, k: &str, v: Option<f64>) {
    if let Some(x) = v {
        m.insert(k.to_string(), json!(x));
    }
}

fn make_op(name: &str, mut m: Map<String, Value>) -> Value {
    m.insert("op".to_string(), json!(name));
    Value::Object(m)
}

/// 执行一条 op 型命令：从磁盘打开或复用缓存文档 → `exec_single` → 落盘（非缓存模式）。
/// 只读 op：不产生 undo 记录、不写回文件。
fn is_readonly_op(name: &str) -> bool {
    name.starts_with("query.")
        || matches!(name, "layer.list" | "block.list" | "constraint.list" | "view.show")
}

fn exec_op_cmd(name: &str, op: Value, file_arg: &Path, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let path = forced_path.unwrap_or(file_arg).to_path_buf();
    let readonly = is_readonly_op(name);
    match cached {
        Some(f) => {
            if readonly {
                let data = cadrs::app::exec_op(f, &op)?;
                return Ok(CmdOut { command: name.to_string(), data, dirty: false });
            }
            let data = exec_single(f, &op)?;
            Ok(CmdOut { command: name.to_string(), data, dirty: true })
        }
        None => {
            let mut f = DrawingFile::open(&path)?;
            if readonly {
                let data = cadrs::app::exec_op(&mut f, &op)?;
                return Ok(CmdOut { command: name.to_string(), data, dirty: false });
            }
            let mut data = exec_single(&mut f, &op)?;
            f.save(&path)?;
            if let Value::Object(m) = &mut data {
                m.insert("file".to_string(), json!(path.display().to_string()));
            }
            Ok(CmdOut { command: name.to_string(), data, dirty: false })
        }
    }
}

/// 以只读（或由闭包自行决定是否写回）方式拿到文档与真实路径。
fn with_doc<R>(file_arg: &Path, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>, f: impl FnOnce(&mut DrawingFile, &Path) -> AppResult<R>) -> AppResult<R> {
    let path = forced_path.unwrap_or(file_arg).to_path_buf();
    match cached {
        Some(d) => f(d, &path),
        None => {
            let mut d = DrawingFile::open(&path)?;
            f(&mut d, &path)
        }
    }
}

/// 把非 op 类命令（或特殊命令）统一分发。
pub fn exec_cmd(cmd: &Cmd, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    // ---------- 先处理特殊命令（不走 op 引擎） ----------
    match cmd {
        Cmd::Doc(d) => match &d.cmd {
            DocCmd::New { file, name, units } => return tools::doc_new(file, name.as_deref(), units.as_deref()),
            DocCmd::Info { file } => {
                return with_doc(file, cached, forced_path, |f, path| Ok(CmdOut { command: "doc.info".into(), data: tools::doc_info(f, path), dirty: false }));
            }
            DocCmd::Audit { file } => {
                return with_doc(file, cached, forced_path, |f, _| Ok(CmdOut { command: "doc.audit".into(), data: tools::doc_audit(f), dirty: false }));
            }
            DocCmd::Stats { file } => {
                return with_doc(file, cached, forced_path, |f, _| Ok(CmdOut { command: "doc.stats".into(), data: tools::doc_stats(f), dirty: false }));
            }
            DocCmd::Set { .. } => {}
        },
        Cmd::Render(a) => return tools::render_exec(a, cached, forced_path),
        Cmd::Frame(a) => return tools::frame_exec(a, cached, forced_path),
        Cmd::Io(i) => match &i.cmd {
            IoCmd::Import { .. } => return tools::io_import_exec(i, cached, forced_path),
            IoCmd::Export { .. } => return tools::io_export_exec(i, cached, forced_path),
        },
        Cmd::History(h) => return exec_history(&h.cmd, cached, forced_path),
        Cmd::Query(q) => match &q.cmd {
            QueryCmd::Measure { kind } => return tools::measure_exec(kind, cached, forced_path),
            QueryCmd::TextSize { text, height, width_factor, .. } => {
                let mut m = Map::new();
                m.insert("text".into(), json!(text));
                put_f64(&mut m, "height", *height);
                put_f64(&mut m, "width_factor", *width_factor);
                let op = make_op("query.text_size", m);
                let data = cadrs::app::text_size_report(&op)?;
                return Ok(CmdOut { command: "query.text_size".into(), data, dirty: false });
            }
            _ => {}
        },
        Cmd::Apply(a) => return exec_apply(a, cached, forced_path),
        Cmd::Run(_) | Cmd::Shell(_) | Cmd::Ops(_) | Cmd::Version | Cmd::Doctor => {
            return Err(AppError::usage("该命令不能作为子命令嵌套执行"));
        }
        _ => {}
    }

    // ---------- op 型命令 ----------
    let (name, op, file_arg): (&'static str, Value, &Path) = match cmd {
        Cmd::Doc(d) => match &d.cmd {
            DocCmd::Set { file, name, units } => {
                let mut m = Map::new();
                put_str(&mut m, "name", name);
                put_str(&mut m, "units", units);
                ("doc.set", make_op("doc.set", m), file.as_path())
            }
            _ => unreachable!(),
        },
        Cmd::Layer(l) => match &l.cmd {
            LayerCmd::Add { file, name, color, line_weight, line_type, z } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                put_str(&mut m, "color", color);
                put_f64(&mut m, "line_weight", *line_weight);
                put_str(&mut m, "line_type", line_type);
                put_f64(&mut m, "z", *z);
                ("layer.add", make_op("layer.add", m), file.as_path())
            }
            LayerCmd::Set { file, name, color, line_weight, line_type, z, visible, locked, frozen, new_name } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                put_str(&mut m, "color", color);
                put_f64(&mut m, "line_weight", *line_weight);
                put_str(&mut m, "line_type", line_type);
                put_f64(&mut m, "z", *z);
                for (k, v) in [("visible", visible), ("locked", locked), ("frozen", frozen)] {
                    if let Some(raw) = v {
                        match onoff(raw) {
                            Some(b) => {
                                m.insert(k.into(), json!(b));
                            }
                            None => return Err(AppError::usage(format!("--{k} 只接受 on / off（或 true / false），得到 '{raw}'"))),
                        }
                    }
                }
                put_str(&mut m, "new_name", new_name);
                ("layer.set", make_op("layer.set", m), file.as_path())
            }
            LayerCmd::Del { file, name, move_to, force } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                put_str(&mut m, "move_to", move_to);
                if *force {
                    m.insert("force".into(), json!(true));
                }
                ("layer.del", make_op("layer.del", m), file.as_path())
            }
            LayerCmd::List { file } => ("layer.list", make_op("layer.list", Map::new()), file.as_path()),
            LayerCmd::Current { file, name } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                ("layer.current", make_op("layer.current", m), file.as_path())
            }
        },
        Cmd::Draw(d) => draw_to_op(&d.cmd)?,
        Cmd::Edit(e) => edit_to_op(&e.cmd)?,
        Cmd::Block(b) => match &b.cmd {
            BlockCmd::Define { file, name, targets, base } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                m.insert("targets".into(), json!(targets));
                put_str(&mut m, "base", base);
                ("block.define", make_op("block.define", m), file.as_path())
            }
            BlockCmd::Insert { file, name, at, scale, scale_x, scale_y, rotation, common } => {
                let mut m = common_map(common);
                m.insert("name".into(), json!(name));
                m.insert("at".into(), json!(at));
                put_f64(&mut m, "scale", *scale);
                put_f64(&mut m, "scale_x", *scale_x);
                put_f64(&mut m, "scale_y", *scale_y);
                put_f64(&mut m, "rotation", *rotation);
                ("block.insert", make_op("block.insert", m), file.as_path())
            }
            BlockCmd::List { file } => ("block.list", make_op("block.list", Map::new()), file.as_path()),
            BlockCmd::Explode { file, target } => {
                let mut m = Map::new();
                m.insert("target".into(), json!(target));
                ("block.explode", make_op("block.explode", m), file.as_path())
            }
        },
        Cmd::Constraint(c) => match &c.cmd {
            ConstraintCmd::Add { file, kind, entities, value, fix } => {
                let mut m = Map::new();
                m.insert("type".into(), json!(kind));
                m.insert("entities".into(), json!(entities));
                put_f64(&mut m, "value", *value);
                put_str(&mut m, "fix", fix);
                ("constraint.add", make_op("constraint.add", m), file.as_path())
            }
            ConstraintCmd::List { file } => ("constraint.list", make_op("constraint.list", Map::new()), file.as_path()),
            ConstraintCmd::Remove { file, index } => {
                let mut m = Map::new();
                m.insert("index".into(), json!(index));
                ("constraint.remove", make_op("constraint.remove", m), file.as_path())
            }
            ConstraintCmd::Solve { file, max_iterations } => {
                let mut m = Map::new();
                if let Some(n) = max_iterations {
                    m.insert("max_iterations".into(), json!(n));
                }
                ("constraint.solve", make_op("constraint.solve", m), file.as_path())
            }
        },
        Cmd::Query(q) => match &q.cmd {
            QueryCmd::List { file, layer, entity_type } => {
                let mut m = Map::new();
                put_str(&mut m, "layer", layer);
                put_str(&mut m, "type", entity_type);
                ("query.list", make_op("query.list", m), file.as_path())
            }
            QueryCmd::Get { file, target } => {
                let mut m = Map::new();
                m.insert("target".into(), json!(target));
                ("query.get", make_op("query.get", m), file.as_path())
            }
            QueryCmd::Bbox { file, targets } => {
                let mut m = Map::new();
                if !targets.is_empty() {
                    m.insert("targets".into(), json!(targets));
                }
                ("query.bbox", make_op("query.bbox", m), file.as_path())
            }
            QueryCmd::Pick { file, at, tol, view, width, height } => {
                let mut m = Map::new();
                m.insert("at".into(), json!(at));
                put_f64(&mut m, "tol", *tol);
                put_str(&mut m, "view", view);
                put_f64(&mut m, "width", *width);
                put_f64(&mut m, "height", *height);
                ("query.pick", make_op("query.pick", m), file.as_path())
            }
            QueryCmd::Snap { file, at, radius, types, intersections, view, width, height } => {
                let mut m = Map::new();
                m.insert("at".into(), json!(at));
                put_f64(&mut m, "radius", *radius);
                put_str(&mut m, "types", types);
                if *intersections {
                    m.insert("intersections".into(), json!(true));
                }
                put_str(&mut m, "view", view);
                put_f64(&mut m, "width", *width);
                put_f64(&mut m, "height", *height);
                ("query.snap", make_op("query.snap", m), file.as_path())
            }
            QueryCmd::Measure { .. } => unreachable!("measure 已在特殊分支处理"),
            QueryCmd::TextSize { .. } => unreachable!("text-size 已在特殊分支处理"),
        },
        Cmd::View(v) => match &v.cmd {
            ViewCmd::Set { file, center, scale, window } => {
                let mut m = Map::new();
                put_str(&mut m, "center", center);
                put_f64(&mut m, "scale", *scale);
                put_str(&mut m, "window", window);
                ("view.set", make_op("view.set", m), file.as_path())
            }
            ViewCmd::Extents { file, width, height } => {
                let mut m = Map::new();
                put_f64(&mut m, "width", *width);
                put_f64(&mut m, "height", *height);
                ("view.extents", make_op("view.extents", m), file.as_path())
            }
            ViewCmd::Show { file } => ("view.show", make_op("view.show", Map::new()), file.as_path()),
        },
        _ => return Err(AppError::usage("该命令由顶层入口处理")),
    };
    exec_op_cmd(name, op, file_arg, cached, forced_path)
}

fn onoff(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" => Some(true),
        "off" | "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

fn draw_to_op(d: &DrawCmd) -> AppResult<(&'static str, Value, &Path)> {
    Ok(match d {
        DrawCmd::Line { file, from, to, common } => {
            let mut m = common_map(common);
            m.insert("from".into(), json!(from));
            m.insert("to".into(), json!(to));
            ("draw.line", make_op("draw.line", m), file.as_path())
        }
        DrawCmd::Polyline { file, points, closed, common } => {
            let mut m = common_map(common);
            m.insert("points".into(), json!(points));
            if *closed {
                m.insert("closed".into(), json!(true));
            }
            ("draw.polyline", make_op("draw.polyline", m), file.as_path())
        }
        DrawCmd::Rect { file, from, to, fillet, common } => {
            let mut m = common_map(common);
            m.insert("from".into(), json!(from));
            m.insert("to".into(), json!(to));
            put_f64(&mut m, "fillet", *fillet);
            ("draw.rect", make_op("draw.rect", m), file.as_path())
        }
        DrawCmd::Polygon { file, center, radius, sides, rotation, common } => {
            let mut m = common_map(common);
            m.insert("center".into(), json!(center));
            m.insert("radius".into(), json!(radius));
            m.insert("sides".into(), json!(sides));
            put_f64(&mut m, "rotation", *rotation);
            ("draw.polygon", make_op("draw.polygon", m), file.as_path())
        }
        DrawCmd::Circle { file, center, radius, diameter, common } => {
            let mut m = common_map(common);
            m.insert("center".into(), json!(center));
            put_f64(&mut m, "radius", *radius);
            put_f64(&mut m, "diameter", *diameter);
            ("draw.circle", make_op("draw.circle", m), file.as_path())
        }
        DrawCmd::Arc { file, center, radius, start, end, cw, three_p, common } => {
            let mut m = common_map(common);
            if let Some(pts) = three_p {
                if pts.len() != 3 {
                    return Err(AppError::bad_arg("--3p 需要恰好 3 个点：P1 P2 P3"));
                }
                m.insert("p1".into(), json!(pts[0]));
                m.insert("p2".into(), json!(pts[1]));
                m.insert("p3".into(), json!(pts[2]));
            } else {
                let c = center.as_ref().ok_or_else(|| AppError::bad_arg("draw arc 需要 --center X,Y（或使用 --3p P1 P2 P3）"))?;
                let r = radius.ok_or_else(|| AppError::bad_arg("draw arc 需要 --radius R"))?;
                let s = start.ok_or_else(|| AppError::bad_arg("draw arc 需要 --start DEG"))?;
                let e = end.ok_or_else(|| AppError::bad_arg("draw arc 需要 --end DEG"))?;
                m.insert("center".into(), json!(c));
                m.insert("radius".into(), json!(r));
                m.insert("start".into(), json!(s));
                m.insert("end".into(), json!(e));
                if *cw {
                    m.insert("cw".into(), json!(true));
                }
            }
            ("draw.arc", make_op("draw.arc", m), file.as_path())
        }
        DrawCmd::Ellipse { file, center, rx, ry, rotation, common } => {
            let mut m = common_map(common);
            m.insert("center".into(), json!(center));
            m.insert("rx".into(), json!(rx));
            m.insert("ry".into(), json!(ry));
            put_f64(&mut m, "rotation", *rotation);
            ("draw.ellipse", make_op("draw.ellipse", m), file.as_path())
        }
        DrawCmd::Point { file, at, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            ("draw.point", make_op("draw.point", m), file.as_path())
        }
        DrawCmd::Text { file, at, text, height, rotation, align, width_factor, bold, italic, underline, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("text".into(), json!(text));
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "rotation", *rotation);
            put_str(&mut m, "align", align);
            put_f64(&mut m, "width_factor", *width_factor);
            if *bold {
                m.insert("bold".into(), json!(true));
            }
            if *italic {
                m.insert("italic".into(), json!(true));
            }
            if *underline {
                m.insert("underline".into(), json!(true));
            }
            ("draw.text", make_op("draw.text", m), file.as_path())
        }
        DrawCmd::Spline { file, points, common } => {
            let mut m = common_map(common);
            m.insert("points".into(), json!(points));
            ("draw.spline", make_op("draw.spline", m), file.as_path())
        }
        DrawCmd::Solid { file, points, common } => {
            let mut m = common_map(common);
            m.insert("points".into(), json!(points));
            ("draw.solid", make_op("draw.solid", m), file.as_path())
        }
        DrawCmd::Hatch { file, boundary, hole, pattern, scale, angle, common } => {
            let mut m = common_map(common);
            m.insert("boundary".into(), json!(boundary));
            if !hole.is_empty() {
                m.insert("holes".into(), json!(hole));
            }
            put_str(&mut m, "pattern", pattern);
            put_f64(&mut m, "scale", *scale);
            put_f64(&mut m, "angle", *angle);
            ("draw.hatch", make_op("draw.hatch", m), file.as_path())
        }
        DrawCmd::Dim { cmd } => match cmd {
            DimCmd::Linear(a) | DimCmd::Aligned(a) => {
                let mut m = common_map(&a.common);
                m.insert("p1".into(), json!(a.p1));
                m.insert("p2".into(), json!(a.p2));
                put_str(&mut m, "at", &a.at);
                put_f64(&mut m, "text_height", a.text_height);
                put_str(&mut m, "text", &a.text);
                put_str(&mut m, "prefix", &a.prefix);
                put_str(&mut m, "suffix", &a.suffix);
                let name = if matches!(cmd, DimCmd::Linear(_)) { "draw.dim_linear" } else { "draw.dim_aligned" };
                (name, make_op(name, m), a.file.as_path())
            }
            DimCmd::Radial(a) => {
                let mut m = common_map(&a.common);
                m.insert("center".into(), json!(a.center));
                put_str(&mut m, "point", &a.point);
                put_f64(&mut m, "radius", a.radius);
                put_f64(&mut m, "text_height", a.text_height);
                put_str(&mut m, "text", &a.text);
                put_str(&mut m, "prefix", &a.prefix);
                put_str(&mut m, "suffix", &a.suffix);
                ("draw.dim_radial", make_op("draw.dim_radial", m), a.file.as_path())
            }
            DimCmd::Diameter(a) => {
                let mut m = common_map(&a.common);
                m.insert("center".into(), json!(a.center));
                put_str(&mut m, "point", &a.point);
                put_f64(&mut m, "radius", a.radius);
                put_f64(&mut m, "text_height", a.text_height);
                put_str(&mut m, "text", &a.text);
                put_str(&mut m, "prefix", &a.prefix);
                put_str(&mut m, "suffix", &a.suffix);
                ("draw.dim_diameter", make_op("draw.dim_diameter", m), a.file.as_path())
            }
            DimCmd::Angular(a) => {
                let mut m = common_map(&a.common);
                m.insert("vertex".into(), json!(a.vertex));
                m.insert("p1".into(), json!(a.p1));
                m.insert("p2".into(), json!(a.p2));
                put_f64(&mut m, "text_height", a.text_height);
                put_str(&mut m, "text", &a.text);
                put_str(&mut m, "prefix", &a.prefix);
                put_str(&mut m, "suffix", &a.suffix);
                ("draw.dim_angular", make_op("draw.dim_angular", m), a.file.as_path())
            }
            DimCmd::Chain(a) => {
                let mut m = common_map(&a.common);
                m.insert("points".into(), json!(a.points));
                put_str(&mut m, "at", &a.at);
                put_f64(&mut m, "offset", a.offset);
                put_f64(&mut m, "text_height", a.text_height);
                put_str(&mut m, "prefix", &a.prefix);
                put_str(&mut m, "suffix", &a.suffix);
                ("draw.dim_chain", make_op("draw.dim_chain", m), a.file.as_path())
            }
        },
        DrawCmd::Leader { file, points, text, height, common } => {
            let mut m = common_map(common);
            m.insert("points".into(), json!(points));
            m.insert("text".into(), json!(text));
            put_f64(&mut m, "height", *height);
            ("draw.leader", make_op("draw.leader", m), file.as_path())
        }
        DrawCmd::CenterMark { file, center, radius, size, extend, common } => {
            let mut m = common_map(common);
            m.insert("center".into(), json!(center));
            put_f64(&mut m, "radius", *radius);
            put_f64(&mut m, "size", *size);
            put_f64(&mut m, "extend", *extend);
            ("draw.center_mark", make_op("draw.center_mark", m), file.as_path())
        }
        DrawCmd::Datum { file, letter, point, direction, frame_at, box_size, distance, height, common } => {
            let mut m = common_map(common);
            m.insert("letter".into(), json!(letter));
            m.insert("point".into(), json!(point));
            put_str(&mut m, "direction", direction);
            put_str(&mut m, "frame_at", frame_at);
            put_f64(&mut m, "box_size", *box_size);
            put_f64(&mut m, "distance", *distance);
            put_f64(&mut m, "height", *height);
            ("draw.datum", make_op("draw.datum", m), file.as_path())
        }
        DrawCmd::SurfaceFinish { file, at, value, ra, height, angle, removed, no_shelf, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            put_str(&mut m, "value", value);
            put_f64(&mut m, "ra", *ra);
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "angle", *angle);
            if *removed {
                m.insert("removed".into(), json!(true));
            }
            if *no_shelf {
                m.insert("shelf".into(), json!(false));
            }
            ("draw.surface_finish", make_op("draw.surface_finish", m), file.as_path())
        }
        DrawCmd::Fcf { file, at, symbol, tolerance, datums, points, height, no_arrow, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("symbol".into(), json!(symbol));
            m.insert("tolerance".into(), json!(tolerance));
            put_str(&mut m, "datums", datums);
            put_str(&mut m, "points", points);
            put_f64(&mut m, "height", *height);
            if *no_arrow {
                m.insert("arrow".into(), json!(false));
            }
            ("draw.fcf", make_op("draw.fcf", m), file.as_path())
        }
        DrawCmd::Balloon { file, at, number, text, points, height, radius, no_arrow, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            put_str(&mut m, "number", number);
            put_str(&mut m, "text", text);
            put_str(&mut m, "points", points);
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "radius", *radius);
            if *no_arrow {
                m.insert("arrow".into(), json!(false));
            }
            ("draw.balloon", make_op("draw.balloon", m), file.as_path())
        }
        DrawCmd::GridBubble { file, at, label, radius, height, tail, direction, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("label".into(), json!(label));
            put_f64(&mut m, "radius", *radius);
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "tail", *tail);
            put_str(&mut m, "direction", direction);
            ("draw.grid_bubble", make_op("draw.grid_bubble", m), file.as_path())
        }
        DrawCmd::LevelMark { file, at, value, height, side, shelf_length, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("value".into(), json!(value));
            put_f64(&mut m, "height", *height);
            put_str(&mut m, "side", side);
            put_f64(&mut m, "shelf_length", *shelf_length);
            ("draw.level_mark", make_op("draw.level_mark", m), file.as_path())
        }
        DrawCmd::NorthArrow { file, at, radius, angle, label, height, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            put_f64(&mut m, "radius", *radius);
            put_f64(&mut m, "angle", *angle);
            put_str(&mut m, "label", label);
            put_f64(&mut m, "height", *height);
            ("draw.north_arrow", make_op("draw.north_arrow", m), file.as_path())
        }
        DrawCmd::ScaleBar { file, at, segment, count, height, text_height, labels, step, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("segment".into(), json!(segment));
            put_f64(&mut m, "count", *count);
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "text_height", *text_height);
            put_str(&mut m, "labels", labels);
            put_f64(&mut m, "step", *step);
            ("draw.scale_bar", make_op("draw.scale_bar", m), file.as_path())
        }
        DrawCmd::IndexSymbol { file, at, top, bottom, points, height, radius, no_arrow, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("top".into(), json!(top));
            put_str(&mut m, "bottom", bottom);
            put_str(&mut m, "points", points);
            put_f64(&mut m, "height", *height);
            put_f64(&mut m, "radius", *radius);
            if *no_arrow {
                m.insert("arrow".into(), json!(false));
            }
            ("draw.index_symbol", make_op("draw.index_symbol", m), file.as_path())
        }
        DrawCmd::RevisionCloud { file, from, to, points, radius, common } => {
            let mut m = common_map(common);
            put_str(&mut m, "from", from);
            put_str(&mut m, "to", to);
            put_str(&mut m, "points", points);
            put_f64(&mut m, "radius", *radius);
            ("draw.revision_cloud", make_op("draw.revision_cloud", m), file.as_path())
        }
        DrawCmd::PcbPad { file, at, size, shape, radius, rotation, drill, outline_layer, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            m.insert("size".into(), json!(size));
            put_str(&mut m, "shape", shape);
            put_f64(&mut m, "radius", *radius);
            put_f64(&mut m, "rotation", *rotation);
            put_f64(&mut m, "drill", *drill);
            put_str(&mut m, "outline_layer", outline_layer);
            ("draw.pcb_pad", make_op("draw.pcb_pad", m), file.as_path())
        }
        DrawCmd::PcbVia { file, at, pad, drill, kind, outline_layer, common } => {
            let mut m = common_map(common);
            m.insert("at".into(), json!(at));
            put_f64(&mut m, "pad", *pad);
            put_f64(&mut m, "drill", *drill);
            put_str(&mut m, "kind", kind);
            put_str(&mut m, "outline_layer", outline_layer);
            ("draw.pcb_via", make_op("draw.pcb_via", m), file.as_path())
        }
        DrawCmd::PcbTrace { file, points, width, closed, cap, joint, common } => {
            let mut m = common_map(common);
            m.insert("points".into(), json!(points));
            m.insert("width".into(), json!(width));
            if *closed {
                m.insert("closed".into(), json!(true));
            }
            put_str(&mut m, "cap", cap);
            put_str(&mut m, "joint", joint);
            ("draw.pcb_trace", make_op("draw.pcb_trace", m), file.as_path())
        }
        DrawCmd::PcbPour { file, boundary, pattern, scale, angle, clearance, holes, keepouts, thermals, common } => {
            let mut m = common_map(common);
            m.insert("boundary".into(), json!(boundary));
            put_str(&mut m, "pattern", pattern);
            put_f64(&mut m, "scale", *scale);
            put_f64(&mut m, "angle", *angle);
            put_f64(&mut m, "clearance", *clearance);
            put_json_str(&mut m, "holes", holes)?;
            put_json_str(&mut m, "keepouts", keepouts)?;
            put_json_str(&mut m, "thermals", thermals)?;
            ("draw.pcb_pour", make_op("draw.pcb_pour", m), file.as_path())
        }
        DrawCmd::PcbFootprint {
            file,
            kind,
            at,
            rotation,
            scale,
            body,
            pad,
            pitch,
            gap,
            preset,
            pins,
            pins_left,
            pins_right,
            row_gap,
            center_pad,
            thermal_vias,
            rows,
            cols,
            depopulate,
            depop_center,
            fanout,
            anchor,
            body_depth,
            polarity,
            courtyard_margin,
            outline_layer,
            silk_layer,
            courtyard_layer,
            via_layer,
            refdes,
            refdes_layer,
            refdes_height,
            refdes_side,
            refdes_at,
            common,
        } => {
            let mut m = common_map(common);
            m.insert("kind".into(), json!(kind));
            m.insert("at".into(), json!(at));
            put_f64(&mut m, "rotation", *rotation);
            put_f64(&mut m, "scale", *scale);
            put_str(&mut m, "body", body);
            put_str(&mut m, "pad", pad);
            put_f64(&mut m, "pitch", *pitch);
            put_f64(&mut m, "gap", *gap);
            put_str(&mut m, "preset", preset);
            put_u32(&mut m, "pins", *pins);
            put_u32(&mut m, "pins_left", *pins_left);
            put_u32(&mut m, "pins_right", *pins_right);
            put_f64(&mut m, "row_gap", *row_gap);
            put_str(&mut m, "center_pad", center_pad);
            put_json_str(&mut m, "thermal_vias", thermal_vias)?;
            put_u32(&mut m, "rows", *rows);
            put_u32(&mut m, "cols", *cols);
            put_json_str(&mut m, "depopulate", depopulate)?;
            put_json_str(&mut m, "depop_center", depop_center)?;
            put_json_str(&mut m, "fanout", fanout)?;
            put_str(&mut m, "anchor", anchor);
            put_f64(&mut m, "body_depth", *body_depth);
            if *polarity {
                m.insert("polarity".into(), json!(true));
            }
            put_f64(&mut m, "courtyard_margin", *courtyard_margin);
            put_str(&mut m, "outline_layer", outline_layer);
            put_str(&mut m, "silk_layer", silk_layer);
            put_str(&mut m, "courtyard_layer", courtyard_layer);
            put_str(&mut m, "via_layer", via_layer);
            put_str(&mut m, "refdes", refdes);
            put_str(&mut m, "refdes_layer", refdes_layer);
            put_f64(&mut m, "refdes_height", *refdes_height);
            put_str(&mut m, "refdes_side", refdes_side);
            put_str(&mut m, "refdes_at", refdes_at);
            ("draw.pcb_footprint", make_op("draw.pcb_footprint", m), file.as_path())
        }
    })
}

fn edit_to_op(e: &EditCmd) -> AppResult<(&'static str, Value, &Path)> {
    Ok(match e {
        EditCmd::Move { file, targets, by, to, as_name } | EditCmd::Copy { file, targets, by, to, as_name } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            put_str(&mut m, "by", by);
            put_str(&mut m, "to", to);
            put_str(&mut m, "as", as_name);
            let name = if matches!(e, EditCmd::Move { .. }) { "edit.move" } else { "edit.copy" };
            (name, make_op(name, m), file.as_path())
        }
        EditCmd::Rotate { file, targets, center, angle } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            m.insert("center".into(), json!(center));
            m.insert("angle".into(), json!(angle));
            ("edit.rotate", make_op("edit.rotate", m), file.as_path())
        }
        EditCmd::Scale { file, targets, center, factor } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            m.insert("center".into(), json!(center));
            m.insert("factor".into(), json!(factor));
            ("edit.scale", make_op("edit.scale", m), file.as_path())
        }
        EditCmd::Mirror { file, targets, axis } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            m.insert("axis".into(), json!(axis));
            ("edit.mirror", make_op("edit.mirror", m), file.as_path())
        }
        EditCmd::Offset { file, targets, distance, side } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            m.insert("distance".into(), json!(distance));
            put_str(&mut m, "side", side);
            ("edit.offset", make_op("edit.offset", m), file.as_path())
        }
        EditCmd::Trim { file, target, at } => {
            let mut m = Map::new();
            m.insert("target".into(), json!(target));
            m.insert("at".into(), json!(at));
            ("edit.trim", make_op("edit.trim", m), file.as_path())
        }
        EditCmd::Extend { file, target, by, end } => {
            let mut m = Map::new();
            m.insert("target".into(), json!(target));
            put_f64(&mut m, "by", *by);
            put_str(&mut m, "end", end);
            ("edit.extend", make_op("edit.extend", m), file.as_path())
        }
        EditCmd::Fillet { file, t1, t2, radius, as_name } => {
            let mut m = Map::new();
            m.insert("t1".into(), json!(t1));
            m.insert("t2".into(), json!(t2));
            m.insert("radius".into(), json!(radius));
            put_str(&mut m, "as", as_name);
            ("edit.fillet", make_op("edit.fillet", m), file.as_path())
        }
        EditCmd::Chamfer { file, t1, t2, d1, d2, distance, as_name } => {
            let mut m = Map::new();
            m.insert("t1".into(), json!(t1));
            m.insert("t2".into(), json!(t2));
            put_f64(&mut m, "d1", *d1);
            put_f64(&mut m, "d2", *d2);
            put_f64(&mut m, "distance", *distance);
            put_str(&mut m, "as", as_name);
            ("edit.chamfer", make_op("edit.chamfer", m), file.as_path())
        }
        EditCmd::Array { file, targets, rows, cols, spacing, polar, center, count, angle } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            if let Some(r) = rows {
                m.insert("rows".into(), json!(r));
            }
            if let Some(c) = cols {
                m.insert("cols".into(), json!(c));
            }
            put_str(&mut m, "spacing", spacing);
            if *polar {
                m.insert("polar".into(), json!(true));
            }
            put_str(&mut m, "center", center);
            if let Some(n) = count {
                m.insert("count".into(), json!(n));
            }
            put_f64(&mut m, "angle", *angle);
            ("edit.array", make_op("edit.array", m), file.as_path())
        }
        EditCmd::Explode { file, targets } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            ("edit.explode", make_op("edit.explode", m), file.as_path())
        }
        EditCmd::Set { file, targets, layer, color, linetype } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            put_str(&mut m, "layer", layer);
            put_str(&mut m, "color", color);
            put_str(&mut m, "linetype", linetype);
            ("edit.set", make_op("edit.set", m), file.as_path())
        }
        EditCmd::Erase { file, targets } => {
            let mut m = Map::new();
            m.insert("targets".into(), json!(targets));
            ("edit.erase", make_op("edit.erase", m), file.as_path())
        }
    })
}

// ============================================================================
// history / apply
// ============================================================================

fn exec_history(h: &HistoryCmd, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let (file, is_cached) = (cached.is_some(), cached);
    match h {
        HistoryCmd::Undo { file: farg, steps } | HistoryCmd::Redo { file: farg, steps } => {
            let undo = matches!(h, HistoryCmd::Undo { .. });
            let out = with_doc(farg, is_cached, forced_path, |f, path| {
                let n_req = steps.unwrap_or(1).max(1);
                let n = if undo { f.undo(n_req) } else { f.redo(n_req) };
                if n > 0 && !file {
                    f.save(path)?;
                }
                let cmd = if undo { "history.undo" } else { "history.redo" };
                let mut data = json!({
                    "steps": n,
                    "entities": f.doc.entity_count(),
                    "undo_depth": f.cli.undo.len(),
                    "redo_depth": f.cli.redo.len(),
                });
                if !file {
                    data["file"] = json!(path.display().to_string());
                }
                Ok(CmdOut { command: cmd.to_string(), data, dirty: n > 0 && file })
            })?;
            Ok(out)
        }
        HistoryCmd::Log { file: farg } => with_doc(farg, is_cached, forced_path, |f, _| {
            let undo: Vec<&str> = f.cli.undo.labels();
            let redo: Vec<&str> = f.cli.redo.labels();
            Ok(CmdOut {
                command: "history.log".into(),
                data: json!({"undo_depth": undo.len(), "redo_depth": redo.len(), "undo": undo, "redo": redo}),
                dirty: false,
            })
        }),
    }
}

fn exec_apply(a: &ApplyArgs, cached: Option<&mut DrawingFile>, forced_path: Option<&Path>) -> AppResult<CmdOut> {
    let src = if a.ops == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| AppError::io(format!("读取 stdin 失败: {e}")))?;
        s
    } else {
        std::fs::read_to_string(&a.ops).map_err(|e| AppError::io(format!("读取 ops 文件 '{}' 失败: {e}", a.ops)))?
    };
    let value: Value = serde_json::from_str(&src).map_err(|e| AppError::format(format!("ops JSON 解析失败: {e}")))?;
    let ops = parse_ops_value(&value)?;
    let path = forced_path.unwrap_or(&a.file).to_path_buf();
    match cached {
        Some(f) => {
            let data = exec_batch(f, &ops)?;
            Ok(CmdOut { command: "apply".into(), data, dirty: !a.dry_run })
        }
        None => {
            let mut f = DrawingFile::open(&path)?;
            let mut data = exec_batch(&mut f, &ops)?;
            if !a.dry_run {
                f.save(&path)?;
                if let Value::Object(m) = &mut data {
                    m.insert("file".to_string(), json!(path.display().to_string()));
                }
            }
            Ok(CmdOut { command: "apply".into(), data, dirty: false })
        }
    }
}

// ============================================================================
// run / shell：文本命令 → 复用 clap 命令树
// ============================================================================

/// 把一行脚本拆成参数：支持双引号包裹含空格的参数（`\"` 转义引号）。
pub fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut has_token = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quote {
            match c {
                '"' => in_quote = false,
                '\\' => {
                    if let Some(&n) = chars.peek() {
                        if n == '"' || n == '\\' {
                            cur.push(n);
                            chars.next();
                        } else {
                            cur.push('\\');
                        }
                    } else {
                        cur.push('\\');
                    }
                }
                _ => cur.push(c),
            }
        } else {
            match c {
                '"' => {
                    in_quote = true;
                    has_token = true;
                }
                c if c.is_whitespace() => {
                    if has_token {
                        out.push(std::mem::take(&mut cur));
                        has_token = false;
                    }
                }
                _ => {
                    cur.push(c);
                    has_token = true;
                }
            }
        }
    }
    if in_quote {
        return Err("未闭合的双引号".to_string());
    }
    if has_token {
        out.push(cur);
    }
    Ok(out)
}

/// 若该命令的叶子子命令带 `<FILE>` 位置参数，则把 `file` 插入到叶子命令名之后。
pub fn rewrite_with_file(tokens: &[String], file: &Path) -> Vec<String> {
    let mut cmd = Cli::command();
    let mut i = 0usize;
    while i < tokens.len() {
        let mut next: Option<clap::Command> = None;
        for sub in cmd.get_subcommands() {
            if sub.get_name() == tokens[i] || sub.get_all_aliases().any(|a| a == tokens[i]) {
                next = Some(sub.clone());
                break;
            }
        }
        match next {
            Some(sub) => {
                cmd = sub;
                i += 1;
            }
            None => break,
        }
    }
    let needs_file = cmd.get_positionals().any(|p| p.get_id() == "file");
    if !needs_file {
        return tokens.to_vec();
    }
    let mut out: Vec<String> = tokens[..i].to_vec();
    out.push(file.to_string_lossy().to_string());
    out.extend_from_slice(&tokens[i..]);
    out
}

fn parse_cli(args: &[String]) -> AppResult<Cli> {
    let mut argv: Vec<String> = Vec::with_capacity(args.len() + 1);
    argv.push("cadrs".to_string());
    argv.extend_from_slice(args);
    Cli::try_parse_from(&argv).map_err(|e| {
        let msg = e.render().to_string();
        let first = msg.lines().next().unwrap_or("invalid arguments").trim().to_string();
        AppError::usage(first)
    })
}

fn cmd_run(a: &RunArgs) -> AppResult<()> {
    let mut file = DrawingFile::open(&a.file)?;
    let script = std::fs::read_to_string(&a.script).map_err(|e| AppError::io(format!("读取脚本 '{}' 失败: {e}", a.script.display())))?;
    let mut steps = 0usize;
    let mut dirty = false;
    for (idx, raw) in script.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tokens = tokenize(line).map_err(|m| AppError::usage(format!("第 {line_no} 行: {m}")))?;
        if tokens.is_empty() {
            continue;
        }
        let rewritten = rewrite_with_file(&tokens, &a.file);
        let cli = parse_cli(&rewritten).map_err(|mut e| {
            e.message = format!("第 {line_no} 行: {}", e.message);
            e
        })?;
        if matches!(cli.cmd, Cmd::Run(_) | Cmd::Shell(_)) {
            return Err(AppError::usage(format!("第 {line_no} 行: 脚本中不能嵌套 run / shell")));
        }
        match exec_cmd(&cli.cmd, Some(&mut file), Some(&a.file)) {
            Ok(out) => {
                dirty |= out.dirty;
                steps += 1;
            }
            Err(mut e) => {
                // 出错时把此前成功的步骤落盘，再报告失败行
                if dirty {
                    let _ = file.save(&a.file);
                }
                e.message = format!("第 {line_no} 行 (`{line}`): {}", e.message);
                if e.hint.is_none() {
                    e.hint = Some(format!("脚本 {} 在第 {line_no} 行停止，之前成功的 {steps} 步已保存", a.script.display()));
                }
                return Err(e);
            }
        }
    }
    // 整段脚本只写一次盘（不再每行都序列化整份图纸）
    if dirty {
        file.save(&a.file)?;
    }
    let data = json!({
        "steps": steps,
        "entities": file.doc.entity_count(),
        "layers": file.doc.layer_count(),
        "file": a.file.display().to_string(),
        "script": a.script.display().to_string(),
    });
    println!("{}", json!({"ok": true, "command": "run", "data": data}));
    Ok(())
}

const SHELL_HELP: &str = "可用命令示例（不需要写文件路径）：\n  \
  layer add WALL --color \"#cc3333\"\n  \
  draw line --from 0,0 --to 100,0 --as wall1\n  \
  draw rect --from 0,0 --to 100,60 --layer WALL --as room\n  \
  edit move room --by 10,0\n  \
  query list\n  \
  render -o out.png\n  \
  ! {\"ops\":[{\"op\":\"draw.circle\",\"center\":[50,30],\"radius\":10}]}\n  \
  help / quit / exit";

fn cmd_shell(a: &ShellArgs) -> AppResult<()> {
    let mut file = DrawingFile::open(&a.file)?;
    let stdin = std::io::stdin();
    eprintln!(
        "cadrs shell {} — 版本 {}；输入命令（不含文件路径），help 查看示例，quit / exit 退出",
        a.file.display(),
        env!("CARGO_PKG_VERSION")
    );
    loop {
        eprint!("cadrs> ");
        let _ = std::io::stderr().flush();
        let mut line = String::new();
        let n = stdin.lock().read_line(&mut line).map_err(|e| AppError::io(format!("读取输入失败: {e}")))?;
        if n == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if matches!(line, "quit" | "exit" | ".quit" | ".exit") {
            break;
        }
        if matches!(line, "help" | "?" | ".help") {
            eprintln!("{SHELL_HELP}");
            continue;
        }
        let result: AppResult<CmdOut> = (|| {
            if let Some(rest) = line.strip_prefix('!') {
                let mut value: Value = serde_json::from_str(rest.trim()).map_err(|e| AppError::format(format!("ops JSON 解析失败: {e}")))?;
                // 允许单个 op 对象：`! {"op":"draw.circle",...}` 等价于 `[ {...} ]`
                if let Value::Object(m) = &value {
                    if !m.contains_key("ops") && m.contains_key("op") {
                        value = Value::Array(vec![value]);
                    }
                }
                let ops = parse_ops_value(&value)?;
                let data = exec_batch(&mut file, &ops)?;
                return Ok(CmdOut { command: "apply".into(), data, dirty: true });
            }
            let tokens = tokenize(line).map_err(AppError::usage)?;
            if tokens.is_empty() {
                return Err(AppError::usage("空命令"));
            }
            let rewritten = rewrite_with_file(&tokens, &a.file);
            let cli = parse_cli(&rewritten)?;
            if matches!(cli.cmd, Cmd::Run(_) | Cmd::Shell(_)) {
                return Err(AppError::usage("shell 中不能嵌套 run / shell"));
            }
            exec_cmd(&cli.cmd, Some(&mut file), Some(&a.file))
        })();
        match result {
            Ok(out) => {
                if out.dirty {
                    if let Err(e) = file.save(&a.file) {
                        println!("{}", json!({"ok": false, "command": out.command, "error": e}));
                        continue;
                    }
                }
                print_envelope(&out);
            }
            Err(e) => {
                let code = if e.code == E_USAGE { E_USAGE } else { e.code.as_str() };
                let _ = code;
                println!("{}", json!({"ok": false, "command": "shell", "error": e}));
            }
        }
    }
    Ok(())
}

/// 保留：E_IO 在错误映射里使用（避免未使用告警）。
#[allow(dead_code)]
fn _io_error(msg: &str) -> AppError {
    AppError::new(E_IO, msg)
}