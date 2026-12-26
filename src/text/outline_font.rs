//! 系统 TrueType/OpenType 轮廓字体回退。
//!
//! 内置单线笔画字体覆盖 ASCII 字母、数字与常用符号；中文等字符没有笔画字形时，
//! 这里从系统字体文件提取字形轮廓（闭合多边形环，归一化为大写字高 = 1.0、基线 y = 0），
//! 供填充渲染（偶奇规则）使用，从而让 `draw.text` 能真正画出中文标注。
//!
//! 字体查找顺序：
//! 1. 环境变量 `CADRS_FONT` 指定的字体文件路径（设为 `stroke` 或 `none` 可强制关闭轮廓回退）；
//! 2. 各平台常见中文字体（Windows 微软雅黑/等线/黑体/宋体，macOS 苹方，Linux Noto CJK/文泉驿等）。
//!
//! 找不到可用字体时所有函数返回 `None`，渲染自动退回纯笔画字体。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

struct FontFile {
    data: Vec<u8>,
    index: u32,
}

/// 归一化后的字形轮廓：坐标以大写字高为 1.0（y 向上、基线 y=0），`advance` 为步进宽度。
pub(crate) struct OutlineGlyph {
    pub(crate) contours: Vec<Vec<(f64, f64)>>,
    pub(crate) advance: f64,
}

static FONT: OnceLock<Option<FontFile>> = OnceLock::new();
static CACHE: OnceLock<Mutex<HashMap<char, Option<Arc<OutlineGlyph>>>>> = OnceLock::new();

fn candidate_paths() -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    if let Ok(p) = std::env::var("CADRS_FONT") {
        let p = p.trim().to_string();
        if !p.is_empty() {
            let low = p.to_ascii_lowercase();
            if low == "stroke" || low == "none" || low == "off" || low == "0" {
                return Vec::new();
            }
            paths.push(p);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        for name in ["msyh.ttc", "msyh.ttf", "Deng.ttf", "simhei.ttf", "simsun.ttc"] {
            paths.push(format!("{windir}\\Fonts\\{name}"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for p in [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ] {
            paths.push(p.to_string());
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for p in [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            paths.push(p.to_string());
        }
    }
    paths
}

fn load_font() -> Option<FontFile> {
    for path in candidate_paths() {
        let Ok(data) = std::fs::read(&path) else { continue };
        if ttf_parser::Face::parse(&data, 0).is_ok() {
            return Some(FontFile { data, index: 0 });
        }
    }
    None
}

fn font() -> Option<&'static FontFile> {
    FONT.get_or_init(load_font).as_ref()
}

/// 当前环境是否可用轮廓回退字体。
pub fn available() -> bool {
    font().is_some()
}

struct OutlineBuilder {
    contours: Vec<Vec<(f64, f64)>>,
    cur: Vec<(f64, f64)>,
}

impl OutlineBuilder {
    fn flush(&mut self) {
        if self.cur.len() >= 3 {
            let c = std::mem::take(&mut self.cur);
            self.contours.push(c);
        } else {
            self.cur.clear();
        }
    }
}

impl ttf_parser::OutlineBuilder for OutlineBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush();
        self.cur.push((x as f64, y as f64));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push((x as f64, y as f64));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let Some(&(x0, y0)) = self.cur.last() else { return };
        let (x1, y1, x, y) = (x1 as f64, y1 as f64, x as f64, y as f64);
        let steps = 10;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let mt = 1.0 - t;
            let px = mt * mt * x0 + 2.0 * mt * t * x1 + t * t * x;
            let py = mt * mt * y0 + 2.0 * mt * t * y1 + t * t * y;
            self.cur.push((px, py));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let Some(&(x0, y0)) = self.cur.last() else { return };
        let (x1, y1, x2, y2, x, y) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64, x as f64, y as f64);
        let steps = 14;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let mt = 1.0 - t;
            let px = mt * mt * mt * x0 + 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t * x;
            let py = mt * mt * mt * y0 + 3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t * y;
            self.cur.push((px, py));
        }
    }

    fn close(&mut self) {
        self.flush();
    }
}

fn build_glyph(ff: &FontFile, ch: char) -> Option<OutlineGlyph> {
    let face = ttf_parser::Face::parse(&ff.data, ff.index).ok()?;
    let gid = face.glyph_index(ch)?;
    let units = face.units_per_em() as f64;
    if !(units > 0.0) {
        return None;
    }
    // 归一化：拉丁等字符按大写字高 = 1.0（缺少 OS/2 大写字高时按 0.7 em 估算）；
    // 中日韩方块字按 0.86 em 的视觉字面高度归一，避免汉字比同字高的拉丁大写字母大一圈。
    let cap_raw = face
        .capital_height()
        .map(|v| v as f64)
        .filter(|v| *v > 0.0)
        .unwrap_or(units * 0.7);
    let cp = ch as u32;
    let is_cjk = matches!(cp, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F);
    let target_raw = if is_cjk { units * 0.86 } else { cap_raw };
    let scale = 1.0 / target_raw;
    let mut builder = OutlineBuilder { contours: Vec::new(), cur: Vec::new() };
    face.outline_glyph(gid, &mut builder)?;
    builder.flush();
    let contours: Vec<Vec<(f64, f64)>> = builder
        .contours
        .into_iter()
        .map(|c| c.into_iter().map(|(x, y)| (x * scale, y * scale)).collect())
        .collect();
    if contours.is_empty() {
        return None;
    }
    let advance = face.glyph_hor_advance(gid)? as f64 * scale;
    Some(OutlineGlyph { contours, advance })
}

/// 取字符的轮廓字形（带缓存）；字体不存在或字体中没有该字符时返回 `None`。
pub(crate) fn glyph(ch: char) -> Option<Arc<OutlineGlyph>> {
    let ff = font()?;
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().ok()?;
    map.entry(ch)
        .or_insert_with(|| build_glyph(ff, ch).map(Arc::new))
        .clone()
}