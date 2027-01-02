//! 核心数据模型与网格导航算法模块：定义分辨率预设、特征点、大区、界面布局及跨区步进引擎。

use crate::keys::{default_hotkeys, norm_keysym, normalize_loaded_hotkeys};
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
pub fn preset_name_for(w: u32, h: u32) -> &'static str {
    for &(name, pw, ph) in RES_PRESETS {
        if pw == w && ph == h && pw > 0 {
            return name;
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
        let tol = self.tol as i32;
        (rgb.0 as i32 - self.r as i32).abs() <= tol
            && (rgb.1 as i32 - self.g as i32).abs() <= tol
            && (rgb.2 as i32 - self.b as i32).abs() <= tol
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
        let box_w = self.rx2 - self.rx1;
        let box_h = self.ry2 - self.ry1;
        let cw = parse_pos_float(&self.cell_w).unwrap_or_else(|| box_w / cols as f64);
        let ch = parse_pos_float(&self.cell_h).unwrap_or_else(|| box_h / rows as f64);
        (cols, rows, cw, ch)
    }

    pub fn cell_count(&self) -> usize {
        self.cols.max(1) * self.rows.max(1)
    }

    /// 以 O(1) 计算行优先索引 `idx` 对应格子的图像坐标（超界时自动取模）。
    pub fn cell_point(&self, idx: usize) -> [f64; 2] {
        let (cols, rows, cw, ch) = self.cell_metrics();
        let wrapped = idx % (cols * rows);
        let r = wrapped / cols;
        let c = wrapped % cols;
        let (x, y) = if self.origin == "topleft" {
            (self.rx1 + c as f64 * cw, self.ry1 + r as f64 * ch)
        } else {
            (
                self.rx1 + c as f64 * cw + cw / 2.0,
                self.ry1 + r as f64 * ch + ch / 2.0,
            )
        };
        [round2(x), round2(y)]
    }

    /// 根据当前外框与行列数自动重算并回填 `cell_w` / `cell_h`。
    pub fn auto_fill_cell_size(&mut self) {
        let cols = self.cols.max(1) as f64;
        let rows = self.rows.max(1) as f64;
        let box_w = self.rx2 - self.rx1;
        let box_h = self.ry2 - self.ry1;
        self.cell_w = fmt_cell_num(box_w / cols);
        self.cell_h = fmt_cell_num(box_h / rows);
    }

    /// 规范化矩形边界：修正反向拖拽、保证最小 8px 宽高并在已知截图尺寸时裁剪到图像内。
    pub fn normalize_rect(&mut self, img_size: Option<(u32, u32)>) {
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
        if let Some((w, h)) = img_size {
            let wf = w as f64;
            let hf = h as f64;
            self.rx1 = self.rx1.clamp(0.0, (wf - 8.0).max(0.0));
            self.ry1 = self.ry1.clamp(0.0, (hf - 8.0).max(0.0));
            self.rx2 = self.rx2.clamp(self.rx1 + 8.0, wf.max(self.rx1 + 8.0));
            self.ry2 = self.ry2.clamp(self.ry1 + 8.0, hf.max(self.ry1 + 8.0));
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
        let w = self
            .res_w
            .trim()
            .parse::<f64>()
            .ok()
            .map(|v| v as i64)
            .unwrap_or(1920)
            .max(1) as u32;
        let h = self
            .res_h
            .trim()
            .parse::<f64>()
            .ok()
            .map(|v| v as i64)
            .unwrap_or(1080)
            .max(1) as u32;
        (w, h)
    }

    /// 将参考截图坐标按目标分辨率比例缩放到屏幕浮点坐标（无截图时按 1:1 映射）。
    pub fn scale_to_screen(&self, x: f64, y: f64, img_size: Option<(u32, u32)>) -> (f64, f64) {
        let (tw, th) = self.target_resolution();
        let (sw, sh) = img_size.unwrap_or((tw, th));
        let sx = if sw > 0 { x * (tw as f64 / sw as f64) } else { x };
        let sy = if sh > 0 { y * (th as f64 / sh as f64) } else { y };
        (sx, sy)
    }

    /// 将参考截图坐标映射并四舍五入为屏幕整数像素坐标。
    pub fn image_to_screen(&self, x: f64, y: f64, img_size: Option<(u32, u32)>) -> (i32, i32) {
        let (sx, sy) = self.scale_to_screen(x, y, img_size);
        (sx.round() as i32, sy.round() as i32)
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
            .map(|fp| fp.normalized())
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
        }
    }
}

impl ProfileConfig {
    /// 规范化整份配置档案：保底至少一个界面、迁移热键，并在存在区域链接时自动启用跨区移动。
    pub fn normalized(mut self) -> Self {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        self.layouts = self.layouts.into_iter().map(|l| l.normalized()).collect();
        self.hotkeys = normalize_loaded_hotkeys(Some(&self.hotkeys));
        // Auto-enable cross_region if any layout already defines region links so links work out of the box.
        if !self.cross_region {
            let any_link = self
                .layouts
                .iter()
                .any(|l| l.regions.iter().any(|r| r.has_any_link()));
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

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// 将格子宽高格式化为最多 3 位小数且去除尾随零的紧凑字符串。
pub fn fmt_cell_num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 解析有限的正浮点数（`> 0.0`），空白或非法值返回 `None`。
pub fn parse_pos_float(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// 根据大区定义计算完整的网格格子坐标列表与几何参数。
pub fn compute_region(reg: &Region) -> GridResult {
    let (cols, rows, cw, ch) = reg.cell_metrics();

    let mut points = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let (x, y) = if reg.origin == "topleft" {
                (reg.rx1 + c as f64 * cw, reg.ry1 + r as f64 * ch)
            } else {
                (
                    reg.rx1 + c as f64 * cw + cw / 2.0,
                    reg.ry1 + r as f64 * ch + ch / 2.0,
                )
            };
            points.push([round2(x), round2(y)]);
        }
    }
    GridResult {
        name: reg.name.clone(),
        region: [
            round2(reg.rx1),
            round2(reg.ry1),
            round2(reg.rx2),
            round2(reg.ry2),
        ],
        cols,
        rows,
        cell_w: round3(cw),
        cell_h: round3(ch),
        step_x: round3(cw),
        step_y: round3(ch),
        origin: reg.origin.clone(),
        points,
    }
}

/// 删除大区或加载校验时批量修正所有大区的邻居索引（删除项清空，后续索引前移，越界项清空）。
pub fn fix_region_links(regions: &mut [Region], deleted_idx: Option<usize>) {
    let n = regions.len();
    for r in regions.iter_mut() {
        for slot in [
            &mut r.link_left,
            &mut r.link_right,
            &mut r.link_up,
            &mut r.link_down,
        ] {
            if let Some(mut v) = *slot {
                if let Some(del) = deleted_idx {
                    if v == del {
                        *slot = None;
                        continue;
                    }
                    if v > del {
                        v -= 1;
                        *slot = Some(v);
                    }
                }
                if v >= n {
                    *slot = None;
                }
            }
        }
    }
}

/// 根据两个大区几何中心的相对向量，判定大区 `b` 位于大区 `a` 的主方向。
pub fn direction_by_centers(a: &Region, b: &Region) -> Direction {
    let (ax, ay) = a.center();
    let (bx, by) = b.center();
    let dx = bx - ax;
    let dy = by - ay;
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            Direction::Right
        } else {
            Direction::Left
        }
    } else if dy >= 0.0 {
        Direction::Down
    } else {
        Direction::Up
    }
}

/// 按几何方位在 `src_idx` 与 `dst_idx` 间建立双向链接，返回方向及被覆盖的旧目标索引。
pub fn link_regions_auto(
    regions: &mut [Region],
    src_idx: usize,
    dst_idx: usize,
) -> Option<(Direction, Option<usize>)> {
    if src_idx == dst_idx || src_idx >= regions.len() || dst_idx >= regions.len() {
        return None;
    }
    let dir = direction_by_centers(&regions[src_idx], &regions[dst_idx]);
    let old = match dir {
        Direction::Right => {
            let o = regions[src_idx].link_right;
            regions[src_idx].link_right = Some(dst_idx);
            regions[dst_idx].link_left = Some(src_idx);
            o
        }
        Direction::Left => {
            let o = regions[src_idx].link_left;
            regions[src_idx].link_left = Some(dst_idx);
            regions[dst_idx].link_right = Some(src_idx);
            o
        }
        Direction::Down => {
            let o = regions[src_idx].link_down;
            regions[src_idx].link_down = Some(dst_idx);
            regions[dst_idx].link_up = Some(src_idx);
            o
        }
        Direction::Up => {
            let o = regions[src_idx].link_up;
            regions[src_idx].link_up = Some(dst_idx);
            regions[dst_idx].link_down = Some(src_idx);
            o
        }
    };
    Some((dir, old))
}

/// 清除指定大区的所有出向链接及所有其他大区指向它的入向链接。
pub fn clear_region_links(regions: &mut [Region], idx: usize) {
    if idx >= regions.len() {
        return;
    }
    regions[idx].link_left = None;
    regions[idx].link_right = None;
    regions[idx].link_up = None;
    regions[idx].link_down = None;
    for (i, other) in regions.iter_mut().enumerate() {
        if i == idx {
            continue;
        }
        if other.link_left == Some(idx) {
            other.link_left = None;
        }
        if other.link_right == Some(idx) {
            other.link_right = None;
        }
        if other.link_up == Some(idx) {
            other.link_up = None;
        }
        if other.link_down == Some(idx) {
            other.link_down = None;
        }
    }
}

/// 收集指定大区所有合法且去重后的已链接邻居大区索引。
pub fn linked_neighbor_indices(regions: &[Region], cur: usize) -> Vec<usize> {
    let Some(reg) = regions.get(cur) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for opt in [reg.link_left, reg.link_right, reg.link_up, reg.link_down] {
        if let Some(j) = opt {
            if j < regions.len() && seen.insert(j) {
                out.push(j);
            }
        }
    }
    out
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

/// 纯函数网格步进导航引擎：计算在 `(dcol, drow)` 增量移动后的目标大区与格子索引。
pub fn step_navigation(
    regions: &[Region],
    cur: usize,
    cell_index: usize,
    cross_region: bool,
    dcol: isize,
    drow: isize,
) -> StepOutcome {
    let Some(reg) = regions.get(cur) else {
        return StepOutcome::Empty;
    };
    let cols = reg.cols.max(1);
    let rows = reg.rows.max(1);
    let idx = cell_index % (cols * rows);
    let row = idx / cols;
    let col = idx % cols;

    let ncol = col as isize + dcol;
    let nrow = row as isize + drow;

    let edge_dir = if dcol != 0 && (ncol < 0 || ncol >= cols as isize) {
        Some(if ncol >= cols as isize {
            Direction::Right
        } else {
            Direction::Left
        })
    } else if drow != 0 && (nrow < 0 || nrow >= rows as isize) {
        Some(if nrow >= rows as isize {
            Direction::Down
        } else {
            Direction::Up
        })
    } else {
        None
    };

    if let Some(dir) = edge_dir {
        if cross_region {
            let mut cands: Vec<(f64, usize)> = Vec::new();
            let (ax, ay) = reg.center();
            for j in linked_neighbor_indices(regions, cur) {
                if direction_by_centers(reg, &regions[j]) == dir {
                    let (bx, by) = regions[j].center();
                    let dist = (bx - ax).powi(2) + (by - ay).powi(2);
                    cands.push((dist, j));
                }
            }
            if !cands.is_empty() {
                // Pick nearest candidate in the exit direction; break ties by lowest region index.
                cands.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let target_idx = cands[0].1;
                let tcols = regions[target_idx].cols.max(1);
                let trows = regions[target_idx].rows.max(1);
                let new_cell = match dir.opposite_place() {
                    "left" => {
                        let r = row.min(trows - 1);
                        r * tcols
                    }
                    "right" => {
                        let r = row.min(trows - 1);
                        r * tcols + (tcols - 1)
                    }
                    "top" => col.min(tcols - 1),
                    "bottom" => {
                        let c = col.min(tcols - 1);
                        (trows - 1) * tcols + c
                    }
                    _ => 0,
                };
                return StepOutcome::Moved {
                    region_idx: target_idx,
                    cell_index: new_cell,
                    switched_region: true,
                };
            }
            return StepOutcome::BlockedAtEdge;
        } else {
            // Euclidean modulo keeps negative offsets wrapping cleanly to the opposite edge.
            let wrapped_col = ncol.rem_euclid(cols as isize) as usize;
            let wrapped_row = nrow.rem_euclid(rows as isize) as usize;
            return StepOutcome::Moved {
                region_idx: cur,
                cell_index: wrapped_row * cols + wrapped_col,
                switched_region: false,
            };
        }
    }

    StepOutcome::Moved {
        region_idx: cur,
        cell_index: (nrow as usize) * cols + (ncol as usize),
        switched_region: false,
    }
}
