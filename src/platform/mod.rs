//! 平台抽象分发模块：根据目标操作系统选择 Windows 原生实现或跨平台空实现。

#[cfg(windows)] // 在 Windows 平台下引入 Win32 底层实现子模块
mod win32; // 声明 Windows 平台子模块
#[cfg(windows)] // 在 Windows 平台下公开重导出全部 Win32 适配函数与常量
pub use win32::*; // 重导出 win32 模块内的所有公开项

#[cfg(not(windows))] // 在非 Windows 平台（如 Linux/macOS）下引入兼容桩子模块
mod stub; // 声明非 Windows 平台桩子模块
#[cfg(not(windows))] // 在非 Windows 平台下公开重导出兼容桩函数与常量
pub use stub::*; // 重导出 stub 模块内的所有公开项
