//! GUI 应用主状态与业务逻辑模块：封装 `BagbuddyApp`、界面/区域编辑、配置持久化、鼠标导航、键盘输入及 `eframe::App` 生命周期。

use crate::config;
use crate::i18n::{load_ui_lang, save_ui_lang, tr, tr_fmt, UiLang};
use crate::keys::{
    default_hotkeys, egui_key_to_keysym, is_cell_like_action, norm_keysym, pretty_key,
    vk_to_keysym,
};
use crate::model::{
    clear_region_links, compute_region, fix_region_links, link_regions_auto, parse_pos_float,
    step_navigation, FeaturePoint, Layout, ProfileConfig, Region, StepOutcome,
};
use crate::overlay::{OverlaySnapshot, ScreenOverlay};
use crate::platform;
use crate::ui;
use crate::workers::{BackgroundWorkers, WorkerEvent, WorkerSharedState};
use image::RgbImage;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use crate::ui::dialogs::{FeatureDialogState, HotkeyDialogState, LinkDialogState};
pub use crate::ui::modals::ModalDialog;

/// 按键捕获目标：功能动作热键或界面专属切换键。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureTarget {
    Hotkey(String),
    Layout(usize),
}

/// 画布鼠标左键拖拽模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    New,
    Move,
    Nw,
    Ne,
    Sw,
    Se,
}

// Poll Win32 numpad VK_NUMPAD0..=9 first because egui folds numpad digits into Num0..9.
fn poll_pressed_keysym(ctx: &egui::Context) -> Option<String> {
    if platform::IS_WINDOWS {
        for vk in 0x60u16..=0x69u16 {
            if platform::is_vk_down(vk) {
                if let Some(sym) = vk_to_keysym(vk) {
                    return Some(sym);
                }
            }
        }
    }
    ctx.input(|i| {
        for ev in &i.events {
            if let egui::Event::Key {
                key, pressed: true, ..
            } = ev
            {
                if let Some(sym) = egui_key_to_keysym(*key) {
                    return Some(sym.to_string());
                }
            }
        }
        None
    })
}

/// Controller-Bagbuddy 桌面应用主状态。
pub struct BagbuddyApp {
    pub app_dir: PathBuf,
    pub ui_lang: UiLang,

    pub active_config: String,
    pub config_combo_selected: String,
    pub config_names: Vec<String>,

    pub layouts: Vec<Layout>,
    pub layout_i: usize,
    pub cur: usize,
    pub cell_index: usize,
    pub hotkeys: BTreeMap<String, String>,
    pub cross_region: bool,

    pub global_lock: bool,
    pub draw_border: bool,
    pub mouse_on: bool,
    pub overlay_on: bool,

    pub cols_buf: String,
    pub rows_buf: String,

    pub status_text: String,

    pub image: Option<RgbImage>,
    pub texture: Option<egui::TextureHandle>,
    pub image_version: u64,
    pub loaded_texture_version: u64,

    pub canvas_scale: f64,
    pub canvas_offset_x: f64,
    pub canvas_offset_y: f64,
    pub drag_mode: Option<DragMode>,
    pub drag_start: (f64, f64),
    pub drag_orig_rect: (f64, f64, f64, f64),

    pub capturing: Option<CaptureTarget>,
    pub capture_started: Instant,
    pub capture_feedback: Option<(bool, String, Instant)>,
    pub recently_bound: Option<(CaptureTarget, Instant)>,
    pub ui_wants_keyboard: bool,

    pub feature_dlg: Option<FeatureDialogState>,
    pub link_dlg: Option<LinkDialogState>,
    pub hotkey_dlg: Option<HotkeyDialogState>,
    pub switcher_open: bool,
    pub modal: Option<ModalDialog>,

    pub overlay: ScreenOverlay,
    workers: Option<BackgroundWorkers>,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,

    last_toggle_ts: Option<Instant>,
    last_action_fire: HashMap<String, Instant>,
    last_worker_sync: Instant,
    worker_dirty: bool,
}

impl BagbuddyApp {
    /// 初始化桌面应用状态并启动后台热键/特征点检测线程。
    pub fn new(app_dir: PathBuf, cc: &eframe::CreationContext<'_>) -> Self {
        let ui_lang = load_ui_lang(&app_dir);
        let (active_config, profile) = config::load_active_profile(&app_dir);
        let config_names = config::list_config_names(&app_dir);

        let (worker_tx, worker_rx) = mpsc::channel();
        let overlay = ScreenOverlay::new();

        let first_reg = profile
            .layouts
            .first()
            .and_then(|l| l.regions.first())
            .cloned()
            .unwrap_or_default();

        let mut app = Self {
            app_dir,
            ui_lang,
            config_combo_selected: active_config.clone(),
            active_config,
            config_names,
            layouts: profile.layouts,
            layout_i: 0,
            cur: 0,
            cell_index: 0,
            hotkeys: profile.hotkeys,
            cross_region: profile.cross_region,
            global_lock: true,
            draw_border: true,
            mouse_on: false,
            overlay_on: false,
            cols_buf: first_reg.cols.to_string(),
            rows_buf: first_reg.rows.to_string(),
            status_text: tr(ui_lang, "status_load").to_string(),
            image: None,
            texture: None,
            image_version: 0,
            loaded_texture_version: 0,
            canvas_scale: 1.0,
            canvas_offset_x: 0.0,
            canvas_offset_y: 0.0,
            drag_mode: None,
            drag_start: (0.0, 0.0),
            drag_orig_rect: (0.0, 0.0, 0.0, 0.0),
            capturing: None,
            capture_started: Instant::now(),
            capture_feedback: None,
            recently_bound: None,
            ui_wants_keyboard: false,
            feature_dlg: None,
            link_dlg: None,
            hotkey_dlg: None,
            switcher_open: false,
            modal: None,
            overlay,
            workers: None,
            worker_tx,
            worker_rx,
            last_toggle_ts: None,
            last_action_fire: HashMap::new(),
            last_worker_sync: Instant::now(),
            worker_dirty: false,
        };

        let initial_state = app.worker_snapshot();
        let ctx = cc.egui_ctx.clone();
        app.workers = Some(BackgroundWorkers::start(
            initial_state,
            app.worker_tx.clone(),
            Arc::new(move || ctx.request_repaint()),
        ));
        app
    }

    pub fn img_size(&self) -> Option<(u32, u32)> {
        self.image.as_ref().map(|im| (im.width(), im.height()))
    }

    pub fn worker_snapshot(&self) -> WorkerSharedState {
        WorkerSharedState {
            layouts: self.layouts.clone(),
            layout_i: self.layout_i,
            hotkeys: self.hotkeys.clone(),
            mouse_on: self.mouse_on,
            // Pause global hotkeys while binding keys or typing in text fields/modals while inactive.
            capturing: self.capturing.is_some()
                || self
                    .hotkey_dlg
                    .as_ref()
                    .map(|d| d.waiting.is_some())
                    .unwrap_or(false)
                || (!self.mouse_on && (self.ui_wants_keyboard || self.modal.is_some())),
            img_size: self.img_size(),
        }
    }

    pub fn mark_worker_dirty(&mut self) {
        self.worker_dirty = true;
    }

    pub fn flush_worker_sync(&mut self) {
        if self.worker_dirty || self.last_worker_sync.elapsed() > Duration::from_millis(250) {
            if let Some(ref w) = self.workers {
                w.sync_state(self.worker_snapshot());
            }
            self.worker_dirty = false;
            self.last_worker_sync = Instant::now();
        }
    }

    pub fn ensure_valid_indices(&mut self) {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default());
        }
        self.layout_i = self.layout_i.min(self.layouts.len() - 1);
        if self.layouts[self.layout_i].regions.is_empty() {
            self.layouts[self.layout_i].regions.push(Region::default());
        }
        self.cur = self.cur.min(self.layouts[self.layout_i].regions.len() - 1);
    }

    pub fn cur_layout(&self) -> &Layout {
        &self.layouts[self.layout_i.min(self.layouts.len().saturating_sub(1))]
    }

    pub fn cur_layout_mut(&mut self) -> &mut Layout {
        self.ensure_valid_indices();
        let idx = self.layout_i;
        &mut self.layouts[idx]
    }

    pub fn cur_region(&self) -> &Region {
        let lay = self.cur_layout();
        &lay.regions[self.cur.min(lay.regions.len().saturating_sub(1))]
    }

    pub fn cur_region_mut(&mut self) -> &mut Region {
        self.ensure_valid_indices();
        let li = self.layout_i;
        let ri = self.cur;
        &mut self.layouts[li].regions[ri]
    }

    pub fn sync_region_buffers(&mut self) {
        self.ensure_valid_indices();
        let (cols, rows) = {
            let r = self.cur_region();
            (r.cols, r.rows)
        };
        self.cols_buf = cols.to_string();
        self.rows_buf = rows.to_string();
    }

    pub fn region_is_locked(&self) -> bool {
        if self.global_lock {
            return true;
        }
        self.cur_region().locked
    }

    pub fn set_region_locked(&mut self, idx: usize, locked: bool) {
        if self.global_lock {
            self.status_text = tr(self.ui_lang, "lock_need_global_off_chk").to_string();
        } else if let Some(r) = self.cur_layout_mut().regions.get_mut(idx) {
            r.locked = locked;
        }
    }

    pub fn apply_grid_dims_from_buffers(&mut self) {
        let old_cols = self.cur_region().cols;
        let old_rows = self.cur_region().rows;
        let new_cols = self
            .cols_buf
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&v| v > 0)
            .unwrap_or(1);
        let new_rows = self
            .rows_buf
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&v| v > 0)
            .unwrap_or(1);
        if new_cols != old_cols || new_rows != old_rows {
            let r = self.cur_region_mut();
            r.cols = new_cols;
            r.rows = new_rows;
            r.auto_fill_cell_size();
            self.refresh_overlay();
        }
    }

    pub fn set_cur_region_origin(&mut self, origin: &str) {
        self.cur_region_mut().origin = origin.to_string();
    }

    pub fn hk_suffix(&self, act: &str) -> String {
        let k = pretty_key(self.hotkeys.get(act).map(|s| s.as_str()).unwrap_or(""));
        if k.is_empty() {
            String::new()
        } else {
            format!("  [{k}]")
        }
    }

    pub fn show_alert(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.modal = Some(ModalDialog::Alert {
            title: title.into(),
            message: message.into(),
        });
    }

    pub fn open_rename_layout_modal(&mut self, idx: usize) {
        if idx >= self.layouts.len() {
            return;
        }
        self.switch_layout(idx);
        let old = self.layouts[idx].name.clone();
        self.modal = Some(ModalDialog::RenameLayout { idx, buf: old });
    }

    pub fn open_rename_region_modal(&mut self, idx: usize) {
        if idx >= self.cur_layout().regions.len() {
            return;
        }
        self.select_region(idx);
        let old = self.cur_layout().regions[idx].name.clone();
        self.modal = Some(ModalDialog::RenameRegion { idx, buf: old });
    }

    pub fn open_confirm_new_box_modal(
        &mut self,
        w: f64,
        h: f64,
        old_rect: (f64, f64, f64, f64),
    ) {
        self.modal = Some(ModalDialog::ConfirmNewBox { w, h, old_rect });
    }

    pub fn open_confirm_clear_features_modal(&mut self) {
        self.modal = Some(ModalDialog::ConfirmClearFeatures);
    }

    pub fn open_new_config_modal(&mut self) {
        self.modal = Some(ModalDialog::NewConfigInput { buf: String::new() });
    }

    pub fn open_save_as_modal(&mut self) {
        self.modal = Some(ModalDialog::SaveAsInput {
            buf: self.active_config.clone(),
        });
    }

    pub fn commit_rename_layout(&mut self, idx: usize, raw_name: &str) {
        let lang = self.ui_lang;
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(lang, "tip"), tr(lang, "name_empty"));
            return;
        }
        if let Some(lay) = self.layouts.get_mut(idx) {
            lay.name = name.clone();
            self.save_active_profile();
            self.status_text = tr_fmt(lang, "renamed", &[("name", &name)]);
            self.refresh_overlay();
            self.mark_worker_dirty();
        }
    }

    pub fn commit_rename_region(&mut self, idx: usize, raw_name: &str) {
        let lang = self.ui_lang;
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(lang, "tip"), tr(lang, "name_empty"));
            return;
        }
        if let Some(r) = self.cur_layout_mut().regions.get_mut(idx) {
            r.name = name;
            self.save_active_profile();
            self.refresh_overlay();
        }
    }

    pub fn confirm_new_box(
        &mut self,
        ok: bool,
        w: f64,
        h: f64,
        old_rect: (f64, f64, f64, f64),
    ) {
        let lang = self.ui_lang;
        if ok {
            self.cur_region_mut().auto_fill_cell_size();
            self.status_text = tr_fmt(
                lang,
                "box_ok",
                &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
            );
        } else {
            self.cur_region_mut()
                .set_rect(old_rect.0, old_rect.1, old_rect.2, old_rect.3);
            self.status_text = tr(lang, "box_cancel").to_string();
        }
        self.refresh_overlay();
    }

    pub fn clear_feature_dialog_draft(&mut self) {
        if let Some(ref mut dlg) = self.feature_dlg {
            dlg.points.clear();
            dlg.selected = None;
        }
    }

    pub fn commit_feature_points(
        &mut self,
        layout_idx: usize,
        mut points: Vec<FeaturePoint>,
        tol: u8,
    ) {
        let lang = self.ui_lang;
        for p in &mut points {
            p.tol = tol;
        }
        if let Some(lay) = self.layouts.get_mut(layout_idx) {
            lay.feature_points = points.into_iter().map(|p| p.normalized()).collect();
            let n = lay.feature_points.len();
            let name = lay.name.clone();
            self.save_active_profile();
            self.status_text = if n > 0 {
                tr_fmt(lang, "fp_saved", &[("name", &name), ("n", &n.to_string())])
            } else {
                tr_fmt(lang, "fp_cleared", &[("name", &name)])
            };
            self.mark_worker_dirty();
        }
    }

    pub fn commit_hotkey_dialog(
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
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn request_switch_config(&mut self, target: &str) {
        let lang = self.ui_lang;
        let target = target.trim().to_string();
        if target == self.active_config {
            self.modal = Some(ModalDialog::SwitchConfigInput {
                buf: self.active_config.clone(),
            });
        } else if !self.config_names.contains(&target) {
            let msg = tr_fmt(lang, "cfg_missing", &[("name", &target)]);
            self.config_combo_selected = self.active_config.clone();
            self.show_alert(tr(lang, "tip"), msg);
        } else {
            self.modal = Some(ModalDialog::ConfirmSwitchSave { target });
        }
    }

    pub fn request_switch_config_from_input(&mut self, raw: &str) {
        let lang = self.ui_lang;
        let target = config::safe_config_name(raw);
        if target == self.active_config {
            return;
        }
        if !self.config_names.contains(&target) {
            let msg = tr_fmt(lang, "cfg_missing", &[("name", &target)]);
            self.show_alert(tr(lang, "tip"), msg);
        } else {
            self.modal = Some(ModalDialog::ConfirmSwitchSave { target });
        }
    }

    pub fn request_new_config_name(&mut self, raw: &str) {
        let lang = self.ui_lang;
        let safe = config::safe_config_name(raw);
        if config::config_path(&self.app_dir, &safe).is_file() {
            let msg = tr_fmt(lang, "cfg_exists", &[("name", &safe)]);
            self.show_alert(tr(lang, "tip"), msg);
        } else {
            self.modal = Some(ModalDialog::ConfirmNewSave { new_name: safe });
        }
    }

    pub fn request_save_as_name(&mut self, raw: &str) {
        let safe = config::safe_config_name(raw);
        if safe != self.active_config && config::config_path(&self.app_dir, &safe).is_file() {
            self.modal = Some(ModalDialog::ConfirmSaveAsOverwrite { new_name: safe });
        } else {
            self.perform_save_as(&safe);
        }
    }

    pub fn request_delete_config(&mut self) {
        let lang = self.ui_lang;
        let names = config::list_config_names(&self.app_dir);
        if names.len() <= 1 {
            self.show_alert(tr(lang, "tip"), tr(lang, "cfg_del_last"));
        } else {
            self.modal = Some(ModalDialog::ConfirmDeleteConfig {
                name: self.active_config.clone(),
            });
        }
    }

    pub fn toggle_language(&mut self) {
        self.ui_lang = self.ui_lang.toggle();
        save_ui_lang(&self.app_dir, self.ui_lang);
        self.status_text = tr(self.ui_lang, "lang_switched").to_string();
    }

    pub fn refresh_overlay(&self) {
        if self.overlay_on {
            let snap = OverlaySnapshot::from_layout(self.cur_layout(), self.cur, self.img_size());
            self.overlay.show(snap);
        }
    }

    pub fn set_overlay(&mut self, on: bool) {
        self.overlay_on = on;
        if on {
            let snap = OverlaySnapshot::from_layout(self.cur_layout(), self.cur, self.img_size());
            self.overlay.show(snap);
        } else {
            self.overlay.hide();
        }
    }

    pub fn toggle_overlay(&mut self) {
        let next = !self.overlay_on;
        self.set_overlay(next);
        self.status_text = tr(
            self.ui_lang,
            if next {
                "overlay_status_on"
            } else {
                "overlay_status_off"
            },
        )
        .to_string();
    }

    pub fn toggle_global_lock(&mut self) {
        self.global_lock = !self.global_lock;
        self.status_text = tr(
            self.ui_lang,
            if self.global_lock { "lock_on" } else { "lock_off" },
        )
        .to_string();
    }

    /// 切换移鼠主激活态（含 350ms 防抖并联动全局锁定与屏幕边框覆盖层）。
    pub fn toggle_active(&mut self) {
        let now = Instant::now();
        // 350ms debounce prevents key bounce from toggling mouse mode twice in rapid succession.
        if let Some(prev) = self.last_toggle_ts {
            if now.duration_since(prev) < Duration::from_millis(350) {
                return;
            }
        }
        self.last_toggle_ts = Some(now);

        if self.mouse_on {
            self.stop_mouse();
            if self.draw_border {
                self.set_overlay(false);
            }
            self.status_text = tr(self.ui_lang, "closed").to_string();
        } else {
            self.global_lock = true;
            self.start_mouse();
            let name = self.cur_layout().name.clone();
            if self.draw_border {
                self.set_overlay(true);
                self.status_text = tr_fmt(self.ui_lang, "activated_border", &[("name", &name)]);
            } else {
                self.status_text = tr_fmt(self.ui_lang, "activated", &[("name", &name)]);
            }
        }
        self.mark_worker_dirty();
    }

    fn start_mouse(&mut self) {
        if !platform::IS_WINDOWS {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "mouse_win_only"),
            );
        }
        self.mouse_on = true;
        self.status_text = tr(self.ui_lang, "mouse_status_on").to_string();
        platform::set_process_priority(true);
        if self.overlay_on {
            self.overlay.pin_top();
        }
        self.mark_worker_dirty();
    }

    fn stop_mouse(&mut self) {
        self.mouse_on = false;
        self.status_text = tr(self.ui_lang, "mouse_status_off").to_string();
        platform::set_process_priority(false);
        self.mark_worker_dirty();
    }

    pub fn switch_layout(&mut self, idx: usize) {
        if self.layouts.is_empty() {
            return;
        }
        self.layout_i = idx % self.layouts.len();
        self.cur = 0;
        self.cell_index = 0;
        self.sync_region_buffers();
        let name = self.cur_layout().name.clone();
        let key = pretty_key(&self.cur_layout().switch_key);
        self.status_text = tr_fmt(
            self.ui_lang,
            "layout_cur",
            &[("name", &name), ("key", &key)],
        );
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn switch_layout_delta(&mut self, delta: isize) {
        if self.layouts.is_empty() {
            return;
        }
        let n = self.layouts.len() as isize;
        let next = (self.layout_i as isize + delta).rem_euclid(n) as usize;
        self.switch_layout(next);
    }

    pub fn add_layout(&mut self) {
        let n = self.layouts.len() + 1;
        self.layouts.push(Layout {
            name: format!("界面{n}"),
            switch_key: String::new(),
            res_w: "1920".to_string(),
            res_h: "1080".to_string(),
            regions: vec![Region::default()],
            feature_points: Vec::new(),
        });
        self.layout_i = self.layouts.len() - 1;
        self.cur = 0;
        self.cell_index = 0;
        self.sync_region_buffers();
        self.save_active_profile();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn dup_layout(&mut self) {
        let src = self.cur_layout().clone();
        let mut copy = src;
        copy.name = format!("{} 副本", copy.name);
        copy.switch_key.clear();
        self.layouts.push(copy);
        self.layout_i = self.layouts.len() - 1;
        self.cur = 0;
        self.cell_index = 0;
        self.sync_region_buffers();
        self.save_active_profile();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn del_layout(&mut self) {
        if self.layouts.len() <= 1 {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "keep_one_layout"),
            );
            return;
        }
        self.layouts.remove(self.layout_i);
        self.layout_i = self.layout_i.min(self.layouts.len() - 1);
        self.cur = 0;
        self.cell_index = 0;
        self.sync_region_buffers();
        self.save_active_profile();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn select_region(&mut self, idx: usize) {
        let n = self.cur_layout().regions.len();
        if n == 0 {
            return;
        }
        self.cur = idx % n;
        self.cell_index = 0;
        self.cur_region_mut().auto_fill_cell_size();
        self.sync_region_buffers();
        self.refresh_overlay();
    }

    pub fn select_region_delta(&mut self, delta: isize) {
        let n = self.cur_layout().regions.len();
        if n == 0 {
            return;
        }
        let next = (self.cur as isize + delta).rem_euclid(n as isize) as usize;
        self.select_region(next);
    }

    pub fn add_region(&mut self) {
        let img_size = self.img_size();
        let cur = self.cur;
        let lay = self.cur_layout_mut();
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
        self.sync_region_buffers();
        self.refresh_overlay();
    }

    pub fn dup_region(&mut self) {
        let cur = self.cur;
        let lay = self.cur_layout_mut();
        let base = lay.regions[cur.min(lay.regions.len() - 1)].clone();
        let mut nr = base;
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
        self.sync_region_buffers();
        self.refresh_overlay();
    }

    pub fn del_region_at(&mut self, idx: usize) {
        let n = self.cur_layout().regions.len();
        if n <= 1 {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "keep_one_region"),
            );
            return;
        }
        if idx >= n {
            return;
        }
        let lay = self.cur_layout_mut();
        lay.regions.remove(idx);
        fix_region_links(&mut lay.regions, Some(idx));
        let new_len = lay.regions.len();
        if self.cur > idx {
            self.cur -= 1;
        } else if self.cur == idx {
            self.cur = idx.min(new_len - 1);
        }
        self.cur = self.cur.min(new_len - 1);
        self.cell_index = 0;
        self.sync_region_buffers();
        self.refresh_overlay();
    }

    pub fn resize_region_from_cells(&mut self) {
        if self.region_is_locked() {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "region_locked_resize_dot"),
            );
            return;
        }
        let img_size = self.img_size();
        let r = self.cur_region_mut();
        let cw = parse_pos_float(&r.cell_w);
        let ch = parse_pos_float(&r.cell_h);
        match (cw, ch) {
            (Some(w), Some(h)) => {
                r.rx2 = r.rx1 + w * r.cols.max(1) as f64;
                r.ry2 = r.ry1 + h * r.rows.max(1) as f64;
                r.normalize_rect(img_size);
                self.refresh_overlay();
            }
            _ => {
                self.show_alert(tr(self.ui_lang, "tip"), tr(self.ui_lang, "need_cell_wh"));
            }
        }
    }

    pub fn edit_nudge(&mut self, dx: f64, dy: f64, dw: f64, dh: f64) {
        if self.mouse_on {
            return;
        }
        if self.region_is_locked() {
            self.status_text = tr(self.ui_lang, "region_locked_resize").to_string();
            return;
        }
        let img_size = self.img_size();
        let r = self.cur_region_mut();
        r.rx1 += dx;
        r.ry1 += dy;
        r.rx2 += dx + dw;
        r.ry2 += dy + dh;
        r.normalize_rect(img_size);
        self.refresh_overlay();
    }

    pub fn edit_inflate(&mut self, amount: f64) {
        if self.mouse_on {
            return;
        }
        if self.region_is_locked() {
            self.status_text = tr(self.ui_lang, "region_locked_resize").to_string();
            return;
        }
        let img_size = self.img_size();
        let r = self.cur_region_mut();
        r.rx1 -= amount;
        r.ry1 -= amount;
        r.rx2 += amount;
        r.ry2 += amount;
        r.normalize_rect(img_size);
        self.refresh_overlay();
    }

    pub fn open_link_dialog(&mut self, src_idx: usize) {
        let n = self.cur_layout().regions.len();
        if n < 2 {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "need_two_regions"),
            );
            return;
        }
        if src_idx >= n {
            return;
        }
        let choices: Vec<usize> = (0..n).filter(|&i| i != src_idx).collect();
        self.link_dlg = Some(LinkDialogState {
            src_idx,
            choices,
            selected_choice: 0,
        });
    }

    pub fn apply_region_link(&mut self, src_idx: usize, dst_idx: usize) {
        let lay = self.cur_layout_mut();
        if let Some((dir, old)) = link_regions_auto(&mut lay.regions, src_idx, dst_idx) {
            let a_name = lay.regions[src_idx].name.clone();
            let b_name = lay.regions[dst_idx].name.clone();
            let dname = dir.zh_label();
            let mut tip = format!("已双向链接：{a_name} —{dname}→ {b_name}");
            if let Some(old_i) = old {
                if old_i != dst_idx {
                    let old_name = lay
                        .regions
                        .get(old_i)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| old_i.to_string());
                    tip.push_str(&format!("（覆盖原链接→{old_name}）"));
                }
            }
            self.cross_region = true;
            tip.push_str(&format!("（{dname}向跨区已开）"));
            self.status_text = tip;
        }
    }

    pub fn clear_links_at(&mut self, idx: usize) {
        let lay = self.cur_layout_mut();
        if idx >= lay.regions.len() {
            return;
        }
        let name = lay.regions[idx].name.clone();
        clear_region_links(&mut lay.regions, idx);
        self.status_text = tr_fmt(self.ui_lang, "link_cleared", &[("name", &name)]);
    }

    pub fn open_feature_points(&mut self, idx: usize) {
        if idx >= self.layouts.len() {
            return;
        }
        let pts = self.layouts[idx].feature_points.clone();
        let tol = pts.first().map(|p| p.tol).unwrap_or(15);
        let hint = if self.image.is_none() {
            tr(self.ui_lang, "fp_no_img").to_string()
        } else {
            String::new()
        };
        let hint_color = if self.image.is_none() {
            egui::Color32::from_rgb(0xC6, 0x28, 0x28)
        } else {
            egui::Color32::from_rgb(0x15, 0x65, 0xC0)
        };
        self.feature_dlg = Some(FeatureDialogState {
            layout_idx: idx,
            points: pts,
            tol_buf: tol.to_string(),
            selected: None,
            pick_on: false,
            hint,
            hint_color,
        });
    }

    pub fn clear_feature_points(&mut self, idx: usize) {
        if idx >= self.layouts.len() {
            return;
        }
        let name = self.layouts[idx].name.clone();
        if self.layouts[idx].feature_points.is_empty() {
            self.status_text = tr_fmt(self.ui_lang, "fp_none", &[("name", &name)]);
            return;
        }
        self.layouts[idx].feature_points.clear();
        self.save_active_profile();
        self.status_text = tr_fmt(self.ui_lang, "fp_cleared_status", &[("name", &name)]);
        self.mark_worker_dirty();
    }

    pub fn open_hotkey_dialog(&mut self) {
        self.hotkey_dlg = Some(HotkeyDialogState {
            keys: self.hotkeys.clone(),
            layout_keys: self.layouts.iter().map(|l| l.switch_key.clone()).collect(),
            waiting: None,
            hint: String::new(),
        });
    }

    pub fn load_image_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("选择背包截图")
            .add_filter("图片", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_file();
        let Some(path) = picked else {
            return;
        };
        match image::open(&path) {
            Ok(im) => {
                let rgb = im.to_rgb8();
                self.set_image(rgb);
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image")
                    .to_string();
                self.status_text = fname;
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "open_fail", &[("e", &e.to_string())]);
                self.show_alert(tr(self.ui_lang, "open_title"), msg);
            }
        }
    }

    pub fn paste_clipboard_image(&mut self) {
        match platform::grab_clipboard_image() {
            Ok(Some(rgb)) => {
                self.set_image(rgb);
                self.status_text = tr(self.ui_lang, "from_clipboard").to_string();
            }
            Ok(None) => {
                self.show_alert(
                    tr(self.ui_lang, "clip_title"),
                    tr(self.ui_lang, "clip_empty"),
                );
            }
            Err(_) => {
                self.show_alert(
                    tr(self.ui_lang, "clip_title"),
                    tr(self.ui_lang, "clip_fail"),
                );
            }
        }
    }

    pub fn set_image(&mut self, rgb: RgbImage) {
        self.image = Some(rgb);
        self.texture = None;
        self.image_version = self.image_version.wrapping_add(1);
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn use_image_resolution(&mut self) {
        let Some((w, h)) = self.img_size() else {
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "need_screenshot"),
            );
            return;
        };
        let lay = self.cur_layout_mut();
        lay.res_w = w.to_string();
        lay.res_h = h.to_string();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn begin_capture(&mut self, target: CaptureTarget) {
        self.capturing = Some(target);
        self.capture_started = Instant::now();
        self.capture_feedback = None;
        self.status_text = tr(self.ui_lang, "capture_status").to_string();
        self.mark_worker_dirty();
    }

    pub fn cancel_capture(&mut self) {
        if self.capturing.is_none() {
            return;
        }
        self.capturing = None;
        let msg = tr(self.ui_lang, "capture_cancelled").to_string();
        self.capture_feedback = Some((false, msg.clone(), Instant::now()));
        self.status_text = msg;
        self.mark_worker_dirty();
    }

    pub fn complete_capture_key(&mut self, raw_sym: &str) {
        let Some(target) = self.capturing.clone() else {
            return;
        };
        let sym = norm_keysym(raw_sym);
        if sym == "escape" {
            self.cancel_capture();
            return;
        }
        let bound_sym = if sym == "backspace" || sym == "delete" {
            String::new()
        } else {
            sym
        };

        match &target {
            CaptureTarget::Hotkey(act) => {
                self.hotkeys.insert(act.clone(), bound_sym.clone());
                self.save_active_profile();
            }
            CaptureTarget::Layout(idx) => {
                if *idx < self.layouts.len() {
                    self.layouts[*idx].switch_key = bound_sym.clone();
                    self.save_active_profile();
                }
            }
        }

        let shown = if bound_sym.is_empty() {
            tr(self.ui_lang, "capture_empty").to_string()
        } else {
            pretty_key(&bound_sym)
        };
        let msg = tr_fmt(self.ui_lang, "capture_set", &[("key", &shown)]);
        self.capturing = None;
        self.capture_feedback = Some((true, msg.clone(), Instant::now()));
        self.recently_bound = Some((target, Instant::now()));
        self.status_text = msg;
        self.mark_worker_dirty();
    }

    pub fn profile_payload(&self) -> ProfileConfig {
        ProfileConfig {
            layouts: self.layouts.clone(),
            hotkeys: self.hotkeys.clone(),
            cross_region: self.cross_region,
        }
    }

    pub fn save_active_profile(&mut self) {
        let payload = self.profile_payload();
        if config::save_profile(&self.app_dir, &self.active_config, &payload).is_ok() {
            self.config_names = config::list_config_names(&self.app_dir);
            self.config_combo_selected = self.active_config.clone();
            self.status_text = tr_fmt(
                self.ui_lang,
                "saved_config",
                &[("name", &self.active_config)],
            );
        }
    }

    pub fn copy_json_to_clipboard(&mut self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.profile_payload()) {
            let _ = platform::copy_text_to_clipboard(&text);
            self.status_text = tr(self.ui_lang, "copied").to_string();
        }
    }

    pub fn export_json_dialog(&mut self) {
        let default_name = format!("{}.json", self.active_config);
        let picked = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("JSON", &["json"])
            .save_file();
        let Some(path) = picked else {
            return;
        };
        if let Ok(text) = serde_json::to_string_pretty(&self.profile_payload()) {
            if std::fs::write(&path, text).is_ok() {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("config.json")
                    .to_string();
                self.status_text = tr_fmt(self.ui_lang, "saved_file", &[("name", &fname)]);
            }
        }
    }

    pub fn switch_to_config(&mut self, name: &str) {
        let safe = config::safe_config_name(name);
        match config::load_profile(&self.app_dir, &safe) {
            Ok(profile) => {
                self.active_config = safe.clone();
                self.layouts = profile.layouts;
                self.layout_i = 0;
                self.cur = 0;
                self.cell_index = 0;
                self.hotkeys = profile.hotkeys;
                self.cross_region = profile.cross_region;
                config::write_active_config_name(&self.app_dir, &safe);
                self.config_names = config::list_config_names(&self.app_dir);
                self.config_combo_selected = safe.clone();
                self.sync_region_buffers();
                self.refresh_overlay();
                self.mark_worker_dirty();
                self.status_text = tr_fmt(self.ui_lang, "cfg_switched", &[("name", &safe)]);
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_read_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg);
            }
        }
    }

    pub fn create_new_config_file(&mut self, name: &str) {
        let safe = config::safe_config_name(name);
        let payload = ProfileConfig {
            layouts: vec![Layout::default()],
            hotkeys: default_hotkeys(),
            cross_region: false,
        };
        match config::save_profile(&self.app_dir, &safe, &payload) {
            Ok(()) => self.switch_to_config(&safe),
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_create_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg);
            }
        }
    }

    pub fn perform_save_as(&mut self, name: &str) {
        let safe = config::safe_config_name(name);
        self.active_config = safe.clone();
        let payload = self.profile_payload();
        match config::save_profile(&self.app_dir, &safe, &payload) {
            Ok(()) => {
                self.config_names = config::list_config_names(&self.app_dir);
                self.config_combo_selected = safe.clone();
                self.status_text = tr_fmt(self.ui_lang, "cfg_saved_as", &[("name", &safe)]);
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_save_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg);
            }
        }
    }

    pub fn perform_delete_config(&mut self, name: &str) {
        match config::delete_profile(&self.app_dir, name) {
            Ok(()) => {
                let remain = config::list_config_names(&self.app_dir);
                self.config_names = remain.clone();
                if let Some(first) = remain.first() {
                    self.switch_to_config(first);
                }
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_del_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg);
            }
        }
    }

    pub fn move_to_current(&mut self) {
        let img_size = self.img_size();
        let (next_idx, sx, sy, lay_name, reg_name) = {
            let lay = self.cur_layout();
            let reg = self.cur_region();
            let res = compute_region(reg);
            if res.points.is_empty() {
                return;
            }
            let idx = self.cell_index % res.points.len();
            let pt = res.points[idx];
            let (sx, sy) = lay.image_to_screen(pt[0], pt[1], img_size);
            (idx, sx, sy, lay.name.clone(), res.name)
        };
        self.cell_index = next_idx;
        platform::send_cursor(sx, sy);
        self.status_text = format!(
            "{lay_name}/{reg_name}  #{}  屏({sx},{sy})",
            self.cell_index
        );
        if !self.mouse_on && self.overlay_on {
            self.overlay.pin_top();
        }
    }

    pub fn step_cell(&mut self, dcol: isize, drow: isize) {
        let outcome = step_navigation(
            &self.cur_layout().regions,
            self.cur,
            self.cell_index,
            self.cross_region,
            dcol,
            drow,
        );
        match outcome {
            StepOutcome::Moved {
                region_idx,
                cell_index,
                switched_region,
            } => {
                self.cur = region_idx;
                self.cell_index = cell_index;
                if switched_region {
                    self.sync_region_buffers();
                    self.refresh_overlay();
                }
                self.move_to_current();
            }
            StepOutcome::BlockedAtEdge | StepOutcome::Empty => {}
        }
    }

    /// 分发命名热键动作（导航类 28ms 防抖以支持连发，其余控制类 180ms 防误触）。
    pub fn dispatch_action(&mut self, act: &str) {
        let now = Instant::now();
        let gap = if is_cell_like_action(act) {
            Duration::from_millis(28)
        } else {
            Duration::from_millis(180)
        };
        if let Some(prev) = self.last_action_fire.get(act) {
            if now.duration_since(*prev) < gap {
                return;
            }
        }
        self.last_action_fire.insert(act.to_string(), now);

        match act {
            "toggle_mouse" => {
                self.toggle_active();
                return;
            }
            "toggle_overlay" => {
                self.toggle_overlay();
                return;
            }
            "toggle_global_lock" => {
                self.toggle_global_lock();
                return;
            }
            "prev_layout" => {
                self.switch_layout_delta(-1);
                return;
            }
            "next_layout" => {
                self.switch_layout_delta(1);
                return;
            }
            _ => {}
        }

        if !self.mouse_on {
            return;
        }

        match act {
            "cell_right" => self.step_cell(1, 0),
            "cell_left" => self.step_cell(-1, 0),
            "cell_down" => self.step_cell(0, 1),
            "cell_up" => self.step_cell(0, -1),
            "next_region" => {
                self.select_region_delta(1);
                self.move_to_current();
            }
            "prev_region" => {
                self.select_region_delta(-1);
                self.move_to_current();
            }
            "cell_again" => {
                self.move_to_current();
            }
            "cell_home" => {
                self.cell_index = 0;
                self.move_to_current();
            }
            _ => {}
        }
    }

    fn drain_worker_events(&mut self) {
        while let Ok(ev) = self.worker_rx.try_recv() {
            match ev {
                WorkerEvent::Action(act) => self.dispatch_action(&act),
                WorkerEvent::SwitchLayout(idx) => {
                    if idx < self.layouts.len() {
                        self.switch_layout(idx);
                    }
                }
                WorkerEvent::FeatureSwitchLayout(idx) => {
                    if idx < self.layouts.len() && idx != self.layout_i {
                        let name = self.layouts[idx].name.clone();
                        self.switch_layout(idx);
                        self.status_text = tr_fmt(self.ui_lang, "fp_match", &[("name", &name)]);
                    }
                }
            }
        }
    }

    fn handle_keyboard_input(&mut self, ctx: &egui::Context) {
        if self.capturing.is_some() {
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                self.cancel_capture();
                return;
            }
            if let Some(sym) = poll_pressed_keysym(ctx) {
                self.complete_capture_key(&sym);
            }
            return;
        }

        if let Some(ref mut dlg) = self.feature_dlg {
            if dlg.pick_on && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                dlg.pick_on = false;
                dlg.hint = tr(self.ui_lang, "fp_stopped").to_string();
                dlg.hint_color = egui::Color32::from_rgb(0x66, 0x66, 0x66);
                return;
            }
        }

        if let Some(ref mut hdlg) = self.hotkey_dlg {
            if hdlg.waiting.is_some() {
                if let Some(sym) = poll_pressed_keysym(ctx) {
                    let sym = norm_keysym(&sym);
                    if sym == "escape" {
                        hdlg.waiting = None;
                        hdlg.hint.clear();
                    } else {
                        let val = if sym == "backspace" || sym == "delete" {
                            String::new()
                        } else {
                            sym
                        };
                        match hdlg.waiting.take() {
                            Some(CaptureTarget::Hotkey(act)) => {
                                hdlg.keys.insert(act, val);
                            }
                            Some(CaptureTarget::Layout(idx)) => {
                                if idx < hdlg.layout_keys.len() {
                                    hdlg.layout_keys[idx] = val;
                                }
                            }
                            None => {}
                        }
                        hdlg.hint.clear();
                    }
                }
                return;
            }
        }

        if self.modal.is_some() || ctx.wants_keyboard_input() {
            return;
        }

        let (mods, events) = ctx.input(|i| (i.modifiers, i.events.clone()));
        for ev in events {
            match ev {
                egui::Event::Key {
                    key, pressed: true, ..
                } if mods.ctrl => {
                    let step = if mods.shift { 10.0 } else { 1.0 };
                    match key {
                        egui::Key::ArrowLeft => self.edit_nudge(0.0, 0.0, -step, 0.0),
                        egui::Key::ArrowRight => self.edit_nudge(0.0, 0.0, step, 0.0),
                        egui::Key::ArrowUp => self.edit_nudge(0.0, 0.0, 0.0, -step),
                        egui::Key::ArrowDown => self.edit_nudge(0.0, 0.0, 0.0, step),
                        _ => {}
                    }
                }
                egui::Event::Text(txt) => match txt.as_str() {
                    "[" => self.edit_inflate(-2.0),
                    "]" => self.edit_inflate(2.0),
                    "{" => self.edit_inflate(-10.0),
                    "}" => self.edit_inflate(10.0),
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

impl eframe::App for BagbuddyApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_worker_events();
        self.handle_keyboard_input(ctx);

        if let Some((_, _, ts)) = &self.capture_feedback {
            if ts.elapsed() > Duration::from_millis(1600) {
                self.capture_feedback = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if let Some((_, ts)) = &self.recently_bound {
            if ts.elapsed() > Duration::from_millis(1600) {
                self.recently_bound = None;
            }
        }
        if self.capturing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(280));
        }

        egui::TopBottomPanel::bottom("bottom_bar")
            .resizable(false)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                ui::bottom_bar::render(self, ui);
            });

        egui::SidePanel::left("left_panel")
            .exact_width(320.0)
            .resizable(false)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(ctx, |ui| {
                ui::left_panel::render(self, ui);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(0x1E, 0x1E, 0x1E)))
            .show(ctx, |ui| {
                ui::canvas::render(self, ctx, ui);
            });

        ui::dialogs::render(self, ctx);

        let wants_kb = ctx.wants_keyboard_input();
        if wants_kb != self.ui_wants_keyboard {
            self.ui_wants_keyboard = wants_kb;
            self.mark_worker_dirty();
        }

        self.flush_worker_sync();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_active_profile();
        platform::set_process_priority(false);
        self.overlay.hide();
        if let Some(ref mut w) = self.workers {
            w.stop();
        }
    }
}
