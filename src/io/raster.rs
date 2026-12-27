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
use crate::render::frame::{build_frame_with_bbox, marker_shapes, polygon_spans_rings, Frame, FrameOptions, Primitive};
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

/// 像素中心 `(fx, fy)` 到线段 `p1 → p1 + (dx, dy)` 的距离场覆盖率（0~1）。
/// 与早期实现保持完全相同的浮点公式，保证像素结果逐位一致。
#[inline]
fn segment_coverage(fx: f64, fy: f64, p1: [f64; 2], dx: f64, dy: f64, len_sq: f64, hw: f64) -> f32 {
    let d = if len_sq <= f64::EPSILON {
        ((fx - p1[0]).powi(2) + (fy - p1[1]).powi(2)).sqrt()
    } else {
        let t = (((fx - p1[0]) * dx + (fy - p1[1]) * dy) / len_sq).clamp(0.0, 1.0);
        let cx = p1[0] + t * dx;
        let cy = p1[1] + t * dy;
        ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt()
    };
    (hw + 0.5 - d).clamp(0.0, 1.0) as f32
}

/// 遍历「线段 p1→p2 的半径 `r` 胶囊」可能覆盖到的像素（仅胶囊包围带，远小于外接矩形）。
///
/// 每行（`|dy| >= |dx|` 时）或每列（否则）先求出胶囊与该行/列的精确横截面区间，
/// 只访问区间内的像素。长斜线因此从 O(bbox 面积) 降为 O(线段长度 × 线宽)。
/// 回调收到 `(px, py, fx, fy)`；访问范围已按 `bounds = (bx1, by1, bx2, by2)` 裁剪，
/// 且可能包含区间边界外 1 像素的保守点（覆盖率会是 0，由调用方过滤）。
fn for_each_capsule_pixel(
    p1: [f64; 2],
    p2: [f64; 2],
    r: f64,
    bounds: (i64, i64, i64, i64),
    mut visit: impl FnMut(i64, i64, f64, f64),
) {
    let (bx1, by1, bx2, by2) = bounds;
    let (x1, y1) = (p1[0], p1[1]);
    let dx = p2[0] - x1;
    let dy = p2[1] - y1;
    let len_sq = dx * dx + dy * dy;
    let r2 = r * r;

    if len_sq <= f64::EPSILON {
        // 退化线段（点）：圆盘按行扫描
        let ry0 = ((y1 - r) - 0.5).floor() as i64;
        let ry1 = ((y1 + r) - 0.5).ceil() as i64;
        for py in ry0.max(by1)..=ry1.min(by2) {
            let fy = py as f64 + 0.5;
            let ddy = fy - y1;
            let s2 = r2 - ddy * ddy;
            if s2 < 0.0 {
                continue;
            }
            let s = s2.sqrt();
            let px0 = ((x1 - s - 0.5).floor() as i64).max(bx1);
            let px1 = ((x1 + s - 0.5).ceil() as i64).min(bx2);
            for px in px0..=px1 {
                visit(px, py, px as f64 + 0.5, fy);
            }
        }
        return;
    }

    let len = len_sq.sqrt();
    if dy.abs() >= dx.abs() {
        // 按行扫描（较陡的线段）：每行横截面 = 端点圆盘区间 ∪ 线段内部斜带区间
        let ry0 = ((y1.min(p2[1]) - r) - 0.5).floor() as i64;
        let ry1 = ((y1.max(p2[1]) + r) - 0.5).ceil() as i64;
        let w = r * len / dy.abs();
        for py in ry0.max(by1)..=ry1.min(by2) {
            let fy = py as f64 + 0.5;
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            // 端点圆盘
            let d1 = fy - y1;
            if d1.abs() <= r {
                let s = (r2 - d1 * d1).max(0.0).sqrt();
                lo = lo.min(x1 - s);
                hi = hi.max(x1 + s);
            }
            let d2 = fy - p2[1];
            if d2.abs() <= r {
                let s = (r2 - d2 * d2).max(0.0).sqrt();
                lo = lo.min(p2[0] - s);
                hi = hi.max(p2[0] + s);
            }
            // 线段内部的斜带（投影参数 t∈[0,1] 区间与距离 ≤ r 的区间求交）
            if dx.abs() <= 1e-12 {
                if fy >= y1.min(p2[1]) && fy <= y1.max(p2[1]) {
                    lo = lo.min(x1 - r);
                    hi = hi.max(x1 + r);
                }
            } else {
                let xc = x1 + dx * (fy - y1) / dy;
                let xa = x1 - (fy - y1) * dy / dx;
                let xb = xa + len_sq / dx;
                let (tl, th) = if dx > 0.0 { (xa, xb) } else { (xb, xa) };
                let il = (xc - w).max(tl);
                let ih = (xc + w).min(th);
                if il <= ih {
                    lo = lo.min(il);
                    hi = hi.max(ih);
                }
            }
            if lo > hi {
                continue;
            }
            let px0 = ((lo - 0.5).floor() as i64).max(bx1);
            let px1 = ((hi - 0.5).ceil() as i64).min(bx2);
            for px in px0..=px1 {
                visit(px, py, px as f64 + 0.5, fy);
            }
        }
    } else {
        // 按列扫描（较平的线段）：与按行对称
        let rx0 = ((x1.min(p2[0]) - r) - 0.5).floor() as i64;
        let rx1 = ((x1.max(p2[0]) + r) - 0.5).ceil() as i64;
        let w = r * len / dx.abs();
        for px in rx0.max(bx1)..=rx1.min(bx2) {
            let fx = px as f64 + 0.5;
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            let d1 = fx - x1;
            if d1.abs() <= r {
                let s = (r2 - d1 * d1).max(0.0).sqrt();
                lo = lo.min(y1 - s);
                hi = hi.max(y1 + s);
            }
            let d2 = fx - p2[0];
            if d2.abs() <= r {
                let s = (r2 - d2 * d2).max(0.0).sqrt();
                lo = lo.min(p2[1] - s);
                hi = hi.max(p2[1] + s);
            }
            if dy.abs() <= 1e-12 {
                if fx >= x1.min(p2[0]) && fx <= x1.max(p2[0]) {
                    lo = lo.min(y1 - r);
                    hi = hi.max(y1 + r);
                }
            } else {
                let yc = y1 + dy * (fx - x1) / dx;
                let ya = y1 - (fx - x1) * dx / dy;
                let yb = ya + len_sq / dy;
                let (tl, th) = if dy > 0.0 { (ya, yb) } else { (yb, ya) };
                let il = (yc - w).max(tl);
                let ih = (yc + w).min(th);
                if il <= ih {
                    lo = lo.min(il);
                    hi = hi.max(ih);
                }
            }
            if lo > hi {
                continue;
            }
            let py0 = ((lo - 0.5).floor() as i64).max(by1);
            let py1 = ((hi - 0.5).ceil() as i64).min(by2);
            for py in py0..=py1 {
                visit(px, py, fx, py as f64 + 0.5);
            }
        }
    }
}

/// 把一条折线描边到分块缓冲 `buf`（`sw × sh`，覆盖整幅图的 `[y_off, y_off + sh)` 行）。
///
/// 坐标仍使用整幅超采样图的全局像素坐标；写入时减去 `y_off` 定位到本分块。
/// 单段描边直接按覆盖率混合（不分配临时覆盖缓冲）；多段折线先累加覆盖率再统一混合，
/// 折线各段在接头处取最大值而不是重复叠色，圆角接头更干净。
#[allow(clippy::too_many_arguments)]
fn stroke_polyline(
    buf: &mut [[f32; 3]],
    sw: usize,
    y_off: usize,
    sh: usize,
    pts: &[[f64; 2]],
    closed: bool,
    hw: f64,
    color: [u8; 3],
) {
    if pts.is_empty() || sh == 0 {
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
    let gy0 = y_off as i64;
    let gy1 = (y_off + sh) as i64 - 1;
    let bx1 = (min_x - reach).floor().max(0.0) as i64;
    let bx2 = (max_x + reach).ceil().min(sw as f64 - 1.0) as i64;
    let by1 = (min_y - reach).floor().max(gy0 as f64) as i64;
    let by2 = (max_y + reach).ceil().min(gy1 as f64) as i64;
    if bx2 < bx1 || by2 < by1 {
        return;
    }
    let bw = (bx2 - bx1 + 1) as usize;
    let bh = (by2 - by1 + 1) as usize;
    let seg_count = if pts.len() == 1 {
        1
    } else if closed && pts.len() > 2 {
        pts.len()
    } else {
        pts.len() - 1
    };
    let r = hw + 0.5;

    if seg_count == 1 {
        // 单段（直线、点、单段虚线）：直接混合，无需覆盖缓冲
        let p1 = pts[0];
        let p2 = if pts.len() == 1 { p1 } else { pts[1 % pts.len()] };
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let len_sq = dx * dx + dy * dy;
        // 该段只可能在自身胶囊范围内产生覆盖：收紧到本段包围盒
        let sbx1 = (p1[0].min(p2[0]) - reach).floor().max(bx1 as f64) as i64;
        let sbx2 = (p1[0].max(p2[0]) + reach).ceil().min(bx2 as f64) as i64;
        let sby1 = (p1[1].min(p2[1]) - reach).floor().max(by1 as f64) as i64;
        let sby2 = (p1[1].max(p2[1]) + reach).ceil().min(by2 as f64) as i64;
        if sbx2 < sbx1 || sby2 < sby1 {
            return;
        }
        for_each_capsule_pixel(p1, p2, r, (sbx1, sby1, sbx2, sby2), |px, py, fx, fy| {
            let c = segment_coverage(fx, fy, p1, dx, dy, len_sq, hw);
            if c > 0.0 {
                let bi = (py as usize - y_off) * sw + px as usize;
                blend_pixel(buf, bi, color, c as f64);
            }
        });
        return;
    }

    // 多段折线：先累加覆盖率（取各段最大值）再统一混合
    let mut cov = vec![0f32; bw * bh];
    for i in 0..seg_count {
        let p1 = pts[i];
        let p2 = pts[(i + 1) % pts.len()];
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let len_sq = dx * dx + dy * dy;
        let sbx1 = (p1[0].min(p2[0]) - reach).floor().max(bx1 as f64) as i64;
        let sbx2 = (p1[0].max(p2[0]) + reach).ceil().min(bx2 as f64) as i64;
        let sby1 = (p1[1].min(p2[1]) - reach).floor().max(by1 as f64) as i64;
        let sby2 = (p1[1].max(p2[1]) + reach).ceil().min(by2 as f64) as i64;
        if sbx2 < sbx1 || sby2 < sby1 {
            continue;
        }
        for_each_capsule_pixel(p1, p2, r, (sbx1, sby1, sbx2, sby2), |px, py, fx, fy| {
            let c = segment_coverage(fx, fy, p1, dx, dy, len_sq, hw);
            if c > 0.0 {
                let ci = (py - by1) as usize * bw + (px - bx1) as usize;
                if c > cov[ci] {
                    cov[ci] = c;
                }
            }
        });
    }
    for gy in 0..bh {
        let row = (by1 as usize - y_off + gy) * sw + bx1 as usize;
        let crow = gy * bw;
        for gx in 0..bw {
            let c = cov[crow + gx];
            if c > 0.0 {
                blend_pixel(buf, row + gx, color, c as f64);
            }
        }
    }
}

/// 把填充轮廓（外轮廓 + 孔洞）画到分块缓冲（坐标仍为整幅图全局像素坐标）。
fn fill_rings(buf: &mut [[f32; 3]], sw: usize, y_off: usize, sh: usize, rings: &[&[[f64; 2]]], color: [u8; 3]) {
    if rings.is_empty() || rings[0].len() < 3 || sh == 0 {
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
    let sty0 = y_off as i64;
    let sty1 = (y_off + sh) as i64 - 1;
    let y0 = (min_y.floor() as i64).max(sty0);
    let y1 = (max_y.ceil() as i64).min(sty1);
    if y0 > y1 {
        return;
    }
    let c = [color[0] as f32, color[1] as f32, color[2] as f32];
    for py in y0..=y1 {
        let fy = py as f64 + 0.5;
        let row = (py as usize - y_off) * sw;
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

/// 把图元列表渲染到**水平分块**缓冲：`buf` 覆盖整幅超采样图的 `[y_off, y_off + sh)` 行。
///
/// 各分块只写自己的行、按相同的画家顺序处理图元，因此并行渲染与单线程逐像素完全一致。
#[allow(clippy::too_many_arguments)]
fn render_into_strip(
    buf: &mut [[f32; 3]],
    sw: usize,
    y_off: usize,
    sh: usize,
    frame: &Frame,
    line_scale: f64,
    ss: f64,
    sx: f64,
    sy: f64,
) {
    let map = |p: &[f64; 2]| -> [f64; 2] { [p[0] * sx * ss, p[1] * sy * ss] };
    let wscale = (sx + sy) * 0.5;
    let strip_top = y_off as f64;
    let strip_bottom = (y_off + sh) as f64;
    for prim in &frame.primitives {
        match prim {
            Primitive::Fill { polygon, holes, color, .. } => {
                if polygon.len() < 3 {
                    continue;
                }
                // 先在屏幕坐标里检查与本分块是否相交：不相交则不做映射/分配
                // 注意必须把孔洞也算进 y 范围（孔洞可能伸出外轮廓之外，偶奇规则下仍会影响扫描线）
                let (mut pmin_y, mut pmax_y) = (f64::INFINITY, f64::NEG_INFINITY);
                let mut ok = true;
                for p in polygon.iter().chain(holes.iter().flatten()) {
                    if !p[0].is_finite() || !p[1].is_finite() {
                        ok = false;
                        break;
                    }
                    let y = p[1] * sy * ss;
                    pmin_y = pmin_y.min(y);
                    pmax_y = pmax_y.max(y);
                }
                if !ok || pmax_y < strip_top || pmin_y > strip_bottom {
                    continue;
                }
                let mut rings: Vec<Vec<[f64; 2]>> = vec![polygon.iter().map(map).collect()];
                for h in holes {
                    if h.len() >= 3 {
                        rings.push(h.iter().map(map).collect());
                    }
                }
                let refs: Vec<&[[f64; 2]]> = rings.iter().map(|r| r.as_slice()).collect();
                fill_rings(buf, sw, y_off, sh, &refs, *color);
            }
            Primitive::Stroke { points, closed, color, width_px, dash, .. } => {
                if points.is_empty() {
                    continue;
                }
                let hw = ((*width_px as f64).max(0.25) * line_scale * ss * wscale / 2.0).max(0.5);
                // 分块快速剔除：只有屏幕 y 范围（含线宽余量）与分块相交才处理
                let reach = hw + 1.0;
                let (mut pmin_y, mut pmax_y) = (f64::INFINITY, f64::NEG_INFINITY);
                let mut ok = true;
                for p in points {
                    if !p[0].is_finite() || !p[1].is_finite() {
                        ok = false;
                        break;
                    }
                    let y = p[1] * sy * ss;
                    pmin_y = pmin_y.min(y);
                    pmax_y = pmax_y.max(y);
                }
                if !ok || pmax_y + reach < strip_top || pmin_y - reach > strip_bottom {
                    continue;
                }
                let mut pts: Vec<[f64; 2]> = points.iter().map(map).collect();
                if *closed && pts.len() > 2 {
                    let first = pts[0];
                    pts.push(first);
                }
                match dash {
                    Some(d) if !d.is_empty() => {
                        let pat: Vec<f64> = d.iter().map(|v| v * line_scale * ss * wscale).collect();
                        for run in dashed_runs(&pts, &pat) {
                            stroke_polyline(buf, sw, y_off, sh, &run, false, hw, *color);
                        }
                    }
                    _ => stroke_polyline(buf, sw, y_off, sh, &pts, false, hw, *color),
                }
            }
            Primitive::Marker { at, kind, .. } => {
                let at_scaled = [at[0] * sx, at[1] * sy];
                // 标记尺寸很小（<8px），按近似半径快速剔除
                let my = at_scaled[1] * ss;
                let mreach = 16.0 * ss;
                if my + mreach < strip_top || my - mreach > strip_bottom {
                    continue;
                }
                for shape in marker_shapes(*kind, at_scaled) {
                    if shape.points.len() < 2 {
                        continue;
                    }
                    let pts: Vec<[f64; 2]> = shape.points.iter().map(|p| [p[0] * ss, p[1] * ss]).collect();
                    if shape.filled {
                        if pts.len() >= 3 {
                            fill_rings(buf, sw, y_off, sh, &[pts.as_slice()], shape.color);
                        }
                    } else {
                        let hw = (1.5 * line_scale * ss * wscale / 2.0).max(0.5);
                        stroke_polyline(buf, sw, y_off, sh, &pts, shape.closed, hw, shape.color);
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

/// 把超采样缓冲的一行下采样到 `out_row`（RGB，长度 `ow * 3`）。
fn downsample_row(buf: &[[f32; 3]], sw: usize, ss: usize, ow: usize, y: usize, out_row: &mut [u8]) {
    let n = (ss * ss) as f64;
    for x in 0..ow {
        let mut acc = [0f64; 3];
        for dy in 0..ss {
            let row = (y * ss + dy) * sw + x * ss;
            for dx in 0..ss {
                let p = buf[row + dx];
                acc[0] += p[0] as f64;
                acc[1] += p[1] as f64;
                acc[2] += p[2] as f64;
            }
        }
        let idx = x * 3;
        for ch in 0..3 {
            out_row[idx + ch] = (acc[ch] / n).round().clamp(0.0, 255.0) as u8;
        }
    }
}

// ---------------- 公共入口 ----------------

/// 光栅化一个已有的 [`Frame`] 显示列表为 RGB 像素（不做编码）：返回 `(pixels, width, height)`，
/// `pixels` 为 `width * height * 3` 字节的连续 RGB 数据。
///
/// 与 [`rasterize_frame`] 共用同一条管线，供位图导出与终端实时预览复用。
/// 渲染时把超采样缓冲切成水平分块交给多个线程并行合成（各分块只写自己的行，像素结果与
/// 单线程完全一致），下采样也按输出行并行；线程数由 [`crate::performance::parallel::num_threads`]
/// 决定（可用 `CADRS_THREADS` 覆盖）。尺寸由 `opts.width` / `opts.height` 决定：任一项为 0 时
/// 取 `frame.width` / `frame.height`；与帧尺寸不同时按比例缩放。背景取 `opts.background`，
/// 为 `None` 时沿用 `frame.background`，仍缺省则白色。
pub fn rasterize_frame_rgb(frame: &Frame, opts: &RasterOptions) -> Result<(Vec<u8>, u32, u32), String> {
    let threads = crate::performance::parallel::num_threads();
    rasterize_frame_rgb_with_threads(frame, opts, threads)
}

/// [`rasterize_frame_rgb`] 的实现：`threads` 显式传入（测试可对比 1 线程与多线程结果逐位一致）。
fn rasterize_frame_rgb_with_threads(frame: &Frame, opts: &RasterOptions, threads: usize) -> Result<(Vec<u8>, u32, u32), String> {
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
    let threads = threads.max(1);

    let parallel_render = threads > 1 && sw * sh >= 120_000 && frame.primitives.len() >= 8;
    if parallel_render {
        // 水平分块并行：每块只写自己的行，图元顺序与单线程一致 → 像素逐位相同
        let strips = threads.min(sh).max(1);
        let rows_per = sh.div_ceil(strips);
        std::thread::scope(|scope| {
            for (si, chunk) in buf.chunks_mut(rows_per * sw).enumerate() {
                let y_off = si * rows_per;
                let local_h = chunk.len() / sw;
                scope.spawn(move || {
                    render_into_strip(chunk, sw, y_off, local_h, frame, line_scale, ss as f64, sx, sy);
                });
            }
        });
    } else {
        render_into_strip(&mut buf, sw, 0, sh, frame, line_scale, ss as f64, sx, sy);
    }

    // 下采样（输出像素较多时按行并行）
    let out_stride = ow * 3;
    let mut pixels = vec![0u8; oh * out_stride];
    if threads > 1 && ow * oh >= 100_000 {
        let rows_per = oh.div_ceil(threads);
        let buf_ref = &buf;
        std::thread::scope(|scope| {
            for (ci, out_chunk) in pixels.chunks_mut(rows_per * out_stride).enumerate() {
                let y0 = ci * rows_per;
                scope.spawn(move || {
                    for (ri, out_row) in out_chunk.chunks_mut(out_stride).enumerate() {
                        downsample_row(buf_ref, sw, ss, ow, y0 + ri, out_row);
                    }
                });
            }
        });
    } else {
        for (y, out_row) in pixels.chunks_mut(out_stride).enumerate() {
            downsample_row(&buf, sw, ss, ow, y, out_row);
        }
    }
    Ok((pixels, out_w, out_h))
}

/// 光栅化一个已有的 [`Frame`] 显示列表为位图字节流。
///
/// 输出像素尺寸由 `opts.width` / `opts.height` 决定：任一项为 0 时取 `frame.width` / `frame.height`；
/// 与帧尺寸不同时按比例把屏幕图元缩放到目标像素（非等比也可）。背景取 `opts.background`，为 `None` 时沿用
/// `frame.background`，仍缺省则白色。`opts.format` 决定编码格式，`opts.supersample` 控制
/// 内部超采样倍率（1~4），`opts.line_width` 为线宽倍率。
pub fn rasterize_frame(frame: &Frame, opts: &RasterOptions) -> Result<Vec<u8>, String> {
    let (pixels, out_w, out_h) = rasterize_frame_rgb(frame, opts)?;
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
    let frame = build_frame_with_bbox(doc, &fopts, Some((min, max)));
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

    /// 覆盖各类图元的测试帧：带孔洞（孔洞伸出外轮廓）的填充、长斜线、水平/竖直粗线、
    /// 虚线、多段闭合折线、点标记。
    fn strip_test_frame(width: u32, height: u32) -> Frame {
        let w = width as f64;
        let h = height as f64;
        let mut prims = Vec::new();
        prims.push(Primitive::Fill {
            polygon: vec![[0.10 * w, 0.10 * h], [0.90 * w, 0.10 * h], [0.90 * w, 0.38 * h], [0.10 * w, 0.38 * h]],
            holes: vec![vec![[0.22 * w, 0.30 * h], [0.22 * w, 0.86 * h], [0.42 * w, 0.86 * h], [0.42 * w, 0.30 * h]]],
            color: [255, 0, 0],
            layer: None,
            entity: None,
        });
        for i in 0..4 {
            let off = 0.07 * w * i as f64;
            prims.push(Primitive::Stroke {
                points: vec![[off, 0.96 * h], [0.92 * w, 0.06 * h + off * 0.3]],
                closed: false,
                color: [0, 0, 255],
                width_px: 2.0 + i as f32,
                layer: None,
                entity: None,
                role: crate::render::frame::PrimitiveRole::Geometry,
                dash: None,
            });
        }
        prims.push(Primitive::Stroke {
            points: vec![[0.05 * w, 0.5 * h], [0.95 * w, 0.51 * h]],
            closed: false,
            color: [0, 160, 0],
            width_px: 3.0,
            layer: None,
            entity: None,
            role: crate::render::frame::PrimitiveRole::Geometry,
            dash: Some(vec![7.0, 5.0]),
        });
        prims.push(Primitive::Stroke {
            points: vec![[0.5 * w, 0.0], [0.5 * w, h]],
            closed: false,
            color: [128, 0, 128],
            width_px: 4.0,
            layer: None,
            entity: None,
            role: crate::render::frame::PrimitiveRole::Geometry,
            dash: None,
        });
        prims.push(Primitive::Stroke {
            points: vec![[0.10 * w, 0.60 * h], [0.40 * w, 0.90 * h], [0.80 * w, 0.20 * h], [0.90 * w, 0.70 * h]],
            closed: true,
            color: [200, 100, 0],
            width_px: 1.5,
            layer: None,
            entity: None,
            role: crate::render::frame::PrimitiveRole::Geometry,
            dash: None,
        });
        prims.push(Primitive::Marker {
            at: [0.63 * w, 0.72 * h],
            kind: crate::render::frame::MarkerKind::Grip,
            entity: None,
        });
        Frame {
            width,
            height,
            viewport: Viewport::with_size(w, h),
            bbox_world: None,
            background: Some((255, 255, 255)),
            primitives: prims,
        }
    }

    #[test]
    fn test_strip_rendering_pixel_exact_with_full_image() {
        // 同一帧整幅渲染 vs 切成 2/3/7/16 个水平分块渲染：缓冲必须逐像素完全一致
        let (ow, oh, ss) = (101usize, 97usize, 2usize);
        let frame = strip_test_frame(ow as u32, oh as u32);
        let sw = ow * ss;
        let sh = oh * ss;
        let mut full = vec![[255.0f32; 3]; sw * sh];
        render_into_strip(&mut full, sw, 0, sh, &frame, 1.0, ss as f64, 1.0, 1.0);
        for strips in [2usize, 3, 7, 16] {
            let mut buf = vec![[255.0f32; 3]; sw * sh];
            let rows_per = sh.div_ceil(strips);
            for (si, chunk) in buf.chunks_mut(rows_per * sw).enumerate() {
                let y_off = si * rows_per;
                let local_h = chunk.len() / sw;
                render_into_strip(chunk, sw, y_off, local_h, &frame, 1.0, ss as f64, 1.0, 1.0);
            }
            assert_eq!(buf, full, "strips={strips} 的分块渲染结果与整幅渲染不一致");
        }
    }

    #[test]
    fn test_multithread_rgb_matches_single_thread() {
        let frame = strip_test_frame(400, 300);
        let opts = RasterOptions {
            supersample: 2,
            padding_px: 0,
            ..RasterOptions::default()
        };
        let (a, w1, h1) = rasterize_frame_rgb_with_threads(&frame, &opts, 1).unwrap();
        let (b, w2, h2) = rasterize_frame_rgb_with_threads(&frame, &opts, 16).unwrap();
        assert_eq!((w1, h1), (w2, h2));
        assert_eq!(a, b, "多线程与单线程序列化结果应逐字节一致");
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