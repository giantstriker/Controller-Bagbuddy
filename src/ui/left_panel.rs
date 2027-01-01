//! 左侧控制面板 UI 模块：提供截图加载、全局锁定、覆盖层开关、界面/区域增删改、网格参数调节与多游戏配置管理

use crate::app::{BagbuddyApp, CaptureTarget, ModalDialog}; // 引入应用主状态、快捷键捕获目标与模态弹窗类型
use crate::config; // 引入配置文件列表查询工具
use crate::i18n::tr; // 引入国际化静态文本查询函数
use crate::keys::pretty_key; // 引入快捷键友好名称格式化函数
use crate::model::compute_region; // 引入区域网格点与步进计算函数
use egui::{Color32, RichText, ScrollArea, Ui}; // 引入 egui 颜色、富文本、滚动区与绘制上下文

/// 渲染左侧固定宽度配置面板的全部控件
pub fn render(app: &mut BagbuddyApp, ui: &mut Ui) {
    // 使用纵向滚动容器包裹整个左侧面板，防止窗口较矮时底部信息被裁切
    ScrollArea::vertical()
        .id_salt("left_main_scroll") // 主滚动区域唯一 ID
        .auto_shrink([false, false]) // 禁止自动收缩宽高以填满侧栏
        .show(ui, |ui| {
            let lang = app.ui_lang; // 缓存当前界面语言

            // 第一行：打开本地截图 / 粘贴剪贴板截图 / 切换中英文按钮
            ui.horizontal(|ui| {
                // 点击弹出文件选择框加载背包截图
                if ui.button(tr(lang, "open_screenshot")).clicked() {
                    app.load_image_dialog(); // 打开图片选择对话框
                }
                // 点击从系统剪贴板读取截图
                if ui.button(tr(lang, "paste_screenshot")).clicked() {
                    app.paste_clipboard_image(); // 粘贴剪贴板图片
                }
                // 蓝底白字语言切换按钮（中/EN）
                let lang_btn = egui::Button::new(
                    RichText::new(tr(lang, "lang_btn")).color(Color32::WHITE), // 白色按钮文字
                )
                .fill(Color32::from_rgb(0x15, 0x65, 0xC0)); // 深蓝色背景
                if ui.add(lang_btn).clicked() {
                    app.toggle_language(); // 切换语言并持久化到 ui_lang.json
                }
            });

            ui.add_space(4.0); // 垂直间距 4px

            // 全局锁定复选框（附带快捷键后缀提示），锁定后禁止误拖画布区域
            let lock_label = format!("{}{}", tr(lang, "global_lock"), app.hk_suffix("toggle_global_lock"));
            if ui.checkbox(&mut app.global_lock, lock_label).changed() {
                // 勾选状态变化后同步更新状态栏文案
                app.status_text = tr(
                    lang, // 当前语言
                    if app.global_lock { "lock_on" } else { "lock_off" }, // 对应开启/关闭提示键
                )
                .to_string();
            }

            // 屏幕透明覆盖层开关按钮（实时预览全屏网格边框）
            let ov_text = format!(
                "{}{}",
                tr(lang, if app.overlay_on { "overlay_on" } else { "overlay_off" }), // 开/关状态文本
                app.hk_suffix("toggle_overlay") // 追加覆盖层快捷键提示
            );
            // 开启状态为蓝色高亮，关闭状态为深灰底色
            let ov_bg = if app.overlay_on {
                Color32::from_rgb(0x15, 0x65, 0xC0) // 开启：蓝色
            } else {
                Color32::from_rgb(0x44, 0x44, 0x44) // 关闭：深灰
            };
            // 渲染撑满侧栏宽度的覆盖层切换按钮
            if ui
                .add_sized(
                    [ui.available_width(), 24.0], // 全宽 × 24px 高度
                    egui::Button::new(RichText::new(ov_text).color(Color32::WHITE)).fill(ov_bg),
                )
                .clicked()
            {
                app.toggle_overlay(); // 切换透明屏幕覆盖层显隐
            }

            ui.add_space(6.0); // 区块间距 6px

            // ===== 界面（Layouts）管理区块 =====
            ui.label(RichText::new(tr(lang, "layouts_title")).strong()); // 区块标题
            // 白底灰框列表容器
            egui::Frame::NONE
                .fill(Color32::WHITE) // 列表白色背景
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC))) // 1px 浅灰边框
                .inner_margin(egui::Margin::same(2)) // 四周 2px 内边距
                .show(ui, |ui| {
                    // 固定高度 125px 的界面滚动列表
                    ScrollArea::vertical()
                        .id_salt("layouts_list_scroll") // 列表滚动唯一 ID
                        .max_height(125.0) // 最大高度 125px
                        .min_scrolled_height(125.0) // 最小可视高度 125px
                        .auto_shrink([false, false]) // 保持固定盒模型
                        .show(ui, |ui| {
                            // 暂存循环内触发的各类操作，退出只读迭代后再修改 app 状态
                            let mut action_switch: Option<usize> = None; // 切换选中界面
                            let mut action_rename: Option<usize> = None; // 右键重命名界面
                            let mut action_capture: Option<usize> = None; // 捕获界面切换快捷键
                            let mut action_open_fp: Option<usize> = None; // 左键打开特征色点配置弹窗
                            let mut action_clear_fp: Option<usize> = None; // 右键清空特征色点

                            // 遍历所有界面并逐行渲染
                            for (i, lay) in app.layouts.iter().enumerate() {
                                let is_cur = i == app.layout_i; // 是否为当前激活界面
                                // 当前行浅蓝高亮，其余行白底
                                let row_bg = if is_cur {
                                    Color32::from_rgb(0xBB, 0xDE, 0xFB) // 选中行浅蓝底
                                } else {
                                    Color32::WHITE // 非选中行白底
                                };
                                egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        // 选中行前置三角指示符
                                        let prefix = if is_cur { "► " } else { "   " };
                                        // 可点击、超长自动省略的界面名称标签
                                        let label_resp = ui.add(
                                            egui::Label::new(format!("{prefix}{}", lay.name))
                                                .sense(egui::Sense::click()) // 允许鼠标点击
                                                .truncate(), // 超宽截断省略号
                                        );
                                        // 单击标签切换界面
                                        if label_resp.clicked() {
                                            action_switch = Some(i); // 记录待切换索引
                                        }
                                        // 右键菜单支持重命名该界面
                                        label_resp.context_menu(|ui| {
                                            if ui.button(tr(lang, "menu_rename_layout")).clicked() {
                                                action_rename = Some(i); // 记录重命名索引
                                                ui.close_menu(); // 关闭上下文菜单
                                            }
                                        });

                                        // 右对齐排列行尾辅助按钮（从右往左依次为：色点按钮、切换热键按钮）
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                // 最右侧：特征色点检测按钮（“色”），已配置显示绿底，未配置显示灰底
                                                let has_fp = !lay.feature_points.is_empty();
                                                let fp_bg = if has_fp {
                                                    Color32::from_rgb(0xC8, 0xE6, 0xC9) // 已配置：浅绿底
                                                } else {
                                                    Color32::from_rgb(0xE0, 0xE0, 0xE0) // 未配置：浅灰底
                                                };
                                                let fp_fg = if has_fp {
                                                    Color32::from_rgb(0x1B, 0x5E, 0x20) // 已配置：深绿字
                                                } else {
                                                    Color32::from_rgb(0x66, 0x66, 0x66) // 未配置：深灰字
                                                };
                                                let fp_resp = ui.add(
                                                    egui::Button::new(
                                                        RichText::new(tr(lang, "color_btn")) // “色”/“RGB”按钮文案
                                                            .color(fp_fg) // 文字前景色
                                                            .size(11.0), // 11pt 紧凑字号
                                                    )
                                                    .fill(fp_bg) // 填充按钮底色
                                                    .min_size(egui::vec2(28.0, 20.0)), // 最小尺寸 28×20
                                                );
                                                // 左键打开特征色点配置弹窗
                                                if fp_resp.clicked() {
                                                    action_open_fp = Some(i);
                                                }
                                                // 右键快速清除该界面的所有特征色点
                                                if fp_resp.secondary_clicked() {
                                                    action_clear_fp = Some(i);
                                                }

                                                // 界面专属切换热键胶囊按钮
                                                let target = CaptureTarget::Layout(i); // 捕获目标：第 i 个界面
                                                let is_cap = app.capturing.as_ref() == Some(&target); // 是否正处于捕获中
                                                let is_recent = app
                                                    .recently_bound // 读取最近绑定状态
                                                    .as_ref() // 转为引用
                                                    .map(|(t, _)| t == &target) // 判断是否刚刚绑定完成
                                                    .unwrap_or(false); // 默认否
                                                // 计算热键按钮文本
                                                let key_txt = if is_cap {
                                                    tr(lang, "press_key").to_string() // 捕获中提示“按键”
                                                } else {
                                                    let p = pretty_key(&lay.switch_key); // 美化原键名
                                                    if p.is_empty() {
                                                        tr(lang, "unset").to_string() // 未绑定显示“未设”
                                                    } else {
                                                        p // 显示已绑定键名
                                                    }
                                                };
                                                // 计算胶囊配色（闪烁橙/刚绑定绿/默认）
                                                let (kbg, kfg) = chip_colors(
                                                    is_cap, // 捕获状态
                                                    is_recent, // 近期绑定状态
                                                    app.capture_started.elapsed().as_millis(), // 闪烁时钟
                                                );
                                                let mut btn = egui::Button::new(
                                                    RichText::new(key_txt).color(kfg).size(11.0), // 11pt 键名文本
                                                )
                                                .min_size(egui::vec2(46.0, 20.0)); // 最小尺寸 46×20
                                                if let Some(bg) = kbg {
                                                    btn = btn.fill(bg); // 应用高亮背景色
                                                }
                                                // 点击热键按钮开始监听新按键
                                                if ui.add(btn).clicked() {
                                                    action_capture = Some(i); // 记录待捕获界面下标
                                                }
                                            },
                                        );
                                    });
                                });
                            }

                            // 统一落地循环内记录的延迟操作
                            if let Some(i) = action_switch {
                                app.switch_layout(i); // 切换到点击的界面
                            }
                            if let Some(i) = action_rename {
                                app.switch_layout(i); // 先切换再打开重命名弹窗
                                let old = app.layouts[i].name.clone(); // 预填当前名称
                                app.modal = Some(ModalDialog::RenameLayout { idx: i, buf: old }); // 弹出重命名输入框
                            }
                            if let Some(i) = action_capture {
                                app.begin_capture(CaptureTarget::Layout(i)); // 启动界面切换键捕获
                            }
                            if let Some(i) = action_open_fp {
                                app.open_feature_points(i); // 打开特征色点设置窗口
                            }
                            if let Some(i) = action_clear_fp {
                                app.clear_feature_points(i); // 清除该界面的特征色点
                            }
                        });
                });

            ui.add_space(2.0); // 按钮行顶部留白 2px
            // 三等分界面操作按钮：新增界面 / 复制 / 删除
            ui.columns(3, |cols| {
                if cols[0]
                    .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "add_layout")))
                    .clicked()
                {
                    app.add_layout(); // 新建一个默认界面
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy")))
                    .clicked()
                {
                    app.dup_layout(); // 复制当前界面
                }
                if cols[2]
                    .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
                    .clicked()
                {
                    app.del_layout(); // 删除当前界面（至少保留一个）
                }
            });

            // 当前界面名称实时编辑框
            ui.horizontal(|ui| {
                ui.label(tr(lang, "layout_name")); // “界面名称”标签
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_layout_mut().name) // 绑定当前界面名称字段
                        .desired_width(ui.available_width()), // 填满剩余宽度
                );
                // 名称编辑时同步刷新覆盖层标题与后台线程状态
                if resp.changed() {
                    app.refresh_overlay(); // 更新覆盖层文字
                    app.mark_worker_dirty(); // 通知后台线程同步
                }
            });

            ui.add_space(6.0); // 区块间距 6px

            // ===== 区域（Regions）管理区块 =====
            ui.label(RichText::new(tr(lang, "regions_title")).strong()); // 区域列表标题
            egui::Frame::NONE
                .fill(Color32::WHITE) // 列表白底
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC))) // 1px 灰框
                .inner_margin(egui::Margin::same(2)) // 2px 内边距
                .show(ui, |ui| {
                    // 固定高度 125px 的区域列表滚动容器
                    ScrollArea::vertical()
                        .id_salt("regions_list_scroll") // 区域列表滚动 ID
                        .max_height(125.0) // 最大高度 125px
                        .min_scrolled_height(125.0) // 最小可视高度 125px
                        .auto_shrink([false, false]) // 保持固定高度
                        .show(ui, |ui| {
                            // 暂存行内交互动作，避免遍历时可变借用 app
                            let mut action_select: Option<usize> = None; // 切换选中区域
                            let mut action_rename: Option<usize> = None; // 重命名区域
                            let mut action_link: Option<usize> = None; // 打开跨区链接弹窗
                            let mut action_clear_links: Option<usize> = None; // 清除区域链接
                            let mut action_del: Option<usize> = None; // 删除区域
                            let mut action_toggle_lock: Option<(usize, bool)> = None; // 切换单区锁定

                            let global_lock = app.global_lock; // 缓存全局锁定状态
                            let cur_idx = app.cur; // 缓存当前选中区域下标
                            let reg_count = app.cur_layout().regions.len(); // 当前界面区域总数

                            // 逐行绘制每个区域条目（名称、行列规格、跨区箭头摘要与单独锁定勾选框）
                            for (i, r) in app.cur_layout().regions.iter().enumerate() {
                                let is_cur = i == cur_idx; // 判断是否为当前选中区域
                                let row_bg = if is_cur {
                                    Color32::from_rgb(0xBB, 0xDE, 0xFB) // 选中行浅蓝高亮
                                } else {
                                    Color32::WHITE // 非选中行白底
                                };

                                // 汇总该区域四个方向上的有效跨区链接标记（如 ←1 →2）
                                let mut hints = Vec::new();
                                if let Some(l) = r.link_left {
                                    if l < reg_count {
                                        hints.push(format!("←{}", l + 1)); // 左向链接目标序号
                                    }
                                }
                                if let Some(l) = r.link_right {
                                    if l < reg_count {
                                        hints.push(format!("→{}", l + 1)); // 右向链接目标序号
                                    }
                                }
                                if let Some(l) = r.link_up {
                                    if l < reg_count {
                                        hints.push(format!("↑{}", l + 1)); // 上向链接目标序号
                                    }
                                }
                                if let Some(l) = r.link_down {
                                    if l < reg_count {
                                        hints.push(format!("↓{}", l + 1)); // 下向链接目标序号
                                    }
                                }
                                // 拼接跨区链接后缀字符串
                                let link_txt = if hints.is_empty() {
                                    String::new() // 无链接时为空
                                } else {
                                    format!("  {}", hints.join(" ")) // 空格分隔各方向提示
                                };
                                let prefix = if is_cur { "► " } else { "   " }; // 选中指示符
                                let label_str = format!("{prefix}{}  {}x{}{link_txt}", r.name, r.cols, r.rows); // 行显示文本

                                egui::Frame::NONE.fill(row_bg).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        // 区域标签支持单击选中与右键操作菜单
                                        let resp = ui.add(
                                            egui::Label::new(label_str)
                                                .sense(egui::Sense::click()) // 响应点击
                                                .truncate(), // 超长省略
                                        );
                                        if resp.clicked() {
                                            action_select = Some(i); // 记录选中区域下标
                                        }
                                        // 右键菜单：重命名 / 链接 / 清除链接 / 删除
                                        resp.context_menu(|ui| {
                                            if ui.button(tr(lang, "menu_rename_region")).clicked() {
                                                action_rename = Some(i);
                                                ui.close_menu();
                                            }
                                            if ui.button(tr(lang, "menu_link_region")).clicked() {
                                                action_link = Some(i);
                                                ui.close_menu();
                                            }
                                            if ui.button(tr(lang, "menu_clear_links")).clicked() {
                                                action_clear_links = Some(i);
                                                ui.close_menu();
                                            }
                                            ui.separator(); // 分隔危险操作
                                            if ui.button(tr(lang, "menu_del_region")).clicked() {
                                                action_del = Some(i);
                                                ui.close_menu();
                                            }
                                        });

                                        // 右对齐显示该区域独立的“锁定”复选框（全局锁开启时置灰禁用）
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let mut locked = r.locked; // 复制当前锁定布尔值
                                                ui.add_enabled_ui(!global_lock, |ui| {
                                                    if ui.checkbox(&mut locked, tr(lang, "lock")).changed() {
                                                        action_toggle_lock = Some((i, locked)); // 暂存锁定状态变更
                                                    }
                                                });
                                            },
                                        );
                                    });
                                });
                            }

                            // 执行区域列表内记录的延迟交互动作
                            if let Some(i) = action_select {
                                app.select_region(i); // 切换选中区域
                            }
                            if let Some(i) = action_rename {
                                app.select_region(i); // 先选中再重命名
                                let old = app.cur_layout().regions[i].name.clone(); // 预填旧名称
                                app.modal = Some(ModalDialog::RenameRegion { idx: i, buf: old }); // 打开重命名弹窗
                            }
                            if let Some(i) = action_link {
                                app.select_region(i); // 先选中源区域
                                app.open_link_dialog(i); // 打开跨区链接选择窗
                            }
                            if let Some(i) = action_clear_links {
                                app.clear_links_at(i); // 清除该区域双向链接
                            }
                            if let Some(i) = action_del {
                                app.del_region_at(i); // 删除该区域并修复其余链接索引
                            }
                            if let Some((i, locked)) = action_toggle_lock {
                                if app.global_lock {
                                    // 全局锁生效时提示需先取消全局锁定
                                    app.status_text = tr(lang, "lock_need_global_off_chk").to_string();
                                } else if let Some(r) = app.cur_layout_mut().regions.get_mut(i) {
                                    r.locked = locked; // 写回该区域独立锁定状态
                                }
                            }
                        });
                });

            ui.add_space(2.0); // 按钮行间距
            // 三等分区域管理按钮：新增区域 / 复制 / 删除
            ui.columns(3, |cols| {
                if cols[0]
                    .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "add_region")))
                    .clicked()
                {
                    app.add_region(); // 新增偏移后的新区域
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy")))
                    .clicked()
                {
                    app.dup_region(); // 复制当前区域
                }
                if cols[2]
                    .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
                    .clicked()
                {
                    app.del_region_at(app.cur); // 删除当前选中区域
                }
            });

            // 当前区域名称单行编辑框
            ui.horizontal(|ui| {
                ui.label(tr(lang, "region_name")); // “区域名称”标签
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut app.cur_region_mut().name) // 绑定区域名
                            .desired_width(ui.available_width()), // 填满行宽
                    )
                    .changed()
                {
                    app.refresh_overlay(); // 实时更新屏幕覆盖层上的区域标题
                }
            });

            // 区域像素坐标与宽高只读回显：(rx1, ry1) - (rx2, ry2)  W×H
            let r_snap = app.cur_region().clone();
            ui.label(
                RichText::new(format!(
                    "({:.0}, {:.0}) - ({:.0}, {:.0})  {:.0}×{:.0}",
                    r_snap.rx1, // 左边界
                    r_snap.ry1, // 上边界
                    r_snap.rx2, // 右边界
                    r_snap.ry2, // 下边界
                    r_snap.rx2 - r_snap.rx1, // 宽度
                    r_snap.ry2 - r_snap.ry1 // 高度
                ))
                .color(Color32::from_rgb(0x33, 0x33, 0x33)) // 深灰文字色
                .size(11.5), // 11.5pt 字号
            );

            // 网格列数 / 行数输入框
            ui.horizontal(|ui| {
                ui.label(tr(lang, "cols")); // “列”标签
                let c_resp = ui.add(egui::TextEdit::singleline(&mut app.cols_buf).desired_width(45.0)); // 列数输入
                ui.label(tr(lang, "rows")); // “行”标签
                let r_resp = ui.add(egui::TextEdit::singleline(&mut app.rows_buf).desired_width(45.0)); // 行数输入
                // 任意输入变化时解析正整数并同步更新格子尺寸与覆盖层
                if c_resp.changed() || r_resp.changed() {
                    let old_cols = app.cur_region().cols; // 旧列数
                    let old_rows = app.cur_region().rows; // 旧行数
                    let new_cols = app.cols_buf.trim().parse::<usize>().ok().filter(|&v| v > 0).unwrap_or(1); // 解析新列数（最小 1）
                    let new_rows = app.rows_buf.trim().parse::<usize>().ok().filter(|&v| v > 0).unwrap_or(1); // 解析新行数（最小 1）
                    if new_cols != old_cols || new_rows != old_rows {
                        let r = app.cur_region_mut(); // 可变借用当前区域
                        r.cols = new_cols; // 更新列数
                        r.rows = new_rows; // 更新行数
                        r.auto_fill_cell_size(); // 按新行列数重算单格宽高文本
                        app.refresh_overlay(); // 同步重绘覆盖层网格
                    }
                }
            });

            // 单格宽 / 高微调输入框（支持手动覆盖自动推算值）
            ui.label(tr(lang, "cell_wh_auto")); // 说明标签
            ui.horizontal(|ui| {
                ui.label(tr(lang, "width")); // “宽”标签
                let w_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_region_mut().cell_w).desired_width(60.0), // 单格宽度输入
                );
                ui.label(tr(lang, "height")); // “高”标签
                let h_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.cur_region_mut().cell_h).desired_width(60.0), // 单格高度输入
                );
                if w_resp.changed() || h_resp.changed() {
                    app.refresh_overlay(); // 尺寸变动后刷新覆盖层预览
                }
            });

            // 鼠标落点基准选择按钮组：格中心（center）与格左上角（topleft）
            let is_center = app.cur_region().origin != "topleft";
            ui.columns(2, |cols| {
                // “格中心”模式按钮（选中浅蓝、未选中浅灰）
                let b1 = egui::Button::new(tr(lang, "cell_center")).fill(if is_center {
                    Color32::from_rgb(0xBB, 0xDE, 0xFB) // 激活高亮
                } else {
                    Color32::from_rgb(0xEE, 0xEE, 0xEE) // 未选中
                });
                if cols[0].add_sized([cols[0].available_width(), 22.0], b1).clicked() {
                    app.cur_region_mut().origin = "center".to_string(); // 设为格中心落点
                }
                // “左上角”模式按钮
                let b2 = egui::Button::new(tr(lang, "topleft")).fill(if !is_center {
                    Color32::from_rgb(0xBB, 0xDE, 0xFB) // 激活高亮
                } else {
                    Color32::from_rgb(0xEE, 0xEE, 0xEE) // 未选中
                });
                if cols[1].add_sized([cols[1].available_width(), 22.0], b2).clicked() {
                    app.cur_region_mut().origin = "topleft".to_string(); // 设为格左上角落点
                }
            });

            // “按单格宽高×行列数反推外框大小”按钮
            if ui
                .add_sized(
                    [ui.available_width(), 22.0],
                    egui::Button::new(tr(lang, "resize_from_cells")),
                )
                .clicked()
            {
                app.resize_region_from_cells(); // 根据单格尺寸重算区域右下角坐标
            }

            // 启用跨区导航复选框（允许越界时自动跳转到相邻链接区域）
            if ui
                .checkbox(&mut app.cross_region, tr(lang, "cross_region"))
                .changed()
            {
                app.status_text = tr(
                    lang, // 当前语言
                    if app.cross_region { "cross_on" } else { "cross_off" }, // 对应状态提示
                )
                .to_string();
            }

            ui.add_space(6.0); // 区块间距

            // 配置持久化按钮行：保存 / 复制 JSON / 导出到文件
            ui.columns(3, |cols| {
                if cols[0]
                    .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "save")))
                    .clicked()
                {
                    app.save_active_profile(); // 保存当前活动配置文件
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "copy_json")))
                    .clicked()
                {
                    app.copy_json_to_clipboard(); // 序列化配置并写入系统剪贴板
                }
                if cols[2]
                    .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "export")))
                    .clicked()
                {
                    app.export_json_dialog(); // 弹出另存为对话框导出 JSON
                }
            });

            ui.add_space(6.0); // 区块间距

            // ===== 多游戏配置文件（Profiles）管理区块 =====
            ui.label(RichText::new(tr(lang, "config_title")).strong()); // “多游戏配置”标题
            ui.horizontal(|ui| {
                ui.label(tr(lang, "current")); // “当前”标签
                // 配置文件下拉列表
                egui::ComboBox::from_id_salt("profile_combo") // 下拉框唯一 ID
                    .selected_text(&app.config_combo_selected) // 当前下拉选中名称
                    .width(ui.available_width() - 4.0) // 自适应剩余宽度
                    .show_ui(ui, |ui| {
                        // 遍历 configs 目录下的所有配置名
                        for name in &app.config_names {
                            ui.selectable_value(&mut app.config_combo_selected, name.clone(), name);
                        }
                    });
            });

            // 四等分配置文件操作按钮：切换 / 新建 / 另存为 / 删除
            ui.columns(4, |cols| {
                // 切换配置按钮
                if cols[0]
                    .add_sized([cols[0].available_width(), 22.0], egui::Button::new(tr(lang, "switch_config")))
                    .clicked()
                {
                    let target = app.config_combo_selected.trim().to_string(); // 读取下拉框选定目标名
                    if target == app.active_config {
                        // 若未更改下拉选项则弹出手动输入配置名的切换框
                        app.modal = Some(ModalDialog::SwitchConfigInput {
                            buf: app.active_config.clone(),
                        });
                    } else if !app.config_names.contains(&target) {
                        // 目标不存在时弹窗提示并重置下拉框
                        let msg = crate::i18n::tr_fmt(lang, "cfg_missing", &[("name", &target)]);
                        app.config_combo_selected = app.active_config.clone();
                        app.show_alert(tr(lang, "tip"), msg);
                    } else {
                        // 切换到新配置前询问是否先保存当前配置
                        app.modal = Some(ModalDialog::ConfirmSwitchSave { target });
                    }
                }
                // 新建配置按钮
                if cols[1]
                    .add_sized([cols[1].available_width(), 22.0], egui::Button::new(tr(lang, "new")))
                    .clicked()
                {
                    app.modal = Some(ModalDialog::NewConfigInput { buf: String::new() }); // 弹出新建配置名输入框
                }
                // 另存为配置按钮
                if cols[2]
                    .add_sized([cols[2].available_width(), 22.0], egui::Button::new(tr(lang, "save_as")))
                    .clicked()
                {
                    app.modal = Some(ModalDialog::SaveAsInput {
                        buf: app.active_config.clone(), // 默认预填当前配置名
                    });
                }
                // 删除当前配置按钮
                if cols[3]
                    .add_sized([cols[3].available_width(), 22.0], egui::Button::new(tr(lang, "delete")))
                    .clicked()
                {
                    let names = config::list_config_names(&app.app_dir); // 实时读取磁盘上的配置数量
                    if names.len() <= 1 {
                        app.show_alert(tr(lang, "tip"), tr(lang, "cfg_del_last")); // 至少保留最后一个配置
                    } else {
                        app.modal = Some(ModalDialog::ConfirmDeleteConfig {
                            name: app.active_config.clone(), // 弹出删除确认框
                        });
                    }
                }
            });

            // 辅助工具行：全部快捷键配置弹窗 + 悬浮界面切换器窗口开关
            ui.add_space(4.0); // 顶部留白 4px
            ui.columns(2, |cols| {
                if cols[0]
                    .add_sized([cols[0].available_width(), 20.0], egui::Button::new(tr(lang, "btn_more_hotkeys")))
                    .clicked()
                {
                    app.open_hotkey_dialog(); // 打开完整快捷键管理弹窗
                }
                if cols[1]
                    .add_sized([cols[1].available_width(), 20.0], egui::Button::new(tr(lang, "btn_switcher")))
                    .clicked()
                {
                    app.switcher_open = !app.switcher_open; // 切换悬浮快捷界面切换器显隐
                }
            });

            ui.add_space(4.0); // 留白 4px

            // 绿色实时参数摘要回显（当前界面/区域、格子尺寸、步进、目标分辨率与当前格序号）
            let lay = app.cur_layout(); // 当前界面只读引用
            let reg = app.cur_region(); // 当前区域只读引用
            let res = compute_region(reg); // 计算网格参数与全部格点
            let (tw, th) = lay.target_resolution(); // 目标游戏分辨率
            let extra = if !res.points.is_empty() {
                format!("格#{}", app.cell_index % res.points.len()) // 拼接当前焦点格索引
            } else {
                String::new() // 空区域无格序号
            };
            let info_text = format!(
                "界面 {}  |  {} {}×{}\n格子 {}×{}  步进 {}/{}\n目标分辨率 {}×{}  {}",
                lay.name, // 界面名称
                reg.name, // 区域名称
                res.cols, // 列数
                res.rows, // 行数
                res.cell_w, // 单格宽度
                res.cell_h, // 单格高度
                res.step_x, // X 步进
                res.step_y, // Y 步进
                tw, // 目标宽
                th, // 目标高
                extra // 焦点格序号
            );
            ui.label(
                RichText::new(info_text) // 参数汇总文本
                    .color(Color32::from_rgb(0x00, 0x66, 0x33)) // 深绿信息色
                    .size(11.5), // 11.5pt 字号
            );

            // 灰色状态提示栏回显（显示最近操作结果或错误消息）
            ui.label(
                RichText::new(&app.status_text) // 状态文本
                    .color(Color32::from_rgb(0x66, 0x66, 0x66)) // 中灰色
                    .size(11.5), // 11.5pt 字号
            );
        });
}

/// 根据键帽状态（捕获中闪烁 / 刚绑定成功 / 常态）计算背景色与前景文字色
pub fn chip_colors(is_cap: bool, is_recent: bool, elapsed_ms: u128) -> (Option<Color32>, Color32) {
    if is_cap {
        // 每 280ms 交替翻转明暗橙色，形成醒目的等待输入闪烁动效
        let flash = (elapsed_ms / 280) % 2 == 0;
        if flash {
            (Some(Color32::from_rgb(0xFF, 0x98, 0x00)), Color32::WHITE) // 亮橙底 + 白字
        } else {
            (
                Some(Color32::from_rgb(0xFF, 0xE0, 0xB2)), // 浅橙底
                Color32::from_rgb(0xE6, 0x51, 0x00), // 深橙字
            )
        }
    } else if is_recent {
        // 刚刚完成绑定：浅绿底 + 深绿字反馈
        (
            Some(Color32::from_rgb(0xC8, 0xE6, 0xC9)), // 浅绿底
            Color32::from_rgb(0x1B, 0x5E, 0x20), // 深绿字
        )
    } else {
        // 默认常态：使用主题默认背景 + 深黑文字
        (None, Color32::from_rgb(0x22, 0x22, 0x22))
    }
}
