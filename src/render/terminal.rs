//! 终端预览：把显示列表 [`Frame`] 渲染成 24-bit ANSI 真彩色文本，直接在终端里"看"图。
//!
//! 原理与位图导出完全同源（`Frame` → 软件光栅化 → RGB 像素），只是把像素编码成半块字符
//! `▀`：一个字符格上下各显示一个像素（前景色 = 上方像素、背景色 = 下方像素），因此
//! `cols × rows` 个字符格对应 `cols × (rows × 2)` 像素，画幅比例与常见终端字符的 1:2 宽高比一致。
//!
//! 入口：
//! - [`frame_to_ansi`]：已有 [`Frame`] → ANSI 文本（供 `crate::preview` 实时刷新等宿主程序调用）；
//! - [`render_to_ansi`]：文档 + [`FrameOptions`] → ANSI 文本（库调用方一步到位）；
//! - [`rgb_to_ansi`]：原始 RGB 像素缓冲 → ANSI 文本（自带测试或无头渲染复用）。
//!
//! CLI 不直接暴露终端预览；实时预览（ANSI / 实时 SVG 查看页）通过公开模块 [`crate::preview`]
//! 提供给宿主程序调用。
//!
//! 输出包含 SGR 颜色序列，需终端支持 VT/ANSI 转义（Windows Terminal、PowerShell 7、VS Code
//! 集成终端、iTerm2、绝大多数 Linux/macOS 终端）；`truecolor=false` 时降级为 256 色近似。

use std::fmt::Write as _;

use crate::data_structure::Document;
use crate::io::raster::{rasterize_frame_rgb, RasterOptions};
use crate::render::frame::{build_frame, Frame, FrameOptions};

/// 终端 ANSI 预览参数。
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalOptions {
    /// 终端列数（= 像素宽度）。
    pub cols: u32,
    /// 终端行数（每行字符显示上下 2 个像素，像素高度 = `rows × 2`）。
    pub rows: u32,
    /// 背景色；`None` 沿用 `Frame` 背景，仍缺省则白色。
    pub background: Option<(u8, u8, u8)>,
    /// 是否使用 24-bit 真彩色（`38;2;r;g;b` / `48;2;r;g;b`）；
    /// `false` 时降级为 256 色近似（`38;5;n` / `48;5;n`），兼容老终端。
    pub truecolor: bool,
    /// 超采样倍率 1~4（默认 2）：终端像素较粗，超采样后下采样能明显改善细线的可读性。
    pub supersample: u32,
    /// 线宽整体倍率（默认 1.0）。
    pub line_width: f32,
    /// 每行末尾是否追加 `\x1b[K`（擦除到行尾）：实时刷新时防止旧帧残留，重定向到文件时一般关闭。
    pub clear_eol: bool,
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            background: None,
            truecolor: true,
            supersample: 2,
            line_width: 1.0,
            clear_eol: false,
        }
    }
}

impl TerminalOptions {
    /// 以指定字符格尺寸创建默认参数。
    pub fn new(cols: u32, rows: u32) -> Self {
        Self { cols, rows, ..Self::default() }
    }

    /// 对应的像素尺寸 `(width, height)`：宽 = 列数，高 = 行数 × 2。
    pub fn pixel_size(&self) -> (u32, u32) {
        (self.cols.max(1), self.rows.max(1) * 2)
    }
}

/// 把 RGB 像素缓冲（每像素 3 字节、行优先）转换为半块字符 ANSI 文本。
///
/// - 每个字符格一个 `▀`：前景色 = 上方像素，背景色 = 下方像素；
/// - 总行数 `height.div_ceil(2)`；`height` 为奇数时最后一行下半格用 `background` 填充；
/// - 连续相同颜色只发一次 SGR 序列；每行末尾 `\x1b[0m` 复位；
/// - `clear_eol=true` 时每行复位后再追加 `\x1b[K`；
/// - `truecolor=false` 时用 256 色近似（灰阶走 232..255，其余走 6×6×6 色立方 16..231）。
///
/// `pixels` 长度不足 `width * height * 3` 或任一边为 0 时返回空串。
///
/// [`TerminalOptions`] 是公开 API 的一部分，这里直接以标量作参数，方便单独测试。
pub fn rgb_to_ansi(pixels: &[u8], width: usize, height: usize, background: (u8, u8, u8), truecolor: bool, clear_eol: bool) -> String {
    if width == 0 || height == 0 || pixels.len() < width * height * 3 {
        return String::new();
    }
    let out_rows = height.div_ceil(2);
    let mut out = String::with_capacity(out_rows * (width * 20 + 8));
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = (y * width + x) * 3;
        (pixels[i], pixels[i + 1], pixels[i + 2])
    };
    for row in 0..out_rows {
        let y0 = row * 2;
        let y1 = y0 + 1;
        // 当前生效的前景/背景色 key；None 表示需要重新发送 SGR
        let mut cur_fg: Option<u32> = None;
        let mut cur_bg: Option<u32> = None;
        for x in 0..width {
            let top = px(x, y0);
            let bot = if y1 < height { px(x, y1) } else { background };
            let fg_key = color_key(top, truecolor);
            let bg_key = color_key(bot, truecolor);
            if cur_fg != Some(fg_key) {
                if truecolor {
                    let _ = write!(out, "\x1b[38;2;{};{};{}m", top.0, top.1, top.2);
                } else {
                    let _ = write!(out, "\x1b[38;5;{}m", ansi256(top));
                }
                cur_fg = Some(fg_key);
            }
            if cur_bg != Some(bg_key) {
                if truecolor {
                    let _ = write!(out, "\x1b[48;2;{};{};{}m", bot.0, bot.1, bot.2);
                } else {
                    let _ = write!(out, "\x1b[48;5;{}m", ansi256(bot));
                }
                cur_bg = Some(bg_key);
            }
            out.push('▀');
        }
        out.push_str("\x1b[0m");
        if clear_eol {
            out.push_str("\x1b[K");
        }
        out.push('\n');
    }
    out
}

/// 颜色去重用的比较键：真彩色用原值打包，256 色用调色板下标。
fn color_key(c: (u8, u8, u8), truecolor: bool) -> u32 {
    if truecolor {
        ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32
    } else {
        ansi256(c) as u32
    }
}

/// RGB → xterm 256 色调色板下标（灰阶优先走 232..255 的 24 级灰，其余走 6×6×6 色立方）。
fn ansi256((r, g, b): (u8, u8, u8)) -> u8 {
    if r == g && g == b {
        if r < 8 {
            return 16;
        }
        if r > 238 {
            return 231;
        }
        return 232 + ((((r as u32 - 8) * 24) / 230).min(23)) as u8;
    }
    let level = |v: u8| -> u8 {
        match v {
            0..=47 => 0,
            48..=114 => 1,
            115..=154 => 2,
            155..=194 => 3,
            195..=234 => 4,
            _ => 5,
        }
    };
    16 + 36 * level(r) + 6 * level(g) + level(b)
}

/// 把一帧显示列表渲染为终端 ANSI 预览文本。
///
/// 内部先按 [`TerminalOptions::pixel_size`]（列数 × 行数×2）把 `frame` 光栅化为 RGB 像素
/// （与 PNG 导出共用同一条多线程光栅管线），再经 [`rgb_to_ansi`] 编码为半块字符文本。
/// 画面尺寸与 `frame.width/height` 不同时按比例缩放图元。
pub fn frame_to_ansi(frame: &Frame, opts: &TerminalOptions) -> Result<String, String> {
    let cols = opts.cols.clamp(1, 1000);
    let rows = opts.rows.clamp(1, 1000);
    let (pw, ph) = (cols, rows * 2);
    let ropts = RasterOptions {
        width: pw,
        height: ph,
        background: opts.background,
        padding_px: 0,
        line_width: if opts.line_width > 0.0 { opts.line_width } else { 1.0 },
        supersample: opts.supersample.clamp(1, 4),
        color_by_layer: true,
        ..RasterOptions::default()
    };
    let (pixels, w, h) = rasterize_frame_rgb(frame, &ropts)?;
    let bg = opts.background.or(frame.background).unwrap_or((255, 255, 255));
    Ok(rgb_to_ansi(&pixels, w as usize, h as usize, bg, opts.truecolor, opts.clear_eol))
}

/// 一步生成文档的终端 ANSI 预览：按 `frame_opts` 构建 [`Frame`]（自动复用视口设置），
/// 再渲染为 `term_opts` 指定尺寸的半块字符文本。
///
/// 调用方应把 `frame_opts.width/height` 设为 `term_opts.pixel_size()`（见
/// [`TerminalOptions::pixel_size`]），否则图元会被等比缩放到终端像素尺寸。
pub fn render_to_ansi(doc: &Document, frame_opts: &FrameOptions, term_opts: &TerminalOptions) -> Result<String, String> {
    let frame = build_frame(doc, frame_opts);
    frame_to_ansi(&frame, term_opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::make_line;
    use crate::geometry::Point;
    use crate::render::frame::FrameOptions;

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

    #[test]
    fn test_rgb_to_ansi_half_blocks_and_dedup() {
        // 2 列 × 2 行像素：上排红、下排蓝 → 1 行字符、2 个 ▀，相同颜色只发一次 SGR
        let pixels: Vec<u8> = vec![255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255];
        let ansi = rgb_to_ansi(&pixels, 2, 2, (255, 255, 255), true, false);
        assert_eq!(strip_ansi(&ansi), "▀▀\n");
        assert_eq!(ansi.matches("\x1b[38;2;255;0;0m").count(), 1);
        assert_eq!(ansi.matches("\x1b[48;2;0;0;255m").count(), 1);
        assert!(ansi.ends_with("\x1b[0m\n"));
        assert!(!ansi.contains("\x1b[K"));
    }

    #[test]
    fn test_odd_height_fills_last_half_with_background() {
        // 1 列 × 3 行像素 → 2 行字符；最后一行下半格用背景色 (0,255,0)
        let pixels: Vec<u8> = vec![10, 20, 30, 40, 50, 60, 70, 80, 90];
        let ansi = rgb_to_ansi(&pixels, 1, 3, (0, 255, 0), true, true);
        assert_eq!(strip_ansi(&ansi), "▀\n▀\n");
        assert!(ansi.contains("\x1b[38;2;10;20;30m"));
        assert!(ansi.contains("\x1b[48;2;40;50;60m"));
        assert!(ansi.contains("\x1b[38;2;70;80;90m"));
        assert!(ansi.contains("\x1b[48;2;0;255;0m"));
        assert_eq!(ansi.matches("\x1b[K\n").count(), 2);
    }

    #[test]
    fn test_256_color_fallback() {
        let pixels: Vec<u8> = vec![255, 0, 0, 0, 0, 0];
        let ansi = rgb_to_ansi(&pixels, 1, 2, (255, 255, 255), false, false);
        assert!(!ansi.contains("38;2;") && !ansi.contains("48;2;"));
        assert!(ansi.contains("\x1b[38;5;196m"), "纯红应为 196，得到: {ansi:?}");
        assert!(ansi.contains("\x1b[48;5;16m"), "纯黑应为 16，得到: {ansi:?}");
        // 灰阶走 232..255
        let gray = rgb_to_ansi(&[128, 128, 128, 128, 128, 128], 1, 2, (255, 255, 255), false, false);
        assert!(gray.contains("\x1b[38;5;244m"), "128 灰应落在灰阶段，得到: {gray:?}");
    }

    #[test]
    fn test_empty_inputs_return_empty() {
        assert_eq!(rgb_to_ansi(&[], 0, 10, (0, 0, 0), true, false), "");
        assert_eq!(rgb_to_ansi(&[], 10, 0, (0, 0, 0), true, false), "");
        assert_eq!(rgb_to_ansi(&[1, 2, 3], 4, 4, (0, 0, 0), true, false), "");
    }

    #[test]
    fn test_frame_to_ansi_end_to_end() {
        let mut doc = Document::new("t".into());
        let id = doc.add_entity(make_line(Point::new2d(1.0, 1.0), Point::new2d(23.0, 11.0)));
        let _ = id;
        let (pw, ph) = (24u32, 12u32);
        let fopts = FrameOptions::new(pw, ph);
        let topts = TerminalOptions {
            cols: 24,
            rows: 6,
            background: Some((255, 255, 255)),
            ..TerminalOptions::default()
        };
        assert_eq!(topts.pixel_size(), (24, 12));
        let ansi = render_to_ansi(&doc, &fopts, &topts).unwrap();
        let plain = strip_ansi(&ansi);
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(lines.iter().all(|l| l.chars().count() == 24));
        // 白底深色线：应同时出现白色（背景）与非白色（线）像素
        assert!(ansi.contains("38;2;255;255;255m") || ansi.contains("48;2;255;255;255m"));
        let has_ink = ansi.split("\x1b[").any(|seg| seg.starts_with("38;2;") && !seg.starts_with("38;2;255;255;255m"));
        assert!(has_ink, "预览中应包含非白前景色的线条像素");
        assert!(ansi.contains("\x1b[0m\n"));
        assert!(!ansi.contains("\x1b[K"));
    }

    #[test]
    fn test_frame_to_ansi_clear_eol_for_live_refresh() {
        let doc = Document::new("empty".into());
        let fopts = FrameOptions::new(16, 8);
        let topts = TerminalOptions {
            cols: 16,
            rows: 4,
            background: Some((0, 0, 0)),
            clear_eol: true,
            supersample: 1,
            ..TerminalOptions::default()
        };
        let ansi = render_to_ansi(&doc, &fopts, &topts).unwrap();
        assert_eq!(ansi.matches("\x1b[K\n").count(), 4);
    }
}