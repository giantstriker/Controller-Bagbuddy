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
        layout_index: usize,
        input_buffer: String,
    },
    RenameRegion {
        region_index: usize,
        input_buffer: String,
    },
    ConfirmNewBox {
        width: f64,
        height: f64,
        previous_rect: (f64, f64, f64, f64),
    },
    ConfirmClearFeatures,
    SwitchConfigInput {
        input_buffer: String,
    },
    ConfirmSwitchSave {
        target: String,
    },
    NewConfigInput {
        input_buffer: String,
    },
    ConfirmNewSave {
        new_name: String,
    },
    SaveAsInput {
        input_buffer: String,
    },
    ConfirmSaveAsOverwrite {
        new_name: String,
    },
    ConfirmDeleteConfig {
        name: String,
    },
}

fn centered_confirm_modal(
    egui_context: &egui::Context,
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
        .show(egui_context, |ui| {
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
    egui_context: &egui::Context,
    title: &str,
    prompt: &str,
    input_buffer: &mut String,
    confirm_label: &str,
    cancel_label: &str,
) -> Option<bool> {
    let mut result = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(egui_context, |ui| {
            ui.label(prompt);
            let input_response = ui.text_edit_singleline(input_buffer);
            if input_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                result = Some(true);
            }
            ui.horizontal(|ui| {
                if ui.button(confirm_label).clicked() {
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
pub fn render(app: &mut BagbuddyApp, egui_context: &egui::Context) {
    let Some(mut modal) = app.modal.take() else {
        return;
    };
    let language = app.engine.ui_lang();
    let mut keep_open = true;

    match &mut modal {
        ModalDialog::Alert { title, message } => {
            egui::Window::new(title.as_str())
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(egui_context, |ui| {
                    ui.label(message.as_str());
                    ui.add_space(8.0);
                    if ui.button(tr(language, "ok")).clicked() {
                        keep_open = false;
                    }
                });
        }
        ModalDialog::RenameLayout {
            layout_index,
            input_buffer,
        } => {
            let layout_index = *layout_index;
            if let Some(submitted) = centered_text_input_modal(
                egui_context,
                tr(language, "rename_layout"),
                tr(language, "rename_prompt"),
                input_buffer,
                tr(language, "ok"),
                tr(language, "cancel"),
            ) {
                if submitted {
                    app.commit_rename_layout(layout_index, input_buffer);
                }
                keep_open = false;
            }
        }
        ModalDialog::RenameRegion {
            region_index,
            input_buffer,
        } => {
            let region_index = *region_index;
            if let Some(submitted) = centered_text_input_modal(
                egui_context,
                tr(language, "rename_region"),
                tr(language, "rename_prompt"),
                input_buffer,
                tr(language, "ok"),
                tr(language, "cancel"),
            ) {
                if submitted {
                    app.commit_rename_region(region_index, input_buffer);
                }
                keep_open = false;
            }
        }
        ModalDialog::ConfirmNewBox {
            width,
            height,
            previous_rect,
        } => {
            let (width, height, previous_rect) = (*width, *height, *previous_rect);
            let message = tr_fmt(
                language,
                "confirm_box_msg",
                &[("w", &format!("{width:.0}")), ("h", &format!("{height:.0}"))],
            );
            if let Some(confirmed) = centered_confirm_modal(
                egui_context,
                tr(language, "confirm_box"),
                &message,
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                app.confirm_new_box(confirmed, width, height, previous_rect);
                keep_open = false;
            }
        }
        ModalDialog::ConfirmClearFeatures => {
            if let Some(confirmed) = centered_confirm_modal(
                egui_context,
                tr(language, "confirm"),
                tr(language, "fp_clear_confirm"),
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                if confirmed {
                    app.clear_feature_dialog_draft();
                }
                keep_open = false;
            }
        }
        ModalDialog::SwitchConfigInput { input_buffer } => {
            let config_list = app.config_names.join(", ");
            let prompt = tr_fmt(
                language,
                "cfg_switch_prompt",
                &[("cur", app.engine.active_config()), ("list", &config_list)],
            );
            if let Some(submitted) = centered_text_input_modal(
                egui_context,
                tr(language, "cfg_switch_title"),
                &prompt,
                input_buffer,
                tr(language, "ok"),
                tr(language, "cancel"),
            ) {
                if submitted {
                    app.request_switch_config_from_input(input_buffer);
                }
                keep_open = false;
            }
        }
        ModalDialog::ConfirmSwitchSave { target } => {
            let target_config = target.clone();
            let message = tr_fmt(
                language,
                "cfg_switch_save",
                &[("name", app.engine.active_config())],
            );
            if let Some(save_first) = centered_confirm_modal(
                egui_context,
                tr(language, "cfg_switch_title"),
                &message,
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                if save_first {
                    app.save_active_profile();
                }
                app.switch_to_config(&target_config);
                keep_open = false;
            }
        }
        ModalDialog::NewConfigInput { input_buffer } => {
            if let Some(submitted) = centered_text_input_modal(
                egui_context,
                tr(language, "cfg_new_title"),
                tr(language, "cfg_new_name_prompt"),
                input_buffer,
                tr(language, "ok"),
                tr(language, "cancel"),
            ) {
                if submitted {
                    app.request_new_config_name(input_buffer);
                }
                keep_open = false;
            }
        }
        ModalDialog::ConfirmNewSave { new_name } => {
            let target_name = new_name.clone();
            let message = tr_fmt(
                language,
                "cfg_new_save",
                &[("name", app.engine.active_config())],
            );
            if let Some(save_first) = centered_confirm_modal(
                egui_context,
                tr(language, "cfg_new_title"),
                &message,
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                if save_first {
                    app.save_active_profile();
                }
                app.create_new_config_file(&target_name);
                keep_open = false;
            }
        }
        ModalDialog::SaveAsInput { input_buffer } => {
            if let Some(submitted) = centered_text_input_modal(
                egui_context,
                tr(language, "cfg_save_as_title"),
                tr(language, "cfg_new_name_prompt"),
                input_buffer,
                tr(language, "ok"),
                tr(language, "cancel"),
            ) {
                if submitted {
                    app.request_save_as_name(input_buffer);
                }
                keep_open = false;
            }
        }
        ModalDialog::ConfirmSaveAsOverwrite { new_name } => {
            let target_name = new_name.clone();
            let message = tr_fmt(language, "cfg_overwrite", &[("name", &target_name)]);
            if let Some(confirmed) = centered_confirm_modal(
                egui_context,
                tr(language, "cfg_save_as_title"),
                &message,
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                if confirmed {
                    app.perform_save_as(&target_name);
                }
                keep_open = false;
            }
        }
        ModalDialog::ConfirmDeleteConfig { name } => {
            let target_name = name.clone();
            let message = tr_fmt(language, "cfg_del_confirm", &[("name", &target_name)]);
            if let Some(confirmed) = centered_confirm_modal(
                egui_context,
                tr(language, "cfg_del_title"),
                &message,
                tr(language, "yes"),
                tr(language, "no"),
            ) {
                if confirmed {
                    app.perform_delete_config(&target_name);
                }
                keep_open = false;
            }
        }
    }

    if keep_open {
        app.modal = Some(modal);
    }
}
