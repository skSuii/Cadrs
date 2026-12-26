//! 位图导出：把 [`Frame`] 显示列表软件光栅化为位图，支持 PNG / BMP / JPEG / WebP。
//!
//! 渲染管线与屏幕显示的完全一致（同一份显示列表）：图元按画家顺序逐条合成到内部浮点颜色缓冲，
//! 描边按到线段的距离场做抗锯齿覆盖，填充多边形按偶奇规则逐行填充，最后按 `supersample`
//! 指定的倍率下采样并交给 `image` 编码。输出不透明（RGB），默认背景为白色。
//!
//! 两个入口：
//! - [`rasterize_frame`]：直接光栅化一个已有 `Frame`（`Frame::to_raster` 的底层实现）；
//! - [`export_with`] / [`export`]：从 `Document` 自动适配视口并导出，旧 `export` 等价于默认参数。

use std::io::Cursor;

use crate::data_structure::Document;
use crate::render::frame::{build_frame, marker_shapes, polygon_spans_rings, Frame, FrameOptions, Primitive};
use crate::render::tessellation::document_bbox;
use crate::render::viewport::{ViewRect, Viewport};

/// 位图输出格式：决定编码器与文件扩展名，不携带任何图像参数（质量、色深使用 `image` 默认值）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RasterFormat {
    /// PNG：无损，适合线条图与需要后续再编辑的场景。
    Png,
    /// BMP：未压缩位图，兼容性最好但体积最大。
    Bmp,
    /// JPEG：有损压缩，线条边缘可能出现振铃；背景为白色，没有透明区域。
    Jpeg,
    /// WebP：无损或有损由编码器默认设置决定，体积通常小于 PNG。
    WebP,
}

impl RasterFormat {
    /// 该格式惯用的文件扩展名（不含点号），用于拼接输出文件名。
    ///
    /// JPEG 返回 `jpg` 而不是 `jpeg`，`Bmp` 返回小写 `bmp`。
    pub fn extension(self) -> &'static str {
        match self {
            RasterFormat::Png => "png",
            RasterFormat::Bmp => "bmp",
            RasterFormat::Jpeg => "jpg",
            RasterFormat::WebP => "webp",
        }
    }

    /// 从扩展名（不含点号，大小写不敏感）解析格式；未知扩展名返回 `None`。
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Some(RasterFormat::Png),
            "bmp" => Some(RasterFormat::Bmp),
            "jpg" | "jpeg" => Some(RasterFormat::Jpeg),
            "webp" => Some(RasterFormat::WebP),
            _ => None,
        }
    }

    pub(crate) fn image_format(self) -> image::ImageFormat {
        match self {
            RasterFormat::Png => image::ImageFormat::Png,
            RasterFormat::Bmp => image::ImageFormat::Bmp,
            RasterFormat::Jpeg => image::ImageFormat::Jpeg,
            RasterFormat::WebP => image::ImageFormat::WebP,
        }
    }
}

/// 光栅化参数。
///
/// 默认值：`format=Png`、`width=0,height=0`（自动按文档外接矩形缩放，长边 1600px）、
/// `background=None`（沿用 `Frame` 背景，文档导出时缺省白色）、`padding_px=20`、
/// `line_width=1.0`、`supersample=2`、`color_by_layer=true`。
#[derive(Debug, Clone, PartialEq)]
pub struct RasterOptions {
    /// 输出格式。
    pub format: RasterFormat,
    /// 输出宽度（像素）。`0` 表示自动；与 `height` 均为 0 时按外接矩形比例缩放到长边 1600px。
    pub width: u32,
    /// 输出高度（像素）。`0` 表示按文档宽高比自动推导（若 `width` 也为 0 则取长边 1600px）。
    pub height: u32,
    /// 背景色；`None` 表示使用 `Frame` 自带背景（`export_with` 中缺省为白色）。
    pub background: Option<(u8, u8, u8)>,
    /// 文档导出时画布四周的留白（输出像素）。
    pub padding_px: u32,
    /// 线宽整体倍率（`1.0` 保持各图元自身线宽）。
    pub line_width: f32,
    /// 超采样倍率，取值 1~4；越大越平滑、内存与耗时越高。
    pub supersample: u32,
    /// 文档导出时是否按图层/实体颜色着色。
    pub color_by_layer: bool,
}

impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            format: RasterFormat::Png,
            width: 0,
            height: 0,
            background: None,
            padding_px: 20,
            line_width: 1.0,
            supersample: 2,
            color_by_layer: true,
        }
    }
}

impl RasterOptions {
    /// 以指定格式创建默认参数。
    pub fn with_format(format: RasterFormat) -> Self {
        Self { format, ..Self::default() }
    }
}

/// 最大输出边长保护（像素），避免异常参数耗尽内存。
const MAX_SIDE: u32 = 10000;

// ---------------- 低层绘制 ----------------

fn blend_pixel(buf: &mut [[f32; 3]], idx: usize, color: [u8; 3], cov: f64) {
    let c = cov.clamp(0.0, 1.0) as f32;
    let px = &mut buf[idx];
    px[0] += (color[0] as f32 - px[0]) * c;
    px[1] += (color[1] as f32 - px[1]) * c;
    px[2] += (color[2] as f32 - px[2]) * c;
}

#[allow(clippy::too_many_arguments)]
fn stroke_polyline(
    buf: &mut [[f32; 3]],
    sw: usize,
    sh: usize,
    pts: &[[f64; 2]],
    closed: bool,
    hw: f64,
    color: [u8; 3],
) {
    if pts.is_empty() {
        return;
    }
    let reach = hw + 1.0;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts {
        if !p[0].is_finite() || !p[1].is_finite() {
            return;
        }
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    let bx1 = (min_x - reach).floor().max(0.0) as i64;
    let bx2 = (max_x + reach).ceil().min(sw as f64 - 1.0) as i64;
    let by1 = (min_y - reach).floor().max(0.0) as i64;
    let by2 = (max_y + reach).ceil().min(sh as f64 - 1.0) as i64;
    if bx2 < bx1 || by2 < by1 {
        return;
    }
    let bw = (bx2 - bx1 + 1) as usize;
    let bh = (by2 - by1 + 1) as usize;
    // 先累加覆盖率再统一混合：折线各段在接头处取最大值而不是重复叠色，圆角接头更干净。
    let mut cov = vec![0f32; bw * bh];
    let seg_count = if pts.len() == 1 {
        1
    } else if closed && pts.len() > 2 {
        pts.len()
    } else {
        pts.len() - 1
    };
    for i in 0..seg_count {
        let p1 = pts[i];
        let p2 = if pts.len() == 1 { p1 } else { pts[(i + 1) % pts.len()] };
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let len_sq = dx * dx + dy * dy;
        let sx1 = (p1[0].min(p2[0]) - reach).floor().max(bx1 as f64) as i64;
        let sx2 = (p1[0].max(p2[0]) + reach).ceil().min(bx2 as f64) as i64;
        let sy1 = (p1[1].min(p2[1]) - reach).floor().max(by1 as f64) as i64;
        let sy2 = (p1[1].max(p2[1]) + reach).ceil().min(by2 as f64) as i64;
        if sx2 < sx1 || sy2 < sy1 {
            continue;
        }
        for py in sy1..=sy2 {
            let fy = py as f64 + 0.5;
            let crow = (py - by1) as usize * bw;
            for px in sx1..=sx2 {
                let fx = px as f64 + 0.5;
                let d = if len_sq <= f64::EPSILON {
                    ((fx - p1[0]).powi(2) + (fy - p1[1]).powi(2)).sqrt()
                } else {
                    let t = (((fx - p1[0]) * dx + (fy - p1[1]) * dy) / len_sq).clamp(0.0, 1.0);
                    let cx = p1[0] + t * dx;
                    let cy = p1[1] + t * dy;
                    ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt()
                };
                let c = (hw + 0.5 - d).clamp(0.0, 1.0) as f32;
                if c > 0.0 {
                    let ci = crow + (px - bx1) as usize;
                    if c > cov[ci] {
                        cov[ci] = c;
                    }
                }
            }
        }
    }
    for gy in 0..bh {
        let row = (by1 as usize + gy) * sw + bx1 as usize;
        let crow = gy * bw;
        for gx in 0..bw {
            let c = cov[crow + gx];
            if c > 0.0 {
                blend_pixel(buf, row + gx, color, c as f64);
            }
        }
    }
}

fn fill_rings(buf: &mut [[f32; 3]], sw: usize, sh: usize, rings: &[&[[f64; 2]]], color: [u8; 3]) {
    if rings.is_empty() || rings[0].len() < 3 {
        return;
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for ring in rings {
        for p in *ring {
            if !p[0].is_finite() || !p[1].is_finite() {
                return;
            }
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
    }
    let y0 = (min_y.floor() as i64).max(0);
    let y1 = (max_y.ceil() as i64).min(sh as i64 - 1);
    let c = [color[0] as f32, color[1] as f32, color[2] as f32];
    for py in y0..=y1 {
        let fy = py as f64 + 0.5;
        let row = py as usize * sw;
        for (xa, xb) in polygon_spans_rings(rings, fy) {
            let px1 = ((xa - 0.5).ceil() as i64).max(0);
            let px2 = ((xb - 0.5).floor() as i64).min(sw as i64 - 1);
            if px2 < px1 {
                continue;
            }
            for px in px1..=px2 {
                buf[row + px as usize] = c;
            }
        }
    }
}

/// 取折线上累计弧长 `s` 处的点（`cum` 为各顶点累计弧长，`s` 夹在 `[0, total]`）。
fn point_at_length(pts: &[[f64; 2]], cum: &[f64], s: f64) -> [f64; 2] {
    if s <= 0.0 {
        return pts[0];
    }
    let total = *cum.last().unwrap_or(&0.0);
    if s >= total {
        return pts[pts.len() - 1];
    }
    let i = cum.partition_point(|v| *v <= s).saturating_sub(1).min(pts.len() - 2);
    let seg = cum[i + 1] - cum[i];
    let t = if seg > 1e-12 { (s - cum[i]) / seg } else { 0.0 };
    [pts[i][0] + (pts[i + 1][0] - pts[i][0]) * t, pts[i][1] + (pts[i + 1][1] - pts[i][1]) * t]
}

/// 截取折线上累计弧长 `[start, end]` 区间内的子折线。
fn sub_polyline(pts: &[[f64; 2]], cum: &[f64], start: f64, end: f64) -> Option<Vec<[f64; 2]>> {
    if end - start <= 1e-9 {
        return None;
    }
    let mut out = vec![point_at_length(pts, cum, start)];
    for (i, &c) in cum.iter().enumerate().skip(1).take(pts.len().saturating_sub(2)) {
        if c > start + 1e-9 && c < end - 1e-9 {
            out.push(pts[i]);
        }
    }
    out.push(point_at_length(pts, cum, end));
    // 去掉连续重合点（退化线段）
    let mut cleaned: Vec<[f64; 2]> = Vec::with_capacity(out.len());
    for p in out {
        if let Some(last) = cleaned.last() {
            if (last[0] - p[0]).abs() < 1e-9 && (last[1] - p[1]).abs() < 1e-9 {
                continue;
            }
        }
        cleaned.push(p);
    }
    (cleaned.len() >= 2).then_some(cleaned)
}

/// 把一条折线按「实、空」节距切分为若干实线段折线（`pts` 已含闭合点，`pattern` 为像素长度）。
fn dashed_runs(pts: &[[f64; 2]], pattern: &[f64]) -> Vec<Vec<[f64; 2]>> {
    let mut pat: Vec<f64> = pattern.iter().copied().filter(|v| v.is_finite() && *v > 1e-6).collect();
    if pat.is_empty() {
        return vec![pts.to_vec()];
    }
    if pat.len() == 1 {
        pat.push(pat[0]);
    }
    if pat.len() % 2 == 1 {
        let last = pat[pat.len() - 1];
        pat.push(last);
    }
    let mut cum = Vec::with_capacity(pts.len());
    cum.push(0.0);
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        cum.push(total);
    }
    if total <= 1e-9 {
        return vec![pts.to_vec()];
    }
    let mut runs = Vec::new();
    let mut pos = 0.0f64;
    let mut idx = 0usize;
    let mut rem = pat[0];
    while pos < total - 1e-9 {
        let step = rem.min(total - pos);
        let end = pos + step;
        if idx % 2 == 0 {
            if let Some(run) = sub_polyline(pts, &cum, pos, end) {
                runs.push(run);
            }
        }
        pos = end;
        rem -= step;
        if rem <= 1e-9 {
            idx += 1;
            rem = pat[idx % pat.len()];
        }
    }
    runs
}

#[allow(clippy::too_many_arguments)]
fn render_into(buf: &mut [[f32; 3]], sw: usize, sh: usize, frame: &Frame, line_scale: f64, ss: f64, sx: f64, sy: f64) {
    let map = |p: &[f64; 2]| -> [f64; 2] { [p[0] * sx * ss, p[1] * sy * ss] };
    let wscale = (sx + sy) * 0.5;
    for prim in &frame.primitives {
        match prim {
            Primitive::Fill { polygon, holes, color, .. } => {
                if polygon.len() < 3 {
                    continue;
                }
                let mut rings: Vec<Vec<[f64; 2]>> = vec![polygon.iter().map(map).collect()];
                for h in holes {
                    if h.len() >= 3 {
                        rings.push(h.iter().map(map).collect());
                    }
                }
                let refs: Vec<&[[f64; 2]]> = rings.iter().map(|r| r.as_slice()).collect();
                fill_rings(buf, sw, sh, &refs, *color);
            }
            Primitive::Stroke { points, closed, color, width_px, dash, .. } => {
                if points.is_empty() {
                    continue;
                }
                let hw = ((*width_px as f64).max(0.25) * line_scale * ss * wscale / 2.0).max(0.5);
                let mut pts: Vec<[f64; 2]> = points.iter().map(map).collect();
                if *closed && pts.len() > 2 {
                    let first = pts[0];
                    pts.push(first);
                }
                match dash {
                    Some(d) if !d.is_empty() => {
                        let pat: Vec<f64> = d.iter().map(|v| v * line_scale * ss * wscale).collect();
                        for run in dashed_runs(&pts, &pat) {
                            stroke_polyline(buf, sw, sh, &run, false, hw, *color);
                        }
                    }
                    _ => stroke_polyline(buf, sw, sh, &pts, false, hw, *color),
                }
            }
            Primitive::Marker { at, kind, .. } => {
                let at_scaled = [at[0] * sx, at[1] * sy];
                for shape in marker_shapes(*kind, at_scaled) {
                    if shape.points.len() < 2 {
                        continue;
                    }
                    let pts: Vec<[f64; 2]> = shape.points.iter().map(|p| [p[0] * ss, p[1] * ss]).collect();
                    if shape.filled {
                        if pts.len() >= 3 {
                            fill_rings(buf, sw, sh, &[pts.as_slice()], shape.color);
                        }
                    } else {
                        let hw = (1.5 * line_scale * ss * wscale / 2.0).max(0.5);
                        stroke_polyline(buf, sw, sh, &pts, shape.closed, hw, shape.color);
                    }
                }
            }
        }
    }
}

fn encode_rgb(pixels: Vec<u8>, width: u32, height: u32, fmt: RasterFormat) -> Result<Vec<u8>, String> {
    let rgb = image::RgbImage::from_raw(width, height, pixels)
        .ok_or_else(|| "Raster buffer size error".to_string())?;
    let mut buf = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(rgb)
        .write_to(&mut buf, fmt.image_format())
        .map_err(|e| format!("Image encoding failed: {e}"))?;
    Ok(buf.into_inner())
}

// ---------------- 公共入口 ----------------

/// 光栅化一个已有的 [`Frame`] 显示列表为位图字节流。
///
/// 输出像素尺寸由 `opts.width` / `opts.height` 决定：任一项为 0 时取 `frame.width` / `frame.height`；
/// 与帧尺寸不同时按比例把屏幕图元缩放到目标像素（非等比也可）。背景取 `opts.background`，为 `None` 时沿用
/// `frame.background`，仍缺省则白色。`opts.format` 决定编码格式，`opts.supersample` 控制
/// 内部超采样倍率（1~4），`opts.line_width` 为线宽倍率。
pub fn rasterize_frame(frame: &Frame, opts: &RasterOptions) -> Result<Vec<u8>, String> {
    let fw = frame.width.max(1);
    let fh = frame.height.max(1);
    let out_w = if opts.width > 0 { opts.width } else { fw };
    let out_h = if opts.height > 0 { opts.height } else { fh };
    if out_w > MAX_SIDE || out_h > MAX_SIDE {
        return Err(format!("Raster buffer size error: {out_w}x{out_h} exceeds limit {MAX_SIDE}"));
    }
    let ow = out_w as usize;
    let oh = out_h as usize;
    let sx = ow as f64 / fw as f64;
    let sy = oh as f64 / fh as f64;
    let ss = opts.supersample.clamp(1, 4) as usize;
    let sw = ow * ss;
    let sh = oh * ss;
    let bg = opts.background.or(frame.background).unwrap_or((255, 255, 255));
    let mut buf = vec![[bg.0 as f32, bg.1 as f32, bg.2 as f32]; sw * sh];
    let line_scale = if opts.line_width > 0.0 { opts.line_width as f64 } else { 1.0 };
    render_into(&mut buf, sw, sh, frame, line_scale, ss as f64, sx, sy);

    // 下采样
    let mut pixels = vec![0u8; ow * oh * 3];
    let n = (ss * ss) as f64;
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0f64; 3];
            for dy in 0..ss {
                let row = (y * ss + dy) * sw;
                for dx in 0..ss {
                    let p = buf[row + x * ss + dx];
                    acc[0] += p[0] as f64;
                    acc[1] += p[1] as f64;
                    acc[2] += p[2] as f64;
                }
            }
            let idx = (y * ow + x) * 3;
            for ch in 0..3 {
                pixels[idx + ch] = (acc[ch] / n).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    encode_rgb(pixels, out_w, out_h, opts.format)
}

/// 以自定义参数把文档导出为位图：自动按文档外接矩形与 `opts.padding_px` 构造视口并生成
/// 显示列表（[`build_frame`]），再经 [`rasterize_frame`] 光栅化——与 `Frame` 出口同源。
///
/// - `doc`：只读；空文档或无法求出外接矩形时返回错误（`Canvas is empty, nothing to export`）。
/// - `fmt`：目标格式，覆盖 `opts.format`。
/// - `opts.background` 为 `None` 时背景使用白色。
pub fn export_with(doc: &Document, fmt: RasterFormat, opts: &RasterOptions) -> Result<Vec<u8>, String> {
    if doc.entity_count() == 0 {
        return Err("Canvas is empty, nothing to export".to_string());
    }
    let Some((min, max)) = document_bbox(doc) else {
        return Err("Canvas is empty, nothing to export".to_string());
    };
    let ww = (max.x - min.x).max(1e-6);
    let wh = (max.y - min.y).max(1e-6);
    let pad = opts.padding_px.min(400) as f64;
    let (pw, ph) = if opts.width > 0 && opts.height > 0 {
        (opts.width, opts.height)
    } else {
        let auto_long = if opts.width > 0 {
            opts.width
        } else if opts.height > 0 {
            opts.height
        } else {
            1600
        };
        let inner = (auto_long as f64 - 2.0 * pad).max(1.0);
        let scale = inner / ww.max(wh);
        let w_calc = (ww * scale).round() as u32 + (2.0 * pad) as u32;
        let h_calc = (wh * scale).round() as u32 + (2.0 * pad) as u32;
        (if opts.width > 0 { opts.width } else { w_calc }, if opts.height > 0 { opts.height } else { h_calc })
    };
    let pw = pw.clamp(1, MAX_SIDE);
    let ph = ph.clamp(1, MAX_SIDE);
    let min_side = pw.min(ph) as f64;
    let pad_frac = if min_side > 2.0 * pad + 1.0 { pad / (min_side - 2.0 * pad) } else { 0.0 };
    let vp = Viewport::from_extents(ViewRect::new(min.x, min.y, max.x, max.y), pw as f64, ph as f64, pad_frac);
    let background = Some(opts.background.unwrap_or((255, 255, 255)));
    let fopts = FrameOptions {
        width: pw,
        height: ph,
        viewport: vp,
        background,
        color_by_layer: opts.color_by_layer,
        ..FrameOptions::default()
    };
    let frame = build_frame(doc, &fopts);
    let mut fopts_raster = opts.clone();
    fopts_raster.format = fmt;
    fopts_raster.background = None;
    fopts_raster.padding_px = 0;
    rasterize_frame(&frame, &fopts_raster)
}

/// 把文档光栅化为位图字节流（默认参数：自动分辨率长边约 1600px、白底、按图层着色）。
///
/// 等价于 `export_with(doc, fmt, &RasterOptions::with_format(fmt))`。
/// 背景为不透明白色；空文档、无外接矩形、细分后没有任何图元或编码失败时返回错误。
/// - `doc`：只读，导出过程不修改文档。
/// - `fmt`：目标编码格式。
///
/// # 示例
/// ```ignore
/// let png = export(&doc, RasterFormat::Png).unwrap();
/// assert_eq!(RasterFormat::Png.extension(), "png");
/// ```
pub fn export(doc: &Document, fmt: RasterFormat) -> Result<Vec<u8>, String> {
    export_with(doc, fmt, &RasterOptions::with_format(fmt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::{make_circle, make_line};
    use crate::geometry::Point;

    fn small_doc() -> Document {
        let mut doc = Document::new("raster-test".to_string());
        doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0)));
        doc.add_entity(make_circle(Point::new2d(50.0, 30.0), 20.0));
        doc
    }

    #[test]
    fn test_export_png_signature_and_size() {
        let doc = small_doc();
        let png = export(&doc, RasterFormat::Png).unwrap();
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width().max(img.height()), 1600);
        let opts = RasterOptions {
            width: 320,
            ..RasterOptions::default()
        };
        let png2 = export_with(&doc, RasterFormat::Png, &opts).unwrap();
        let img2 = image::load_from_memory(&png2).unwrap();
        assert_eq!(img2.width(), 320);
        assert!(img2.height() > 0 && img2.height() < 320);
    }

    #[test]
    fn test_rasterize_frame_colors() {
        // 白底 + 红色填充方块 + 蓝色线
        let mut f = Frame {
            width: 100,
            height: 100,
            viewport: Viewport::with_size(100.0, 100.0),
            bbox_world: None,
            background: Some((255, 255, 255)),
            primitives: vec![
                Primitive::Fill { polygon: vec![[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]], holes: vec![], color: [255, 0, 0], layer: None, entity: None },
                Primitive::Stroke { points: vec![[0.0, 90.0], [100.0, 90.0]], closed: false, color: [0, 0, 255], width_px: 2.0, layer: None, entity: None, role: crate::render::frame::PrimitiveRole::Geometry, dash: None },
            ],
        };
        let png = f.to_raster(&RasterOptions::default()).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (100, 100));
        assert_eq!(img.get_pixel(30, 30).0, [255, 0, 0]);
        let bg = img.get_pixel(80, 20).0;
        assert_eq!(bg, [255, 255, 255]);
        let line = img.get_pixel(50, 90).0;
        assert!(line[2] > 200 && line[0] < 60, "blue line pixel {:?}", line);

        // 换背景色 + 改宽高
        let o = RasterOptions {
            background: Some((0, 0, 0)),
            supersample: 1,
            ..RasterOptions::default()
        };
        f.primitives.truncate(1);
        let png = f.to_raster(&o).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(80, 20).0, [0, 0, 0]);
    }

    #[test]
    fn fill_holes_and_dashed_strokes_render_correctly() {
        let f = Frame {
            width: 100,
            height: 100,
            viewport: crate::render::viewport::Viewport::new(),
            bbox_world: None,
            background: Some((255, 255, 255)),
            primitives: vec![
                Primitive::Fill {
                    polygon: vec![[10.0, 10.0], [90.0, 10.0], [90.0, 90.0], [10.0, 90.0]],
                    holes: vec![vec![[40.0, 40.0], [40.0, 60.0], [60.0, 60.0], [60.0, 40.0]]],
                    color: [255, 0, 0],
                    layer: None,
                    entity: None,
                },
                Primitive::Stroke {
                    points: vec![[10.0, 25.4], [90.0, 25.4]],
                    closed: false,
                    color: [0, 0, 255],
                    width_px: 4.0,
                    layer: None,
                    entity: None,
                    role: crate::render::frame::PrimitiveRole::Geometry,
                    dash: Some(vec![10.0, 10.0]),
                },
            ],
        };
        let o = RasterOptions { supersample: 1, ..RasterOptions::default() };
        let png = f.to_raster(&o).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(20, 20).0, [255, 0, 0], "外环内部为填充色");
        assert_eq!(img.get_pixel(50, 50).0, [255, 255, 255], "孔洞保持背景色");
        assert_eq!(img.get_pixel(5, 5).0, [255, 255, 255]);
        // 虚线节距 [10,10]：实线段 10..20、20..30 之间为空白
        let on = img.get_pixel(15, 25).0;
        assert!(on[2] > 200 && on[0] < 60, "实线段像素应为蓝色: {on:?}");
        let gap = img.get_pixel(25, 25).0;
        assert_eq!(gap, [255, 0, 0], "空白段应透出下方填充色: {gap:?}");
        // 抗锯齿边缘：y=25.4 线宽 4 → 覆盖 y∈[23.4,27.4]；像素行 23（中心 23.5）覆盖率 0.6，应混合蓝与底色红
        let edge = img.get_pixel(15, 23).0;
        assert!(edge[0] > 40 && edge[0] < 240 && edge[2] > 40, "边缘应抗锯齿混合: edge={edge:?}");
    }

    #[test]
    fn test_empty_doc_errors() {
        let doc = Document::new("empty".to_string());
        assert!(export(&doc, RasterFormat::Png).is_err());
    }

    #[test]
    fn test_raster_format_extensions() {
        assert_eq!(RasterFormat::Jpeg.extension(), "jpg");
        assert_eq!(RasterFormat::from_extension("PNG"), Some(RasterFormat::Png));
        assert_eq!(RasterFormat::from_extension("svg"), None);
    }
}