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
    let language = app.engine.ui_lang();

    ui.horizontal(|ui| {
        if ui.button(tr(language, "open_screenshot")).clicked() {
            app.load_image_dialog();
        }
        if ui.button(tr(language, "paste_screenshot")).clicked() {
            app.paste_clipboard_image();
        }
        let language_button =
            egui::Button::new(RichText::new(tr(language, "lang_btn")).color(Color32::WHITE))
                .fill(Color32::from_rgb(0x15, 0x65, 0xC0));
        if ui.add(language_button).clicked() {
            app.toggle_language();
        }
    });

    ui.add_space(4.0);

    let lock_label = format!(
        "{}{}",
        tr(language, "global_lock"),
        app.hk_suffix("toggle_global_lock")
    );
    let mut global_lock = app.engine.is_global_lock();
    if ui.checkbox(&mut global_lock, lock_label).changed() {
        app.engine.set_global_lock(global_lock);
    }

    let overlay_enabled = app.engine.is_overlay_active();
    let overlay_label = format!(
        "{}{}",
        tr(
            language,
            if overlay_enabled {
                "overlay_on"
            } else {
                "overlay_off"
            }
        ),
        app.hk_suffix("toggle_overlay")
    );
    let overlay_background = if overlay_enabled {
        Color32::from_rgb(0x15, 0x65, 0xC0)
    } else {
        Color32::from_rgb(0x44, 0x44, 0x44)
    };
    if ui
        .add_sized(
            [ui.available_width(), 24.0],
            egui::Button::new(RichText::new(overlay_label).color(Color32::WHITE))
                .fill(overlay_background),
        )
        .clicked()
    {
        app.toggle_overlay();
    }
}

fn render_layouts_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let language = app.engine.ui_lang();

    ui.label(RichText::new(tr(language, "layouts_title")).strong());
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(
            1.0_f32,
            Color32::from_rgb(0xCC, 0xCC, 0xCC),
        ))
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
                    let mut action_open_features: Option<usize> = None;
                    let mut action_clear_features: Option<usize> = None;

                    for (layout_index, layout) in app.engine.layouts().iter().enumerate() {
                        let is_current = layout_index == app.engine.current_layout_index();
                        let row_bg = if is_current {
                            Color32::from_rgb(0xBB, 0xDE, 0xFB)
                        } else {
                            Color32::WHITE
                        };
                        egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let prefix = if is_current { "► " } else { "   " };
                                let label_response = ui.add(
                                    egui::Label::new(format!("{prefix}{}", layout.name))
                                        .sense(egui::Sense::click())
                                        .truncate(),
                                );
                                if label_response.clicked() {
                                    action_switch = Some(layout_index);
                                }
                                label_response.context_menu(|ui| {
                                    if ui.button(tr(language, "menu_rename_layout")).clicked() {
                                        action_rename = Some(layout_index);
                                        ui.close_menu();
                                    }
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let has_feature_points = !layout.feature_points.is_empty();
                                        let feature_button_bg = if has_feature_points {
                                            Color32::from_rgb(0xC8, 0xE6, 0xC9)
                                        } else {
                                            Color32::from_rgb(0xE0, 0xE0, 0xE0)
                                        };
                                        let feature_button_fg = if has_feature_points {
                                            Color32::from_rgb(0x1B, 0x5E, 0x20)
                                        } else {
                                            Color32::from_rgb(0x66, 0x66, 0x66)
                                        };
                                        let feature_button_response = ui.add(
                                            egui::Button::new(
                                                RichText::new(tr(language, "color_btn"))
                                                    .color(feature_button_fg)
                                                    .size(11.0),
                                            )
                                            .fill(feature_button_bg)
                                            .min_size(egui::vec2(28.0, 20.0)),
                                        );
                                        if feature_button_response.clicked() {
                                            action_open_features = Some(layout_index);
                                        }
                                        if feature_button_response.secondary_clicked() {
                                            action_clear_features = Some(layout_index);
                                        }

                                        let target = CaptureTarget::Layout(layout_index);
                                        if hotkey_chip_button(
                                            ui,
                                            app,
                                            &target,
                                            &layout.switch_key,
                                            egui::vec2(46.0, 20.0),
                                            Some(11.0),
                                        )
                                        .clicked()
                                        {
                                            action_capture = Some(layout_index);
                                        }
                                    },
                                );
                            });
                        });
                    }

                    if let Some(layout_index) = action_switch {
                        app.switch_layout(layout_index);
                    }
                    if let Some(layout_index) = action_rename {
                        app.open_rename_layout_modal(layout_index);
                    }
                    if let Some(layout_index) = action_capture {
                        app.begin_capture(CaptureTarget::Layout(layout_index));
                    }
                    if let Some(layout_index) = action_open_features {
                        app.open_feature_points(layout_index);
                    }
                    if let Some(layout_index) = action_clear_features {
                        app.clear_feature_points(layout_index);
                    }
                });
        });

    ui.add_space(2.0);
    ui.columns(3, |columns| {
        if columns[0]
            .add_sized(
                [columns[0].available_width(), 22.0],
                egui::Button::new(tr(language, "add_layout")),
            )
            .clicked()
        {
            app.add_layout();
        }
        if columns[1]
            .add_sized(
                [columns[1].available_width(), 22.0],
                egui::Button::new(tr(language, "copy")),
            )
            .clicked()
        {
            app.dup_layout();
        }
        if columns[2]
            .add_sized(
                [columns[2].available_width(), 22.0],
                egui::Button::new(tr(language, "delete")),
            )
            .clicked()
        {
            app.del_layout();
        }
    });

    ui.horizontal(|ui| {
        ui.label(tr(language, "layout_name"));
        let name_response = ui.add(
            egui::TextEdit::singleline(&mut app.cur_layout_mut().name)
                .desired_width(ui.available_width()),
        );
        if name_response.changed() {
            app.refresh_overlay();
            app.mark_worker_dirty();
        }
    });
}

fn render_regions_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let language = app.engine.ui_lang();

    ui.label(RichText::new(tr(language, "regions_title")).strong());
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(
            1.0_f32,
            Color32::from_rgb(0xCC, 0xCC, 0xCC),
        ))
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
                    let mut action_delete: Option<usize> = None;
                    let mut action_toggle_lock: Option<(usize, bool)> = None;

                    let global_lock = app.engine.is_global_lock();
                    let current_region_index = app.engine.current_region_index();
                    let region_count = app.cur_layout().regions.len();

                    for (region_index, region) in app.cur_layout().regions.iter().enumerate() {
                        let is_current = region_index == current_region_index;
                        let row_bg = if is_current {
                            Color32::from_rgb(0xBB, 0xDE, 0xFB)
                        } else {
                            Color32::WHITE
                        };

                        let mut link_hints = Vec::new();
                        if let Some(target_index) = region.link_left {
                            if target_index < region_count {
                                link_hints.push(format!("←{}", target_index + 1));
                            }
                        }
                        if let Some(target_index) = region.link_right {
                            if target_index < region_count {
                                link_hints.push(format!("→{}", target_index + 1));
                            }
                        }
                        if let Some(target_index) = region.link_up {
                            if target_index < region_count {
                                link_hints.push(format!("↑{}", target_index + 1));
                            }
                        }
                        if let Some(target_index) = region.link_down {
                            if target_index < region_count {
                                link_hints.push(format!("↓{}", target_index + 1));
                            }
                        }
                        let link_suffix = if link_hints.is_empty() {
                            String::new()
                        } else {
                            format!("  {}", link_hints.join(" "))
                        };
                        let prefix = if is_current { "► " } else { "   " };
                        let region_label = format!(
                            "{prefix}{}  {}x{}{link_suffix}",
                            region.name, region.cols, region.rows
                        );

                        egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label_response = ui.add(
                                    egui::Label::new(region_label)
                                        .sense(egui::Sense::click())
                                        .truncate(),
                                );
                                if label_response.clicked() {
                                    action_select = Some(region_index);
                                }
                                label_response.context_menu(|ui| {
                                    if ui.button(tr(language, "menu_rename_region")).clicked() {
                                        action_rename = Some(region_index);
                                        ui.close_menu();
                                    }
                                    if ui.button(tr(language, "menu_link_region")).clicked() {
                                        action_link = Some(region_index);
                                        ui.close_menu();
                                    }
                                    if ui.button(tr(language, "menu_clear_links")).clicked() {
                                        action_clear_links = Some(region_index);
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button(tr(language, "menu_del_region")).clicked() {
                                        action_delete = Some(region_index);
                                        ui.close_menu();
                                    }
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let mut locked = region.locked;
                                        ui.add_enabled_ui(!global_lock, |ui| {
                                            if ui
                                                .checkbox(&mut locked, tr(language, "lock"))
                                                .changed()
                                            {
                                                action_toggle_lock = Some((region_index, locked));
                                            }
                                        });
                                    },
                                );
                            });
                        });
                    }

                    if let Some(region_index) = action_select {
                        app.select_region(region_index);
                    }
                    if let Some(region_index) = action_rename {
                        app.open_rename_region_modal(region_index);
                    }
                    if let Some(region_index) = action_link {
                        app.select_region(region_index);
                        app.open_link_dialog(region_index);
                    }
                    if let Some(region_index) = action_clear_links {
                        app.clear_links_at(region_index);
                    }
                    if let Some(region_index) = action_delete {
                        app.del_region_at(region_index);
                    }
                    if let Some((region_index, locked)) = action_toggle_lock {
                        app.set_region_locked(region_index, locked);
                    }
                });
        });

    ui.add_space(2.0);
    ui.columns(3, |columns| {
        if columns[0]
            .add_sized(
                [columns[0].available_width(), 22.0],
                egui::Button::new(tr(language, "add_region")),
            )
            .clicked()
        {
            app.add_region();
        }
        if columns[1]
            .add_sized(
                [columns[1].available_width(), 22.0],
                egui::Button::new(tr(language, "copy")),
            )
            .clicked()
        {
            app.dup_region();
        }
        if columns[2]
            .add_sized(
                [columns[2].available_width(), 22.0],
                egui::Button::new(tr(language, "delete")),
            )
            .clicked()
        {
            app.del_region_at(app.engine.current_region_index());
        }
    });

    ui.horizontal(|ui| {
        ui.label(tr(language, "region_name"));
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
    let language = app.engine.ui_lang();

    let (left, top, right, bottom) = app.cur_region().rect();
    ui.label(
        RichText::new(format!(
            "({:.0}, {:.0}) - ({:.0}, {:.0})  {:.0}×{:.0}",
            left,
            top,
            right,
            bottom,
            right - left,
            bottom - top
        ))
        .color(Color32::from_rgb(0x33, 0x33, 0x33))
        .size(11.5),
    );

    ui.horizontal(|ui| {
        ui.label(tr(language, "cols"));
        let cols_response =
            ui.add(egui::TextEdit::singleline(&mut app.cols_input).desired_width(45.0));
        ui.label(tr(language, "rows"));
        let rows_response =
            ui.add(egui::TextEdit::singleline(&mut app.rows_input).desired_width(45.0));
        if cols_response.changed() || rows_response.changed() {
            app.apply_grid_dims_from_buffers();
        }
    });

    ui.label(tr(language, "cell_wh_auto"));
    ui.horizontal(|ui| {
        ui.label(tr(language, "width"));
        let cell_width_response = ui.add(
            egui::TextEdit::singleline(&mut app.cur_region_mut().cell_w).desired_width(60.0),
        );
        ui.label(tr(language, "height"));
        let cell_height_response = ui.add(
            egui::TextEdit::singleline(&mut app.cur_region_mut().cell_h).desired_width(60.0),
        );
        if cell_width_response.changed() || cell_height_response.changed() {
            app.refresh_overlay();
        }
    });

    let is_center = app.cur_region().origin != "topleft";
    ui.columns(2, |columns| {
        let center_button = egui::Button::new(tr(language, "cell_center")).fill(if is_center {
            Color32::from_rgb(0xBB, 0xDE, 0xFB)
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        });
        if columns[0]
            .add_sized([columns[0].available_width(), 22.0], center_button)
            .clicked()
        {
            app.set_cur_region_origin("center");
        }
        let topleft_button = egui::Button::new(tr(language, "topleft")).fill(if !is_center {
            Color32::from_rgb(0xBB, 0xDE, 0xFB)
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        });
        if columns[1]
            .add_sized([columns[1].available_width(), 22.0], topleft_button)
            .clicked()
        {
            app.set_cur_region_origin("topleft");
        }
    });

    if ui
        .add_sized(
            [ui.available_width(), 22.0],
            egui::Button::new(tr(language, "resize_from_cells")),
        )
        .clicked()
    {
        app.resize_region_from_cells();
    }

    let mut cross_region = app.engine.is_cross_region();
    if ui
        .checkbox(&mut cross_region, tr(language, "cross_region"))
        .changed()
    {
        app.engine.set_cross_region(cross_region);
    }
}

fn render_profile_section(app: &mut BagbuddyApp, ui: &mut Ui) {
    let language = app.engine.ui_lang();

    ui.columns(3, |columns| {
        if columns[0]
            .add_sized(
                [columns[0].available_width(), 22.0],
                egui::Button::new(tr(language, "save")),
            )
            .clicked()
        {
            app.save_active_profile();
        }
        if columns[1]
            .add_sized(
                [columns[1].available_width(), 22.0],
                egui::Button::new(tr(language, "copy_json")),
            )
            .clicked()
        {
            app.copy_json_to_clipboard();
        }
        if columns[2]
            .add_sized(
                [columns[2].available_width(), 22.0],
                egui::Button::new(tr(language, "export")),
            )
            .clicked()
        {
            app.export_json_dialog();
        }
    });

    ui.add_space(6.0);

    ui.label(RichText::new(tr(language, "config_title")).strong());
    ui.horizontal(|ui| {
        ui.label(tr(language, "current"));
        egui::ComboBox::from_id_salt("profile_combo")
            .selected_text(&app.config_combo_selected)
            .width(ui.available_width() - 4.0)
            .show_ui(ui, |ui| {
                for profile_name in &app.config_names {
                    ui.selectable_value(
                        &mut app.config_combo_selected,
                        profile_name.clone(),
                        profile_name,
                    );
                }
            });
    });

    ui.columns(4, |columns| {
        if columns[0]
            .add_sized(
                [columns[0].available_width(), 22.0],
                egui::Button::new(tr(language, "switch_config")),
            )
            .clicked()
        {
            let selected_profile = app.config_combo_selected.clone();
            app.request_switch_config(&selected_profile);
        }
        if columns[1]
            .add_sized(
                [columns[1].available_width(), 22.0],
                egui::Button::new(tr(language, "new")),
            )
            .clicked()
        {
            app.open_new_config_modal();
        }
        if columns[2]
            .add_sized(
                [columns[2].available_width(), 22.0],
                egui::Button::new(tr(language, "save_as")),
            )
            .clicked()
        {
            app.open_save_as_modal();
        }
        if columns[3]
            .add_sized(
                [columns[3].available_width(), 22.0],
                egui::Button::new(tr(language, "delete")),
            )
            .clicked()
        {
            app.request_delete_config();
        }
    });

    ui.add_space(4.0);
    ui.columns(2, |columns| {
        if columns[0]
            .add_sized(
                [columns[0].available_width(), 20.0],
                egui::Button::new(tr(language, "btn_more_hotkeys")),
            )
            .clicked()
        {
            app.open_hotkey_dialog();
        }
        if columns[1]
            .add_sized(
                [columns[1].available_width(), 20.0],
                egui::Button::new(tr(language, "btn_switcher")),
            )
            .clicked()
        {
            app.switcher_open = !app.switcher_open;
        }
    });
}

fn render_info_footer(app: &BagbuddyApp, ui: &mut Ui) {
    let layout = app.cur_layout();
    let region = app.cur_region();
    let (cols, rows, raw_cell_width, raw_cell_height) = region.cell_metrics();
    let cell_width = round3(raw_cell_width);
    let cell_height = round3(raw_cell_height);
    let (target_width, target_height) = layout.target_resolution();
    let cell_indicator = format!("格#{}", app.engine.current_cell_index() % region.cell_count());
    let info_text = format!(
        "界面 {}  |  {} {}×{}\n格子 {}×{}  步进 {}/{}\n目标分辨率 {}×{}  {}",
        layout.name,
        region.name,
        cols,
        rows,
        cell_width,
        cell_height,
        cell_width,
        cell_height,
        target_width,
        target_height,
        cell_indicator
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
