// 导入无头核心引擎类型。
use crate::api::BagbuddyEngine;
// 导入默认运行目录解析函数。
use crate::config::runtime_app_dir;
// 导入步进结果枚举。
use crate::model::StepOutcome;
// 导入 serde_json 用于解析与组装 JSON-RPC 请求和响应。
use serde_json::{json, Value};
// 导入标准输入输出缓冲读写接口。
use std::io::{self, BufRead, Write};
// 导入路径类型用于支持 --app-dir 参数。
use std::path::PathBuf;
// 导入共享原子引用用于无头工作线程唤醒回调。
use std::sync::Arc;
// 导入线程休眠函数用于无头轮询主循环。
use std::thread;
// 导入时间间隔类型。
use std::time::Duration;

// CLI 参数分发结果：直接以指定状态码退出，或继续启动桌面 GUI。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    // 命令行模式已执行完毕，进程应以该退出码结束。
    Exit(i32),
    // 未命中命令行子模式，继续进入桌面图形界面。
    RunGui,
}

// 内部识别出的无头运行模式枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliMode {
    // 无命令行模式，走 GUI。
    None,
    // 打印版本号并退出。
    Version,
    // 打印命令行帮助信息并退出。
    Help,
    // 将当前激活配置以 JSON 形式输出到标准输出并退出。
    DumpJson,
    // 启动基于标准输入输出的逐行 JSON-RPC 桥接服务。
    JsonRpc,
    // 启动无头后台热键与特征点自动切换守护循环。
    Headless,
}

// 在 Windows GUI 子系统二进制下执行 CLI 指令时，若标准输出未重定向则附着父终端以便显示输出。
#[cfg(windows)]
fn attach_parent_console_if_needed() {
    // 声明 kernel32 的标准句柄获取与父控制台附着 Win32 API。
    #[link(name = "kernel32")]
    extern "system" {
        // 获取标准句柄（STD_OUTPUT_HANDLE = -11）。
        fn GetStdHandle(n_std_handle: i32) -> isize;
        // 附着到父进程控制台（ATTACH_PARENT_PROCESS = 0xFFFF_FFFF）。
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    // 仅当进程当前没有有效标准输出句柄（非管道/非重定向）时才附着父控制台。
    unsafe {
        let out_handle = GetStdHandle(-11);
        if out_handle == 0 || out_handle == -1 {
            let _ = AttachConsole(u32::MAX);
        }
    }
}

// 非 Windows 平台无需手动附着控制台，提供空实现。
#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

// 将可选屏幕坐标格式化为统一的 JSON 对象。
fn point_json(pt: Option<(i32, i32)>) -> Value {
    // 有效时输出 valid=true 与 x/y，否则输出 valid=false。
    match pt {
        Some((x, y)) => json!({ "valid": true, "x": x, "y": y }),
        None => json!({ "valid": false, "x": 0, "y": 0 }),
    }
}

// 若请求中包含 "id" 字段，则原样回传到响应 JSON 中以便客户端做并发请求关联。
fn attach_id(mut resp: Value, req_id: Option<&Value>) -> Value {
    // 仅当请求提供了非空 id 且响应为 JSON 对象时写入 id 字段。
    if let (Some(id), Some(obj)) = (req_id, resp.as_object_mut()) {
        obj.insert("id".to_string(), id.clone());
    }
    // 返回组装后的响应 JSON。
    resp
}

// 处理单行 JSON-RPC 请求并返回 (单行 JSON 响应文本, 是否退出循环)。
pub fn handle_rpc_line(engine: &mut BagbuddyEngine, line: &str) -> (String, bool) {
    // 去除首尾空白字符。
    let trimmed = line.trim();
    // 空行直接返回标准错误提示且不退出。
    if trimmed.is_empty() {
        let err = json!({ "ok": false, "error": "empty request" });
        return (err.to_string(), false);
    }

    // 将输入文本解析为通用 JSON Value。
    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({ "ok": false, "error": format!("invalid json: {e}") });
            return (err.to_string(), false);
        }
    };

    // 提取可选的请求追踪 id 字段。
    let req_id = req.get("id");
    // 提取必填的命令名称字段 "cmd"。
    let Some(cmd) = req.get("cmd").and_then(|v| v.as_str()) else {
        let err = attach_id(json!({ "ok": false, "error": "missing `cmd` string field" }), req_id);
        return (err.to_string(), false);
    };

    // 按命令名称分发执行并组装响应载荷。
    let (resp, should_quit) = match cmd {
        // 查询当前引擎完整运行状态快照。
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
        // 按名称加载指定配置文件。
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
        // 保存当前激活配置到磁盘。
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
        // 列出全部可用配置文件名称。
        "list_profiles" => (
            json!({
                "ok": true,
                "cmd": "list_profiles",
                "profiles": engine.list_profiles(),
            }),
            false,
        ),
        // 按索引切换背包界面。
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
        // 按索引切换当前界面的大区。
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
        // 按列/行偏移步进导航并返回最新格子与屏幕坐标。
        "step" => {
            // 读取列偏移量（默认 0）。
            let dcol = req.get("dcol").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
            // 读取行偏移量（默认 0）。
            let drow = req.get("drow").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
            // 执行核心步进导航。
            let outcome = engine.step(dcol, drow);
            // 将步进枚举转为语义化标签与跨区标记。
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
            // 返回步进结果与当前屏幕坐标。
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
        // 将系统光标平滑移动到当前格子并返回目标屏幕坐标。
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
        // 仅查询当前格子的映射屏幕坐标（不移动鼠标）。
        "get_point" => (
            json!({
                "ok": true,
                "cmd": "get_point",
                "point": point_json(engine.current_screen_point()),
            }),
            false,
        ),
        // 开启或关闭移鼠激活状态。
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
        // 开启或关闭屏幕辅助线显示。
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
        // 开启或关闭跨区域移动开关。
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
        // 设置或清除参考截图尺寸（width/height 为 0 或省略时清除）。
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
        // 执行一次屏幕特征点自动识别并返回命中界面索引（无命中时为 null）。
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
        // 导出当前完整配置对象为 JSON。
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
        // 正常退出 JSON-RPC 服务循环。
        "quit" => (json!({ "ok": true, "cmd": "quit" }), true),
        // 未识别命令返回结构化错误信息。
        other => (
            json!({ "ok": false, "error": format!("unknown cmd: {other}") }),
            false,
        ),
    };

    // 附加可选 id 字段并序列化为单行 JSON 字符串返回。
    (attach_id(resp, req_id).to_string(), should_quit)
}

// 运行标准输入输出 JSON-RPC 逐行服务主循环。
pub fn run_json_rpc_stdio(app_dir: PathBuf) -> i32 {
    // 从目标配置目录初始化无头核心引擎。
    let mut engine = BagbuddyEngine::new(app_dir);
    // 锁定标准输入与标准输出句柄以提升吞吐性能。
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    // 逐行读取客户端通过 stdin 发送的 JSON 命令。
    for line_res in stdin.lock().lines() {
        // 读取行失败或遇到 EOF 时退出循环。
        let Ok(line) = line_res else {
            break;
        };
        // 跳过纯空白行，避免干扰行分隔协议。
        if line.trim().is_empty() {
            continue;
        }
        // 调用无状态行处理器得到响应文本与退出标志。
        let (resp, should_quit) = handle_rpc_line(&mut engine, &line);
        // 写入单行 JSON 响应并立即刷新缓冲区防止管道死锁。
        if writeln!(out, "{resp}").is_err() || out.flush().is_err() {
            break;
        }
        // 收到 quit 命令时优雅结束服务循环。
        if should_quit {
            break;
        }
    }
    // 返回成功退出码 0。
    0
}

// 运行无头后台热键与特征点自动检测守护模式。
pub fn run_headless_daemon(app_dir: PathBuf, auto_mouse: bool, auto_overlay: bool) -> i32 {
    // 从配置目录初始化无头核心引擎。
    let mut engine = BagbuddyEngine::new(app_dir);
    // 如命令行要求默认开启移鼠，则先激活移鼠状态。
    if auto_mouse {
        engine.set_mouse_active(true);
    }
    // 如命令行要求默认显示辅助线，则先打开覆盖层。
    if auto_overlay {
        engine.set_overlay(true);
    }
    // 启动后台热键轮询与屏幕特征点检测线程（无头循环采用轻量空唤醒回调）。
    engine.start_workers(Arc::new(|| {}));
    // 打印启动摘要提示，方便脚本或日志采集观察。
    println!(
        "Controller-Bagbuddy {} headless mode active (config={}, layout={})",
        env!("CARGO_PKG_VERSION"),
        engine.active_config(),
        engine.current_layout().name
    );
    // 持续以 10ms 周期消费后台热键与特征点事件，直到进程被外部信号终止。
    loop {
        let _ = engine.poll_events();
        thread::sleep(Duration::from_millis(10));
    }
}

// 解析命令行参数并执行对应的无头 CLI 模式；若无 CLI 标志则交回 GUI 启动流程。
pub fn try_run_cli<I, S>(args: I) -> CliAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    // 收集所有参数为字符串向量以便支持带值的选项（如 --app-dir <path>）。
    let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    // 默认不命中任何 CLI 子模式。
    let mut mode = CliMode::None;
    // 可选自定义配置目录覆盖。
    let mut custom_app_dir: Option<PathBuf> = None;
    // 无头模式是否自动开启移鼠。
    let mut headless_mouse = false;
    // 无头模式是否自动显示辅助线。
    let mut headless_overlay = false;

    // 遍历参数列表识别开关与值参数。
    let mut i = 0;
    while i < items.len() {
        match items[i].as_str() {
            // 打印版本号。
            "--version" | "-V" => mode = CliMode::Version,
            // 打印帮助说明。
            "--help" | "-h" => mode = CliMode::Help,
            // 导出当前配置 JSON 到 stdout。
            "--dump-json" => mode = CliMode::DumpJson,
            // 启动标准输入输出 JSON-RPC 桥接。
            "--json-rpc" => mode = CliMode::JsonRpc,
            // 启动无头后台热键守护进程。
            "--headless" => mode = CliMode::Headless,
            // 无头模式附加选项：启动即激活移鼠。
            "--mouse" => headless_mouse = true,
            // 无头模式附加选项：启动即显示辅助线。
            "--overlay" => headless_overlay = true,
            // 指定配置根目录（消费紧随其后的路径参数）。
            "--app-dir" => {
                if i + 1 < items.len() {
                    custom_app_dir = Some(PathBuf::from(&items[i + 1]));
                    i += 1;
                }
            }
            // --no-admin 等运行期通用标志在 CLI 解析中直接跳过。
            _ => {}
        }
        // 前进至下一个参数。
        i += 1;
    }

    // 未命中任何 CLI 模式时返回 RunGui 让 main() 启动图形界面。
    if mode == CliMode::None {
        return CliAction::RunGui;
    }

    // 命中 CLI 模式后，在 Windows 下必要时附着父控制台以保证交互终端可见输出。
    attach_parent_console_if_needed();
    // 确定实际使用的配置目录。
    let app_dir = custom_app_dir.unwrap_or_else(runtime_app_dir);

    // 按识别出的子模式执行并转换为退出码。
    let code = match mode {
        // 输出程序名称与版本号。
        CliMode::Version => {
            println!("Controller-Bagbuddy {}", env!("CARGO_PKG_VERSION"));
            0
        }
        // 输出完整命令行用法说明。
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
        // 加载当前激活配置并打印格式化 JSON。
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
        // 启动逐行 JSON-RPC 桥接循环。
        CliMode::JsonRpc => run_json_rpc_stdio(app_dir),
        // 启动无头后台热键守护模式。
        CliMode::Headless => run_headless_daemon(app_dir, headless_mouse, headless_overlay),
        // 理论不可达分支，返回 0。
        CliMode::None => 0,
    };

    // 返回带退出码的 CliAction::Exit。
    CliAction::Exit(code)
}
