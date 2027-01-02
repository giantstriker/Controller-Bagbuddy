//! 居中模态弹窗渲染模块：统一处理提示框、文本输入与二次确认对话框。

use crate::app::{BagbuddyApp, ModalDialog};
use crate::config;
use crate::i18n::{tr, tr_fmt};

fn centered_confirm_modal(
    ctx: &egui::Context,
    title: &str,
    message: &str,
    yes_label: &str,
    no_label: &str,
) -> Option<bool> {
    let mut decision = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(message);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(yes_label).clicked() {
                    decision = Some(true);
                }
                if ui.button(no_label).clicked() {
                    decision = Some(false);
                }
            });
        });
    decision
}

fn centered_text_input_modal(
    ctx: &egui::Context,
    title: &str,
    prompt: &str,
    buf: &mut String,
    ok_label: &str,
    cancel_label: &str,
) -> Option<bool> {
    let mut result = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(prompt);
            let resp = ui.text_edit_singleline(buf);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                result = Some(true);
            }
            ui.horizontal(|ui| {
                if ui.button(ok_label).clicked() {
                    result = Some(true);
                }
                if ui.button(cancel_label).clicked() {
                    result = Some(false);
                }
            });
        });
    result
}

/// 渲染当前活动的居中模态弹窗。
pub fn render(app: &mut BagbuddyApp, ctx: &egui::Context) {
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
            match centered_text_input_modal(
                ctx,
                tr(lang, "rename_layout"),
                tr(lang, "rename_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                Some(true) => {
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
                Some(false) => keep = false,
                None => {}
            }
        }
        ModalDialog::RenameRegion { idx, buf } => {
            let idx = *idx;
            match centered_text_input_modal(
                ctx,
                tr(lang, "rename_region"),
                tr(lang, "rename_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                Some(true) => {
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
                Some(false) => keep = false,
                None => {}
            }
        }
        ModalDialog::ConfirmNewBox { w, h, old_rect } => {
            let (w, h, old) = (*w, *h, *old_rect);
            let msg = tr_fmt(
                lang,
                "confirm_box_msg",
                &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
            );
            if let Some(ok) = centered_confirm_modal(
                ctx,
                tr(lang, "confirm_box"),
                &msg,
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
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
            if let Some(ok) = centered_confirm_modal(
                ctx,
                tr(lang, "confirm"),
                tr(lang, "fp_clear_confirm"),
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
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
            match centered_text_input_modal(
                ctx,
                tr(lang, "cfg_switch_title"),
                &prompt,
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                Some(true) => {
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
                Some(false) => keep = false,
                None => {}
            }
        }
        ModalDialog::ConfirmSwitchSave { target } => {
            let target_c = target.clone();
            let msg = tr_fmt(lang, "cfg_switch_save", &[("name", &app.active_config)]);
            if let Some(save_first) = centered_confirm_modal(
                ctx,
                tr(lang, "cfg_switch_title"),
                &msg,
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
                if save_first {
                    app.save_active_profile();
                }
                app.switch_to_config(&target_c);
                keep = false;
            }
        }
        ModalDialog::NewConfigInput { buf } => {
            match centered_text_input_modal(
                ctx,
                tr(lang, "cfg_new_title"),
                tr(lang, "cfg_new_name_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                Some(true) => {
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
                Some(false) => keep = false,
                None => {}
            }
        }
        ModalDialog::ConfirmNewSave { new_name } => {
            let target = new_name.clone();
            let msg = tr_fmt(lang, "cfg_new_save", &[("name", &app.active_config)]);
            if let Some(save_first) = centered_confirm_modal(
                ctx,
                tr(lang, "cfg_new_title"),
                &msg,
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
                if save_first {
                    app.save_active_profile();
                }
                app.create_new_config_file(&target);
                keep = false;
            }
        }
        ModalDialog::SaveAsInput { buf } => {
            match centered_text_input_modal(
                ctx,
                tr(lang, "cfg_save_as_title"),
                tr(lang, "cfg_new_name_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                Some(true) => {
                    let safe = config::safe_config_name(buf);
                    if safe != app.active_config
                        && config::config_path(&app.app_dir, &safe).is_file()
                    {
                        app.modal = Some(ModalDialog::ConfirmSaveAsOverwrite { new_name: safe });
                        return;
                    }
                    app.perform_save_as(&safe);
                    keep = false;
                }
                Some(false) => keep = false,
                None => {}
            }
        }
        ModalDialog::ConfirmSaveAsOverwrite { new_name } => {
            let target = new_name.clone();
            let msg = tr_fmt(lang, "cfg_overwrite", &[("name", &target)]);
            if let Some(ok) = centered_confirm_modal(
                ctx,
                tr(lang, "cfg_save_as_title"),
                &msg,
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
                if ok {
                    app.perform_save_as(&target);
                }
                keep = false;
            }
        }
        ModalDialog::ConfirmDeleteConfig { name } => {
            let target = name.clone();
            let msg = tr_fmt(lang, "cfg_del_confirm", &[("name", &target)]);
            if let Some(ok) = centered_confirm_modal(
                ctx,
                tr(lang, "cfg_del_title"),
                &msg,
                tr(lang, "yes"),
                tr(lang, "no"),
            ) {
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
