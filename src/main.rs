// 在启用 GUI 特性且为发布构建时，在 Windows 下隐藏控制台黑框（无头构建保留控制台子系统）。
#![cfg_attr(all(feature = "gui", not(debug_assertions)), windows_subsystem = "windows")]

// 导入无头命令行与 JSON-RPC 分发入口。
use controller_bagbuddy::cli::{try_run_cli, CliAction};

// 仅在启用 gui 特性时导入桌面界面所需依赖。
#[cfg(feature = "gui")]
use controller_bagbuddy::app::BagbuddyApp;
// 仅在启用 gui 特性时导入运行目录解析函数。
#[cfg(feature = "gui")]
use controller_bagbuddy::config::runtime_app_dir;
// 仅在启用 gui 特性时导入语言配置读取函数。
#[cfg(feature = "gui")]
use controller_bagbuddy::i18n::load_ui_lang;
// 仅在启用 gui 特性时导入平台相关初始化接口。
#[cfg(feature = "gui")]
use controller_bagbuddy::platform;

// 仅在启用 gui 特性时将 256x256 PNG 应用图标静态嵌入到二进制中。
#[cfg(feature = "gui")]
const EMBEDDED_ICON_PNG: &[u8] = include_bytes!("../bagbuddy-icon-256.png");

// 仅在启用 gui 特性时解码内嵌 PNG 图标为 egui 窗口图标数据。
#[cfg(feature = "gui")]
fn load_app_icon() -> Option<egui::IconData> {
    // 从内存字节解码 PNG 并转换为 RGBA8 像素缓冲。
    let img = image::load_from_memory(EMBEDDED_ICON_PNG).ok()?.to_rgba8();
    // 读取解码后图像的宽与高（像素）。
    let (width, height) = img.dimensions();
    // 构造并返回 egui 图标结构。
    Some(egui::IconData {
        // 提取连续 RGBA 字节数组。
        rgba: img.into_raw(),
        // 写入图像宽度。
        width,
        // 写入图像高度。
        height,
    })
}

// 仅在启用 gui 特性时为 egui 配置系统 CJK 中文字体与符号回退字体。
#[cfg(feature = "gui")]
fn configure_fonts(ctx: &egui::Context) {
    // 从 egui 默认字体定义开始构建。
    let mut fonts = egui::FontDefinitions::default();

    // 按操作系统列出常见中文字体候选路径。
    let candidates: &[&str] = if cfg!(windows) {
        // Windows 常见中文字体：微软雅黑、黑体、宋体。
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
        ]
    } else if cfg!(target_os = "macos") {
        // macOS 常见中文字体：苹方、华文黑体。
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        // Linux 常见中文字体：思源黑体、文泉驿、DroidSansFallback。
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        ]
    };

    // 依次尝试读取第一个存在的系统 CJK 字体文件。
    for path in candidates {
        // 若成功读出字体字节，则注册为主字体并停止搜索。
        if let Ok(bytes) = std::fs::read(path) {
            // 将字体字节以共享引用形式写入字体表。
            fonts.font_data.insert(
                "cjk_primary".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            // 将中文字体插入比例字体族首位以优先渲染中文。
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk_primary".to_owned());
            // 将中文字体追加到等宽字体族作为中文回退。
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk_primary".to_owned());
            // 已找到可用中文字体，跳出循环。
            break;
        }
    }

    // 在 Windows 下补充 Segoe UI Symbol 字体，用于清晰显示方向箭头与圆点符号。
    if cfg!(windows) {
        // 若系统存在 seguisym.ttf，则注册为比例字体回退项。
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
            // 将符号字体写入字体数据映射表。
            fonts.font_data.insert(
                "win_symbols".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            // 将符号字体追加至比例字体族末尾。
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("win_symbols".to_owned());
        }
    }

    // 将最终字体配置提交到 egui 上下文。
    ctx.set_fonts(fonts);
}

// 仅在启用 gui 特性时启动完整的桌面图形界面。
#[cfg(feature = "gui")]
fn run_gui() -> i32 {
    // 解析程序运行目录（开发期支持仓库目录，发布期使用可执行文件目录）。
    let app_dir = runtime_app_dir();
    // 尝试将当前工作目录切换至运行目录以保持相对路径一致。
    let _ = std::env::set_current_dir(&app_dir);
    // 读取持久化的界面语言（中文或英文）。
    let lang = load_ui_lang(&app_dir);

    // 设置 Windows 任务栏显式 AppUserModelID 以便正确显示图标与分组。
    platform::set_windows_app_id();
    // 确保桌面 GUI 进程在 Windows 下以管理员权限运行（可通过 --no-admin 跳过）。
    platform::ensure_admin(lang);

    // 构建主窗口视口参数（标题、初始尺寸与最小尺寸）。
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Controller Bagbuddy")
        .with_inner_size([1440.0, 920.0])
        .with_min_inner_size([1180.0, 820.0]);
    // 若成功解码内嵌 PNG 图标，则附加到窗口视口。
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    // 组装 eframe 原生窗口运行选项。
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // 启动 eframe 主事件循环并创建 BagbuddyApp 实例。
    match eframe::run_native(
        "Controller Bagbuddy",
        options,
        Box::new(move |cc| {
            // 默认使用浅色主题视觉样式。
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            // 加载系统中文字体与符号字体。
            configure_fonts(&cc.egui_ctx);
            // 创建并返回桌面应用状态对象。
            Ok(Box::new(BagbuddyApp::new(app_dir, cc)))
        }),
    ) {
        // 正常退出返回状态码 0。
        Ok(()) => 0,
        // 窗口系统初始化失败时向标准错误输出并返回非零退出码。
        Err(e) => {
            eprintln!("GUI error: {e}");
            1
        }
    }
}

// 未启用 gui 特性时提供清晰提示，引导使用无头 CLI 或 JSON-RPC 模式。
#[cfg(not(feature = "gui"))]
fn run_gui() -> i32 {
    // 提示调用方当前为无 GUI 构建，并列出可用的无头命令行参数。
    eprintln!(
        "Controller-Bagbuddy was built without the `gui` feature. Use --json-rpc, --dump-json, --headless, or --version."
    );
    // 返回退出码 1 表示未指定无头子命令。
    1
}

// 程序主入口：优先分发 CLI/JSON-RPC 参数，未命中时再进入桌面 GUI。
fn main() {
    // 将命令行参数（跳过可执行文件名本身）交给 CLI 分发器解析。
    let exit_code = match try_run_cli(std::env::args().skip(1)) {
        // 命中无头 CLI/JSON-RPC/版本/帮助指令时直接取其退出码。
        CliAction::Exit(code) => code,
        // 未命中 CLI 指令时启动桌面 GUI（或无 GUI 提示）。
        CliAction::RunGui => run_gui(),
    };
    // 若退出码非 0，则以对应错误码结束进程。
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
