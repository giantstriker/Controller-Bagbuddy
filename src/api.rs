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
use crate::workers::{match_layout_features, BackgroundWorkers, WorkerEvent, WorkerSharedState};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// 外部宿主嵌入 `BagbuddyEngine` 时可选实现的事件回调接口（所有方法默认空实现）。
pub trait BagbuddyCallbacks: Send + Sync {
    fn on_layout_switched(&self, _layout_idx: usize, _layout_name: &str) {}
    fn on_region_selected(&self, _region_idx: usize, _region_name: &str) {}
    fn on_cell_moved(
        &self,
        _region_idx: usize,
        _cell_index: usize,
        _screen_x: i32,
        _screen_y: i32,
    ) {
    }
    fn on_mouse_active_changed(&self, _active: bool) {}
    fn on_overlay_changed(&self, _visible: bool) {}
    fn on_feature_matched(&self, _layout_idx: usize, _layout_name: &str) {}
    fn on_status(&self, _message: &str) {}
}

/// 无头背包网格导航引擎。
pub struct BagbuddyEngine {
    app_dir: PathBuf,
    ui_lang: UiLang,
    active_config: String,
    layouts: Vec<Layout>,
    layout_i: usize,
    cur: usize,
    cell_index: usize,
    hotkeys: BTreeMap<String, String>,
    cross_region: bool,
    global_lock: bool,
    mouse_on: bool,
    overlay_on: bool,
    img_size: Option<(u32, u32)>,
    capturing_suppressed: bool,
    // Lazily initialized on first set_overlay(true) to avoid spawning a Win32 thread in headless mode.
    overlay: Option<ScreenOverlay>,
    workers: Option<BackgroundWorkers>,
    worker_rx: Option<Receiver<WorkerEvent>>,
    callbacks: Option<Arc<dyn BagbuddyCallbacks>>,
    last_status: String,
}

impl BagbuddyEngine {
    /// 从配置目录初始化引擎（自动迁移旧配置并加载当前激活配置）。
    pub fn new(app_dir: impl Into<PathBuf>) -> Self {
        let app_dir = app_dir.into();
        let ui_lang = load_ui_lang(&app_dir);
        let (active_config, profile) = config::load_active_profile(&app_dir);
        Self::from_parts(app_dir, ui_lang, active_config, profile)
    }

    /// 从内存 JSON 字符串构造引擎（不触盘，适合嵌入与单元测试）。
    pub fn from_json(json: &str) -> Result<Self, String> {
        let parsed: ProfileConfig = serde_json::from_str(json).map_err(|e| e.to_string())?;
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
        ui_lang: UiLang,
        active_config: String,
        profile: ProfileConfig,
    ) -> Self {
        let normalized = profile.normalized();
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
            capturing_suppressed: false,
            overlay: None,
            workers: None,
            worker_rx: None,
            callbacks: None,
            last_status: tr(ui_lang, "status_load").to_string(),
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
        self.ui_lang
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
        let msg = tr(self.ui_lang, if locked { "lock_on" } else { "lock_off" }).to_string();
        self.emit_status(msg);
    }

    pub fn is_mouse_active(&self) -> bool {
        self.mouse_on
    }

    pub fn is_overlay_active(&self) -> bool {
        self.overlay_on
    }

    pub fn image_size(&self) -> Option<(u32, u32)> {
        self.img_size
    }

    pub fn hotkeys(&self) -> &BTreeMap<String, String> {
        &self.hotkeys
    }

    /// 更新指定动作的热键绑定（空字符串表示清空）并同步给后台线程。
    pub fn set_hotkey(&mut self, action: &str, keysym: &str) {
        let val = if keysym.trim().is_empty() {
            String::new()
        } else {
            norm_keysym(keysym)
        };
        self.hotkeys.insert(action.to_string(), val);
        self.sync_workers();
    }

    pub fn profile_payload(&self) -> ProfileConfig {
        ProfileConfig {
            layouts: self.layouts.clone(),
            hotkeys: self.hotkeys.clone(),
            cross_region: self.cross_region,
        }
    }

    pub fn export_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.profile_payload()).map_err(|e| e.to_string())
    }

    /// 按名称加载磁盘上的配置文件并重置当前界面/大区/格子索引。
    pub fn load_profile(&mut self, name: &str) -> Result<(), String> {
        let safe = config::safe_config_name(name);
        let profile = config::load_profile(&self.app_dir, &safe)?;
        self.active_config = safe.clone();
        self.layouts = profile.layouts;
        self.layout_i = 0;
        self.cur = 0;
        self.cell_index = 0;
        self.hotkeys = profile.hotkeys;
        self.cross_region = profile.cross_region;
        config::write_active_config_name(&self.app_dir, &safe);
        self.ensure_valid_indices();
        self.refresh_overlay();
        self.sync_workers();
        let msg = tr_fmt(self.ui_lang, "cfg_switched", &[("name", &safe)]);
        self.emit_status(msg);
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
        self.layout_i
    }

    pub fn current_layout(&self) -> &Layout {
        &self.layouts[self.layout_i.min(self.layouts.len().saturating_sub(1))]
    }

    /// 切换到指定索引的背包界面；索引越界返回 `false`。
    pub fn switch_layout(&mut self, idx: usize) -> bool {
        if idx >= self.layouts.len() {
            return false;
        }
        self.layout_i = idx;
        self.cur = 0;
        self.cell_index = 0;
        self.ensure_valid_indices();
        let name = self.current_layout().name.clone();
        let key = pretty_key(&self.current_layout().switch_key);
        self.refresh_overlay();
        self.sync_workers();
        if let Some(ref cb) = self.callbacks {
            cb.on_layout_switched(self.layout_i, &name);
        }
        let msg = tr_fmt(self.ui_lang, "layout_cur", &[("name", &name), ("key", &key)]);
        self.emit_status(msg);
        true
    }

    /// 追加并切换到新界面（自动归一化），返回新索引。
    pub fn add_layout(&mut self, layout: Layout) -> usize {
        self.layouts.push(layout.normalized());
        let idx = self.layouts.len() - 1;
        self.switch_layout(idx);
        idx
    }

    pub fn regions(&self) -> &[Region] {
        &self.current_layout().regions
    }

    pub fn current_region_index(&self) -> usize {
        self.cur
    }

    pub fn current_cell_index(&self) -> usize {
        self.cell_index
    }

    pub fn current_region(&self) -> &Region {
        let lay = self.current_layout();
        &lay.regions[self.cur.min(lay.regions.len().saturating_sub(1))]
    }

    /// 选中当前界面下的指定大区并重置格子索引为 0；索引越界返回 `false`。
    pub fn select_region(&mut self, idx: usize) -> bool {
        if idx >= self.current_layout().regions.len() {
            return false;
        }
        self.cur = idx;
        self.cell_index = 0;
        let name = self.current_region().name.clone();
        self.refresh_overlay();
        if let Some(ref cb) = self.callbacks {
            cb.on_region_selected(self.cur, &name);
        }
        self.emit_status(format!("{}/{}", self.current_layout().name, name));
        true
    }

    /// 向当前界面追加大区并自动选中，返回新索引。
    pub fn add_region(&mut self, mut region: Region) -> usize {
        if self.img_size.is_some() {
            region.normalize_rect(self.img_size);
        }
        if region.cell_w.trim().is_empty() || region.cell_h.trim().is_empty() {
            region.auto_fill_cell_size();
        }
        self.ensure_valid_indices();
        let li = self.layout_i;
        self.layouts[li].regions.push(region);
        let idx = self.layouts[li].regions.len() - 1;
        self.select_region(idx);
        self.sync_workers();
        idx
    }

    /// 按几何中心建立两个大区的双向跨区链接，并自动开启跨区移动。
    pub fn link_regions(&mut self, src: usize, dst: usize) -> Option<(Direction, Option<usize>)> {
        self.ensure_valid_indices();
        let li = self.layout_i;
        let res = link_regions_auto(&mut self.layouts[li].regions, src, dst);
        if let Some((dir, _)) = res {
            self.cross_region = true;
            self.sync_workers();
            let a_name = self.layouts[li].regions[src].name.clone();
            let b_name = self.layouts[li].regions[dst].name.clone();
            self.emit_status(format!("已双向链接：{a_name} —{}→ {b_name}", dir.zh_label()));
        }
        res
    }

    /// 清除指定大区的所有出边与入边链接；索引越界返回 `false`。
    pub fn clear_region_links(&mut self, idx: usize) -> bool {
        self.ensure_valid_indices();
        let li = self.layout_i;
        if idx >= self.layouts[li].regions.len() {
            return false;
        }
        let name = self.layouts[li].regions[idx].name.clone();
        model_clear_region_links(&mut self.layouts[li].regions, idx);
        let msg = tr_fmt(self.ui_lang, "link_cleared", &[("name", &name)]);
        self.emit_status(msg);
        true
    }

    pub fn set_cross_region(&mut self, on: bool) {
        self.cross_region = on;
        let msg = tr(self.ui_lang, if on { "cross_on" } else { "cross_off" }).to_string();
        self.emit_status(msg);
    }

    /// 设置参考截图尺寸（`None` 或含 0 时按目标分辨率 1:1 映射）。
    pub fn set_image_size(&mut self, size: Option<(u32, u32)>) {
        self.img_size = size.filter(|&(w, h)| w > 0 && h > 0);
        self.refresh_overlay();
        self.sync_workers();
    }

    /// 计算当前选中格子映射后的屏幕绝对坐标（不移动真实光标）。
    pub fn current_screen_point(&self) -> Option<(i32, i32)> {
        let lay = self.current_layout();
        let reg = self.current_region();
        let pt = reg.cell_point(self.cell_index);
        Some(lay.image_to_screen(pt[0], pt[1], self.img_size))
    }

    /// 按 `(dcol, drow)` 步进格子；处于移鼠激活态时同步平滑移动系统光标。
    pub fn step(&mut self, dcol: isize, drow: isize) -> StepOutcome {
        let outcome = step_navigation(
            &self.current_layout().regions,
            self.cur,
            self.cell_index,
            self.cross_region,
            dcol,
            drow,
        );
        if let StepOutcome::Moved {
            region_idx,
            cell_index,
            switched_region,
        } = outcome
        {
            self.cur = region_idx;
            self.cell_index = cell_index;
            if switched_region {
                self.refresh_overlay();
                let reg_name = self.current_region().name.clone();
                if let Some(ref cb) = self.callbacks {
                    cb.on_region_selected(self.cur, &reg_name);
                }
            }
            if let Some((sx, sy)) = self.current_screen_point() {
                if self.mouse_on {
                    platform::send_cursor(sx, sy);
                }
                if let Some(ref cb) = self.callbacks {
                    cb.on_cell_moved(self.cur, self.cell_index, sx, sy);
                }
                let status = format!(
                    "{}/{}  #{}  屏({sx},{sy})",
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
        let (sx, sy) = self.current_screen_point()?;
        self.cell_index %= self.current_region().cell_count();
        platform::send_cursor(sx, sy);
        if !self.mouse_on && self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        if let Some(ref cb) = self.callbacks {
            cb.on_cell_moved(self.cur, self.cell_index, sx, sy);
        }
        let status = format!(
            "{}/{}  #{}  屏({sx},{sy})",
            self.current_layout().name,
            self.current_region().name,
            self.cell_index
        );
        self.emit_status(status);
        Some((sx, sy))
    }

    /// 开启或关闭移鼠激活模式（同步调整进程优先级与后台线程采样频率）。
    pub fn set_mouse_active(&mut self, on: bool) {
        self.mouse_on = on;
        platform::set_process_priority(on);
        if on && self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                overlay.pin_top();
            }
        }
        self.sync_workers();
        if let Some(ref cb) = self.callbacks {
            cb.on_mouse_active_changed(on);
        }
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

    /// 开启或关闭屏幕置顶鼠标穿透辅助线。
    pub fn set_overlay(&mut self, on: bool) {
        self.overlay_on = on;
        if on {
            let snap = OverlaySnapshot::from_layout(self.current_layout(), self.cur, self.img_size);
            let overlay = self.overlay.get_or_insert_with(ScreenOverlay::new);
            overlay.show(snap);
        } else if let Some(ref overlay) = self.overlay {
            overlay.hide();
        }
        if let Some(ref cb) = self.callbacks {
            cb.on_overlay_changed(on);
        }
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

    /// 执行单次屏幕特征点色值检测；命中其他界面时自动切换，返回命中的界面索引。
    pub fn detect_layout_once(&mut self) -> Option<usize> {
        let chosen = match_layout_features(&self.layouts, self.layout_i, self.img_size)?;
        if chosen != self.layout_i {
            let name = self.layouts[chosen].name.clone();
            self.switch_layout(chosen);
            if let Some(ref cb) = self.callbacks {
                cb.on_feature_matched(chosen, &name);
            }
            let msg = tr_fmt(self.ui_lang, "fp_match", &[("name", &name)]);
            self.emit_status(msg);
        }
        Some(chosen)
    }

    /// 启动后台全局热键与特征点检测工作线程。
    pub fn start_workers(&mut self, wake_cb: Arc<dyn Fn() + Send + Sync>) {
        self.stop_workers();
        let (tx, rx) = mpsc::channel();
        let initial = self.worker_snapshot();
        self.workers = Some(BackgroundWorkers::start(initial, tx, wake_cb));
        self.worker_rx = Some(rx);
    }

    /// 停止并回收后台工作线程。
    pub fn stop_workers(&mut self) {
        if let Some(mut w) = self.workers.take() {
            w.stop();
        }
        self.worker_rx = None;
    }

    /// 非阻塞消费所有待处理的后台工作线程事件，返回处理数量。
    pub fn poll_events(&mut self) -> usize {
        let mut pending = Vec::new();
        if let Some(ref rx) = self.worker_rx {
            while let Ok(ev) = rx.try_recv() {
                pending.push(ev);
            }
        }
        let count = pending.len();
        for ev in pending {
            match ev {
                WorkerEvent::Action(act) => self.dispatch_action(&act),
                WorkerEvent::SwitchLayout(idx) => {
                    let _ = self.switch_layout(idx);
                }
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
        count
    }

    /// 设置界面与提示语言并持久化到 `ui_lang.json`。
    pub fn set_language(&mut self, lang: UiLang) {
        self.ui_lang = lang;
        save_ui_lang(&self.app_dir, lang);
        let msg = tr(self.ui_lang, "lang_switched").to_string();
        self.emit_status(msg);
    }

    fn dispatch_action(&mut self, act: &str) {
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

        if !self.mouse_on {
            return;
        }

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

    fn ensure_valid_indices(&mut self) {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        self.layout_i = self.layout_i.min(self.layouts.len() - 1);
        if self.layouts[self.layout_i].regions.is_empty() {
            self.layouts[self.layout_i].regions.push(Region::default());
        }
        self.cur = self.cur.min(self.layouts[self.layout_i].regions.len() - 1);
        if self.hotkeys.is_empty() {
            self.hotkeys = default_hotkeys();
        }
    }

    fn worker_snapshot(&self) -> WorkerSharedState {
        WorkerSharedState {
            layouts: self.layouts.clone(),
            layout_i: self.layout_i,
            hotkeys: self.hotkeys.clone(),
            mouse_on: self.mouse_on,
            capturing: self.capturing_suppressed,
            img_size: self.img_size,
        }
    }

    fn sync_workers(&self) {
        if let Some(ref workers) = self.workers {
            workers.sync_state(self.worker_snapshot());
        }
    }

    pub(crate) fn refresh_overlay(&self) {
        if self.overlay_on {
            if let Some(ref overlay) = self.overlay {
                let snap =
                    OverlaySnapshot::from_layout(self.current_layout(), self.cur, self.img_size);
                overlay.show(snap);
            }
        }
    }

    fn emit_status(&mut self, msg: String) {
        if let Some(ref cb) = self.callbacks {
            cb.on_status(&msg);
        }
        self.last_status = msg;
    }
}

#[cfg(feature = "gui")]
impl BagbuddyEngine {
    pub(crate) fn layouts_mut(&mut self) -> &mut Vec<Layout> {
        &mut self.layouts
    }

    pub(crate) fn cur_layout_mut(&mut self) -> &mut Layout {
        self.ensure_valid_indices();
        let idx = self.layout_i;
        &mut self.layouts[idx]
    }

    pub(crate) fn cur_region_mut(&mut self) -> &mut Region {
        self.ensure_valid_indices();
        let li = self.layout_i;
        let ri = self.cur;
        &mut self.layouts[li].regions[ri]
    }

    pub(crate) fn hotkeys_mut(&mut self) -> &mut BTreeMap<String, String> {
        &mut self.hotkeys
    }

    pub(crate) fn set_status(&mut self, msg: impl Into<String>) {
        self.emit_status(msg.into());
    }

    pub(crate) fn set_capturing_suppressed(&mut self, suppressed: bool) {
        self.capturing_suppressed = suppressed;
    }

    pub(crate) fn set_cell_index(&mut self, idx: usize) {
        self.cell_index = idx;
    }

    pub(crate) fn sync_workers_now(&self) {
        self.sync_workers();
    }

    pub(crate) fn try_recv_worker_event(&self) -> Option<WorkerEvent> {
        self.worker_rx.as_ref().and_then(|rx| rx.try_recv().ok())
    }

    pub(crate) fn dup_layout(&mut self) {
        let mut copy = self.current_layout().clone();
        copy.name = format!("{} 副本", copy.name);
        copy.switch_key.clear();
        self.layouts.push(copy);
        self.layout_i = self.layouts.len() - 1;
        self.cur = 0;
        self.cell_index = 0;
        self.refresh_overlay();
        self.sync_workers();
    }

    pub(crate) fn del_layout(&mut self) -> bool {
        if self.layouts.len() <= 1 {
            return false;
        }
        self.layouts.remove(self.layout_i);
        self.layout_i = self.layout_i.min(self.layouts.len() - 1);
        self.cur = 0;
        self.cell_index = 0;
        self.refresh_overlay();
        self.sync_workers();
        true
    }

    pub(crate) fn select_region_with_autofill(&mut self, idx: usize) -> bool {
        let n = self.current_layout().regions.len();
        if n == 0 {
            return false;
        }
        self.cur = idx % n;
        self.cell_index = 0;
        self.cur_region_mut().auto_fill_cell_size();
        self.refresh_overlay();
        true
    }

    pub(crate) fn add_region_derived(&mut self) {
        self.ensure_valid_indices();
        let img_size = self.img_size;
        let cur = self.cur;
        let li = self.layout_i;
        let lay = &mut self.layouts[li];
        let n = lay.regions.len() + 1;
        let base = lay.regions[cur.min(lay.regions.len() - 1)].clone();
        let mut nr = Region {
            name: format!("区域{n}"),
            rx1: base.rx1 + 30.0,
            ry1: base.ry1 + 30.0,
            rx2: base.rx2 + 30.0,
            ry2: base.ry2 + 30.0,
            cols: base.cols,
            rows: base.rows,
            cell_w: base.cell_w,
            cell_h: base.cell_h,
            origin: base.origin,
            locked: false,
            link_left: None,
            link_right: None,
            link_up: None,
            link_down: None,
        };
        if img_size.is_some() {
            nr.normalize_rect(img_size);
        }
        nr.auto_fill_cell_size();
        lay.regions.push(nr);
        self.cur = lay.regions.len() - 1;
        self.cell_index = 0;
        self.refresh_overlay();
    }

    pub(crate) fn dup_region(&mut self) {
        self.ensure_valid_indices();
        let cur = self.cur;
        let li = self.layout_i;
        let lay = &mut self.layouts[li];
        let mut nr = lay.regions[cur.min(lay.regions.len() - 1)].clone();
        nr.name = format!("{} 副本", nr.name);
        nr.rx1 += 20.0;
        nr.ry1 += 20.0;
        nr.rx2 += 20.0;
        nr.ry2 += 20.0;
        nr.link_left = None;
        nr.link_right = None;
        nr.link_up = None;
        nr.link_down = None;
        lay.regions.push(nr);
        self.cur = lay.regions.len() - 1;
        self.cell_index = 0;
        self.refresh_overlay();
    }

    pub(crate) fn del_region_at(&mut self, idx: usize) -> bool {
        let n = self.current_layout().regions.len();
        if n <= 1 || idx >= n {
            return false;
        }
        let li = self.layout_i;
        let lay = &mut self.layouts[li];
        lay.regions.remove(idx);
        crate::model::fix_region_links(&mut lay.regions, Some(idx));
        let new_len = lay.regions.len();
        if self.cur > idx {
            self.cur -= 1;
        } else if self.cur == idx {
            self.cur = idx.min(new_len - 1);
        }
        self.cur = self.cur.min(new_len - 1);
        self.cell_index = 0;
        self.refresh_overlay();
        true
    }

    pub(crate) fn rename_layout(&mut self, idx: usize, name: String) -> bool {
        if let Some(lay) = self.layouts.get_mut(idx) {
            lay.name = name.clone();
            let msg = tr_fmt(self.ui_lang, "renamed", &[("name", &name)]);
            self.emit_status(msg);
            self.refresh_overlay();
            self.sync_workers();
            true
        } else {
            false
        }
    }

    pub(crate) fn rename_region(&mut self, idx: usize, name: String) -> bool {
        if let Some(r) = self.cur_layout_mut().regions.get_mut(idx) {
            r.name = name;
            self.refresh_overlay();
            true
        } else {
            false
        }
    }

    pub(crate) fn set_layout_feature_points(
        &mut self,
        layout_idx: usize,
        points: Vec<crate::model::FeaturePoint>,
    ) -> Option<(String, usize)> {
        let lay = self.layouts.get_mut(layout_idx)?;
        lay.feature_points = points.into_iter().map(|p| p.normalized()).collect();
        let n = lay.feature_points.len();
        let name = lay.name.clone();
        self.sync_workers();
        Some((name, n))
    }

    pub(crate) fn set_all_hotkeys(
        &mut self,
        keys: BTreeMap<String, String>,
        layout_keys: Vec<String>,
    ) {
        self.hotkeys = keys;
        for (i, k) in layout_keys.into_iter().enumerate() {
            if let Some(lay) = self.layouts.get_mut(i) {
                lay.switch_key = norm_keysym(&k);
            }
        }
        self.sync_workers();
    }

    pub(crate) fn save_profile_as(&mut self, name: &str) -> Result<String, String> {
        let safe = config::safe_config_name(name);
        self.active_config = safe.clone();
        let payload = self.profile_payload();
        config::save_profile(&self.app_dir, &safe, &payload)?;
        let msg = tr_fmt(self.ui_lang, "cfg_saved_as", &[("name", &safe)]);
        self.emit_status(msg);
        Ok(safe)
    }

    pub(crate) fn create_new_profile(&mut self, name: &str) -> Result<(), String> {
        let safe = config::safe_config_name(name);
        let payload = ProfileConfig {
            layouts: vec![Layout::default()],
            hotkeys: default_hotkeys(),
            cross_region: false,
        };
        config::save_profile(&self.app_dir, &safe, &payload)?;
        self.load_profile(&safe)
    }

    pub(crate) fn delete_profile_by_name(&mut self, name: &str) -> Result<Vec<String>, String> {
        config::delete_profile(&self.app_dir, name)?;
        let remain = config::list_config_names(&self.app_dir);
        if let Some(first) = remain.first() {
            let _ = self.load_profile(first);
        }
        Ok(remain)
    }
}

impl Drop for BagbuddyEngine {
    fn drop(&mut self) {
        self.stop_workers();
        if let Some(ref overlay) = self.overlay {
            overlay.hide();
        }
        if self.mouse_on {
            platform::set_process_priority(false);
        }
    }
}
