//! GUI 应用主状态与业务逻辑模块：组合 `BagbuddyEngine` 作为核心状态单一事实来源，封装桌面交互与 `eframe::App` 生命周期。

use crate::api::BagbuddyEngine;
use crate::config;
use crate::i18n::{tr, tr_fmt};
use crate::keys::{egui_key_to_keysym, is_cell_like_action, norm_keysym, pretty_key, vk_to_keysym};
use crate::model::{parse_pos_float, FeaturePoint, Layout, Region, StepOutcome};
use crate::platform;
use crate::trajectory::{MouseMotionConfig, MouseTrajectoryMode};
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
fn poll_pressed_keysym(egui_context: &egui::Context) -> Option<String> {
    if platform::IS_WINDOWS {
        for virtual_key in 0x60u16..=0x69u16 {
            if platform::is_vk_down(virtual_key) {
                if let Some(key_symbol) = vk_to_keysym(virtual_key) {
                    return Some(key_symbol);
                }
            }
        }
    }
    egui_context.input(|input| {
        for event in &input.events {
            if let egui::Event::Key {
                key, pressed: true, ..
            } = event
            {
                if let Some(key_symbol) = egui_key_to_keysym(*key) {
                    return Some(key_symbol.to_string());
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

    pub cols_input: String,
    pub rows_input: String,

    pub image: Option<RgbImage>,
    pub texture: Option<egui::TextureHandle>,
    pub image_version: u64,
    pub loaded_texture_version: u64,

    pub canvas_scale: f64,
    pub canvas_offset_x: f64,
    pub canvas_offset_y: f64,
    pub drag_mode: Option<DragMode>,
    pub drag_start: (f64, f64),
    pub drag_original_rect: (f64, f64, f64, f64),

    pub capturing: Option<CaptureTarget>,
    pub capture_started: Instant,
    pub capture_feedback: Option<(bool, String, Instant)>,
    pub recently_bound: Option<(CaptureTarget, Instant)>,
    pub ui_wants_keyboard: bool,

    pub feature_dialog: Option<FeatureDialogState>,
    pub link_dialog: Option<LinkDialogState>,
    pub hotkey_dialog: Option<HotkeyDialogState>,
    pub switcher_open: bool,
    pub modal: Option<ModalDialog>,

    last_toggle_at: Option<Instant>,
    last_action_fired_at: HashMap<String, Instant>,
    last_worker_sync: Instant,
    worker_dirty: bool,
}

impl BagbuddyApp {
    /// 初始化桌面应用状态并启动后台热键/特征点检测线程。
    pub fn new(app_dir: PathBuf, creation_context: &eframe::CreationContext<'_>) -> Self {
        let mut engine = BagbuddyEngine::new(app_dir);
        let config_names = engine.list_profiles();
        let active_config = engine.active_config().to_string();
        let (cols, rows) = {
            let region = engine.current_region();
            (region.cols, region.rows)
        };

        let egui_context = creation_context.egui_ctx.clone();
        engine.start_workers(Arc::new(move || egui_context.request_repaint()));

        Self {
            engine,
            draw_border: true,
            config_combo_selected: active_config,
            config_names,
            cols_input: cols.to_string(),
            rows_input: rows.to_string(),
            image: None,
            texture: None,
            image_version: 0,
            loaded_texture_version: 0,
            canvas_scale: 1.0,
            canvas_offset_x: 0.0,
            canvas_offset_y: 0.0,
            drag_mode: None,
            drag_start: (0.0, 0.0),
            drag_original_rect: (0.0, 0.0, 0.0, 0.0),
            capturing: None,
            capture_started: Instant::now(),
            capture_feedback: None,
            recently_bound: None,
            ui_wants_keyboard: false,
            feature_dialog: None,
            link_dialog: None,
            hotkey_dialog: None,
            switcher_open: false,
            modal: None,
            last_toggle_at: None,
            last_action_fired_at: HashMap::new(),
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
                .hotkey_dialog
                .as_ref()
                .map(|dialog| dialog.waiting_target.is_some())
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
            let region = self.engine.current_region();
            (region.cols, region.rows)
        };
        self.cols_input = cols.to_string();
        self.rows_input = rows.to_string();
    }

    pub fn region_is_locked(&self) -> bool {
        self.engine.is_global_lock() || self.engine.current_region().locked
    }

    pub fn set_region_locked(&mut self, region_index: usize, locked: bool) {
        if self.engine.is_global_lock() {
            let language = self.engine.ui_lang();
            self.engine
                .set_status(tr(language, "lock_need_global_off_chk"));
        } else if let Some(region) = self.engine.cur_layout_mut().regions.get_mut(region_index) {
            region.locked = locked;
        }
    }

    pub fn apply_grid_dims_from_buffers(&mut self) {
        let old_cols = self.cur_region().cols;
        let old_rows = self.cur_region().rows;
        let new_cols = self
            .cols_input
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&value| value > 0)
            .unwrap_or(1);
        let new_rows = self
            .rows_input
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&value| value > 0)
            .unwrap_or(1);
        if new_cols != old_cols || new_rows != old_rows {
            let region = self.cur_region_mut();
            region.cols = new_cols;
            region.rows = new_rows;
            region.auto_fill_cell_size();
            self.refresh_overlay();
        }
    }

    pub fn set_cur_region_origin(&mut self, origin: &str) {
        self.cur_region_mut().origin = origin.to_string();
    }

    pub fn hk_suffix(&self, action_name: &str) -> String {
        let formatted_key = pretty_key(
            self.engine
                .hotkeys()
                .get(action_name)
                .map(|symbol| symbol.as_str())
                .unwrap_or(""),
        );
        if formatted_key.is_empty() {
            String::new()
        } else {
            format!("  [{formatted_key}]")
        }
    }

    pub fn show_alert(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.modal = Some(ModalDialog::Alert {
            title: title.into(),
            message: message.into(),
        });
    }

    pub fn open_rename_layout_modal(&mut self, layout_index: usize) {
        if layout_index >= self.engine.layouts().len() {
            return;
        }
        self.switch_layout(layout_index);
        let current_name = self.engine.layouts()[layout_index].name.clone();
        self.modal = Some(ModalDialog::RenameLayout {
            layout_index,
            input_buffer: current_name,
        });
    }

    pub fn open_rename_region_modal(&mut self, region_index: usize) {
        if region_index >= self.engine.regions().len() {
            return;
        }
        self.select_region(region_index);
        let current_name = self.engine.regions()[region_index].name.clone();
        self.modal = Some(ModalDialog::RenameRegion {
            region_index,
            input_buffer: current_name,
        });
    }

    pub fn open_confirm_new_box_modal(
        &mut self,
        width: f64,
        height: f64,
        previous_rect: (f64, f64, f64, f64),
    ) {
        self.modal = Some(ModalDialog::ConfirmNewBox {
            width,
            height,
            previous_rect,
        });
    }

    pub fn open_confirm_clear_features_modal(&mut self) {
        self.modal = Some(ModalDialog::ConfirmClearFeatures);
    }

    pub fn open_new_config_modal(&mut self) {
        self.modal = Some(ModalDialog::NewConfigInput {
            input_buffer: String::new(),
        });
    }

    pub fn open_save_as_modal(&mut self) {
        self.modal = Some(ModalDialog::SaveAsInput {
            input_buffer: self.engine.active_config().to_string(),
        });
    }

    pub fn commit_rename_layout(&mut self, layout_index: usize, raw_name: &str) {
        let language = self.engine.ui_lang();
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(language, "tip"), tr(language, "name_empty"));
            return;
        }
        if self.engine.rename_layout(layout_index, name.clone()) {
            self.save_active_profile();
            self.engine
                .set_status(tr_fmt(language, "renamed", &[("name", &name)]));
            self.mark_worker_dirty();
        }
    }

    pub fn commit_rename_region(&mut self, region_index: usize, raw_name: &str) {
        let language = self.engine.ui_lang();
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            self.show_alert(tr(language, "tip"), tr(language, "name_empty"));
            return;
        }
        if self.engine.rename_region(region_index, name) {
            self.save_active_profile();
        }
    }

    pub fn confirm_new_box(
        &mut self,
        confirmed: bool,
        width: f64,
        height: f64,
        previous_rect: (f64, f64, f64, f64),
    ) {
        let language = self.engine.ui_lang();
        if confirmed {
            self.cur_region_mut().auto_fill_cell_size();
            self.engine.set_status(tr_fmt(
                language,
                "box_ok",
                &[("w", &format!("{width:.0}")), ("h", &format!("{height:.0}"))],
            ));
        } else {
            self.cur_region_mut().set_rect(
                previous_rect.0,
                previous_rect.1,
                previous_rect.2,
                previous_rect.3,
            );
            self.engine.set_status(tr(language, "box_cancel"));
        }
        self.refresh_overlay();
    }

    pub fn clear_feature_dialog_draft(&mut self) {
        if let Some(ref mut dialog) = self.feature_dialog {
            dialog.points.clear();
            dialog.selected_index = None;
        }
    }

    pub fn commit_feature_points(
        &mut self,
        layout_index: usize,
        mut points: Vec<FeaturePoint>,
        tolerance: u8,
    ) {
        let language = self.engine.ui_lang();
        for point in &mut points {
            point.tol = tolerance;
        }
        if let Some((layout_name, point_count)) = self
            .engine
            .set_layout_feature_points(layout_index, points)
        {
            self.save_active_profile();
            let status = if point_count > 0 {
                tr_fmt(
                    language,
                    "fp_saved",
                    &[("name", &layout_name), ("n", &point_count.to_string())],
                )
            } else {
                tr_fmt(language, "fp_cleared", &[("name", &layout_name)])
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

    pub fn request_switch_config(&mut self, target_name: &str) {
        let language = self.engine.ui_lang();
        let active_name = self.engine.active_config().to_string();
        let trimmed_target = target_name.trim().to_string();
        if trimmed_target == active_name {
            self.modal = Some(ModalDialog::SwitchConfigInput {
                input_buffer: active_name,
            });
        } else if !self.config_names.contains(&trimmed_target) {
            let message = tr_fmt(language, "cfg_missing", &[("name", &trimmed_target)]);
            self.config_combo_selected = active_name;
            self.show_alert(tr(language, "tip"), message);
        } else {
            self.modal = Some(ModalDialog::ConfirmSwitchSave {
                target: trimmed_target,
            });
        }
    }

    pub fn request_switch_config_from_input(&mut self, raw_name: &str) {
        let language = self.engine.ui_lang();
        let target_name = config::safe_config_name(raw_name);
        if target_name == self.engine.active_config() {
            return;
        }
        if !self.config_names.contains(&target_name) {
            let message = tr_fmt(language, "cfg_missing", &[("name", &target_name)]);
            self.show_alert(tr(language, "tip"), message);
        } else {
            self.modal = Some(ModalDialog::ConfirmSwitchSave {
                target: target_name,
            });
        }
    }

    pub fn request_new_config_name(&mut self, raw_name: &str) {
        let language = self.engine.ui_lang();
        let safe_name = config::safe_config_name(raw_name);
        if config::config_path(self.engine.app_dir(), &safe_name).is_file() {
            let message = tr_fmt(language, "cfg_exists", &[("name", &safe_name)]);
            self.show_alert(tr(language, "tip"), message);
        } else {
            self.modal = Some(ModalDialog::ConfirmNewSave {
                new_name: safe_name,
            });
        }
    }

    pub fn request_save_as_name(&mut self, raw_name: &str) {
        let safe_name = config::safe_config_name(raw_name);
        if safe_name != self.engine.active_config()
            && config::config_path(self.engine.app_dir(), &safe_name).is_file()
        {
            self.modal = Some(ModalDialog::ConfirmSaveAsOverwrite {
                new_name: safe_name,
            });
        } else {
            self.perform_save_as(&safe_name);
        }
    }

    pub fn request_delete_config(&mut self) {
        let language = self.engine.ui_lang();
        let profile_names = self.engine.list_profiles();
        if profile_names.len() <= 1 {
            self.show_alert(tr(language, "tip"), tr(language, "cfg_del_last"));
        } else {
            self.modal = Some(ModalDialog::ConfirmDeleteConfig {
                name: self.engine.active_config().to_string(),
            });
        }
    }

    pub fn toggle_language(&mut self) {
        let next_language = self.engine.ui_lang().toggle();
        self.engine.set_language(next_language);
    }

    pub fn mouse_motion_config(&self) -> MouseMotionConfig {
        self.engine.mouse_motion_config()
    }

    pub fn trajectory_mode(&self) -> MouseTrajectoryMode {
        self.engine.mouse_motion_config().mode
    }

    pub fn set_trajectory_mode(&mut self, trajectory_mode: MouseTrajectoryMode) {
        self.engine.set_trajectory_mode(trajectory_mode);
    }

    pub fn landing_jitter_px(&self) -> u8 {
        self.engine.mouse_motion_config().landing_jitter_px
    }

    pub fn set_landing_jitter_px(&mut self, jitter_radius_px: u8) {
        self.engine.set_landing_jitter_px(jitter_radius_px);
    }

    pub fn refresh_overlay(&self) {
        self.engine.refresh_overlay();
    }

    pub fn set_overlay(&mut self, enabled: bool) {
        self.engine.set_overlay(enabled);
    }

    pub fn toggle_overlay(&mut self) {
        let next_enabled = !self.engine.is_overlay_active();
        self.engine.set_overlay(next_enabled);
    }

    pub fn toggle_global_lock(&mut self) {
        let next_locked = !self.engine.is_global_lock();
        self.engine.set_global_lock(next_locked);
    }

    /// 切换移鼠主激活态（含 350ms 防抖并联动全局锁定与屏幕边框覆盖层）。
    pub fn toggle_active(&mut self) {
        let now = Instant::now();
        // 350ms debounce prevents key bounce from toggling mouse mode twice in rapid succession.
        if let Some(previous_toggle_at) = self.last_toggle_at {
            if now.duration_since(previous_toggle_at) < Duration::from_millis(350) {
                return;
            }
        }
        self.last_toggle_at = Some(now);

        let language = self.engine.ui_lang();
        if self.engine.is_mouse_active() {
            self.engine.set_mouse_active(false);
            if self.draw_border {
                self.engine.set_overlay(false);
            }
            self.engine.set_status(tr(language, "closed"));
        } else {
            if !platform::IS_WINDOWS {
                self.show_alert(tr(language, "tip"), tr(language, "mouse_win_only"));
            }
            self.engine.set_global_lock(true);
            self.engine.set_mouse_active(true);
            let layout_name = self.engine.current_layout().name.clone();
            if self.draw_border {
                self.engine.set_overlay(true);
                self.engine.set_status(tr_fmt(
                    language,
                    "activated_border",
                    &[("name", &layout_name)],
                ));
            } else {
                self.engine
                    .set_status(tr_fmt(language, "activated", &[("name", &layout_name)]));
            }
        }
        self.mark_worker_dirty();
    }

    pub fn switch_layout(&mut self, layout_index: usize) {
        let layout_count = self.engine.layouts().len();
        if layout_count == 0 {
            return;
        }
        self.engine.switch_layout(layout_index % layout_count);
        self.sync_region_buffers();
        self.mark_worker_dirty();
    }

    pub fn switch_layout_delta(&mut self, delta: isize) {
        let layout_count = self.engine.layouts().len();
        if layout_count == 0 {
            return;
        }
        let next_index = (self.engine.current_layout_index() as isize + delta)
            .rem_euclid(layout_count as isize) as usize;
        self.switch_layout(next_index);
    }

    pub fn add_layout(&mut self) {
        let next_number = self.engine.layouts().len() + 1;
        self.engine.add_layout(Layout {
            name: format!("界面{next_number}"),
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
            let language = self.engine.ui_lang();
            self.show_alert(tr(language, "tip"), tr(language, "keep_one_layout"));
            return;
        }
        self.sync_region_buffers();
        self.save_active_profile();
        self.mark_worker_dirty();
    }

    pub fn select_region(&mut self, region_index: usize) {
        if self.engine.select_region_with_autofill(region_index) {
            self.sync_region_buffers();
        }
    }

    pub fn select_region_delta(&mut self, delta: isize) {
        let region_count = self.engine.regions().len();
        if region_count == 0 {
            return;
        }
        let next_index = (self.engine.current_region_index() as isize + delta)
            .rem_euclid(region_count as isize) as usize;
        self.select_region(next_index);
    }

    pub fn add_region(&mut self) {
        self.engine.add_region_derived();
        self.sync_region_buffers();
    }

    pub fn dup_region(&mut self) {
        self.engine.dup_region();
        self.sync_region_buffers();
    }

    pub fn del_region_at(&mut self, region_index: usize) {
        if self.engine.regions().len() <= 1 {
            let language = self.engine.ui_lang();
            self.show_alert(tr(language, "tip"), tr(language, "keep_one_region"));
            return;
        }
        if self.engine.del_region_at(region_index) {
            self.sync_region_buffers();
        }
    }

    pub fn resize_region_from_cells(&mut self) {
        let language = self.engine.ui_lang();
        if self.region_is_locked() {
            self.show_alert(tr(language, "tip"), tr(language, "region_locked_resize_dot"));
            return;
        }
        let image_size = self.img_size();
        let region = self.cur_region_mut();
        let cell_width = parse_pos_float(&region.cell_w);
        let cell_height = parse_pos_float(&region.cell_h);
        match (cell_width, cell_height) {
            (Some(width), Some(height)) => {
                region.rx2 = region.rx1 + width * region.cols.max(1) as f64;
                region.ry2 = region.ry1 + height * region.rows.max(1) as f64;
                region.normalize_rect(image_size);
                self.refresh_overlay();
            }
            _ => {
                self.show_alert(tr(language, "tip"), tr(language, "need_cell_wh"));
            }
        }
    }

    pub fn edit_nudge(
        &mut self,
        delta_x: f64,
        delta_y: f64,
        delta_width: f64,
        delta_height: f64,
    ) {
        if self.engine.is_mouse_active() {
            return;
        }
        if self.region_is_locked() {
            let language = self.engine.ui_lang();
            self.engine
                .set_status(tr(language, "region_locked_resize"));
            return;
        }
        let image_size = self.img_size();
        let region = self.cur_region_mut();
        region.rx1 += delta_x;
        region.ry1 += delta_y;
        region.rx2 += delta_x + delta_width;
        region.ry2 += delta_y + delta_height;
        region.normalize_rect(image_size);
        self.refresh_overlay();
    }

    pub fn edit_inflate(&mut self, amount: f64) {
        if self.engine.is_mouse_active() {
            return;
        }
        if self.region_is_locked() {
            let language = self.engine.ui_lang();
            self.engine
                .set_status(tr(language, "region_locked_resize"));
            return;
        }
        let image_size = self.img_size();
        let region = self.cur_region_mut();
        region.rx1 -= amount;
        region.ry1 -= amount;
        region.rx2 += amount;
        region.ry2 += amount;
        region.normalize_rect(image_size);
        self.refresh_overlay();
    }

    pub fn open_link_dialog(&mut self, source_region_index: usize) {
        let region_count = self.engine.regions().len();
        if region_count < 2 {
            let language = self.engine.ui_lang();
            self.show_alert(tr(language, "tip"), tr(language, "need_two_regions"));
            return;
        }
        if source_region_index >= region_count {
            return;
        }
        let candidate_indices: Vec<usize> = (0..region_count)
            .filter(|&index| index != source_region_index)
            .collect();
        self.link_dialog = Some(LinkDialogState {
            source_region_index,
            candidate_indices,
            selected_choice: 0,
        });
    }

    pub fn apply_region_link(
        &mut self,
        source_region_index: usize,
        target_region_index: usize,
    ) {
        if let Some((direction, replaced_index)) = self
            .engine
            .link_regions(source_region_index, target_region_index)
        {
            let regions = self.engine.regions();
            let source_name = regions[source_region_index].name.clone();
            let target_name = regions[target_region_index].name.clone();
            let direction_label = direction.zh_label();
            let mut status_message =
                format!("已双向链接：{source_name} —{direction_label}→ {target_name}");
            if let Some(previous_index) = replaced_index {
                if previous_index != target_region_index {
                    let old_name = regions
                        .get(previous_index)
                        .map(|region| region.name.clone())
                        .unwrap_or_else(|| previous_index.to_string());
                    status_message.push_str(&format!("（覆盖原链接→{old_name}）"));
                }
            }
            status_message.push_str(&format!("（{direction_label}向跨区已开）"));
            self.engine.set_status(status_message);
        }
    }

    pub fn clear_links_at(&mut self, region_index: usize) {
        let _ = self.engine.clear_region_links(region_index);
    }

    pub fn open_feature_points(&mut self, layout_index: usize) {
        if layout_index >= self.engine.layouts().len() {
            return;
        }
        let language = self.engine.ui_lang();
        let points = self.engine.layouts()[layout_index].feature_points.clone();
        let tolerance = points.first().map(|point| point.tol).unwrap_or(15);
        let hint = if self.image.is_none() {
            tr(language, "fp_no_img").to_string()
        } else {
            String::new()
        };
        let hint_color = if self.image.is_none() {
            egui::Color32::from_rgb(0xC6, 0x28, 0x28)
        } else {
            egui::Color32::from_rgb(0x15, 0x65, 0xC0)
        };
        self.feature_dialog = Some(FeatureDialogState {
            layout_index,
            points,
            tolerance_input: tolerance.to_string(),
            selected_index: None,
            picking_enabled: false,
            hint,
            hint_color,
        });
    }

    pub fn clear_feature_points(&mut self, layout_index: usize) {
        if layout_index >= self.engine.layouts().len() {
            return;
        }
        let language = self.engine.ui_lang();
        let layout_name = self.engine.layouts()[layout_index].name.clone();
        if self.engine.layouts()[layout_index]
            .feature_points
            .is_empty()
        {
            self.engine
                .set_status(tr_fmt(language, "fp_none", &[("name", &layout_name)]));
            return;
        }
        self.engine.layouts_mut()[layout_index]
            .feature_points
            .clear();
        self.save_active_profile();
        self.engine.set_status(tr_fmt(
            language,
            "fp_cleared_status",
            &[("name", &layout_name)],
        ));
        self.mark_worker_dirty();
    }

    pub fn open_hotkey_dialog(&mut self) {
        self.hotkey_dialog = Some(HotkeyDialogState {
            keys: self.engine.hotkeys().clone(),
            layout_keys: self
                .engine
                .layouts()
                .iter()
                .map(|layout| layout.switch_key.clone())
                .collect(),
            waiting_target: None,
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
            Ok(loaded_image) => {
                let rgb_image = loaded_image.to_rgb8();
                self.set_image(rgb_image);
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("image")
                    .to_string();
                self.engine.set_status(file_name);
            }
            Err(error) => {
                let language = self.engine.ui_lang();
                let message = tr_fmt(language, "open_fail", &[("e", &error.to_string())]);
                self.show_alert(tr(language, "open_title"), message);
            }
        }
    }

    pub fn paste_clipboard_image(&mut self) {
        let language = self.engine.ui_lang();
        match platform::grab_clipboard_image() {
            Ok(Some(rgb_image)) => {
                self.set_image(rgb_image);
                self.engine.set_status(tr(language, "from_clipboard"));
            }
            Ok(None) => {
                self.show_alert(tr(language, "clip_title"), tr(language, "clip_empty"));
            }
            Err(_) => {
                self.show_alert(tr(language, "clip_title"), tr(language, "clip_fail"));
            }
        }
    }

    pub fn set_image(&mut self, rgb_image: RgbImage) {
        let image_size = Some((rgb_image.width(), rgb_image.height()));
        self.image = Some(rgb_image);
        self.texture = None;
        self.image_version = self.image_version.wrapping_add(1);
        self.engine.set_image_size(image_size);
        self.mark_worker_dirty();
    }

    pub fn use_image_resolution(&mut self) {
        let Some((image_width, image_height)) = self.img_size() else {
            let language = self.engine.ui_lang();
            self.show_alert(tr(language, "tip"), tr(language, "need_screenshot"));
            return;
        };
        let layout = self.cur_layout_mut();
        layout.res_w = image_width.to_string();
        layout.res_h = image_height.to_string();
        self.refresh_overlay();
        self.mark_worker_dirty();
    }

    pub fn begin_capture(&mut self, target: CaptureTarget) {
        let language = self.engine.ui_lang();
        self.capturing = Some(target);
        self.capture_started = Instant::now();
        self.capture_feedback = None;
        self.engine.set_status(tr(language, "capture_status"));
        self.mark_worker_dirty();
    }

    pub fn cancel_capture(&mut self) {
        if self.capturing.is_none() {
            return;
        }
        let language = self.engine.ui_lang();
        self.capturing = None;
        let message = tr(language, "capture_cancelled").to_string();
        self.capture_feedback = Some((false, message.clone(), Instant::now()));
        self.engine.set_status(message);
        self.mark_worker_dirty();
    }

    pub fn complete_capture_key(&mut self, raw_key_symbol: &str) {
        let Some(target) = self.capturing.clone() else {
            return;
        };
        let key_symbol = norm_keysym(raw_key_symbol);
        if key_symbol == "escape" {
            self.cancel_capture();
            return;
        }
        let bound_symbol = if key_symbol == "backspace" || key_symbol == "delete" {
            String::new()
        } else {
            key_symbol
        };

        match &target {
            CaptureTarget::Hotkey(action_name) => {
                self.engine
                    .hotkeys_mut()
                    .insert(action_name.clone(), bound_symbol.clone());
                self.save_active_profile();
            }
            CaptureTarget::Layout(layout_index) => {
                if *layout_index < self.engine.layouts().len() {
                    self.engine.layouts_mut()[*layout_index].switch_key = bound_symbol.clone();
                    self.save_active_profile();
                }
            }
        }

        let language = self.engine.ui_lang();
        let display_key = if bound_symbol.is_empty() {
            tr(language, "capture_empty").to_string()
        } else {
            pretty_key(&bound_symbol)
        };
        let message = tr_fmt(language, "capture_set", &[("key", &display_key)]);
        self.capturing = None;
        self.capture_feedback = Some((true, message.clone(), Instant::now()));
        self.recently_bound = Some((target, Instant::now()));
        self.engine.set_status(message);
        self.mark_worker_dirty();
    }

    pub fn save_active_profile(&mut self) {
        if self.engine.save_profile().is_ok() {
            self.config_names = self.engine.list_profiles();
            let active_name = self.engine.active_config().to_string();
            self.config_combo_selected = active_name.clone();
            let language = self.engine.ui_lang();
            self.engine.set_status(tr_fmt(
                language,
                "saved_config",
                &[("name", &active_name)],
            ));
        }
    }

    pub fn copy_json_to_clipboard(&mut self) {
        if let Ok(json_text) = self.engine.export_json() {
            let _ = platform::copy_text_to_clipboard(&json_text);
            let language = self.engine.ui_lang();
            self.engine.set_status(tr(language, "copied"));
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
        if let Ok(json_text) = self.engine.export_json() {
            if std::fs::write(&path, json_text).is_ok() {
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("config.json")
                    .to_string();
                let language = self.engine.ui_lang();
                self.engine
                    .set_status(tr_fmt(language, "saved_file", &[("name", &file_name)]));
            }
        }
    }

    pub fn switch_to_config(&mut self, profile_name: &str) {
        match self.engine.load_profile(profile_name) {
            Ok(()) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(error) => {
                let language = self.engine.ui_lang();
                let message = tr_fmt(language, "cfg_read_fail", &[("e", &error)]);
                self.show_alert(tr(language, "error"), message);
            }
        }
    }

    pub fn create_new_config_file(&mut self, profile_name: &str) {
        match self.engine.create_new_profile(profile_name) {
            Ok(()) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(error) => {
                let language = self.engine.ui_lang();
                let message = tr_fmt(language, "cfg_create_fail", &[("e", &error)]);
                self.show_alert(tr(language, "error"), message);
            }
        }
    }

    pub fn perform_save_as(&mut self, profile_name: &str) {
        match self.engine.save_profile_as(profile_name) {
            Ok(saved_name) => {
                self.config_names = self.engine.list_profiles();
                self.config_combo_selected = saved_name;
            }
            Err(error) => {
                let language = self.engine.ui_lang();
                let message = tr_fmt(language, "cfg_save_fail", &[("e", &error)]);
                self.show_alert(tr(language, "error"), message);
            }
        }
    }

    pub fn perform_delete_config(&mut self, profile_name: &str) {
        match self.engine.delete_profile_by_name(profile_name) {
            Ok(remaining_profiles) => {
                self.config_names = remaining_profiles;
                self.config_combo_selected = self.engine.active_config().to_string();
                self.sync_region_buffers();
                self.mark_worker_dirty();
            }
            Err(error) => {
                let language = self.engine.ui_lang();
                let message = tr_fmt(language, "cfg_del_fail", &[("e", &error)]);
                self.show_alert(tr(language, "error"), message);
            }
        }
    }

    pub fn move_to_current(&mut self) {
        let _ = self.engine.move_to_current();
    }

    pub fn step_cell(&mut self, delta_col: isize, delta_row: isize) {
        let outcome = self.engine.step(delta_col, delta_row);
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
    pub fn dispatch_action(&mut self, action_name: &str) {
        let now = Instant::now();
        let debounce_gap = if is_cell_like_action(action_name) {
            Duration::from_millis(28)
        } else {
            Duration::from_millis(180)
        };
        if let Some(previous_fired_at) = self.last_action_fired_at.get(action_name) {
            if now.duration_since(*previous_fired_at) < debounce_gap {
                return;
            }
        }
        self.last_action_fired_at
            .insert(action_name.to_string(), now);

        match action_name {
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

        match action_name {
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
        while let Some(event) = self.engine.try_recv_worker_event() {
            match event {
                WorkerEvent::Action(action_name) => self.dispatch_action(&action_name),
                WorkerEvent::SwitchLayout(layout_index) => {
                    if layout_index < self.engine.layouts().len() {
                        self.switch_layout(layout_index);
                    }
                }
                WorkerEvent::FeatureSwitchLayout(layout_index) => {
                    if layout_index < self.engine.layouts().len()
                        && layout_index != self.engine.current_layout_index()
                    {
                        let layout_name = self.engine.layouts()[layout_index].name.clone();
                        self.switch_layout(layout_index);
                        let language = self.engine.ui_lang();
                        self.engine.set_status(tr_fmt(
                            language,
                            "fp_match",
                            &[("name", &layout_name)],
                        ));
                    }
                }
            }
        }
    }

    fn handle_keyboard_input(&mut self, egui_context: &egui::Context) {
        if self.capturing.is_some() {
            if egui_context.input(|input| input.pointer.secondary_clicked()) {
                self.cancel_capture();
                return;
            }
            if let Some(key_symbol) = poll_pressed_keysym(egui_context) {
                self.complete_capture_key(&key_symbol);
            }
            return;
        }

        let language = self.engine.ui_lang();
        if let Some(ref mut dialog) = self.feature_dialog {
            if dialog.picking_enabled
                && egui_context.input(|input| input.key_pressed(egui::Key::Escape))
            {
                dialog.picking_enabled = false;
                dialog.hint = tr(language, "fp_stopped").to_string();
                dialog.hint_color = egui::Color32::from_rgb(0x66, 0x66, 0x66);
                return;
            }
        }

        if let Some(ref mut hotkey_dialog) = self.hotkey_dialog {
            if hotkey_dialog.waiting_target.is_some() {
                if let Some(raw_key_symbol) = poll_pressed_keysym(egui_context) {
                    let key_symbol = norm_keysym(&raw_key_symbol);
                    if key_symbol == "escape" {
                        hotkey_dialog.waiting_target = None;
                        hotkey_dialog.hint.clear();
                    } else {
                        let bound_symbol = if key_symbol == "backspace" || key_symbol == "delete" {
                            String::new()
                        } else {
                            key_symbol
                        };
                        match hotkey_dialog.waiting_target.take() {
                            Some(CaptureTarget::Hotkey(action_name)) => {
                                hotkey_dialog.keys.insert(action_name, bound_symbol);
                            }
                            Some(CaptureTarget::Layout(layout_index))
                                if layout_index < hotkey_dialog.layout_keys.len() =>
                            {
                                hotkey_dialog.layout_keys[layout_index] = bound_symbol;
                            }
                            _ => {}
                        }
                        hotkey_dialog.hint.clear();
                    }
                }
                return;
            }
        }

        if self.modal.is_some() || egui_context.wants_keyboard_input() {
            return;
        }

        let (modifiers, events) = egui_context.input(|input| (input.modifiers, input.events.clone()));
        for event in events {
            match event {
                egui::Event::Key {
                    key, pressed: true, ..
                } if modifiers.ctrl => {
                    let step = if modifiers.shift { 10.0 } else { 1.0 };
                    match key {
                        egui::Key::ArrowLeft => self.edit_nudge(0.0, 0.0, -step, 0.0),
                        egui::Key::ArrowRight => self.edit_nudge(0.0, 0.0, step, 0.0),
                        egui::Key::ArrowUp => self.edit_nudge(0.0, 0.0, 0.0, -step),
                        egui::Key::ArrowDown => self.edit_nudge(0.0, 0.0, 0.0, step),
                        _ => {}
                    }
                }
                egui::Event::Text(text) => match text.as_str() {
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
    fn update(&mut self, egui_context: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_worker_events();
        self.handle_keyboard_input(egui_context);

        if let Some((_, _, timestamp)) = &self.capture_feedback {
            if timestamp.elapsed() > Duration::from_millis(1600) {
                self.capture_feedback = None;
            } else {
                egui_context.request_repaint_after(Duration::from_millis(100));
            }
        }
        if let Some((_, timestamp)) = &self.recently_bound {
            if timestamp.elapsed() > Duration::from_millis(1600) {
                self.recently_bound = None;
            }
        }
        if self.capturing.is_some() {
            egui_context.request_repaint_after(Duration::from_millis(280));
        }

        egui::TopBottomPanel::bottom("bottom_bar")
            .resizable(false)
            .frame(
                egui::Frame::side_top_panel(&egui_context.style())
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(egui_context, |ui| {
                ui::bottom_bar::render(self, ui);
            });

        egui::SidePanel::left("left_panel")
            .exact_width(320.0)
            .resizable(false)
            .frame(
                egui::Frame::side_top_panel(&egui_context.style())
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(egui_context, |ui| {
                ui::left_panel::render(self, ui);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(0x1E, 0x1E, 0x1E)))
            .show(egui_context, |ui| {
                ui::canvas::render(self, egui_context, ui);
            });

        ui::dialogs::render(self, egui_context);

        let wants_keyboard = egui_context.wants_keyboard_input();
        if wants_keyboard != self.ui_wants_keyboard {
            self.ui_wants_keyboard = wants_keyboard;
            self.mark_worker_dirty();
        }

        self.flush_worker_sync();
    }

    fn on_exit(&mut self, _gl_context: Option<&eframe::glow::Context>) {
        self.save_active_profile();
        platform::set_process_priority(false);
        self.engine.set_overlay(false);
        self.engine.stop_workers();
    }
}
