//! 核心数据模型与网格导航算法模块：定义分辨率预设、特征点、大区、界面布局及跨区步进引擎。

use crate::keys::{default_hotkeys, norm_keysym, normalize_loaded_hotkeys}; // 导入热键默认值与规范化工具
use serde::{Deserialize, Serialize}; // 导入 Serde 序列化与反序列化特征
use std::collections::{BTreeMap, HashSet}; // 导入有序映射表与哈希集合

/// 常用游戏屏幕分辨率预设列表：(显示名称, 宽度像素, 高度像素)，自定义项宽高为 (0, 0)。
pub const RES_PRESETS: &[(&str, u32, u32)] = &[
    ("640p (1024×640)", 1024, 640), // 1024x640 掌机/小窗口常见分辨率
    ("720p (1280×720)", 1280, 720), // 标准 720p 16:9 分辨率
    ("768p (1366×768)", 1366, 768), // 常见笔记本 1366x768 分辨率
    ("900p (1600×900)", 1600, 900), // 900p 宽屏分辨率
    ("1K / 1080p (1920×1080)", 1920, 1080), // 主流全高清 1080p 分辨率
    ("2K / 1440p (2560×1440)", 2560, 1440), // 主流 2K QHD 分辨率
    ("4K / 2160p (3840×2160)", 3840, 2160), // 超高清 4K UHD 分辨率
    ("超宽 1080 (2560×1080)", 2560, 1080), // 21:9 带鱼屏 1080p 分辨率
    ("超宽 2K (3440×1440)", 3440, 1440), // 21:9 带鱼屏 2K 分辨率
    ("自定义", 0, 0), // 用户手动输入任意宽高的自定义条目
];

/// 根据给定的宽高查找匹配的预设分辨率名称；若无匹配则返回“自定义”。
pub fn preset_name_for(w: u32, h: u32) -> &'static str {
    for &(name, pw, ph) in RES_PRESETS { // 遍历预设常量数组
        if pw == w && ph == h && pw > 0 { // 宽高完全相等且非自定义占位项
            return name; // 返回对应的预设显示标签
        }
    }
    "自定义" // 未命中任何内置预设时返回自定义标签
}

/// 二维平面上的四个正交导航方向枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)] // 派生调试、复制与相等比较能力
pub enum Direction {
    Left, // 向左方向
    Right, // 向右方向
    Up, // 向上方向
    Down, // 向下方向
}

impl Direction {
    /// 返回跨区进入目标大区时应落点在对面哪一侧边缘（如向右跨出则进入目标区左侧）。
    pub fn opposite_place(self) -> &'static str {
        match self { // 根据出界方向映射到目标区的进入边缘名称
            Direction::Left => "right", // 向左离开 -> 进入目标大区的最右列
            Direction::Right => "left", // 向右离开 -> 进入目标大区的最左列
            Direction::Up => "bottom", // 向上离开 -> 进入目标大区的最底行
            Direction::Down => "top", // 向下离开 -> 进入目标大区的最顶行
        }
    }

    /// 返回该方向对应的简短中文标签。
    pub fn zh_label(self) -> &'static str {
        match self { // 将方向枚举映射为中文单字
            Direction::Left => "左", // 左方向标签
            Direction::Right => "右", // 右方向标签
            Direction::Up => "上", // 上方向标签
            Direction::Down => "下", // 下方向标签
        }
    }
}

/// 界面自动识别用的屏幕像素特征点：记录图像坐标、目标 RGB 及每通道允许的颜色容差。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)] // 派生调试、克隆、JSON 序列化及相等比较
pub struct FeaturePoint {
    pub x: f64, // 特征点在参考截图坐标系下的 X 坐标
    pub y: f64, // 特征点在参考截图坐标系下的 Y 坐标
    pub r: u8, // 目标颜色的红色通道值（0~255）
    pub g: u8, // 目标颜色的绿色通道值（0~255）
    pub b: u8, // 目标颜色的蓝色通道值（0~255）
    #[serde(default = "default_tol")] // 反序列化缺省时使用默认容差 15
    pub tol: u8, // RGB 每个通道各自允许的最大绝对偏差值
}

/// 特征点颜色容差的 Serde 默认值函数（±15）。
fn default_tol() -> u8 {
    15 // 建议的默认颜色容差值
}

impl FeaturePoint {
    /// 将特征点坐标四舍五入保留两位小数，保持配置文件整洁。
    pub fn normalized(mut self) -> Self {
        self.x = round2(self.x); // 保留 X 坐标两位小数
        self.y = round2(self.y); // 保留 Y 坐标两位小数
        self // 返回规范化后的自身
    }

    /// 判断实时采样得到的 RGB 颜色是否落在本特征点的容差范围内。
    pub fn matches_rgb(&self, rgb: (u8, u8, u8)) -> bool {
        let tol = self.tol as i32; // 将容差转为有符号整数以便与差值比较
        (rgb.0 as i32 - self.r as i32).abs() <= tol // 校验红色通道差值不超过容差
            && (rgb.1 as i32 - self.g as i32).abs() <= tol // 校验绿色通道差值不超过容差
            && (rgb.2 as i32 - self.b as i32).abs() <= tol // 校验蓝色通道差值不超过容差
    }
}

/// 背包界面中的单个网格大区（例如主背包区、装备栏、仓库页等）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)] // 派生调试、克隆、JSON 序列化及相等比较
pub struct Region {
    #[serde(default = "default_region_name")] // 缺省区域名称回退为“区域1”
    pub name: String, // 大区显示名称
    #[serde(default = "default_rx1")] // 缺省左边界 X 坐标
    pub rx1: f64, // 区域外框左上角 X（截图坐标系）
    #[serde(default = "default_ry1")] // 缺省上边界 Y 坐标
    pub ry1: f64, // 区域外框左上角 Y（截图坐标系）
    #[serde(default = "default_rx2")] // 缺省右边界 X 坐标
    pub rx2: f64, // 区域外框右下角 X（截图坐标系）
    #[serde(default = "default_ry2")] // 缺省下边界 Y 坐标
    pub ry2: f64, // 区域外框右下角 Y（截图坐标系）
    #[serde(default = "default_cols")] // 缺省网格列数为 10
    pub cols: usize, // 该大区包含的网格列数
    #[serde(default = "default_rows")] // 缺省网格行数为 5
    pub rows: usize, // 该大区包含的网格行数
    #[serde(default)] // 缺省为空字符串（按外框自动等分计算）
    pub cell_w: String, // 手动或自动填充的单个格子宽度文本
    #[serde(default)] // 缺省为空字符串（按外框自动等分计算）
    pub cell_h: String, // 手动或自动填充的单个格子高度文本
    #[serde(default = "default_origin")] // 缺省落点模式为格子中心 "center"
    pub origin: String, // 光标落点基准："center"（格子中心）或 "topleft"（格子左上角）
    #[serde(default)] // 缺省未锁定
    pub locked: bool, // 是否锁定该大区（锁定时禁止在画布上拖拽修改位置与大小）
    #[serde(default)] // 缺省无左向邻居链接
    pub link_left: Option<usize>, // 向左跨区域导航时跳转的目标大区索引
    #[serde(default)] // 缺省无右向邻居链接
    pub link_right: Option<usize>, // 向右跨区域导航时跳转的目标大区索引
    #[serde(default)] // 缺省无上向邻居链接
    pub link_up: Option<usize>, // 向上跨区域导航时跳转的目标大区索引
    #[serde(default)] // 缺省无下向邻居链接
    pub link_down: Option<usize>, // 向下跨区域导航时跳转的目标大区索引
}

/// 大区默认名称提供函数。
fn default_region_name() -> String {
    "区域1".to_string() // 返回默认大区名称
}
/// 大区默认左边界 X 坐标提供函数。
fn default_rx1() -> f64 {
    40.0 // 默认起始 X = 40
}
/// 大区默认上边界 Y 坐标提供函数。
fn default_ry1() -> f64 {
    40.0 // 默认起始 Y = 40
}
/// 大区默认右边界 X 坐标提供函数。
fn default_rx2() -> f64 {
    440.0 // 默认结束 X = 440（宽度 400）
}
/// 大区默认下边界 Y 坐标提供函数。
fn default_ry2() -> f64 {
    280.0 // 默认结束 Y = 280（高度 240）
}
/// 大区默认列数提供函数。
fn default_cols() -> usize {
    10 // 默认 10 列
}
/// 大区默认行数提供函数。
fn default_rows() -> usize {
    5 // 默认 5 行
}
/// 大区默认落点模式提供函数。
fn default_origin() -> String {
    "center".to_string() // 默认落点为格子几何中心
}

impl Default for Region { // 为 Region 实现 Default 特征以便构造标准初始大区
    fn default() -> Self {
        Self { // 使用各项默认函数初始化字段
            name: default_region_name(), // 默认名“区域1”
            rx1: default_rx1(), // 默认左边界 40.0
            ry1: default_ry1(), // 默认上边界 40.0
            rx2: default_rx2(), // 默认右边界 440.0
            ry2: default_ry2(), // 默认下边界 280.0
            cols: default_cols(), // 默认 10 列
            rows: default_rows(), // 默认 5 行
            cell_w: "40".to_string(), // 默认单格宽 40（400 / 10）
            cell_h: "48".to_string(), // 默认单格高 48（240 / 5）
            origin: default_origin(), // 默认落点在格子中心
            locked: false, // 默认允许编辑
            link_left: None, // 默认无左侧链接
            link_right: None, // 默认无右侧链接
            link_up: None, // 默认无上方链接
            link_down: None, // 默认无下方链接
        }
    }
}

impl Region {
    /// 以四元组形式返回大区矩形坐标 `(rx1, ry1, rx2, ry2)`。
    pub fn rect(&self) -> (f64, f64, f64, f64) {
        (self.rx1, self.ry1, self.rx2, self.ry2) // 打包返回四个边界坐标
    }

    /// 一次性设置大区矩形的四个边界坐标。
    pub fn set_rect(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.rx1 = x1; // 更新左边界 X
        self.ry1 = y1; // 更新上边界 Y
        self.rx2 = x2; // 更新右边界 X
        self.ry2 = y2; // 更新下边界 Y
    }

    /// 计算并返回该大区矩形的几何中心点 `(cx, cy)`。
    pub fn center(&self) -> (f64, f64) {
        ((self.rx1 + self.rx2) / 2.0, (self.ry1 + self.ry2) / 2.0) // 取左右与上下边界的算术平均值
    }

    /// 判断当前大区是否配置了任意方向的跨区邻居链接。
    pub fn has_any_link(&self) -> bool {
        self.link_left.is_some() // 检查左链接
            || self.link_right.is_some() // 或右链接
            || self.link_up.is_some() // 或上链接
            || self.link_down.is_some() // 或下链接
    }

    /// 根据当前外框矩形尺寸和行列数，自动重新计算并回填 `cell_w` 与 `cell_h` 字段。
    pub fn auto_fill_cell_size(&mut self) {
        let cols = self.cols.max(1) as f64; // 保证列数至少为 1 防止除零
        let rows = self.rows.max(1) as f64; // 保证行数至少为 1 防止除零
        let box_w = self.rx2 - self.rx1; // 计算大区总宽度
        let box_h = self.ry2 - self.ry1; // 计算大区总高度
        self.cell_w = fmt_cell_num(box_w / cols); // 格式化单格宽度并写回字段
        self.cell_h = fmt_cell_num(box_h / rows); // 格式化单格高度并写回字段
    }

    /// 规范化大区矩形：保证左上角严格小于右下角、最小宽高不低于 8px，并在已知截图尺寸时裁剪到图像范围内。
    pub fn normalize_rect(&mut self, img_size: Option<(u32, u32)>) {
        if self.rx2 < self.rx1 { // 若左右边界颠倒（反向拖拽）
            std::mem::swap(&mut self.rx1, &mut self.rx2); // 交换以确保 rx1 <= rx2
        }
        if self.ry2 < self.ry1 { // 若上下边界颠倒（反向拖拽）
            std::mem::swap(&mut self.ry1, &mut self.ry2); // 交换以确保 ry1 <= ry2
        }
        if self.rx2 - self.rx1 < 8.0 { // 若矩形宽度小于最小阈值 8 像素
            self.rx2 = self.rx1 + 8.0; // 强制扩展至至少 8 像素宽
        }
        if self.ry2 - self.ry1 < 8.0 { // 若矩形高度小于最小阈值 8 像素
            self.ry2 = self.ry1 + 8.0; // 强制扩展至至少 8 像素高
        }
        if let Some((w, h)) = img_size { // 若当前已加载参考截图
            let wf = w as f64; // 将图像宽度转为浮点数
            let hf = h as f64; // 将图像高度转为浮点数
            self.rx1 = self.rx1.clamp(0.0, (wf - 8.0).max(0.0)); // 限制左边界在图像内并预留至少 8px 空间
            self.ry1 = self.ry1.clamp(0.0, (hf - 8.0).max(0.0)); // 限制上边界在图像内并预留至少 8px 空间
            self.rx2 = self.rx2.clamp(self.rx1 + 8.0, wf.max(self.rx1 + 8.0)); // 限制右边界在合法区间内
            self.ry2 = self.ry2.clamp(self.ry1 + 8.0, hf.max(self.ry1 + 8.0)); // 限制下边界在合法区间内
        }
    }
}

/// 单个背包界面/层级配置（如“主背包”“箱子界面”“商人界面”），包含分辨率、多个大区及自动识别特征点。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)] // 派生调试、克隆、JSON 序列化及相等比较
pub struct Layout {
    #[serde(default = "default_layout_name")] // 缺省界面名为“背包”
    pub name: String, // 界面显示名称
    #[serde(default)] // 缺省无专属切换热键
    pub switch_key: String, // 直接切换到该界面的专属快捷键 keysym
    #[serde(default = "default_res_w")] // 缺省目标屏幕宽度 "1920"
    pub res_w: String, // 目标运行屏幕宽度字符串
    #[serde(default = "default_res_h")] // 缺省目标屏幕高度 "1080"
    pub res_h: String, // 目标运行屏幕高度字符串
    #[serde(default = "default_regions")] // 缺省包含一个默认大区
    pub regions: Vec<Region>, // 该界面下的所有网格大区集合
    #[serde(default)] // 缺省特征点列表为空
    pub feature_points: Vec<FeaturePoint>, // 用于屏幕颜色自动识别该界面的特征点列表
}

/// 界面默认名称提供函数。
fn default_layout_name() -> String {
    "背包".to_string() // 返回默认界面名
}
/// 界面默认目标宽度提供函数。
fn default_res_w() -> String {
    "1920".to_string() // 默认 1920 像素宽
}
/// 界面默认目标高度提供函数。
fn default_res_h() -> String {
    "1080".to_string() // 默认 1080 像素高
}
/// 界面默认大区列表提供函数。
fn default_regions() -> Vec<Region> {
    vec![Region::default()] // 返回仅包含一个默认大区的向量
}

impl Default for Layout { // 为 Layout 实现 Default 特征
    fn default() -> Self {
        Self { // 使用默认辅助函数初始化字段
            name: default_layout_name(), // 默认界面名
            switch_key: String::new(), // 默认未绑定切换键
            res_w: default_res_w(), // 默认目标宽 1920
            res_h: default_res_h(), // 默认目标高 1080
            regions: default_regions(), // 默认包含一个大区
            feature_points: Vec::new(), // 默认无特征点
        }
    }
}

impl Layout {
    /// 解析该界面配置的目标运行分辨率 `(width, height)`，无效输入回退为 1920×1080 且最小为 1。
    pub fn target_resolution(&self) -> (u32, u32) {
        let w = self // 解析目标宽度字符串
            .res_w // 读取宽度字段
            .trim() // 去除首尾空格
            .parse::<f64>() // 允许解析带小数的数字字符串
            .ok() // 忽略解析错误
            .map(|v| v as i64) // 截断为有符号整数
            .unwrap_or(1920) // 解析失败时回退 1920
            .max(1) as u32; // 下限钳位为 1 并转为 u32
        let h = self // 解析目标高度字符串
            .res_h // 读取高度字段
            .trim() // 去除首尾空格
            .parse::<f64>() // 允许解析浮点格式数字
            .ok() // 忽略解析错误
            .map(|v| v as i64) // 截断为整数
            .unwrap_or(1080) // 解析失败时回退 1080
            .max(1) as u32; // 下限钳位为 1 并转为 u32
        (w, h) // 返回目标屏幕分辨率元组
    }

    /// 将参考截图坐标系中的浮点坐标 `(x, y)` 按目标分辨率比例缩放映射到屏幕浮点坐标。
    pub fn scale_to_screen(&self, x: f64, y: f64, img_size: Option<(u32, u32)>) -> (f64, f64) {
        let (tw, th) = self.target_resolution(); // 获取目标屏幕分辨率
        let (sw, sh) = img_size.unwrap_or((tw, th)); // 若无截图则假设源坐标系与目标分辨率 1:1 一致
        let sx = if sw > 0 { x * (tw as f64 / sw as f64) } else { x }; // 按水平缩放比换算 X 坐标
        let sy = if sh > 0 { y * (th as f64 / sh as f64) } else { y }; // 按垂直缩放比换算 Y 坐标
        (sx, sy) // 返回映射后的屏幕浮点坐标
    }

    /// 将截图坐标 `(x, y)` 映射并四舍五入为屏幕整数像素坐标 `(i32, i32)`。
    pub fn image_to_screen(&self, x: f64, y: f64, img_size: Option<(u32, u32)>) -> (i32, i32) {
        let (sx, sy) = self.scale_to_screen(x, y, img_size); // 先执行比例缩放
        (sx.round() as i32, sy.round() as i32) // 四舍五入为最接近的整数屏幕像素
    }

    /// 规范化单个界面：标准化切换键、确保至少存在一个大区、修复失效链接并圆整特征点坐标。
    pub fn normalized(mut self) -> Self {
        self.switch_key = norm_keysym(&self.switch_key); // 规范化界面专属切换热键
        if self.regions.is_empty() { // 防止配置损坏导致空大区列表
            self.regions.push(Region::default()); // 自动补入一个默认大区
        }
        fix_region_links(&mut self.regions, None); // 清理越界的跨区邻居索引
        self.feature_points = self // 对所有特征点逐一执行坐标圆整
            .feature_points // 消费原特征点列表
            .into_iter() // 转为迭代器
            .map(|fp| fp.normalized()) // 规范化每个特征点
            .collect(); // 重新收集为向量
        self // 返回规范化后的布局对象
    }
}

/// 单个游戏配置文件（`configs/<name>.json`）的顶层持久化结构。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)] // 派生调试、克隆、JSON 序列化及相等比较
pub struct ProfileConfig {
    #[serde(default = "default_layouts")] // 缺省包含一个默认背包界面
    pub layouts: Vec<Layout>, // 该游戏配置下的全部背包界面集合
    #[serde(default = "default_hotkeys")] // 缺省使用内置默认快捷键表
    pub hotkeys: BTreeMap<String, String>, // 全局快捷键动作与键名映射表
    #[serde(default)] // 缺省关闭跨区域移动
    pub cross_region: bool, // 是否启用跨区域移动（开：按链接跨区/无链接卡边缘；关：区内环绕）
}

/// 配置档案默认界面列表提供函数。
fn default_layouts() -> Vec<Layout> {
    vec![Layout::default()] // 返回仅包含一个默认界面的向量
}

impl Default for ProfileConfig { // 为 ProfileConfig 实现 Default 特征
    fn default() -> Self {
        Self { // 初始化完整默认配置
            layouts: default_layouts(), // 默认单个背包界面
            hotkeys: default_hotkeys(), // 默认快捷键映射
            cross_region: false, // 默认关闭跨区域移动
        }
    }
}

impl ProfileConfig {
    /// 规范化整份配置档案：确保至少存在一个界面、规范化所有界面与热键，并在存在区域链接时自动启用跨区移动。
    pub fn normalized(mut self) -> Self {
        if self.layouts.is_empty() { // 防止界面列表为空导致索引崩溃
            self.layouts.push(Layout::default()); // 补入一个默认背包界面
        }
        self.layouts = self.layouts.into_iter().map(|l| l.normalized()).collect(); // 逐一规范化全部界面布局
        self.hotkeys = normalize_loaded_hotkeys(Some(&self.hotkeys)); // 迁移并规范化所有快捷键
        if !self.cross_region { // 若配置中跨区开关为 false，检查是否已配置了跨区链接
            let any_link = self // 遍历所有界面的所有大区检查链接存在性
                .layouts // 界面列表
                .iter() // 迭代每个界面
                .any(|l| l.regions.iter().any(|r| r.has_any_link())); // 任意大区存在任意方向链接即返回 true
            if any_link { // 若检测到已有跨区链接
                self.cross_region = true; // 自动开启跨区域移动以符合用户直觉
            }
        }
        self // 返回规范化后的配置档案
    }
}

/// 大区网格计算结果：包含大区元信息、单格步长以及按行优先展开的全部格子坐标列表。
#[derive(Debug, Clone)] // 派生调试打印与克隆能力
pub struct GridResult {
    pub name: String, // 大区名称快照
    pub region: [f64; 4], // 四舍五入后的区域矩形 `[rx1, ry1, rx2, ry2]`
    pub cols: usize, // 实际参与计算的网格列数（>= 1）
    pub rows: usize, // 实际参与计算的网格行数（>= 1）
    pub cell_w: f64, // 计算采用的单个格子宽度（保留三位小数）
    pub cell_h: f64, // 计算采用的单个格子高度（保留三位小数）
    pub step_x: f64, // 水平方向相邻格子的步进间距（与 cell_w 一致）
    pub step_y: f64, // 垂直方向相邻格子的步进间距（与 cell_h 一致）
    pub origin: String, // 落点模式（"center" 或 "topleft"）
    pub points: Vec<[f64; 2]>, // 按行优先顺序排列的 `rows * cols` 个格子坐标 `[x, y]`
}

/// 将浮点数四舍五入保留 2 位小数。
pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0 // 放大 100 倍取整后再缩小 100 倍
}

/// 将浮点数四舍五入保留 3 位小数。
pub fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 // 放大 1000 倍取整后再缩小 1000 倍
}

/// 将格子宽高格式化为最多 3 位小数且去除末尾多余 0 和小数点的紧凑字符串。
pub fn fmt_cell_num(v: f64) -> String {
    let s = format!("{:.3}", v); // 先格式化为固定 3 位小数
    let trimmed = s.trim_end_matches('0').trim_end_matches('.'); // 依次裁掉末尾的 0 与孤立小数点
    if trimmed.is_empty() || trimmed == "-0" { // 处理负零或空字符串边界情况
        "0".to_string() // 统一返回 "0"
    } else {
        trimmed.to_string() // 返回精简后的数值字符串
    }
}

/// 尝试将字符串解析为有限的正浮点数（> 0.0）；空白或非法值返回 None。
pub fn parse_pos_float(s: &str) -> Option<f64> {
    let t = s.trim(); // 去除首尾空白
    if t.is_empty() { // 空串直接返回 None
        return None; // 表示未填写自定义尺寸
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) // 解析并过滤掉 NaN、无穷大与非正数
}

/// 根据大区定义计算完整的网格格子坐标列表与几何参数。
pub fn compute_region(reg: &Region) -> GridResult {
    let cols = reg.cols.max(1); // 确保列数至少为 1
    let rows = reg.rows.max(1); // 确保行数至少为 1
    let box_w = reg.rx2 - reg.rx1; // 计算大区外框宽度
    let box_h = reg.ry2 - reg.ry1; // 计算大区外框高度
    let cw = parse_pos_float(&reg.cell_w).unwrap_or_else(|| box_w / cols as f64); // 优先使用手动格子宽，否则按外框均分
    let ch = parse_pos_float(&reg.cell_h).unwrap_or_else(|| box_h / rows as f64); // 优先使用手动格子高，否则按外框均分

    let mut points = Vec::with_capacity(cols * rows); // 预分配所有格子的坐标向量容量
    for r in 0..rows { // 外层按行遍历（从上到下）
        for c in 0..cols { // 内层按列遍历（从左到右）
            let (x, y) = if reg.origin == "topleft" { // 判断光标落点基准模式
                (reg.rx1 + c as f64 * cw, reg.ry1 + r as f64 * ch) // 左上角模式：落在格子左上顶点
            } else {
                (
                    reg.rx1 + c as f64 * cw + cw / 2.0, // 中心模式：水平偏移半格宽度
                    reg.ry1 + r as f64 * ch + ch / 2.0, // 中心模式：垂直偏移半格高度
                )
            };
            points.push([round2(x), round2(y)]); // 坐标保留 2 位小数后追加至点集
        }
    }
    GridResult { // 汇总并返回网格计算结果
        name: reg.name.clone(), // 复制大区名称
        region: [ // 记录四舍五入后的外框边界数组
            round2(reg.rx1), // 左边界
            round2(reg.ry1), // 上边界
            round2(reg.rx2), // 右边界
            round2(reg.ry2), // 下边界
        ],
        cols, // 列数
        rows, // 行数
        cell_w: round3(cw), // 保留 3 位小数的单格宽
        cell_h: round3(ch), // 保留 3 位小数的单格高
        step_x: round3(cw), // 水平步长
        step_y: round3(ch), // 垂直步长
        origin: reg.origin.clone(), // 复制落点基准模式
        points, // 全部格子坐标点数组
    }
}

/// 在大区列表发生删除或加载校验时，批量修正所有大区的邻居索引（删除项清空，后续索引前移，越界项清空）。
pub fn fix_region_links(regions: &mut [Region], deleted_idx: Option<usize>) {
    let n = regions.len(); // 记录当前大区总数用于越界检查
    for r in regions.iter_mut() { // 遍历每一个大区
        for slot in [ // 依次检查该大区的四个方向链接槽位
            &mut r.link_left, // 左邻居槽位
            &mut r.link_right, // 右邻居槽位
            &mut r.link_up, // 上邻居槽位
            &mut r.link_down, // 下邻居槽位
        ] {
            if let Some(mut v) = *slot { // 若该槽位当前指向某个大区索引 v
                if let Some(del) = deleted_idx { // 若本次是由于删除索引 del 触发的修复
                    if v == del { // 若指向被删除的大区本身
                        *slot = None; // 清空该失效链接
                        continue; // 继续处理下一个槽位
                    }
                    if v > del { // 若指向位于被删项之后的大区
                        v -= 1; // 索引前移 1 位保持指向同一对象
                        *slot = Some(v); // 回写调整后的索引
                    }
                }
                if v >= n { // 若索引超出当前大区数组有效范围
                    *slot = None; // 清空越界链接防止后续数组越界
                }
            }
        }
    }
}

/// 根据两个大区几何中心的相对向量，自动判定大区 `b` 位于大区 `a` 的哪个主方向。
pub fn direction_by_centers(a: &Region, b: &Region) -> Direction {
    let (ax, ay) = a.center(); // 计算源大区 a 的几何中心
    let (bx, by) = b.center(); // 计算目标大区 b 的几何中心
    let dx = bx - ax; // 计算水平位移差
    let dy = by - ay; // 计算垂直位移差
    if dx.abs() >= dy.abs() { // 水平距离不小于垂直距离时归类为左右方向
        if dx >= 0.0 { // 目标中心在源中心右侧
            Direction::Right // 判定为右方向
        } else {
            Direction::Left // 判定为左方向
        }
    } else if dy >= 0.0 { // 垂直距离更大且目标在下方（屏幕坐标系 Y 向下增长）
        Direction::Down // 判定为下方向
    } else {
        Direction::Up // 判定为上方向
    }
}

/// 自动根据中心方位在 `src_idx` 与 `dst_idx` 之间建立双向区域链接，返回链接方向及被覆盖的旧目标索引。
pub fn link_regions_auto(
    regions: &mut [Region], // 可变的大区切片
    src_idx: usize, // 源大区索引
    dst_idx: usize, // 目标大区索引
) -> Option<(Direction, Option<usize>)> {
    if src_idx == dst_idx || src_idx >= regions.len() || dst_idx >= regions.len() { // 禁止自环与越界索引
        return None; // 参数不合法时返回 None
    }
    let dir = direction_by_centers(&regions[src_idx], &regions[dst_idx]); // 自动推断从源到目标的相对方位
    let old = match dir { // 根据方位双向写入对应的链接字段，并记录源方向原有链接
        Direction::Right => { // 目标在右侧：源.right = dst 且 目标.left = src
            let o = regions[src_idx].link_right; // 保存原右链接
            regions[src_idx].link_right = Some(dst_idx); // 设置源大区右链接
            regions[dst_idx].link_left = Some(src_idx); // 反向建立目标大区左链接
            o // 返回原链接值
        }
        Direction::Left => { // 目标在左侧：源.left = dst 且 目标.right = src
            let o = regions[src_idx].link_left; // 保存原左链接
            regions[src_idx].link_left = Some(dst_idx); // 设置源大区左链接
            regions[dst_idx].link_right = Some(src_idx); // 反向建立目标大区右链接
            o // 返回原链接值
        }
        Direction::Down => { // 目标在下方：源.down = dst 且 目标.up = src
            let o = regions[src_idx].link_down; // 保存原下链接
            regions[src_idx].link_down = Some(dst_idx); // 设置源大区下链接
            regions[dst_idx].link_up = Some(src_idx); // 反向建立目标大区上链接
            o // 返回原链接值
        }
        Direction::Up => { // 目标在上方：源.up = dst 且 目标.down = src
            let o = regions[src_idx].link_up; // 保存原上链接
            regions[src_idx].link_up = Some(dst_idx); // 设置源大区上链接
            regions[dst_idx].link_down = Some(src_idx); // 反向建立目标大区下链接
            o // 返回原链接值
        }
    };
    Some((dir, old)) // 返回建立的方位与被替换的旧链接
}

/// 清除指定大区自身的所有出向链接，并同时断开其他所有大区指向它的入向链接。
pub fn clear_region_links(regions: &mut [Region], idx: usize) {
    if idx >= regions.len() { // 越界保护
        return; // 直接返回
    }
    regions[idx].link_left = None; // 清空自身左链接
    regions[idx].link_right = None; // 清空自身右链接
    regions[idx].link_up = None; // 清空自身上链接
    regions[idx].link_down = None; // 清空自身下链接
    for (i, other) in regions.iter_mut().enumerate() { // 遍历其余大区清理反向引用
        if i == idx { // 跳过自身
            continue; // 继续下一个大区
        }
        if other.link_left == Some(idx) { // 若其他大区左链接指向当前大区
            other.link_left = None; // 断开该链接
        }
        if other.link_right == Some(idx) { // 若其他大区右链接指向当前大区
            other.link_right = None; // 断开该链接
        }
        if other.link_up == Some(idx) { // 若其他大区上链接指向当前大区
            other.link_up = None; // 断开该链接
        }
        if other.link_down == Some(idx) { // 若其他大区下链接指向当前大区
            other.link_down = None; // 断开该链接
        }
    }
}

/// 收集指定大区所有合法且去重后的已链接邻居大区索引列表。
pub fn linked_neighbor_indices(regions: &[Region], cur: usize) -> Vec<usize> {
    let Some(reg) = regions.get(cur) else { // 校验当前大区索引合法性
        return Vec::new(); // 越界时返回空列表
    };
    let mut out = Vec::new(); // 初始化输出邻居索引数组
    let mut seen = HashSet::new(); // 用于对重复邻居索引去重
    for opt in [reg.link_left, reg.link_right, reg.link_up, reg.link_down] { // 依次检查四个方向链接
        if let Some(j) = opt { // 若存在链接目标索引 j
            if j < regions.len() && seen.insert(j) { // 确认未越界且尚未加入结果集
                out.push(j); // 将有效邻居索引加入列表
            }
        }
    }
    out // 返回去重后的邻居列表
}

/// 单步网格导航操作的结果枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)] // 派生调试、复制与相等比较能力
pub enum StepOutcome {
    Moved { region_idx: usize, cell_index: usize, switched_region: bool }, // 成功移动到目标大区的目标格子（标记是否跨区）
    BlockedAtEdge, // 跨区域开启但当前越界方向无可用链接，光标停留在边缘不动
    Empty, // 当前大区不存在或不包含任何有效格子
}

/// 纯函数网格步进导航引擎：计算在 `(dcol, drow)` 增量移动后的目标大区与目标格子索引。
pub fn step_navigation(
    regions: &[Region], // 当前界面的全部大区切片
    cur: usize, // 当前所在大区索引
    cell_index: usize, // 当前选中的行优先格子索引
    cross_region: bool, // 是否启用跨区域跳转模式
    dcol: isize, // 水平列步进增量（-1 左移，+1 右移，0 不变）
    drow: isize, // 垂直行步进增量（-1 上移，+1 下移，0 不变）
) -> StepOutcome {
    let Some(reg) = regions.get(cur) else { // 获取当前大区引用
        return StepOutcome::Empty; // 索引越界直接返回 Empty
    };
    let res = compute_region(reg); // 计算当前大区的网格行列与格子列表
    if res.points.is_empty() { // 防御性校验格子总数非空
        return StepOutcome::Empty; // 无格子可移动返回 Empty
    }
    let cols = res.cols; // 当前大区列数
    let rows = res.rows; // 当前大区行数
    let idx = cell_index % res.points.len(); // 对当前索引取模防止外部传入越界值
    let row = idx / cols; // 反推当前所在行号（0-based）
    let col = idx % cols; // 反推当前所在列号（0-based）

    let ncol = col as isize + dcol; // 计算移动后的候选列号（可能为负或超出 cols）
    let nrow = row as isize + drow; // 计算移动后的候选行号（可能为负或超出 rows）

    let edge_dir = if dcol != 0 && (ncol < 0 || ncol >= cols as isize) { // 检测是否发生水平越界
        Some(if ncol >= cols as isize { // 超过最右列表示向右越界
            Direction::Right // 越界方向：右
        } else {
            Direction::Left // 小于 0 表示向左越界
        })
    } else if drow != 0 && (nrow < 0 || nrow >= rows as isize) { // 检测是否发生垂直越界
        Some(if nrow >= rows as isize { // 超过最底行表示向下越界
            Direction::Down // 越界方向：下
        } else {
            Direction::Up // 小于 0 表示向上越界
        })
    } else {
        None // 未越界，仍在当前大区内部移动
    };

    if let Some(dir) = edge_dir { // 若本次移动触碰并越过了当前大区边缘
        if cross_region { // 开启跨区域模式时：尝试寻找该方向上最近的已链接邻居
            let mut cands: Vec<(f64, usize)> = Vec::new(); // 候选列表：(中心欧氏距离平方, 邻居大区索引)
            let (ax, ay) = reg.center(); // 获取当前大区中心坐标
            for j in linked_neighbor_indices(regions, cur) { // 遍历当前大区的全部有效链接邻居
                if direction_by_centers(reg, &regions[j]) == dir { // 筛选出几何方位与越界方向一致的邻居
                    let (bx, by) = regions[j].center(); // 获取候选邻居中心坐标
                    let dist = (bx - ax).powi(2) + (by - ay).powi(2); // 计算中心距离平方（无需开方即可比较远近）
                    cands.push((dist, j)); // 加入候选集合
                }
            }
            if !cands.is_empty() { // 若该方向存在至少一个可跳转的链接大区
                cands.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1))); // 按距离从近到远排序，距离相等按索引升序
                let target_idx = cands[0].1; // 选定最近的邻居大区作为跳转目标
                let tres = compute_region(&regions[target_idx]); // 计算目标大区的网格行列信息
                if tres.points.is_empty() { // 防御性处理空目标大区
                    return StepOutcome::Moved { // 切换至目标大区的第 0 格
                        region_idx: target_idx, // 目标大区索引
                        cell_index: 0, // 默认首格
                        switched_region: true, // 标记发生了跨区切换
                    };
                }
                let tcols = tres.cols; // 目标大区列数
                let trows = tres.rows; // 目标大区行数
                let new_cell = match dir.opposite_place() { // 根据进入边缘对齐原行号或列号计算目标格子索引
                    "left" => { // 从左侧进入：保持相近行号并落于第 0 列
                        let r = row.min(trows - 1); // 行号不超过目标大区最大行
                        r * tcols // 计算对应行首格索引
                    }
                    "right" => { // 从右侧进入：保持相近行号并落于最后一列
                        let r = row.min(trows - 1); // 行号不超过目标大区最大行
                        r * tcols + (tcols - 1) // 计算对应行末格索引
                    }
                    "top" => { // 从顶边进入：保持相近列号并落于第 0 行
                        let c = col.min(tcols - 1); // 列号不超过目标大区最大列
                        c // 第 0 行索引即列号本身
                    }
                    "bottom" => { // 从底边进入：保持相近列号并落于最后一行
                        let c = col.min(tcols - 1); // 列号不超过目标大区最大列
                        (trows - 1) * tcols + c // 计算最底行对应列的索引
                    }
                    _ => 0, // 兜底返回首格
                };
                return StepOutcome::Moved { // 返回跨区跳转成功结果
                    region_idx: target_idx, // 新大区索引
                    cell_index: new_cell, // 新大区内的落点格子索引
                    switched_region: true, // 标记本次移动切换了大区
                };
            }
            return StepOutcome::BlockedAtEdge; // 跨区开启但该方向无邻居链接时停留在边缘
        } else { // 未开启跨区域模式：在当前大区内部按环绕（wrap-around）规则回卷
            let wrapped_col = ncol.rem_euclid(cols as isize) as usize; // 使用欧几里得取模实现负数安全列环绕
            let wrapped_row = nrow.rem_euclid(rows as isize) as usize; // 使用欧几里得取模实现负数安全行环绕
            return StepOutcome::Moved { // 返回区内环绕移动结果
                region_idx: cur, // 大区索引不变
                cell_index: wrapped_row * cols + wrapped_col, // 计算环绕后的行优先格子索引
                switched_region: false, // 未切换大区
            };
        }
    }

    StepOutcome::Moved { // 普通区内移动（未越界）
        region_idx: cur, // 保持在当前大区
        cell_index: (nrow as usize) * cols + (ncol as usize), // 计算目标格子行优先索引
        switched_region: false, // 未切换大区
    }
}
