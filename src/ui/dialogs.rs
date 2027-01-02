//! 浮动对话框渲染模块：特征色点、区域链接、全部快捷键与悬浮界面切换器。

use crate::app::{BagbuddyApp, CaptureTarget};
use crate::i18n::{tr, tr_fmt};
use crate::keys::{default_hotkeys, hotkey_action_title, pretty_key};
use crate::model::FeaturePoint;
use egui::{Color32, RichText, ScrollArea};
use std::collections::BTreeMap;

/// 特征色点配置弹窗的临时编辑状态。
#[derive(Debug, Clone)]
pub struct FeatureDialogState {
    pub layout_index: usize,
    pub points: Vec<FeaturePoint>,
    pub tolerance_input: String,
    pub selected_index: Option<usize>,
    pub picking_enabled: bool,
    pub hint: String,
    pub hint_color: Color32,
}

/// 区域跨区链接选择弹窗的临时状态。
#[derive(Debug, Clone)]
pub struct LinkDialogState {
    pub source_region_index: usize,
    pub candidate_indices: Vec<usize>,
    pub selected_choice: usize,
}

/// 全部快捷键设置弹窗的临时编辑状态。
#[derive(Debug, Clone)]
pub struct HotkeyDialogState {
    pub keys: BTreeMap<String, String>,
    pub layout_keys: Vec<String>,
    pub waiting_target: Option<CaptureTarget>,
    pub hint: String,
}

/// 渲染所有打开中的浮动窗口及居中模态弹窗。
pub fn render(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    render_feature_dialog(app, egui_context);
    render_link_dialog(app, egui_context);
    render_hotkey_dialog(app, egui_context);
    render_switcher_window(app, egui_context);
    crate::ui::modals::render(app, egui_context);
}

fn render_feature_dialog(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    let Some(mut dialog) = app.feature_dialog.take() else {
        return;
    };
    let language = app.engine.ui_lang();
    let layout_name = app
        .engine
        .layouts()
        .get(dialog.layout_index)
        .map(|layout| layout.name.clone())
        .unwrap_or_default();
    let title = tr_fmt(language, "fp_title", &[("name", &layout_name)]);

    let mut is_open = true;
    let mut should_save = false;
    let mut should_cancel = false;
    let mut request_clear_confirm = false;
    let mut needs_image_alert = false;
    let mut switch_to_layout: Option<usize> = None;

    egui::Window::new(title)
        .open(&mut is_open)
        .resizable(true)
        .default_size([430.0, 440.0])
        .show(egui_context, |ui| {
            ui.label(tr(language, "fp_tip"));
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(tr(language, "fp_tol"));
                ui.add(egui::TextEdit::singleline(&mut dialog.tolerance_input).desired_width(50.0));
                ui.label(tr(language, "fp_tol_hint"));
            });

            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(Color32::WHITE)
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    Color32::from_rgb(0xCC, 0xCC, 0xCC),
                ))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("fp_points_list")
                        .min_scrolled_height(180.0)
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (point_index, point) in dialog.points.iter().enumerate() {
                                let point_label = format!(
                                    "{}. ({:.1}, {:.1})  RGB({},{},{})  ±{}",
                                    point_index + 1,
                                    point.x,
                                    point.y,
                                    point.r,
                                    point.g,
                                    point.b,
                                    point.tol
                                );
                                let is_selected = dialog.selected_index == Some(point_index);
                                if ui.selectable_label(is_selected, point_label).clicked() {
                                    dialog.selected_index = Some(point_index);
                                }
                            }
                        });
                });

            ui.add_space(4.0);
            ui.columns(3, |columns| {
                let pick_button = if dialog.picking_enabled {
                    egui::Button::new(tr(language, "fp_stop"))
                        .fill(Color32::from_rgb(0xFF, 0xF5, 0x9D))
                } else {
                    egui::Button::new(tr(language, "fp_start"))
                };
                if columns[0]
                    .add_sized([columns[0].available_width(), 24.0], pick_button)
                    .clicked()
                {
                    if dialog.picking_enabled {
                        dialog.picking_enabled = false;
                        dialog.hint = tr(language, "fp_stopped").to_string();
                        dialog.hint_color = Color32::from_rgb(0x66, 0x66, 0x66);
                    } else if app.image.is_none() {
                        needs_image_alert = true;
                    } else {
                        if app.engine.current_layout_index() != dialog.layout_index {
                            switch_to_layout = Some(dialog.layout_index);
                        }
                        dialog.picking_enabled = true;
                        dialog.hint = tr(language, "fp_picking").to_string();
                        dialog.hint_color = Color32::from_rgb(0x15, 0x65, 0xC0);
                    }
                }
                if columns[1]
                    .add_sized(
                        [columns[1].available_width(), 24.0],
                        egui::Button::new(tr(language, "fp_del_sel")),
                    )
                    .clicked()
                {
                    if let Some(selected_index) = dialog.selected_index {
                        if selected_index < dialog.points.len() {
                            dialog.points.remove(selected_index);
                            dialog.selected_index = None;
                        }
                    }
                }
                if columns[2]
                    .add_sized(
                        [columns[2].available_width(), 24.0],
                        egui::Button::new(tr(language, "fp_clear")),
                    )
                    .clicked()
                    && !dialog.points.is_empty()
                {
                    request_clear_confirm = true;
                }
            });

            ui.add_space(4.0);
            ui.columns(2, |columns| {
                let save_button = egui::Button::new(tr(language, "fp_save"))
                    .fill(Color32::from_rgb(0xC8, 0xE6, 0xC9));
                if columns[0]
                    .add_sized([columns[0].available_width(), 26.0], save_button)
                    .clicked()
                {
                    should_save = true;
                }
                if columns[1]
                    .add_sized(
                        [columns[1].available_width(), 26.0],
                        egui::Button::new(tr(language, "cancel")),
                    )
                    .clicked()
                {
                    should_cancel = true;
                }
            });

            if !dialog.hint.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(&dialog.hint).color(dialog.hint_color));
            }
        });

    if let Some(target_layout_index) = switch_to_layout {
        app.switch_layout(target_layout_index);
    }
    if needs_image_alert {
        app.show_alert(tr(language, "tip"), tr(language, "fp_need_img"));
    }
    if request_clear_confirm {
        app.open_confirm_clear_features_modal();
    }

    if should_save {
        let tolerance = dialog
            .tolerance_input
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        app.commit_feature_points(dialog.layout_index, dialog.points, tolerance);
    } else if is_open && !should_cancel {
        app.feature_dialog = Some(dialog);
    }
}

fn render_link_dialog(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    let Some(mut dialog) = app.link_dialog.take() else {
        return;
    };
    let language = app.engine.ui_lang();
    let regions = app.cur_layout().regions.clone();
    if dialog.source_region_index >= regions.len() || dialog.candidate_indices.is_empty() {
        return;
    }
    let source_name = regions[dialog.source_region_index].name.clone();
    let mut is_open = true;
    let mut confirmed_target_index: Option<usize> = None;
    let mut cancelled = false;

    egui::Window::new(tr(language, "link_title"))
        .open(&mut is_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(egui_context, |ui| {
            ui.label(tr_fmt(language, "link_label", &[("name", &source_name)]));
            ui.add_space(4.0);
            for (choice_index, &region_index) in dialog.candidate_indices.iter().enumerate() {
                if let Some(region) = regions.get(region_index) {
                    let region_label = format!("{}. {}", region_index + 1, region.name);
                    if ui
                        .selectable_label(dialog.selected_choice == choice_index, region_label)
                        .clicked()
                    {
                        dialog.selected_choice = choice_index;
                    }
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr(language, "ok")).clicked() {
                    if let Some(&target_region_index) =
                        dialog.candidate_indices.get(dialog.selected_choice)
                    {
                        confirmed_target_index = Some(target_region_index);
                    }
                }
                if ui.button(tr(language, "cancel")).clicked() {
                    cancelled = true;
                }
            });
        });

    if let Some(target_region_index) = confirmed_target_index {
        app.apply_region_link(dialog.source_region_index, target_region_index);
    } else if is_open && !cancelled {
        app.link_dialog = Some(dialog);
    }
}

fn render_hotkey_dialog(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    let Some(mut dialog) = app.hotkey_dialog.take() else {
        return;
    };
    let language = app.engine.ui_lang();
    let layout_names: Vec<String> = app
        .engine
        .layouts()
        .iter()
        .map(|layout| layout.name.clone())
        .collect();

    let mut is_open = true;
    let mut should_save = false;
    let mut should_cancel = false;

    egui::Window::new(tr(language, "hk_dlg_title"))
        .open(&mut is_open)
        .resizable(true)
        .default_size([460.0, 520.0])
        .show(egui_context, |ui| {
            ui.label(tr(language, "hk_dlg_tip"));
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("hk_dlg_scroll")
                .max_height(410.0)
                .show(ui, |ui| {
                    let groups: &[(&str, &[&str])] = &[
                        (
                            "hk_group_cell",
                            &["cell_left", "cell_right", "cell_up", "cell_down"],
                        ),
                        ("hk_group_region", &["prev_region", "next_region"]),
                        (
                            "hk_group_other",
                            &[
                                "prev_layout",
                                "next_layout",
                                "toggle_mouse",
                                "toggle_overlay",
                                "toggle_global_lock",
                                "cell_home",
                                "cell_again",
                            ],
                        ),
                    ];

                    for &(group_key, action_names) in groups {
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr(language, group_key)).strong());
                        egui::Grid::new(group_key)
                            .num_columns(3)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                for &action_name in action_names {
                                    ui.label(hotkey_action_title(language, action_name));
                                    let is_waiting = dialog.waiting_target
                                        == Some(CaptureTarget::Hotkey(action_name.to_string()));
                                    let key_label = if is_waiting {
                                        tr(language, "press_key").to_string()
                                    } else {
                                        let formatted_key = pretty_key(
                                            dialog
                                                .keys
                                                .get(action_name)
                                                .map(|symbol| symbol.as_str())
                                                .unwrap_or(""),
                                        );
                                        if formatted_key.is_empty() {
                                            tr(language, "hk_dlg_unset").to_string()
                                        } else {
                                            formatted_key
                                        }
                                    };
                                    let cell_bg = if is_waiting {
                                        Color32::from_rgb(0xFF, 0xF5, 0x9D)
                                    } else {
                                        Color32::from_rgb(0xF5, 0xF5, 0xF5)
                                    };
                                    egui::Frame::NONE
                                        .fill(cell_bg)
                                        .inner_margin(egui::Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.set_min_width(90.0);
                                            ui.label(key_label);
                                        });
                                    if ui.button(tr(language, "hk_dlg_change")).clicked() {
                                        dialog.waiting_target =
                                            Some(CaptureTarget::Hotkey(action_name.to_string()));
                                        dialog.hint = tr(language, "hk_listening").to_string();
                                    }
                                    ui.end_row();
                                }
                            });
                    }

                    ui.add_space(6.0);
                    ui.label(RichText::new(tr(language, "hk_dlg_section_layout")).strong());
                    egui::Grid::new("hk_dlg_layouts")
                        .num_columns(3)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            for (layout_index, layout_name) in layout_names.iter().enumerate() {
                                ui.label(tr_fmt(
                                    language,
                                    "hk_dlg_switch_to",
                                    &[("name", layout_name)],
                                ));
                                let is_waiting = dialog.waiting_target
                                    == Some(CaptureTarget::Layout(layout_index));
                                let key_label = if is_waiting {
                                    tr(language, "press_key").to_string()
                                } else {
                                    let raw_key_symbol = dialog
                                        .layout_keys
                                        .get(layout_index)
                                        .map(|symbol| symbol.as_str())
                                        .unwrap_or("");
                                    let formatted_key = pretty_key(raw_key_symbol);
                                    if formatted_key.is_empty() {
                                        tr(language, "hk_dlg_unset").to_string()
                                    } else {
                                        formatted_key
                                    }
                                };
                                let cell_bg = if is_waiting {
                                    Color32::from_rgb(0xFF, 0xF5, 0x9D)
                                } else {
                                    Color32::from_rgb(0xE3, 0xF2, 0xFD)
                                };
                                egui::Frame::NONE
                                    .fill(cell_bg)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.set_min_width(90.0);
                                        ui.label(key_label);
                                    });
                                if ui.button(tr(language, "hk_dlg_change")).clicked() {
                                    dialog.waiting_target =
                                        Some(CaptureTarget::Layout(layout_index));
                                    dialog.hint = tr(language, "hk_listening").to_string();
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr(language, "hk_dlg_reset")).clicked() {
                    dialog.keys = default_hotkeys();
                    for (layout_index, switch_key) in dialog.layout_keys.iter_mut().enumerate() {
                        *switch_key = format!("f{}", (layout_index + 1).min(12));
                    }
                    dialog.waiting_target = None;
                    dialog.hint.clear();
                }
                if ui.button(tr(language, "save")).clicked() {
                    should_save = true;
                }
                if ui.button(tr(language, "cancel")).clicked() {
                    should_cancel = true;
                }
            });

            if !dialog.hint.is_empty() {
                ui.label(RichText::new(&dialog.hint).color(Color32::from_rgb(0xC6, 0x28, 0x28)));
            }
        });

    if should_save {
        app.commit_hotkey_dialog(dialog.keys, dialog.layout_keys);
    } else if is_open && !should_cancel {
        app.hotkey_dialog = Some(dialog);
    }
}

fn render_switcher_window(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    if !app.switcher_open {
        return;
    }
    let language = app.engine.ui_lang();
    let mut is_open = app.switcher_open;
    let mut clicked_layout_index: Option<usize> = None;

    egui::Window::new(tr(language, "switcher_title"))
        .open(&mut is_open)
        .resizable(false)
        .default_pos([40.0, 80.0])
        .show(egui_context, |ui| {
            ui.label(
                RichText::new(tr(language, "switcher_tip"))
                    .color(Color32::from_rgb(0x55, 0x55, 0x55)),
            );
            ui.add_space(4.0);
            for (layout_index, layout) in app.engine.layouts().iter().enumerate() {
                let is_current = layout_index == app.engine.current_layout_index();
                let formatted_key = pretty_key(&layout.switch_key);
                let button_label = if formatted_key.is_empty() {
                    layout.name.clone()
                } else {
                    format!("{}   [{}]", layout.name, formatted_key)
                };
                let button_bg = if is_current {
                    Color32::from_rgb(0x15, 0x65, 0xC0)
                } else {
                    Color32::from_rgb(0x37, 0x47, 0x4F)
                };
                if ui
                    .add_sized(
                        [220.0, 26.0],
                        egui::Button::new(RichText::new(button_label).color(Color32::WHITE))
                            .fill(button_bg),
                    )
                    .clicked()
                {
                    clicked_layout_index = Some(layout_index);
                }
            }
        });

    app.switcher_open = is_open;
    if let Some(layout_index) = clicked_layout_index {
        app.switch_layout(layout_index);
    }
}
