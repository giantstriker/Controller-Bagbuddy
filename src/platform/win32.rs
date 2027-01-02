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

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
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

pub fn show_error_box(title: &str, msg: &str) {
    let wt = to_wide_null(title);
    let wm = to_wide_null(msg);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut() as HWND,
            wm.as_ptr(),
            wt.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// 若当前非管理员进程则通过 UAC `runas` 重新拉起自身并退出（可通过 `--no-admin` 或 `BAGBUDDY_NO_ADMIN` 跳过）。
pub fn ensure_admin(lang: UiLang) {
    if std::env::var("BAGBUDDY_NO_ADMIN").is_ok()
        || std::env::args().any(|a| a == "--no-admin")
    {
        return;
    }
    let is_admin = unsafe { IsUserAnAdmin() != 0 };
    if is_admin {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let exe_w = to_wide_null(&exe.to_string_lossy());
        let verb_w = to_wide_null("runas");
        let params: String = std::env::args()
            .skip(1)
            .map(|a| format!("\"{}\"", a.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let params_w = if params.is_empty() {
            None
        } else {
            Some(to_wide_null(&params))
        };
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb_w.as_ptr(),
                exe_w.as_ptr(),
                params_w
                    .as_ref()
                    .map(|v| v.as_ptr())
                    .unwrap_or(std::ptr::null()),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns > 32 on success; <= 32 indicates failure or UAC cancellation.
        if (rc as isize) <= 32 {
            show_error_box(tr(lang, "admin_title"), tr(lang, "admin_msg"));
        }
    }
    std::process::exit(0);
}

pub fn set_process_priority(high: bool) {
    unsafe {
        let proc: HANDLE = GetCurrentProcess();
        let class = if high {
            HIGH_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        let _ = SetPriorityClass(proc, class);
    }
}

pub fn screen_size() -> (i32, i32) {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(1);
        let h = GetSystemMetrics(SM_CYSCREEN).max(1);
        (w, h)
    }
}

pub fn get_cursor() -> Option<(i32, i32)> {
    let mut pt = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut pt) };
    if ok != 0 {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

fn send_rel(dx: i32, dy: i32) {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32);
    }
}

// Sleep while >1.5ms remain, then spin for sub-millisecond timing accuracy.
fn precise_wait(dur: Duration) {
    let start = Instant::now();
    while start.elapsed() < dur {
        let rem = dur.saturating_sub(start.elapsed());
        if rem > Duration::from_micros(1500) {
            std::thread::sleep(Duration::from_millis(1));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// 闭环相对鼠标滑移：多步 `SendInput` 相对位移逼近目标点（兼顾游戏原始输入与加速曲线补偿），末尾 `SetCursorPos` 精确对齐。
pub fn send_cursor(tx: i32, ty: i32) {
    let Some((x0, y0)) = get_cursor() else {
        unsafe {
            let _ = SetCursorPos(tx, ty);
        }
        return;
    };
    let dx_total = tx - x0;
    let dy_total = ty - y0;
    let dist = dx_total.abs().max(dy_total.abs());
    if dist <= 0 {
        unsafe {
            let _ = SetCursorPos(tx, ty);
        }
        return;
    }

    let steps: i32 = if dist < 80 {
        8
    } else if dist < 250 {
        14
    } else if dist < 500 {
        22
    } else {
        26
    };
    let delay = if steps <= 14 {
        Duration::from_micros(500)
    } else if steps <= 22 {
        Duration::from_micros(600)
    } else {
        Duration::from_micros(700)
    };

    // Raise Windows timer resolution to 1ms during the glide so short sleeps stay smooth.
    unsafe {
        timeBeginPeriod(1);
    }
    for i in 1..=steps {
        let x1 = x0 as f64 + (dx_total as f64) * (i as f64) / (steps as f64);
        let y1 = y0 as f64 + (dy_total as f64) * (i as f64) / (steps as f64);
        let (cx, cy) = get_cursor().unwrap_or((x1 as i32, y1 as i32));
        send_rel((x1 - cx as f64) as i32, (y1 - cy as f64) as i32);
        precise_wait(delay);
    }
    unsafe {
        timeEndPeriod(1);
        let _ = SetCursorPos(tx, ty);
    }
}

/// 采样屏幕坐标 `(sx, sy)` 的 RGB 颜色值（失败或越界返回 `None`）。
pub fn sample_screen_rgb(sx: i32, sy: i32) -> Option<(u8, u8, u8)> {
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let color = GetPixel(hdc, sx, sy);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if color == u32::MAX {
            return None;
        }
        let r = (color & 0xFF) as u8;
        let g = ((color >> 8) & 0xFF) as u8;
        let b = ((color >> 16) & 0xFF) as u8;
        Some((r, g, b))
    }
}

pub fn is_vk_down(vk: u16) -> bool {
    if vk == 0 {
        return false;
    }
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

#[cfg(feature = "gui")]
fn clipboard_hdrop_first_path() -> Option<PathBuf> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut result = None;
        let h = GetClipboardData(CF_HDROP);
        if !h.is_null() {
            let hdrop = h as HDROP;
            let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0);
            if count > 0 {
                let len = DragQueryFileW(hdrop, 0, std::ptr::null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; (len as usize) + 1];
                    let written = DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), buf.len() as u32);
                    if written > 0 {
                        let s = String::from_utf16_lossy(&buf[..written as usize]);
                        result = Some(PathBuf::from(s));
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
    if let Some(buf) = super::grab_arboard_image() {
        return Ok(Some(buf));
    }
    if let Some(path) = clipboard_hdrop_first_path() {
        let dyn_img = image::open(&path).map_err(|e| e.to_string())?;
        return Ok(Some(dyn_img.to_rgb8()));
    }
    Ok(None)
}
