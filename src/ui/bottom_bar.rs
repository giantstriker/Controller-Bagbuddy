//! 底部控制栏 UI 渲染模块：包含“启用/关闭”主开关、目标游戏分辨率设置与常用快捷键捕获条

use crate::app::{BagbuddyApp, CaptureTarget}; // 引入应用主状态与快捷键捕获目标枚举
use crate::i18n::{tr, tr_fmt}; // 引入国际化静态文案查询与模板格式化函数
use crate::keys::{hotkey_action_title, hotkey_short_title, pretty_key, BOTTOM_BAR_HOTKEY_ACTIONS}; // 引入快捷键显示名称、格式化及底部栏动作列表
use crate::model::{preset_name_for, RES_PRESETS}; // 引入分辨率预设名称查询与预设常量表
use crate::ui::left_panel::chip_colors; // 复用左侧面板的快捷键按键胶囊配色逻辑
use egui::{Color32, RichText, Ui}; // 引入 egui 颜色、富文本与绘制上下文

/// 渲染底部工具栏（分三列：启用控制、目标分辨率、常用快捷键条）
pub fn render(app: &mut BagbuddyApp, ui: &mut Ui) {
    let lang = app.ui_lang; // 缓存当前界面语言，避免闭包内重复借用 app

    // 顶对齐水平排布三列功能区
    ui.horizontal_top(|ui| {
        // ===== 第一列：启用/关闭鼠标步进控制 =====
        ui.vertical(|ui| {
            // 列标题：“启用”
            ui.label(RichText::new(tr(lang, "activate")).strong());
            // 水平排布启用按钮与“同时绘制边框”复选框
            ui.horizontal(|ui| {
                // 获取“启用/关闭”动作对应的快捷键后缀文本（例如 "  [F9]"）
                let extra = app.hk_suffix("toggle_mouse");
                // 根据当前 mouse_on 状态拼接主开关按钮文案
                let act_txt = format!(
                    "{}{}",
                    tr(lang, if app.mouse_on { "active_on" } else { "active_off" }), // 运行中/未启用文案
                    extra // 追加快捷键提示
                );
                // 根据激活状态决定按钮背景色（激活为深绿，未激活为深灰）
                let act_bg = if app.mouse_on {
                    Color32::from_rgb(0x2E, 0x7D, 0x32) // 已启用：绿色背景
                } else {
                    Color32::from_rgb(0x61, 0x61, 0x61) // 未启用：灰色背景
                };
                // 构造醒目的大号启用/关闭按钮
                let btn = egui::Button::new(
                    RichText::new(act_txt) // 按钮显示文本
                        .color(Color32::WHITE) // 白色前景文字
                        .strong() // 加粗显示
                        .size(14.0), // 14pt 字体大小
                )
                .fill(act_bg) // 填充状态背景色
                .min_size(egui::vec2(138.0, 40.0)); // 固定最小尺寸 138×40
                // 点击按钮时切换主激活状态（含去抖与覆盖层联动）
                if ui.add(btn).clicked() {
                    app.toggle_active(); // 切换鼠标导航与边框覆盖层状态
                }

                // “启用时同步显示屏幕边框”复选框；若当前处于启用状态则即时同步覆盖层显隐
                if ui.checkbox(&mut app.draw_border, tr(lang, "draw_border")).changed() && app.mouse_on {
                    let on = app.draw_border; // 读取更新后的勾选状态
                    app.set_overlay(on); // 实时打开或关闭屏幕透明覆盖层
                }
            });
        });

        ui.add_space(12.0); // 列间留白 12px
        ui.separator(); // 绘制垂直分隔线
        ui.add_space(8.0); // 分隔线右侧留白 8px

        // ===== 第二列：目标分辨率设置 =====
        ui.vertical(|ui| {
            // 列标题：“分辨率”
            ui.label(RichText::new(tr(lang, "resolution")).strong());
            // 读取当前界面的目标宽高（已解析为数值）
            let (tw, th) = app.cur_layout().target_resolution();
            // 根据当前宽高匹配对应的预设名称（无匹配则返回自定义标签）
            let current_preset = preset_name_for(tw, th);
            // 记录本次下拉框选中的新分辨率预设（延迟写回以避免借用冲突）
            let mut chosen_preset: Option<(u32, u32)> = None;

            // 分辨率预设下拉选择框
            egui::ComboBox::from_id_salt("res_preset_combo") // 唯一组件 ID
                .selected_text(current_preset) // 当前选中项展示文本
                .width(190.0) // 下拉框固定宽度 190px
                .show_ui(ui, |ui| {
                    // 遍历所有预置分辨率条目（如 1920x1080、2560x1440 等）
                    for &(name, pw, ph) in RES_PRESETS {
                        // 点击有效预设（宽高大于 0）时记录待应用的目标尺寸
                        if ui.selectable_label(name == current_preset, name).clicked() && pw > 0 && ph > 0 {
                            chosen_preset = Some((pw, ph)); // 暂存选中的分辨率宽高
                        }
                    }
                });

            // 若用户选择了某个预设分辨率，则写回当前界面并刷新覆盖层与后台线程
            if let Some((pw, ph)) = chosen_preset {
                let lay = app.cur_layout_mut(); // 可变借用当前界面配置
                lay.res_w = pw.to_string(); // 更新宽度字符串
                lay.res_h = ph.to_string(); // 更新高度字符串
                // 更新底部状态栏提示文本
                app.status_text = tr_fmt(
                    lang, // 当前界面语言
                    "res_set", // 状态提示模板键
                    &[("w", &pw.to_string()), ("h", &ph.to_string())], // 替换宽/高占位符
                );
                app.refresh_overlay(); // 若覆盖层已开启则按新分辨率重绘
                app.mark_worker_dirty(); // 标记后台工作线程需要同步最新配置
            }

            // 水平排布手动宽/高输入框与“采用截图分辨率”按钮
            ui.horizontal(|ui| {
                ui.label(tr(lang, "width")); // “宽”标签
                // 目标宽度单行文本输入框
                let rw = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_w).desired_width(54.0),
                );
                ui.label(tr(lang, "height")); // “高”标签
                // 目标高度单行文本输入框
                let rh = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().res_h).desired_width(54.0),
                );
                // 宽或高文本发生变化时，刷新屏幕覆盖层并通知后台线程同步
                if rw.changed() || rh.changed() {
                    app.refresh_overlay(); // 重绘覆盖层映射坐标
                    app.mark_worker_dirty(); // 标记后台状态脏
                }
                // 点击“采用截图分辨率”按钮时，将当前加载的截图尺寸填入分辨率输入框
                if ui.button(tr(lang, "use_image_res")).clicked() {
                    app.use_image_resolution(); // 应用当前截图的实际宽高
                }
            });
        });

        ui.add_space(12.0); // 列间留白 12px
        ui.separator(); // 绘制垂直分隔线
        ui.add_space(8.0); // 分隔线右侧留白 8px

        // ===== 第三列：快捷按键捕获与展示区 =====
        ui.vertical(|ui| {
            // 列标题：“快捷键”
            ui.label(RichText::new(tr(lang, "hotkeys_title")).strong());

            // 顶部提示条：正在捕获按键时显示橙色提示横幅；否则若有近期绑定反馈则显示反馈文案
            if let Some(ref target) = app.capturing {
                // 解析当前捕获目标的可读名称（功能动作名或界面名称）
                let name = match target {
                    CaptureTarget::Hotkey(act) => hotkey_action_title(lang, act).to_string(), // 功能动作标题
                    CaptureTarget::Layout(idx) => app
                        .layouts // 访问界面列表
                        .get(*idx) // 按索引取目标界面
                        .map(|l| l.name.clone()) // 提取界面名称
                        .unwrap_or_default(), // 越界兜底为空字符串
                };
                // 格式化“请按下要绑定给 {name} 的按键...”提示语
                let hint = tr_fmt(lang, "capture_hint", &[("name", &name)]);
                // 用浅橙色底框高亮展示捕获提示
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0xFF, 0xF3, 0xE0)) // 浅橙色背景
                    .inner_margin(egui::Margin::symmetric(6, 2)) // 水平 6px、垂直 2px 内边距
                    .show(ui, |ui| {
                        // 深橙色加粗提示文字
                        ui.label(
                            RichText::new(hint) // 提示文本
                                .color(Color32::from_rgb(0xE6, 0x51, 0x00)) // 深橙色字体
                                .strong(), // 加粗
                        );
                    });
            } else if let Some((ok, ref text, _)) = app.capture_feedback {
                // 根据绑定结果决定反馈文字颜色（成功为绿色，取消/失败为灰色）
                let color = if ok {
                    Color32::from_rgb(0x2E, 0x7D, 0x32) // 绑定成功：深绿色
                } else {
                    Color32::from_rgb(0x75, 0x75, 0x75) // 已取消：中灰色
                };
                // 渲染短暂的绑定结果反馈标签
                ui.label(RichText::new(text).color(color).strong());
            }

            // 以 2 行 × 6 列网格渲染常用快捷键胶囊按钮，暂存被点击的动作名
            let mut to_capture: Option<String> = None;
            egui::Grid::new("hotkey_bar_grid") // 快捷键网格唯一 ID
                .spacing([8.0, 4.0]) // 列间距 8px、行间距 4px
                .show(ui, |ui| {
                    // 遍历底部栏预定义的 12 个常用动作
                    for (i, &act) in BOTTOM_BAR_HOTKEY_ACTIONS.iter().enumerate() {
                        // 单个单元格内水平排布“短标签 + 键帽按钮”
                        ui.horizontal(|ui| {
                            // 显示动作简短名称
                            ui.label(hotkey_short_title(lang, act));
                            // 构造该动作对应的捕获目标标识
                            let target = CaptureTarget::Hotkey(act.to_string());
                            // 判断该项是否正在等待按键输入
                            let is_cap = app.capturing.as_ref() == Some(&target);
                            // 判断该项是否刚刚完成绑定（用于短时绿色高亮反馈）
                            let is_recent = app
                                .recently_bound // 读取最近绑定记录
                                .as_ref() // 转为引用
                                .map(|(t, _)| t == &target) // 比对目标是否一致
                                .unwrap_or(false); // 无记录则为 false
                            // 计算按钮上显示的文字（捕获中显示“按键”，未绑定显示“未设”，否则显示美化键名）
                            let key_txt = if is_cap {
                                tr(lang, "press_key").to_string() // 等待按键提示
                            } else {
                                let raw = app.hotkeys.get(act).map(|s| s.as_str()).unwrap_or(""); // 读取原始键名
                                let p = pretty_key(raw); // 转换为用户友好的按键名称
                                if p.is_empty() {
                                    tr(lang, "unset").to_string() // 空键位显示“未设”
                                } else {
                                    p // 显示格式化后的键名
                                }
                            };
                            // 根据捕获闪烁/刚绑定/常态计算背景与前景配色
                            let (kbg, kfg) = chip_colors(
                                is_cap, // 是否处于捕获闪烁状态
                                is_recent, // 是否处于刚绑定高亮状态
                                app.capture_started.elapsed().as_millis(), // 捕获起始耗时用于闪烁节拍
                            );
                            // 构造最小尺寸 46×22 的键帽按钮
                            let mut btn = egui::Button::new(RichText::new(key_txt).color(kfg))
                                .min_size(egui::vec2(46.0, 22.0));
                            // 若配色返回自定义背景色则应用填充
                            if let Some(bg) = kbg {
                                btn = btn.fill(bg); // 设置按键胶囊背景色
                            }
                            // 点击键帽按钮时记录该动作，准备进入按键捕获模式
                            if ui.add(btn).clicked() {
                                to_capture = Some(act.to_string()); // 暂存待捕获动作名
                            }
                        });
                        // 每渲染满 6 项自动换行
                        if (i + 1) % 6 == 0 {
                            ui.end_row(); // 结束当前网格行
                        }
                    }
                });

            // 退出网格借用后正式启动按键捕获流程
            if let Some(act) = to_capture {
                app.begin_capture(CaptureTarget::Hotkey(act)); // 开始监听目标动作的新快捷键
            }
        });
    });
}
