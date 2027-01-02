//! 屏幕辅助线覆盖层模块：在 Windows 上创建全屏透明、置顶、鼠标穿透的原生 GDI 覆盖窗口。

use crate::model::{round3, Layout};

/// 单个大区在屏幕覆盖层中的绘制几何快照。
#[derive(Debug, Clone)]
pub struct OverlayRegionDraw {
    pub active: bool,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub v_lines: Vec<i32>,
    pub h_lines: Vec<i32>,
    pub label: String,
}

/// 屏幕覆盖层一帧的完整绘制快照。
#[derive(Debug, Clone, Default)]
pub struct OverlaySnapshot {
    pub regions: Vec<OverlayRegionDraw>,
}

impl OverlaySnapshot {
    /// 根据当前界面布局、选中大区索引与参考截图尺寸构建屏幕坐标系下的绘制快照。
    pub fn from_layout(
        layout: &Layout,
        current_region_index: usize,
        image_size: Option<(u32, u32)>,
    ) -> Self {
        let (target_width, target_height) = layout.target_resolution();
        let mut regions = Vec::with_capacity(layout.regions.len());
        for (region_index, region) in layout.regions.iter().enumerate() {
            let (cols, rows, cell_width, cell_height) = region.cell_metrics();
            // Match compute_region's 3-decimal step rounding so screen coordinates stay identical.
            let step_x = round3(cell_width);
            let step_y = round3(cell_height);
            let (x1, y1) = layout.scale_to_screen(region.rx1, region.ry1, image_size);
            let (x2, y2) = layout.scale_to_screen(region.rx2, region.ry2, image_size);
            let mut v_lines = Vec::with_capacity(cols.saturating_sub(1));
            for col in 1..cols {
                let (screen_x, _) =
                    layout.scale_to_screen(region.rx1 + col as f64 * step_x, region.ry1, image_size);
                v_lines.push(screen_x.round() as i32);
            }
            let mut h_lines = Vec::with_capacity(rows.saturating_sub(1));
            for row in 1..rows {
                let (_, screen_y) =
                    layout.scale_to_screen(region.rx1, region.ry1 + row as f64 * step_y, image_size);
                h_lines.push(screen_y.round() as i32);
            }
            regions.push(OverlayRegionDraw {
                active: region_index == current_region_index,
                x1: x1.round() as i32,
                y1: y1.round() as i32,
                x2: x2.round() as i32,
                y2: y2.round() as i32,
                v_lines,
                h_lines,
                label: format!(
                    "{} / {}  {}x{}  {}×{}",
                    layout.name, region.name, cols, rows, target_width, target_height
                ),
            });
        }
        Self { regions }
    }
}

#[cfg(windows)]
mod win_impl {
    use super::OverlaySnapshot;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
        CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, InvalidateRect, LineTo,
        MoveToEx, SelectObject, SetBkMode, SetTextColor, TextOutW, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, FF_SWISS, FW_NORMAL, OUT_DEFAULT_PRECIS,
        PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, GetSystemMetrics, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage,
        RegisterClassExW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, TranslateMessage, GWLP_USERDATA, HWND_TOPMOST, LWA_COLORKEY, MSG, SM_CXSCREEN,
        SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
        SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    const WM_OVERLAY_SHOW: u32 = WM_APP + 1;
    const WM_OVERLAY_HIDE: u32 = WM_APP + 2;
    const WM_OVERLAY_REDRAW: u32 = WM_APP + 3;
    const WM_OVERLAY_PIN: u32 = WM_APP + 4;
    const TIMER_KEEP_TOP: usize = 1;

    fn to_wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn rgb(red: u8, green: u8, blue: u8) -> COLORREF {
        (red as u32) | ((green as u32) << 8) | ((blue as u32) << 16)
    }

    struct SharedState {
        snapshot: Mutex<OverlaySnapshot>,
        visible: AtomicBool,
    }

    /// Windows 屏幕辅助线覆盖层控制器，封装独立 Win32 消息循环线程与透明置顶窗口。
    pub struct ScreenOverlay {
        hwnd_raw: Arc<AtomicIsize>,
        state: Arc<SharedState>,
        thread: Option<JoinHandle<()>>,
    }

    impl ScreenOverlay {
        pub fn new() -> Self {
            let hwnd_raw = Arc::new(AtomicIsize::new(0));
            let state = Arc::new(SharedState {
                snapshot: Mutex::new(OverlaySnapshot::default()),
                visible: AtomicBool::new(false),
            });

            let hwnd_clone = Arc::clone(&hwnd_raw);
            let state_clone = Arc::clone(&state);

            let thread = thread::spawn(move || {
                run_overlay_loop(hwnd_clone, state_clone);
            });

            Self {
                hwnd_raw,
                state,
                thread: Some(thread),
            }
        }

        fn hwnd(&self) -> Option<HWND> {
            let raw = self.hwnd_raw.load(Ordering::Acquire);
            if raw == 0 {
                None
            } else {
                Some(raw as HWND)
            }
        }

        pub fn show(&self, snapshot: OverlaySnapshot) {
            if let Ok(mut guard) = self.state.snapshot.lock() {
                *guard = snapshot;
            }
            self.state.visible.store(true, Ordering::Release);
            if let Some(hwnd) = self.hwnd() {
                unsafe {
                    PostMessageW(hwnd, WM_OVERLAY_SHOW, 0, 0);
                }
            }
        }

        pub fn update(&self, snapshot: OverlaySnapshot) {
            if let Ok(mut guard) = self.state.snapshot.lock() {
                *guard = snapshot;
            }
            if self.state.visible.load(Ordering::Acquire) {
                if let Some(hwnd) = self.hwnd() {
                    unsafe {
                        PostMessageW(hwnd, WM_OVERLAY_REDRAW, 0, 0);
                    }
                }
            }
        }

        pub fn pin_top(&self) {
            if self.state.visible.load(Ordering::Acquire) {
                if let Some(hwnd) = self.hwnd() {
                    unsafe {
                        PostMessageW(hwnd, WM_OVERLAY_PIN, 0, 0);
                    }
                }
            }
        }

        pub fn hide(&self) {
            self.state.visible.store(false, Ordering::Release);
            if let Some(hwnd) = self.hwnd() {
                unsafe {
                    PostMessageW(hwnd, WM_OVERLAY_HIDE, 0, 0);
                }
            }
        }

        pub fn is_visible(&self) -> bool {
            self.state.visible.load(Ordering::Acquire)
        }
    }

    impl Default for ScreenOverlay {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for ScreenOverlay {
        fn drop(&mut self) {
            if let Some(hwnd) = self.hwnd() {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    fn pin_hwnd_top(hwnd: HWND) {
        unsafe {
            let screen_width = GetSystemMetrics(SM_CXSCREEN).max(1);
            let screen_height = GetSystemMetrics(SM_CYSCREEN).max(1);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                screen_width,
                screen_height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            // Second Z-order reinforcement resists borderless fullscreen windows reclaiming topmost.
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn run_overlay_loop(hwnd_out: Arc<AtomicIsize>, state: Arc<SharedState>) {
        unsafe {
            let instance_handle = GetModuleHandleW(std::ptr::null());
            let class_name = to_wide("BagbuddyOverlayClass");
            let window_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance_handle,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&window_class);

            let screen_width = GetSystemMetrics(SM_CXSCREEN).max(1);
            let screen_height = GetSystemMetrics(SM_CYSCREEN).max(1);
            // WS_EX_LAYERED + WS_EX_TRANSPARENT + LWA_COLORKEY yields a click-through,
            // non-focus-stealing topmost overlay where pure black RGB(0,0,0) is transparent.
            let ex_style = WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_TOPMOST;
            let title = to_wide("BagbuddyOverlay");
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                screen_width,
                screen_height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance_handle,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }

            let state_ptr = Arc::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            SetLayeredWindowAttributes(hwnd, rgb(0, 0, 0), 0, LWA_COLORKEY);
            hwnd_out.store(hwnd as isize, Ordering::Release);

            // Replay show() if the main thread requested visibility before HWND creation completed.
            let state_ref = &*state_ptr;
            if state_ref.visible.load(Ordering::Acquire) {
                PostMessageW(hwnd, WM_OVERLAY_SHOW, 0, 0);
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            hwnd_out.store(0, Ordering::Release);
            let _ = Arc::from_raw(state_ptr);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_ERASEBKGND => 1,
            WM_OVERLAY_SHOW => {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                pin_hwnd_top(hwnd);
                SetTimer(hwnd, TIMER_KEEP_TOP, 250, None);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_OVERLAY_HIDE => {
                KillTimer(hwnd, TIMER_KEEP_TOP);
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_OVERLAY_REDRAW => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_OVERLAY_PIN => {
                pin_hwnd_top(hwnd);
                0
            }
            WM_TIMER => {
                if wparam == TIMER_KEEP_TOP {
                    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedState;
                    if !state_ptr.is_null() && (*state_ptr).visible.load(Ordering::Acquire) {
                        pin_hwnd_top(hwnd);
                    }
                }
                0
            }
            WM_PAINT => {
                let mut paint_struct: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut paint_struct);
                let mut client_rect: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut client_rect);
                let width = (client_rect.right - client_rect.left).max(1);
                let height = (client_rect.bottom - client_rect.top).max(1);

                let mem_dc = CreateCompatibleDC(hdc);
                let mem_bmp = CreateCompatibleBitmap(hdc, width, height);
                let old_bmp = SelectObject(mem_dc, mem_bmp);

                // Fill with the transparent color key (RGB 0,0,0) so non-line areas stay click-through.
                let black_brush = CreateSolidBrush(rgb(0, 0, 0));
                FillRect(mem_dc, &client_rect, black_brush);
                DeleteObject(black_brush);

                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedState;
                if !state_ptr.is_null() {
                    if let Ok(snapshot) = (*state_ptr).snapshot.lock() {
                        let font_name = to_wide("Microsoft YaHei");
                        let font = CreateFontW(
                            -14,
                            0,
                            0,
                            0,
                            FW_NORMAL as i32,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET as u32,
                            OUT_DEFAULT_PRECIS as u32,
                            CLIP_DEFAULT_PRECIS as u32,
                            DEFAULT_QUALITY as u32,
                            (DEFAULT_PITCH | FF_SWISS) as u32,
                            font_name.as_ptr(),
                        );
                        let old_font = SelectObject(mem_dc, font);
                        SetBkMode(mem_dc, TRANSPARENT as i32);

                        for region in &snapshot.regions {
                            let color = if region.active {
                                rgb(0x00, 0xE6, 0x76)
                            } else {
                                rgb(0xFF, 0xFF, 0xFF)
                            };
                            let border_width = if region.active { 3 } else { 1 };
                            let pen_border = CreatePen(PS_SOLID, border_width, color);
                            let old_pen = SelectObject(mem_dc, pen_border);
                            MoveToEx(mem_dc, region.x1, region.y1, std::ptr::null_mut());
                            LineTo(mem_dc, region.x2, region.y1);
                            LineTo(mem_dc, region.x2, region.y2);
                            LineTo(mem_dc, region.x1, region.y2);
                            LineTo(mem_dc, region.x1, region.y1);
                            SelectObject(mem_dc, old_pen);
                            DeleteObject(pen_border);

                            let pen_grid = CreatePen(PS_SOLID, 1, color);
                            let previous_grid_pen = SelectObject(mem_dc, pen_grid);
                            for &line_x in &region.v_lines {
                                MoveToEx(mem_dc, line_x, region.y1, std::ptr::null_mut());
                                LineTo(mem_dc, line_x, region.y2);
                            }
                            for &line_y in &region.h_lines {
                                MoveToEx(mem_dc, region.x1, line_y, std::ptr::null_mut());
                                LineTo(mem_dc, region.x2, line_y);
                            }
                            SelectObject(mem_dc, previous_grid_pen);
                            DeleteObject(pen_grid);

                            SetTextColor(mem_dc, color);
                            let wide_label = to_wide(&region.label);
                            let char_len = wide_label.len().saturating_sub(1) as i32;
                            TextOutW(
                                mem_dc,
                                region.x1 + 6,
                                region.y1 + 6,
                                wide_label.as_ptr(),
                                char_len,
                            );
                        }

                        SelectObject(mem_dc, old_font);
                        DeleteObject(font);
                    }
                }

                BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old_bmp);
                DeleteObject(mem_bmp);
                DeleteDC(mem_dc);
                EndPaint(hwnd, &paint_struct);
                0
            }
            WM_CLOSE => {
                KillTimer(hwnd, TIMER_KEEP_TOP);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

#[cfg(not(windows))]
mod stub_impl {
    use super::OverlaySnapshot;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// 非 Windows 平台下的屏幕覆盖层占位实现。
    pub struct ScreenOverlay {
        visible: AtomicBool,
    }

    impl ScreenOverlay {
        pub fn new() -> Self {
            Self {
                visible: AtomicBool::new(false),
            }
        }
        pub fn show(&self, _snapshot: OverlaySnapshot) {
            self.visible.store(true, Ordering::Release);
        }
        pub fn update(&self, _snapshot: OverlaySnapshot) {}
        pub fn pin_top(&self) {}
        pub fn hide(&self) {
            self.visible.store(false, Ordering::Release);
        }
        pub fn is_visible(&self) -> bool {
            self.visible.load(Ordering::Acquire)
        }
    }

    impl Default for ScreenOverlay {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(windows)]
pub use win_impl::ScreenOverlay;
#[cfg(not(windows))]
pub use stub_impl::ScreenOverlay;
