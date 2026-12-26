//! 图纸文件（`.cad.json`）状态：文档 + 别名表 + 当前图层 + 视图 + 约束列表 + 撤销/重做栈。
//!
//! 文件格式：`{"format":"cadrs-drawing/1","document":<Document>,"cli":{...}}`，`document`
//! 部分可直接反序列化为 [`Document`]，也可被 `jq` 等工具读取；写盘采用「临时文件 + 重命名」原子写。
//! 别名 `e1…` 跨调用稳定；撤销快照上限 [`MAX_UNDO`] 条。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::data_structure::{Document, ObjectId, Units};
use crate::render::viewport::{ViewRect, Viewport};

use super::error::{AppError, AppResult};

/// 图纸文件格式标识。
pub const FORMAT: &str = "cadrs-drawing/1";
/// 撤销栈最大深度。
pub const MAX_UNDO: usize = 20;

fn default_next_alias() -> u64 {
    1
}
fn default_layer() -> String {
    "ModelSpace".to_string()
}
fn default_scale() -> f64 {
    4.0
}

/// 持久化的视图状态：视图中心（世界坐标）与缩放（像素/世界单位）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    /// 视图中心（世界坐标 `[x, y]`）。
    pub center: [f64; 2],
    /// 缩放倍率：每个世界单位对应的屏幕像素数。
    #[serde(default = "default_scale")]
    pub scale: f64,
}

impl Default for ViewState {
    fn default() -> Self {
        Self { center: [0.0, 0.0], scale: default_scale() }
    }
}

impl ViewState {
    /// 由中心与缩放构造，缩放必须为正。
    pub fn new(center: [f64; 2], scale: f64) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        Self { center, scale }
    }

    /// 生成指定像素尺寸的视口：中心对齐 `center`，每世界单位 `scale` 像素。
    pub fn viewport(&self, width: f64, height: f64) -> Viewport {
        let w = width.max(1.0);
        let h = height.max(1.0);
        let s = if self.scale.is_finite() && self.scale > 0.0 { self.scale } else { 1.0 };
        let vw = w / s;
        let vh = h / s;
        let cx = self.center[0];
        let cy = self.center[1];
        Viewport {
            origin: (0.0, 0.0),
            size: (w, h),
            zoom: s,
            rotation: 0.0,
            view_rect: ViewRect::new(cx - vw / 2.0, cy - vh / 2.0, cx + vw / 2.0, cy + vh / 2.0),
        }
    }

    /// 用世界窗口设置视图：窗口完整显示在 800×600 的默认画布内（居中、保持比例）。
    pub fn from_window(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Self {
        let (x0, x1) = if min_x <= max_x { (min_x, max_x) } else { (max_x, min_x) };
        let (y0, y1) = if min_y <= max_y { (min_y, max_y) } else { (max_y, min_y) };
        let w = (x1 - x0).max(1e-9);
        let h = (y1 - y0).max(1e-9);
        let scale = (800.0 / w).min(600.0 / h);
        Self { center: [(x0 + x1) / 2.0, (y0 + y1) / 2.0], scale }
    }

    /// 让世界包围盒 `(min_x, min_y)-(max_x, max_y)` 以 `padding` 比例留白后完整显示在 `width × height` 画布内。
    pub fn fit_bbox(min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: f64, height: f64, padding: f64) -> Self {
        let w = (max_x - min_x).abs();
        let h = (max_y - min_y).abs();
        let (bw, bh) = if w < 1e-9 && h < 1e-9 {
            (10.0, 10.0)
        } else if w < 1e-9 {
            (h * 0.5, h)
        } else if h < 1e-9 {
            (w, w * 0.5)
        } else {
            (w, h)
        };
        let pad = padding.max(0.0);
        let sw = width.max(1.0);
        let sh = height.max(1.0);
        let scale = (sw / (bw * (1.0 + 2.0 * pad))).min(sh / (bh * (1.0 + 2.0 * pad)));
        Self { center: [(min_x + max_x) / 2.0, (min_y + max_y) / 2.0], scale: scale.max(1e-9) }
    }
}

/// 持久化的约束记录。`kind` 取 18 种约束名之一（连字符形式，如 `horizontal`、`point-on-line`、
/// `equal-radius`、`parallel-x`），`entities` 为实体别名或 UUID，`value` 为角度值（度，仅 `angle` 使用），
/// `fix` 列出求解时保持不动的实体。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstraintRecord {
    /// 约束类型名。
    #[serde(rename = "type")]
    pub kind: String,
    /// 参与的实体（别名或 UUID）。
    #[serde(default)]
    pub entities: Vec<String>,
    /// 约束目标值：`angle` 为角度（度）；其余类型忽略。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// 求解时固定不动的实体（别名或 UUID）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fix: Vec<String>,
}

/// 撤销快照：一次修改前的完整可恢复状态（不含撤销/重做栈本身）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    /// 产生该快照的操作标签（如 `draw.line`、`apply 8 ops`）。
    pub label: String,
    /// 文档快照。
    pub document: Document,
    /// 别名表快照。
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// 约束列表快照。
    #[serde(default)]
    pub constraints: Vec<ConstraintRecord>,
    /// 当前图层快照。
    #[serde(default = "default_layer")]
    pub current_layer: String,
    /// 下一个自动别名序号。
    #[serde(default = "default_next_alias")]
    pub next_alias: u64,
}

/// `.cad.json` 的 `cli` 段：别名、当前图层、视图、约束与撤销/重做栈。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliState {
    /// 下一个自动别名序号（`e1`、`e2`…）。
    #[serde(default = "default_next_alias")]
    pub next_alias: u64,
    /// 别名 → 实体 UUID 字符串。
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// 新实体的默认图层名。
    #[serde(default = "default_layer")]
    pub current_layer: String,
    /// 持久化视图状态。
    #[serde(default)]
    pub view: ViewState,
    /// 参数化约束记录。
    #[serde(default)]
    pub constraints: Vec<ConstraintRecord>,
    /// 撤销栈（栈顶为最近一次修改前的快照）。
    #[serde(default)]
    pub undo: Vec<Snapshot>,
    /// 重做栈。
    #[serde(default)]
    pub redo: Vec<Snapshot>,
}

impl Default for CliState {
    fn default() -> Self {
        Self {
            next_alias: 1,
            aliases: BTreeMap::new(),
            current_layer: default_layer(),
            view: ViewState::default(),
            constraints: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

/// 文件线格式：`format` + `document` + `cli`。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DrawingWire {
    format: String,
    document: Document,
    #[serde(default)]
    cli: CliState,
}

/// 一张打开的图纸：文档、CLI 状态与来源路径。
#[derive(Debug, Clone)]
pub struct DrawingFile {
    /// 图纸文件路径（新建时先为 `None`，首次保存后写入）。
    pub path: Option<PathBuf>,
    /// 文档对象模型。
    pub doc: Document,
    /// 别名、视图、约束与撤销栈等应用状态。
    pub cli: CliState,
}

impl DrawingFile {
    /// 新建空白图纸（`ModelSpace` / `PaperSpace` 两个默认图层，毫米单位）。
    pub fn new(name: impl Into<String>, units: Units) -> Self {
        let mut doc = Document::new(name.into());
        doc.set_units(units);
        Self { path: None, doc, cli: CliState::default() }
    }

    /// 打开图纸：`.dxf` / `.svg` 走导入器（自动建立 `e1…` 别名），其余按 `.cad.json` 解析。
    pub fn open(path: impl AsRef<Path>) -> AppResult<Self> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|e| AppError::io(format!("无法读取文件 {}: {e}", path.display())))?;
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext == "dxf" || ext == "svg" {
            let doc = if ext == "dxf" {
                crate::io::dxf::import(&text).map_err(|e| AppError::format(format!("DXF 解析失败: {e}")))?
            } else {
                crate::io::svg::import(&text).map_err(|e| AppError::format(format!("SVG 解析失败: {e}")))?
            };
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("drawing").to_string();
            let mut file = Self::from_doc(doc, name);
            file.path = Some(path.to_path_buf());
            file.assign_missing_aliases();
            Ok(file)
        } else {
            let wire: DrawingWire = serde_json::from_str(&text)
                .map_err(|e| AppError::format(format!("图纸 JSON 解析失败: {e}")).with_hint("期望 {\"format\":\"cadrs-drawing/1\",\"document\":{...}}"))?;
            if wire.format != FORMAT {
                return Err(AppError::format(format!("不支持的图纸格式 '{}'（期望 {FORMAT}）", wire.format)));
            }
            Ok(Self { path: Some(path.to_path_buf()), doc: wire.document, cli: wire.cli })
        }
    }

    /// 用已有文档加默认 CLI 状态构造图纸（文档名沿用 `doc.name()`）。
    pub fn from_doc(doc: Document, _fallback_name: impl Into<String>) -> Self {
        Self { path: None, doc, cli: CliState::default() }
    }

    /// 原子保存到指定路径（同目录临时文件写完后重命名覆盖），并更新 `self.path`。
    pub fn save(&mut self, path: impl AsRef<Path>) -> AppResult<()> {
        let path = path.as_ref();
        let wire = DrawingWire { format: FORMAT.to_string(), document: self.doc.clone(), cli: self.cli.clone() };
        let json = serde_json::to_string_pretty(&wire).map_err(|e| AppError::io(format!("序列化失败: {e}")))?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() && !dir.exists() {
                fs::create_dir_all(dir).map_err(|e| AppError::io(format!("无法创建目录 {}: {e}", dir.display())))?;
            }
        }
        let tmp_name = format!(
            "{}.{}.tmp",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("drawing"),
            std::process::id()
        );
        let tmp = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };
        fs::write(&tmp, json.as_bytes()).map_err(|e| AppError::io(format!("无法写入 {}: {e}", tmp.display())))?;
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            AppError::io(format!("无法保存 {}: {e}", path.display()))
        })?;
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    /// 保存回当前路径。
    pub fn save_current(&mut self) -> AppResult<()> {
        let path = self.path.clone().ok_or_else(|| AppError::usage("图纸尚未关联文件路径"))?;
        self.save(path)
    }

    // ---------------- 别名 ----------------

    /// 查找实体当前绑定的别名（若有多个取字典序最小者）。
    pub fn alias_for(&self, id: &ObjectId) -> Option<String> {
        let target = id.to_string();
        self.cli.aliases.iter().find(|(_, v)| **v == target).map(|(k, _)| k.clone())
    }

    /// 为实体绑定别名；别名已绑定到其他实体时报 `E_BAD_ARG`。
    pub fn bind_alias(&mut self, alias: &str, id: &ObjectId) -> AppResult<()> {
        if alias.is_empty() || alias.contains(char::is_whitespace) || alias.contains(',') {
            return Err(AppError::bad_arg(format!("非法别名 '{alias}'：不能为空且不能包含空白或逗号")));
        }
        let id_str = id.to_string();
        if let Some(existing) = self.cli.aliases.get(alias) {
            if *existing != id_str {
                return Err(AppError::bad_arg(format!("别名 '{alias}' 已被占用")).with_hint("换一个别名，或省略 as 让 CLI 自动分配 eN"));
            }
            return Ok(());
        }
        self.cli.aliases.insert(alias.to_string(), id_str);
        Ok(())
    }

    /// 为实体分配别名：`as_alias` 为 `Some` 时使用它（校验冲突），否则生成下一个空闲的 `eN`。
    pub fn assign_alias(&mut self, id: &ObjectId, as_alias: Option<&str>) -> AppResult<String> {
        if let Some(a) = as_alias {
            self.bind_alias(a, id)?;
            return Ok(a.to_string());
        }
        loop {
            let candidate = format!("e{}", self.cli.next_alias);
            self.cli.next_alias += 1;
            match self.cli.aliases.get(&candidate) {
                Some(bound) if *bound != id.to_string() => continue,
                _ => {
                    self.cli.aliases.insert(candidate.clone(), id.to_string());
                    return Ok(candidate);
                }
            }
        }
    }

    /// 给所有尚未绑定别名的实体按 id 字符串序依次分配 `eN`（导入后用）。
    pub fn assign_missing_aliases(&mut self) {
        let mut ids: Vec<ObjectId> = self.doc.entities().keys().cloned().collect();
        ids.sort_by_key(|id| id.to_string());
        for id in ids {
            if self.alias_for(&id).is_none() {
                let _ = self.assign_alias(&id, None);
            }
        }
    }

    /// 解析实体引用（别名优先，其次 UUID 字符串）；不存在时报 `E_NOT_FOUND`。
    pub fn resolve(&self, token: &str) -> AppResult<ObjectId> {
        if let Some(uuid) = self.cli.aliases.get(token) {
            if let Ok(id) = uuid.parse::<ObjectId>() {
                if self.doc.entity_exists(&id) {
                    return Ok(id);
                }
            }
        }
        if let Ok(id) = token.parse::<ObjectId>() {
            if self.doc.entity_exists(&id) {
                return Ok(id);
            }
            return Err(AppError::not_found(format!("实体不存在: {token}")));
        }
        Err(AppError::not_found(format!("找不到实体或别名 '{token}'")).with_hint("用 query list 查看可用别名（如 e1、e2）"))
    }

    /// 解析一组实体引用（按输入顺序）；遇到第一个不存在者立即报错。
    pub fn resolve_many(&self, tokens: &[String]) -> AppResult<Vec<ObjectId>> {
        tokens.iter().map(|t| self.resolve(t)).collect()
    }

    /// 实体显示名：已绑定别名则返回别名，否则返回 UUID 字符串。
    pub fn display_name(&self, id: &ObjectId) -> String {
        self.alias_for(id).unwrap_or_else(|| id.to_string())
    }

    // ---------------- 图层 ----------------

    /// 按名称查找图层 id（同名取名称字典序靠前者不稳定时按 id 排序保证确定性）。
    pub fn find_layer_by_name(&self, name: &str) -> Option<ObjectId> {
        let mut found: Option<ObjectId> = None;
        for (id, layer) in self.doc.layers() {
            if layer.name() == name
                && found.as_ref().is_none_or(|f| id.to_string() < f.to_string()) {
                    found = Some(id.clone());
                }
        }
        found
    }

    /// 按名称解析图层；不存在时报 `E_UNKNOWN_LAYER`。
    pub fn resolve_layer(&self, name: &str) -> AppResult<ObjectId> {
        self.find_layer_by_name(name).ok_or_else(|| {
            AppError::new(
                super::error::E_UNKNOWN_LAYER,
                format!("layer '{name}' not found"),
            )
            .with_hint(format!("先用 {{\"op\":\"layer.add\",\"name\":\"{name}\"}} 创建图层"))
        })
    }

    /// 为实体解析目标图层：`layer` 为 `Some` 时按名查找（不存在报 `E_UNKNOWN_LAYER`），否则用当前图层。
    pub fn target_layer(&self, layer: Option<&str>) -> AppResult<ObjectId> {
        match layer {
            Some(name) => self.resolve_layer(name),
            None => {
                let cur = self.cli.current_layer.clone();
                match self.find_layer_by_name(&cur) {
                    Some(id) => Ok(id),
                    None => {
                        // 当前图层被删除等异常：回退到第一个可用图层
                        self.doc
                            .layers()
                            .iter()
                            .min_by_key(|(id, _)| id.to_string())
                            .map(|(id, _)| id.clone())
                            .ok_or_else(|| AppError::new(super::error::E_UNKNOWN_LAYER, "文档中没有任何图层"))
                    }
                }
            }
        }
    }

    // ---------------- 视图 ----------------

    /// 按存储视图生成指定像素尺寸的 [`Viewport`]。
    pub fn stored_viewport(&self, width: f64, height: f64) -> Viewport {
        self.cli.view.viewport(width, height)
    }

    /// 让存储视图适配文档外接矩形（`padding` 为四周留白比例）；空文档时重置为默认视图。
    pub fn fit_view(&mut self, width: f64, height: f64, padding: f64) -> ViewState {
        match crate::render::tessellation::document_bbox(&self.doc) {
            Some((min, max)) => {
                let v = ViewState::fit_bbox(min.x, min.y, max.x, max.y, width, height, padding);
                self.cli.view = v;
                v
            }
            None => {
                let v = ViewState::default();
                self.cli.view = v;
                v
            }
        }
    }

    // ---------------- 撤销 / 重做 ----------------

    /// 捕获当前可恢复状态。
    pub fn capture(&self, label: &str) -> Snapshot {
        Snapshot {
            label: label.to_string(),
            document: self.doc.clone(),
            aliases: self.cli.aliases.clone(),
            constraints: self.cli.constraints.clone(),
            current_layer: self.cli.current_layer.clone(),
            next_alias: self.cli.next_alias,
        }
    }

    /// 恢复到快照（只恢复文档、别名、约束、当前图层、别名计数；不影响视图与撤销栈）。
    pub fn restore(&mut self, snap: &Snapshot) {
        self.doc = snap.document.clone();
        self.cli.aliases = snap.aliases.clone();
        self.cli.constraints = snap.constraints.clone();
        self.cli.current_layer = snap.current_layer.clone();
        self.cli.next_alias = snap.next_alias;
    }

    /// 把 `snap` 压入撤销栈（清空重做栈，栈深上限 [`MAX_UNDO`]），用于「修改成功后提交」。
    pub fn push_undo(&mut self, mut snap: Snapshot, label: Option<&str>) {
        if let Some(l) = label {
            snap.label = l.to_string();
        }
        self.cli.undo.push(snap);
        if self.cli.undo.len() > MAX_UNDO {
            let overflow = self.cli.undo.len() - MAX_UNDO;
            self.cli.undo.drain(0..overflow);
        }
        self.cli.redo.clear();
    }

    /// 在修改前调用：把当前状态压入撤销栈并清空重做栈。
    pub fn checkpoint(&mut self, label: &str) -> Snapshot {
        let snap = self.capture(label);
        self.cli.undo.push(snap.clone());
        if self.cli.undo.len() > MAX_UNDO {
            let overflow = self.cli.undo.len() - MAX_UNDO;
            self.cli.undo.drain(0..overflow);
        }
        self.cli.redo.clear();
        snap
    }

    /// 提交一次已成功的修改：用修改前捕获的 `before` 更新撤销栈（标签为 `label`），清空重做栈。
    pub fn commit_undo(&mut self, before: Snapshot, label: &str) {
        let _ = before;
        // checkpoint 已经把快照压栈；这里仅刷新最近一条的标签
        if let Some(last) = self.cli.undo.last_mut() {
            last.label = label.to_string();
        }
    }

    /// 撤销 `steps` 步，返回实际撤销的步数。
    pub fn undo(&mut self, steps: usize) -> usize {
        let mut done = 0;
        for _ in 0..steps {
            let Some(prev) = self.cli.undo.pop() else { break };
            let cur = self.capture(&prev.label);
            self.cli.redo.push(cur);
            self.restore(&prev);
            done += 1;
        }
        done
    }

    /// 重做 `steps` 步，返回实际重做的步数。
    pub fn redo(&mut self, steps: usize) -> usize {
        let mut done = 0;
        for _ in 0..steps {
            let Some(next) = self.cli.redo.pop() else { break };
            let cur = self.capture(&next.label);
            self.cli.undo.push(cur);
            if self.cli.undo.len() > MAX_UNDO {
                let overflow = self.cli.undo.len() - MAX_UNDO;
                self.cli.undo.drain(0..overflow);
            }
            self.restore(&next);
            done += 1;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::make_line;
    use crate::geometry::Point;

    #[test]
    fn test_aliases_resolve_and_persist() {
        let mut f = DrawingFile::new("t", Units::Millimeters);
        let id = f.doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0)));
        let a1 = f.assign_alias(&id, None).unwrap();
        assert_eq!(a1, "e1");
        let a2 = f.assign_alias(&id, Some("wall")).unwrap();
        assert_eq!(a2, "wall");
        assert_eq!(f.resolve("wall").unwrap(), id);
        assert_eq!(f.resolve("e1").unwrap(), id);
        assert_eq!(f.resolve(&id.to_string()).unwrap(), id);
        assert_eq!(f.resolve("nope").unwrap_err().code, super::super::error::E_NOT_FOUND);
        // 别名冲突
        let id2 = f.doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(5.0, 0.0)));
        assert_eq!(f.assign_alias(&id2, Some("wall")).unwrap_err().code, super::super::error::E_BAD_ARG);
        assert_eq!(f.assign_alias(&id2, None).unwrap(), "e2");
    }

    #[test]
    fn test_save_open_roundtrip_and_atomic_no_tmp_left() {
        let dir = std::env::temp_dir().join(format!("cadrs_state_test_{}", std::process::id()));
        let path = dir.join("plan.cad.json");
        let mut f = DrawingFile::new("plan", Units::Millimeters);
        let id = f.doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0)));
        f.assign_alias(&id, Some("a")).unwrap();
        f.save(&path).unwrap();
        let reopened = DrawingFile::open(&path).unwrap();
        assert_eq!(reopened.doc.entity_count(), 1);
        assert_eq!(reopened.cli.aliases.get("a").map(String::as_str), Some(id.to_string().as_str()));
        // 目录里只剩目标文件，无临时文件残留
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["plan.cad.json".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_undo_redo_cycle_and_limit() {
        let mut f = DrawingFile::new("u", Units::Millimeters);
        for i in 0..25 {
            f.checkpoint("draw.line");
            f.doc.add_entity(make_line(Point::new2d(i as f64, 0.0), Point::new2d(i as f64, 1.0)));
        }
        assert_eq!(f.cli.undo.len(), MAX_UNDO);
        assert_eq!(f.undo(1), 1);
        assert_eq!(f.doc.entity_count(), 24);
        assert_eq!(f.cli.redo.len(), 1);
        assert_eq!(f.redo(1), 1);
        assert_eq!(f.doc.entity_count(), 25);
        assert_eq!(f.redo(1), 0);
        assert_eq!(f.undo(100), MAX_UNDO);
        assert_eq!(f.doc.entity_count(), 5);
        // 新的修改清空重做栈
        f.undo(2);
        f.checkpoint("x");
        assert!(f.cli.redo.is_empty());
    }

    #[test]
    fn test_view_state_viewport() {
        let v = ViewState::new([100.0, 50.0], 4.0);
        let vp = v.viewport(800.0, 600.0);
        assert_eq!(vp.view_rect.width(), 200.0);
        assert_eq!(vp.view_rect.height(), 150.0);
        let (sx, sy) = vp.world_to_screen(100.0, 50.0);
        assert!((sx - 400.0).abs() < 1e-9 && (sy - 300.0).abs() < 1e-9);
        let w = ViewState::from_window(0.0, 0.0, 100.0, 50.0);
        assert_eq!(w.center, [50.0, 25.0]);
        assert_eq!(w.scale, 8.0);
        let fit = ViewState::fit_bbox(0.0, 0.0, 100.0, 100.0, 800.0, 600.0, 0.1);
        assert_eq!(fit.center, [50.0, 50.0]);
        assert!((fit.scale - 600.0 / 120.0).abs() < 1e-9);
    }
}