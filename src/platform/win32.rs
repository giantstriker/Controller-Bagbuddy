//! Windows 平台原生接口实现：提供 UAC 提权、闭环平滑移鼠、屏幕取色、按键检测与剪贴板支持。

use crate::i18n::{tr, UiLang};
#[cfg(feature = "gui")]
use image::RgbImage;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
#[cfg(feature = "gui")]
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
#[cfg(feature = "gui")]
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, SetPriorityClass, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
};
#[cfg(feature = "gui")]
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_sys::Win32::UI::Shell::{
    IsUserAnAdmin, SetCurrentProcessExplicitAppUserModelID, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, MessageBoxW, SetCursorPos, MB_ICONERROR, MB_OK, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOWNORMAL,
};

pub const IS_WINDOWS: bool = true;
const APP_USER_MODEL_ID: &str = "GundamSlave.BackpackGridTool";
#[cfg(feature = "gui")]
const CF_HDROP: u32 = 15;

fn to_wide_null(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn set_windows_app_id() {
    let wide = to_wide_null(APP_USER_MODEL_ID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

pub fn show_error_box(title: &str, message: &str) {
    let wide_title = to_wide_null(title);
    let wide_message = to_wide_null(message);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut() as HWND,
            wide_message.as_ptr(),
            wide_title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// 若当前非管理员进程则通过 UAC `runas` 重新拉起自身并退出（可通过 `--no-admin` 或 `BAGBUDDY_NO_ADMIN` 跳过）。
pub fn ensure_admin(language: UiLang) {
    if std::env::var("BAGBUDDY_NO_ADMIN").is_ok()
        || std::env::args().any(|arg| arg == "--no-admin")
    {
        return;
    }
    let is_admin = unsafe { IsUserAnAdmin() != 0 };
    if is_admin {
        return;
    }
    if let Ok(exe_path) = std::env::current_exe() {
        let wide_exe = to_wide_null(&exe_path.to_string_lossy());
        let wide_verb = to_wide_null("runas");
        let quoted_args: String = std::env::args()
            .skip(1)
            .map(|arg| format!("\"{}\"", arg.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let wide_params = if quoted_args.is_empty() {
            None
        } else {
            Some(to_wide_null(&quoted_args))
        };
        let exec_result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                wide_verb.as_ptr(),
                wide_exe.as_ptr(),
                wide_params
                    .as_ref()
                    .map(|wide| wide.as_ptr())
                    .unwrap_or(std::ptr::null()),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns > 32 on success; <= 32 indicates failure or UAC cancellation.
        if (exec_result as isize) <= 32 {
            show_error_box(tr(language, "admin_title"), tr(language, "admin_msg"));
        }
    }
    std::process::exit(0);
}

pub fn set_process_priority(high_priority: bool) {
    unsafe {
        let process_handle: HANDLE = GetCurrentProcess();
        let priority_class = if high_priority {
            HIGH_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        let _ = SetPriorityClass(process_handle, priority_class);
    }
}

pub fn screen_size() -> (i32, i32) {
    unsafe {
        let width = GetSystemMetrics(SM_CXSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYSCREEN).max(1);
        (width, height)
    }
}

pub fn get_cursor() -> Option<(i32, i32)> {
    let mut cursor_point = POINT { x: 0, y: 0 };
    let succeeded = unsafe { GetCursorPos(&mut cursor_point) };
    if succeeded != 0 {
        Some((cursor_point.x, cursor_point.y))
    } else {
        None
    }
}

fn send_rel(delta_x: i32, delta_y: i32) {
    let mouse_input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: delta_x,
                dy: delta_y,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &mouse_input, std::mem::size_of::<INPUT>() as i32);
    }
}

// Sleep while >1.5ms remain, then spin for sub-millisecond timing accuracy.
fn precise_wait(duration: Duration) {
    let start = Instant::now();
    while start.elapsed() < duration {
        let remaining = duration.saturating_sub(start.elapsed());
        if remaining > Duration::from_micros(1500) {
            std::thread::sleep(Duration::from_millis(1));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// 闭环相对鼠标滑移：多步 `SendInput` 相对位移逼近目标点（兼顾游戏原始输入与加速曲线补偿），末尾 `SetCursorPos` 精确对齐。
pub fn send_cursor(target_x: i32, target_y: i32) {
    let Some((start_x, start_y)) = get_cursor() else {
        unsafe {
            let _ = SetCursorPos(target_x, target_y);
        }
        return;
    };
    let total_delta_x = target_x - start_x;
    let total_delta_y = target_y - start_y;
    let max_distance = total_delta_x.abs().max(total_delta_y.abs());
    if max_distance <= 0 {
        unsafe {
            let _ = SetCursorPos(target_x, target_y);
        }
        return;
    }

    let step_count: i32 = if max_distance < 80 {
        8
    } else if max_distance < 250 {
        14
    } else if max_distance < 500 {
        22
    } else {
        26
    };
    let step_delay = if step_count <= 14 {
        Duration::from_micros(500)
    } else if step_count <= 22 {
        Duration::from_micros(600)
    } else {
        Duration::from_micros(700)
    };

    // Raise Windows timer resolution to 1ms during the glide so short sleeps stay smooth.
    unsafe {
        timeBeginPeriod(1);
    }
    for step_index in 1..=step_count {
        let next_x = start_x as f64 + (total_delta_x as f64) * (step_index as f64) / (step_count as f64);
        let next_y = start_y as f64 + (total_delta_y as f64) * (step_index as f64) / (step_count as f64);
        let (current_x, current_y) = get_cursor().unwrap_or((next_x as i32, next_y as i32));
        send_rel(
            (next_x - current_x as f64) as i32,
            (next_y - current_y as f64) as i32,
        );
        precise_wait(step_delay);
    }
    unsafe {
        timeEndPeriod(1);
        let _ = SetCursorPos(target_x, target_y);
    }
}

/// 采样屏幕坐标 `(screen_x, screen_y)` 的 RGB 颜色值（失败或越界返回 `None`）。
pub fn sample_screen_rgb(screen_x: i32, screen_y: i32) -> Option<(u8, u8, u8)> {
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return None;
        }
        let pixel_color = GetPixel(screen_dc, screen_x, screen_y);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        if pixel_color == u32::MAX {
            return None;
        }
        let red = (pixel_color & 0xFF) as u8;
        let green = ((pixel_color >> 8) & 0xFF) as u8;
        let blue = ((pixel_color >> 16) & 0xFF) as u8;
        Some((red, green, blue))
    }
}

pub fn is_vk_down(virtual_key: u16) -> bool {
    if virtual_key == 0 {
        return false;
    }
    unsafe { (GetAsyncKeyState(virtual_key as i32) as u16 & 0x8000) != 0 }
}

#[cfg(feature = "gui")]
fn clipboard_hdrop_first_path() -> Option<PathBuf> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut result = None;
        let drop_handle = GetClipboardData(CF_HDROP);
        if !drop_handle.is_null() {
            let hdrop_handle = drop_handle as HDROP;
            let file_count = DragQueryFileW(hdrop_handle, u32::MAX, std::ptr::null_mut(), 0);
            if file_count > 0 {
                let path_len = DragQueryFileW(hdrop_handle, 0, std::ptr::null_mut(), 0);
                if path_len > 0 {
                    let mut wide_buffer = vec![0u16; (path_len as usize) + 1];
                    let written_chars = DragQueryFileW(
                        hdrop_handle,
                        0,
                        wide_buffer.as_mut_ptr(),
                        wide_buffer.len() as u32,
                    );
                    if written_chars > 0 {
                        let path_str =
                            String::from_utf16_lossy(&wide_buffer[..written_chars as usize]);
                        result = Some(PathBuf::from(path_str));
                    }
                }
            }
        }
        CloseClipboard();
        result
    }
}

/// 从剪贴板获取图片：优先读取位图，其次回退解析资源管理器复制的文件（`CF_HDROP`）。
#[cfg(feature = "gui")]
pub fn grab_clipboard_image() -> Result<Option<RgbImage>, String> {
    if let Some(image_buf) = super::grab_arboard_image() {
        return Ok(Some(image_buf));
    }
    if let Some(path) = clipboard_hdrop_first_path() {
        let decoded_image = image::open(&path).map_err(|err| err.to_string())?;
        return Ok(Some(decoded_image.to_rgb8()));
    }
    Ok(None)
}
