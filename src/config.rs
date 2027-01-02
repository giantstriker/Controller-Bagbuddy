//! 配置文件持久化与多游戏方案管理模块：负责目录解析、迁移旧配置及读写 JSON 档案。

use crate::keys::{default_hotkeys, normalize_loaded_hotkeys};
use crate::model::{Layout, ProfileConfig};
use crate::trajectory::MouseMotionConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 默认配置方案名称（对应 `configs/default.json`）。
pub const DEFAULT_CONFIG_NAME: &str = "default";

#[derive(Debug, Serialize, Deserialize)]
struct ActiveConfigFile {
    active: String,
}

/// 解析应用程序的数据根目录（`APP_DIR`）：
/// - 打包运行时使用可执行文件所在目录。
/// - 开发阶段从 `target/debug` 或 `target/release` 运行时，若当前目录存在 `configs/`
///   或 `active_config.json`，则回退到工作目录以便直接读写仓库内配置。
pub fn runtime_app_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe_path| exe_path.parent().map(|parent_dir| parent_dir.to_path_buf()));

    if let Some(ref dir) = exe_dir {
        let dir_string = dir.to_string_lossy().replace('\\', "/");
        let in_cargo_target =
            dir_string.contains("/target/debug") || dir_string.contains("/target/release");
        if in_cargo_target {
            if let Ok(cwd) = std::env::current_dir() {
                if cwd.join("configs").is_dir() || cwd.join("active_config.json").is_file() {
                    return cwd;
                }
            }
        }
        return dir.clone();
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// 将用户输入的配置名称清洗为安全的文件名（替换非法路径字符并修剪首尾点与空白）。
pub fn safe_config_name(profile_name: &str) -> String {
    let mut sanitized = String::with_capacity(profile_name.len());
    for ch in profile_name.trim().chars() {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            sanitized.push('_');
        } else {
            sanitized.push(ch);
        }
    }
    let trimmed = sanitized.trim_matches(|ch: char| ch == '.' || ch.is_whitespace());
    if trimmed.is_empty() {
        DEFAULT_CONFIG_NAME.to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn configs_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("configs")
}

pub fn config_path(app_dir: &Path, profile_name: &str) -> PathBuf {
    configs_dir(app_dir).join(format!("{}.json", safe_config_name(profile_name)))
}

pub fn active_config_file(app_dir: &Path) -> PathBuf {
    app_dir.join("active_config.json")
}

pub fn legacy_hotkeys_file(app_dir: &Path) -> PathBuf {
    app_dir.join("hotkeys.json")
}

pub fn legacy_layouts_file(app_dir: &Path) -> PathBuf {
    app_dir.join("layouts.json")
}

/// 列出 `configs/` 下所有可用配置名称（按字典序排序，为空时保底返回 `[default]`）。
pub fn list_config_names(app_dir: &Path) -> Vec<String> {
    let dir = configs_dir(app_dir);
    let _ = fs::create_dir_all(&dir);
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension().and_then(|extension| extension.to_str()) {
                    if ext.eq_ignore_ascii_case("json") {
                        if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                            names.push(stem.to_string());
                        }
                    }
                }
            }
        }
    }
    names.sort();
    if names.is_empty() {
        names.push(DEFAULT_CONFIG_NAME.to_string());
    }
    names
}

/// 从 `active_config.json` 读取当前激活配置名（兼容 `{"active": ...}` 与纯字符串格式）。
pub fn read_active_config_name(app_dir: &Path) -> String {
    let path = active_config_file(app_dir);
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(parsed_json) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(active_name) = parsed_json.get("active").and_then(|value| value.as_str()) {
                return safe_config_name(active_name);
            }
            if let Some(active_name) = parsed_json.as_str() {
                return safe_config_name(active_name);
            }
        }
    }
    DEFAULT_CONFIG_NAME.to_string()
}

pub fn write_active_config_name(app_dir: &Path, profile_name: &str) {
    let safe_name = safe_config_name(profile_name);
    let data = ActiveConfigFile { active: safe_name };
    if let Ok(text) = serde_json::to_string_pretty(&data) {
        let _ = fs::write(active_config_file(app_dir), text);
    }
}

/// 读取并规范化旧版根目录 `hotkeys.json`；缺失或解析失败时返回默认热键表。
pub fn load_legacy_hotkeys(app_dir: &Path) -> BTreeMap<String, String> {
    let path = legacy_hotkeys_file(app_dir);
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(raw_hotkeys) = serde_json::from_str::<BTreeMap<String, String>>(&text) {
            return normalize_loaded_hotkeys(Some(&raw_hotkeys));
        }
    }
    default_hotkeys()
}

pub fn save_legacy_hotkeys(app_dir: &Path, hotkeys: &BTreeMap<String, String>) {
    if let Ok(text) = serde_json::to_string_pretty(hotkeys) {
        let _ = fs::write(legacy_hotkeys_file(app_dir), text);
    }
}

/// 当 `configs/` 中尚无 `.json` 文件时，将旧版 `layouts.json`（支持对象与纯数组两种历史格式）
/// 与 `hotkeys.json` 自动迁移生成为 `configs/default.json`。
pub fn ensure_configs_migrated(app_dir: &Path) {
    let dir = configs_dir(app_dir);
    let _ = fs::create_dir_all(&dir);

    let has_existing = fs::read_dir(&dir)
        .ok()
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("json"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);

    if has_existing {
        return;
    }

    let mut hotkeys = load_legacy_hotkeys(app_dir);
    let mut layouts: Vec<Layout> = Vec::new();
    let mut cross_region = false;
    let mut mouse_motion = MouseMotionConfig::default();

    let legacy_path = legacy_layouts_file(app_dir);
    if legacy_path.is_file() {
        if let Ok(text) = fs::read_to_string(&legacy_path) {
            if let Ok(parsed_json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(json_object) = parsed_json.as_object() {
                    if let Some(layouts_value) = json_object.get("layouts") {
                        if let Ok(parsed) =
                            serde_json::from_value::<Vec<Layout>>(layouts_value.clone())
                        {
                            layouts = parsed;
                        }
                    }
                    if let Some(hotkeys_value) = json_object.get("hotkeys") {
                        if let Ok(raw_hotkeys) = serde_json::from_value::<BTreeMap<String, String>>(
                            hotkeys_value.clone(),
                        ) {
                            hotkeys = normalize_loaded_hotkeys(Some(&raw_hotkeys));
                        }
                    }
                    if let Some(enabled) = json_object
                        .get("cross_region")
                        .and_then(|value| value.as_bool())
                    {
                        cross_region = enabled;
                    }
                    if let Some(motion_value) = json_object.get("mouse_motion") {
                        if let Ok(parsed_motion) =
                            serde_json::from_value::<MouseMotionConfig>(motion_value.clone())
                        {
                            mouse_motion = parsed_motion;
                        }
                    }
                } else if parsed_json.is_array() {
                    if let Ok(parsed) = serde_json::from_value::<Vec<Layout>>(parsed_json) {
                        layouts = parsed;
                    }
                }
            }
        }
    }

    if layouts.is_empty() {
        layouts.push(Layout::default());
    }

    let profile = ProfileConfig {
        layouts,
        hotkeys,
        cross_region,
        mouse_motion,
    }
    .normalized();

    let default_profile_path = config_path(app_dir, DEFAULT_CONFIG_NAME);
    if let Ok(text) = serde_json::to_string_pretty(&profile) {
        let _ = fs::write(default_profile_path, text);
    }
    write_active_config_name(app_dir, DEFAULT_CONFIG_NAME);
}

/// 按名称从 `configs/` 加载并规范化指定配置档案。
pub fn load_profile(app_dir: &Path, profile_name: &str) -> Result<ProfileConfig, String> {
    let path = config_path(app_dir, profile_name);
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let parsed: ProfileConfig = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    Ok(parsed.normalized())
}

/// 加载当前激活的配置档案；首次运行时先执行旧配置迁移，目标缺失时回退到首个可用配置。
pub fn load_active_profile(app_dir: &Path) -> (String, ProfileConfig) {
    ensure_configs_migrated(app_dir);
    let mut profile_name = read_active_config_name(app_dir);
    let mut path = config_path(app_dir, &profile_name);
    if !path.is_file() {
        let names = list_config_names(app_dir);
        profile_name = names
            .into_iter()
            .next()
            .unwrap_or_else(|| DEFAULT_CONFIG_NAME.to_string());
        path = config_path(app_dir, &profile_name);
    }
    let profile = if let Ok(text) = fs::read_to_string(&path) {
        serde_json::from_str::<ProfileConfig>(&text)
            .map(|parsed_profile| parsed_profile.normalized())
            .unwrap_or_else(|_| ProfileConfig::default())
    } else {
        ProfileConfig::default()
    };
    write_active_config_name(app_dir, &profile_name);
    (profile_name, profile)
}

/// 保存配置到 `configs/<profile_name>.json`，并同步更新旧版 `hotkeys.json` 与 `active_config.json`。
pub fn save_profile(
    app_dir: &Path,
    profile_name: &str,
    profile: &ProfileConfig,
) -> Result<(), String> {
    let dir = configs_dir(app_dir);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let safe_name = safe_config_name(profile_name);
    let path = config_path(app_dir, &safe_name);
    let text = serde_json::to_string_pretty(profile).map_err(|err| err.to_string())?;
    fs::write(&path, text).map_err(|err| err.to_string())?;
    save_legacy_hotkeys(app_dir, &profile.hotkeys);
    write_active_config_name(app_dir, &safe_name);
    Ok(())
}

/// 删除 `configs/` 下指定名称的配置文件（不存在时静默成功）。
pub fn delete_profile(app_dir: &Path, profile_name: &str) -> Result<(), String> {
    let path = config_path(app_dir, profile_name);
    if path.is_file() {
        fs::remove_file(&path).map_err(|err| err.to_string())?;
    }
    Ok(())
}
