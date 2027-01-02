// Hide the console window for release GUI builds on Windows; keep it for headless/debug builds.
#![cfg_attr(all(feature = "gui", not(debug_assertions)), windows_subsystem = "windows")]

use controller_bagbuddy::cli::{try_run_cli, CliAction};

#[cfg(feature = "gui")]
use controller_bagbuddy::app::BagbuddyApp;
#[cfg(feature = "gui")]
use controller_bagbuddy::config::runtime_app_dir;
#[cfg(feature = "gui")]
use controller_bagbuddy::i18n::load_ui_lang;
#[cfg(feature = "gui")]
use controller_bagbuddy::platform;

#[cfg(feature = "gui")]
const EMBEDDED_ICON_PNG: &[u8] = include_bytes!("../bagbuddy-icon-256.png");

#[cfg(feature = "gui")]
fn load_app_icon() -> Option<egui::IconData> {
    let icon_image = image::load_from_memory(EMBEDDED_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = icon_image.dimensions();
    Some(egui::IconData {
        rgba: icon_image.into_raw(),
        width,
        height,
    })
}

#[cfg(feature = "gui")]
fn configure_fonts(egui_ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk_primary".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk_primary".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk_primary".to_owned());
            break;
        }
    }

    // Add Segoe UI Symbol as fallback for directional arrows and indicator dots on Windows.
    if cfg!(windows) {
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
            fonts.font_data.insert(
                "win_symbols".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("win_symbols".to_owned());
        }
    }

    egui_ctx.set_fonts(fonts);
}

#[cfg(feature = "gui")]
fn run_gui() -> i32 {
    let app_dir = runtime_app_dir();
    let _ = std::env::set_current_dir(&app_dir);
    let ui_language = load_ui_lang(&app_dir);

    platform::set_windows_app_id();
    platform::ensure_admin(ui_language);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Controller Bagbuddy")
        .with_inner_size([1440.0, 920.0])
        .with_min_inner_size([1180.0, 820.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    match eframe::run_native(
        "Controller Bagbuddy",
        options,
        Box::new(move |creation_context| {
            creation_context.egui_ctx.set_visuals(egui::Visuals::light());
            configure_fonts(&creation_context.egui_ctx);
            Ok(Box::new(BagbuddyApp::new(app_dir, creation_context)))
        }),
    ) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("GUI error: {err}");
            1
        }
    }
}

#[cfg(not(feature = "gui"))]
fn run_gui() -> i32 {
    eprintln!(
        "Controller-Bagbuddy was built in headless SDK/CLI mode (without `--features demo-gui`).\n\
         Use `--json-rpc`, `--headless`, `--dump-json`, `--version`, or `--help`.\n\
         To build the interactive visual Demo GUI, compile with: cargo build --release --features demo-gui"
    );
    1
}

fn main() {
    let exit_code = match try_run_cli(std::env::args().skip(1)) {
        CliAction::Exit(code) => code,
        CliAction::RunGui => run_gui(),
    };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
