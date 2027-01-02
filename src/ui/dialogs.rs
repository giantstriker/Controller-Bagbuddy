//! 浮动对话框与模态弹窗渲染模块：特征色点、区域链接、全部快捷键、悬浮界面切换器与确认/输入模态框。

use crate::app::{BagbuddyApp, CaptureTarget, ModalDialog};
use crate::config;
use crate::i18n::{tr, tr_fmt};
use crate::keys::{default_hotkeys, hotkey_action_title, norm_keysym, pretty_key};
use egui::{Color32, RichText, ScrollArea};

/// 渲染所有打开中的非模态窗口与居中模态弹窗。
pub fn render(app: &mut BagbuddyApp, ctx: &egui::Context) {
    render_feature_dialog(app, ctx);
    render_link_dialog(app, ctx);
    render_hotkey_dialog(app, ctx);
    render_switcher_window(app, ctx);
    render_modal(app, ctx);
}

fn render_feature_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    let Some(mut dlg) = app.feature_dlg.take() else {
        return;
    };
    let lang = app.ui_lang;
    let lay_name = app
        .layouts
        .get(dlg.layout_idx)
        .map(|l| l.name.clone())
        .unwrap_or_default();
    let title = tr_fmt(lang, "fp_title", &[("name", &lay_name)]);

    let mut open = true;
    let mut should_save = false;
    let mut should_cancel = false;
    let mut request_clear_confirm = false;
    let mut need_img_alert = false;
    let mut switch_to_layout: Option<usize> = None;

    egui::Window::new(title)
        .open(&mut open)
        .resizable(true)
        .default_size([430.0, 440.0])
        .show(ctx, |ui| {
            ui.label(tr(lang, "fp_tip"));
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(tr(lang, "fp_tol"));
                ui.add(egui::TextEdit::singleline(&mut dlg.tol_buf).desired_width(50.0));
                ui.label(tr(lang, "fp_tol_hint"));
            });

            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(Color32::WHITE)
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC)))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("fp_points_list")
                        .min_scrolled_height(180.0)
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, p) in dlg.points.iter().enumerate() {
                                let txt = format!(
                                    "{}. ({:.1}, {:.1})  RGB({},{},{})  ±{}",
                                    i + 1,
                                    p.x,
                                    p.y,
                                    p.r,
                                    p.g,
                                    p.b,
                                    p.tol
                                );
                                let selected = dlg.selected == Some(i);
                                if ui.selectable_label(selected, txt).clicked() {
                                    dlg.selected = Some(i);
                                }
                            }
                        });
                });

            ui.add_space(4.0);
            ui.columns(3, |cols| {
                let pick_btn = if dlg.pick_on {
                    egui::Button::new(tr(lang, "fp_stop"))
                        .fill(Color32::from_rgb(0xFF, 0xF5, 0x9D))
                } else {
                    egui::Button::new(tr(lang, "fp_start"))
                };
                if cols[0]
                    .add_sized([cols[0].available_width(), 24.0], pick_btn)
                    .clicked()
                {
                    if dlg.pick_on {
                        dlg.pick_on = false;
                        dlg.hint = tr(lang, "fp_stopped").to_string();
                        dlg.hint_color = Color32::from_rgb(0x66, 0x66, 0x66);
                    } else if app.image.is_none() {
                        need_img_alert = true;
                    } else {
                        if app.layout_i != dlg.layout_idx {
                            switch_to_layout = Some(dlg.layout_idx);
                        }
                        dlg.pick_on = true;
                        dlg.hint = tr(lang, "fp_picking").to_string();
                        dlg.hint_color = Color32::from_rgb(0x15, 0x65, 0xC0);
                    }
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 24.0], egui::Button::new(tr(lang, "fp_del_sel")))
                    .clicked()
                {
                    if let Some(sel) = dlg.selected {
                        if sel < dlg.points.len() {
                            dlg.points.remove(sel);
                            dlg.selected = None;
                        }
                    }
                }
                if cols[2]
                    .add_sized([cols[2].available_width(), 24.0], egui::Button::new(tr(lang, "fp_clear")))
                    .clicked()
                    && !dlg.points.is_empty()
                {
                    request_clear_confirm = true;
                }
            });

            ui.add_space(4.0);
            ui.columns(2, |cols| {
                let save_btn = egui::Button::new(tr(lang, "fp_save"))
                    .fill(Color32::from_rgb(0xC8, 0xE6, 0xC9));
                if cols[0]
                    .add_sized([cols[0].available_width(), 26.0], save_btn)
                    .clicked()
                {
                    should_save = true;
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 26.0], egui::Button::new(tr(lang, "cancel")))
                    .clicked()
                {
                    should_cancel = true;
                }
            });

            if !dlg.hint.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(&dlg.hint).color(dlg.hint_color));
            }
        });

    if let Some(li) = switch_to_layout {
        app.switch_layout(li);
    }
    if need_img_alert {
        app.show_alert(tr(lang, "tip"), tr(lang, "fp_need_img"));
    }
    if request_clear_confirm {
        app.modal = Some(ModalDialog::ConfirmClearFeatures);
    }

    if should_save {
        let tol = dlg
            .tol_buf
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        for p in &mut dlg.points {
            p.tol = tol;
        }
        if let Some(lay) = app.layouts.get_mut(dlg.layout_idx) {
            lay.feature_points = dlg.points.into_iter().map(|p| p.normalized()).collect();
            let n = lay.feature_points.len();
            let name = lay.name.clone();
            app.save_active_profile();
            app.status_text = if n > 0 {
                tr_fmt(lang, "fp_saved", &[("name", &name), ("n", &n.to_string())])
            } else {
                tr_fmt(lang, "fp_cleared", &[("name", &name)])
            };
            app.mark_worker_dirty();
        }
    } else if open && !should_cancel {
        app.feature_dlg = Some(dlg);
    }
}

fn render_link_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    let Some(mut dlg) = app.link_dlg.take() else {
        return;
    };
    let lang = app.ui_lang;
    let regs = app.cur_layout().regions.clone();
    if dlg.src_idx >= regs.len() || dlg.choices.is_empty() {
        return;
    }
    let src_name = regs[dlg.src_idx].name.clone();
    let mut open = true;
    let mut confirmed_dst: Option<usize> = None;
    let mut cancelled = false;

    egui::Window::new(tr(lang, "link_title"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(tr_fmt(lang, "link_label", &[("name", &src_name)]));
            ui.add_space(4.0);
            for (ci, &r_idx) in dlg.choices.iter().enumerate() {
                if let Some(r) = regs.get(r_idx) {
                    let txt = format!("{}. {}", r_idx + 1, r.name);
                    if ui.selectable_label(dlg.selected_choice == ci, txt).clicked() {
                        dlg.selected_choice = ci;
                    }
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "ok")).clicked() {
                    if let Some(&dst) = dlg.choices.get(dlg.selected_choice) {
                        confirmed_dst = Some(dst);
                    }
                }
                if ui.button(tr(lang, "cancel")).clicked() {
                    cancelled = true;
                }
            });
        });

    if let Some(dst) = confirmed_dst {
        app.apply_region_link(dlg.src_idx, dst);
    } else if open && !cancelled {
        app.link_dlg = Some(dlg);
    }
}

fn render_hotkey_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    let Some(mut dlg) = app.hotkey_dlg.take() else {
        return;
    };
    let lang = app.ui_lang;
    let layout_names: Vec<String> = app.layouts.iter().map(|l| l.name.clone()).collect();

    let mut open = true;
    let mut do_save = false;
    let mut do_cancel = false;

    egui::Window::new(tr(lang, "hk_dlg_title"))
        .open(&mut open)
        .resizable(true)
        .default_size([460.0, 520.0])
        .show(ctx, |ui| {
            ui.label(tr(lang, "hk_dlg_tip"));
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("hk_dlg_scroll")
                .max_height(410.0)
                .show(ui, |ui| {
                    let groups: &[(&str, &[&str])] = &[
                        ("hk_group_cell", &["cell_left", "cell_right", "cell_up", "cell_down"]),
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

                    for &(gkey, acts) in groups {
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr(lang, gkey)).strong());
                        egui::Grid::new(gkey).num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                            for &act in acts {
                                ui.label(hotkey_action_title(lang, act));
                                let waiting =
                                    dlg.waiting == Some(CaptureTarget::Hotkey(act.to_string()));
                                let key_txt = if waiting {
                                    tr(lang, "press_key").to_string()
                                } else {
                                    let p = pretty_key(
                                        dlg.keys.get(act).map(|s| s.as_str()).unwrap_or(""),
                                    );
                                    if p.is_empty() {
                                        tr(lang, "hk_dlg_unset").to_string()
                                    } else {
                                        p
                                    }
                                };
                                let bg = if waiting {
                                    Color32::from_rgb(0xFF, 0xF5, 0x9D)
                                } else {
                                    Color32::from_rgb(0xF5, 0xF5, 0xF5)
                                };
                                egui::Frame::NONE
                                    .fill(bg)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.set_min_width(90.0);
                                        ui.label(key_txt);
                                    });
                                if ui.button(tr(lang, "hk_dlg_change")).clicked() {
                                    dlg.waiting = Some(CaptureTarget::Hotkey(act.to_string()));
                                    dlg.hint = tr(lang, "hk_listening").to_string();
                                }
                                ui.end_row();
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.label(RichText::new(tr(lang, "hk_dlg_section_layout")).strong());
                    egui::Grid::new("hk_dlg_layouts")
                        .num_columns(3)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            for (i, lname) in layout_names.iter().enumerate() {
                                ui.label(tr_fmt(lang, "hk_dlg_switch_to", &[("name", lname)]));
                                let waiting = dlg.waiting == Some(CaptureTarget::Layout(i));
                                let key_txt = if waiting {
                                    tr(lang, "press_key").to_string()
                                } else {
                                    let raw =
                                        dlg.layout_keys.get(i).map(|s| s.as_str()).unwrap_or("");
                                    let p = pretty_key(raw);
                                    if p.is_empty() {
                                        tr(lang, "hk_dlg_unset").to_string()
                                    } else {
                                        p
                                    }
                                };
                                let bg = if waiting {
                                    Color32::from_rgb(0xFF, 0xF5, 0x9D)
                                } else {
                                    Color32::from_rgb(0xE3, 0xF2, 0xFD)
                                };
                                egui::Frame::NONE
                                    .fill(bg)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.set_min_width(90.0);
                                        ui.label(key_txt);
                                    });
                                if ui.button(tr(lang, "hk_dlg_change")).clicked() {
                                    dlg.waiting = Some(CaptureTarget::Layout(i));
                                    dlg.hint = tr(lang, "hk_listening").to_string();
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "hk_dlg_reset")).clicked() {
                    dlg.keys = default_hotkeys();
                    for (i, k) in dlg.layout_keys.iter_mut().enumerate() {
                        *k = format!("f{}", (i + 1).min(12));
                    }
                    dlg.waiting = None;
                    dlg.hint.clear();
                }
                if ui.button(tr(lang, "save")).clicked() {
                    do_save = true;
                }
                if ui.button(tr(lang, "cancel")).clicked() {
                    do_cancel = true;
                }
            });

            if !dlg.hint.is_empty() {
                ui.label(RichText::new(&dlg.hint).color(Color32::from_rgb(0xC6, 0x28, 0x28)));
            }
        });

    if do_save {
        app.hotkeys = dlg.keys;
        for (i, k) in dlg.layout_keys.into_iter().enumerate() {
            if let Some(lay) = app.layouts.get_mut(i) {
                lay.switch_key = norm_keysym(&k);
            }
        }
        app.save_active_profile();
        app.mark_worker_dirty();
    } else if open && !do_cancel {
        app.hotkey_dlg = Some(dlg);
    }
}

fn render_switcher_window(app: &mut BagbuddyApp, ctx: &egui::Context) {
    if !app.switcher_open {
        return;
    }
    let lang = app.ui_lang;
    let mut open = app.switcher_open;
    let mut clicked_idx: Option<usize> = None;

    egui::Window::new(tr(lang, "switcher_title"))
        .open(&mut open)
        .resizable(false)
        .default_pos([40.0, 80.0])
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr(lang, "switcher_tip")).color(Color32::from_rgb(0x55, 0x55, 0x55)),
            );
            ui.add_space(4.0);
            for (i, lay) in app.layouts.iter().enumerate() {
                let on = i == app.layout_i;
                let pk = pretty_key(&lay.switch_key);
                let txt = if pk.is_empty() {
                    lay.name.clone()
                } else {
                    format!("{}   [{}]", lay.name, pk)
                };
                let bg = if on {
                    Color32::from_rgb(0x15, 0x65, 0xC0)
                } else {
                    Color32::from_rgb(0x37, 0x47, 0x4F)
                };
                if ui
                    .add_sized(
                        [220.0, 26.0],
                        egui::Button::new(RichText::new(txt).color(Color32::WHITE)).fill(bg),
                    )
                    .clicked()
                {
                    clicked_idx = Some(i);
                }
            }
        });

    app.switcher_open = open;
    if let Some(idx) = clicked_idx {
        app.switch_layout(idx);
    }
}

fn render_modal(app: &mut BagbuddyApp, ctx: &egui::Context) {
    let Some(mut modal) = app.modal.take() else {
        return;
    };
    let lang = app.ui_lang;
    let mut keep = true;

    match &mut modal {
        ModalDialog::Alert { title, message } => {
            egui::Window::new(title.as_str())
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(message.as_str());
                    ui.add_space(8.0);
                    if ui.button(tr(lang, "ok")).clicked() {
                        keep = false;
                    }
                });
        }
        ModalDialog::RenameLayout { idx, buf } => {
            let idx = *idx;
            let mut commit = false;
            egui::Window::new(tr(lang, "rename_layout"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "rename_prompt"));
                    let resp = ui.text_edit_singleline(buf);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true;
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            if commit {
                let name = buf.trim().to_string();
                if name.is_empty() {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr(lang, "name_empty").to_string(),
                    });
                    return;
                }
                if let Some(lay) = app.layouts.get_mut(idx) {
                    lay.name = name.clone();
                    app.save_active_profile();
                    app.status_text = tr_fmt(lang, "renamed", &[("name", &name)]);
                    app.refresh_overlay();
                    app.mark_worker_dirty();
                }
                keep = false;
            }
        }
        ModalDialog::RenameRegion { idx, buf } => {
            let idx = *idx;
            let mut commit = false;
            egui::Window::new(tr(lang, "rename_region"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "rename_prompt"));
                    let resp = ui.text_edit_singleline(buf);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true;
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            if commit {
                let name = buf.trim().to_string();
                if name.is_empty() {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr(lang, "name_empty").to_string(),
                    });
                    return;
                }
                if let Some(r) = app.cur_layout_mut().regions.get_mut(idx) {
                    r.name = name;
                    app.save_active_profile();
                    app.refresh_overlay();
                }
                keep = false;
            }
        }
        ModalDialog::ConfirmNewBox { w, h, old_rect } => {
            let (w, h, old) = (*w, *h, *old_rect);
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "confirm_box"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(
                        lang,
                        "confirm_box_msg",
                        &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
                    ));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.cur_region_mut().auto_fill_cell_size();
                    app.status_text = tr_fmt(
                        lang,
                        "box_ok",
                        &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
                    );
                } else {
                    app.cur_region_mut().set_rect(old.0, old.1, old.2, old.3);
                    app.status_text = tr(lang, "box_cancel").to_string();
                }
                app.refresh_overlay();
                keep = false;
            }
        }
        ModalDialog::ConfirmClearFeatures => {
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "confirm"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "fp_clear_confirm"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    if let Some(ref mut dlg) = app.feature_dlg {
                        dlg.points.clear();
                        dlg.selected = None;
                    }
                }
                keep = false;
            }
        }
        ModalDialog::SwitchConfigInput { buf } => {
            let list_str = app.config_names.join(", ");
            let prompt = tr_fmt(
                lang,
                "cfg_switch_prompt",
                &[("cur", &app.active_config), ("list", &list_str)],
            );
            let mut commit = false;
            egui::Window::new(tr(lang, "cfg_switch_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(prompt);
                    let resp = ui.text_edit_singleline(buf);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true;
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            if commit {
                let target = config::safe_config_name(buf);
                if target == app.active_config {
                    keep = false;
                } else if !app.config_names.contains(&target) {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr_fmt(lang, "cfg_missing", &[("name", &target)]),
                    });
                    return;
                } else {
                    app.modal = Some(ModalDialog::ConfirmSwitchSave { target });
                    return;
                }
            }
        }
        ModalDialog::ConfirmSwitchSave { target } => {
            let target_c = target.clone();
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "cfg_switch_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(
                        lang,
                        "cfg_switch_save",
                        &[("name", &app.active_config)],
                    ));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(save_first) = decision {
                if save_first {
                    app.save_active_profile();
                }
                app.switch_to_config(&target_c);
                keep = false;
            }
        }
        ModalDialog::NewConfigInput { buf } => {
            let mut commit = false;
            egui::Window::new(tr(lang, "cfg_new_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "cfg_new_name_prompt"));
                    let resp = ui.text_edit_singleline(buf);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true;
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            if commit {
                let safe = config::safe_config_name(buf);
                if config::config_path(&app.app_dir, &safe).is_file() {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr_fmt(lang, "cfg_exists", &[("name", &safe)]),
                    });
                    return;
                }
                app.modal = Some(ModalDialog::ConfirmNewSave { new_name: safe });
                return;
            }
        }
        ModalDialog::ConfirmNewSave { new_name } => {
            let target = new_name.clone();
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "cfg_new_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(
                        lang,
                        "cfg_new_save",
                        &[("name", &app.active_config)],
                    ));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(save_first) = decision {
                if save_first {
                    app.save_active_profile();
                }
                app.create_new_config_file(&target);
                keep = false;
            }
        }
        ModalDialog::SaveAsInput { buf } => {
            let mut commit = false;
            egui::Window::new(tr(lang, "cfg_save_as_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "cfg_new_name_prompt"));
                    let resp = ui.text_edit_singleline(buf);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true;
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            if commit {
                let safe = config::safe_config_name(buf);
                if safe != app.active_config && config::config_path(&app.app_dir, &safe).is_file() {
                    app.modal = Some(ModalDialog::ConfirmSaveAsOverwrite { new_name: safe });
                    return;
                }
                app.perform_save_as(&safe);
                keep = false;
            }
        }
        ModalDialog::ConfirmSaveAsOverwrite { new_name } => {
            let target = new_name.clone();
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "cfg_save_as_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_overwrite", &[("name", &target)]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.perform_save_as(&target);
                }
                keep = false;
            }
        }
        ModalDialog::ConfirmDeleteConfig { name } => {
            let target = name.clone();
            let mut decision: Option<bool> = None;
            egui::Window::new(tr(lang, "cfg_del_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_del_confirm", &[("name", &target)]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true);
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.perform_delete_config(&target);
                }
                keep = false;
            }
        }
    }

    if keep {
        app.modal = Some(modal);
    }
}
