//! 居中模态弹窗渲染模块：统一处理提示框、文本输入与二次确认对话框。

use crate::app::BagbuddyApp;
use crate::i18n::{tr, tr_fmt};

/// 居中模态对话框类型（同一时刻最多显示一个）。
#[derive(Debug, Clone)]
pub enum ModalDialog {
    Alert {
        title: String,
        message: String,
    },
    RenameLayout {
        idx: usize,
        buf: String,
    },
    RenameRegion {
        idx: usize,
        buf: String,
    },
    ConfirmNewBox {
        w: f64,
        h: f64,
        old_rect: (f64, f64, f64, f64),
    },
    ConfirmClearFeatures,
    SwitchConfigInput {
        buf: String,
    },
    ConfirmSwitchSave {
        target: String,
    },
    NewConfigInput {
        buf: String,
    },
    ConfirmNewSave {
        new_name: String,
    },
    SaveAsInput {
        buf: String,
    },
    ConfirmSaveAsOverwrite {
        new_name: String,
    },
    ConfirmDeleteConfig {
        name: String,
    },
}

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
    let lang = app.engine.ui_lang();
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
            if let Some(submitted) = centered_text_input_modal(
                ctx,
                tr(lang, "rename_layout"),
                tr(lang, "rename_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                if submitted {
                    app.commit_rename_layout(idx, buf);
                }
                keep = false;
            }
        }
        ModalDialog::RenameRegion { idx, buf } => {
            let idx = *idx;
            if let Some(submitted) = centered_text_input_modal(
                ctx,
                tr(lang, "rename_region"),
                tr(lang, "rename_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                if submitted {
                    app.commit_rename_region(idx, buf);
                }
                keep = false;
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
                app.confirm_new_box(ok, w, h, old);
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
                    app.clear_feature_dialog_draft();
                }
                keep = false;
            }
        }
        ModalDialog::SwitchConfigInput { buf } => {
            let list_str = app.config_names.join(", ");
            let prompt = tr_fmt(
                lang,
                "cfg_switch_prompt",
                &[("cur", app.engine.active_config()), ("list", &list_str)],
            );
            if let Some(submitted) = centered_text_input_modal(
                ctx,
                tr(lang, "cfg_switch_title"),
                &prompt,
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                if submitted {
                    app.request_switch_config_from_input(buf);
                }
                keep = false;
            }
        }
        ModalDialog::ConfirmSwitchSave { target } => {
            let target_c = target.clone();
            let msg = tr_fmt(lang, "cfg_switch_save", &[("name", app.engine.active_config())]);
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
            if let Some(submitted) = centered_text_input_modal(
                ctx,
                tr(lang, "cfg_new_title"),
                tr(lang, "cfg_new_name_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                if submitted {
                    app.request_new_config_name(buf);
                }
                keep = false;
            }
        }
        ModalDialog::ConfirmNewSave { new_name } => {
            let target = new_name.clone();
            let msg = tr_fmt(lang, "cfg_new_save", &[("name", app.engine.active_config())]);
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
            if let Some(submitted) = centered_text_input_modal(
                ctx,
                tr(lang, "cfg_save_as_title"),
                tr(lang, "cfg_new_name_prompt"),
                buf,
                tr(lang, "ok"),
                tr(lang, "cancel"),
            ) {
                if submitted {
                    app.request_save_as_name(buf);
                }
                keep = false;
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
