//! 平台抽象分发模块：根据目标操作系统选择 Windows 原生实现或跨平台空实现。

use crate::trajectory::MouseMotionConfig;
#[cfg(feature = "gui")]
use image::RgbImage;

#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub use win32::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;

/// 使用默认拟人轨迹配置平滑移动系统光标到 `(target_x, target_y)`。
pub fn send_cursor(target_x: i32, target_y: i32) {
    send_cursor_with_config(target_x, target_y, MouseMotionConfig::default());
}

/// Reads an RGBA bitmap from the system clipboard via `arboard` and converts it to RGB.
#[cfg(feature = "gui")]
pub(crate) fn grab_arboard_image() -> Option<RgbImage> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let clipboard_image = clipboard.get_image().ok()?;
    let width = clipboard_image.width as u32;
    let height = clipboard_image.height as u32;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba_bytes = clipboard_image.bytes.into_owned();
    let mut rgb_bytes = Vec::with_capacity((width * height * 3) as usize);
    for pixel in rgba_bytes.as_chunks::<4>().0 {
        rgb_bytes.push(pixel[0]);
        rgb_bytes.push(pixel[1]);
        rgb_bytes.push(pixel[2]);
    }
    RgbImage::from_raw(width, height, rgb_bytes)
}

/// 将指定文本字符串复制到系统剪贴板。
#[cfg(feature = "gui")]
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|err| err.to_string())?;
    clipboard
        .set_text(text.to_string())
        .map_err(|err| err.to_string())
}
