//! 交互层：屏幕坐标下的拾取、框选与对象捕捉，供应用与 CLI `query pick/snap` 共用。
//!
//! 所有入口坐标均为屏幕像素（左上角原点、y 向下），结果中的点为世界坐标：
//! - [`pick`]：点选，返回距离光标最近且在容差内的实体；
//! - [`pick_box`]：框选，支持窗口（完全包含）与交叉（接触即选）两种模式；
//! - [`snap`]：对象捕捉，返回光标捕捉半径内最近的特征点（复用 [`crate::snap`] 模块）。
//!
//! 隐藏与冻结图层上的实体不参与拾取与捕捉；锁定图层上的实体可拾取（与常见 CAD 交互习惯一致）。

use crate::data_structure::{Document, Entity, EntityGeometry, ObjectId};
use crate::geometry::Point;
use crate::render::frame::MarkerKind;
use crate::render::tessellation::{entity_fills_in, entity_polylines_in};
use crate::render::viewport::Viewport;
use crate::snap::{intersection_candidates, snap_candidates, SnapType};

/// 点选/框选命中结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// 命中的实体 id。
    pub entity: ObjectId,
    /// 命中点在屏幕上的最近位置对应的世界坐标（框选时取实体采样点的中点）。
    pub point_world: Point,
    /// 命中点到光标的屏幕距离（像素）；框选固定为 `0.0`。
    pub dist_px: f64,
}

/// 框选模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxMode {
    /// 窗口选择：实体的全部采样点都在选择框内才选中。
    Window,
    /// 交叉选择：实体有采样点落在框内，或有线段穿过选择框即选中。
    Crossing,
}

/// 判断点是否可参与交互：图层不存在（视为默认图层）或图层可见时返回 true。
fn is_pickable(doc: &Document, entity: &Entity) -> bool {
    match doc.get_layer(&entity.layer_id) {
        Some(layer) => layer.is_visible(),
        None => true,
    }
}

/// 实体参与几何判断的屏幕空间点列（折线 + 填充边界）。
fn entity_screen_paths(doc: &Document, entity: &Entity, vp: &Viewport) -> Vec<(Vec<(f64, f64)>, bool)> {
    let mut out = Vec::new();
    for (pts, closed) in entity_polylines_in(doc, entity) {
        if pts.is_empty() {
            continue;
        }
        let sp: Vec<(f64, f64)> = pts.iter().map(|p| vp.world_to_screen(p.x, p.y)).collect();
        out.push((sp, closed));
    }
    for (pts, _) in entity_fills_in(doc, entity) {
        if pts.len() >= 3 {
            let sp: Vec<(f64, f64)> = pts.iter().map(|p| vp.world_to_screen(p.x, p.y)).collect();
            out.push((sp, true));
        }
    }
    out
}

/// 点到线段 `(a, b)` 的最近点与距离（屏幕坐标）。
fn closest_on_segment(px: f64, py: f64, a: (f64, f64), b: (f64, f64)) -> (f64, f64, f64) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq <= f64::EPSILON {
        0.0
    } else {
        (((px - a.0) * dx + (py - a.1) * dy) / len_sq).clamp(0.0, 1.0)
    };
    let cx = a.0 + t * dx;
    let cy = a.1 + t * dy;
    (cx, cy, ((px - cx).powi(2) + (py - cy).powi(2)).sqrt())
}

/// 点选：返回屏幕点 `(sx, sy)` 在容差 `tol_px`（像素）内最近的实体。
///
/// 以实体的细分折线（含文字笔画、标注、填充边界）做屏幕空间距离判定；多个实体距离相同时
/// 取 id 字符串序较小者，保证结果确定。隐藏/冻结图层跳过。容差内没有实体时返回 `None`。
pub fn pick(doc: &Document, viewport: &Viewport, sx: f64, sy: f64, tol_px: f64) -> Option<Hit> {
    let tol = tol_px.max(0.0);
    let mut items: Vec<&Entity> = doc.entities().values().collect();
    items.sort_by_key(|e| e.id.to_string());
    let mut best: Option<(f64, ObjectId, f64, f64)> = None;
    for ent in items {
        if !is_pickable(doc, ent) {
            continue;
        }
        for (pts, closed) in entity_screen_paths(doc, ent, viewport) {
            if pts.len() == 1 {
                let d = ((sx - pts[0].0).powi(2) + (sy - pts[0].1).powi(2)).sqrt();
                if d <= tol && best.as_ref().is_none_or(|b| d < b.0 - 1e-12) {
                    best = Some((d, ent.id.clone(), pts[0].0, pts[0].1));
                }
                continue;
            }
            let seg_count = if closed && pts.len() > 2 { pts.len() } else { pts.len() - 1 };
            for i in 0..seg_count {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                let (cx, cy, d) = closest_on_segment(sx, sy, a, b);
                if d <= tol && best.as_ref().is_none_or(|b| d < b.0 - 1e-12) {
                    best = Some((d, ent.id.clone(), cx, cy));
                }
            }
        }
    }
    best.map(|(d, entity, cx, cy)| {
        let (wx, wy) = viewport.screen_to_world(cx, cy);
        Hit { entity, point_world: Point::new2d(wx, wy), dist_px: d }
    })
}

/// 线段是否与轴对齐矩形相交（Liang–Barsky 裁剪，边界算相交）。
fn segment_intersects_rect(a: (f64, f64), b: (f64, f64), min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> bool {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let p = [-dx, dx, -dy, dy];
    let q = [a.0 - min_x, max_x - a.0, a.1 - min_y, max_y - a.1];
    for i in 0..4 {
        if p[i].abs() < 1e-12 {
            if q[i] < 0.0 {
                return false;
            }
        } else {
            let r = q[i] / p[i];
            if p[i] < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    t0 <= t1
}

/// 框选：返回与屏幕矩形 `(sx1, sy1)-(sx2, sy2)` 匹配的实体（按 id 排序）。
///
/// - [`BoxMode::Window`]：实体的全部采样点都落在框内才选中；
/// - [`BoxMode::Crossing`]：有采样点在框内，或有线段与框相交即选中。
///
/// 框边界上的点视为在框内；隐藏/冻结图层跳过。命中结果的 `point_world` 为实体采样点的
/// 屏幕中点对应的世界坐标，`dist_px` 为 `0.0`。
pub fn pick_box(doc: &Document, viewport: &Viewport, sx1: f64, sy1: f64, sx2: f64, sy2: f64, mode: BoxMode) -> Vec<Hit> {
    let (min_x, max_x) = if sx1 <= sx2 { (sx1, sx2) } else { (sx2, sx1) };
    let (min_y, max_y) = if sy1 <= sy2 { (sy1, sy2) } else { (sy2, sy1) };
    let eps = 1e-9;
    let inside = |p: (f64, f64)| p.0 >= min_x - eps && p.0 <= max_x + eps && p.1 >= min_y - eps && p.1 <= max_y + eps;

    let mut hits: Vec<Hit> = Vec::new();
    let mut items: Vec<&Entity> = doc.entities().values().collect();
    items.sort_by_key(|e| e.id.to_string());
    for ent in items {
        if !is_pickable(doc, ent) {
            continue;
        }
        let paths = entity_screen_paths(doc, ent, viewport);
        if paths.is_empty() {
            continue;
        }
        let mut all_pts: Vec<(f64, f64)> = Vec::new();
        let has_any_inside = paths.iter().any(|(pts, _)| pts.iter().any(|p| inside(*p)));
        if has_any_inside && mode == BoxMode::Crossing {
            for (pts, _) in &paths {
                all_pts.extend_from_slice(pts);
            }
            if let Some(h) = make_box_hit(ent, &all_pts, viewport) {
                hits.push(h);
            }
            continue;
        }
        if mode == BoxMode::Window {
            let all_inside = paths.iter().all(|(pts, _)| pts.iter().all(|p| inside(*p)));
            if all_inside {
                for (pts, _) in &paths {
                    all_pts.extend_from_slice(pts);
                }
                if let Some(h) = make_box_hit(ent, &all_pts, viewport) {
                    hits.push(h);
                }
            }
            continue;
        }
        // Crossing：采样点都不在框内时，检查线段是否穿过框
        let mut crossed = false;
        'outer: for (pts, closed) in &paths {
            if pts.len() == 1 {
                continue;
            }
            let seg_count = if *closed && pts.len() > 2 { pts.len() } else { pts.len() - 1 };
            for i in 0..seg_count {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if segment_intersects_rect(a, b, min_x, min_y, max_x, max_y) {
                    crossed = true;
                    break 'outer;
                }
            }
        }
        if crossed {
            for (pts, _) in &paths {
                all_pts.extend_from_slice(pts);
            }
            if let Some(h) = make_box_hit(ent, &all_pts, viewport) {
                hits.push(h);
            }
        }
    }
    hits
}

fn make_box_hit(ent: &Entity, pts: &[(f64, f64)], viewport: &Viewport) -> Option<Hit> {
    if pts.is_empty() {
        return None;
    }
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for p in pts {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let (wx, wy) = viewport.screen_to_world((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    Some(Hit { entity: ent.id.clone(), point_world: Point::new2d(wx, wy), dist_px: 0.0 })
}

// ---------------- 对象捕捉 ----------------

/// 对象捕捉配置。
#[derive(Debug, Clone, PartialEq)]
#[derive(Default)]
pub struct SnapConfig {
    /// 启用的捕捉类型；`None` 表示全部类型。
    pub modes: Option<Vec<SnapType>>,
    /// 是否额外求实体交点作为 [`SnapType::Intersection`] 候选（实体较多时开销上升）。
    pub include_intersections: bool,
    /// 是否额外提供最近点 [`SnapType::Nearest`] 候选（沿实体几何投影）。
    pub include_nearest: bool,
}


impl SnapConfig {
    /// 全部特征点捕捉类型（端点、中点、圆心、象限点、节点等；不含最近点投影与两两求交）。
    /// 最近点需要显式通过 [`SnapConfig::only`] 包含 `SnapType::Nearest` 才会启用——
    /// 它是连续投影，若与特征点同时启用会在很多位置「赢过」真正的特征点。
    pub fn all() -> Self {
        Self::default()
    }

    /// 只启用指定捕捉类型（最近点投影随类型集合决定：包含 `Nearest` 才会启用）。
    pub fn only(modes: Vec<SnapType>) -> Self {
        let include_nearest = modes.contains(&SnapType::Nearest);
        Self { modes: Some(modes), include_intersections: false, include_nearest }
    }

    /// 打开/关闭实体交点候选。
    pub fn with_intersections(mut self, on: bool) -> Self {
        self.include_intersections = on;
        self
    }

    fn allows(&self, t: SnapType) -> bool {
        match &self.modes {
            None => true,
            Some(list) => list.contains(&t),
        }
    }
}

/// 捕捉命中结果。
#[derive(Debug, Clone, PartialEq)]
pub struct SnapHit {
    /// 捕捉到的特征点（世界坐标）。
    pub point_world: Point,
    /// 捕捉类型。
    pub snap_type: SnapType,
    /// 特征点所属实体（交点取第一个实体）。
    pub entity: Option<ObjectId>,
    /// 光标到特征点的屏幕距离（像素）。
    pub dist_px: f64,
}

/// 捕捉类型 → 显示列表标记形状的映射（供应用在 [`crate::render::frame`] 中显示捕捉符号）。
pub fn marker_kind_for_snap(t: SnapType) -> MarkerKind {
    match t {
        SnapType::EndPoint => MarkerKind::SnapEndpoint,
        SnapType::MidPoint => MarkerKind::SnapMidpoint,
        SnapType::Center => MarkerKind::SnapCenter,
        SnapType::Node => MarkerKind::SnapNode,
        SnapType::Quadrant => MarkerKind::SnapQuadrant,
        SnapType::Intersection => MarkerKind::SnapIntersection,
        SnapType::Perpendicular => MarkerKind::SnapPerpendicular,
        SnapType::Tangent => MarkerKind::SnapTangent,
        SnapType::Nearest => MarkerKind::SnapNearest,
        SnapType::Extension => MarkerKind::SnapExtension,
        SnapType::Parallel | SnapType::Horizontal | SnapType::Vertical | SnapType::None => MarkerKind::SnapNode,
    }
}

fn snap_priority(t: SnapType) -> u8 {
    match t {
        SnapType::EndPoint => 0,
        SnapType::MidPoint => 1,
        SnapType::Center => 2,
        SnapType::Intersection => 3,
        SnapType::Quadrant => 4,
        SnapType::Node => 5,
        SnapType::Tangent => 6,
        SnapType::Perpendicular => 7,
        SnapType::Extension => 8,
        SnapType::Nearest => 9,
        SnapType::Parallel => 10,
        SnapType::Horizontal => 11,
        SnapType::Vertical => 12,
        SnapType::None => 13,
    }
}

/// 对象捕捉：在屏幕点 `(sx, sy)` 的 `radius_px` 像素范围内寻找最近的特征点。
///
/// 候选项包括实体特征点（[`snap_candidates`]：端点、中点、圆心、圆弧端点等）、圆弧/圆/椭圆的
/// 象限点、可选的实体两两交点（`include_intersections`）与沿几何投影的最近点（`include_nearest`）。
/// 先按 `cfg.modes` 过滤，再取屏幕距离最小者；距离几乎相同时按类型优先级（端点 > 中点 > 圆心 >
/// 交点 > 象限点 > …）决胜。隐藏/冻结图层跳过；没有候选落入半径内时返回 `None`。
pub fn snap(doc: &Document, viewport: &Viewport, sx: f64, sy: f64, radius_px: f64, cfg: &SnapConfig) -> Option<SnapHit> {
    let radius = radius_px.max(0.0);
    let mut items: Vec<&Entity> = doc.entities().values().collect();
    items.sort_by_key(|e| e.id.to_string());

    // (dist_px, priority, snap_type, world point, entity id)
    let mut best: Option<(f64, u8, SnapType, Point, Option<ObjectId>)> = None;
    let mut consider = |p: Point, t: SnapType, id: Option<ObjectId>| {
        if !cfg.allows(t) || t == SnapType::None {
            return;
        }
        let (px, py) = viewport.world_to_screen(p.x, p.y);
        let d = ((px - sx).powi(2) + (py - sy).powi(2)).sqrt();
        if d > radius + 1e-9 {
            return;
        }
        let pri = snap_priority(t);
        let better = match &best {
            None => true,
            Some((bd, bp, _, _, _)) => {
                if (d - *bd).abs() < 1e-6 {
                    pri < *bp
                } else {
                    d < *bd
                }
            }
        };
        if better {
            best = Some((d, pri, t, p, id));
        }
    };

    let mut near_entities: Vec<&Entity> = Vec::new();
    for ent in &items {
        if !is_pickable(doc, ent) {
            continue;
        }
        for (p, t) in snap_candidates(ent) {
            consider(p, t, Some(ent.id.clone()));
        }
        match ent.geometry() {
            EntityGeometry::Circle(c) => {
                for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                    consider(Point::new2d(c.center.x + dx * c.radius, c.center.y + dy * c.radius), SnapType::Quadrant, Some(ent.id.clone()));
                }
            }
            EntityGeometry::Arc(a) => {
                let span = a.angle_span();
                for k in 0..4 {
                    let ang = k as f64 * std::f64::consts::FRAC_PI_2;
                    let start = a.start_angle;
                    let end = if a.is_counter_clockwise { start + span } else { start - span };
                    let (lo, hi) = if start <= end { (start, end) } else { (end, start) };
                    // 允许角度跨 2π 的弧：把候选角平移 2π 的整数倍后判断是否落在区间内
                    let mut in_arc = false;
                    for shift in [-2.0 * std::f64::consts::PI, 0.0, 2.0 * std::f64::consts::PI] {
                        let cand = ang + shift;
                        if lo - 1e-9 <= cand && cand <= hi + 1e-9 {
                            in_arc = true;
                        }
                    }
                    if in_arc {
                        consider(a.point_at_angle(ang), SnapType::Quadrant, Some(ent.id.clone()));
                    }
                }
            }
            EntityGeometry::Ellipse(e) => {
                for t in [0.0, 0.25, 0.5, 0.75] {
                    consider(e.point_at_parameter(t), SnapType::Quadrant, Some(ent.id.clone()));
                }
            }
            _ => {}
        }
        // 记录光标附近的实体，用于求交与最近点
        let paths = entity_screen_paths(doc, ent, viewport);
        let near = paths.iter().any(|(pts, _)| {
            if pts.len() == 1 {
                let d = ((pts[0].0 - sx).powi(2) + (pts[0].1 - sy).powi(2)).sqrt();
                return d <= radius + 64.0;
            }
            let seg_count = pts.len() - 1;
            for i in 0..seg_count {
                let (_, _, d) = closest_on_segment(sx, sy, pts[i], pts[i + 1]);
                let edge = ((pts[i].0 - sx).powi(2) + (pts[i].1 - sy).powi(2)).sqrt();
                if d <= radius + 64.0 || edge <= radius + 64.0 {
                    return true;
                }
            }
            false
        });
        if near {
            near_entities.push(ent);
            if cfg.include_nearest && cfg.allows(SnapType::Nearest) {
                // 最近点：投影到细分折线
                let mut best_proj: Option<(f64, (f64, f64))> = None;
                for (pts, closed) in &paths {
                    if pts.len() == 1 {
                        let d = ((pts[0].0 - sx).powi(2) + (pts[0].1 - sy).powi(2)).sqrt();
                        if best_proj.as_ref().is_none_or(|b| d < b.0) {
                            best_proj = Some((d, pts[0]));
                        }
                        continue;
                    }
                    let seg_count = if *closed && pts.len() > 2 { pts.len() } else { pts.len() - 1 };
                    for i in 0..seg_count {
                        let a = pts[i];
                        let b = pts[(i + 1) % pts.len()];
                        let (cx, cy, d) = closest_on_segment(sx, sy, a, b);
                        if best_proj.as_ref().is_none_or(|b| d < b.0) {
                            best_proj = Some((d, (cx, cy)));
                        }
                    }
                }
                if let Some((d, (cx, cy))) = best_proj {
                    let (wx, wy) = viewport.screen_to_world(cx, cy);
                    consider(Point::new2d(wx, wy), SnapType::Nearest, Some(ent.id.clone()));
                    let _ = d;
                }
            }
        }
    }

    if cfg.include_intersections && cfg.allows(SnapType::Intersection) && near_entities.len() >= 2 && near_entities.len() <= 64 {
        for i in 0..near_entities.len() {
            for j in (i + 1)..near_entities.len() {
                let inters = intersection_candidates(near_entities[i], near_entities[j]);
                for p in inters {
                    consider(p, SnapType::Intersection, Some(near_entities[i].id.clone()));
                }
            }
        }
    }

    best.map(|(d, _, t, p, id)| SnapHit { point_world: p, snap_type: t, entity: id, dist_px: d })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::{make_circle, make_line};
    use crate::render::viewport::ViewRect;

    fn view(vp: Viewport, doc: &Document) -> Viewport {
        let bbox = crate::render::tessellation::document_bbox(doc).unwrap();
        let mut v = vp;
        let fitted = Viewport::from_extents(ViewRect::new(bbox.0.x, bbox.0.y, bbox.1.x, bbox.1.y), v.size.0, v.size.1, 0.0);
        v.view_rect = fitted.view_rect;
        v
    }

    #[test]
    fn test_pick_line_and_circle() {
        let mut doc = Document::new("pick".to_string());
        let line_id = doc.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0)));
        let circle_id = doc.add_entity(make_circle(Point::new2d(50.0, 50.0), 10.0));
        let vp = view(Viewport::with_size(400.0, 300.0), &doc);
        // 直线中点附近
        let (sx, sy) = vp.world_to_screen(50.0, 0.0);
        let hit = pick(&doc, &vp, sx, sy + 3.0, 6.0).unwrap();
        assert_eq!(hit.entity, line_id);
        assert!((hit.point_world.x - 50.0).abs() < 1e-6 && hit.point_world.y.abs() < 1e-6);
        assert!((hit.dist_px - 3.0).abs() < 1e-6);
        // 远离所有实体
        assert!(pick(&doc, &vp, 1.0, 1.0, 3.0).is_none());
        // 圆周边
        let (cx, cy) = vp.world_to_screen(60.0, 50.0);
        let hit = pick(&doc, &vp, cx, cy, 5.0).unwrap();
        assert_eq!(hit.entity, circle_id);
    }

    #[test]
    fn test_pick_skips_hidden_layer() {
        let mut doc = Document::new("pick-hidden".to_string());
        let mut layer = crate::data_structure::Layer::new("H".to_string());
        layer.set_visibility(crate::data_structure::LayerVisibility::Hidden);
        let lid = doc.add_layer(layer);
        let mut line = make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0));
        line.set_layer_id(lid);
        doc.add_entity(line);
        let vp = view(Viewport::with_size(400.0, 300.0), &doc);
        let (sx, sy) = vp.world_to_screen(50.0, 0.0);
        assert!(pick(&doc, &vp, sx, sy, 10.0).is_none());
    }

    #[test]
    fn test_pick_box_window_vs_crossing() {
        let mut doc = Document::new("box".to_string());
        let inside = doc.add_entity(make_line(Point::new2d(10.0, 10.0), Point::new2d(20.0, 10.0)));
        let crossing = doc.add_entity(make_line(Point::new2d(15.0, 15.0), Point::new2d(100.0, 15.0)));
        let outside = doc.add_entity(make_line(Point::new2d(200.0, 200.0), Point::new2d(220.0, 200.0)));
        let vp = view(Viewport::with_size(400.0, 300.0), &doc);
        let (x1, y1) = vp.world_to_screen(0.0, 30.0);
        let (x2, y2) = vp.world_to_screen(30.0, 0.0);
        let win: Vec<ObjectId> = pick_box(&doc, &vp, x1, y1, x2, y2, BoxMode::Window).into_iter().map(|h| h.entity).collect();
        assert_eq!(win, vec![inside.clone()]);
        let cross: Vec<ObjectId> = pick_box(&doc, &vp, x2, y2, x1, y1, BoxMode::Crossing).into_iter().map(|h| h.entity).collect();
        assert_eq!(cross.len(), 2);
        assert!(cross.contains(&inside) && cross.contains(&crossing) && !cross.contains(&outside));
    }

    #[test]
    fn test_snap_endpoint_midpoint_center_quadrant() {
        let mut doc = Document::new("snap".to_string());
        let line = make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0));
        let lid = doc.add_entity(line);
        let circle = make_circle(Point::new2d(50.0, 50.0), 10.0);
        let cid = doc.add_entity(circle);
        let vp = view(Viewport::with_size(400.0, 300.0), &doc);

        // 端点
        let (ex, ey) = vp.world_to_screen(0.0, 0.0);
        let hit = snap(&doc, &vp, ex + 2.0, ey - 2.0, 10.0, &SnapConfig::all()).unwrap();
        assert_eq!(hit.snap_type, SnapType::EndPoint);
        assert_eq!(hit.entity, Some(lid.clone()));
        assert!(hit.point_world.x.abs() < 1e-9 && hit.point_world.y.abs() < 1e-9);

        // 中点：把端点从允许类型中剔除，避免两者距离接近
        let (mx, my) = vp.world_to_screen(50.0, 0.0);
        let cfg = SnapConfig::only(vec![SnapType::MidPoint]);
        let hit = snap(&doc, &vp, mx, my + 1.0, 12.0, &cfg).unwrap();
        assert_eq!(hit.snap_type, SnapType::MidPoint);
        assert!((hit.point_world.x - 50.0).abs() < 1e-9);

        // 圆心
        let (cx, cy) = vp.world_to_screen(50.0, 50.0);
        let cfg = SnapConfig::only(vec![SnapType::Center]);
        let hit = snap(&doc, &vp, cx + 1.0, cy, 12.0, &cfg).unwrap();
        assert_eq!(hit.snap_type, SnapType::Center);
        assert_eq!(hit.entity, Some(cid.clone()));

        // 象限点
        let (qx, qy) = vp.world_to_screen(60.0, 50.0);
        let cfg = SnapConfig::only(vec![SnapType::Quadrant]);
        let hit = snap(&doc, &vp, qx, qy + 1.0, 12.0, &cfg).unwrap();
        assert_eq!(hit.snap_type, SnapType::Quadrant);
        assert!((hit.point_world.x - 60.0).abs() < 1e-6 && (hit.point_world.y - 50.0).abs() < 1e-6);

        // 最近点
        let (nx, ny) = vp.world_to_screen(33.0, 0.0);
        let cfg = SnapConfig::only(vec![SnapType::Nearest]);
        let hit = snap(&doc, &vp, nx, ny - 3.0, 12.0, &cfg).unwrap();
        assert_eq!(hit.snap_type, SnapType::Nearest);
        assert!((hit.point_world.x - 33.0).abs() < 0.5 && hit.point_world.y.abs() < 1e-6);

        // 超出半径
        assert!(snap(&doc, &vp, 399.0, 299.0, 3.0, &SnapConfig::all()).is_none());

        // 交点
        let mut doc2 = Document::new("snap-x".to_string());
        doc2.add_entity(make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0)));
        doc2.add_entity(make_line(Point::new2d(50.0, -50.0), Point::new2d(50.0, 50.0)));
        let vp2 = view(Viewport::with_size(400.0, 300.0), &doc2);
        let (ix, iy) = vp2.world_to_screen(50.0, 0.0);
        let cfg = SnapConfig::only(vec![SnapType::Intersection]).with_intersections(true);
        let hit = snap(&doc2, &vp2, ix + 1.0, iy + 1.0, 15.0, &cfg).unwrap();
        assert_eq!(hit.snap_type, SnapType::Intersection);
        assert!((hit.point_world.x - 50.0).abs() < 1e-6 && hit.point_world.y.abs() < 1e-6);

        // 标记映射
        assert_eq!(marker_kind_for_snap(SnapType::EndPoint), crate::render::frame::MarkerKind::SnapEndpoint);
        assert_eq!(marker_kind_for_snap(SnapType::Center), crate::render::frame::MarkerKind::SnapCenter);
    }
}