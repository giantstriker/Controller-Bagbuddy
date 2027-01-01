//! 屏幕辅助线覆盖层模块：在 Windows 上创建全屏透明、置顶、鼠标穿透的原生 GDI 覆盖窗口。

use crate::model::{compute_region, Layout}; // 导入网格计算函数与背包界面模型

/// 单个大区在屏幕覆盖层中的绘制几何快照。
#[derive(Debug, Clone)] // 派生调试打印与克隆能力
pub struct OverlayRegionDraw {
    pub active: bool, // 是否为当前选中大区（激活态用亮绿粗框，非激活态用白色细框）
    pub x1: i32, // 屏幕坐标系左边界像素 X
    pub y1: i32, // 屏幕坐标系上边界像素 Y
    pub x2: i32, // 屏幕坐标系右边界像素 X
    pub y2: i32, // 屏幕坐标系下边界像素 Y
    pub v_lines: Vec<i32>, // 内部垂直网格分隔线的屏幕 X 坐标列表
    pub h_lines: Vec<i32>, // 内部水平网格分隔线的屏幕 Y 坐标列表
    pub label: String, // 绘制在大区左上角的标题标签（界面名 / 大区名 / 行列 / 分辨率）
}

/// 屏幕覆盖层一帧的完整绘制数据快照。
#[derive(Debug, Clone, Default)] // 派生调试打印、克隆与默认空快照构造能力
pub struct OverlaySnapshot {
    pub regions: Vec<OverlayRegionDraw>, // 当前界面下全部待绘制的大区几何列表
}

impl OverlaySnapshot {
    /// 根据当前界面布局、选中大区索引与参考截图尺寸，构建屏幕坐标系下的绘制快照。
    pub fn from_layout(lay: &Layout, cur_region: usize, img_size: Option<(u32, u32)>) -> Self {
        let (tw, th) = lay.target_resolution(); // 获取该界面配置的目标运行屏幕分辨率
        let mut regions = Vec::with_capacity(lay.regions.len()); // 预分配与大区数量一致的绘制列表
        for (i, reg) in lay.regions.iter().enumerate() { // 遍历界面内的每一个大区
            let res = compute_region(reg); // 计算该大区的有效行列与单格步长
            let (x1, y1) = lay.scale_to_screen(reg.rx1, reg.ry1, img_size); // 将左上角映射为屏幕浮点坐标
            let (x2, y2) = lay.scale_to_screen(reg.rx2, reg.ry2, img_size); // 将右下角映射为屏幕浮点坐标
            let mut v_lines = Vec::with_capacity(res.cols.saturating_sub(1)); // 预分配垂直内部网格线数组
            for c in 1..res.cols { // 遍历第 1 列到第 cols-1 列的内部竖线
                let (xx, _) = lay.scale_to_screen(reg.rx1 + c as f64 * res.step_x, reg.ry1, img_size); // 将竖线 X 位置换算至屏幕坐标
                v_lines.push(xx.round() as i32); // 四舍五入为整数像素并保存
            }
            let mut h_lines = Vec::with_capacity(res.rows.saturating_sub(1)); // 预分配水平内部网格线数组
            for r in 1..res.rows { // 遍历第 1 行到第 rows-1 行的内部横线
                let (_, yy) = lay.scale_to_screen(reg.rx1, reg.ry1 + r as f64 * res.step_y, img_size); // 将横线 Y 位置换算至屏幕坐标
                h_lines.push(yy.round() as i32); // 四舍五入为整数像素并保存
            }
            regions.push(OverlayRegionDraw { // 组装当前大区的绘制描述项
                active: i == cur_region, // 标记是否为当前激活大区
                x1: x1.round() as i32, // 整数左边界
                y1: y1.round() as i32, // 整数上边界
                x2: x2.round() as i32, // 整数右边界
                y2: y2.round() as i32, // 整数下边界
                v_lines, // 竖网格线列表
                h_lines, // 横网格线列表
                label: format!("{} / {}  {}x{}  {}×{}", lay.name, reg.name, res.cols, res.rows, tw, th), // 格式化左上角悬浮标签
            });
        }
        Self { regions } // 返回包含全部大区的绘制快照
    }
}

#[cfg(windows)] // Windows 平台使用独立消息循环线程的原生 Win32 分层窗口实现
mod win_impl {
    use super::OverlaySnapshot; // 导入父模块的绘制快照结构
    use std::ffi::OsStr; // 导入系统字符串切片类型
    use std::os::windows::ffi::OsStrExt; // 导入 Windows UTF-16 编码特征
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering}; // 导入原子布尔、原子指针整数与内存序
    use std::sync::{Arc, Mutex}; // 导入跨线程共享引用与互斥锁
    use std::thread::{self, JoinHandle}; // 导入线程启动与句柄管理

    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM}; // 导入 Win32 窗口消息与基础类型
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, // 导入双缓冲 GDI 绘图、字体与画笔函数
        CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, InvalidateRect, LineTo, // 导入画刷、资源释放、重绘与直线绘制函数
        MoveToEx, SelectObject, SetBkMode, SetTextColor, TextOutW, CLIP_DEFAULT_PRECIS, // 导入文字绘制与剪裁精度常量
        DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, FF_SWISS, FW_NORMAL, OUT_DEFAULT_PRECIS, // 导入字体属性常量
        PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT, // 导入绘制结构、实线样式与拷贝光栅操作码
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW; // 导入获取当前模块实例句柄的 Win32 API
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, // 导入窗口创建、销毁、消息分发与客户区查询 API
        GetMessageW, GetSystemMetrics, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, // 导入消息循环、定时器与窗口用户数据 API
        RegisterClassExW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos, // 导入窗口类注册、透明色键与置顶定位 API
        ShowWindow, TranslateMessage, GWLP_USERDATA, HWND_TOPMOST, LWA_COLORKEY, MSG, SM_CXSCREEN, // 导入显隐控制、顶层句柄与屏幕宽度常量
        SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, // 导入窗口定位标志与隐藏显示模式
        SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER, // 导入系统消息及自定义消息基址
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, // 导入分层、不抢焦点、工具窗与置顶扩展样式
        WS_EX_TRANSPARENT, WS_POPUP, // 导入鼠标穿透扩展样式与无边框弹出窗口样式
    };

    const WM_OVERLAY_SHOW: u32 = WM_APP + 1; // 自定义窗口消息：显示覆盖层并启动置顶定时器
    const WM_OVERLAY_HIDE: u32 = WM_APP + 2; // 自定义窗口消息：隐藏覆盖层并停止定时器
    const WM_OVERLAY_REDRAW: u32 = WM_APP + 3; // 自定义窗口消息：触发覆盖层区域重绘
    const WM_OVERLAY_PIN: u32 = WM_APP + 4; // 自定义窗口消息：重新将覆盖层置顶
    const TIMER_KEEP_TOP: usize = 1; // 周期性维持覆盖层位于全屏/无边框游戏之上的定时器 ID

    /// 将 UTF-8 字符串编码为以 NUL 结尾的 UTF-16 宽字符缓冲区。
    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s) // 借用为系统字符串
            .encode_wide() // 转为 UTF-16 迭代器
            .chain(std::iter::once(0)) // 追加末尾空终止符
            .collect() // 收集为 Vec<u16>
    }

    /// 将 8 位 RGB 分量组装为 Win32 GDI 使用的 `COLORREF`（0x00BBGGRR）。
    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) // 按蓝高、绿中、红低位拼接
    }

    /// 主线程与覆盖层消息线程共享的状态数据。
    struct SharedState {
        snapshot: Mutex<OverlaySnapshot>, // 最新待绘制的网格快照（由互斥锁保护）
        visible: AtomicBool, // 覆盖层当前是否处于可见状态
    }

    /// Windows 屏幕辅助线覆盖层控制器，封装独立 Win32 UI 线程及其窗口句柄。
    pub struct ScreenOverlay {
        hwnd_raw: Arc<AtomicIsize>, // 原子存储的覆盖层窗口 HWND（0 表示尚未创建或已销毁）
        state: Arc<SharedState>, // 跨线程共享的绘制快照与显隐状态
        thread: Option<JoinHandle<()>>, // 运行 Win32 消息循环的后台线程句柄
    }

    impl ScreenOverlay {
        /// 创建并启动独立的覆盖层消息线程（初始处于隐藏状态）。
        pub fn new() -> Self {
            let hwnd_raw = Arc::new(AtomicIsize::new(0)); // 初始窗口句柄为 0（未就绪）
            let state = Arc::new(SharedState { // 构造共享状态容器
                snapshot: Mutex::new(OverlaySnapshot::default()), // 初始为空网格快照
                visible: AtomicBool::new(false), // 初始隐藏不显示
            });

            let hwnd_clone = Arc::clone(&hwnd_raw); // 克隆窗口句柄原子槽传入后台线程
            let state_clone = Arc::clone(&state); // 克隆共享状态引用传入后台线程

            let thread = thread::spawn(move || { // 启动专属 Win32 窗口消息循环线程
                run_overlay_loop(hwnd_clone, state_clone); // 创建分层窗口并阻塞处理 Windows 消息
            });

            Self { // 返回覆盖层控制器实例
                hwnd_raw, // 保存原子句柄引用
                state, // 保存共享状态引用
                thread: Some(thread), // 保存后台线程句柄供 Drop 时回收
            }
        }

        /// 读取已创建的有效窗口句柄（若尚未就绪则返回 None）。
        fn hwnd(&self) -> Option<HWND> {
            let raw = self.hwnd_raw.load(Ordering::Acquire); // 以 Acquire 内存序读取窗口句柄
            if raw == 0 { // 0 代表尚未创建完成或已关闭
                None // 返回空
            } else {
                Some(raw as HWND) // 还原为 Win32 HWND 句柄
            }
        }

        /// 更新快照并显示全屏辅助线覆盖层。
        pub fn show(&self, snap: OverlaySnapshot) {
            if let Ok(mut guard) = self.state.snapshot.lock() { // 加锁更新绘制快照
                *guard = snap; // 写入最新网格数据
            }
            self.state.visible.store(true, Ordering::Release); // 标记覆盖层为可见态
            if let Some(hwnd) = self.hwnd() { // 若窗口句柄已就绪
                unsafe { // 异步投递显示消息至覆盖层消息线程
                    PostMessageW(hwnd, WM_OVERLAY_SHOW, 0, 0); // 触发显示、置顶与重绘
                }
            }
        }

        /// 更新绘制快照；若覆盖层当前处于显示状态则立即触发重绘。
        pub fn update(&self, snap: OverlaySnapshot) {
            if let Ok(mut guard) = self.state.snapshot.lock() { // 加锁替换最新网格快照
                *guard = snap; // 保存新快照
            }
            if self.state.visible.load(Ordering::Acquire) { // 仅当覆盖层可见时请求刷新画面
                if let Some(hwnd) = self.hwnd() { // 确认窗口句柄有效
                    unsafe { // 投递重绘消息
                        PostMessageW(hwnd, WM_OVERLAY_REDRAW, 0, 0); // 标记窗口客户区失效触发 WM_PAINT
                    }
                }
            }
        }

        /// 主动将覆盖层重新置顶（用于切窗或游戏抢占 Z 序后迅速恢复覆盖）。
        pub fn pin_top(&self) {
            if self.state.visible.load(Ordering::Acquire) { // 仅在可见状态下执行置顶
                if let Some(hwnd) = self.hwnd() { // 确认窗口已创建
                    unsafe { // 投递置顶消息
                        PostMessageW(hwnd, WM_OVERLAY_PIN, 0, 0); // 调用 SetWindowPos 重新置顶
                    }
                }
            }
        }

        /// 隐藏屏幕辅助线覆盖层并暂停置顶定时器。
        pub fn hide(&self) {
            self.state.visible.store(false, Ordering::Release); // 标记覆盖层为不可见态
            if let Some(hwnd) = self.hwnd() { // 若窗口已创建
                unsafe { // 投递隐藏消息
                    PostMessageW(hwnd, WM_OVERLAY_HIDE, 0, 0); // 隐藏窗口并清理定时器
                }
            }
        }

        /// 查询覆盖层当前是否处于显示状态。
        pub fn is_visible(&self) -> bool {
            self.state.visible.load(Ordering::Acquire) // 原子读取可见标志
        }
    }

    impl Drop for ScreenOverlay { // 析构时安全关闭覆盖层窗口并回收后台消息线程
        fn drop(&mut self) {
            if let Some(hwnd) = self.hwnd() { // 若窗口句柄仍然有效
                unsafe { // 投递关闭消息让消息循环退出
                    PostMessageW(hwnd, WM_CLOSE, 0, 0); // 触发 DestroyWindow 与 PostQuitMessage
                }
            }
            if let Some(handle) = self.thread.take() { // 取出后台线程句柄
                let _ = handle.join(); // 阻塞等待消息循环线程安全退出
            }
        }
    }

    /// 将覆盖层窗口尺寸同步为主屏全屏并强制置顶，同时保持不抢占输入焦点。
    fn pin_hwnd_top(hwnd: HWND) {
        unsafe { // 调用 Win32 屏幕尺寸与窗口 Z 序设置接口
            let sw = GetSystemMetrics(SM_CXSCREEN).max(1); // 获取当前主屏宽度
            let sh = GetSystemMetrics(SM_CYSCREEN).max(1); // 获取当前主屏高度
            SetWindowPos( // 先同步位置与全屏大小并置于 HWND_TOPMOST 层
                hwnd, // 目标覆盖层窗口
                HWND_TOPMOST, // 置顶 Z 序标识
                0, // 左上角 X = 0
                0, // 左上角 Y = 0
                sw, // 窗口宽等于主屏宽
                sh, // 窗口高等于主屏高
                SWP_NOACTIVATE | SWP_SHOWWINDOW, // 显示但不激活窗口以免打断游戏焦点
            );
            SetWindowPos( // 二次强调置顶 Z 序以抵御部分全屏窗口竞争
                hwnd, // 目标覆盖层窗口
                HWND_TOPMOST, // 置顶 Z 序标识
                0, // 忽略位置
                0, // 忽略位置
                0, // 忽略尺寸
                0, // 忽略尺寸
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW, // 仅调整 Z 序并保持显示不激活
            );
        }
    }

    /// 后台线程入口：注册窗口类、创建全屏透明鼠标穿透窗口并运行 Win32 消息循环。
    fn run_overlay_loop(hwnd_out: Arc<AtomicIsize>, state: Arc<SharedState>) {
        unsafe { // 全程调用 Win32 窗口创建与消息循环 FFI
            let hinst = GetModuleHandleW(std::ptr::null()); // 获取当前可执行模块句柄
            let class_name = to_wide("BagbuddyOverlayClass"); // 编码窗口类名称为宽字符串
            let wc = WNDCLASSEXW { // 填充 Win32 扩展窗口类结构体
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, // 结构体字节大小
                style: 0, // 默认窗口类样式
                lpfnWndProc: Some(wnd_proc), // 绑定自定义窗口过程回调函数
                cbClsExtra: 0, // 无额外类字节
                cbWndExtra: 0, // 无额外窗口字节
                hInstance: hinst, // 所属模块句柄
                hIcon: std::ptr::null_mut(), // 无窗口图标
                hCursor: std::ptr::null_mut(), // 无自定义光标
                hbrBackground: std::ptr::null_mut(), // 不使用默认背景画刷（完全由 WM_PAINT 自绘）
                lpszMenuName: std::ptr::null(), // 无菜单
                lpszClassName: class_name.as_ptr(), // 窗口类名指针
                hIconSm: std::ptr::null_mut(), // 无小图标
            };
            RegisterClassExW(&wc); // 注册窗口类（重复注册由系统静默忽略）

            let sw = GetSystemMetrics(SM_CXSCREEN).max(1); // 获取主屏宽度
            let sh = GetSystemMetrics(SM_CYSCREEN).max(1); // 获取主屏高度
            let ex_style = WS_EX_LAYERED // 启用分层窗口以支持色键透明
                | WS_EX_TRANSPARENT // 启用鼠标点击完全穿透（不拦截游戏操作）
                | WS_EX_TOOLWINDOW // 作为工具窗口隐藏任务栏图标与 Alt+Tab 条目
                | WS_EX_NOACTIVATE // 禁止窗口获得键盘/激活焦点
                | WS_EX_TOPMOST; // 默认处于顶层置顶状态
            let title = to_wide("BagbuddyOverlay"); // 编码窗口标题
            let hwnd = CreateWindowExW( // 创建覆盖全屏的无边框弹出窗口
                ex_style, // 组合扩展样式
                class_name.as_ptr(), // 已注册的窗口类名
                title.as_ptr(), // 窗口标题
                WS_POPUP, // 无标题栏无边框的纯弹出样式
                0, // 左上角 X
                0, // 左上角 Y
                sw, // 窗口宽度
                sh, // 窗口高度
                std::ptr::null_mut(), // 无父窗口
                std::ptr::null_mut(), // 无菜单句柄
                hinst, // 当前模块句柄
                std::ptr::null(), // 无创建参数
            );
            if hwnd.is_null() { // 若窗口创建失败则直接退出线程
                return; // 安全结束消息线程
            }

            let state_ptr = Arc::into_raw(state); // 将 Arc<SharedState> 转为裸指针存入窗口用户数据区
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize); // 绑定共享状态指针到 HWND 供 wnd_proc 访问
            SetLayeredWindowAttributes(hwnd, rgb(0, 0, 0), 0, LWA_COLORKEY); // 将纯黑色 RGB(0,0,0) 设为完全透明色键
            hwnd_out.store(hwnd as isize, Ordering::Release); // 向外部发布已就绪的窗口句柄

            // 若在窗口创建完成前主线程已调用过 show()，此处立即补发显示消息
            let state_ref = &*state_ptr; // 安全解引用仍存活的共享状态指针
            if state_ref.visible.load(Ordering::Acquire) { // 检查是否已请求显示
                PostMessageW(hwnd, WM_OVERLAY_SHOW, 0, 0); // 补发显示指令
            }

            let mut msg: MSG = std::mem::zeroed(); // 初始化 Win32 消息结构为零值
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 { // 阻塞拉取线程消息队列直至收到 WM_QUIT
                TranslateMessage(&msg); // 转换虚拟键消息（标准消息循环步骤）
                DispatchMessageW(&msg); // 将消息分发给 wnd_proc 窗口过程
            }

            hwnd_out.store(0, Ordering::Release); // 退出前清零对外发布的窗口句柄
            let _ = Arc::from_raw(state_ptr); // 恢复 Arc 所有权并释放引用计数防止内存泄露
        }
    }

    /// 覆盖层窗口的 Win32 窗口过程回调：处理显隐、置顶定时器及双缓冲 GDI 辅助线绘制。
    unsafe extern "system" fn wnd_proc(
        hwnd: HWND, // 接收消息的窗口句柄
        msg: u32, // 消息标识符
        wparam: WPARAM, // 消息附加参数 WPARAM
        lparam: LPARAM, // 消息附加参数 LPARAM
    ) -> LRESULT {
        match msg { // 按消息类型分发处理逻辑
            WM_ERASEBKGND => 1, // 声明自行接管背景擦除以消除闪烁
            WM_OVERLAY_SHOW => { // 收到显示覆盖层指令
                ShowWindow(hwnd, SW_SHOWNOACTIVATE); // 以不抢焦点方式显示窗口
                pin_hwnd_top(hwnd); // 同步屏幕尺寸并置顶
                SetTimer(hwnd, TIMER_KEEP_TOP, 250, None); // 启动 250ms 定时器周期性维持置顶
                InvalidateRect(hwnd, std::ptr::null(), 0); // 触发整窗重绘
                0 // 返回 0 表示消息已处理
            }
            WM_OVERLAY_HIDE => { // 收到隐藏覆盖层指令
                KillTimer(hwnd, TIMER_KEEP_TOP); // 停止置顶定时器减少后台唤醒
                ShowWindow(hwnd, SW_HIDE); // 隐藏窗口
                0 // 返回 0 表示消息已处理
            }
            WM_OVERLAY_REDRAW => { // 收到数据更新重绘指令
                InvalidateRect(hwnd, std::ptr::null(), 0); // 标记整个客户区失效以触发 WM_PAINT
                0 // 返回 0 表示消息已处理
            }
            WM_OVERLAY_PIN => { // 收到强制置顶指令
                pin_hwnd_top(hwnd); // 重新置顶窗口
                0 // 返回 0 表示消息已处理
            }
            WM_TIMER => { // 收到定时器触发消息
                if wparam == TIMER_KEEP_TOP { // 确认是置顶维护定时器
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedState; // 取出绑定的共享状态指针
                    if !ptr.is_null() && (*ptr).visible.load(Ordering::Acquire) { // 确认状态有效且仍处于可见态
                        pin_hwnd_top(hwnd); // 再次刷新置顶 Z 序
                    }
                }
                0 // 返回 0 表示消息已处理
            }
            WM_PAINT => { // 收到系统重绘消息：使用内存双缓冲绘制全部大区边框、网格线与标签
                let mut ps: PAINTSTRUCT = std::mem::zeroed(); // 初始化绘制上下文结构
                let hdc = BeginPaint(hwnd, &mut ps); // 开始绘制并获取窗口设备上下文
                let mut rc: RECT = std::mem::zeroed(); // 初始化客户区矩形结构
                GetClientRect(hwnd, &mut rc); // 读取客户区宽高
                let w = (rc.right - rc.left).max(1); // 计算客户区宽度（至少 1px）
                let h = (rc.bottom - rc.top).max(1); // 计算客户区高度（至少 1px）

                let mem_dc = CreateCompatibleDC(hdc); // 创建离屏兼容内存设备上下文用于双缓冲防闪烁
                let mem_bmp = CreateCompatibleBitmap(hdc, w, h); // 创建与屏幕兼容的离屏位图
                let old_bmp = SelectObject(mem_dc, mem_bmp); // 将离屏位图选入内存 DC 并保存旧对象

                // 用透明色键（纯黑 RGB 0,0,0）清空整张画布，确保非线条区域完全透明穿透
                let black_brush = CreateSolidBrush(rgb(0, 0, 0)); // 创建纯黑实心画刷
                FillRect(mem_dc, &rc, black_brush); // 填充整个离屏矩形区域
                DeleteObject(black_brush); // 立即释放临时画刷对象

                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedState; // 获取共享状态裸指针
                if !ptr.is_null() { // 校验状态指针非空
                    if let Ok(snap) = (*ptr).snapshot.lock() { // 加锁读取当前最新绘制快照
                        let font_name = to_wide("Microsoft YaHei"); // 使用微软雅黑绘制清晰中文标签
                        let font = CreateFontW( // 创建 14px 无衬线常规字体
                            -14, // 字符高度（负值表示精确匹配字符逻辑高度）
                            0, // 宽度自适应
                            0, // 无旋转角度
                            0, // 无基线倾斜
                            FW_NORMAL as i32, // 常规字重
                            0, // 非斜体
                            0, // 无下划线
                            0, // 无删除线
                            DEFAULT_CHARSET as u32, // 默认字符集（支持中文）
                            OUT_DEFAULT_PRECIS as u32, // 默认输出精度
                            CLIP_DEFAULT_PRECIS as u32, // 默认剪裁精度
                            DEFAULT_QUALITY as u32, // 默认字体渲染质量
                            (DEFAULT_PITCH | FF_SWISS) as u32, // 默认字距与无衬线字体族
                            font_name.as_ptr(), // 字体名称宽字符指针
                        );
                        let old_font = SelectObject(mem_dc, font); // 选入自定义字体并保存旧字体
                        SetBkMode(mem_dc, TRANSPARENT as i32); // 设置文字背景为透明（防止文字底色不透）

                        for reg in &snap.regions { // 逐个绘制当前界面中的所有大区
                            let color = if reg.active { // 区分激活大区与普通大区的配色
                                rgb(0x00, 0xE6, 0x76) // 激活大区使用高对比度翠绿色 (#00E676)
                            } else {
                                rgb(0xFF, 0xFF, 0xFF) // 非激活大区使用纯白色 (#FFFFFF)
                            };
                            let border_w = if reg.active { 3 } else { 1 }; // 激活大区边框 3px 加粗，非激活 1px
                            let pen_border = CreatePen(PS_SOLID as i32, border_w, color); // 创建外边框实线画笔
                            let old_pen = SelectObject(mem_dc, pen_border); // 选入外框画笔
                            // 绘制空心矩形外边框（绝不填充内部以保持透明）
                            MoveToEx(mem_dc, reg.x1, reg.y1, std::ptr::null_mut()); // 移动画笔到左上角
                            LineTo(mem_dc, reg.x2, reg.y1); // 绘制上边框
                            LineTo(mem_dc, reg.x2, reg.y2); // 绘制右边框
                            LineTo(mem_dc, reg.x1, reg.y2); // 绘制下边框
                            LineTo(mem_dc, reg.x1, reg.y1); // 绘制左边框闭合矩形
                            SelectObject(mem_dc, old_pen); // 恢复原画笔
                            DeleteObject(pen_border); // 释放外边框画笔句柄

                            let pen_grid = CreatePen(PS_SOLID as i32, 1, color); // 创建 1px 细实线画笔绘制内部网格
                            let old_pen2 = SelectObject(mem_dc, pen_grid); // 选入网格画笔
                            for &xx in &reg.v_lines { // 绘制所有垂直网格分隔线
                                MoveToEx(mem_dc, xx, reg.y1, std::ptr::null_mut()); // 移至竖线顶部端点
                                LineTo(mem_dc, xx, reg.y2); // 连线至竖线底部端点
                            }
                            for &yy in &reg.h_lines { // 绘制所有水平网格分隔线
                                MoveToEx(mem_dc, reg.x1, yy, std::ptr::null_mut()); // 移至横线左侧端点
                                LineTo(mem_dc, reg.x2, yy); // 连线至横线右侧端点
                            }
                            SelectObject(mem_dc, old_pen2); // 恢复原画笔
                            DeleteObject(pen_grid); // 释放网格画笔句柄

                            SetTextColor(mem_dc, color); // 设置标签文字颜色与边框保持一致
                            let label_w = to_wide(&reg.label); // 将大区标签文本编码为 UTF-16 宽字符
                            // 去除末尾 NUL 终止符计算实际绘制字符数
                            let char_len = label_w.len().saturating_sub(1) as i32; // 计算有效宽字符数
                            TextOutW(mem_dc, reg.x1 + 6, reg.y1 + 6, label_w.as_ptr(), char_len); // 在大区左上角内偏 6px 处绘制标签
                        }

                        SelectObject(mem_dc, old_font); // 恢复原字体句柄
                        DeleteObject(font); // 释放自定义字体句柄
                    }
                }

                BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY); // 将离屏双缓冲位图一次性拷贝至窗口前台 DC
                SelectObject(mem_dc, old_bmp); // 还原内存 DC 默认位图
                DeleteObject(mem_bmp); // 释放离屏位图句柄
                DeleteDC(mem_dc); // 释放离屏内存 DC
                EndPaint(hwnd, &ps); // 结束本次窗口绘制流程
                0 // 返回 0 表示 WM_PAINT 已处理
            }
            WM_CLOSE => { // 收到关闭窗口请求
                KillTimer(hwnd, TIMER_KEEP_TOP); // 停止置顶定时器
                DestroyWindow(hwnd); // 销毁窗口并触发 WM_DESTROY
                0 // 返回 0 表示已处理
            }
            WM_DESTROY => { // 窗口销毁完成
                PostQuitMessage(0); // 向本线程消息队列投递退出消息以结束 GetMessageW 循环
                0 // 返回 0 表示已处理
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam), // 其余未处理消息交由 Windows 默认窗口过程处理
        }
    }
}

#[cfg(not(windows))] // 非 Windows 平台的覆盖层空实现（保留状态跟踪与一致的公开接口）
mod stub_impl {
    use super::OverlaySnapshot; // 导入绘制快照类型以保持方法签名一致
    use std::sync::atomic::{AtomicBool, Ordering}; // 导入原子布尔标志与内存序

    /// 非 Windows 平台下的屏幕覆盖层占位实现。
    pub struct ScreenOverlay {
        visible: AtomicBool, // 仅记录逻辑可见状态，不创建操作系统覆盖窗口
    }

    impl ScreenOverlay {
        /// 创建一个默认隐藏的覆盖层占位实例。
        pub fn new() -> Self {
            Self { // 初始化结构体
                visible: AtomicBool::new(false), // 初始不可见
            }
        }
        /// 逻辑上标记覆盖层为显示状态。
        pub fn show(&self, _snap: OverlaySnapshot) {
            self.visible.store(true, Ordering::Release); // 更新可见标志为 true
        }
        /// 更新绘制快照（非 Windows 平台为空操作）。
        pub fn update(&self, _snap: OverlaySnapshot) {} // 无需重绘
        /// 刷新置顶层级（非 Windows 平台为空操作）。
        pub fn pin_top(&self) {} // 无需置顶
        /// 逻辑上标记覆盖层为隐藏状态。
        pub fn hide(&self) {
            self.visible.store(false, Ordering::Release); // 更新可见标志为 false
        }
        /// 返回当前逻辑可见状态。
        pub fn is_visible(&self) -> bool {
            self.visible.load(Ordering::Acquire) // 原子读取可见标志
        }
    }
}

#[cfg(windows)] // Windows 平台导出原生 Win32 屏幕覆盖层实现
pub use win_impl::ScreenOverlay; // 重导出 Windows 版 ScreenOverlay
#[cfg(not(windows))] // 非 Windows 平台导出跨平台兼容桩实现
pub use stub_impl::ScreenOverlay; // 重导出非 Windows 版 ScreenOverlay
