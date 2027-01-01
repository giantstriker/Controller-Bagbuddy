//! 快捷键定义、规范化、虚拟键码转换及多语言显示名称模块。

use crate::i18n::{tr, UiLang}; // 导入国际化翻译函数与界面语言枚举
use std::collections::BTreeMap; // 导入有序键映射表，保证序列化配置键顺序稳定

/// 全部受支持的快捷键动作标识符列表（含用于兼容旧配置的遗留动作名）。
pub const ALL_HOTKEY_ACTIONS: &[&str] = &[
    "cell_left", // 格子光标向左移动一格
    "cell_right", // 格子光标向右移动一格
    "cell_up", // 格子光标向上移动一格
    "cell_down", // 格子光标向下移动一格
    "prev_region", // 切换到当前界面的上一个大区
    "next_region", // 切换到当前界面的下一个大区
    "toggle_mouse", // 开启或关闭全局移鼠模式
    "prev_layout", // 切换到上一个背包界面
    "next_layout", // 切换到下一个背包界面
    "cell_home", // 回到当前大区的第 1 个格子
    "cell_again", // 重新移动鼠标到当前选中格子
    "toggle_overlay", // 开启或关闭屏幕辅助线覆盖层
    "toggle_global_lock", // 开启或关闭全局区域锁定
    "region_left", // 旧版遗留动作：向左切区（加载时自动迁移）
    "region_right", // 旧版遗留动作：向右切区（加载时自动迁移）
    "region_up", // 旧版遗留动作：向上切区（加载时自动迁移）
    "region_down", // 旧版遗留动作：向下切区（加载时自动迁移）
];

/// 主窗口底部快捷栏展示的常用快捷键动作列表。
pub const BOTTOM_BAR_HOTKEY_ACTIONS: &[&str] = &[
    "toggle_mouse", // 激活/关闭移鼠
    "toggle_overlay", // 屏幕辅助线开关
    "toggle_global_lock", // 全局锁定开关
    "prev_region", // 上个区域
    "next_region", // 下个区域
    "cell_left", // 朝左一格
    "cell_right", // 朝右一格
    "cell_up", // 朝上一格
    "cell_down", // 朝下一格
    "prev_layout", // 上一界面
    "next_layout", // 下一界面
];

/// 后台热键线程需要按顺序轮询监听的动作列表（控制开关排在前以优先响应）。
pub const POLL_HOTKEY_ACTIONS: &[&str] = &[
    "toggle_mouse", // 移鼠总开关
    "toggle_overlay", // 屏幕辅助线开关
    "toggle_global_lock", // 全局锁定开关
    "prev_layout", // 上一界面
    "next_layout", // 下一界面
    "prev_region", // 上个区域
    "next_region", // 下个区域
    "cell_left", // 左移一格
    "cell_right", // 右移一格
    "cell_up", // 上移一格
    "cell_down", // 下移一格
    "cell_home", // 回到第 1 格
    "cell_again", // 再移到当前格
    "region_left", // 遗留向左切区动作
    "region_right", // 遗留向右切区动作
    "region_up", // 遗留向上切区动作
    "region_down", // 遗留向下切区动作
];

/// 判断指定动作是否属于“格子/区域导航类”动作（此类动作长按连发速度更快）。
pub fn is_cell_like_action(act: &str) -> bool {
    matches!( // 模式匹配判断动作名称是否属于高频导航类
        act, // 待判定的动作标识符
        "cell_left" // 向左一格
            | "cell_right" // 向右一格
            | "cell_up" // 向上一格
            | "cell_down" // 向下一格
            | "cell_home" // 回到首格
            | "cell_again" // 重定位当前格
            | "prev_region" // 上一区域
            | "next_region" // 下一区域
            | "region_left" // 遗留左切区
            | "region_right" // 遗留右切区
            | "region_up" // 遗留上切区
            | "region_down" // 遗留下切区
    )
}

/// 生成包含全部动作键位的默认快捷键映射表。
pub fn default_hotkeys() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new(); // 创建有序映射表以存放所有动作的默认绑定
    for &act in ALL_HOTKEY_ACTIONS { // 遍历全部已知快捷键动作
        let def = match act { // 为核心导航动作分配开箱即用的默认按键
            "cell_left" => "left", // 默认使用方向键左
            "cell_right" => "right", // 默认使用方向键右
            "cell_up" => "up", // 默认使用方向键上
            "cell_down" => "down", // 默认使用方向键下
            "prev_region" => "prior", // 默认使用 PageUp 切换上一大区
            "next_region" => "next", // 默认使用 PageDown 切换下一大区
            _ => "", // 其余动作默认留空不绑定
        };
        m.insert(act.to_string(), def.to_string()); // 插入动作名与默认键名到映射表
    }
    m // 返回初始化完成的默认快捷键表
}

/// 规范化从配置文件读取的快捷键表，并自动完成旧版 `region_*` 键位的平滑迁移。
pub fn normalize_loaded_hotkeys(raw: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    let mut keys = default_hotkeys(); // 先以默认快捷键表作为基准，确保所有动作键存在
    if let Some(map) = raw { // 若配置中提供了原始快捷键映射
        for (k, v) in map { // 遍历配置文件中的每一条键值记录
            if keys.contains_key(k) { // 仅接受系统识别的合法动作名称
                keys.insert( // 写入规范化后的键名字符串
                    k.clone(), // 保留动作名称
                    if v.is_empty() { // 空字符串表示用户主动清空了该快捷键
                        String::new() // 保持空绑定
                    } else {
                        norm_keysym(v) // 对非空键名执行小写与别名标准化
                    },
                );
            }
        }
    }
    // 兼容旧版配置：将 region_left/right 迁移到 prev/next_region，并为缺失的 cell_* 提供回退值
    let reg_left = keys.get("region_left").cloned().unwrap_or_default(); // 提取旧版 region_left 键名
    let reg_right = keys.get("region_right").cloned().unwrap_or_default(); // 提取旧版 region_right 键名
    let reg_up = keys.get("region_up").cloned().unwrap_or_default(); // 提取旧版 region_up 键名
    let reg_down = keys.get("region_down").cloned().unwrap_or_default(); // 提取旧版 region_down 键名

    if keys.get("prev_region").map(|s| s.is_empty()).unwrap_or(true) && !reg_left.is_empty() { // 若 prev_region 未设且旧版左键有效
        keys.insert("prev_region".to_string(), reg_left.clone()); // 将旧版左切区键迁移至 prev_region
    }
    if keys.get("next_region").map(|s| s.is_empty()).unwrap_or(true) && !reg_right.is_empty() { // 若 next_region 未设且旧版右键有效
        keys.insert("next_region".to_string(), reg_right.clone()); // 将旧版右切区键迁移至 next_region
    }
    for (cell_act, legacy, fallback) in [ // 遍历四个方向格子移动键的回退规则
        ("cell_left", reg_left.as_str(), "left"), // 左移回退：优先旧版左键，否则方向左
        ("cell_right", reg_right.as_str(), "right"), // 右移回退：优先旧版右键，否则方向右
        ("cell_up", reg_up.as_str(), "up"), // 上移回退：优先旧版上键，否则方向上
        ("cell_down", reg_down.as_str(), "down"), // 下移回退：优先旧版下键，否则方向下
    ] {
        if keys.get(cell_act).map(|s| s.is_empty()).unwrap_or(true) { // 若当前格子方向键为空
            let val = if !legacy.is_empty() { legacy } else { fallback }; // 优先沿用旧版键，否则使用默认方向键
            keys.insert(cell_act.to_string(), val.to_string()); // 写回补全后的方向键
        }
    }
    for legacy_act in ["region_left", "region_right", "region_up", "region_down"] { // 清理已迁移完毕的四个遗留动作槽位
        keys.insert(legacy_act.to_string(), String::new()); // 置为空串以免后续重复触发冲突
    }
    keys // 返回完成迁移与规范化的快捷键映射表
}

/// 查询指定动作当前实际生效的键名（若映射表中为空则回退到内置默认值）。
pub fn effective_key<'a>(hotkeys: &'a BTreeMap<String, String>, act: &str) -> &'a str {
    if let Some(v) = hotkeys.get(act) { // 先从用户配置的映射表中查找
        if !v.is_empty() { // 若用户配置了非空键名
            return v.as_str(); // 直接返回用户配置的键名切片
        }
    }
    match act { // 若未配置或为空，则为关键导航动作提供内置默认回退
        "cell_left" => "left", // 默认左键
        "cell_right" => "right", // 默认右键
        "cell_up" => "up", // 默认上键
        "cell_down" => "down", // 默认下键
        "prev_region" => "prior", // 默认 PageUp
        "next_region" => "next", // 默认 PageDown
        _ => "", // 其他动作无默认键，返回空串
    }
}

/// 将任意大小写或别名的键名字符串标准化为内部统一的 keysym 格式。
pub fn norm_keysym(sym: &str) -> String {
    let s = sym.trim().to_ascii_lowercase(); // 去除首尾空白并转为 ASCII 小写
    match s.as_str() { // 将常见别名映射到统一的标准 keysym
        "kp_left" => "left".to_string(), // 小键盘左映射到标准左方向键
        "kp_right" => "right".to_string(), // 小键盘右映射到标准右方向键
        "kp_up" => "up".to_string(), // 小键盘上映射到标准上方向键
        "kp_down" => "down".to_string(), // 小键盘下映射到标准下方向键
        "kp_enter" => "return".to_string(), // 小键盘回车映射到 return
        "kp_add" => "plus".to_string(), // 小键盘加号映射到 plus
        "kp_subtract" => "minus".to_string(), // 小键盘减号映射到 minus
        "pageup" => "prior".to_string(), // PageUp 别名统一为 prior
        "pagedown" => "next".to_string(), // PageDown 别名统一为 next
        "enter" => "return".to_string(), // Enter 别名统一为 return
        "esc" => "escape".to_string(), // Esc 别名统一为 escape
        _ => s, // 其他键名直接保持小写形式
    }
}

/// 将标准 keysym 字符串转换为 Windows 虚拟键码（VK_*），未知键返回 0。
pub fn vk_of(keysym: &str) -> u16 {
    let s = norm_keysym(keysym); // 先执行键名标准化处理
    match s.as_str() { // 根据标准键名查表返回对应的 Win32 虚拟键码
        "left" => 0x25, // VK_LEFT
        "up" => 0x26, // VK_UP
        "right" => 0x27, // VK_RIGHT
        "down" => 0x28, // VK_DOWN
        "space" => 0x20, // VK_SPACE
        "tab" => 0x09, // VK_TAB
        "escape" => 0x1B, // VK_ESCAPE
        "return" => 0x0D, // VK_RETURN
        "backspace" => 0x08, // VK_BACK
        "delete" => 0x2E, // VK_DELETE
        "insert" => 0x2D, // VK_INSERT
        "home" => 0x24, // VK_HOME
        "end" => 0x23, // VK_END
        "prior" => 0x21, // VK_PRIOR (PageUp)
        "next" => 0x22, // VK_NEXT (PageDown)
        "plus" | "equal" => 0xBB, // VK_OEM_PLUS (= / +)
        "minus" => 0xBD, // VK_OEM_MINUS (- / _)
        "bracketleft" => 0xDB, // VK_OEM_4 ([)
        "bracketright" => 0xDD, // VK_OEM_6 (])
        "comma" => 0xBC, // VK_OEM_COMMA (,)
        "period" => 0xBE, // VK_OEM_PERIOD (.)
        "slash" => 0xBF, // VK_OEM_2 (/)
        "backslash" => 0xDC, // VK_OEM_5 (\)
        "semicolon" => 0xBA, // VK_OEM_1 (;)
        "apostrophe" => 0xDE, // VK_OEM_7 (')
        "grave" => 0xC0, // VK_OEM_3 (`)
        "f1" => 0x70, // VK_F1
        "f2" => 0x71, // VK_F2
        "f3" => 0x72, // VK_F3
        "f4" => 0x73, // VK_F4
        "f5" => 0x74, // VK_F5
        "f6" => 0x75, // VK_F6
        "f7" => 0x76, // VK_F7
        "f8" => 0x77, // VK_F8
        "f9" => 0x78, // VK_F9
        "f10" => 0x79, // VK_F10
        "f11" => 0x7A, // VK_F11
        "f12" => 0x7B, // VK_F12
        "numpad0" | "kp_0" => 0x60, // VK_NUMPAD0
        "numpad1" | "kp_1" => 0x61, // VK_NUMPAD1
        "numpad2" | "kp_2" => 0x62, // VK_NUMPAD2
        "numpad3" | "kp_3" => 0x63, // VK_NUMPAD3
        "numpad4" | "kp_4" => 0x64, // VK_NUMPAD4
        "numpad5" | "kp_5" => 0x65, // VK_NUMPAD5
        "numpad6" | "kp_6" => 0x66, // VK_NUMPAD6
        "numpad7" | "kp_7" => 0x67, // VK_NUMPAD7
        "numpad8" | "kp_8" => 0x68, // VK_NUMPAD8
        "numpad9" | "kp_9" => 0x69, // VK_NUMPAD9
        _ => { // 处理单个字母或数字按键（0-9、A-Z）
            let bytes = s.as_bytes(); // 获取标准化字符串的字节切片
            if bytes.len() == 1 { // 仅当长度为 1 个 ASCII 字节时尝试映射
                let b = bytes[0].to_ascii_uppercase(); // 转为大写 ASCII 码（与 Win32 字母/数字 VK 一致）
                if b.is_ascii_alphanumeric() { // 校验是否为 0-9 或 A-Z
                    return b as u16; // 直接返回对应虚拟键码
                }
            }
            0 // 无法识别的键名返回 0（无效键码）
        }
    }
}

/// 将内部 keysym 转换为面向用户界面的友好显示文本（如方向箭头、PageUp、小键盘等）。
pub fn pretty_key(keysym: &str) -> String {
    let s = norm_keysym(keysym); // 先标准化输入键名
    if s.is_empty() { // 若键名为空
        return String::new(); // 返回空字符串
    }
    match s.as_str() { // 映射常见特殊键到易读标签
        "left" => "←".to_string(), // 左箭头符号
        "right" => "→".to_string(), // 右箭头符号
        "up" => "↑".to_string(), // 上箭头符号
        "down" => "↓".to_string(), // 下箭头符号
        "prior" => "PageUp".to_string(), // 上翻页键显示名
        "next" => "PageDown".to_string(), // 下翻页键显示名
        "return" => "Enter".to_string(), // 回车键显示名
        "escape" => "Esc".to_string(), // 退出键显示名
        "bracketleft" => "[".to_string(), // 左中括号显示
        "bracketright" => "]".to_string(), // 右中括号显示
        "numpad0" | "kp_0" => "小键盘0".to_string(), // 小键盘 0 显示名
        "numpad1" | "kp_1" => "小键盘1".to_string(), // 小键盘 1 显示名
        "numpad2" | "kp_2" => "小键盘2".to_string(), // 小键盘 2 显示名
        "numpad3" | "kp_3" => "小键盘3".to_string(), // 小键盘 3 显示名
        "numpad4" | "kp_4" => "小键盘4".to_string(), // 小键盘 4 显示名
        "numpad5" | "kp_5" => "小键盘5".to_string(), // 小键盘 5 显示名
        "numpad6" | "kp_6" => "小键盘6".to_string(), // 小键盘 6 显示名
        "numpad7" | "kp_7" => "小键盘7".to_string(), // 小键盘 7 显示名
        "numpad8" | "kp_8" => "小键盘8".to_string(), // 小键盘 8 显示名
        "numpad9" | "kp_9" => "小键盘9".to_string(), // 小键盘 9 显示名
        _ => { // 其余功能键与单字符键的格式化处理
            if s.starts_with('f') && s[1..].chars().all(|c| c.is_ascii_digit()) && s.len() > 1 { // 匹配 F1~F12 等功能键
                s.to_ascii_uppercase() // 转为大写（如 F1）
            } else if s.len() == 1 { // 匹配单字符字母或数字键
                s.to_ascii_uppercase() // 转为大写显示（如 A）
            } else {
                s // 其他键名直接原样输出
            }
        }
    }
}

/// 获取指定快捷键动作在对话框中展示的完整国际化标题。
pub fn hotkey_action_title(lang: UiLang, act: &str) -> &'static str {
    match act { // 将动作名映射到完整多语言翻译键
        "toggle_mouse" => tr(lang, "hk_full_toggle_mouse"), // 开/关移鼠
        "toggle_overlay" => tr(lang, "hk_full_toggle_overlay"), // 开/关屏幕辅助线
        "toggle_global_lock" => tr(lang, "hk_full_toggle_global_lock"), // 全局锁定
        "prev_region" => tr(lang, "hk_prev_region"), // 上个区域
        "next_region" => tr(lang, "hk_next_region"), // 下个区域
        "cell_left" => tr(lang, "hk_cell_left"), // 朝左一格
        "cell_right" => tr(lang, "hk_cell_right"), // 朝右一格
        "cell_up" => tr(lang, "hk_cell_up"), // 朝上一格
        "cell_down" => tr(lang, "hk_cell_down"), // 朝下一格
        "prev_layout" => tr(lang, "hk_prev_layout"), // 上一界面
        "next_layout" => tr(lang, "hk_next_layout"), // 下一界面
        "cell_home" => tr(lang, "hk_cell_home"), // 回到当前区第1格
        "cell_again" => tr(lang, "hk_cell_again"), // 再移到当前格
        _ => "?", // 未知动作返回占位问号
    }
}

/// 获取指定快捷键动作在底部快捷栏中展示的简短国际化标题。
pub fn hotkey_short_title(lang: UiLang, act: &str) -> &'static str {
    match act { // 将动作名映射到精简多语言翻译键
        "toggle_mouse" => tr(lang, "hk_toggle_mouse"), // 激活
        "toggle_overlay" => tr(lang, "hk_toggle_overlay"), // 辅助线
        "toggle_global_lock" => tr(lang, "hk_toggle_global_lock"), // 全局锁
        "prev_region" => tr(lang, "hk_prev_region"), // 上个区域
        "next_region" => tr(lang, "hk_next_region"), // 下个区域
        "cell_left" => tr(lang, "hk_cell_left"), // 朝左一格
        "cell_right" => tr(lang, "hk_cell_right"), // 朝右一格
        "cell_up" => tr(lang, "hk_cell_up"), // 朝上一格
        "cell_down" => tr(lang, "hk_cell_down"), // 朝下一格
        "prev_layout" => tr(lang, "hk_prev_layout"), // 上一界面
        "next_layout" => tr(lang, "hk_next_layout"), // 下一界面
        "cell_home" => tr(lang, "hk_cell_home"), // 回到当前区第1格
        "cell_again" => tr(lang, "hk_cell_again"), // 再移到当前格
        _ => "?", // 未知动作返回占位问号
    }
}

/// 将 `egui::Key` 枚举转换为内部标准 keysym 字符串（仅在启用 `gui` 特性时编译）。
#[cfg(feature = "gui")] // 无头 SDK 模式（关闭 gui 特性）下完全排除对 egui 的依赖
pub fn egui_key_to_keysym(key: egui::Key) -> Option<&'static str> {
    use egui::Key; // 引入 egui 键位枚举以简化模式匹配书写
    Some(match key { // 将受支持的 egui 键位逐一映射到标准 keysym
        Key::ArrowLeft => "left", // 左方向键
        Key::ArrowRight => "right", // 右方向键
        Key::ArrowUp => "up", // 上方向键
        Key::ArrowDown => "down", // 下方向键
        Key::Space => "space", // 空格键
        Key::Tab => "tab", // Tab 键
        Key::Escape => "escape", // Esc 键
        Key::Enter => "return", // 回车键
        Key::Backspace => "backspace", // 退格键
        Key::Delete => "delete", // 删除键
        Key::Insert => "insert", // 插入键
        Key::Home => "home", // Home 键
        Key::End => "end", // End 键
        Key::PageUp => "prior", // PageUp 键
        Key::PageDown => "next", // PageDown 键
        Key::Plus | Key::Equals => "equal", // 加号/等号键
        Key::Minus => "minus", // 减号键
        Key::OpenBracket => "bracketleft", // 左中括号键
        Key::CloseBracket => "bracketright", // 右中括号键
        Key::Comma => "comma", // 逗号键
        Key::Period => "period", // 句号键
        Key::Slash => "slash", // 斜杠键
        Key::Backslash => "backslash", // 反斜杠键
        Key::Semicolon => "semicolon", // 分号键
        Key::Quote => "apostrophe", // 单引号键
        Key::Backtick => "grave", // 反引号键
        Key::F1 => "f1", // 功能键 F1
        Key::F2 => "f2", // 功能键 F2
        Key::F3 => "f3", // 功能键 F3
        Key::F4 => "f4", // 功能键 F4
        Key::F5 => "f5", // 功能键 F5
        Key::F6 => "f6", // 功能键 F6
        Key::F7 => "f7", // 功能键 F7
        Key::F8 => "f8", // 功能键 F8
        Key::F9 => "f9", // 功能键 F9
        Key::F10 => "f10", // 功能键 F10
        Key::F11 => "f11", // 功能键 F11
        Key::F12 => "f12", // 功能键 F12
        Key::Num0 => "0", // 主键盘数字 0
        Key::Num1 => "1", // 主键盘数字 1
        Key::Num2 => "2", // 主键盘数字 2
        Key::Num3 => "3", // 主键盘数字 3
        Key::Num4 => "4", // 主键盘数字 4
        Key::Num5 => "5", // 主键盘数字 5
        Key::Num6 => "6", // 主键盘数字 6
        Key::Num7 => "7", // 主键盘数字 7
        Key::Num8 => "8", // 主键盘数字 8
        Key::Num9 => "9", // 主键盘数字 9
        Key::A => "a", // 字母键 A
        Key::B => "b", // 字母键 B
        Key::C => "c", // 字母键 C
        Key::D => "d", // 字母键 D
        Key::E => "e", // 字母键 E
        Key::F => "f", // 字母键 F
        Key::G => "g", // 字母键 G
        Key::H => "h", // 字母键 H
        Key::I => "i", // 字母键 I
        Key::J => "j", // 字母键 J
        Key::K => "k", // 字母键 K
        Key::L => "l", // 字母键 L
        Key::M => "m", // 字母键 M
        Key::N => "n", // 字母键 N
        Key::O => "o", // 字母键 O
        Key::P => "p", // 字母键 P
        Key::Q => "q", // 字母键 Q
        Key::R => "r", // 字母键 R
        Key::S => "s", // 字母键 S
        Key::T => "t", // 字母键 T
        Key::U => "u", // 字母键 U
        Key::V => "v", // 字母键 V
        Key::W => "w", // 字母键 W
        Key::X => "x", // 字母键 X
        Key::Y => "y", // 字母键 Y
        Key::Z => "z", // 字母键 Z
        _ => return None, // 不支持的按键返回 None
    })
}

/// 将 Windows 虚拟键码（VK_*）反向转换为标准 keysym 字符串。
pub fn vk_to_keysym(vk: u16) -> Option<String> {
    Some(match vk { // 匹配已知的 Win32 虚拟键码区间与常量
        0x25 => "left".into(), // VK_LEFT -> left
        0x26 => "up".into(), // VK_UP -> up
        0x27 => "right".into(), // VK_RIGHT -> right
        0x28 => "down".into(), // VK_DOWN -> down
        0x20 => "space".into(), // VK_SPACE -> space
        0x09 => "tab".into(), // VK_TAB -> tab
        0x1B => "escape".into(), // VK_ESCAPE -> escape
        0x0D => "return".into(), // VK_RETURN -> return
        0x08 => "backspace".into(), // VK_BACK -> backspace
        0x2E => "delete".into(), // VK_DELETE -> delete
        0x2D => "insert".into(), // VK_INSERT -> insert
        0x24 => "home".into(), // VK_HOME -> home
        0x23 => "end".into(), // VK_END -> end
        0x21 => "prior".into(), // VK_PRIOR -> prior
        0x22 => "next".into(), // VK_NEXT -> next
        0xBB => "equal".into(), // VK_OEM_PLUS -> equal
        0xBD => "minus".into(), // VK_OEM_MINUS -> minus
        0xDB => "bracketleft".into(), // VK_OEM_4 -> bracketleft
        0xDD => "bracketright".into(), // VK_OEM_6 -> bracketright
        0xBC => "comma".into(), // VK_OEM_COMMA -> comma
        0xBE => "period".into(), // VK_OEM_PERIOD -> period
        0xBF => "slash".into(), // VK_OEM_2 -> slash
        0xDC => "backslash".into(), // VK_OEM_5 -> backslash
        0xBA => "semicolon".into(), // VK_OEM_1 -> semicolon
        0xDE => "apostrophe".into(), // VK_OEM_7 -> apostrophe
        0xC0 => "grave".into(), // VK_OEM_3 -> grave
        0x70..=0x7B => format!("f{}", vk - 0x6F), // F1~F12 区间映射为 "f1"~"f12"
        0x60..=0x69 => format!("numpad{}", vk - 0x60), // 小键盘 0~9 区间映射为 "numpad0"~"numpad9"
        0x30..=0x39 => ((vk as u8) as char).to_string(), // 主键盘数字 0~9 转为对应单字符字符串
        0x41..=0x5A => ((vk as u8) as char).to_ascii_lowercase().to_string(), // 字母 A~Z 转为小写单字符字符串
        _ => return None, // 未收录的键码返回 None
    })
}
