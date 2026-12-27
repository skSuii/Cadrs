//! 实体细分：把各类实体几何展开为折线集合与填充多边形，并计算文档包围盒。
//! 标注与文字实体分解为图形笔画（含矢量文字），从而被渲染与所有导出路径复用。
//! 输出的点一律为世界坐标（`Point`，使用 x、y 分量），不做视口变换；曲线按固定或自适应段数离散为折线。

use crate::data_structure::{Document, Entity, EntityGeometry};
use crate::dimension::strokes;
use crate::geometry::{Arc, BSpline, Ellipse, NURBS, Point};

// ---------------- 细分 ----------------

/// 把整圆均匀细分为折线点集（世界坐标）。
/// 从角度 0（+x 方向）起逆时针采样，返回 `segments + 1` 个点，首尾两点重合以表示闭合环。
/// - `segments`：分段数，越大越接近真实圆；为 0 时会因除以零得到非数坐标，调用方需传入正数。
pub fn circle_points(center: Point, radius: f64, segments: usize) -> Vec<Point> {
    (0..=segments)
        .map(|i| {
            let a = 2.0 * std::f64::consts::PI * i as f64 / segments as f64;
            Point::new2d(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

/// 圆弧细分为折线点（按弧线方向采样）
/// 返回 `segments + 1` 个点，包含弧的起点与终点；采样方向由 `Arc::is_counter_clockwise` 决定，
/// 角度为弧度。`segments` 常用 `arc_segments` 的建议值，传 0 会得到非数坐标。
pub fn arc_points(arc: &Arc, segments: usize) -> Vec<Point> {
    let span = arc.angle_span();
    let signed = if arc.is_counter_clockwise { span } else { -span };
    (0..=segments)
        .map(|i| {
            arc.point_at_angle(arc.start_angle + signed * i as f64 / segments as f64)
        })
        .collect()
}

/// 圆弧的建议细分段数
/// 按夹角每 0.08 弧度一段估算，并夹在 8~180 之间，兼顾圆滑度与顶点数量。
pub fn arc_segments(arc: &Arc) -> usize {
    ((arc.angle_span() / 0.08).ceil() as usize).clamp(8, 180)
}

/// 把椭圆均匀细分为折线点集（世界坐标）。
/// 参数在 `[0, 1]` 上等分，返回 `segments + 1` 个点，首尾两点重合以表示闭合；旋转角已由椭圆自身应用。
/// - `segments`：分段数；为 0 时只返回参数 0 处的单点。
pub fn ellipse_points(e: &Ellipse, segments: usize) -> Vec<Point> {
    (0..=segments)
        .map(|i| e.point_at_parameter(i as f64 / segments as f64))
        .collect()
}

fn curve_samples(points: &[Point]) -> usize {
    // 采样密度随控制点数增长
    (points.len() * 24).clamp(48, 480)
}

/// 在归一化参数 `[0, 1]` 上均匀采样 B 样条曲线。
/// 返回 `samples + 1` 个点，包含曲线两端；`samples` 为 0 时只返回起点。
/// - `samples`：采样段数，曲线控制点越多所需段数越大，可参考内部 `curve_samples` 的取值策略。
pub fn bspline_points(s: &BSpline, samples: usize) -> Vec<Point> {
    (0..=samples)
        .map(|i| s.point_at(i as f64 / samples as f64))
        .collect()
}

/// 在归一化参数 `[0, 1]` 上均匀采样 NURBS 曲线（含权因子影响）。
/// 返回 `samples + 1` 个点，包含曲线两端；`samples` 为 0 时只返回起点。
/// - `samples`：采样段数，控制点越多所需段数越大，可参考内部 `curve_samples` 的取值策略。
pub fn nurbs_points(n: &NURBS, samples: usize) -> Vec<Point> {
    (0..=samples)
        .map(|i| n.point_at(i as f64 / samples as f64))
        .collect()
}

/// 实体几何展开为折线集合（世界坐标）。返回 (点列, 是否闭合)，不支持的类型返回空。
/// 圆固定 72 段、椭圆固定 96 段，圆弧按 `arc_segments` 自适应，样条按控制点数量取 48~480 段；
/// 标注与文字实体转为图形笔画（文字为矢量笔画），因此也能参与捕捉与导出。
pub fn geometry_polylines(geometry: &EntityGeometry) -> Vec<(Vec<Point>, bool)> {
    match geometry {
        EntityGeometry::Point(p) => vec![(vec![*p], false)],
        EntityGeometry::Line(l) => vec![(vec![l.start, l.end], false)],
        EntityGeometry::Circle(c) => vec![(circle_points(c.center, c.radius, 72), true)],
        EntityGeometry::Arc(a) => vec![(arc_points(a, arc_segments(a)), false)],
        EntityGeometry::Ellipse(e) => vec![(ellipse_points(e, 96), true)],
        EntityGeometry::Polyline(p) => {
            let pts: Vec<Point> = p
                .vertices
                .iter()
                .map(|v| Point::new2d(v.x, v.y))
                .collect();
            let closed = p.is_closed && pts.len() > 2;
            vec![(pts, closed)]
        }
        EntityGeometry::BSpline(s) => {
            let pts = bspline_points(s, curve_samples(s.control_points()));
            vec![(pts, false)]
        }
        EntityGeometry::NURBS(n) => {
            let pts = nurbs_points(n, curve_samples(n.control_points()));
            vec![(pts, false)]
        }
        EntityGeometry::Dimension { .. } => strokes::decompose(geometry),
        EntityGeometry::Text {
            content,
            position,
            height,
            rotation,
            width_factor,
            style,
            ..
        } => strokes::text_strokes_styled(
            content,
            *position,
            *height,
            *rotation,
            *width_factor,
            style.alignment,
            style.italic,
            style.underline,
        ),
        _ => Vec::new(),
    }
}

/// 实体展开为折线集合（世界坐标）。返回 (点列, 是否闭合)，不支持的类型返回空。
/// 标注与文字实体分解为图形笔画（含矢量文字），从而被渲染与所有导出路径复用。
/// 等价于对 `entity.geometry()` 调用 `geometry_polylines`，不修改实体本身。
pub fn entity_polylines(entity: &Entity) -> Vec<(Vec<Point>, bool)> {
    geometry_polylines(entity.geometry())
}

/// 实体几何的填充多边形（世界坐标）与 RGB 颜色。支持 Solid 与实心 Hatch。
/// 多边形顶点按边界顺序给出，不带重复的闭合点；点列少于 3 个点或 Hatch 未设置实心填充时返回空向量。
pub fn geometry_fills(geometry: &EntityGeometry) -> Vec<(Vec<Point>, (u8, u8, u8))> {
    match geometry {
        EntityGeometry::Solid { points, color } => {
            let pts: Vec<Point> = points.to_vec();
            if pts.len() >= 3 {
                vec![(pts, *color)]
            } else {
                Vec::new()
            }
        }
        EntityGeometry::Hatch {
            solid_fill,
            fill_color,
            boundary_paths,
            ..
        } => {
            if !*solid_fill {
                return Vec::new();
            }
            boundary_paths
                .iter()
                .filter(|bp| bp.is_polyline && !matches!(bp.boundary_type, crate::data_structure::BoundaryType::Hole))
                .filter_map(|bp| {
                    let pts: Vec<Point> = bp.edges.iter().map(|e| e.start_point).collect();
                    (pts.len() >= 3).then_some((pts, *fill_color))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// 实体填充多边形（世界坐标）与 RGB 颜色。支持 Solid 与实心 Hatch。
/// 等价于对 `entity.geometry()` 调用 `geometry_fills`，不做任何缓存或状态修改。
pub fn entity_fills(entity: &Entity) -> Vec<(Vec<Point>, (u8, u8, u8))> {
    geometry_fills(entity.geometry())
}

// ---------------- 多环填充（实心填充 / 文字轮廓 / 标注箭头） ----------------

/// 实体几何的多环填充形状（世界坐标）：`(rings, color_override)`。
/// `rings[0]` 为外轮廓，其余环为孔洞或附加轮廓（例如字形内轮廓），统一按偶奇规则填充；
/// `color_override` 为 `None` 时由调用方用实体墨色着色。
///
/// 支持：Solid、实心 Hatch（自带颜色）、Text 中系统字体轮廓渲染的字符（中文等，
/// 用墨色）、Dimension 的实心箭头（用墨色）。
pub fn geometry_fill_rings(geometry: &EntityGeometry) -> Vec<(Vec<Vec<Point>>, Option<(u8, u8, u8)>)> {
    match geometry {
        EntityGeometry::Solid { points, color } => {
            if points.len() >= 3 {
                vec![(vec![points.to_vec()], Some(*color))]
            } else {
                Vec::new()
            }
        }
        EntityGeometry::Hatch { solid_fill, fill_color, boundary_paths, .. } => {
            if !*solid_fill {
                return Vec::new();
            }
            // 实心填充把所有边界环（外边界 + 孔洞）合并为一个多环形状，按偶奇规则渲染，
            // 这样 `holes` 能在实心填充中真正挖空。
            let rings: Vec<Vec<Point>> = boundary_paths
                .iter()
                .filter(|bp| bp.is_polyline)
                .map(|bp| bp.edges.iter().map(|e| e.start_point).collect::<Vec<_>>())
                .filter(|r| r.len() >= 3)
                .collect();
            if rings.is_empty() {
                Vec::new()
            } else {
                vec![(rings, Some(*fill_color))]
            }
        }
        EntityGeometry::Text { content, position, height, rotation, width_factor, style, .. } => {
            if !(*height > 0.0) {
                return Vec::new();
            }
            strokes::text_fills_styled(
                content,
                *position,
                *height,
                *rotation,
                *width_factor,
                style.alignment,
                style.italic,
            )
            .into_iter()
            .map(|rings| (rings, None))
            .collect()
        }
        EntityGeometry::Dimension { .. } => {
            let mut out: Vec<(Vec<Vec<Point>>, Option<(u8, u8, u8)>)> = strokes::arrow_fills(geometry)
                .into_iter()
                .map(|tri| (vec![tri], None))
                .collect();
            out.extend(strokes::dimension_text_fills(geometry).into_iter().map(|rings| (rings, None)));
            out
        }
        _ => Vec::new(),
    }
}

// ---------------- 图案填充（非实心 Hatch） ----------------

/// 把一族等距平行线裁剪到边界环集合内（偶奇规则，天然支持孔洞）。
/// `angle_rad` 为线方向角（弧度），`spacing` 为世界单位间距，`budget` 为剩余线段数预算。
fn clip_pattern_family(rings: &[Vec<Point>], angle_rad: f64, spacing: f64, budget: &mut usize) -> Vec<(Vec<Point>, bool)> {
    let (s, c) = angle_rad.sin_cos();
    let d = [c, s];
    let n = [-s, c];
    // 逐环预计算：法向投影区间 [cmin,cmax] 与每条非水平边在 (c,t) 坐标系下的端点。
    // 扫描线只访问跨越该线的环，避免对成百上千个孔环做全量边相交测试。
    struct RingPre {
        cmin: f64,
        cmax: f64,
        edges: Vec<(f64, f64, f64, f64)>,
    }
    let mut pre: Vec<RingPre> = Vec::with_capacity(rings.len());
    let mut cmin = f64::INFINITY;
    let mut cmax = f64::NEG_INFINITY;
    for ring in rings {
        let nr = ring.len();
        if nr < 3 {
            continue;
        }
        let mut cs: Vec<f64> = Vec::with_capacity(nr);
        let mut ts: Vec<f64> = Vec::with_capacity(nr);
        let mut rmin = f64::INFINITY;
        let mut rmax = f64::NEG_INFINITY;
        for p in ring {
            let cv = p.x * n[0] + p.y * n[1];
            let tv = p.x * d[0] + p.y * d[1];
            rmin = rmin.min(cv);
            rmax = rmax.max(cv);
            cs.push(cv);
            ts.push(tv);
        }
        let mut edges = Vec::with_capacity(nr);
        for i in 0..nr {
            let j = (i + 1) % nr;
            let (c1, c2) = (cs[i], cs[j]);
            if c1 == c2 {
                continue;
            }
            edges.push((c1, c2, ts[i], ts[j]));
        }
        cmin = cmin.min(rmin);
        cmax = cmax.max(rmax);
        pre.push(RingPre { cmin: rmin, cmax: rmax, edges });
    }
    if !cmin.is_finite() || !cmax.is_finite() {
        return Vec::new();
    }
    let span = cmax - cmin;
    if span <= 1e-12 {
        return Vec::new();
    }
    // 间距过小（图案过密）时自动放大到每族最多 3000 条线，避免拖垮渲染
    let spacing = spacing.max(span / 3000.0);
    let k0 = (cmin / spacing).floor() as i64;
    let k1 = (cmax / spacing).ceil() as i64;
    let mut out = Vec::new();
    for k in k0..=k1 {
        if *budget == 0 {
            break;
        }
        let cv = k as f64 * spacing;
        let mut ts: Vec<f64> = Vec::new();
        for rp in &pre {
            if cv < rp.cmin || cv > rp.cmax {
                continue;
            }
            for &(c1, c2, t1, t2) in &rp.edges {
                if (c1 <= cv && c2 > cv) || (c2 <= cv && c1 > cv) {
                    let f = (cv - c1) / (c2 - c1);
                    ts.push(t1 + f * (t2 - t1));
                }
            }
        }
        ts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut i = 0;
        while i + 1 < ts.len() {
            if ts[i + 1] - ts[i] > 1e-9 && *budget > 0 {
                let p1 = Point::new2d(d[0] * ts[i] + n[0] * cv, d[1] * ts[i] + n[1] * cv);
                let p2 = Point::new2d(d[0] * ts[i + 1] + n[0] * cv, d[1] * ts[i + 1] + n[1] * cv);
                out.push((vec![p1, p2], false));
                *budget -= 1;
            }
            i += 2;
        }
    }
    out
}

/// 非实心图案填充（Hatch）的图案线（世界坐标线段折线）。
///
/// 图案名从 [`crate::hatch::hatch::PatternLibrary`] 查找（ANSI31/ANSI32/ANSI37/GRID/CROSS/
/// ISO01… 等）；另接受别名 `LINE`/`HORIZONTAL`（水平线）与 `VERTICAL`（竖线）。未知图案名
/// 回退为 45° 等距斜线。线的间距乘以实体的 `pattern_scale`，方向叠加 `pattern_angle`。
/// 边界路径按偶奇规则裁剪（支持多环/孔洞）；实心填充返回空。
pub fn geometry_hatch_patterns(geometry: &EntityGeometry) -> Vec<(Vec<Point>, bool)> {
    let EntityGeometry::Hatch { pattern_name, pattern_scale, pattern_angle, solid_fill, boundary_paths, .. } = geometry else {
        return Vec::new();
    };
    if *solid_fill {
        return Vec::new();
    }
    let rings: Vec<Vec<Point>> = boundary_paths
        .iter()
        .filter(|bp| bp.is_polyline)
        .map(|bp| bp.edges.iter().map(|e| e.start_point).collect::<Vec<_>>())
        .filter(|r| r.len() >= 3)
        .collect();
    if rings.is_empty() {
        return Vec::new();
    }
    let scale = if pattern_scale.is_finite() && *pattern_scale > 0.0 { *pattern_scale } else { 1.0 };
    let base_rot = if pattern_angle.is_finite() { pattern_angle.to_degrees() } else { 0.0 };
    let key = pattern_name.trim().to_ascii_uppercase();
    let lib = crate::hatch::hatch::PatternLibrary;
    let mut families: Vec<(f64, f64)> = Vec::new();
    match key.as_str() {
        "LINE" | "HORIZONTAL" | "HORIZ" => families.push((0.0, 3.0 * scale)),
        "VERTICAL" | "VERT" => families.push((90.0, 3.0 * scale)),
        _ => {
            if let Some(pat) = lib.get_pattern(&key) {
                for line in &pat.lines {
                    families.push((line.angle, line.spacing.max(1e-6) * scale));
                }
                if pat.double && pat.lines.len() == 1 {
                    for line in &pat.lines {
                        families.push((line.angle + 90.0, line.spacing.max(1e-6) * scale));
                    }
                }
            }
        }
    }
    if families.is_empty() {
        // 未知图案：45° 斜线（同 ANSI31 的基本效果）
        families.push((45.0, 3.0 * scale));
    }
    let mut budget = 20000usize;
    let mut out = Vec::new();
    for (angle_deg, spacing) in families {
        let angle = (angle_deg + base_rot).to_radians();
        out.extend(clip_pattern_family(&rings, angle, spacing, &mut budget));
        if budget == 0 {
            break;
        }
    }
    out
}

// ---------------- 包围盒 ----------------

/// 单个实体的世界坐标包围盒：遍历它的折线点与填充多边形顶点，逐点累积最小/最大值。
fn entity_bbox_in(doc: &Document, entity: &Entity) -> Option<(Point, Point)> {
    let mut result: Option<(Point, Point)> = None;
    let mut acc = |pts: Vec<Point>| {
        for p in pts {
            result = Some(match result {
                None => (p, p),
                Some((min, max)) => (
                    Point::new2d(min.x.min(p.x), min.y.min(p.y)),
                    Point::new2d(max.x.max(p.x), max.y.max(p.y)),
                ),
            });
        }
    };
    for (pts, _) in entity_polylines_in(doc, entity) {
        acc(pts);
    }
    for (pts, _) in entity_fills_in(doc, entity) {
        acc(pts);
    }
    result
}

/// 合并两个包围盒（最小/最大语义与逐点累积一致）。
fn merge_bbox(a: Option<(Point, Point)>, b: Option<(Point, Point)>) -> Option<(Point, Point)> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some((a0, a1)), Some((b0, b1))) => Some((
            Point::new2d(a0.x.min(b0.x), a0.y.min(b0.y)),
            Point::new2d(a1.x.max(b1.x), a1.y.max(b1.y)),
        )),
    }
}

/// 全文档包围盒（支持所有可细分实体）
/// 遍历文档全部实体的折线点与填充多边形顶点，逐点累积最小/最大值。
/// 实体较多时按连续分块并行计算各块包围盒再合并（结果与单线程完全一致）。
/// 返回 `(最小角点, 最大角点)`，均为世界坐标；文档为空或所有实体都不可细分时返回 `None`。
pub fn document_bbox(doc: &Document) -> Option<(Point, Point)> {
    let entities: Vec<&Entity> = doc.entities().values().collect();
    let threads = crate::performance::parallel::num_threads();
    if entities.len() < 64 || threads <= 1 {
        let mut result = None;
        for e in entities {
            result = merge_bbox(result, entity_bbox_in(doc, e));
        }
        return result;
    }
    let chunk = entities.len().div_ceil(threads * 4).max(8);
    let batcher = crate::performance::parallel::ParallelBatcher::new(chunk).with_threads(threads);
    let parts = batcher.process_batches(&entities, |chunk| {
        let mut result = None;
        for e in chunk {
            result = merge_bbox(result, entity_bbox_in(doc, e));
        }
        result
    });
    parts.into_iter().fold(None, merge_bbox)
}

// ---------------- 块参照展开 ----------------

/// 块参照的最大嵌套展开深度，防止循环引用导致无限递归。
pub const MAX_BLOCK_DEPTH: usize = 8;

/// 按块名在文档中查找块定义。
pub fn find_block<'a>(doc: &'a Document, name: &str) -> Option<&'a crate::data_structure::Block> {
    doc.blocks().values().find(|b| b.name() == name)
}

/// 块参照实例的变换参数（`position` 为实例插入点）。
#[derive(Clone, Copy)]
struct BlockRefXform<'a> {
    block_name: &'a str,
    position: Point,
    scale_x: f64,
    scale_y: f64,
    rotation: f64,
    column_count: u32,
    row_count: u32,
    column_spacing: f64,
    row_spacing: f64,
}

impl<'a> BlockRefXform<'a> {
    fn from_geometry(g: &'a EntityGeometry) -> Option<Self> {
        match g {
            EntityGeometry::BlockRef {
                block_name,
                position,
                scale_x,
                scale_y,
                rotation,
                column_count,
                row_count,
                column_spacing,
                row_spacing,
                ..
            } => Some(Self {
                block_name,
                position: *position,
                scale_x: *scale_x,
                scale_y: *scale_y,
                rotation: *rotation,
                column_count: *column_count,
                row_count: *row_count,
                column_spacing: *column_spacing,
                row_spacing: *row_spacing,
            }),
            _ => None,
        }
    }

    /// 第 `(col, row)` 个实例的插入点（阵列偏移直接叠加）。
    fn instance_position(&self, col: u32, row: u32) -> Point {
        Point::new2d(self.position.x + col as f64 * self.column_spacing, self.position.y + row as f64 * self.row_spacing)
    }
}

/// 块内点（相对块基点）→ 世界坐标：先缩放、再旋转、最后平移到插入点。
fn block_point_tf(origin: Point, x: &BlockRefXform, pos: Point, p: Point) -> Point {
    let (s, c) = x.rotation.sin_cos();
    let lx = (p.x - origin.x) * x.scale_x;
    let ly = (p.y - origin.y) * x.scale_y;
    Point::new2d(pos.x + lx * c - ly * s, pos.y + lx * s + ly * c)
}

fn expand_block_polylines(doc: &Document, x: &BlockRefXform, pos: Point, depth: usize) -> Vec<(Vec<Point>, bool)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    let Some(block) = find_block(doc, x.block_name) else { return Vec::new() };
    let origin = block.origin();
    let mut out = Vec::new();
    for e in block.get_entities() {
        for (pts, closed) in entity_polylines_inner(doc, e, depth + 1) {
            out.push((pts.into_iter().map(|p| block_point_tf(origin, x, pos, p)).collect(), closed));
        }
    }
    out
}

fn expand_block_fills(doc: &Document, x: &BlockRefXform, pos: Point, depth: usize) -> Vec<(Vec<Point>, (u8, u8, u8))> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    let Some(block) = find_block(doc, x.block_name) else { return Vec::new() };
    let origin = block.origin();
    let mut out = Vec::new();
    for e in block.get_entities() {
        for (pts, color) in entity_fills_inner(doc, e, depth + 1) {
            out.push((pts.into_iter().map(|p| block_point_tf(origin, x, pos, p)).collect(), color));
        }
    }
    out
}

fn entity_polylines_inner(doc: &Document, entity: &Entity, depth: usize) -> Vec<(Vec<Point>, bool)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    if let Some(x) = BlockRefXform::from_geometry(entity.geometry()) {
        let mut out = Vec::new();
        let cols = x.column_count.max(1);
        let rows = x.row_count.max(1);
        for ci in 0..cols {
            for ri in 0..rows {
                out.extend(expand_block_polylines(doc, &x, x.instance_position(ci, ri), depth));
            }
        }
        return out;
    }
    geometry_polylines(entity.geometry())
}

fn entity_fills_inner(doc: &Document, entity: &Entity, depth: usize) -> Vec<(Vec<Point>, (u8, u8, u8))> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    if let Some(x) = BlockRefXform::from_geometry(entity.geometry()) {
        let mut out = Vec::new();
        let cols = x.column_count.max(1);
        let rows = x.row_count.max(1);
        for ci in 0..cols {
            for ri in 0..rows {
                out.extend(expand_block_fills(doc, &x, x.instance_position(ci, ri), depth));
            }
        }
        return out;
    }
    geometry_fills(entity.geometry())
}

/// 实体折线（世界坐标）并展开块参照：对 `BlockRef` 按块的插入基点、缩放、旋转与阵列参数
/// 变换块内实体的细分结果（嵌套最多 [`MAX_BLOCK_DEPTH`] 层）；其余实体等价于 [`entity_polylines`]。
pub fn entity_polylines_in(doc: &Document, entity: &Entity) -> Vec<(Vec<Point>, bool)> {
    entity_polylines_inner(doc, entity, 0)
}

/// 实体填充多边形（世界坐标）并展开块参照，语义同 [`entity_polylines_in`]。
pub fn entity_fills_in(doc: &Document, entity: &Entity) -> Vec<(Vec<Point>, (u8, u8, u8))> {
    entity_fills_inner(doc, entity, 0)
}

fn transform_rings(rings: Vec<Vec<Point>>, origin: Point, x: &BlockRefXform, pos: Point) -> Vec<Vec<Point>> {
    rings
        .into_iter()
        .map(|ring| ring.into_iter().map(|p| block_point_tf(origin, x, pos, p)).collect())
        .collect()
}

fn expand_block_fill_rings(
    doc: &Document,
    x: &BlockRefXform,
    pos: Point,
    depth: usize,
) -> Vec<(Vec<Vec<Point>>, Option<(u8, u8, u8)>)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    let Some(block) = find_block(doc, x.block_name) else { return Vec::new() };
    let origin = block.origin();
    let mut out = Vec::new();
    for e in block.get_entities() {
        for (rings, color) in entity_fill_rings_inner(doc, e, depth + 1) {
            out.push((transform_rings(rings, origin, x, pos), color));
        }
    }
    out
}

fn entity_fill_rings_inner(doc: &Document, entity: &Entity, depth: usize) -> Vec<(Vec<Vec<Point>>, Option<(u8, u8, u8)>)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    if let Some(x) = BlockRefXform::from_geometry(entity.geometry()) {
        let mut out = Vec::new();
        let cols = x.column_count.max(1);
        let rows = x.row_count.max(1);
        for ci in 0..cols {
            for ri in 0..rows {
                out.extend(expand_block_fill_rings(doc, &x, x.instance_position(ci, ri), depth));
            }
        }
        return out;
    }
    geometry_fill_rings(entity.geometry())
}

/// 实体多环填充（世界坐标）并展开块参照：除 Solid / 实心 Hatch 外，还包含 Text 的系统字体
/// 轮廓（中文等非笔画字符）与 Dimension 的实心箭头。语义同 [`entity_polylines_in`]。
pub fn entity_fill_rings_in(doc: &Document, entity: &Entity) -> Vec<(Vec<Vec<Point>>, Option<(u8, u8, u8)>)> {
    entity_fill_rings_inner(doc, entity, 0)
}

fn expand_block_hatch_patterns(
    doc: &Document,
    x: &BlockRefXform,
    pos: Point,
    depth: usize,
) -> Vec<(Vec<Point>, bool)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    let Some(block) = find_block(doc, x.block_name) else { return Vec::new() };
    let origin = block.origin();
    let mut out = Vec::new();
    for e in block.get_entities() {
        for (pts, closed) in entity_hatch_patterns_inner(doc, e, depth + 1) {
            out.push((pts.into_iter().map(|p| block_point_tf(origin, x, pos, p)).collect(), closed));
        }
    }
    out
}

fn entity_hatch_patterns_inner(doc: &Document, entity: &Entity, depth: usize) -> Vec<(Vec<Point>, bool)> {
    if depth >= MAX_BLOCK_DEPTH {
        return Vec::new();
    }
    if let Some(x) = BlockRefXform::from_geometry(entity.geometry()) {
        let mut out = Vec::new();
        let cols = x.column_count.max(1);
        let rows = x.row_count.max(1);
        for ci in 0..cols {
            for ri in 0..rows {
                out.extend(expand_block_hatch_patterns(doc, &x, x.instance_position(ci, ri), depth));
            }
        }
        return out;
    }
    geometry_hatch_patterns(entity.geometry())
}

/// 实体的非实心图案填充线（世界坐标）并展开块参照：返回裁剪到边界内的图案线段折线。
/// 对非 Hatch 或实心 Hatch 返回空。
pub fn entity_hatch_patterns_in(doc: &Document, entity: &Entity) -> Vec<(Vec<Point>, bool)> {
    entity_hatch_patterns_inner(doc, entity, 0)
}

