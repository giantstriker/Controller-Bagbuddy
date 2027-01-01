//! Windows 平台原生接口实现模块：提供 UAC 提权、平滑移鼠、屏幕取色、按键检测与剪贴板支持。

use crate::i18n::{tr, UiLang}; // 导入国际化翻译函数及界面语言枚举
use image::RgbImage; // 导入 RGB 图像缓冲类型
use std::ffi::OsStr; // 导入操作系统原生字符串切片类型
use std::os::windows::ffi::OsStrExt; // 导入 Windows UTF-16 宽字符编码扩展特征
use std::path::PathBuf; // 导入文件路径缓冲类型
use std::time::{Duration, Instant}; // 导入时间间隔与高精度计时点

use windows_sys::Win32::Foundation::{HANDLE, HWND, POINT}; // 导入 Win32 基础句柄与二维坐标结构
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC}; // 导入 GDI 设备上下文及像素采样函数
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod}; // 导入多媒体高分辨率定时器控制函数
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard}; // 导入 Win32 剪贴板访问函数
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, SetPriorityClass, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, // 导入进程句柄及优先级设置常量
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, // 导入按键状态查询与鼠标输入注入结构
};
use windows_sys::Win32::UI::Shell::{
    DragQueryFileW, IsUserAnAdmin, SetCurrentProcessExplicitAppUserModelID, ShellExecuteW, HDROP, // 导入拖放文件路径查询、管理员检测与 Shell 启动函数
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, MessageBoxW, SetCursorPos, MB_ICONERROR, MB_OK, SM_CXSCREEN, // 导入光标读写、屏幕尺寸与原生弹窗函数
    SM_CYSCREEN, SW_SHOWNORMAL, // 导入屏幕高度指标与常规显示标志
};

/// 平台标识常量：Windows 环境下恒为 true。
pub const IS_WINDOWS: bool = true; // 标识当前为 Windows 原生平台
const APP_USER_MODEL_ID: &str = "GundamSlave.BackpackGridTool"; // Windows 任务栏分组与图标识别用的 AppUserModelID
const CF_HDROP: u32 = 15; // Win32 剪贴板文件列表格式（CF_HDROP）常量值

/// 将 Rust UTF-8 字符串编码为以空字符结尾的 Windows UTF-16 宽字符缓冲区。
fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s) // 借用为操作系统原生字符串
        .encode_wide() // 编码为 UTF-16 代码单元迭代器
        .chain(std::iter::once(0)) // 在末尾追加 NUL 终止符 '\0'
        .collect() // 收集为连续的 Vec<u16>
}

/// 为当前进程注册显式 Windows AppUserModelID，确保任务栏图标与分组显示正确。
pub fn set_windows_app_id() {
    let wide = to_wide_null(APP_USER_MODEL_ID); // 将 AppID 转为 UTF-16 宽字符串
    unsafe { // 调用 Win32 FFI 接口设置进程 AppUserModelID
        let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr()); // 忽略返回值（非关键增强项）
    }
}

/// 弹出 Windows 原生错误提示对话框。
pub fn show_error_box(title: &str, msg: &str) {
    let wt = to_wide_null(title); // 将弹窗标题转换为 UTF-16 宽字符串
    let wm = to_wide_null(msg); // 将错误正文转换为 UTF-16 宽字符串
    unsafe { // 调用 Win32 MessageBoxW 阻塞显示错误弹窗
        MessageBoxW(
            std::ptr::null_mut() as HWND, // 不绑定父窗口，作为顶层消息框弹出
            wm.as_ptr(), // 传入消息正文宽字符指针
            wt.as_ptr(), // 传入标题栏宽字符指针
            MB_OK | MB_ICONERROR, // 显示“确定”按钮与红色错误图标
        );
    }
}

/// 确保进程在 Windows 上以管理员权限运行；若当前非管理员则通过 UAC `runas` 重新拉起并退出当前进程。
pub fn ensure_admin(lang: UiLang) {
    if std::env::var("BAGBUDDY_NO_ADMIN").is_ok() // 若环境变量显式跳过提权检测
        || std::env::args().any(|a| a == "--no-admin") // 或命令行参数传入了 --no-admin
    {
        return; // 直接返回，允许以普通权限继续运行
    }
    let is_admin = unsafe { IsUserAnAdmin() != 0 }; // 查询当前进程令牌是否具备管理员权限
    if is_admin { // 若当前已是管理员身份
        return; // 无需提权，直接继续执行
    }
    if let Ok(exe) = std::env::current_exe() { // 获取当前可执行文件的完整路径
        let exe_w = to_wide_null(&exe.to_string_lossy()); // 将程序路径转为宽字符串
        let verb_w = to_wide_null("runas"); // 指定 ShellExecute 动词为 "runas" 以触发 UAC 提权
        let params: String = std::env::args() // 收集除程序路径外的原始命令行参数
            .skip(1) // 跳过 argv[0]
            .map(|a| format!("\"{}\"", a.replace('"', "\\\""))) // 对每个参数加双引号并转义内部引号
            .collect::<Vec<_>>() // 收集为字符串向量
            .join(" "); // 用空格拼接成完整参数串
        let params_w = if params.is_empty() { // 若无附加参数则传空指针
            None // 标记无参数缓冲区
        } else {
            Some(to_wide_null(&params)) // 将参数串编码为宽字符串
        };
        let rc = unsafe { // 通过 ShellExecuteW 以管理员身份重新启动自身
            ShellExecuteW(
                std::ptr::null_mut(), // 无关联父窗口
                verb_w.as_ptr(), // 使用 "runas" 提权动词
                exe_w.as_ptr(), // 目标可执行文件路径
                params_w // 传递命令行参数宽字符指针（若无则为 null）
                    .as_ref() // 借用内部宽字符数组
                    .map(|v| v.as_ptr()) // 取出首元素指针
                    .unwrap_or(std::ptr::null()), // 无参数时传空指针
                std::ptr::null(), // 继承当前工作目录
                SW_SHOWNORMAL, // 以正常窗口状态启动
            )
        };
        if (rc as isize) <= 32 { // Win32 约定返回值 <= 32 表示启动失败或用户拒绝 UAC
            show_error_box(tr(lang, "admin_title"), tr(lang, "admin_msg")); // 弹出国际化错误提示告知需要管理员权限
        }
    }
    std::process::exit(0); // 退出原非提权进程（无论提权成功与否都不继续执行）
}

/// 根据移鼠模式开关动态提升或恢复当前进程的调度优先级，降低游戏高负载下的输入延迟。
pub fn set_process_priority(high: bool) {
    unsafe { // 调用 Win32 进程优先级 API
        let proc: HANDLE = GetCurrentProcess(); // 获取当前进程伪句柄
        let class = if high { // 根据参数选择高优先级或普通优先级
            HIGH_PRIORITY_CLASS // 开启移鼠时使用高优先级确保热键响应及时
        } else {
            NORMAL_PRIORITY_CLASS // 关闭移鼠时恢复默认普通优先级
        };
        let _ = SetPriorityClass(proc, class); // 应用优先级设置并忽略非致命错误
    }
}

/// 获取主显示器当前分辨率（宽, 高），最小保证为 (1, 1)。
pub fn screen_size() -> (i32, i32) {
    unsafe { // 调用 GetSystemMetrics 读取屏幕像素尺寸
        let w = GetSystemMetrics(SM_CXSCREEN).max(1); // 读取主屏水平像素数并防零
        let h = GetSystemMetrics(SM_CYSCREEN).max(1); // 读取主屏垂直像素数并防零
        (w, h) // 返回 (屏幕宽度, 屏幕高度)
    }
}

/// 获取当前系统鼠标光标在桌面坐标系中的位置。
pub fn get_cursor() -> Option<(i32, i32)> {
    let mut pt = POINT { x: 0, y: 0 }; // 初始化接收坐标的 Win32 POINT 结构
    let ok = unsafe { GetCursorPos(&mut pt) }; // 调用 Win32 API 读取光标位置
    if ok != 0 { // 非零返回值表示获取成功
        Some((pt.x, pt.y)) // 返回光标 (x, y) 像素坐标
    } else {
        None // 获取失败（如桌面锁定）时返回 None
    }
}

/// 通过 Win32 `SendInput` 注入一次相对鼠标位移事件，兼容需要原始相对移动信号的游戏引擎。
fn send_rel(dx: i32, dy: i32) {
    let inp = INPUT { // 构造 Win32 鼠标输入事件结构体
        r#type: INPUT_MOUSE, // 指定事件类型为鼠标输入
        Anonymous: INPUT_0 { // 填充联合体的鼠标输入分支
            mi: MOUSEINPUT { // 配置相对位移参数
                dx, // 水平相对位移量
                dy, // 垂直相对位移量
                mouseData: 0, // 无滚轮或侧键附加数据
                dwFlags: MOUSEEVENTF_MOVE, // 标志位：相对移动事件
                time: 0, // 由系统自动填充时间戳
                dwExtraInfo: 0, // 无附加驱动信息
            },
        },
    };
    unsafe { // 调用 SendInput 向系统输入队列注入 1 条鼠标事件
        SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32); // 传入事件数、指针及结构体字节大小
    }
}

/// 高精度短时等待：剩余时间大于 1.5ms 时让出线程睡眠，末尾采用自旋等待实现亚毫秒级精准定时。
fn precise_wait(dur: Duration) {
    let start = Instant::now(); // 记录等待开始的单调时间戳
    while start.elapsed() < dur { // 循环直至已耗时达到目标时长
        let rem = dur.saturating_sub(start.elapsed()); // 计算剩余等待时长（饱和减法防下溢）
        if rem > Duration::from_micros(1500) { // 若剩余时间充裕（大于 1.5 毫秒）
            std::thread::sleep(Duration::from_millis(1)); // 睡眠 1 毫秒以节省 CPU 占用
        } else {
            std::hint::spin_loop(); // 最后阶段提示 CPU 执行自旋等待以提高微秒级精度
        }
    }
}

/// 快速且平滑的相对鼠标滑移：通过多步 `SendInput` 插值逼近目标点，最后用 `SetCursorPos` 精确对齐（总耗时约 8~25ms）。
pub fn send_cursor(tx: i32, ty: i32) {
    let Some((x0, y0)) = get_cursor() else { // 先读取当前鼠标位置作为起点
        unsafe { // 若无法读取起点，则退化为直接绝对定位
            let _ = SetCursorPos(tx, ty); // 直接将光标设置到目标点
        }
        return; // 定位完成后返回
    };
    let dx_total = tx - x0; // 计算水平总位移量
    let dy_total = ty - y0; // 计算垂直总位移量
    let dist = dx_total.abs().max(dy_total.abs()); // 取切比雪夫距离作为移动跨度度量
    if dist <= 0 { // 若光标已在目标位置
        unsafe { // 仍调用一次 SetCursorPos 确认精准对齐
            let _ = SetCursorPos(tx, ty); // 确保位置一致
        }
        return; // 无需插值滑移，直接返回
    }

    let steps: i32 = if dist < 80 { // 按移动距离自适应选择插值步数
        8 // 短距离（<80px）使用 8 步
    } else if dist < 250 {
        14 // 中短距离（<250px）使用 14 步
    } else if dist < 500 {
        22 // 中长距离（<500px）使用 22 步
    } else {
        26 // 长距离（>=500px）使用 26 步
    };
    let delay = if steps <= 14 { // 按步数选择每步间隔时间，平衡平滑度与总响应速度
        Duration::from_micros(500) // 少步数每步等待 500 微秒
    } else if steps <= 22 {
        Duration::from_micros(600) // 中等步数每步等待 600 微秒
    } else {
        Duration::from_micros(700) // 多步数每步等待 700 微秒
    };

    unsafe { // 临时将 Windows 系统时钟分辨率提高到 1ms，确保睡眠调度精准
        timeBeginPeriod(1); // 开启 1ms 高精度计时周期
    }
    for i in 1..=steps { // 逐步插值计算每一帧的期望位置并发送相对位移
        let x1 = x0 as f64 + (dx_total as f64) * (i as f64) / (steps as f64); // 第 i 步的目标 X 坐标
        let y1 = y0 as f64 + (dy_total as f64) * (i as f64) / (steps as f64); // 第 i 步的目标 Y 坐标
        let (cx, cy) = get_cursor().unwrap_or((x1 as i32, y1 as i32)); // 实时读取当前位置以闭环补偿加速曲线误差
        send_rel((x1 - cx as f64) as i32, (y1 - cy as f64) as i32); // 注入当前位置到本步目标点的相对位移
        precise_wait(delay); // 等待单步间隔形成平滑轨迹
    }
    unsafe { // 滑移结束后恢复系统计时器精度并做最终亚像素误差兜底对齐
        timeEndPeriod(1); // 关闭 1ms 高精度计时周期
        let _ = SetCursorPos(tx, ty); // 最终精确落点到目标像素坐标
    }
}

/// 采集整个桌面屏幕指定坐标 `(sx, sy)` 处像素的 RGB 三通道颜色值。
pub fn sample_screen_rgb(sx: i32, sy: i32) -> Option<(u8, u8, u8)> {
    unsafe { // 调用 GDI GetDC/GetPixel 读取屏幕像素
        let hdc = GetDC(std::ptr::null_mut()); // 获取整个屏幕的设备上下文句柄
        if hdc.is_null() { // 若设备上下文获取失败
            return None; // 返回 None 表示采样失败
        }
        let color = GetPixel(hdc, sx, sy); // 读取目标坐标的 COLORREF（0x00BBGGRR）颜色值
        ReleaseDC(std::ptr::null_mut(), hdc); // 立即释放屏幕设备上下文避免句柄泄露
        if color == u32::MAX { // CLR_INVALID（0xFFFFFFFF）表示坐标越界或取色失败
            return None; // 返回 None
        }
        let r = (color & 0xFF) as u8; // 提取低 8 位红色分量 R
        let g = ((color >> 8) & 0xFF) as u8; // 提取中间 8 位绿色分量 G
        let b = ((color >> 16) & 0xFF) as u8; // 提取高 8 位蓝色分量 B
        Some((r, g, b)) // 返回标准 (R, G, B) 元组
    }
}

/// 检测指定 Windows 虚拟键码当前是否处于物理按下状态。
pub fn is_vk_down(vk: u16) -> bool {
    if vk == 0 { // 键码 0 代表未绑定或无效按键
        return false; // 直接视为未按下
    }
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 } // 检测返回值的最高位（0x8000）判断是否正被按下
}

/// 若剪贴板中存放的是从资源管理器复制的文件（CF_HDROP），提取其中第一个文件的完整路径。
fn clipboard_hdrop_first_path() -> Option<PathBuf> {
    unsafe { // 调用 Win32 剪贴板与 Shell 拖放查询 API
        if OpenClipboard(std::ptr::null_mut()) == 0 { // 尝试打开剪贴板，失败时返回 0
            return None; // 无法打开剪贴板则直接返回 None
        }
        let mut result = None; // 初始化提取结果为空
        let h = GetClipboardData(CF_HDROP); // 查询剪贴板中的文件列表句柄
        if !h.is_null() { // 若剪贴板确实包含文件复制数据
            let hdrop = h as HDROP; // 转换为 HDROP 拖放句柄类型
            let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0); // 传入 0xFFFFFFFF 查询文件总数
            if count > 0 { // 若至少存在一个文件
                let len = DragQueryFileW(hdrop, 0, std::ptr::null_mut(), 0); // 查询第 0 个文件路径的字符长度（不含 NUL）
                if len > 0 { // 若路径长度有效
                    let mut buf = vec![0u16; (len as usize) + 1]; // 分配足够容纳路径与结尾 NUL 的 UTF-16 缓冲
                    let written = DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), buf.len() as u32); // 将第 0 个文件路径写入缓冲区
                    if written > 0 { // 若成功写出字符
                        let s = String::from_utf16_lossy(&buf[..written as usize]); // 将宽字符串解码为 Rust String
                        result = Some(PathBuf::from(s)); // 构造路径对象保存为结果
                    }
                }
            }
        }
        CloseClipboard(); // 务必关闭剪贴板以免阻塞其他程序访问
        result // 返回提取到的首个文件路径（或 None）
    }
}

/// 从剪贴板获取图片：优先读取位图数据，若无位图则尝试打开剪贴板中复制的图片文件。
pub fn grab_clipboard_image() -> Result<Option<RgbImage>, String> {
    if let Ok(mut cb) = arboard::Clipboard::new() { // 尝试创建跨平台剪贴板访问实例
        if let Ok(img) = cb.get_image() { // 尝试直接读取剪贴板中的位图数据（如截图工具复制的图片）
            let w = img.width as u32; // 读取位图宽度
            let h = img.height as u32; // 读取位图高度
            if w > 0 && h > 0 { // 确保尺寸合法
                let rgba = img.bytes.into_owned(); // 获取 RGBA 像素字节所有权
                let mut rgb = Vec::with_capacity((w * h * 3) as usize); // 预分配 RGB 像素缓冲区
                for px in rgba.chunks_exact(4) { // 遍历每个 RGBA 像素四元组
                    rgb.push(px[0]); // 拷贝 R 通道
                    rgb.push(px[1]); // 拷贝 G 通道
                    rgb.push(px[2]); // 拷贝 B 通道
                }
                if let Some(buf) = RgbImage::from_raw(w, h, rgb) { // 组装 RgbImage 对象
                    return Ok(Some(buf)); // 成功返回剪贴板位图
                }
            }
        }
    }
    if let Some(path) = clipboard_hdrop_first_path() { // 若剪贴板无直接位图，则检查是否复制了图片文件
        let dyn_img = image::open(&path).map_err(|e| e.to_string())?; // 尝试用 image 库解码该文件
        return Ok(Some(dyn_img.to_rgb8())); // 转为 8 位 RGB 图像并返回
    }
    Ok(None) // 剪贴板中既无位图也无文件，返回 None
}

/// 将指定文本字符串复制到 Windows 系统剪贴板。
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?; // 打开剪贴板句柄
    cb.set_text(text.to_string()).map_err(|e| e.to_string()) // 写入文本并返回执行结果
}
