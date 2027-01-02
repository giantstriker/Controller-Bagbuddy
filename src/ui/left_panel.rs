//! 左侧控制面板 UI 模块：提供截图加载、全局锁定、覆盖层开关、界面/区域管理、网格参数与多游戏配置切换。

use crate::app::{BagbuddyApp, CaptureTarget, ModalDialog};
use crate::config;
use crate::i18n::tr;
use crate::model::round3;
use crate::ui::hotkey_chip_button;
use egui::{Color32, RichText, ScrollArea, Ui};

/// 渲染左侧固定宽度配置面板。
pub fn render(app: &mut BagbuddyApp, ui: &mut Ui) {
    ScrollArea::vertical()
        .id_salt("left_main_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_top_toolbar(app, ui);
            ui.add_space(6.0);
            render_layouts_section(app, ui);
            ui.add_space(6.0);
            render_regions_section(app, ui);
            render_region_grid_params(app, ui);
            ui.add_space(6.0);
            render_profile_section(app, ui);
            ui.add_space(4.0);
            render_info_footer(app, ui);
        });
}

fn render_top_toolbar(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    ui.horizontal(|ui| {
        if ui.button(tr(lang, "open_screenshot")).clicked() {
            app.load_image_dialog();
        }
        if ui.button(tr(lang, "paste_screenshot")).clicked() {
            app.paste_clipboard_image();
        }
        let lang_btn = egui::Button::new(RichText::new(tr(lang, "lang_btn")).color(Color32::WHITE))
            .fill(Color32::from_rgb(0x15, 0x65, 0xC0));
        if ui.add(lang_btn).clicked() {
            app.toggle_language();
        }
    });

    ui.add_space(4.0);

    let lock_label = format!("{}{}", tr(lang, "global_lock"), app.hk_suffix("toggle_global_lock"));
    if ui.checkbox(&mut app.global_lock, lock_label).changed() {
        app.status_text = tr(
            lang,
            if app.global_lock { "lock_on" } else { "lock_off" },
        )
        .to_string();
    }

    let ov_text = format!(
        "{}{}",
        tr(lang, if app.overlay_on { "overlay_on" } else { "overlay_off" }),
        app.hk_suffix("toggle_overlay")
    );
    let ov_bg = if app.overlay_on {
        Color32::from_rgb(0x15, 0x65, 0xC0)
    } else {
        Color32::from_rgb(0x44, 0x44, 0x44)
    };
    if ui
        .add_sized(
            [ui.available_width(), 24.0],
            egui::Button::new(RichText::new(ov_text).color(Color32::WHITE)).fill(ov_bg),
        )
        .clicked()
    {
        app.toggle_overlay();
    }
}

fn render_layouts_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    ui.label(RichText::new(tr(lang, "layouts_title")).strong());
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC)))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("layouts_list_scroll")
                .max_height(125.0)
                .min_scrolled_height(125.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut action_switch: Option<usize> = None;
                    let mut action_rename: Option<usize> = None;
                    let mut action_capture: Option<usize> = None;
                    let mut action_open_fp: Option<usize> = None;
                    let mut action_clear_fp: Option<usize> = None;

                    for (i, lay) in app.layouts.iter().enumerate() {
                        let is_cur = i == app.layout_i;
                        let row_bg = if is_cur {
                            Color32::from_rgb(0xBB, 0xDE, 0xFB)
                        } else {
                            Color32::WHITE
                        };
                        egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let prefix = if is_cur { "► " } else { "   " };
                                let label_resp = ui.add(
                                    egui::Label::new(format!("{prefix}{}", lay.name))
                                        .sense(egui::Sense::click())
                                        .truncate(),
                                );
                                if label_resp.clicked() {
                                    action_switch = Some(i);
                                }
                                label_resp.context_menu(|ui| {
                                    if ui.button(tr(lang, "menu_rename_layout")).clicked() {
                                        action_rename = Some(i);
                                        ui.close_menu();
                                    }
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let has_fp = !lay.feature_points.is_empty();
                                        let fp_bg = if has_fp {
                                            Color32::from_rgb(0xC8, 0xE6, 0xC9)
                                        } else {
                                            Color32::from_rgb(0xE0, 0xE0, 0xE0)
                                        };
                                        let fp_fg = if has_fp {
                                            Color32::from_rgb(0x1B, 0x5E, 0x20)
                                        } else {
                                            Color32::from_rgb(0x66, 0x66, 0x66)
                                        };
                                        let fp_resp = ui.add(
                                            egui::Button::new(
                                                RichText::new(tr(lang, "color_btn"))
                                                    .color(fp_fg)
                                                    .size(11.0),
                                            )
                                            .fill(fp_bg)
                                            .min_size(egui::vec2(28.0, 20.0)),
                                        );
                                        if fp_resp.clicked() {
                                            action_open_fp = Some(i);
                                        }
                                        if fp_resp.secondary_clicked() {
                                            action_clear_fp = Some(i);
                                        }

                                        let target = CaptureTarget::Layout(i);
                                        if hotkey_chip_button(
                                            ui,
                                            app,
                                            &target,
                                            &lay.switch_key,
                                            egui::vec2(46.0, 20.0),
                                            Some(11.0),
                                        )
                                        .clicked()
                                        {
                                            action_capture = Some(i);
                                        }
                                    },
                                );
                            });
                        });
                    }

                    if let Some(i) = action_switch {
                        app.switch_layout(i);
                    }
                    if let Some(i) = action_rename {
                        app.switch_layout(i);
                        let old = app.layouts[i].name.clone();
                        app.modal = Some(ModalDialog::RenameLayout { idx: i, buf: old });
                    }
                    if let Some(i) = action_capture {
                        app.begin_capture(CaptureTarget::Layout(i));
                    }
                    if let Some(i) = action_open_fp {
                        app.open_feature_points(i);
                    }
                    if let Some(i) = action_clear_fp {
                        app.clear_feature_points(i);
                    }
                });
        });

    ui.add_space(2.0);
    ui.columns(3, |cols| {
        if cols[0]
            .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "add_layout")))
            .clicked()
        {
            app.add_layout();
        }
        if cols[1]
            .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy")))
            .clicked()
        {
            app.dup_layout();
        }
        if cols[2]
            .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
            .clicked()
        {
            app.del_layout();
        }
    });

    ui.horizontal(|ui| {
        ui.label(tr(lang, "layout_name"));
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.cur_layout_mut().name)
                .desired_width(ui.available_width()),
        );
        if resp.changed() {
            app.refresh_overlay();
            app.mark_worker_dirty();
        }
    });
}

fn render_regions_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    ui.label(RichText::new(tr(lang, "regions_title")).strong());
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC)))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("regions_list_scroll")
                .max_height(125.0)
                .min_scrolled_height(125.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut action_select: Option<usize> = None;
                    let mut action_rename: Option<usize> = None;
                    let mut action_link: Option<usize> = None;
                    let mut action_clear_links: Option<usize> = None;
                    let mut action_del: Option<usize> = None;
                    let mut action_toggle_lock: Option<(usize, bool)> = None;

                    let global_lock = app.global_lock;
                    let cur_idx = app.cur;
                    let reg_count = app.cur_layout().regions.len();

                    for (i, r) in app.cur_layout().regions.iter().enumerate() {
                        let is_cur = i == cur_idx;
                        let row_bg = if is_cur {
                            Color32::from_rgb(0xBB, 0xDE, 0xFB)
                        } else {
                            Color32::WHITE
                        };

                        let mut hints = Vec::new();
                        if let Some(l) = r.link_left {
                            if l < reg_count {
                                hints.push(format!("←{}", l + 1));
                            }
                        }
                        if let Some(l) = r.link_right {
                            if l < reg_count {
                                hints.push(format!("→{}", l + 1));
                            }
                        }
                        if let Some(l) = r.link_up {
                            if l < reg_count {
                                hints.push(format!("↑{}", l + 1));
                            }
                        }
                        if let Some(l) = r.link_down {
                            if l < reg_count {
                                hints.push(format!("↓{}", l + 1));
                            }
                        }
                        let link_txt = if hints.is_empty() {
                            String::new()
                        } else {
                            format!("  {}", hints.join(" "))
                        };
                        let prefix = if is_cur { "► " } else { "   " };
                        let label_str =
                            format!("{prefix}{}  {}x{}{link_txt}", r.name, r.cols, r.rows);

                        egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let resp = ui.add(
                                    egui::Label::new(label_str)
                                        .sense(egui::Sense::click())
                                        .truncate(),
                                );
                                if resp.clicked() {
                                    action_select = Some(i);
                                }
                                resp.context_menu(|ui| {
                                    if ui.button(tr(lang, "menu_rename_region")).clicked() {
                                        action_rename = Some(i);
                                        ui.close_menu();
                                    }
                                    if ui.button(tr(lang, "menu_link_region")).clicked() {
                                        action_link = Some(i);
                                        ui.close_menu();
                                    }
                                    if ui.button(tr(lang, "menu_clear_links")).clicked() {
                                        action_clear_links = Some(i);
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button(tr(lang, "menu_del_region")).clicked() {
                                        action_del = Some(i);
                                        ui.close_menu();
                                    }
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let mut locked = r.locked;
                                        ui.add_enabled_ui(!global_lock, |ui| {
                                            if ui.checkbox(&mut locked, tr(lang, "lock")).changed() {
                                                action_toggle_lock = Some((i, locked));
                                            }
                                        });
                                    },
                                );
                            });
                        });
                    }

                    if let Some(i) = action_select {
                        app.select_region(i);
                    }
                    if let Some(i) = action_rename {
                        app.select_region(i);
                        let old = app.cur_layout().regions[i].name.clone();
                        app.modal = Some(ModalDialog::RenameRegion { idx: i, buf: old });
                    }
                    if let Some(i) = action_link {
                        app.select_region(i);
                        app.open_link_dialog(i);
                    }
                    if let Some(i) = action_clear_links {
                        app.clear_links_at(i);
                    }
                    if let Some(i) = action_del {
                        app.del_region_at(i);
                    }
                    if let Some((i, locked)) = action_toggle_lock {
                        if app.global_lock {
                            app.status_text = tr(lang, "lock_need_global_off_chk").to_string();
                        } else if let Some(r) = app.cur_layout_mut().regions.get_mut(i) {
                            r.locked = locked;
                        }
                    }
                });
        });

    ui.add_space(2.0);
    ui.columns(3, |cols| {
        if cols[0]
            .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "add_region")))
            .clicked()
        {
            app.add_region();
        }
        if cols[1]
            .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy")))
            .clicked()
        {
            app.dup_region();
        }
        if cols[2]
            .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
            .clicked()
        {
            app.del_region_at(app.cur);
        }
    });

    ui.horizontal(|ui| {
        ui.label(tr(lang, "region_name"));
        if ui
            .add(
                egui::TextEdit::singleline(&mut app.cur_region_mut().name)
                    .desired_width(ui.available_width()),
            )
            .changed()
        {
            app.refresh_overlay();
        }
    });
}

fn render_region_grid_params(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    let (rx1, ry1, rx2, ry2) = app.cur_region().rect();
    ui.label(
        RichText::new(format!(
            "({:.0}, {:.0}) - ({:.0}, {:.0})  {:.0}×{:.0}",
            rx1,
            ry1,
            rx2,
            ry2,
            rx2 - rx1,
            ry2 - ry1
        ))
        .color(Color32::from_rgb(0x33, 0x33, 0x33))
        .size(11.5),
    );

    ui.horizontal(|ui| {
        ui.label(tr(lang, "cols"));
        let c_resp = ui.add(egui::TextEdit::singleline(&mut app.cols_buf).desired_width(45.0));
        ui.label(tr(lang, "rows"));
        let r_resp = ui.add(egui::TextEdit::singleline(&mut app.rows_buf).desired_width(45.0));
        if c_resp.changed() || r_resp.changed() {
            let old_cols = app.cur_region().cols;
            let old_rows = app.cur_region().rows;
            let new_cols = app
                .cols_buf
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&v| v > 0)
                .unwrap_or(1);
            let new_rows = app
                .rows_buf
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&v| v > 0)
                .unwrap_or(1);
            if new_cols != old_cols || new_rows != old_rows {
                let r = app.cur_region_mut();
                r.cols = new_cols;
                r.rows = new_rows;
                r.auto_fill_cell_size();
                app.refresh_overlay();
            }
        }
    });

    ui.label(tr(lang, "cell_wh_auto"));
    ui.horizontal(|ui| {
        ui.label(tr(lang, "width"));
        let w_resp = ui.add(
            egui::TextEdit::singleline(&mut app.cur_region_mut().cell_w).desired_width(60.0),
        );
        ui.label(tr(lang, "height"));
        let h_resp = ui.add(
            egui::TextEdit::singleline(&mut app.cur_region_mut().cell_h).desired_width(60.0),
        );
        if w_resp.changed() || h_resp.changed() {
            app.refresh_overlay();
        }
    });

    let is_center = app.cur_region().origin != "topleft";
    ui.columns(2, |cols| {
        let b1 = egui::Button::new(tr(lang, "cell_center")).fill(if is_center {
            Color32::from_rgb(0xBB, 0xDE, 0xFB)
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        });
        if cols[0].add_sized([cols[0].available_width(), 22.0], b1).clicked() {
            app.cur_region_mut().origin = "center".to_string();
        }
        let b2 = egui::Button::new(tr(lang, "topleft")).fill(if !is_center {
            Color32::from_rgb(0xBB, 0xDE, 0xFB)
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        });
        if cols[1].add_sized([cols[1].available_width(), 22.0], b2).clicked() {
            app.cur_region_mut().origin = "topleft".to_string();
        }
    });

    if ui
        .add_sized(
            [ui.available_width(), 22.0],
            egui::Button::new(tr(lang, "resize_from_cells")),
        )
        .clicked()
    {
        app.resize_region_from_cells();
    }

    if ui
        .checkbox(&mut app.cross_region, tr(lang, "cross_region"))
        .changed()
    {
        app.status_text = tr(
            lang,
            if app.cross_region { "cross_on" } else { "cross_off" },
        )
        .to_string();
    }
}

fn render_profile_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang;

    ui.columns(3, |cols| {
        if cols[0]
            .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "save")))
            .clicked()
        {
            app.save_active_profile();
        }
        if cols[1]
            .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy_json")))
            .clicked()
        {
            app.copy_json_to_clipboard();
        }
        if cols[2]
            .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "export")))
            .clicked()
        {
            app.export_json_dialog();
        }
    });

    ui.add_space(6.0);

    ui.label(RichText::new(tr(lang, "config_title")).strong());
    ui.horizontal(|ui| {
        ui.label(tr(lang, "current"));
        egui::ComboBox::from_id_salt("profile_combo")
            .selected_text(&app.config_combo_selected)
            .width(ui.available_width() - 4.0)
            .show_ui(ui, |ui| {
                for name in &app.config_names {
                    ui.selectable_value(&mut app.config_combo_selected, name.clone(), name);
                }
            });
    });

    ui.columns(4, |cols| {
        if cols[0]
            .add_sized(
                [cols[0].available_width(), 22.0],
                egui::Button::new(tr(lang, "switch_config")),
            )
            .clicked()
        {
            let target = app.config_combo_selected.trim().to_string();
            if target == app.active_config {
                app.modal = Some(ModalDialog::SwitchConfigInput {
                    buf: app.active_config.clone(),
                });
            } else if !app.config_names.contains(&target) {
                let msg = crate::i18n::tr_fmt(lang, "cfg_missing", &[("name", &target)]);
                app.config_combo_selected = app.active_config.clone();
                app.show_alert(tr(lang, "tip"), msg);
            } else {
                app.modal = Some(ModalDialog::ConfirmSwitchSave { target });
            }
        }
        if cols[1]
            .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "new")))
            .clicked()
        {
            app.modal = Some(ModalDialog::NewConfigInput { buf: String::new() });
        }
        if cols[2]
            .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "save_as")))
            .clicked()
        {
            app.modal = Some(ModalDialog::SaveAsInput {
                buf: app.active_config.clone(),
            });
        }
        if cols[3]
            .add_sized([cols[3].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
            .clicked()
        {
            let names = config::list_config_names(&app.app_dir);
            if names.len() <= 1 {
                app.show_alert(tr(lang, "tip"), tr(lang, "cfg_del_last"));
            } else {
                app.modal = Some(ModalDialog::ConfirmDeleteConfig {
                    name: app.active_config.clone(),
                });
            }
        }
    });

    ui.add_space(4.0);
    ui.columns(2, |cols| {
        if cols[0]
            .add_sized(
                [cols[0].available_width(), 20.0],
                egui::Button::new(tr(lang, "btn_more_hotkeys")),
            )
            .clicked()
        {
            app.open_hotkey_dialog();
        }
        if cols[1]
            .add_sized(
                [cols[1].available_width(), 20.0],
                egui::Button::new(tr(lang, "btn_switcher")),
            )
            .clicked()
        {
            app.switcher_open = !app.switcher_open;
        }
    });
}

fn render_info_footer(app: &BagbuddyApp, ui: &mut Ui) {
    let lay = app.cur_layout();
    let reg = app.cur_region();
    let (cols, rows, cw, ch) = reg.cell_metrics();
    let cell_w = round3(cw);
    let cell_h = round3(ch);
    let (tw, th) = lay.target_resolution();
    let extra = format!("格#{}", app.cell_index % reg.cell_count());
    let info_text = format!(
        "界面 {}  |  {} {}×{}\n格子 {}×{}  步进 {}/{}\n目标分辨率 {}×{}  {}",
        lay.name, reg.name, cols, rows, cell_w, cell_h, cell_w, cell_h, tw, th, extra
    );
    ui.label(
        RichText::new(info_text)
            .color(Color32::from_rgb(0x00, 0x66, 0x33))
            .size(11.5),
    );

    ui.label(
        RichText::new(&app.status_text)
            .color(Color32::from_rgb(0x66, 0x66, 0x66))
            .size(11.5),
    );
}
