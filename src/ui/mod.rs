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
pub fn chip_colors(
    is_capturing: bool,
    is_recently_bound: bool,
    elapsed_ms: u128,
) -> (Option<Color32>, Color32) {
    if is_capturing {
        let is_highlighted = (elapsed_ms / 280) % 2 == 0;
        if is_highlighted {
            (Some(Color32::from_rgb(0xFF, 0x98, 0x00)), Color32::WHITE)
        } else {
            (
                Some(Color32::from_rgb(0xFF, 0xE0, 0xB2)),
                Color32::from_rgb(0xE6, 0x51, 0x00),
            )
        }
    } else if is_recently_bound {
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
    raw_key_symbol: &str,
    min_size: egui::Vec2,
    font_size: Option<f32>,
) -> egui::Response {
    let language = app.engine.ui_lang();
    let is_capturing = app.capturing.as_ref() == Some(target);
    let is_recently_bound = app
        .recently_bound
        .as_ref()
        .map(|(bound_target, _)| bound_target == target)
        .unwrap_or(false);
    let key_label = if is_capturing {
        tr(language, "press_key").to_string()
    } else {
        let formatted_key = pretty_key(raw_key_symbol);
        if formatted_key.is_empty() {
            tr(language, "unset").to_string()
        } else {
            formatted_key
        }
    };
    let (chip_bg, chip_fg) = chip_colors(
        is_capturing,
        is_recently_bound,
        app.capture_started.elapsed().as_millis(),
    );
    let mut rich_text = RichText::new(key_label).color(chip_fg);
    if let Some(size) = font_size {
        rich_text = rich_text.size(size);
    }
    let mut button = egui::Button::new(rich_text).min_size(min_size);
    if let Some(fill_color) = chip_bg {
        button = button.fill(fill_color);
    }
    ui.add(button)
}
