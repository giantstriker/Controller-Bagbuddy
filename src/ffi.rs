// 导入无头核心引擎类型。
use crate::api::BagbuddyEngine;
// 导入默认运行目录解析函数。
use crate::config::runtime_app_dir;
// 导入步进结果枚举用于映射到 C 状态码。
use crate::model::StepOutcome;
// 导入 C 字符串转换与标准整型指针类型。
use std::ffi::{CStr, CString};
// 导入 C 字符类型别名。
use std::os::raw::c_char;
// 导入 panic 捕获工具以防止 Rust panic 跨越 FFI 边界。
use std::panic::{catch_unwind, AssertUnwindSafe};
// 导入路径构造类型。
use std::path::PathBuf;
// 导入空指针构造工具。
use std::ptr;

// 步进结果状态码：句柄无效或当前大区无格子。
pub const BAGBUDDY_STEP_EMPTY: i32 = 0;
// 步进结果状态码：在当前大区内成功移动到新格子。
pub const BAGBUDDY_STEP_MOVED: i32 = 1;
// 步进结果状态码：通过跨区链接成功切换到相邻大区。
pub const BAGBUDDY_STEP_SWITCHED_REGION: i32 = 2;
// 步进结果状态码：跨区模式下到达边缘且无对应方向链接而被阻挡。
pub const BAGBUDDY_STEP_BLOCKED: i32 = 3;

// 以 NUL 结尾的静态版本字符串常量（来自 Cargo.toml 的版本号）。
static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

// 对 C/C++/C#/Python 暴露的不透明引擎句柄封装结构。
pub struct BagbuddyHandle {
    // 内部持有的无头 BagbuddyEngine 实例。
    engine: BagbuddyEngine,
}

// C ABI 兼容的屏幕坐标点结构体。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BagbuddyPoint {
    // 是否有效（1 表示有效坐标，0 表示无效或句柄为空）。
    pub valid: u8,
    // 映射后的屏幕 X 坐标（像素）。
    pub x: i32,
    // 映射后的屏幕 Y 坐标（像素）。
    pub y: i32,
}

// C ABI 兼容的步进导航返回结构体。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BagbuddyStepResult {
    // 步进状态码（对应 BAGBUDDY_STEP_* 常量）。
    pub status: i32,
    // 步进后当前大区索引。
    pub region_idx: usize,
    // 步进后当前格子索引。
    pub cell_index: usize,
    // 步进后当前格子映射的屏幕 X 坐标（无效时为 0）。
    pub screen_x: i32,
    // 步进后当前格子映射的屏幕 Y 坐标（无效时为 0）。
    pub screen_y: i32,
}

// 构造表示无效坐标点的默认 BagbuddyPoint。
fn invalid_point() -> BagbuddyPoint {
    // 返回 valid=0 的零值坐标结构。
    BagbuddyPoint {
        valid: 0,
        x: 0,
        y: 0,
    }
}

// 构造表示空/失败状态的默认 BagbuddyStepResult。
fn empty_step_result() -> BagbuddyStepResult {
    // 返回状态码为 BAGBUDDY_STEP_EMPTY 的零值结构。
    BagbuddyStepResult {
        status: BAGBUDDY_STEP_EMPTY,
        region_idx: 0,
        cell_index: 0,
        screen_x: 0,
        screen_y: 0,
    }
}

// 安全地将可能为空的 C 字符串指针解码为 Rust UTF-8 字符串。
unsafe fn cstr_to_opt_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    // 空指针直接返回 None。
    if ptr.is_null() {
        return None;
    }
    // 尝试将 NUL 结尾字节串转换为有效 UTF-8 切片。
    CStr::from_ptr(ptr).to_str().ok()
}

// 将 Option<(i32, i32)> 转换为 C 兼容的 BagbuddyPoint。
fn point_from_opt(opt: Option<(i32, i32)>) -> BagbuddyPoint {
    // 有坐标时填充 valid=1，无坐标时返回无效点。
    match opt {
        Some((x, y)) => BagbuddyPoint { valid: 1, x, y },
        None => invalid_point(),
    }
}

// 从指定配置目录创建引擎句柄（app_dir 为 NULL 或空串时使用默认运行目录）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create(app_dir: *const c_char) -> *mut BagbuddyHandle {
    // 使用 catch_unwind 防止任何潜在 panic 越过 C ABI 边界。
    catch_unwind(AssertUnwindSafe(|| {
        // 解析目录参数；若为 NULL 或空白则回退到 runtime_app_dir()。
        let dir = match cstr_to_opt_str(app_dir) {
            Some(s) if !s.trim().is_empty() => PathBuf::from(s),
            _ => runtime_app_dir(),
        };
        // 创建引擎实例并装箱转为堆指针。
        let handle = Box::new(BagbuddyHandle {
            engine: BagbuddyEngine::new(dir),
        });
        // 移交所有权给调用方（后续须调用 bagbuddy_destroy 释放）。
        Box::into_raw(handle)
    }))
    // 若发生异常则返回空指针。
    .unwrap_or(ptr::null_mut())
}

// 直接从 JSON 字符串创建内存态引擎句柄（JSON 非法或空指针时返回 NULL）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_create_from_json(json: *const c_char) -> *mut BagbuddyHandle {
    // 捕获所有潜在 panic 并安全转为 NULL。
    catch_unwind(AssertUnwindSafe(|| {
        // 校验并解码输入的 UTF-8 JSON 字符串。
        let Some(text) = cstr_to_opt_str(json) else {
            return ptr::null_mut();
        };
        // 解析并构建无头引擎实例。
        match BagbuddyEngine::from_json(text) {
            Ok(engine) => Box::into_raw(Box::new(BagbuddyHandle { engine })),
            Err(_) => ptr::null_mut(),
        }
    }))
    // 异常时返回空指针。
    .unwrap_or(ptr::null_mut())
}

// 销毁引擎句柄并释放全部关联资源（传入 NULL 安全无操作）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_destroy(handle: *mut BagbuddyHandle) {
    // 忽略空指针释放请求。
    if handle.is_null() {
        return;
    }
    // 在 panic 防护下回收 Box 内存并触发 Drop 清理线程与覆盖层。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(Box::from_raw(handle));
    }));
}

// 加载指定名称的配置文件（成功返回 1，失败或空指针返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_load_profile(
    handle: *mut BagbuddyHandle,
    name: *const c_char,
) -> i32 {
    // 拦截空句柄，避免解引用未定义行为。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并执行配置加载。
    catch_unwind(AssertUnwindSafe(|| {
        // 校验并读取 UTF-8 配置名称。
        let Some(name_str) = cstr_to_opt_str(name) else {
            return 0;
        };
        // 获取可变引用并加载目标配置。
        let h = &mut *handle;
        if h.engine.load_profile(name_str).is_ok() {
            1
        } else {
            0
        }
    }))
    // 发生异常时返回 0。
    .unwrap_or(0)
}

// 保存当前激活配置到磁盘（成功返回 1，失败或空指针返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_save_profile(handle: *mut BagbuddyHandle) -> i32 {
    // 空句柄直接返回失败码 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并执行落盘保存。
    catch_unwind(AssertUnwindSafe(|| {
        let h = &*handle;
        if h.engine.save_profile().is_ok() {
            1
        } else {
            0
        }
    }))
    // 发生异常时返回 0。
    .unwrap_or(0)
}

// 导出当前配置为 NUL 结尾的堆分配 JSON 字符串（调用方须用 bagbuddy_free_string 释放）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_export_json(handle: *const BagbuddyHandle) -> *mut c_char {
    // 空句柄直接返回 NULL。
    if handle.is_null() {
        return ptr::null_mut();
    }
    // 捕获潜在 panic 并序列化 JSON。
    catch_unwind(AssertUnwindSafe(|| {
        let h = &*handle;
        // 导出 JSON 文本并转换为不含内部 NUL 的 CString。
        match h.engine.export_json().ok().and_then(|s| CString::new(s).ok()) {
            Some(cstr) => cstr.into_raw(),
            None => ptr::null_mut(),
        }
    }))
    // 异常时返回 NULL。
    .unwrap_or(ptr::null_mut())
}

// 释放由 bagbuddy_export_json 返回的堆分配 C 字符串（传入 NULL 安全无操作）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_free_string(ptr: *mut c_char) {
    // 空指针直接返回。
    if ptr.is_null() {
        return;
    }
    // 在 panic 防护下回收 CString 内存。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(CString::from_raw(ptr));
    }));
}

// 查询当前配置包含的背包界面总数（句柄为空时返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_layout_count(handle: *const BagbuddyHandle) -> usize {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并返回 layouts 长度。
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.layouts().len())).unwrap_or(0)
}

// 查询当前选中的背包界面索引（句柄为空时返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_current_layout(handle: *const BagbuddyHandle) -> usize {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并返回当前界面索引。
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.current_layout_index())).unwrap_or(0)
}

// 切换到指定索引的背包界面（成功返回 1，越界或空句柄返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_switch_layout(handle: *mut BagbuddyHandle, idx: usize) -> i32 {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并执行界面切换。
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.switch_layout(idx) {
            1
        } else {
            0
        }
    }))
    // 异常返回 0。
    .unwrap_or(0)
}

// 查询当前背包界面下的大区总数（句柄为空时返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_region_count(handle: *const BagbuddyHandle) -> usize {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并返回当前界面的大区数量。
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.regions().len())).unwrap_or(0)
}

// 查询当前选中的大区索引（句柄为空时返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_current_region(handle: *const BagbuddyHandle) -> usize {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并返回当前大区索引。
    catch_unwind(AssertUnwindSafe(|| (&*handle).engine.current_region_index())).unwrap_or(0)
}

// 选中当前界面下的指定大区（成功返回 1，越界或空句柄返回 0）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_select_region(handle: *mut BagbuddyHandle, idx: usize) -> i32 {
    // 空句柄返回 0。
    if handle.is_null() {
        return 0;
    }
    // 捕获潜在 panic 并执行大区切换。
    catch_unwind(AssertUnwindSafe(|| {
        if (&mut *handle).engine.select_region(idx) {
            1
        } else {
            0
        }
    }))
    // 异常返回 0。
    .unwrap_or(0)
}

// 设置参考截图尺寸（width 或 height 为 0 时清除截图尺寸，恢复 1:1 映射）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_image_size(
    handle: *mut BagbuddyHandle,
    width: u32,
    height: u32,
) {
    // 空句柄安全无操作。
    if handle.is_null() {
        return;
    }
    // 捕获潜在 panic 并更新图像尺寸。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let size = if width > 0 && height > 0 {
            Some((width, height))
        } else {
            None
        };
        (&mut *handle).engine.set_image_size(size);
    }));
}

// 设置跨区域移动开关（enabled 非 0 表示开启，0 表示关闭）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_cross_region(handle: *mut BagbuddyHandle, enabled: u8) {
    // 空句柄安全无操作。
    if handle.is_null() {
        return;
    }
    // 捕获潜在 panic 并更新跨区标志。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_cross_region(enabled != 0);
    }));
}

// 设置移鼠激活状态（enabled 非 0 表示开启，0 表示关闭）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_mouse_active(handle: *mut BagbuddyHandle, enabled: u8) {
    // 空句柄安全无操作。
    if handle.is_null() {
        return;
    }
    // 捕获潜在 panic 并更新移鼠开关。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_mouse_active(enabled != 0);
    }));
}

// 设置屏幕辅助线开关（enabled 非 0 表示显示，0 表示隐藏）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_set_overlay(handle: *mut BagbuddyHandle, enabled: u8) {
    // 空句柄安全无操作。
    if handle.is_null() {
        return;
    }
    // 捕获潜在 panic 并切换覆盖层可见性。
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (&mut *handle).engine.set_overlay(enabled != 0);
    }));
}

// 按列/行偏移步进一个或多个格子，返回状态码、新索引与映射屏幕坐标。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_step(
    handle: *mut BagbuddyHandle,
    dcol: i32,
    drow: i32,
) -> BagbuddyStepResult {
    // 空句柄返回空步进结果。
    if handle.is_null() {
        return empty_step_result();
    }
    // 捕获潜在 panic 并执行导航步进。
    catch_unwind(AssertUnwindSafe(|| {
        let eng = &mut (&mut *handle).engine;
        // 执行核心步进计算。
        let outcome = eng.step(dcol as isize, drow as isize);
        // 读取步进后的当前屏幕坐标。
        let (sx, sy) = eng.current_screen_point().unwrap_or((0, 0));
        // 将 Rust 枚举映射为 C 兼容结果结构体。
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
    // 发生异常时返回空步进结果。
    .unwrap_or_else(|_| empty_step_result())
}

// 显式将系统光标移动到当前选中格子并返回目标屏幕坐标。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_move_to_current(handle: *mut BagbuddyHandle) -> BagbuddyPoint {
    // 空句柄返回无效点。
    if handle.is_null() {
        return invalid_point();
    }
    // 捕获潜在 panic 并执行光标移动。
    catch_unwind(AssertUnwindSafe(|| {
        point_from_opt((&mut *handle).engine.move_to_current())
    }))
    // 异常返回无效点。
    .unwrap_or_else(|_| invalid_point())
}

// 查询当前选中格子的映射屏幕坐标（不移动真实鼠标光标）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_get_current_point(
    handle: *const BagbuddyHandle,
) -> BagbuddyPoint {
    // 空句柄返回无效点。
    if handle.is_null() {
        return invalid_point();
    }
    // 捕获潜在 panic 并计算屏幕坐标。
    catch_unwind(AssertUnwindSafe(|| {
        point_from_opt((&*handle).engine.current_screen_point())
    }))
    // 异常返回无效点。
    .unwrap_or_else(|_| invalid_point())
}

// 执行一次屏幕特征点颜色匹配（命中返回 >=0 的界面索引，未命中或空句柄返回 -1）。
#[no_mangle]
pub unsafe extern "C" fn bagbuddy_detect_layout(handle: *mut BagbuddyHandle) -> i32 {
    // 空句柄返回 -1。
    if handle.is_null() {
        return -1;
    }
    // 捕获潜在 panic 并执行单次特征点检测。
    catch_unwind(AssertUnwindSafe(|| {
        match (&mut *handle).engine.detect_layout_once() {
            Some(idx) => idx as i32,
            None => -1,
        }
    }))
    // 异常返回 -1。
    .unwrap_or(-1)
}

// 返回指向静态 NUL 结尾版本号字符串的只读指针（调用方切勿释放）。
#[no_mangle]
pub extern "C" fn bagbuddy_version() -> *const c_char {
    // 直接返回静态版本常量字节切片的首地址。
    VERSION_CSTR.as_ptr() as *const c_char
}
