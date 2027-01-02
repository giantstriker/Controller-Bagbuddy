//! 右侧主画布 UI 模块：负责背包截图显示、等比缩放映射、区域/网格/手柄绘制、跨区连线箭头、特征色点标记及鼠标编辑。

use crate::app::{BagbuddyApp, DragMode};
use crate::i18n::{tr, tr_fmt};
use crate::model::{compute_region, FeaturePoint, Region};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};
use std::collections::BTreeMap;

const COLOR_ACTIVE: Color32 = Color32::from_rgb(0x00, 0xE6, 0x76);
const COLOR_INACTIVE: Color32 = Color32::WHITE;
const COLOR_ARROW: Color32 = Color32::from_rgb(0xFF, 0xEA, 0x00);

/// 渲染主画布并处理鼠标拖拽、特征点取色与右键菜单交互。
pub fn render(app: &mut BagbuddyApp, ctx: &egui::Context, ui: &mut Ui) {
    let available = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(0x1E, 0x1E, 0x1E));

    if app.image.is_some()
        && (app.texture.is_none() || app.loaded_texture_version != app.image_version)
    {
        if let Some(ref rgb) = app.image {
            let color_img = egui::ColorImage::from_rgb(
                [rgb.width() as usize, rgb.height() as usize],
                rgb.as_raw(),
            );
            let tex = ctx.load_texture(
                format!("bagbuddy_screenshot_{}", app.image_version),
                color_img,
                egui::TextureOptions::LINEAR,
            );
            app.texture = Some(tex);
            app.loaded_texture_version = app.image_version;
        }
    }

    let cw = rect.width().max(1.0) as f64;
    let ch = rect.height().max(1.0) as f64;
    let (scale, ox, oy) = if let Some((iw, ih)) = app.img_size() {
        let iwf = iw as f64;
        let ihf = ih as f64;
        let s = (cw / iwf).min(ch / ihf);
        (s, (cw - iwf * s) / 2.0, (ch - ihf * s) / 2.0)
    } else {
        (1.0, 0.0, 0.0)
    };
    app.canvas_scale = scale;
    app.canvas_offset_x = ox;
    app.canvas_offset_y = oy;

    let img_to_screen = |ix: f64, iy: f64| -> Pos2 {
        Pos2::new(
            rect.left() + (ix * scale + ox) as f32,
            rect.top() + (iy * scale + oy) as f32,
        )
    };
    let screen_to_img = |pos: Pos2| -> (f64, f64) {
        if scale == 0.0 {
            return (0.0, 0.0);
        }
        (
            ((pos.x - rect.left()) as f64 - ox) / scale,
            ((pos.y - rect.top()) as f64 - oy) / scale,
        )
    };

    if let (Some(ref tex), Some((iw, ih))) = (&app.texture, app.img_size()) {
        let tl = img_to_screen(0.0, 0.0);
        let br = img_to_screen(iw as f64, ih as f64);
        painter.image(
            tex.id(),
            Rect::from_min_max(tl, br),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    handle_canvas_pointer(app, &response, &screen_to_img);

    {
        let cur_idx = app.engine.current_region_index();
        let cell_idx = app.engine.current_cell_index();
        let regions = &app.cur_layout().regions;
        for (i, reg) in regions.iter().enumerate() {
            let active = i == cur_idx;
            let color = if active { COLOR_ACTIVE } else { COLOR_INACTIVE };
            draw_region(
                &painter,
                reg,
                color,
                active,
                i,
                cell_idx,
                scale,
                &img_to_screen,
            );
        }

        draw_link_arrows(&painter, regions, scale, &img_to_screen);
    }

    if let Some(ref dlg) = app.feature_dlg {
        if app.image.is_some() {
            for (i, p) in dlg.points.iter().enumerate() {
                let c = img_to_screen(p.x, p.y);
                painter.circle(
                    c,
                    6.0,
                    Color32::from_rgb(0xFF, 0x8A, 0x80),
                    Stroke::new(2.0_f32, Color32::from_rgb(0xFF, 0x17, 0x44)),
                );
                painter.text(
                    Pos2::new(c.x + 10.0, c.y - 10.0),
                    egui::Align2::LEFT_CENTER,
                    (i + 1).to_string(),
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(0xB7, 0x1C, 0x1C),
                );
            }
        }
    }

    let lang = app.engine.ui_lang();
    if app.capturing.is_none() {
        let mut ctx_action: Option<(u8, usize)> = None;
        response.context_menu(|ui| {
            let hit = ui.input(|i| i.pointer.interact_pos()).and_then(|pos| {
                let (ix, iy) = screen_to_img(pos);
                region_at(&app.cur_layout().regions, ix, iy)
            });
            let Some(idx) = hit else {
                ui.close_menu();
                return;
            };
            if ui.button(tr(lang, "menu_rename_region")).clicked() {
                ctx_action = Some((1, idx));
                ui.close_menu();
            }
            if ui.button(tr(lang, "menu_link_region")).clicked() {
                ctx_action = Some((2, idx));
                ui.close_menu();
            }
            if ui.button(tr(lang, "menu_clear_links")).clicked() {
                ctx_action = Some((3, idx));
                ui.close_menu();
            }
            ui.separator();
            if ui.button(tr(lang, "menu_del_region")).clicked() {
                ctx_action = Some((4, idx));
                ui.close_menu();
            }
        });
        if let Some((kind, idx)) = ctx_action {
            match kind {
                1 => app.open_rename_region_modal(idx),
                2 => {
                    app.select_region(idx);
                    app.open_link_dialog(idx);
                }
                3 => {
                    app.select_region(idx);
                    app.clear_links_at(idx);
                }
                4 => {
                    app.select_region(idx);
                    app.del_region_at(idx);
                }
                _ => {}
            }
        }
    }
}

// Iterate in reverse draw order so topmost overlapping region wins hit-testing.
fn region_at(regions: &[Region], ix: f64, iy: f64) -> Option<usize> {
    for (i, r) in regions.iter().enumerate().rev() {
        if ix >= r.rx1 && ix <= r.rx2 && iy >= r.ry1 && iy <= r.ry2 {
            return Some(i);
        }
    }
    None
}

fn hit_handle(regions: &[Region], cur: usize, ix: f64, iy: f64) -> (DragMode, Option<usize>) {
    let r = &regions[cur.min(regions.len().saturating_sub(1))];
    let handles = [
        (DragMode::Nw, r.rx1, r.ry1),
        (DragMode::Ne, r.rx2, r.ry1),
        (DragMode::Sw, r.rx1, r.ry2),
        (DragMode::Se, r.rx2, r.ry2),
    ];
    for (mode, hx, hy) in handles {
        if (ix - hx).abs() <= 8.0 && (iy - hy).abs() <= 8.0 {
            return (mode, None);
        }
    }
    if let Some(hit) = region_at(regions, ix, iy) {
        return (DragMode::Move, Some(hit));
    }
    (DragMode::New, None)
}

fn handle_canvas_pointer(
    app: &mut BagbuddyApp,
    response: &egui::Response,
    screen_to_img: &impl Fn(Pos2) -> (f64, f64),
) {
    let picking_active = app.feature_dlg.as_ref().map(|d| d.pick_on).unwrap_or(false);
    if picking_active {
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let (ix, iy) = screen_to_img(pos);
                pick_feature_pixel(app, ix, iy);
            }
        }
        return;
    }

    if response.drag_started_by(egui::PointerButton::Primary)
        || response.clicked_by(egui::PointerButton::Primary)
    {
        if let Some(pos) = response.interact_pointer_pos() {
            let (ix, iy) = screen_to_img(pos);
            if let Some(hit) = region_at(&app.cur_layout().regions, ix, iy) {
                if hit != app.engine.current_region_index() {
                    app.select_region(hit);
                }
            }
            if response.drag_started_by(egui::PointerButton::Primary) && !app.region_is_locked() {
                let (mode, switch_to) = hit_handle(
                    &app.cur_layout().regions,
                    app.engine.current_region_index(),
                    ix,
                    iy,
                );
                if let Some(h) = switch_to {
                    if h != app.engine.current_region_index() {
                        app.select_region(h);
                    }
                }
                let orig = app.cur_region().rect();
                app.drag_mode = Some(mode);
                app.drag_start = (ix, iy);
                app.drag_orig_rect = orig;
                if mode == DragMode::New {
                    let r = app.cur_region_mut();
                    r.rx1 = ix;
                    r.rx2 = ix;
                    r.ry1 = iy;
                    r.ry2 = iy;
                }
            }
        }
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        if let (Some(mode), Some(pos)) = (app.drag_mode, response.interact_pointer_pos()) {
            if !app.region_is_locked() {
                let (ix, iy) = screen_to_img(pos);
                let (x0, y0) = app.drag_start;
                let b = app.drag_orig_rect;
                let img_size = app.img_size();
                let r = app.cur_region_mut();
                match mode {
                    DragMode::New => {
                        r.rx1 = x0.min(ix);
                        r.rx2 = x0.max(ix);
                        r.ry1 = y0.min(iy);
                        r.ry2 = y0.max(iy);
                    }
                    DragMode::Move => {
                        let dx = ix - x0;
                        let dy = iy - y0;
                        r.set_rect(b.0 + dx, b.1 + dy, b.2 + dx, b.3 + dy);
                    }
                    DragMode::Nw => {
                        r.rx1 = ix;
                        r.ry1 = iy;
                    }
                    DragMode::Ne => {
                        r.rx2 = ix;
                        r.ry1 = iy;
                    }
                    DragMode::Sw => {
                        r.rx1 = ix;
                        r.ry2 = iy;
                    }
                    DragMode::Se => {
                        r.rx2 = ix;
                        r.ry2 = iy;
                    }
                }
                r.normalize_rect(img_size);
                app.refresh_overlay();
            }
        }
    }

    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(mode) = app.drag_mode.take() {
            let img_size = app.img_size();
            let old = app.drag_orig_rect;
            let (w, h) = {
                let r = app.cur_region();
                ((r.rx2 - r.rx1).abs(), (r.ry2 - r.ry1).abs())
            };
            if mode == DragMode::New {
                if w < 8.0 || h < 8.0 {
                    app.cur_region_mut().set_rect(old.0, old.1, old.2, old.3);
                    let lang = app.engine.ui_lang();
                    app.engine.set_status(tr(lang, "box_too_small"));
                } else {
                    app.cur_region_mut().normalize_rect(img_size);
                    app.open_confirm_new_box_modal(w, h, old);
                }
            } else {
                let r = app.cur_region_mut();
                r.normalize_rect(img_size);
                if matches!(mode, DragMode::Nw | DragMode::Ne | DragMode::Sw | DragMode::Se) {
                    r.auto_fill_cell_size();
                }
            }
            app.refresh_overlay();
        }
    }
}

fn pick_feature_pixel(app: &mut BagbuddyApp, ix: f64, iy: f64) {
    let Some(ref img) = app.image else {
        return;
    };
    let iw = img.width();
    let ih = img.height();
    if iw == 0 || ih == 0 {
        return;
    }
    let x = ix.clamp(0.0, (iw - 1) as f64);
    let y = iy.clamp(0.0, (ih - 1) as f64);
    let px = img.get_pixel(x.round() as u32, y.round() as u32);
    let (r, g, b) = (px[0], px[1], px[2]);

    let lang = app.engine.ui_lang();
    if let Some(ref mut dlg) = app.feature_dlg {
        let tol = dlg
            .tol_buf
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        dlg.points.push(FeaturePoint {
            x: (x * 100.0).round() / 100.0,
            y: (y * 100.0).round() / 100.0,
            r,
            g,
            b,
            tol,
        });
        let n = dlg.points.len();
        dlg.hint = tr_fmt(
            lang,
            "fp_added",
            &[
                ("n", &n.to_string()),
                ("x", &format!("{x:.1}")),
                ("y", &format!("{y:.1}")),
                ("r", &r.to_string()),
                ("g", &g.to_string()),
                ("b", &b.to_string()),
                ("tol", &tol.to_string()),
            ],
        );
        dlg.hint_color = Color32::from_rgb(0x2E, 0x7D, 0x32);
    }
}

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
    let p1 = img_to_screen(reg.rx1, reg.ry1);
    let p2 = img_to_screen(reg.rx2, reg.ry2);
    let s = scale.max(0.05) as f32;
    let border_w = ((if active { 3.0 } else { 1.0 }) * s.max(0.35)).round().max(1.0);
    let font_px = (12.0 * s.max(0.55)).max(9.0);

    let box_rect = Rect::from_two_pos(p1, p2);
    painter.rect_stroke(box_rect, 0.0, Stroke::new(border_w, color), egui::StrokeKind::Middle);
    painter.text(
        Pos2::new(box_rect.left() + 4.0 * s.max(0.5), box_rect.top() + 4.0 * s.max(0.5)),
        egui::Align2::LEFT_TOP,
        format!("{}.{}", idx + 1, reg.name),
        egui::FontId::proportional(font_px),
        color,
    );

    if !active {
        return;
    }

    let res = compute_region(reg);
    let dash_len = (3.0 * s.max(0.4)).max(2.0);
    let r_outer = (6.0 * s).max(3.0);
    let r_inner = (3.0 * s).max(1.5);
    let handle = (4.0 * s).max(2.5);
    let sel_w = (2.0 * s.max(0.5)).round().max(1.0);

    for c in 1..res.cols {
        let xx = reg.rx1 + c as f64 * res.step_x;
        let a = img_to_screen(xx, reg.ry1);
        let b = img_to_screen(xx, reg.ry2);
        painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, color), dash_len, dash_len));
    }
    for row in 1..res.rows {
        let yy = reg.ry1 + row as f64 * res.step_y;
        let a = img_to_screen(reg.rx1, yy);
        let b = img_to_screen(reg.rx2, yy);
        painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, color), dash_len, dash_len));
    }

    let n = res.points.len().max(1);
    let cur_pt = cell_index % n;
    for (i, pt) in res.points.iter().enumerate() {
        let c = img_to_screen(pt[0], pt[1]);
        if i == cur_pt {
            painter.circle_stroke(c, r_outer, Stroke::new(sel_w, Color32::from_rgb(0xFF, 0x17, 0x44)));
            painter.circle_filled(c, r_inner, Color32::from_rgb(0xFF, 0x17, 0x44));
        } else {
            painter.circle_filled(c, r_inner, Color32::from_rgb(0xFF, 0xEB, 0x3B));
        }
    }

    for (hx, hy) in [
        (reg.rx1, reg.ry1),
        (reg.rx2, reg.ry1),
        (reg.rx1, reg.ry2),
        (reg.rx2, reg.ry2),
    ] {
        let c = img_to_screen(hx, hy);
        let hr = Rect::from_center_size(c, egui::vec2(handle * 2.0, handle * 2.0));
        painter.rect_filled(hr, 0.0, color);
        painter.rect_stroke(hr, 0.0, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Middle);
    }
}

fn draw_arrow_head(painter: &egui::Painter, p0: Pos2, p1: Pos2, size: f32, color: Color32) {
    let ang = (p1.y - p0.y).atan2(p1.x - p0.x);
    let a1 = ang + std::f32::consts::PI * 0.82;
    let a2 = ang - std::f32::consts::PI * 0.82;
    let q1 = Pos2::new(p1.x + size * a1.cos(), p1.y + size * a1.sin());
    let q2 = Pos2::new(p1.x + size * a2.cos(), p1.y + size * a2.sin());
    painter.add(Shape::convex_polygon(
        vec![p1, q1, q2],
        color,
        Stroke::new(1.0_f32, color),
    ));
}

fn draw_link_arrows(
    painter: &egui::Painter,
    regions: &[Region],
    scale: f64,
    img_to_screen: &impl Fn(f64, f64) -> Pos2,
) {
    let n = regions.len();
    if n < 2 {
        return;
    }
    // Group directed links by unordered pair (min, max) so bidirectional links draw once.
    type EdgeList = Vec<(usize, usize, &'static str)>;
    let mut edges: BTreeMap<(usize, usize), EdgeList> = BTreeMap::new();
    for (i, r) in regions.iter().enumerate() {
        for (opt, label) in [
            (r.link_right, "右"),
            (r.link_left, "左"),
            (r.link_down, "下"),
            (r.link_up, "上"),
        ] {
            if let Some(j) = opt {
                if j < n && j != i {
                    let key = (i.min(j), i.max(j));
                    edges.entry(key).or_default().push((i, j, label));
                }
            }
        }
    }
    if edges.is_empty() {
        return;
    }
    let s = scale.max(0.05) as f32;
    let width = (3.5 * s.max(0.4)).round().max(3.0);
    let ah = (14.0 * s.max(0.4)).round().max(10.0);
    let font_px = (12.0 * s.max(0.55)).max(10.0);

    for items in edges.values() {
        let (i, j, _) = items[0];
        let (ax, ay) = regions[i].center();
        let (bx, by) = regions[j].center();
        let p1 = img_to_screen(ax, ay);
        let p2 = img_to_screen(bx, by);
        painter.line_segment([p1, p2], Stroke::new(width, COLOR_ARROW));
        draw_arrow_head(painter, p1, p2, ah, COLOR_ARROW);
        draw_arrow_head(painter, p2, p1, ah, COLOR_ARROW);

        let mut labels: Vec<&'static str> = Vec::new();
        for &(fi, _tj, lab) in items {
            // Normalize reverse edge labels into region `i`'s perspective before deduplicating.
            let shown = if fi == i {
                lab
            } else {
                match lab {
                    "左" => "右",
                    "右" => "左",
                    "上" => "下",
                    "下" => "上",
                    _ => lab,
                }
            };
            if !labels.contains(&shown) {
                labels.push(shown);
            }
        }
        let tip = labels.join("/");
        if !tip.is_empty() {
            let mid = Pos2::new((p1.x + p2.x) / 2.0, (p1.y + p2.y) / 2.0 - (10.0 * s).max(8.0));
            painter.text(
                mid,
                egui::Align2::CENTER_CENTER,
                tip,
                egui::FontId::proportional(font_px),
                COLOR_ARROW,
            );
        }
    }
}
