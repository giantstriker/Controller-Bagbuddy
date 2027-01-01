//! 非 Windows 平台兼容桩模块：提供安全占位接口及跨平台剪贴板读写支持。

use crate::i18n::UiLang; // 导入界面语言枚举以保持与 Windows 接口签名一致
use image::RgbImage; // 导入 RGB 图像缓冲类型用于返回剪贴板图片

/// 平台标识常量：非 Windows 环境下恒为 false。
pub const IS_WINDOWS: bool = false; // 标记当前运行环境不是 Windows

/// 设置 Windows 任务栏应用标识（非 Windows 平台为空操作）。
pub fn set_windows_app_id() {} // 无需处理，直接返回

/// 显示错误提示信息（非 Windows 平台输出至标准错误流）。
pub fn show_error_box(title: &str, msg: &str) {
    eprintln!("[{title}] {msg}"); // 在终端 stderr 打印带标题的错误消息
}

/// 请求管理员权限提升（非 Windows 平台为空操作）。
pub fn ensure_admin(_lang: UiLang) {} // 非 Windows 环境下无需 UAC 提权

/// 调整进程优先级（非 Windows 平台为空操作）。
pub fn set_process_priority(_high: bool) {} // 非 Windows 环境下保持默认优先级

/// 获取主屏幕分辨率（非 Windows 平台返回默认 1920x1080 占位值）。
pub fn screen_size() -> (i32, i32) {
    (1920, 1080) // 返回标准 1080p 默认尺寸
}

/// 读取当前鼠标指针坐标（非 Windows 平台返回原点占位坐标）。
pub fn get_cursor() -> Option<(i32, i32)> {
    Some((0, 0)) // 返回 (0, 0) 作为占位坐标
}

/// 平滑移动鼠标光标至目标屏幕坐标（非 Windows 平台为空操作）。
pub fn send_cursor(_tx: i32, _ty: i32) {} // 非 Windows 环境下不执行底层鼠标注入

/// 采集指定屏幕像素点的 RGB 颜色值（非 Windows 平台始终返回 None）。
pub fn sample_screen_rgb(_sx: i32, _sy: i32) -> Option<(u8, u8, u8)> {
    None // 非 Windows 环境下不支持 Win32 GDI 屏幕取色
}

/// 查询指定虚拟键码当前是否按下（非 Windows 平台始终返回 false）。
pub fn is_vk_down(_vk: u16) -> bool {
    false // 非 Windows 环境下不轮询 Win32 虚拟键状态
}

/// 尝试从系统剪贴板读取位图并转换为 RGB 图像。
pub fn grab_clipboard_image() -> Result<Option<RgbImage>, String> {
    if let Ok(mut cb) = arboard::Clipboard::new() { // 尝试打开跨平台剪贴板句柄
        if let Ok(img) = cb.get_image() { // 尝试读取剪贴板中的 RGBA 图像数据
            let w = img.width as u32; // 提取图像宽度并转为 u32
            let h = img.height as u32; // 提取图像高度并转为 u32
            if w > 0 && h > 0 { // 校验图像宽高均大于 0
                let rgba = img.bytes.into_owned(); // 获取 RGBA 原始字节缓冲所有权
                let mut rgb = Vec::with_capacity((w * h * 3) as usize); // 预分配紧凑的 RGB 字节缓冲区
                for px in rgba.chunks_exact(4) { // 按每像素 4 字节（R,G,B,A）遍历
                    rgb.push(px[0]); // 写入红色通道 R
                    rgb.push(px[1]); // 写入绿色通道 G
                    rgb.push(px[2]); // 写入蓝色通道 B（丢弃透明通道 A）
                }
                if let Some(buf) = RgbImage::from_raw(w, h, rgb) { // 使用原始 RGB 字节构建 RgbImage
                    return Ok(Some(buf)); // 成功读取并返回图像
                }
            }
        }
    }
    Ok(None) // 剪贴板无图像或读取失败时返回 None
}

/// 将纯文本字符串写入系统剪贴板。
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?; // 打开系统剪贴板，失败时转换错误信息
    cb.set_text(text.to_string()).map_err(|e| e.to_string()) // 写入文本内容并返回操作结果
}
