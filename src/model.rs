//! 核心数据模型与网格导航算法模块：定义分辨率预设、特征点、大区、界面布局及跨区步进引擎。

use crate::keys::{default_hotkeys, norm_keysym, normalize_loaded_hotkeys};
use crate::trajectory::MouseMotionConfig;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// 常用游戏屏幕分辨率预设：`(显示名称, 宽, 高)`，自定义项宽高为 `(0, 0)`。
pub const RES_PRESETS: &[(&str, u32, u32)] = &[
    ("640p (1024×640)", 1024, 640),
    ("720p (1280×720)", 1280, 720),
    ("768p (1366×768)", 1366, 768),
    ("900p (1600×900)", 1600, 900),
    ("1K / 1080p (1920×1080)", 1920, 1080),
    ("2K / 1440p (2560×1440)", 2560, 1440),
    ("4K / 2160p (3840×2160)", 3840, 2160),
    ("超宽 1080 (2560×1080)", 2560, 1080),
    ("超宽 2K (3440×1440)", 3440, 1440),
    ("自定义", 0, 0),
];

/// 根据宽高查找匹配的预设分辨率名称；无匹配时返回 `"自定义"`。
pub fn preset_name_for(width: u32, height: u32) -> &'static str {
    for &(preset_name, preset_width, preset_height) in RES_PRESETS {
        if preset_width == width && preset_height == height && preset_width > 0 {
            return preset_name;
        }
    }
    "自定义"
}

/// 四个正交导航方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// 返回跨区进入目标大区时应落点在对面哪一侧边缘（如向右跨出则进入目标区左侧）。
    pub fn opposite_place(self) -> &'static str {
        match self {
            Direction::Left => "right",
            Direction::Right => "left",
            Direction::Up => "bottom",
            Direction::Down => "top",
        }
    }

    /// 返回该方向对应的中文单字标签。
    pub fn zh_label(self) -> &'static str {
        match self {
            Direction::Left => "左",
            Direction::Right => "右",
            Direction::Up => "上",
            Direction::Down => "下",
        }
    }
}

/// 界面自动识别用的屏幕像素特征点：记录参考截图坐标、目标 RGB 及单通道颜色容差。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeaturePoint {
    pub x: f64,
    pub y: f64,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    #[serde(default = "default_tol")]
    pub tol: u8,
}

fn default_tol() -> u8 {
    15
}

impl FeaturePoint {
    /// 将特征点坐标四舍五入保留两位小数。
    pub fn normalized(mut self) -> Self {
        self.x = round2(self.x);
        self.y = round2(self.y);
        self
    }

    /// 判断采样 RGB 是否在各通道容差范围内。
    pub fn matches_rgb(&self, rgb: (u8, u8, u8)) -> bool {
        let tolerance = self.tol as i32;
        (rgb.0 as i32 - self.r as i32).abs() <= tolerance
            && (rgb.1 as i32 - self.g as i32).abs() <= tolerance
            && (rgb.2 as i32 - self.b as i32).abs() <= tolerance
    }
}

/// 背包界面中的单个网格大区（如主背包区、装备栏、仓库页）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Region {
    #[serde(default = "default_region_name")]
    pub name: String,
    #[serde(default = "default_rx1")]
    pub rx1: f64,
    #[serde(default = "default_ry1")]
    pub ry1: f64,
    #[serde(default = "default_rx2")]
    pub rx2: f64,
    #[serde(default = "default_ry2")]
    pub ry2: f64,
    #[serde(default = "default_cols")]
    pub cols: usize,
    #[serde(default = "default_rows")]
    pub rows: usize,
    #[serde(default)]
    pub cell_w: String,
    #[serde(default)]
    pub cell_h: String,
    #[serde(default = "default_origin")]
    pub origin: String,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub link_left: Option<usize>,
    #[serde(default)]
    pub link_right: Option<usize>,
    #[serde(default)]
    pub link_up: Option<usize>,
    #[serde(default)]
    pub link_down: Option<usize>,
}

fn default_region_name() -> String {
    "区域1".to_string()
}
fn default_rx1() -> f64 {
    40.0
}
fn default_ry1() -> f64 {
    40.0
}
fn default_rx2() -> f64 {
    440.0
}
fn default_ry2() -> f64 {
    280.0
}
fn default_cols() -> usize {
    10
}
fn default_rows() -> usize {
    5
}
fn default_origin() -> String {
    "center".to_string()
}

impl Default for Region {
    fn default() -> Self {
        Self {
            name: default_region_name(),
            rx1: default_rx1(),
            ry1: default_ry1(),
            rx2: default_rx2(),
            ry2: default_ry2(),
            cols: default_cols(),
            rows: default_rows(),
            cell_w: "40".to_string(),
            cell_h: "48".to_string(),
            origin: default_origin(),
            locked: false,
            link_left: None,
            link_right: None,
            link_up: None,
            link_down: None,
        }
    }
}

impl Region {
    pub fn rect(&self) -> (f64, f64, f64, f64) {
        (self.rx1, self.ry1, self.rx2, self.ry2)
    }

    pub fn set_rect(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.rx1 = x1;
        self.ry1 = y1;
        self.rx2 = x2;
        self.ry2 = y2;
    }

    pub fn center(&self) -> (f64, f64) {
        ((self.rx1 + self.rx2) / 2.0, (self.ry1 + self.ry2) / 2.0)
    }

    pub fn has_any_link(&self) -> bool {
        self.link_left.is_some()
            || self.link_right.is_some()
            || self.link_up.is_some()
            || self.link_down.is_some()
    }

    /// 返回 `(cols, rows, cell_w, cell_h)`，未填写自定义格子尺寸时按外框均分。
    pub fn cell_metrics(&self) -> (usize, usize, f64, f64) {
        let cols = self.cols.max(1);
        let rows = self.rows.max(1);
        let region_width = self.rx2 - self.rx1;
        let region_height = self.ry2 - self.ry1;
        let cell_width = parse_pos_float(&self.cell_w).unwrap_or(region_width / cols as f64);
        let cell_height = parse_pos_float(&self.cell_h).unwrap_or(region_height / rows as f64);
        (cols, rows, cell_width, cell_height)
    }

    pub fn cell_count(&self) -> usize {
        self.cols.max(1) * self.rows.max(1)
    }

    /// 以 O(1) 计算行优先索引 `cell_index` 对应格子的图像坐标（超界时自动取模）。
    pub fn cell_point(&self, cell_index: usize) -> [f64; 2] {
        let (cols, rows, cell_width, cell_height) = self.cell_metrics();
        let wrapped_index = cell_index % (cols * rows);
        let row = wrapped_index / cols;
        let col = wrapped_index % cols;
        let (point_x, point_y) = if self.origin == "topleft" {
            (
                self.rx1 + col as f64 * cell_width,
                self.ry1 + row as f64 * cell_height,
            )
        } else {
            (
                self.rx1 + col as f64 * cell_width + cell_width / 2.0,
                self.ry1 + row as f64 * cell_height + cell_height / 2.0,
            )
        };
        [round2(point_x), round2(point_y)]
    }

    /// 根据当前外框与行列数自动重算并回填 `cell_w` / `cell_h`。
    pub fn auto_fill_cell_size(&mut self) {
        let cols = self.cols.max(1) as f64;
        let rows = self.rows.max(1) as f64;
        let region_width = self.rx2 - self.rx1;
        let region_height = self.ry2 - self.ry1;
        self.cell_w = fmt_cell_num(region_width / cols);
        self.cell_h = fmt_cell_num(region_height / rows);
    }

    /// 规范化矩形边界：修正反向拖拽、保证最小 8px 宽高并在已知截图尺寸时裁剪到图像内。
    pub fn normalize_rect(&mut self, image_size: Option<(u32, u32)>) {
        if self.rx2 < self.rx1 {
            std::mem::swap(&mut self.rx1, &mut self.rx2);
        }
        if self.ry2 < self.ry1 {
            std::mem::swap(&mut self.ry1, &mut self.ry2);
        }
        if self.rx2 - self.rx1 < 8.0 {
            self.rx2 = self.rx1 + 8.0;
        }
        if self.ry2 - self.ry1 < 8.0 {
            self.ry2 = self.ry1 + 8.0;
        }
        if let Some((image_width, image_height)) = image_size {
            let max_width = image_width as f64;
            let max_height = image_height as f64;
            self.rx1 = self.rx1.clamp(0.0, (max_width - 8.0).max(0.0));
            self.ry1 = self.ry1.clamp(0.0, (max_height - 8.0).max(0.0));
            self.rx2 = self.rx2.clamp(self.rx1 + 8.0, max_width.max(self.rx1 + 8.0));
            self.ry2 = self.ry2.clamp(self.ry1 + 8.0, max_height.max(self.ry1 + 8.0));
        }
    }
}

/// 单个背包界面/层级配置，包含目标分辨率、多个大区及自动识别特征点。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    #[serde(default = "default_layout_name")]
    pub name: String,
    #[serde(default)]
    pub switch_key: String,
    #[serde(default = "default_res_w")]
    pub res_w: String,
    #[serde(default = "default_res_h")]
    pub res_h: String,
    #[serde(default = "default_regions")]
    pub regions: Vec<Region>,
    #[serde(default)]
    pub feature_points: Vec<FeaturePoint>,
}

fn default_layout_name() -> String {
    "背包".to_string()
}
fn default_res_w() -> String {
    "1920".to_string()
}
fn default_res_h() -> String {
    "1080".to_string()
}
fn default_regions() -> Vec<Region> {
    vec![Region::default()]
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            name: default_layout_name(),
            switch_key: String::new(),
            res_w: default_res_w(),
            res_h: default_res_h(),
            regions: default_regions(),
            feature_points: Vec::new(),
        }
    }
}

impl Layout {
    /// 解析目标运行分辨率 `(width, height)`，无效输入回退为 `1920×1080`。
    pub fn target_resolution(&self) -> (u32, u32) {
        let width = self
            .res_w
            .trim()
            .parse::<f64>()
            .ok()
            .map(|parsed| parsed as i64)
            .unwrap_or(1920)
            .max(1) as u32;
        let height = self
            .res_h
            .trim()
            .parse::<f64>()
            .ok()
            .map(|parsed| parsed as i64)
            .unwrap_or(1080)
            .max(1) as u32;
        (width, height)
    }

    /// 将参考截图坐标按目标分辨率比例缩放到屏幕浮点坐标（无截图时按 1:1 映射）。
    pub fn scale_to_screen(
        &self,
        image_x: f64,
        image_y: f64,
        image_size: Option<(u32, u32)>,
    ) -> (f64, f64) {
        let (target_width, target_height) = self.target_resolution();
        let (source_width, source_height) = image_size.unwrap_or((target_width, target_height));
        let screen_x = if source_width > 0 {
            image_x * (target_width as f64 / source_width as f64)
        } else {
            image_x
        };
        let screen_y = if source_height > 0 {
            image_y * (target_height as f64 / source_height as f64)
        } else {
            image_y
        };
        (screen_x, screen_y)
    }

    /// 将参考截图坐标映射并四舍五入为屏幕整数像素坐标。
    pub fn image_to_screen(
        &self,
        image_x: f64,
        image_y: f64,
        image_size: Option<(u32, u32)>,
    ) -> (i32, i32) {
        let (screen_x, screen_y) = self.scale_to_screen(image_x, image_y, image_size);
        (screen_x.round() as i32, screen_y.round() as i32)
    }

    /// 规范化界面：标准化切换键、确保至少存在一个大区、修复越界链接并圆整特征点坐标。
    pub fn normalized(mut self) -> Self {
        self.switch_key = norm_keysym(&self.switch_key);
        if self.regions.is_empty() {
            self.regions.push(Region::default());
        }
        fix_region_links(&mut self.regions, None);
        self.feature_points = self
            .feature_points
            .into_iter()
            .map(|feature_point| feature_point.normalized())
            .collect();
        self
    }
}

/// 单个游戏配置文件（`configs/<name>.json`）的顶层持久化结构。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileConfig {
    #[serde(default = "default_layouts")]
    pub layouts: Vec<Layout>,
    #[serde(default = "default_hotkeys")]
    pub hotkeys: BTreeMap<String, String>,
    #[serde(default)]
    pub cross_region: bool,
    #[serde(default)]
    pub mouse_motion: MouseMotionConfig,
}

fn default_layouts() -> Vec<Layout> {
    vec![Layout::default()]
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self {
            layouts: default_layouts(),
            hotkeys: default_hotkeys(),
            cross_region: false,
            mouse_motion: MouseMotionConfig::default(),
        }
    }
}

impl ProfileConfig {
    /// 规范化整份配置档案：保底至少一个界面、迁移热键、清洗轨迹参数，并在存在区域链接时自动启用跨区移动。
    pub fn normalized(mut self) -> Self {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        self.layouts = self
            .layouts
            .into_iter()
            .map(|layout| layout.normalized())
            .collect();
        self.hotkeys = normalize_loaded_hotkeys(Some(&self.hotkeys));
        self.mouse_motion = self.mouse_motion.sanitized();
        // Auto-enable cross_region if any layout already defines region links so links work out of the box.
        if !self.cross_region {
            let any_link = self
                .layouts
                .iter()
                .any(|layout| layout.regions.iter().any(|region| region.has_any_link()));
            if any_link {
                self.cross_region = true;
            }
        }
        self
    }
}

/// 大区网格计算结果：包含几何参数及按行优先展开的全部格子坐标。
#[derive(Debug, Clone)]
pub struct GridResult {
    pub name: String,
    pub region: [f64; 4],
    pub cols: usize,
    pub rows: usize,
    pub cell_w: f64,
    pub cell_h: f64,
    pub step_x: f64,
    pub step_y: f64,
    pub origin: String,
    pub points: Vec<[f64; 2]>,
}

pub fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// 将格子宽高格式化为最多 3 位小数且去除尾随零的紧凑字符串。
pub fn fmt_cell_num(value: f64) -> String {
    let formatted = format!("{:.3}", value);
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 解析有限的正浮点数（`> 0.0`），空白或非法值返回 `None`。
pub fn parse_pos_float(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// 根据大区定义计算完整的网格格子坐标列表与几何参数。
pub fn compute_region(region: &Region) -> GridResult {
    let (cols, rows, cell_width, cell_height) = region.cell_metrics();

    let mut points = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let (point_x, point_y) = if region.origin == "topleft" {
                (
                    region.rx1 + col as f64 * cell_width,
                    region.ry1 + row as f64 * cell_height,
                )
            } else {
                (
                    region.rx1 + col as f64 * cell_width + cell_width / 2.0,
                    region.ry1 + row as f64 * cell_height + cell_height / 2.0,
                )
            };
            points.push([round2(point_x), round2(point_y)]);
        }
    }
    GridResult {
        name: region.name.clone(),
        region: [
            round2(region.rx1),
            round2(region.ry1),
            round2(region.rx2),
            round2(region.ry2),
        ],
        cols,
        rows,
        cell_w: round3(cell_width),
        cell_h: round3(cell_height),
        step_x: round3(cell_width),
        step_y: round3(cell_height),
        origin: region.origin.clone(),
        points,
    }
}

/// 删除大区或加载校验时批量修正所有大区的邻居索引（删除项清空，后续索引前移，越界项清空）。
pub fn fix_region_links(regions: &mut [Region], deleted_region_index: Option<usize>) {
    let region_count = regions.len();
    for region in regions.iter_mut() {
        for link_slot in [
            &mut region.link_left,
            &mut region.link_right,
            &mut region.link_up,
            &mut region.link_down,
        ] {
            if let Some(mut target_index) = *link_slot {
                if let Some(deleted_index) = deleted_region_index {
                    if target_index == deleted_index {
                        *link_slot = None;
                        continue;
                    }
                    if target_index > deleted_index {
                        target_index -= 1;
                        *link_slot = Some(target_index);
                    }
                }
                if target_index >= region_count {
                    *link_slot = None;
                }
            }
        }
    }
}

/// 根据两个大区几何中心的相对向量，判定 `target_region` 位于 `source_region` 的主方向。
pub fn direction_by_centers(source_region: &Region, target_region: &Region) -> Direction {
    let (source_x, source_y) = source_region.center();
    let (target_x, target_y) = target_region.center();
    let delta_x = target_x - source_x;
    let delta_y = target_y - source_y;
    if delta_x.abs() >= delta_y.abs() {
        if delta_x >= 0.0 {
            Direction::Right
        } else {
            Direction::Left
        }
    } else if delta_y >= 0.0 {
        Direction::Down
    } else {
        Direction::Up
    }
}

/// 按几何方位在 `source_region_index` 与 `target_region_index` 间建立双向链接，返回方向及被覆盖的旧目标索引。
pub fn link_regions_auto(
    regions: &mut [Region],
    source_region_index: usize,
    target_region_index: usize,
) -> Option<(Direction, Option<usize>)> {
    if source_region_index == target_region_index
        || source_region_index >= regions.len()
        || target_region_index >= regions.len()
    {
        return None;
    }
    let direction = direction_by_centers(
        &regions[source_region_index],
        &regions[target_region_index],
    );
    let previous_target = match direction {
        Direction::Right => {
            let previous = regions[source_region_index].link_right;
            regions[source_region_index].link_right = Some(target_region_index);
            regions[target_region_index].link_left = Some(source_region_index);
            previous
        }
        Direction::Left => {
            let previous = regions[source_region_index].link_left;
            regions[source_region_index].link_left = Some(target_region_index);
            regions[target_region_index].link_right = Some(source_region_index);
            previous
        }
        Direction::Down => {
            let previous = regions[source_region_index].link_down;
            regions[source_region_index].link_down = Some(target_region_index);
            regions[target_region_index].link_up = Some(source_region_index);
            previous
        }
        Direction::Up => {
            let previous = regions[source_region_index].link_up;
            regions[source_region_index].link_up = Some(target_region_index);
            regions[target_region_index].link_down = Some(source_region_index);
            previous
        }
    };
    Some((direction, previous_target))
}

/// 清除指定大区的所有出向链接及所有其他大区指向它的入向链接。
pub fn clear_region_links(regions: &mut [Region], region_index: usize) {
    if region_index >= regions.len() {
        return;
    }
    regions[region_index].link_left = None;
    regions[region_index].link_right = None;
    regions[region_index].link_up = None;
    regions[region_index].link_down = None;
    for (other_index, other_region) in regions.iter_mut().enumerate() {
        if other_index == region_index {
            continue;
        }
        if other_region.link_left == Some(region_index) {
            other_region.link_left = None;
        }
        if other_region.link_right == Some(region_index) {
            other_region.link_right = None;
        }
        if other_region.link_up == Some(region_index) {
            other_region.link_up = None;
        }
        if other_region.link_down == Some(region_index) {
            other_region.link_down = None;
        }
    }
}

/// 收集指定大区所有合法且去重后的已链接邻居大区索引。
pub fn linked_neighbor_indices(regions: &[Region], current_region_index: usize) -> Vec<usize> {
    let Some(current_region) = regions.get(current_region_index) else {
        return Vec::new();
    };
    let mut neighbor_indices = Vec::new();
    let mut visited = HashSet::new();
    for neighbor_index in [
        current_region.link_left,
        current_region.link_right,
        current_region.link_up,
        current_region.link_down,
    ]
    .into_iter()
    .flatten()
    {
        if neighbor_index < regions.len() && visited.insert(neighbor_index) {
            neighbor_indices.push(neighbor_index);
        }
    }
    neighbor_indices
}

/// 单步网格导航操作的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    Moved {
        region_idx: usize,
        cell_index: usize,
        switched_region: bool,
    },
    BlockedAtEdge,
    Empty,
}

/// 纯函数网格步进导航引擎：计算在 `(delta_col, delta_row)` 增量移动后的目标大区与格子索引。
pub fn step_navigation(
    regions: &[Region],
    current_region_index: usize,
    cell_index: usize,
    cross_region: bool,
    delta_col: isize,
    delta_row: isize,
) -> StepOutcome {
    let Some(current_region) = regions.get(current_region_index) else {
        return StepOutcome::Empty;
    };
    let cols = current_region.cols.max(1);
    let rows = current_region.rows.max(1);
    let wrapped_cell_index = cell_index % (cols * rows);
    let row = wrapped_cell_index / cols;
    let col = wrapped_cell_index % cols;

    let next_col = col as isize + delta_col;
    let next_row = row as isize + delta_row;

    let edge_direction = if delta_col != 0 && (next_col < 0 || next_col >= cols as isize) {
        Some(if next_col >= cols as isize {
            Direction::Right
        } else {
            Direction::Left
        })
    } else if delta_row != 0 && (next_row < 0 || next_row >= rows as isize) {
        Some(if next_row >= rows as isize {
            Direction::Down
        } else {
            Direction::Up
        })
    } else {
        None
    };

    if let Some(direction) = edge_direction {
        if cross_region {
            let mut candidates: Vec<(f64, usize)> = Vec::new();
            let (origin_x, origin_y) = current_region.center();
            for neighbor_index in linked_neighbor_indices(regions, current_region_index) {
                if direction_by_centers(current_region, &regions[neighbor_index]) == direction {
                    let (neighbor_x, neighbor_y) = regions[neighbor_index].center();
                    let squared_distance =
                        (neighbor_x - origin_x).powi(2) + (neighbor_y - origin_y).powi(2);
                    candidates.push((squared_distance, neighbor_index));
                }
            }
            if !candidates.is_empty() {
                // Pick nearest candidate in the exit direction; break ties by lowest region index.
                candidates.sort_by(|left, right| {
                    left.0.total_cmp(&right.0).then_with(|| left.1.cmp(&right.1))
                });
                let target_region_index = candidates[0].1;
                let target_cols = regions[target_region_index].cols.max(1);
                let target_rows = regions[target_region_index].rows.max(1);
                let target_cell_index = match direction.opposite_place() {
                    "left" => {
                        let clamped_row = row.min(target_rows - 1);
                        clamped_row * target_cols
                    }
                    "right" => {
                        let clamped_row = row.min(target_rows - 1);
                        clamped_row * target_cols + (target_cols - 1)
                    }
                    "top" => col.min(target_cols - 1),
                    "bottom" => {
                        let clamped_col = col.min(target_cols - 1);
                        (target_rows - 1) * target_cols + clamped_col
                    }
                    _ => 0,
                };
                return StepOutcome::Moved {
                    region_idx: target_region_index,
                    cell_index: target_cell_index,
                    switched_region: true,
                };
            }
            return StepOutcome::BlockedAtEdge;
        } else {
            // Euclidean modulo keeps negative offsets wrapping cleanly to the opposite edge.
            let wrapped_col = next_col.rem_euclid(cols as isize) as usize;
            let wrapped_row = next_row.rem_euclid(rows as isize) as usize;
            return StepOutcome::Moved {
                region_idx: current_region_index,
                cell_index: wrapped_row * cols + wrapped_col,
                switched_region: false,
            };
        }
    }

    StepOutcome::Moved {
        region_idx: current_region_index,
        cell_index: (next_row as usize) * cols + (next_col as usize),
        switched_region: false,
    }
}
