//! 非 Windows 平台兼容桩模块：提供无操作占位接口及跨平台剪贴板读写。

use crate::i18n::UiLang;
use crate::trajectory::MouseMotionConfig;
#[cfg(feature = "gui")]
use image::RgbImage;

pub const IS_WINDOWS: bool = false;

pub fn set_windows_app_id() {}

pub fn show_error_box(title: &str, message: &str) {
    eprintln!("[{title}] {message}");
}

pub fn ensure_admin(_language: UiLang) {}

pub fn set_process_priority(_high_priority: bool) {}

pub fn screen_size() -> (i32, i32) {
    (1920, 1080)
}

pub fn get_cursor() -> Option<(i32, i32)> {
    Some((0, 0))
}

pub fn send_cursor_with_config(
    _target_x: i32,
    _target_y: i32,
    _motion_config: MouseMotionConfig,
) {
}

pub fn sample_screen_rgb(_screen_x: i32, _screen_y: i32) -> Option<(u8, u8, u8)> {
    None
}

pub fn is_vk_down(_virtual_key: u16) -> bool {
    false
}

#[cfg(feature = "gui")]
pub fn grab_clipboard_image() -> Result<Option<RgbImage>, String> {
    Ok(super::grab_arboard_image())
}
