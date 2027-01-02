//! GUI 应用主状态与业务逻辑模块：组合 `BagbuddyEngine` 作为核心状态单一事实来源，封装桌面交互与 `eframe::App` 生命周期。

use crate::api::BagbuddyEngine;
use crate::config;
use crate::i18n::{tr, tr_fmt};
use crate::keys::{egui_key_to_keysym, is_cell_like_action, norm_keysym, pretty_key, vk_to_keysym};
use crate::model::{parse_pos_float, FeaturePoint, Layout, Region, StepOutcome};
use crate::platform;
use crate::ui;
use crate::workers::WorkerEvent;
use image::RgbImage;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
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

/// Controller-Bagbuddy 桌面应用主状态：核心业务状态全部委托给 `engine`。
pub struct BagbuddyApp {
    pub engine: BagbuddyEngine,

    pub draw_border: bool,
    pub config_combo_selected: String,
    pub config_names: Vec<String>,

    pub cols_buf: String,
    pub rows_buf: String,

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

    last_toggle_ts: Option<Instant>,
    last_action_fire: HashMap<String, Instant>,
    last_worker_sync: Instant,
    worker_dirty: bool,
}

impl BagbuddyApp {
    /// 初始化桌面应用状态并启动后台热键/特征点检测线程。
    pub fn new(app_dir: PathBuf, cc: &eframe::CreationContext<'_>) -> Self {
        let mut engine = BagbuddyEngine::new(app_dir);
        let config_names = engine.list_profiles();
        let active_config = engine.active_config().to_string();
        let (cols, rows) = {
            let r = engine.current_region();
            (r.cols, r.rows)
        };

        let ctx = cc.egui_ctx.clone();
        engine.start_workers(Arc::new(move || ctx.request_repaint()));

        Self {
            engine,
            draw_border: true,
            config_combo_selected: active_config,
            config_names,
            cols_buf: cols.to_string(),
            rows_buf: rows.to_string(),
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
            last_toggle_ts: None,
            last_action_fire: HashMap::new(),
            last_worker_sync: Instant::now(),
            worker_dirty: false,
        }
    }

    pub fn img_size(&self) -> Option<(u32, u32)> {
        self.engine.image_size()
    }

    fn compute_capturing_suppressed(&self) -> bool {
        // Pause global hotkeys while binding keys or typing in text fields/modals while inactive.
        self.capturing.is_some()
            || self
                .hotkey_dlg
                .as_ref()
                .map(|d| d.waiting.is_some())
                .unwrap_or(false)
            || (!self.engine.is_mouse_active() && (self.ui_wants_keyboard || self.modal.is_some()))
    }

    pub fn mark_worker_dirty(&mut self) {
        self.worker_dirty = true;
    }

    pub fn flush_worker_sync(&mut self) {
        let suppressed = self.compute_capturing_suppressed();
        self.engine.set_capturing_suppressed(suppressed);
        if self.worker_dirty || self.last_worker_sync.elapsed() > Duration::from_millis(250) {
            self.engine.sync_workers_now();
            self.worker_dirty = false;
            self.last_worker_sync = Instant::now();
        }
    }

    pub fn cur_layout(&self) -> &Layout {
        self.engine.current_layout()
    }

    pub fn cur_layout_mut(&mut self) -> &mut Layout {
        self.engine.cur_layout_mut()
    }

    pub fn cur_region(&self) -> &Region {
        self.engine.current_region()
    }

    pub fn cur_region_mut(&mut self) -> &mut Region {
        self.engine.cur_region_mut()
    }

    pub fn sync_region_buffers(&mut self) {
        let (cols, rows) = {
            let r = self.engine.current_region();
            (r.cols, r.rows)
        };
        self.cols_buf = cols.to_string();
        self.rows_buf = rows.to_string();
    }

    pub fn region_is_locked(&self) -> bool {
        self.engine.is_global_lock() || self.engine.current_region().locked
    }

    pub fn set_region_locked(&mut self, idx: usize, locked: bool) {
        if self.engine.is_global_lock() {
            let lang = self.engine.ui_lang();
            self.engine.set_status(tr(lang, "lock_need_global_off_chk"));
        } else if let Some(r) = self.engine.cur_layout_mut().regions.get_mut(idx) {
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
        let k = pretty_key(
            self.engine
                .hotkeys()
                .get(act)
                .map(|s| s.as_str())
                .unwrap_or(""),
        );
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
        if idx >= self.engine.layouts().len() {
            return;
        }
        self.switch_layout(idx);
        let old = self.engine.layouts()[idx].name.clone();
        self.modal = Some(ModalDialog::RenameLayout { idx, buf: old });
    }

    pub fn open_rename_region_modal(&mut self, idx: usize) {
        if idx >= self.engine.regions().len() {
            return;
        }
        self.select_region(idx);
        let old = self.engine.regions()[idx].name.clone();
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
            buf: self.engine.active_config().to_string(),
        });
    }

    pub fn commit_rename_layout(&mut self, idx: usize, raw_name: &str) {
        let lang = self.engine.ui_lang();
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(lang, "tip"), tr(lang, "name_empty"));
            return;
        }
        if self.engine.rename_layout(idx, name.clone()) {
            self.save_active_profile();
            self.engine
                .set_status(tr_fmt(lang, "renamed", &[("name", &name)]));
            self.mark_worker_dirty();
        }
    }

    pub fn commit_rename_region(&mut self, idx: usize, raw_name: &str) {
        let lang = self.engine.ui_lang();
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(lang, "tip"), tr(lang, "name_empty"));
            return;
        }
        if self.engine.rename_region(idx, name) {
            self.save_active_profile();
        }
    }

    pub fn confirm_new_box(
        &mut self,
        ok: bool,
        w: f64,
        h: f64,
        old_rect: (f64, f64, f64, f64),
    ) {
        let lang = self.engine.ui_lang();
        if ok {
            self.cur_region_mut().auto_fill_cell_size();
            self.engine.set_status(tr_fmt(
                lang,
                "box_ok",
                &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
            ));
        } else {
            self.cur_region_mut()
                .set_rect(old_rect.0, old_rect.1, old_rect.2, old_rect.3);
            self.engine.set_status(tr(lang, "box_cancel"));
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
        let lang = self.engine.ui_lang();
        for p in &mut points {
            p.tol = tol;
        }
        if let Some((name, n)) = self.engine.set_layout_feature_points(layout_idx, points) {
            self.save_active_profile();
            let status = if n > 0 {
                tr_fmt(lang, "fp_saved", &[("name", &name), ("n", &n.to_string())])
            } else {
                tr_fmt(lang, "fp_cleared", &[("name", &name)])
            };
            self.engine.set_status(status);
            self.mark_worker_dirty();
        }
    }

    pub fn commit_hotkey_dialog(
        &mut self,
        keys: BTreeMap<String, String>,
        layout_keys: Vec<String>,
    ) {
        self.engine.set_all_hotkeys(keys, layout_keys);
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn request_switch_config(&mut self, target: &str) {
        let lang = self.engine.ui_lang();
        let active = self.engine.active_config().to_string();
        let target = target.trim().to_string();
        if target == active {
            self.modal = Some(ModalDialog::SwitchConfigInput { buf: active });
        } else if !self.config_names.contains(&target) {
            let msg = tr_fmt(lang, "cfg_missing", &[("name", &target)]);
            self.config_combo_selected = active;
            self.show_alert(tr(lang, "tip"), msg);
        } else {
            self.modal = Some(ModalDialog::ConfirmSwitchSave { target });
        }
    }

    pub fn request_switch_config_from_input(&mut self, raw: &str) {
        let lang = self.engine.ui_lang();
        let target = config::safe_config_name(raw);
        if target == self.engine.active_config() {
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
        let lang = self.engine.ui_lang();
        let safe = config::safe_config_name(raw);
        if config::config_path(self.engine.app_dir(), &safe).is_file() {
            let msg = tr_fmt(lang, "cfg_exists", &[("name", &safe)]);
            self.show_alert(tr(lang, "tip"), msg);
        } else {
            self.modal = Some(ModalDialog::ConfirmNewSave { new_name: safe });
        }
    }

    pub fn request_save_as_name(&mut self, raw: &str) {
        let safe = config::safe_config_name(raw);
        if safe != self.engine.active_config()
            && config::config_path(self.engine.app_dir(), &safe).is_file()
        {
            self.modal = Some(ModalDialog::ConfirmSaveAsOverwrite { new_name: safe });
        } else {
            self.perform_save_as(&safe);
        }
    }

    pub fn request_delete_config(&mut self) {
        let lang = self.engine.ui_lang();
        let names = self.engine.list_profiles();
        if names.len() <= 1 {
            self.show_alert(tr(lang, "tip"), tr(lang, "cfg_del_last"));
        } else {
            self.modal = Some(ModalDialog::ConfirmDeleteConfig {
                name: self.engine.active_config().to_string(),
            });
        }
    }

    pub fn toggle_language(&mut self) {
        let next = self.engine.ui_lang().toggle();
        self.engine.set_language(next);
    }

    pub fn refresh_overlay(&self) {
        self.engine.refresh_overlay();
    }

    pub fn set_overlay(&mut self, on: bool) {
        self.engine.set_overlay(on);
    }

    pub fn toggle_overlay(&mut self) {
        let next = !self.engine.is_overlay_active();
        self.engine.set_overlay(next);
    }

    pub fn toggle_global_lock(&mut self) {
        let next = !self.engine.is_global_lock();
        self.engine.set_global_lock(next);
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

        let lang = self.engine.ui_lang();
        if self.engine.is_mouse_active() {
            self.engine.set_mouse_active(false);
            if self.draw_border {
                self.engine.set_overlay(false);
            }
            self.engine.set_status(tr(lang, "closed"));
        } else {
            if !platform::IS_WINDOWS {
                self.show_alert(tr(lang, "tip"), tr(lang, "mouse_win_only"));
            }
            self.engine.set_global_lock(true);
            self.engine.set_mouse_active(true);
            let name = self.engine.current_layout().name.clone();
            if self.draw_border {
                self.engine.set_overlay(true);
                self.engine
                    .set_status(tr_fmt(lang, "activated_border", &[("name", &name)]));
            } else {
                self.engine
                    .set_status(tr_fmt(lang, "activated", &[("name", &name)]));
            }
        }
        self.mark_worker_dirty();
    }

    pub fn switch_layout(&mut self, idx: usize) {
        let len = self.engine.layouts().len();
        if len == 0 {
            return;
        }
        self.engine.switch_layout(idx % len);
        self.sync_region_buffers();
        self.mark_worker_dirty();
    }

    pub fn switch_layout_delta(&mut self, delta: isize) {
        let len = self.engine.layouts().len();
        if len == 0 {
            return;
        }
        let next = (self.engine.current_layout_index() as isize + delta)
            .rem_euclid(len as isize) as usize;
        self.switch_layout(next);
    }

    pub fn add_layout(&mut self) {
        let n = self.engine.layouts().len() + 1;
        self.engine.add_layout(Layout {
            name: format!("界面{n}"),
            ..Layout::default()
        });
        self.sync_region_buffers();
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn dup_layout(&mut self) {
        self.engine.dup_layout();
        self.sync_region_buffers();
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn del_layout(&mut self) {
        if !self.engine.del_layout() {
            let lang = self.engine.ui_lang();
            self.show_alert(tr(lang, "tip"), tr(lang, "keep_one_layout"));
            return;
        }
        self.sync_region_buffers();
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn select_region(&mut self, idx: usize) {
        if self.engine.select_region_with_autofill(idx) {
            self.sync_region_buffers();
        }
    }

    pub fn select_region_delta(&mut self, delta: isize) {
        let n = self.engine.regions().len();
        if n == 0 {
            return;
        }
        let next = (self.engine.current_region_index() as isize + delta)
            .rem_euclid(n as isize) as usize;
        self.select_region(next);
    }

    pub fn add_region(&mut self) {
        self.engine.add_region_derived();
        self.sync_region_buffers();
    }

    pub fn dup_region(&mut self) {
        self.engine.dup_region();
        self.sync_region_buffers();
    }

    pub fn del_region_at(&mut self, idx: usize) {
        if self.engine.regions().len() <= 1 {
            let lang = self.engine.ui_lang();
            self.show_alert(tr(lang, "tip"), tr(lang, "keep_one_region"));
            return;
        }
        if self.engine.del_region_at(idx) {
            self.sync_region_buffers();
        }
    }

    pub fn resize_region_from_cells(&mut self) {
        let lang = self.engine.ui_lang();
        if self.region_is_locked() {
            self.show_alert(tr(lang, "tip"), tr(lang, "region_locked_resize_dot"));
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
                self.show_alert(tr(lang, "tip"), tr(lang, "need_cell_wh"));
            }
        }
    }

    pub fn edit_nudge(&mut self, dx: f64, dy: f64, dw: f64, dh: f64) {
        if self.engine.is_mouse_active() {
            return;
        }
        if self.region_is_locked() {
            let lang = self.engine.ui_lang();
            self.engine.set_status(tr(lang, "region_locked_resize"));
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
        if self.engine.is_mouse_active() {
            return;
        }
        if self.region_is_locked() {
            let lang = self.engine.ui_lang();
            self.engine.set_status(tr(lang, "region_locked_resize"));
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
        let n = self.engine.regions().len();
        if n < 2 {
            let lang = self.engine.ui_lang();
            self.show_alert(tr(lang, "tip"), tr(lang, "need_two_regions"));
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
        if let Some((dir, old)) = self.engine.link_regions(src_idx, dst_idx) {
            let regs = self.engine.regions();
            let a_name = regs[src_idx].name.clone();
            let b_name = regs[dst_idx].name.clone();
            let dname = dir.zh_label();
            let mut tip = format!("已双向链接：{a_name} —{dname}→ {b_name}");
            if let Some(old_i) = old {
                if old_i != dst_idx {
                    let old_name = regs
                        .get(old_i)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| old_i.to_string());
                    tip.push_str(&format!("（覆盖原链接→{old_name}）"));
                }
            }
            tip.push_str(&format!("（{dname}向跨区已开）"));
            self.engine.set_status(tip);
        }
    }

    pub fn clear_links_at(&mut self, idx: usize) {
        let _ = self.engine.clear_region_links(idx);
    }

    pub fn open_feature_points(&mut self, idx: usize) {
        if idx >= self.engine.layouts().len() {
            return;
        }
        let lang = self.engine.ui_lang();
        let pts = self.engine.layouts()[idx].feature_points.clone();
        let tol = pts.first().map(|p| p.tol).unwrap_or(15);
        let hint = if self.image.is_none() {
            tr(lang, "fp_no_img").to_string()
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
        if idx >= self.engine.layouts().len() {
            return;
        }
        let lang = self.engine.ui_lang();
        let name = self.engine.layouts()[idx].name.clone();
        if self.engine.layouts()[idx].feature_points.is_empty() {
            self.engine
                .set_status(tr_fmt(lang, "fp_none", &[("name", &name)]));
            return;
        }
        self.engine.layouts_mut()[idx].feature_points.clear();
        self.save_active_profile();
        self.engine
            .set_status(tr_fmt(lang, "fp_cleared_status", &[("name", &name)]));
        self.mark_worker_dirty();
    }

    pub fn open_hotkey_dialog(&mut self) {
        self.hotkey_dlg = Some(HotkeyDialogState {
            keys: self.engine.hotkeys().clone(),
            layout_keys: self
                .engine
                .layouts()
                .iter()
                .map(|l| l.switch_key.clone())
                .collect(),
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
                self.engine.set_status(fname);
            }
            Err(e) => {
                let lang = self.engine.ui_lang();
                let msg = tr_fmt(lang, "open_fail", &[("e", &e.to_string())]);
                self.show_alert(tr(lang, "open_title"), msg);
            }
        }
    }

    pub fn paste_clipboard_image(&mut self) {
        let lang = self.engine.ui_lang();
        match platform::grab_clipboard_image() {
            Ok(Some(rgb)) => {
                self.set_image(rgb);
                self.engine.set_status(tr(lang, "from_clipboard"));
            }
            Ok(None) => {
                self.show_alert(tr(lang, "clip_title"), tr(lang, "clip_empty"));
            }
            Err(_) => {
                self.show_alert(tr(lang, "clip_title"), tr(lang, "clip_fail"));
            }
        }
    }

    pub fn set_image(&mut self, rgb: RgbImage) {
        let size = Some((rgb.width(), rgb.height()));
        self.image = Some(rgb);
        self.texture = None;
        self.image_version = self.image_version.wrapping_add(1);
        self.engine.set_image_size(size);
        self.mark_worker_dirty();
    }

    pub fn use_image_resolution(&mut self) {
        let Some((w, h)) = self.img_size() else {
            let lang = self.engine.ui_lang();
            self.show_alert(tr(lang, "tip"), tr(lang, "need_screenshot"));
            return;
        };
        let lay = self.cur_layout_mut();
        lay.res_w = w.to_string();
        lay.res_h = h.to_string();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn begin_capture(&mut self, target: CaptureTarget) {
        let lang = self.engine.ui_lang();
        self.capturing = Some(target);
        self.capture_started = Instant::now();
        self.capture_feedback = None;
        self.engine.set_status(tr(lang, "capture_status"));
        self.mark_worker_dirty();
    }

    pub fn cancel_capture(&mut self) {
        if self.capturing.is_none() {
            return;
        }
        let lang = self.engine.ui_lang();
        self.capturing = None;
        let msg = tr(lang, "capture_cancelled").to_string();
        self.capture_feedback = Some((false, msg.clone(), Instant::now()));
        self.engine.set_status(msg);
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
                self.engine
                    .hotkeys_mut()
                    .insert(act.clone(), bound_sym.clone());
                self.save_active_profile();
            }
            CaptureTarget::Layout(idx) => {
                if *idx < self.engine.layouts().len() {
                    self.engine.layouts_mut()[*idx].switch_key = bound_sym.clone();
                    self.save_active_profile();
                }
            }
        }

        let lang = self.engine.ui_lang();
        let shown = if bound_sym.is_empty() {
            tr(lang, "capture_empty").to_string()
        } else {
            pretty_key(&bound_sym)
        };
        let msg = tr_fmt(lang, "capture_set", &[("key", &shown)]);
        self.capturing = None;
        self.capture_feedback = Some((true, msg.clone(), Instant::now()));
        self.recently_bound = Some((target, Instant::now()));
        self.engine.set_status(msg);
        self.mark_worker_dirty();
    }

    pub fn save_active_profile(&mut self) {
        if self.engine.save_profile().is_ok() {
            self.config_names = self.engine.list_profiles();
            let active = self.engine.active_config().to_string();
            self.config_combo_selected = active.clone();
            let lang = self.engine.ui_lang();
            self.engine
                .set_status(tr_fmt(lang, "saved_config", &[("name", &active)]));
        }
    }

    pub fn copy_json_to_clipboard(&mut self) {
        if let Ok(text) = self.engine.export_json() {
            let _ = platform::copy_text_to_clipboard(&text);
            let lang = self.engine.ui_lang();
            self.engine.set_status(tr(lang, "copied"));
        }
    }

    pub fn export_json_dialog(&mut self) {
        let default_name = format!("{}.json", self.engine.active_config());
        let picked = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("JSON", &["json"])
            .save_file();
        let Some(path) = picked else {
            return;
        };
        if let Ok(text) = self.engine.export_json() {
            if std::fs::write(&path, text).is_ok() {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("config.json")
                    .to_string();
                let lang = self.engine.ui_lang();
                self.engine
                    .set_status(tr_fmt(lang, "saved_file", &[("name", &fname)]));
            }
        }
    }

    pub fn switch_to_config(&mut self, name: &str) {
        match self.engine.load_profile(name) {
            Ok(()) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(e) => {
                let lang = self.engine.ui_lang();
                let msg = tr_fmt(lang, "cfg_read_fail", &[("e", &e)]);
                self.show_alert(tr(lang, "error"), msg);
            }
        }
    }

    pub fn create_new_config_file(&mut self, name: &str) {
        match self.engine.create_new_profile(name) {
            Ok(()) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(e) => {
                let lang = self.engine.ui_lang();
                let msg = tr_fmt(lang, "cfg_create_fail", &[("e", &e)]);
                self.show_alert(tr(lang, "error"), msg);
            }
        }
    }

    pub fn perform_save_as(&mut self, name: &str) {
        match self.engine.save_profile_as(name) {
            Ok(safe) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = safe;
            }
            Err(e) => {
                let lang = self.engine.ui_lang();
                let msg = tr_fmt(lang, "cfg_save_fail", &[("e", &e)]);
                self.show_alert(tr(lang, "error"), msg);
            }
        }
    }

    pub fn perform_delete_config(&mut self, name: &str) {
        match self.engine.delete_profile_by_name(name) {
            Ok(remain) => {
                self.config_names = remain;
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(e) => {
                let lang = self.engine.ui_lang();
                let msg = tr_fmt(lang, "cfg_del_fail", &[("e", &e)]);
                self.show_alert(tr(lang, "error"), msg);
            }
        }
    }

    pub fn move_to_current(&mut self) {
        let _ = self.engine.move_to_current();
    }

    pub fn step_cell(&mut self, dcol: isize, drow: isize) {
        let outcome = self.engine.step(dcol, drow);
        if let StepOutcome::Moved {
            switched_region, ..
        } = outcome
        {
            if switched_region {
                self.sync_region_buffers();
            }
            if !self.engine.is_mouse_active() {
                let _ = self.engine.move_to_current();
            }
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

        if !self.engine.is_mouse_active() {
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
                self.engine.set_cell_index(0);
                self.move_to_current();
            }
            _ => {}
        }
    }

    fn drain_worker_events(&mut self) {
        while let Some(ev) = self.engine.try_recv_worker_event() {
            match ev {
                WorkerEvent::Action(act) => self.dispatch_action(&act),
                WorkerEvent::SwitchLayout(idx) => {
                    if idx < self.engine.layouts().len() {
                        self.switch_layout(idx);
                    }
                }
                WorkerEvent::FeatureSwitchLayout(idx) => {
                    if idx < self.engine.layouts().len()
                        && idx != self.engine.current_layout_index()
                    {
                        let name = self.engine.layouts()[idx].name.clone();
                        self.switch_layout(idx);
                        let lang = self.engine.ui_lang();
                        self.engine
                            .set_status(tr_fmt(lang, "fp_match", &[("name", &name)]));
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

        let lang = self.engine.ui_lang();
        if let Some(ref mut dlg) = self.feature_dlg {
            if dlg.pick_on && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                dlg.pick_on = false;
                dlg.hint = tr(lang, "fp_stopped").to_string();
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
        self.engine.set_overlay(false);
        self.engine.stop_workers();
    }
}
