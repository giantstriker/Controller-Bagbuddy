//! 无头命令行与行分隔 JSON-RPC 桥接模块。

use crate::api::BagbuddyEngine;
use crate::config::runtime_app_dir;
use crate::model::StepOutcome;
use crate::trajectory::MouseTrajectoryMode;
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

fn point_json(screen_point: Option<(i32, i32)>) -> Value {
    match screen_point {
        Some((screen_x, screen_y)) => json!({ "valid": true, "x": screen_x, "y": screen_y }),
        None => json!({ "valid": false, "x": 0, "y": 0 }),
    }
}

fn attach_id(mut response: Value, request_id: Option<&Value>) -> Value {
    if let (Some(id), Some(obj)) = (request_id, response.as_object_mut()) {
        obj.insert("id".to_string(), id.clone());
    }
    response
}

fn read_str_field<'a>(request: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| request.get(*key).and_then(|value| value.as_str()))
}

fn read_u64_field(request: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| request.get(*key).and_then(|value| value.as_u64()))
}

fn read_i64_field(request: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| request.get(*key).and_then(|value| value.as_i64()))
}

fn read_bool_field(request: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| request.get(*key).and_then(|value| value.as_bool()))
}

/// 处理单行 JSON-RPC 请求并返回 `(单行 JSON 响应, 是否退出)`。
pub fn handle_rpc_line(engine: &mut BagbuddyEngine, request_line: &str) -> (String, bool) {
    let trimmed = request_line.trim();
    if trimmed.is_empty() {
        let error_resp = json!({ "ok": false, "error": "empty request" });
        return (error_resp.to_string(), false);
    }

    let request: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(err) => {
            let error_resp = json!({ "ok": false, "error": format!("invalid json: {err}") });
            return (error_resp.to_string(), false);
        }
    };

    let request_id = request.get("id");
    let Some(command) = request.get("cmd").and_then(|value| value.as_str()) else {
        let error_resp = attach_id(
            json!({ "ok": false, "error": "missing `cmd` string field" }),
            request_id,
        );
        return (error_resp.to_string(), false);
    };

    let (response, should_quit) = match command {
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
                "trajectory_mode": engine.mouse_motion_config().mode.as_str(),
                "landing_jitter_px": engine.mouse_motion_config().landing_jitter_px,
                "duration_scale": engine.mouse_motion_config().duration_scale,
                "arc_intensity": engine.mouse_motion_config().arc_intensity,
            }),
            false,
        ),
        "load_profile" => match read_str_field(&request, &["profile_name", "name"]) {
            Some(profile_name) => match engine.load_profile(profile_name) {
                Ok(()) => (
                    json!({
                        "ok": true,
                        "cmd": "load_profile",
                        "name": engine.active_config(),
                    }),
                    false,
                ),
                Err(err) => (
                    json!({ "ok": false, "cmd": "load_profile", "error": err }),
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
            Err(err) => (
                json!({ "ok": false, "cmd": "save_profile", "error": err }),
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
        "switch_layout" => match read_u64_field(&request, &["layout_index", "index", "idx"]) {
            Some(raw_layout_index) => {
                let layout_index = raw_layout_index as usize;
                if engine.switch_layout(layout_index) {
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
        "select_region" => match read_u64_field(&request, &["region_index", "index", "idx"]) {
            Some(raw_region_index) => {
                let region_index = raw_region_index as usize;
                if engine.select_region(region_index) {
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
            let delta_col = read_i64_field(&request, &["delta_col", "dcol"]).unwrap_or(0) as isize;
            let delta_row = read_i64_field(&request, &["delta_row", "drow"]).unwrap_or(0) as isize;
            let outcome = engine.step(delta_col, delta_row);
            let (outcome_label, switched_region) = match outcome {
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
                    "outcome": outcome_label,
                    "switched_region": switched_region,
                    "region_idx": engine.current_region_index(),
                    "cell_index": engine.current_cell_index(),
                    "point": point_json(engine.current_screen_point()),
                }),
                false,
            )
        }
        "move_to_current" => {
            let screen_point = engine.move_to_current();
            (
                json!({
                    "ok": true,
                    "cmd": "move_to_current",
                    "point": point_json(screen_point),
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
        "set_mouse" => match read_bool_field(&request, &["enabled", "on"]) {
            Some(enabled) => {
                engine.set_mouse_active(enabled);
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
        "set_overlay" => match read_bool_field(&request, &["enabled", "on"]) {
            Some(enabled) => {
                engine.set_overlay(enabled);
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
        "set_cross_region" => match read_bool_field(&request, &["enabled", "on"]) {
            Some(enabled) => {
                engine.set_cross_region(enabled);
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
        "set_motion" => {
            let mut motion = engine.mouse_motion_config();
            let mode_val = request
                .get("trajectory_mode")
                .or_else(|| request.get("mode"));
            let jitter_val = request
                .get("landing_jitter_px")
                .or_else(|| request.get("jitter_px"))
                .or_else(|| request.get("jitter_radius_px"));
            let duration_val = request.get("duration_scale");
            let arc_val = request.get("arc_intensity");

            let mut validation_error: Option<String> = None;

            if let Some(raw_mode) = mode_val.filter(|val| !val.is_null()) {
                match raw_mode.as_str().and_then(MouseTrajectoryMode::from_str_lossy) {
                    Some(parsed_mode) => motion.mode = parsed_mode,
                    None => {
                        validation_error =
                            Some("invalid trajectory mode (expected human_fast, human_natural, or linear_fast)".to_string());
                    }
                }
            }

            if validation_error.is_none() {
                if let Some(raw_jitter) = jitter_val.filter(|val| !val.is_null()) {
                    match raw_jitter.as_u64() {
                        Some(jitter_px) => motion.landing_jitter_px = jitter_px.min(32) as u8,
                        None => {
                            validation_error =
                                Some("invalid `landing_jitter_px`: expected non-negative integer".to_string());
                        }
                    }
                }
            }

            if validation_error.is_none() {
                if let Some(raw_duration) = duration_val.filter(|val| !val.is_null()) {
                    match raw_duration.as_f64().filter(|num| num.is_finite()) {
                        Some(duration_scale) => motion.duration_scale = duration_scale,
                        None => {
                            validation_error =
                                Some("invalid `duration_scale`: expected finite number".to_string());
                        }
                    }
                }
            }

            if validation_error.is_none() {
                if let Some(raw_arc) = arc_val.filter(|val| !val.is_null()) {
                    match raw_arc.as_f64().filter(|num| num.is_finite()) {
                        Some(arc_intensity) => motion.arc_intensity = arc_intensity,
                        None => {
                            validation_error =
                                Some("invalid `arc_intensity`: expected finite number".to_string());
                        }
                    }
                }
            }

            match validation_error {
                Some(error_msg) => (
                    json!({ "ok": false, "cmd": "set_motion", "error": error_msg }),
                    false,
                ),
                None => {
                    engine.set_mouse_motion_config(motion);
                    let updated = engine.mouse_motion_config();
                    (
                        json!({
                            "ok": true,
                            "cmd": "set_motion",
                            "trajectory_mode": updated.mode.as_str(),
                            "landing_jitter_px": updated.landing_jitter_px,
                            "duration_scale": updated.duration_scale,
                            "arc_intensity": updated.arc_intensity,
                        }),
                        false,
                    )
                }
            }
        }
        "set_image_size" => {
            let image_width =
                read_u64_field(&request, &["image_width", "width", "w"]).unwrap_or(0) as u32;
            let image_height =
                read_u64_field(&request, &["image_height", "height", "h"]).unwrap_or(0) as u32;
            engine.set_image_size(if image_width > 0 && image_height > 0 {
                Some((image_width, image_height))
            } else {
                None
            });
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
            Ok(profile_value) => (
                json!({
                    "ok": true,
                    "cmd": "export_json",
                    "profile": profile_value,
                }),
                false,
            ),
            Err(err) => (
                json!({ "ok": false, "cmd": "export_json", "error": err.to_string() }),
                false,
            ),
        },
        "quit" => (json!({ "ok": true, "cmd": "quit" }), true),
        unknown_cmd => (
            json!({ "ok": false, "error": format!("unknown cmd: {unknown_cmd}") }),
            false,
        ),
    };

    (attach_id(response, request_id).to_string(), should_quit)
}

/// 运行基于标准输入/输出的逐行 JSON-RPC 桥接循环。
pub fn run_json_rpc_stdio(app_dir: PathBuf) -> i32 {
    let mut engine = BagbuddyEngine::new(app_dir);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();

    for line_result in stdin.lock().lines() {
        let Ok(request_line) = line_result else {
            break;
        };
        if request_line.trim().is_empty() {
            continue;
        }
        let (response_line, should_quit) = handle_rpc_line(&mut engine, &request_line);
        // Flush immediately after every line to avoid pipe deadlocks with interactive clients.
        if writeln!(stdout_lock, "{response_line}").is_err() || stdout_lock.flush().is_err() {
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
    let arg_list: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_string())
        .collect();
    let mut mode = CliMode::None;
    let mut custom_app_dir: Option<PathBuf> = None;
    let mut headless_mouse = false;
    let mut headless_overlay = false;

    let mut arg_index = 0;
    while arg_index < arg_list.len() {
        match arg_list[arg_index].as_str() {
            "--version" | "-V" => mode = CliMode::Version,
            "--help" | "-h" => mode = CliMode::Help,
            "--dump-json" => mode = CliMode::DumpJson,
            "--json-rpc" => mode = CliMode::JsonRpc,
            "--headless" => mode = CliMode::Headless,
            "--mouse" => headless_mouse = true,
            "--overlay" => headless_overlay = true,
            "--app-dir" if arg_index + 1 < arg_list.len() => {
                custom_app_dir = Some(PathBuf::from(&arg_list[arg_index + 1]));
                arg_index += 1;
            }
            _ => {}
        }
        arg_index += 1;
    }

    if mode == CliMode::None {
        return CliAction::RunGui;
    }

    attach_parent_console_if_needed();
    let app_dir = custom_app_dir.unwrap_or_else(runtime_app_dir);

    let exit_code = match mode {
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
                Err(err) => {
                    eprintln!("export error: {err}");
                    1
                }
            }
        }
        CliMode::JsonRpc => run_json_rpc_stdio(app_dir),
        CliMode::Headless => run_headless_daemon(app_dir, headless_mouse, headless_overlay),
        CliMode::None => 0,
    };

    CliAction::Exit(exit_code)
}
