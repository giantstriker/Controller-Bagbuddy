//! 无头命令行与行分隔 JSON-RPC 桥接模块。

use crate::api::BagbuddyEngine;
use crate::config::runtime_app_dir;
use crate::model::StepOutcome;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// CLI 参数分发结果：直接以退出码结束，或继续启动桌面 GUI。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    Exit(i32),
    RunGui,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliMode {
    None,
    Version,
    Help,
    DumpJson,
    JsonRpc,
    Headless,
}

// Release GUI binaries use the Windows GUI subsystem; attach to the parent console
// only when stdout is not already redirected/piped so interactive CLI output is visible.
#[cfg(windows)]
fn attach_parent_console_if_needed() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n_std_handle: i32) -> isize;
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    unsafe {
        let out_handle = GetStdHandle(-11);
        if out_handle == 0 || out_handle == -1 {
            let _ = AttachConsole(u32::MAX);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

fn point_json(pt: Option<(i32, i32)>) -> Value {
    match pt {
        Some((x, y)) => json!({ "valid": true, "x": x, "y": y }),
        None => json!({ "valid": false, "x": 0, "y": 0 }),
    }
}

fn attach_id(mut resp: Value, req_id: Option<&Value>) -> Value {
    if let (Some(id), Some(obj)) = (req_id, resp.as_object_mut()) {
        obj.insert("id".to_string(), id.clone());
    }
    resp
}

/// 处理单行 JSON-RPC 请求并返回 `(单行 JSON 响应, 是否退出)`。
pub fn handle_rpc_line(engine: &mut BagbuddyEngine, line: &str) -> (String, bool) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        let err = json!({ "ok": false, "error": "empty request" });
        return (err.to_string(), false);
    }

    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({ "ok": false, "error": format!("invalid json: {e}") });
            return (err.to_string(), false);
        }
    };

    let req_id = req.get("id");
    let Some(cmd) = req.get("cmd").and_then(|v| v.as_str()) else {
        let err = attach_id(json!({ "ok": false, "error": "missing `cmd` string field" }), req_id);
        return (err.to_string(), false);
    };

    let (resp, should_quit) = match cmd {
        "status" => (
            json!({
                "ok": true,
                "cmd": "status",
                "version": env!("CARGO_PKG_VERSION"),
                "active_config": engine.active_config(),
                "layout_idx": engine.current_layout_index(),
                "layout_name": engine.current_layout().name,
                "layout_count": engine.layouts().len(),
                "region_idx": engine.current_region_index(),
                "region_name": engine.current_region().name,
                "region_count": engine.regions().len(),
                "cell_index": engine.current_cell_index(),
                "point": point_json(engine.current_screen_point()),
                "cross_region": engine.is_cross_region(),
                "mouse_on": engine.is_mouse_active(),
                "overlay_on": engine.is_overlay_active(),
                "global_lock": engine.is_global_lock(),
                "lang": engine.ui_lang().as_str(),
            }),
            false,
        ),
        "load_profile" => match req.get("name").and_then(|v| v.as_str()) {
            Some(name) => match engine.load_profile(name) {
                Ok(()) => (
                    json!({
                        "ok": true,
                        "cmd": "load_profile",
                        "name": engine.active_config(),
                    }),
                    false,
                ),
                Err(e) => (
                    json!({ "ok": false, "cmd": "load_profile", "error": e }),
                    false,
                ),
            },
            None => (
                json!({ "ok": false, "cmd": "load_profile", "error": "missing `name` string field" }),
                false,
            ),
        },
        "save_profile" => match engine.save_profile() {
            Ok(()) => (
                json!({
                    "ok": true,
                    "cmd": "save_profile",
                    "name": engine.active_config(),
                }),
                false,
            ),
            Err(e) => (
                json!({ "ok": false, "cmd": "save_profile", "error": e }),
                false,
            ),
        },
        "list_profiles" => (
            json!({
                "ok": true,
                "cmd": "list_profiles",
                "profiles": engine.list_profiles(),
            }),
            false,
        ),
        "switch_layout" => match req.get("idx").and_then(|v| v.as_u64()) {
            Some(idx) => {
                let idx = idx as usize;
                if engine.switch_layout(idx) {
                    (
                        json!({
                            "ok": true,
                            "cmd": "switch_layout",
                            "layout_idx": engine.current_layout_index(),
                            "layout_name": engine.current_layout().name,
                        }),
                        false,
                    )
                } else {
                    (
                        json!({ "ok": false, "cmd": "switch_layout", "error": "layout index out of range" }),
                        false,
                    )
                }
            }
            None => (
                json!({ "ok": false, "cmd": "switch_layout", "error": "missing `idx` integer field" }),
                false,
            ),
        },
        "select_region" => match req.get("idx").and_then(|v| v.as_u64()) {
            Some(idx) => {
                let idx = idx as usize;
                if engine.select_region(idx) {
                    (
                        json!({
                            "ok": true,
                            "cmd": "select_region",
                            "region_idx": engine.current_region_index(),
                            "region_name": engine.current_region().name,
                        }),
                        false,
                    )
                } else {
                    (
                        json!({ "ok": false, "cmd": "select_region", "error": "region index out of range" }),
                        false,
                    )
                }
            }
            None => (
                json!({ "ok": false, "cmd": "select_region", "error": "missing `idx` integer field" }),
                false,
            ),
        },
        "step" => {
            let dcol = req.get("dcol").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
            let drow = req.get("drow").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
            let outcome = engine.step(dcol, drow);
            let (outcome_str, switched_region) = match outcome {
                StepOutcome::Moved {
                    switched_region: true,
                    ..
                } => ("switched_region", true),
                StepOutcome::Moved {
                    switched_region: false,
                    ..
                } => ("moved", false),
                StepOutcome::BlockedAtEdge => ("blocked", false),
                StepOutcome::Empty => ("empty", false),
            };
            (
                json!({
                    "ok": true,
                    "cmd": "step",
                    "outcome": outcome_str,
                    "switched_region": switched_region,
                    "region_idx": engine.current_region_index(),
                    "cell_index": engine.current_cell_index(),
                    "point": point_json(engine.current_screen_point()),
                }),
                false,
            )
        }
        "move_to_current" => {
            let pt = engine.move_to_current();
            (
                json!({
                    "ok": true,
                    "cmd": "move_to_current",
                    "point": point_json(pt),
                }),
                false,
            )
        }
        "get_point" => (
            json!({
                "ok": true,
                "cmd": "get_point",
                "point": point_json(engine.current_screen_point()),
            }),
            false,
        ),
        "set_mouse" => match req.get("on").and_then(|v| v.as_bool()) {
            Some(on) => {
                engine.set_mouse_active(on);
                (
                    json!({ "ok": true, "cmd": "set_mouse", "mouse_on": engine.is_mouse_active() }),
                    false,
                )
            }
            None => (
                json!({ "ok": false, "cmd": "set_mouse", "error": "missing `on` boolean field" }),
                false,
            ),
        },
        "set_overlay" => match req.get("on").and_then(|v| v.as_bool()) {
            Some(on) => {
                engine.set_overlay(on);
                (
                    json!({ "ok": true, "cmd": "set_overlay", "overlay_on": engine.is_overlay_active() }),
                    false,
                )
            }
            None => (
                json!({ "ok": false, "cmd": "set_overlay", "error": "missing `on` boolean field" }),
                false,
            ),
        },
        "set_cross_region" => match req.get("on").and_then(|v| v.as_bool()) {
            Some(on) => {
                engine.set_cross_region(on);
                (
                    json!({ "ok": true, "cmd": "set_cross_region", "cross_region": engine.is_cross_region() }),
                    false,
                )
            }
            None => (
                json!({ "ok": false, "cmd": "set_cross_region", "error": "missing `on` boolean field" }),
                false,
            ),
        },
        "set_image_size" => {
            let w = req.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let h = req.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            engine.set_image_size(if w > 0 && h > 0 { Some((w, h)) } else { None });
            (
                json!({
                    "ok": true,
                    "cmd": "set_image_size",
                    "image_size": engine.image_size(),
                }),
                false,
            )
        }
        "detect_layout" => {
            let matched = engine.detect_layout_once();
            (
                json!({
                    "ok": true,
                    "cmd": "detect_layout",
                    "matched": matched,
                    "layout_idx": engine.current_layout_index(),
                }),
                false,
            )
        }
        "export_json" => match serde_json::to_value(engine.profile_payload()) {
            Ok(profile_val) => (
                json!({
                    "ok": true,
                    "cmd": "export_json",
                    "profile": profile_val,
                }),
                false,
            ),
            Err(e) => (
                json!({ "ok": false, "cmd": "export_json", "error": e.to_string() }),
                false,
            ),
        },
        "quit" => (json!({ "ok": true, "cmd": "quit" }), true),
        other => (
            json!({ "ok": false, "error": format!("unknown cmd: {other}") }),
            false,
        ),
    };

    (attach_id(resp, req_id).to_string(), should_quit)
}

/// 运行基于标准输入/输出的逐行 JSON-RPC 桥接循环。
pub fn run_json_rpc_stdio(app_dir: PathBuf) -> i32 {
    let mut engine = BagbuddyEngine::new(app_dir);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let (resp, should_quit) = handle_rpc_line(&mut engine, &line);
        // Flush immediately after every line to avoid pipe deadlocks with interactive clients.
        if writeln!(out, "{resp}").is_err() || out.flush().is_err() {
            break;
        }
        if should_quit {
            break;
        }
    }
    0
}

/// 运行无头后台热键与特征点自动切换守护循环。
pub fn run_headless_daemon(app_dir: PathBuf, auto_mouse: bool, auto_overlay: bool) -> i32 {
    let mut engine = BagbuddyEngine::new(app_dir);
    if auto_mouse {
        engine.set_mouse_active(true);
    }
    if auto_overlay {
        engine.set_overlay(true);
    }
    engine.start_workers(Arc::new(|| {}));
    println!(
        "Controller-Bagbuddy {} headless mode active (config={}, layout={})",
        env!("CARGO_PKG_VERSION"),
        engine.active_config(),
        engine.current_layout().name
    );
    loop {
        let _ = engine.poll_events();
        thread::sleep(Duration::from_millis(10));
    }
}

/// 解析命令行参数并执行对应的无头 CLI 模式；未命中时返回 `CliAction::RunGui`。
pub fn try_run_cli<I, S>(args: I) -> CliAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut mode = CliMode::None;
    let mut custom_app_dir: Option<PathBuf> = None;
    let mut headless_mouse = false;
    let mut headless_overlay = false;

    let mut i = 0;
    while i < items.len() {
        match items[i].as_str() {
            "--version" | "-V" => mode = CliMode::Version,
            "--help" | "-h" => mode = CliMode::Help,
            "--dump-json" => mode = CliMode::DumpJson,
            "--json-rpc" => mode = CliMode::JsonRpc,
            "--headless" => mode = CliMode::Headless,
            "--mouse" => headless_mouse = true,
            "--overlay" => headless_overlay = true,
            "--app-dir" => {
                if i + 1 < items.len() {
                    custom_app_dir = Some(PathBuf::from(&items[i + 1]));
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if mode == CliMode::None {
        return CliAction::RunGui;
    }

    attach_parent_console_if_needed();
    let app_dir = custom_app_dir.unwrap_or_else(runtime_app_dir);

    let code = match mode {
        CliMode::Version => {
            println!("Controller-Bagbuddy {}", env!("CARGO_PKG_VERSION"));
            0
        }
        CliMode::Help => {
            println!("Controller-Bagbuddy {}", env!("CARGO_PKG_VERSION"));
            println!("Usage: Controller-Bagbuddy [OPTIONS]");
            println!("  --version, -V         Print version and exit");
            println!("  --help, -h            Print this help message");
            println!("  --dump-json           Print active profile JSON to stdout");
            println!("  --json-rpc            Run line-delimited JSON-RPC bridge over stdin/stdout");
            println!("  --headless            Run headless hotkey/feature worker loop");
            println!("  --mouse               Enable mouse mode immediately in --headless");
            println!("  --overlay             Enable screen overlay immediately in --headless");
            println!("  --app-dir <PATH>      Override config directory");
            println!("  --no-admin            Skip Windows UAC elevation prompt");
            0
        }
        CliMode::DumpJson => {
            let engine = BagbuddyEngine::new(app_dir);
            match engine.export_json() {
                Ok(text) => {
                    println!("{text}");
                    0
                }
                Err(e) => {
                    eprintln!("export error: {e}");
                    1
                }
            }
        }
        CliMode::JsonRpc => run_json_rpc_stdio(app_dir),
        CliMode::Headless => run_headless_daemon(app_dir, headless_mouse, headless_overlay),
        CliMode::None => 0,
    };

    CliAction::Exit(code)
}
