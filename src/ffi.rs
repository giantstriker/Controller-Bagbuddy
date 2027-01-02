//! C ABI / FFI 导出模块：供 C/C++/C#/Python 等外部宿主通过共享库调用核心引擎。
//!
//! 所有导出函数均使用 `catch_unwind` 拦截 Rust panic，避免跨 FFI 边界未定义行为。

use crate::api::BagbuddyEngine;
use crate::config::runtime_app_dir;
use crate::model::StepOutcome;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;

pub const BAGBUDDY_STEP_EMPTY: i32 = 0;
pub const BAGBUDDY_STEP_MOVED: i32 = 1;
pub const BAGBUDDY_STEP_SWITCHED_REGION: i32 = 2;
pub const BAGBUDDY_STEP_BLOCKED: i32 = 3;

static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

/// 不透明的引擎实例句柄。
pub struct BagbuddyHandle {
    engine: BagbuddyEngine,
}

/// C ABI 兼容的屏幕坐标结构（`valid == 1` 表示坐标有效）。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BagbuddyPoint {
    pub valid: u8,
    pub x: i32,
    pub y: i32,
}

/// C ABI 兼容的步进导航返回结构。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BagbuddyStepResult {
    pub status: i32,
    pub region_idx: usize,
    pub cell_index: usize,
    pub screen_x: i32,
    pub screen_y: i32,
}

fn invalid_point() -> BagbuddyPoint {
    BagbuddyPoint {
        valid: 0,
        x: 0,
        y: 0,
    }
}

fn empty_step_result() -> BagbuddyStepResult {
    BagbuddyStepResult {
        status: BAGBUDDY_STEP_EMPTY,
        region_idx: 0,
        cell_index: 0,
        screen_x: 0,
        screen_y: 0,
    }
}

unsafe fn cstr_to_opt_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok()
}

fn point_from_opt(opt: Option<(i32, i32)>) -> BagbuddyPoint {
    match opt {
        Some((x, y)) => BagbuddyPoint { valid: 1, x, y },
        None => invalid_point(),
    }
}

/// 从指定配置目录创建引擎句柄（`app_dir` 为空时使用默认运行目录）。
///
/// # Safety
/// `app_dir` 必须为 NULL 或指向有效的以 NUL 结尾的 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create(app_dir: *const c_char) -> *mut BagbuddyHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let dir = match cstr_to_opt_str(app_dir) {
            Some(s) if !s.trim().is_empty() => PathBuf::from(s),
            _ => runtime_app_dir(),
        };
        let handle = Box::new(BagbuddyHandle {
            engine: BagbuddyEngine::new(dir),
        });
        Box::into_raw(handle)
    }))
    .unwrap_or(ptr::null_mut())
}

/// 从 UTF-8 JSON 字符串创建内存态引擎句柄（失败返回 NULL）。
///
/// # Safety
/// `json` 必须为 NULL 或指向有效的以 NUL 结尾的 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create_from_json(json: *const c_char) -> *mut BagbuddyHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = cstr_to_opt_str(json) else {
            return ptr::null_mut();
        };
        match BagbuddyEngine::from_json(text) {
            Ok(engine) => Box::into_raw(Box::new(BagbuddyHandle { engine })),
            Err(_) => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// 销毁引擎句柄并释放关联资源（NULL 安全）。
///
/// # Safety
/// `handle` 必须为 NULL 或由 `bagbuddy_create*` 返回且尚未销毁的有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_destroy(handle: *mut BagbuddyHandle) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(Box::from_raw(handle));
    }));
}

/// 按名称加载配置文件（成功返回 1，失败返回 0）。
///
/// # Safety
/// `handle` 须为 NULL 或有效可变句柄；`name` 须为 NULL 或有效的 NUL 结尾 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_load_profile(
    handle: *mut BagbuddyHandle,
    name: *const c_char,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(name_str) = cstr_to_opt_str(name) else {
            return 0;
        };
        let h = &mut *handle;
        if h.engine.load_profile(name_str).is_ok() {
            1
        } else {
            0
        }
    }))
    .unwrap_or(0)
}

/// 保存当前配置到磁盘（成功返回 1，失败返回 0）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_save_profile(handle: *mut BagbuddyHandle) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = &*handle;
        if h.engine.save_profile().is_ok() {
            1
        } else {
            0
        }
    }))
    .unwrap_or(0)
}

/// 导出当前配置为堆分配的 JSON C 字符串，须调用 `bagbuddy_free_string` 释放。
///
/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_export_json(handle: *const BagbuddyHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = &*handle;
        match h.engine.export_json().ok().and_then(|s| CString::new(s).ok()) {
            Some(cstr) => cstr.into_raw(),
            None => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// 释放由 `bagbuddy_export_json` 返回的字符串内存（NULL 安全）。
///
/// # Safety
/// `ptr` 必须为 NULL 或由 `bagbuddy_export_json` 分配且尚未释放的指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(CString::from_raw(ptr));
    }));
}

/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_layout_count(handle: *const BagbuddyHandle) -> usize {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.layouts().len())).unwrap_or(0)
}

/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_current_layout(handle: *const BagbuddyHandle) -> usize {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.current_layout_index())).unwrap_or(0)
}

/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_switch_layout(handle: *mut BagbuddyHandle, idx: usize) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.switch_layout(idx) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(0)
}

/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_region_count(handle: *const BagbuddyHandle) -> usize {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.regions().len())).unwrap_or(0)
}

/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_current_region(handle: *const BagbuddyHandle) -> usize {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.current_region_index())).unwrap_or(0)
}

/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_select_region(handle: *mut BagbuddyHandle, idx: usize) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.select_region(idx) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(0)
}

/// 设置参考截图尺寸（宽或高为 0 时清除，恢复 1:1 映射）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_image_size(
    handle: *mut BagbuddyHandle,
    width: u32,
    height: u32,
) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let size = if width > 0 && height > 0 {
            Some((width, height))
        } else {
            None
        };
        (&mut *handle).engine.set_image_size(size);
    }));
}

/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_cross_region(handle: *mut BagbuddyHandle, enabled: u8) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_cross_region(enabled != 0);
    }));
}

/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_mouse_active(handle: *mut BagbuddyHandle, enabled: u8) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_mouse_active(enabled != 0);
    }));
}

/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_overlay(handle: *mut BagbuddyHandle, enabled: u8) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_overlay(enabled != 0);
    }));
}

/// 按 `(dcol, drow)` 步进格子，返回状态码、目标索引与映射屏幕坐标。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_step(
    handle: *mut BagbuddyHandle,
    dcol: i32,
    drow: i32,
) -> BagbuddyStepResult {
    if handle.is_null() {
        return empty_step_result();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let eng = &mut (&mut *handle).engine;
        let outcome = eng.step(dcol as isize, drow as isize);
        let (sx, sy) = eng.current_screen_point().unwrap_or((0, 0));
        match outcome {
            StepOutcome::Moved {
                region_idx,
                cell_index,
                switched_region,
            } => BagbuddyStepResult {
                status: if switched_region {
                    BAGBUDDY_STEP_SWITCHED_REGION
                } else {
                    BAGBUDDY_STEP_MOVED
                },
                region_idx,
                cell_index,
                screen_x: sx,
                screen_y: sy,
            },
            StepOutcome::BlockedAtEdge => BagbuddyStepResult {
                status: BAGBUDDY_STEP_BLOCKED,
                region_idx: eng.current_region_index(),
                cell_index: eng.current_cell_index(),
                screen_x: sx,
                screen_y: sy,
            },
            StepOutcome::Empty => empty_step_result(),
        }
    }))
    .unwrap_or_else(|_| empty_step_result())
}

/// 将系统光标平滑移动到当前选中格子并返回目标屏幕坐标。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_move_to_current(handle: *mut BagbuddyHandle) -> BagbuddyPoint {
    if handle.is_null() {
        return invalid_point();
    }
    catch_unwind(AssertUnwindSafe(|| {
        point_from_opt((&mut *handle).engine.move_to_current())
    }))
    .unwrap_or_else(|_| invalid_point())
}

/// 查询当前选中格子的映射屏幕坐标（不移动系统光标）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_get_current_point(
    handle: *const BagbuddyHandle,
) -> BagbuddyPoint {
    if handle.is_null() {
        return invalid_point();
    }
    catch_unwind(AssertUnwindSafe(|| {
        point_from_opt((&*handle).engine.current_screen_point())
    }))
    .unwrap_or_else(|_| invalid_point())
}

/// 执行单次屏幕特征点匹配（命中返回 `>= 0` 的界面索引，未命中返回 `-1`）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_detect_layout(handle: *mut BagbuddyHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        match (&mut *handle).engine.detect_layout_once() {
            Some(idx) => idx as i32,
            None => -1,
        }
    }))
    .unwrap_or(-1)
}

/// 返回静态版本号 C 字符串（调用方切勿释放）。
#[no_mangle]
pub extern "C" fn bagbuddy_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}
