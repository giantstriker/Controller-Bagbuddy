//! GUI submodules: bottom bar, editor canvas, floating dialogs, centered modals, and left control panel.

pub mod bottom_bar;
pub mod canvas;
pub mod dialogs;
pub mod left_panel;
pub mod modals;

use crate::app::{BagbuddyApp, CaptureTarget};
use crate::i18n::tr;
use crate::keys::pretty_key;
use egui::{Color32, RichText};

/// Computes chip background/foreground colors (capture state flashes every 280ms).
pub fn chip_colors(is_cap: bool, is_recent: bool, elapsed_ms: u128) -> (Option<Color32>, Color32) {
    if is_cap {
        let flash = (elapsed_ms / 280) % 2 == 0;
        if flash {
            (Some(Color32::from_rgb(0xFF, 0x98, 0x00)), Color32::WHITE)
        } else {
            (
                Some(Color32::from_rgb(0xFF, 0xE0, 0xB2)),
                Color32::from_rgb(0xE6, 0x51, 0x00),
            )
        }
    } else if is_recent {
        (
            Some(Color32::from_rgb(0xC8, 0xE6, 0xC9)),
            Color32::from_rgb(0x1B, 0x5E, 0x20),
        )
    } else {
        (None, Color32::from_rgb(0x22, 0x22, 0x22))
    }
}

/// Renders a clickable hotkey chip with capture-flash and recently-bound feedback styling.
pub fn hotkey_chip_button(
    ui: &mut egui::Ui,
    app: &BagbuddyApp,
    target: &CaptureTarget,
    raw_key: &str,
    min_size: egui::Vec2,
    font_size: Option<f32>,
) -> egui::Response {
    let lang = app.engine.ui_lang();
    let is_cap = app.capturing.as_ref() == Some(target);
    let is_recent = app
        .recently_bound
        .as_ref()
        .map(|(t, _)| t == target)
        .unwrap_or(false);
    let key_txt = if is_cap {
        tr(lang, "press_key").to_string()
    } else {
        let p = pretty_key(raw_key);
        if p.is_empty() {
            tr(lang, "unset").to_string()
        } else {
            p
        }
    };
    let (kbg, kfg) = chip_colors(is_cap, is_recent, app.capture_started.elapsed().as_millis());
    let mut rt = RichText::new(key_txt).color(kfg);
    if let Some(sz) = font_size {
        rt = rt.size(sz);
    }
    let mut btn = egui::Button::new(rt).min_size(min_size);
    if let Some(bg) = kbg {
        btn = btn.fill(bg);
    }
    ui.add(btn)
}
