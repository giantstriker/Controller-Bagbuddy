// 可嵌入 Rust SDK 模块（提供 BagbuddyEngine 与事件回调 trait）。
pub mod api;
// GUI 应用主状态机模块（仅在启用 gui 特性时编译）。
#[cfg(feature = "gui")]
pub mod app;
// 无头命令行与 JSON-RPC 标准输入输出桥接模块。
pub mod cli;
// 配置文件读写、迁移与多配置管理模块。
pub mod config;
// C ABI / FFI 导出模块（供 C/C++/C#/Python 等外部语言调用 DLL）。
pub mod ffi;
// 中英文双语国际化模块。
pub mod i18n;
// 键位名称归一化、虚拟键码映射与默认热键模块。
pub mod keys;
// 布局、大区、特征点、网格计算与跨区导航核心模型模块。
pub mod model;
// 屏幕置顶鼠标穿透辅助线覆盖层模块。
pub mod overlay;
// 跨平台系统调用抽象模块（Windows 实现与非 Windows 桩实现）。
pub mod platform;
// GUI 面板、画布与弹窗渲染模块（仅在启用 gui 特性时编译）。
#[cfg(feature = "gui")]
pub mod ui;
// 后台全局热键轮询与屏幕特征点识别工作线程模块。
pub mod workers;

// 在 crate 根路径重新导出最常用的 SDK 核心引擎与回调接口。
pub use api::{BagbuddyCallbacks, BagbuddyEngine};
// 在 crate 根路径重新导出界面语言枚举。
pub use i18n::UiLang;
// 在 crate 根路径重新导出核心数据结构与导航结果类型。
pub use model::{Direction, FeaturePoint, GridResult, Layout, ProfileConfig, Region, StepOutcome};
