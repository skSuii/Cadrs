//! 显示列表（保留模式渲染）：把文档按视口、图层样式与交互叠加层转成一份与后端无关的
//! 屏幕空间图元列表 [`Frame`]，应用拿去即可绘制。
//!
//! 一份 `Frame` 有四个同源出口，保证「屏幕上看到的 = 导出的」：
//! - [`Frame::to_json`]：给 CLI、C ABI 与任意语言应用消费；
//! - [`Frame::to_svg`]：矢量图；
//! - [`Frame::to_raster`]：PNG / BMP / JPEG / WebP 位图；
//! - [`Frame::paint`]：适配立即模式的 [`Renderer`] trait（应用自带后端）。
//!
//! 坐标系：图元坐标为屏幕像素，原点在左上角、y 轴向下；颜色为 8 位 RGB。
//! 图元按绘制先后排列（画家算法：后出现的覆盖先出现的），并带 `role` 区分几何、选中高亮、
//! 栅格、捕捉标记等叠加层，应用可按角色决定是否显示。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::data_structure::{Document, Entity, EntityGeometry, Layer, ObjectId};
use crate::geometry::Point;
use crate::io::dxf::aci_to_rgb;
use crate::render::renderer::{LinePattern, RenderStyle, Renderer};
use crate::render::tessellation::{
    document_bbox, entity_fill_rings_in, entity_hatch_patterns_in, entity_polylines_in,
};
use crate::render::viewport::Viewport;

/// 选中高亮颜色（蓝色）。
pub const SELECTION_COLOR: [u8; 3] = [0, 120, 215];
/// 夹点默认颜色。
pub const GRIP_COLOR: [u8; 3] = [30, 144, 255];
/// 捕捉标记默认颜色（绿色）。
pub const SNAP_COLOR: [u8; 3] = [0, 170, 0];

/// 图元用途，供应用决定叠加层的显示与层级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PrimitiveRole {
    /// 图纸几何。
    #[default]
    Geometry,
    /// 选中高亮描边。
    Selection,
    /// 夹点标记。
    Grip,
    /// 背景栅格线。
    Grid,
    /// 坐标轴（x=0 / y=0）。
    Axis,
    /// 对象捕捉标记。
    Snap,
    /// 其他叠加层。
    Overlay,
}

/// 标记图元的种类：夹点、捕捉标记与框选拾取框。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkerKind {
    /// 夹点（选中夹点的小方块）。
    Grip,
    /// 框选拾取框。
    PickBox,
    /// 端点捕捉标记（方框）。
    SnapEndpoint,
    /// 中点捕捉标记（三角形）。
    SnapMidpoint,
    /// 圆心捕捉标记（圆）。
    SnapCenter,
    /// 节点/插入点捕捉标记（小方框）。
    SnapNode,
    /// 象限点捕捉标记（菱形）。
    SnapQuadrant,
    /// 交点捕捉标记（叉号）。
    SnapIntersection,
    /// 垂足捕捉标记（直角符号）。
    SnapPerpendicular,
    /// 切点捕捉标记（切线符号）。
    SnapTangent,
    /// 最近点捕捉标记（沙漏形）。
    SnapNearest,
    /// 延长线捕捉标记（加号）。
    SnapExtension,
}

/// 屏幕空间图元（保留模式）。
///
/// JSON 形式为带 `type` 标签的对象：`{"type":"stroke",...}` / `{"type":"fill",...}` / `{"type":"marker",...}`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Primitive {
    /// 折线/多边形描边：`points` 为屏幕像素坐标；`closed` 为真时首尾相连。
    Stroke {
        /// 顶点序列（屏幕 px，左上原点、y 向下）。
        points: Vec<[f64; 2]>,
        /// 是否闭合（首尾相连）。
        closed: bool,
        /// 描边颜色 RGB。
        color: [u8; 3],
        /// 线宽（输出像素）。
        width_px: f32,
        /// 所属图层名（无图层时为 `None`）。
        layer: Option<String>,
        /// 来源实体 id。
        entity: Option<ObjectId>,
        /// 图元用途。
        #[serde(default)]
        role: PrimitiveRole,
        /// 虚线样式：屏幕像素的「实、空」长度交替序列；`None` 为实线。
        /// 例：`[8.0, 4.0]` 表示实线 8px、空白 4px 循环。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dash: Option<Vec<f64>>,
    },
    /// 填充多边形：`polygon` 为屏幕像素坐标顶点（不重复闭合点），按偶奇规则填充。
    /// `holes` 为孔洞或附加轮廓环（如字形内轮廓），与 `polygon` 一起参与偶奇填充。
    Fill {
        /// 外轮廓多边形顶点（屏幕 px）。
        polygon: Vec<[f64; 2]>,
        /// 孔洞/附加轮廓环（屏幕 px，不重复闭合点）。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<Vec<[f64; 2]>>,
        /// 填充颜色 RGB。
        color: [u8; 3],
        /// 所属图层名。
        layer: Option<String>,
        /// 来源实体 id。
        entity: Option<ObjectId>,
    },
    /// 标记（夹点、捕捉符号、拾取框等），形状由 `kind` 决定，绘制细节见 [`marker_shapes`]。
    Marker {
        /// 标记中心（屏幕 px）。
        at: [f64; 2],
        /// 标记种类。
        kind: MarkerKind,
        /// 关联实体 id（捕捉/夹点可关联到具体实体）。
        entity: Option<ObjectId>,
    },
}

/// 由调用方传入的捕捉标记（世界坐标），由 [`build_frame`] 换算到屏幕后输出为 [`Primitive::Marker`]。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SnapMarker {
    /// 捕捉点世界坐标 `[x, y]`。
    pub at: [f64; 2],
    /// 标记形状。
    pub kind: MarkerKind,
}

impl SnapMarker {
    /// 用世界坐标与标记种类构造捕捉标记。
    pub fn new(x: f64, y: f64, kind: MarkerKind) -> Self {
        Self { at: [x, y], kind }
    }
}

/// 构建一帧显示列表所需的全部选项，可整体序列化（CLI `frame --options` / C ABI 共用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameOptions {
    /// 输出宽度（像素）。
    pub width: u32,
    /// 输出高度（像素）。
    pub height: u32,
    /// 世界 ↔ 屏幕映射；`size` 会被覆盖为 `(width, height)`。
    pub viewport: Viewport,
    /// 背景色；`None` 表示不画背景（由调用方自行清屏，或按白底处理）。
    pub background: Option<(u8, u8, u8)>,
    /// 图层过滤白名单（按图层名）；`None` 表示显示全部可见图层。
    pub layer_filter: Option<Vec<String>>,
    /// 是否按图层颜色（及实体颜色覆盖）着色；`false` 时统一按背景对比色（白底黑线/暗底白线）。
    pub color_by_layer: bool,
    /// 是否绘制背景栅格。
    pub show_grid: bool,
    /// 栅格间距（世界单位）。
    pub grid_step: f64,
    /// 选中实体 id 列表：追加高亮描边，并在 `grips` 为真时输出夹点。
    pub selection: Vec<ObjectId>,
    /// 是否为选中实体输出夹点标记。
    pub grips: bool,
    /// 可选的捕捉标记（世界坐标）。
    pub snap_marker: Option<SnapMarker>,
}

impl Default for FrameOptions {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            viewport: Viewport::with_size(800.0, 600.0),
            background: Some((255, 255, 255)),
            layer_filter: None,
            color_by_layer: true,
            show_grid: false,
            grid_step: 10.0,
            selection: Vec::new(),
            grips: false,
            snap_marker: None,
        }
    }
}

impl FrameOptions {
    /// 创建指定像素尺寸的白底帧选项，视口初始为 `(0,0)-(width,height)`。
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            viewport: Viewport::with_size(width.max(1) as f64, height.max(1) as f64),
            ..Self::default()
        }
    }
}

/// 显示列表：一帧屏幕空间图元及其元信息。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// 画面宽度（像素）。
    pub width: u32,
    /// 画面高度（像素）。
    pub height: u32,
    /// 生成本帧所用的视口（已同步屏幕尺寸）。
    pub viewport: Viewport,
    /// 文档世界包围盒 `(min, max)`；文档为空时为 `None`。
    pub bbox_world: Option<(Point, Point)>,
    /// 背景色。
    pub background: Option<(u8, u8, u8)>,
    /// 按绘制顺序排列的图元。
    pub primitives: Vec<Primitive>,
}

// ---------------- 标记形状 ----------------

/// 标记的几何形状：一条折线（开放或闭合），`filled` 为真表示实心填充。
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerShape {
    /// 顶点序列（屏幕 px）。
    pub points: Vec<[f64; 2]>,
    /// 是否闭合。
    pub closed: bool,
    /// 是否实心填充（否则按描边绘制）。
    pub filled: bool,
    /// 颜色 RGB。
    pub color: [u8; 3],
}

fn circle_poly(at: [f64; 2], r: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            [at[0] + r * a.cos(), at[1] + r * a.sin()]
        })
        .collect()
}

/// 返回某类标记在屏幕位置 `at` 的绘制形状（供 SVG / 位图 / `paint` 共用）。
pub fn marker_shapes(kind: MarkerKind, at: [f64; 2]) -> Vec<MarkerShape> {
    let [x, y] = at;
    let sq = |h: f64| vec![[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h]];
    match kind {
        MarkerKind::Grip => vec![MarkerShape { points: sq(3.5), closed: true, filled: true, color: GRIP_COLOR }],
        MarkerKind::PickBox => vec![MarkerShape { points: sq(6.0), closed: true, filled: false, color: SELECTION_COLOR }],
        MarkerKind::SnapEndpoint => vec![MarkerShape { points: sq(4.0), closed: true, filled: false, color: SNAP_COLOR }],
        MarkerKind::SnapNode => vec![MarkerShape { points: sq(2.5), closed: true, filled: false, color: SNAP_COLOR }],
        MarkerKind::SnapMidpoint => vec![MarkerShape {
            points: vec![[x, y - 5.0], [x + 4.5, y + 3.5], [x - 4.5, y + 3.5]],
            closed: true,
            filled: false,
            color: SNAP_COLOR,
        }],
        MarkerKind::SnapCenter => vec![MarkerShape { points: circle_poly(at, 4.5, 16), closed: true, filled: false, color: SNAP_COLOR }],
        MarkerKind::SnapQuadrant => vec![MarkerShape {
            points: vec![[x, y - 5.0], [x + 5.0, y], [x, y + 5.0], [x - 5.0, y]],
            closed: true,
            filled: false,
            color: SNAP_COLOR,
        }],
        MarkerKind::SnapIntersection => vec![
            MarkerShape { points: vec![[x - 4.5, y - 4.5], [x + 4.5, y + 4.5]], closed: false, filled: false, color: SNAP_COLOR },
            MarkerShape { points: vec![[x + 4.5, y - 4.5], [x - 4.5, y + 4.5]], closed: false, filled: false, color: SNAP_COLOR },
        ],
        MarkerKind::SnapPerpendicular => vec![MarkerShape {
            points: vec![[x - 4.0, y - 4.0], [x - 4.0, y + 4.0], [x + 4.0, y + 4.0]],
            closed: false,
            filled: false,
            color: SNAP_COLOR,
        }],
        MarkerKind::SnapTangent => vec![
            MarkerShape { points: circle_poly([x, y - 1.0], 3.5, 14), closed: true, filled: false, color: SNAP_COLOR },
            MarkerShape { points: vec![[x - 5.0, y + 2.5], [x + 5.0, y + 2.5]], closed: false, filled: false, color: SNAP_COLOR },
        ],
        MarkerKind::SnapNearest => vec![
            MarkerShape { points: vec![[x - 4.0, y - 4.0], [x + 4.0, y - 4.0], [x - 4.0, y + 4.0], [x + 4.0, y + 4.0]], closed: true, filled: false, color: SNAP_COLOR },
        ],
        MarkerKind::SnapExtension => vec![
            MarkerShape { points: vec![[x - 4.5, y], [x + 4.5, y]], closed: false, filled: false, color: SNAP_COLOR },
            MarkerShape { points: vec![[x, y - 4.5], [x, y + 4.5]], closed: false, filled: false, color: SNAP_COLOR },
        ],
    }
}

// ---------------- 构建 ----------------

pub(crate) fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8])
}

pub(crate) fn is_light_bg(background: Option<(u8, u8, u8)>) -> bool {
    match background {
        None => true,
        Some((r, g, b)) => 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64 >= 128.0,
    }
}

fn default_ink(light_bg: bool) -> [u8; 3] {
    if light_bg { [0, 0, 0] } else { [255, 255, 255] }
}

/// 解析实体的描述色：实体属性 `color`（ACI 1..=255 或 `#RRGGBB`）优先；否则按图层色；
/// 图层色为默认白且非显式设置时落到背景对比色；`color_by_layer=false` 时统一用对比色。
pub(crate) fn resolve_ink(entity: &Entity, layer: Option<&Layer>, color_by_layer: bool, light_bg: bool) -> [u8; 3] {
    if let Some(raw) = entity.properties.get("color") {
        // 优先精确真彩色属性（edit.set color 会同时写 true_color 与 DXF 兼容的 ACI）
        if let Some(hex) = entity.properties.get("true_color").and_then(|s| parse_hex_color(s)) {
            return hex;
        }
        let s = raw.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6 {
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    return [((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8];
                }
            }
        }
        if let Ok(aci) = s.parse::<i64>() {
            if (1..=255).contains(&aci) {
                let (r, g, b) = aci_to_rgb(aci);
                return [r, g, b];
            }
        }
    }
    let ink = default_ink(light_bg);
    if !color_by_layer {
        return ink;
    }
    match layer {
        Some(l) => {
            let c = l.color();
            if (c.red, c.green, c.blue) == (255, 255, 255) {
                // 默认白：在浅色背景上不可见，自动落到对比色
                ink
            } else {
                [c.red, c.green, c.blue]
            }
        }
        None => ink,
    }
}

/// 线宽（输出像素）：实体属性 `line_weight`（mm）优先，其次图层线宽；0.25mm 对应 1px，夹在 0.5~8px。
pub(crate) fn resolve_width(entity: &Entity, layer: Option<&Layer>) -> f32 {
    let mm = entity
        .properties
        .get("line_weight")
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| layer.map(|l| l.line_weight()))
        .unwrap_or(0.25);
    if mm.is_finite() && mm > 0.0 {
        (mm / 0.25).clamp(0.5, 8.0) as f32
    } else {
        1.0
    }
}

/// 解析实体/图层的线型名（实体属性 `linetype` 覆盖图层属性，`BYLAYER` 回落到图层），
/// 转成屏幕像素的虚线节距序列；实线、`CONTINUOUS`、未知线型返回 `None`。
/// 节距随输出线宽等比放大（线宽 1px 时 DASHED = 8px 实 / 4px 空）。
pub(crate) fn resolve_dash(entity: &Entity, layer: Option<&Layer>, width_px: f32) -> Option<Vec<f64>> {
    let ent_name = entity.properties.get("linetype").map(|s| s.trim().to_ascii_uppercase());
    let name = match ent_name.as_deref() {
        Some("") | None | Some("BYLAYER") => layer
            .and_then(|l| l.property("linetype"))
            .map(|s| s.trim().to_ascii_uppercase())?,
        Some(other) => other.to_string(),
    };
    let base: &[f64] = match name.as_str() {
        "DASHED" | "DASH" => &[8.0, 4.0],
        "HIDDEN" => &[4.0, 4.0],
        "CENTER" => &[16.0, 4.0, 3.0, 4.0],
        "DASHDOT" | "DASH_DOT" => &[10.0, 4.0, 2.0, 4.0],
        "DOTTED" | "DOT" => &[2.0, 4.0],
        "PHANTOM" => &[16.0, 4.0, 3.0, 4.0, 3.0, 4.0],
        _ => return None,
    };
    let k = (width_px as f64).max(1.0);
    Some(base.iter().map(|v| v * k).collect())
}

fn to_screen(vp: &Viewport, p: Point) -> [f64; 2] {
    let (x, y) = vp.world_to_screen(p.x, p.y);
    [x, y]
}

/// 实体的夹点位置（世界坐标）：应用或 [`build_frame`] 用它在选中实体上显示可拖拽的夹点。
/// 直线取两端点与中点，圆取圆心与四象限点，弧取圆心、两端点与弧中点，多段线取全部顶点，
/// 样条取控制点，椭圆取中心与四个轴端点，点/文字取自身位置；其余类型返回空。
pub fn grip_points(entity: &Entity) -> Vec<Point> {
    match entity.geometry() {
        EntityGeometry::Point(p) => vec![*p],
        EntityGeometry::Line(l) => vec![
            l.start,
            l.end,
            Point::new2d((l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0),
        ],
        EntityGeometry::Circle(c) => vec![
            c.center,
            Point::new2d(c.center.x + c.radius, c.center.y),
            Point::new2d(c.center.x, c.center.y + c.radius),
            Point::new2d(c.center.x - c.radius, c.center.y),
            Point::new2d(c.center.x, c.center.y - c.radius),
        ],
        EntityGeometry::Arc(a) => {
            let span = a.angle_span();
            let mid = if a.is_counter_clockwise { a.start_angle + span / 2.0 } else { a.start_angle - span / 2.0 };
            vec![a.center, a.start_point(), a.end_point(), a.point_at_angle(mid)]
        }
        EntityGeometry::Ellipse(e) => vec![
            e.center,
            e.point_at_parameter(0.0),
            e.point_at_parameter(0.25),
            e.point_at_parameter(0.5),
            e.point_at_parameter(0.75),
        ],
        EntityGeometry::Polyline(p) => p.vertices.iter().map(|v| Point::new2d(v.x, v.y)).collect(),
        EntityGeometry::BSpline(s) => s.control_points().to_vec(),
        EntityGeometry::NURBS(n) => n.control_points().to_vec(),
        EntityGeometry::Text { position, .. } => vec![*position],
        _ => Vec::new(),
    }
}

fn push_grid(prims: &mut Vec<Primitive>, vp: &Viewport, step: f64, light_bg: bool) {
    let vr = vp.view_rect;
    if !(vr.width() > 0.0 && vr.height() > 0.0 && step > 0.0) {
        return;
    }
    let w = vp.size.0;
    let h = vp.size.1;
    let grid_color: [u8; 3] = if light_bg { [226, 226, 226] } else { [52, 56, 64] };
    let x_axis_color: [u8; 3] = if light_bg { [200, 90, 90] } else { [190, 80, 80] };
    let y_axis_color: [u8; 3] = if light_bg { [90, 160, 100] } else { [80, 170, 100] };
    let eps = step * 1e-6;

    let i0 = (vr.min_x / step).ceil() as i64;
    let i1 = (vr.max_x / step).floor() as i64;
    if i1 >= i0 && (i1 - i0) <= 500 {
        for i in i0..=i1 {
            let x = i as f64 * step;
            let (sx, _) = vp.world_to_screen(x, vr.min_y);
            let is_axis = (x).abs() < eps;
            prims.push(Primitive::Stroke {
                points: vec![[sx, 0.0], [sx, h]],
                closed: false,
                color: if is_axis { y_axis_color } else { grid_color },
                width_px: if is_axis { 1.5 } else { 1.0 },
                layer: None,
                entity: None,
                role: if is_axis { PrimitiveRole::Axis } else { PrimitiveRole::Grid },
                dash: None,
            });
        }
    }
    let j0 = (vr.min_y / step).ceil() as i64;
    let j1 = (vr.max_y / step).floor() as i64;
    if j1 >= j0 && (j1 - j0) <= 500 {
        for j in j0..=j1 {
            let y = j as f64 * step;
            let (_, sy) = vp.world_to_screen(vr.min_x, y);
            let is_axis = (y).abs() < eps;
            prims.push(Primitive::Stroke {
                points: vec![[0.0, sy], [w, sy]],
                closed: false,
                color: if is_axis { x_axis_color } else { grid_color },
                width_px: if is_axis { 1.5 } else { 1.0 },
                layer: None,
                entity: None,
                role: if is_axis { PrimitiveRole::Axis } else { PrimitiveRole::Grid },
                dash: None,
            });
        }
    }
}

/// 把文档转换为显示列表。
///
/// 处理流程：按图层可见性过滤（隐藏/冻结图层跳过、锁定图层正常显示）→ 可选的图层白名单 →
/// 按图层 `z` 分组从底到顶输出；组内固定三遍：① 填充（实心/图案填充底色、文字轮廓、标注
/// 箭头）→ ② 图案填充线 → ③ 线稿（实体描边、文字、标注线）与选中高亮，保证线稿永远压住
/// 填充。实体按 id 字符串排序保证确定性；实体较多的分组会分块后由多个线程并行转换，输出
/// 顺序与单线程完全一致。曲线实体的描边会按实体/图层的 `linetype` 属性附带屏幕空间虚线
/// 节距（`dash`）。叠加层顺序：选中高亮描边（`role=Selection`）紧跟对应实体之后，其后是
/// 夹点（`Grip`）、捕捉标记（`Snap`）；栅格与坐标轴最先绘制、位于几何之下。
/// `opts.background` 只记录在帧里并由 SVG/位图出口绘制，不影响图元列表。
pub fn build_frame(doc: &Document, opts: &FrameOptions) -> Frame {
    build_frame_with_bbox(doc, opts, None)
}

/// 与 [`build_frame`] 相同，但可传入预先算好的世界坐标包围盒 `bbox_world`。
///
/// 求包围盒本身要遍历并细分所有实体；渲染管线已经算过一次时传 `Some` 可避免重复计算，
/// 传 `None` 时内部调用 [`document_bbox`]。
pub fn build_frame_with_bbox(doc: &Document, opts: &FrameOptions, bbox_world: Option<(Point, Point)>) -> Frame {
    let width = opts.width.max(1);
    let height = opts.height.max(1);
    let mut vp = opts.viewport;
    vp.size = (width as f64, height as f64);

    let bbox_world = bbox_world.or_else(|| document_bbox(doc));
    let light_bg = is_light_bg(opts.background);
    let mut prims: Vec<Primitive> = Vec::new();

    if opts.show_grid {
        push_grid(&mut prims, &vp, opts.grid_step, light_bg);
    }

    let selected: HashSet<&ObjectId> = opts.selection.iter().collect();
    // 先按 id 字符串排好序（每个 id 只格式化一次）；后面按 z 稳定排序即可保持组内 id 次序。
    let mut source: Vec<(&Entity, String)> = doc.entities().values().map(|e| (e, e.id.to_string())).collect();
    source.sort_by(|a, b| a.1.cmp(&b.1));
    let mut items: Vec<BuildItem> = Vec::with_capacity(source.len());
    for (ent, _) in source {
        let layer = doc.get_layer(&ent.layer_id);
        if let Some(l) = layer {
            if !l.is_visible() {
                continue;
            }
        }
        let lname = layer.map(|l| l.name().to_string()).unwrap_or_else(|| "0".to_string());
        if let Some(filter) = &opts.layer_filter {
            if !filter.iter().any(|n| n == &lname) {
                continue;
            }
        }
        let ink = resolve_ink(ent, layer, opts.color_by_layer, light_bg);
        let mut wpx = resolve_width(ent, layer);
        // 粗体文字：描边笔画加粗
        if let EntityGeometry::Text { style, .. } = ent.geometry() {
            if style.bold {
                wpx = (wpx * 1.8).clamp(1.5, 8.0);
            }
        }
        let z = layer
            .and_then(|l| l.property("z"))
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        items.push(BuildItem { ent, layer, lname, ink, wpx, eid: ent.id.clone(), z });
    }
    // 稳定排序：z 相同的实体保持上面的 id 次序
    items.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));

    // 按图层 z 值分组，从底到顶依次输出；每组内部固定三遍：
    // ① 填充（实心 Hatch / Solid / 文字轮廓）→ ② 图案填充线 → ③ 线稿、文字、标注线与选中高亮。
    // 这样低 z 图层（地板/地毯）的花纹会被高 z 图层（家具/墙体）的实心填充盖住，而组内线稿永远压住填充。
    // 每个实体先独立转换成 (填充, 图案线, 线稿) 三组图元（实体较多时分块并行），再按 z 分组
    // 组装：组间顺序与组内「填充→图案线→线稿」顺序和单线程完全一致，输出确定性不变。
    let threads = crate::performance::parallel::num_threads();
    let mut per_item: Vec<ItemPrims> = if items.len() >= 48 && threads > 1 {
        let chunk = items.len().div_ceil(threads * 4).max(8);
        let batcher = crate::performance::parallel::ParallelBatcher::new(chunk).with_threads(threads);
        let parts = batcher.process_batches(&items, |c| build_items_chunk(doc, &vp, &selected, c));
        let mut flat = Vec::with_capacity(items.len());
        for p in parts {
            flat.extend(p);
        }
        flat
    } else {
        items.iter().map(|it| build_item_prims(doc, &vp, &selected, it)).collect()
    };
    let mut start = 0usize;
    while start < per_item.len() {
        let z = per_item[start].z;
        let mut end = start + 1;
        while end < per_item.len() && per_item[end].z == z {
            end += 1;
        }
        for p in &mut per_item[start..end] {
            prims.append(&mut p.fills);
        }
        for p in &mut per_item[start..end] {
            prims.append(&mut p.hatches);
        }
        for p in &mut per_item[start..end] {
            prims.append(&mut p.lines);
        }
        start = end;
    }

    if opts.grips {
        let mut ids: Vec<&ObjectId> = opts.selection.iter().collect();
        ids.sort_by_key(|id| id.to_string());
        for id in ids {
            if let Some(ent) = doc.get_entity(id) {
                if let Some(layer) = doc.get_layer(&ent.layer_id) {
                    if !layer.is_visible() {
                        continue;
                    }
                }
                for p in grip_points(ent) {
                    prims.push(Primitive::Marker {
                        at: to_screen(&vp, p),
                        kind: MarkerKind::Grip,
                        entity: Some(id.clone()),
                    });
                }
            }
        }
    }

    if let Some(sm) = &opts.snap_marker {
        let p = Point::new2d(sm.at[0], sm.at[1]);
        prims.push(Primitive::Marker {
            at: to_screen(&vp, p),
            kind: sm.kind,
            entity: None,
        });
    }

    Frame { width, height, viewport: vp, bbox_world, background: opts.background, primitives: prims }
}

/// 构建帧时按 z 分组前的实体条目。
struct BuildItem<'a> {
    ent: &'a Entity,
    layer: Option<&'a Layer>,
    lname: String,
    ink: [u8; 3],
    wpx: f32,
    eid: ObjectId,
    /// 图层绘制次序（layer 属性 `z`，缺省 0）：z 大的图层整体压在 z 小的图层之上。
    z: f64,
}

/// 单个实体转换出的三类图元（组装时按 z 分组，再按「① 填充 → ② 图案线 → ③ 线稿」输出）。
struct ItemPrims {
    z: f64,
    fills: Vec<Primitive>,
    hatches: Vec<Primitive>,
    lines: Vec<Primitive>,
}

/// 把单个实体转换成 (填充, 图案线, 线稿) 三组图元。
/// 纯函数（只读 `doc` / `vp` / `selected`），可安全地在多个线程中并行调用。
fn build_item_prims(doc: &Document, vp: &Viewport, selected: &HashSet<&ObjectId>, it: &BuildItem<'_>) -> ItemPrims {
    let mut out = ItemPrims { z: it.z, fills: Vec::new(), hatches: Vec::new(), lines: Vec::new() };

    // ① 填充
    {
        let eid = Some(it.eid.clone());
        for (rings, color_override) in entity_fill_rings_in(doc, it.ent) {
            if rings.is_empty() || rings[0].len() < 3 {
                continue;
            }
            let polygon: Vec<[f64; 2]> = rings[0].iter().map(|p| to_screen(vp, *p)).collect();
            let holes: Vec<Vec<[f64; 2]>> = rings[1..]
                .iter()
                .filter(|r| r.len() >= 3)
                .map(|r| r.iter().map(|p| to_screen(vp, *p)).collect())
                .collect();
            out.fills.push(Primitive::Fill {
                polygon,
                holes,
                color: color_override.map(|(r, g, b)| [r, g, b]).unwrap_or(it.ink),
                layer: Some(it.lname.clone()),
                entity: eid.clone(),
            });
        }
    }

    // ② 图案填充线（ANSI31 等非实心 Hatch）
    {
        let ent = it.ent;
        let eid = Some(it.eid.clone());
        for (pts, _) in entity_hatch_patterns_in(doc, ent) {
            if pts.len() < 2 {
                continue;
            }
            let spoints: Vec<[f64; 2]> = pts.iter().map(|p| to_screen(vp, *p)).collect();
            out.hatches.push(Primitive::Stroke {
                points: spoints,
                closed: false,
                color: it.ink,
                width_px: it.wpx.min(1.5),
                layer: Some(it.lname.clone()),
                entity: eid.clone(),
                role: PrimitiveRole::Geometry,
                dash: None,
            });
        }
    }

    // ③ 线稿、文字、标注线与选中高亮
    {
        let ent = it.ent;
        let eid = Some(it.eid.clone());
        // 文字、标注、填充与点不使用虚线样式（线型只作用于线框几何）
        let linework = !matches!(
            ent.geometry(),
            EntityGeometry::Text { .. } | EntityGeometry::Dimension { .. } | EntityGeometry::Hatch { .. } | EntityGeometry::Solid { .. } | EntityGeometry::Point(_)
        );
        let dash = if linework { resolve_dash(ent, it.layer, it.wpx) } else { None };

        // 圆按屏幕半径自适应细分（弦高 ≤0.25px，12–72 段），小圆/中圆比固定 72 段显著减少顶点
        let adaptive: Vec<(Vec<Point>, bool)> = match ent.geometry() {
            EntityGeometry::Circle(c) => {
                let ppu = if vp.view_rect.width().abs() > 1e-12 {
                    (vp.size.0 / vp.view_rect.width()).abs()
                } else {
                    1.0
                };
                let r_px = c.radius.abs() * ppu;
                let n = if r_px <= 0.25 {
                    12
                } else {
                    let cosv = (1.0 - 0.25 / r_px).clamp(-1.0, 1.0);
                    let step = 2.0 * cosv.acos();
                    if step > 1e-9 {
                        (std::f64::consts::TAU / step).ceil() as usize
                    } else {
                        72
                    }
                }
                .clamp(12, 72);
                vec![(crate::render::tessellation::circle_points(c.center, c.radius, n), true)]
            }
            _ => Vec::new(),
        };
        let polylines_owned: Vec<(Vec<Point>, bool)>;
        let polylines: &[(Vec<Point>, bool)] = if adaptive.is_empty() {
            polylines_owned = entity_polylines_in(doc, ent);
            &polylines_owned
        } else {
            &adaptive
        };
        for (pts, closed) in polylines {
            if pts.is_empty() {
                continue;
            }
            // 点实体：单点折线无法描边，改画一个屏幕空间的小实心菱点（半径 2.2px），
            // 这样 render / SVG / Frame 显示列表都能看见点。
            if pts.len() == 1 {
                let [cx, cy] = to_screen(vp, pts[0]);
                let r = 2.2_f64;
                let dot: Vec<[f64; 2]> = vec![[cx, cy - r], [cx + r, cy], [cx, cy + r], [cx - r, cy]];
                out.lines.push(Primitive::Fill {
                    polygon: dot,
                    holes: Vec::new(),
                    color: it.ink,
                    layer: Some(it.lname.clone()),
                    entity: eid.clone(),
                });
                if selected.contains(&ent.id) {
                    let r2 = r + 2.5;
                    let ring: Vec<[f64; 2]> = vec![
                        [cx, cy - r2],
                        [cx + r2, cy],
                        [cx, cy + r2],
                        [cx - r2, cy],
                        [cx, cy - r2],
                    ];
                    out.lines.push(Primitive::Stroke {
                        points: ring,
                        closed: false,
                        color: SELECTION_COLOR,
                        width_px: it.wpx + 2.0,
                        layer: Some(it.lname.clone()),
                        entity: eid.clone(),
                        role: PrimitiveRole::Selection,
                        dash: None,
                    });
                }
                continue;
            }
            let spoints: Vec<[f64; 2]> = pts.iter().map(|p| to_screen(vp, *p)).collect();
            out.lines.push(Primitive::Stroke {
                points: spoints,
                closed: *closed,
                color: it.ink,
                width_px: it.wpx,
                layer: Some(it.lname.clone()),
                entity: eid.clone(),
                role: PrimitiveRole::Geometry,
                dash: dash.clone(),
            });
            if selected.contains(&ent.id) {
                let highlight: Vec<[f64; 2]> = pts.iter().map(|p| to_screen(vp, *p)).collect();
                out.lines.push(Primitive::Stroke {
                    points: highlight,
                    closed: *closed,
                    color: SELECTION_COLOR,
                    width_px: it.wpx + 2.0,
                    layer: Some(it.lname.clone()),
                    entity: eid.clone(),
                    role: PrimitiveRole::Selection,
                    dash: None,
                });
            }
        }
    }
    out
}

/// 并行批处理的工作单元：处理一段连续实体，返回与输入等长、同顺序的每实体图元。
fn build_items_chunk(doc: &Document, vp: &Viewport, selected: &HashSet<&ObjectId>, chunk: &[BuildItem<'_>]) -> Vec<ItemPrims> {
    chunk.iter().map(|it| build_item_prims(doc, vp, selected, it)).collect()
}

// ---------------- 出口 ----------------

impl Frame {
    /// 序列化为 JSON 字符串（`{"width":...,"height":...,"viewport":...,"primitives":[...]}`）。
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// 序列化为带缩进的 JSON 字符串，便于人工查看。
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// 图元数量统计：`(stroke, fill, marker)`。
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut s = 0;
        let mut f = 0;
        let mut m = 0;
        for p in &self.primitives {
            match p {
                Primitive::Stroke { .. } => s += 1,
                Primitive::Fill { .. } => f += 1,
                Primitive::Marker { .. } => m += 1,
            }
        }
        (s, f, m)
    }

    /// 转成 SVG 文本：画面尺寸与像素一一对应（`viewBox="0 0 width height"`），
    /// 背景（若有）为最底层矩形，其后按顺序输出全部图元。
    pub fn to_svg(&self) -> String {
        let w = self.width;
        let h = self.height;
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
        );
        if let Some((r, g, b)) = self.background {
            svg += &format!("  <rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#{r:02X}{g:02X}{b:02X}\"/>\n");
        }
        for prim in &self.primitives {
            match prim {
                Primitive::Stroke { points, closed, color, width_px, role, dash, .. } => {
                    if points.is_empty() {
                        continue;
                    }
                    let col = hex_color(*color);
                    let dash_attr = match dash {
                        Some(d) if !d.is_empty() => format!(
                            " stroke-dasharray=\"{}\"",
                            d.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" ")
                        ),
                        _ => String::new(),
                    };
                    if points.len() == 1 {
                        let r = (width_px / 2.0).max(0.75);
                        svg += &format!(
                            "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{col}\"/>\n",
                            points[0][0], points[0][1], r
                        );
                        continue;
                    }
                    let tag = if *closed && points.len() > 2 { "polygon" } else { "polyline" };
                    let pts = fmt_points(points);
                    let grid_solid = if *role == PrimitiveRole::Grid { " stroke-dasharray=\"none\"" } else { "" };
                    svg += &format!(
                        "  <{tag} points=\"{pts}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}{}/>\n",
                        width_px, dash_attr, grid_solid
                    );
                }
                Primitive::Fill { polygon, holes, color, .. } => {
                    if polygon.len() < 3 {
                        continue;
                    }
                    if holes.iter().any(|h| h.len() >= 3) {
                        let mut d = String::new();
                        for ring in std::iter::once(polygon).chain(holes.iter().filter(|h| h.len() >= 3)) {
                            d.push_str(&format!("M {}", fmt_points(ring)));
                            d.push_str(" Z ");
                        }
                        svg += &format!(
                            "  <path d=\"{}\" fill=\"{}\" fill-rule=\"evenodd\" stroke=\"none\"/>\n",
                            d.trim(),
                            hex_color(*color)
                        );
                    } else {
                        svg += &format!(
                            "  <polygon points=\"{}\" fill=\"{}\" stroke=\"none\"/>\n",
                            fmt_points(polygon),
                            hex_color(*color)
                        );
                    }
                }
                Primitive::Marker { at, kind, .. } => {
                    for shape in marker_shapes(*kind, *at) {
                        let col = hex_color(shape.color);
                        if shape.filled {
                            svg += &format!(
                                "  <polygon points=\"{}\" fill=\"{col}\" stroke=\"none\"/>\n",
                                fmt_points(&shape.points)
                            );
                        } else {
                            let tag = if shape.closed { "polygon" } else { "polyline" };
                            svg += &format!(
                                "  <{tag} points=\"{}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                                fmt_points(&shape.points)
                            );
                        }
                    }
                }
            }
        }
        svg += "</svg>\n";
        svg
    }

    /// 光栅化为位图字节流（PNG / BMP / JPEG / WebP）；默认像素尺寸即 `width × height`，
    /// `opts.width` / `opts.height` 非 0 时按目标像素缩放输出。
    /// 参数见 [`crate::io::raster::RasterOptions`]。
    pub fn to_raster(&self, opts: &crate::io::raster::RasterOptions) -> Result<Vec<u8>, String> {
        crate::io::raster::rasterize_frame(self, opts)
    }

    /// 把本帧绘制到立即模式后端：先以背景色（缺省白）清屏，再按顺序绘制全部图元，最后 `present`。
    ///
    /// 说明：`Renderer` 接口没有原生多边形填充调用，`Fill` 会被分解为逐像素行的水平线段
    /// 交给 `draw_line`；需要真正矢量填充的应用请直接消费 [`Frame::primitives`]。
    pub fn paint(&self, renderer: &mut dyn Renderer) {
        renderer.clear(self.background.unwrap_or((255, 255, 255)));
        for prim in &self.primitives {
            match prim {
                Primitive::Stroke { points, closed, color, width_px, dash, .. } => {
                    if points.is_empty() {
                        continue;
                    }
                    let style = RenderStyle {
                        color: (color[0], color[1], color[2]),
                        line_width: *width_px as f64,
                        line_pattern: match dash {
                            Some(d) if !d.is_empty() => LinePattern::Custom(d.clone()),
                            _ => LinePattern::Solid,
                        },
                        fill: None,
                        anti_aliasing: true,
                    };
                    if points.len() == 1 {
                        renderer.draw_point(points[0][0], points[0][1], (*width_px as f64 * 2.0).max(3.0), &style);
                        continue;
                    }
                    let mut pts: Vec<(f64, f64)> = points.iter().map(|p| (p[0], p[1])).collect();
                    if *closed && points.len() > 2 {
                        pts.push((points[0][0], points[0][1]));
                    }
                    renderer.draw_polyline(&pts, &style);
                }
                Primitive::Fill { polygon, holes, color, .. } => {
                    if polygon.len() < 3 {
                        continue;
                    }
                    let style = RenderStyle {
                        color: (color[0], color[1], color[2]),
                        line_width: 1.0,
                        line_pattern: LinePattern::Solid,
                        fill: None,
                        anti_aliasing: false,
                    };
                    let mut rings: Vec<&[[f64; 2]]> = vec![polygon.as_slice()];
                    for h in holes {
                        if h.len() >= 3 {
                            rings.push(h.as_slice());
                        }
                    }
                    paint_filled_rings(renderer, &rings, &style);
                }
                Primitive::Marker { at, kind, .. } => {
                    for shape in marker_shapes(*kind, *at) {
                        let style = RenderStyle {
                            color: (shape.color[0], shape.color[1], shape.color[2]),
                            line_width: if shape.filled { 1.0 } else { 1.5 },
                            line_pattern: LinePattern::Solid,
                            fill: None,
                            anti_aliasing: false,
                        };
                        if shape.points.len() < 2 {
                            continue;
                        }
                        if shape.filled {
                            paint_filled_rings(renderer, &[shape.points.as_slice()], &style);
                        } else {
                            let mut pts: Vec<(f64, f64)> = shape.points.iter().map(|p| (p[0], p[1])).collect();
                            if shape.closed && shape.points.len() > 2 {
                                pts.push((shape.points[0][0], shape.points[0][1]));
                            }
                            renderer.draw_polyline(&pts, &style);
                        }
                    }
                }
            }
        }
        renderer.present();
    }
}

fn hex_color(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn fmt_points(points: &[[f64; 2]]) -> String {
    points
        .iter()
        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 计算多条轮廓环（外轮廓 + 孔洞）在水平线 `y` 处的交点并按偶奇规则配对，返回 `(xa, xb)` 区间。
pub(crate) fn polygon_spans_rings(rings: &[&[[f64; 2]]], y: f64) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = Vec::new();
    for ring in rings {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (x1, y1) = (ring[i][0], ring[i][1]);
            let (x2, y2) = (ring[(i + 1) % n][0], ring[(i + 1) % n][1]);
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                let t = (y - y1) / (y2 - y1);
                xs.push(x1 + t * (x2 - x1));
            }
        }
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut spans = Vec::with_capacity(xs.len() / 2);
    let mut k = 0;
    while k + 1 < xs.len() {
        spans.push((xs[k], xs[k + 1]));
        k += 2;
    }
    spans
}


fn paint_filled_rings(renderer: &mut dyn Renderer, rings: &[&[[f64; 2]]], style: &RenderStyle) {
    if rings.is_empty() || rings[0].len() < 3 {
        return;
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for ring in rings {
        for p in *ring {
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        return;
    }
    // 以整数扫描线覆盖 [min_y, max_y]，限制行数避免异常坐标拖垮调用方
    let start = min_y.floor() as i64;
    let end = max_y.ceil() as i64;
    if end - start > 20000 {
        return;
    }
    for row in start..=end {
        let y = row as f64 + 0.5;
        for (xa, xb) in polygon_spans_rings(rings, y) {
            if xb - xa > 1e-9 {
                renderer.draw_line(xa, y, xb, y, style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::{make_circle, make_hatch, make_line, make_solid, Entity, EntityType, Layer, LayerVisibility, Color};
    use crate::geometry::Point;
    use crate::render::viewport::ViewRect;

    fn sample_doc() -> Document {
        let mut doc = Document::new("frame-test".to_string());
        let line = make_line(Point::new2d(0.0, 0.0), Point::new2d(100.0, 0.0));
        doc.add_entity(line);
        let c = make_circle(Point::new2d(50.0, 50.0), 20.0);
        doc.add_entity(c);
        doc
    }

    fn opts_for(doc: &Document) -> FrameOptions {
        let bbox = document_bbox(doc).unwrap();
        let vr = ViewRect::new(bbox.0.x, bbox.0.y, bbox.1.x, bbox.1.y);
        let mut o = FrameOptions::new(400, 300);
        o.viewport = Viewport::from_extents(vr, 400.0, 300.0, 0.1);
        o
    }

    #[test]
    fn test_build_frame_basic_and_json() {
        let doc = sample_doc();
        let opts = opts_for(&doc);
        let frame = build_frame(&doc, &opts);
        assert_eq!(frame.width, 400);
        assert_eq!(frame.height, 300);
        assert_eq!((frame.viewport.size.0, frame.viewport.size.1), (400.0, 300.0));
        assert!(frame.bbox_world.is_some());
        let (s, f, m) = frame.counts();
        assert_eq!((s, f, m), (2, 0, 0));
        // 直线两端点应落在画面内；圆闭合描边按屏幕尺寸自适应细分（r=20 在当前视口下 38 个采样点，含闭合重复点）
        let strokes: Vec<(&Vec<[f64; 2]>, bool)> = frame
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Stroke { points, closed, .. } => Some((points, *closed)),
                _ => None,
            })
            .collect();
        assert_eq!(strokes.len(), 2);
        let line_stroke = strokes.iter().find(|(_, closed)| !*closed).expect("line stroke");
        assert_eq!(line_stroke.0.len(), 2);
        for p in line_stroke.0 {
            assert!(p[0] >= 0.0 && p[0] <= 400.0 && p[1] >= 0.0 && p[1] <= 300.0, "point {:?}", p);
        }
        let circle_stroke = strokes.iter().find(|(_, closed)| *closed).expect("circle stroke");
        assert_eq!(circle_stroke.0.len(), 38);
        // JSON 可往返
        let json = frame.to_json();
        assert!(json.contains("\"type\":\"stroke\""));
        let back: Frame = serde_json::from_str(&json).unwrap();
        assert_eq!(back.width, frame.width);
        assert_eq!(back.height, frame.height);
        assert_eq!(back.counts(), frame.counts());
        assert_eq!(back.background, frame.background);
        assert_eq!(back.viewport.view_rect.min_x, frame.viewport.view_rect.min_x);
        // 浮点经 JSON 往返可能有末位舍入，逐点比对用近似相等
        let approx = |a: &[[f64; 2]], b: &[[f64; 2]]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9);
        for (p, q) in back.primitives.iter().zip(frame.primitives.iter()) {
            match (p, q) {
                (Primitive::Stroke { points: a, .. }, Primitive::Stroke { points: b, .. }) => assert!(approx(a, b)),
                _ => panic!("kind mismatch"),
            }
        }
    }

    #[test]
    fn test_frame_svg_contains_primitives() {
        let doc = sample_doc();
        let frame = build_frame(&doc, &opts_for(&doc));
        let svg = frame.to_svg();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("fill=\"#FFFFFF\""));
        assert_eq!(svg.matches("<polyline").count(), 1);
        assert_eq!(svg.matches("<polygon").count(), 1);
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn test_frame_grid_and_axes() {
        let doc = Document::new("empty".to_string());
        let mut opts = FrameOptions::new(200, 200);
        opts.show_grid = true;
        opts.grid_step = 50.0;
        opts.viewport = Viewport::with_size(200.0, 200.0);
        opts.viewport.set_view(-100.0, -100.0, 200.0, 200.0);
        let frame = build_frame(&doc, &opts);
        let grid = frame.primitives.iter().filter(|p| matches!(p, Primitive::Stroke { role: PrimitiveRole::Grid, .. })).count();
        let axes = frame.primitives.iter().filter(|p| matches!(p, Primitive::Stroke { role: PrimitiveRole::Axis, .. })).count();
        assert!(grid >= 6, "grid {}", grid);
        assert_eq!(axes, 2);
        assert!(frame.bbox_world.is_none());
    }

    #[test]
    fn test_layer_visibility_filter_and_colors() {
        let mut doc = Document::new("layers".to_string());
        let mut red = Layer::new("Red".to_string());
        red.set_color(Color { red: 200, green: 0, blue: 0 });
        red.set_line_weight(0.5);
        let red_id = doc.add_layer(red);
        let mut hidden = Layer::new("Hidden".to_string());
        hidden.set_visibility(LayerVisibility::Hidden);
        let hidden_id = doc.add_layer(hidden);

        let mut e1 = make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0));
        e1.set_layer_id(red_id.clone());
        doc.add_entity(e1);
        let mut e2 = make_line(Point::new2d(0.0, 5.0), Point::new2d(10.0, 5.0));
        e2.set_layer_id(hidden_id.clone());
        doc.add_entity(e2);

        let mut opts = FrameOptions::new(200, 200);
        opts.viewport = Viewport::with_size(200.0, 200.0);
        opts.viewport.set_view(-10.0, -10.0, 120.0, 120.0);
        let frame = build_frame(&doc, &opts);
        assert_eq!(frame.primitives.len(), 1, "hidden layer entity must be skipped");
        match &frame.primitives[0] {
            Primitive::Stroke { color, width_px, layer, .. } => {
                assert_eq!(*color, [200, 0, 0]);
                assert!((*width_px - 2.0).abs() < 1e-6);
                assert_eq!(layer.as_deref(), Some("Red"));
            }
            _ => panic!("expected stroke"),
        }

        // 图层白名单
        opts.layer_filter = Some(vec!["Other".to_string()]);
        let frame = build_frame(&doc, &opts);
        assert!(frame.primitives.is_empty());
        opts.layer_filter = Some(vec!["Red".to_string()]);
        let frame = build_frame(&doc, &opts);
        assert_eq!(frame.primitives.len(), 1);

        // 不按图层着色 → 默认对比色（浅底黑线）
        opts.layer_filter = None;
        opts.color_by_layer = false;
        let frame = build_frame(&doc, &opts);
        match &frame.primitives[0] {
            Primitive::Stroke { color, .. } => assert_eq!(*color, [0, 0, 0]),
            _ => panic!(),
        }
    }

    #[test]
    fn test_selection_grips_snap_overlays() {
        let doc = sample_doc();
        let mut opts = opts_for(&doc);
        let ids: Vec<ObjectId> = doc.entities().keys().cloned().collect();
        // 只选直线
        let line_id = doc
            .entities()
            .iter()
            .find(|(_, e)| matches!(e.geometry(), EntityGeometry::Line(_)))
            .map(|(id, _)| id.clone())
            .unwrap();
        opts.selection = vec![line_id.clone()];
        opts.grips = true;
        opts.snap_marker = Some(SnapMarker::new(100.0, 0.0, MarkerKind::SnapEndpoint));
        let frame = build_frame(&doc, &opts);
        let sel = frame.primitives.iter().filter(|p| matches!(p, Primitive::Stroke { role: PrimitiveRole::Selection, .. })).count();
        let grips = frame.primitives.iter().filter(|p| matches!(p, Primitive::Marker { kind: MarkerKind::Grip, .. })).count();
        let snaps = frame.primitives.iter().filter(|p| matches!(p, Primitive::Marker { kind: MarkerKind::SnapEndpoint, .. })).count();
        assert_eq!(sel, 1);
        assert_eq!(grips, 3, "line has start/mid/end grips");
        assert_eq!(snaps, 1);
        let _ = ids;
        let svg = frame.to_svg();
        assert!(svg.contains("#0078D7"), "selection color in svg");
    }

    #[test]
    fn test_fills_in_frame_and_paint() {
        let mut doc = Document::new("fills".to_string());
        let solid = make_solid(
            &[Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0), Point::new2d(10.0, 10.0), Point::new2d(0.0, 10.0)],
            (10, 200, 30),
        )
        .unwrap();
        doc.add_entity(solid);
        let hatch = make_hatch(&[Point::new2d(20.0, 0.0), Point::new2d(40.0, 0.0), Point::new2d(40.0, 20.0)], (200, 10, 10));
        if let Some(h) = hatch {
            doc.add_entity(h);
        }
        let mut opts = FrameOptions::new(300, 200);
        opts.viewport = Viewport::from_extents(ViewRect::new(0.0, 0.0, 40.0, 20.0), 300.0, 200.0, 0.0);
        let frame = build_frame(&doc, &opts);
        let fills: Vec<&Primitive> = frame.primitives.iter().filter(|p| matches!(p, Primitive::Fill { .. })).collect();
        assert_eq!(fills.len(), 2);
        assert!(frame.to_svg().contains("#0AC81E"));

        // paint 到记录型 Renderer：背景清屏 + 填充扫描线 + present
        struct Rec { cleared: Option<(u8, u8, u8)>, lines: usize, presented: bool }
        impl Renderer for Rec {
            fn initialize(&mut self) -> Result<(), String> { Ok(()) }
            fn clear(&mut self, color: (u8, u8, u8)) { self.cleared = Some(color); }
            fn draw_line(&mut self, _x1: f64, _y1: f64, _x2: f64, _y2: f64, _style: &RenderStyle) { self.lines += 1; }
            fn draw_circle(&mut self, _cx: f64, _cy: f64, _r: f64, _style: &RenderStyle) {}
            fn draw_arc(&mut self, _cx: f64, _cy: f64, _r: f64, _s: f64, _e: f64, _style: &RenderStyle) {}
            fn draw_polyline(&mut self, _points: &[(f64, f64)], _style: &RenderStyle) {}
            fn draw_point(&mut self, _x: f64, _y: f64, _size: f64, _style: &RenderStyle) {}
            fn draw_text(&mut self, _x: f64, _y: f64, _text: &str, _size: f64, _rotation: f64, _style: &RenderStyle) {}
            fn draw_text_enhanced(&mut self, _x: f64, _y: f64, _text: &str, _font: &str, _size: f64, _rot: f64, _wf: f64, _style: &RenderStyle, _b: bool, _i: bool, _u: bool, _a: i32) {}
            fn present(&mut self) { self.presented = true; }
            fn flush(&mut self) {}
        }
        let mut rec = Rec { cleared: None, lines: 0, presented: false };
        frame.paint(&mut rec);
        assert_eq!(rec.cleared, Some((255, 255, 255)));
        assert!(rec.presented);
        assert!(rec.lines > 100, "solid fills decomposed into scanlines, got {}", rec.lines);
    }

    #[test]
    fn test_grip_points_variants() {
        let c = make_circle(Point::new2d(0.0, 0.0), 10.0);
        assert_eq!(grip_points(&c).len(), 5);
        let e = Entity::new(EntityType::Point, EntityGeometry::Point(Point::new2d(3.0, 4.0)));
        assert_eq!(grip_points(&e).len(), 1);
        let l = make_line(Point::new2d(0.0, 0.0), Point::new2d(10.0, 0.0));
        assert_eq!(grip_points(&l).len(), 3);
    }

    #[test]
    fn test_frame_options_json_roundtrip() {
        let mut o = FrameOptions::new(640, 480);
        o.show_grid = true;
        o.snap_marker = Some(SnapMarker::new(1.0, 2.0, MarkerKind::SnapMidpoint));
        let json = serde_json::to_string(&o).unwrap();
        let back: FrameOptions = serde_json::from_str(&json).unwrap();
        assert_eq!(back, o);
        // 缺省字段可省略
        let minimal: FrameOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(minimal, FrameOptions::default());
    }
}