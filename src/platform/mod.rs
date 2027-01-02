//! 平台抽象分发模块：根据目标操作系统选择 Windows 原生实现或跨平台空实现。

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

/// Reads an RGBA bitmap from the system clipboard via `arboard` and converts it to RGB.
#[cfg(feature = "gui")]
pub(crate) fn grab_arboard_image() -> Option<RgbImage> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    let w = img.width as u32;
    let h = img.height as u32;
    if w == 0 || h == 0 {
        return None;
    }
    let rgba = img.bytes.into_owned();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in rgba.as_chunks::<4>().0 {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    RgbImage::from_raw(w, h, rgb)
}

/// 将指定文本字符串复制到系统剪贴板。
#[cfg(feature = "gui")]
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())
}
