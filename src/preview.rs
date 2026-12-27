//! 实时预览开放 API（`cadrs::preview`）：把图纸渲染为终端 ANSI 帧或矢量 SVG 帧，并可轮询图纸文件做实时刷新。
//!
//! 这是给宿主程序 / 插件 / 自动化脚本调用的库接口（CLI 不再提供实时可视化命令）：
//!
//! - [`render_ansi`]：图纸 → 终端半块字符 ANSI 文本（`▀` 真彩色 / 256 色降级，可原地刷新）；
//! - [`render_svg`]：图纸 → 矢量 SVG 文本（与 `Frame::to_svg` 同源，支持视口适配 / 留白 / 栅格）；
//! - [`LiveSvgWatcher`]：实时矢量预览——轮询图纸文件指纹（修改时间 + 字节长度），变化即重绘并
//!   原子写入 `<out>.svg`，首次成功同时在同目录生成同名 `.html` 自动刷新查看页（滚轮缩放 /
//!   拖拽平移 / 双击复位）。配合 [`open_in_browser`] 可拉起系统默认浏览器。
//!
//! 更底层的接口见 [`crate::render::terminal`]（已有 `Frame` / `Document` 时的 ANSI 编码）与
//! [`crate::render::frame::Frame::to_svg`]（已有 `Frame` 时的 SVG 导出）。
//!
//! ```no_run
//! use cadrs::preview::{LiveSvgWatcher, PreviewOptions};
//!
//! // 单帧：终端 ANSI 或矢量 SVG 字符串
//! let mut watcher = LiveSvgWatcher::new("plan.cad.json", "plan.live.svg", PreviewOptions::default())
//!     .with_size(1680, 1200);
//! if let Some(frame) = watcher.poll().unwrap() {
//!     if frame.html_written {
//!         let _ = cadrs::preview::open_in_browser(watcher.html_path());
//!     }
//!     println!("{} 实体 · {} 字节 · {:.1} ms", frame.entities, frame.svg_bytes, frame.render_ms);
//! }
//! ```

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::app::{AppError, AppResult, DrawingFile, ViewState};
use crate::geometry::Point;
use crate::render::frame::{build_frame_with_bbox, Frame, FrameOptions};
use crate::render::tessellation::document_bbox;
use crate::render::terminal::{frame_to_ansi, TerminalOptions};
use crate::render::viewport::Viewport;

/// 实时 SVG 预览的默认画布宽度（像素）。
pub const DEFAULT_SVG_WIDTH: u32 = 1680;
/// 实时 SVG 预览的默认画布高度（像素）。
pub const DEFAULT_SVG_HEIGHT: u32 = 1200;
/// 实时 SVG 预览的默认轮询 / 页面刷新间隔（毫秒）。
pub const DEFAULT_REFRESH_MS: u64 = 200;
/// 实时 SVG 预览的轮询间隔下限（毫秒）。
pub const MIN_REFRESH_MS: u64 = 20;
/// HTML 查看页的刷新间隔下限（毫秒）。
pub const MIN_HTML_REFRESH_MS: u64 = 100;

/// 预览渲染参数（ANSI 与 SVG 共用；输出尺寸由具体函数 / 构造器给出）。
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewOptions {
    /// 视图规格：`None` = `extents`（适配文档包围盒）；`"stored"`（存储视图）；`"window:x,y,w,h"`。
    pub view: Option<String>,
    /// 背景色，默认白色 `(255, 255, 255)`。
    pub background: (u8, u8, u8),
    /// 四周留白（像素），默认 `12.0`。
    pub padding: f64,
    /// 叠加背景栅格线（含世界坐标 X/Y 轴）。
    pub grid: bool,
    /// 栅格间距（世界单位；`None` = 自动）。
    pub grid_step: Option<f64>,
    /// 按图层/实体颜色着色（`false` 时统一用背景对比色）。
    pub color_by_layer: bool,
    /// ANSI 预览是否输出 24-bit 真彩色（`false` 降级为 256 色近似）。
    pub truecolor: bool,
    /// ANSI 预览线宽倍率（`<= 0` 按 `1.0`）。
    pub line_width: f32,
    /// ANSI 预览每行末尾是否追加 `\x1b[K`（擦除到行尾）：在终端固定区域原位重绘时置 `true`。
    pub clear_eol: bool,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            view: None,
            background: (255, 255, 255),
            padding: 12.0,
            grid: false,
            grid_step: None,
            color_by_layer: true,
            truecolor: true,
            line_width: 1.0,
            clear_eol: false,
        }
    }
}

/// 实时 SVG 预览的一帧结果信息。
#[derive(Debug, Clone, PartialEq)]
pub struct LiveFrame {
    /// 源图纸路径。
    pub drawing_path: PathBuf,
    /// 写入的 SVG 文件路径。
    pub svg_path: PathBuf,
    /// 配套 HTML 查看页路径（与 SVG 同目录、同文件名，扩展名 `.html`）。
    pub html_path: PathBuf,
    /// 画布像素宽。
    pub width: u32,
    /// 画布像素高。
    pub height: u32,
    /// 图纸实体数。
    pub entities: usize,
    /// SVG 字节数。
    pub svg_bytes: usize,
    /// 本帧渲染 + 原子写入耗时（毫秒）。
    pub render_ms: f64,
    /// 本帧是否写出了 HTML 查看页（实时模式下只在首次成功刷新时为 `true`）。
    pub html_written: bool,
    /// 成功刷新的帧序号（从 1 开始）。
    pub frame_index: u64,
}

/// 解析视图规格并返回 `(视口, 文档包围盒)`；包围盒只在 `extents` 时计算一次，
/// 供 `build_frame_with_bbox` 复用，避免建帧时再遍历细分所有实体。
fn preview_viewport(file: &DrawingFile, view: Option<&str>, w: f64, h: f64, pad_px: f64) -> AppResult<(Viewport, Option<(Point, Point)>)> {
    let spec = view.unwrap_or("extents").trim().to_ascii_lowercase();
    match spec.as_str() {
        "stored" => Ok((file.stored_viewport(w, h), None)),
        "extents" => {
            let pad = (pad_px / w.min(h)).clamp(0.0, 0.45);
            Ok(match document_bbox(&file.doc) {
                Some((min, max)) => {
                    let vp = ViewState::fit_bbox(min.x, min.y, max.x, max.y, w, h, pad).viewport(w, h);
                    (vp, Some((min, max)))
                }
                None => (file.stored_viewport(w, h), None),
            })
        }
        other => {
            if let Some(rest) = other.strip_prefix("window:") {
                let nums: Vec<f64> = rest
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.parse::<f64>().map_err(|_| AppError::bad_arg(format!("无法解析 view 窗口 '{other}'，期望 window:x,y,w,h"))))
                    .collect::<AppResult<Vec<_>>>()?;
                if nums.len() != 4 {
                    return Err(AppError::bad_arg("view 窗口需要 4 个数：x,y,w,h（左下角 + 宽高）"));
                }
                if nums[2].is_nan() || nums[3].is_nan() || nums[2] <= 0.0 || nums[3] <= 0.0 {
                    return Err(AppError::bad_arg("view 窗口宽高必须大于 0"));
                }
                Ok((ViewState::fit_bbox(nums[0], nums[1], nums[0] + nums[2], nums[1] + nums[3], w, h, 0.0).viewport(w, h), None))
            } else {
                Err(AppError::bad_arg(format!("未知视图规格 '{spec}'")).with_hint("可用: extents | stored | window:x,y,w,h"))
            }
        }
    }
}

/// 按 [`PreviewOptions`] 构建一帧显示列表（`width × height` 像素）。
fn build_preview_frame(file: &DrawingFile, width: u32, height: u32, opts: &PreviewOptions) -> AppResult<Frame> {
    let w = width.clamp(1, 10000);
    let h = height.clamp(1, 10000);
    let (vp, bbox) = preview_viewport(file, opts.view.as_deref(), w as f64, h as f64, opts.padding)?;
    let mut fopts = FrameOptions::new(w, h);
    fopts.viewport = vp;
    fopts.background = Some(opts.background);
    fopts.show_grid = opts.grid;
    if let Some(gs) = opts.grid_step {
        if gs > 0.0 {
            fopts.grid_step = gs;
        }
    }
    fopts.color_by_layer = opts.color_by_layer;
    Ok(build_frame_with_bbox(&file.doc, &fopts, bbox))
}

/// 渲染一帧终端 ANSI 预览（半块字符 `▀`）：`cols` 列 × `rows` 行字符，像素尺寸 `cols × (rows × 2)`。
///
/// 与 [`crate::render::terminal`] 同源，额外负责按 [`PreviewOptions`] 适配视口 / 留白 / 栅格 / 背景。
/// `opts.clear_eol = true` 时每行末尾带 `\x1b[K`，调用方可直接用 `ESC[H` + 帧文本在终端原位刷新。
pub fn render_ansi(file: &DrawingFile, cols: u32, rows: u32, opts: &PreviewOptions) -> AppResult<String> {
    let cols = cols.clamp(4, 1000);
    let rows = rows.clamp(2, 500);
    let frame = build_preview_frame(file, cols, rows * 2, opts)?;
    let topts = TerminalOptions {
        cols,
        rows,
        background: Some(opts.background),
        truecolor: opts.truecolor,
        supersample: 2,
        line_width: if opts.line_width > 0.0 { opts.line_width } else { 1.0 },
        clear_eol: opts.clear_eol,
    };
    frame_to_ansi(&frame, &topts).map_err(AppError::render)
}

/// 渲染一帧矢量 SVG 预览（`width × height` 像素画布），与 `cadrs render -o *.svg` 使用同一条
/// `Frame::to_svg` 导出管线（描边、填充、虚线、图案填充线、标注箭头与字形轮廓均为矢量）。
pub fn render_svg(file: &DrawingFile, width: u32, height: u32, opts: &PreviewOptions) -> AppResult<String> {
    let w = width.clamp(1, 10000);
    let h = height.clamp(1, 10000);
    Ok(build_preview_frame(file, w, h, opts)?.to_svg())
}

/// 原子写入：先写 `<path>.tmp` 再重命名覆盖，避免读者（浏览器）读到写了一半的文件。
fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes).map_err(|e| AppError::io(format!("写入 '{}' 失败: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        AppError::io(format!("写入 '{}' 失败: {e}", path.display()))
    })
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// 对文件名的单段路径做百分号编码（保留 URL 安全字符），供 HTML/JS 引用同目录 SVG。
fn uri_encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 生成自动刷新 SVG 的实时查看页 HTML：深色状态条 + 居中 SVG 图片（滚轮缩放、拖动平移、双击复位）。
///
/// - `svg_file_name`：与 HTML 同目录的 SVG 文件名（本函数负责 URL 百分号编码与 HTML 转义）；
/// - `title`：状态条与页面标题显示的文本；
/// - `refresh_ms`：页面轮询 SVG 的间隔（毫秒，最小 [`MIN_HTML_REFRESH_MS`]）。
pub fn live_viewer_html(svg_file_name: &str, title: &str, refresh_ms: u64) -> String {
    let template = r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>cadrs live · __TITLE__</title>
<style>
  html,body{margin:0;height:100%;background:#ffffff;color:#0f172a;font-family:system-ui,"Microsoft YaHei",sans-serif}
  header{height:38px;display:flex;align-items:center;gap:10px;padding:0 14px;background:#0f172a;color:#cbd5e1;font-size:13px;user-select:none;white-space:nowrap;overflow:hidden}
  header b{color:#ffffff;font-weight:600}
  header .grow{flex:1}
  header .hint{opacity:.75;overflow:hidden;text-overflow:ellipsis}
  #dot{width:8px;height:8px;border-radius:50%;background:#22c55e;box-shadow:0 0 6px #22c55e;flex:none}
  #stage{position:relative;height:calc(100% - 38px);display:flex;align-items:center;justify-content:center;overflow:hidden;background:#ffffff}
  #frame{max-width:100%;max-height:100%;transform-origin:0 0;cursor:zoom-in;will-change:transform}
</style>
</head>
<body>
<header><span id="dot"></span><b>cadrs live</b><span>__TITLE__</span><span class="grow"></span><span class="hint">矢量 SVG · 每 __TICK__ ms 自动刷新 · 滚轮缩放 / 拖动平移 / 双击复位</span></header>
<div id="stage"><img id="frame" src="__SVG__" alt="CAD preview"></div>
<script>
(function () {
  var img = document.getElementById('frame');
  var stage = document.getElementById('stage');
  var name = '__SVG__', tick = __TICK__;
  setInterval(function () { img.src = name + '?t=' + Date.now(); }, tick);
  var s = 1, x = 0, y = 0, drag = false, gx = 0, gy = 0;
  function apply() { img.style.transform = 'translate(' + x + 'px,' + y + 'px) scale(' + s + ')'; }
  stage.addEventListener('wheel', function (e) {
    e.preventDefault();
    var sr = stage.getBoundingClientRect();
    var cx = e.clientX - sr.left - img.offsetLeft;
    var cy = e.clientY - sr.top - img.offsetTop;
    var k = e.deltaY < 0 ? 1.15 : 1 / 1.15;
    var ns = Math.min(40, Math.max(0.5, s * k));
    k = ns / s;
    x = cx - (cx - x) * k;
    y = cy - (cy - y) * k;
    s = ns;
    img.style.cursor = s > 1 ? 'grab' : 'zoom-in';
    apply();
  }, { passive: false });
  stage.addEventListener('mousedown', function (e) {
    if (s <= 1) return;
    drag = true;
    gx = e.clientX - x;
    gy = e.clientY - y;
    img.style.cursor = 'grabbing';
    e.preventDefault();
  });
  window.addEventListener('mousemove', function (e) {
    if (!drag) return;
    x = e.clientX - gx;
    y = e.clientY - gy;
    apply();
  });
  window.addEventListener('mouseup', function () {
    if (!drag) return;
    drag = false;
    img.style.cursor = s > 1 ? 'grab' : 'zoom-in';
  });
  img.addEventListener('dblclick', function () {
    s = 1; x = 0; y = 0; img.style.cursor = 'zoom-in'; apply();
  });
})();
</script>
</body>
</html>
"##;
    template
        .replace("__TITLE__", &html_escape(title))
        .replace("__TICK__", &refresh_ms.max(MIN_HTML_REFRESH_MS).to_string())
        .replace("__SVG__", &html_escape(&uri_encode_segment(svg_file_name)))
}

/// 把实时查看页写到 `svg_path` 同目录的同名 `.html`（原子写入），返回 HTML 路径。
pub fn write_live_viewer_html(svg_path: &Path, title: &str, refresh_ms: u64) -> AppResult<PathBuf> {
    let html_path = svg_path.with_extension("html");
    let svg_name = svg_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "preview.svg".to_string());
    let html = live_viewer_html(&svg_name, title, refresh_ms);
    write_atomic(&html_path, html.as_bytes())?;
    Ok(html_path)
}

/// 用系统默认浏览器打开本地 HTML 文件（Windows `cmd /C start`、macOS `open`、Linux `xdg-open`）。
pub fn open_in_browser(html_path: &Path) -> AppResult<()> {
    let abs = if html_path.is_absolute() {
        html_path.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| AppError::io(format!("获取当前目录失败: {e}")))?.join(html_path)
    };
    let mut cmd = {
        #[cfg(target_os = "windows")]
        {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "start", ""]);
            c.arg(&abs);
            c
        }
        #[cfg(target_os = "macos")]
        {
            let mut c = std::process::Command::new("open");
            c.arg(&abs);
            c
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(&abs);
            c
        }
    };
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| {
        AppError::io(format!("无法打开浏览器 '{}': {e}", abs.display())).with_hint("请手动在浏览器中打开该 HTML 文件")
    })
}

/// 文件指纹：修改时间 + 字节长度；文件不存在时返回 `None`。
type Fingerprint = (Option<SystemTime>, u64);

fn file_fingerprint(path: &Path) -> Option<Fingerprint> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// 实时 SVG 预览器：轮询图纸文件指纹（修改时间 + 字节长度），变化时重新渲染并原子写入
/// `<svg_path>`，首次成功刷新时同时在同目录生成同名 `.html` 自动刷新查看页。
///
/// 两种驱动方式：
/// - 宿主事件循环里反复调用 [`LiveSvgWatcher::poll`]（非阻塞：未变化 / 文件不存在返回 `Ok(None)`）；
/// - 或调用 [`LiveSvgWatcher::run`] 阻塞运行（每帧 / 每个新错误回调，`keep_running` 返回 `false` 退出）。
///
/// 渲染失败（文件正在写入、JSON 损坏等）时保留上一份 SVG 并返回错误；同一份文件指纹不会
/// 反复重试，直到文件再次变化。首次成功刷新后，调用方可用 [`LiveSvgWatcher::html_path`] 与
/// [`open_in_browser`] 打开查看页。
#[derive(Debug, Clone)]
pub struct LiveSvgWatcher {
    drawing_path: PathBuf,
    svg_path: PathBuf,
    html_path: PathBuf,
    options: PreviewOptions,
    width: u32,
    height: u32,
    interval_ms: u64,
    html_written: bool,
    frame_index: u64,
    last_fp: Option<Fingerprint>,
}

impl LiveSvgWatcher {
    /// 创建实时 SVG 预览器：默认画布 1680×1200、轮询 / 页面刷新间隔 200ms。
    ///
    /// `svg_path` 的扩展名会被替换为 `.html` 得到查看页路径（`plan.live.svg` → `plan.live.html`）。
    pub fn new(drawing_path: impl Into<PathBuf>, svg_path: impl Into<PathBuf>, options: PreviewOptions) -> Self {
        let svg_path = svg_path.into();
        let html_path = svg_path.with_extension("html");
        Self {
            drawing_path: drawing_path.into(),
            svg_path,
            html_path,
            options,
            width: DEFAULT_SVG_WIDTH,
            height: DEFAULT_SVG_HEIGHT,
            interval_ms: DEFAULT_REFRESH_MS,
            html_written: false,
            frame_index: 0,
            last_fp: None,
        }
    }

    /// 设置 SVG 画布尺寸（像素，夹在 `1..=10000`）。
    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = width.clamp(1, 10000);
        self.height = height.clamp(1, 10000);
        self
    }

    /// 设置轮询间隔（毫秒，夹在 `20..=60000`）；同时作为 HTML 查看页的刷新间隔（下限 100ms）。
    pub fn with_interval_ms(mut self, interval_ms: u64) -> Self {
        self.interval_ms = interval_ms.clamp(MIN_REFRESH_MS, 60_000);
        self
    }

    /// 源图纸路径。
    pub fn drawing_path(&self) -> &Path {
        &self.drawing_path
    }
    /// 输出 SVG 路径。
    pub fn svg_path(&self) -> &Path {
        &self.svg_path
    }
    /// 配套 HTML 查看页路径。
    pub fn html_path(&self) -> &Path {
        &self.html_path
    }
    /// 预览渲染参数。
    pub fn options(&self) -> &PreviewOptions {
        &self.options
    }
    /// 轮询间隔。
    pub fn interval(&self) -> Duration {
        Duration::from_millis(self.interval_ms)
    }

    /// 检查一次源文件：不存在或未变化返回 `Ok(None)`；变化则重新渲染并原子写入 SVG，
    /// 首次成功同时写出 HTML 查看页，返回 `Ok(Some(frame))`。
    ///
    /// 读取 / 渲染 / 写入失败返回 `Err`（上一份 SVG 保留）；同一份文件指纹不会重复报错，
    /// 直到源文件再次变化。
    pub fn poll(&mut self) -> AppResult<Option<LiveFrame>> {
        let Some(fp) = file_fingerprint(&self.drawing_path) else {
            return Ok(None);
        };
        if self.last_fp == Some(fp) {
            return Ok(None);
        }
        match self.render_and_write() {
            Ok(frame) => {
                self.last_fp = Some(fp);
                self.frame_index += 1;
                Ok(Some(LiveFrame { frame_index: self.frame_index, ..frame }))
            }
            Err(e) => {
                self.last_fp = Some(fp);
                Err(e)
            }
        }
    }

    /// 阻塞运行实时循环：直到 `keep_running()` 返回 `false`。每成功刷新一帧调用 `on_frame`，
    /// 每次出现新的错误调用 `on_error`（相同错误不重复上报，成功后重置）。
    pub fn run<F, E, S>(&mut self, mut on_frame: F, mut on_error: E, mut keep_running: S)
    where
        F: FnMut(&LiveFrame),
        E: FnMut(&AppError),
        S: FnMut() -> bool,
    {
        let mut last_error: Option<String> = None;
        while keep_running() {
            match self.poll() {
                Ok(Some(frame)) => {
                    last_error = None;
                    on_frame(&frame);
                }
                Ok(None) => {}
                Err(e) => {
                    if last_error.as_deref() != Some(e.message.as_str()) {
                        last_error = Some(e.message.clone());
                        on_error(&e);
                    }
                }
            }
            std::thread::sleep(self.interval());
        }
    }

    /// 读取源文件 → 渲染 SVG →（首次）写 HTML 查看页 → 原子写入 SVG。
    fn render_and_write(&mut self) -> AppResult<LiveFrame> {
        let t0 = Instant::now();
        let drawing = DrawingFile::open(&self.drawing_path)?;
        let svg = render_svg(&drawing, self.width, self.height, &self.options)?;
        let entities = drawing.doc.entity_count();
        let svg_bytes = svg.len();
        let mut html_written = false;
        if !self.html_written {
            let file_name = self.drawing_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.drawing_path.display().to_string());
            let title = format!("{file_name} → {}", self.svg_path.display());
            let refresh_ms = self.interval_ms.max(MIN_HTML_REFRESH_MS);
            write_live_viewer_html(&self.svg_path, &title, refresh_ms)?;
            html_written = true;
        }
        write_atomic(&self.svg_path, svg.as_bytes())?;
        let render_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.html_written = true;
        Ok(LiveFrame {
            drawing_path: self.drawing_path.clone(),
            svg_path: self.svg_path.clone(),
            html_path: self.html_path.clone(),
            width: self.width,
            height: self.height,
            entities,
            svg_bytes,
            render_ms,
            html_written,
            frame_index: self.frame_index + 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::exec_single;
    use crate::data_structure::Units;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!("cadrs_preview_test_{}_{}_{}", tag, std::process::id(), n));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for n in chars.by_ref() {
                        if n.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn demo_file(dir: &TempDir, name: &str) -> (PathBuf, DrawingFile) {
        let path = dir.path(name);
        let mut f = DrawingFile::new("preview", Units::Millimeters);
        exec_single(&mut f, &json!({"op": "draw.rect", "from": [0, 0], "to": [100, 60], "color": "#1d4ed8", "as": "r1"})).unwrap();
        f.save(&path).unwrap();
        (path, f)
    }

    #[test]
    fn render_ansi_dimensions_and_clear_eol() {
        let dir = TempDir::new("ansi");
        let (_p, f) = demo_file(&dir, "p.cad.json");
        let opts = PreviewOptions::default();
        let ansi = render_ansi(&f, 40, 10, &opts).unwrap();
        assert!(ansi.contains('▀'));
        let plain = strip_ansi(&ansi);
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines.len(), 10, "行数应等于 rows");
        assert!(lines.iter().all(|l| l.chars().count() == 40), "每行应恰好 cols 列");
        assert!(!ansi.contains("\x1b[K"));
        assert!(ansi.contains("\x1b[38;2;"), "默认 24-bit 真彩色");

        let live_opts = PreviewOptions { clear_eol: true, truecolor: false, ..PreviewOptions::default() };
        let live = render_ansi(&f, 24, 6, &live_opts).unwrap();
        assert_eq!(live.matches("\x1b[K\n").count(), 6);
        assert!(live.contains("\x1b[38;5;"), "256 色降级");
        assert!(!live.contains("38;2;"));

        let bad = render_ansi(&f, 24, 6, &PreviewOptions { view: Some("bogus".into()), ..PreviewOptions::default() }).unwrap_err();
        assert_eq!(bad.code, crate::app::E_BAD_ARG);
    }

    #[test]
    fn render_svg_is_vector_with_requested_canvas() {
        let dir = TempDir::new("svg");
        let (_p, f) = demo_file(&dir, "p.cad.json");
        let svg = render_svg(&f, 320, 240, &PreviewOptions::default()).unwrap();
        assert!(svg.starts_with("<svg "), "应输出 SVG 根元素: {}", &svg[..svg.len().min(60)]);
        assert!(svg.contains("width=\"320\" height=\"240\""));
        assert!(svg.contains("<polyline") || svg.contains("<polygon"), "应包含矢量图元");
        // 窗口视图
        let win = render_svg(&f, 200, 200, &PreviewOptions { view: Some("window:0,0,50,50".into()), ..Default::default() }).unwrap();
        assert!(win.starts_with("<svg "));
        let bad = render_svg(&f, 200, 200, &PreviewOptions { view: Some("window:0,0,-5,5".into()), ..Default::default() }).unwrap_err();
        assert_eq!(bad.code, crate::app::E_BAD_ARG);
    }

    #[test]
    fn viewer_html_encodes_svg_name_and_escapes_title() {
        let html = live_viewer_html("平面 图.svg", "A <B> & \"C\"", 30);
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("src=\"%E5%B9%B3%E9%9D%A2%20%E5%9B%BE.svg\""), "中文文件名应 URI 编码");
        assert!(html.contains("var name = '%E5%B9%B3%E9%9D%A2%20%E5%9B%BE.svg'"));
        assert!(html.contains("setInterval"));
        assert!(html.contains("?t="));
        assert!(html.contains("wheel") && html.contains("dblclick"), "应支持滚轮缩放与双击复位");
        assert!(html.contains("A &lt;B&gt; &amp; &quot;C&quot;"), "标题应做 HTML 转义");
        assert!(html.contains("每 100 ms 自动刷新"), "刷新间隔下限 100ms: {html}");
    }

    #[test]
    fn live_svg_watcher_refreshes_on_change_and_handles_errors() {
        let dir = TempDir::new("watch");
        let (drawing, mut f) = demo_file(&dir, "p.cad.json");
        let svg_path = dir.path("live.svg");
        let mut watcher = LiveSvgWatcher::new(&drawing, &svg_path, PreviewOptions::default())
            .with_size(320, 240)
            .with_interval_ms(30);
        assert_eq!(watcher.html_path(), dir.path("live.html"));
        assert_eq!(watcher.interval(), Duration::from_millis(30));

        // 首次 poll：写 SVG + HTML
        let frame = watcher.poll().unwrap().expect("首帧应刷新");
        assert!(frame.html_written);
        assert_eq!(frame.frame_index, 1);
        assert_eq!(frame.entities, 1);
        assert_eq!((frame.width, frame.height), (320, 240));
        assert_eq!(frame.svg_bytes, std::fs::metadata(&svg_path).unwrap().len() as usize);
        let svg1 = std::fs::read_to_string(&svg_path).unwrap();
        assert!(svg1.starts_with("<svg "));
        let html1 = std::fs::read_to_string(dir.path("live.html")).unwrap();
        assert!(html1.contains("src=\"live.svg\""));
        assert!(!dir.path("live.svg.tmp").exists(), "原子写入后不应残留 .tmp");

        // 未变化：Ok(None)
        assert!(watcher.poll().unwrap().is_none());

        // 修改源文件：再次刷新，HTML 只写一次
        exec_single(&mut f, &json!({"op": "draw.circle", "center": [50, 30], "radius": 20, "as": "c1"})).unwrap();
        f.save(&drawing).unwrap();
        let frame2 = watcher.poll().unwrap().expect("修改后应刷新");
        assert!(!frame2.html_written, "HTML 查看页只在首帧写出");
        assert_eq!(frame2.frame_index, 2);
        assert_eq!(frame2.entities, 2);
        let svg2 = std::fs::read_to_string(&svg_path).unwrap();
        assert_ne!(svg1, svg2);
        assert!(svg2.len() > svg1.len(), "新增圆后 SVG 应包含更多图元");
        assert_eq!(std::fs::read_to_string(dir.path("live.html")).unwrap(), html1);

        // 损坏文件：返回错误，保留上一份 SVG；同一指纹不重复重试
        std::fs::write(&drawing, "{ not valid json").unwrap();
        let err = watcher.poll().unwrap_err();
        assert!(!err.code.is_empty());
        assert_eq!(std::fs::read_to_string(&svg_path).unwrap(), svg2, "失败时应保留上一份 SVG");
        assert!(watcher.poll().unwrap().is_none(), "同一损坏指纹不重复重试");

        // 修好文件（内容变化）：恢复刷新
        let mut f2 = DrawingFile::new("preview", Units::Millimeters);
        exec_single(&mut f2, &json!({"op": "draw.line", "from": [0, 0], "to": [10, 10], "as": "l1"})).unwrap();
        f2.save(&drawing).unwrap();
        let frame3 = watcher.poll().unwrap().expect("恢复后应刷新");
        assert_eq!(frame3.frame_index, 3);
        assert!(!frame3.html_written);

        // 源文件不存在：Ok(None)
        let mut missing = LiveSvgWatcher::new(dir.path("nope.cad.json"), dir.path("nope.svg"), PreviewOptions::default());
        assert!(missing.poll().unwrap().is_none());
        assert!(!dir.path("nope.svg").exists());
    }

    #[test]
    fn live_svg_watcher_run_reports_frames_and_dedups_errors() {
        let dir = TempDir::new("watch_run");
        let (drawing, _f) = demo_file(&dir, "p.cad.json");
        let svg_path = dir.path("run.svg");
        // 先做一个坏帧：写入损坏内容，run 应该回调一次 on_error 后继续
        let backup = std::fs::read(&drawing).unwrap();
        std::fs::write(&drawing, "bad").unwrap();
        let mut watcher = LiveSvgWatcher::new(&drawing, &svg_path, PreviewOptions::default())
            .with_size(160, 120)
            .with_interval_ms(MIN_REFRESH_MS);
        let mut frames = 0usize;
        let mut errors = 0usize;
        let mut polls = 0usize;
        let mut fixed = false;
        // 用回调里的可变状态模拟宿主事件循环：第 3 次 poll 前修好文件
        watcher.run(
            |_frame| frames += 1,
            |_e| errors += 1,
            || {
                polls += 1;
                if polls == 3 && !fixed {
                    fixed = true;
                    std::fs::write(&drawing, &backup).unwrap();
                }
                polls < 12
            },
        );
        assert_eq!(errors, 1, "同一份损坏文件只上报一次错误");
        assert_eq!(frames, 1, "修好后应产生一帧");
        assert!(svg_path.exists());
        assert!(dir.path("run.html").exists(), "首帧成功后应生成 HTML 查看页");
    }
}