//! 可独立嵌入任意 Rust 宿主的无头核心引擎（零 GUI 依赖）与事件回调接口。

use crate::config;
use crate::i18n::{load_ui_lang, save_ui_lang, tr, tr_fmt, UiLang};
use crate::keys::{default_hotkeys, norm_keysym, pretty_key};
use crate::model::{
    clear_region_links as model_clear_region_links, link_regions_auto, step_navigation, Direction,
    Layout, ProfileConfig, Region, StepOutcome,
};
use crate::overlay::{OverlaySnapshot, ScreenOverlay};
use crate::platform;
use crate::trajectory::{MouseMotionConfig, MouseTrajectoryMode};
use crate::workers::{match_layout_features, BackgroundWorkers, WorkerEvent, WorkerSharedState};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// 外部宿主嵌入 `BagbuddyEngine` 时可选实现的事件回调接口（所有方法默认空实现）。
pub trait BagbuddyCallbacks: Send + Sync {
    fn on_layout_switched(&self, _layout_index: usize, _layout_name: &str) {}
    fn on_region_selected(&self, _region_index: usize, _region_name: &str) {}
    fn on_cell_moved(
        &self,
        _region_index: usize,
        _cell_index: usize,
        _screen_x: i32,
        _screen_y: i32,
    ) {
    }
    fn on_mouse_active_changed(&self, _active: bool) {}
    fn on_overlay_changed(&self, _visible: bool) {}
    fn on_feature_matched(&self, _layout_index: usize, _layout_name: &str) {}
    fn on_status(&self, _message: &str) {}
}

/// 无头背包网格导航引擎。
pub struct BagbuddyEngine {
    app_dir: PathBuf,
    ui_language: UiLang,
    active_config: String,
    layouts: Vec<Layout>,
    current_layout_index: usize,
    current_region_index: usize,
    cell_index: usize,
    hotkeys: BTreeMap<String, String>,
    cross_region: bool,
    mouse_motion: MouseMotionConfig,
    global_lock: bool,
    mouse_active: bool,
    overlay_active: bool,
    image_size: Option<(u32, u32)>,
    capturing_suppressed: bool,
    // Lazily initialized on first set_overlay(true) to avoid spawning a Win32 thread in headless mode.
    overlay: Option<ScreenOverlay>,
    workers: Option<BackgroundWorkers>,
    worker_receiver: Option<Receiver<WorkerEvent>>,
    callbacks: Option<Arc<dyn BagbuddyCallbacks>>,
    last_status: String,
}

impl BagbuddyEngine {
    /// 从配置目录初始化引擎（自动迁移旧配置并加载当前激活配置）。
    pub fn new(app_dir: impl Into<PathBuf>) -> Self {
        let app_dir = app_dir.into();
        let ui_language = load_ui_lang(&app_dir);
        let (active_config, profile) = config::load_active_profile(&app_dir);
        Self::from_parts(app_dir, ui_language, active_config, profile)
    }

    /// 从内存 JSON 字符串构造引擎（不触盘，适合嵌入与单元测试）。
    pub fn from_json(profile_json: &str) -> Result<Self, String> {
        let parsed: ProfileConfig =
            serde_json::from_str(profile_json).map_err(|err| err.to_string())?;
        let profile = parsed.normalized();
        let app_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Ok(Self::from_parts(
            app_dir,
            UiLang::Zh,
            config::DEFAULT_CONFIG_NAME.to_string(),
            profile,
        ))
    }

    fn from_parts(
        app_dir: PathBuf,
        ui_language: UiLang,
        active_config: String,
        profile: ProfileConfig,
    ) -> Self {
        let normalized = profile.normalized();
        let mut engine = Self {
            app_dir,
            ui_language,
            active_config,
            layouts: normalized.layouts,
            current_layout_index: 0,
            current_region_index: 0,
            cell_index: 0,
            hotkeys: normalized.hotkeys,
            cross_region: normalized.cross_region,
            mouse_motion: normalized.mouse_motion,
            global_lock: true,
            mouse_active: false,
            overlay_active: false,
            image_size: None,
            capturing_suppressed: false,
            overlay: None,
            workers: None,
            worker_receiver: None,
            callbacks: None,
            last_status: tr(ui_language, "status_load").to_string(),
        };
        engine.ensure_valid_indices();
        engine
    }

    pub fn set_callbacks(&mut self, callbacks: Option<Arc<dyn BagbuddyCallbacks>>) {
        self.callbacks = callbacks;
    }

    pub fn app_dir(&self) -> &Path {
        &self.app_dir
    }

    pub fn ui_lang(&self) -> UiLang {
        self.ui_language
    }

    pub fn active_config(&self) -> &str {
        &self.active_config
    }

    pub fn last_status(&self) -> &str {
        &self.last_status
    }

    pub fn is_cross_region(&self) -> bool {
        self.cross_region
    }

    pub fn is_global_lock(&self) -> bool {
        self.global_lock
    }

    pub fn set_global_lock(&mut self, locked: bool) {
        self.global_lock = locked;
        let message = tr(
            self.ui_language,
            if locked { "lock_on" } else { "lock_off" },
        )
        .to_string();
        self.emit_status(message);
    }

    pub fn is_mouse_active(&self) -> bool {
        self.mouse_active
    }

    pub fn is_overlay_active(&self) -> bool {
        self.overlay_active
    }

    pub fn image_size(&self) -> Option<(u32, u32)> {
        self.image_size
    }

    pub fn hotkeys(&self) -> &BTreeMap<String, String> {
        &self.hotkeys
    }

    /// 更新指定动作的热键绑定（空字符串表示清空）并同步给后台线程。
    pub fn set_hotkey(&mut self, action_name: &str, key_symbol: &str) {
        let normalized_key = if key_symbol.trim().is_empty() {
            String::new()
        } else {
            norm_keysym(key_symbol)
        };
        self.hotkeys.insert(action_name.to_string(), normalized_key);
        self.sync_workers();
    }

    pub fn profile_payload(&self) -> ProfileConfig {
        ProfileConfig {
            layouts: self.layouts.clone(),
            hotkeys: self.hotkeys.clone(),
            cross_region: self.cross_region,
            mouse_motion: self.mouse_motion,
        }
    }

    pub fn mouse_motion_config(&self) -> MouseMotionConfig {
        self.mouse_motion
    }

    pub fn set_mouse_motion_config(&mut self, motion_config: MouseMotionConfig) {
        self.mouse_motion = motion_config.sanitized();
    }

    pub fn set_trajectory_mode(&mut self, trajectory_mode: MouseTrajectoryMode) {
        self.mouse_motion.mode = trajectory_mode;
    }

    pub fn set_landing_jitter_px(&mut self, jitter_radius_px: u8) {
        self.mouse_motion.landing_jitter_px = jitter_radius_px.min(32);
    }

    pub fn export_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.profile_payload()).map_err(|err| err.to_string())
    }

    /// 按名称加载磁盘上的配置文件并重置当前界面/大区/格子索引。
    pub fn load_profile(&mut self, profile_name: &str) -> Result<(), String> {
        let safe_name = config::safe_config_name(profile_name);
        let profile = config::load_profile(&self.app_dir, &safe_name)?;
        self.active_config = safe_name.clone();
        self.layouts = profile.layouts;
        self.current_layout_index = 0;
        self.current_region_index = 0;
        self.cell_index = 0;
        self.hotkeys = profile.hotkeys;
        self.cross_region = profile.cross_region;
        self.mouse_motion = profile.mouse_motion.sanitized();
        config::write_active_config_name(&self.app_dir, &safe_name);
        self.ensure_valid_indices();
        self.refresh_overlay();
        self.sync_workers();
        let message = tr_fmt(self.ui_language, "cfg_switched", &[("name", &safe_name)]);
        self.emit_status(message);
        Ok(())
    }

    pub fn save_profile(&self) -> Result<(), String> {
        let payload = self.profile_payload();
        config::save_profile(&self.app_dir, &self.active_config, &payload)
    }

    pub fn list_profiles(&self) -> Vec<String> {
        config::list_config_names(&self.app_dir)
    }

    pub fn layouts(&self) -> &[Layout] {
        &self.layouts
    }

    pub fn current_layout_index(&self) -> usize {
        self.current_layout_index
    }

    pub fn current_layout(&self) -> &Layout {
        &self.layouts[self
            .current_layout_index
            .min(self.layouts.len().saturating_sub(1))]
    }

    /// 切换到指定索引的背包界面；索引越界返回 `false`。
    pub fn switch_layout(&mut self, layout_index: usize) -> bool {
        if layout_index >= self.layouts.len() {
            return false;
        }
        self.current_layout_index = layout_index;
        self.current_region_index = 0;
        self.cell_index = 0;
        self.ensure_valid_indices();
        let layout_name = self.current_layout().name.clone();
        let switch_key_label = pretty_key(&self.current_layout().switch_key);
        self.refresh_overlay();
        self.sync_workers();
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_layout_switched(self.current_layout_index, &layout_name);
        }
        let message = tr_fmt(
            self.ui_language,
            "layout_cur",
            &[("name", &layout_name), ("key", &switch_key_label)],
        );
        self.emit_status(message);
        true
    }

    /// 追加并切换到新界面（自动归一化），返回新索引。
    pub fn add_layout(&mut self, layout: Layout) -> usize {
        self.layouts.push(layout.normalized());
        let new_layout_index = self.layouts.len() - 1;
        self.switch_layout(new_layout_index);
        new_layout_index
    }

    pub fn regions(&self) -> &[Region] {
        &self.current_layout().regions
    }

    pub fn current_region_index(&self) -> usize {
        self.current_region_index
    }

    pub fn current_cell_index(&self) -> usize {
        self.cell_index
    }

    pub fn current_region(&self) -> &Region {
        let layout = self.current_layout();
        &layout.regions[self
            .current_region_index
            .min(layout.regions.len().saturating_sub(1))]
    }

    /// 选中当前界面下的指定大区并重置格子索引为 0；索引越界返回 `false`。
    pub fn select_region(&mut self, region_index: usize) -> bool {
        if region_index >= self.current_layout().regions.len() {
            return false;
        }
        self.current_region_index = region_index;
        self.cell_index = 0;
        let region_name = self.current_region().name.clone();
        self.refresh_overlay();
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_region_selected(self.current_region_index, &region_name);
        }
        self.emit_status(format!("{}/{}", self.current_layout().name, region_name));
        true
    }

    /// 向当前界面追加大区并自动选中，返回新索引。
    pub fn add_region(&mut self, mut region: Region) -> usize {
        if self.image_size.is_some() {
            region.normalize_rect(self.image_size);
        }
        if region.cell_w.trim().is_empty() || region.cell_h.trim().is_empty() {
            region.auto_fill_cell_size();
        }
        self.ensure_valid_indices();
        let layout_index = self.current_layout_index;
        self.layouts[layout_index].regions.push(region);
        let new_region_index = self.layouts[layout_index].regions.len() - 1;
        self.select_region(new_region_index);
        self.sync_workers();
        new_region_index
    }

    /// 按几何中心建立两个大区的双向跨区链接，并自动开启跨区移动。
    pub fn link_regions(
        &mut self,
        source_region_index: usize,
        target_region_index: usize,
    ) -> Option<(Direction, Option<usize>)> {
        self.ensure_valid_indices();
        let layout_index = self.current_layout_index;
        let link_result = link_regions_auto(
            &mut self.layouts[layout_index].regions,
            source_region_index,
            target_region_index,
        );
        if let Some((direction, _)) = link_result {
            self.cross_region = true;
            self.sync_workers();
            let source_name = self.layouts[layout_index].regions[source_region_index]
                .name
                .clone();
            let target_name = self.layouts[layout_index].regions[target_region_index]
                .name
                .clone();
            self.emit_status(format!(
                "已双向链接：{source_name} —{}→ {target_name}",
                direction.zh_label()
            ));
        }
        link_result
    }

    /// 清除指定大区的所有出边与入边链接；索引越界返回 `false`。
    pub fn clear_region_links(&mut self, region_index: usize) -> bool {
        self.ensure_valid_indices();
        let layout_index = self.current_layout_index;
        if region_index >= self.layouts[layout_index].regions.len() {
            return false;
        }
        let region_name = self.layouts[layout_index].regions[region_index]
            .name
            .clone();
        model_clear_region_links(&mut self.layouts[layout_index].regions, region_index);
        let message = tr_fmt(self.ui_language, "link_cleared", &[("name", &region_name)]);
        self.emit_status(message);
        true
    }

    pub fn set_cross_region(&mut self, enabled: bool) {
        self.cross_region = enabled;
        let message = tr(
            self.ui_language,
            if enabled { "cross_on" } else { "cross_off" },
        )
        .to_string();
        self.emit_status(message);
    }

    /// 设置参考截图尺寸（`None` 或含 0 时按目标分辨率 1:1 映射）。
    pub fn set_image_size(&mut self, image_size: Option<(u32, u32)>) {
        self.image_size = image_size.filter(|&(width, height)| width > 0 && height > 0);
        self.refresh_overlay();
        self.sync_workers();
    }

    /// 计算当前选中格子映射后的屏幕绝对坐标（不移动真实光标）。
    pub fn current_screen_point(&self) -> Option<(i32, i32)> {
        let layout = self.current_layout();
        let region = self.current_region();
        let cell_point = region.cell_point(self.cell_index);
        Some(layout.image_to_screen(cell_point[0], cell_point[1], self.image_size))
    }

    /// 按 `(delta_col, delta_row)` 步进格子；处于移鼠激活态时同步平滑移动系统光标。
    pub fn step(&mut self, delta_col: isize, delta_row: isize) -> StepOutcome {
        let outcome = step_navigation(
            &self.current_layout().regions,
            self.current_region_index,
            self.cell_index,
            self.cross_region,
            delta_col,
            delta_row,
        );
        if let StepOutcome::Moved {
            region_idx,
            cell_index,
            switched_region,
        } = outcome
        {
            self.current_region_index = region_idx;
            self.cell_index = cell_index;
            if switched_region {
                self.refresh_overlay();
                let region_name = self.current_region().name.clone();
                if let Some(ref callbacks) = self.callbacks {
                    callbacks.on_region_selected(self.current_region_index, &region_name);
                }
            }
            if let Some((screen_x, screen_y)) = self.current_screen_point() {
                if self.mouse_active {
                    platform::send_cursor_with_config(screen_x, screen_y, self.mouse_motion);
                }
                if let Some(ref callbacks) = self.callbacks {
                    callbacks.on_cell_moved(
                        self.current_region_index,
                        self.cell_index,
                        screen_x,
                        screen_y,
                    );
                }
                let status = format!(
                    "{}/{}  #{}  屏({screen_x},{screen_y})",
                    self.current_layout().name,
                    self.current_region().name,
                    self.cell_index
                );
                self.emit_status(status);
            }
        }
        outcome
    }

    /// 显式将系统光标平滑移动到当前选中格子并返回目标屏幕坐标。
    pub fn move_to_current(&mut self) -> Option<(i32, i32)> {
        let (screen_x, screen_y) = self.current_screen_point()?;
        self.cell_index %= self.current_region().cell_count();
        platform::send_cursor_with_config(screen_x, screen_y, self.mouse_motion);
        if !self.mouse_active && self.overlay_active {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_cell_moved(
                self.current_region_index,
                self.cell_index,
                screen_x,
                screen_y,
            );
        }
        let status = format!(
            "{}/{}  #{}  屏({screen_x},{screen_y})",
            self.current_layout().name,
            self.current_region().name,
            self.cell_index
        );
        self.emit_status(status);
        Some((screen_x, screen_y))
    }

    /// 开启或关闭移鼠激活模式（同步调整进程优先级与后台线程采样频率）。
    pub fn set_mouse_active(&mut self, enabled: bool) {
        self.mouse_active = enabled;
        platform::set_process_priority(enabled);
        if enabled && self.overlay_active {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        self.sync_workers();
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_mouse_active_changed(enabled);
        }
        let message = tr(
            self.ui_language,
            if enabled {
                "mouse_status_on"
            } else {
                "mouse_status_off"
            },
        )
        .to_string();
        self.emit_status(message);
    }

    /// 开启或关闭屏幕置顶鼠标穿透辅助线。
    pub fn set_overlay(&mut self, enabled: bool) {
        self.overlay_active = enabled;
        if enabled {
            let snapshot = OverlaySnapshot::from_layout(
                self.current_layout(),
                self.current_region_index,
                self.image_size,
            );
            let overlay = self.overlay.get_or_insert_with(ScreenOverlay::new);
            overlay.show(snapshot);
        } else if let Some(ref overlay) = self.overlay {
            overlay.hide();
        }
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_overlay_changed(enabled);
        }
        let message = tr(
            self.ui_language,
            if enabled {
                "overlay_status_on"
            } else {
                "overlay_status_off"
            },
        )
        .to_string();
        self.emit_status(message);
    }

    /// 执行单次屏幕特征点色值检测；命中其他界面时自动切换，返回命中的界面索引。
    pub fn detect_layout_once(&mut self) -> Option<usize> {
        let matched_layout_index =
            match_layout_features(&self.layouts, self.current_layout_index, self.image_size)?;
        if matched_layout_index != self.current_layout_index {
            let layout_name = self.layouts[matched_layout_index].name.clone();
            self.switch_layout(matched_layout_index);
            if let Some(ref callbacks) = self.callbacks {
                callbacks.on_feature_matched(matched_layout_index, &layout_name);
            }
            let message = tr_fmt(self.ui_language, "fp_match", &[("name", &layout_name)]);
            self.emit_status(message);
        }
        Some(matched_layout_index)
    }

    /// 启动后台全局热键与特征点检测工作线程。
    pub fn start_workers(&mut self, on_wake: Arc<dyn Fn() + Send + Sync>) {
        self.stop_workers();
        let (event_sender, event_receiver) = mpsc::channel();
        let initial_state = self.worker_snapshot();
        self.workers = Some(BackgroundWorkers::start(initial_state, event_sender, on_wake));
        self.worker_receiver = Some(event_receiver);
    }

    /// 停止并回收后台工作线程。
    pub fn stop_workers(&mut self) {
        if let Some(mut workers) = self.workers.take() {
            workers.stop();
        }
        self.worker_receiver = None;
    }

    /// 非阻塞消费所有待处理的后台工作线程事件，返回处理数量。
    pub fn poll_events(&mut self) -> usize {
        let mut pending = Vec::new();
        if let Some(ref receiver) = self.worker_receiver {
            while let Ok(event) = receiver.try_recv() {
                pending.push(event);
            }
        }
        let event_count = pending.len();
        for event in pending {
            match event {
                WorkerEvent::Action(action_name) => self.dispatch_action(&action_name),
                WorkerEvent::SwitchLayout(layout_index) => {
                    let _ = self.switch_layout(layout_index);
                }
                WorkerEvent::FeatureSwitchLayout(layout_index) => {
                    if layout_index < self.layouts.len()
                        && layout_index != self.current_layout_index
                    {
                        let layout_name = self.layouts[layout_index].name.clone();
                        self.switch_layout(layout_index);
                        if let Some(ref callbacks) = self.callbacks {
                            callbacks.on_feature_matched(layout_index, &layout_name);
                        }
                        let message =
                            tr_fmt(self.ui_language, "fp_match", &[("name", &layout_name)]);
                        self.emit_status(message);
                    }
                }
            }
        }
        event_count
    }

    /// 设置界面与提示语言并持久化到 `ui_lang.json`。
    pub fn set_language(&mut self, language: UiLang) {
        self.ui_language = language;
        save_ui_lang(&self.app_dir, language);
        let message = tr(self.ui_language, "lang_switched").to_string();
        self.emit_status(message);
    }

    fn dispatch_action(&mut self, action_name: &str) {
        match action_name {
            "toggle_mouse" => {
                self.set_mouse_active(!self.mouse_active);
                return;
            }
            "toggle_overlay" => {
                self.set_overlay(!self.overlay_active);
                return;
            }
            "toggle_global_lock" => {
                self.set_global_lock(!self.global_lock);
                return;
            }
            "prev_layout" => {
                if !self.layouts.is_empty() {
                    let layout_count = self.layouts.len() as isize;
                    let previous_index =
                        (self.current_layout_index as isize - 1).rem_euclid(layout_count) as usize;
                    self.switch_layout(previous_index);
                }
                return;
            }
            "next_layout" => {
                if !self.layouts.is_empty() {
                    let layout_count = self.layouts.len() as isize;
                    let next_index =
                        (self.current_layout_index as isize + 1).rem_euclid(layout_count) as usize;
                    self.switch_layout(next_index);
                }
                return;
            }
            _ => {}
        }

        if !self.mouse_active {
            return;
        }

        match action_name {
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
                let region_count = self.current_layout().regions.len();
                if region_count > 0 {
                    let next_region_index = (self.current_region_index + 1) % region_count;
                    self.select_region(next_region_index);
                    let _ = self.move_to_current();
                }
            }
            "prev_region" => {
                let region_count = self.current_layout().regions.len();
                if region_count > 0 {
                    let prev_region_index =
                        (self.current_region_index + region_count - 1) % region_count;
                    self.select_region(prev_region_index);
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

    fn ensure_valid_indices(&mut self) {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        self.current_layout_index = self.current_layout_index.min(self.layouts.len() - 1);
        if self.layouts[self.current_layout_index].regions.is_empty() {
            self.layouts[self.current_layout_index]
                .regions
                .push(Region::default());
        }
        self.current_region_index = self
            .current_region_index
            .min(self.layouts[self.current_layout_index].regions.len() - 1);
        if self.hotkeys.is_empty() {
            self.hotkeys = default_hotkeys();
        }
    }

    fn worker_snapshot(&self) -> WorkerSharedState {
        WorkerSharedState {
            layouts: self.layouts.clone(),
            layout_i: self.current_layout_index,
            hotkeys: self.hotkeys.clone(),
            mouse_on: self.mouse_active,
            capturing: self.capturing_suppressed,
            img_size: self.image_size,
        }
    }

    fn sync_workers(&self) {
        if let Some(ref workers) = self.workers {
            workers.sync_state(self.worker_snapshot());
        }
    }

    pub(crate) fn refresh_overlay(&self) {
        if self.overlay_active {
            if let Some(ref overlay) = self.overlay {
                let snapshot = OverlaySnapshot::from_layout(
                    self.current_layout(),
                    self.current_region_index,
                    self.image_size,
                );
                overlay.show(snapshot);
            }
        }
    }

    fn emit_status(&mut self, message: String) {
        if let Some(ref callbacks) = self.callbacks {
            callbacks.on_status(&message);
        }
        self.last_status = message;
    }
}

#[cfg(feature = "gui")]
impl BagbuddyEngine {
    pub(crate) fn layouts_mut(&mut self) -> &mut Vec<Layout> {
        &mut self.layouts
    }

    pub(crate) fn cur_layout_mut(&mut self) -> &mut Layout {
        self.ensure_valid_indices();
        let layout_index = self.current_layout_index;
        &mut self.layouts[layout_index]
    }

    pub(crate) fn cur_region_mut(&mut self) -> &mut Region {
        self.ensure_valid_indices();
        let layout_index = self.current_layout_index;
        let region_index = self.current_region_index;
        &mut self.layouts[layout_index].regions[region_index]
    }

    pub(crate) fn hotkeys_mut(&mut self) -> &mut BTreeMap<String, String> {
        &mut self.hotkeys
    }

    pub(crate) fn set_status(&mut self, message: impl Into<String>) {
        self.emit_status(message.into());
    }

    pub(crate) fn set_capturing_suppressed(&mut self, suppressed: bool) {
        self.capturing_suppressed = suppressed;
    }

    pub(crate) fn set_cell_index(&mut self, cell_index: usize) {
        self.cell_index = cell_index;
    }

    pub(crate) fn sync_workers_now(&self) {
        self.sync_workers();
    }

    pub(crate) fn try_recv_worker_event(&self) -> Option<WorkerEvent> {
        self.worker_receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
    }

    pub(crate) fn dup_layout(&mut self) {
        let mut duplicated_layout = self.current_layout().clone();
        duplicated_layout.name = format!("{} 副本", duplicated_layout.name);
        duplicated_layout.switch_key.clear();
        self.layouts.push(duplicated_layout);
        self.current_layout_index = self.layouts.len() - 1;
        self.current_region_index = 0;
        self.cell_index = 0;
        self.refresh_overlay();
        self.sync_workers();
    }

    pub(crate) fn del_layout(&mut self) -> bool {
        if self.layouts.len() <= 1 {
            return false;
        }
        self.layouts.remove(self.current_layout_index);
        self.current_layout_index = self.current_layout_index.min(self.layouts.len() - 1);
        self.current_region_index = 0;
        self.cell_index = 0;
        self.refresh_overlay();
        self.sync_workers();
        true
    }

    pub(crate) fn select_region_with_autofill(&mut self, region_index: usize) -> bool {
        let region_count = self.current_layout().regions.len();
        if region_count == 0 {
            return false;
        }
        self.current_region_index = region_index % region_count;
        self.cell_index = 0;
        self.cur_region_mut().auto_fill_cell_size();
        self.refresh_overlay();
        true
    }

    pub(crate) fn add_region_derived(&mut self) {
        self.ensure_valid_indices();
        let image_size = self.image_size;
        let current_region_index = self.current_region_index;
        let layout_index = self.current_layout_index;
        let layout = &mut self.layouts[layout_index];
        let next_region_number = layout.regions.len() + 1;
        let base_region =
            layout.regions[current_region_index.min(layout.regions.len() - 1)].clone();
        let mut new_region = Region {
            name: format!("区域{next_region_number}"),
            rx1: base_region.rx1 + 30.0,
            ry1: base_region.ry1 + 30.0,
            rx2: base_region.rx2 + 30.0,
            ry2: base_region.ry2 + 30.0,
            cols: base_region.cols,
            rows: base_region.rows,
            cell_w: base_region.cell_w,
            cell_h: base_region.cell_h,
            origin: base_region.origin,
            locked: false,
            link_left: None,
            link_right: None,
            link_up: None,
            link_down: None,
        };
        if image_size.is_some() {
            new_region.normalize_rect(image_size);
        }
        new_region.auto_fill_cell_size();
        layout.regions.push(new_region);
        self.current_region_index = layout.regions.len() - 1;
        self.cell_index = 0;
        self.refresh_overlay();
    }

    pub(crate) fn dup_region(&mut self) {
        self.ensure_valid_indices();
        let current_region_index = self.current_region_index;
        let layout_index = self.current_layout_index;
        let layout = &mut self.layouts[layout_index];
        let mut duplicated_region =
            layout.regions[current_region_index.min(layout.regions.len() - 1)].clone();
        duplicated_region.name = format!("{} 副本", duplicated_region.name);
        duplicated_region.rx1 += 20.0;
        duplicated_region.ry1 += 20.0;
        duplicated_region.rx2 += 20.0;
        duplicated_region.ry2 += 20.0;
        duplicated_region.link_left = None;
        duplicated_region.link_right = None;
        duplicated_region.link_up = None;
        duplicated_region.link_down = None;
        layout.regions.push(duplicated_region);
        self.current_region_index = layout.regions.len() - 1;
        self.cell_index = 0;
        self.refresh_overlay();
    }

    pub(crate) fn del_region_at(&mut self, region_index: usize) -> bool {
        let region_count = self.current_layout().regions.len();
        if region_count <= 1 || region_index >= region_count {
            return false;
        }
        let layout_index = self.current_layout_index;
        let layout = &mut self.layouts[layout_index];
        layout.regions.remove(region_index);
        crate::model::fix_region_links(&mut layout.regions, Some(region_index));
        let remaining_count = layout.regions.len();
        if self.current_region_index > region_index {
            self.current_region_index -= 1;
        } else if self.current_region_index == region_index {
            self.current_region_index = region_index.min(remaining_count - 1);
        }
        self.current_region_index = self.current_region_index.min(remaining_count - 1);
        self.cell_index = 0;
        self.refresh_overlay();
        true
    }

    pub(crate) fn rename_layout(&mut self, layout_index: usize, new_name: String) -> bool {
        if let Some(layout) = self.layouts.get_mut(layout_index) {
            layout.name = new_name.clone();
            let message = tr_fmt(self.ui_language, "renamed", &[("name", &new_name)]);
            self.emit_status(message);
            self.refresh_overlay();
            self.sync_workers();
            true
        } else {
            false
        }
    }

    pub(crate) fn rename_region(&mut self, region_index: usize, new_name: String) -> bool {
        if let Some(region) = self.cur_layout_mut().regions.get_mut(region_index) {
            region.name = new_name;
            self.refresh_overlay();
            true
        } else {
            false
        }
    }

    pub(crate) fn set_layout_feature_points(
        &mut self,
        layout_index: usize,
        feature_points: Vec<crate::model::FeaturePoint>,
    ) -> Option<(String, usize)> {
        let layout = self.layouts.get_mut(layout_index)?;
        layout.feature_points = feature_points
            .into_iter()
            .map(|feature_point| feature_point.normalized())
            .collect();
        let point_count = layout.feature_points.len();
        let layout_name = layout.name.clone();
        self.sync_workers();
        Some((layout_name, point_count))
    }

    pub(crate) fn set_all_hotkeys(
        &mut self,
        hotkeys: BTreeMap<String, String>,
        layout_switch_keys: Vec<String>,
    ) {
        self.hotkeys = hotkeys;
        for (layout_index, raw_key_symbol) in layout_switch_keys.into_iter().enumerate() {
            if let Some(layout) = self.layouts.get_mut(layout_index) {
                layout.switch_key = norm_keysym(&raw_key_symbol);
            }
        }
        self.sync_workers();
    }

    pub(crate) fn save_profile_as(&mut self, profile_name: &str) -> Result<String, String> {
        let safe_name = config::safe_config_name(profile_name);
        self.active_config = safe_name.clone();
        let payload = self.profile_payload();
        config::save_profile(&self.app_dir, &safe_name, &payload)?;
        let message = tr_fmt(self.ui_language, "cfg_saved_as", &[("name", &safe_name)]);
        self.emit_status(message);
        Ok(safe_name)
    }

    pub(crate) fn create_new_profile(&mut self, profile_name: &str) -> Result<(), String> {
        let safe_name = config::safe_config_name(profile_name);
        let payload = ProfileConfig {
            layouts: vec![Layout::default()],
            hotkeys: default_hotkeys(),
            cross_region: false,
            mouse_motion: MouseMotionConfig::default(),
        };
        config::save_profile(&self.app_dir, &safe_name, &payload)?;
        self.load_profile(&safe_name)
    }

    pub(crate) fn delete_profile_by_name(
        &mut self,
        profile_name: &str,
    ) -> Result<Vec<String>, String> {
        config::delete_profile(&self.app_dir, profile_name)?;
        let remaining_profiles = config::list_config_names(&self.app_dir);
        if let Some(first_profile) = remaining_profiles.first() {
            let _ = self.load_profile(first_profile);
        }
        Ok(remaining_profiles)
    }
}

impl Drop for BagbuddyEngine {
    fn drop(&mut self) {
        self.stop_workers();
        if let Some(ref overlay) = self.overlay {
            overlay.hide();
        }
        if self.mouse_active {
            platform::set_process_priority(false);
        }
    }
}
