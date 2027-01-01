//! 国际化（i18n）与界面语言持久化模块：提供中英文双语字典及模板参数插值。

use serde::{Deserialize, Serialize}; // 导入 Serde 序列化与反序列化特征
use std::fs; // 导入文件系统读写模块
use std::path::Path; // 导入路径切片类型

/// 支持的界面语言枚举（简体中文 / 英文）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)] // 派生调试打印、值复制与相等比较能力
pub enum UiLang {
    Zh, // 简体中文界面
    En, // 英文界面
}

impl UiLang {
    /// 将语言枚举转换为持久化用的小写语言代码字符串（`"zh"` 或 `"en"`）。
    pub fn as_str(self) -> &'static str {
        match self { // 匹配语言变体返回对应短码
            UiLang::Zh => "zh", // 中文短码
            UiLang::En => "en", // 英文短码
        }
    }

    /// 在中文与英文之间来回切换语言。
    pub fn toggle(self) -> Self {
        match self { // 反转当前语言枚举值
            UiLang::Zh => UiLang::En, // 中文切换为英文
            UiLang::En => UiLang::Zh, // 英文切换为中文
        }
    }

    /// 容错地从字符串解析语言枚举（忽略大小写识别 `"en"`，其余均默认回退为中文）。
    pub fn from_str_lossy(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("en") { // 去空白后不区分大小写匹配 "en"
            UiLang::En // 返回英文
        } else {
            UiLang::Zh // 其余情况默认返回简体中文
        }
    }
}

/// `ui_lang.json` 持久化文件的 JSON 映射结构。
#[derive(Debug, Serialize, Deserialize)] // 派生调试打印与 JSON 序列化能力
struct UiLangFile {
    lang: String, // 持久化保存的语言代码（"zh" / "en"）
}

/// 从应用目录的 `ui_lang.json` 读取用户上次选择的界面语言；失败时默认返回中文。
pub fn load_ui_lang(app_dir: &Path) -> UiLang {
    let path = app_dir.join("ui_lang.json"); // 拼接语言配置文件路径
    if let Ok(content) = fs::read_to_string(path) { // 尝试读取文件文本
        if let Ok(parsed) = serde_json::from_str::<UiLangFile>(&content) { // 尝试解析 JSON 结构
            return UiLang::from_str_lossy(&parsed.lang); // 容错转换并返回读取到的语言
        }
    }
    UiLang::Zh // 文件缺失或损坏时默认使用简体中文
}

/// 将当前界面语言写入应用目录下的 `ui_lang.json`。
pub fn save_ui_lang(app_dir: &Path, lang: UiLang) {
    let path = app_dir.join("ui_lang.json"); // 拼接语言配置文件路径
    let data = UiLangFile { // 构造待写入的序列化对象
        lang: lang.as_str().to_string(), // 转为字符串代码保存
    };
    if let Ok(text) = serde_json::to_string_pretty(&data) { // 序列化为带缩进的 JSON 文本
        let _ = fs::write(path, text); // 写入磁盘并忽略非关键 I/O 错误
    }
}

/// 按指定语言查找静态翻译文本：英文缺失时回退中文，仍缺失时直接返回原键名。
pub fn tr(lang: UiLang, key: &'static str) -> &'static str {
    match lang { // 根据目标语言路由到对应的字典查找函数
        UiLang::Zh => tr_zh(key).unwrap_or(key), // 中文直接查中文表，缺省返回键名
        UiLang::En => tr_en(key).or_else(|| tr_zh(key)).unwrap_or(key), // 英文先查英文表，缺失则回退中文表，再缺失返回键名
    }
}

/// 按指定语言查找翻译模板并将 `{name}` 占位符依次替换为给定参数值。
pub fn tr_fmt(lang: UiLang, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = tr(lang, key).to_string(); // 获取翻译模板并转为可变 String
    for (k, v) in args { // 遍历所有占位符键值对
        let needle = format!("{{{k}}}"); // 拼装形如 "{name}" 的占位符模式
        s = s.replace(&needle, v); // 将模板中的所有匹配占位符替换为实际值
    }
    s // 返回插值完成后的最终展示文本
}

/// 全量国际化翻译键清单（用于单元测试校验中英文字典覆盖完整性）。
pub const ALL_I18N_KEYS: &[&str] = &[
    "open_screenshot", // 打开截图按钮键
    "paste_screenshot", // 粘贴截图按钮键
    "global_lock", // 全局锁定复选框键
    "overlay_off", // 屏幕辅助线关闭状态键
    "overlay_on", // 屏幕辅助线开启状态键
    "layouts_title", // 背包界面列表标题键
    "regions_title", // 当前界面大区列表标题键
    "add_layout", // 新增界面按钮键
    "add_region", // 新增大区按钮键
    "copy", // 复制按钮键
    "delete", // 删除按钮键
    "layout_name", // 界面名称标签键
    "region_name", // 大区名称标签键
    "cols", // 列数标签键
    "rows", // 行数标签键
    "cell_wh_auto", // 格子宽高自动计算说明键
    "width", // 宽度标签键
    "height", // 高度标签键
    "cell_center", // 格子中心落点选项键
    "topleft", // 左上角落点选项键
    "resize_from_cells", // 按格子尺寸重算大区按钮键
    "cross_region", // 跨区域移动开关说明键
    "save", // 保存按钮键
    "copy_json", // 复制 JSON 按钮键
    "export", // 导出按钮键
    "config_title", // 配置文件区域标题键
    "current", // 当前配置标签键
    "switch_config", // 切换配置按钮键
    "new", // 新建配置按钮键
    "save_as", // 另存为配置按钮键
    "activate", // 激活界面按钮键
    "draw_border", // 同时绘制界面边框选项键
    "resolution", // 目标分辨率标签键
    "use_image_res", // 使用截图尺寸按钮键
    "hotkeys_title", // 快捷键栏标题与提示键
    "lang_btn", // 中英文切换按钮键
    "color_btn", // 特征点取色按钮键
    "lock", // 区域锁定标签键
    "unset", // 未设置快捷键占位键
    "mouse_off", // 移鼠关闭状态键
    "mouse_on", // 移鼠开启状态键
    "active_off", // 未激活状态徽章键
    "active_on", // 已激活状态徽章键
    "status_load", // 初始状态提示加载截图键
    "hk_toggle_mouse", // 简短热键名：激活移鼠
    "hk_toggle_overlay", // 简短热键名：辅助线
    "hk_toggle_global_lock", // 简短热键名：全局锁
    "hk_prev_region", // 热键名：上个区域
    "hk_next_region", // 热键名：下个区域
    "hk_cell_left", // 热键名：朝左一格
    "hk_cell_right", // 热键名：朝右一格
    "hk_cell_up", // 热键名：朝上一格
    "hk_cell_down", // 热键名：朝下一格
    "hk_prev_layout", // 热键名：上一界面
    "hk_next_layout", // 热键名：下一界面
    "hk_cell_home", // 热键名：回到当前区第 1 格
    "hk_cell_again", // 热键名：再移到当前格
    "hk_full_toggle_mouse", // 完整热键名：开/关移鼠
    "hk_full_toggle_overlay", // 完整热键名：开/关屏幕辅助线
    "hk_full_toggle_global_lock", // 完整热键名：全局锁定
    "tip", // 提示弹窗标题键
    "confirm", // 确认弹窗标题键
    "cancel", // 取消按钮键
    "ok", // 确定按钮键
    "yes", // 是按钮键
    "no", // 否按钮键
    "error", // 错误弹窗标题键
    "press_key", // 等待按键提示键
    "fp_title", // 特征点取色窗口标题键
    "fp_tip", // 特征点取色用法说明键
    "fp_tol", // 特征点颜色容差标签键
    "fp_tol_hint", // 特征点颜色容差建议提示键
    "fp_start", // 开始点选按钮键
    "fp_stop", // 停止点选按钮键
    "fp_del_sel", // 删除选中特征点按钮键
    "fp_clear", // 清空全部特征点按钮键
    "fp_save", // 保存并开启特征点按钮键
    "fp_no_img", // 无截图不可点选提示键
    "fp_need_img", // 点选前需要截图提示键
    "fp_clear_confirm", // 清空特征点确认文案键
    "fp_picking", // 正在画布点选特征点提示键
    "fp_saved", // 特征点保存成功状态键
    "fp_cleared", // 特征点已清空状态键
    "fp_added", // 新增特征点成功状态键
    "hk_dlg_title", // 快捷键设置对话框标题键
    "hk_dlg_tip", // 快捷键设置对话框提示键
    "hk_dlg_change", // 快捷键更改按钮键
    "hk_dlg_reset", // 恢复默认快捷键按钮键
    "hk_dlg_section_cell", // 格子移鼠热键分组标题键
    "hk_dlg_section_layout", // 各界面专属切换键分组标题键
    "hk_dlg_switch_to", // 切换到指定界面模板键
    "hk_dlg_unset", // 对话框未设置热键占位键
    "switcher_title", // 界面切换小窗标题键
    "switcher_tip", // 界面切换小窗提示键
    "lock_need_global_off_chk", // 全局锁定提示先取消复选框键
    "lock_need_global_off", // 全局锁定提示先解除锁定键
    "lock_on", // 全局锁定已开启状态键
    "lock_off", // 全局解锁状态键
    "overlay_status_on", // 屏幕辅助线开启状态键
    "overlay_status_off", // 屏幕辅助线关闭状态键
    "mouse_status_on", // 移鼠开启状态键
    "mouse_status_off", // 移鼠关闭状态键
    "closed", // 已关闭简短状态键
    "cross_on", // 跨区域移动开启状态键
    "cross_off", // 跨区域移动关闭状态键
    "capture_hint", // 正在绑定按键提示横幅键
    "capture_status", // 正在监听按键状态栏文案键
    "capture_cancelled", // 取消按键绑定状态键
    "capture_set", // 成功绑定按键状态键
    "capture_empty", // 清空按键显示文案键
    "need_screenshot", // 需要先加载截图提示键
    "name_empty", // 名称不能为空提示键
    "region_locked_resize", // 区域锁定禁止调大小提示键
    "region_locked_resize_dot", // 区域锁定禁止调大小（带句号）提示键
    "need_cell_wh", // 需要先填写格子宽高提示键
    "open_fail", // 打开图片失败错误模板键
    "open_title", // 打开截图对话框标题键
    "clip_empty", // 剪贴板无图片提示键
    "clip_fail", // 剪贴板读取失败提示键
    "clip_title", // 剪贴板弹窗标题键
    "from_clipboard", // 截图来源为剪贴板标签键
    "res_set", // 分辨率更新成功状态键
    "confirm_box", // 确认拖拽框格标题键
    "confirm_box_msg", // 确认拖拽框格正文模板键
    "box_too_small", // 拖拽框格过小取消提示键
    "box_cancel", // 取消拖拽框格状态键
    "box_ok", // 确认拖拽框格成功状态键
    "need_two_regions", // 链接区域至少需两个大区提示键
    "pick_target", // 请选择目标区域提示键
    "link_title", // 链接区域弹窗标题键
    "link_label", // 将某区域链接到模板键
    "link_cleared", // 已清除区域链接状态键
    "keep_one_layout", // 至少保留一个界面提示键
    "keep_one_region", // 每个界面至少保留一个大区提示键
    "renamed", // 重命名成功状态键
    "fp_none", // 尚未设置特征点提示键
    "fp_cleared_status", // 清空特征点状态栏提示键
    "layout_cur", // 当前界面与快捷键状态键
    "activated_border", // 已激活界面并绘制边框状态键
    "activated", // 已激活界面状态键
    "mouse_win_only", // 全局移鼠仅限 Windows 提示键
    "fp_match", // 特征点匹配自动切界面状态键
    "saved_config", // 保存配置成功状态键
    "cfg_missing", // 配置不存在提示键
    "cfg_switch_save", // 切换配置前是否保存询问键
    "cfg_switch_title", // 切换配置弹窗标题键
    "cfg_switch_prompt", // 切换配置输入提示模板键
    "cfg_file_missing", // 找不到配置文件提示键
    "cfg_read_fail", // 读取配置失败错误模板键
    "cfg_switched", // 切换配置成功状态键
    "cfg_exists", // 配置已存在提示键
    "cfg_new_save", // 新建配置前是否保存询问键
    "cfg_new_title", // 新建配置弹窗标题键
    "cfg_create_fail", // 创建配置失败错误模板键
    "cfg_overwrite", // 覆盖已有配置确认模板键
    "cfg_save_as_title", // 另存为弹窗标题键
    "cfg_save_fail", // 保存配置失败错误模板键
    "cfg_saved_as", // 另存为成功状态键
    "cfg_del_last", // 禁止删除最后一个配置提示键
    "cfg_del_confirm", // 删除配置确认弹窗文案键
    "cfg_del_title", // 删除配置弹窗标题键
    "cfg_del_fail", // 删除配置失败错误模板键
    "copied", // 已复制到剪贴板状态键
    "saved_file", // 已导出保存文件状态键
    "admin_title", // 管理员权限错误弹窗标题键
    "admin_msg", // 管理员权限获取失败提示键
    "lang_switched", // 语言切换完成状态键
    "fp_stopped", // 停止点选特征点状态键
    "hk_listening", // 快捷键监听中提示键
    "hk_unsupported", // 不支持的按键提示模板键
    "hk_group_cell", // 快捷键分组：格子移鼠
    "hk_group_region", // 快捷键分组：切换区域
    "hk_group_other", // 快捷键分组：界面循环与其他
    "rename_layout", // 重命名界面弹窗标题键
    "rename_prompt", // 输入新名称提示标签键
    "menu_rename_layout", // 右键菜单：重命名界面
    "menu_rename_region", // 右键菜单：重命名区域
    "menu_link_region", // 右键菜单：链接区域
    "menu_clear_links", // 右键菜单：清除本区链接
    "menu_del_region", // 右键菜单：删除区域
    "rename_region", // 重命名区域弹窗标题键
    "cfg_new_name_prompt", // 输入新配置名称提示键
    "btn_more_hotkeys", // 打开全部热键对话框按钮键
    "btn_switcher", // 打开界面切换小窗按钮键
];

/// 简体中文翻译字典查找函数。
pub fn tr_zh(key: &str) -> Option<&'static str> {
    Some(match key { // 按翻译键匹配对应的中文文案
        "open_screenshot" => "打开截图", // 打开本地图片文件按钮
        "paste_screenshot" => "粘贴截图", // 从剪贴板粘贴截图按钮
        "global_lock" => "全局锁定", // 全局锁定开关文本
        "overlay_off" => "屏幕辅助线：关闭", // 覆盖层关闭按钮文案
        "overlay_on" => "屏幕辅助线：开启", // 覆盖层开启按钮文案
        "layouts_title" => "背包界面 / 层级", // 左侧界面列表标题
        "regions_title" => "当前界面的大区", // 左侧大区列表标题
        "add_layout" => "新增界面", // 添加新界面按钮
        "add_region" => "新增大区", // 添加新大区按钮
        "copy" => "复制", // 复制条目按钮
        "delete" => "删除", // 删除条目按钮
        "layout_name" => "界面名", // 界面名称输入框标签
        "region_name" => "大区名", // 大区名称输入框标签
        "cols" => "列", // 网格列数标签
        "rows" => "行", // 网格行数标签
        "cell_wh_auto" => "格子宽高（按区域自动计算）", // 格子尺寸分组说明
        "width" => "宽", // 格子宽度标签
        "height" => "高", // 格子高度标签
        "cell_center" => "格子中心", // 落点模式：中心
        "topleft" => "左上角", // 落点模式：左上角
        "resize_from_cells" => "按格子尺寸重算大区", // 反向推算外框按钮
        "cross_region" => "跨区域移动（开：有链接则跨区，无链接卡边缘；关：环绕）", // 跨区域开关完整说明
        "save" => "保存", // 保存当前配置按钮
        "copy_json" => "复制JSON", // 复制配置 JSON 按钮
        "export" => "导出", // 导出 JSON 文件按钮
        "config_title" => "配置文件（多游戏）", // 配置管理区块标题
        "current" => "当前", // 当前配置前缀标签
        "switch_config" => "切换配置", // 切换配置按钮
        "new" => "新建", // 新建配置按钮
        "save_as" => "另存为", // 另存为配置按钮
        "activate" => "激活", // 激活指定界面按钮
        "draw_border" => "同时绘制\n界面边框", // 辅助线绘制界面边框选项
        "resolution" => "分辨率", // 分辨率设置标签
        "use_image_res" => "用截图尺寸", // 一键套用截图分辨率按钮
        "hotkeys_title" => "快捷键（点键名后按键，Esc 或右键取消，Backspace 清空）", // 底部快捷键栏提示标题
        "lang_btn" => "中文 / English", // 语言切换按钮文本
        "color_btn" => "色", // 界面行内特征点取色短按钮
        "lock" => "锁定", // 单个大区锁定复选框
        "unset" => "未设", // 未绑定热键简短占位
        "mouse_off" => "移鼠：关闭", // 移鼠模式关闭显示
        "mouse_on" => "移鼠：开启", // 移鼠模式开启显示
        "active_off" => "●  未激活", // 顶部未激活状态徽章
        "active_on" => "●  已激活", // 顶部已激活状态徽章
        "status_load" => "请加载一张背包截图", // 初始状态栏引导文案
        "hk_toggle_mouse" => "激活", // 底部栏：激活移鼠
        "hk_toggle_overlay" => "辅助线", // 底部栏：辅助线开关
        "hk_toggle_global_lock" => "全局锁", // 底部栏：全局锁定
        "hk_prev_region" => "上个区域", // 热键名：切换上个区域
        "hk_next_region" => "下个区域", // 热键名：切换下个区域
        "hk_cell_left" => "朝左一格", // 热键名：左移一格
        "hk_cell_right" => "朝右一格", // 热键名：右移一格
        "hk_cell_up" => "朝上一格", // 热键名：上移一格
        "hk_cell_down" => "朝下一格", // 热键名：下移一格
        "hk_prev_layout" => "上一界面", // 热键名：切上一界面
        "hk_next_layout" => "下一界面", // 热键名：切下一界面
        "hk_cell_home" => "回到当前区第1格", // 热键名：回到首格
        "hk_cell_again" => "再移到当前格", // 热键名：再次移动至当前格
        "hk_full_toggle_mouse" => "开/关移鼠", // 弹窗完整名：移鼠开关
        "hk_full_toggle_overlay" => "开/关屏幕辅助线", // 弹窗完整名：辅助线开关
        "hk_full_toggle_global_lock" => "全局锁定", // 弹窗完整名：全局锁定开关
        "tip" => "提示", // 通用提示对话框标题
        "confirm" => "确认", // 通用确认对话框标题
        "cancel" => "取消", // 取消操作按钮
        "ok" => "确定", // 确定操作按钮
        "yes" => "是", // 确认“是”按钮
        "no" => "否", // 确认“否”按钮
        "error" => "错误", // 错误弹窗标题
        "press_key" => "按键…", // 键位录入中占位符
        "fp_title" => "特征点取色 — {name}", // 特征点配置窗标题模板
        "fp_tip" => "用法：先打开/粘贴背包截图，点「开始点选」后在右侧编辑画布上点击特征位置。\n每个点记录图像坐标与 RGB。运行时按该界面分辨率映射到屏幕采样；\n全部特征点颜色均在容差内时，自动切换到本界面。未设置则功能关闭。", // 特征点功能详细操作说明
        "fp_tol" => "颜色容差 ±", // 颜色容差输入框前缀
        "fp_tol_hint" => "（建议 12～18）", // 颜色容差推荐区间提示
        "fp_start" => "开始点选", // 进入画布取色模式按钮
        "fp_stop" => "停止点选", // 退出画布取色模式按钮
        "fp_del_sel" => "删除选中", // 删除当前选中特征点按钮
        "fp_clear" => "清空全部", // 清空本界面所有特征点按钮
        "fp_save" => "保存并开启", // 保存特征点并启用自动切屏按钮
        "fp_no_img" => "当前无截图，请先「打开截图」或「粘贴截图」再点选。", // 弹窗内无截图警告
        "fp_need_img" => "请先打开或粘贴一张截图，再点选特征点。", // 点击开始点选时无截图提示
        "fp_clear_confirm" => "清空本界面全部特征点？", // 清空全部特征点确认文本
        "fp_picking" => "点选中：请在右侧编辑画布上点击特征位置（Esc 或再点按钮停止）。", // 画布点选进行中状态提示
        "fp_saved" => "「{name}」已设 {n} 个特征点，自动切界面已开启", // 特征点保存成功状态模板
        "fp_cleared" => "「{name}」特征点已清空，自动切界面关闭", // 特征点清空后状态模板
        "fp_added" => "已添加点 #{n}：({x},{y}) RGB({r},{g},{b}) ±{tol}", // 新增特征点详情状态模板
        "hk_dlg_title" => "快捷键设置", // 完整快捷键弹窗标题
        "hk_dlg_tip" => "点击「更改」后按键。界面切换键按层级单独设置。", // 快捷键弹窗顶部说明
        "hk_dlg_change" => "更改", // 修改单条快捷键按钮
        "hk_dlg_reset" => "恢复默认", // 重置全部快捷键为默认值按钮
        "hk_dlg_section_cell" => "格子移鼠（开启移鼠后全局）", // 弹窗内格子移鼠分组标题
        "hk_dlg_section_layout" => "各背包界面专属切换键", // 弹窗内界面切换键分组标题
        "hk_dlg_switch_to" => "切换到「{name}」", // 单个界面专属键标签模板
        "hk_dlg_unset" => "未设置", // 弹窗内未绑定热键占位文案
        "switcher_title" => "界面切换", // 快捷切换小窗标题
        "switcher_tip" => "点击或用专属快捷键切换", // 快捷切换小窗说明
        "lock_need_global_off_chk" => "全局锁定中，请先取消勾选上方全局锁定", // 全局锁开启时阻止单独解锁的提示（勾选版）
        "lock_need_global_off" => "全局锁定中，请先解除全局锁定", // 全局锁开启时阻止编辑的提示
        "lock_on" => "全局锁定", // 开启全局锁定后的状态反馈
        "lock_off" => "全局解锁，可调区域", // 关闭全局锁定后的状态反馈
        "overlay_status_on" => "屏幕辅助线已开启", // 辅助线开启状态反馈
        "overlay_status_off" => "屏幕辅助线已关闭", // 辅助线关闭状态反馈
        "mouse_status_on" => "移鼠已开启", // 移鼠模式开启状态反馈
        "mouse_status_off" => "移鼠已关闭", // 移鼠模式关闭状态反馈
        "closed" => "已关闭", // 通用已关闭短文本
        "cross_on" => "跨区域移动：开", // 跨区域开启状态反馈
        "cross_off" => "跨区域移动：关", // 跨区域关闭状态反馈
        "capture_hint" => "正在设置「{name}」：请按键    Esc / 右键 取消", // 快捷键捕获横幅模板
        "capture_status" => "请按要绑定的键（Esc 或右键取消，Backspace 清空）", // 快捷键捕获状态栏提示
        "capture_cancelled" => "已取消设键", // 取消快捷键捕获反馈
        "capture_set" => "已设为 {key}", // 成功绑定按键反馈模板
        "capture_empty" => "空", // 清空快捷键后的键名展示
        "need_screenshot" => "请先加载截图。", // 操作依赖截图时的提示
        "name_empty" => "名称不能为空。", // 名称校验失败提示
        "region_locked_resize" => "区域已锁定，解锁后才能调整大小", // 锁定大区拖拽提示
        "region_locked_resize_dot" => "区域已锁定，解锁后才能调整大小。", // 锁定大区重算尺寸弹窗提示
        "need_cell_wh" => "请先填写当前大区的格子宽和高。", // 缺少格子宽高时重算提示
        "open_fail" => "无法读取图片：\n{e}", // 读取图片文件失败模板
        "open_title" => "打开截图", // 打开截图文件选择器标题
        "clip_empty" => "剪贴板里没有图片。", // 剪贴板无图像提示
        "clip_fail" => "无法读取剪贴板图片。", // 剪贴板解码失败提示
        "clip_title" => "剪贴板", // 剪贴板弹窗标题
        "from_clipboard" => "来自剪贴板", // 状态栏标注截图来自剪贴板
        "res_set" => "分辨率已设为 {w}×{h}", // 套用截图分辨率后的状态模板
        "confirm_box" => "确认框格", // 拖拽新建框格确认标题
        "confirm_box_msg" => "确认使用拖拽生成的框格吗？\n大小约 {w}×{h}", // 拖拽框格确认正文模板
        "box_too_small" => "框格太小，已取消", // 框格过小自动放弃提示
        "box_cancel" => "已取消本次拖拽框格", // 取消框格确认后的提示
        "box_ok" => "已确认框格 {w}×{h}", // 确认框格成功后的状态模板
        "need_two_regions" => "至少需要两个区域才能链接。", // 仅剩一个大区时禁止链接提示
        "pick_target" => "请选择目标区域。", // 未选择目标区域时提示
        "link_title" => "链接区域", // 链接区域弹窗标题
        "link_label" => "将「{name}」链接到：", // 链接源大区标签模板
        "link_cleared" => "已清除「{name}」的链接", // 清除大区链接后的状态模板
        "keep_one_layout" => "至少保留一个界面。", // 删除最后一个界面时的拦截提示
        "keep_one_region" => "每个界面至少保留一个大区。", // 删除最后一个大区时的拦截提示
        "renamed" => "已重命名为「{name}」", // 重命名完成状态模板
        "fp_none" => "「{name}」尚未设置特征点", // 界面未配置特征点提示模板
        "fp_cleared_status" => "已清空「{name}」特征点，自动切界面已关闭", // 清空特征点后的状态栏模板
        "layout_cur" => "当前界面：{name}  键 {key}", // 切换界面后的状态栏摘要模板
        "activated_border" => "已激活「{name}」，并绘制边框", // 激活界面且开启辅助线状态模板
        "activated" => "已激活「{name}」", // 激活界面状态模板
        "mouse_win_only" => "全局移鼠热键仅在 Windows 下可用。", // 非 Windows 平台移鼠限制提示
        "fp_match" => "特征点匹配 → 已切换到「{name}」", // 自动识别切屏成功状态模板
        "saved_config" => "已保存配置 {name}.json", // 保存当前配置文件状态模板
        "cfg_missing" => "配置「{name}」不存在。", // 指定配置名不存在提示模板
        "cfg_switch_save" => "切换前是否保存当前配置「{name}」？\n选「否」则丢弃未保存改动。", // 切换配置前未保存改动询问模板
        "cfg_switch_title" => "切换配置", // 切换配置对话框标题
        "cfg_switch_prompt" => "当前：{cur}\n可用：{list}\n输入要切换的配置名：", // 切换配置输入提示模板
        "cfg_file_missing" => "找不到配置文件 {name}.json", // 目标配置文件缺失提示模板
        "cfg_read_fail" => "读取配置失败：{e}", // 读取配置失败错误模板
        "cfg_switched" => "已切换到配置 {name}", // 成功切换配置状态模板
        "cfg_exists" => "配置「{name}」已存在。", // 新建重名配置错误模板
        "cfg_new_save" => "是否先保存当前配置「{name}」？", // 新建前保存当前配置询问模板
        "cfg_new_title" => "新建配置", // 新建配置对话框标题
        "cfg_create_fail" => "创建失败：{e}", // 创建配置文件失败模板
        "cfg_overwrite" => "配置「{name}」已存在，覆盖？", // 另存为覆盖确认模板
        "cfg_save_as_title" => "另存为", // 另存为对话框标题
        "cfg_save_fail" => "保存失败：{e}", // 保存配置文件失败模板
        "cfg_saved_as" => "已另存为 {name}.json", // 另存为成功状态模板
        "cfg_del_last" => "不能删除最后一个配置。", // 禁止删空全部配置提示
        "cfg_del_confirm" => "确定删除配置「{name}」？此操作不可恢复。", // 删除配置二次确认模板
        "cfg_del_title" => "删除配置", // 删除配置对话框标题
        "cfg_del_fail" => "删除失败：{e}", // 删除配置文件失败模板
        "copied" => "已复制", // 复制到剪贴板成功提示
        "saved_file" => "已保存 {name}", // 导出文件成功状态模板
        "admin_title" => "需要管理员权限", // UAC 提权失败弹窗标题
        "admin_msg" => "未能获取管理员权限，程序无法启动。", // UAC 提权失败提示正文
        "lang_switched" => "界面语言：中文", // 切换为中文后的状态反馈
        "fp_stopped" => "已停止点选。", // 停止特征点取色反馈
        "hk_listening" => "正在监听（Esc 取消）", // 正在捕获热键短提示
        "hk_unsupported" => "不支持的键：{key}", // 录入不受支持按键时的错误模板
        "hk_group_cell" => "格子移鼠（开启移鼠后全局）", // 快捷键分组标题：格子移鼠
        "hk_group_region" => "切换区域（当前界面的大区）", // 快捷键分组标题：切换区域
        "hk_group_other" => "界面循环 / 其它", // 快捷键分组标题：其他热键
        "rename_layout" => "重命名界面", // 重命名界面对话框标题
        "rename_prompt" => "新名称：", // 重命名输入框标签
        "menu_rename_layout" => "重命名界面", // 界面右键菜单：重命名
        "menu_rename_region" => "重命名区域", // 区域右键菜单：重命名
        "menu_link_region" => "链接区域…", // 区域右键菜单：建立跨区链接
        "menu_clear_links" => "清除本区链接", // 区域右键菜单：清除所有链接
        "menu_del_region" => "删除区域", // 区域右键菜单：删除区域
        "rename_region" => "重命名区域", // 重命名区域对话框标题
        "cfg_new_name_prompt" => "新配置名称：", // 新建配置名称输入标签
        "btn_more_hotkeys" => "全部热键…", // 打开全部热键设置弹窗按钮
        "btn_switcher" => "切换小窗", // 打开界面切换小窗按钮
        _ => return None, // 未找到对应键时返回 None
    })
}

/// 英文翻译字典查找函数。
pub fn tr_en(key: &str) -> Option<&'static str> {
    Some(match key { // 按翻译键匹配对应的英文文案
        "open_screenshot" => "Open screenshot", // 打开本地图片按钮英文
        "paste_screenshot" => "Paste", // 粘贴截图按钮英文
        "global_lock" => "Global lock", // 全局锁定英文
        "overlay_off" => "Screen overlay: off", // 辅助线关闭英文
        "overlay_on" => "Screen overlay: on", // 辅助线开启英文
        "layouts_title" => "Layouts", // 界面列表标题英文
        "regions_title" => "Regions", // 大区列表标题英文
        "add_layout" => "Add layout", // 新增界面英文
        "add_region" => "Add region", // 新增大区英文
        "copy" => "Copy", // 复制按钮英文
        "delete" => "Delete", // 删除按钮英文
        "layout_name" => "Layout name", // 界面名标签英文
        "region_name" => "Region", // 大区名标签英文
        "cols" => "Cols", // 列数标签英文
        "rows" => "Rows", // 行数标签英文
        "cell_wh_auto" => "Cell size (auto from region)", // 格子尺寸自动计算说明英文
        "width" => "W", // 宽简写英文
        "height" => "H", // 高简写英文
        "cell_center" => "Cell center", // 格子中心模式英文
        "topleft" => "Top-left", // 左上角模式英文
        "resize_from_cells" => "Rebuild region from cell size", // 按格子重算大区英文
        "cross_region" => "Cross-region move (on: jump via links / stick at edge; off: wrap)", // 跨区域开关说明英文
        "save" => "Save", // 保存按钮英文
        "copy_json" => "Copy JSON", // 复制 JSON 按钮英文
        "export" => "Export", // 导出按钮英文
        "config_title" => "Config (multi-game)", // 多游戏配置标题英文
        "current" => "Current", // 当前配置标签英文
        "switch_config" => "Switch", // 切换配置按钮英文
        "new" => "New", // 新建配置按钮英文
        "save_as" => "Save as", // 另存为按钮英文
        "activate" => "Activate", // 激活按钮英文
        "draw_border" => "Draw layout\nborder too", // 绘制界面边框选项英文
        "resolution" => "Resolution", // 分辨率标签英文
        "use_image_res" => "Use screenshot size", // 使用截图尺寸按钮英文
        "hotkeys_title" => "Hotkeys (click chip → press key; Esc / right-click cancel; Backspace clear)", // 快捷键栏说明英文
        "lang_btn" => "中文 / English", // 语言切换按钮文本（双语保持一致）
        "color_btn" => "Color", // 特征点取色按钮英文
        "lock" => "Lock", // 锁定标签英文
        "unset" => "unset", // 未设置简短占位英文
        "mouse_off" => "Mouse: off", // 移鼠关闭英文
        "mouse_on" => "Mouse: on", // 移鼠开启英文
        "active_off" => "●  Inactive", // 未激活状态徽章英文
        "active_on" => "●  Active", // 已激活状态徽章英文
        "status_load" => "Load a backpack screenshot", // 初始状态栏提示英文
        "hk_toggle_mouse" => "Activate", // 简短热键名：激活
        "hk_toggle_overlay" => "Overlay", // 简短热键名：辅助线
        "hk_toggle_global_lock" => "Global lock", // 简短热键名：全局锁
        "hk_prev_region" => "Prev region", // 热键名：上个区域
        "hk_next_region" => "Next region", // 热键名：下个区域
        "hk_cell_left" => "Left cell", // 热键名：左移一格
        "hk_cell_right" => "Right cell", // 热键名：右移一格
        "hk_cell_up" => "Up cell", // 热键名：上移一格
        "hk_cell_down" => "Down cell", // 热键名：下移一格
        "hk_prev_layout" => "Prev layout", // 热键名：上一界面
        "hk_next_layout" => "Next layout", // 热键名：下一界面
        "hk_cell_home" => "First cell in region", // 热键名：回到首格
        "hk_cell_again" => "Move to current cell again", // 热键名：再移当前格
        "hk_full_toggle_mouse" => "Toggle mouse", // 完整热键名：开/关移鼠
        "hk_full_toggle_overlay" => "Toggle overlay", // 完整热键名：开/关辅助线
        "hk_full_toggle_global_lock" => "Global lock", // 完整热键名：全局锁
        "tip" => "Notice", // 提示弹窗标题英文
        "confirm" => "Confirm", // 确认弹窗标题英文
        "cancel" => "Cancel", // 取消按钮英文
        "ok" => "OK", // 确定按钮英文
        "yes" => "Yes", // 是按钮英文
        "no" => "No", // 否按钮英文
        "error" => "Error", // 错误标题英文
        "press_key" => "Key…", // 按键录入中占位英文
        "fp_title" => "Feature colors — {name}", // 特征点窗口标题英文模板
        "fp_tip" => "Load/paste a backpack screenshot, click Start picking, then click feature pixels on the canvas.\nEach point stores image coords and RGB. At runtime they map to screen samples by layout resolution;\nwhen all points match within tolerance, that layout is selected. Empty = disabled.", // 特征点说明英文
        "fp_tol" => "Color tolerance ±", // 颜色容差标签英文
        "fp_tol_hint" => "(suggest 12–18)", // 容差建议提示英文
        "fp_start" => "Start picking", // 开始点选英文
        "fp_stop" => "Stop picking", // 停止点选英文
        "fp_del_sel" => "Delete selected", // 删除选中英文
        "fp_clear" => "Clear all", // 清空全部英文
        "fp_save" => "Save & enable", // 保存并开启英文
        "fp_no_img" => "No screenshot yet. Open or paste one before picking.", // 无截图提示英文
        "fp_need_img" => "Open or paste a screenshot before picking feature points.", // 点选前需加载截图提示英文
        "fp_clear_confirm" => "Clear all feature points on this layout?", // 清空特征点确认英文
        "fp_picking" => "Picking: click feature pixels on the canvas (Esc or button to stop).", // 点选中提示英文
        "fp_saved" => "「{name}」: {n} feature point(s); auto layout on", // 特征点已保存模板英文
        "fp_cleared" => "「{name}」: feature points cleared; auto layout off", // 特征点已清空模板英文
        "fp_added" => "Added point #{n}: ({x},{y}) RGB({r},{g},{b}) ±{tol}", // 添加特征点详情模板英文
        "hk_dlg_title" => "Hotkey settings", // 快捷键设置弹窗标题英文
        "hk_dlg_tip" => "Click Change, then press a key. Layout switch keys are per layout.", // 快捷键弹窗说明英文
        "hk_dlg_change" => "Change", // 更改按钮英文
        "hk_dlg_reset" => "Defaults", // 恢复默认按钮英文
        "hk_dlg_section_cell" => "Cell mouse (global while mouse mode on)", // 格子移鼠分组标题英文
        "hk_dlg_section_layout" => "Per-layout switch keys", // 各界面切换键分组标题英文
        "hk_dlg_switch_to" => "Switch to 「{name}」", // 切换到指定界面模板英文
        "hk_dlg_unset" => "unset", // 未设置热键占位英文
        "switcher_title" => "Switch layout", // 界面切换小窗标题英文
        "switcher_tip" => "Click or use a dedicated hotkey", // 切换小窗提示英文
        "lock_need_global_off_chk" => "Global lock is on — uncheck Global lock first", // 全局锁开启提示（勾选版）英文
        "lock_need_global_off" => "Global lock is on — turn it off first", // 全局锁开启提示英文
        "lock_on" => "Global lock on", // 全局锁定已开英文
        "lock_off" => "Unlocked — regions editable", // 全局解锁英文
        "overlay_status_on" => "Screen overlay on", // 辅助线开启状态英文
        "overlay_status_off" => "Screen overlay off", // 辅助线关闭状态英文
        "mouse_status_on" => "Mouse mode on", // 移鼠开启状态英文
        "mouse_status_off" => "Mouse mode off", // 移鼠关闭状态英文
        "closed" => "Closed", // 已关闭短文本英文
        "cross_on" => "Cross-region move: on", // 跨区域开启英文
        "cross_off" => "Cross-region move: off", // 跨区域关闭英文
        "capture_hint" => "Binding 「{name}」: press a key    Esc / right-click cancel", // 捕获按键提示横幅英文模板
        "capture_status" => "Press a key to bind (Esc / right-click cancel, Backspace clear)", // 捕获按键状态栏英文
        "capture_cancelled" => "Binding cancelled", // 取消捕获反馈英文
        "capture_set" => "Bound to {key}", // 绑定成功模板英文
        "capture_empty" => "none", // 清空后显示文案英文
        "need_screenshot" => "Load a screenshot first.", // 需先加载截图提示英文
        "name_empty" => "Name cannot be empty.", // 名称为空提示英文
        "region_locked_resize" => "Region locked — unlock to resize", // 区域锁定提示英文
        "region_locked_resize_dot" => "Region locked — unlock to resize.", // 区域锁定带句号提示英文
        "need_cell_wh" => "Enter cell width and height for this region first.", // 需先填写格子宽高提示英文
        "open_fail" => "Cannot read image:\n{e}", // 读取图片失败模板英文
        "open_title" => "Open screenshot", // 打开截图标题英文
        "clip_empty" => "Clipboard has no image.", // 剪贴板无图提示英文
        "clip_fail" => "Cannot read clipboard image.", // 读取剪贴板失败提示英文
        "clip_title" => "Clipboard", // 剪贴板标题英文
        "from_clipboard" => "From clipboard", // 来自剪贴板标注英文
        "res_set" => "Resolution set to {w}×{h}", // 分辨率更新模板英文
        "confirm_box" => "Confirm region", // 确认框格标题英文
        "confirm_box_msg" => "Use the dragged region?\nSize about {w}×{h}", // 确认框格正文模板英文
        "box_too_small" => "Region too small — cancelled", // 框格过小提示英文
        "box_cancel" => "Drag cancelled", // 取消拖拽提示英文
        "box_ok" => "Region confirmed {w}×{h}", // 确认框格成功模板英文
        "need_two_regions" => "Need at least two regions to link.", // 链接至少两区提示英文
        "pick_target" => "Pick a target region.", // 请选择目标区域提示英文
        "link_title" => "Link region", // 链接区域标题英文
        "link_label" => "Link 「{name}」 to:", // 链接区域标签模板英文
        "link_cleared" => "Cleared links for 「{name}」", // 清除链接状态模板英文
        "keep_one_layout" => "Keep at least one layout.", // 至少保留一界面提示英文
        "keep_one_region" => "Keep at least one region per layout.", // 至少保留一大区提示英文
        "renamed" => "Renamed to 「{name}」", // 重命名完成模板英文
        "fp_none" => "「{name}」 has no feature points yet", // 未设特征点提示模板英文
        "fp_cleared_status" => "Cleared feature points for 「{name}」; auto layout off", // 清空特征点状态模板英文
        "layout_cur" => "Layout: {name}  key {key}", // 当前界面摘要模板英文
        "activated_border" => "Activated 「{name}」 with border", // 激活并画边框模板英文
        "activated" => "Activated 「{name}」", // 激活界面模板英文
        "mouse_win_only" => "Global mouse hotkeys require Windows.", // 仅限 Windows 提示英文
        "fp_match" => "Feature match → switched to 「{name}」", // 特征点匹配切屏模板英文
        "saved_config" => "Saved config {name}.json", // 保存配置成功模板英文
        "cfg_missing" => "Config 「{name}」 not found.", // 配置不存在模板英文
        "cfg_switch_save" => "Save current config 「{name}」 before switching?\nNo discards unsaved changes.", // 切换前保存确认模板英文
        "cfg_switch_title" => "Switch config", // 切换配置标题英文
        "cfg_switch_prompt" => "Current: {cur}\nAvailable: {list}\nEnter config name to switch to:", // 切换配置输入提示英文模板
        "cfg_file_missing" => "Config file {name}.json not found", // 配置文件缺失模板英文
        "cfg_read_fail" => "Failed to read config: {e}", // 读取配置失败模板英文
        "cfg_switched" => "Switched to config {name}", // 切换配置成功模板英文
        "cfg_exists" => "Config 「{name}」 already exists.", // 配置已存在模板英文
        "cfg_new_save" => "Save current config 「{name}」 first?", // 新建前保存确认模板英文
        "cfg_new_title" => "New config", // 新建配置标题英文
        "cfg_create_fail" => "Create failed: {e}", // 创建配置失败模板英文
        "cfg_overwrite" => "Config 「{name}」 exists — overwrite?", // 覆盖确认模板英文
        "cfg_save_as_title" => "Save as", // 另存为标题英文
        "cfg_save_fail" => "Save failed: {e}", // 保存失败模板英文
        "cfg_saved_as" => "Saved as {name}.json", // 另存为成功模板英文
        "cfg_del_last" => "Cannot delete the last config.", // 禁止删除最后配置提示英文
        "cfg_del_confirm" => "Delete config 「{name}」? This cannot be undone.", // 删除配置确认模板英文
        "cfg_del_title" => "Delete config", // 删除配置标题英文
        "cfg_del_fail" => "Delete failed: {e}", // 删除配置失败模板英文
        "copied" => "Copied", // 已复制状态英文
        "saved_file" => "Saved {name}", // 已导出文件模板英文
        "admin_title" => "Administrator required", // 需管理员权限标题英文
        "admin_msg" => "Could not elevate to administrator. The app cannot start.", // 提权失败提示英文
        "lang_switched" => "UI language: English", // 切换为英文反馈
        "fp_stopped" => "Picking stopped.", // 停止点选反馈英文
        "hk_listening" => "Listening (Esc cancel)", // 正在监听按键英文
        "hk_unsupported" => "Unsupported key: {key}", // 不支持按键模板英文
        "hk_group_cell" => "Cell mouse (global while mouse mode on)", // 快捷键分组：格子移鼠英文
        "hk_group_region" => "Switch region (current layout)", // 快捷键分组：切换区域英文
        "hk_group_other" => "Layout cycle / other", // 快捷键分组：其他英文
        "rename_layout" => "Rename layout", // 重命名界面标题英文
        "rename_prompt" => "New name:", // 新名称提示英文
        "menu_rename_layout" => "Rename layout", // 右键菜单：重命名界面英文
        "menu_rename_region" => "Rename region", // 右键菜单：重命名区域英文
        "menu_link_region" => "Link region…", // 右键菜单：链接区域英文
        "menu_clear_links" => "Clear region links", // 右键菜单：清除链接英文
        "menu_del_region" => "Delete region", // 右键菜单：删除区域英文
        "rename_region" => "Rename region", // 重命名区域标题英文
        "cfg_new_name_prompt" => "New config name:", // 新配置名标签英文
        "btn_more_hotkeys" => "All hotkeys…", // 全部热键按钮英文
        "btn_switcher" => "Switcher", // 切换小窗按钮英文
        _ => return None, // 未找到对应键时返回 None
    })
}
