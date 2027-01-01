// 导入配置文件加载、保存与列表管理函数。
use crate::config;
// 导入语言枚举、国际化翻译与语言持久化函数。
use crate::i18n::{load_ui_lang, save_ui_lang, tr, tr_fmt, UiLang};
// 导入默认热键与键位归一化辅助函数。
use crate::keys::{default_hotkeys, norm_keysym, pretty_key};
// 导入核心网格、大区链接、布局与导航模型类型。
use crate::model::{
    clear_region_links as model_clear_region_links, compute_region, link_regions_auto,
    step_navigation, Direction, Layout, ProfileConfig, Region, StepOutcome,
};
// 导入屏幕置顶辅助线快照与控制器。
use crate::overlay::{OverlaySnapshot, ScreenOverlay};
// 导入平台级光标移动、屏幕取色与进程优先级接口。
use crate::platform;
// 导入后台全局热键与特征点识别工作线程。
use crate::workers::{BackgroundWorkers, WorkerEvent, WorkerSharedState};
// 导入有序字典用于保存热键映射。
use std::collections::BTreeMap;
// 导入路径类型用于管理配置目录。
use std::path::{Path, PathBuf};
// 导入线程间通道用于接收后台工作线程事件。
use std::sync::mpsc::{self, Receiver};
// 导入原子引用计数用于共享回调与唤醒闭包。
use std::sync::Arc;

// 外部软件嵌入 BagbuddyEngine 时可选实现的事件回调接口（所有方法均提供默认空实现）。
pub trait BagbuddyCallbacks: Send + Sync {
    // 当前背包界面（Layout）发生切换时触发。
    fn on_layout_switched(&self, _layout_idx: usize, _layout_name: &str) {}
    // 当前大区（Region）发生切换或选中时触发。
    fn on_region_selected(&self, _region_idx: usize, _region_name: &str) {}
    // 光标或逻辑格子位置移动到新单元格时触发（附带映射后的屏幕像素坐标）。
    fn on_cell_moved(
        &self,
        _region_idx: usize,
        _cell_index: usize,
        _screen_x: i32,
        _screen_y: i32,
    ) {
    }
    // 移鼠激活状态变更时触发。
    fn on_mouse_active_changed(&self, _active: bool) {}
    // 屏幕辅助线可见状态变更时触发。
    fn on_overlay_changed(&self, _visible: bool) {}
    // 屏幕特征点自动匹配并命中某个背包界面时触发。
    fn on_feature_matched(&self, _layout_idx: usize, _layout_name: &str) {}
    // 引擎产生可读状态提示信息时触发。
    fn on_status(&self, _message: &str) {}
}

// 可独立嵌入任意 Rust 软件的无头背包网格导航引擎（零 GUI 依赖）。
pub struct BagbuddyEngine {
    // 应用配置根目录（包含 configs/、active_config.json、ui_lang.json）。
    app_dir: PathBuf,
    // 当前界面与状态提示语言。
    ui_lang: UiLang,
    // 当前激活的配置名称（不含 .json 后缀）。
    active_config: String,
    // 当前配置下的全部背包界面列表。
    layouts: Vec<Layout>,
    // 当前选中的背包界面索引。
    layout_i: usize,
    // 当前背包界面下选中的大区索引。
    cur: usize,
    // 当前大区内的格子线性索引（按行优先）。
    cell_index: usize,
    // 全局热键动作到键位名称的映射表。
    hotkeys: BTreeMap<String, String>,
    // 是否启用跨区域移动（开启时有链接可跨区、无链接卡边缘；关闭时区内环绕）。
    cross_region: bool,
    // 是否开启全局区域编辑锁定标志。
    global_lock: bool,
    // 是否开启移鼠激活模式（开启后 step 与热键会驱动系统光标）。
    mouse_on: bool,
    // 是否显示屏幕置顶穿透辅助线。
    overlay_on: bool,
    // 参考截图原始像素尺寸（为空时默认按当前界面目标分辨率 1:1 映射）。
    img_size: Option<(u32, u32)>,
    // 懒加载的屏幕辅助线窗口句柄（仅在首次开启覆盖层时创建，避免无头场景开销）。
    overlay: Option<ScreenOverlay>,
    // 可选启动的后台热键轮询与屏幕特征点识别线程组。
    workers: Option<BackgroundWorkers>,
    // 后台工作线程发往主控引擎的事件接收端。
    worker_rx: Option<Receiver<WorkerEvent>>,
    // 外部宿主注册的事件回调对象。
    callbacks: Option<Arc<dyn BagbuddyCallbacks>>,
    // 最近一次生成的引擎状态提示文本。
    last_status: String,
}

impl BagbuddyEngine {
    // 从指定配置目录创建并初始化引擎（自动迁移旧配置并加载当前激活配置）。
    pub fn new(app_dir: impl Into<PathBuf>) -> Self {
        // 转换传入目录为拥有的 PathBuf。
        let app_dir = app_dir.into();
        // 从目录加载界面语言配置（默认中文）。
        let ui_lang = load_ui_lang(&app_dir);
        // 加载（并在必要时自动迁移）当前激活的多游戏配置文件。
        let (active_config, profile) = config::load_active_profile(&app_dir);
        // 使用加载的配置组装完整引擎实例。
        Self::from_parts(app_dir, ui_lang, active_config, profile)
    }

    // 直接从内存 JSON 字符串构造引擎实例（不读写磁盘，适合嵌入与单元测试）。
    pub fn from_json(json: &str) -> Result<Self, String> {
        // 反序列化 JSON 为 ProfileConfig 结构。
        let parsed: ProfileConfig = serde_json::from_str(json).map_err(|e| e.to_string())?;
        // 归一化配置数据（补全空界面/大区、修复链接与默认热键）。
        let profile = parsed.normalized();
        // 使用当前工作目录作为默认 app_dir（调用 save_profile 前不触盘）。
        let app_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        // 构造并返回内存态引擎实例。
        Ok(Self::from_parts(
            app_dir,
            UiLang::Zh,
            config::DEFAULT_CONFIG_NAME.to_string(),
            profile,
        ))
    }

    // 内部统一构造辅助方法，确保所有不变量（至少 1 个界面与 1 个大区）成立。
    fn from_parts(
        app_dir: PathBuf,
        ui_lang: UiLang,
        active_config: String,
        profile: ProfileConfig,
    ) -> Self {
        // 先对配置进行一次防御性归一化。
        let normalized = profile.normalized();
        // 初始化所有字段并设置安全默认状态。
        let mut engine = Self {
            app_dir,
            ui_lang,
            active_config,
            layouts: normalized.layouts,
            layout_i: 0,
            cur: 0,
            cell_index: 0,
            hotkeys: normalized.hotkeys,
            cross_region: normalized.cross_region,
            global_lock: true,
            mouse_on: false,
            overlay_on: false,
            img_size: None,
            overlay: None,
            workers: None,
            worker_rx: None,
            callbacks: None,
            last_status: tr(ui_lang, "status_load").to_string(),
        };
        // 确保界面与大区索引处于有效范围内。
        engine.ensure_valid_indices();
        // 返回构造完成的引擎实例。
        engine
    }

    // 注册或清除外部宿主的事件回调处理器。
    pub fn set_callbacks(&mut self, callbacks: Option<Arc<dyn BagbuddyCallbacks>>) {
        // 保存回调引用。
        self.callbacks = callbacks;
    }

    // 获取当前配置目录路径引用。
    pub fn app_dir(&self) -> &Path {
        // 返回内部 app_dir 切片。
        &self.app_dir
    }

    // 获取当前界面语言设置。
    pub fn ui_lang(&self) -> UiLang {
        // 返回语言枚举值。
        self.ui_lang
    }

    // 获取当前激活的配置名称。
    pub fn active_config(&self) -> &str {
        // 返回配置名字符串切片。
        &self.active_config
    }

    // 获取最近一次状态提示文本。
    pub fn last_status(&self) -> &str {
        // 返回状态文本切片。
        &self.last_status
    }

    // 查询当前是否启用跨区域移动。
    pub fn is_cross_region(&self) -> bool {
        // 返回跨区移动开关状态。
        self.cross_region
    }

    // 查询当前是否处于全局锁定状态。
    pub fn is_global_lock(&self) -> bool {
        // 返回全局锁标志。
        self.global_lock
    }

    // 设置全局锁定状态并触发状态回调。
    pub fn set_global_lock(&mut self, locked: bool) {
        // 更新全局锁标志。
        self.global_lock = locked;
        // 选取对应语言的锁定/解锁提示文案。
        let msg = tr(self.ui_lang, if locked { "lock_on" } else { "lock_off" }).to_string();
        // 记录并广播状态变更。
        self.emit_status(msg);
    }

    // 查询当前移鼠激活状态。
    pub fn is_mouse_active(&self) -> bool {
        // 返回移鼠激活布尔值。
        self.mouse_on
    }

    // 查询当前屏幕辅助线是否开启。
    pub fn is_overlay_active(&self) -> bool {
        // 返回辅助线显示布尔值。
        self.overlay_on
    }

    // 获取当前设置的参考截图尺寸。
    pub fn image_size(&self) -> Option<(u32, u32)> {
        // 返回可选的 (宽, 高) 元组。
        self.img_size
    }

    // 获取当前热键映射只读引用。
    pub fn hotkeys(&self) -> &BTreeMap<String, String> {
        // 返回内部热键 BTreeMap。
        &self.hotkeys
    }

    // 更新指定动作的热键绑定（传入空字符串表示清空），并同步给后台线程。
    pub fn set_hotkey(&mut self, action: &str, keysym: &str) {
        // 对非空键名做归一化处理。
        let val = if keysym.trim().is_empty() {
            String::new()
        } else {
            norm_keysym(keysym)
        };
        // 写入热键表。
        self.hotkeys.insert(action.to_string(), val);
        // 同步最新热键到后台轮询线程。
        self.sync_workers();
    }

    // 将当前内存状态组装为可序列化的 ProfileConfig 快照。
    pub fn profile_payload(&self) -> ProfileConfig {
        // 克隆当前界面列表、热键表与跨区开关。
        ProfileConfig {
            layouts: self.layouts.clone(),
            hotkeys: self.hotkeys.clone(),
            cross_region: self.cross_region,
        }
    }

    // 将当前完整配置导出为格式化后的 JSON 字符串。
    pub fn export_json(&self) -> Result<String, String> {
        // 使用 serde_json 生成带缩进的 JSON 文本。
        serde_json::to_string_pretty(&self.profile_payload()).map_err(|e| e.to_string())
    }

    // 按名称加载磁盘上的指定配置文件并重置选中索引。
    pub fn load_profile(&mut self, name: &str) -> Result<(), String> {
        // 过滤配置名中的非法文件名字符。
        let safe = config::safe_config_name(name);
        // 从 configs/<name>.json 读取并归一化配置。
        let profile = config::load_profile(&self.app_dir, &safe)?;
        // 更新当前配置名与核心状态字段。
        self.active_config = safe.clone();
        self.layouts = profile.layouts;
        self.layout_i = 0;
        self.cur = 0;
        self.cell_index = 0;
        self.hotkeys = profile.hotkeys;
        self.cross_region = profile.cross_region;
        // 将新的活动配置名写入 active_config.json。
        config::write_active_config_name(&self.app_dir, &safe);
        // 确保索引合法并刷新辅助线与后台工作线程。
        self.ensure_valid_indices();
        self.refresh_overlay();
        self.sync_workers();
        // 广播配置切换状态。
        let msg = tr_fmt(self.ui_lang, "cfg_switched", &[("name", &safe)]);
        self.emit_status(msg);
        // 返回成功结果。
        Ok(())
    }

    // 将当前配置保存回 configs/<active_config>.json 与 active_config.json。
    pub fn save_profile(&self) -> Result<(), String> {
        // 构造当前配置载荷并落盘保存。
        let payload = self.profile_payload();
        config::save_profile(&self.app_dir, &self.active_config, &payload)
    }

    // 列出配置目录下全部可用的配置名称（按字母排序）。
    pub fn list_profiles(&self) -> Vec<String> {
        // 委派给 config 模块扫描 configs/*.json。
        config::list_config_names(&self.app_dir)
    }

    // 获取当前全部背包界面的只读切片。
    pub fn layouts(&self) -> &[Layout] {
        // 返回内部 layouts 切片。
        &self.layouts
    }

    // 获取当前选中背包界面的索引。
    pub fn current_layout_index(&self) -> usize {
        // 返回 layout_i。
        self.layout_i
    }

    // 获取当前选中背包界面的只读引用。
    pub fn current_layout(&self) -> &Layout {
        // 按安全边界索引当前界面。
        &self.layouts[self.layout_i.min(self.layouts.len().saturating_sub(1))]
    }

    // 切换到指定索引的背包界面；若索引越界返回 false。
    pub fn switch_layout(&mut self, idx: usize) -> bool {
        // 校验界面索引是否有效。
        if idx >= self.layouts.len() {
            return false;
        }
        // 更新界面索引并重置大区与格子索引。
        self.layout_i = idx;
        self.cur = 0;
        self.cell_index = 0;
        // 保证目标界面至少拥有一个有效大区。
        self.ensure_valid_indices();
        // 读取目标界面名称与美化后的切换快捷键。
        let name = self.current_layout().name.clone();
        let key = pretty_key(&self.current_layout().switch_key);
        // 若屏幕辅助线开启则重绘新界面网格。
        self.refresh_overlay();
        // 将最新界面索引同步至后台工作线程。
        self.sync_workers();
        // 触发界面切换事件回调。
        if let Some(ref cb) = self.callbacks {
            cb.on_layout_switched(self.layout_i, &name);
        }
        // 生成并广播状态提示。
        let msg = tr_fmt(self.ui_lang, "layout_cur", &[("name", &name), ("key", &key)]);
        self.emit_status(msg);
        // 返回切换成功。
        true
    }

    // 添加一个新的背包界面（自动归一化），并切换到该新界面，返回其索引。
    pub fn add_layout(&mut self, layout: Layout) -> usize {
        // 归一化新界面并追加到界面列表末尾。
        self.layouts.push(layout.normalized());
        // 计算新增界面的索引。
        let idx = self.layouts.len() - 1;
        // 切换到新增界面并同步状态。
        self.switch_layout(idx);
        // 返回新界面索引。
        idx
    }

    // 获取当前界面下全部大区的只读切片。
    pub fn regions(&self) -> &[Region] {
        // 返回当前界面的 regions 切片。
        &self.current_layout().regions
    }

    // 获取当前选中大区的索引。
    pub fn current_region_index(&self) -> usize {
        // 返回大区索引 cur。
        self.cur
    }

    // 获取当前大区内选中格子的线性索引。
    pub fn current_cell_index(&self) -> usize {
        // 返回格子索引 cell_index。
        self.cell_index
    }

    // 获取当前选中大区的只读引用。
    pub fn current_region(&self) -> &Region {
        // 先取当前界面，再按安全边界取当前大区。
        let lay = self.current_layout();
        &lay.regions[self.cur.min(lay.regions.len().saturating_sub(1))]
    }

    // 选中当前界面下的指定大区并重置格子索引为 0；索引越界返回 false。
    pub fn select_region(&mut self, idx: usize) -> bool {
        // 校验大区索引是否在当前界面范围内。
        if idx >= self.current_layout().regions.len() {
            return false;
        }
        // 更新大区索引并将格子光标归零。
        self.cur = idx;
        self.cell_index = 0;
        // 读取选中大区的名称。
        let name = self.current_region().name.clone();
        // 刷新屏幕辅助线高亮框。
        self.refresh_overlay();
        // 触发大区选中回调。
        if let Some(ref cb) = self.callbacks {
            cb.on_region_selected(self.cur, &name);
        }
        // 广播选中状态文本。
        self.emit_status(format!("{}/{}", self.current_layout().name, name));
        // 返回选中成功。
        true
    }

    // 向当前界面追加一个大区并自动选中它，返回其索引。
    pub fn add_region(&mut self, mut region: Region) -> usize {
        // 若已知参考截图尺寸，则裁剪并规范化新大区矩形边界。
        if self.img_size.is_some() {
            region.normalize_rect(self.img_size);
        }
        // 若格子宽高未填写，则自动按大区与行列数推导填充。
        if region.cell_w.trim().is_empty() || region.cell_h.trim().is_empty() {
            region.auto_fill_cell_size();
        }
        // 确保当前索引有效后写入新大区。
        self.ensure_valid_indices();
        let li = self.layout_i;
        self.layouts[li].regions.push(region);
        // 计算新增大区索引并选中之。
        let idx = self.layouts[li].regions.len() - 1;
        self.select_region(idx);
        // 同步新大区列表给后台线程。
        self.sync_workers();
        // 返回新增大区索引。
        idx
    }

    // 根据几何中心自动建立当前界面下两个大区的双向跨区链接。
    pub fn link_regions(&mut self, src: usize, dst: usize) -> Option<(Direction, Option<usize>)> {
        // 确保索引合法并获取当前界面的大区可变切片。
        self.ensure_valid_indices();
        let li = self.layout_i;
        let res = link_regions_auto(&mut self.layouts[li].regions, src, dst);
        // 链接建立成功时自动开启跨区移动并同步状态。
        if let Some((dir, _)) = res {
            // 开启跨区导航开关。
            self.cross_region = true;
            // 同步状态给后台线程。
            self.sync_workers();
            // 生成简明状态提示并触发回调。
            let a_name = self.layouts[li].regions[src].name.clone();
            let b_name = self.layouts[li].regions[dst].name.clone();
            self.emit_status(format!("已双向链接：{a_name} —{}→ {b_name}", dir.zh_label()));
        }
        // 返回建立的方向与被覆盖的旧目标索引。
        res
    }

    // 清除指定大区的所有出边与入边链接；索引越界返回 false。
    pub fn clear_region_links(&mut self, idx: usize) -> bool {
        // 确保索引有效并校验目标索引边界。
        self.ensure_valid_indices();
        let li = self.layout_i;
        if idx >= self.layouts[li].regions.len() {
            return false;
        }
        // 记录目标大区名称用于提示。
        let name = self.layouts[li].regions[idx].name.clone();
        // 清除全部关联链接。
        model_clear_region_links(&mut self.layouts[li].regions, idx);
        // 广播清除完成提示。
        let msg = tr_fmt(self.ui_lang, "link_cleared", &[("name", &name)]);
        self.emit_status(msg);
        // 返回成功。
        true
    }

    // 开启或关闭跨区域移动模式。
    pub fn set_cross_region(&mut self, on: bool) {
        // 更新跨区开关字段。
        self.cross_region = on;
        // 广播开关变更状态。
        let msg = tr(self.ui_lang, if on { "cross_on" } else { "cross_off" }).to_string();
        self.emit_status(msg);
    }

    // 设置参考截图尺寸（传入 None 表示按界面目标分辨率 1:1 映射）。
    pub fn set_image_size(&mut self, size: Option<(u32, u32)>) {
        // 仅接受宽和高均大于 0 的有效尺寸，否则回退为 None。
        self.img_size = size.filter(|&(w, h)| w > 0 && h > 0);
        // 重新刷新辅助线坐标映射与后台特征点线程。
        self.refresh_overlay();
        self.sync_workers();
    }

    // 计算并返回当前选中格子映射后的屏幕绝对坐标（纯计算，不移动真实光标）。
    pub fn current_screen_point(&self) -> Option<(i32, i32)> {
        // 获取当前界面与当前大区。
        let lay = self.current_layout();
        let reg = self.current_region();
        // 计算大区内所有格子的图像坐标。
        let res = compute_region(reg);
        // 若大区无任何格子点则返回 None。
        if res.points.is_empty() {
            return None;
        }
        // 将当前格子索引取模防止越界。
        let idx = self.cell_index % res.points.len();
        let pt = res.points[idx];
        // 将图像坐标按当前界面分辨率映射为屏幕像素坐标。
        Some(lay.image_to_screen(pt[0], pt[1], self.img_size))
    }

    // 按 (dcol, drow) 步进一个或多个格子；若处于移鼠激活态则同步平滑移动系统光标。
    pub fn step(&mut self, dcol: isize, drow: isize) -> StepOutcome {
        // 调用纯导航核心计算目标大区与目标格子。
        let outcome = step_navigation(
            &self.current_layout().regions,
            self.cur,
            self.cell_index,
            self.cross_region,
            dcol,
            drow,
        );
        // 若成功移动则更新内部状态、触发回调并在激活时移动光标。
        if let StepOutcome::Moved {
            region_idx,
            cell_index,
            switched_region,
        } = outcome
        {
            // 更新当前大区与格子索引。
            self.cur = region_idx;
            self.cell_index = cell_index;
            // 若发生跨大区跳转，则刷新辅助线并通知大区选中回调。
            if switched_region {
                self.refresh_overlay();
                let reg_name = self.current_region().name.clone();
                if let Some(ref cb) = self.callbacks {
                    cb.on_region_selected(self.cur, &reg_name);
                }
            }
            // 计算当前格子对应的屏幕像素坐标。
            if let Some((sx, sy)) = self.current_screen_point() {
                // 仅当移鼠激活时驱动真实系统光标，避免无头调用干扰用户鼠标。
                if self.mouse_on {
                    platform::send_cursor(sx, sy);
                }
                // 触发格子移动回调。
                if let Some(ref cb) = self.callbacks {
                    cb.on_cell_moved(self.cur, self.cell_index, sx, sy);
                }
                // 更新状态文本。
                let status = format!(
                    "{}/{}  #{}  屏({sx},{sy})",
                    self.current_layout().name,
                    self.current_region().name,
                    self.cell_index
                );
                self.emit_status(status);
            }
        }
        // 返回本次步进结果枚举。
        outcome
    }

    // 显式将系统光标平滑移动到当前选中格子，并返回目标屏幕坐标。
    pub fn move_to_current(&mut self) -> Option<(i32, i32)> {
        // 计算当前格子映射后的屏幕坐标。
        let (sx, sy) = self.current_screen_point()?;
        // 规范化 cell_index 以避免残留超界值。
        let total = compute_region(self.current_region()).points.len().max(1);
        self.cell_index %= total;
        // 调用平台层平滑光标滑移接口。
        platform::send_cursor(sx, sy);
        // 若辅助线处于开启状态但未激活移鼠，确保覆盖层保持置顶。
        if !self.mouse_on && self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        // 触发格子移动回调。
        if let Some(ref cb) = self.callbacks {
            cb.on_cell_moved(self.cur, self.cell_index, sx, sy);
        }
        // 更新并广播状态文本。
        let status = format!(
            "{}/{}  #{}  屏({sx},{sy})",
            self.current_layout().name,
            self.current_region().name,
            self.cell_index
        );
        self.emit_status(status);
        // 返回目标屏幕坐标。
        Some((sx, sy))
    }

    // 开启或关闭移鼠激活模式（同步调整进程优先级与后台线程采样频率）。
    pub fn set_mouse_active(&mut self, on: bool) {
        // 更新移鼠状态标志。
        self.mouse_on = on;
        // 调整当前进程优先级（激活时高优先级以降低热键延迟）。
        platform::set_process_priority(on);
        // 若辅助线处于开启状态，重新置顶覆盖层窗口。
        if on && self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        // 将最新 mouse_on 状态同步至后台轮询线程。
        self.sync_workers();
        // 触发移鼠激活变更回调。
        if let Some(ref cb) = self.callbacks {
            cb.on_mouse_active_changed(on);
        }
        // 广播对应语言的状态文案。
        let msg = tr(
            self.ui_lang,
            if on {
                "mouse_status_on"
            } else {
                "mouse_status_off"
            },
        )
        .to_string();
        self.emit_status(msg);
    }

    // 开启或关闭屏幕置顶鼠标穿透辅助线。
    pub fn set_overlay(&mut self, on: bool) {
        // 更新辅助线开关状态。
        self.overlay_on = on;
        // 根据目标状态显示或隐藏覆盖层窗口。
        if on {
            // 先生成当前界面的网格绘制快照，避免与可变借用 self.overlay 冲突。
            let snap = OverlaySnapshot::from_layout(self.current_layout(), self.cur, self.img_size);
            // 仅在首次开启时懒初始化原生覆盖层线程与窗口并显示快照。
            let overlay = self.overlay.get_or_insert_with(ScreenOverlay::new);
            overlay.show(snap);
        } else if let Some(ref overlay) = self.overlay {
            // 已初始化覆盖层时执行隐藏。
            overlay.hide();
        }
        // 触发辅助线状态变更回调。
        if let Some(ref cb) = self.callbacks {
            cb.on_overlay_changed(on);
        }
        // 广播对应语言的状态提示。
        let msg = tr(
            self.ui_lang,
            if on {
                "overlay_status_on"
            } else {
                "overlay_status_off"
            },
        )
        .to_string();
        self.emit_status(msg);
    }

    // 执行单次屏幕特征点色值检测；若命中某个界面则自动切换并返回该界面索引。
    pub fn detect_layout_once(&mut self) -> Option<usize> {
        // 收集所有特征点全部在容差内匹配的界面索引。
        let mut matches = Vec::new();
        for (i, lay) in self.layouts.iter().enumerate() {
            // 跳过未配置特征点的界面。
            if lay.feature_points.is_empty() {
                continue;
            }
            // 判断该界面所有特征点是否均匹配当前屏幕像素颜色。
            let mut all_match = true;
            for fp in &lay.feature_points {
                // 将图像特征坐标映射到屏幕像素坐标。
                let (sx, sy) = lay.image_to_screen(fp.x, fp.y, self.img_size);
                // 采样屏幕像素 RGB；若平台不支持或采样失败则判定不匹配。
                let Some(rgb) = platform::sample_screen_rgb(sx, sy) else {
                    all_match = false;
                    break;
                };
                // 校验 RGB 是否落在容差范围内。
                if !fp.matches_rgb(rgb) {
                    all_match = false;
                    break;
                }
            }
            // 全部点命中则记录该界面索引。
            if all_match {
                matches.push(i);
            }
        }
        // 没有任何界面匹配时返回 None。
        if matches.is_empty() {
            return None;
        }
        // 若当前界面就在命中列表里，则优先保持当前界面避免抖动；否则取第一个命中界面。
        let chosen = if matches.contains(&self.layout_i) {
            self.layout_i
        } else {
            matches[0]
        };
        // 若命中了不同于当前的界面，则执行切换并触发特征命中回调。
        if chosen != self.layout_i {
            let name = self.layouts[chosen].name.clone();
            self.switch_layout(chosen);
            if let Some(ref cb) = self.callbacks {
                cb.on_feature_matched(chosen, &name);
            }
            let msg = tr_fmt(self.ui_lang, "fp_match", &[("name", &name)]);
            self.emit_status(msg);
        }
        // 返回最终命中的界面索引。
        Some(chosen)
    }

    // 启动后台全局热键与特征点检测工作线程，传入事件到达时的唤醒回调闭包。
    pub fn start_workers(&mut self, wake_cb: Arc<dyn Fn() + Send + Sync>) {
        // 若已有正在运行的工作线程，先安全停止。
        self.stop_workers();
        // 创建线程间异步事件通道。
        let (tx, rx) = mpsc::channel();
        // 生成初始共享状态快照并启动后台线程组。
        let initial = self.worker_snapshot();
        self.workers = Some(BackgroundWorkers::start(initial, tx, wake_cb));
        // 保存接收端供 poll_events 消费。
        self.worker_rx = Some(rx);
    }

    // 停止并回收后台工作线程。
    pub fn stop_workers(&mut self) {
        // 取出工作线程管理器并等待其优雅退出。
        if let Some(mut w) = self.workers.take() {
            w.stop();
        }
        // 释放事件接收端通道。
        self.worker_rx = None;
    }

    // 非阻塞轮询并处理所有待处理的后台工作线程事件，返回本次处理的事件数量。
    pub fn poll_events(&mut self) -> usize {
        // 先将所有待处理事件批量取出，避免借用冲突。
        let mut pending = Vec::new();
        if let Some(ref rx) = self.worker_rx {
            while let Ok(ev) = rx.try_recv() {
                pending.push(ev);
            }
        }
        // 记录事件总数。
        let count = pending.len();
        // 按到达顺序逐条分发执行。
        for ev in pending {
            match ev {
                // 处理热键动作事件。
                WorkerEvent::Action(act) => self.dispatch_action(&act),
                // 处理界面专属快捷键切换事件。
                WorkerEvent::SwitchLayout(idx) => {
                    let _ = self.switch_layout(idx);
                }
                // 处理后台特征点自动匹配切换事件。
                WorkerEvent::FeatureSwitchLayout(idx) => {
                    if idx < self.layouts.len() && idx != self.layout_i {
                        let name = self.layouts[idx].name.clone();
                        self.switch_layout(idx);
                        if let Some(ref cb) = self.callbacks {
                            cb.on_feature_matched(idx, &name);
                        }
                        let msg = tr_fmt(self.ui_lang, "fp_match", &[("name", &name)]);
                        self.emit_status(msg);
                    }
                }
            }
        }
        // 返回本次消费的事件个数。
        count
    }

    // 设置界面与提示语言，并持久化写入 ui_lang.json。
    pub fn set_language(&mut self, lang: UiLang) {
        // 更新内存中的语言设置。
        self.ui_lang = lang;
        // 持久化到配置目录的 ui_lang.json。
        save_ui_lang(&self.app_dir, lang);
        // 广播语言切换提示。
        let msg = tr(self.ui_lang, "lang_switched").to_string();
        self.emit_status(msg);
    }

    // 内部动作分发器，供后台全局热键线程事件驱动引擎状态。
    fn dispatch_action(&mut self, act: &str) {
        // 先处理全局控制类热键（不依赖 mouse_on 状态）。
        match act {
            "toggle_mouse" => {
                self.set_mouse_active(!self.mouse_on);
                return;
            }
            "toggle_overlay" => {
                self.set_overlay(!self.overlay_on);
                return;
            }
            "toggle_global_lock" => {
                self.set_global_lock(!self.global_lock);
                return;
            }
            "prev_layout" => {
                if !self.layouts.is_empty() {
                    let n = self.layouts.len() as isize;
                    let next = (self.layout_i as isize - 1).rem_euclid(n) as usize;
                    self.switch_layout(next);
                }
                return;
            }
            "next_layout" => {
                if !self.layouts.is_empty() {
                    let n = self.layouts.len() as isize;
                    let next = (self.layout_i as isize + 1).rem_euclid(n) as usize;
                    self.switch_layout(next);
                }
                return;
            }
            _ => {}
        }

        // 移鼠未激活时忽略所有格子与大区移动动作。
        if !self.mouse_on {
            return;
        }

        // 处理移鼠激活后的格子步进与大区切换动作。
        match act {
            "cell_right" => {
                let _ = self.step(1, 0);
            }
            "cell_left" => {
                let _ = self.step(-1, 0);
            }
            "cell_down" => {
                let _ = self.step(0, 1);
            }
            "cell_up" => {
                let _ = self.step(0, -1);
            }
            "next_region" => {
                let n = self.current_layout().regions.len();
                if n > 0 {
                    let next = (self.cur + 1) % n;
                    self.select_region(next);
                    let _ = self.move_to_current();
                }
            }
            "prev_region" => {
                let n = self.current_layout().regions.len();
                if n > 0 {
                    let prev = (self.cur + n - 1) % n;
                    self.select_region(prev);
                    let _ = self.move_to_current();
                }
            }
            "cell_again" => {
                let _ = self.move_to_current();
            }
            "cell_home" => {
                self.cell_index = 0;
                let _ = self.move_to_current();
            }
            _ => {}
        }
    }

    // 保证 layouts 与当前大区列表非空，且所有索引均不越界。
    fn ensure_valid_indices(&mut self) {
        // 若界面列表为空，则插入一个默认界面。
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        // 钳制当前界面索引到合法范围。
        self.layout_i = self.layout_i.min(self.layouts.len() - 1);
        // 若当前界面的大区列表为空，则插入一个默认大区。
        if self.layouts[self.layout_i].regions.is_empty() {
            self.layouts[self.layout_i].regions.push(Region::default());
        }
        // 钳制当前大区索引到合法范围。
        self.cur = self.cur.min(self.layouts[self.layout_i].regions.len() - 1);
        // 若热键表意外为空，则补全默认热键映射。
        if self.hotkeys.is_empty() {
            self.hotkeys = default_hotkeys();
        }
    }

    // 生成供后台工作线程使用的共享状态快照。
    fn worker_snapshot(&self) -> WorkerSharedState {
        // 克隆后台线程所需的布局、热键与运行标志。
        WorkerSharedState {
            layouts: self.layouts.clone(),
            layout_i: self.layout_i,
            hotkeys: self.hotkeys.clone(),
            mouse_on: self.mouse_on,
            capturing: false,
            img_size: self.img_size,
        }
    }

    // 若后台工作线程正在运行，则推送最新共享状态快照。
    fn sync_workers(&self) {
        // 仅当工作线程存在时才加锁同步。
        if let Some(ref workers) = self.workers {
            workers.sync_state(self.worker_snapshot());
        }
    }

    // 若屏幕辅助线已开启，则根据最新布局重绘辅助线快照。
    fn refresh_overlay(&self) {
        // 仅当辅助线开关打开且已初始化时刷新画面。
        if self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                let snap =
                    OverlaySnapshot::from_layout(self.current_layout(), self.cur, self.img_size);
                overlay.show(snap);
            }
        }
    }

    // 记录最新状态提示文本并触发 on_status 回调。
    fn emit_status(&mut self, msg: String) {
        // 先回调外部监听者。
        if let Some(ref cb) = self.callbacks {
            cb.on_status(&msg);
        }
        // 保存为最近一次状态文案。
        self.last_status = msg;
    }
}

// 引擎销毁时自动停止工作线程、隐藏辅助线并恢复正常进程优先级。
impl Drop for BagbuddyEngine {
    fn drop(&mut self) {
        // 停止后台热键与取色线程。
        self.stop_workers();
        // 若创建过覆盖层则先隐藏。
        if let Some(ref overlay) = self.overlay {
            overlay.hide();
        }
        // 若之前开启过移鼠高优先级，则恢复普通进程优先级。
        if self.mouse_on {
            platform::set_process_priority(false);
        }
    }
}
