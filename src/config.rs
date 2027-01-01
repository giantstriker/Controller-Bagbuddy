//! 配置文件持久化与多游戏方案管理模块：负责目录解析、迁移旧配置及读写 JSON 档案。

use crate::keys::{default_hotkeys, norm_keysym, normalize_loaded_hotkeys}; // 导入默认热键、键名规范化与旧热键迁移函数
use crate::model::{Layout, ProfileConfig, Region}; // 导入布局、完整配置档案与区域模型
use serde::{Deserialize, Serialize}; // 导入 Serde 序列化与反序列化派生宏
use std::collections::BTreeMap; // 导入有序映射表以存储快捷键配置
use std::fs; // 导入文件系统读写模块
use std::path::{Path, PathBuf}; // 导入路径切片与拥有所有权的路径缓冲类型

/// 默认配置方案名称常量（对应 `configs/default.json`）。
pub const DEFAULT_CONFIG_NAME: &str = "default"; // 默认配置文件基名

/// `active_config.json` 文件的反序列化/序列化结构。
#[derive(Debug, Serialize, Deserialize)] // 派生调试打印及 JSON 序列化能力
struct ActiveConfigFile {
    active: String, // 当前处于激活状态的配置名称
}

/// 解析应用程序的数据根目录（`APP_DIR`）：
/// - 正式部署运行时始终使用可执行文件所在目录（与旧版打包行为保持一致）。
/// - 开发阶段通过 `cargo run` 从 `target/debug` 或 `target/release` 启动时，若当前工作目录包含
///   `configs/` 或 `active_config.json`，则直接使用工作目录以便直接读写仓库内配置。
pub fn runtime_app_dir() -> PathBuf {
    let exe_dir = std::env::current_exe() // 获取当前可执行文件的完整路径
        .ok() // 忽略可能的系统调用错误转为 Option
        .and_then(|p| p.parent().map(|d| d.to_path_buf())); // 提取可执行文件所在的父目录

    if let Some(ref ed) = exe_dir { // 若成功解析到可执行文件目录
        let ed_str = ed.to_string_lossy().replace('\\', "/"); // 将路径统一转为正斜杠字符串以便跨平台匹配
        let in_cargo_target = ed_str.contains("/target/debug") || ed_str.contains("/target/release"); // 判断是否位于 Cargo 构建产物目录下
        if in_cargo_target { // 仅在开发构建目录运行时启用工作目录回退检查
            if let Ok(cwd) = std::env::current_dir() { // 读取进程当前工作目录
                if cwd.join("configs").is_dir() || cwd.join("active_config.json").is_file() { // 若工作目录已有配置文件或配置目录
                    return cwd; // 返回工作目录作为应用数据目录
                }
            }
        }
        return ed.clone(); // 默认返回可执行文件所在目录
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")) // 兜底返回当前工作目录或相对当前目录 "."
}

/// 将用户输入的配置名称清洗为安全的文件名（替换非法路径字符并修剪首尾点与空白）。
pub fn safe_config_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len()); // 预分配与输入等长的输出字符串缓冲
    for ch in name.trim().chars() { // 去除首尾空白后逐字符遍历
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { // 检查是否为 Windows/POSIX 非法文件名字符
            out.push('_'); // 将非法字符替换为下划线
        } else {
            out.push(ch); // 合法字符原样保留
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '.' || c.is_whitespace()); // 去除首尾的点号与残留空白防止隐藏文件或相对路径穿越
    if trimmed.is_empty() { // 若清洗结果为空字符串
        DEFAULT_CONFIG_NAME.to_string() // 回退为默认配置名 "default"
    } else {
        trimmed.to_string() // 返回安全合法的配置名称
    }
}

/// 返回存放多游戏配置 JSON 文件的 `configs/` 目录路径。
pub fn configs_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("configs") // 在应用根目录下拼接 configs 子目录
}

/// 返回指定配置名称对应的完整 `.json` 文件路径。
pub fn config_path(app_dir: &Path, name: &str) -> PathBuf {
    configs_dir(app_dir).join(format!("{}.json", safe_config_name(name))) // 清洗配置名后拼接 .json 扩展名
}

/// 返回记录当前激活配置名的 `active_config.json` 文件路径。
pub fn active_config_file(app_dir: &Path) -> PathBuf {
    app_dir.join("active_config.json") // 拼接根目录下的 active_config.json
}

/// 返回旧版遗留的独立快捷键文件 `hotkeys.json` 路径。
pub fn legacy_hotkeys_file(app_dir: &Path) -> PathBuf {
    app_dir.join("hotkeys.json") // 拼接根目录下的 hotkeys.json
}

/// 返回旧版遗留的单一布局文件 `layouts.json` 路径。
pub fn legacy_layouts_file(app_dir: &Path) -> PathBuf {
    app_dir.join("layouts.json") // 拼接根目录下的 layouts.json
}

/// 列出 `configs/` 目录下所有可用配置的名称列表（按字典序排序，若为空则返回 `[default]`）。
pub fn list_config_names(app_dir: &Path) -> Vec<String> {
    let dir = configs_dir(app_dir); // 定位 configs 目录
    let _ = fs::create_dir_all(&dir); // 确保 configs 目录存在（忽略已存在等错误）
    let mut names = Vec::new(); // 初始化存放配置名的数组
    if let Ok(entries) = fs::read_dir(&dir) { // 读取 configs 目录下的所有条目
        for entry in entries.flatten() { // 遍历可正常读取的目录项
            let path = entry.path(); // 获取条目的完整路径
            if path.is_file() { // 仅处理普通文件
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) { // 提取文件扩展名并转为 UTF-8 字符串
                    if ext.eq_ignore_ascii_case("json") { // 忽略大小写判断是否为 .json 文件
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) { // 提取不含扩展名的文件名主干
                            names.push(stem.to_string()); // 加入可用配置列表
                        }
                    }
                }
            }
        }
    }
    names.sort(); // 按字母顺序排序以便界面稳定展示
    if names.is_empty() { // 若目录下尚无任何配置文件
        names.push(DEFAULT_CONFIG_NAME.to_string()); // 保证至少包含默认配置名
    }
    names // 返回排序后的配置名称列表
}

/// 从 `active_config.json` 读取当前激活的配置名（兼容对象格式与纯字符串格式）。
pub fn read_active_config_name(app_dir: &Path) -> String {
    let path = active_config_file(app_dir); // 获取 active_config.json 路径
    if let Ok(text) = fs::read_to_string(path) { // 尝试读取文件内容为字符串
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) { // 解析为通用 JSON 值以兼容不同版本格式
            if let Some(s) = val.get("active").and_then(|v| v.as_str()) { // 标准格式：{"active": "名称"}
                return safe_config_name(s); // 清洗后返回配置名
            }
            if let Some(s) = val.as_str() { // 兼容极简格式：顶层直接是一个 JSON 字符串
                return safe_config_name(s); // 清洗后返回配置名
            }
        }
    }
    DEFAULT_CONFIG_NAME.to_string() // 文件缺失或格式无效时回退为 "default"
}

/// 将当前激活的配置名写入 `active_config.json`。
pub fn write_active_config_name(app_dir: &Path, name: &str) {
    let safe = safe_config_name(name); // 对待写入的配置名进行安全清洗
    let data = ActiveConfigFile { active: safe }; // 构造序列化结构体
    if let Ok(text) = serde_json::to_string_pretty(&data) { // 格式化为美观的多行 JSON 文本
        let _ = fs::write(active_config_file(app_dir), text); // 写入磁盘并忽略非关键 I/O 失败
    }
}

/// 读取旧版 `hotkeys.json` 并规范化；文件不存在或解析失败时返回默认快捷键映射。
pub fn load_legacy_hotkeys(app_dir: &Path) -> BTreeMap<String, String> {
    let path = legacy_hotkeys_file(app_dir); // 定位根目录下的 hotkeys.json
    if let Ok(text) = fs::read_to_string(path) { // 尝试读取文件内容
        if let Ok(raw) = serde_json::from_str::<BTreeMap<String, String>>(&text) { // 反序列化为字符串键值表
            return normalize_loaded_hotkeys(Some(&raw)); // 执行兼容迁移与键名规范化后返回
        }
    }
    default_hotkeys() // 未找到或解析失败时返回内置默认快捷键表
}

/// 同步保存一份快捷键到旧版 `hotkeys.json` 以保持向下兼容性。
pub fn save_legacy_hotkeys(app_dir: &Path, hotkeys: &BTreeMap<String, String>) {
    if let Ok(text) = serde_json::to_string_pretty(hotkeys) { // 将快捷键表序列化为格式化 JSON
        let _ = fs::write(legacy_hotkeys_file(app_dir), text); // 写入 hotkeys.json 并忽略非致命写入错误
    }
}

/// 仅当 `configs/` 目录中目前没有任何 `.json` 文件时，将旧版 `layouts.json` 与 `hotkeys.json`
/// 自动迁移生成为 `configs/default.json`。
pub fn ensure_configs_migrated(app_dir: &Path) {
    let dir = configs_dir(app_dir); // 定位 configs 目录
    let _ = fs::create_dir_all(&dir); // 若目录不存在则自动创建

    let has_existing = fs::read_dir(&dir) // 检查 configs 目录下是否已有任意 .json 配置文件
        .ok() // 转为 Option
        .map(|it| { // 遍历目录迭代器检测是否存在 json 文件
            it.flatten().any(|e| { // 只要存在一个扩展名为 json 的条目即为 true
                e.path() // 获取条目路径
                    .extension() // 提取扩展名
                    .and_then(|x| x.to_str()) // 转为 UTF-8 字符串切片
                    .map(|x| x.eq_ignore_ascii_case("json")) // 忽略大小写匹配 "json"
                    .unwrap_or(false) // 无扩展名视为 false
            })
        })
        .unwrap_or(false); // 读取目录失败视为尚无配置文件

    if has_existing { // 若已存在现代配置文件，则不执行迁移直接返回
        return; // 保持现有配置不被覆盖
    }

    let mut hotkeys = load_legacy_hotkeys(app_dir); // 先读取旧版 hotkeys.json 作为热键初值
    let mut layouts: Vec<Layout> = Vec::new(); // 初始化待迁移的布局列表
    let mut cross_region = false; // 初始化跨区域移动开关为关闭

    let legacy_path = legacy_layouts_file(app_dir); // 定位旧版 layouts.json 路径
    if legacy_path.is_file() { // 若旧版 layouts.json 文件存在
        if let Ok(text) = fs::read_to_string(&legacy_path) { // 读取旧版布局文件内容
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) { // 解析为通用 JSON 值兼容多种历史结构
                if let Some(obj) = val.as_object() { // 情况一：顶层为 JSON 对象（含 layouts/hotkeys/cross_region）
                    if let Some(arr) = obj.get("layouts") { // 尝试提取 layouts 字段
                        if let Ok(parsed) = serde_json::from_value::<Vec<Layout>>(arr.clone()) { // 反序列化布局数组
                            layouts = parsed; // 保存解析出的布局列表
                        }
                    }
                    if let Some(hk_val) = obj.get("hotkeys") { // 尝试提取内嵌的 hotkeys 字段
                        if let Ok(raw_hk) =
                            serde_json::from_value::<BTreeMap<String, String>>(hk_val.clone()) // 反序列化快捷键表
                        {
                            let mut merged = default_hotkeys(); // 以默认热键为底表合并
                            for (k, v) in raw_hk { // 遍历每条旧快捷键
                                if merged.contains_key(&k) { // 仅保留受支持的动作键
                                    merged.insert( // 写入规范化后的键名
                                        k, // 动作键名
                                        if v.is_empty() { // 空串代表清空
                                            String::new() // 保持空串
                                        } else {
                                            norm_keysym(&v) // 标准化按键符号
                                        },
                                    );
                                }
                            }
                            hotkeys = merged; // 用合并后的热键覆盖初值
                        }
                    }
                    if let Some(cr) = obj.get("cross_region").and_then(|v| v.as_bool()) { // 尝试提取跨区域开关标志
                        cross_region = cr; // 应用旧配置中的跨区域设置
                    }
                } else if val.is_array() { // 情况二：更早期的顶层纯布局数组格式
                    if let Ok(parsed) = serde_json::from_value::<Vec<Layout>>(val) { // 直接按 Vec<Layout> 反序列化
                        layouts = parsed; // 保存解析出的布局列表
                    }
                }
            }
        }
    }

    if layouts.is_empty() { // 若旧文件不存在或解析结果为空，则创建一个默认背包界面
        layouts.push(Layout { // 构造初始默认布局
            name: "背包".to_string(), // 默认界面名“背包”
            switch_key: String::new(), // 默认未绑定专属切换键
            res_w: "1920".to_string(), // 默认目标分辨率宽 1920
            res_h: "1080".to_string(), // 默认目标分辨率高 1080
            regions: vec![Region::default()], // 默认包含一个标准大区
            feature_points: Vec::new(), // 默认不设特征点
        });
    }

    let profile = ProfileConfig { // 组装完整的配置档案对象
        layouts, // 迁移后的布局列表
        hotkeys, // 迁移后的快捷键表
        cross_region, // 跨区域移动开关
    }
    .normalized(); // 执行完整性校验与数据规范化

    let dest = config_path(app_dir, DEFAULT_CONFIG_NAME); // 目标路径为 configs/default.json
    if let Ok(text) = serde_json::to_string_pretty(&profile) { // 序列化为可读的 JSON 文本
        let _ = fs::write(dest, text); // 写入默认配置文件
    }
    write_active_config_name(app_dir, DEFAULT_CONFIG_NAME); // 将默认配置记为当前激活配置
}

/// 按名称从 `configs/` 目录加载并规范化指定配置档案。
pub fn load_profile(app_dir: &Path, name: &str) -> Result<ProfileConfig, String> {
    let path = config_path(app_dir, name); // 计算对应配置文件的完整路径
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?; // 读取文件内容，失败时返回错误描述
    let parsed: ProfileConfig = serde_json::from_str(&text).map_err(|e| e.to_string())?; // 反序列化 JSON 为 ProfileConfig
    Ok(parsed.normalized()) // 规范化后返回完整配置档案
}

/// 启动时加载当前激活的配置档案：先确保旧配置迁移，若激活配置丢失则自动回退到首个可用配置。
pub fn load_active_profile(app_dir: &Path) -> (String, ProfileConfig) {
    ensure_configs_migrated(app_dir); // 首次运行或无配置时执行迁移与初始化
    let mut name = read_active_config_name(app_dir); // 读取上次记录的激活配置名
    let mut path = config_path(app_dir, &name); // 计算该配置文件的预期路径
    if !path.is_file() { // 若该配置文件已被外部删除或不存在
        let names = list_config_names(app_dir); // 扫描目录下剩余的可用配置列表
        name = names // 选取列表中的第一个配置作为回退目标
            .into_iter() // 转为所有权迭代器
            .next() // 取首个元素
            .unwrap_or_else(|| DEFAULT_CONFIG_NAME.to_string()); // 极端情况下回退为 "default"
        path = config_path(app_dir, &name); // 重新计算回退后的配置文件路径
    }
    let profile = if let Ok(text) = fs::read_to_string(&path) { // 尝试读取配置文件文本
        serde_json::from_str::<ProfileConfig>(&text) // 尝试解析为 ProfileConfig
            .map(|p| p.normalized()) // 解析成功则执行规范化
            .unwrap_or_else(|_| ProfileConfig::default()) // JSON 损坏时安全回退为内置默认配置
    } else {
        ProfileConfig::default() // 文件无法读取时返回内置默认配置
    };
    write_active_config_name(app_dir, &name); // 写回最终确定的激活配置名保持一致
    (name, profile) // 返回 (当前激活配置名, 配置内容)
}

/// 将配置档案持久化保存到 `configs/<name>.json`，并同步更新旧版 `hotkeys.json` 与 `active_config.json`。
pub fn save_profile(app_dir: &Path, name: &str, profile: &ProfileConfig) -> Result<(), String> {
    let dir = configs_dir(app_dir); // 定位 configs 目录
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?; // 确保目录存在
    let safe = safe_config_name(name); // 对配置名执行安全文件名清洗
    let path = config_path(app_dir, &safe); // 拼接最终目标文件路径
    let text = serde_json::to_string_pretty(profile).map_err(|e| e.to_string())?; // 序列化为带缩进的 JSON 字符串
    fs::write(&path, text).map_err(|e| e.to_string())?; // 将 JSON 内容写入磁盘文件
    save_legacy_hotkeys(app_dir, &profile.hotkeys); // 同步保存一份热键至根目录 hotkeys.json
    write_active_config_name(app_dir, &safe); // 更新当前激活配置记录
    Ok(()) // 全部写入成功
}

/// 删除 `configs/` 目录下指定名称的配置文件（若文件不存在则静默成功）。
pub fn delete_profile(app_dir: &Path, name: &str) -> Result<(), String> {
    let path = config_path(app_dir, name); // 计算待删除配置文件路径
    if path.is_file() { // 仅当文件实际存在时执行删除操作
        fs::remove_file(&path).map_err(|e| e.to_string())?; // 删除文件并将 I/O 错误转为字符串
    }
    Ok(()) // 返回删除成功
}
