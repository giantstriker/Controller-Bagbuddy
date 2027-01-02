//! 底部控制栏 UI 渲染模块：包含激活控制、目标分辨率设置与常用快捷键捕获条。

use crate::app::{BagbuddyApp, CaptureTarget};
use crate::i18n::{tr, tr_fmt, UiLang};
use crate::keys::{hotkey_action_title, hotkey_short_title, BOTTOM_BAR_HOTKEY_ACTIONS};
use crate::model::{preset_name_for, RES_PRESETS};
use crate::trajectory::MouseTrajectoryMode;
use crate::ui::hotkey_chip_button;
use egui::{Color32, RichText, Ui};

fn trajectory_mode_label(language: UiLang, trajectory_mode: MouseTrajectoryMode) -> &'static str {
    match trajectory_mode {
        MouseTrajectoryMode::HumanFast => tr(language, "traj_human_fast"),
        MouseTrajectoryMode::HumanNatural => tr(language, "traj_human_natural"),
        MouseTrajectoryMode::LinearFast => tr(language, "traj_linear_fast"),
    }
}

/// 渲染底部工具栏（三列：启用控制、目标分辨率、常用快捷键条）。
pub fn render(app: &mut BagbuddyApp, ui: &mut Ui) {
    let language = app.engine.ui_lang();

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(tr(language, "activate")).strong());
            ui.horizontal(|ui| {
                let hotkey_suffix = app.hk_suffix("toggle_mouse");
                let toggle_label = format!(
                    "{}{}",
                    tr(
                        language,
                        if app.engine.is_mouse_active() {
                            "active_on"
                        } else {
                            "active_off"
                        }
                    ),
                    hotkey_suffix
                );
                let toggle_bg = if app.engine.is_mouse_active() {
                    Color32::from_rgb(0x2E, 0x7D, 0x32)
                } else {
                    Color32::from_rgb(0x61, 0x61, 0x61)
                };
                let toggle_button = egui::Button::new(
                    RichText::new(toggle_label)
                        .color(Color32::WHITE)
                        .strong()
                        .size(14.0),
                )
                .fill(toggle_bg)
                .min_size(egui::vec2(138.0, 40.0));
                if ui.add(toggle_button).clicked() {
                    app.toggle_active();
                }

                if ui
                    .checkbox(&mut app.draw_border, tr(language, "draw_border"))
                    .changed()
                    && app.engine.is_mouse_active()
                {
                    let enabled = app.draw_border;
                    app.set_overlay(enabled);
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr(language, "trajectory_label"));
                let current_mode = app.trajectory_mode();
                let mut selected_mode = current_mode;
                egui::ComboBox::from_id_salt("trajectory_mode_combo")
                    .selected_text(trajectory_mode_label(language, current_mode))
                    .width(128.0)
                    .show_ui(ui, |ui| {
                        for candidate_mode in [
                            MouseTrajectoryMode::HumanFast,
                            MouseTrajectoryMode::HumanNatural,
                            MouseTrajectoryMode::LinearFast,
                        ] {
                            ui.selectable_value(
                                &mut selected_mode,
                                candidate_mode,
                                trajectory_mode_label(language, candidate_mode),
                            );
                        }
                    });
                if selected_mode != current_mode {
                    app.set_trajectory_mode(selected_mode);
                }

                ui.add_space(4.0);
                ui.label(tr(language, "jitter_label"));
                let current_jitter_px = app.landing_jitter_px();
                let mut jitter_px = current_jitter_px;
                if ui
                    .add(egui::DragValue::new(&mut jitter_px).range(0..=16))
                    .changed()
                    && jitter_px != current_jitter_px
                {
                    app.set_landing_jitter_px(jitter_px);
                }
            });
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        ui.vertical(|ui| {
            ui.label(RichText::new(tr(language, "resolution")).strong());
            let (target_width, target_height) = app.cur_layout().target_resolution();
            let current_preset = preset_name_for(target_width, target_height);
            let mut chosen_preset: Option<(u32, u32)> = None;

            egui::ComboBox::from_id_salt("res_preset_combo")
                .selected_text(current_preset)
                .width(190.0)
                .show_ui(ui, |ui| {
                    for &(preset_name, preset_width, preset_height) in RES_PRESETS {
                        if ui
                            .selectable_label(preset_name == current_preset, preset_name)
                            .clicked()
                            && preset_width > 0
                            && preset_height > 0
                        {
                            chosen_preset = Some((preset_width, preset_height));
                        }
                    }
                });

            if let Some((preset_width, preset_height)) = chosen_preset {
                let layout = app.cur_layout_mut();
                layout.res_w = preset_width.to_string();
                layout.res_h = preset_height.to_string();
                app.engine.set_status(tr_fmt(
                    language,
                    "res_set",
                    &[
                        ("w", &preset_width.to_string()),
                        ("h", &preset_height.to_string()),
                    ],
                ));
                app.refresh_overlay();
                app.mark_worker_dirty();
            }

            ui.horizontal(|ui| {
                ui.label(tr(language, "width"));
                let width_response = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_w).desired_width(54.0),
                );
                ui.label(tr(language, "height"));
                let height_response = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_h).desired_width(54.0),
                );
                if width_response.changed() || height_response.changed() {
                    app.refresh_overlay();
                    app.mark_worker_dirty();
                }
                if ui.button(tr(language, "use_image_res")).clicked() {
                    app.use_image_resolution();
                }
            });
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        ui.vertical(|ui| {
            ui.label(RichText::new(tr(language, "hotkeys_title")).strong());

            if let Some(ref target) = app.capturing {
                let target_name = match target {
                    CaptureTarget::Hotkey(action_name) => {
                        hotkey_action_title(language, action_name).to_string()
                    }
                    CaptureTarget::Layout(layout_index) => app
                        .engine
                        .layouts()
                        .get(*layout_index)
                        .map(|layout| layout.name.clone())
                        .unwrap_or_default(),
                };
                let hint = tr_fmt(language, "capture_hint", &[("name", &target_name)]);
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0xFF, 0xF3, 0xE0))
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(hint)
                                .color(Color32::from_rgb(0xE6, 0x51, 0x00))
                                .strong(),
                        );
                    });
            } else if let Some((succeeded, ref text, _)) = app.capture_feedback {
                let color = if succeeded {
                    Color32::from_rgb(0x2E, 0x7D, 0x32)
                } else {
                    Color32::from_rgb(0x75, 0x75, 0x75)
                };
                ui.label(RichText::new(text).color(color).strong());
            }

            let mut capture_action: Option<String> = None;
            egui::Grid::new("hotkey_bar_grid")
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for (action_index, &action_name) in BOTTOM_BAR_HOTKEY_ACTIONS.iter().enumerate()
                    {
                        ui.horizontal(|ui| {
                            ui.label(hotkey_short_title(language, action_name));
                            let target = CaptureTarget::Hotkey(action_name.to_string());
                            let raw_key_symbol = app
                                .engine
                                .hotkeys()
                                .get(action_name)
                                .map(|symbol| symbol.as_str())
                                .unwrap_or("");
                            if hotkey_chip_button(
                                ui,
                                app,
                                &target,
                                raw_key_symbol,
                                egui::vec2(46.0, 22.0),
                                None,
                            )
                            .clicked()
                            {
                                capture_action = Some(action_name.to_string());
                            }
                        });
                        if (action_index + 1) % 6 == 0 {
                            ui.end_row();
                        }
                    }
                });

            if let Some(action_name) = capture_action {
                app.begin_capture(CaptureTarget::Hotkey(action_name));
            }
        });
    });
}
