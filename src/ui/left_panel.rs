//! 左侧控制面板 UI 模块：提供截图加载、全局锁定、覆盖层开关、界面/区域管理、网格参数与多游戏配置切换。

use crate::app::{BagbuddyApp, CaptureTarget};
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
    let lang = app.engine.ui_lang();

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
    let mut global_lock = app.engine.is_global_lock();
    if ui.checkbox(&mut global_lock, lock_label).changed() {
        app.engine.set_global_lock(global_lock);
    }

    let overlay_on = app.engine.is_overlay_active();
    let ov_text = format!(
        "{}{}",
        tr(lang, if overlay_on { "overlay_on" } else { "overlay_off" }),
        app.hk_suffix("toggle_overlay")
    );
    let ov_bg = if overlay_on {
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
    let lang = app.engine.ui_lang();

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

                    for (i, lay) in app.engine.layouts().iter().enumerate() {
                        let is_cur = i == app.engine.current_layout_index();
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
                        app.open_rename_layout_modal(i);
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
    let lang = app.engine.ui_lang();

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

                    let global_lock = app.engine.is_global_lock();
                    let cur_idx = app.engine.current_region_index();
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
                        app.open_rename_region_modal(i);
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
                        app.set_region_locked(i, locked);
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
            app.del_region_at(app.engine.current_region_index());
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
    let lang = app.engine.ui_lang();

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
            app.apply_grid_dims_from_buffers();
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
            app.set_cur_region_origin("center");
        }
        let b2 = egui::Button::new(tr(lang, "topleft")).fill(if !is_center {
            Color32::from_rgb(0xBB, 0xDE, 0xFB)
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        });
        if cols[1].add_sized([cols[1].available_width(), 22.0], b2).clicked() {
            app.set_cur_region_origin("topleft");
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

    let mut cross_region = app.engine.is_cross_region();
    if ui
        .checkbox(&mut cross_region, tr(lang, "cross_region"))
        .changed()
    {
        app.engine.set_cross_region(cross_region);
    }
}

fn render_profile_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.engine.ui_lang();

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
            let target = app.config_combo_selected.clone();
            app.request_switch_config(&target);
        }
        if cols[1]
            .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "new")))
            .clicked()
        {
            app.open_new_config_modal();
        }
        if cols[2]
            .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "save_as")))
            .clicked()
        {
            app.open_save_as_modal();
        }
        if cols[3]
            .add_sized([cols[3].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
            .clicked()
        {
            app.request_delete_config();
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
    let extra = format!("格#{}", app.engine.current_cell_index() % reg.cell_count());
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
        RichText::new(app.engine.last_status())
            .color(Color32::from_rgb(0x66, 0x66, 0x66))
            .size(11.5),
    );
}
