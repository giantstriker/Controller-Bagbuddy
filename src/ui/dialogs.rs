//! 浮动对话框与模态弹窗渲染模块：包含特征色点窗口、区域链接窗口、全部快捷键窗口、悬浮界面切换器与各类确认/输入模态框

use crate::app::{BagbuddyApp, CaptureTarget, ModalDialog}; // 引入应用状态、捕获目标与模态弹窗枚举
use crate::config; // 引入配置文件路径与名称合法化工具
use crate::i18n::{tr, tr_fmt}; // 引入国际化静态文案与模板格式化函数
use crate::keys::{default_hotkeys, hotkey_action_title, norm_keysym, pretty_key}; // 引入默认快捷键与键名格式化工具
use egui::{Color32, RichText, ScrollArea}; // 引入 egui 颜色、富文本与滚动区域

/// 统一渲染全部打开中的非模态窗口与模态对话框
pub fn render(app: &mut BagbuddyApp, ctx: &egui::Context) {
    render_feature_dialog(app, ctx); // 渲染特征色点采样与编辑窗口
    render_link_dialog(app, ctx); // 渲染区域双向链接目标选择窗口
    render_hotkey_dialog(app, ctx); // 渲染完整快捷键绑定设置窗口
    render_switcher_window(app, ctx); // 渲染悬浮界面快速切换器窗口
    render_modal(app, ctx); // 渲染居中模态提示/输入/确认弹窗
}

/// 渲染指定界面的“特征色点检测”配置窗口
fn render_feature_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    // 使用 take() 临时移出对话框状态，避免闭包内同时借用 app 与 feature_dlg
    let Some(mut dlg) = app.feature_dlg.take() else {
        return; // 未打开特征点对话框时直接返回
    };
    let lang = app.ui_lang; // 缓存界面语言
    // 查询目标界面的显示名称用于窗口标题
    let lay_name = app
        .layouts
        .get(dlg.layout_idx)
        .map(|l| l.name.clone())
        .unwrap_or_default();
    let title = tr_fmt(lang, "fp_title", &[("name", &lay_name)]); // 格式化窗口标题

    let mut open = true; // 控制窗口右上角关闭按钮状态
    let mut should_save = false; // 是否点击了保存按钮
    let mut should_cancel = false; // 是否点击了取消按钮
    let mut request_clear_confirm = false; // 是否请求弹出“清空全部色点”确认框
    let mut need_img_alert = false; // 未加载截图时点击取色的提示标志
    let mut switch_to_layout: Option<usize> = None; // 开始取色前需自动切回的目标界面索引

    egui::Window::new(title) // 创建可调整大小的浮动窗口
        .open(&mut open) // 绑定关闭按钮
        .resizable(true) // 允许用户调整窗口尺寸
        .default_size([430.0, 440.0]) // 默认初始尺寸 430×440
        .show(ctx, |ui| {
            ui.label(tr(lang, "fp_tip")); // 顶部使用说明提示
            ui.add_space(4.0); // 间距 4px

            // 颜色匹配容差输入框行
            ui.horizontal(|ui| {
                ui.label(tr(lang, "fp_tol")); // “容差”标签
                ui.add(egui::TextEdit::singleline(&mut dlg.tol_buf).desired_width(50.0)); // 容差数字输入
                ui.label(tr(lang, "fp_tol_hint")); // 容差范围说明
            });

            ui.add_space(4.0); // 间距 4px

            // 白底带边框的已采样特征点列表
            egui::Frame::NONE
                .fill(Color32::WHITE) // 白色列表底色
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xCC, 0xCC, 0xCC))) // 浅灰边框
                .inner_margin(egui::Margin::same(4)) // 4px 内边距
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("fp_points_list") // 滚动区 ID
                        .min_scrolled_height(180.0) // 最小可视高度 180px
                        .max_height(220.0) // 最大高度 220px
                        .auto_shrink([false, false]) // 固定可视区域不收缩
                        .show(ui, |ui| {
                            // 逐条显示特征点序号、坐标、RGB 值与容差
                            for (i, p) in dlg.points.iter().enumerate() {
                                let txt = format!(
                                    "{}. ({:.1}, {:.1})  RGB({},{},{})  ±{}",
                                    i + 1, // 1-based 序号
                                    p.x, // X 坐标
                                    p.y, // Y 坐标
                                    p.r, // 红色分量
                                    p.g, // 绿色分量
                                    p.b, // 蓝色分量
                                    p.tol // 匹配容差
                                );
                                let selected = dlg.selected == Some(i); // 判断当前行是否被选中
                                if ui.selectable_label(selected, txt).clicked() {
                                    dlg.selected = Some(i); // 更新选中行下标
                                }
                            }
                        });
                });

            ui.add_space(4.0); // 间距 4px
            // 三等分取色操作按钮行：开始/停止取色、删除选中点、清空全部
            ui.columns(3, |cols| {
                // 取色中按钮高亮淡黄底色并提示停止，否则为默认开始取色按钮
                let pick_btn = if dlg.pick_on {
                    egui::Button::new(tr(lang, "fp_stop"))
                        .fill(Color32::from_rgb(0xFF, 0xF5, 0x9D)) // 取色中高亮黄
                } else {
                    egui::Button::new(tr(lang, "fp_start")) // 默认开始取色按钮
                };
                if cols[0]
                    .add_sized([cols[0].available_width(), 24.0], pick_btn)
                    .clicked()
                {
                    if dlg.pick_on {
                        // 正在取色时点击则停止取色
                        dlg.pick_on = false;
                        dlg.hint = tr(lang, "fp_stopped").to_string(); // 显示已停止提示
                        dlg.hint_color = Color32::from_rgb(0x66, 0x66, 0x66); // 灰色提示文字
                    } else if app.image.is_none() {
                        // 尚未加载截图时提醒用户先载入图片
                        need_img_alert = true;
                    } else {
                        // 若当前画布不在对应界面，则请求切换过去
                        if app.layout_i != dlg.layout_idx {
                            switch_to_layout = Some(dlg.layout_idx);
                        }
                        dlg.pick_on = true; // 开启画布点击取色模式
                        dlg.hint = tr(lang, "fp_picking").to_string(); // 提示在画布上点选
                        dlg.hint_color = Color32::from_rgb(0x15, 0x65, 0xC0); // 蓝色提示文字
                    }
                }
                // 删除当前选中的特征点
                if cols[1]
                    .add_sized([cols[1].available_width(), 24.0], egui::Button::new(tr(lang, "fp_del_sel")))
                    .clicked()
                {
                    if let Some(sel) = dlg.selected {
                        if sel < dlg.points.len() {
                            dlg.points.remove(sel); // 从临时列表移除选中项
                            dlg.selected = None; // 清空选中索引
                        }
                    }
                }
                // 清空全部特征点（有数据时触发确认弹窗）
                if cols[2]
                    .add_sized([cols[2].available_width(), 24.0], egui::Button::new(tr(lang, "fp_clear")))
                    .clicked()
                    && !dlg.points.is_empty()
                {
                    request_clear_confirm = true; // 标记请求弹出二次确认框
                }
            });

            ui.add_space(4.0); // 间距 4px
            // 底部保存 / 取消按钮行
            ui.columns(2, |cols| {
                // 浅绿底保存按钮
                let save_btn = egui::Button::new(tr(lang, "fp_save"))
                    .fill(Color32::from_rgb(0xC8, 0xE6, 0xC9));
                if cols[0]
                    .add_sized([cols[0].available_width(), 26.0], save_btn)
                    .clicked()
                {
                    should_save = true; // 标记保存退出
                }
                // 取消按钮
                if cols[1]
                    .add_sized([cols[1].available_width(), 26.0], egui::Button::new(tr(lang, "cancel")))
                    .clicked()
                {
                    should_cancel = true; // 标记放弃修改并关闭
                }
            });

            // 底部动态提示文案（取色成功/停止/缺图警告）
            if !dlg.hint.is_empty() {
                ui.add_space(4.0); // 间距 4px
                ui.label(RichText::new(&dlg.hint).color(dlg.hint_color)); // 按状态色渲染提示
            }
        });

    // 窗口渲染完成后，统一执行延迟状态变更
    if let Some(li) = switch_to_layout {
        app.switch_layout(li); // 切回目标界面便于取色
    }
    if need_img_alert {
        app.show_alert(tr(lang, "tip"), tr(lang, "fp_need_img")); // 弹窗提示先载入截图
    }
    if request_clear_confirm {
        app.modal = Some(ModalDialog::ConfirmClearFeatures); // 弹出清空确认框
    }

    if should_save {
        // 解析并统一应用容差值到所有特征点
        let tol = dlg
            .tol_buf
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        for p in &mut dlg.points {
            p.tol = tol; // 统一更新容差
        }
        // 写回目标界面并持久化到配置文件
        if let Some(lay) = app.layouts.get_mut(dlg.layout_idx) {
            lay.feature_points = dlg.points.into_iter().map(|p| p.normalized()).collect(); // 规范化坐标并保存
            let n = lay.feature_points.len(); // 保存后的色点数量
            let name = lay.name.clone(); // 界面名称
            app.save_active_profile(); // 立即落盘保存
            app.status_text = if n > 0 {
                tr_fmt(lang, "fp_saved", &[("name", &name), ("n", &n.to_string())]) // 提示保存成功与数量
            } else {
                tr_fmt(lang, "fp_cleared", &[("name", &name)]) // 0 个点时提示已清空
            };
            app.mark_worker_dirty(); // 通知后台特征检测线程同步最新色点
        }
    } else if open && !should_cancel {
        app.feature_dlg = Some(dlg); // 未保存也未关闭时放回状态，下一帧继续渲染
    }
}

/// 渲染“链接到其他区域”居中选择对话框
fn render_link_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    // 临时移出链接弹窗状态
    let Some(mut dlg) = app.link_dlg.take() else {
        return; // 未打开直接返回
    };
    let lang = app.ui_lang; // 缓存界面语言
    let regs = app.cur_layout().regions.clone(); // 克隆当前界面的区域列表供只读展示
    // 若源区域索引越界或无可选目标区域，直接放弃弹窗
    if dlg.src_idx >= regs.len() || dlg.choices.is_empty() {
        return;
    }
    let src_name = regs[dlg.src_idx].name.clone(); // 源区域名称
    let mut open = true; // 窗口关闭按钮标志
    let mut confirmed_dst: Option<usize> = None; // 确认后的目标区域下标
    let mut cancelled = false; // 是否取消关闭

    egui::Window::new(tr(lang, "link_title")) // 链接窗口标题
        .open(&mut open) // 支持关闭按钮
        .collapsible(false) // 禁止折叠
        .resizable(false) // 固定尺寸
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]) // 居中锚定
        .show(ctx, |ui| {
            // 提示“将 {name} 自动按相对位置双向链接到：”
            ui.label(tr_fmt(lang, "link_label", &[("name", &src_name)]));
            ui.add_space(4.0); // 间距 4px
            // 渲染全部候选目标区域单选列表
            for (ci, &r_idx) in dlg.choices.iter().enumerate() {
                if let Some(r) = regs.get(r_idx) {
                    let txt = format!("{}. {}", r_idx + 1, r.name); // 1-based 序号与区域名称
                    if ui.selectable_label(dlg.selected_choice == ci, txt).clicked() {
                        dlg.selected_choice = ci; // 更新选中候选下标
                    }
                }
            }
            ui.add_space(8.0); // 按钮上方留白 8px
            // 确定 / 取消按钮
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "ok")).clicked() {
                    if let Some(&dst) = dlg.choices.get(dlg.selected_choice) {
                        confirmed_dst = Some(dst); // 记录最终选中的目标区域索引
                    }
                }
                if ui.button(tr(lang, "cancel")).clicked() {
                    cancelled = true; // 标记取消
                }
            });
        });

    if let Some(dst) = confirmed_dst {
        app.apply_region_link(dlg.src_idx, dst); // 自动计算方向并建立双向跨区链接
    } else if open && !cancelled {
        app.link_dlg = Some(dlg); // 保持窗口打开
    }
}

/// 渲染“全部快捷键设置”浮动窗口（涵盖全部功能动作与各界面直达热键）
fn render_hotkey_dialog(app: &mut BagbuddyApp, ctx: &egui::Context) {
    // 临时移出快捷键对话框状态
    let Some(mut dlg) = app.hotkey_dlg.take() else {
        return; // 未打开直接返回
    };
    let lang = app.ui_lang; // 缓存界面语言
    // 提前提取所有界面名称列表
    let layout_names: Vec<String> = app.layouts.iter().map(|l| l.name.clone()).collect();

    let mut open = true; // 窗口右上角关闭标志
    let mut do_save = false; // 是否点击保存
    let mut do_cancel = false; // 是否点击取消

    egui::Window::new(tr(lang, "hk_dlg_title")) // 窗口标题
        .open(&mut open) // 绑定关闭状态
        .resizable(true) // 允许拉伸窗口
        .default_size([460.0, 520.0]) // 默认大小 460×520
        .show(ctx, |ui| {
            ui.label(tr(lang, "hk_dlg_tip")); // 操作提示（Esc 取消、Backspace/Delete 清空）
            ui.add_space(6.0); // 留白 6px

            // 可滚动快捷键分组列表
            ScrollArea::vertical()
                .id_salt("hk_dlg_scroll") // 滚动区 ID
                .max_height(410.0) // 最大高度 410px
                .show(ui, |ui| {
                    // 定义功能热键的三个逻辑分组：格内移动、切区、其他全局动作
                    let groups: &[(&str, &[&str])] = &[
                        ("hk_group_cell", &["cell_left", "cell_right", "cell_up", "cell_down"]), // 方向步进组
                        ("hk_group_region", &["prev_region", "next_region"]), // 区域切换组
                        (
                            "hk_group_other", // 其他控制动作组
                            &[
                                "prev_layout", // 上一个界面
                                "next_layout", // 下一个界面
                                "toggle_mouse", // 启用/关闭鼠标步进
                                "toggle_overlay", // 显示/隐藏屏幕覆盖层
                                "toggle_global_lock", // 切换全局锁定
                                "cell_home", // 回到首格
                                "cell_again", // 重新移至当前格
                            ],
                        ),
                    ];

                    // 遍历渲染每个功能分组的三列网格（动作名 | 当前键位框 | 修改按钮）
                    for &(gkey, acts) in groups {
                        ui.add_space(4.0); // 组前间距
                        ui.label(RichText::new(tr(lang, gkey)).strong()); // 分组加粗标题
                        egui::Grid::new(gkey).num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                            for &act in acts {
                                ui.label(hotkey_action_title(lang, act)); // 第一列：动作完整名称
                                let waiting = dlg.waiting == Some(CaptureTarget::Hotkey(act.to_string())); // 是否正在等待此项按键
                                // 第二列：显示当前键位或“请按键...”提示
                                let key_txt = if waiting {
                                    tr(lang, "press_key").to_string() // 等待输入提示
                                } else {
                                    let p = pretty_key(dlg.keys.get(act).map(|s| s.as_str()).unwrap_or("")); // 美化键名
                                    if p.is_empty() {
                                        tr(lang, "hk_dlg_unset").to_string() // 未绑定提示
                                    } else {
                                        p // 格式化键名
                                    }
                                };
                                // 等待输入时浅黄高亮，常态浅灰底
                                let bg = if waiting {
                                    Color32::from_rgb(0xFF, 0xF5, 0x9D) // 等待按键：浅黄
                                } else {
                                    Color32::from_rgb(0xF5, 0xF5, 0xF5) // 常态：浅灰
                                };
                                egui::Frame::NONE
                                    .fill(bg) // 填充键位框背景
                                    .inner_margin(egui::Margin::symmetric(8, 2)) // 内边距
                                    .show(ui, |ui| {
                                        ui.set_min_width(90.0); // 最小宽度 90px 对齐美观
                                        ui.label(key_txt); // 显示键名
                                    });
                                // 第三列：“修改”按钮，点击进入等待监听模式
                                if ui.button(tr(lang, "hk_dlg_change")).clicked() {
                                    dlg.waiting = Some(CaptureTarget::Hotkey(act.to_string())); // 设置监听目标
                                    dlg.hint = tr(lang, "hk_listening").to_string(); // 显示正在监听提示
                                }
                                ui.end_row(); // 结束当前行
                            }
                        });
                    }

                    ui.add_space(6.0); // 分组间距
                    // 单独列出所有界面的直达切换热键
                    ui.label(RichText::new(tr(lang, "hk_dlg_section_layout")).strong());
                    egui::Grid::new("hk_dlg_layouts") // 界面热键网格 ID
                        .num_columns(3) // 三列布局
                        .spacing([8.0, 4.0]) // 行列间距
                        .show(ui, |ui| {
                            for (i, lname) in layout_names.iter().enumerate() {
                                // 第一列：“切换到 {界面名}”
                                ui.label(tr_fmt(lang, "hk_dlg_switch_to", &[("name", lname)]));
                                let waiting = dlg.waiting == Some(CaptureTarget::Layout(i)); // 是否等待捕获
                                let key_txt = if waiting {
                                    tr(lang, "press_key").to_string() // 等待按键
                                } else {
                                    let raw = dlg.layout_keys.get(i).map(|s| s.as_str()).unwrap_or(""); // 读取临时界面热键
                                    let p = pretty_key(raw); // 格式化键名
                                    if p.is_empty() {
                                        tr(lang, "hk_dlg_unset").to_string() // 未设置
                                    } else {
                                        p // 已设置键名
                                    }
                                };
                                // 等待按键浅黄高亮，常态浅蓝底以区分功能键
                                let bg = if waiting {
                                    Color32::from_rgb(0xFF, 0xF5, 0x9D) // 浅黄
                                } else {
                                    Color32::from_rgb(0xE3, 0xF2, 0xFD) // 浅蓝
                                };
                                egui::Frame::NONE
                                    .fill(bg) // 填充底色
                                    .inner_margin(egui::Margin::symmetric(8, 2)) // 内边距
                                    .show(ui, |ui| {
                                        ui.set_min_width(90.0); // 固定最小宽 90px
                                        ui.label(key_txt); // 显示热键文本
                                    });
                                // 点击“修改”进入该界面切换键的监听状态
                                if ui.button(tr(lang, "hk_dlg_change")).clicked() {
                                    dlg.waiting = Some(CaptureTarget::Layout(i)); // 设为等待监听此界面
                                    dlg.hint = tr(lang, "hk_listening").to_string(); // 显示监听提示
                                }
                                ui.end_row(); // 换行
                            }
                        });
                });

            ui.add_space(6.0); // 底部操作区留白
            // 恢复默认 / 保存 / 取消按钮行
            ui.horizontal(|ui| {
                // 一键恢复全部默认快捷键（界面热键重置为 F1..F12）
                if ui.button(tr(lang, "hk_dlg_reset")).clicked() {
                    dlg.keys = default_hotkeys(); // 恢复默认动作快捷键映射
                    for (i, k) in dlg.layout_keys.iter_mut().enumerate() {
                        *k = format!("f{}", (i + 1).min(12)); // 按序分配 F1~F12
                    }
                    dlg.waiting = None; // 取消任何监听态
                    dlg.hint.clear(); // 清空提示文本
                }
                if ui.button(tr(lang, "save")).clicked() {
                    do_save = true; // 标记保存退出
                }
                if ui.button(tr(lang, "cancel")).clicked() {
                    do_cancel = true; // 标记取消退出
                }
            });

            // 监听按键时显示红色醒目提示语
            if !dlg.hint.is_empty() {
                ui.label(RichText::new(&dlg.hint).color(Color32::from_rgb(0xC6, 0x28, 0x28)));
            }
        });

    if do_save {
        // 将编辑后的动作热键与界面切换键写回 app 并保存配置
        app.hotkeys = dlg.keys;
        for (i, k) in dlg.layout_keys.into_iter().enumerate() {
            if let Some(lay) = app.layouts.get_mut(i) {
                lay.switch_key = norm_keysym(&k); // 规范化键名后写入
            }
        }
        app.save_active_profile(); // 落盘保存当前配置
        app.mark_worker_dirty(); // 通知后台热键轮询线程刷新映射
    } else if open && !do_cancel {
        app.hotkey_dlg = Some(dlg); // 保持对话框打开
    }
}

/// 渲染悬浮式“界面切换器”小窗口，便于鼠标一键切换各个界面
fn render_switcher_window(app: &mut BagbuddyApp, ctx: &egui::Context) {
    if !app.switcher_open {
        return; // 未开启切换器时跳过
    }
    let lang = app.ui_lang; // 缓存界面语言
    let mut open = app.switcher_open; // 绑定窗口关闭状态
    let mut clicked_idx: Option<usize> = None; // 记录被点击的界面索引

    egui::Window::new(tr(lang, "switcher_title")) // 窗口标题
        .open(&mut open) // 允许通过右上角叉号关闭
        .resizable(false) // 固定紧凑尺寸
        .default_pos([40.0, 80.0]) // 默认初始位置
        .show(ctx, |ui| {
            // 顶部灰字提示语
            ui.label(RichText::new(tr(lang, "switcher_tip")).color(Color32::from_rgb(0x55, 0x55, 0x55)));
            ui.add_space(4.0); // 间距 4px
            // 为每个界面渲染一条全宽大按钮（选中蓝底、未选中蓝灰底）
            for (i, lay) in app.layouts.iter().enumerate() {
                let on = i == app.layout_i; // 是否为当前界面
                let pk = pretty_key(&lay.switch_key); // 格式化界面切换快捷键
                let txt = if pk.is_empty() {
                    lay.name.clone() // 无快捷键仅显示界面名
                } else {
                    format!("{}   [{}]", lay.name, pk) // 有快捷键则附带 [键名]
                };
                let bg = if on {
                    Color32::from_rgb(0x15, 0x65, 0xC0) // 当前界面：深蓝
                } else {
                    Color32::from_rgb(0x37, 0x47, 0x4F) // 其他界面：深蓝灰
                };
                if ui
                    .add_sized(
                        [220.0, 26.0], // 固定宽 220px × 高 26px
                        egui::Button::new(RichText::new(txt).color(Color32::WHITE)).fill(bg),
                    )
                    .clicked()
                {
                    clicked_idx = Some(i); // 记录待切换界面索引
                }
            }
        });

    app.switcher_open = open; // 回写窗口显隐开关
    if let Some(idx) = clicked_idx {
        app.switch_layout(idx); // 切换到用户点击的界面
    }
}

/// 渲染居中模态对话框（提示框、重命名输入框、新建/切换/另存为/删除配置确认框等）
fn render_modal(app: &mut BagbuddyApp, ctx: &egui::Context) {
    // 临时移出当前模态弹窗状态，便于分支内自由调用 app 方法
    let Some(mut modal) = app.modal.take() else {
        return; // 无模态框打开时直接返回
    };
    let lang = app.ui_lang; // 缓存界面语言
    let mut keep = true; // 默认本帧结束后继续保留弹窗，确认或取消后置为 false

    match &mut modal {
        // 通用信息/错误提示弹窗
        ModalDialog::Alert { title, message } => {
            egui::Window::new(title.as_str()) // 弹窗标题
                .collapsible(false) // 禁止折叠
                .resizable(false) // 禁止缩放
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]) // 屏幕居中
                .show(ctx, |ui| {
                    ui.label(message.as_str()); // 提示正文
                    ui.add_space(8.0); // 间距
                    if ui.button(tr(lang, "ok")).clicked() {
                        keep = false; // 点击确定后关闭
                    }
                });
        }
        // 重命名界面输入框弹窗
        ModalDialog::RenameLayout { idx, buf } => {
            let idx = *idx; // 复制目标界面下标
            let mut commit = false; // 是否提交修改
            egui::Window::new(tr(lang, "rename_layout"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "rename_prompt")); // 输入提示
                    let resp = ui.text_edit_singleline(buf); // 单行名称输入框
                    // 在输入框按 Enter 键时直接提交
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true; // 点击确定提交
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false; // 点击取消关闭
                        }
                    });
                });
            if commit {
                let name = buf.trim().to_string(); // 去除首尾空白
                if name.is_empty() {
                    // 空名称不允许提交，切换为提示弹窗
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr(lang, "name_empty").to_string(),
                    });
                    return; // 立即返回，不再写回原 modal
                }
                if let Some(lay) = app.layouts.get_mut(idx) {
                    lay.name = name.clone(); // 更新界面名称
                    app.save_active_profile(); // 立即保存配置
                    app.status_text = tr_fmt(lang, "renamed", &[("name", &name)]); // 更新状态提示
                    app.refresh_overlay(); // 刷新覆盖层名称显示
                    app.mark_worker_dirty(); // 通知后台线程同步
                }
                keep = false; // 提交完成后关闭弹窗
            }
        }
        // 重命名区域输入框弹窗
        ModalDialog::RenameRegion { idx, buf } => {
            let idx = *idx; // 复制目标区域下标
            let mut commit = false; // 是否提交
            egui::Window::new(tr(lang, "rename_region"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "rename_prompt")); // 输入提示
                    let resp = ui.text_edit_singleline(buf); // 单行输入框
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true; // 回车提交
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true; // 点击确定提交
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false; // 取消关闭
                        }
                    });
                });
            if commit {
                let name = buf.trim().to_string(); // 清洗首尾空格
                if name.is_empty() {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr(lang, "name_empty").to_string(),
                    });
                    return;
                }
                if let Some(r) = app.cur_layout_mut().regions.get_mut(idx) {
                    r.name = name; // 更新区域名称
                    app.save_active_profile(); // 保存配置
                    app.refresh_overlay(); // 刷新覆盖层标题
                }
                keep = false; // 关闭弹窗
            }
        }
        // 画布新框选区域尺寸二次确认弹窗
        ModalDialog::ConfirmNewBox { w, h, old_rect } => {
            let (w, h, old) = (*w, *h, *old_rect); // 拷贝宽高与旧矩形用于回滚
            let mut decision: Option<bool> = None; // 记录用户选择（是/否）
            egui::Window::new(tr(lang, "confirm_box"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(
                        lang,
                        "confirm_box_msg", // 展示新框宽高确认提示
                        &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
                    ));
                    ui.add_space(6.0); // 间距
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 确认应用新框
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 拒绝并恢复旧框
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.cur_region_mut().auto_fill_cell_size(); // 按新框大小自动计算单格尺寸
                    app.status_text = tr_fmt(
                        lang,
                        "box_ok", // 状态栏反馈新框尺寸
                        &[("w", &format!("{w:.0}")), ("h", &format!("{h:.0}"))],
                    );
                } else {
                    app.cur_region_mut().set_rect(old.0, old.1, old.2, old.3); // 回滚至原矩形坐标
                    app.status_text = tr(lang, "box_cancel").to_string(); // 提示已取消重框选
                }
                app.refresh_overlay(); // 同步更新覆盖层
                keep = false; // 关闭弹窗
            }
        }
        // 清空特征色点确认弹窗
        ModalDialog::ConfirmClearFeatures => {
            let mut decision: Option<bool> = None; // 用户确认结果
            egui::Window::new(tr(lang, "confirm"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "fp_clear_confirm")); // 清空提示
                    ui.add_space(6.0); // 间距
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 确认清空
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 取消清空
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    // 清空特征点对话框内的临时采样列表与选中状态
                    if let Some(ref mut dlg) = app.feature_dlg {
                        dlg.points.clear();
                        dlg.selected = None;
                    }
                }
                keep = false; // 关闭确认框
            }
        }
        // 手动输入目标配置名进行切换的弹窗
        ModalDialog::SwitchConfigInput { buf } => {
            let list_str = app.config_names.join(", "); // 拼接当前可用配置列表文本
            let prompt = tr_fmt(
                lang,
                "cfg_switch_prompt", // 提示当前配置与全部可选名称
                &[("cur", &app.active_config), ("list", &list_str)],
            );
            let mut commit = false; // 提交标志
            egui::Window::new(tr(lang, "cfg_switch_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(prompt); // 展示可选列表提示
                    let resp = ui.text_edit_singleline(buf); // 配置名输入框
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true; // 回车提交
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true; // 点击确定
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false; // 点击取消
                        }
                    });
                });
            if commit {
                let target = config::safe_config_name(buf); // 清洗非法文件名字符
                if target == app.active_config {
                    keep = false; // 与当前配置相同时直接关闭
                } else if !app.config_names.contains(&target) {
                    // 目标配置不存在则弹窗告警
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr_fmt(lang, "cfg_missing", &[("name", &target)]),
                    });
                    return;
                } else {
                    // 进入“切换前是否先保存当前配置”确认流程
                    app.modal = Some(ModalDialog::ConfirmSwitchSave { target });
                    return;
                }
            }
        }
        // 切换配置前询问是否保存当前配置的确认框
        ModalDialog::ConfirmSwitchSave { target } => {
            let target_c = target.clone(); // 克隆目标配置名
            let mut decision: Option<bool> = None; // 是否先保存
            egui::Window::new(tr(lang, "cfg_switch_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_switch_save", &[("name", &app.active_config)]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 先保存再切换
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 不保存直接切换
                        }
                    });
                });
            if let Some(save_first) = decision {
                if save_first {
                    app.save_active_profile(); // 先持久化当前配置
                }
                app.switch_to_config(&target_c); // 加载并切换到目标配置
                keep = false; // 关闭弹窗
            }
        }
        // 新建配置文件名称输入弹窗
        ModalDialog::NewConfigInput { buf } => {
            let mut commit = false; // 提交标志
            egui::Window::new(tr(lang, "cfg_new_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "cfg_new_name_prompt")); // 输入新配置名提示
                    let resp = ui.text_edit_singleline(buf); // 名称输入框
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true; // 回车提交
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true; // 确定提交
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false; // 取消关闭
                        }
                    });
                });
            if commit {
                let safe = config::safe_config_name(buf); // 规范化配置文件名
                // 若同名配置文件已存在，禁止覆盖并提示
                if config::config_path(&app.app_dir, &safe).is_file() {
                    app.modal = Some(ModalDialog::Alert {
                        title: tr(lang, "tip").to_string(),
                        message: tr_fmt(lang, "cfg_exists", &[("name", &safe)]),
                    });
                    return;
                }
                // 询问新建前是否保存当前配置
                app.modal = Some(ModalDialog::ConfirmNewSave { new_name: safe });
                return;
            }
        }
        // 新建配置前询问是否保存当前配置的确认框
        ModalDialog::ConfirmNewSave { new_name } => {
            let target = new_name.clone(); // 克隆新建配置名
            let mut decision: Option<bool> = None; // 是否先保存
            egui::Window::new(tr(lang, "cfg_new_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_new_save", &[("name", &app.active_config)]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 先保存再新建
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 直接新建
                        }
                    });
                });
            if let Some(save_first) = decision {
                if save_first {
                    app.save_active_profile(); // 保存当前配置
                }
                app.create_new_config_file(&target); // 创建并切换到新的空配置文件
                keep = false; // 关闭弹窗
            }
        }
        // “配置另存为”名称输入弹窗
        ModalDialog::SaveAsInput { buf } => {
            let mut commit = false; // 提交标志
            egui::Window::new(tr(lang, "cfg_save_as_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, "cfg_new_name_prompt")); // 提示输入目标名
                    let resp = ui.text_edit_singleline(buf); // 名称输入
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true; // 回车提交
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "ok")).clicked() {
                            commit = true; // 确定提交
                        }
                        if ui.button(tr(lang, "cancel")).clicked() {
                            keep = false; // 取消关闭
                        }
                    });
                });
            if commit {
                let safe = config::safe_config_name(buf); // 规范化文件名
                // 若目标与当前不同且磁盘已存在同名文件，弹出覆盖确认框
                if safe != app.active_config && config::config_path(&app.app_dir, &safe).is_file() {
                    app.modal = Some(ModalDialog::ConfirmSaveAsOverwrite { new_name: safe });
                    return;
                }
                app.perform_save_as(&safe); // 执行另存为操作
                keep = false; // 关闭弹窗
            }
        }
        // 另存为同名文件覆盖确认弹窗
        ModalDialog::ConfirmSaveAsOverwrite { new_name } => {
            let target = new_name.clone(); // 克隆目标文件名
            let mut decision: Option<bool> = None; // 是否允许覆盖
            egui::Window::new(tr(lang, "cfg_save_as_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_overwrite", &[("name", &target)])); // 覆盖确认文案
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 确认覆盖
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 放弃覆盖
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.perform_save_as(&target); // 覆写目标配置文件
                }
                keep = false; // 关闭弹窗
            }
        }
        // 删除配置文件二次确认弹窗
        ModalDialog::ConfirmDeleteConfig { name } => {
            let target = name.clone(); // 克隆待删除配置名
            let mut decision: Option<bool> = None; // 是否确认删除
            egui::Window::new(tr(lang, "cfg_del_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr_fmt(lang, "cfg_del_confirm", &[("name", &target)])); // 删除确认提示
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "yes")).clicked() {
                            decision = Some(true); // 确认删除
                        }
                        if ui.button(tr(lang, "no")).clicked() {
                            decision = Some(false); // 取消删除
                        }
                    });
                });
            if let Some(ok) = decision {
                if ok {
                    app.perform_delete_config(&target); // 从磁盘删除配置并自动切到剩余首项
                }
                keep = false; // 关闭弹窗
            }
        }
    }

    // 若本帧未关闭弹窗，则放回 app.modal 供下一帧继续展示
    if keep {
        app.modal = Some(modal);
    }
}
