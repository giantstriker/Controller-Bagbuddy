//! 快捷键定义、规范化、虚拟键码转换及多语言显示名称模块。

use crate::i18n::{tr, UiLang};
use std::collections::BTreeMap;

/// 全部受支持的快捷键动作标识符（含加载时自动迁移的遗留 `region_*` 动作名）。
pub const ALL_HOTKEY_ACTIONS: &[&str] = &[
    "cell_left",
    "cell_right",
    "cell_up",
    "cell_down",
    "prev_region",
    "next_region",
    "toggle_mouse",
    "prev_layout",
    "next_layout",
    "cell_home",
    "cell_again",
    "toggle_overlay",
    "toggle_global_lock",
    "region_left",
    "region_right",
    "region_up",
    "region_down",
];

/// 主窗口底部快捷栏展示的常用快捷键动作列表。
pub const BOTTOM_BAR_HOTKEY_ACTIONS: &[&str] = &[
    "toggle_mouse",
    "toggle_overlay",
    "toggle_global_lock",
    "prev_region",
    "next_region",
    "cell_left",
    "cell_right",
    "cell_up",
    "cell_down",
    "prev_layout",
    "next_layout",
];

/// 后台热键线程按优先级轮询的动作列表（开关控制键排在前，冲突键码时优先命中）。
pub const POLL_HOTKEY_ACTIONS: &[&str] = &[
    "toggle_mouse",
    "toggle_overlay",
    "toggle_global_lock",
    "prev_layout",
    "next_layout",
    "prev_region",
    "next_region",
    "cell_left",
    "cell_right",
    "cell_up",
    "cell_down",
    "cell_home",
    "cell_again",
    "region_left",
    "region_right",
    "region_up",
    "region_down",
];

/// 判断动作是否属于高频导航类（长按使用更短的首连延迟与连发间隔）。
pub fn is_cell_like_action(act: &str) -> bool {
    matches!(
        act,
        "cell_left"
            | "cell_right"
            | "cell_up"
            | "cell_down"
            | "cell_home"
            | "cell_again"
            | "prev_region"
            | "next_region"
            | "region_left"
            | "region_right"
            | "region_up"
            | "region_down"
    )
}

/// 生成包含全部动作键位的默认快捷键映射表。
pub fn default_hotkeys() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for &act in ALL_HOTKEY_ACTIONS {
        let def = match act {
            "cell_left" => "left",
            "cell_right" => "right",
            "cell_up" => "up",
            "cell_down" => "down",
            "prev_region" => "prior",
            "next_region" => "next",
            _ => "",
        };
        m.insert(act.to_string(), def.to_string());
    }
    m
}

/// 规范化从配置加载的快捷键表，并自动迁移旧版 `region_*` 键位后清空遗留槽位。
pub fn normalize_loaded_hotkeys(raw: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    let mut keys = default_hotkeys();
    if let Some(map) = raw {
        for (k, v) in map {
            if keys.contains_key(k) {
                keys.insert(
                    k.clone(),
                    if v.is_empty() {
                        String::new()
                    } else {
                        norm_keysym(v)
                    },
                );
            }
        }
    }

    // Migrate legacy `region_*` bindings into empty `prev/next_region` and `cell_*` slots,
    // then clear the legacy slots so they cannot collide during hotkey polling.
    let reg_left = keys.get("region_left").cloned().unwrap_or_default();
    let reg_right = keys.get("region_right").cloned().unwrap_or_default();
    let reg_up = keys.get("region_up").cloned().unwrap_or_default();
    let reg_down = keys.get("region_down").cloned().unwrap_or_default();

    if keys.get("prev_region").map(|s| s.is_empty()).unwrap_or(true) && !reg_left.is_empty() {
        keys.insert("prev_region".to_string(), reg_left.clone());
    }
    if keys.get("next_region").map(|s| s.is_empty()).unwrap_or(true) && !reg_right.is_empty() {
        keys.insert("next_region".to_string(), reg_right.clone());
    }
    for (cell_act, legacy, fallback) in [
        ("cell_left", reg_left.as_str(), "left"),
        ("cell_right", reg_right.as_str(), "right"),
        ("cell_up", reg_up.as_str(), "up"),
        ("cell_down", reg_down.as_str(), "down"),
    ] {
        if keys.get(cell_act).map(|s| s.is_empty()).unwrap_or(true) {
            let val = if !legacy.is_empty() { legacy } else { fallback };
            keys.insert(cell_act.to_string(), val.to_string());
        }
    }
    for legacy_act in ["region_left", "region_right", "region_up", "region_down"] {
        keys.insert(legacy_act.to_string(), String::new());
    }
    keys
}

/// 查询指定动作当前生效的键名（为空时为核心导航动作回退内置默认值）。
pub fn effective_key<'a>(hotkeys: &'a BTreeMap<String, String>, act: &str) -> &'a str {
    if let Some(v) = hotkeys.get(act) {
        if !v.is_empty() {
            return v.as_str();
        }
    }
    match act {
        "cell_left" => "left",
        "cell_right" => "right",
        "cell_up" => "up",
        "cell_down" => "down",
        "prev_region" => "prior",
        "next_region" => "next",
        _ => "",
    }
}

/// 将任意大小写或别名键名标准化为内部统一 keysym。
pub fn norm_keysym(sym: &str) -> String {
    let s = sym.trim().to_ascii_lowercase();
    match s.as_str() {
        "kp_left" => "left".to_string(),
        "kp_right" => "right".to_string(),
        "kp_up" => "up".to_string(),
        "kp_down" => "down".to_string(),
        "kp_enter" => "return".to_string(),
        "kp_add" => "plus".to_string(),
        "kp_subtract" => "minus".to_string(),
        "pageup" => "prior".to_string(),
        "pagedown" => "next".to_string(),
        "enter" => "return".to_string(),
        "esc" => "escape".to_string(),
        _ => s,
    }
}

/// 将标准 keysym 转换为 Windows 虚拟键码（`VK_*`），未知键返回 `0`。
pub fn vk_of(keysym: &str) -> u16 {
    let s = norm_keysym(keysym);
    match s.as_str() {
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "space" => 0x20,
        "tab" => 0x09,
        "escape" => 0x1B,
        "return" => 0x0D,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "prior" => 0x21,
        "next" => 0x22,
        "plus" | "equal" => 0xBB,
        "minus" => 0xBD,
        "bracketleft" => 0xDB,
        "bracketright" => 0xDD,
        "comma" => 0xBC,
        "period" => 0xBE,
        "slash" => 0xBF,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "apostrophe" => 0xDE,
        "grave" => 0xC0,
        "f1" => 0x70,
        "f2" => 0x71,
        "f3" => 0x72,
        "f4" => 0x73,
        "f5" => 0x74,
        "f6" => 0x75,
        "f7" => 0x76,
        "f8" => 0x77,
        "f9" => 0x78,
        "f10" => 0x79,
        "f11" => 0x7A,
        "f12" => 0x7B,
        "numpad0" | "kp_0" => 0x60,
        "numpad1" | "kp_1" => 0x61,
        "numpad2" | "kp_2" => 0x62,
        "numpad3" | "kp_3" => 0x63,
        "numpad4" | "kp_4" => 0x64,
        "numpad5" | "kp_5" => 0x65,
        "numpad6" | "kp_6" => 0x66,
        "numpad7" | "kp_7" => 0x67,
        "numpad8" | "kp_8" => 0x68,
        "numpad9" | "kp_9" => 0x69,
        _ => {
            let bytes = s.as_bytes();
            if bytes.len() == 1 {
                let b = bytes[0].to_ascii_uppercase();
                if b.is_ascii_alphanumeric() {
                    return b as u16;
                }
            }
            0
        }
    }
}

/// 将内部 keysym 格式化为面向 UI 展示的友好标签。
pub fn pretty_key(keysym: &str) -> String {
    let s = norm_keysym(keysym);
    if s.is_empty() {
        return String::new();
    }
    match s.as_str() {
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "prior" => "PageUp".to_string(),
        "next" => "PageDown".to_string(),
        "return" => "Enter".to_string(),
        "escape" => "Esc".to_string(),
        "bracketleft" => "[".to_string(),
        "bracketright" => "]".to_string(),
        "numpad0" | "kp_0" => "小键盘0".to_string(),
        "numpad1" | "kp_1" => "小键盘1".to_string(),
        "numpad2" | "kp_2" => "小键盘2".to_string(),
        "numpad3" | "kp_3" => "小键盘3".to_string(),
        "numpad4" | "kp_4" => "小键盘4".to_string(),
        "numpad5" | "kp_5" => "小键盘5".to_string(),
        "numpad6" | "kp_6" => "小键盘6".to_string(),
        "numpad7" | "kp_7" => "小键盘7".to_string(),
        "numpad8" | "kp_8" => "小键盘8".to_string(),
        "numpad9" | "kp_9" => "小键盘9".to_string(),
        _ => {
            if s.starts_with('f') && s[1..].chars().all(|c| c.is_ascii_digit()) && s.len() > 1 {
                s.to_ascii_uppercase()
            } else if s.len() == 1 {
                s.to_ascii_uppercase()
            } else {
                s
            }
        }
    }
}

/// 获取快捷键动作在对话框中的完整国际化标题。
pub fn hotkey_action_title(lang: UiLang, act: &str) -> &'static str {
    match act {
        "toggle_mouse" => tr(lang, "hk_full_toggle_mouse"),
        "toggle_overlay" => tr(lang, "hk_full_toggle_overlay"),
        "toggle_global_lock" => tr(lang, "hk_full_toggle_global_lock"),
        "prev_region" => tr(lang, "hk_prev_region"),
        "next_region" => tr(lang, "hk_next_region"),
        "cell_left" => tr(lang, "hk_cell_left"),
        "cell_right" => tr(lang, "hk_cell_right"),
        "cell_up" => tr(lang, "hk_cell_up"),
        "cell_down" => tr(lang, "hk_cell_down"),
        "prev_layout" => tr(lang, "hk_prev_layout"),
        "next_layout" => tr(lang, "hk_next_layout"),
        "cell_home" => tr(lang, "hk_cell_home"),
        "cell_again" => tr(lang, "hk_cell_again"),
        _ => "?",
    }
}

/// 获取快捷键动作在底部快捷栏中的简短国际化标题。
pub fn hotkey_short_title(lang: UiLang, act: &str) -> &'static str {
    match act {
        "toggle_mouse" => tr(lang, "hk_toggle_mouse"),
        "toggle_overlay" => tr(lang, "hk_toggle_overlay"),
        "toggle_global_lock" => tr(lang, "hk_toggle_global_lock"),
        "prev_region" => tr(lang, "hk_prev_region"),
        "next_region" => tr(lang, "hk_next_region"),
        "cell_left" => tr(lang, "hk_cell_left"),
        "cell_right" => tr(lang, "hk_cell_right"),
        "cell_up" => tr(lang, "hk_cell_up"),
        "cell_down" => tr(lang, "hk_cell_down"),
        "prev_layout" => tr(lang, "hk_prev_layout"),
        "next_layout" => tr(lang, "hk_next_layout"),
        "cell_home" => tr(lang, "hk_cell_home"),
        "cell_again" => tr(lang, "hk_cell_again"),
        _ => "?",
    }
}

/// 将 `egui::Key` 转换为内部标准 keysym（仅启用 `gui` 特性时编译）。
#[cfg(feature = "gui")]
pub fn egui_key_to_keysym(key: egui::Key) -> Option<&'static str> {
    use egui::Key;
    Some(match key {
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::ArrowDown => "down",
        Key::Space => "space",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Enter => "return",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Insert => "insert",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "prior",
        Key::PageDown => "next",
        Key::Plus | Key::Equals => "equal",
        Key::Minus => "minus",
        Key::OpenBracket => "bracketleft",
        Key::CloseBracket => "bracketright",
        Key::Comma => "comma",
        Key::Period => "period",
        Key::Slash => "slash",
        Key::Backslash => "backslash",
        Key::Semicolon => "semicolon",
        Key::Quote => "apostrophe",
        Key::Backtick => "grave",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        _ => return None,
    })
}

/// 将 Windows 虚拟键码（`VK_*`）反向转换为标准 keysym。
pub fn vk_to_keysym(vk: u16) -> Option<String> {
    Some(match vk {
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0x20 => "space".into(),
        0x09 => "tab".into(),
        0x1B => "escape".into(),
        0x0D => "return".into(),
        0x08 => "backspace".into(),
        0x2E => "delete".into(),
        0x2D => "insert".into(),
        0x24 => "home".into(),
        0x23 => "end".into(),
        0x21 => "prior".into(),
        0x22 => "next".into(),
        0xBB => "equal".into(),
        0xBD => "minus".into(),
        0xDB => "bracketleft".into(),
        0xDD => "bracketright".into(),
        0xBC => "comma".into(),
        0xBE => "period".into(),
        0xBF => "slash".into(),
        0xDC => "backslash".into(),
        0xBA => "semicolon".into(),
        0xDE => "apostrophe".into(),
        0xC0 => "grave".into(),
        0x70..=0x7B => format!("f{}", vk - 0x6F),
        0x60..=0x69 => format!("numpad{}", vk - 0x60),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_ascii_lowercase().to_string(),
        _ => return None,
    })
}
