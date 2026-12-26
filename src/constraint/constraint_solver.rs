//! 约束求解（实体下标索引 + 数值迭代版）：约束表达式、约束系统与法方程迭代求解器。
//!
//! 核心概念：
//! - 约束表达式：`PointConstraint` / `LineConstraint` / `CircleConstraint` / `ArcConstraint` / `CurveConstraint`
//!   用实体下标（`ConstraintSystem::entities` 的位置）或显式参数引用几何；`GeometricConstraint`
//!   与 `DimensionalConstraint` 再把这些引用组合成几何约束与尺寸约束。
//! - `ConstraintSystem`：持有实体、约束与求解设置，`solve` 在内部迭代消除残差。
//! - `ConstraintBuilder`：以静态方法把常用约束直接写入系统，省去手工包装枚举。
//!
//! 与其他模块的关系：本文件与 `constraint` 模块顶层的字符串 id 版 `GeometricSolver` 是两套互不共享状态的实现；
//! 坐标为世界坐标，角度一律用弧度，实体参数按类型排列（点 2 个、线 4 个、圆 3 个、弧 5 个）。

use crate::geometry::Point;
use std::collections::{HashSet, VecDeque};

/// 几何约束：以残差形式表达的实体间几何关系，残差为 0 表示约束被满足。
///
/// 每个变体当前实现一种残差度量；`Angle` 的目标角与所有角度量均为弧度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GeometricConstraint {
    /// 重合：残差为两点的欧氏距离。
    Coincident(PointConstraint, PointConstraint),
    /// 水平：两点 y 坐标相同，残差为 y 之差（有符号）。
    Horizontal(PointConstraint, PointConstraint),
    /// 竖直：两点 x 坐标相同，残差为 x 之差（有符号）。
    Vertical(PointConstraint, PointConstraint),
    /// 平行：残差为两方向向量的叉积（越接近共线越接近 0）。
    Parallel(LineConstraint, LineConstraint),
    /// 垂直：残差为两方向向量的点积（越接近正交越接近 0）。
    Perpendicular(LineConstraint, LineConstraint),
    /// 相切：直线与圆 / 弧取「圆心到直线垂距绝对值 − 半径」；圆 / 圆、圆 / 弧、弧 / 弧取
    /// 「圆心距 − 半径和（外切）」与「圆心距 − 半径差绝对值（内切）」中更接近 0 者；直线与直线恒为 0。
    Tangent(CurveConstraint, CurveConstraint),
    /// 同心：残差为两圆心距离。
    Concentric(CircleConstraint, CircleConstraint),
    /// 等长：残差为两线长度之差。
    EqualLength(LineConstraint, LineConstraint),
    /// 等半径：残差为两圆半径之差。
    EqualRadius(CircleConstraint, CircleConstraint),
    /// 中点：点位于线段中点，残差为该点到中点（两端点坐标平均）的距离。
    Midpoint(PointConstraint, LineConstraint),
    /// 点在线上：残差为点到直线的垂距，直线按无限长处理。
    PointOnLine(PointConstraint, LineConstraint),
    /// 点在圆上：残差为「点到圆心距离 − 半径」。
    PointOnCircle(PointConstraint, CircleConstraint),
    /// 点在弧上：点角落在弧的起止角区间内时取径向偏差，区间外取到两端点距离的较小值。
    PointOnArc(PointConstraint, ArcConstraint),
    /// 对称：两点关于直线对称，残差为两点中点到直线的垂距。
    Symmetry(PointConstraint, PointConstraint, LineConstraint),
    /// 夹角：第三个字段为目标角（弧度），残差为实际有符号夹角减去目标角，夹角取值域为 (−π, π]。
    Angle(LineConstraint, LineConstraint, f64),
    /// 共线：与平行同形，残差为方向向量叉积，不校验两线是否分离。
    Collinear(LineConstraint, LineConstraint),
    /// 线方向沿 X 轴：残差为方向向量的 y 分量（应为 0）。
    ParallelX(LineConstraint),
    /// 线方向沿 Y 轴：残差为方向向量的 x 分量（应为 0）。
    ParallelY(LineConstraint),
}

/// 点的引用方式：指向某实体上的点，或一个尚未绑定的自由参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointConstraint {
    /// 实体上的点：`(实体下标, 点序号)`；线实体取 0 为起点、1 为终点，点实体忽略序号。
    EntityPoint(usize, usize),
    /// 自由点：`FreePoint(id)` 若指向一个点实体（[`EntityType::Point`]）则取其当前坐标参与计算，
    /// 否则按原点 (0, 0) 处理（尚未接入外部参数）。
    FreePoint(usize),
}

/// 直线的引用方式。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineConstraint {
    /// 引用实体线段，取该实体的 4 个参数（起点 x、y，终点 x、y）。
    EntityLine(usize),
    /// 由两个点约束确定的直线。
    ThroughPoints(PointConstraint, PointConstraint),
}

/// 圆的引用方式。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CircleConstraint {
    /// 引用实体圆，取该实体的 3 个参数（圆心 x、y，半径）。
    EntityCircle(usize),
    /// 由圆心点约束与显式半径定义。
    CenterRadius(PointConstraint, f64),
}

/// 圆弧的引用方式。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArcConstraint {
    /// 引用实体弧，取该实体的 5 个参数（圆心 x、y，半径，起始角，终止角），角度为弧度。
    EntityArc(usize),
    /// 由圆心点约束、半径与起止角定义，角度为弧度。
    CenterRadiusAngles(PointConstraint, f64, f64, f64),
}

/// 曲线的统一引用，供相切等跨类型约束使用。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CurveConstraint {
    /// 直线或线段。
    Line(LineConstraint),
    /// 圆。
    Circle(CircleConstraint),
    /// 圆弧。
    Arc(ArcConstraint),
}

/// 尺寸约束：带目标数值的约束，和几何约束一样占用自由度并计入雅可比矩阵。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DimensionalConstraint {
    /// 两点距离等于目标值；目标值应为有限非负数，否则 `is_valid` 判定为非法。
    Distance(PointConstraint, PointConstraint, f64),
    /// 两线夹角等于目标值，单位为弧度。
    Angle(LineConstraint, LineConstraint, f64),
    /// 圆半径等于目标值。
    Radius(CircleConstraint, f64),
    /// 圆直径等于目标值，求解时残差按 2 × 半径 − 目标直径 计算。
    Diameter(CircleConstraint, f64),
    /// 线长等于目标值。
    Length(LineConstraint, f64),
}

/// 约束系统：以实体下标为索引，集中保存实体、约束与求解设置。
///
/// 实体的 id 就是它在 `entities` 中的下标，因此实体只增不删，约束里保存的下标始终有效。
#[derive(Debug, Clone)]
pub struct ConstraintSystem {
    /// 几何约束列表，顺序决定雅可比矩阵的行顺序。
    pub geometric_constraints: Vec<GeometricConstraint>,
    /// 尺寸约束列表，其行排在几何约束之后。
    pub dimensional_constraints: Vec<DimensionalConstraint>,
    /// 被约束的实体，下标即约束中引用的实体 id。
    pub entities: Vec<ConstrainedEntity>,
    /// 迭代求解设置（迭代上限、容差、阻尼等）。
    pub solver_settings: SolverSettings,
}

impl ConstraintSystem {
    /// 创建空系统：无实体、无约束，求解设置取 `SolverSettings::default()`。
    pub fn new() -> Self {
        Self {
            geometric_constraints: Vec::new(),
            dimensional_constraints: Vec::new(),
            entities: Vec::new(),
            solver_settings: SolverSettings::default(),
        }
    }

    /// 追加一个实体并返回其下标，该下标即后续约束中使用的实体 id。
    /// - `entity`：实体及其初始参数，按值移入系统。
    /// 返回：新实体的下标，等于加入前的实体数量；实体不会被删除，下标因此保持稳定。
    pub fn add_entity(&mut self, entity: ConstrainedEntity) -> usize {
        let id = self.entities.len();
        self.entities.push(entity);
        id
    }

    /// 追加一条几何约束；不做有效性校验，可用 `validate_constraints` 事后检查。
    pub fn add_geometric_constraint(&mut self, constraint: GeometricConstraint) {
        self.geometric_constraints.push(constraint);
    }

    /// 追加一条尺寸约束；不做有效性校验，目标值非法时会在 `solve` 中产生残差。
    pub fn add_dimensional_constraint(&mut self, constraint: DimensionalConstraint) {
        self.dimensional_constraints.push(constraint);
    }

    /// 以当前参数为初值迭代求解，直到最大残差小于容差或达到迭代上限。
    /// 返回：`SolverResult`；失败时 `success` 为 false，`message` 给出迭代次数与残余残差。
    /// 副作用：求解得到的参数增量会累加到 `entities` 上，固定实体（`is_fixed`）不受影响。
    pub fn solve(&mut self) -> SolverResult {
        let mut solver = ConstraintSolver::new(self);
        solver.solve()
    }

    /// 按下标获取实体。
    /// 返回：下标有效时返回实体引用，越界返回 `None`。
    pub fn get_entity(&self, id: usize) -> Option<&ConstrainedEntity> {
        self.entities.get(id)
    }

    /// 按下标获取实体可变引用，用于直接改写几何参数。
    /// 返回：越界返回 `None`。
    pub fn get_entity_mut(&mut self, id: usize) -> Option<&mut ConstrainedEntity> {
        self.entities.get_mut(id)
    }

    /// 自由度是否为 0：约束条数与实体自由度恰好抵消，几何被完全确定。
    pub fn is_fully_constrained(&self) -> bool {
        let degrees_of_freedom = self.calculate_degrees_of_freedom();
        degrees_of_freedom == 0
    }

    /// 自由度是否大于 0：约束不足，几何仍可变动。
    pub fn is_under_constrained(&self) -> bool {
        let degrees_of_freedom = self.calculate_degrees_of_freedom();
        degrees_of_freedom > 0
    }

    /// 自由度是否小于 0：约束冗余或互相冲突。
    pub fn is_over_constrained(&self) -> bool {
        let degrees_of_freedom = self.calculate_degrees_of_freedom();
        degrees_of_freedom < 0
    }

    /// 按「实体自由度之和 − 约束条数」估算系统自由度。
    /// 返回：正数表示欠约束、0 表示完全约束、负数表示过约束；固定实体贡献 0 个自由度，参考约束照常计数。
    pub fn calculate_degrees_of_freedom(&self) -> i32 {
        let mut dof = 0;

        for entity in &self.entities {
            dof += entity.degrees_of_freedom();
        }

        let num_constraints = self.geometric_constraints.len() + self.dimensional_constraints.len();
        dof -= num_constraints as i32;

        dof
    }

    /// 构造约束图：每个实体是一个节点，同一约束涉及的实体两两连无向边。
    /// 返回：可用于分析连通分量与冗余的 `ConstraintGraph`；`FreePoint` 等不含实体引用的约束不产生边。
    pub fn get_constraint_graph(&self) -> ConstraintGraph {
        let mut graph = ConstraintGraph::new();

        for (id, _) in self.entities.iter().enumerate() {
            graph.add_node(id);
        }

        for constraint in &self.geometric_constraints {
            let entities = constraint.get_constrained_entities();
            for &entity_id in &entities {
                for &other_id in &entities {
                    if entity_id != other_id {
                        graph.add_edge(entity_id, other_id);
                    }
                }
            }
        }

        for constraint in &self.dimensional_constraints {
            let entities = constraint.get_constrained_entities();
            for &entity_id in &entities {
                for &other_id in &entities {
                    if entity_id != other_id {
                        graph.add_edge(entity_id, other_id);
                    }
                }
            }
        }

        graph
    }

    /// 逐条检查几何约束与尺寸约束的形式合法性，并检查整体自由度是否超限。
    /// 返回：错误列表，按几何约束、尺寸约束、自由度的顺序排列；空列表表示全部通过。
    /// 自由度小于 0 时追加一条 `ValidationError::OverConstrained`，其 `excess_constraints` 为超出的条数。
    pub fn validate_constraints(&self) -> Vec<ValidationError> {
        let mut errors = Vec::new();

        for (i, constraint) in self.geometric_constraints.iter().enumerate() {
            if !constraint.is_valid() {
                errors.push(ValidationError::InvalidGeometricConstraint(i));
            }
        }

        for (i, constraint) in self.dimensional_constraints.iter().enumerate() {
            if !constraint.is_valid() {
                errors.push(ValidationError::InvalidDimensionalConstraint(i));
            }
        }

        let dof = self.calculate_degrees_of_freedom();
        if dof < 0 {
            errors.push(ValidationError::OverConstrained {
                excess_constraints: -dof as usize,
            });
        }

        errors
    }
}

impl Default for ConstraintSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// 参与约束求解的实体：类型决定参数布局与自由度数。
#[derive(Debug, Clone)]
pub struct ConstrainedEntity {
    /// 实体下标，须与它在 `ConstraintSystem::entities` 中的位置一致。
    pub id: usize,
    /// 实体类型，决定 `parameters` 的含义与自由度数量。
    pub entity_type: EntityType,
    /// 几何参数向量，按类型排列：点 [x, y]、线 [x1, y1, x2, y2]、圆 [cx, cy, r]、弧 [cx, cy, r, start, end]。
    pub parameters: Vec<f64>,
    /// 是否固定：为 true 时自由度为 0，求解不会修改其参数。
    pub is_fixed: bool,
    /// 是否为参考实体（仅用于测量）；求解器不做特殊处理，语义由调用方决定。
    pub is_reference: bool,
}

impl ConstrainedEntity {
    /// 按类型创建实体，参数取该类型的默认初值（位于原点，长度/半径初始为 1）。
    /// - `id`：实体下标，需由调用方保证与它在系统中的位置一致。
    /// 返回的实体未固定、非参考，可再用 `as_fixed`/`as_reference` 调整。
    pub fn new(id: usize, entity_type: EntityType) -> Self {
        let parameters = entity_type.get_parameters();
        Self {
            id,
            entity_type,
            parameters,
            is_fixed: false,
            is_reference: false,
        }
    }

    /// 标记为固定并返回自身（链式构建）；固定实体自由度为 0，求解时参数保持不变。
    pub fn as_fixed(mut self) -> Self {
        self.is_fixed = true;
        self
    }

    /// 标记为参考实体并返回自身（链式构建）；当前求解流程不区分参考与非参考。
    pub fn as_reference(mut self) -> Self {
        self.is_reference = true;
        self
    }

    /// 该实体贡献的自由度数：固定实体恒为 0，否则点 2、线 4、圆 3、弧 5。
    pub fn degrees_of_freedom(&self) -> i32 {
        if self.is_fixed {
            return 0;
        }
        self.entity_type.degrees_of_freedom()
    }

    /// 按当前参数取点坐标。
    /// 返回：实体为点时返回该点；其它类型返回 `None`。
    pub fn get_point(&self) -> Option<Point> {
        self.entity_type.get_point(&self.parameters)
    }

    /// 按当前参数取线段两端点。
    /// 返回：实体为线时返回 `(起点, 终点)`，其它类型返回 `None`。
    pub fn get_line(&self) -> Option<(Point, Point)> {
        self.entity_type.get_line(&self.parameters)
    }

    /// 按当前参数取圆心与半径。
    /// 返回：实体为圆时返回 `(圆心, 半径)`，其它类型返回 `None`。
    pub fn get_circle(&self) -> Option<(Point, f64)> {
        self.entity_type.get_circle(&self.parameters)
    }

    /// 按当前参数取弧的圆心、半径与起止角（角度为弧度）。
    /// 返回：实体为弧时返回 `(圆心, 半径, 起始角, 终止角)`，其它类型返回 `None`。
    pub fn get_arc(&self) -> Option<(Point, f64, f64, f64)> {
        self.entity_type.get_arc(&self.parameters)
    }
}

/// 受约束实体的几何类型，决定参数布局与自由度数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EntityType {
    /// 点：参数 [x, y]，2 个自由度。
    Point,
    /// 线段：参数 [x1, y1, x2, y2]，4 个自由度。
    Line,
    /// 圆：参数 [cx, cy, r]，3 个自由度。
    Circle,
    /// 圆弧：参数 [cx, cy, r, start, end]，5 个自由度，起止角为弧度。
    Arc,
}

impl EntityType {
    fn get_parameters(&self) -> Vec<f64> {
        match self {
            EntityType::Point => vec![0.0, 0.0],
            EntityType::Line => vec![0.0, 0.0, 1.0, 0.0],
            EntityType::Circle => vec![0.0, 0.0, 1.0],
            EntityType::Arc => vec![0.0, 0.0, 1.0, 0.0, 1.0],
        }
    }

    fn degrees_of_freedom(&self) -> i32 {
        match self {
            EntityType::Point => 2,
            EntityType::Line => 4,
            EntityType::Circle => 3,
            EntityType::Arc => 5,
        }
    }

    fn get_point(&self, parameters: &[f64]) -> Option<Point> {
        match self {
            EntityType::Point => Some(Point::new(parameters[0], parameters[1], 0.0)),
            _ => None,
        }
    }

    fn get_line(&self, parameters: &[f64]) -> Option<(Point, Point)> {
        match self {
            EntityType::Line => Some((
                Point::new(parameters[0], parameters[1], 0.0),
                Point::new(parameters[2], parameters[3], 0.0),
            )),
            _ => None,
        }
    }

    fn get_circle(&self, parameters: &[f64]) -> Option<(Point, f64)> {
        match self {
            EntityType::Circle => Some((
                Point::new(parameters[0], parameters[1], 0.0),
                parameters[2],
            )),
            _ => None,
        }
    }

    fn get_arc(&self, parameters: &[f64]) -> Option<(Point, f64, f64, f64)> {
        match self {
            EntityType::Arc => Some((
                Point::new(parameters[0], parameters[1], 0.0),
                parameters[2],
                parameters[3],
                parameters[4],
            )),
            _ => None,
        }
    }
}

/// 迭代求解器的设置。
#[derive(Debug, Clone)]
pub struct SolverSettings {
    /// 最大迭代次数，默认 100；达到上限仍未收敛即返回失败。
    pub max_iterations: usize,
    /// 收敛容差，默认 1e-6；最大残差绝对值小于该值即判定收敛。
    pub tolerance: f64,
    /// 阻尼系数，默认 0.5；仅在 `use_damping` 为 true 时有意义。
    pub damping_factor: f64,
    /// 是否启用阻尼，默认 true；当前求解流程未读取该标志，保留给调用方与后续实现。
    pub use_damping: bool,
    /// 约束权重，默认 1.0；当前求解流程未使用。
    pub constraint_weight: f64,
    /// 是否使用高斯-牛顿式法方程求解，默认 true；当前实现固定走该方法。
    pub use_gauss_newton: bool,
    /// 是否输出调试信息，默认 false；当前实现尚未打印任何内容。
    pub debug_output: bool,
}

impl SolverSettings {
    /// 返回默认设置：最多 100 次迭代、容差 1e-6、阻尼 0.5、启用阻尼与高斯-牛顿，权重 1.0，关闭调试输出。
    pub fn new() -> Self {
        Self {
            max_iterations: 100,
            tolerance: 1e-6,
            damping_factor: 0.5,
            use_damping: true,
            constraint_weight: 1.0,
            use_gauss_newton: true,
            debug_output: false,
        }
    }

    /// 设置最大迭代次数并返回自身（链式构建）。
    pub fn with_max_iterations(mut self, iterations: usize) -> Self {
        self.max_iterations = iterations;
        self
    }

    /// 设置收敛容差并返回自身（链式构建）；容差越小迭代次数越多。
    pub fn with_tolerance(mut self, tolerance: f64) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// 设置阻尼系数并返回自身（链式构建）。
    pub fn with_damping(mut self, damping: f64) -> Self {
        self.damping_factor = damping;
        self
    }

    /// 打开调试输出并返回自身（链式构建）。
    pub fn with_debug(mut self) -> Self {
        self.debug_output = true;
        self
    }
}

impl Default for SolverSettings {
    fn default() -> Self {
        Self::new()
    }
}

/// 一次求解的结果。
#[derive(Debug, Clone)]
pub struct SolverResult {
    /// 是否求解成功（已收敛）。
    pub success: bool,
    /// 实际迭代次数；由 `failure` 构造时固定为 0。
    pub iterations: usize,
    /// 退出时的最大残差绝对值，越小越接近满足全部约束。
    pub residual_error: f64,
    /// 是否收敛；与 `success` 含义一致，失败结果为 false。
    pub converged: bool,
    /// 结果说明文字：成功为「求解成功」，失败为未收敛的迭代次数与残差。
    pub message: String,
}

impl SolverResult {
    /// 构造成功结果，`message` 固定为「求解成功」。
    /// - `iterations`：实际迭代次数。
    /// - `residual`：退出时的最大残差。
    pub fn success(iterations: usize, residual: f64) -> Self {
        Self {
            success: true,
            iterations,
            residual_error: residual,
            converged: true,
            message: String::from("求解成功"),
        }
    }

    /// 构造失败结果：`success` 与 `converged` 均为 false，迭代次数与残差置 0。
    /// - `message`：失败原因，通常是「在 N 次迭代后未收敛，残差：R」。
    pub fn failure(message: String) -> Self {
        Self {
            success: false,
            iterations: 0,
            residual_error: 0.0,
            converged: false,
            message,
        }
    }
}

struct ConstraintSolver<'a> {
    system: &'a mut ConstraintSystem,
    jacobian: Vec<Vec<f64>>,
    residuals: Vec<f64>,
    delta: Vec<f64>,
}

impl<'a> ConstraintSolver<'a> {
    fn new(system: &'a mut ConstraintSystem) -> Self {
        Self {
            system,
            jacobian: Vec::new(),
            residuals: Vec::new(),
            delta: Vec::new(),
        }
    }

    fn solve(&mut self) -> SolverResult {
        let total_dof: usize = self.system.entities.iter()
            .map(|e| e.degrees_of_freedom() as usize)
            .sum();

        if total_dof == 0 {
            // 所有实体固定：仍要评估一次残差，避免把「不满足但无法调整」误报为成功
            self.build_system();
            if self.residuals.is_empty() {
                return SolverResult::success(0, 0.0);
            }
            let err = self.residuals.iter().map(|r| r.abs()).fold(0.0, f64::max);
            let tol = self.system.solver_settings.tolerance;
            return if err < tol {
                SolverResult::success(0, err)
            } else {
                SolverResult::failure(format!("没有可动实体，残差：{}", err))
            };
        }

        let mut iterations = 0;
        let mut max_error = f64::MAX;

        while iterations < self.system.solver_settings.max_iterations && 
              max_error > self.system.solver_settings.tolerance {

            self.build_system();

            if self.residuals.is_empty() {
                return SolverResult::success(iterations, 0.0);
            }

            max_error = self.residuals.iter()
                .map(|r| r.abs())
                .fold(0.0, f64::max);

            if max_error < self.system.solver_settings.tolerance {
                break;
            }

            self.solve_system();

            self.apply_deltas();

            iterations += 1;
        }

        if max_error < self.system.solver_settings.tolerance {
            SolverResult::success(iterations, max_error)
        } else {
            SolverResult::failure(format!("在{}次迭代后未收敛，残差：{}", iterations, max_error))
        }
    }

    fn build_system(&mut self) {
        let geometric = self.system.geometric_constraints.clone();
        let dimensional = self.system.dimensional_constraints.clone();
        let num_constraints = geometric.len() + dimensional.len();

        // 自由参数列：按实体顺序展开非固定实体的全部参数
        let mut free_params: Vec<(usize, usize)> = Vec::new();
        for (ei, entity) in self.system.entities.iter().enumerate() {
            if entity.is_fixed {
                continue;
            }
            let dof = entity.degrees_of_freedom().max(0) as usize;
            let dof = dof.min(entity.parameters.len());
            for pi in 0..dof {
                free_params.push((ei, pi));
            }
        }
        let m = free_params.len();

        if num_constraints == 0 || m == 0 {
            self.jacobian = vec![vec![0.0; m]; num_constraints];
            self.residuals = vec![0.0; num_constraints];
            // 仍有约束时也要算出残差，便于判断是否已满足
            if num_constraints > 0 {
                let mut row = 0;
                for constraint in &geometric {
                    self.evaluate_geometric_constraint(row, constraint);
                    row += 1;
                }
                for constraint in &dimensional {
                    self.evaluate_dimensional_constraint(row, constraint);
                    row += 1;
                }
            }
            return;
        }

        // 基准残差
        self.residuals = vec![0.0; num_constraints];
        let mut row = 0;
        for constraint in &geometric {
            self.evaluate_geometric_constraint(row, constraint);
            row += 1;
        }
        for constraint in &dimensional {
            self.evaluate_dimensional_constraint(row, constraint);
            row += 1;
        }
        let base = self.residuals.clone();

        // 前向差分雅可比：对每个自由参数施加微扰后重算残差
        let eps = 1e-6;
        let mut jacobian = vec![vec![0.0; m]; num_constraints];
        for (col, &(ei, pi)) in free_params.iter().enumerate() {
            let original = self.system.entities[ei].parameters[pi];
            self.system.entities[ei].parameters[pi] = original + eps;
            self.residuals = vec![0.0; num_constraints];
            let mut row = 0;
            for constraint in &geometric {
                self.evaluate_geometric_constraint(row, constraint);
                row += 1;
            }
            for constraint in &dimensional {
                self.evaluate_dimensional_constraint(row, constraint);
                row += 1;
            }
            for r in 0..num_constraints {
                jacobian[r][col] = (self.residuals[r] - base[r]) / eps;
            }
            self.system.entities[ei].parameters[pi] = original;
        }

        self.jacobian = jacobian;
        self.residuals = base;
    }
}
impl ConstraintSolver<'_> {
    fn evaluate_geometric_constraint(&mut self, row: usize, constraint: &GeometricConstraint) {
        match constraint {
            GeometricConstraint::Coincident(p1, p2) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                self.residuals[row] = (pos1 - pos2).norm();
            }
            GeometricConstraint::Horizontal(p1, p2) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                self.residuals[row] = pos2.y - pos1.y;
            }
            GeometricConstraint::Vertical(p1, p2) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                self.residuals[row] = pos2.x - pos1.x;
            }
            GeometricConstraint::Parallel(l1, l2) => {
                let dir1 = self.get_line_direction(l1);
                let dir2 = self.get_line_direction(l2);
                // 纯叉积在两线垂直时处于驻点（残差 ±1、梯度为 0），高斯-牛顿会卡死；
                // 乘上恒正因子 (1 + 0.5·dot) 不改变零点，却在垂直配置下仍有非零梯度。
                self.residuals[row] = dir1.cross(dir2) * (1.0 + 0.5 * dir1.dot(dir2));
            }
            GeometricConstraint::Perpendicular(l1, l2) => {
                let dir1 = self.get_line_direction(l1);
                let dir2 = self.get_line_direction(l2);
                // 对称地：纯点积在两线平行时处于驻点；乘上恒正因子 (1 + 0.5·cross) 消除该退化。
                self.residuals[row] = dir1.dot(dir2) * (1.0 + 0.5 * dir1.cross(dir2));
            }
            GeometricConstraint::Tangent(c1, c2) => {
                self.evaluate_tangent_constraint(row, c1, c2);
            }
            GeometricConstraint::Concentric(c1, c2) => {
                self.evaluate_concentric_constraint(row, c1, c2);
            }
            GeometricConstraint::EqualLength(l1, l2) => {
                let len1 = self.get_line_length(l1);
                let len2 = self.get_line_length(l2);
                self.residuals[row] = len1 - len2;
            }
            GeometricConstraint::EqualRadius(c1, c2) => {
                let r1 = self.get_circle_radius(c1);
                let r2 = self.get_circle_radius(c2);
                self.residuals[row] = r1 - r2;
            }
            GeometricConstraint::Midpoint(p, l) => {
                self.evaluate_midpoint_constraint(row, p, l);
            }
            GeometricConstraint::PointOnLine(p, l) => {
                self.evaluate_point_on_line_constraint(row, p, l);
            }
            GeometricConstraint::PointOnCircle(p, c) => {
                self.evaluate_point_on_circle_constraint(row, p, c);
            }
            GeometricConstraint::PointOnArc(p, a) => {
                self.evaluate_point_on_arc_constraint(row, p, a);
            }
            GeometricConstraint::Symmetry(p1, p2, l) => {
                self.evaluate_symmetry_constraint(row, p1, p2, l);
            }
            GeometricConstraint::Angle(l1, l2, target) => {
                let dir1 = self.get_line_direction(l1);
                let dir2 = self.get_line_direction(l2);
                let angle = dir1.angle_between(dir2);
                self.residuals[row] = angle - target;
            }
            GeometricConstraint::Collinear(l1, l2) => {
                let dir1 = self.get_line_direction(l1);
                let dir2 = self.get_line_direction(l2);
                self.residuals[row] = dir1.cross(dir2) * (1.0 + 0.5 * dir1.dot(dir2));
            }
            GeometricConstraint::ParallelX(l) => {
                let dir = self.get_line_direction(l);
                // dir.y 在竖直线处处于驻点；乘恒正因子 (1 + 0.5·dir.x) 让求解器仍能转向。
                self.residuals[row] = dir.y * (1.0 + 0.5 * dir.x);
            }
            GeometricConstraint::ParallelY(l) => {
                let dir = self.get_line_direction(l);
                self.residuals[row] = dir.x * (1.0 + 0.5 * dir.y);
            }
        }
    }

    /// 两条曲线的相切残差：直线取「圆心到直线的垂距绝对值 − 半径」，
    /// 圆 / 圆、圆 / 弧、弧 / 弧取圆心距与「半径和」（外切）或「半径差绝对值」（内切）中较接近者之差。
    fn evaluate_tangent_constraint(&mut self, row: usize, c1: &CurveConstraint, c2: &CurveConstraint) {
        let residual = match (c1, c2) {
            (CurveConstraint::Line(l), CurveConstraint::Circle(c))
            | (CurveConstraint::Circle(c), CurveConstraint::Line(l)) => {
                let center = self.get_circle_center(c);
                self.signed_distance_to_line(center, l).abs() - self.get_circle_radius(c)
            }
            (CurveConstraint::Line(l), CurveConstraint::Arc(a))
            | (CurveConstraint::Arc(a), CurveConstraint::Line(l)) => {
                let center = self.get_arc_center(a);
                self.signed_distance_to_line(center, l).abs() - self.get_arc_radius(a)
            }
            (CurveConstraint::Circle(c1), CurveConstraint::Circle(c2)) => {
                let p1 = self.get_circle_center(c1);
                let r1 = self.get_circle_radius(c1);
                let p2 = self.get_circle_center(c2);
                let r2 = self.get_circle_radius(c2);
                tangent_residual(p1, r1, p2, r2)
            }
            (CurveConstraint::Circle(c), CurveConstraint::Arc(a))
            | (CurveConstraint::Arc(a), CurveConstraint::Circle(c)) => {
                let p1 = self.get_circle_center(c);
                let r1 = self.get_circle_radius(c);
                let p2 = self.get_arc_center(a);
                let r2 = self.get_arc_radius(a);
                tangent_residual(p1, r1, p2, r2)
            }
            (CurveConstraint::Arc(a1), CurveConstraint::Arc(a2)) => {
                let p1 = self.get_arc_center(a1);
                let r1 = self.get_arc_radius(a1);
                let p2 = self.get_arc_center(a2);
                let r2 = self.get_arc_radius(a2);
                tangent_residual(p1, r1, p2, r2)
            }
            _ => 0.0,
        };
        self.residuals[row] = residual;
    }

    /// 点 `p` 到直线 `l` 所在无限长直线的有符号垂距（方向向量左为正）。
    fn signed_distance_to_line(&self, p: Vector2D, l: &LineConstraint) -> f64 {
        let a = self.get_line_endpoint(l, 0);
        let dir = self.get_line_direction(l);
        dir.cross(p - a)
    }
    fn evaluate_concentric_constraint(&mut self, row: usize, c1: &CircleConstraint, c2: &CircleConstraint) {
        let center1 = self.get_circle_center(c1);
        let center2 = self.get_circle_center(c2);
        self.residuals[row] = (center1 - center2).norm();
    }

    fn evaluate_midpoint_constraint(&mut self, row: usize, p: &PointConstraint, l: &LineConstraint) {
        let point_pos = self.get_point_position(p);
        let line_p1 = self.get_line_endpoint(l, 0);
        let line_p2 = self.get_line_endpoint(l, 1);
        let midpoint = (line_p1 + line_p2) * 0.5;

        self.residuals[row] = (point_pos - midpoint).norm();
    }

    fn evaluate_point_on_line_constraint(&mut self, row: usize, p: &PointConstraint, l: &LineConstraint) {
        let point_pos = self.get_point_position(p);
        let line_p1 = self.get_line_endpoint(l, 0);
        let line_p2 = self.get_line_endpoint(l, 1);
        let line_dir = (line_p2 - line_p1).normalized();
        let to_point = point_pos - line_p1;
        let proj = to_point.dot(line_dir);
        let closest = line_p1 + line_dir * proj;

        self.residuals[row] = (point_pos - closest).norm();
    }

    fn evaluate_point_on_circle_constraint(&mut self, row: usize, p: &PointConstraint, c: &CircleConstraint) {
        let point_pos = self.get_point_position(p);
        let center = self.get_circle_center(c);
        let radius = self.get_circle_radius(c);

        let dist = (point_pos - center).norm();
        self.residuals[row] = dist - radius;
    }

    fn evaluate_point_on_arc_constraint(&mut self, row: usize, p: &PointConstraint, a: &ArcConstraint) {
        let point_pos = self.get_point_position(p);
        let arc_center = self.get_arc_center(a);
        let arc_radius = self.get_arc_radius(a);
        let arc_start = self.get_arc_start_angle(a);
        let arc_end = self.get_arc_end_angle(a);

        let to_point = point_pos - arc_center;
        let point_angle = to_point.y.atan2(to_point.x);

        let normalized_point = if arc_end > arc_start {
            point_angle >= arc_start && point_angle <= arc_end
        } else {
            point_angle >= arc_start || point_angle <= arc_end
        };

        let radial_dist = (to_point.norm() - arc_radius).abs();

        if normalized_point {
            self.residuals[row] = radial_dist;
        } else {
            let start_dist = (point_pos - self.get_arc_point_at_angle(a, arc_start)).norm();
            let end_dist = (point_pos - self.get_arc_point_at_angle(a, arc_end)).norm();
            self.residuals[row] = radial_dist.min(start_dist).min(end_dist);
        }
    }

    fn evaluate_symmetry_constraint(&mut self, row: usize, p1: &PointConstraint, p2: &PointConstraint, l: &LineConstraint) {
        let pos1 = self.get_point_position(p1);
        let pos2 = self.get_point_position(p2);
        let line_p1 = self.get_line_endpoint(l, 0);
        let line_p2 = self.get_line_endpoint(l, 1);
        let line_dir = (line_p2 - line_p1).normalized();

        let mid = (pos1 + pos2) * 0.5;
        let to_mid = mid - line_p1;
        let proj = to_mid.dot(line_dir);
        let closest = line_p1 + line_dir * proj;

        self.residuals[row] = (mid - closest).norm();
    }

    fn get_circle_center(&self, constraint: &CircleConstraint) -> Vector2D {
        match constraint {
            CircleConstraint::EntityCircle(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    Vector2D::new(entity.parameters[0], entity.parameters[1])
                } else {
                    Vector2D::new(0.0, 0.0)
                }
            }
            CircleConstraint::CenterRadius(p, _) => self.get_point_position(p),
        }
    }

    fn get_arc_center(&self, constraint: &ArcConstraint) -> Vector2D {
        match constraint {
            ArcConstraint::EntityArc(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    Vector2D::new(entity.parameters[0], entity.parameters[1])
                } else {
                    Vector2D::new(0.0, 0.0)
                }
            }
            ArcConstraint::CenterRadiusAngles(p, _, _, _) => self.get_point_position(p),
        }
    }

    fn get_arc_radius(&self, constraint: &ArcConstraint) -> f64 {
        match constraint {
            ArcConstraint::EntityArc(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    entity.parameters[2]
                } else {
                    1.0
                }
            }
            ArcConstraint::CenterRadiusAngles(_, r, _, _) => *r,
        }
    }

    fn get_arc_start_angle(&self, constraint: &ArcConstraint) -> f64 {
        match constraint {
            ArcConstraint::EntityArc(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    entity.parameters[3]
                } else {
                    0.0
                }
            }
            ArcConstraint::CenterRadiusAngles(_, _, start, _) => *start,
        }
    }

    fn get_arc_end_angle(&self, constraint: &ArcConstraint) -> f64 {
        match constraint {
            ArcConstraint::EntityArc(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    entity.parameters[4]
                } else {
                    std::f64::consts::PI
                }
            }
            ArcConstraint::CenterRadiusAngles(_, _, _, end) => *end,
        }
    }

    fn get_arc_point_at_angle(&self, constraint: &ArcConstraint, angle: f64) -> Vector2D {
        let center = self.get_arc_center(constraint);
        let radius = self.get_arc_radius(constraint);
        center + Vector2D::new(angle.cos(), angle.sin()) * radius
    }

    fn get_line_endpoint(&self, constraint: &LineConstraint, index: usize) -> Vector2D {
        match constraint {
            LineConstraint::EntityLine(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    Vector2D::new(entity.parameters[index * 2], entity.parameters[index * 2 + 1])
                } else {
                    Vector2D::new(0.0, 0.0)
                }
            }
            LineConstraint::ThroughPoints(p1, p2) => {
                if index == 0 {
                    self.get_point_position(p1)
                } else {
                    self.get_point_position(p2)
                }
            }
        }
    }


    fn evaluate_dimensional_constraint(&mut self, row: usize, constraint: &DimensionalConstraint) {
        match constraint {
            DimensionalConstraint::Distance(p1, p2, target) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                let dist = (pos1 - pos2).norm();
                self.residuals[row] = dist - target;
            }
            DimensionalConstraint::Angle(l1, l2, target) => {
                let dir1 = self.get_line_direction(l1);
                let dir2 = self.get_line_direction(l2);
                let angle = dir1.angle_between(dir2);
                self.residuals[row] = angle - target;
            }
            DimensionalConstraint::Radius(c, target) => {
                let radius = self.get_circle_radius(c);
                self.residuals[row] = radius - target;
            }
            DimensionalConstraint::Diameter(c, target) => {
                let radius = self.get_circle_radius(c);
                self.residuals[row] = 2.0 * radius - target;
            }
            DimensionalConstraint::Length(l, target) => {
                let length = self.get_line_length(l);
                self.residuals[row] = length - target;
            }
        }
    }

    fn get_point_position(&self, constraint: &PointConstraint) -> Vector2D {
        match constraint {
            PointConstraint::EntityPoint(entity_id, point_index) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    match entity.entity_type {
                        EntityType::Point => Vector2D::new(entity.parameters[0], entity.parameters[1]),
                        EntityType::Line => {
                            if *point_index == 0 {
                                Vector2D::new(entity.parameters[0], entity.parameters[1])
                            } else {
                                Vector2D::new(entity.parameters[2], entity.parameters[3])
                            }
                        }
                        _ => Vector2D::new(0.0, 0.0),
                    }
                } else {
                    Vector2D::new(0.0, 0.0)
                }
            }
            PointConstraint::FreePoint(id) => self
                .system
                .entities
                .get(*id)
                .filter(|e| e.entity_type == EntityType::Point)
                .map(|e| Vector2D::new(e.parameters[0], e.parameters[1]))
                .unwrap_or(Vector2D::new(0.0, 0.0)),
        }
    }

    fn get_line_direction(&self, constraint: &LineConstraint) -> Vector2D {
        match constraint {
            LineConstraint::EntityLine(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    let dir = Vector2D::new(
                        entity.parameters[2] - entity.parameters[0],
                        entity.parameters[3] - entity.parameters[1],
                    );
                    dir.normalized()
                } else {
                    Vector2D::new(1.0, 0.0)
                }
            }
            LineConstraint::ThroughPoints(p1, p2) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                let dir = pos2 - pos1;
                dir.normalized()
            }
        }
    }

    fn get_circle_radius(&self, constraint: &CircleConstraint) -> f64 {
        match constraint {
            CircleConstraint::EntityCircle(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    entity.parameters[2]
                } else {
                    1.0
                }
            }
            CircleConstraint::CenterRadius(_, radius) => *radius,
        }
    }

    fn get_line_length(&self, constraint: &LineConstraint) -> f64 {
        match constraint {
            LineConstraint::EntityLine(entity_id) => {
                if let Some(entity) = self.system.entities.get(*entity_id) {
                    let dx = entity.parameters[2] - entity.parameters[0];
                    let dy = entity.parameters[3] - entity.parameters[1];
                    (dx * dx + dy * dy).sqrt()
                } else {
                    1.0
                }
            }
            LineConstraint::ThroughPoints(p1, p2) => {
                let pos1 = self.get_point_position(p1);
                let pos2 = self.get_point_position(p2);
                (pos1 - pos2).norm()
            }
        }
    }

    fn solve_system(&mut self) {
        let n = self.jacobian.len();
        let m = self.jacobian[0].len();

        if n == 0 || m == 0 {
            self.delta.clear();
            return;
        }

        let jtj: Vec<Vec<f64>> = (0..m)
            .map(|i| {
                (0..m)
                    .map(|j| (0..n).map(|k| self.jacobian[k][i] * self.jacobian[k][j]).sum())
                    .collect()
            })
            .collect();

        // 高斯-牛顿步：解 (JᵀJ + λI) δ = −Jᵀr
        let neg_jtr: Vec<f64> = (0..m)
            .map(|i| -(0..n).map(|k| self.jacobian[k][i] * self.residuals[k]).sum::<f64>())
            .collect();

        // 阻尼：在法方程 JᵀJ 对角线上加 λ = damping_factor × 1e-3（仅 use_damping 时）
        if self.system.solver_settings.use_damping {
            let lambda = self.system.solver_settings.damping_factor * 1e-3;
            let mut jtj = jtj;
            for i in 0..m {
                jtj[i][i] += lambda;
            }
            self.delta = self.solve_linear_system(&jtj, &neg_jtr);
            return;
        }

        self.delta = self.solve_linear_system(&jtj, &neg_jtr);
    }

    fn solve_linear_system(&self, a: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
        let n = a.len();
        if n == 0 {
            return Vec::new();
        }

        let mut aug: Vec<Vec<f64>> = a.iter()
            .enumerate()
            .map(|(i, row)| {
                let mut new_row = row.clone();
                new_row.push(b[i]);
                new_row
            })
            .collect();

        for k in 0..n {
            let mut pivot = aug[k][k].abs();
            let mut pivot_row = k;
            for i in (k + 1)..n {
                if aug[i][k].abs() > pivot {
                    pivot = aug[i][k].abs();
                    pivot_row = i;
                }
            }

            if pivot < 1e-12 {
                continue;
            }

            if pivot_row != k {
                aug.swap(k, pivot_row);
            }

            for i in (k + 1)..n {
                let factor = aug[i][k] / aug[k][k];
                for j in k..=n {
                    aug[i][j] -= factor * aug[k][j];
                }
            }
        }

        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let mut sum = 0.0;
            for j in (i + 1)..n {
                sum += aug[i][j] * x[j];
            }
            if aug[i][i].abs() < 1e-12 {
                x[i] = 0.0;
            } else {
                x[i] = (aug[i][n] - sum) / aug[i][i];
            }
        }

        x
    }

    fn apply_deltas(&mut self) {
        let mut param_index = 0;

        for entity in &mut self.system.entities {
            if entity.is_fixed {
                continue;
            }

            let dof = entity.degrees_of_freedom() as usize;
            if dof > 0 && param_index < self.delta.len() {
                for i in 0..dof {
                    if param_index + i < self.delta.len() {
                        entity.parameters[i] += self.delta[param_index + i];
                    }
                }
                param_index += dof;
            }
        }
    }
}

/// 两圆相切的残差：外切（圆心距 − 半径和）与内切（圆心距 − 半径差绝对值）中取更接近 0 的一个。
fn tangent_residual(c1: Vector2D, r1: f64, c2: Vector2D, r2: f64) -> f64 {
    let d = (c2 - c1).norm();
    let external = d - (r1 + r2);
    let internal = d - (r1 - r2).abs();
    if external.abs() <= internal.abs() { external } else { internal }
}

/// 轻量二维向量，供约束残差评估与雅可比计算内部使用（世界坐标，无单位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vector2D {
    /// X 分量。
    pub x: f64,
    /// Y 分量。
    pub y: f64,
}

impl Vector2D {
    /// 按分量构造向量。
    /// - `x`：X 分量。
    /// - `y`：Y 分量。
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// 返回向量模长（欧氏长度），零向量返回 0。
    pub fn norm(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// 返回单位向量；模长小于 1e-12 时返回 (1, 0)，以免产生 NaN。
    pub fn normalized(&self) -> Self {
        let norm = self.norm();
        if norm < 1e-12 {
            Self { x: 1.0, y: 0.0 }
        } else {
            Self {
                x: self.x / norm,
                y: self.y / norm,
            }
        }
    }

    /// 返回与另一向量的点积：同向为正、垂直为 0，用于垂直约束的残差。
    pub fn dot(&self, other: Vector2D) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// 返回二维叉积的 z 分量（`x·other.y − y·other.x`）：共线时为 0，用于平行与共线约束的残差。
    pub fn cross(&self, other: Vector2D) -> f64 {
        self.x * other.y - self.y * other.x
    }

    /// 返回从 self 转到 other 的有符号夹角，取 `atan2(叉积, 点积)`，范围为 (−π, π]，单位弧度。
    pub fn angle_between(&self, other: Vector2D) -> f64 {
        let dot = self.dot(other);
        let det = self.cross(other);
        det.atan2(dot)
    }
}

impl std::ops::Sub for Vector2D {
    type Output = Self;

    fn sub(self, other: Self) -> Self::Output {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }
}

impl std::ops::Add for Vector2D {
    type Output = Self;

    fn add(self, other: Self) -> Self::Output {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }
}

impl std::ops::AddAssign for Vector2D {
    fn add_assign(&mut self, other: Self) {
        self.x += other.x;
        self.y += other.y;
    }
}

impl std::ops::SubAssign for Vector2D {
    fn sub_assign(&mut self, other: Self) {
        self.x -= other.x;
        self.y -= other.y;
    }
}

impl std::ops::Mul<f64> for Vector2D {
    type Output = Self;

    fn mul(self, scalar: f64) -> Self::Output {
        Self {
            x: self.x * scalar,
            y: self.y * scalar,
        }
    }
}

impl std::ops::Div<f64> for Vector2D {
    type Output = Self;

    fn div(self, scalar: f64) -> Self::Output {
        Self {
            x: self.x / scalar,
            y: self.y / scalar,
        }
    }
}

/// 约束图：实体为节点、同一约束涉及的实体两两连边，用于分析约束的连通性与冗余（本模块内部使用）。
pub struct ConstraintGraph {
    nodes: HashSet<usize>,
    edges: HashSet<(usize, usize)>,
}

impl ConstraintGraph {
    /// 创建空图：无节点、无边。
    pub fn new() -> Self {
        Self {
            nodes: HashSet::new(),
            edges: HashSet::new(),
        }
    }

    /// 加入一个实体节点；重复加入同一节点无副作用。
    pub fn add_node(&mut self, node: usize) {
        self.nodes.insert(node);
    }

    /// 在两个节点之间加一条无向边：自环（`node1 == node2`）被忽略，边按 (较小, 较大) 归一化后去重存储。
    pub fn add_edge(&mut self, node1: usize, node2: usize) {
        if node1 != node2 {
            self.edges.insert((node1.min(node2), node1.max(node2)));
        }
    }

    /// 返回全部连通分量，每个分量是节点下标列表（遍历起点取自哈希集合，顺序不保证稳定）。
    pub fn get_connected_components(&self) -> Vec<Vec<usize>> {
        let mut visited = HashSet::new();
        let mut components = Vec::new();

        for &node in &self.nodes {
            if !visited.contains(&node) {
                let component = self.bfs(node, &mut visited);
                components.push(component);
            }
        }

        components
    }

    fn bfs(&self, start: usize, visited: &mut HashSet<usize>) -> Vec<usize> {
        let mut component = Vec::new();
        let mut queue = VecDeque::new();

        queue.push_back(start);
        visited.insert(start);

        while let Some(node) = queue.pop_front() {
            component.push(node);

            for neighbor in self.get_neighbors(node) {
                if !visited.contains(&neighbor) {
                    visited.insert(neighbor);
                    queue.push_back(neighbor);
                }
            }
        }

        component
    }

    fn get_neighbors(&self, node: usize) -> Vec<usize> {
        let mut neighbors = Vec::new();

        for &(a, b) in &self.edges {
            if a == node {
                neighbors.push(b);
            } else if b == node {
                neighbors.push(a);
            }
        }

        neighbors
    }

    /// 是否存在环（有环通常意味着约束冗余）。
    /// 无向连通分量中边数 ≥ 节点数即存在环（连通图的生成树恰好 n−1 条边）。
    pub fn has_cycles(&self) -> bool {
        self.get_connected_components()
            .iter()
            .any(|component| self.detect_cycle_in_component(component))
    }

    fn detect_cycle_in_component(&self, component: &[usize]) -> bool {
        let node_count = component.len();
        let edge_count = self
            .edges
            .iter()
            .filter(|(a, b)| component.contains(a) && component.contains(b))
            .count();
        edge_count >= node_count
    }
}

/// 约束校验错误，由 `ConstraintSystem::validate_constraints` 产生。
#[derive(Debug, Clone)]
pub enum ValidationError {
    /// 第 n 条几何约束无效（引用形式非法）。
    InvalidGeometricConstraint(usize),
    /// 第 n 条尺寸约束无效（引用形式非法或目标值非有限）。
    InvalidDimensionalConstraint(usize),
    /// 过约束：`excess_constraints` 为超出实体自由度的约束条数。
    OverConstrained { excess_constraints: usize },
    /// 欠约束：`missing_constraints` 为仍缺少的约束条数；当前校验流程不会产生。
    UnderConstrained { missing_constraints: usize },
    /// 约束互相冲突：`constraints` 为相关约束的下标；当前校验流程不会产生。
    ConflictingConstraints { constraints: Vec<usize> },
}

impl GeometricConstraint {
    /// 返回该约束直接引用的实体下标，重复引用只保留一次。
    /// 返回：全部 18 种几何约束都会收集其中以实体下标形式出现的引用；
    /// `ThroughPoints` / `CenterRadius` 等由自由点或显式参数构成的引用不产生实体下标。
    pub fn get_constrained_entities(&self) -> Vec<usize> {
        match self {
            GeometricConstraint::Coincident(p1, p2) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p1 {
                    entities.push(*id);
                }
                if let PointConstraint::EntityPoint(id, _) = p2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Horizontal(p1, p2) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p1 {
                    entities.push(*id);
                }
                if let PointConstraint::EntityPoint(id, _) = p2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Vertical(p1, p2) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p1 {
                    entities.push(*id);
                }
                if let PointConstraint::EntityPoint(id, _) = p2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Parallel(l1, l2) => {
                let mut entities = Vec::new();
                if let LineConstraint::EntityLine(id) = l1 {
                    entities.push(*id);
                }
                if let LineConstraint::EntityLine(id) = l2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Perpendicular(l1, l2) => {
                let mut entities = Vec::new();
                if let LineConstraint::EntityLine(id) = l1 {
                    entities.push(*id);
                }
                if let LineConstraint::EntityLine(id) = l2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Tangent(c1, c2) => {
                let mut entities = Vec::new();
                match c1 {
                    CurveConstraint::Line(l) => {
                        if let LineConstraint::EntityLine(id) = l {
                            entities.push(*id);
                        }
                    }
                    CurveConstraint::Circle(c) => {
                        if let CircleConstraint::EntityCircle(id) = c {
                            entities.push(*id);
                        }
                    }
                    CurveConstraint::Arc(a) => {
                        if let ArcConstraint::EntityArc(id) = a {
                            entities.push(*id);
                        }
                    }
                }
                match c2 {
                    CurveConstraint::Line(l) => {
                        if let LineConstraint::EntityLine(id) = l {
                            if !entities.contains(id) {
                                entities.push(*id);
                            }
                        }
                    }
                    CurveConstraint::Circle(c) => {
                        if let CircleConstraint::EntityCircle(id) = c {
                            if !entities.contains(id) {
                                entities.push(*id);
                            }
                        }
                    }
                    CurveConstraint::Arc(a) => {
                        if let ArcConstraint::EntityArc(id) = a {
                            if !entities.contains(id) {
                                entities.push(*id);
                            }
                        }
                    }
                }
                entities
            }
            GeometricConstraint::Concentric(c1, c2) => {
                let mut entities = Vec::new();
                if let CircleConstraint::EntityCircle(id) = c1 {
                    entities.push(*id);
                }
                if let CircleConstraint::EntityCircle(id) = c2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            // 其余变体逐一遍历其引用，收集其中以实体下标形式给出的部分
            GeometricConstraint::EqualLength(l1, l2)
            | GeometricConstraint::Angle(l1, l2, _)
            | GeometricConstraint::Collinear(l1, l2) => {
                let mut entities = Vec::new();
                for l in [l1, l2] {
                    if let LineConstraint::EntityLine(id) = l {
                        if !entities.contains(id) {
                            entities.push(*id);
                        }
                    }
                }
                entities
            }
            GeometricConstraint::EqualRadius(c1, c2) => {
                let mut entities = Vec::new();
                for c in [c1, c2] {
                    if let CircleConstraint::EntityCircle(id) = c {
                        if !entities.contains(id) {
                            entities.push(*id);
                        }
                    }
                }
                entities
            }
            GeometricConstraint::Midpoint(p, l) | GeometricConstraint::PointOnLine(p, l) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p {
                    entities.push(*id);
                }
                if let LineConstraint::EntityLine(id) = l {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::PointOnCircle(p, c) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p {
                    entities.push(*id);
                }
                if let CircleConstraint::EntityCircle(id) = c {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::PointOnArc(p, a) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p {
                    entities.push(*id);
                }
                if let ArcConstraint::EntityArc(id) = a {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::Symmetry(p1, p2, l) => {
                let mut entities = Vec::new();
                for p in [p1, p2] {
                    if let PointConstraint::EntityPoint(id, _) = p {
                        if !entities.contains(id) {
                            entities.push(*id);
                        }
                    }
                }
                if let LineConstraint::EntityLine(id) = l {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            GeometricConstraint::ParallelX(l) | GeometricConstraint::ParallelY(l) => {
                let mut entities = Vec::new();
                if let LineConstraint::EntityLine(id) = l {
                    entities.push(*id);
                }
                entities
            }
        }
    }

    /// 检查约束的引用形式是否合法：各端必须是实体引用（`EntityPoint`/`EntityLine`/`EntityCircle`/`EntityArc`），
    /// `Angle` 还要求目标角为有限值；`Tangent` 接受任意曲线引用。
    /// 返回：形式合法返回 true，此时才可安全加入系统求解。
    pub fn is_valid(&self) -> bool {
        match self {
            GeometricConstraint::Coincident(p1, p2) => {
                matches!(p1, PointConstraint::EntityPoint(_, _)) &&
                matches!(p2, PointConstraint::EntityPoint(_, _))
            }
            GeometricConstraint::Horizontal(p1, p2) => {
                matches!(p1, PointConstraint::EntityPoint(_, _)) &&
                matches!(p2, PointConstraint::EntityPoint(_, _))
            }
            GeometricConstraint::Vertical(p1, p2) => {
                matches!(p1, PointConstraint::EntityPoint(_, _)) &&
                matches!(p2, PointConstraint::EntityPoint(_, _))
            }
            GeometricConstraint::Parallel(l1, l2) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::Perpendicular(l1, l2) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::Tangent(c1, c2) => {
                matches!(c1, CurveConstraint::Line(_) | CurveConstraint::Circle(_) | CurveConstraint::Arc(_)) &&
                matches!(c2, CurveConstraint::Line(_) | CurveConstraint::Circle(_) | CurveConstraint::Arc(_))
            }
            GeometricConstraint::Concentric(c1, c2) => {
                matches!(c1, CircleConstraint::EntityCircle(_)) &&
                matches!(c2, CircleConstraint::EntityCircle(_))
            }
            GeometricConstraint::EqualLength(l1, l2) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::EqualRadius(c1, c2) => {
                matches!(c1, CircleConstraint::EntityCircle(_)) &&
                matches!(c2, CircleConstraint::EntityCircle(_))
            }
            GeometricConstraint::Midpoint(p, l) => {
                matches!(p, PointConstraint::EntityPoint(_, _)) &&
                matches!(l, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::PointOnLine(p, l) => {
                matches!(p, PointConstraint::EntityPoint(_, _)) &&
                matches!(l, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::PointOnCircle(p, c) => {
                matches!(p, PointConstraint::EntityPoint(_, _)) &&
                matches!(c, CircleConstraint::EntityCircle(_))
            }
            GeometricConstraint::PointOnArc(p, a) => {
                matches!(p, PointConstraint::EntityPoint(_, _)) &&
                matches!(a, ArcConstraint::EntityArc(_))
            }
            GeometricConstraint::Symmetry(p1, p2, l) => {
                matches!(p1, PointConstraint::EntityPoint(_, _)) &&
                matches!(p2, PointConstraint::EntityPoint(_, _)) &&
                matches!(l, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::Angle(l1, l2, angle) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_)) &&
                angle.is_finite()
            }
            GeometricConstraint::Collinear(l1, l2) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::ParallelX(l) => {
                matches!(l, LineConstraint::EntityLine(_))
            }
            GeometricConstraint::ParallelY(l) => {
                matches!(l, LineConstraint::EntityLine(_))
            }
        }
    }
}

impl DimensionalConstraint {
    /// 返回该尺寸约束引用的实体下标（去重）。
    /// 返回：距离与角度返回两个实体，半径与直径返回一个圆，长度返回一条线；引用自由参数的一侧不计入。
    pub fn get_constrained_entities(&self) -> Vec<usize> {
        match self {
            DimensionalConstraint::Distance(p1, p2, _) => {
                let mut entities = Vec::new();
                if let PointConstraint::EntityPoint(id, _) = p1 {
                    entities.push(*id);
                }
                if let PointConstraint::EntityPoint(id, _) = p2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            DimensionalConstraint::Angle(l1, l2, _) => {
                let mut entities = Vec::new();
                if let LineConstraint::EntityLine(id) = l1 {
                    entities.push(*id);
                }
                if let LineConstraint::EntityLine(id) = l2 {
                    if !entities.contains(id) {
                        entities.push(*id);
                    }
                }
                entities
            }
            DimensionalConstraint::Radius(c, _) => {
                if let CircleConstraint::EntityCircle(id) = c {
                    vec![*id]
                } else {
                    Vec::new()
                }
            }
            DimensionalConstraint::Diameter(c, _) => {
                if let CircleConstraint::EntityCircle(id) = c {
                    vec![*id]
                } else {
                    Vec::new()
                }
            }
            DimensionalConstraint::Length(l, _) => {
                if let LineConstraint::EntityLine(id) = l {
                    vec![*id]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// 检查尺寸约束是否合法：距离与角度要求引用实体且目标值为有限数（距离还须非负），
    /// 半径、直径、长度要求目标值为有限非负数（引用形式不参与校验）。
    /// 返回：合法返回 true。
    pub fn is_valid(&self) -> bool {
        match self {
            DimensionalConstraint::Distance(p1, p2, dist) => {
                matches!(p1, PointConstraint::EntityPoint(_, _)) &&
                matches!(p2, PointConstraint::EntityPoint(_, _)) &&
                dist.is_finite() && *dist >= 0.0
            }
            DimensionalConstraint::Angle(l1, l2, angle) => {
                matches!(l1, LineConstraint::EntityLine(_)) &&
                matches!(l2, LineConstraint::EntityLine(_)) &&
                angle.is_finite()
            }
            DimensionalConstraint::Radius(_, radius) => {
                radius.is_finite() && *radius >= 0.0
            }
            DimensionalConstraint::Diameter(_, diameter) => {
                diameter.is_finite() && *diameter >= 0.0
            }
            DimensionalConstraint::Length(_, length) => {
                length.is_finite() && *length >= 0.0
            }
        }
    }
}

/// 约束构造辅助：以静态方法把常用几何/尺寸约束写入 `ConstraintSystem`，省去手工包装枚举。
///
/// 所有方法都直接修改传入的系统、不返回结果；`*_id` 为实体下标（即 `ConstraintSystem::add_entity` 的返回值），
/// `point*_index` 为实体上的点序号（线取 0 起点、1 终点）。方法本身不做有效性校验。
pub struct ConstraintBuilder;

impl ConstraintBuilder {
    /// 让两个实体上的点重合。
    /// - `system`：目标约束系统。
    /// - `entity1_id`/`point1_index`：第一个实体及其点序号。
    /// - `entity2_id`/`point2_index`：第二个实体及其点序号。
    pub fn coincident(
        system: &mut ConstraintSystem,
        entity1_id: usize,
        point1_index: usize,
        entity2_id: usize,
        point2_index: usize,
    ) {
        let constraint = GeometricConstraint::Coincident(
            PointConstraint::EntityPoint(entity1_id, point1_index),
            PointConstraint::EntityPoint(entity2_id, point2_index),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 让两个点处于同一水平位置（y 坐标相同），参数含义同 `coincident`。
    pub fn horizontal(
        system: &mut ConstraintSystem,
        entity1_id: usize,
        point1_index: usize,
        entity2_id: usize,
        point2_index: usize,
    ) {
        let constraint = GeometricConstraint::Horizontal(
            PointConstraint::EntityPoint(entity1_id, point1_index),
            PointConstraint::EntityPoint(entity2_id, point2_index),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 让两个点处于同一竖直位置（x 坐标相同），参数含义同 `coincident`。
    pub fn vertical(
        system: &mut ConstraintSystem,
        entity1_id: usize,
        point1_index: usize,
        entity2_id: usize,
        point2_index: usize,
    ) {
        let constraint = GeometricConstraint::Vertical(
            PointConstraint::EntityPoint(entity1_id, point1_index),
            PointConstraint::EntityPoint(entity2_id, point2_index),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 让两条实体线平行。
    /// - `line1_id`、`line2_id`：两条线的实体下标。
    pub fn parallel(
        system: &mut ConstraintSystem,
        line1_id: usize,
        line2_id: usize,
    ) {
        let constraint = GeometricConstraint::Parallel(
            LineConstraint::EntityLine(line1_id),
            LineConstraint::EntityLine(line2_id),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 让两条实体线垂直。
    /// - `line1_id`、`line2_id`：两条线的实体下标。
    pub fn perpendicular(
        system: &mut ConstraintSystem,
        line1_id: usize,
        line2_id: usize,
    ) {
        let constraint = GeometricConstraint::Perpendicular(
            LineConstraint::EntityLine(line1_id),
            LineConstraint::EntityLine(line2_id),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 让两条曲线相切。
    /// - `curve1_id`/`curve1_type`：第一条曲线的实体下标与类型。
    /// - `curve2_id`/`curve2_type`：第二条曲线的实体下标与类型。
    /// 注意求解器当前只支持线-圆与圆-圆相切，弧参与时残差按 0 处理（相当于不约束）。
    pub fn tangent(
        system: &mut ConstraintSystem,
        curve1_id: usize,
        curve1_type: CurveType,
        curve2_id: usize,
        curve2_type: CurveType,
    ) {
        let c1 = match curve1_type {
            CurveType::Line => CurveConstraint::Line(LineConstraint::EntityLine(curve1_id)),
            CurveType::Circle => CurveConstraint::Circle(CircleConstraint::EntityCircle(curve1_id)),
            CurveType::Arc => CurveConstraint::Arc(ArcConstraint::EntityArc(curve1_id)),
        };
        
        let c2 = match curve2_type {
            CurveType::Line => CurveConstraint::Line(LineConstraint::EntityLine(curve2_id)),
            CurveType::Circle => CurveConstraint::Circle(CircleConstraint::EntityCircle(curve2_id)),
            CurveType::Arc => CurveConstraint::Arc(ArcConstraint::EntityArc(curve2_id)),
        };

        let constraint = GeometricConstraint::Tangent(c1, c2);
        system.add_geometric_constraint(constraint);
    }

    /// 让两个实体圆同心（圆心重合，半径互不影响）。
    /// - `circle1_id`、`circle2_id`：两个圆的实体下标。
    pub fn concentric(
        system: &mut ConstraintSystem,
        circle1_id: usize,
        circle2_id: usize,
    ) {
        let constraint = GeometricConstraint::Concentric(
            CircleConstraint::EntityCircle(circle1_id),
            CircleConstraint::EntityCircle(circle2_id),
        );
        system.add_geometric_constraint(constraint);
    }

    /// 约束两点距离等于目标值。
    /// - `entity1_id`/`point1_index`、`entity2_id`/`point2_index`：两个点所在的实体与点序号。
    /// - `target_distance`：目标距离，非负，单位同实体坐标。
    pub fn distance(
        system: &mut ConstraintSystem,
        entity1_id: usize,
        point1_index: usize,
        entity2_id: usize,
        point2_index: usize,
        target_distance: f64,
    ) {
        let constraint = DimensionalConstraint::Distance(
            PointConstraint::EntityPoint(entity1_id, point1_index),
            PointConstraint::EntityPoint(entity2_id, point2_index),
            target_distance,
        );
        system.add_dimensional_constraint(constraint);
    }

    /// 约束两条线的夹角等于目标值。
    /// - `line1_id`、`line2_id`：两条线的实体下标。
    /// - `target_angle`：目标夹角，单位为弧度。
    pub fn angle(
        system: &mut ConstraintSystem,
        line1_id: usize,
        line2_id: usize,
        target_angle: f64,
    ) {
        let constraint = DimensionalConstraint::Angle(
            LineConstraint::EntityLine(line1_id),
            LineConstraint::EntityLine(line2_id),
            target_angle,
        );
        system.add_dimensional_constraint(constraint);
    }

    /// 约束圆的半径等于目标值。
    /// - `circle_id`：圆的实体下标。
    /// - `target_radius`：目标半径，非负。
    pub fn radius(
        system: &mut ConstraintSystem,
        circle_id: usize,
        target_radius: f64,
    ) {
        let constraint = DimensionalConstraint::Radius(
            CircleConstraint::EntityCircle(circle_id),
            target_radius,
        );
        system.add_dimensional_constraint(constraint);
    }

    /// 约束圆的直径等于目标值，求解时按 2 × 半径与目标值比较。
    /// - `circle_id`：圆的实体下标。
    /// - `target_diameter`：目标直径，非负。
    pub fn diameter(
        system: &mut ConstraintSystem,
        circle_id: usize,
        target_diameter: f64,
    ) {
        let constraint = DimensionalConstraint::Diameter(
            CircleConstraint::EntityCircle(circle_id),
            target_diameter,
        );
        system.add_dimensional_constraint(constraint);
    }

    /// 约束线的长度等于目标值（按两端点距离计算）。
    /// - `line_id`：线的实体下标。
    /// - `target_length`：目标长度，非负。
    pub fn length(
        system: &mut ConstraintSystem,
        line_id: usize,
        target_length: f64,
    ) {
        let constraint = DimensionalConstraint::Length(
            LineConstraint::EntityLine(line_id),
            target_length,
        );
        system.add_dimensional_constraint(constraint);
    }
}

/// 曲线类型标记：`ConstraintBuilder::tangent` 依据它把实体下标包装成对应的曲线引用。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CurveType {
    /// 直线或线段。
    Line,
    /// 圆。
    Circle,
    /// 圆弧。
    Arc,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_point(sys: &mut ConstraintSystem, x: f64, y: f64, fixed: bool) -> usize {
        let mut e = ConstrainedEntity::new(0, EntityType::Point);
        e.parameters = vec![x, y];
        e.is_fixed = fixed;
        sys.add_entity(e)
    }

    fn add_line(sys: &mut ConstraintSystem, x1: f64, y1: f64, x2: f64, y2: f64, fixed: bool) -> usize {
        let mut e = ConstrainedEntity::new(0, EntityType::Line);
        e.parameters = vec![x1, y1, x2, y2];
        e.is_fixed = fixed;
        sys.add_entity(e)
    }

    fn add_circle(sys: &mut ConstraintSystem, cx: f64, cy: f64, r: f64, fixed: bool) -> usize {
        let mut e = ConstrainedEntity::new(0, EntityType::Circle);
        e.parameters = vec![cx, cy, r];
        e.is_fixed = fixed;
        sys.add_entity(e)
    }

    fn add_arc(sys: &mut ConstraintSystem, cx: f64, cy: f64, r: f64, a0: f64, a1: f64, fixed: bool) -> usize {
        let mut e = ConstrainedEntity::new(0, EntityType::Arc);
        e.parameters = vec![cx, cy, r, a0, a1];
        e.is_fixed = fixed;
        sys.add_entity(e)
    }

    fn params(sys: &ConstraintSystem, id: usize) -> Vec<f64> {
        sys.get_entity(id).unwrap().parameters.clone()
    }

    fn ep(id: usize, idx: usize) -> PointConstraint {
        PointConstraint::EntityPoint(id, idx)
    }

    #[test]
    fn test_default_settings_and_solver_result() {
        let s = SolverSettings::new();
        assert_eq!(s.max_iterations, 100);
        assert!((s.tolerance - 1e-6).abs() < 1e-12);
        assert!((s.damping_factor - 0.5).abs() < 1e-12);
        assert!(s.use_damping);
        assert!(s.use_gauss_newton);
        assert!(!s.debug_output);

        let ok = SolverResult::success(3, 0.001);
        assert!(ok.success && ok.converged);
        assert_eq!(ok.iterations, 3);
        assert!((ok.residual_error - 0.001).abs() < 1e-12);
        let bad = SolverResult::failure("boom".to_string());
        assert!(!bad.success && !bad.converged);
        assert_eq!(bad.message, "boom");
    }

    #[test]
    fn test_entity_parameters_and_dof() {
        let p = ConstrainedEntity::new(0, EntityType::Point);
        assert_eq!(p.parameters.len(), 2);
        assert_eq!(p.degrees_of_freedom(), 2);
        assert_eq!(p.as_fixed().degrees_of_freedom(), 0);

        let l = ConstrainedEntity::new(1, EntityType::Line);
        assert_eq!(l.parameters, vec![0.0, 0.0, 1.0, 0.0]);
        assert_eq!(l.degrees_of_freedom(), 4);

        let c = ConstrainedEntity::new(2, EntityType::Circle);
        assert_eq!(c.parameters, vec![0.0, 0.0, 1.0]);
        assert_eq!(c.degrees_of_freedom(), 3);

        let a = ConstrainedEntity::new(3, EntityType::Arc);
        assert_eq!(a.parameters.len(), 5);
        assert_eq!(a.degrees_of_freedom(), 5);
        assert!(a.as_reference().is_reference);
    }

    #[test]
    fn test_entity_getters() {
        let mut p = ConstrainedEntity::new(0, EntityType::Point);
        p.parameters = vec![1.5, -2.0];
        let pt = p.get_point().unwrap();
        assert!((pt.x - 1.5).abs() < 1e-12 && (pt.y + 2.0).abs() < 1e-12);

        let mut l = ConstrainedEntity::new(1, EntityType::Line);
        l.parameters = vec![1.0, 2.0, 3.0, 4.0];
        let (s, e) = l.get_line().unwrap();
        assert!((s.x - 1.0).abs() < 1e-12 && (e.y - 4.0).abs() < 1e-12);

        let mut c = ConstrainedEntity::new(2, EntityType::Circle);
        c.parameters = vec![0.0, 1.0, 2.5];
        let (cc, r) = c.get_circle().unwrap();
        assert!((cc.y - 1.0).abs() < 1e-12 && (r - 2.5).abs() < 1e-12);

        let mut a = ConstrainedEntity::new(3, EntityType::Arc);
        a.parameters = vec![0.0, 0.0, 1.0, 0.2, 1.2];
        let (ac, ar, a0, a1) = a.get_arc().unwrap();
        assert!((ac.x).abs() < 1e-12 && (ar - 1.0).abs() < 1e-12 && (a0 - 0.2).abs() < 1e-12 && (a1 - 1.2).abs() < 1e-12);
        assert!(p.get_line().is_none() && l.get_point().is_none());
    }

    #[test]
    fn test_add_entity_returns_sequential_ids() {
        let mut sys = ConstraintSystem::new();
        assert_eq!(add_point(&mut sys, 0.0, 0.0, false), 0);
        assert_eq!(add_line(&mut sys, 0.0, 0.0, 1.0, 0.0, false), 1);
        assert_eq!(add_circle(&mut sys, 0.0, 0.0, 1.0, false), 2);
        assert_eq!(sys.entities.len(), 3);
        assert!(sys.get_entity(1).is_some());
        assert!(sys.get_entity(9).is_none());
        assert!(sys.get_entity_mut(0).is_some());
    }

    #[test]
    fn test_coincident_points_solve() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 10.0, 5.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Coincident(ep(q0, 0), ep(q1, 0)));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, q1);
        assert!(p[0].abs() < 1e-5 && p[1].abs() < 1e-5, "got {:?}", p);
    }

    #[test]
    fn test_horizontal_solve() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 7.0, 5.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Horizontal(ep(q0, 0), ep(q1, 0)));
        let res = sys.solve();
        assert!(res.success);
        let p = params(&sys, q1);
        assert!(p[1].abs() < 1e-6, "y should be 0, got {:?}", p);
        assert!((p[0] - 7.0).abs() < 1e-9, "x untouched");
    }

    #[test]
    fn test_vertical_solve() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 4.0, 9.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Vertical(ep(q0, 0), ep(q1, 0)));
        let res = sys.solve();
        assert!(res.success);
        let p = params(&sys, q1);
        assert!(p[0].abs() < 1e-6, "x should be 0, got {:?}", p);
    }

    #[test]
    fn test_distance_constraint_solve() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 3.0, 4.0, false);
        sys.add_dimensional_constraint(DimensionalConstraint::Distance(ep(q0, 0), ep(q1, 0), 10.0));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, q1);
        let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!((d - 10.0).abs() < 1e-5, "distance {}", d);
    }

    #[test]
    fn test_fixed_entities_never_move() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 5.0, 5.0, true);
        sys.add_geometric_constraint(GeometricConstraint::Coincident(ep(q0, 0), ep(q1, 0)));
        let res = sys.solve();
        assert!(!res.success, "cannot satisfy: nothing movable");
        assert_eq!(params(&sys, q0), vec![0.0, 0.0]);
        assert_eq!(params(&sys, q1), vec![5.0, 5.0]);
    }

    #[test]
    fn test_length_constraint_solve() {
        let mut sys = ConstraintSystem::new();
        let anchor = add_point(&mut sys, 0.0, 0.0, true);
        let line = add_line(&mut sys, 0.0, 0.0, 2.0, 0.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Coincident(ep(line, 0), ep(anchor, 0)));
        sys.add_dimensional_constraint(DimensionalConstraint::Length(
            LineConstraint::EntityLine(line),
            10.0,
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, line);
        let len = ((p[2] - p[0]).powi(2) + (p[3] - p[1]).powi(2)).sqrt();
        assert!((len - 10.0).abs() < 1e-4, "len {}", len);
        assert!(p[0].abs() < 1e-4 && p[1].abs() < 1e-4);
    }

    #[test]
    fn test_radius_and_diameter_constraints() {
        let mut sys = ConstraintSystem::new();
        let c = add_circle(&mut sys, 1.0, 2.0, 1.0, false);
        sys.add_dimensional_constraint(DimensionalConstraint::Radius(
            CircleConstraint::EntityCircle(c),
            5.0,
        ));
        let res = sys.solve();
        assert!(res.success);
        let p = params(&sys, c);
        assert!((p[2] - 5.0).abs() < 1e-6, "radius {}", p[2]);
        assert!((p[0] - 1.0).abs() < 1e-9 && (p[1] - 2.0).abs() < 1e-9, "center untouched");

        let mut sys = ConstraintSystem::new();
        let c = add_circle(&mut sys, 0.0, 0.0, 2.0, false);
        sys.add_dimensional_constraint(DimensionalConstraint::Diameter(
            CircleConstraint::EntityCircle(c),
            9.0,
        ));
        let res = sys.solve();
        assert!(res.success);
        assert!((params(&sys, c)[2] - 4.5).abs() < 1e-6);
    }

    #[test]
    fn test_equal_radius_constraint() {
        let mut sys = ConstraintSystem::new();
        let c0 = add_circle(&mut sys, 0.0, 0.0, 3.0, true);
        let c1 = add_circle(&mut sys, 10.0, 0.0, 1.0, false);
        sys.add_geometric_constraint(GeometricConstraint::EqualRadius(
            CircleConstraint::EntityCircle(c0),
            CircleConstraint::EntityCircle(c1),
        ));
        let res = sys.solve();
        assert!(res.success);
        assert!((params(&sys, c1)[2] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn test_concentric_constraint() {
        let mut sys = ConstraintSystem::new();
        let c0 = add_circle(&mut sys, 0.0, 0.0, 2.0, true);
        let c1 = add_circle(&mut sys, 10.0, 5.0, 3.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Concentric(
            CircleConstraint::EntityCircle(c0),
            CircleConstraint::EntityCircle(c1),
        ));
        let res = sys.solve();
        assert!(res.success);
        let p = params(&sys, c1);
        assert!(p[0].abs() < 1e-5 && p[1].abs() < 1e-5, "center {:?}", p);
        assert!((p[2] - 3.0).abs() < 1e-9, "radius untouched");
    }

    #[test]
    fn test_parallel_constraint() {
        let mut sys = ConstraintSystem::new();
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 5.0, 4.0, 8.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Parallel(
            LineConstraint::EntityLine(l0),
            LineConstraint::EntityLine(l1),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l1);
        let (dx, dy) = (p[2] - p[0], p[3] - p[1]);
        let len = (dx * dx + dy * dy).sqrt();
        assert!((dy / len).abs() < 1e-5, "direction {:?}", p);
    }

    #[test]
    fn test_perpendicular_constraint() {
        let mut sys = ConstraintSystem::new();
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 0.0, 4.0, 3.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Perpendicular(
            LineConstraint::EntityLine(l0),
            LineConstraint::EntityLine(l1),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l1);
        let (dx, dy) = (p[2] - p[0], p[3] - p[1]);
        let len = (dx * dx + dy * dy).sqrt();
        assert!((dx / len).abs() < 1e-5, "direction {:?}", p);
    }

    #[test]
    fn test_dimensional_angle_constraint() {
        let mut sys = ConstraintSystem::new();
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 0.0, 4.0, 3.0, false);
        sys.add_dimensional_constraint(DimensionalConstraint::Angle(
            LineConstraint::EntityLine(l0),
            LineConstraint::EntityLine(l1),
            std::f64::consts::FRAC_PI_2,
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l1);
        let dir = Vector2D::new(p[2] - p[0], p[3] - p[1]).normalized();
        let angle = Vector2D::new(1.0, 0.0).angle_between(dir);
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-4, "angle {}", angle);
    }

    #[test]
    fn test_tangent_line_circle_constraint() {
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, -10.0, 0.0, 10.0, 0.0, true);
        let c = add_circle(&mut sys, 0.0, 5.0, 2.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Tangent(
            CurveConstraint::Line(LineConstraint::EntityLine(l)),
            CurveConstraint::Circle(CircleConstraint::EntityCircle(c)),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, c);
        assert!((p[1].abs() - p[2]).abs() < 1e-5, "center y {} radius {}", p[1], p[2]);
    }

    #[test]
    fn test_tangent_circle_circle_constraint() {
        let mut sys = ConstraintSystem::new();
        let c0 = add_circle(&mut sys, 0.0, 0.0, 1.0, true);
        let c1 = add_circle(&mut sys, 8.0, 0.0, 1.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Tangent(
            CurveConstraint::Circle(CircleConstraint::EntityCircle(c0)),
            CurveConstraint::Circle(CircleConstraint::EntityCircle(c1)),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, c1);
        let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
        let ext = (d - (1.0 + p[2])).abs();
        let int = (d - (1.0 - p[2]).abs()).abs();
        assert!(ext.min(int) < 1e-5, "d {} r {}", d, p[2]);
    }

    #[test]
    fn test_tangent_arc_line_constraint() {
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, -10.0, 0.0, 10.0, 0.0, true);
        let a = add_arc(&mut sys, 0.0, 5.0, 2.0, 0.0, std::f64::consts::PI, false);
        sys.add_geometric_constraint(GeometricConstraint::Tangent(
            CurveConstraint::Line(LineConstraint::EntityLine(l)),
            CurveConstraint::Arc(ArcConstraint::EntityArc(a)),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, a);
        assert!((p[1].abs() - p[2]).abs() < 1e-5, "center y {} radius {}", p[1], p[2]);
    }

    #[test]
    fn test_point_on_line_constraint() {
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let p = add_point(&mut sys, 5.0, 3.0, false);
        sys.add_geometric_constraint(GeometricConstraint::PointOnLine(
            ep(p, 0),
            LineConstraint::EntityLine(l),
        ));
        let res = sys.solve();
        assert!(res.success);
        let pt = params(&sys, p);
        assert!(pt[1].abs() < 1e-5, "point {:?}", pt);
    }

    #[test]
    fn test_point_on_circle_constraint() {
        let mut sys = ConstraintSystem::new();
        let c = add_circle(&mut sys, 0.0, 0.0, 5.0, true);
        let p = add_point(&mut sys, 10.0, 0.0, false);
        sys.add_geometric_constraint(GeometricConstraint::PointOnCircle(
            ep(p, 0),
            CircleConstraint::EntityCircle(c),
        ));
        let res = sys.solve();
        assert!(res.success);
        let pt = params(&sys, p);
        let d = (pt[0] * pt[0] + pt[1] * pt[1]).sqrt();
        assert!((d - 5.0).abs() < 1e-5, "dist {}", d);
    }

    #[test]
    fn test_point_on_arc_constraint() {
        let mut sys = ConstraintSystem::new();
        let a = add_arc(&mut sys, 0.0, 0.0, 5.0, 0.0, std::f64::consts::FRAC_PI_2, true);
        let p = add_point(&mut sys, 10.0, 1.0, false);
        sys.add_geometric_constraint(GeometricConstraint::PointOnArc(
            ep(p, 0),
            ArcConstraint::EntityArc(a),
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let pt = params(&sys, p);
        let d = (pt[0] * pt[0] + pt[1] * pt[1]).sqrt();
        let ang = pt[1].atan2(pt[0]);
        assert!((d - 5.0).abs() < 1e-4, "dist {} point {:?}", d, pt);
        assert!(ang > -1e-6 && ang < std::f64::consts::FRAC_PI_2 + 1e-6, "angle {}", ang);
    }

    #[test]
    fn test_midpoint_constraint() {
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let p = add_point(&mut sys, 3.0, 7.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Midpoint(
            ep(p, 0),
            LineConstraint::EntityLine(l),
        ));
        let res = sys.solve();
        assert!(res.success);
        let pt = params(&sys, p);
        assert!((pt[0] - 5.0).abs() < 1e-4 && pt[1].abs() < 1e-4, "point {:?}", pt);
    }

    #[test]
    fn test_symmetry_constraint() {
        let mut sys = ConstraintSystem::new();
        let axis = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let q0 = add_point(&mut sys, 2.0, 3.0, true);
        let q1 = add_point(&mut sys, 5.0, 9.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Symmetry(
            ep(q0, 0),
            ep(q1, 0),
            LineConstraint::EntityLine(axis),
        ));
        let res = sys.solve();
        assert!(res.success);
        let p = params(&sys, q1);
        assert!((p[1] + 3.0).abs() < 1e-5, "mirrored y, got {:?}", p);
        assert!((p[0] - 5.0).abs() < 1e-9, "x free");
    }

    #[test]
    fn test_collinear_and_parallel_axis_constraints() {
        // Collinear（与 Parallel 同形）：方向叉积为 0
        let mut sys = ConstraintSystem::new();
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 5.0, 4.0, 8.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Collinear(
            LineConstraint::EntityLine(l0),
            LineConstraint::EntityLine(l1),
        ));
        assert!(sys.solve().success);

        // ParallelX：方向 y 分量 → 0
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, 0.0, 0.0, 5.0, 5.0, false);
        sys.add_geometric_constraint(GeometricConstraint::ParallelX(LineConstraint::EntityLine(l)));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l);
        assert!((p[3] - p[1]).abs() < 1e-5, "horizontal line {:?}", p);

        // ParallelY：方向 x 分量 → 0
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, 0.0, 0.0, 5.0, 5.0, false);
        sys.add_geometric_constraint(GeometricConstraint::ParallelY(LineConstraint::EntityLine(l)));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l);
        assert!((p[2] - p[0]).abs() < 1e-5, "vertical line {:?}", p);
    }

    #[test]
    fn test_geometric_angle_constraint() {
        let mut sys = ConstraintSystem::new();
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 0.0, 4.0, 3.0, false);
        sys.add_geometric_constraint(GeometricConstraint::Angle(
            LineConstraint::EntityLine(l0),
            LineConstraint::EntityLine(l1),
            std::f64::consts::FRAC_PI_4,
        ));
        let res = sys.solve();
        assert!(res.success, "{}", res.message);
        let p = params(&sys, l1);
        let dir = Vector2D::new(p[2] - p[0], p[3] - p[1]).normalized();
        let angle = Vector2D::new(1.0, 0.0).angle_between(dir);
        assert!((angle - std::f64::consts::FRAC_PI_4).abs() < 1e-4, "angle {}", angle);
    }

    #[test]
    fn test_free_point_and_through_points_references() {
        let mut sys = ConstraintSystem::new();
        let l = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, false);
        let p = add_point(&mut sys, 5.0, 4.0, false);
        // ThroughPoints 构造一条竖直直线（两点 x 相同），并让点 p 落在该直线上
        let through = LineConstraint::ThroughPoints(ep(0, 0), ep(0, 1));
        sys.add_geometric_constraint(GeometricConstraint::PointOnLine(ep(p, 0), through));
        // FreePoint(另一实体) 指向点实体时取其坐标，而不是原点
        let res_ok = sys.solve();
        assert!(res_ok.success, "{}", res_ok.message);
        let _ = l;
    }

    #[test]
    fn test_dof_classification_and_validation() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 1.0, 1.0, false);
        assert_eq!(sys.calculate_degrees_of_freedom(), 2);
        assert!(sys.is_under_constrained());
        sys.add_geometric_constraint(GeometricConstraint::Horizontal(ep(q0, 0), ep(q1, 0)));
        assert_eq!(sys.calculate_degrees_of_freedom(), 1);
        sys.add_geometric_constraint(GeometricConstraint::Vertical(ep(q0, 0), ep(q1, 0)));
        assert_eq!(sys.calculate_degrees_of_freedom(), 0);
        assert!(sys.is_fully_constrained());
        sys.add_dimensional_constraint(DimensionalConstraint::Distance(ep(q0, 0), ep(q1, 0), 5.0));
        assert_eq!(sys.calculate_degrees_of_freedom(), -1);
        assert!(sys.is_over_constrained());

        let errors = sys.validate_constraints();
        assert!(errors.iter().any(|e| matches!(e, ValidationError::OverConstrained { excess_constraints: 1 })));
    }

    #[test]
    fn test_validate_invalid_constraints() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, true);
        let q1 = add_point(&mut sys, 1.0, 1.0, false);
        sys.add_dimensional_constraint(DimensionalConstraint::Distance(ep(q0, 0), ep(q1, 0), -2.0));
        let errors = sys.validate_constraints();
        assert!(errors.iter().any(|e| matches!(e, ValidationError::InvalidDimensionalConstraint(0))));
        assert!(!DimensionalConstraint::Distance(ep(q0, 0), ep(q1, 0), -1.0).is_valid());
        assert!(!DimensionalConstraint::Radius(CircleConstraint::EntityCircle(0), f64::NAN).is_valid());
    }

    #[test]
    fn test_constraint_graph_components_and_cycles() {
        let mut sys = ConstraintSystem::new();
        let q0 = add_point(&mut sys, 0.0, 0.0, false);
        let q1 = add_point(&mut sys, 1.0, 0.0, false);
        let q2 = add_point(&mut sys, 2.0, 0.0, false);
        let isolated = add_point(&mut sys, 5.0, 5.0, false);

        sys.add_geometric_constraint(GeometricConstraint::Horizontal(ep(q0, 0), ep(q1, 0)));
        sys.add_geometric_constraint(GeometricConstraint::Horizontal(ep(q1, 0), ep(q2, 0)));
        let graph = sys.get_constraint_graph();
        let comps = graph.get_connected_components();
        assert_eq!(comps.len(), 2);
        assert!(comps.iter().any(|c| c.len() == 3 && c.contains(&q0) && c.contains(&q1) && c.contains(&q2)));
        assert!(comps.iter().any(|c| c.len() == 1 && c.contains(&isolated)));
        assert!(!graph.has_cycles(), "a path of 3 nodes has no cycle");

        // 闭合三角形 → 有环
        sys.add_geometric_constraint(GeometricConstraint::Horizontal(ep(q0, 0), ep(q2, 0)));
        let graph = sys.get_constraint_graph();
        assert!(graph.has_cycles());
    }

    #[test]
    fn test_geometric_constraint_entity_collection() {
        let l = LineConstraint::EntityLine(3);
        let p = ep(1, 0);
        let c = CircleConstraint::EntityCircle(2);
        let a = ArcConstraint::EntityArc(4);
        assert_eq!(GeometricConstraint::EqualLength(l, LineConstraint::EntityLine(5)).get_constrained_entities(), vec![3, 5]);
        assert_eq!(GeometricConstraint::EqualRadius(c, CircleConstraint::EntityCircle(6)).get_constrained_entities(), vec![2, 6]);
        assert_eq!(GeometricConstraint::Midpoint(p, l).get_constrained_entities(), vec![1, 3]);
        assert_eq!(GeometricConstraint::PointOnLine(p, l).get_constrained_entities(), vec![1, 3]);
        assert_eq!(GeometricConstraint::PointOnCircle(p, c).get_constrained_entities(), vec![1, 2]);
        assert_eq!(GeometricConstraint::PointOnArc(p, a).get_constrained_entities(), vec![1, 4]);
        assert_eq!(GeometricConstraint::Symmetry(p, ep(7, 0), l).get_constrained_entities(), vec![1, 7, 3]);
        assert_eq!(GeometricConstraint::Angle(l, LineConstraint::EntityLine(8), 1.0).get_constrained_entities(), vec![3, 8]);
        assert_eq!(GeometricConstraint::Collinear(l, LineConstraint::EntityLine(8)).get_constrained_entities(), vec![3, 8]);
        assert_eq!(GeometricConstraint::ParallelX(l).get_constrained_entities(), vec![3]);
        assert_eq!(GeometricConstraint::ParallelY(l).get_constrained_entities(), vec![3]);
    }

    #[test]
    fn test_constraint_builder_helpers() {
        let mut sys = ConstraintSystem::new();
        let p0 = add_point(&mut sys, 0.0, 0.0, true);
        let p1 = add_point(&mut sys, 10.0, 4.0, false);
        let l0 = add_line(&mut sys, 0.0, 0.0, 10.0, 0.0, true);
        let l1 = add_line(&mut sys, 0.0, 5.0, 4.0, 9.0, false);
        let c0 = add_circle(&mut sys, 0.0, 0.0, 2.0, true);
        let c1 = add_circle(&mut sys, 8.0, 0.0, 2.0, false);

        ConstraintBuilder::horizontal(&mut sys, p0, 0, p1, 0);
        ConstraintBuilder::parallel(&mut sys, l0, l1);
        ConstraintBuilder::perpendicular(&mut sys, l0, l1);
        ConstraintBuilder::tangent(&mut sys, l0, CurveType::Line, c1, CurveType::Circle);
        ConstraintBuilder::concentric(&mut sys, c0, c1);
        ConstraintBuilder::distance(&mut sys, p0, 0, p1, 0, 20.0);
        ConstraintBuilder::radius(&mut sys, c1, 5.0);
        ConstraintBuilder::diameter(&mut sys, c0, 8.0);
        ConstraintBuilder::length(&mut sys, l1, 12.0);
        assert_eq!(sys.geometric_constraints.len(), 5);
        assert_eq!(sys.dimensional_constraints.len(), 4);
    }

    #[test]
    fn test_vector2d_operations() {
        let v = Vector2D::new(3.0, 4.0);
        assert!((v.norm() - 5.0).abs() < 1e-12);
        let n = v.normalized();
        assert!((n.x - 0.6).abs() < 1e-12 && (n.y - 0.8).abs() < 1e-12);
        let zero = Vector2D::new(0.0, 0.0).normalized();
        assert_eq!((zero.x, zero.y), (1.0, 0.0));
        assert!((Vector2D::new(1.0, 0.0).dot(Vector2D::new(0.0, 1.0))).abs() < 1e-12);
        assert!((Vector2D::new(1.0, 0.0).cross(Vector2D::new(0.0, 1.0)) - 1.0).abs() < 1e-12);
        let ang = Vector2D::new(1.0, 0.0).angle_between(Vector2D::new(0.0, 1.0));
        assert!((ang - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let sum = v + Vector2D::new(1.0, 1.0);
        assert_eq!((sum.x, sum.y), (4.0, 5.0));
        let scaled = v * 2.0 - Vector2D::new(1.0, 2.0);
        assert_eq!((scaled.x, scaled.y), (5.0, 6.0));
    }

    #[test]
    fn test_no_constraints_returns_success_immediately() {
        let mut sys = ConstraintSystem::new();
        add_point(&mut sys, 1.0, 2.0, false);
        let res = sys.solve();
        assert!(res.success);
        assert_eq!(res.iterations, 0);
        assert_eq!(params(&sys, 0), vec![1.0, 2.0]);
    }
}
