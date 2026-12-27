//! `cadrs` 命令行端到端集成测试。
//!
//! 不引入任何额外的测试依赖：用标准库 `Command` 驱动 `CARGO_BIN_EXE_cadrs`，
//! 用 `serde_json` 解析每一行 JSON 输出。每个测试在系统临时目录下拥有独立的沙箱目录。

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

const BIN: &str = env!("CARGO_BIN_EXE_cadrs");

/// 临时沙箱：每个测试一个目录，Drop 时清理。
struct Sb {
    dir: PathBuf,
}

impl Sb {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("cadrs_cli_test_{}_{}_{}", tag, std::process::id(), n));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create sandbox dir");
        Sb { dir }
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(&p, content).expect("write sandbox file");
        p
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).expect("read sandbox file")
    }

    fn run(&self, args: &[&str]) -> Run {
        self.run_with_stdin(args, None)
    }

    fn run_with_stdin(&self, args: &[&str], input: Option<&str>) -> Run {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .current_dir(&self.dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = cmd.spawn().unwrap_or_else(|e| panic!("spawn {BIN}: {e}"));
        if let Some(text) = input {
            child
                .stdin
                .as_mut()
                .expect("stdin piped")
                .write_all(text.as_bytes())
                .expect("write stdin");
        }
        let out = child.wait_with_output().expect("wait for cadrs");
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        }
    }
}

impl Drop for Sb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    /// 把 stdout 的最后一行非空文本解析为 JSON。
    fn json(&self) -> Value {
        let line = self
            .stdout
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_else(|| panic!("stdout 为空 (exit={}, stderr={})", self.code, self.stderr));
        serde_json::from_str(line).unwrap_or_else(|e| panic!("stdout 不是合法 JSON: {e}\nline={line}\nstderr={}", self.stderr))
    }

    fn data(&self) -> Value {
        let j = self.json();
        assert_eq!(j["ok"], Value::Bool(true), "命令失败: {j}\nstderr={}", self.stderr);
        assert_eq!(self.code, 0, "退出码应为 0，实际 {}\n{j}", self.code);
        j["data"].clone()
    }

    /// 解析“裸 JSON”输出（如 `cadrs ops` 直接打印目录数组，不包信封）。
    fn raw_json(&self) -> Value {
        assert_eq!(self.code, 0, "命令失败: stderr={}\nstdout={}", self.stderr, self.stdout);
        serde_json::from_str(self.stdout.trim()).unwrap_or_else(|e| panic!("stdout 不是合法 JSON: {e}\nstdout={}", self.stdout))
    }

    fn err_code(&self) -> String {
        let j = self.json();
        assert_eq!(j["ok"], Value::Bool(false), "期望失败但成功: {j}");
        assert_ne!(self.code, 0, "失败时退出码不应为 0");
        j["error"]["code"].as_str().unwrap_or("<missing code>").to_string()
    }

    fn err_json(&self) -> Value {
        let j = self.json();
        assert_eq!(j["ok"], Value::Bool(false), "期望失败但成功: {j}");
        j["error"].clone()
    }
}

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("不是数值: {v}"))
}

/// 新建一张空图纸，返回沙箱。
fn new_drawing(tag: &str) -> (Sb, &'static str) {
    let sb = Sb::new(tag);
    sb.run(&["doc", "new", "plan.cadr"]).data();
    (sb, "plan.cadr")
}

// ============================================================================
// 系统级：version / doctor / help / ops
// ============================================================================

#[test]
fn version_matches_crate() {
    let sb = Sb::new("version");
    let d = sb.run(&["version"]).data();
    assert_eq!(d["name"], "cadrs");
    assert_eq!(d["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(d["version"], "2026.0.1227");
}

#[test]
fn doctor_reports_features_and_ops() {
    let sb = Sb::new("doctor");
    let d = sb.run(&["doctor"]).data();
    assert_eq!(d["ok"], true);
    assert_eq!(d["features"]["cli"], true);
    assert_eq!(d["features"]["ffi"], true);
    assert_eq!(d["features"]["boolean"], true);
    assert!(d["ops"].as_u64().unwrap() >= 50);
    let formats = d["formats"]["write"].as_array().unwrap();
    for f in ["dxf", "svg", "png", "json"] {
        assert!(formats.iter().any(|x| x == f), "缺少写出格式 {f}");
    }
}

#[test]
fn help_exits_zero_and_unknown_option_is_usage_error() {
    let sb = Sb::new("help");
    let help = sb.run(&["--help"]);
    assert_eq!(help.code, 0, "stderr={}", help.stderr);
    assert!(help.stdout.contains("Usage") || help.stdout.contains("用法"));

    let bad = sb.run(&["draw", "line", "plan.cadr", "--bogus", "1"]);
    assert_eq!(bad.code, 2, "用法错误退出码应为 2");
    assert_eq!(bad.err_code(), "E_USAGE");
    let j = bad.json();
    assert_eq!(j["ok"], false);
    assert!(!j["error"]["message"].as_str().unwrap().is_empty());
}

#[test]
fn missing_subcommand_is_usage_error() {
    let sb = Sb::new("nosub");
    let bad = sb.run(&["draw"]);
    assert_eq!(bad.code, 2, "stdout={} stderr={}", bad.stdout, bad.stderr);
    assert_eq!(bad.err_code(), "E_USAGE");
}

#[test]
fn ops_catalog_is_machine_readable() {
    let sb = Sb::new("ops");
    let ops = sb.run(&["ops"]).raw_json();
    let arr = ops.as_array().expect("ops 应为数组");
    assert!(arr.len() >= 50, "op 数量 {}", arr.len());
    for item in arr {
        assert!(item["name"].is_string());
        assert!(item["summary"].is_string());
        assert!(item["params"].is_array());
        for p in item["params"].as_array().unwrap() {
            assert!(p["name"].is_string());
            assert!(p["type"].is_string());
            assert!(p["required"].is_boolean());
            assert!(p["description"].is_string());
        }
    }
    // --json 与 --pretty 输出同一份目录（裸 JSON，不包信封）
    let pretty = sb.run(&["ops", "--json", "--pretty"]);
    let parsed = pretty.raw_json();
    assert_eq!(parsed.as_array().unwrap().len(), arr.len());
    assert!(pretty.stdout.contains('\n'), "--pretty 应多行缩进");
    for name in ["draw.line", "draw.hatch", "edit.fillet", "constraint.solve", "query.snap", "block.insert"] {
        assert!(arr.iter().any(|x| x["name"] == name), "目录缺少 {name}");
    }
}

// ============================================================================
// doc / layer
// ============================================================================

#[test]
fn doc_new_info_set_and_duplicate_guard() {
    let sb = Sb::new("doc_new");
    let d = sb.run(&["doc", "new", "plan.cadr", "--name", "Plan A", "--units", "m"]).data();
    assert_eq!(d["name"], "Plan A");
    assert_eq!(d["units"], "m");
    assert_eq!(d["entities"], 0);

    // 重复新建被拒绝且是 IO 类错误
    let dup = sb.run(&["doc", "new", "plan.cadr"]);
    assert_eq!(dup.code, 1);
    assert_eq!(dup.err_code(), "E_IO");

    let info = sb.run(&["doc", "info", "plan.cadr"]).data();
    assert_eq!(info["name"], "Plan A");
    assert_eq!(info["units"], "m");
    assert_eq!(info["format"], "cadrs-drawing/1");
    assert_eq!(info["entities"], 0);

    sb.run(&["doc", "set", "plan.cadr", "--name", "Renamed", "--units", "cm"]).data();
    let info = sb.run(&["doc", "info", "plan.cadr"]).data();
    assert_eq!(info["name"], "Renamed");
    assert_eq!(info["units"], "cm");

    let bad_units = sb.run(&["doc", "set", "plan.cadr", "--units", "furlong"]);
    assert_eq!(bad_units.err_code(), "E_BAD_ARG");
}

#[test]
fn layer_add_set_current_list_del() {
    let (sb, f) = new_drawing("layer");
    let added = sb.run(&["layer", "add", f, "WALL", "--color", "#3366cc", "--line-weight", "0.5"]).data();
    assert_eq!(added["name"], "WALL");
    assert_eq!(added["color"], "#3366CC");

    sb.run(&["layer", "set", f, "WALL", "--visible", "off", "--new-name", "WALLS"]).data();
    let list = sb.run(&["layer", "list", f]).data();
    let layers = list["layers"].as_array().expect("layers 数组");
    let walls = layers.iter().find(|l| l["name"] == "WALLS").expect("重命名后的图层存在");
    assert_eq!(walls["visibility"], "hidden");

    sb.run(&["layer", "current", f, "WALLS"]).data();
    let info = sb.run(&["doc", "info", f]).data();
    assert_eq!(info["current_layer"], "WALLS");

    // 新实体默认进入当前图层
    let line = sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();
    assert_eq!(line["layer"], "WALLS");

    // 非空图层不能直接删除
    let refuse = sb.run(&["layer", "del", f, "WALLS"]);
    assert_eq!(refuse.err_code(), "E_BAD_ARG");

    // move-to 可迁移后删除
    let moved = sb.run(&["layer", "del", f, "WALLS", "--move-to", "ModelSpace"]).data();
    assert_eq!(moved["moved"], 1);

    let missing = sb.run(&["layer", "del", f, "NOPE"]);
    assert_eq!(missing.err_code(), "E_UNKNOWN_LAYER");
}

#[test]
fn layer_force_delete_and_duplicate_add() {
    let (sb, f) = new_drawing("layer2");
    sb.run(&["layer", "add", f, "TEMP"]).data();
    sb.run(&["layer", "current", f, "TEMP"]).data();
    sb.run(&["draw", "point", f, "--at", "1,1", "--as", "p1"]).data();
    let dup = sb.run(&["layer", "add", f, "TEMP"]);
    assert_eq!(dup.err_code(), "E_BAD_ARG");
    let forced = sb.run(&["layer", "del", f, "TEMP", "--force"]).data();
    assert_eq!(forced["deleted"], "TEMP");
    // 当前图层被删后回落到默认图层
    let info = sb.run(&["doc", "info", f]).data();
    assert_ne!(info["current_layer"], "TEMP");
}

// ============================================================================
// draw
// ============================================================================

#[test]
fn draw_line_polyline_rect_polygon() {
    let (sb, f) = new_drawing("draw1");
    let l = sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,0", "--as", "l1"]).data();
    assert_eq!(l["alias"], "l1");
    assert_eq!(l["type"], "line");

    let p = sb.run(&["draw", "polyline", f, "--points", "0,0 50,0 50,30", "--closed", "--as", "p1"]).data();
    assert_eq!(p["type"], "polyline");

    let r = sb.run(&["draw", "rect", f, "--from", "0,0", "--to", "100,60", "--as", "r1"]).data();
    assert_eq!(r["type"], "polyline");

    let g = sb.run(&["draw", "polygon", f, "--center", "200,200", "--radius", "10", "--sides", "6", "--as", "hex"]).data();
    assert_eq!(g["type"], "polyline");

    let listed = sb.run(&["query", "list", f]).data();
    assert_eq!(listed["count"], 4);

    // 矩形面积 = 100*60
    let area = sb.run(&["query", "measure", "area", f, "--targets", "r1"]).data();
    assert!(approx(num(&area["area"]), 6000.0, 1e-6));

    // 矩形周长 = 2*(100+60)
    let per = sb.run(&["query", "measure", "perimeter", f, "r1"]).data();
    assert!(approx(num(&per["perimeter"]), 320.0, 1e-6));

    // 正六边形面积 = 3*sqrt(3)/2 * r^2
    let area = sb.run(&["query", "measure", "area", f, "--targets", "hex"]).data();
    let expect = 1.5 * 3.0_f64.sqrt() * 100.0;
    assert!(approx(num(&area["area"]), expect, 1e-6));

    // 直线长度
    let dist = sb.run(&["query", "measure", "distance", f, "--target", "l1"]).data();
    assert!(approx(num(&dist["distance"]), 100.0, 1e-9));
}

#[test]
fn draw_cli_fillet_linetype_weight_styled_text_and_hatch_params() {
    let (sb, f) = new_drawing("draw_style");
    // 圆角矩形 + 公共线型/线宽参数
    let r = sb
        .run(&[
            "draw", "rect", f, "--from", "0,0", "--to", "100,60", "--fillet", "10", "--linetype", "DASHED", "--line-weight", "0.5", "--as", "rr",
        ])
        .data();
    assert_eq!(r["type"], "polyline");
    let g = sb.run(&["query", "get", f, "rr"]).data();
    let verts = g["geometry"]["Polyline"]["vertices"].as_array().expect("polyline vertices");
    assert!(verts.len() > 20, "圆角矩形应由圆弧顶点近似: {}", verts.len());
    assert!(
        !verts.iter().any(|v| num(&v["x"]).abs() < 1e-9 && num(&v["y"]).abs() < 1e-9),
        "直角顶点 (0,0) 应被圆角替换"
    );
    assert_eq!(g["properties"]["linetype"], "DASHED");
    assert_eq!(g["properties"]["line_weight"], "0.5");

    // 公共参数对其它 draw 命令同样生效（--line-type 为 --linetype 的别名）
    let l = sb
        .run(&["draw", "line", f, "--from", "0,80", "--to", "100,80", "--line-type", "HIDDEN", "--line-weight", "0.35", "--as", "hl"])
        .data();
    assert_eq!(l["type"], "line");
    let lg = sb.run(&["query", "get", f, "hl"]).data();
    assert_eq!(lg["properties"]["linetype"], "HIDDEN");
    assert_eq!(lg["properties"]["line_weight"], "0.35");

    // 文字：多行 / 居中 / 斜体 / 下划线 / 宽度因子 / 中文
    let t = sb
        .run(&[
            "draw", "text", f, "--at", "50,30", "--text", "客厅\nLIVING", "--height", "8", "--align", "middle", "--italic", "--underline",
            "--width-factor", "1.2", "--as", "tt",
        ])
        .data();
    assert_eq!(t["type"], "text");
    let tg = sb.run(&["query", "get", f, "tt"]).data();
    let style = &tg["geometry"]["Text"]["style"];
    assert_eq!(style["alignment"], "Middle");
    assert_eq!(style["italic"], true);
    assert_eq!(style["underline"], true);
    assert!(approx(num(&tg["geometry"]["Text"]["width_factor"]), 1.2, 1e-9));
    assert_eq!(tg["geometry"]["Text"]["content"], "客厅\nLIVING");

    // 图案填充：pattern / scale / angle 通过 CLI 落到实体
    let h = sb
        .run(&["draw", "hatch", f, "--boundary", "20,20 80,20 80,50 20,50", "--pattern", "ANSI31", "--scale", "2", "--angle", "15", "--as", "hx"])
        .data();
    assert_eq!(h["type"], "hatch");
    let hg = sb.run(&["query", "get", f, "hx"]).data();
    let hgeom = &hg["geometry"]["Hatch"];
    assert_eq!(hgeom["pattern_name"], "ANSI31");
    assert!(approx(num(&hgeom["pattern_scale"]), 2.0, 1e-9));
    assert!(approx(num(&hgeom["pattern_angle"]), 15.0_f64.to_radians(), 1e-6));
    assert_eq!(hgeom["solid_fill"], false);
}

#[test]
fn draw_circle_arc_3p_ellipse_point_text_spline() {
    let (sb, f) = new_drawing("draw2");
    let c = sb.run(&["draw", "circle", f, "--center", "0,0", "--diameter", "20", "--as", "c1"]).data();
    assert_eq!(c["type"], "circle");
    let rad = sb.run(&["query", "measure", "radius", f, "c1"]).data();
    assert!(approx(num(&rad["radius"]), 10.0, 1e-9));
    assert!(approx(num(&rad["diameter"]), 20.0, 1e-9));
    let per = sb.run(&["query", "measure", "perimeter", f, "c1"]).data();
    assert!(approx(num(&per["perimeter"]), 2.0 * std::f64::consts::PI * 10.0, 0.5), "细分离散误差内接近 2πr: {per}");

    let a = sb.run(&["draw", "arc", f, "--center", "0,0", "--radius", "10", "--start", "0", "--end", "90", "--as", "a1"]).data();
    assert_eq!(a["type"], "arc");
    let a3 = sb.run(&["draw", "arc", f, "--3p", "0,0", "5,5", "10,0", "--as", "a2"]).data();
    assert_eq!(a3["type"], "arc");

    let e = sb.run(&["draw", "ellipse", f, "--center", "20,20", "--rx", "10", "--ry", "5", "--rotation", "30", "--as", "el1"]).data();
    assert_eq!(e["type"], "ellipse");
    let ea = sb.run(&["query", "measure", "area", f, "--targets", "el1"]).data();
    assert!(approx(num(&ea["area"]), std::f64::consts::PI * 10.0 * 5.0, 1e-6));

    let pt = sb.run(&["draw", "point", f, "--at", "3,4", "--as", "pt1"]).data();
    assert_eq!(pt["type"], "point");

    let tx = sb.run(&["draw", "text", f, "--at", "1,89", "--text", "Hi there", "--height", "3.5", "--bold", "--as", "tx1"]).data();
    assert_eq!(tx["type"], "text");

    let sp = sb.run(&["draw", "spline", f, "--points", "0,0 10,10 20,0 30,10", "--as", "sp1"]).data();
    assert_eq!(sp["type"], "spline");

    let audit = sb.run(&["doc", "audit", f]).data();
    assert_eq!(audit["ok"], true);
    assert_eq!(audit["count"], 0);
}

#[test]
fn draw_solid_and_hatch_measure_area() {
    let (sb, f) = new_drawing("draw_solid");
    let s = sb.run(&["draw", "solid", f, "--points", "0,0 10,0 10,10 0,10", "--color", "#00aa00", "--as", "s1"]).data();
    assert_eq!(s["type"], "solid");
    let h = sb.run(&["draw", "hatch", f, "--boundary", "40,40 60,40 60,60 40,60", "--pattern", "ANSI31", "--as", "h1"]).data();
    assert_eq!(h["type"], "hatch");

    let area = sb.run(&["query", "measure", "area", f, "--targets", "s1,h1"]).data();
    assert!(approx(num(&area["area"]), 100.0 + 400.0, 1e-6));
}

#[test]
fn draw_dimensions_and_leader() {
    let (sb, f) = new_drawing("draw_dim");
    for (sub, extra) in [
        ("linear", vec!["--p1", "0,0", "--p2", "50,0", "--at", "25,-10", "--as", "dl1"]),
        ("aligned", vec!["--p1", "0,0", "--p2", "30,40", "--as", "da1"]),
        ("radial", vec!["--center", "0,0", "--radius", "10", "--as", "dr1"]),
        ("diameter", vec!["--center", "0,0", "--radius", "10", "--as", "dd1"]),
        ("angular", vec!["--vertex", "0,0", "--p1", "10,0", "--p2", "0,10", "--as", "dang1"]),
    ] {
        let mut args = vec!["draw", "dim", sub, f];
        args.extend(extra);
        let d = sb.run(&args).data();
        assert_eq!(d["type"], "dimension", "dim {sub}");
    }
    let ld = sb.run(&["draw", "leader", f, "--points", "0,0 10,10 30,10", "--text", "note", "--as", "ld1"]).data();
    assert_eq!(ld["type"], "leader");
    assert_eq!(ld["segments"], 2);
    assert!(ld["text_alias"].is_string());

    // 5 个标注 + leader 的折线 + 实心箭头 + 文字 = 8 个实体
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 8);
    assert!(ld["arrow_id"].is_string());
}

#[test]
fn draw_rejects_bad_geometry_without_touching_file() {
    let (sb, f) = new_drawing("draw_bad");
    let before = sb.read(f);
    let bad = sb.run(&["draw", "circle", f, "--center", "0,0", "--radius", "-5"]);
    assert_eq!(bad.err_code(), "E_BAD_ARG");
    assert_eq!(sb.read(f), before, "失败的命令不应修改文件");
    let dup_alias = sb.run(&["draw", "point", f, "--at", "0,0", "--as", "p"]).data();
    assert_eq!(dup_alias["alias"], "p");
    let clash = sb.run(&["draw", "point", f, "--at", "1,1", "--as", "p"]);
    assert_eq!(clash.err_code(), "E_BAD_ARG");
    let unknown_layer = sb.run(&["draw", "point", f, "--at", "1,1", "--layer", "ghost"]);
    assert_eq!(unknown_layer.err_code(), "E_UNKNOWN_LAYER");
}

// ============================================================================
// edit
// ============================================================================

fn bbox_of(sb: &Sb, f: &str, target: &str) -> (f64, f64, f64, f64) {
    let b = sb.run(&["query", "bbox", f, target]).data();
    (num(&b["min"][0]), num(&b["min"][1]), num(&b["max"][0]), num(&b["max"][1]))
}

#[test]
fn edit_move_copy_rotate_scale_mirror() {
    let (sb, f) = new_drawing("edit1");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();

    sb.run(&["edit", "move", f, "l1", "--by", "5,-5"]).data();
    let (x0, y0, x1, y1) = bbox_of(&sb, f, "l1");
    assert!(approx(x0, 5.0, 1e-9) && approx(y0, -5.0, 1e-9) && approx(x1, 15.0, 1e-9) && approx(y1, -5.0, 1e-9));

    sb.run(&["edit", "copy", f, "l1", "--by", "0,20", "--as", "l2"]).data();
    let (_, y0, _, y1) = bbox_of(&sb, f, "l2");
    assert!(approx(y0, 15.0, 1e-9) && approx(y1, 15.0, 1e-9));

    // 绕原点旋转 90°：水平线变成竖直线
    sb.run(&["edit", "rotate", f, "l2", "--center", "0,0", "--angle", "90"]).data();
    let (x0, y0, x1, y1) = bbox_of(&sb, f, "l2");
    assert!(approx(x0, x1, 1e-9) && approx(x0, -15.0, 1e-9) && approx((y0 - y1).abs(), 10.0, 1e-9));

    sb.run(&["edit", "scale", f, "l2", "--center", "0,0", "--factor", "2"]).data();
    let (_, y0, _, y1) = bbox_of(&sb, f, "l2");
    assert!(approx((y0 - y1).abs(), 20.0, 1e-9));

    sb.run(&["draw", "line", f, "--from", "100,10", "--to", "110,30", "--as", "m1"]).data();
    sb.run(&["edit", "mirror", f, "m1", "--axis", "0,0,1,0"]).data();
    let (x0, y0, x1, y1) = bbox_of(&sb, f, "m1");
    // 沿 x 轴（y=0）镜像：y 取反，x 不变
    assert!(approx(x0, 100.0, 1e-9) && approx(x1, 110.0, 1e-9) && approx(y0, -30.0, 1e-9) && approx(y1, -10.0, 1e-9));
}

#[test]
fn edit_offset_array_fillet_chamfer() {
    let (sb, f) = new_drawing("edit2");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,0", "--as", "base"]).data();
    let off = sb.run(&["edit", "offset", f, "base", "--distance", "10", "--side", "left"]).data();
    assert_eq!(off["offset"][0], "base");
    assert!(approx(num(&off["distance"]), 10.0, 1e-9));
    // 偏移是就地修改：直线被移动到新位置，实体总数不变（仍只有 base）
    let listed = sb.run(&["query", "list", f]).data();
    assert_eq!(listed["count"], 1);
    let bb = bbox_of(&sb, f, "base");
    assert!(approx(bb.1, 10.0, 1e-9) && approx(bb.3, 10.0, 1e-9), "line 向左偏移 10 → y=10: {bb:?}");

    // 矩形阵列：2 行 3 列 → 额外生成 5 个
    sb.run(&["draw", "point", f, "--at", "3,4", "--as", "pt"]).data();
    let arr = sb.run(&["edit", "array", f, "pt", "--rows", "2", "--cols", "3", "--spacing", "20,10"]).data();
    assert_eq!(arr["count"], 5);
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 7, "base + pt + 5 个阵列副本");

    // 环形阵列：4 个副本
    let polar = sb.run(&["edit", "array", f, "pt", "--polar", "--center", "0,0", "--count", "4", "--angle", "360"]).data();
    assert_eq!(polar["count"], 3);

    // 圆角
    sb.run(&["draw", "line", f, "--from", "200,0", "--to", "220,0", "--as", "f1"]).data();
    sb.run(&["draw", "line", f, "--from", "200,0", "--to", "200,20", "--as", "f2"]).data();
    let fil = sb.run(&["edit", "fillet", f, "f1", "f2", "--radius", "3", "--as", "arc1"]).data();
    assert_eq!(fil["arc"]["alias"], "arc1");
    assert_eq!(fil["arc"]["type"], "arc");
    assert_eq!(fil["tangent_points"][0], serde_json::json!([203.0, 0.0]));

    // 倒角
    sb.run(&["draw", "line", f, "--from", "300,0", "--to", "320,0", "--as", "c1"]).data();
    sb.run(&["draw", "line", f, "--from", "300,0", "--to", "300,20", "--as", "c2"]).data();
    let cham = sb.run(&["edit", "chamfer", f, "c1", "c2", "--distance", "2"]).data();
    assert_eq!(cham["line"]["type"], "line");
    assert_eq!(cham["points"][0], serde_json::json!([302.0, 0.0]));
}

#[test]
fn edit_trim_extend_explode_set_erase() {
    let (sb, f) = new_drawing("edit3");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,0", "--as", "t1"]).data();
    sb.run(&["draw", "line", f, "--from", "50,-20", "--to", "50,20", "--as", "cutter"]).data();
    let trimmed = sb.run(&["edit", "trim", f, "t1", "--at", "25,0"]).data();
    assert_eq!(trimmed["alias"], "t1");
    let tb = bbox_of(&sb, f, "t1");
    // 裁掉靠近 at(25,0) 的起头一段，剩 25..100
    assert!(approx(tb.0, 25.0, 1e-6) && approx(tb.2, 100.0, 1e-6), "trim --at 25,0: {tb:?}");

    sb.run(&["draw", "line", f, "--from", "0,50", "--to", "20,50", "--as", "e1"]).data();
    let ext = sb.run(&["edit", "extend", f, "e1", "--by", "10", "--end", "end"]).data();
    assert_eq!(ext["alias"], "e1");
    let (_, _, x1, _) = bbox_of(&sb, f, "e1");
    assert!(approx(x1, 30.0, 1e-6), "extend 后 x1={x1}");

    // 多段线炸成线段
    sb.run(&["draw", "rect", f, "--from", "0,100", "--to", "10,110", "--as", "box"]).data();
    let before = sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap();
    let ex = sb.run(&["edit", "explode", f, "box"]).data();
    assert_eq!(ex["count"], 4);
    let after = sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap();
    assert_eq!(after, before - 1 + 4);

    // 改属性
    sb.run(&["edit", "set", f, "e1", "--color", "#ff0000", "--linetype", "dashed"]).data();
    let got = sb.run(&["query", "get", f, "e1"]).data();
    assert_eq!(got["color"], "#FF0000");
    assert_eq!(got["properties"]["linetype"], "DASHED");

    // 删除
    let erased = sb.run(&["edit", "erase", f, "e1"]).data();
    assert_eq!(erased["count"], 1);
    assert_eq!(erased["erased"][0], "e1");
    let gone = sb.run(&["query", "get", f, "e1"]);
    assert_eq!(gone.err_code(), "E_NOT_FOUND");
}

// ============================================================================
// block / constraint / view
// ============================================================================

#[test]
fn block_define_insert_list_explode() {
    let (sb, f) = new_drawing("block");
    sb.run(&["draw", "circle", f, "--center", "0,0", "--radius", "5", "--as", "c0"]).data();
    sb.run(&["draw", "line", f, "--from", "-5,0", "--to", "5,0", "--as", "l0"]).data();

    let def = sb.run(&["block", "define", f, "BOLT", "c0", "l0", "--base", "0,0"]).data();
    assert_eq!(def["name"], "BOLT");
    assert_eq!(def["entities"], 2);
    assert_eq!(def["replaced"], false);
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 0, "原实体移入块定义");

    let list = sb.run(&["block", "list", f]).data();
    assert_eq!(list["count"], 1);
    assert_eq!(list["blocks"][0]["name"], "BOLT");

    let ins = sb.run(&["block", "insert", f, "BOLT", "--at", "80,80", "--scale", "2", "--rotation", "30", "--as", "b1"]).data();
    assert_eq!(ins["type"], "block_ref");

    // 块参照应能渲染、参与包围盒 / 拾取
    let bb = sb.run(&["query", "bbox", f, "b1"]).data();
    assert!(num(&bb["width"]) > 10.0 && num(&bb["width"]) < 30.0, "缩放 2 倍后宽度约 20: {bb}");

    let ex = sb.run(&["block", "explode", f, "b1"]).data();
    assert_eq!(ex["count"], 2);
    // 展开后：1 圆 + 1 线
    let stats = sb.run(&["doc", "stats", f]).data();
    assert_eq!(stats["by_type"]["circle"], 1);
    assert_eq!(stats["by_type"]["line"], 1);
}

#[test]
fn block_unknown_and_redefine() {
    let (sb, f) = new_drawing("block2");
    let miss = sb.run(&["block", "insert", f, "NOPE", "--at", "0,0"]);
    assert_eq!(miss.err_code(), "E_NOT_FOUND");

    sb.run(&["draw", "point", f, "--at", "1,1", "--as", "p1"]).data();
    sb.run(&["block", "define", f, "B", "p1"]).data();
    sb.run(&["draw", "point", f, "--at", "2,2", "--as", "p2"]).data();
    let redef = sb.run(&["block", "define", f, "B", "p2"]).data();
    assert_eq!(redef["replaced"], true);
}

#[test]
fn constraint_add_list_solve_remove() {
    let (sb, f) = new_drawing("constraint");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "20,5", "--as", "l1"]).data();
    sb.run(&["draw", "line", f, "--from", "0,30", "--to", "20,35", "--as", "l2"]).data();

    let add = sb.run(&["constraint", "add", f, "horizontal", "--entities", "l1"]).data();
    assert_eq!(add["index"], 0);
    let add2 = sb.run(&["constraint", "add", f, "parallel", "--entities", "l1,l2"]).data();
    assert_eq!(add2["count"], 2);

    let list = sb.run(&["constraint", "list", f]).data();
    assert_eq!(list["count"], 2);
    assert_eq!(list["constraints"][0]["type"], "horizontal");

    let solved = sb.run(&["constraint", "solve", f, "--max-iterations", "200"]).data();
    assert_eq!(solved["success"], true);
    assert_eq!(solved["converged"], true);

    // 求解后 l1 应为水平线
    let bb = bbox_of(&sb, f, "l1");
    assert!(approx(bb.1, bb.3, 1e-4), "l1 水平: {bb:?}");

    let rm = sb.run(&["constraint", "remove", f, "1"]).data();
    assert_eq!(rm["count"], 1);
    let oob = sb.run(&["constraint", "remove", f, "5"]);
    assert_eq!(oob.err_code(), "E_NOT_FOUND");
}

#[test]
fn constraint_bad_kind_or_entities() {
    let (sb, f) = new_drawing("constraint_bad");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();
    let bad_kind = sb.run(&["constraint", "add", f, "bogus", "--entities", "l1"]);
    assert_eq!(bad_kind.err_code(), "E_BAD_ARG");
    let bad_count = sb.run(&["constraint", "add", f, "parallel", "--entities", "l1"]);
    assert_eq!(bad_count.err_code(), "E_BAD_ARG");
    let missing = sb.run(&["constraint", "add", f, "horizontal", "--entities", "nope"]);
    assert_eq!(missing.err_code(), "E_NOT_FOUND");
}

#[test]
fn view_set_show_extents() {
    let (sb, f) = new_drawing("view");
    sb.run(&["draw", "rect", f, "--from", "0,0", "--to", "200,100", "--as", "r1"]).data();
    let set = sb.run(&["view", "set", f, "--window", "0,0,100,50"]).data();
    assert!(approx(num(&set["scale"]), 8.0, 1e-9));
    assert!(approx(num(&set["center"][0]), 50.0, 1e-9));
    let shown = sb.run(&["view", "show", f]).data();
    assert!(approx(num(&shown["scale"]), 8.0, 1e-9));
    let ext = sb.run(&["view", "extents", f]).data();
    assert!(num(&ext["scale"]) > 0.0);
    let center = sb.run(&["view", "set", f, "--center", "10,20", "--scale", "2"]).data();
    assert!(approx(num(&center["scale"]), 2.0, 1e-9));
    assert!(approx(num(&center["center"][1]), 20.0, 1e-9));
}

// ============================================================================
// query
// ============================================================================

#[test]
fn query_bbox_filter_and_measure() {
    let (sb, f) = new_drawing("query");
    sb.run(&["layer", "add", f, "WALL"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "30,40", "--as", "l1", "--layer", "WALL"]).data();
    sb.run(&["draw", "circle", f, "--center", "100,100", "--radius", "10", "--as", "c1"]).data();

    let all = sb.run(&["query", "bbox", f]).data();
    assert!(approx(num(&all["min"][0]), 0.0, 1e-9));
    assert!(approx(num(&all["max"][0]), 110.0, 1e-9));

    let only = sb.run(&["query", "list", f, "--layer", "WALL"]).data();
    assert_eq!(only["count"], 1);
    let by_type = sb.run(&["query", "list", f, "--type", "circle"]).data();
    assert_eq!(by_type["count"], 1);
    assert_eq!(by_type["entities"][0]["alias"], "c1");

    let dist = sb.run(&["query", "measure", "distance", f, "--from", "0,0", "--to", "3,4"]).data();
    assert!(approx(num(&dist["distance"]), 5.0, 1e-9));
    let ang = sb.run(&["query", "measure", "angle", f, "--vertex", "0,0", "--p1", "1,0", "--p2", "0,1"]).data();
    assert!(approx(num(&ang["angle"]), 90.0, 1e-9));
    let ang2 = sb.run(&["query", "measure", "angle", f, "--vertex", "0,0", "--p1", "1,0", "--p2", "1,1"]).data();
    assert!(approx(num(&ang2["angle"]), 45.0, 1e-9));

    // 面积 --points 任意多边形（三角形）
    let tri = sb.run(&["query", "measure", "area", f, "--points", "0,0 4,0 0,3"]).data();
    assert!(approx(num(&tri["area"]), 6.0, 1e-9));

    // 两直线夹角
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "h1"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "0,10", "--as", "v1"]).data();
    let ang3 = sb.run(&["query", "measure", "angle", f, "--targets", "h1,v1"]).data();
    assert!(approx(num(&ang3["angle"]), 90.0, 1e-9));
}

#[test]
fn query_pick_and_snap_in_screen_space() {
    let (sb, f) = new_drawing("pick_snap");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,0", "--as", "l1"]).data();
    sb.run(&["draw", "point", f, "--at", "50,20", "--as", "pt1"]).data();
    // 视图：世界窗口 0,0 → 100,50 适配到 800×600 → scale = 8 px/单位，y 向上
    sb.run(&["view", "set", f, "--window", "0,0,100,50"]).data();

    let hit = sb.run(&["query", "pick", f, "--at", "50,0", "--tol", "5"]).data();
    assert_eq!(hit["hit"], true);
    assert_eq!(hit["alias"], "l1");
    assert!(num(&hit["dist_px"]) < 1e-6);

    // 点实体也可拾取（点渲染与拾取走同一条单点折线）
    let hit_pt = sb.run(&["query", "pick", f, "--at", "50,20", "--tol", "3"]).data();
    assert_eq!(hit_pt["alias"], "pt1");

    let miss = sb.run(&["query", "pick", f, "--at", "50,45", "--tol", "2"]).data();
    assert_eq!(miss["hit"], false);

    // 捕捉中点
    let snap = sb.run(&["query", "snap", f, "--at", "50.5,0.3", "--types", "midpoint", "--radius", "8"]).data();
    assert_eq!(snap["hit"], true);
    assert_eq!(snap["type"], "midpoint");
    assert!(approx(num(&snap["point"][0]), 50.0, 1e-6));

    // 捕捉端点
    let snap_end = sb.run(&["query", "snap", f, "--at", "0,0", "--types", "endpoint,midpoint", "--radius", "5"]).data();
    assert_eq!(snap_end["type"], "endpoint");
    assert!(approx(num(&snap_end["point"][0]), 0.0, 1e-6));

    // 捕捉点节点
    let snap_node = sb.run(&["query", "snap", f, "--at", "50,20", "--radius", "5"]).data();
    assert_eq!(snap_node["type"], "node");
    assert_eq!(snap_node["alias"], "pt1");

    // 未知捕捉类型
    let bad = sb.run(&["query", "snap", f, "--at", "0,0", "--types", "telepathy"]);
    assert_eq!(bad.err_code(), "E_BAD_ARG");
}

#[test]
fn query_empty_document_errors() {
    let (sb, f) = new_drawing("query_empty");
    let bb = sb.run(&["query", "bbox", f]);
    assert_eq!(bb.err_code(), "E_EMPTY");
    let listed = sb.run(&["query", "list", f]).data();
    assert_eq!(listed["count"], 0);
}

// ============================================================================
// render / frame
// ============================================================================

fn png_dims(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() > 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n", "不是 PNG");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w, h)
}

#[test]
fn render_png_svg_and_other_bitmaps() {
    let (sb, f) = new_drawing("render");
    sb.run(&["layer", "add", f, "WALL", "--color", "#3366cc"]).data();
    sb.run(&["draw", "rect", f, "--from", "0,0", "--to", "100,60", "--layer", "WALL", "--as", "r1"]).data();
    sb.run(&["draw", "circle", f, "--center", "50,30", "--radius", "20", "--as", "c1"]).data();
    sb.run(&["draw", "point", f, "--at", "10,10", "--as", "p1"]).data();
    sb.run(&["draw", "text", f, "--at", "10,50", "--text", "Room", "--height", "6", "--as", "t1"]).data();

    let png = sb.run(&["render", f, "-o", "out.png", "--width", "640", "--height", "480"]).data();
    assert_eq!(png["format"], "png");
    assert_eq!(png["width"], 640);
    assert_eq!(png["height"], 480);
    assert_eq!(png["entities"], 4);
    assert!(png["primitives"]["strokes"].as_u64().unwrap() > 0);
    let bytes = sb.read("out.png");
    assert_eq!(bytes.len() as u64, png["bytes"].as_u64().unwrap());
    assert_eq!(png_dims(&bytes), (640, 480));

    let svg = sb.run(&["render", f, "-o", "out.svg", "--width", "400", "--height", "300"]).data();
    assert_eq!(svg["format"], "svg");
    let svg_text = String::from_utf8(sb.read("out.svg")).unwrap();
    assert!(svg_text.contains("<svg") && svg_text.contains("</svg>"));
    assert!(svg_text.contains("width=\"400\""));
    // 图层颜色 #3366cc 应体现在 SVG 描边色里
    assert!(svg_text.to_lowercase().contains("#3366cc"), "SVG 未使用图层颜色");

    // 其他位图格式：只校验魔数与存在
    for (name, magic) in [
        ("out.jpg", vec![0xFFu8, 0xD8]),
        ("out.bmp", b"BM".to_vec()),
        ("out.webp", b"RIFF".to_vec()),
    ] {
        let d = sb.run(&["render", f, "-o", name, "--width", "160", "--height", "120"]).data();
        let b = sb.read(name);
        assert_eq!(b.len() as u64, d["bytes"].as_u64().unwrap());
        assert!(b.starts_with(&magic), "{name} 魔数不符: {:?}", &b[..b.len().min(4)]);
    }
}

#[test]
fn render_options_and_errors() {
    let (sb, f) = new_drawing("render_opt");
    sb.run(&["draw", "line", f, "--from", "-50,-25", "--to", "50,25", "--as", "l1"]).data();

    let d = sb.run(&[
        "render", f, "-o", "grid.png", "--width", "300", "--height", "200", "--grid", "--grid-step", "10", "--bg", "#101820",
        "--padding", "10", "--line-width", "2", "--view", "window:-60,-40,120,80", "--supersample", "1",
    ])
    .data();
    assert_eq!(d["format"], "png");
    assert_eq!(png_dims(&sb.read("grid.png")), (300, 200));

    // 默认 1200×800
    let def = sb.run(&["render", f, "-o", "def.png"]).data();
    assert_eq!(def["width"], 1200);
    assert_eq!(def["height"], 800);
    assert_eq!(png_dims(&sb.read("def.png")), (1200, 800));

    let bad_ext = sb.run(&["render", f, "-o", "out.tiff"]);
    assert_eq!(bad_ext.err_code(), "E_UNSUPPORTED");
    assert_eq!(bad_ext.code, 1);
    let bad_bg = sb.run(&["render", f, "-o", "x.png", "--bg", "notacolor"]);
    assert_eq!(bad_bg.err_code(), "E_BAD_ARG");
    let bad_view = sb.run(&["render", f, "-o", "x.png", "--view", "window:1,2"]);
    assert_eq!(bad_view.err_code(), "E_BAD_ARG");
}

#[test]
fn frame_display_list_json() {
    let (sb, f) = new_drawing("frame");
    sb.run(&["draw", "rect", f, "--from", "0,0", "--to", "100,60", "--as", "r1"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,60", "--as", "l1"]).data();

    let frame = sb.run(&["frame", f, "--width", "400", "--height", "300"]).data();
    assert_eq!(frame["width"], 400);
    assert_eq!(frame["height"], 300);
    assert!(frame["viewport"].is_object());
    let prims = frame["primitives"].as_array().expect("primitives 数组");
    assert!(!prims.is_empty());
    // 每个图元都有 type 标签（camelCase）与 role
    for p in prims {
        let t = p["type"].as_str().expect("type 字段");
        assert!(["stroke", "fill", "marker"].contains(&t), "未知图元类型 {t}");
        assert!(p["role"].is_string() || t == "fill", "stroke/marker 应带 role: {p}");
    }
    // 矩形（闭合 5 点折线）与对角线各产生一个 stroke 图元
    let strokes: Vec<&Value> = prims.iter().filter(|p| p["type"] == "stroke").collect();
    assert!(strokes.len() >= 2, "至少有矩形与对角线两个 stroke: {}", strokes.len());
    let total_pts: usize = strokes.iter().map(|p| p["points"].as_array().map(|a| a.len()).unwrap_or(0)).sum();
    assert!(total_pts >= 6, "矩形 4 个顶点 + 对角线 2 个端点，共至少 6 个屏幕点: {total_pts}");

    // 选中高亮 + 夹点 + 捕捉标记 + 栅格
    let rich = sb.run(&[
        "frame", f, "--width", "400", "--height", "300", "--selection", "r1", "--grips", "--grid", "--grid-step", "20", "--snap-marker", "at:100,60,midpoint",
        "--bg", "#ffffff", "--output", "frame.json",
    ])
    .data();
    let prims = rich["primitives"].as_array().unwrap();
    assert!(prims.iter().any(|p| p["role"] == "selection"), "缺少选中高亮");
    assert!(prims.iter().any(|p| p["type"] == "marker" && p["kind"] == "grip"), "缺少夹点标记");
    assert!(prims.iter().any(|p| p["type"] == "marker" && p["kind"] == "snapMidpoint"), "缺少捕捉标记");
    assert!(prims.iter().any(|p| p["role"] == "grid"), "缺少栅格");
    // --output 写出的 JSON 与 stdout 一致
    let saved: Value = serde_json::from_slice(&sb.read("frame.json")).unwrap();
    assert_eq!(saved["primitives"].as_array().unwrap().len(), prims.len());

    // --pretty 仍是合法 JSON
    let pretty = sb.run(&["frame", f, "--pretty", "--width", "200", "--height", "150"]);
    assert_eq!(pretty.code, 0);
    let parsed: Value = serde_json::from_str(pretty.stdout.trim()).unwrap();
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["data"]["width"], 200);

    // 未知捕捉标记 / 未知实体
    let bad_marker = sb.run(&["frame", f, "--snap-marker", "1,2,teleport"]);
    assert_eq!(bad_marker.err_code(), "E_BAD_ARG");
    let bad_sel = sb.run(&["frame", f, "--selection", "ghost"]);
    assert_eq!(bad_sel.err_code(), "E_NOT_FOUND");
}

// ============================================================================
// io / history / doc audit+stats
// ============================================================================

#[test]
fn io_export_dxf_svg_json_and_reimport() {
    let (sb, f) = new_drawing("io");
    sb.run(&["layer", "add", f, "WALL", "--color", "#3366cc"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "100,0", "--as", "l1", "--layer", "WALL"]).data();
    sb.run(&["draw", "circle", f, "--center", "50,30", "--radius", "20", "--as", "c1"]).data();
    sb.run(&["draw", "arc", f, "--center", "0,0", "--radius", "10", "--start", "0", "--end", "90", "--as", "a1"]).data();
    sb.run(&["draw", "point", f, "--at", "3,4", "--as", "p1"]).data();
    sb.run(&["draw", "rect", f, "--from", "0,0", "--to", "10,10", "--as", "r1"]).data();
    sb.run(&["draw", "text", f, "--at", "5,5", "--text", "HI", "--height", "2", "--as", "t1"]).data();

    let dxf = sb.run(&["io", "export", f, "-o", "out.dxf"]).data();
    assert_eq!(dxf["format"], "dxf");
    assert_eq!(dxf["entities"], 6);
    let text = String::from_utf8(sb.read("out.dxf")).unwrap();
    assert!(text.contains("SECTION") && text.contains("ENTITIES") && text.contains("EOF"));
    for kw in ["LINE", "CIRCLE", "ARC", "POINT", "POLYLINE", "TEXT"] {
        assert!(text.contains(kw), "DXF 缺少 {kw} 实体");
    }

    let imported = sb.run(&["io", "import", "out.dxf", "-o", "back.cadr"]).data();
    assert_eq!(imported["format"], "dxf");
    assert_eq!(imported["entities"], 6, "原生实体 DXF 往返数量应一致: {imported}");

    // 回读后几何保持：找到圆实体量半径，找到多段线量面积
    let circles = sb.run(&["query", "list", "back.cadr", "--type", "circle"]).data();
    assert_eq!(circles["count"], 1);
    let c_alias = circles["entities"][0]["alias"].as_str().unwrap().to_string();
    let rad = sb.run(&["query", "measure", "radius", "back.cadr", &c_alias]).data();
    assert!(approx(num(&rad["radius"]), 20.0, 1e-6));
    let polys = sb.run(&["query", "list", "back.cadr", "--type", "polyline"]).data();
    let p_alias = polys["entities"][0]["alias"].as_str().unwrap().to_string();
    let area = sb.run(&["query", "measure", "area", "back.cadr", "--targets", &p_alias]).data();
    assert!(approx(num(&area["area"]), 100.0, 1e-6), "10×10 矩形面积: {area}");

    // SVG / JSON 导出
    let svg = sb.run(&["io", "export", f, "-o", "out.svg"]).data();
    assert_eq!(svg["format"], "svg");
    assert!(String::from_utf8(sb.read("out.svg")).unwrap().contains("<svg"));

    let js = sb.run(&["io", "export", f, "-o", "out.json"]).data();
    assert_eq!(js["format"], "json");
    let parsed: Value = serde_json::from_slice(&sb.read("out.json")).unwrap();
    assert_eq!(parsed["format"], "cadrs-drawing/1");
    assert!(parsed["document"].is_object());

    let png = sb.run(&["io", "export", f, "-o", "out.png", "--width", "320", "--height", "240"]).data();
    assert_eq!(png["format"], "png");
    assert_eq!(png_dims(&sb.read("out.png")), (320, 240));

    let unsupported = sb.run(&["io", "export", f, "-o", "out.pdf"]);
    assert_eq!(unsupported.err_code(), "E_UNSUPPORTED");
}

#[test]
fn io_import_refuses_overwrite_without_force() {
    let (sb, f) = new_drawing("io_force");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();
    sb.run(&["io", "export", f, "-o", "a.dxf"]).data();
    sb.run(&["io", "import", "a.dxf", "-o", "copy.cadr"]).data();
    let again = sb.run(&["io", "import", "a.dxf", "-o", "copy.cadr"]);
    assert_eq!(again.err_code(), "E_IO");
    assert_eq!(again.code, 1);
    let forced = sb.run(&["io", "import", "a.dxf", "-o", "copy.cadr", "--force"]).data();
    assert_eq!(forced["entities"], 1);
    let missing = sb.run(&["io", "import", "nope.dxf", "-o", "x.cadr"]);
    assert_eq!(missing.err_code(), "E_IO");
}

#[test]
fn history_undo_redo_log() {
    let (sb, f) = new_drawing("history");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();
    sb.run(&["draw", "line", f, "--from", "0,10", "--to", "10,10", "--as", "l2"]).data();
    sb.run(&["draw", "line", f, "--from", "0,20", "--to", "10,20", "--as", "l3"]).data();
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 3);

    let undo = sb.run(&["history", "undo", f, "--steps", "2"]).data();
    assert_eq!(undo["steps"], 2);
    assert_eq!(undo["entities"], 1);
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 1);

    let redo = sb.run(&["history", "redo", f, "--steps", "1"]).data();
    assert_eq!(redo["steps"], 1);
    assert_eq!(redo["entities"], 2);

    // 只读查询不应进入撤销栈
    sb.run(&["query", "list", f]).data();
    sb.run(&["query", "bbox", f]).data();
    let log = sb.run(&["history", "log", f]).data();
    assert_eq!(log["undo_depth"], 2);
    assert_eq!(log["redo_depth"], 1);
    let undo_labels: Vec<&str> = log["undo"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(undo_labels.iter().all(|l| !l.starts_with("query.")), "只读命令不应入栈: {undo_labels:?}");

    // 参数校验
    let bad = sb.run(&["history", "undo", f, "--steps", "abc"]);
    assert_eq!(bad.code, 2);
    assert_eq!(bad.err_code(), "E_USAGE");
}

#[test]
fn doc_audit_and_stats() {
    let (sb, f) = new_drawing("audit");
    sb.run(&["layer", "add", f, "A"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "l1"]).data();
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "0,10", "--as", "l2", "--layer", "A"]).data();
    sb.run(&["draw", "circle", f, "--center", "0,0", "--radius", "5", "--as", "c1"]).data();

    let audit = sb.run(&["doc", "audit", f]).data();
    assert_eq!(audit["ok"], true);
    assert_eq!(audit["count"], 0);
    assert_eq!(audit["entities_checked"], 3);

    let stats = sb.run(&["doc", "stats", f]).data();
    assert_eq!(stats["entities"], 3);
    assert_eq!(stats["by_type"]["line"], 2);
    assert_eq!(stats["by_type"]["circle"], 1);
    assert_eq!(stats["by_layer"]["A"], 1);
    assert_eq!(stats["by_layer"]["ModelSpace"], 2);

    // 手动把半径改成非法值 → audit 应报告问题
    let raw = String::from_utf8(sb.read(f)).unwrap();
    let mut doc: Value = serde_json::from_str(&raw).unwrap();
    let entities = doc["document"]["entities"].as_object_mut().expect("entities 对象");
    let (_, circle) = entities.iter_mut().find(|(_, e)| e["geometry"]["Circle"].is_object()).expect("找到圆实体");
    circle["geometry"]["Circle"]["radius"] = serde_json::json!(-1.0);
    sb.write(f, &serde_json::to_string(&doc).unwrap());
    let audit = sb.run(&["doc", "audit", f]).data();
    assert_eq!(audit["ok"], false);
    assert_eq!(audit["count"], 1);
    assert!(audit["issues"][0]["problems"][0].as_str().unwrap().contains("半径"));
}

// ============================================================================
// apply（批量 ops）/ run / shell
// ============================================================================

#[test]
fn apply_batch_ops_aliases_and_dry_run() {
    let (sb, f) = new_drawing("apply");
    sb.write(
        "ops.json",
        r##"{"ops":[
            {"op":"layer.add","name":"walls","color":"#ff6600"},
            {"op":"draw.polyline","points":[[0,0],[200,0],[200,120],[0,120]],"closed":true,"layer":"walls","as":"room"},
            {"op":"draw.circle","center":[100,60],"radius":30,"as":"c1"},
            {"op":"draw.text","at":[95,125],"text":"Plan A","height":8},
            {"op":"draw.dim_linear","p1":[0,0],"p2":[200,0],"at":[100,-15]},
            {"op":"edit.move","targets":["c1"],"by":[10,0]}
        ]}"##,
    );
    let d = sb.run(&["apply", f, "ops.json"]).data();
    assert_eq!(d["applied"], 6);
    assert_eq!(d["entities"], 4, "room + c1 + text + dim（edit.move 不新增实体）");
    assert_eq!(d["layers"], 3, "ModelSpace + PaperSpace + walls");
    assert!(d["aliases"]["room"].is_string() || d["aliases"]["room"].is_null());
    assert!(d["aliases"]["c1"].is_string(), "apply 应返回建立的别名映射: {d}");

    // 别名跨调用稳定
    let got = sb.run(&["query", "get", f, "room"]).data();
    assert_eq!(got["type"], "polyline");
    let bb = sb.run(&["query", "bbox", f, "c1"]).data();
    assert!(approx(num(&bb["min"][0]), 80.0, 1e-6), "圆被移动了 10: {bb}");

    // --dry-run 不落盘
    let before = sb.read(f);
    let dry_ops = r#"[{"op":"draw.line","from":[0,0],"to":[5,5],"as":"dry"}]"#;
    sb.write("dry.json", dry_ops);
    let dry = sb.run(&["apply", f, "dry.json", "--dry-run"]).data();
    assert_eq!(dry["applied"], 1);
    assert_eq!(sb.read(f), before, "--dry-run 不应修改文件");
    let not_found = sb.run(&["query", "get", f, "dry"]);
    assert_eq!(not_found.err_code(), "E_NOT_FOUND");

    // 数组形式也接受
    sb.write("arr.json", r#"[{"op":"draw.point","at":[1,2],"as":"pt"}]"#);
    let arr = sb.run(&["apply", f, "arr.json"]).data();
    assert_eq!(arr["applied"], 1);
    let pt = sb.run(&["query", "get", f, "pt"]).data();
    assert_eq!(pt["type"], "point");
}

#[test]
fn apply_rolls_back_entire_batch_on_error() {
    let (sb, f) = new_drawing("apply_rb");
    sb.run(&["draw", "line", f, "--from", "0,0", "--to", "10,0", "--as", "keep"]).data();
    let before = sb.read(f);

    sb.write(
        "bad.json",
        r#"[
            {"op":"draw.line","from":[0,0],"to":[10,10],"as":"step0"},
            {"op":"layer.add","name":"L1"},
            {"op":"draw.circle","center":[0,0],"radius":5,"layer":"ghost","as":"step2"}
        ]"#,
    );
    let run = sb.run(&["apply", f, "bad.json"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.err_code(), "E_UNKNOWN_LAYER");
    let err = run.err_json();
    assert_eq!(err["op_index"], 2, "应报告失败 op 的下标: {err}");
    assert!(err["hint"].as_str().unwrap_or("").contains("回滚"), "hint 应说明已回滚: {err}");
    assert_eq!(sb.read(f), before, "失败批处理后文件字节必须保持不变");

    // 文件状态确实没有 step0 / L1
    assert_eq!(sb.run(&["query", "list", f]).data()["count"], 1);
    let ghost = sb.run(&["query", "get", f, "step0"]);
    assert_eq!(ghost.err_code(), "E_NOT_FOUND");

    // 未知 op
    sb.write("unknown.json", r#"[{"op":"draw.teleport","to":[0,0]}]"#);
    let unk = sb.run(&["apply", f, "unknown.json"]);
    assert_eq!(unk.err_code(), "E_UNKNOWN_OP");
    assert_eq!(sb.read(f), before);
}

#[test]
fn apply_reports_usage_errors_clearly() {
    let (sb, f) = new_drawing("apply_err");
    sb.write("broken.json", "{ not json");
    let broken = sb.run(&["apply", f, "broken.json"]);
    assert_eq!(broken.err_code(), "E_FORMAT");
    assert_eq!(broken.code, 1);

    sb.write("shape.json", r#"{"ops":"nope"}"#);
    let shape = sb.run(&["apply", f, "shape.json"]);
    assert_eq!(shape.err_code(), "E_FORMAT");

    let missing = sb.run(&["apply", f, "does_not_exist.json"]);
    assert_eq!(missing.err_code(), "E_IO");

    sb.write("empty.json", r#"[]"#);
    let empty = sb.run(&["apply", f, "empty.json"]);
    assert_eq!(empty.err_code(), "E_BAD_ARG");

    sb.write("good.json", r#"{"ops":[{"op":"draw.point","at":[1,1]}]}"#);
    let missing_file = sb.run(&["apply", "nope.cadr", "good.json"]);
    assert_eq!(missing_file.err_code(), "E_IO");
    // 坏 ops 优先于打开图纸失败（参数校验先于 IO）
    let bad_first = sb.run(&["apply", "nope.cadr", "shape.json"]);
    assert_eq!(bad_first.err_code(), "E_FORMAT");
}

#[test]
fn apply_reads_ops_from_stdin() {
    let (sb, f) = new_drawing("apply_stdin");
    let input = r#"{"ops":[{"op":"draw.line","from":[0,0],"to":[30,40],"as":"l1"},{"op":"query.bbox"}]}"#;
    let d = sb.run_with_stdin(&["apply", f, "-"], Some(input)).data();
    assert_eq!(d["applied"], 2);
    assert_eq!(d["entities"], 1);
    let dist = sb.run(&["query", "measure", "distance", f, "--target", "l1"]).data();
    assert!(approx(num(&dist["distance"]), 50.0, 1e-9));

    let single = r#"[{"op":"draw.point","at":[7,8],"as":"p1"}]"#;
    let d2 = sb.run_with_stdin(&["apply", f, "-"], Some(single)).data();
    assert_eq!(d2["applied"], 1);
    assert!(sb.run(&["query", "get", f, "p1"]).data()["id"].is_string());
}

#[test]
fn run_script_executes_lines_and_reports_failing_line() {
    let (sb, f) = new_drawing("run");
    sb.write(
        "build.scr",
        "# 注释行会被忽略\n\
         \n\
         layer add WALL --color \"#cc3333\"\n\
         draw line --from 0,0 --to 100,0 --layer WALL --as wall1\n\
         draw rect --from 0,0 --to 100,60 --layer WALL --as room\n\
         draw text --at 10,50 --text \"hello world\" --height 5 --as label\n\
         query bbox\n",
    );
    let d = sb.run(&["run", f, "build.scr"]).data();
    assert_eq!(d["steps"], 5);
    assert_eq!(d["entities"], 3);
    assert_eq!(d["script"], "build.scr");
    let me = sb.run(&["query", "get", f, "label"]).data();
    assert_eq!(me["type"], "text");
    let layer = sb.run(&["query", "list", f, "--layer", "WALL"]).data();
    assert_eq!(layer["count"], 2);

    // 失败脚本：前面的步骤已保存，错误消息带行号
    let before = sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap();
    sb.write(
        "bad.scr",
        "draw line --from 0,0 --to 5,5 --as ok1\n\
         draw circle --center 0,0 --radius -1\n\
         draw line --from 0,0 --to 9,9 --as never\n",
    );
    let bad = sb.run(&["run", f, "bad.scr"]);
    assert_eq!(bad.code, 1);
    let err = bad.err_json();
    assert_eq!(err["code"], "E_BAD_ARG");
    assert!(err["message"].as_str().unwrap().contains("第 2 行"), "错误消息应带行号: {err}");
    assert_eq!(sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap(), before + 1);
    let never = sb.run(&["query", "get", f, "never"]);
    assert_eq!(never.err_code(), "E_NOT_FOUND");

    // 引号未闭合 → 用法错误
    sb.write("quote.scr", "draw text --at 0,0 --text \"oops\n");
    let q = sb.run(&["run", f, "quote.scr"]);
    assert_eq!(q.err_code(), "E_USAGE");

    // 脚本中不能嵌套 run / shell
    sb.write("nest.scr", "run other.scr\n");
    let nest = sb.run(&["run", f, "nest.scr"]);
    assert_eq!(nest.err_code(), "E_USAGE");
}

#[test]
fn shell_repl_piped_commands() {
    let (sb, f) = new_drawing("shell");
    let input = "\
draw point --at 5,5 --as sp1\n\
draw circle --center 0,0 --radius 3 --as sc1\n\
query list\n\
!{\"op\":\"draw.line\",\"from\":[0,0],\"to\":[10,0],\"as\":\"sl1\"}\n\
!{\"ops\":[{\"op\":\"edit.move\",\"targets\":[\"sl1\"],\"by\":[0,5]}]}\n\
draw circle --center 0,0 --radius -1\n\
help\n\
query bbox\n\
quit\n\
draw point --at 99,99 --as after_quit\n";
    let run = sb.run_with_stdin(&["shell", f], Some(input));
    assert_eq!(run.code, 0, "stderr={}", run.stderr);
    // stdout 每行一个信封：前 7 条命令（help 与失败行不产生成功信封，失败行产生错误信封）
    let lines: Vec<Value> = run
        .stdout
        .lines()
        .filter(|l| l.trim().starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("shell 输出非 JSON: {e}: {l}")))
        .collect();
    let cmds: Vec<&str> = lines.iter().map(|j| j["command"].as_str().unwrap_or("")).collect();
    assert_eq!(
        cmds,
        vec!["draw.point", "draw.circle", "query.list", "apply", "apply", "shell", "query.bbox"],
        "shell 命令序列: {cmds:?}"
    );
    assert_eq!(lines[3]["ok"], true);
    assert_eq!(lines[3]["data"]["applied"], 1);
    assert_eq!(lines[4]["ok"], true);
    assert_eq!(lines[5]["ok"], false, "失败命令应输出错误信封");
    assert_eq!(lines[5]["error"]["code"], "E_BAD_ARG");
    // 包围盒：圆 r=3（-3..3）、点 (5,5)、移到 y=5 的线段 (0..10)
    let bb = &lines[6]["data"];
    assert!(approx(num(&bb["width"]), 13.0, 1e-6), "bbox: {}", lines[6]);
    assert!(approx(num(&bb["height"]), 8.0, 1e-6), "bbox: {}", lines[6]);
    // 帮助走 stderr，且不会在 quit 之后继续执行
    assert!(run.stderr.contains("help"), "stderr 应包含帮助/提示: {}", run.stderr);
    assert_eq!(run.stderr.matches("cadrs>").count(), 9, "除 quit 外的 9 个输入行各有一个提示符: {}", run.stderr);
    let after = sb.run(&["query", "get", f, "after_quit"]);
    assert_eq!(after.err_code(), "E_NOT_FOUND");
    // 全部修改都已落盘：sp1 点 + sc1 圆 + sl1 线
    let listed = sb.run(&["query", "list", f]).data();
    assert_eq!(listed["count"], 3);
}

#[test]
fn shell_rejects_nested_and_unknown_commands() {
    let (sb, f) = new_drawing("shell_bad");
    let run = sb.run_with_stdin(&["shell", f], Some("run x.scr\nshell y.cadr\nnotacommand\nquit\n"));
    assert_eq!(run.code, 0);
    let lines: Vec<Value> = run.stdout.lines().filter(|l| l.trim().starts_with('{')).map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3, "三条错误信封: {lines:?}");
    assert!(lines.iter().all(|j| j["ok"] == false));
    assert!(lines[0]["error"]["message"].as_str().unwrap().contains("run"));
}

// ============================================================================
// 端到端验收（plan §6.7）
// ============================================================================

#[test]
fn e2e_room_plan_apply_render_export_import() {
    let sb = Sb::new("e2e");
    sb.run(&["doc", "new", "room.cadr", "--name", "Room Plan", "--units", "mm"]).data();
    sb.write(
        "room.json",
        r##"{"ops":[
            {"op":"layer.add","name":"WALL","color":"#333333","line_weight":0.5},
            {"op":"layer.add","name":"DOOR","color":"#cc8833"},
            {"op":"layer.add","name":"WINDOW","color":"#3399cc"},
            {"op":"layer.add","name":"TEXT","color":"#222222"},
            {"op":"draw.polyline","points":[[0,0],[400,0],[400,300],[0,300]],"closed":true,"layer":"WALL","as":"room"},
            {"op":"draw.arc","center":[400,60],"radius":60,"start":90,"end":180,"layer":"DOOR","as":"door"},
            {"op":"draw.line","from":[60,300],"to":[160,300],"layer":"WINDOW","as":"win1"},
            {"op":"draw.line","from":[60,300],"to":[60,340],"layer":"WINDOW","as":"win2"},
            {"op":"draw.text","at":[150,150],"text":"ROOM A","height":24,"layer":"TEXT","as":"title"}
        ]}"##,
    );
    let applied = sb.run(&["apply", "room.cadr", "room.json"]).data();
    assert_eq!(applied["applied"], 9);
    assert_eq!(applied["entities"], 5);

    // 渲染 PNG 并校验文件头与尺寸
    let png = sb.run(&["render", "room.cadr", "-o", "room.png", "--width", "800", "--height", "600", "--grid"]).data();
    assert_eq!(png["entities"], 5);
    assert_eq!(png_dims(&sb.read("room.png")), (800, 600));

    // 导出 DXF 后回读：全部使用 DXF 原生实体类型，实体数应一致
    let dxf = sb.run(&["io", "export", "room.cadr", "-o", "room.dxf"]).data();
    assert_eq!(dxf["entities"], 5);
    let imported = sb.run(&["io", "import", "room.dxf", "-o", "room_back.cadr"]).data();
    assert_eq!(imported["entities"], 5, "DXF 回读实体数应与导出前一致: {imported}");
    let stats = sb.run(&["doc", "stats", "room_back.cadr"]).data();
    assert_eq!(stats["by_type"]["polyline"], 1);
    assert_eq!(stats["by_type"]["arc"], 1);
    assert_eq!(stats["by_type"]["line"], 2);
    assert_eq!(stats["by_type"]["text"], 1);

    // 回读图再渲染一次也能出图
    let png2 = sb.run(&["render", "room_back.cadr", "-o", "room_back.png", "--width", "400", "--height", "300"]).data();
    assert_eq!(png_dims(&sb.read("room_back.png")), (400, 300));
    assert_eq!(png2["entities"], 5);

    // 回读图的房间面积保持不变：找到多段线实体单独量面积
    let polys = sb.run(&["query", "list", "room_back.cadr", "--type", "polyline"]).data();
    let room_alias = polys["entities"][0]["alias"].as_str().unwrap().to_string();
    let area = sb.run(&["query", "measure", "area", "room_back.cadr", "--targets", &room_alias]).data();
    assert!(approx(num(&area["area"]), 120000.0, 1e-6), "房间 400×300 面积: {area}");

    // doc info / audit / stats 收尾检查
    let info = sb.run(&["doc", "info", "room.cadr"]).data();
    assert_eq!(info["entities"], 5);
    assert_eq!(info["layers"], 6);
    let audit = sb.run(&["doc", "audit", "room.cadr"]).data();
    assert_eq!(audit["ok"], true);
}

#[test]
fn draw_cli_hatch_holes_dim_chain_overrides_and_leader_arrow() {
    let (sb, f) = new_drawing("cli_depth");
    sb.run(&["layer", "add", f, "DIM", "--color", "#475569"]).data();
    sb.run(&["layer", "add", f, "NOTE", "--color", "#b45309"]).data();

    // 1) 填充孔洞：实心与图案填充，--hole 可给点串
    sb.run(&["draw", "hatch", f, "--boundary", "0,0 100,0 100,60 0,60", "--hole", "30,20 70,20 70,40 30,40", "--pattern", "SOLID", "--color", "#336699", "--as", "hs"]).data();
    sb.run(&["draw", "hatch", f, "--boundary", "0,0 100,0 100,60 0,60", "--hole", "30,20 70,20 70,40 30,40", "--pattern", "ANSI31", "--as", "hp"]).data();
    let hs = sb.run(&["query", "get", f, "hs"]).data();
    let paths = hs["geometry"]["Hatch"]["boundary_paths"].as_array().expect("boundary_paths");
    assert_eq!(paths.len(), 2, "outer + hole: {hs}");
    assert_eq!(paths[1]["is_outer"], false);
    // 两个填充 + 渲染成功（孔洞按偶奇挖空，不崩溃）
    let png = sb.run(&["render", f, "-o", "holes.png", "--width", "600", "--height", "400", "--view", "extents"]).data();
    assert_eq!(png["entities"], 2);
    assert_eq!(png_dims(&sb.read("holes.png")), (600, 400));

    // 2) 连续标注：一个命令生成整条尺寸链
    let chain = sb.run(&["draw", "dim", "chain", f, "--points", "0,0 560,0 912,0 1320,0", "--offset", "-40", "--text-height", "12", "--layer", "DIM"]).data();
    assert_eq!(chain["type"], "dim_chain");
    assert_eq!(chain["count"], 3);
    let aliases: Vec<&str> = chain["aliases"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(aliases.len(), 3);
    let d0 = sb.run(&["query", "get", f, aliases[0]]).data();
    assert!(approx(num(&d0["geometry"]["Dimension"]["measurement"]), 560.0, 1e-6), "d0: {d0}");
    assert_eq!(d0["geometry"]["Dimension"]["text"], "560");
    let d2 = sb.run(&["query", "get", f, aliases[2]]).data();
    assert!(approx(num(&d2["geometry"]["Dimension"]["measurement"]), 408.0, 1e-6), "d2: {d2}");
    // 竖直尺寸链 + 前后缀
    let chain_v = sb.run(&["draw", "dim", "chain", f, "--points", "0,0 0,470 0,960", "--at", "-30,0", "--text-height", "10", "--prefix", "L=", "--suffix", " mm", "--layer", "DIM"]).data();
    assert_eq!(chain_v["count"], 2);
    let va = chain_v["aliases"][1].as_str().unwrap();
    let dv = sb.run(&["query", "get", f, va]).data();
    assert_eq!(dv["geometry"]["Dimension"]["text"], "L=490 mm");

    // 3) 标注文字覆写：--text / --prefix / --suffix
    sb.run(&["draw", "dim", "linear", f, "--p1", "0,300", "--p2", "80,300", "--text", "6X Ø18", "--layer", "DIM", "--as", "d_ov"]).data();
    let ov = sb.run(&["query", "get", f, "d_ov"]).data();
    assert_eq!(ov["geometry"]["Dimension"]["text"], "6X Ø18");
    sb.run(&["draw", "dim", "diameter", f, "--center", "300,300", "--point", "320,300", "--radius", "20", "--prefix", "6X ", "--suffix", " 通孔", "--layer", "DIM", "--as", "d_dia"]).data();
    let dia = sb.run(&["query", "get", f, "d_dia"]).data();
    assert_eq!(dia["geometry"]["Dimension"]["text"], "6X Ø40 通孔");

    // 4) 引线实心箭头：leader 现在是 polyline + solid 箭头 + text
    let before = sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap();
    let ld = sb.run(&["draw", "leader", f, "--points", "50,50 70,70 100,70", "--text", "C30", "--height", "8", "--layer", "NOTE", "--as", "ld1"]).data();
    let arrow_id = ld["arrow_id"].as_str().expect("arrow_id").to_string();
    let after = sb.run(&["query", "list", f]).data()["count"].as_u64().unwrap();
    assert_eq!(after, before + 3, "polyline + arrow + text");
    let arrow = sb.run(&["query", "get", f, &arrow_id]).data();
    assert_eq!(arrow["type"], "solid", "arrow entity: {arrow}");
    assert_eq!(arrow["layer"], "NOTE");

    // 错误输入：单点尺寸链 → E_BAD_ARG
    let bad = sb.run(&["draw", "dim", "chain", f, "--points", "0,0"]);
    assert_eq!(bad.err_code(), "E_BAD_ARG");

    // 目录包含新 op 与参数
    let cat = sb.run(&["ops"]).raw_json();
    let arr = cat.as_array().expect("ops catalog array");
    assert!(arr.iter().any(|o| o["name"] == "draw.dim_chain"), "draw.dim_chain listed");
    let hatch = arr.iter().find(|o| o["name"] == "draw.hatch").unwrap();
    assert!(hatch["params"].as_array().unwrap().iter().any(|p| p["name"] == "holes"));
}
