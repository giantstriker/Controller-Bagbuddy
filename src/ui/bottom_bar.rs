//! 底部控制栏 UI 渲染模块：包含激活控制、目标分辨率设置与常用快捷键捕获条。

use crate::app::{BagbuddyApp, CaptureTarget};
use crate::i18n::{tr, tr_fmt};
use crate::keys::{hotkey_action_title, hotkey_short_title, pretty_key, BOTTOM_BAR_HOTKEY_ACTIONS};
use crate::model::{preset_name_for, RES_PRESETS};
use crate::ui::left_panel::chip_colors;
use egui::{Color32, RichText, Ui};

/// 渲染底部工具栏（三列：启用控制、目标分辨率、常用快捷键条）。
pub fn render(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(tr(lang, "activate")).strong());
            ui.horizontal(|ui| {
                let extra = app.hk_suffix("toggle_mouse");
                let act_txt = format!(
                    "{}{}",
                    tr(lang, if app.mouse_on { "active_on" } else { "active_off" }),
                    extra
                );
                let act_bg = if app.mouse_on {
                    Color32::from_rgb(0x2E, 0x7D, 0x32)
                } else {
                    Color32::from_rgb(0x61, 0x61, 0x61)
                };
                let btn = egui::Button::new(
                    RichText::new(act_txt)
                        .color(Color32::WHITE)
                        .strong()
                        .size(14.0),
                )
                .fill(act_bg)
                .min_size(egui::vec2(138.0, 40.0));
                if ui.add(btn).clicked() {
                    app.toggle_active();
                }

                if ui.checkbox(&mut app.draw_border, tr(lang, "draw_border")).changed() && app.mouse_on {
                    let on = app.draw_border;
                    app.set_overlay(on);
                }
            });
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        ui.vertical(|ui| {
            ui.label(RichText::new(tr(lang, "resolution")).strong());
            let (tw, th) = app.cur_layout().target_resolution();
            let current_preset = preset_name_for(tw, th);
            let mut chosen_preset: Option<(u32, u32)> = None;

            egui::ComboBox::from_id_salt("res_preset_combo")
                .selected_text(current_preset)
                .width(190.0)
                .show_ui(ui, |ui| {
                    for &(name, pw, ph) in RES_PRESETS {
                        if ui.selectable_label(name == current_preset, name).clicked() && pw > 0 && ph > 0 {
                            chosen_preset = Some((pw, ph));
                        }
                    }
                });

            if let Some((pw, ph)) = chosen_preset {
                let lay = app.cur_layout_mut();
                lay.res_w = pw.to_string();
                lay.res_h = ph.to_string();
                app.status_text = tr_fmt(
                    lang,
                    "res_set",
                    &[("w", &pw.to_string()), ("h", &ph.to_string())],
                );
                app.refresh_overlay();
                app.mark_worker_dirty();
            }

            ui.horizontal(|ui| {
                ui.label(tr(lang, "width"));
                let rw = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_w).desired_width(54.0),
                );
                ui.label(tr(lang, "height"));
                let rh = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_h).desired_width(54.0),
                );
                if rw.changed() || rh.changed() {
                    app.refresh_overlay();
                    app.mark_worker_dirty();
                }
                if ui.button(tr(lang, "use_image_res")).clicked() {
                    app.use_image_resolution();
                }
            });
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        ui.vertical(|ui| {
            ui.label(RichText::new(tr(lang, "hotkeys_title")).strong());

            if let Some(ref target) = app.capturing {
                let name = match target {
                    CaptureTarget::Hotkey(act) => hotkey_action_title(lang, act).to_string(),
                    CaptureTarget::Layout(idx) => app
                        .layouts
                        .get(*idx)
                        .map(|l| l.name.clone())
                        .unwrap_or_default(),
                };
                let hint = tr_fmt(lang, "capture_hint", &[("name", &name)]);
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
            } else if let Some((ok, ref text, _)) = app.capture_feedback {
                let color = if ok {
                    Color32::from_rgb(0x2E, 0x7D, 0x32)
                } else {
                    Color32::from_rgb(0x75, 0x75, 0x75)
                };
                ui.label(RichText::new(text).color(color).strong());
            }

            let mut to_capture: Option<String> = None;
            egui::Grid::new("hotkey_bar_grid")
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for (i, &act) in BOTTOM_BAR_HOTKEY_ACTIONS.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(hotkey_short_title(lang, act));
                            let target = CaptureTarget::Hotkey(act.to_string());
                            let is_cap = app.capturing.as_ref() == Some(&target);
                            let is_recent = app
                                .recently_bound
                                .as_ref()
                                .map(|(t, _)| t == &target)
                                .unwrap_or(false);
                            let key_txt = if is_cap {
                                tr(lang, "press_key").to_string()
                            } else {
                                let raw = app.hotkeys.get(act).map(|s| s.as_str()).unwrap_or("");
                                let p = pretty_key(raw);
                                if p.is_empty() {
                                    tr(lang, "unset").to_string()
                                } else {
                                    p
                                }
                            };
                            let (kbg, kfg) = chip_colors(
                                is_cap,
                                is_recent,
                                app.capture_started.elapsed().as_millis(),
                            );
                            let mut btn = egui::Button::new(RichText::new(key_txt).color(kfg))
                                .min_size(egui::vec2(46.0, 22.0));
                            if let Some(bg) = kbg {
                                btn = btn.fill(bg);
                            }
                            if ui.add(btn).clicked() {
                                to_capture = Some(act.to_string());
                            }
                        });
                        if (i + 1) % 6 == 0 {
                            ui.end_row();
                        }
                    }
                });

            if let Some(act) = to_capture {
                app.begin_capture(CaptureTarget::Hotkey(act));
            }
        });
    });
}
