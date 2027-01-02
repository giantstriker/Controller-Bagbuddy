//! C ABI / FFI 导出模块：供 C/C++/C#/Python 等外部宿主通过共享库调用核心引擎。
//!
//! 所有导出函数均使用 `catch_unwind` 拦截 Rust panic，避免跨 FFI 边界未定义行为。

use crate::api::BagbuddyEngine;
use crate::config::runtime_app_dir;
use crate::model::StepOutcome;
use crate::trajectory::{MouseMotionConfig, MouseTrajectoryMode};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;

pub const BAGBUDDY_STEP_EMPTY: i32 = 0;
pub const BAGBUDDY_STEP_MOVED: i32 = 1;
pub const BAGBUDDY_STEP_SWITCHED_REGION: i32 = 2;
pub const BAGBUDDY_STEP_BLOCKED: i32 = 3;

pub const BAGBUDDY_TRAJECTORY_LINEAR_FAST: i32 = 0;
pub const BAGBUDDY_TRAJECTORY_HUMAN_FAST: i32 = 1;
pub const BAGBUDDY_TRAJECTORY_HUMAN_NATURAL: i32 = 2;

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

unsafe fn cstr_to_opt_str<'a>(c_str_ptr: *const c_char) -> Option<&'a str> {
    if c_str_ptr.is_null() {
        return None;
    }
    CStr::from_ptr(c_str_ptr).to_str().ok()
}

fn point_from_opt(screen_point: Option<(i32, i32)>) -> BagbuddyPoint {
    match screen_point {
        Some((screen_x, screen_y)) => BagbuddyPoint {
            valid: 1,
            x: screen_x,
            y: screen_y,
        },
        None => invalid_point(),
    }
}

/// 从指定配置目录创建引擎句柄（`app_dir_utf8` 为空时使用默认运行目录）。
///
/// # Safety
/// `app_dir_utf8` 必须为 NULL 或指向有效的以 NUL 结尾的 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create(app_dir_utf8: *const c_char) -> *mut BagbuddyHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let app_dir = match cstr_to_opt_str(app_dir_utf8) {
            Some(dir_text) if !dir_text.trim().is_empty() => PathBuf::from(dir_text),
            _ => runtime_app_dir(),
        };
        let handle = Box::new(BagbuddyHandle {
            engine: BagbuddyEngine::new(app_dir),
        });
        Box::into_raw(handle)
    }))
    .unwrap_or(ptr::null_mut())
}

/// 从 UTF-8 JSON 字符串创建内存态引擎句柄（失败返回 NULL）。
///
/// # Safety
/// `profile_json_utf8` 必须为 NULL 或指向有效的以 NUL 结尾的 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create_from_json(
    profile_json_utf8: *const c_char,
) -> *mut BagbuddyHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(profile_json) = cstr_to_opt_str(profile_json_utf8) else {
            return ptr::null_mut();
        };
        match BagbuddyEngine::from_json(profile_json) {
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
/// `handle` 须为 NULL 或有效可变句柄；`profile_name_utf8` 须为 NULL 或有效的 NUL 结尾 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_load_profile(
    handle: *mut BagbuddyHandle,
    profile_name_utf8: *const c_char,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(profile_name) = cstr_to_opt_str(profile_name_utf8) else {
            return 0;
        };
        let handle_ref = &mut *handle;
        if handle_ref.engine.load_profile(profile_name).is_ok() {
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
        let handle_ref = &*handle;
        if handle_ref.engine.save_profile().is_ok() {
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
        let handle_ref = &*handle;
        match handle_ref
            .engine
            .export_json()
            .ok()
            .and_then(|json_text| CString::new(json_text).ok())
        {
            Some(c_string) => c_string.into_raw(),
            None => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// 释放由 `bagbuddy_export_json` 返回的字符串内存（NULL 安全）。
///
/// # Safety
/// `utf8_string` 必须为 NULL 或由 `bagbuddy_export_json` 分配且尚未释放的指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_free_string(utf8_string: *mut c_char) {
    if utf8_string.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(CString::from_raw(utf8_string));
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
pub unsafe extern "C" fn bagbuddy_switch_layout(
    handle: *mut BagbuddyHandle,
    layout_index: usize,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.switch_layout(layout_index) {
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
pub unsafe extern "C" fn bagbuddy_select_region(
    handle: *mut BagbuddyHandle,
    region_index: usize,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.select_region(region_index) {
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
    image_width: u32,
    image_height: u32,
) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let image_size = if image_width > 0 && image_height > 0 {
            Some((image_width, image_height))
        } else {
            None
        };
        (&mut *handle).engine.set_image_size(image_size);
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

/// 设置鼠标移动轨迹模式（成功返回 1，句柄为空或模式码无效返回 0）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_trajectory_mode(
    handle: *mut BagbuddyHandle,
    trajectory_mode: i32,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(mode) = MouseTrajectoryMode::from_ffi_code(trajectory_mode) else {
            return 0;
        };
        (&mut *handle).engine.set_trajectory_mode(mode);
        1
    }))
    .unwrap_or(0)
}

/// 查询当前鼠标移动轨迹模式码（句柄为空时返回 -1）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_get_trajectory_mode(handle: *const BagbuddyHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        (&*handle).engine.mouse_motion_config().mode.to_ffi_code()
    }))
    .unwrap_or(-1)
}

/// 设置目标落点随机微散布半径（像素，自动裁剪至 `0..=32`，成功返回 1，空句柄返回 0）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_landing_jitter(
    handle: *mut BagbuddyHandle,
    jitter_radius_px: u8,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_landing_jitter_px(jitter_radius_px);
        1
    }))
    .unwrap_or(0)
}

/// 查询当前目标落点随机微散布半径（像素，句柄为空时返回 -1）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_get_landing_jitter(handle: *const BagbuddyHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        (&*handle).engine.mouse_motion_config().landing_jitter_px as i32
    }))
    .unwrap_or(-1)
}

/// 一次性设置鼠标轨迹模式、落点散布半径、时长缩放倍率与弧线强度（成功返回 1，空句柄或无效模式码返回 0）。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_motion_params(
    handle: *mut BagbuddyHandle,
    trajectory_mode: i32,
    jitter_radius_px: u8,
    duration_scale: f64,
    arc_intensity: f64,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(mode) = MouseTrajectoryMode::from_ffi_code(trajectory_mode) else {
            return 0;
        };
        (&mut *handle)
            .engine
            .set_mouse_motion_config(MouseMotionConfig {
                mode,
                landing_jitter_px: jitter_radius_px,
                duration_scale,
                arc_intensity,
            });
        1
    }))
    .unwrap_or(0)
}

/// 按 `(delta_col, delta_row)` 步进格子，返回状态码、目标索引与映射屏幕坐标。
///
/// # Safety
/// `handle` 必须为 NULL 或有效可变句柄指针。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_step(
    handle: *mut BagbuddyHandle,
    delta_col: i32,
    delta_row: i32,
) -> BagbuddyStepResult {
    if handle.is_null() {
        return empty_step_result();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let engine = &mut (&mut *handle).engine;
        let outcome = engine.step(delta_col as isize, delta_row as isize);
        let (screen_x, screen_y) = engine.current_screen_point().unwrap_or((0, 0));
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
                screen_x,
                screen_y,
            },
            StepOutcome::BlockedAtEdge => BagbuddyStepResult {
                status: BAGBUDDY_STEP_BLOCKED,
                region_idx: engine.current_region_index(),
                cell_index: engine.current_cell_index(),
                screen_x,
                screen_y,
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
            Some(layout_index) => layout_index as i32,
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
