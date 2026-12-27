//! `cadrs` 命令行入口：clap 定义全部子命令 + 统一的「一行 JSON」输出协议。
//!
//! 输出协议（stdout，一行）：
//! - 成功：`{"ok":true,"command":"draw.line","data":{...}}`
//! - 失败：`{"ok":false,"command":"draw.line","error":{"code":"E_...","message":"...","hint":"..."}}`
//!
//! 退出码：0 成功；1 执行/IO/格式错误；2 用法错误（参数解析失败）。

mod exec;
mod tools;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};

#[derive(Parser, Debug)]
#[command(
    name = "cadrs",
    version,
    about = "Cadrs 2D CAD library CLI — draw, edit, constrain, render and exchange CAD drawings; JSON in, JSON out",
    arg_required_else_help = true,
    subcommand_required = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
// clap 命令行枚举只在进程入口构造一次，变体大小差异不影响热路径。
#[allow(clippy::large_enum_variant)]
pub enum Cmd {
    /// 文档：新建、摘要、改名/单位、体检、统计
    Doc(DocArgs),
    /// 图层：add / set / del / list / current
    Layer(LayerArgs),
    /// 绘图：line / polyline / rect / polygon / circle / arc / ellipse / point / text / spline / solid / hatch / dim / leader
    Draw(DrawArgs),
    /// 编辑：move / copy / rotate / scale / mirror / offset / trim / extend / fillet / chamfer / array / explode / set / erase
    Edit(EditArgs),
    /// 块：define / insert / list / explode
    Block(BlockArgs),
    /// 约束：add / list / remove / solve
    Constraint(ConstraintArgs),
    /// 查询：list / get / bbox / measure / pick / snap（只读）
    Query(QueryArgs),
    /// 视图：set / extents / show
    View(ViewArgs),
    /// 渲染为位图或 SVG：render <FILE> -o out.png
    Render(RenderArgs),
    /// 输出显示列表 Frame JSON：frame <FILE>
    Frame(FrameArgs),
    /// 导入导出：io import / io export
    Io(IoArgs),
    /// 历史：undo / redo / log
    History(HistoryArgs),
    /// 批量执行 JSON ops：apply <FILE> <ops.json | ->
    Apply(ApplyArgs),
    /// 执行脚本文件（每行一条 cadrs 命令，# 为注释）
    Run(RunArgs),
    /// 交互式文本 REPL：shell <FILE>
    Shell(ShellArgs),
    /// 打印全部 op 的机器可读目录（JSON）
    Ops(OpsArgs),
    /// 打印版本号
    Version,
    /// 自检：版本、特性、各格式支持情况
    Doctor,
}

#[derive(Args, Debug)]
pub struct DocArgs {
    #[command(subcommand)]
    pub cmd: DocCmd,
}

#[derive(Subcommand, Debug)]
pub enum DocCmd {
    /// 新建图纸文件
    New {
        file: PathBuf,
        /// 文档名（默认取文件名）
        #[arg(long, allow_hyphen_values = true)]
        name: Option<String>,
        /// 单位：mm | cm | m | km | in | ft | mi
        #[arg(long, allow_hyphen_values = true)]
        units: Option<String>,
    },
    /// 读取图纸摘要
    Info { file: PathBuf },
    /// 修改文档名 / 单位
    Set {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        name: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        units: Option<String>,
    },
    /// 扫描坏实体（NaN / 非正半径 / 空折线等）
    Audit { file: PathBuf },
    /// 按类型与图层统计实体数量
    Stats { file: PathBuf },
}

#[derive(Args, Debug)]
pub struct LayerArgs {
    #[command(subcommand)]
    pub cmd: LayerCmd,
}

#[derive(Subcommand, Debug)]
pub enum LayerCmd {
    /// 新增图层
    Add {
        file: PathBuf,
        name: String,
        #[arg(long, allow_hyphen_values = true)]
        color: Option<String>,
        #[arg(long = "line-weight", allow_hyphen_values = true)]
        line_weight: Option<f64>,
        #[arg(long = "line-type", allow_hyphen_values = true)]
        line_type: Option<String>,
        /// 图层绘制次序（z 大的压在 z 小的上面，可负数）
        #[arg(long, allow_hyphen_values = true)]
        z: Option<f64>,
    },
    /// 修改图层属性 / 重命名
    Set {
        file: PathBuf,
        name: String,
        #[arg(long, allow_hyphen_values = true)]
        color: Option<String>,
        #[arg(long = "line-weight", allow_hyphen_values = true)]
        line_weight: Option<f64>,
        #[arg(long = "line-type", allow_hyphen_values = true)]
        line_type: Option<String>,
        /// 图层绘制次序（z 大的压在 z 小的上面，可负数）
        #[arg(long, allow_hyphen_values = true)]
        z: Option<f64>,
        /// visible: on|off
        #[arg(long, allow_hyphen_values = true)]
        visible: Option<String>,
        /// locked: on|off
        #[arg(long, allow_hyphen_values = true)]
        locked: Option<String>,
        /// frozen: on|off
        #[arg(long, allow_hyphen_values = true)]
        frozen: Option<String>,
        #[arg(long = "new-name", allow_hyphen_values = true)]
        new_name: Option<String>,
    },
    /// 删除图层
    Del {
        file: PathBuf,
        name: String,
        #[arg(long = "move-to", allow_hyphen_values = true)]
        move_to: Option<String>,
        #[arg(long)]
        force: bool,
    },
    /// 列出图层
    List { file: PathBuf },
    /// 切换当前图层
    Current { file: PathBuf, name: String },
}

#[derive(Args, Debug)]
pub struct DrawArgs {
    #[command(subcommand)]
    pub cmd: DrawCmd,
}

/// draw 系列公共尾部参数：别名、图层、颜色、线型、线宽。
#[derive(Args, Debug, Clone, Default)]
pub struct Common {
    /// 实体别名（默认自动分配 eN）
    #[arg(long = "as", allow_hyphen_values = true)]
    pub as_name: Option<String>,
    /// 目标图层名（默认当前图层）
    #[arg(long, allow_hyphen_values = true)]
    pub layer: Option<String>,
    /// 颜色：#RRGGBB / [r,g,b] / ACI 1~255
    #[arg(long, allow_hyphen_values = true)]
    pub color: Option<String>,
    /// 线型：CONTINUOUS/DASHED/HIDDEN/CENTER/DASHDOT/DOTTED/PHANTOM/BYLAYER
    #[arg(long = "linetype", alias = "line-type", allow_hyphen_values = true)]
    pub linetype: Option<String>,
    /// 线宽（mm，>0）
    #[arg(long = "line-weight", allow_hyphen_values = true)]
    pub line_weight: Option<f64>,
}

impl Common {
    pub fn apply(&self, m: &mut serde_json::Map<String, Value>) {
        if let Some(a) = &self.as_name {
            m.insert("as".into(), json!(a));
        }
        if let Some(l) = &self.layer {
            m.insert("layer".into(), json!(l));
        }
        if let Some(c) = &self.color {
            m.insert("color".into(), json!(c));
        }
        if let Some(lt) = &self.linetype {
            m.insert("linetype".into(), json!(lt));
        }
        if let Some(lw) = self.line_weight {
            m.insert("line_weight".into(), json!(lw));
        }
    }
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum DrawCmd {
    /// 直线 --from X,Y --to X,Y
    Line {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        from: String,
        #[arg(long, allow_hyphen_values = true)]
        to: String,
        #[command(flatten)]
        common: Common,
    },
    /// 多段线 --points "X,Y X,Y ..." [--closed]
    Polyline {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[arg(long)]
        closed: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 矩形 --from X,Y --to X,Y [--fillet R]（R>0 时生成圆角矩形）
    Rect {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        from: String,
        #[arg(long, allow_hyphen_values = true)]
        to: String,
        /// 圆角半径（自动夹到短边的一半）
        #[arg(long, allow_hyphen_values = true)]
        fillet: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 正多边形 --center X,Y --radius R --sides N
    Polygon {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: f64,
        #[arg(long, allow_hyphen_values = true)]
        sides: u32,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 圆 --center X,Y (--radius R | --diameter D)
    Circle {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        diameter: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 圆弧：--center X,Y --radius R --start DEG --end DEG [--cw] 或 --3p P1 P2 P3
    Arc {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        start: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        end: Option<f64>,
        /// 顺时针扫掠
        #[arg(long)]
        cw: bool,
        /// 三点弧：起点 中间点 终点
        #[arg(long = "3p", value_names = ["P1", "P2", "P3"], num_args = 3, allow_hyphen_values = true)]
        three_p: Option<Vec<String>>,
        #[command(flatten)]
        common: Common,
    },
    /// 椭圆 --center X,Y --rx A --ry B
    Ellipse {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        rx: f64,
        #[arg(long, allow_hyphen_values = true)]
        ry: f64,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 点 --at X,Y
    Point {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[command(flatten)]
        common: Common,
    },
    /// 文字 --at X,Y --text "..."（支持多行、左/中/右/居中、中文轮廓字体回退）
    Text {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        text: String,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        align: Option<String>,
        #[arg(long = "width-factor", allow_hyphen_values = true)]
        width_factor: Option<f64>,
        #[arg(long)]
        bold: bool,
        #[arg(long)]
        italic: bool,
        #[arg(long)]
        underline: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 样条曲线 --points "X,Y ..."（≥3 点）
    Spline {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[command(flatten)]
        common: Common,
    },
    /// 实心四边形 --points "X,Y ..."（3~4 点）[--color C]
    Solid {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[command(flatten)]
        common: Common,
    },
    /// 填充 --boundary "X,Y ..." [--hole "X,Y ..."] [--pattern ANSI31|ANSI37|GRID|CROSS|LINE|SOLID...] [--scale S] [--angle DEG]
    Hatch {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        boundary: String,
        /// 孔洞边界（可重复）："X,Y X,Y ..."
        #[arg(long = "hole", allow_hyphen_values = true)]
        hole: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        pattern: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        scale: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        angle: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 标注：linear / aligned / radial / diameter / angular / chain（连续标注）
    Dim {
        #[command(subcommand)]
        cmd: DimCmd,
    },
    /// 引线标注 --points "X,Y ..." --text "..."
    Leader {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[arg(long, allow_hyphen_values = true)]
        text: String,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 中心标记 --center X,Y (--radius R | --size S) [--extend E]
    #[command(name = "center-mark", visible_alias = "center_mark")]
    CenterMark {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        size: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        extend: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 基准符号 --letter A --point X,Y [--direction "0,-1"] [--height H] [--distance D] [--box-at X,Y]
    Datum {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        letter: String,
        #[arg(long, allow_hyphen_values = true)]
        point: String,
        #[arg(long, allow_hyphen_values = true)]
        direction: Option<String>,
        #[arg(long = "frame-at", allow_hyphen_values = true)]
        frame_at: Option<String>,
        #[arg(long = "box-size", allow_hyphen_values = true)]
        box_size: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        distance: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 表面粗糙度符号 --at X,Y --value "Ra 3.2"（或 --ra 3.2）[--height H] [--angle DEG] [--removed] [--no-shelf]
    #[command(name = "surface-finish", visible_alias = "surface_finish")]
    SurfaceFinish {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        value: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        ra: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        angle: Option<f64>,
        /// 去除材料（闭合三角）符号
        #[arg(long)]
        removed: bool,
        /// 不画文字横线（文字直接置于长臂上方）
        #[arg(long = "no-shelf")]
        no_shelf: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 形位公差框格 --at X,Y --symbol perpendicularity --tolerance 0.02 [--datums "A B"] [--points "X,Y ..."]
    Fcf {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        symbol: String,
        #[arg(long, allow_hyphen_values = true)]
        tolerance: String,
        #[arg(long, allow_hyphen_values = true)]
        datums: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        points: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        /// 引线不画起点箭头
        #[arg(long = "no-arrow")]
        no_arrow: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 零件序号气泡 --at X,Y --number 5 [--points "X,Y ..."] [--height H] [--radius R]
    Balloon {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        number: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        text: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        points: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        /// 引线不画起点箭头
        #[arg(long = "no-arrow")]
        no_arrow: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 建筑轴号气泡 --at X,Y --label A [--radius R] [--height H] [--tail L] [--direction "0,-1"]
    #[command(name = "grid-bubble", visible_alias = "grid_bubble")]
    GridBubble {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        label: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        tail: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        direction: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// 建筑标高符号 --at X,Y --value "±0.000" [--height H] [--side right|left] [--shelf-length L]
    #[command(name = "level-mark", visible_alias = "level_mark")]
    LevelMark {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        value: String,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        side: Option<String>,
        #[arg(long = "shelf-length", allow_hyphen_values = true)]
        shelf_length: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 指北针 --at X,Y [--radius R] [--angle DEG] [--label N]
    #[command(name = "north-arrow", visible_alias = "north_arrow")]
    NorthArrow {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        angle: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        label: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 图示比例尺 --at X,Y --segment L [--count N] [--height H] [--labels "0,10,20"] [--step S]
    #[command(name = "scale-bar", visible_alias = "scale_bar")]
    ScaleBar {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        segment: f64,
        #[arg(long, allow_hyphen_values = true)]
        count: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long = "text-height", allow_hyphen_values = true)]
        text_height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        labels: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        step: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 详图/剖切索引符号 --at X,Y --top A [--bottom "JS-04"] [--radius R] [--points "X,Y ..."]
    #[command(name = "index-symbol", visible_alias = "index_symbol")]
    IndexSymbol {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        top: String,
        #[arg(long, allow_hyphen_values = true)]
        bottom: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        points: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        /// 引线不画起点箭头
        #[arg(long = "no-arrow")]
        no_arrow: bool,
        #[command(flatten)]
        common: Common,
    },
    /// 修订云线 --from X,Y --to X,Y（或 --points "X,Y ..."） [--radius R]
    #[command(name = "revision-cloud", visible_alias = "revision_cloud")]
    RevisionCloud {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        from: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        to: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        points: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// PCB 焊盘 --at X,Y --size W,H [--shape roundrect|rect|circle|oval] [--radius R] [--rotation DEG] [--drill D] [--outline-layer L]
    #[command(name = "pcb-pad", visible_alias = "pcb_pad")]
    PcbPad {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        size: String,
        #[arg(long, allow_hyphen_values = true)]
        shape: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        drill: Option<f64>,
        /// 焊盘外轮廓描边图层
        #[arg(long = "outline-layer", allow_hyphen_values = true)]
        outline_layer: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// PCB 过孔 --at X,Y [--pad 0.45] [--drill 0.20] [--kind through|blind|buried|micro] [--outline-layer L]
    #[command(name = "pcb-via", visible_alias = "pcb_via")]
    PcbVia {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        pad: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        drill: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        kind: Option<String>,
        #[arg(long = "outline-layer", allow_hyphen_values = true)]
        outline_layer: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// PCB 走线 --points "X,Y X,Y ..." --width W [--closed] [--cap round|square|butt] [--joint round|miter]
    #[command(name = "pcb-trace", visible_alias = "pcb_trace")]
    PcbTrace {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[arg(long, allow_hyphen_values = true)]
        width: f64,
        #[arg(long)]
        closed: bool,
        #[arg(long, allow_hyphen_values = true)]
        cap: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        joint: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// PCB 铺铜 --boundary "X,Y X,Y ..." [--pattern SOLID|ANSI31|...] [--scale S] [--angle DEG] [--clearance C] [--holes JSON] [--keepouts JSON] [--thermals JSON]
    #[command(name = "pcb-pour", visible_alias = "pcb_pour")]
    PcbPour {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        boundary: String,
        #[arg(long, allow_hyphen_values = true)]
        pattern: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        scale: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        angle: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        clearance: Option<f64>,
        /// 额外挖空环：JSON，如 "[[[x,y],[x,y],[x,y]]]"
        #[arg(long, allow_hyphen_values = true)]
        holes: Option<String>,
        /// 禁布圆：JSON，如 "[{\"at\":[x,y],\"r\":0.45}]" 或 "[[x,y,r]]"
        #[arg(long, allow_hyphen_values = true)]
        keepouts: Option<String>,
        /// 热焊盘：JSON，如 "[{\"at\":[x,y],\"r\":0.6,\"spokes\":4,\"width\":0.3}]"
        #[arg(long, allow_hyphen_values = true)]
        thermals: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// PCB 封装 --kind chip|dual|quad|bga|fpc|usb_c|crystal --at X,Y（其余参数见 --help）
    #[command(name = "pcb-footprint", visible_alias = "pcb_footprint")]
    PcbFootprint {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        kind: String,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        scale: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        body: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        pad: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        pitch: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        gap: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        preset: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        pins: Option<u32>,
        #[arg(long = "pins-left", allow_hyphen_values = true)]
        pins_left: Option<u32>,
        #[arg(long = "pins-right", allow_hyphen_values = true)]
        pins_right: Option<u32>,
        #[arg(long = "row-gap", allow_hyphen_values = true)]
        row_gap: Option<f64>,
        #[arg(long = "center-pad", allow_hyphen_values = true)]
        center_pad: Option<String>,
        /// 中心焊盘散热过孔 JSON：{"rows":3,"cols":3,"pitch":0.9,"pad":0.3,"drill":0.15}
        #[arg(long = "thermal-vias", allow_hyphen_values = true)]
        thermal_vias: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        rows: Option<u32>,
        #[arg(long, allow_hyphen_values = true)]
        cols: Option<u32>,
        /// bga 空置球位 JSON：["4,4","5,5"] 或 [[4,4],[5,5]]
        #[arg(long, allow_hyphen_values = true)]
        depopulate: Option<String>,
        /// bga 中央空置块 JSON：[rows, cols]
        #[arg(long = "depop-center", allow_hyphen_values = true)]
        depop_center: Option<String>,
        /// bga 外围扇出 JSON：{"pad":0.25,"drill":0.10,"offset":0.52,"stub":0.1,"via_layer":"VIA"}
        #[arg(long, allow_hyphen_values = true)]
        fanout: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        anchor: Option<String>,
        #[arg(long = "body-depth", allow_hyphen_values = true)]
        body_depth: Option<f64>,
        #[arg(long)]
        polarity: bool,
        #[arg(long = "courtyard-margin", allow_hyphen_values = true)]
        courtyard_margin: Option<f64>,
        #[arg(long = "outline-layer", allow_hyphen_values = true)]
        outline_layer: Option<String>,
        #[arg(long = "silk-layer", allow_hyphen_values = true)]
        silk_layer: Option<String>,
        #[arg(long = "courtyard-layer", allow_hyphen_values = true)]
        courtyard_layer: Option<String>,
        #[arg(long = "via-layer", allow_hyphen_values = true)]
        via_layer: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        refdes: Option<String>,
        #[arg(long = "refdes-layer", allow_hyphen_values = true)]
        refdes_layer: Option<String>,
        #[arg(long = "refdes-height", allow_hyphen_values = true)]
        refdes_height: Option<f64>,
        #[arg(long = "refdes-side", allow_hyphen_values = true)]
        refdes_side: Option<String>,
        #[arg(long = "refdes-at", allow_hyphen_values = true)]
        refdes_at: Option<String>,
        #[command(flatten)]
        common: Common,
    },
}

#[derive(Subcommand, Debug)]
pub enum DimCmd {
    /// 线性标注 --p1 X,Y --p2 X,Y [--at X,Y] [--text-height H]
    Linear(DimLinearArgs),
    /// 对齐标注（同 linear）
    Aligned(DimLinearArgs),
    /// 半径标注 --center X,Y --point X,Y
    Radial(DimRadialArgs),
    /// 直径标注 --center X,Y --point X,Y
    Diameter(DimRadialArgs),
    /// 角度标注 --vertex V --p1 P1 --p2 P2
    Angular(DimAngularArgs),
    /// 连续标注 --points "X,Y X,Y ..." [--at X,Y | --offset D]（一个命令生成整条尺寸链）
    Chain(DimChainArgs),
}

#[derive(Args, Debug)]
pub struct DimLinearArgs {
    pub file: PathBuf,
    #[arg(long, allow_hyphen_values = true)]
    pub p1: String,
    #[arg(long, allow_hyphen_values = true)]
    pub p2: String,
    #[arg(long, allow_hyphen_values = true)]
    pub at: Option<String>,
    #[arg(long = "text-height", allow_hyphen_values = true)]
    pub text_height: Option<f64>,
    /// 自定义标注文字（替换自动测量数值）
    #[arg(long, allow_hyphen_values = true)]
    pub text: Option<String>,
    /// 标注文字前缀
    #[arg(long, allow_hyphen_values = true)]
    pub prefix: Option<String>,
    /// 标注文字后缀
    #[arg(long, allow_hyphen_values = true)]
    pub suffix: Option<String>,
    #[command(flatten)]
    pub common: Common,
}

#[derive(Args, Debug)]
pub struct DimRadialArgs {
    pub file: PathBuf,
    #[arg(long, allow_hyphen_values = true)]
    pub center: String,
    #[arg(long, allow_hyphen_values = true)]
    pub point: Option<String>,
    #[arg(long, allow_hyphen_values = true)]
    pub radius: Option<f64>,
    #[arg(long = "text-height", allow_hyphen_values = true)]
    pub text_height: Option<f64>,
    /// 自定义标注文字（替换自动测量数值）
    #[arg(long, allow_hyphen_values = true)]
    pub text: Option<String>,
    /// 标注文字前缀
    #[arg(long, allow_hyphen_values = true)]
    pub prefix: Option<String>,
    /// 标注文字后缀
    #[arg(long, allow_hyphen_values = true)]
    pub suffix: Option<String>,
    #[command(flatten)]
    pub common: Common,
}

#[derive(Args, Debug)]
pub struct DimAngularArgs {
    pub file: PathBuf,
    #[arg(long, allow_hyphen_values = true)]
    pub vertex: String,
    #[arg(long, allow_hyphen_values = true)]
    pub p1: String,
    #[arg(long, allow_hyphen_values = true)]
    pub p2: String,
    #[arg(long = "text-height", allow_hyphen_values = true)]
    pub text_height: Option<f64>,
    /// 自定义标注文字（替换自动测量数值）
    #[arg(long, allow_hyphen_values = true)]
    pub text: Option<String>,
    /// 标注文字前缀
    #[arg(long, allow_hyphen_values = true)]
    pub prefix: Option<String>,
    /// 标注文字后缀
    #[arg(long, allow_hyphen_values = true)]
    pub suffix: Option<String>,
    #[command(flatten)]
    pub common: Common,
}

#[derive(Args, Debug)]
pub struct DimChainArgs {
    pub file: PathBuf,
    /// 连续测量点："X1,Y1 X2,Y2 X3,Y3 ..."（≥2 点，通常共线）
    #[arg(long, allow_hyphen_values = true)]
    pub points: String,
    /// 尺寸线经过的点（只取相对基线的法向偏移）
    #[arg(long, allow_hyphen_values = true)]
    pub at: Option<String>,
    /// 尺寸线有符号法向偏移（正值在轴前进方向左侧）
    #[arg(long, allow_hyphen_values = true)]
    pub offset: Option<f64>,
    #[arg(long = "text-height", allow_hyphen_values = true)]
    pub text_height: Option<f64>,
    /// 各分段标注文字前缀
    #[arg(long, allow_hyphen_values = true)]
    pub prefix: Option<String>,
    /// 各分段标注文字后缀
    #[arg(long, allow_hyphen_values = true)]
    pub suffix: Option<String>,
    #[command(flatten)]
    pub common: Common,
}

#[derive(Args, Debug)]
pub struct EditArgs {
    #[command(subcommand)]
    pub cmd: EditCmd,
}

#[derive(Subcommand, Debug)]
pub enum EditCmd {
    /// 平移 <T>... --by DX,DY（或 --to X,Y）
    Move {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        by: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        to: Option<String>,
        #[arg(long = "as", allow_hyphen_values = true)]
        as_name: Option<String>,
    },
    /// 复制并平移 <T>... --by DX,DY [--as NAME]
    Copy {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        by: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        to: Option<String>,
        #[arg(long = "as", allow_hyphen_values = true)]
        as_name: Option<String>,
    },
    /// 旋转 <T>... --center X,Y --angle DEG
    Rotate {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        angle: f64,
    },
    /// 缩放 <T>... --center X,Y --factor F
    Scale {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        center: String,
        #[arg(long, allow_hyphen_values = true)]
        factor: f64,
    },
    /// 镜像 <T>... --axis X1,Y1,X2,Y2
    Mirror {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        axis: String,
    },
    /// 偏移 <T>... --distance D [--side left|right]
    Offset {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        distance: f64,
        #[arg(long, allow_hyphen_values = true)]
        side: Option<String>,
    },
    /// 裁剪直线 <T> --at X,Y
    Trim {
        file: PathBuf,
        target: String,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
    },
    /// 延长直线 <T> --by LEN [--end start|end|both]
    Extend {
        file: PathBuf,
        target: String,
        #[arg(long, allow_hyphen_values = true)]
        by: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        end: Option<String>,
    },
    /// 倒圆角 <T1> <T2> --radius R [--as NAME]
    Fillet {
        file: PathBuf,
        t1: String,
        t2: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: f64,
        #[arg(long = "as", allow_hyphen_values = true)]
        as_name: Option<String>,
    },
    /// 倒角 <T1> <T2> --d1 D [--d2 D] [--distance D] [--as NAME]
    Chamfer {
        file: PathBuf,
        t1: String,
        t2: String,
        #[arg(long, allow_hyphen_values = true)]
        d1: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        d2: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        distance: Option<f64>,
        #[arg(long = "as", allow_hyphen_values = true)]
        as_name: Option<String>,
    },
    /// 阵列 <T>...（矩形：--rows --cols --spacing DX,DY；环形：--polar --center X,Y --count N [--angle DEG]）
    Array {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        rows: Option<u32>,
        #[arg(long, allow_hyphen_values = true)]
        cols: Option<u32>,
        #[arg(long, allow_hyphen_values = true)]
        spacing: Option<String>,
        #[arg(long)]
        polar: bool,
        #[arg(long, allow_hyphen_values = true)]
        center: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        count: Option<u32>,
        #[arg(long, allow_hyphen_values = true)]
        angle: Option<f64>,
    },
    /// 分解 <T>...（多段线→线段；块参照→实体）
    Explode {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
    },
    /// 修改图层/颜色/线型 <T>... [--layer L] [--color C] [--linetype LT]
    Set {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        layer: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        color: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        linetype: Option<String>,
    },
    /// 删除 <T>...
    Erase {
        file: PathBuf,
        #[arg(required = true)]
        targets: Vec<String>,
    },
}

#[derive(Args, Debug)]
pub struct BlockArgs {
    #[command(subcommand)]
    pub cmd: BlockCmd,
}

#[derive(Subcommand, Debug)]
pub enum BlockCmd {
    /// 定义块 <NAME> <T>... [--base X,Y]（原实体移入块定义）
    Define {
        file: PathBuf,
        name: String,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long, allow_hyphen_values = true)]
        base: Option<String>,
    },
    /// 插入块 <NAME> --at X,Y [--scale S] [--scale-x SX] [--scale-y SY] [--rotation DEG]
    Insert {
        file: PathBuf,
        name: String,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        scale: Option<f64>,
        #[arg(long = "scale-x", allow_hyphen_values = true)]
        scale_x: Option<f64>,
        #[arg(long = "scale-y", allow_hyphen_values = true)]
        scale_y: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        rotation: Option<f64>,
        #[command(flatten)]
        common: Common,
    },
    /// 列出块定义
    List { file: PathBuf },
    /// 展开块参照 <T>
    Explode { file: PathBuf, target: String },
}

#[derive(Args, Debug)]
pub struct ConstraintArgs {
    #[command(subcommand)]
    pub cmd: ConstraintCmd,
}

#[derive(Subcommand, Debug)]
pub enum ConstraintCmd {
    /// 添加约束 <TYPE> --entities e1,e2 [--value V（angle 用，度）] [--fix e1]
    Add {
        file: PathBuf,
        kind: String,
        #[arg(long, allow_hyphen_values = true)]
        entities: String,
        #[arg(long, allow_hyphen_values = true)]
        value: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        fix: Option<String>,
    },
    /// 列出约束
    List { file: PathBuf },
    /// 移除约束（0 起下标）
    Remove { file: PathBuf, index: usize },
    /// 求解全部约束并回写实体
    Solve {
        file: PathBuf,
        #[arg(long = "max-iterations", allow_hyphen_values = true)]
        max_iterations: Option<usize>,
    },
}

#[derive(Args, Debug)]
pub struct QueryArgs {
    #[command(subcommand)]
    pub cmd: QueryCmd,
}

#[derive(Subcommand, Debug)]
pub enum QueryCmd {
    /// 列出实体 [--layer L] [--type line]
    List {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        layer: Option<String>,
        #[arg(long = "type", allow_hyphen_values = true)]
        entity_type: Option<String>,
    },
    /// 读取实体详情
    Get { file: PathBuf, target: String },
    /// 外接矩形 [<T>...]
    Bbox { file: PathBuf, targets: Vec<String> },
    /// 测量：distance / angle / area / radius / perimeter
    Measure {
        #[command(subcommand)]
        kind: MeasureCmd,
    },
    /// 在世界坐标处拾取实体 --at X,Y [--tol PX] [--view ...]
    Pick {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        tol: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        view: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        width: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
    },
    /// 对象捕捉 --at X,Y [--types endpoint,midpoint] [--radius PX] [--intersections]
    Snap {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        #[arg(long, allow_hyphen_values = true)]
        radius: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        types: Option<String>,
        #[arg(long)]
        intersections: bool,
        #[arg(long, allow_hyphen_values = true)]
        view: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        width: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
    },
    /// 文字排版尺寸：text-size [FILE] --text "..." [--height H] [--width-factor F]
    #[command(name = "text-size", visible_alias = "text_size")]
    TextSize {
        file: Option<PathBuf>,
        #[arg(long, allow_hyphen_values = true)]
        text: String,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
        #[arg(long = "width-factor", allow_hyphen_values = true)]
        width_factor: Option<f64>,
    },
}

#[derive(Subcommand, Debug)]
pub enum MeasureCmd {
    /// 距离：--from X,Y --to X,Y 或 --target T（直线长度）
    Distance {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        from: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        to: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        target: Option<String>,
    },
    /// 角度：--vertex V --p1 P1 --p2 P2（度）或 --targets l1,l2（两直线夹角）
    Angle {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        vertex: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        p1: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        p2: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        targets: Option<String>,
    },
    /// 面积：--targets T（闭合多段线/圆/椭圆/实心/填充）或 --points "X,Y ..."（任意多边形）
    Area {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        targets: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        points: Option<String>,
    },
    /// 半径：<T>（圆 / 圆弧）
    Radius { file: PathBuf, target: String },
    /// 周长 / 长度：<T>（多段线 / 直线 / 圆 / 椭圆 / 圆弧 / 样条）
    Perimeter { file: PathBuf, target: String },
}

#[derive(Args, Debug)]
pub struct ViewArgs {
    #[command(subcommand)]
    pub cmd: ViewCmd,
}

#[derive(Subcommand, Debug)]
pub enum ViewCmd {
    /// 设置存储视图：--center X,Y --scale PX_PER_UNIT 或 --window X,Y,W,H
    Set {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        center: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        scale: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        window: Option<String>,
    },
    /// 存储视图适配文档外接矩形
    Extents {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        width: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<f64>,
    },
    /// 读取当前存储视图
    Show { file: PathBuf },
}

#[derive(Args, Debug)]
pub struct RenderArgs {
    pub file: PathBuf,
    /// 输出文件：.png / .jpg / .jpeg / .webp / .bmp / .svg
    #[arg(short, long)]
    pub output: PathBuf,
    #[arg(long, allow_hyphen_values = true)]
    pub width: Option<u32>,
    #[arg(long, allow_hyphen_values = true)]
    pub height: Option<u32>,
    /// 背景色 #RRGGBB（默认白色）
    #[arg(long, allow_hyphen_values = true)]
    pub bg: Option<String>,
    /// 四周留白（像素，默认 24）
    #[arg(long, allow_hyphen_values = true)]
    pub padding: Option<f64>,
    /// 线宽倍率（默认 1.0）
    #[arg(long = "line-width", allow_hyphen_values = true)]
    pub line_width: Option<f64>,
    /// 视图：extents（默认）| stored | window:x,y,w,h
    #[arg(long, allow_hyphen_values = true)]
    pub view: Option<String>,
    /// 叠加背景栅格
    #[arg(long)]
    pub grid: bool,
    /// 栅格间距（世界单位）
    #[arg(long = "grid-step", allow_hyphen_values = true)]
    pub grid_step: Option<f64>,
    /// 不使用图层/实体颜色（统一按背景对比色）
    #[arg(long = "no-layer-color")]
    pub no_layer_color: bool,
    /// 超采样倍率 1~4（默认 2）
    #[arg(long, allow_hyphen_values = true)]
    pub supersample: Option<u32>,
}

#[derive(Args, Debug)]
pub struct FrameArgs {
    pub file: PathBuf,
    #[arg(long, allow_hyphen_values = true)]
    pub width: Option<u32>,
    #[arg(long, allow_hyphen_values = true)]
    pub height: Option<u32>,
    /// 视图：extents（默认）| stored | window:x,y,w,h
    #[arg(long, allow_hyphen_values = true)]
    pub view: Option<String>,
    #[arg(long)]
    pub grid: bool,
    #[arg(long = "grid-step", allow_hyphen_values = true)]
    pub grid_step: Option<f64>,
    /// 选中实体（逗号分隔别名或 UUID）
    #[arg(long, allow_hyphen_values = true)]
    pub selection: Option<String>,
    /// 为选中实体输出夹点标记
    #[arg(long)]
    pub grips: bool,
    /// 捕捉标记：x,y[,kind] 或 at:x,y[,kind]
    #[arg(long = "snap-marker", allow_hyphen_values = true)]
    pub snap_marker: Option<String>,
    /// 背景色 #RRGGBB（默认白色）
    #[arg(long, allow_hyphen_values = true)]
    pub bg: Option<String>,
    #[arg(long = "no-layer-color")]
    pub no_layer_color: bool,
    /// 同时把 Frame JSON 写入文件
    #[arg(long, allow_hyphen_values = true)]
    pub output: Option<PathBuf>,
    /// 美化输出（缩进）
    #[arg(long)]
    pub pretty: bool,
}

#[derive(Args, Debug)]
pub struct IoArgs {
    #[command(subcommand)]
    pub cmd: IoCmd,
}

#[derive(Subcommand, Debug)]
pub enum IoCmd {
    /// 导入 DXF / SVG 为图纸文件：io import <IN> -o <OUT> [--force]
    Import {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        force: bool,
    },
    /// 导出：io export <FILE> -o <OUT.(dxf|svg|json|cadr|png|jpg|webp|bmp)>
    Export {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        width: Option<u32>,
        #[arg(long, allow_hyphen_values = true)]
        height: Option<u32>,
    },
}

#[derive(Args, Debug)]
pub struct HistoryArgs {
    #[command(subcommand)]
    pub cmd: HistoryCmd,
}

#[derive(Subcommand, Debug)]
pub enum HistoryCmd {
    /// 撤销 [--steps N]
    Undo {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        steps: Option<usize>,
    },
    /// 重做 [--steps N]
    Redo {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        steps: Option<usize>,
    },
    /// 查看撤销/重做栈
    Log { file: PathBuf },
}

#[derive(Args, Debug)]
pub struct ApplyArgs {
    pub file: PathBuf,
    /// ops JSON 文件路径，或 "-" 从 stdin 读取
    pub ops: String,
    /// 只校验并执行，不写回文件
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

#[derive(Args, Debug)]
pub struct RunArgs {
    pub file: PathBuf,
    /// 脚本文件：每行一条命令（不含 FILE），# 开头为注释
    pub script: PathBuf,
}

#[derive(Args, Debug)]
pub struct ShellArgs {
    pub file: PathBuf,
}

#[derive(Args, Debug)]
pub struct OpsArgs {
    /// JSON 输出（默认即 JSON，保留该标志以兼容脚本）
    #[arg(long)]
    pub json: bool,
    /// 缩进美化
    #[arg(long)]
    pub pretty: bool,
}

fn main() {
    // clap 派生解析在 debug 构建下对大型子命令树栈帧很大，Windows 默认 1MB 主线程栈可能溢出；
    // 统一放到 16MB 栈的独立线程里运行整个 CLI。
    let res = std::thread::Builder::new()
        .name("cadrs-cli".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(run_cli)
        .expect("spawn cadrs-cli thread")
        .join();
    if res.is_err() {
        std::process::exit(101);
    }
}

fn run_cli() {
    use clap::error::ErrorKind;

    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let kind = e.kind();
            if matches!(kind, ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                let _ = e.print();
                std::process::exit(0);
            }
            if kind == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
                // 缺少子命令：帮助文本走 stderr，stdout 仍给出一行 JSON 用法错误，退出码 2
                let _ = e.print();
                let env = json!({
                    "ok": false,
                    "command": "cadrs",
                    "error": {"code": "E_USAGE", "message": "缺少子命令", "hint": "运行 cadrs --help 或 cadrs ops 查看用法"}
                });
                println!("{env}");
                std::process::exit(2);
            }
            let msg = e.render().to_string();
            let first = msg.lines().next().unwrap_or("invalid arguments").trim().to_string();
            let env = json!({
                "ok": false,
                "command": "cadrs",
                "error": {"code": "E_USAGE", "message": first, "hint": "运行 cadrs --help 或 cadrs ops 查看用法"}
            });
            println!("{env}");
            std::process::exit(2);
        }
    };

    match exec::run_top(&cli) {
        Ok(()) => {}
        Err(err) => {
            let cmd = exec::command_name(&cli.cmd);
            let env = json!({"ok": false, "command": cmd, "error": err});
            println!("{env}");
            std::process::exit(err.exit_code());
        }
    }
}