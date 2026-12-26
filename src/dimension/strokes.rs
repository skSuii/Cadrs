//! 尺寸标注（Dimension）：线性 / 半径 / 直径 / 角度标注的构造与图形分解。
//! 文字使用内置矢量笔画字体（数字与 CAD 符号），整体分解为折线，
//! 因此渲染、拾取、包围盒和所有导出格式（DXF/SVG/EPS/PDF/WMF/位图）自动支持。

use crate::data_structure::{DimensionType, Entity, EntityGeometry, EntityType, TextAlignment};
use crate::geometry::Point;

const TAU: f64 = std::f64::consts::TAU;

// ---------------- 向量助手 ----------------

/// 单位向量；零向量返回 (1, 0)
fn unit(a: Point) -> Point {
    let d = a.distance_to(&Point::origin());
    if d < 1e-12 {
        Point::new2d(1.0, 0.0)
    } else {
        a * (1.0 / d)
    }
}

fn perp(a: Point) -> Point {
    Point::new2d(-a.y, a.x)
}

// ---------------- 数值文字格式化 ----------------

fn trim_zeros(mut s: String) -> String {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn fmt_num(v: f64) -> String {
    trim_zeros(format!("{v:.2}"))
}

fn fmt_angle(v: f64) -> String {
    trim_zeros(format!("{v:.1}"))
}

/// 文字旋转角保持从左到右可读（世界坐标 y 向上）
fn readable(rot: f64) -> f64 {
    let mut r = rot % TAU;
    if r < 0.0 {
        r += TAU;
    }
    if r > std::f64::consts::FRAC_PI_2 && r <= std::f64::consts::PI * 1.5 {
        r += std::f64::consts::PI;
    }
    r
}

// ---------------- 笔画字体 ----------------
// 字形坐标系：基线 y=0，字高 y=1，x 向右。字形宽度约 0.5。

struct GlyphStroke {
    closed: bool,
    pts: &'static [(f64, f64)],
}

struct Glyph {
    advance: f64,
    strokes: &'static [GlyphStroke],
}

macro_rules! glyph_strokes {
    ([$(($closed:expr, $pts:expr)),* $(,)?]) => {
        &[$(GlyphStroke { closed: $closed, pts: $pts }),*]
    };
}

fn glyph(c: char) -> Option<Glyph> {
    let g = match c {
        'A' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.0, 0.0), (0.25, 1.0), (0.5, 0.0)]),
            (false, &[(0.12, 0.35), (0.38, 0.35)]),
        ]) },
        'B' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.05, 1.0), (0.32, 1.0), (0.45, 0.85), (0.32, 0.55), (0.05, 0.55)]),
            (false, &[(0.05, 0.55), (0.36, 0.55), (0.5, 0.35), (0.36, 0.02), (0.05, 0.0)]),
        ]) },
        'C' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.48, 0.85), (0.35, 1.0), (0.15, 1.0), (0.02, 0.8), (0.02, 0.2), (0.15, 0.0), (0.35, 0.0), (0.48, 0.15)]),
        ]) },
        'D' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.05, 1.0), (0.28, 1.0), (0.48, 0.8), (0.48, 0.2), (0.28, 0.0), (0.05, 0.0)]),
        ]) },
        'E' => Glyph { advance: 0.56, strokes: glyph_strokes!([
            (false, &[(0.45, 1.0), (0.05, 1.0), (0.05, 0.0), (0.45, 0.0)]),
            (false, &[(0.05, 0.52), (0.35, 0.52)]),
        ]) },
        'F' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.45, 1.0), (0.05, 1.0), (0.05, 0.0)]),
            (false, &[(0.05, 0.52), (0.35, 0.52)]),
        ]) },
        'G' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.48, 0.85), (0.35, 1.0), (0.15, 1.0), (0.02, 0.8), (0.02, 0.2), (0.15, 0.0), (0.35, 0.0), (0.48, 0.12), (0.48, 0.45), (0.28, 0.45)]),
        ]) },
        'H' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.45, 0.0), (0.45, 1.0)]),
            (false, &[(0.05, 0.52), (0.45, 0.52)]),
        ]) },
        'I' => Glyph { advance: 0.45, strokes: glyph_strokes!([
            (false, &[(0.25, 0.0), (0.25, 1.0)]),
            (false, &[(0.08, 1.0), (0.42, 1.0)]),
            (false, &[(0.08, 0.0), (0.42, 0.0)]),
        ]) },
        'J' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.42, 1.0), (0.42, 0.2), (0.3, 0.0), (0.12, 0.0), (0.02, 0.18)]),
            (false, &[(0.26, 1.0), (0.48, 1.0)]),
        ]) },
        'K' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.45, 1.0), (0.05, 0.48)]),
            (false, &[(0.18, 0.6), (0.48, 0.0)]),
        ]) },
        'L' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 1.0), (0.05, 0.0), (0.45, 0.0)]),
        ]) },
        'M' => Glyph { advance: 0.66, strokes: glyph_strokes!([
            (false, &[(0.03, 0.0), (0.03, 1.0), (0.26, 0.45), (0.49, 1.0), (0.49, 0.0)]),
        ]) },
        'N' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0), (0.45, 0.0), (0.45, 1.0)]),
        ]) },
        'O' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (true, &[(0.25, 1.0), (0.08, 0.85), (0.02, 0.5), (0.08, 0.15), (0.25, 0.0), (0.42, 0.15), (0.48, 0.5), (0.42, 0.85)]),
        ]) },
        'P' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.05, 1.0), (0.33, 1.0), (0.48, 0.85), (0.48, 0.65), (0.33, 0.5), (0.05, 0.5)]),
        ]) },
        'Q' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (true, &[(0.25, 1.0), (0.08, 0.85), (0.02, 0.5), (0.08, 0.15), (0.25, 0.0), (0.42, 0.15), (0.48, 0.5), (0.42, 0.85)]),
            (false, &[(0.3, 0.25), (0.5, -0.08)]),
        ]) },
        'S' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.45, 0.85), (0.32, 1.0), (0.12, 0.98), (0.02, 0.8), (0.12, 0.58), (0.34, 0.48), (0.46, 0.3), (0.36, 0.05), (0.14, 0.0), (0.02, 0.15)]),
        ]) },
        'T' => Glyph { advance: 0.56, strokes: glyph_strokes!([
            (false, &[(0.0, 1.0), (0.5, 1.0)]),
            (false, &[(0.25, 1.0), (0.25, 0.0)]),
        ]) },
        'U' => Glyph { advance: 0.6, strokes: glyph_strokes!([
            (false, &[(0.03, 1.0), (0.03, 0.22), (0.15, 0.02), (0.33, 0.02), (0.45, 0.22), (0.45, 1.0)]),
        ]) },
        'V' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.0, 1.0), (0.25, 0.0), (0.5, 1.0)]),
        ]) },
        'W' => Glyph { advance: 0.66, strokes: glyph_strokes!([
            (false, &[(0.0, 1.0), (0.13, 0.0), (0.28, 0.6), (0.43, 0.0), (0.56, 1.0)]),
        ]) },
        'X' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.02, 1.0), (0.46, 0.0)]),
            (false, &[(0.46, 1.0), (0.02, 0.0)]),
        ]) },
        'Y' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (false, &[(0.0, 1.0), (0.25, 0.5), (0.5, 1.0)]),
            (false, &[(0.25, 0.5), (0.25, 0.0)]),
        ]) },
        'Z' => Glyph { advance: 0.56, strokes: glyph_strokes!([
            (false, &[(0.02, 1.0), (0.46, 1.0), (0.02, 0.0), (0.46, 0.0)]),
        ]) },
        '_' => Glyph { advance: 0.5, strokes: glyph_strokes!([(false, &[(0.0, 0.0), (0.45, 0.0)])]) },
        '/' => Glyph { advance: 0.5, strokes: glyph_strokes!([(false, &[(0.0, 0.0), (0.42, 1.0)])]) },
        '\\' => Glyph { advance: 0.5, strokes: glyph_strokes!([(false, &[(0.0, 1.0), (0.42, 0.0)])]) },
        ':' => Glyph { advance: 0.3, strokes: glyph_strokes!([
            (false, &[(0.1, 0.25), (0.16, 0.25)]),
            (false, &[(0.1, 0.75), (0.16, 0.75)]),
        ]) },
        ';' => Glyph { advance: 0.3, strokes: glyph_strokes!([
            (false, &[(0.1, 0.25), (0.16, 0.25)]),
            (false, &[(0.16, 0.75), (0.1, 0.55)]),
        ]) },
        ',' => Glyph { advance: 0.3, strokes: glyph_strokes!([(false, &[(0.14, 0.05), (0.06, -0.12)])]) },
        '+' => Glyph { advance: 0.5, strokes: glyph_strokes!([
            (false, &[(0.04, 0.45), (0.44, 0.45)]),
            (false, &[(0.24, 0.25), (0.24, 0.65)]),
        ]) },
        '=' => Glyph { advance: 0.5, strokes: glyph_strokes!([
            (false, &[(0.04, 0.38), (0.44, 0.38)]),
            (false, &[(0.04, 0.58), (0.44, 0.58)]),
        ]) },
        '(' => Glyph { advance: 0.38, strokes: glyph_strokes!([(false, &[(0.34, 1.05), (0.14, 0.75), (0.14, 0.25), (0.34, -0.05)])]) },
        ')' => Glyph { advance: 0.38, strokes: glyph_strokes!([(false, &[(0.04, 1.05), (0.24, 0.75), (0.24, 0.25), (0.04, -0.05)])]) },
        '[' => Glyph { advance: 0.4, strokes: glyph_strokes!([(false, &[(0.34, 1.05), (0.14, 1.05), (0.14, -0.05), (0.34, -0.05)])]) },
        ']' => Glyph { advance: 0.4, strokes: glyph_strokes!([(false, &[(0.04, 1.05), (0.24, 1.05), (0.24, -0.05), (0.04, -0.05)])]) },
        '!' => Glyph { advance: 0.34, strokes: glyph_strokes!([
            (false, &[(0.15, 1.0), (0.15, 0.3)]),
            (false, &[(0.15, 0.0), (0.15, 0.05)]),
        ]) },
        '?' => Glyph { advance: 0.55, strokes: glyph_strokes!([
            (false, &[(0.02, 0.8), (0.15, 1.0), (0.35, 1.0), (0.46, 0.82), (0.35, 0.6), (0.25, 0.48), (0.25, 0.28)]),
            (false, &[(0.25, 0.0), (0.25, 0.05)]),
        ]) },
        '%' => Glyph { advance: 0.62, strokes: glyph_strokes!([
            (false, &[(0.02, 0.0), (0.5, 1.0)]),
            (true, &[(0.12, 1.0), (0.05, 0.9), (0.12, 0.78), (0.24, 0.9)]),
            (true, &[(0.4, 0.22), (0.33, 0.12), (0.4, 0.0), (0.52, 0.12)]),
        ]) },
        '*' => Glyph { advance: 0.5, strokes: glyph_strokes!([
            (false, &[(0.25, 0.6), (0.25, 0.95)]),
            (false, &[(0.1, 0.7), (0.4, 0.85)]),
            (false, &[(0.4, 0.7), (0.1, 0.85)]),
        ]) },
        '0' => Glyph { advance: 0.55, strokes: glyph_strokes!([(true, &[(0.07, 0.0), (0.0, 0.3), (0.0, 0.7), (0.07, 1.0), (0.38, 1.0), (0.45, 0.7), (0.45, 0.3), (0.38, 0.0)])]) },
        '1' => Glyph { advance: 0.55, strokes: glyph_strokes!([
            (false, &[(0.1, 0.75), (0.25, 1.0)]),
            (false, &[(0.25, 0.0), (0.25, 1.0)]),
            (false, &[(0.08, 0.0), (0.45, 0.0)]),
        ]) },
        '2' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.0, 0.75), (0.08, 0.92), (0.25, 1.0), (0.4, 0.92), (0.45, 0.75), (0.35, 0.5), (0.15, 0.28), (0.0, 0.12), (0.0, 0.0), (0.5, 0.0)])]) },
        '3' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.0, 0.85), (0.12, 0.98), (0.3, 1.0), (0.43, 0.9), (0.45, 0.72), (0.33, 0.58), (0.2, 0.55), (0.36, 0.5), (0.48, 0.35), (0.45, 0.1), (0.3, 0.0), (0.08, 0.05)])]) },
        '4' => Glyph { advance: 0.55, strokes: glyph_strokes!([
            (false, &[(0.32, 0.0), (0.32, 1.0)]),
            (false, &[(0.0, 0.42), (0.32, 1.0)]),
            (false, &[(0.02, 0.42), (0.5, 0.42)]),
        ]) },
        '5' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.45, 1.0), (0.05, 1.0), (0.02, 0.55), (0.3, 0.6), (0.45, 0.45), (0.42, 0.15), (0.25, 0.0), (0.02, 0.08)])]) },
        '6' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.45, 0.95), (0.2, 1.0), (0.03, 0.75), (0.0, 0.35), (0.12, 0.05), (0.33, 0.0), (0.47, 0.15), (0.42, 0.4), (0.2, 0.48), (0.03, 0.3)])]) },
        '7' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.0, 1.0), (0.5, 1.0), (0.18, 0.0)])]) },
        '8' => Glyph { advance: 0.55, strokes: glyph_strokes!([
            (true, &[(0.08, 0.52), (0.02, 0.72), (0.1, 0.92), (0.3, 1.0), (0.45, 0.88), (0.44, 0.66), (0.3, 0.52)]),
            (true, &[(0.08, 0.52), (0.0, 0.3), (0.1, 0.05), (0.32, 0.0), (0.47, 0.18), (0.44, 0.4), (0.3, 0.52)]),
        ]) },
        '9' => Glyph { advance: 0.55, strokes: glyph_strokes!([(false, &[(0.05, 0.05), (0.28, 0.0), (0.45, 0.22), (0.5, 0.6), (0.4, 0.92), (0.18, 1.0), (0.03, 0.9), (0.02, 0.65), (0.25, 0.55), (0.46, 0.72)])]) },
        '.' => Glyph { advance: 0.3, strokes: glyph_strokes!([(false, &[(0.08, 0.0), (0.14, 0.0)])]) },
        '-' => Glyph { advance: 0.45, strokes: glyph_strokes!([(false, &[(0.0, 0.5), (0.4, 0.5)])]) },
        'R' => Glyph { advance: 0.62, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.05, 1.0), (0.35, 1.0), (0.5, 0.85), (0.42, 0.6), (0.05, 0.58)]),
            (false, &[(0.28, 0.58), (0.52, 0.0)]),
        ]) },
        'Ø' => Glyph { advance: 0.58, strokes: glyph_strokes!([
            (true, &[(0.07, 0.0), (0.0, 0.3), (0.0, 0.7), (0.07, 1.0), (0.38, 1.0), (0.45, 0.7), (0.45, 0.3), (0.38, 0.0)]),
            (false, &[(0.0, 0.0), (0.5, 1.0)]),
        ]) },
        '°' => Glyph { advance: 0.45, strokes: glyph_strokes!([(true, &[(0.16, 0.68), (0.1, 0.8), (0.16, 0.95), (0.32, 0.95), (0.38, 0.8), (0.32, 0.68)])]) },
        ' ' => Glyph { advance: 0.4, strokes: &[] },
        // ---------------- 小写字母 a–z（x-height 0.68，上伸部 1.0，下伸部 -0.22） ----------------
        'a' => Glyph { advance: 0.52, strokes: glyph_strokes!([
            (false, &[(0.40, 0.68), (0.40, 0.0)]),
            (false, &[(0.40, 0.50), (0.30, 0.66), (0.16, 0.68), (0.04, 0.56), (0.03, 0.32), (0.12, 0.08), (0.26, 0.0), (0.40, 0.14)]),
        ]) },
        'b' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 1.0), (0.05, 0.0)]),
            (false, &[(0.05, 0.52), (0.16, 0.67), (0.30, 0.68), (0.44, 0.56), (0.46, 0.38), (0.42, 0.14), (0.28, 0.0), (0.15, 0.02), (0.05, 0.16)]),
        ]) },
        'c' => Glyph { advance: 0.48, strokes: glyph_strokes!([
            (false, &[(0.42, 0.56), (0.32, 0.68), (0.16, 0.66), (0.04, 0.50), (0.03, 0.28), (0.12, 0.06), (0.28, 0.0), (0.42, 0.10)]),
        ]) },
        'd' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.46, 1.0), (0.46, 0.0)]),
            (false, &[(0.46, 0.52), (0.36, 0.67), (0.22, 0.68), (0.08, 0.56), (0.03, 0.38), (0.07, 0.14), (0.20, 0.0), (0.35, 0.02), (0.46, 0.16)]),
        ]) },
        'e' => Glyph { advance: 0.50, strokes: glyph_strokes!([
            (false, &[(0.05, 0.36), (0.44, 0.38), (0.42, 0.55), (0.32, 0.67), (0.18, 0.68), (0.06, 0.55), (0.03, 0.34), (0.10, 0.10), (0.26, 0.0), (0.42, 0.08)]),
        ]) },
        'f' => Glyph { advance: 0.38, strokes: glyph_strokes!([
            (false, &[(0.16, 0.0), (0.16, 0.82), (0.24, 0.98), (0.38, 1.0)]),
            (false, &[(0.03, 0.68), (0.38, 0.68)]),
        ]) },
        'g' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.44, 0.52), (0.34, 0.67), (0.20, 0.68), (0.07, 0.56), (0.03, 0.38), (0.08, 0.16), (0.22, 0.04), (0.36, 0.08), (0.44, 0.20)]),
            (false, &[(0.44, 0.68), (0.44, -0.04), (0.38, -0.18), (0.24, -0.22), (0.10, -0.18), (0.05, -0.08)]),
        ]) },
        'h' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.05, 0.50), (0.16, 0.66), (0.30, 0.68), (0.42, 0.60), (0.45, 0.44), (0.45, 0.0)]),
        ]) },
        'i' => Glyph { advance: 0.28, strokes: glyph_strokes!([
            (false, &[(0.13, 0.0), (0.13, 0.68)]),
            (false, &[(0.13, 0.84), (0.13, 0.94)]),
        ]) },
        'j' => Glyph { advance: 0.32, strokes: glyph_strokes!([
            (false, &[(0.20, 0.68), (0.20, -0.06), (0.14, -0.18), (0.04, -0.22)]),
            (false, &[(0.20, 0.84), (0.20, 0.94)]),
        ]) },
        'k' => Glyph { advance: 0.52, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 1.0)]),
            (false, &[(0.42, 0.68), (0.05, 0.32)]),
            (false, &[(0.18, 0.44), (0.44, 0.0)]),
        ]) },
        'l' => Glyph { advance: 0.28, strokes: glyph_strokes!([
            (false, &[(0.14, 0.0), (0.14, 1.0)]),
        ]) },
        'm' => Glyph { advance: 0.72, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 0.68)]),
            (false, &[(0.05, 0.50), (0.14, 0.65), (0.26, 0.68), (0.35, 0.60), (0.37, 0.45), (0.37, 0.0)]),
            (false, &[(0.37, 0.50), (0.46, 0.65), (0.58, 0.68), (0.67, 0.60), (0.69, 0.45), (0.69, 0.0)]),
        ]) },
        'n' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 0.68)]),
            (false, &[(0.05, 0.52), (0.16, 0.66), (0.30, 0.68), (0.42, 0.60), (0.45, 0.44), (0.45, 0.0)]),
        ]) },
        'o' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (true, &[(0.25, 0.68), (0.10, 0.60), (0.03, 0.42), (0.04, 0.22), (0.12, 0.06), (0.25, 0.0), (0.38, 0.06), (0.46, 0.22), (0.47, 0.42), (0.40, 0.60)]),
        ]) },
        'p' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 0.68), (0.05, -0.22)]),
            (false, &[(0.05, 0.52), (0.16, 0.67), (0.30, 0.68), (0.44, 0.56), (0.46, 0.38), (0.42, 0.14), (0.28, 0.0), (0.15, 0.02), (0.05, 0.16)]),
        ]) },
        'q' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.45, 0.68), (0.45, -0.22)]),
            (false, &[(0.45, 0.52), (0.35, 0.67), (0.21, 0.68), (0.07, 0.56), (0.03, 0.38), (0.07, 0.14), (0.20, 0.0), (0.35, 0.02), (0.45, 0.16)]),
        ]) },
        'r' => Glyph { advance: 0.40, strokes: glyph_strokes!([
            (false, &[(0.05, 0.0), (0.05, 0.68)]),
            (false, &[(0.05, 0.48), (0.14, 0.63), (0.27, 0.68), (0.40, 0.64)]),
        ]) },
        's' => Glyph { advance: 0.48, strokes: glyph_strokes!([
            (false, &[(0.40, 0.56), (0.30, 0.67), (0.16, 0.68), (0.06, 0.58), (0.06, 0.46), (0.16, 0.38), (0.32, 0.32), (0.42, 0.22), (0.40, 0.08), (0.27, 0.0), (0.12, 0.01), (0.03, 0.12)]),
        ]) },
        't' => Glyph { advance: 0.38, strokes: glyph_strokes!([
            (false, &[(0.16, 0.92), (0.16, 0.10), (0.24, 0.0), (0.36, 0.02)]),
            (false, &[(0.03, 0.68), (0.36, 0.68)]),
        ]) },
        'u' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.05, 0.68), (0.05, 0.24), (0.11, 0.07), (0.24, 0.0), (0.36, 0.04), (0.45, 0.18)]),
            (false, &[(0.45, 0.68), (0.45, 0.0)]),
        ]) },
        'v' => Glyph { advance: 0.50, strokes: glyph_strokes!([
            (false, &[(0.02, 0.68), (0.25, 0.0), (0.48, 0.68)]),
        ]) },
        'w' => Glyph { advance: 0.70, strokes: glyph_strokes!([
            (false, &[(0.02, 0.68), (0.17, 0.0), (0.35, 0.56), (0.53, 0.0), (0.68, 0.68)]),
        ]) },
        'x' => Glyph { advance: 0.50, strokes: glyph_strokes!([
            (false, &[(0.03, 0.68), (0.45, 0.0)]),
            (false, &[(0.45, 0.68), (0.03, 0.0)]),
        ]) },
        'y' => Glyph { advance: 0.50, strokes: glyph_strokes!([
            (false, &[(0.02, 0.68), (0.24, 0.06)]),
            (false, &[(0.48, 0.68), (0.20, -0.10), (0.10, -0.20), (0.02, -0.22)]),
        ]) },
        'z' => Glyph { advance: 0.48, strokes: glyph_strokes!([
            (false, &[(0.04, 0.68), (0.42, 0.68), (0.04, 0.0), (0.44, 0.0)]),
        ]) },
        // ---------------- 工程标注常用符号（其余 ASCII 标点见上表） ----------------
        '±' => Glyph { advance: 0.52, strokes: glyph_strokes!([
            (false, &[(0.04, 0.50), (0.46, 0.50)]),
            (false, &[(0.25, 0.28), (0.25, 0.82)]),
            (false, &[(0.04, 0.14), (0.46, 0.14)]),
        ]) },
        '×' => Glyph { advance: 0.50, strokes: glyph_strokes!([
            (false, &[(0.08, 0.26), (0.42, 0.68)]),
            (false, &[(0.42, 0.26), (0.08, 0.68)]),
        ]) },
        '≤' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.44, 0.92), (0.06, 0.64), (0.44, 0.40)]),
            (false, &[(0.06, 0.20), (0.44, 0.20)]),
        ]) },
        '≥' => Glyph { advance: 0.54, strokes: glyph_strokes!([
            (false, &[(0.06, 0.92), (0.44, 0.64), (0.06, 0.40)]),
            (false, &[(0.06, 0.20), (0.44, 0.20)]),
        ]) },
        '<' => Glyph { advance: 0.52, strokes: glyph_strokes!([
            (false, &[(0.44, 0.82), (0.06, 0.44), (0.44, 0.06)]),
        ]) },
        '>' => Glyph { advance: 0.52, strokes: glyph_strokes!([
            (false, &[(0.06, 0.82), (0.44, 0.44), (0.06, 0.06)]),
        ]) },
        _ => return None,
    };
    Some(g)
}

/// 斜体剪切斜率（约 11.3°），与常见 CAD 斜体文字一致。
const ITALIC_SLANT: f64 = 0.2;

/// 单个字符的步进宽度（世界单位）：优先内置笔画字体，其次系统轮廓字体，最后 0.5 字宽占位。
fn char_advance(ch: char, height: f64) -> f64 {
    if let Some(g) = glyph(ch) {
        g.advance * height
    } else if let Some(og) = crate::text::outline_font::glyph(ch) {
        og.advance * height
    } else {
        0.5 * height
    }
}

/// 文字宽度（世界单位）：多行文字取最长行。
pub fn text_width(content: &str, height: f64) -> f64 {
    content
        .split('\n')
        .map(|line| line.chars().map(|c| char_advance(c, height)).sum::<f64>())
        .fold(0.0f64, f64::max)
}

/// 文字排版尺寸（世界单位），用于列宽 / 留白 / 避让计算。
#[derive(Debug, Clone, PartialEq)]
pub struct TextMetrics {
    /// 最长行宽度（已乘 width_factor）
    pub width: f64,
    /// 整块文字高度：首行字高 + (行数-1)×行距
    pub height: f64,
    /// 行数（至少 1）
    pub line_count: usize,
    /// 行距（1.45×字高）
    pub line_step: f64,
    /// 每行宽度（已乘 width_factor）
    pub line_widths: Vec<f64>,
}

/// 测量文字排版尺寸（多行、宽度因子），与渲染布局使用同一套字宽表。
pub fn measure_text(content: &str, height: f64, width_factor: f64) -> TextMetrics {
    let h = if height.is_finite() && height > 0.0 { height } else { 0.0 };
    let wf = if width_factor.is_finite() && width_factor > 0.0 { width_factor } else { 1.0 };
    let lines: Vec<&str> = content.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let line_widths: Vec<f64> = lines
        .iter()
        .map(|line| line.chars().map(|c| char_advance(c, h)).sum::<f64>() * wf)
        .collect();
    let width = line_widths.iter().cloned().fold(0.0f64, f64::max);
    let line_step = h * 1.45;
    let n = lines.len().max(1);
    TextMetrics {
        width,
        height: h + (n - 1) as f64 * line_step,
        line_count: n,
        line_step,
        line_widths,
    }
}

/// 文字排版核心：把字符串按对齐方式、宽度因子、斜体、下划线、换行排成
/// 笔画折线（内置笔画字形）与轮廓填充（系统字体回退字形，如中文）。
/// `origin` 的水平含义随 `align` 变化：Left 左端 / Center、Middle 中点 / Right 右端；
/// Middle 同时做垂直居中。基线 y 向上，行距 1.45 倍字高，首行基线在 `origin` 高度处。
#[allow(clippy::too_many_arguments)]
fn layout_text(
    content: &str,
    origin: Point,
    height: f64,
    rotation: f64,
    width_factor: f64,
    align: TextAlignment,
    italic: bool,
    underline: bool,
    out_strokes: &mut Vec<(Vec<Point>, bool)>,
    out_fills: &mut Vec<Vec<Vec<Point>>>,
) {
    if !(height > 0.0) || !height.is_finite() || !rotation.is_finite() || !origin.x.is_finite() || !origin.y.is_finite() {
        return;
    }
    let wf = if width_factor.is_finite() && width_factor > 0.0 { width_factor } else { 1.0 };
    let (s, c) = rotation.sin_cos();
    let lines: Vec<&str> = content.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let line_step = height * 1.45;
    let count = lines.len() as f64;
    // Middle：把整块文字（顶 = 首行字高，底 = 末行基线）的垂直中心移到 origin
    let v_shift = if matches!(align, TextAlignment::Middle) {
        -0.5 * (height - (count - 1.0) * line_step)
    } else {
        0.0
    };
    for (i, line) in lines.iter().enumerate() {
        let baseline_y = v_shift - i as f64 * line_step;
        let width: f64 = line.chars().map(|ch| char_advance(ch, height)).sum::<f64>() * wf;
        let x0 = match align {
            TextAlignment::Center | TextAlignment::Middle => -width / 2.0,
            TextAlignment::Right => -width,
            _ => 0.0,
        };
        // dx/dy 为该行基线坐标系内的偏移（dy 向上），斜体剪切只作用于相对基线的 dy
        let place = |dx: f64, dy: f64| -> Point {
            let lx = x0 + dx + if italic { dy * ITALIC_SLANT } else { 0.0 };
            let ly = baseline_y + dy;
            Point::new2d(origin.x + lx * c - ly * s, origin.y + lx * s + ly * c)
        };
        let mut cursor = 0.0f64;
        for ch in line.chars() {
            if let Some(g) = glyph(ch) {
                for st in g.strokes {
                    let pts: Vec<Point> = st
                        .pts
                        .iter()
                        .map(|&(gx, gy)| place(cursor + gx * height * wf, gy * height))
                        .collect();
                    if pts.len() >= 2 {
                        out_strokes.push((pts, st.closed));
                    }
                }
                cursor += g.advance * height * wf;
            } else if let Some(og) = crate::text::outline_font::glyph(ch) {
                let mut rings: Vec<Vec<Point>> = Vec::with_capacity(og.contours.len());
                for contour in &og.contours {
                    let pts: Vec<Point> = contour
                        .iter()
                        .map(|&(gx, gy)| place(cursor + gx * height * wf, gy * height))
                        .collect();
                    if pts.len() >= 3 {
                        rings.push(pts);
                    }
                }
                if !rings.is_empty() {
                    out_fills.push(rings);
                }
                cursor += og.advance * height * wf;
            } else {
                cursor += 0.5 * height * wf;
            }
        }
        if underline && width > 1e-9 {
            let y = -0.14 * height;
            out_strokes.push((vec![place(0.0, y), place(width, y)], false));
        }
    }
}

/// 带完整样式的文字 → 折线笔画（内置笔画字体字符）。
///
/// - `align`：`Left`/`Center`/`Right` 水平对齐，`Middle` 为水平+垂直居中；
/// - `width_factor`：宽度因子（非正或非有限时按 1.0）；
/// - `italic`：启用 11.3° 斜切；`underline`：在基线下 0.14 字高处添加下划线；
/// - 支持 `\n` 换行（行距 1.45 倍字高）。
///
/// 笔画字体缺失的字符（如中文）不在折线里返回，而由 [`text_fills_styled`] 输出轮廓填充。
#[allow(clippy::too_many_arguments)]
pub fn text_strokes_styled(
    content: &str,
    origin: Point,
    height: f64,
    rotation: f64,
    width_factor: f64,
    align: TextAlignment,
    italic: bool,
    underline: bool,
) -> Vec<(Vec<Point>, bool)> {
    let mut strokes = Vec::new();
    let mut fills = Vec::new();
    layout_text(content, origin, height, rotation, width_factor, align, italic, underline, &mut strokes, &mut fills);
    strokes
}

/// 带样式的文字 → 系统字体轮廓填充（每个元素为一个字符的轮廓环集合，`[0]` 为外环，
/// 其余环为孔洞/附加轮廓，按偶奇规则填充）。
///
/// 只包含内置笔画字体未覆盖的字符（中文、符号等）；找不到系统字体时为空。
#[allow(clippy::too_many_arguments)]
pub fn text_fills_styled(
    content: &str,
    origin: Point,
    height: f64,
    rotation: f64,
    width_factor: f64,
    align: TextAlignment,
    italic: bool,
) -> Vec<Vec<Vec<Point>>> {
    let mut strokes = Vec::new();
    let mut fills = Vec::new();
    layout_text(content, origin, height, rotation, width_factor, align, italic, false, &mut strokes, &mut fills);
    fills
}

/// 文字 → 折线笔画（左对齐、宽度因子 1、无倾斜无下划线），供标注文字与旧调用使用。
pub fn text_strokes(content: &str, origin: Point, height: f64, rotation: f64) -> Vec<(Vec<Point>, bool)> {
    text_strokes_styled(content, origin, height, rotation, 1.0, TextAlignment::Left, false, false)
}

// ---------------- 标注图形元素 ----------------

/// 箭头（闭合三角形，尖端在 tip，指向 dir）
fn arrow(tip: Point, dir: Point, len: f64, width: f64) -> (Vec<Point>, bool) {
    let n = perp(dir);
    let base = tip - dir * len;
    (
        vec![
            tip,
            base + n * (width / 2.0),
            base - n * (width / 2.0),
        ],
        true,
    )
}

fn arrow_size(text_height: f64) -> (f64, f64) {
    // 细长实心箭头（长 1 倍字高、宽 0.35 倍字高），CAD 常见比例
    (text_height * 1.0, text_height * 0.35)
}

// ---------------- 构造 ----------------

#[allow(clippy::too_many_arguments)]
fn dim_entity(
    dim_type: DimensionType,
    measurement: f64,
    text: String,
    text_position: Point,
    text_height: f64,
    text_rotation: f64,
    definition_point: Point,
    def_point_1: Point,
    def_point_2: Point,
    def_point_3: Point,
    angle: f64,
    extension_lines: bool,
    center_marks: bool,
) -> Entity {
    let geometry = EntityGeometry::Dimension {
        dim_type,
        measurement,
        text,
        text_position,
        text_height,
        text_rotation,
        definition_point,
        def_point_1,
        def_point_2,
        def_point_3,
        def_point_4: Point::origin(),
        angle,
        extension_lines,
        center_marks,
    };
    Entity::new(EntityType::Dimension, geometry)
}

/// 线性（对齐）标注：p1、p2 为测量点，placement 决定标注线偏移侧。
pub fn make_linear(p1: Point, p2: Point, placement: Point, text_height: f64) -> Option<Entity> {
    let len = p1.distance_to(&p2);
    if len < 1e-9 || text_height < 1e-9 {
        return None;
    }
    let u = unit(p2 - p1);
    let n = perp(u);
    let off = (placement - p1).dot(&n);
    let a = p1 + n * off;
    let b = p2 + n * off;
    let text = fmt_num(len);
    let tw = text_width(&text, text_height);
    let mid = (a + b) * 0.5;
    let rot = readable((u.y).atan2(u.x));
    let dir = Point::new2d(rot.cos(), rot.sin());
    let up = Point::new2d(-rot.sin(), rot.cos());
    // 文字基线抬离标注线 0.22×字高（线不穿字），并按可读后的文字方向水平居中
    let text_pos = mid - dir * (tw / 2.0) + up * (text_height * 0.22);
    Some(dim_entity(
        DimensionType::Aligned,
        len,
        text,
        text_pos,
        text_height,
        rot,
        a,
        p1,
        p2,
        Point::origin(),
        rot,
        true,
        false,
    ))
}

/// 半径 / 直径标注：aim 决定标注方向（文字放置侧）。
pub fn make_radial(
    center: Point,
    radius: f64,
    aim: Point,
    diameter: bool,
    text_height: f64,
) -> Option<Entity> {
    if radius < 1e-9 || text_height < 1e-9 {
        return None;
    }
    let t = unit(aim - center);
    let q = center + t * radius;
    let q2 = center - t * radius;
    let (prefix, measurement, dim_type) = if diameter {
        ("Ø", radius * 2.0, DimensionType::Diameter)
    } else {
        ("R", radius, DimensionType::Radius)
    };
    let text = format!("{prefix}{}", fmt_num(measurement));
    // 文字基线在圆周外侧沿 t 方向；旋转取可读方向后文字朝外延伸
    let text_pos = q + t * (text_height * 0.4);
    let rot = readable((t.y).atan2(t.x));
    Some(dim_entity(
        dim_type,
        measurement,
        text,
        text_pos,
        text_height,
        rot,
        q,
        center,
        q,
        q2,
        rot,
        false,
        true,
    ))
}

/// 角度标注：vertex 为顶点，ray1、ray2 为两条边上的点，逆时针从边 1 到边 2。
pub fn make_angular(
    vertex: Point,
    ray1: Point,
    ray2: Point,
    text_height: f64,
) -> Option<Entity> {
    let r1 = vertex.distance_to(&ray1);
    let r2 = vertex.distance_to(&ray2);
    if r1 < 1e-9 || r2 < 1e-9 || text_height < 1e-9 {
        return None;
    }
    let a0 = (ray1.y - vertex.y).atan2(ray1.x - vertex.x);
    let a1 = (ray2.y - vertex.y).atan2(ray2.x - vertex.x);
    let span = ((a1 - a0) % TAU + TAU) % TAU;
    if span < 1e-9 {
        return None;
    }
    // 标注弧半径取第一条边
    let r = r1;
    let s = vertex + Point::new2d(a0.cos() * r, a0.sin() * r);
    let e = vertex + Point::new2d(a1.cos() * r, a1.sin() * r);
    let mid_a = a0 + span / 2.0;
    let text = format!("{}°", fmt_angle(span.to_degrees()));
    let tw = text_width(&text, text_height);
    // 文字沿弧切向居中，法向抬离弧线
    let tangent = Point::new2d(-(mid_a.sin()), mid_a.cos());
    let text_pos = vertex
        + Point::new2d(
            mid_a.cos() * (r + text_height * 0.7),
            mid_a.sin() * (r + text_height * 0.7),
        )
        + tangent * (-tw / 2.0);
    let rot = readable(mid_a + std::f64::consts::FRAC_PI_2);
    Some(dim_entity(
        DimensionType::Angular,
        span.to_degrees(),
        text,
        text_pos,
        text_height,
        rot,
        s,
        vertex,
        s,
        e,
        a0,
        true,
        false,
    ))
}

// ---------------- 分解（标注 → 折线笔画） ----------------

/// 把 Dimension 实体几何分解为折线（含箭头轮廓与文字笔画）以及实心箭头三角形列表。
/// 箭头三角形每个 3 个点（尖端、底边两端），供显示列表做填充；折线里仍保留箭头轮廓。
fn build_dimension(geometry: &EntityGeometry) -> (Vec<(Vec<Point>, bool)>, Vec<Vec<Point>>) {
    let EntityGeometry::Dimension {
        dim_type,
        text,
        text_position,
        text_height,
        text_rotation,
        definition_point,
        def_point_1,
        def_point_2,
        def_point_3,
        extension_lines,
        center_marks,
        ..
    } = geometry
    else {
        return (Vec::new(), Vec::new());
    };
    let h = *text_height;
    if h < 1e-9 {
        return (Vec::new(), Vec::new());
    }
    let (alen, awid) = arrow_size(h);
    let mut out: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut arrows: Vec<Vec<Point>> = Vec::new();
    let push_arrow = |tip: Point, dir: Point, out: &mut Vec<(Vec<Point>, bool)>, arrows: &mut Vec<Vec<Point>>| {
        let a = arrow(tip, dir, alen, awid);
        arrows.push(a.0.clone());
        out.push(a);
    };

    match dim_type {
        DimensionType::Linear | DimensionType::Aligned => {
            let p1 = *def_point_1;
            let p2 = *def_point_2;
            let len = p1.distance_to(&p2);
            if len < 1e-9 {
                return (out, arrows);
            }
            let u = unit(p2 - p1);
            let n = perp(u);
            let off = (*definition_point - p1).dot(&n);
            let a = p1 + n * off;
            let b = p2 + n * off;
            out.push((vec![a, b], false));
            if *extension_lines && off.abs() > h * 0.35 {
                let sgn = if off >= 0.0 { 1.0 } else { -1.0 };
                let gap = h * 0.35;
                let over = h * 0.5;
                out.push((vec![p1 + n * (sgn * gap), p1 + n * (off + sgn * over)], false));
                out.push((vec![p2 + n * (sgn * gap), p2 + n * (off + sgn * over)], false));
            }
            // 空间不足时箭头放到外侧
            let inside = len >= alen * 2.0 + text_width(text, h);
            push_arrow(a, if inside { -u } else { u }, &mut out, &mut arrows);
            push_arrow(b, if inside { u } else { -u }, &mut out, &mut arrows);
        }
        DimensionType::Radius | DimensionType::Diameter => {
            let c = *def_point_1;
            let q = *def_point_2;
            let r = c.distance_to(&q);
            if r < 1e-9 {
                return (out, arrows);
            }
            let t = unit(q - c);
            if *dim_type == DimensionType::Radius {
                out.push((vec![c, q], false));
            } else {
                let q2 = if def_point_3.distance_to(&Point::origin()) > 1e-9 {
                    *def_point_3
                } else {
                    c - t * r
                };
                out.push((vec![q2, q], false));
                push_arrow(q2, -t, &mut out, &mut arrows);
            }
            push_arrow(q, t, &mut out, &mut arrows);
            if *center_marks {
                let k = h * 0.25;
                out.push((vec![Point::new2d(c.x - k, c.y), Point::new2d(c.x + k, c.y)], false));
                out.push((vec![Point::new2d(c.x, c.y - k), Point::new2d(c.x, c.y + k)], false));
            }
        }
        _ => {
            // 角度标注（Angular / ArcLength）
            let c = *def_point_1;
            let s = *def_point_2;
            let e = *def_point_3;
            let r = c.distance_to(&s);
            if r < 1e-9 {
                return (out, arrows);
            }
            let a0 = (s.y - c.y).atan2(s.x - c.x);
            let a1 = (e.y - c.y).atan2(e.x - c.x);
            let span = ((a1 - a0) % TAU + TAU) % TAU;
            if span < 1e-9 {
                return (out, arrows);
            }
            let segs = ((span / 0.08).ceil() as usize).clamp(8, 180);
            let arc: Vec<Point> = (0..=segs)
                .map(|i| {
                    let a = a0 + span * i as f64 / segs as f64;
                    Point::new2d(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            out.push((arc, false));
            if *extension_lines {
                out.push((vec![c, s], false));
                out.push((vec![c, e], false));
            }
            // 箭头沿弧切线（起点逆时针方向，终点反向）
            let t0 = Point::new2d(-a0.sin(), a0.cos());
            let t1 = Point::new2d(-a1.sin(), a1.cos());
            push_arrow(s, t0, &mut out, &mut arrows);
            push_arrow(e, -t1, &mut out, &mut arrows);
        }
    }

    out.extend(text_strokes(text, *text_position, h, *text_rotation));
    (out, arrows)
}

/// 把 Dimension 实体几何分解为折线（含箭头与文字笔画）。
pub fn decompose(geometry: &EntityGeometry) -> Vec<(Vec<Point>, bool)> {
    build_dimension(geometry).0
}

/// 标注的实心箭头三角形（世界坐标，每个三角形 3 个顶点），供显示列表做填充。
pub fn arrow_fills(geometry: &EntityGeometry) -> Vec<Vec<Point>> {
    build_dimension(geometry).1
}

/// 标注文字中系统字体轮廓渲染的字符（如自定义中文标注文字）的轮廓环填充。
pub fn dimension_text_fills(geometry: &EntityGeometry) -> Vec<Vec<Vec<Point>>> {
    let EntityGeometry::Dimension { text, text_position, text_height, text_rotation, .. } = geometry else {
        return Vec::new();
    };
    if *text_height < 1e-9 {
        return Vec::new();
    }
    text_fills_styled(text, *text_position, *text_height, *text_rotation, 1.0, TextAlignment::Left, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::DimensionType;

    /// 提取 Dimension 实体中的字段，便于断言
    fn fields(e: &Entity) -> (
        DimensionType,
        f64,
        String,
        Point,
        f64,
        Point,
        Point,
        Point,
        Point,
        bool,
        bool,
    ) {
        match e.geometry() {
            EntityGeometry::Dimension {
                dim_type,
                measurement,
                text,
                text_position,
                text_height,
                definition_point,
                def_point_1,
                def_point_2,
                def_point_3,
                extension_lines,
                center_marks,
                ..
            } => (
                *dim_type,
                *measurement,
                text.clone(),
                *text_position,
                *text_height,
                *definition_point,
                *def_point_1,
                *def_point_2,
                *def_point_3,
                *extension_lines,
                *center_marks,
            ),
            other => panic!("不是标注实体: {other:?}"),
        }
    }

    fn bbox(strokes: &[(Vec<Point>, bool)]) -> (f64, f64, f64, f64) {
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (pts, _) in strokes {
            for p in pts {
                b.0 = b.0.min(p.x);
                b.1 = b.1.min(p.y);
                b.2 = b.2.max(p.x);
                b.3 = b.3.max(p.y);
            }
        }
        b
    }

    fn has_stroke_between(strokes: &[(Vec<Point>, bool)], a: Point, b: Point) -> bool {
        strokes.iter().any(|(pts, _)| {
            pts.first().map(|f| f.distance_to(&a)).unwrap_or(f64::MAX) < 1e-9
                && pts.last().map(|l| l.distance_to(&b)).unwrap_or(f64::MAX) < 1e-9
        })
    }

    // ---------------- 文字笔画字体 ----------------

    #[test]
    fn text_strokes_digits_and_symbols() {
        for s in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "R", "Ø", "°", ".", "-"] {
            let strokes = text_strokes(s, Point::origin(), 2.0, 0.0);
            assert!(!strokes.is_empty(), "字符 {s} 缺少笔画");
            for (pts, _) in &strokes {
                assert!(pts.len() >= 2, "字符 {s} 存在退化笔画");
                for p in pts {
                    assert!(p.x.is_finite() && p.y.is_finite(), "字符 {s} 出现非法坐标");
                }
            }
        }
    }

    #[test]
    fn text_strokes_lowercase_are_distinct_from_uppercase() {
        let height = 10.0;
        let same_geometry = |a: &[(Vec<Point>, bool)], b: &[(Vec<Point>, bool)]| -> bool {
            a.len() == b.len()
                && a.iter().zip(b.iter()).all(|((pa, ca), (pb, cb))| {
                    ca == cb
                        && pa.len() == pb.len()
                        && pa.iter().zip(pb.iter()).all(|(p, q)| p.distance_to(q) < 1e-9)
                })
        };
        for ch in 'a'..='z' {
            let lower = text_strokes(&ch.to_string(), Point::origin(), height, 0.0);
            let upper = text_strokes(&ch.to_ascii_uppercase().to_string(), Point::origin(), height, 0.0);
            assert!(!lower.is_empty(), "小写字母 {ch} 缺少笔画");
            assert!(!same_geometry(&lower, &upper), "小写字母 {ch} 不应直接复用大写字形");
        }
        // x-height 约为字高 0.68；b/d/f/h/k/l 上伸至 1.0；g/j/p/q/y 下伸到基线以下
        let (_, ay0, _, ay1) = bbox(&text_strokes("a", Point::origin(), height, 0.0));
        assert!((ay1 - ay0) / height > 0.6 && (ay1 - ay0) / height < 0.75, "a 的字高应约为 0.68 倍");
        let (_, _, _, by1) = bbox(&text_strokes("b", Point::origin(), height, 0.0));
        assert!(by1 > height * 0.95, "b 上伸部应接近字高");
        let (_, py0, _, _) = bbox(&text_strokes("p", Point::origin(), height, 0.0));
        assert!(py0 < -height * 0.15, "p 应有下伸部");
    }

    #[test]
    fn text_strokes_engineering_symbols() {
        for s in ["±", "×", "≤", "≥", "/", "=", "+", "(", ")", "[", "]", ":", ",", "_", "<", ">"] {
            let strokes = text_strokes(s, Point::origin(), 2.0, 0.0);
            assert!(!strokes.is_empty(), "符号 {s} 缺少笔画");
            for (pts, _) in &strokes {
                assert!(pts.len() >= 2, "符号 {s} 存在退化笔画");
            }
        }
    }

    #[test]
    fn text_width_scales_with_height() {
        let w1 = text_width("R12.5", 2.0);
        let w2 = text_width("R12.5", 4.0);
        assert!(w1 > 0.0);
        assert!((w2 - w1 * 2.0).abs() < 1e-9, "文字宽度应随字高线性缩放");
        // 未知字符按 0.5 单位宽度回退，不应 panic
        assert!(text_width("中", 2.0) > 0.0);
    }

    #[test]
    fn measure_text_reports_multiline_metrics() {
        let m = measure_text("AB\nW12", 5.0, 1.0);
        assert_eq!(m.line_count, 2);
        assert_eq!(m.line_widths.len(), 2);
        assert!((m.line_step - 7.25).abs() < 1e-9);
        assert!((m.height - 12.25).abs() < 1e-9);
        assert!((m.width - m.line_widths.iter().cloned().fold(0.0, f64::max)).abs() < 1e-12);
        // 宽度因子线性影响宽度
        let wide = measure_text("AB\nW12", 5.0, 2.0);
        assert!((wide.width - m.width * 2.0).abs() < 1e-9);
        // 与 text_width 一致
        assert!((m.width - text_width("AB\nW12", 5.0)).abs() < 1e-9);
        // 非法字高 / 宽度因子不 panic
        let bad = measure_text("A", -1.0, 0.0);
        assert_eq!(bad.line_count, 1);
        assert_eq!(bad.width, 0.0);
    }

    #[test]
    fn text_strokes_respect_rotation() {
        let straight = text_strokes("1", Point::origin(), 2.0, 0.0);
        let rotated = text_strokes("1", Point::origin(), 2.0, std::f64::consts::FRAC_PI_2);
        let (sx0, sy0, sx1, sy1) = bbox(&straight);
        let (rx0, ry0, rx1, ry1) = bbox(&rotated);
        // 旋转 90° 后宽度与高度互换
        assert!(((sx1 - sx0) - (ry1 - ry0)).abs() < 1e-9);
        assert!(((sy1 - sy0) - (rx1 - rx0)).abs() < 1e-9);
    }

    // ---------------- 线性标注 ----------------

    #[test]
    fn linear_dimension_measures_and_labels() {
        let e = make_linear(
            Point::new2d(0.0, 0.0),
            Point::new2d(10.0, 0.0),
            Point::new2d(5.0, 4.0),
            2.5,
        )
        .expect("线性标注应构造成功");
        let (ty, m, text, _tp, th, _dp, p1, p2, _p3, ext, cm) = fields(&e);
        assert_eq!(ty, DimensionType::Aligned);
        assert!((m - 10.0).abs() < 1e-9);
        assert_eq!(text, "10");
        assert!((th - 2.5).abs() < 1e-9);
        assert!(p1.distance_to(&Point::new2d(0.0, 0.0)) < 1e-9);
        assert!(p2.distance_to(&Point::new2d(10.0, 0.0)) < 1e-9);
        assert!(ext, "线性标注应带尺寸界线");
        assert!(!cm, "线性标注不应带圆心标记");

        let strokes = decompose(e.geometry());
        assert!(strokes.len() > 2, "线性标注应包含尺寸线、箭头与文字");
        assert!(has_stroke_between(
            &strokes,
            Point::new2d(0.0, 4.0),
            Point::new2d(10.0, 4.0)
        ));
        let (x0, y0, x1, y1) = bbox(&strokes);
        assert!(x0.is_finite() && y0.is_finite() && x1 > x0 && y1 > y0);
    }

    #[test]
    fn linear_dimension_rejects_degenerate_input() {
        assert!(make_linear(Point::origin(), Point::origin(), Point::new2d(1.0, 1.0), 2.5).is_none());
        assert!(make_linear(
            Point::origin(),
            Point::new2d(10.0, 0.0),
            Point::new2d(5.0, 1.0),
            0.0
        )
        .is_none());
    }

    // ---------------- 半径标注 ----------------

    #[test]
    fn radial_dimension_geometry() {
        let center = Point::new2d(50.0, 50.0);
        let radius = 10.0;
        let aim = Point::new2d(60.0, 50.0); // 右侧象限点
        let e = make_radial(center, radius, aim, false, 2.5).expect("半径标注应构造成功");

        let (ty, m, text, text_pos, _th, dp, p1, p2, _p3, ext, cm) = fields(&e);
        assert_eq!(ty, DimensionType::Radius);
        assert!((m - radius).abs() < 1e-9, "半径测量值应为 10");
        assert_eq!(text, "R10");
        assert!(dp.distance_to(&aim) < 1e-9, "定义点应位于圆周上");
        assert!(p1.distance_to(&center) < 1e-9, "def_point_1 应为圆心");
        assert!(p2.distance_to(&aim) < 1e-9, "def_point_2 应为圆周点");
        assert!(!ext, "半径标注无需尺寸界线");
        assert!(cm, "半径标注应带圆心标记");
        assert!(text_pos.x > aim.x, "文字应位于圆周外侧");

        let strokes = decompose(e.geometry());
        // 尺寸线（圆心 → 圆周）+ 箭头 + 圆心标记 2 条 + 文字笔画
        assert!(strokes.len() >= 5, "实际笔画数 {}", strokes.len());
        assert!(has_stroke_between(&strokes, center, aim), "缺少圆心到圆周的尺寸线");
        // 圆心标记为十字
        assert!(has_stroke_between(
            &strokes,
            Point::new2d(center.x - 2.5 * 0.25, center.y),
            Point::new2d(center.x + 2.5 * 0.25, center.y)
        ));
        let (x0, _y0, _x1, y1) = bbox(&strokes);
        assert!(x0 >= center.x - radius - 2.5 - 1e-6, "标注越界: {x0}");
        assert!(y1 <= center.y + radius + 1e-6, "标注越界: {y1}");
    }

    #[test]
    fn radial_dimension_direction_follows_aim() {
        let center = Point::origin();
        let radius = 5.0;
        // 明确朝向 +x、+y、-x、-y 四个方向
        for aim in [
            Point::new2d(5.0, 0.0),
            Point::new2d(0.0, 5.0),
            Point::new2d(-5.0, 0.0),
            Point::new2d(0.0, -5.0),
        ] {
            let e = make_radial(center, radius, aim, false, 2.5).unwrap();
            let (_ty, _m, _t, text_pos, _th, dp, _p1, _p2, _p3, _ext, _cm) = fields(&e);
            assert!(dp.distance_to(&aim) < 1e-9, "定义点未落在指定方向");
            assert!(
                text_pos.distance_to(&center) > radius,
                "文字应始终位于圆周外侧"
            );
            // 文字方向与 aim 方向一致（点积为正）
            let v = text_pos - center;
            let u = aim - center;
            assert!(v.dot(&u) > 0.0, "文字应沿标注方向放置");
        }
    }

    /// 关键回归：圆心与 aim 重合（例如对象捕捉把光标吸附到圆心）时，
    /// 半径/直径方向不可用，但不得 panic、不得产生 NaN，且仍需给出可读标注。
    #[test]
    fn radial_dimension_handles_aim_at_center() {
        let center = Point::new2d(3.0, 7.0);
        let e = make_radial(center, 4.0, center, false, 2.5).expect("应退化为默认方向而不是失败");
        let (_ty, m, text, text_pos, _th, dp, _p1, _p2, _p3, _ext, _cm) = fields(&e);
        assert!((m - 4.0).abs() < 1e-9);
        assert_eq!(text, "R4");
        assert!(dp.distance_to(&center) - 4.0 < 1e-9, "定义点应落在圆周上");
        assert!(text_pos.x.is_finite() && text_pos.y.is_finite());
        for (pts, _) in decompose(e.geometry()) {
            for p in pts {
                assert!(p.x.is_finite() && p.y.is_finite(), "退化输入产生了非法坐标");
            }
        }
    }

    #[test]
    fn radial_dimension_rejects_invalid_input() {
        let c = Point::origin();
        assert!(make_radial(c, 0.0, Point::new2d(1.0, 0.0), false, 2.5).is_none());
        assert!(make_radial(c, -1.0, Point::new2d(1.0, 0.0), false, 2.5).is_none());
        assert!(make_radial(c, 5.0, Point::new2d(5.0, 0.0), false, 0.0).is_none());
    }

    // ---------------- 直径标注 ----------------

    #[test]
    fn diameter_dimension_geometry() {
        let center = Point::new2d(0.0, 0.0);
        let radius = 6.0;
        let aim = Point::new2d(6.0, 0.0);
        let e = make_radial(center, radius, aim, true, 2.5).expect("直径标注应构造成功");

        let (ty, m, text, text_pos, _th, dp, p1, p2, p3, _ext, cm) = fields(&e);
        assert_eq!(ty, DimensionType::Diameter);
        assert!((m - radius * 2.0).abs() < 1e-9, "直径测量值应为 12");
        assert_eq!(text, "Ø12");
        assert!(text.starts_with('Ø'), "直径标注应带 Ø 前缀");
        assert!(dp.distance_to(&aim) < 1e-9);
        assert!(p1.distance_to(&center) < 1e-9);
        assert!(p2.distance_to(&aim) < 1e-9);
        assert!(
            p3.distance_to(&Point::new2d(-radius, 0.0)) < 1e-9,
            "直径标注应记录对侧点"
        );
        assert!(cm, "直径标注应带圆心标记");
        assert!(text_pos.x > aim.x);

        let strokes = decompose(e.geometry());
        // 对侧点 → 圆周点的整条直径线
        assert!(has_stroke_between(
            &strokes,
            Point::new2d(-radius, 0.0),
            Point::new2d(radius, 0.0)
        ));
        // 两端箭头（尖端分别位于两个圆周点上）
        let tips: Vec<Point> = strokes
            .iter()
            .filter(|(pts, closed)| *closed && pts.len() == 3)
            .map(|(pts, _)| pts[0])
            .collect();
        assert!(
            tips.iter().any(|t| t.distance_to(&Point::new2d(radius, 0.0)) < 1e-9),
            "缺少 +x 侧箭头"
        );
        assert!(
            tips.iter().any(|t| t.distance_to(&Point::new2d(-radius, 0.0)) < 1e-9),
            "缺少 -x 侧箭头"
        );
    }

    #[test]
    fn diameter_dimension_text_matches_measurement() {
        for radius in [0.5, 1.0, 2.5, 12.25, 100.0] {
            let e = make_radial(
                Point::origin(),
                radius,
                Point::new2d(radius, 0.0),
                true,
                2.5,
            )
            .unwrap();
            let (_ty, m, text, _tp, _th, _dp, _p1, _p2, _p3, _ext, _cm) = fields(&e);
            assert!((m - radius * 2.0).abs() < 1e-9);
            let value = text.trim_start_matches('Ø');
            let parsed: f64 = value.parse().expect("直径文字应为数值");
            assert!(
                (parsed - radius * 2.0).abs() < 0.01,
                "文字 {text} 与实际直径 {} 不符",
                radius * 2.0
            );
        }
    }

    // ---------------- 角度标注 ----------------

    #[test]
    fn angular_dimension_geometry() {
        let vertex = Point::origin();
        let e = make_angular(
            vertex,
            Point::new2d(10.0, 0.0),
            Point::new2d(0.0, 10.0),
            2.5,
        )
        .expect("角度标注应构造成功");
        let (ty, m, text, _tp, _th, _dp, p1, p2, p3, ext, cm) = fields(&e);
        assert_eq!(ty, DimensionType::Angular);
        assert!((m - 90.0).abs() < 1e-9, "夹角应为 90°，实际 {m}");
        assert_eq!(text, "90°");
        assert!(p1.distance_to(&vertex) < 1e-9, "def_point_1 应为顶点");
        assert!(
            (p2.distance_to(&vertex) - 10.0).abs() < 1e-9,
            "def_point_2 应为起始边上的弧起点"
        );
        assert!(
            (p3.distance_to(&vertex) - 10.0).abs() < 1e-9,
            "def_point_3 应为终止边上的弧终点"
        );
        assert!(ext, "角度标注应带尺寸界线");
        assert!(!cm);

        let strokes = decompose(e.geometry());
        assert!(strokes.len() >= 4, "角度标注应含圆弧、界线、箭头与文字");
        // 圆弧采样点的半径应等于第一条边长
        let (arc, _) = strokes.first().unwrap();
        for p in arc {
            assert!((p.distance_to(&vertex) - 10.0).abs() < 1e-9);
        }
    }

    #[test]
    fn angular_dimension_rejects_degenerate_input() {
        let v = Point::origin();
        assert!(make_angular(v, v, Point::new2d(1.0, 0.0), 2.5).is_none());
        assert!(make_angular(v, Point::new2d(1.0, 0.0), v, 2.5).is_none());
        assert!(make_angular(v, Point::new2d(1.0, 0.0), Point::new2d(1.0, 0.0), 2.5).is_none());
        assert!(make_angular(v, Point::new2d(1.0, 0.0), Point::new2d(0.0, 1.0), 0.0).is_none());
    }

    // ---------------- 分解与集成 ----------------

    #[test]
    fn decompose_ignores_non_dimension_geometry() {
        let other = EntityGeometry::Line(crate::geometry::Line::new(
            Point::origin(),
            Point::new2d(1.0, 1.0),
        ));
        assert!(decompose(&other).is_empty());
    }

    #[test]
    fn decompose_rejects_non_positive_text_height() {
        let e = make_radial(Point::origin(), 5.0, Point::new2d(5.0, 0.0), false, 2.5).unwrap();
        let mut g = e.geometry().clone();
        if let EntityGeometry::Dimension { text_height, .. } = &mut g {
            *text_height = 0.0;
        }
        assert!(decompose(&g).is_empty());
    }

    /// 标注几何应能被通用细分管线渲染 / 导出（tessellation 走 decompose）
    #[test]
    fn dimension_geometry_is_tessellated() {
        use crate::render::tessellation::{document_bbox, geometry_polylines};
        for e in [
            make_linear(
                Point::new2d(0.0, 0.0),
                Point::new2d(10.0, 0.0),
                Point::new2d(5.0, 4.0),
                2.5,
            )
            .unwrap(),
            make_radial(Point::origin(), 5.0, Point::new2d(5.0, 0.0), false, 2.5).unwrap(),
            make_radial(Point::origin(), 5.0, Point::new2d(0.0, 5.0), true, 2.5).unwrap(),
            make_angular(
                Point::origin(),
                Point::new2d(5.0, 0.0),
                Point::new2d(0.0, 5.0),
                2.5,
            )
            .unwrap(),
        ] {
            let polylines = geometry_polylines(e.geometry());
            assert!(!polylines.is_empty(), "标注实体未产生任何折线");

            let mut doc = crate::data_structure::Document::new("t".to_string());
            doc.add_entity(e);
            let (min, max) = document_bbox(&doc).expect("文档包围盒应包含标注");
            assert!(min.x.is_finite() && max.x.is_finite());
            assert!(max.x > min.x || max.y > min.y);
        }
    }

    #[test]
    fn readable_keeps_text_upright() {
        let pi = std::f64::consts::PI;
        // 第一、四象限方向保持原角
        assert!((readable(0.0) - 0.0).abs() < 1e-12);
        assert!((readable(pi / 4.0) - pi / 4.0).abs() < 1e-12);
        // 指向左侧时翻转 180°，保证从左到右可读
        let r = readable(pi);
        assert!((r - 0.0).abs() < 1e-12 || (r - 2.0 * pi).abs() < 1e-12);
    }

    #[test]
    fn number_formatting_trims_trailing_zeros() {
        assert_eq!(fmt_num(10.0), "10");
        assert_eq!(fmt_num(10.5), "10.5");
        assert_eq!(fmt_num(10.25), "10.25");
        assert_eq!(fmt_angle(90.0), "90");
        assert_eq!(fmt_angle(45.5), "45.5");
    }

    fn stroke_bbox(strokes: &[(Vec<Point>, bool)]) -> (f64, f64, f64, f64) {
        let mut b = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (pts, _) in strokes {
            for p in pts {
                b.0 = b.0.min(p.x);
                b.1 = b.1.max(p.x);
                b.2 = b.2.min(p.y);
                b.3 = b.3.max(p.y);
            }
        }
        b
    }

    #[test]
    fn styled_text_alignment_width_italic_underline_and_multiline() {
        let origin = Point::new2d(10.0, 20.0);
        let plain = text_strokes_styled("AB", origin, 10.0, 0.0, 1.0, TextAlignment::Left, false, false);
        let (lx0, lx1, _, _) = stroke_bbox(&plain);
        assert!((lx0 - 10.0).abs() < 1e-9, "左对齐从定位点开始");

        let centered = text_strokes_styled("AB", origin, 10.0, 0.0, 1.0, TextAlignment::Center, false, false);
        let (cx0, _, _, _) = stroke_bbox(&centered);
        // 按步进宽度（A=0.6, B=0.6）居左偏移 -6，而非按墨迹包围盒
        assert!((cx0 - 4.0).abs() < 1e-6, "居中文字起点 = 定位点 - 总宽/2: {cx0}");

        let right = text_strokes_styled("AB", origin, 10.0, 0.0, 1.0, TextAlignment::Right, false, false);
        let (rx0, _, _, _) = stroke_bbox(&right);
        assert!((rx0 - (-2.0)).abs() < 1e-6, "右对齐起点 = 定位点 - 总宽: {rx0}");

        let wide = text_strokes_styled("AB", origin, 10.0, 0.0, 2.0, TextAlignment::Left, false, false);
        let (wx0, wx1, _, _) = stroke_bbox(&wide);
        assert!((wx0 - 10.0).abs() < 1e-9);
        assert!(((wx1 - wx0) - 2.0 * (lx1 - lx0)).abs() < 1e-9, "宽度因子 2 使宽度翻倍");

        // 斜体：上部向右倾斜，最高点 x 增大
        let normal_i = text_strokes_styled("I", origin, 10.0, 0.0, 1.0, TextAlignment::Left, false, false);
        let italic_i = text_strokes_styled("I", origin, 10.0, 0.0, 1.0, TextAlignment::Left, true, false);
        let (_, nx1, ..) = stroke_bbox(&normal_i);
        let (_, ix1, ..) = stroke_bbox(&italic_i);
        assert!(ix1 > nx1 + 1.0, "斜体应向右倾斜: {ix1} vs {nx1}");

        // 下划线：多出一条水平笔画，位于基线下 0.14 字高
        let under = text_strokes_styled("AB", origin, 10.0, 0.0, 1.0, TextAlignment::Left, false, true);
        assert_eq!(under.len(), plain.len() + 1);
        let (line, closed) = under.last().unwrap();
        assert!(!*closed);
        assert_eq!(line.len(), 2);
        assert!((line[0].y - 18.6).abs() < 1e-9 && (line[1].y - 18.6).abs() < 1e-9);
        assert!((line[1].x - line[0].x - text_width("AB", 10.0)).abs() < 1e-6);

        // 换行：第二行基线下降 1.45 倍字高
        let multi = text_strokes_styled("A\nB", origin, 10.0, 0.0, 1.0, TextAlignment::Left, false, false);
        let (_, _, my_min, _) = stroke_bbox(&multi);
        let (_, _, sy_min, _) = stroke_bbox(&plain);
        assert!(my_min >= 20.0 - 14.5 - 1e-9 && (my_min - (20.0 - 14.5)).abs() < 0.5, "第二行应下移 1.45×字高: {my_min} vs single {sy_min}");

        // Middle：水平 + 垂直居中
        let mid = text_strokes_styled("AB", origin, 10.0, 0.0, 1.0, TextAlignment::Middle, false, false);
        let (mx0, _mx1, my0, my1) = stroke_bbox(&mid);
        assert!((mx0 - cx0).abs() < 1e-6, "Middle 水平方向与居中一致");
        assert!(((my0 + my1) / 2.0 - 20.0).abs() < 1e-6, "Middle 垂直方向以定位点为中心");

        // 旋转 90°：文字向上延伸
        let rot = text_strokes_styled("AB", origin, 10.0, std::f64::consts::FRAC_PI_2, 1.0, TextAlignment::Left, false, false);
        let (rx0, rx1, ry0, ry1) = stroke_bbox(&rot);
        assert!(ry1 > 20.0 + 10.0, "旋转后应向上延伸");
        assert!(rx1 - rx0 < 10.1, "旋转 90° 后水平投影约为字高");
        let _ = ry0;
    }

    #[test]
    fn dimension_arrows_have_filled_triangles() {
        let e = make_linear(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0), Point::new2d(50.0, -20.0), 10.0).unwrap();
        let arrows = arrow_fills(e.geometry());
        assert_eq!(arrows.len(), 2);
        for tri in &arrows {
            assert_eq!(tri.len(), 3);
            // 细长箭头：尖端到底边中点 = 字高 10、底宽 = 0.35×字高 = 3.5（底边中点在 = 两底角中点）
            let mid = Point::new2d((tri[1].x + tri[2].x) / 2.0, (tri[1].y + tri[2].y) / 2.0);
            assert!((tri[0].distance_to(&mid) - 10.0).abs() < 1e-9, "箭头长 = 字高");
            assert!((tri[1].distance_to(&tri[2]) - 3.5).abs() < 1e-9, "箭头宽 = 0.35×字高");
        }
        // 两个尖端分别落在尺寸线两端 (0,-20) 与 (100,-20)
        let near_tip = |x: f64| arrows.iter().any(|t| t.iter().any(|p| (p.x - x).abs() < 1e-9 && (p.y + 20.0).abs() < 1e-9));
        assert!(near_tip(0.0) && near_tip(100.0));
        // 底边在尺寸线内侧：左箭头底边 x≈10，右箭头底边 x≈90
        let base_xs: Vec<f64> = arrows.iter().flat_map(|t| t[1..3].iter().map(|p| p.x)).collect();
        assert!(base_xs.iter().any(|x| (*x - 10.0).abs() < 1e-9));
        assert!(base_xs.iter().any(|x| (*x - 90.0).abs() < 1e-9));
    }

    #[test]
    fn outline_fallback_renders_cjk_as_filled_glyph_rings() {
        if !crate::text::outline_font::available() {
            return;
        }
        let fills = text_fills_styled("客A厅", Point::new2d(0.0, 0.0), 10.0, 0.0, 1.0, TextAlignment::Left, false);
        assert_eq!(fills.len(), 2, "两个汉字各产生一个填充，ASCII 'A' 仍走笔画字体");
        for glyph in &fills {
            assert!(!glyph.is_empty());
            for ring in glyph {
                assert!(ring.len() >= 3);
            }
        }
        // "客" 含 口 包围结构 → 至少 2 个轮廓环（外轮廓 + 孔洞）
        assert!(fills[0].len() >= 2, "含包围结构的汉字应有孔洞环");
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for glyph in &fills {
            for ring in glyph {
                for p in ring {
                    min_y = min_y.min(p.y);
                    max_y = max_y.max(p.y);
                }
            }
        }
        assert!(max_y - min_y > 7.0 && max_y - min_y < 12.0, "汉字视觉高度应接近字高: {}", max_y - min_y);
        // 居中：填充 bbox 水平中心在原点
        let centered = text_fills_styled("客", Point::new2d(100.0, 0.0), 10.0, 0.0, 1.0, TextAlignment::Center, false);
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for glyph in &centered {
            for ring in glyph {
                for p in ring {
                    mn = mn.min(p.x);
                    mx = mx.max(p.x);
                }
            }
        }
        assert!(((mn + mx) / 2.0 - 100.0).abs() < 0.05, "居中汉字水平中心应在定位点: {mn}..{mx}");
    }
}
