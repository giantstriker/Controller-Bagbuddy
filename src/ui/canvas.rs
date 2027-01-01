//! 右侧主画布 UI 模块：负责背包截图显示、等比缩放映射、区域框/网格/手柄绘制、跨区连线箭头、特征色点标记及鼠标交互编辑

use crate::app::{BagbuddyApp, DragMode, ModalDialog}; // 引入应用主状态、拖拽模式与模态弹窗枚举
use crate::i18n::{tr, tr_fmt}; // 引入国际化翻译函数
use crate::model::{compute_region, FeaturePoint, Region}; // 引入网格计算、特征色点与区域数据结构
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui}; // 引入 egui 绘图基础类型
use std::collections::BTreeMap; // 引入有序映射表用于去重聚合跨区连线边

const COLOR_ACTIVE: Color32 = Color32::from_rgb(0x00, 0xE6, 0x76); // 当前选中区域的边框高亮色（亮绿）
const COLOR_INACTIVE: Color32 = Color32::WHITE; // 非当前选中区域的边框颜色（白色）
const COLOR_ARROW: Color32 = Color32::from_rgb(0xFF, 0xEA, 0x00); // 区域跨区链接箭头的颜色（明黄）

/// 渲染主画布区域并处理所有鼠标拖拽、取色与右键菜单交互
pub fn render(app: &mut BagbuddyApp, ctx: &egui::Context, ui: &mut Ui) {
    // 获取中央画布全部可用尺寸
    let available = ui.available_size();
    // 分配完整画布交互区域，监听点击与拖拽手势
    let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
    // 创建裁剪到画布矩形内的绘图器
    let painter = ui.painter_at(rect);
    // 绘制深灰色画布背景
    painter.rect_filled(rect, 0.0, Color32::from_rgb(0x1E, 0x1E, 0x1E));

    // 当截图存在且尚未上传 GPU 纹理（或截图版本号已递增）时，重新生成 egui 纹理
    if app.image.is_some() && (app.texture.is_none() || app.loaded_texture_version != app.image_version) {
        if let Some(ref rgb) = app.image {
            // 将 image::RgbImage 原始像素字节包装为 egui::ColorImage
            let color_img = egui::ColorImage::from_rgb(
                [rgb.width() as usize, rgb.height() as usize], // 图像宽、高像素尺寸
                rgb.as_raw(), // RGB 连续字节切片
            );
            // 将图像上传为线性过滤的 GPU 纹理句柄
            let tex = ctx.load_texture(
                format!("bagbuddy_screenshot_{}", app.image_version), // 带版本号的唯一纹理名
                color_img, // 颜色图像数据
                egui::TextureOptions::LINEAR, // 线性插值缩放以保持画面平滑
            );
            app.texture = Some(tex); // 缓存纹理句柄
            app.loaded_texture_version = app.image_version; // 同步已加载纹理版本号
        }
    }

    // 计算截图在画布内的等比居中适配变换参数（缩放比例 scale 与左上角偏移 ox, oy）
    let cw = rect.width().max(1.0) as f64; // 画布宽度（防止为 0）
    let ch = rect.height().max(1.0) as f64; // 画布高度（防止为 0）
    let (scale, ox, oy) = if let Some((iw, ih)) = app.img_size() {
        let iwf = iw as f64; // 原图宽度浮点值
        let ihf = ih as f64; // 原图高度浮点值
        let s = (cw / iwf).min(ch / ihf); // 取宽高缩放比的较小值保证完整显示
        (s, (cw - iwf * s) / 2.0, (ch - ihf * s) / 2.0) // 计算居中留白偏移量
    } else {
        (1.0, 0.0, 0.0) // 未加载截图时采用 1:1 无偏移坐标系
    };
    app.canvas_scale = scale; // 保存当前画布缩放比供外部查阅
    app.canvas_offset_x = ox; // 保存当前 X 方向居中偏移
    app.canvas_offset_y = oy; // 保存当前 Y 方向居中偏移

    // 闭包：将原图像素坐标 (ix, iy) 映射到屏幕画布坐标 Pos2
    let img_to_screen = |ix: f64, iy: f64| -> Pos2 {
        Pos2::new(
            rect.left() + (ix * scale + ox) as f32, // 屏幕 X 坐标
            rect.top() + (iy * scale + oy) as f32, // 屏幕 Y 坐标
        )
    };
    // 闭包：将屏幕画布坐标 Pos2 反向映射回原图像素坐标 (ix, iy)
    let screen_to_img = |pos: Pos2| -> (f64, f64) {
        if scale == 0.0 {
            return (0.0, 0.0); // 防止除零异常
        }
        (
            ((pos.x - rect.left()) as f64 - ox) / scale, // 原图 X 坐标
            ((pos.y - rect.top()) as f64 - oy) / scale, // 原图 Y 坐标
        )
    };

    // 若纹理与图片尺寸均就绪，在对应适配矩形内绘制背包截图
    if let (Some(ref tex), Some((iw, ih))) = (&app.texture, app.img_size()) {
        let tl = img_to_screen(0.0, 0.0); // 图片左上角映射位置
        let br = img_to_screen(iw as f64, ih as f64); // 图片右下角映射位置
        painter.image(
            tex.id(), // GPU 纹理 ID
            Rect::from_min_max(tl, br), // 目标绘制矩形
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), // 完整 UV 采样区间 [0, 1]
            Color32::WHITE, // 原色不着色叠加
        );
    }

    // 处理鼠标点击、框选新建区域、移动/缩放区域与特征点取色
    handle_canvas_pointer(app, &response, &screen_to_img);

    // 克隆当前界面的区域列表用于只读绘制
    let regions = app.cur_layout().regions.clone();
    // 遍历绘制每个区域（选中区域额外绘制内部网格、格点圆点与四角手柄）
    for (i, reg) in regions.iter().enumerate() {
        let active = i == app.cur; // 判断是否为当前选中区域
        let color = if active { COLOR_ACTIVE } else { COLOR_INACTIVE }; // 选择区域边框色
        draw_region(
            &painter, // 绘图器
            reg, // 区域数据
            color, // 边框与网格主色
            active, // 是否为当前激活区域
            i, // 区域索引（用于序号标题）
            app.cell_index, // 当前焦点格子索引
            scale, // 当前画布缩放系数
            &img_to_screen, // 坐标映射函数
        );
    }

    // 绘制区域之间的双向跨区导航黄色箭头及方向标签
    draw_link_arrows(&painter, &regions, scale, &img_to_screen);

    // 当特征色点对话框打开且已加载截图时，在画布上叠加显示特征点编号与红色圆环标记
    if let Some(ref dlg) = app.feature_dlg {
        if app.image.is_some() {
            for (i, p) in dlg.points.iter().enumerate() {
                let c = img_to_screen(p.x, p.y); // 计算特征点在画布上的中心点
                // 绘制浅红填充、深红描边的特征点圆圈
                painter.circle(
                    c, // 圆心位置
                    6.0, // 半径 6px
                    Color32::from_rgb(0xFF, 0x8A, 0x80), // 内部填充色
                    Stroke::new(2.0_f32, Color32::from_rgb(0xFF, 0x17, 0x44)), // 2px 深红描边
                );
                // 在圆点右上角标注 1-based 序号
                painter.text(
                    Pos2::new(c.x + 10.0, c.y - 10.0), // 文本锚点偏移
                    egui::Align2::LEFT_CENTER, // 左中对齐
                    (i + 1).to_string(), // 特征点序号文本
                    egui::FontId::proportional(12.0), // 12pt 比例字体
                    Color32::from_rgb(0xB7, 0x1C, 0x1C), // 暗红文字色
                );
            }
        }
    }

    // 非快捷键捕获状态下，支持在画布区域上右键弹出区域快捷操作菜单
    let lang = app.ui_lang; // 缓存界面语言
    if app.capturing.is_none() {
        let mut ctx_action: Option<(u8, usize)> = None; // 记录右键菜单选中的动作编码与目标区域索引
        response.context_menu(|ui| {
            // 检测右键点击位置是否命中了某个区域
            let hit = ui.input(|i| i.pointer.interact_pos()).and_then(|pos| {
                let (ix, iy) = screen_to_img(pos); // 转为原图坐标
                region_at(&app.cur_layout().regions, ix, iy) // 查找最顶层命中的区域索引
            });
            // 未命中任何区域时立即关闭菜单
            let Some(idx) = hit else {
                ui.close_menu(); // 关闭空菜单
                return;
            };
            // 菜单项 1：重命名区域
            if ui.button(tr(lang, "menu_rename_region")).clicked() {
                ctx_action = Some((1, idx)); // 记录重命名动作
                ui.close_menu(); // 关闭菜单
            }
            // 菜单项 2：链接到其他区域
            if ui.button(tr(lang, "menu_link_region")).clicked() {
                ctx_action = Some((2, idx)); // 记录链接动作
                ui.close_menu(); // 关闭菜单
            }
            // 菜单项 3：清除该区域的所有链接
            if ui.button(tr(lang, "menu_clear_links")).clicked() {
                ctx_action = Some((3, idx)); // 记录清除链接动作
                ui.close_menu(); // 关闭菜单
            }
            ui.separator(); // 分隔危险操作
            // 菜单项 4：删除该区域
            if ui.button(tr(lang, "menu_del_region")).clicked() {
                ctx_action = Some((4, idx)); // 记录删除动作
                ui.close_menu(); // 关闭菜单
            }
        });
        // 执行右键菜单记录的动作
        if let Some((kind, idx)) = ctx_action {
            app.select_region(idx); // 先将目标区域切换为当前选中区域
            match kind {
                1 => {
                    // 打开区域重命名模态框并预填原名称
                    let old = app.cur_layout().regions[idx].name.clone();
                    app.modal = Some(ModalDialog::RenameRegion { idx, buf: old });
                }
                2 => app.open_link_dialog(idx), // 打开区域链接选择对话框
                3 => app.clear_links_at(idx), // 清除目标区域所有双向链接
                4 => app.del_region_at(idx), // 删除目标区域
                _ => {} // 兜底忽略未知动作码
            }
        }
    }
}

/// 命中检测：按逆序（后绘制在上层）查找包含原图点 (ix, iy) 的区域索引
fn region_at(regions: &[Region], ix: f64, iy: f64) -> Option<usize> {
    for (i, r) in regions.iter().enumerate().rev() {
        // 判断坐标是否落在区域闭区间内
        if ix >= r.rx1 && ix <= r.rx2 && iy >= r.ry1 && iy <= r.ry2 {
            return Some(i); // 返回最顶层命中的区域下标
        }
    }
    None // 未命中任何区域
}

/// 拖拽手柄命中检测：优先检测当前选中区域的四个角点，其次检测区域内部移动，最后判定为框选新区域
fn hit_handle(regions: &[Region], cur: usize, ix: f64, iy: f64) -> (DragMode, Option<usize>) {
    // 安全获取当前选中区域引用
    let r = &regions[cur.min(regions.len().saturating_sub(1))];
    // 定义四个角点对应的缩放模式与坐标
    let handles = [
        (DragMode::Nw, r.rx1, r.ry1), // 左上角缩放手柄
        (DragMode::Ne, r.rx2, r.ry1), // 右上角缩放手柄
        (DragMode::Sw, r.rx1, r.ry2), // 左下角缩放手柄
        (DragMode::Se, r.rx2, r.ry2), // 右下角缩放手柄
    ];
    // 在 ±8 原图像素容差内命中任一角点即返回对应缩放模式
    for (mode, hx, hy) in handles {
        if (ix - hx).abs() <= 8.0 && (iy - hy).abs() <= 8.0 {
            return (mode, None); // 命中角点手柄
        }
    }
    // 未命中角点时检查是否落在某个区域内部，若是则进入整体移动模式
    if let Some(hit) = region_at(regions, ix, iy) {
        return (DragMode::Move, Some(hit)); // 命中区域内部，同时返回需切换的区域下标
    }
    // 落在空白处则进入重新框选区域模式
    (DragMode::New, None)
}

/// 统一处理画布上的鼠标指针事件：特征点取色、左键点击选区、左键拖拽移动/缩放/重框选
fn handle_canvas_pointer(
    app: &mut BagbuddyApp,
    response: &egui::Response,
    screen_to_img: &impl Fn(Pos2) -> (f64, f64),
) {
    // 1. 若特征点取色模式处于开启状态，左键点击直接采样像素颜色并拦截后续框选拖拽
    let picking_active = app.feature_dlg.as_ref().map(|d| d.pick_on).unwrap_or(false);
    if picking_active {
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let (ix, iy) = screen_to_img(pos); // 将点击位置换算为原图坐标
                pick_feature_pixel(app, ix, iy); // 从原图取色并加入特征点列表
            }
        }
        return; // 取色期间不触发区域拖拽
    }

    // 2. 鼠标左键按下（开始拖拽或单击）
    if response.drag_started_by(egui::PointerButton::Primary)
        || response.clicked_by(egui::PointerButton::Primary)
    {
        if let Some(pos) = response.interact_pointer_pos() {
            let (ix, iy) = screen_to_img(pos); // 转换点击位置到原图坐标系
            // 点击命中其他区域时，先切换当前选中的区域
            if let Some(hit) = region_at(&app.cur_layout().regions, ix, iy) {
                if hit != app.cur {
                    app.select_region(hit); // 切换当前区域并同步输入框
                }
            }
            // 若是左键拖拽起点且当前区域未被锁定，则初始化拖拽会话状态
            if response.drag_started_by(egui::PointerButton::Primary) && !app.region_is_locked() {
                // 判断命中手柄类型（角点缩放/整体移动/重新框选）
                let (mode, switch_to) = hit_handle(&app.cur_layout().regions, app.cur, ix, iy);
                // 若移动手势命中其他区域，确保切换到该区域
                if let Some(h) = switch_to {
                    if h != app.cur {
                        app.select_region(h); // 切换焦点区域
                    }
                }
                let orig = app.cur_region().rect(); // 记录拖拽开始前的原始矩形，便于取消回滚
                app.drag_mode = Some(mode); // 保存当前拖拽模式
                app.drag_start = (ix, iy); // 保存拖拽起点原图坐标
                app.drag_orig_rect = orig; // 保存原始四边坐标
                // 若为新建框选模式，先将矩形初始化为起点的零面积点
                if mode == DragMode::New {
                    let r = app.cur_region_mut(); // 可变借用当前区域
                    r.rx1 = ix; // 起点左边界
                    r.rx2 = ix; // 起点右边界
                    r.ry1 = iy; // 起点上边界
                    r.ry2 = iy; // 起点下边界
                }
            }
        }
    }

    // 3. 鼠标左键持续拖动中：实时更新区域四边坐标并刷新覆盖层
    if response.dragged_by(egui::PointerButton::Primary) {
        if let (Some(mode), Some(pos)) = (app.drag_mode, response.interact_pointer_pos()) {
            if !app.region_is_locked() {
                let (ix, iy) = screen_to_img(pos); // 当前指针原图坐标
                let (x0, y0) = app.drag_start; // 拖拽起点坐标
                let b = app.drag_orig_rect; // 拖拽前原始矩形 (rx1, ry1, rx2, ry2)
                let img_size = app.img_size(); // 原图尺寸用于边界裁剪
                let r = app.cur_region_mut(); // 可变借用当前区域
                match mode {
                    DragMode::New => {
                        // 重新框选：按起点与当前点自动取 min/max 形成矩形
                        r.rx1 = x0.min(ix);
                        r.rx2 = x0.max(ix);
                        r.ry1 = y0.min(iy);
                        r.ry2 = y0.max(iy);
                    }
                    DragMode::Move => {
                        // 整体平移：在原始矩形基础上叠加位移增量
                        let dx = ix - x0;
                        let dy = iy - y0;
                        r.set_rect(b.0 + dx, b.1 + dy, b.2 + dx, b.3 + dy);
                    }
                    DragMode::Nw => {
                        // 拖动左上角点
                        r.rx1 = ix;
                        r.ry1 = iy;
                    }
                    DragMode::Ne => {
                        // 拖动右上角点
                        r.rx2 = ix;
                        r.ry1 = iy;
                    }
                    DragMode::Sw => {
                        // 拖动左下角点
                        r.rx1 = ix;
                        r.ry2 = iy;
                    }
                    DragMode::Se => {
                        // 拖动右下角点
                        r.rx2 = ix;
                        r.ry2 = iy;
                    }
                }
                r.normalize_rect(img_size); // 规范化坐标顺序并限制在图片范围内
                app.refresh_overlay(); // 若屏幕覆盖层开启则同步刷新边框
            }
        }
    }

    // 4. 鼠标左键松开结束拖拽：处理新建框确认、过小回滚或角点缩放后重算格子尺寸
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(mode) = app.drag_mode.take() {
            let img_size = app.img_size(); // 读取原图尺寸
            let old = app.drag_orig_rect; // 读取拖拽前备份的原始矩形
            // 计算当前矩形宽高
            let (w, h) = {
                let r = app.cur_region();
                ((r.rx2 - r.rx1).abs(), (r.ry2 - r.ry1).abs())
            };
            if mode == DragMode::New {
                // 新框选尺寸小于 8×8 视为误触，自动还原旧矩形
                if w < 8.0 || h < 8.0 {
                    app.cur_region_mut().set_rect(old.0, old.1, old.2, old.3); // 恢复原坐标
                    app.status_text = tr(app.ui_lang, "box_too_small").to_string(); // 提示框选过小
                } else {
                    // 合法新框：规范化后弹出“是否应用新框选区域”确认弹窗
                    app.cur_region_mut().normalize_rect(img_size); // 边界裁剪与规范化
                    app.modal = Some(ModalDialog::ConfirmNewBox {
                        w, // 新框宽度
                        h, // 新框高度
                        old_rect: old, // 保留旧框以便用户选择“否”时回滚
                    });
                }
            } else {
                // 移动或角点缩放结束：规范化矩形，并在缩放后自动重算单格宽高
                let r = app.cur_region_mut();
                r.normalize_rect(img_size); // 规范化四边坐标
                if matches!(mode, DragMode::Nw | DragMode::Ne | DragMode::Sw | DragMode::Se) {
                    r.auto_fill_cell_size(); // 四角缩放后自动按行列数回填单格尺寸
                }
            }
            app.refresh_overlay(); // 同步刷新屏幕覆盖层
        }
    }
}

/// 在截图 (ix, iy) 处采样 RGB 像素并追加到当前打开的特征色点对话框列表中
fn pick_feature_pixel(app: &mut BagbuddyApp, ix: f64, iy: f64) {
    // 必须已加载截图才可取色
    let Some(ref img) = app.image else {
        return;
    };
    let iw = img.width(); // 图像宽度
    let ih = img.height(); // 图像高度
    if iw == 0 || ih == 0 {
        return; // 空图像直接返回
    }
    // 将浮点坐标钳制到合法像素索引范围 [0, w-1] × [0, h-1]
    let x = ix.clamp(0.0, (iw - 1) as f64);
    let y = iy.clamp(0.0, (ih - 1) as f64);
    // 读取四舍五入后像素点的 RGB 值
    let px = img.get_pixel(x.round() as u32, y.round() as u32);
    let (r, g, b) = (px[0], px[1], px[2]); // 解构红、绿、蓝三通道

    let lang = app.ui_lang; // 缓存界面语言
    // 若特征点对话框仍然打开，则构造并追加新特征点
    if let Some(ref mut dlg) = app.feature_dlg {
        // 解析对话框中填写的容差值（默认 15，钳制在 0..=255）
        let tol = dlg
            .tol_buf
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        // 坐标保留两位小数后存入特征点数组
        dlg.points.push(FeaturePoint {
            x: (x * 100.0).round() / 100.0, // 保留两位小数的 X 坐标
            y: (y * 100.0).round() / 100.0, // 保留两位小数的 Y 坐标
            r, // 采样红色通道
            g, // 采样绿色通道
            b, // 采样蓝色通道
            tol, // 颜色匹配容差
        });
        let n = dlg.points.len(); // 当前已采样的特征点总数
        // 更新对话框底部的取色成功提示文案
        dlg.hint = tr_fmt(
            lang,
            "fp_added",
            &[
                ("n", &n.to_string()), // 当前序号
                ("x", &format!("{x:.1}")), // X 坐标（一位小数）
                ("y", &format!("{y:.1}")), // Y 坐标（一位小数）
                ("r", &r.to_string()), // R 值
                ("g", &g.to_string()), // G 值
                ("b", &b.to_string()), // B 值
                ("tol", &tol.to_string()), // 容差值
            ],
        );
        dlg.hint_color = Color32::from_rgb(0x2E, 0x7D, 0x32); // 绿色成功提示色
    }
}

/// 绘制单个区域外框、标题文字，以及在激活状态下的内部虚线网格、格子目标点与四角缩放手柄
#[allow(clippy::too_many_arguments)]
fn draw_region(
    painter: &egui::Painter,
    reg: &Region,
    color: Color32,
    active: bool,
    idx: usize,
    cell_index: usize,
    scale: f64,
    img_to_screen: &impl Fn(f64, f64) -> Pos2,
) {
    let res = compute_region(reg); // 计算该区域的网格步进与所有格子落点坐标
    let p1 = img_to_screen(reg.rx1, reg.ry1); // 区域左上角屏幕坐标
    let p2 = img_to_screen(reg.rx2, reg.ry2); // 区域右下角屏幕坐标
    let s = scale.max(0.05) as f32; // 下限保护后的画布缩放系数，用于自适应视觉粗细
    let border_w = ((if active { 3.0 } else { 1.0 }) * s.max(0.35)).round().max(1.0); // 边框线宽（激活区更粗）
    let font_px = (12.0 * s.max(0.55)).max(9.0); // 标题字号（最小 9px）
    let dash_len = (3.0 * s.max(0.4)).max(2.0); // 内部网格虚线段长度
    let r_outer = (6.0 * s).max(3.0); // 当前焦点格子的红色外圈半径
    let r_inner = (3.0 * s).max(1.5); // 普通格子与焦点格子的实心圆点半径
    let handle = (4.0 * s).max(2.5); // 四角缩放方块手柄半边长
    let sel_w = (2.0 * s.max(0.5)).round().max(1.0); // 焦点格子外圈描边线宽

    // 绘制区域外边框矩形
    let box_rect = Rect::from_two_pos(p1, p2);
    painter.rect_stroke(box_rect, 0.0, Stroke::new(border_w, color), egui::StrokeKind::Middle);
    // 在区域左上角内侧绘制“序号.区域名”标签
    painter.text(
        Pos2::new(box_rect.left() + 4.0 * s.max(0.5), box_rect.top() + 4.0 * s.max(0.5)), // 内缩偏移位置
        egui::Align2::LEFT_TOP, // 左上角对齐
        format!("{}.{}", idx + 1, reg.name), // 1-based 序号与区域名称
        egui::FontId::proportional(font_px), // 自适应字号
        color, // 与外框一致的字体色
    );

    // 非激活区域仅显示外框和名称，保持画布整洁
    if !active {
        return;
    }

    // 绘制垂直内部网格虚线（列分隔线）
    for c in 1..res.cols {
        let xx = reg.rx1 + c as f64 * res.step_x; // 第 c 条竖线的原图 X 坐标
        let a = img_to_screen(xx, reg.ry1); // 上端点
        let b = img_to_screen(xx, reg.ry2); // 下端点
        painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, color), dash_len, dash_len));
    }
    // 绘制水平内部网格虚线（行分隔线）
    for row in 1..res.rows {
        let yy = reg.ry1 + row as f64 * res.step_y; // 第 row 条横线的原图 Y 坐标
        let a = img_to_screen(reg.rx1, yy); // 左端点
        let b = img_to_screen(reg.rx2, yy); // 右端点
        painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, color), dash_len, dash_len));
    }

    // 绘制所有格子的鼠标落点标记（当前焦点格用红色双环高亮，其余用黄色小圆点）
    let n = res.points.len().max(1); // 格子总数（下限 1 防取模零）
    let cur_pt = cell_index % n; // 当前焦点格子在列表中的安全下标
    for (i, pt) in res.points.iter().enumerate() {
        let c = img_to_screen(pt[0], pt[1]); // 落点屏幕坐标
        if i == cur_pt {
            // 焦点格：红色空心外圈 + 红色实心圆点
            painter.circle_stroke(c, r_outer, Stroke::new(sel_w, Color32::from_rgb(0xFF, 0x17, 0x44)));
            painter.circle_filled(c, r_inner, Color32::from_rgb(0xFF, 0x17, 0x44));
        } else {
            // 普通格：亮黄色实心小圆点
            painter.circle_filled(c, r_inner, Color32::from_rgb(0xFF, 0xEB, 0x3B));
        }
    }

    // 绘制激活区域四个角点的缩放手柄小方块
    for (hx, hy) in [
        (reg.rx1, reg.ry1), // 左上角
        (reg.rx2, reg.ry1), // 右上角
        (reg.rx1, reg.ry2), // 左下角
        (reg.rx2, reg.ry2), // 右下角
    ] {
        let c = img_to_screen(hx, hy); // 手柄中心屏幕坐标
        let hr = Rect::from_center_size(c, egui::vec2(handle * 2.0, handle * 2.0)); // 构造手柄方块
        painter.rect_filled(hr, 0.0, color); // 绿色填充
        painter.rect_stroke(hr, 0.0, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Middle); // 白色细描边
    }
}

/// 在线段 p0 -> p1 的终点 p1 处绘制实心三角形箭头头部
fn draw_arrow_head(painter: &egui::Painter, p0: Pos2, p1: Pos2, size: f32, color: Color32) {
    let ang = (p1.y - p0.y).atan2(p1.x - p0.x); // 计算线段方向弧度角
    let a1 = ang + std::f32::consts::PI * 0.82; // 箭头左翼张开角度
    let a2 = ang - std::f32::consts::PI * 0.82; // 箭头右翼张开角度
    let q1 = Pos2::new(p1.x + size * a1.cos(), p1.y + size * a1.sin()); // 箭头左翼顶点
    let q2 = Pos2::new(p1.x + size * a2.cos(), p1.y + size * a2.sin()); // 箭头右翼顶点
    // 填充并描边三角形箭头多边形
    painter.add(Shape::convex_polygon(
        vec![p1, q1, q2], // 三个顶点（尖端与两翼）
        color, // 填充颜色
        Stroke::new(1.0_f32, color), // 边框颜色
    ));
}

/// 绘制所有区域之间的跨区链接连线、双向箭头与中点方向标签
fn draw_link_arrows(
    painter: &egui::Painter,
    regions: &[Region],
    scale: f64,
    img_to_screen: &impl Fn(f64, f64) -> Pos2,
) {
    let n = regions.len(); // 区域总数
    if n < 2 {
        return; // 少于两个区域不可能存在跨区链接
    }
    // 使用无序点对 (min, max) 聚合同一对区域间的双向链接记录，避免重复叠画
    let mut edges: BTreeMap<(usize, usize), Vec<(usize, usize, &'static str)>> = BTreeMap::new();
    for (i, r) in regions.iter().enumerate() {
        // 遍历四个方向的链接字段
        for (opt, label) in [
            (r.link_right, "右"), // 右向链接
            (r.link_left, "左"), // 左向链接
            (r.link_down, "下"), // 下向链接
            (r.link_up, "上"), // 上向链接
        ] {
            if let Some(j) = opt {
                // 仅收集目标下标合法且非自环的链接
                if j < n && j != i {
                    let key = (i.min(j), i.max(j)); // 归一化无向边键值
                    edges.entry(key).or_default().push((i, j, label)); // 记录有向边与中文方向名
                }
            }
        }
    }
    if edges.is_empty() {
        return; // 没有任何链接边则无需绘制
    }
    let s = scale.max(0.05) as f32; // 安全缩放系数
    let width = (3.5 * s.max(0.4)).round().max(3.0); // 连线宽度
    let ah = (14.0 * s.max(0.4)).round().max(10.0); // 箭头头部尺寸
    let font_px = (12.0 * s.max(0.55)).max(10.0); // 中点方向标签字号

    // 遍历每对相连区域，绘制中心到中心的双头箭头线段和方向说明
    for items in edges.values() {
        let (i, j, _) = items[0]; // 取首条边确定端点区域索引
        let (ax, ay) = regions[i].center(); // 区域 i 几何中心
        let (bx, by) = regions[j].center(); // 区域 j 几何中心
        let p1 = img_to_screen(ax, ay); // 起点屏幕坐标
        let p2 = img_to_screen(bx, by); // 终点屏幕坐标
        painter.line_segment([p1, p2], Stroke::new(width, COLOR_ARROW)); // 绘制主连接线段
        draw_arrow_head(painter, p1, p2, ah, COLOR_ARROW); // 绘制指向 p2 的箭头
        draw_arrow_head(painter, p2, p1, ah, COLOR_ARROW); // 绘制指向 p1 的反向箭头

        // 汇总以区域 i 为基准视角的所有方向标签（去重）
        let mut labels: Vec<&'static str> = Vec::new();
        for &(fi, _tj, lab) in items {
            // 若该条目是从 j -> i 定义的，翻转方向为从 i 出发的等价方向
            let shown = if fi == i {
                lab // 方向与 i -> j 一致
            } else {
                match lab {
                    "左" => "右", // j 的左即 i 的右
                    "右" => "左", // j 的右即 i 的左
                    "上" => "下", // j 的上即 i 的下
                    "下" => "上", // j 的下即 i 的上
                    _ => lab, // 兜底原样返回
                }
            };
            if !labels.contains(&shown) {
                labels.push(shown); // 去重追加方向标签
            }
        }
        let tip = labels.join("/"); // 多方向用斜杠拼接（例如 “右/下”）
        if !tip.is_empty() {
            // 将标签置于线段中点略上方，避免压住连线本身
            let mid = Pos2::new((p1.x + p2.x) / 2.0, (p1.y + p2.y) / 2.0 - (10.0 * s).max(8.0));
            painter.text(
                mid, // 文本居中锚点
                egui::Align2::CENTER_CENTER, // 水平垂直居中对齐
                tip, // 方向标签文本
                egui::FontId::proportional(font_px), // 自适应字号
                COLOR_ARROW, // 与箭头一致的明黄色
            );
        }
    }
}
