//! C ABI：把 Cadrs 以 `extern "C"` 函数暴露给 C/C++/C#/Python/Node 等非 Rust 语言调用。
//!
//! 约定：
//! - 所有 `*mut c_char` 返回值都是堆分配的 UTF-8 JSON 字符串，用完后必须调用 [`cadrs_string_free`]；
//! - 返回 `null` 表示调用失败（参数为空指针或 panic）；
//! - [`cadrs_exec`]、[`cadrs_exec_batch`] 返回统一信封：`{"ok":true,"data":...}` 或
//!   `{"ok":false,"error":{"code":"...","message":"...","hint":"..."}}`；
//! - 文档对象必须用 [`cadrs_doc_free`] 释放；修改不会自动落盘，需显式调用 [`cadrs_doc_save`]。
//!
//! 所有函数都经 `catch_unwind` 包裹，Rust 侧 panic 不会跨越 FFI 边界。

use std::ffi::{c_char, c_int, CStr, CString};
use std::panic::catch_unwind;

use serde_json::{json, Value};

use crate::app::{exec_batch, exec_op, op_catalog, parse_ops_value, resolve_viewport, AppError, DrawingFile, ViewState};
use crate::data_structure::Units;
use crate::render::frame::{build_frame, FrameOptions};
use crate::render::viewport::Viewport;

/// 不透明文档句柄（内部为 [`DrawingFile`]）。
pub struct CadDocument {
    inner: DrawingFile,
}

const VERSION_CSTR: &str = "2026.0.1227\0";

fn to_cstring_opt(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(c) => c.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn to_cstring_lossy(s: String) -> *mut c_char {
    let cleaned: String = s.chars().filter(|c| *c != '\0').collect();
    to_cstring_opt(cleaned)
}

/// 从 C 字符串读取 &str；空指针返回 `None`。
unsafe fn read_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok()
}

fn envelope_ok(data: Value) -> String {
    json!({"ok": true, "data": data}).to_string()
}

fn envelope_err(e: &AppError) -> String {
    json!({"ok": false, "error": e}).to_string()
}

fn error_json(code: &str, message: impl Into<String>) -> String {
    let e = AppError::new(code, message);
    envelope_err(&e)
}

/// 返回 Cadrs 版本号（静态字符串，无需释放）。
#[no_mangle]
pub extern "C" fn cadrs_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}

/// 释放由本库返回的 JSON 字符串（传入 `null` 安全）。
#[no_mangle]
pub extern "C" fn cadrs_string_free(s: *mut c_char) {
    if !s.is_null() {
        unsafe {
            drop(CString::from_raw(s));
        }
    }
}

/// 新建文档（单位默认 mm），失败返回 `null`。
#[no_mangle]
pub extern "C" fn cadrs_doc_new(name: *const c_char) -> *mut CadDocument {
    let result = catch_unwind(|| {
        let name = unsafe { read_str(name) }.unwrap_or("Untitled").to_string();
        Box::into_raw(Box::new(CadDocument {
            inner: DrawingFile::new(name, Units::Millimeters),
        }))
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 打开 `.cadr` / `.dxf` / `.svg` 图纸；失败返回 `null`。
#[no_mangle]
pub extern "C" fn cadrs_doc_open(path: *const c_char) -> *mut CadDocument {
    let result = catch_unwind(|| {
        let Some(path) = (unsafe { read_str(path) }) else { return std::ptr::null_mut() };
        match DrawingFile::open(std::path::Path::new(path)) {
            Ok(f) => Box::into_raw(Box::new(CadDocument { inner: f })),
            Err(_) => std::ptr::null_mut(),
        }
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 保存文档（`.cadr` JSON；`.dxf` / `.svg` 按扩展名导出）。返回 0 成功，非 0 失败。
#[no_mangle]
pub extern "C" fn cadrs_doc_save(doc: *mut CadDocument, path: *const c_char) -> c_int {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return 1;
        }
        let Some(path) = (unsafe { read_str(path) }) else { return 2 };
        let doc = unsafe { &mut *doc };
        let p = std::path::Path::new(path);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let r = match ext.as_str() {
            "dxf" => write_text(p, &crate::io::dxf::export(&doc.inner.doc)),
            "svg" => crate::io::svg::export(&doc.inner.doc).map_err(AppError::render).and_then(|s| write_text(p, &s)),
            _ => doc.inner.save(p),
        };
        if r.is_ok() { 0 } else { 3 }
    });
    result.unwrap_or(4)
}

fn write_text(path: &std::path::Path, text: &str) -> Result<(), AppError> {
    std::fs::write(path, text).map_err(|e| AppError::io(format!("写入 {} 失败: {e}", path.display())))
}

/// 释放文档对象（传入 `null` 安全）。
#[no_mangle]
pub extern "C" fn cadrs_doc_free(doc: *mut CadDocument) {
    if !doc.is_null() {
        let _ = catch_unwind(|| unsafe {
            drop(Box::from_raw(doc));
        });
    }
}

/// 执行单条 op（`{"op":"draw.line",...}`），返回信封 JSON。
#[no_mangle]
pub extern "C" fn cadrs_exec(doc: *mut CadDocument, op_json: *const c_char) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let Some(src) = (unsafe { read_str(op_json) }) else {
            return to_cstring_lossy(error_json("E_USAGE", "op_json 为空"));
        };
        let value: Value = match serde_json::from_str(src) {
            Ok(v) => v,
            Err(e) => return to_cstring_lossy(error_json("E_FORMAT", format!("op_json 不是合法 JSON: {e}"))),
        };
        let doc = unsafe { &mut *doc };
        match exec_op(&mut doc.inner, &value) {
            Ok(data) => to_cstring_lossy(envelope_ok(data)),
            Err(e) => to_cstring_lossy(envelope_err(&e)),
        }
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 批量执行 op（`{"ops":[...]}` 或 `[...]`），任一步失败整批回滚。
#[no_mangle]
pub extern "C" fn cadrs_exec_batch(doc: *mut CadDocument, ops_json: *const c_char) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let Some(src) = (unsafe { read_str(ops_json) }) else {
            return to_cstring_lossy(error_json("E_USAGE", "ops_json 为空"));
        };
        let value: Value = match serde_json::from_str(src) {
            Ok(v) => v,
            Err(e) => return to_cstring_lossy(error_json("E_FORMAT", format!("ops_json 不是合法 JSON: {e}"))),
        };
        let ops = match parse_ops_value(&value) {
            Ok(o) => o,
            Err(e) => return to_cstring_lossy(envelope_err(&e)),
        };
        let doc = unsafe { &mut *doc };
        match exec_batch(&mut doc.inner, &ops) {
            Ok(data) => to_cstring_lossy(envelope_ok(data)),
            Err(e) => to_cstring_lossy(envelope_err(&e)),
        }
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 生成显示列表 Frame（JSON）。`options_json` 可为空或 `null`，字段见 [`FrameOptions`]；
/// 若未给出 `viewport`，按 `width`/`height` 与文档外接矩形自动适配。
#[no_mangle]
pub extern "C" fn cadrs_frame(doc: *mut CadDocument, options_json: *const c_char) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let raw = unsafe { read_str(options_json) }.unwrap_or("").trim();
        let mut value: Value = if raw.is_empty() || raw == "null" {
            json!({})
        } else {
            match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => return to_cstring_lossy(error_json("E_FORMAT", format!("options_json 不是合法 JSON: {e}"))),
            }
        };
        if !value.is_object() {
            return to_cstring_lossy(error_json("E_FORMAT", "options_json 必须是 JSON 对象"));
        }
        let width = value.get("width").and_then(|v| v.as_f64()).unwrap_or(800.0).clamp(1.0, 10000.0);
        let height = value.get("height").and_then(|v| v.as_f64()).unwrap_or(600.0).clamp(1.0, 10000.0);
        if value.get("width").is_none() {
            value["width"] = json!(width);
        }
        if value.get("height").is_none() {
            value["height"] = json!(height);
        }
        if value.get("viewport").is_none_or(|v| v.is_null()) {
            let vp = if value.get("auto_viewport").and_then(|v| v.as_bool()) == Some(false) {
                ViewState::default().viewport(width, height)
            } else {
                resolve_viewport(&doc.inner, Some("extents"), None, width, height).unwrap_or_else(|_| ViewState::default().viewport(width, height))
            };
            match serde_json::to_value(vp) {
                Ok(v) => value["viewport"] = v,
                Err(e) => return to_cstring_lossy(error_json("E_FORMAT", format!("无法序列化视口: {e}"))),
            }
        }
        let opts: FrameOptions = match serde_json::from_value(value) {
            Ok(o) => o,
            Err(e) => return to_cstring_lossy(error_json("E_BAD_ARG", format!("FrameOptions 解析失败: {e}"))),
        };
        let frame = build_frame(&doc.inner.doc, &opts);
        to_cstring_lossy(frame.to_json())
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 解析视口 JSON（`null`/空 → 按文档 extents 的 800×600 视口）。
fn parse_viewport(doc: &DrawingFile, view_json: *const c_char) -> Result<Viewport, AppError> {
    let raw = unsafe { read_str(view_json) }.unwrap_or("").trim();
    if raw.is_empty() || raw == "null" {
        return resolve_viewport(doc, Some("extents"), None, 800.0, 600.0);
    }
    serde_json::from_str::<Viewport>(raw).map_err(|e| AppError::bad_arg(format!("view_json 不是合法 Viewport: {e}")))
}

/// 点选：`(x, y)` 为屏幕像素坐标，返回 `{"hit":true,"alias":..,"id":..,"point":[wx,wy],"dist_px":..}` 或 `{"hit":false}`。
#[no_mangle]
pub extern "C" fn cadrs_pick(doc: *mut CadDocument, view_json: *const c_char, x: f64, y: f64, tol_px: f64) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let vp = match parse_viewport(&doc.inner, view_json) {
            Ok(v) => v,
            Err(e) => return to_cstring_lossy(envelope_err(&e)),
        };
        match crate::interaction::pick(&doc.inner.doc, &vp, x, y, tol_px) {
            Some(hit) => {
                let body = json!({
                    "hit": true,
                    "alias": doc.inner.alias_for(&hit.entity),
                    "entity": hit.entity.to_string(),
                    "point": [hit.point_world.x, hit.point_world.y],
                    "dist_px": hit.dist_px,
                });
                to_cstring_lossy(body.to_string())
            }
            None => to_cstring_lossy(json!({"hit": false}).to_string()),
        }
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 对象捕捉：`(x, y)` 为屏幕像素坐标，返回 `{"hit":true,"point":[wx,wy],"type":"endPoint","alias":..,"entity":..,"dist_px":..}` 或 `{"hit":false}`。
#[no_mangle]
pub extern "C" fn cadrs_snap(doc: *mut CadDocument, view_json: *const c_char, x: f64, y: f64, radius_px: f64) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let vp = match parse_viewport(&doc.inner, view_json) {
            Ok(v) => v,
            Err(e) => return to_cstring_lossy(envelope_err(&e)),
        };
        let cfg = crate::interaction::SnapConfig::all().with_intersections(true);
        match crate::interaction::snap(&doc.inner.doc, &vp, x, y, radius_px, &cfg) {
            Some(hit) => {
                let body = json!({
                    "hit": true,
                    "point": [hit.point_world.x, hit.point_world.y],
                    "type": snap_type_json(hit.snap_type),
                    "alias": hit.entity.as_ref().and_then(|id| doc.inner.alias_for(id)),
                    "entity": hit.entity.map(|id| id.to_string()),
                    "dist_px": hit.dist_px,
                });
                to_cstring_lossy(body.to_string())
            }
            None => to_cstring_lossy(json!({"hit": false}).to_string()),
        }
    });
    result.unwrap_or(std::ptr::null_mut())
}

fn snap_type_json(t: crate::snap::SnapType) -> &'static str {
    use crate::snap::SnapType::*;
    match t {
        EndPoint => "endPoint",
        MidPoint => "midPoint",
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

/// 查询 op 能力目录（JSON 数组，同 `cadrs ops --json`）。
#[no_mangle]
pub extern "C" fn cadrs_ops() -> *mut c_char {
    let result = catch_unwind(|| to_cstring_lossy(op_catalog().to_string()));
    result.unwrap_or(std::ptr::null_mut())
}

/// 读取文档摘要：`{"name","units","entities","layers","blocks","path"}`。
#[no_mangle]
pub extern "C" fn cadrs_doc_info(doc: *mut CadDocument) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let body = json!({
            "name": doc.inner.doc.name(),
            "units": crate::app::units_name(doc.inner.doc.units()),
            "entities": doc.inner.doc.entity_count(),
            "layers": doc.inner.doc.layer_count(),
            "blocks": doc.inner.doc.block_count(),
            "aliases": doc.inner.cli.aliases.len(),
            "undo": doc.inner.cli.undo.len(),
            "redo": doc.inner.cli.redo.len(),
            "path": doc.inner.path.as_ref().map(|p| p.display().to_string()),
        });
        to_cstring_lossy(envelope_ok(body))
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 撤销 `steps` 步（0 视为 1），返回 `{"undone":n}`。
#[no_mangle]
pub extern "C" fn cadrs_doc_undo(doc: *mut CadDocument, steps: u32) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let n = doc.inner.undo(steps.max(1) as usize);
        to_cstring_lossy(envelope_ok(json!({"undone": n})))
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// 重做 `steps` 步（0 视为 1），返回 `{"redone":n}`。
#[no_mangle]
pub extern "C" fn cadrs_doc_redo(doc: *mut CadDocument, steps: u32) -> *mut c_char {
    let result = catch_unwind(|| {
        if doc.is_null() {
            return to_cstring_lossy(error_json("E_USAGE", "文档句柄为空"));
        }
        let doc = unsafe { &mut *doc };
        let n = doc.inner.redo(steps.max(1) as usize);
        to_cstring_lossy(envelope_ok(json!({"redone": n})))
    });
    result.unwrap_or(std::ptr::null_mut())
}