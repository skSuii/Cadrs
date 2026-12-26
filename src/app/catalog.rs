//! op 目录：机器可读的能力清单（`cadrs ops --json`、`cadrs apply --list`、C ABI 查询共用）。
//!
//! Agent 可以先读取目录，再构造 `{"ops":[...]}` 交给 `cadrs apply`。

use serde_json::{json, Value};

/// 单个 op 的参数规格。`ty` 以 `?` 开头表示可选。
#[derive(Debug, Clone, Copy)]
pub struct ParamSpec {
    pub name: &'static str,
    pub ty: &'static str,
    pub desc: &'static str,
    pub example: &'static str,
}

/// 单个 op 的规格。
#[derive(Debug, Clone, Copy)]
pub struct OpSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub params: &'static [ParamSpec],
    pub returns: &'static str,
}

const fn p(name: &'static str, ty: &'static str, desc: &'static str, example: &'static str) -> ParamSpec {
    ParamSpec { name, ty, desc, example }
}

// 常用参数（以 &'static [ParamSpec] 复用会丢失描述，这里各 op 显式列出）

static DOC_SET: &[ParamSpec] = &[
    p("name", "?string", "文档名", "\"我的图纸\""),
    p("units", "?enum", "单位：mm | cm | m | km | in | ft | mi", "\"mm\""),
];

static LAYER_ADD: &[ParamSpec] = &[
    p("name", "string", "图层名（不可重复）", "\"WALL\""),
    p("color", "?color", "图层颜色 #RRGGBB / [r,g,b] / ACI", "\"#CC3333\""),
    p("line_weight", "?number", "默认线宽（mm）", "0.5"),
    p("line_type", "?enum", "线型：CONTINUOUS | DASHED | HIDDEN | CENTER | DASHDOT | DOTTED", "\"DASHED\""),
    p("z", "?number", "图层绘制次序（z 大的整体压在上面，可负数；缺省 0）", "-10"),
];

static LAYER_SET: &[ParamSpec] = &[
    p("name", "string", "要修改的图层名", "\"WALL\""),
    p("color", "?color", "颜色", "\"#3366CC\""),
    p("line_weight", "?number", "线宽（mm）", "0.35"),
    p("line_type", "?enum", "线型（大写）", "\"CENTER\""),
    p("z", "?number", "图层绘制次序（z 大的整体压在上面）", "10"),
    p("visible", "?bool", "显示/隐藏（false → hidden）", "false"),
    p("locked", "?bool", "锁定（true → locked，不可编辑但仍显示）", "true"),
    p("frozen", "?bool", "冻结（true → frozen，不显示不参与拾取）", "true"),
    p("new_name", "?string", "重命名图层", "\"WALL-OLD\""),
];

static LAYER_DEL: &[ParamSpec] = &[
    p("name", "string", "要删除的图层名（不能删最后一个图层）", "\"TEMP\""),
    p("move_to", "?string", "把图层上的实体迁移到该图层", "\"WALL\""),
    p("force", "?bool", "强制删除（实体失去图层归属）", "false"),
];

static LAYER_NAME: &[ParamSpec] = &[p("name", "string", "图层名", "\"WALL\"")];

static LAYER_LIST: &[ParamSpec] = &[];

static DRAW_LINE: &[ParamSpec] = &[
    p("from", "point", "起点", "[0,0]"),
    p("to", "point", "终点", "[100,0]"),
    p("linetype", "?enum", "线型：DASHED | HIDDEN | CENTER | DASHDOT | DOTTED | PHANTOM | CONTINUOUS", "\"DASHED\""),
    p("line_weight", "?number", "线宽覆盖（mm，0.25mm = 1px）", "0.5"),
    p("as", "?string", "实体别名（默认自动 eN）", "\"wall1\""),
    p("layer", "?string", "图层名（默认当前图层）", "\"WALL\""),
    p("color", "?color", "实体颜色覆盖", "\"#222222\""),
];

static DRAW_POLYLINE: &[ParamSpec] = &[
    p("points", "point[]", "顶点列表（≥2）", "\"0,0 100,0 100,60\""),
    p("closed", "?bool", "是否闭合", "true"),
    p("linetype", "?enum", "线型：DASHED | HIDDEN | CENTER | DASHDOT | DOTTED | PHANTOM | CONTINUOUS", "\"CENTER\""),
    p("line_weight", "?number", "线宽覆盖（mm）", "0.35"),
    p("as", "?string", "别名", "\"outline\""),
    p("layer", "?string", "图层", "\"WALL\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_RECT: &[ParamSpec] = &[
    p("from", "point", "一个角点", "[0,0]"),
    p("to", "point", "对角点", "[120,80]"),
    p("fillet", "?number", "圆角半径（>0 生成圆角矩形，也可写 radius；默认直角）", "8"),
    p("linetype", "?enum", "线型：DASHED | HIDDEN | CENTER | DASHDOT | DOTTED | PHANTOM | CONTINUOUS", "\"DASHED\""),
    p("line_weight", "?number", "线宽覆盖（mm，0.25mm = 1px）", "0.5"),
    p("as", "?string", "别名", "\"room\""),
    p("layer", "?string", "图层", "\"WALL\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_POLYGON: &[ParamSpec] = &[
    p("center", "point", "中心", "[0,0]"),
    p("radius", "number", "外接圆半径（>0）", "30"),
    p("sides", "integer", "边数（≥3）", "6"),
    p("rotation", "?number", "旋转角（度）", "30"),
    p("as", "?string", "别名", "\"hex\""),
    p("layer", "?string", "图层", "\"WALL\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_CIRCLE: &[ParamSpec] = &[
    p("center", "point", "圆心", "[50,50]"),
    p("radius", "?number", "半径（与 diameter 二选一）", "25"),
    p("diameter", "?number", "直径（与 radius 二选一）", "50"),
    p("as", "?string", "别名", "\"hole1\""),
    p("layer", "?string", "图层", "\"HOLE\""),
    p("color", "?color", "颜色", "\"#FF0000\""),
];

static DRAW_ARC: &[ParamSpec] = &[
    p("center", "?point", "圆心（模式 A）", "[0,0]"),
    p("radius", "?number", "半径（模式 A）", "20"),
    p("start", "?number", "起始角，度（模式 A）", "0"),
    p("end", "?number", "终止角，度（模式 A）", "90"),
    p("cw", "?bool", "true 表示顺时针扫掠（默认逆时针）", "false"),
    p("p1", "?point", "三点弧起点（模式 B）", "[10,0]"),
    p("p2", "?point", "三点弧中间点（模式 B）", "[0,10]"),
    p("p3", "?point", "三点弧终点（模式 B）", "[-10,0]"),
    p("as", "?string", "别名", "\"door_swing\""),
    p("layer", "?string", "图层", "\"DOOR\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_ELLIPSE: &[ParamSpec] = &[
    p("center", "point", "中心", "[0,0]"),
    p("rx", "number", "X 方向半轴（rx < ry 时自动交换并转 90°）", "40"),
    p("ry", "number", "Y 方向半轴", "20"),
    p("rotation", "?number", "旋转角（度）", "0"),
    p("as", "?string", "别名", "\"e1\""),
    p("layer", "?string", "图层", "\"WALL\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_POINT: &[ParamSpec] = &[
    p("at", "point", "位置", "[10,10]"),
    p("as", "?string", "别名", "\"p1\""),
    p("layer", "?string", "图层", "\"0\""),
    p("color", "?color", "颜色", "\"#FF0000\""),
];

static DRAW_TEXT: &[ParamSpec] = &[
    p("at", "point", "文字定位点（随 align 解释，middle 为文字块中心）", "[10,10]"),
    p("text", "string", "文字内容（支持 \\n 换行；ASCII 用内置笔画字体，中文等用系统字体轮廓填充）", "\"客厅 LIVING ROOM\""),
    p("height", "?number", "字高（默认 2.5）", "5"),
    p("rotation", "?number", "旋转角（度）", "0"),
    p("align", "?enum", "对齐：left | center | right | middle（水平+垂直居中）", "\"center\""),
    p("width_factor", "?number", "宽度系数（默认 1.0）", "1.0"),
    p("bold", "?bool", "粗体（笔画加粗）", "false"),
    p("italic", "?bool", "斜体（11° 斜切）", "false"),
    p("underline", "?bool", "下划线", "false"),
    p("linetype", "?enum", "线型（对文字不生效，保留给通用接口）", "\"CONTINUOUS\""),
    p("as", "?string", "别名", "\"label1\""),
    p("layer", "?string", "图层", "\"TEXT\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_SPLINE: &[ParamSpec] = &[
    p("points", "point[]", "控制点（≥3）", "\"0,0 20,30 50,10 80,40\""),
    p("as", "?string", "别名", "\"s1\""),
    p("layer", "?string", "图层", "\"0\""),
    p("color", "?color", "颜色", "\"#000000\""),
];

static DRAW_SOLID: &[ParamSpec] = &[
    p("points", "point[]", "3 或 4 个顶点", "[[0,0],[10,0],[10,10],[0,10]]"),
    p("color", "?color", "填充色（默认 [100,100,100]）", "\"#3366CC\""),
    p("as", "?string", "别名", "\"box\""),
    p("layer", "?string", "图层", "\"0\""),
];

static DRAW_HATCH: &[ParamSpec] = &[
    p("boundary", "point[]", "外边界顶点（≥3），也可写成 points", "[0,0] [40,0] [40,30] [0,30]"),
    p("holes", "?point[][]", "孔洞边界环数组（每环 ≥3 点，元素可为 [x,y] 数组或点串）；实心填充按偶奇规则挖空，图案填充自动排除孔洞", "[[[10,10],[20,10],[20,20],[10,20]]]"),
    p("color", "?color", "实心填充色（默认 #FFC800）；图案填充按图层/实体颜色画线", "\"#FFC800\""),
    p("pattern", "?string", "图案名：SOLID 实心；ANSI31/ANSI32/ANSI37/GRID/CROSS/DIAGONAL/BRICK/LINE/HORIZONTAL/VERTICAL 等（未知名称回退 45° 斜线）", "\"ANSI31\""),
    p("scale", "?number", "图案比例（线间距 = 基础间距 × scale，默认 1.0）", "2.0"),
    p("angle", "?number", "图案叠加旋转角（度）", "45"),
    p("as", "?string", "别名", "\"h1\""),
    p("layer", "?string", "图层", "\"HATCH\""),
];

static DRAW_DIM_LINEAR: &[ParamSpec] = &[
    p("p1", "point", "第一个测量点", "[0,0]"),
    p("p2", "point", "第二个测量点", "[100,0]"),
    p("at", "?point", "尺寸线放置点（缺省为连线中点沿法向偏移 15%）", "[50,-10]"),
    p("text_height", "?number", "文字高度（省略时自适应：max(2.5, 标注长度 × 0.025)；箭头随字高等比缩放并实心填充）", "12"),
    p("text", "?string", "自定义标注文字（完整替换自动测量的数值文字）", "\"6X Ø18\""),
    p("prefix", "?string", "标注文字前缀（如 \"≈\" 或 \"±\" 说明）", "\"约\""),
    p("suffix", "?string", "标注文字后缀（如公差或说明）", "\" ±0.5\""),
    p("as", "?string", "别名", "\"dim1\""),
    p("layer", "?string", "图层", "\"DIM\""),
];

static DRAW_DIM_CHAIN: &[ParamSpec] = &[
    p("points", "point[]", "连续测量点列表（≥2，通常共线；第一段方向作为标注轴）", "[[0,0],[560,0],[912,0],[1320,0]]"),
    p("at", "?point", "尺寸线经过的点（只取相对基线的法向偏移，如 [0,-46]）", "[0,-46]"),
    p("offset", "?number", "尺寸线有符号法向偏移（at 缺省时使用；正值在轴前进方向左侧；再缺省为总跨度的 15%）", "-46"),
    p("text_height", "?number", "所有分段的文字高度（省略时按各段长度自适应）", "12"),
    p("prefix", "?string", "各分段标注文字前缀", "\"L=\""),
    p("suffix", "?string", "各分段标注文字后缀", "\" mm\""),
    p("layer", "?string", "图层", "\"DIM\""),
];

static DRAW_DIM_RADIAL: &[ParamSpec] = &[
    p("center", "point", "圆心", "[0,0]"),
    p("point", "?point", "标注指向点（决定半径与方向）", "[30,0]"),
    p("radius", "?number", "半径（无 point 时使用，沿 +X 标注）", "30"),
    p("diameter", "?bool", "true 表示直径标注（dim_diameter 恒为 true）", "false"),
    p("text_height", "?number", "文字高度（省略时自适应：max(2.5, 半径 × 0.08)）", "7.2"),
    p("text", "?string", "自定义标注文字（完整替换自动文字，如 \"6X Ø18\"）", "\"Ø36H7\""),
    p("prefix", "?string", "标注文字前缀", "\"6X \""),
    p("suffix", "?string", "标注文字后缀", "\" 通孔\""),
    p("as", "?string", "别名", "\"dim_r\""),
    p("layer", "?string", "图层", "\"DIM\""),
];

static DRAW_DIM_ANGULAR: &[ParamSpec] = &[
    p("vertex", "point", "顶点", "[0,0]"),
    p("p1", "point", "第一条射线上的点", "[10,0]"),
    p("p2", "point", "第二条射线上的点", "[0,10]"),
    p("text_height", "?number", "文字高度（省略时自适应：max(2.5, 射线长 × 0.06)）", "2.5"),
    p("text", "?string", "自定义标注文字", "\"90° 直角\""),
    p("prefix", "?string", "标注文字前缀", "\"∠\""),
    p("suffix", "?string", "标注文字后缀", "\" (典型)\""),
    p("as", "?string", "别名", "\"dim_a\""),
    p("layer", "?string", "图层", "\"DIM\""),
];

static DRAW_LEADER: &[ParamSpec] = &[
    p("points", "point[]", "引线折点（≥2）；起点自动生成实心箭头（指向被标注对象）", "\"40,40 55,55 70,55\""),
    p("text", "string", "引线文字（支持中文）", "\"C30 混凝土\""),
    p("height", "?number", "文字高度（省略时自适应：max(2.5, 引线总长 × 0.12)）", "8"),
    p("as", "?string", "折线别名", "\"ld1\""),
    p("layer", "?string", "图层", "\"NOTE\""),
];

static DRAW_CENTER_MARK: &[ParamSpec] = &[
    p("center", "point", "圆心/孔心", "[50,50]"),
    p("radius", "?number", "被标注圆半径（中心线伸出圆外 extend，默认 15%）", "18"),
    p("size", "?number", "中心十字半长（与 radius 二选一，直接给半长）", "20"),
    p("extend", "?number", "中心线越过圆的伸出量（radius 模式默认 radius×0.15）", "3"),
    p("layer", "?string", "图层", "\"CENTER\""),
    p("color", "?color", "颜色", "\"#DC2626\""),
];

static DRAW_DATUM: &[ParamSpec] = &[
    p("letter", "string", "基准字母（A/B/C…）", "\"A\""),
    p("point", "point", "基准要素上的接触点（实心三角形顶点）", "[250,710]"),
    p("direction", "?point", "从接触点指向基准方框的方向向量（默认 [0,-1] 向下）", "[0,-1]"),
    p("height", "?number", "字高（默认 5；方框/三角随字高等比缩放）", "5"),
    p("box_size", "?number", "方框边长（默认 1.6×height）", "8"),
    p("distance", "?number", "接触点到方框中心的距离（默认 4.8×height）", "24"),
    p("frame_at", "?point", "显式指定方框中心（覆盖 distance）", "[250,690]"),
    p("as", "?string", "实体别名（赋给首个实体）", "\"datumA\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_SURFACE_FINISH: &[ParamSpec] = &[
    p("at", "point", "符号尖端（接触被标注表面）", "[130,584]"),
    p("value", "?string", "粗糙度值：字符串（\"Ra 3.2\" / \"3.2\" 自动补 Ra）或数值（3.2）", "\"Ra 3.2\""),
    p("ra", "?number", "粗糙度数值简写（等价 value = \"Ra <ra>\"）", "3.2"),
    p("height", "?number", "字高与符号比例基准（默认 5）", "5"),
    p("angle", "?number", "符号旋转角（度，随表面朝向）", "0"),
    p("removed", "?bool", "true 为去除材料符号（闭合三角，GB/T 131 材料去除标注）", "true"),
    p("shelf", "?bool", "是否在长臂顶端加水平横线托住文字（默认 true）", "true"),
    p("as", "?string", "实体别名（赋给首个实体）", "\"ra1\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_FCF: &[ParamSpec] = &[
    p("at", "point", "框格左上角", "[700,300]"),
    p("symbol", "enum", "特征符号：straightness | flatness | circularity | cylindricity | profile_line | profile_surface | parallelism | perpendicularity | angularity | position | concentricity | symmetry | runout | total_runout（也可用 Unicode 符号）", "\"perpendicularity\""),
    p("tolerance", "string", "公差值（可含 Ø、± 等前缀）", "\"Ø0.02\""),
    p("datums", "?string[]", "基准字母序列（数组或 \"A B\" 字符串）；每个基准一格", "\"A B\""),
    p("height", "?number", "字高（默认 5；框格高 1.9×height）", "5"),
    p("points", "?point[]", "可选引线折点（≥2）：起点为箭头尖端，末端自动接入框格左边线中点", "[[250,710],[620,710]]"),
    p("arrow", "?bool", "引线起点是否画实心箭头（默认 true）", "true"),
    p("as", "?string", "实体别名（赋给框格外框）", "\"fcf1\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_BALLOON: &[ParamSpec] = &[
    p("at", "point", "序号圈圆心", "[620,820]"),
    p("number", "?string", "零件序号（也可用 text）", "5"),
    p("text", "?string", "零件序号（number 的别名）", "\"5\""),
    p("points", "?point[]", "可选引线折点（≥2）：起点为箭头尖端，末点自动吸附到圆周", "[[330,780],[520,820]]"),
    p("height", "?number", "字高（默认 5）", "5"),
    p("radius", "?number", "序号圈半径（默认 1.15×height）", "5.75"),
    p("arrow", "?bool", "引线起点是否画实心箭头（默认 true）", "true"),
    p("as", "?string", "实体别名（赋给序号圈）", "\"b1\""),
    p("layer", "?string", "图层", "\"BALLOON\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_GRID_BUBBLE: &[ParamSpec] = &[
    p("at", "point", "轴号气泡圆心（也接受 center 别名）", "[40,400]"),
    p("label", "string", "轴号（如 \"1\"、\"A\"、\"1-2\"）", "\"A\""),
    p("radius", "?number", "圆半径（默认 1.15×height；两者都省略时为 5.2）", "5.2"),
    p("height", "?number", "字高（默认 0.85×radius；仅给 height 时 radius=1.15×height）", "4.5"),
    p("tail", "?number", "可选轴线尾段长度：从圆周沿 direction 向外延伸", "70"),
    p("direction", "?point", "轴线尾段方向（默认 [0,-1] 向下）", "[0,-1]"),
    p("as", "?string", "实体别名（赋给圆）", "\"axA\""),
    p("layer", "?string", "图层", "\"AXIS\""),
    p("color", "?color", "颜色", "\"#1d4ed8\""),
];

static DRAW_LEVEL_MARK: &[ParamSpec] = &[
    p("at", "point", "标高符号顶点（接触被标注的楼面/地面线）", "[300,200]"),
    p("value", "string", "标高值（字符串，如 \"±0.000\" / \"12.600\"；也接受 text 别名；数值按 3 位小数内去零）", "\"±0.000\""),
    p("height", "?number", "字高与符号比例基准（默认 4.0；三角高 = height，水平线长 = 5.4×height）", "4"),
    p("side", "?string", "水平标注线与文字方向：right（默认）| left", "\"right\""),
    p("shelf_length", "?number", "水平标注线自顶点起在 side 方向的总长度（默认 5.4×height）", "21.6"),
    p("as", "?string", "实体别名（赋给倒三角）", "\"lv1\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_NORTH_ARROW: &[ParamSpec] = &[
    p("at", "point", "指北针圆心（也接受 center 别名）", "[900,900]"),
    p("radius", "?number", "外圆半径（默认 12）", "14"),
    p("angle", "?number", "旋转角（度，0 = 正北向上，逆时针为正）", "0"),
    p("label", "?string", "方位字母（默认 \"N\"）", "\"N\""),
    p("height", "?number", "字母字高（默认 0.62×radius）", "8.7"),
    p("as", "?string", "实体别名（赋给外圆）", "\"north\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_SCALE_BAR: &[ParamSpec] = &[
    p("at", "point", "比例尺左端点（尺条左下角）", "[700,60]"),
    p("segment", "number", "每段在图面上的长度（图纸单位，>0）", "20"),
    p("count", "?number", "分段数（整数 1..64，默认 4）", "4"),
    p("height", "?number", "尺条高度（默认 1.8）", "1.8"),
    p("text_height", "?number", "刻度数字字高（默认 0.95×height）", "1.7"),
    p("labels", "?string[]", "刻度文字（count+1 个；数组或逗号分隔字符串；省略时按 step 自动编号）", "[\"0\",\"10\",\"20\",\"30\",\"40 m\"]"),
    p("step", "?number", "自动编号的步长（labels 省略时使用，默认 1.0）", "10"),
    p("as", "?string", "实体别名（赋给外框）", "\"scalebar\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_INDEX_SYMBOL: &[ParamSpec] = &[
    p("at", "point", "索引符号圆心", "[760,300]"),
    p("top", "string", "上半格文字（详图编号 / 剖切编号）", "\"A\""),
    p("bottom", "?string", "下半格文字（图纸编号，默认 \"—\"）", "\"JS-04\""),
    p("height", "?number", "基准字高（默认 4.0；圆半径默认 1.2×height）", "4"),
    p("radius", "?number", "圆半径（默认 1.2×height）", "4.8"),
    p("points", "?point[]", "可选引线折点（≥2）：起点为箭头尖端，末点自动吸附圆周", "[[700,320],[745,305]]"),
    p("arrow", "?bool", "引线起点是否画实心箭头（默认 true）", "true"),
    p("as", "?string", "实体别名（赋给圆）", "\"idxA\""),
    p("layer", "?string", "图层", "\"NOTE\""),
    p("color", "?color", "颜色", "\"#111827\""),
];

static DRAW_REVISION_CLOUD: &[ParamSpec] = &[
    p("from", "?point", "修订云线外接矩形左下角（与 to 搭配，或改用 points 多边形）", "[620,760]"),
    p("to", "?point", "修订云线外接矩形右上角", "[760,860]"),
    p("points", "?point[]", "任意多边形顶点（≥3，优先于 from/to；凸弧朝多边形外侧鼓出）", "[[620,760],[760,760],[760,860],[620,860]]"),
    p("radius", "?number", "单个凸弧的名义弦长（默认 3.0，越小凸弧越密）", "3"),
    p("as", "?string", "实体别名", "\"cloud1\""),
    p("layer", "?string", "图层", "\"MARK\""),
    p("color", "?color", "颜色（建议用修订色 #dc2626）", "\"#dc2626\""),
];

static DRAW_PCB_PAD: &[ParamSpec] = &[
    p("at", "point", "焊盘中心（图纸坐标）", "[40,120]"),
    p("size", "size", "焊盘尺寸 [w,h]（圆/方用 [d,d]，oval 按长边方向），或 \"w,h\"", "[0.6,0.9]"),
    p("shape", "?enum", "形状：roundrect（默认）| rect | circle | oval", "\"roundrect\""),
    p("radius", "?number", "roundrect 圆角半径（默认 0.25×短边）", "0.1"),
    p("rotation", "?number", "旋转角（度，绕焊盘中心）", "0"),
    p("drill", "?number", "钻孔直径（>0 时在中心挖圆孔，用于通孔/插件焊盘）", "0.3"),
    p("layer", "?string", "焊盘所在图层（颜色默认取图层色，可用 color 覆盖）", "\"L1_PAD\""),
    p("outline_layer", "?string", "可选：焊盘外轮廓描边图层（1:1 工艺图用）", "\"L1_OUT\""),
    p("as", "?string", "首实体别名", "\"u1_pad1\""),
    p("color", "?color", "填充色（覆盖图层色）", "\"#f59e0b\""),
];

static DRAW_PCB_VIA: &[ParamSpec] = &[
    p("at", "point", "过孔中心", "[60,90]"),
    p("pad", "?number", "过孔焊环外径（默认 0.45）", "0.45"),
    p("drill", "?number", "钻孔直径（默认 0.20）", "0.20"),
    p("kind", "?enum", "类型：through（默认）| blind | buried | micro", "\"micro\""),
    p("layer", "?string", "过孔所在图层", "\"VIA\""),
    p("outline_layer", "?string", "可选：外环描边图层", "\"VIA_OUT\""),
    p("as", "?string", "首实体别名", "\"v1\""),
    p("color", "?color", "填充色（覆盖图层色）", "\"#64748b\""),
];

static DRAW_PCB_TRACE: &[ParamSpec] = &[
    p("points", "point[]", "走线折点（≥2）", "[[40,100],[52,100],[56,104],[70,104]]"),
    p("width", "number", "线宽（>0，mm）", "0.15"),
    p("closed", "?bool", "是否闭合（默认 false）", "false"),
    p("cap", "?enum", "端点样式：round（默认）| square | butt", "\"round\""),
    p("joint", "?enum", "拐角样式：round（默认）| miter", "\"round\""),
    p("layer", "?string", "走线图层", "\"L1_TRACE\""),
    p("as", "?string", "首实体（第一段）别名", "\"t1\""),
    p("color", "?color", "填充色（覆盖图层色）", "\"#b91c1c\""),
];

static DRAW_PCB_POUR: &[ParamSpec] = &[
    p("boundary", "point[]", "铺铜多边形顶点（≥3）", "[[0,0],[60,0],[60,40],[0,40]]"),
    p("pattern", "?enum", "SOLID（默认）或 ANSI31 等图案；图案线按 scale 间距裁剪到边界内", "\"SOLID\""),
    p("scale", "?number", "图案间距倍率（默认 1.0，仅非 SOLID 生效）", "1.5"),
    p("angle", "?number", "图案角度（度，默认 0）", "45"),
    p("clearance", "?number", "间距/避让：keepouts 与 thermals 反焊盘 (drill/r + clearance) 的默认值（默认 0.25）", "0.25"),
    p("holes", "point[][]", "额外挖空环（每个环 ≥3 点，even-odd 规则；可放槽孔/禁布框）", "[[[10,10],[14,10],[14,14],[10,14]]]"),
    p("keepouts", "keepout[]", "禁布圆 [{at:[x,y], r}]：挖圆孔 r+clearance（过孔/异形孔避让）", "[{\"at\":[12,12],\"r\":0.45}]"),
    p("thermals", "thermal[]", "热焊盘 [{at,r,spokes=4,width=0.25,rot=0,clearance}]：挖环 r+clearance 并生成 spokes 根自 (0.85r) 跨出至 r+clearance+max(0.08,0.75×clearance) 的实心辐条", "[{\"at\":[30,20],\"r\":0.6,\"spokes\":4,\"width\":0.3}]"),
    p("layer", "?string", "铺铜图层", "\"L2_PLANE\""),
    p("as", "?string", "铜皮实体别名", "\"gnd_pour\""),
    p("color", "?color", "填充色（覆盖图层色）", "\"#fde68a\""),
];

static DRAW_PCB_FOOTPRINT: &[ParamSpec] = &[
    p("kind", "enum", "封装类型：chip | dual | quad | bga | fpc | usb_c | crystal", "\"quad\""),
    p("at", "point", "封装原点（图纸坐标）", "[80,100]"),
    p("rotation", "?number", "旋转角（度）", "0"),
    p("scale", "?number", "局部几何缩放因子（默认 1.0；按 3:1 绘制板时可传 3.0 以直接使用真实 mm 尺寸）", "3.0"),
    p("layer", "?string", "焊盘图层", "\"L1_PAD\""),
    p("outline_layer", "?string", "可选：焊盘外轮廓描边图层", "\"L1_OUT\""),
    p("silk_layer", "?string", "可选：丝印层（本体框、1 脚圆点、极性条、位号文字默认层）", "\"SILK\""),
    p("courtyard_layer", "?string", "可选：占地/装配外框层（courtyard 矩形描边）", "\"COURT\""),
    p("refdes", "?string", "位号文字（如 \"U1\"），放在 silk_layer/refdes_layer 上", "\"U2\""),
    p("refdes_layer", "?string", "位号所在图层（默认 silk_layer）", "\"SILK\""),
    p("refdes_height", "?number", "位号字高（图纸单位，不乘 scale；默认 0.6×scale）", "1.6"),
    p("refdes_side", "?enum", "位号自动位置：top（默认）| bottom | left | right", "\"top\""),
    p("refdes_at", "?point", "位号指定位置（覆盖 refdes_side 自动排版）", "[80,105]"),
    p("body", "size", "本体尺寸 [w,h]（chip/dual/quad/bga/crystal 使用；fpc 可给 depth 或用 body_depth）", "[6,6]"),
    p("pad", "size", "单个焊盘尺寸 [w,h]（dual/quad/fpc 语义为 [引脚宽(沿排列方向), 引脚长(沿伸出方向)]；bga 可给单个数字作球径；usb_c 忽略）", "[0.3,0.9]"),
    p("pitch", "?number", "引脚中心距（dual/quad/bga/fpc 使用）", "0.5"),
    p("gap", "?number", "chip：两焊盘内侧间距", "0.5"),
    p("preset", "?enum", "chip 预设：0201 | 0402 | 0603 | 0805 | 1206（给出 body/pad/gap 默认值，可被显式参数覆盖）", "\"0402\""),
    p("pins", "?integer", "引脚数：dual=每侧（默认 8，可用 pins_left/pins_right 覆盖）；quad=每边（默认 10）；fpc=总脚数（默认 30）；crystal=2 或 4（默认 4）", "10"),
    p("pins_left", "?integer", "dual：左侧脚数（覆盖 pins）", "8"),
    p("pins_right", "?integer", "dual：右侧脚数（覆盖 pins）", "8"),
    p("row_gap", "?number", "dual：左右两列焊盘中心的横向间距（默认 body_w + pad_w×0.8）", "5.6"),
    p("center_pad", "?size", "quad：中心散热焊盘 [w,h]（可省）", "[3.2,3.2]"),
    p("thermal_vias", "?object", "quad/dual：中心焊盘散热过孔 {rows,cols,pitch,pad,drill}", "{\"rows\":3,\"cols\":3,\"pitch\":0.9,\"pad\":0.3,\"drill\":0.15}"),
    p("rows", "?integer", "bga 行数（默认 8）", "8"),
    p("cols", "?integer", "bga 列数（默认 8）", "8"),
    p("depopulate", "?string[]", "bga 空置球位（1 起）[\"4,4\",\"5,5\"] 或 [[4,4],[5,5]]", "[\"4,4\",\"5,5\"]"),
    p("depop_center", "?integer[]", "bga 中央空置块 [rows,cols]", "[4,4]"),
    p("fanout", "?object", "bga 外围扇出 {layer?,via_layer?,pad=0.25,drill=0.10,stub=0.35,offset=pitch×0.8}", "{\"pad\":0.25,\"drill\":0.10}"),
    p("anchor", "?size", "fpc：两侧加固焊片尺寸 [w,h]（默认不生成；给出即生成 2 片）", "[0.8,1.6]"),
    p("body_depth", "?number", "fpc：本体进深（默认 3.0）", "3.0"),
    p("polarity", "?bool", "chip：是否画极性竖条（LED/二极管/钽电容用，默认 false）", "true"),
    p("courtyard_margin", "?number", "courtyard 外扩边距（默认 0.25×scale）", "0.25"),
    p("via_layer", "?string", "散热过孔/扇出过孔所在图层（默认同 layer）", "\"VIA\""),
    p("as", "?string", "首实体（第一个焊盘）别名", "\"u2_p1\""),
    p("color", "?color", "焊盘填充色（覆盖图层色）", "\"#f59e0b\""),
];

static QUERY_TEXT_SIZE: &[ParamSpec] = &[
    p("text", "string", "待测量文字（支持 \\n 多行）", "\"航站楼 T3\\nF1 +0.000\""),
    p("height", "?number", "字高（默认 2.5）", "5"),
    p("width_factor", "?number", "宽度因子（默认 1.0）", "1.0"),
];

static EDIT_TARGETS_BY: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体别名或 UUID 列表", "[\"e1\",\"e2\"]"),
    p("by", "?point", "位移向量 [dx, dy]", "[10,0]"),
    p("to", "?point", "目标位置：把首个目标的锚点（直线起点/圆心/首顶点）移到该点", "[0,0]"),
    p("as", "?string", "（copy 单目标时）新实体别名", "\"e1_copy\""),
];

static EDIT_TARGETS: &[ParamSpec] = &[p("targets", "string[]", "目标实体别名或 UUID 列表（支持 polyline / block_ref）", "[\"outline\"]")];

static EDIT_ROTATE: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体", "[\"e1\"]"),
    p("center", "point", "旋转中心", "[0,0]"),
    p("angle", "number", "旋转角（度，逆时针为正）", "90"),
];

static EDIT_SCALE: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体", "[\"e1\"]"),
    p("center", "point", "缩放基点", "[0,0]"),
    p("factor", "number", "缩放因子（>0，<1 为缩小）", "2.0"),
];

static EDIT_MIRROR: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体", "[\"e1\"]"),
    p("axis", "line", "镜像轴 \"x1,y1,x2,y2\" 或 [[x1,y1],[x2,y2]]", "\"0,0,0,100\""),
];

static EDIT_OFFSET: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体（line / circle / arc / polyline）", "[\"e1\"]"),
    p("distance", "number", "偏移距离（>0）", "2"),
    p("side", "?enum", "left（默认，直线左侧/圆外）或 right（右侧/圆内）", "\"left\""),
];

static EDIT_TRIM: &[ParamSpec] = &[
    p("target", "string", "目标直线", "\"e1\""),
    p("at", "point", "裁剪点（靠近该端的一段被裁掉）", "[50,0]"),
];

static EDIT_EXTEND: &[ParamSpec] = &[
    p("target", "string", "目标直线", "\"e1\""),
    p("by", "number", "延长长度（>0）", "10"),
    p("end", "?enum", "延长哪一端：end（默认）| start | both", "\"end\""),
];

static EDIT_FILLET: &[ParamSpec] = &[
    p("t1", "string", "第一条直线", "\"e1\""),
    p("t2", "string", "第二条直线", "\"e2\""),
    p("radius", "number", "圆角半径（>0）", "5"),
    p("as", "?string", "圆角弧别名", "\"fillet1\""),
];

static EDIT_CHAMFER: &[ParamSpec] = &[
    p("t1", "string", "第一条直线", "\"e1\""),
    p("t2", "string", "第二条直线", "\"e2\""),
    p("d1", "?number", "第一条线上的倒角距离（也可用 distance 同时指定两边）", "4"),
    p("d2", "?number", "第二条线上的倒角距离（缺省等于 d1）", "4"),
    p("distance", "?number", "等价于同时给出 d1 = d2 = distance", "4"),
    p("as", "?string", "连接线别名", "\"chamfer1\""),
];

static EDIT_ARRAY: &[ParamSpec] = &[
    p("targets", "string[]", "源实体", "[\"e1\"]"),
    p("rows", "?integer", "矩形阵列：行数（默认 1）", "2"),
    p("cols", "?integer", "矩形阵列：列数（默认 1）", "3"),
    p("spacing", "?point", "矩形阵列：列间距/行间距 [dx,dy]", "[50,40]"),
    p("polar", "?bool", "true 用环形阵列（配合 count/center/angle）", "false"),
    p("count", "?integer", "环形阵列：总数（含原实体，≥2）", "6"),
    p("center", "?point", "环形阵列：中心", "[0,0]"),
    p("angle", "?number", "环形阵列：总扫掠角（度，默认 360；360 时均分 count 份）", "360"),
];


static EDIT_SET: &[ParamSpec] = &[
    p("targets", "string[]", "目标实体", "[\"e1\"]"),
    p("layer", "?string", "新图层名", "\"WALL\""),
    p("color", "?color", "新颜色", "\"#FF0000\""),
    p("linetype", "?enum", "新线型（实体级覆盖）", "\"DASHED\""),
];

static EDIT_ERASE: &[ParamSpec] = &[p("targets", "string[]", "要删除的实体", "[\"e3\"]")];

static BLOCK_DEFINE: &[ParamSpec] = &[
    p("name", "string", "块名（不能为空；同名块会被替换）", "\"door\""),
    p("targets", "string[]", "组成块的实体（定义后从模型空间移除）", "[\"d1\",\"d2\"]"),
    p("base", "?point", "插入基点（默认 [0,0]）", "[0,0]"),
];

static BLOCK_INSERT: &[ParamSpec] = &[
    p("name", "string", "块名", "\"door\""),
    p("at", "point", "插入点", "[100,0]"),
    p("scale", "?number", "等比缩放（默认 1）", "1.0"),
    p("scale_x", "?number", "X 缩放（覆盖 scale）", "1.0"),
    p("scale_y", "?number", "Y 缩放（覆盖 scale）", "1.0"),
    p("rotation", "?number", "旋转角（度）", "90"),
    p("as", "?string", "别名", "\"door1\""),
    p("layer", "?string", "图层", "\"DOOR\""),
];

static BLOCK_LIST: &[ParamSpec] = &[];

static BLOCK_EXPLODE: &[ParamSpec] = &[p("target", "string", "块参照别名或 UUID", "\"door1\"")];

static CONSTRAINT_ADD: &[ParamSpec] = &[
    p("type", "enum", "约束类型（见下方单测/文档；支持下划线与连字符）", "\"perpendicular\""),
    p("entities", "string[]", "参与实体（别名），顺序见 README“约束”一节", "[\"l1\",\"l2\"]"),
    p("value", "?number", "angle 约束的角度（度）", "90"),
    p("fix", "?string[]", "求解时固定不动的实体", "[\"l1\"]"),
];

static CONSTRAINT_REMOVE: &[ParamSpec] = &[p("index", "integer", "约束下标（0 起，见 constraint list）", "0")];

static CONSTRAINT_LIST: &[ParamSpec] = &[];

static CONSTRAINT_SOLVE: &[ParamSpec] = &[p("max_iterations", "?integer", "最大迭代次数（默认 100）", "100")];

static VIEW_SET: &[ParamSpec] = &[
    p("center", "?point", "视图中心（世界坐标）", "[50,30]"),
    p("scale", "?number", "缩放（像素/世界单位）", "4.0"),
    p("window", "?number[]", "窗口 [x,y,w,h]（世界单位，左下角 + 宽高）", "[0,0,100,60]"),
];

static VIEW_NOARGS: &[ParamSpec] = &[];

static QUERY_LIST: &[ParamSpec] = &[
    p("layer", "?string", "按图层过滤", "\"WALL\""),
    p("type", "?enum", "按类型过滤：line|circle|arc|polyline|ellipse|point|text|spline|hatch|solid|dimension|block_ref", "\"line\""),
];

static QUERY_GET: &[ParamSpec] = &[p("target", "string", "实体别名或 UUID", "\"e1\"")];

static QUERY_BBOX: &[ParamSpec] = &[p("targets", "?string[]", "省略则返回整个文档的外接矩形", "[\"e1\",\"e2\"]")];

static QUERY_PICK: &[ParamSpec] = &[
    p("at", "point", "世界坐标位置", "[102,3]"),
    p("tol", "?number", "拾取容差（像素，默认 8）", "8"),
    p("view", "?string", "视图规格：stored（默认）| extents | window:x,y,w,h", "\"extents\""),
    p("width", "?number", "视口宽（像素，默认 1200）", "1200"),
    p("height", "?number", "视口高（像素，默认 800）", "800"),
];

static QUERY_SNAP: &[ParamSpec] = &[
    p("at", "point", "世界坐标位置", "[101,1]"),
    p("radius", "?number", "捕捉半径（像素，默认 12）", "12"),
    p("types", "?string[]", "限定捕捉类型（逗号分隔或数组），省略为全部", "\"endpoint,midpoint\""),
    p("intersections", "?bool", "true 时额外计算交点捕捉", "true"),
    p("view", "?string", "视图规格：stored（默认）| extents | window:x,y,w,h", "\"extents\""),
    p("width", "?number", "视口宽（像素，默认 1200）", "1200"),
    p("height", "?number", "视口高（像素，默认 800）", "800"),
];

/// 全部 op 规格表。
pub static OP_SPECS: &[OpSpec] = &[
    OpSpec { name: "doc.set", summary: "修改文档名称 / 单位", params: DOC_SET, returns: "{name, units}" },
    OpSpec { name: "layer.add", summary: "新增图层（可设颜色、线宽、线型、绘制次序 z）", params: LAYER_ADD, returns: "{name, id, color, line_weight, z}" },
    OpSpec { name: "layer.set", summary: "修改图层属性（颜色/线宽/线型/绘制次序 z/可见性/重命名）", params: LAYER_SET, returns: "{name, id, color, line_weight, visibility, z}" },
    OpSpec { name: "layer.del", summary: "删除图层（可迁移实体或强制）", params: LAYER_DEL, returns: "{deleted, moved}" },
    OpSpec { name: "layer.current", summary: "切换当前图层", params: LAYER_NAME, returns: "{current_layer}" },
    OpSpec { name: "layer.list", summary: "列出全部图层", params: LAYER_LIST, returns: "{count, current_layer, layers[]}" },
    OpSpec { name: "draw.line", summary: "绘制直线（支持 linetype/line_weight 覆盖）", params: DRAW_LINE, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.polyline", summary: "绘制多段线（可闭合）", params: DRAW_POLYLINE, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.rect", summary: "绘制轴对齐矩形（闭合多段线；fillet>0 为圆角矩形）", params: DRAW_RECT, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.polygon", summary: "绘制正多边形", params: DRAW_POLYGON, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.circle", summary: "绘制圆（radius 或 diameter）", params: DRAW_CIRCLE, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.arc", summary: "绘制圆弧（圆心+半径+起止角，或三点 p1/p2/p3）", params: DRAW_ARC, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.ellipse", summary: "绘制椭圆（rx≥ry 自动归一）", params: DRAW_ELLIPSE, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.point", summary: "绘制点", params: DRAW_POINT, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.text", summary: "绘制文字（多行、对齐、斜体/粗体/下划线；ASCII 笔画字体 + 中文系统字体轮廓）", params: DRAW_TEXT, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.spline", summary: "绘制样条曲线（≥3 个控制点）", params: DRAW_SPLINE, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.solid", summary: "绘制实心四边形（3~4 顶点）", params: DRAW_SOLID, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.hatch", summary: "绘制填充：SOLID 实心或 ANSI31/ANSI37/GRID 等图案（裁剪到边界内渲染，holes 挖孔）", params: DRAW_HATCH, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_linear", summary: "线性/对齐标注（两点 + 放置点；text/prefix/suffix 可覆写文字）", params: DRAW_DIM_LINEAR, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_aligned", summary: "对齐标注（同 draw.dim_linear）", params: DRAW_DIM_LINEAR, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_radial", summary: "半径标注（center + point；支持文字覆写）", params: DRAW_DIM_RADIAL, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_diameter", summary: "直径标注（center + point，或 radius；支持文字覆写）", params: DRAW_DIM_RADIAL, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_angular", summary: "角度标注（vertex + 两条射线上的点；支持文字覆写）", params: DRAW_DIM_ANGULAR, returns: "{alias, id, type, layer}" },
    OpSpec { name: "draw.dim_chain", summary: "连续标注：一条基线依次标注相邻点距离（一个 op 生成多条线性标注）", params: DRAW_DIM_CHAIN, returns: "{type:\"dim_chain\", count, aliases[], offset}" },
    OpSpec { name: "draw.leader", summary: "引线标注（起点实心箭头 + 折线 + 文字，三个实体）", params: DRAW_LEADER, returns: "{alias, aliases, text_alias, text_id, arrow_id, type:\"leader\"}" },
    OpSpec { name: "draw.center_mark", summary: "机械中心标记（横竖两条 CENTER 点画线，按 radius 自动伸出圆外）", params: DRAW_CENTER_MARK, returns: "{type:\"center_mark\", center, half, aliases[], ids[]}" },
    OpSpec { name: "draw.datum", summary: "基准符号 GB/T 1182（实心三角 + 引线 + 方框 + 基准字母，4 个实体）", params: DRAW_DATUM, returns: "{type:\"datum\", letter, frame{x,y,size}, aliases[], ids[]}" },
    OpSpec { name: "draw.surface_finish", summary: "表面粗糙度符号 GB/T 131（60° 双斜线 + 可选去除材料横线 + Ra 值横线托字）", params: DRAW_SURFACE_FINISH, returns: "{type:\"surface_finish\", value, removed, at, aliases[], ids[]}" },
    OpSpec { name: "draw.fcf", summary: "形位公差框格（14 种矢量特征符号 + 公差值 + 基准格 + 可选引线与箭头）", params: DRAW_FCF, returns: "{type:\"fcf\", symbol, tolerance, datums[], frame{x,y,width,height}, aliases[], ids[]}" },
    OpSpec { name: "draw.balloon", summary: "零件序号气泡（圆圈 + 序号 + 可选折线引线与实心箭头）", params: DRAW_BALLOON, returns: "{type:\"balloon\", number, center, radius, aliases[], ids[]}" },
    OpSpec { name: "draw.grid_bubble", summary: "建筑轴号气泡（圆圈 + 轴号 + 可选轴线尾段）", params: DRAW_GRID_BUBBLE, returns: "{type:\"grid_bubble\", label, center, radius, text_height, tail_end, aliases[], ids[]}" },
    OpSpec { name: "draw.level_mark", summary: "建筑标高符号（倒三角 + 水平标注线 + 标高数值，side=right/left）", params: DRAW_LEVEL_MARK, returns: "{type:\"level_mark\", value, at, top, side, text_height, aliases[], ids[]}" },
    OpSpec { name: "draw.north_arrow", summary: "指北针（外圆 + 实心/空心指针 + N 字母，可旋转）", params: DRAW_NORTH_ARROW, returns: "{type:\"north_arrow\", center, radius, angle, label, aliases[], ids[]}" },
    OpSpec { name: "draw.scale_bar", summary: "图示比例尺（交替实心分段 + 外框 + 刻度文字）", params: DRAW_SCALE_BAR, returns: "{type:\"scale_bar\", at, segment, count, height, labels[], aliases[], ids[]}" },
    OpSpec { name: "draw.index_symbol", summary: "详图/剖切索引符号（上下分格圆 + 可选引线与实心箭头）", params: DRAW_INDEX_SYMBOL, returns: "{type:\"index_symbol\", top, bottom, center, radius, aliases[], ids[]}" },
    OpSpec { name: "draw.revision_cloud", summary: "修订云线（矩形或任意多边形外沿的连续凸弧闭合多段线）", params: DRAW_REVISION_CLOUD, returns: "{type:\"revision_cloud\", vertices, bumps, points, bounds{x,y,width,height}, aliases[], ids[]}" },
    OpSpec { name: "draw.pcb_pad", summary: "PCB 焊盘（roundrect/rect/circle/oval，可旋转、可带钻孔、可描边）", params: DRAW_PCB_PAD, returns: "{type:\"pcb_pad\", shape, center, size, radius, rotation, drill, area, bounds{x,y,width,height}, alias, aliases[], ids[]}" },
    OpSpec { name: "draw.pcb_via", summary: "PCB 过孔（圆形焊环 + 钻孔挖空；kind=through/blind/buried/micro）", params: DRAW_PCB_VIA, returns: "{type:\"pcb_via\", kind, center, pad, drill, annular, area, alias, aliases[], ids[]}" },
    OpSpec { name: "draw.pcb_trace", summary: "PCB 走线（带线宽的圆头/方头/平头走线，圆角/斜接拐角；每段生成实心铜皮）", params: DRAW_PCB_TRACE, returns: "{type:\"pcb_trace\", points, segments, length, width, cap, joint, closed, alias, aliases[], ids[]}" },
    OpSpec { name: "draw.pcb_pour", summary: "PCB 铺铜（SOLID/图案填充多边形；holes + keepouts 圆避让 + thermals 热焊盘辐条，even-odd 挖空）", params: DRAW_PCB_POUR, returns: "{type:\"pcb_pour\", pattern, scale, angle, clearance, hole_count, keepout_count, thermal_count, spoke_count, alias, aliases[], ids[]}" },
    OpSpec { name: "draw.pcb_footprint", summary: "PCB 封装（chip/dual/quad/bga/fpc/usb_c/crystal：焊盘阵 + 丝印框 + 1 脚点 + 位号 + courtyard + 可选散热过孔/扇出/外轮廓）", params: DRAW_PCB_FOOTPRINT, returns: "{type:\"pcb_footprint\", kind, pad_count, via_count, thermal_via_count, pin_count, draws, bounds{x,y,width,height}, alias, aliases[], ids[]}" },
    OpSpec { name: "edit.move", summary: "平移实体（by 位移 / to 目标点）", params: EDIT_TARGETS_BY, returns: "{moved, by}" },
    OpSpec { name: "edit.copy", summary: "复制实体并平移（by / to）", params: EDIT_TARGETS_BY, returns: "{created, count}" },
    OpSpec { name: "edit.rotate", summary: "绕中心旋转（角度：度）", params: EDIT_ROTATE, returns: "{rotated, angle, center}" },
    OpSpec { name: "edit.scale", summary: "绕基点缩放（factor>0）", params: EDIT_SCALE, returns: "{scaled, factor, center}" },
    OpSpec { name: "edit.mirror", summary: "沿镜像轴镜像", params: EDIT_MIRROR, returns: "{mirrored, axis}" },
    OpSpec { name: "edit.offset", summary: "偏移直线/圆/弧/多段线", params: EDIT_OFFSET, returns: "{offset, distance, side}" },
    OpSpec { name: "edit.trim", summary: "裁剪直线（裁掉靠近 at 的一段）", params: EDIT_TRIM, returns: "{alias, id, type, layer}" },
    OpSpec { name: "edit.extend", summary: "延长直线端点", params: EDIT_EXTEND, returns: "{alias, id, type, layer}" },
    OpSpec { name: "edit.fillet", summary: "两条直线间倒圆角（修剪并生成圆弧）", params: EDIT_FILLET, returns: "{arc, tangent_points, radius}" },
    OpSpec { name: "edit.chamfer", summary: "两条直线间倒角（修剪并生成连接线）", params: EDIT_CHAMFER, returns: "{line, points}" },
    OpSpec { name: "edit.array", summary: "矩形或环形阵列", params: EDIT_ARRAY, returns: "{created, count}" },
    OpSpec { name: "edit.explode", summary: "分解 polyline / block_ref", params: EDIT_TARGETS, returns: "{exploded, created, count}" },
    OpSpec { name: "edit.set", summary: "修改实体图层 / 颜色 / 线型", params: EDIT_SET, returns: "{updated, targets}" },
    OpSpec { name: "edit.erase", summary: "删除实体（同时清理别名与相关约束）", params: EDIT_ERASE, returns: "{erased, count}" },
    OpSpec { name: "block.define", summary: "把实体定义为块（从模型空间移除，可替换同名块）", params: BLOCK_DEFINE, returns: "{name, block_id, entities, base, replaced}" },
    OpSpec { name: "block.insert", summary: "插入块参照", params: BLOCK_INSERT, returns: "{alias, id, type:\"block_ref\", layer}" },
    OpSpec { name: "block.list", summary: "列出块定义", params: BLOCK_LIST, returns: "{count, blocks[]}" },
    OpSpec { name: "block.explode", summary: "展开块参照为独立实体", params: BLOCK_EXPLODE, returns: "{created, count}" },
    OpSpec { name: "constraint.add", summary: "添加几何/尺寸约束（18 种），校验数量与类型", params: CONSTRAINT_ADD, returns: "{index, count, constraint}" },
    OpSpec { name: "constraint.remove", summary: "移除一条约束", params: CONSTRAINT_REMOVE, returns: "{removed, index, count}" },
    OpSpec { name: "constraint.list", summary: "列出约束", params: CONSTRAINT_LIST, returns: "{count, constraints[]}" },
    OpSpec { name: "constraint.solve", summary: "求解全部约束并回写实体几何（失败不改动）", params: CONSTRAINT_SOLVE, returns: "{success, iterations, residual_error, updated[]}" },
    OpSpec { name: "view.set", summary: "设置存储视图（center+scale 或 window）", params: VIEW_SET, returns: "{center, scale}" },
    OpSpec { name: "view.extents", summary: "把存储视图适配到文档外接矩形", params: VIEW_NOARGS, returns: "{center, scale}" },
    OpSpec { name: "view.show", summary: "读取当前存储视图", params: VIEW_NOARGS, returns: "{center, scale}" },
    OpSpec { name: "query.list", summary: "列出实体（可按图层/类型过滤）", params: QUERY_LIST, returns: "{count, entities[]}" },
    OpSpec { name: "query.get", summary: "读取实体详情（含几何与包围盒）", params: QUERY_GET, returns: "{alias, id, type, layer, properties, bbox, geometry}" },
    OpSpec { name: "query.bbox", summary: "计算整个文档或指定实体的外接矩形", params: QUERY_BBOX, returns: "{min, max, width, height}" },
    OpSpec { name: "query.pick", summary: "在世界坐标处拾取最近实体（屏幕像素容差）", params: QUERY_PICK, returns: "{hit, alias?, id?, point?, dist_px?}" },
    OpSpec { name: "query.snap", summary: "在世界坐标处做对象捕捉", params: QUERY_SNAP, returns: "{hit, point?, type?, alias?, id?, dist_px?}" },
    OpSpec { name: "query.text_size", summary: "查询文字排版尺寸（宽度/总高/行数/逐行宽度，与渲染同一套字宽表）", params: QUERY_TEXT_SIZE, returns: "{text, height, text_height, width, line_count, line_step, line_widths[], width_factor}" },
];

fn parse_example(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.to_string()))
}

/// 返回机器可读的 op 目录（JSON 数组）。
pub fn op_catalog() -> Value {
    let items: Vec<Value> = OP_SPECS
        .iter()
        .map(|spec| {
            let params: Vec<Value> = spec
                .params
                .iter()
                .map(|ps| {
                    let required = !ps.ty.starts_with('?');
                    let ty = ps.ty.trim_start_matches('?');
                    json!({
                        "name": ps.name,
                        "type": ty,
                        "required": required,
                        "description": ps.desc,
                        "example": parse_example(ps.example),
                    })
                })
                .collect();
            json!({
                "name": spec.name,
                "summary": spec.summary,
                "params": params,
                "returns": spec.returns,
            })
        })
        .collect();
    Value::Array(items)
}

/// 全部 op 名称（用于错误提示与测试覆盖）。
pub fn op_names() -> Vec<&'static str> {
    OP_SPECS.iter().map(|s| s.name).collect()
}

/// 目录的 JSON 文本（`pretty` 为 true 时缩进两格）。
pub fn catalog_json(pretty: bool) -> String {
    let v = op_catalog();
    if pretty {
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "[]".to_string())
    } else {
        serde_json::to_string(&v).unwrap_or_else(|_| "[]".to_string())
    }
}