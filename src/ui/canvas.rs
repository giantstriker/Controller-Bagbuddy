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
pub fn render(app: &mut BagbuddyApp, egui_context: &egui::Context, ui: &mut Ui) {
    let available_size = ui.available_size();
    let (canvas_rect, response) = ui.allocate_exact_size(available_size, Sense::click_and_drag());
    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, 0.0, Color32::from_rgb(0x1E, 0x1E, 0x1E));

    if app.image.is_some()
        && (app.texture.is_none() || app.loaded_texture_version != app.image_version)
    {
        if let Some(ref rgb_image) = app.image {
            let color_image = egui::ColorImage::from_rgb(
                [rgb_image.width() as usize, rgb_image.height() as usize],
                rgb_image.as_raw(),
            );
            let texture = egui_context.load_texture(
                format!("bagbuddy_screenshot_{}", app.image_version),
                color_image,
                egui::TextureOptions::LINEAR,
            );
            app.texture = Some(texture);
            app.loaded_texture_version = app.image_version;
        }
    }

    let canvas_width = canvas_rect.width().max(1.0) as f64;
    let canvas_height = canvas_rect.height().max(1.0) as f64;
    let (scale, offset_x, offset_y) = if let Some((image_width, image_height)) = app.img_size() {
        let image_width_f64 = image_width as f64;
        let image_height_f64 = image_height as f64;
        let fit_scale = (canvas_width / image_width_f64).min(canvas_height / image_height_f64);
        (
            fit_scale,
            (canvas_width - image_width_f64 * fit_scale) / 2.0,
            (canvas_height - image_height_f64 * fit_scale) / 2.0,
        )
    } else {
        (1.0, 0.0, 0.0)
    };
    app.canvas_scale = scale;
    app.canvas_offset_x = offset_x;
    app.canvas_offset_y = offset_y;

    let img_to_screen = |image_x: f64, image_y: f64| -> Pos2 {
        Pos2::new(
            canvas_rect.left() + (image_x * scale + offset_x) as f32,
            canvas_rect.top() + (image_y * scale + offset_y) as f32,
        )
    };
    let screen_to_img = |screen_pos: Pos2| -> (f64, f64) {
        if scale == 0.0 {
            return (0.0, 0.0);
        }
        (
            ((screen_pos.x - canvas_rect.left()) as f64 - offset_x) / scale,
            ((screen_pos.y - canvas_rect.top()) as f64 - offset_y) / scale,
        )
    };

    if let (Some(ref texture), Some((image_width, image_height))) = (&app.texture, app.img_size()) {
        let top_left = img_to_screen(0.0, 0.0);
        let bottom_right = img_to_screen(image_width as f64, image_height as f64);
        painter.image(
            texture.id(),
            Rect::from_min_max(top_left, bottom_right),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    handle_canvas_pointer(app, &response, &screen_to_img);

    {
        let current_region_index = app.engine.current_region_index();
        let current_cell_index = app.engine.current_cell_index();
        let regions = &app.cur_layout().regions;
        for (region_index, region) in regions.iter().enumerate() {
            let is_active = region_index == current_region_index;
            let color = if is_active {
                COLOR_ACTIVE
            } else {
                COLOR_INACTIVE
            };
            draw_region(
                &painter,
                region,
                color,
                is_active,
                region_index,
                current_cell_index,
                scale,
                &img_to_screen,
            );
        }

        draw_link_arrows(&painter, regions, scale, &img_to_screen);
    }

    if let Some(ref dialog) = app.feature_dialog {
        if app.image.is_some() {
            for (point_index, point) in dialog.points.iter().enumerate() {
                let point_pos = img_to_screen(point.x, point.y);
                painter.circle(
                    point_pos,
                    6.0,
                    Color32::from_rgb(0xFF, 0x8A, 0x80),
                    Stroke::new(2.0_f32, Color32::from_rgb(0xFF, 0x17, 0x44)),
                );
                painter.text(
                    Pos2::new(point_pos.x + 10.0, point_pos.y - 10.0),
                    egui::Align2::LEFT_CENTER,
                    (point_index + 1).to_string(),
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(0xB7, 0x1C, 0x1C),
                );
            }
        }
    }

    let language = app.engine.ui_lang();
    if app.capturing.is_none() {
        let mut context_action: Option<(u8, usize)> = None;
        response.context_menu(|ui| {
            let hit_region_index = ui
                .input(|input| input.pointer.interact_pos())
                .and_then(|pointer_pos| {
                    let (image_x, image_y) = screen_to_img(pointer_pos);
                    region_at(&app.cur_layout().regions, image_x, image_y)
                });
            let Some(region_index) = hit_region_index else {
                ui.close_menu();
                return;
            };
            if ui.button(tr(language, "menu_rename_region")).clicked() {
                context_action = Some((1, region_index));
                ui.close_menu();
            }
            if ui.button(tr(language, "menu_link_region")).clicked() {
                context_action = Some((2, region_index));
                ui.close_menu();
            }
            if ui.button(tr(language, "menu_clear_links")).clicked() {
                context_action = Some((3, region_index));
                ui.close_menu();
            }
            ui.separator();
            if ui.button(tr(language, "menu_del_region")).clicked() {
                context_action = Some((4, region_index));
                ui.close_menu();
            }
        });
        if let Some((kind, region_index)) = context_action {
            match kind {
                1 => app.open_rename_region_modal(region_index),
                2 => {
                    app.select_region(region_index);
                    app.open_link_dialog(region_index);
                }
                3 => {
                    app.select_region(region_index);
                    app.clear_links_at(region_index);
                }
                4 => {
                    app.select_region(region_index);
                    app.del_region_at(region_index);
                }
                _ => {}
            }
        }
    }
}

// Iterate in reverse draw order so topmost overlapping region wins hit-testing.
fn region_at(regions: &[Region], image_x: f64, image_y: f64) -> Option<usize> {
    for (region_index, region) in regions.iter().enumerate().rev() {
        if image_x >= region.rx1
            && image_x <= region.rx2
            && image_y >= region.ry1
            && image_y <= region.ry2
        {
            return Some(region_index);
        }
    }
    None
}

fn hit_handle(
    regions: &[Region],
    current_region_index: usize,
    image_x: f64,
    image_y: f64,
) -> (DragMode, Option<usize>) {
    let region = &regions[current_region_index.min(regions.len().saturating_sub(1))];
    let handles = [
        (DragMode::Nw, region.rx1, region.ry1),
        (DragMode::Ne, region.rx2, region.ry1),
        (DragMode::Sw, region.rx1, region.ry2),
        (DragMode::Se, region.rx2, region.ry2),
    ];
    for (mode, handle_x, handle_y) in handles {
        if (image_x - handle_x).abs() <= 8.0 && (image_y - handle_y).abs() <= 8.0 {
            return (mode, None);
        }
    }
    if let Some(hit_region_index) = region_at(regions, image_x, image_y) {
        return (DragMode::Move, Some(hit_region_index));
    }
    (DragMode::New, None)
}

fn handle_canvas_pointer(
    app: &mut BagbuddyApp,
    response: &egui::Response,
    screen_to_img: &impl Fn(Pos2) -> (f64, f64),
) {
    let picking_active = app
        .feature_dialog
        .as_ref()
        .map(|dialog| dialog.picking_enabled)
        .unwrap_or(false);
    if picking_active {
        if response.clicked() {
            if let Some(pointer_pos) = response.interact_pointer_pos() {
                let (image_x, image_y) = screen_to_img(pointer_pos);
                pick_feature_pixel(app, image_x, image_y);
            }
        }
        return;
    }

    if response.drag_started_by(egui::PointerButton::Primary)
        || response.clicked_by(egui::PointerButton::Primary)
    {
        if let Some(pointer_pos) = response.interact_pointer_pos() {
            let (image_x, image_y) = screen_to_img(pointer_pos);
            if let Some(hit_region_index) = region_at(&app.cur_layout().regions, image_x, image_y) {
                if hit_region_index != app.engine.current_region_index() {
                    app.select_region(hit_region_index);
                }
            }
            if response.drag_started_by(egui::PointerButton::Primary) && !app.region_is_locked() {
                let (mode, switch_to) = hit_handle(
                    &app.cur_layout().regions,
                    app.engine.current_region_index(),
                    image_x,
                    image_y,
                );
                if let Some(target_region_index) = switch_to {
                    if target_region_index != app.engine.current_region_index() {
                        app.select_region(target_region_index);
                    }
                }
                let original_rect = app.cur_region().rect();
                app.drag_mode = Some(mode);
                app.drag_start = (image_x, image_y);
                app.drag_original_rect = original_rect;
                if mode == DragMode::New {
                    let region = app.cur_region_mut();
                    region.rx1 = image_x;
                    region.rx2 = image_x;
                    region.ry1 = image_y;
                    region.ry2 = image_y;
                }
            }
        }
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        if let (Some(mode), Some(pointer_pos)) = (app.drag_mode, response.interact_pointer_pos()) {
            if !app.region_is_locked() {
                let (image_x, image_y) = screen_to_img(pointer_pos);
                let (start_x, start_y) = app.drag_start;
                let base_rect = app.drag_original_rect;
                let image_size = app.img_size();
                let region = app.cur_region_mut();
                match mode {
                    DragMode::New => {
                        region.rx1 = start_x.min(image_x);
                        region.rx2 = start_x.max(image_x);
                        region.ry1 = start_y.min(image_y);
                        region.ry2 = start_y.max(image_y);
                    }
                    DragMode::Move => {
                        let delta_x = image_x - start_x;
                        let delta_y = image_y - start_y;
                        region.set_rect(
                            base_rect.0 + delta_x,
                            base_rect.1 + delta_y,
                            base_rect.2 + delta_x,
                            base_rect.3 + delta_y,
                        );
                    }
                    DragMode::Nw => {
                        region.rx1 = image_x;
                        region.ry1 = image_y;
                    }
                    DragMode::Ne => {
                        region.rx2 = image_x;
                        region.ry1 = image_y;
                    }
                    DragMode::Sw => {
                        region.rx1 = image_x;
                        region.ry2 = image_y;
                    }
                    DragMode::Se => {
                        region.rx2 = image_x;
                        region.ry2 = image_y;
                    }
                }
                region.normalize_rect(image_size);
                app.refresh_overlay();
            }
        }
    }

    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(mode) = app.drag_mode.take() {
            let image_size = app.img_size();
            let previous_rect = app.drag_original_rect;
            let (width, height) = {
                let region = app.cur_region();
                (
                    (region.rx2 - region.rx1).abs(),
                    (region.ry2 - region.ry1).abs(),
                )
            };
            if mode == DragMode::New {
                if width < 8.0 || height < 8.0 {
                    app.cur_region_mut().set_rect(
                        previous_rect.0,
                        previous_rect.1,
                        previous_rect.2,
                        previous_rect.3,
                    );
                    let language = app.engine.ui_lang();
                    app.engine.set_status(tr(language, "box_too_small"));
                } else {
                    app.cur_region_mut().normalize_rect(image_size);
                    app.open_confirm_new_box_modal(width, height, previous_rect);
                }
            } else {
                let region = app.cur_region_mut();
                region.normalize_rect(image_size);
                if matches!(
                    mode,
                    DragMode::Nw | DragMode::Ne | DragMode::Sw | DragMode::Se
                ) {
                    region.auto_fill_cell_size();
                }
            }
            app.refresh_overlay();
        }
    }
}

fn pick_feature_pixel(app: &mut BagbuddyApp, image_x: f64, image_y: f64) {
    let Some(ref image) = app.image else {
        return;
    };
    let image_width = image.width();
    let image_height = image.height();
    if image_width == 0 || image_height == 0 {
        return;
    }
    let clamped_x = image_x.clamp(0.0, (image_width - 1) as f64);
    let clamped_y = image_y.clamp(0.0, (image_height - 1) as f64);
    let pixel = image.get_pixel(clamped_x.round() as u32, clamped_y.round() as u32);
    let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);

    let language = app.engine.ui_lang();
    if let Some(ref mut dialog) = app.feature_dialog {
        let tolerance = dialog
            .tolerance_input
            .trim()
            .parse::<i32>()
            .unwrap_or(15)
            .clamp(0, 255) as u8;
        dialog.points.push(FeaturePoint {
            x: (clamped_x * 100.0).round() / 100.0,
            y: (clamped_y * 100.0).round() / 100.0,
            r: red,
            g: green,
            b: blue,
            tol: tolerance,
        });
        let point_count = dialog.points.len();
        dialog.hint = tr_fmt(
            language,
            "fp_added",
            &[
                ("n", &point_count.to_string()),
                ("x", &format!("{clamped_x:.1}")),
                ("y", &format!("{clamped_y:.1}")),
                ("r", &red.to_string()),
                ("g", &green.to_string()),
                ("b", &blue.to_string()),
                ("tol", &tolerance.to_string()),
            ],
        );
        dialog.hint_color = Color32::from_rgb(0x2E, 0x7D, 0x32);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_region(
    painter: &egui::Painter,
    region: &Region,
    color: Color32,
    is_active: bool,
    region_index: usize,
    cell_index: usize,
    scale: f64,
    img_to_screen: &impl Fn(f64, f64) -> Pos2,
) {
    let top_left = img_to_screen(region.rx1, region.ry1);
    let bottom_right = img_to_screen(region.rx2, region.ry2);
    let scale_f32 = scale.max(0.05) as f32;
    let border_width = ((if is_active { 3.0 } else { 1.0 }) * scale_f32.max(0.35))
        .round()
        .max(1.0);
    let font_px = (12.0 * scale_f32.max(0.55)).max(9.0);

    let box_rect = Rect::from_two_pos(top_left, bottom_right);
    painter.rect_stroke(
        box_rect,
        0.0,
        Stroke::new(border_width, color),
        egui::StrokeKind::Middle,
    );
    painter.text(
        Pos2::new(
            box_rect.left() + 4.0 * scale_f32.max(0.5),
            box_rect.top() + 4.0 * scale_f32.max(0.5),
        ),
        egui::Align2::LEFT_TOP,
        format!("{}.{}", region_index + 1, region.name),
        egui::FontId::proportional(font_px),
        color,
    );

    if !is_active {
        return;
    }

    let grid_result = compute_region(region);
    let dash_len = (3.0 * scale_f32.max(0.4)).max(2.0);
    let outer_radius = (6.0 * scale_f32).max(3.0);
    let inner_radius = (3.0 * scale_f32).max(1.5);
    let handle_half_size = (4.0 * scale_f32).max(2.5);
    let selected_stroke_width = (2.0 * scale_f32.max(0.5)).round().max(1.0);

    for col in 1..grid_result.cols {
        let line_x = region.rx1 + col as f64 * grid_result.step_x;
        let line_start = img_to_screen(line_x, region.ry1);
        let line_end = img_to_screen(line_x, region.ry2);
        painter.add(Shape::dashed_line(
            &[line_start, line_end],
            Stroke::new(1.0_f32, color),
            dash_len,
            dash_len,
        ));
    }
    for row in 1..grid_result.rows {
        let line_y = region.ry1 + row as f64 * grid_result.step_y;
        let line_start = img_to_screen(region.rx1, line_y);
        let line_end = img_to_screen(region.rx2, line_y);
        painter.add(Shape::dashed_line(
            &[line_start, line_end],
            Stroke::new(1.0_f32, color),
            dash_len,
            dash_len,
        ));
    }

    let point_count = grid_result.points.len().max(1);
    let active_point_index = cell_index % point_count;
    for (point_index, point) in grid_result.points.iter().enumerate() {
        let center_pos = img_to_screen(point[0], point[1]);
        if point_index == active_point_index {
            painter.circle_stroke(
                center_pos,
                outer_radius,
                Stroke::new(selected_stroke_width, Color32::from_rgb(0xFF, 0x17, 0x44)),
            );
            painter.circle_filled(
                center_pos,
                inner_radius,
                Color32::from_rgb(0xFF, 0x17, 0x44),
            );
        } else {
            painter.circle_filled(
                center_pos,
                inner_radius,
                Color32::from_rgb(0xFF, 0xEB, 0x3B),
            );
        }
    }

    for (handle_x, handle_y) in [
        (region.rx1, region.ry1),
        (region.rx2, region.ry1),
        (region.rx1, region.ry2),
        (region.rx2, region.ry2),
    ] {
        let handle_center = img_to_screen(handle_x, handle_y);
        let handle_rect = Rect::from_center_size(
            handle_center,
            egui::vec2(handle_half_size * 2.0, handle_half_size * 2.0),
        );
        painter.rect_filled(handle_rect, 0.0, color);
        painter.rect_stroke(
            handle_rect,
            0.0,
            Stroke::new(1.0_f32, Color32::WHITE),
            egui::StrokeKind::Middle,
        );
    }
}

fn draw_arrow_head(painter: &egui::Painter, start: Pos2, tip: Pos2, size: f32, color: Color32) {
    let angle = (tip.y - start.y).atan2(tip.x - start.x);
    let wing_angle_a = angle + std::f32::consts::PI * 0.82;
    let wing_angle_b = angle - std::f32::consts::PI * 0.82;
    let wing_a = Pos2::new(
        tip.x + size * wing_angle_a.cos(),
        tip.y + size * wing_angle_a.sin(),
    );
    let wing_b = Pos2::new(
        tip.x + size * wing_angle_b.cos(),
        tip.y + size * wing_angle_b.sin(),
    );
    painter.add(Shape::convex_polygon(
        vec![tip, wing_a, wing_b],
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
    let region_count = regions.len();
    if region_count < 2 {
        return;
    }
    // Group directed links by unordered pair (min, max) so bidirectional links draw once.
    type EdgeList = Vec<(usize, usize, &'static str)>;
    let mut edges: BTreeMap<(usize, usize), EdgeList> = BTreeMap::new();
    for (source_index, region) in regions.iter().enumerate() {
        for (target_option, direction_label) in [
            (region.link_right, "右"),
            (region.link_left, "左"),
            (region.link_down, "下"),
            (region.link_up, "上"),
        ] {
            if let Some(target_index) = target_option {
                if target_index < region_count && target_index != source_index {
                    let key = (
                        source_index.min(target_index),
                        source_index.max(target_index),
                    );
                    edges
                        .entry(key)
                        .or_default()
                        .push((source_index, target_index, direction_label));
                }
            }
        }
    }
    if edges.is_empty() {
        return;
    }
    let scale_f32 = scale.max(0.05) as f32;
    let stroke_width = (3.5 * scale_f32.max(0.4)).round().max(3.0);
    let arrow_head_size = (14.0 * scale_f32.max(0.4)).round().max(10.0);
    let font_px = (12.0 * scale_f32.max(0.55)).max(10.0);

    for items in edges.values() {
        let (first_index, second_index, _) = items[0];
        let (first_x, first_y) = regions[first_index].center();
        let (second_x, second_y) = regions[second_index].center();
        let first_pos = img_to_screen(first_x, first_y);
        let second_pos = img_to_screen(second_x, second_y);
        painter.line_segment(
            [first_pos, second_pos],
            Stroke::new(stroke_width, COLOR_ARROW),
        );
        draw_arrow_head(painter, first_pos, second_pos, arrow_head_size, COLOR_ARROW);
        draw_arrow_head(painter, second_pos, first_pos, arrow_head_size, COLOR_ARROW);

        let mut labels: Vec<&'static str> = Vec::new();
        for &(from_index, _to_index, direction_label) in items {
            // Normalize reverse edge labels into `first_index`'s perspective before deduplicating.
            let normalized_label = if from_index == first_index {
                direction_label
            } else {
                match direction_label {
                    "左" => "右",
                    "右" => "左",
                    "上" => "下",
                    "下" => "上",
                    _ => direction_label,
                }
            };
            if !labels.contains(&normalized_label) {
                labels.push(normalized_label);
            }
        }
        let label_text = labels.join("/");
        if !label_text.is_empty() {
            let midpoint = Pos2::new(
                (first_pos.x + second_pos.x) / 2.0,
                (first_pos.y + second_pos.y) / 2.0 - (10.0 * scale_f32).max(8.0),
            );
            painter.text(
                midpoint,
                egui::Align2::CENTER_CENTER,
                label_text,
                egui::FontId::proportional(font_px),
                COLOR_ARROW,
            );
        }
    }
}
