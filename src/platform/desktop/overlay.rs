use crate::actions::AppAction;
use crate::canvas::{AnnotationItem, AnnotationKind, CanvasEngine, CanvasLayer, ColorSlot, Modifiers, Tool};
use crate::config::{AppConfig, OverlayShape, ShortcutSpec, SpotlightShape};
use crate::cursor_state::CursorToolsState;
use crate::geometry::{
    Point, Rect, Rgba, Size, StrokeStyle, arrowhead_vertices,
    normalized_fullscreen_zoom_rect, normalized_lens_contents_rect, pressure_width,
    quadratic_midpoints,
};
use eframe::egui;
use eframe::egui::epaint::{Mesh, PathShape, PathStroke, StrokeKind, Vertex};
use std::f64::consts::TAU;

#[derive(Debug, Clone)]
pub struct InlineTextDraft {
    pub origin: Point,
    pub text: String,
    pub editing_id: Option<u64>,
    pub needs_focus: bool,
}

#[derive(Default)]
pub struct OverlayViewState {
    pub control_bar_rect: Option<egui::Rect>,
    pub hud_rect: Option<egui::Rect>,
    pub inline_text: Option<InlineTextDraft>,
    pub toast: Option<(String, f64)>,
    pub control_bar_pos: Option<egui::Pos2>,
    pointer_drawing: bool,
}

#[inline]
pub fn rgba_to_color32(c: Rgba, alpha_mul: f64) -> egui::Color32 {
    let c = c.clamped();
    let a = (c.a * alpha_mul.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        (c.r * 255.0).round() as u8,
        (c.g * 255.0).round() as u8,
        (c.b * 255.0).round() as u8,
        a,
    )
}

#[inline]
fn to_local_pos2(global_pt: Point, origin: Point) -> egui::Pos2 {
    egui::pos2((global_pt.x - origin.x) as f32, (global_pt.y - origin.y) as f32)
}

#[inline]
fn to_global_point(local_pos: egui::Pos2, origin: Point) -> Point {
    Point::new(origin.x + f64::from(local_pos.x), origin.y + f64::from(local_pos.y))
}

#[inline]
fn sample_style(style: StrokeStyle, t: f64, opacity: f64) -> egui::Color32 {
    let c = match style {
        StrokeStyle::Solid(col) => col,
        StrokeStyle::Gradient(a, b) => a.lerp(b, t),
    };
    rgba_to_color32(c, opacity)
}

pub fn shape_polygon_points(
    center: Point,
    half_w: f64,
    half_h: f64,
    shape: OverlayShape,
    steps: usize,
) -> Vec<egui::Pos2> {
    let hw = half_w.max(1.0);
    let hh = half_h.max(1.0);
    match shape {
        OverlayShape::Rhombus => vec![
            egui::pos2(center.x as f32, (center.y - hh) as f32),
            egui::pos2((center.x + hw) as f32, center.y as f32),
            egui::pos2(center.x as f32, (center.y + hh) as f32),
            egui::pos2((center.x - hw) as f32, center.y as f32),
        ],
        OverlayShape::Circle => (0..steps.max(8))
            .map(|i| {
                let theta = (i as f64 / steps.max(8) as f64) * TAU;
                egui::pos2(
                    (center.x + hw * theta.cos()) as f32,
                    (center.y + hh * theta.sin()) as f32,
                )
            })
            .collect(),
        OverlayShape::Squircle => (0..steps.max(16))
            .map(|i| {
                let theta = (i as f64 / steps.max(16) as f64) * TAU;
                let (ct, st) = (theta.cos(), theta.sin());
                // Superellipse (|x|^4 + |y|^4 = 1) matches macOS squircle look.
                let r = (ct.powi(4) + st.powi(4)).powf(-0.25);
                egui::pos2(
                    (center.x + hw * r * ct) as f32,
                    (center.y + hh * r * st) as f32,
                )
            })
            .collect(),
    }
}

pub fn lens_polygon_points(
    center: Point,
    half_w: f64,
    half_h: f64,
    shape: SpotlightShape,
    steps: usize,
) -> Vec<egui::Pos2> {
    let hw = half_w.max(1.0);
    let hh = half_h.max(1.0);
    let n = steps.max(16);
    (0..n)
        .map(|i| {
            let theta = (i as f64 / n as f64) * TAU;
            let (ct, st) = (theta.cos(), theta.sin());
            let (rx, ry) = match shape {
                SpotlightShape::Circle => (ct, st),
                SpotlightShape::Squircle => {
                    let r = (ct.powi(4) + st.powi(4)).powf(-0.25);
                    (r * ct, r * st)
                }
                SpotlightShape::Rectangle => {
                    let scale = 1.0 / ct.abs().max(st.abs()).max(1e-6);
                    (ct * scale, st * scale)
                }
            };
            egui::pos2((center.x + hw * rx) as f32, (center.y + hh * ry) as f32)
        })
        .collect()
}

fn ray_to_rect_edge(ox: f64, oy: f64, dx: f64, dy: f64, bounds: Rect) -> (egui::Pos2, usize) {
    let mut best_t = f64::INFINITY;
    let mut edge = 0usize;

    if dx > 1e-9 {
        let t = (bounds.right() - ox) / dx;
        if t < best_t {
            best_t = t;
            edge = 0; // Right
        }
    } else if dx < -1e-9 {
        let t = (bounds.x - ox) / dx;
        if t < best_t {
            best_t = t;
            edge = 2; // Left
        }
    }

    if dy > 1e-9 {
        let t = (bounds.bottom() - oy) / dy;
        if t < best_t {
            best_t = t;
            edge = 1; // Bottom
        }
    } else if dy < -1e-9 {
        let t = (bounds.y - oy) / dy;
        if t < best_t {
            best_t = t;
            edge = 3; // Top
        }
    }

    let x = (ox + dx * best_t).clamp(bounds.x, bounds.right());
    let y = (oy + dy * best_t).clamp(bounds.y, bounds.bottom());
    (egui::pos2(x as f32, y as f32), edge)
}

#[inline]
fn rect_corner_after_edge(edge: usize, bounds: Rect) -> egui::Pos2 {
    match edge % 4 {
        0 => egui::pos2(bounds.right() as f32, bounds.bottom() as f32),
        1 => egui::pos2(bounds.x as f32, bounds.bottom() as f32),
        2 => egui::pos2(bounds.x as f32, bounds.y as f32),
        _ => egui::pos2(bounds.right() as f32, bounds.y as f32),
    }
}

pub fn spotlight_annulus_mesh(
    bounds: Rect,
    hole_center: Point,
    half_w: f64,
    half_h: f64,
    shape: SpotlightShape,
    fill: egui::Color32,
) -> Mesh {
    let mut mesh = Mesh::default();
    if bounds.width <= 2.0 || bounds.height <= 2.0 {
        return mesh;
    }

    const STEPS: usize = 64;
    let ray_ox = hole_center.x.clamp(bounds.x + 1.0, bounds.right() - 1.0);
    let ray_oy = hole_center.y.clamp(bounds.y + 1.0, bounds.bottom() - 1.0);
    let hole_raw = lens_polygon_points(hole_center, half_w, half_h, shape, STEPS);

    let mut inner_idx = Vec::with_capacity(STEPS);
    let mut outer_idx = Vec::with_capacity(STEPS);
    let mut outer_edges = Vec::with_capacity(STEPS);

    for (i, hp) in hole_raw.iter().enumerate() {
        let theta = (i as f64 / STEPS as f64) * TAU;
        let clamped_hp = egui::pos2(
            hp.x.clamp(bounds.x as f32, bounds.right() as f32),
            hp.y.clamp(bounds.y as f32, bounds.bottom() as f32),
        );
        let ii = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos: clamped_hp,
            uv: egui::Pos2::ZERO,
            color: fill,
        });
        inner_idx.push(ii);

        let (op, edge) = ray_to_rect_edge(ray_ox, ray_oy, theta.cos(), theta.sin(), bounds);
        let oi = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos: op,
            uv: egui::Pos2::ZERO,
            color: fill,
        });
        outer_idx.push(oi);
        outer_edges.push(edge);
    }

    for i in 0..STEPS {
        let next = (i + 1) % STEPS;
        let p0 = inner_idx[i];
        let p1 = inner_idx[next];
        let mut q_cur = outer_idx[i];
        let q1 = outer_idx[next];

        let mut cur_edge = outer_edges[i];
        let target_edge = outer_edges[next];
        let mut guard = 0;
        while cur_edge != target_edge && guard < 4 {
            let corner_pos = rect_corner_after_edge(cur_edge, bounds);
            let ci = mesh.vertices.len() as u32;
            mesh.vertices.push(Vertex {
                pos: corner_pos,
                uv: egui::Pos2::ZERO,
                color: fill,
            });
            mesh.indices.extend_from_slice(&[p0, q_cur, ci]);
            q_cur = ci;
            cur_edge = (cur_edge + 1) % 4;
            guard += 1;
        }

        mesh.indices.extend_from_slice(&[p0, q_cur, q1]);
        mesh.indices.extend_from_slice(&[p0, q1, p1]);
    }

    mesh
}

pub fn build_zoom_lens_mesh(
    center: Point,
    half_w: f64,
    half_h: f64,
    shape: SpotlightShape,
    uv_rect: Rect,
    tex_id: egui::TextureId,
) -> Mesh {
    let mut mesh = Mesh::with_texture(tex_id);
    let perimeter = lens_polygon_points(center, half_w, half_h, shape, 64);
    if perimeter.len() < 3 {
        return mesh;
    }

    let uv_cx = (uv_rect.x + uv_rect.width * 0.5) as f32;
    let uv_cy = (uv_rect.y + uv_rect.height * 0.5) as f32;
    mesh.vertices.push(Vertex {
        pos: egui::pos2(center.x as f32, center.y as f32),
        uv: egui::pos2(uv_cx, uv_cy),
        color: egui::Color32::WHITE,
    });

    let inv_w = 1.0 / (2.0 * half_w.max(1.0));
    let inv_h = 1.0 / (2.0 * half_h.max(1.0));
    let left = center.x - half_w;
    let top = center.y - half_h;

    for pt in &perimeter {
        let nx = ((f64::from(pt.x) - left) * inv_w).clamp(0.0, 1.0);
        let ny = ((f64::from(pt.y) - top) * inv_h).clamp(0.0, 1.0);
        let u = (uv_rect.x + nx * uv_rect.width) as f32;
        let v = (uv_rect.y + ny * uv_rect.height) as f32;
        mesh.vertices.push(Vertex {
            pos: *pt,
            uv: egui::pos2(u, v),
            color: egui::Color32::WHITE,
        });
    }

    let n = perimeter.len() as u32;
    for i in 0..n {
        let a = 1 + i;
        let b = 1 + ((i + 1) % n);
        mesh.indices.extend_from_slice(&[0, a, b]);
    }
    mesh
}

pub struct OverlayContext<'a> {
    pub display_frame: Rect,
    pub now: f64,
    pub annotating: bool,
    pub controls_visible: bool,
    pub hud_visible: bool,
    pub pass_through: bool,
    pub config: &'a AppConfig,
    pub canvas: &'a mut CanvasEngine,
    pub cursor_state: &'a CursorToolsState,
    pub zoom_texture: Option<egui::TextureId>,
    pub state: &'a mut OverlayViewState,
}

pub fn render_overlay_ui(
    ui: &mut egui::Ui,
    ctx_data: OverlayContext<'_>,
) -> Vec<AppAction> {
    let mut actions = Vec::new();
    let ctx = ui.ctx().clone();
    let origin = Point::new(ctx_data.display_frame.x, ctx_data.display_frame.y);
    let viewport_rect = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(
            ctx_data.display_frame.width as f32,
            ctx_data.display_frame.height as f32,
        ),
    );
    let local_bounds = Rect::new(
        0.0,
        0.0,
        ctx_data.display_frame.width,
        ctx_data.display_frame.height,
    );

    let painter = ui.painter_at(viewport_rect);

    // 1. Live Screen Zoom
    if ctx_data.cursor_state.zoom_active
        && let Some(tex_id) = ctx_data.zoom_texture
    {
        let cursor_local = Point::new(
            ctx_data.cursor_state.cursor_global.x - origin.x,
            ctx_data.cursor_state.cursor_global.y - origin.y,
        );
        if ctx_data.cursor_state.zoom_full_screen {
            let crop = normalized_fullscreen_zoom_rect(
                cursor_local,
                ctx_data.display_frame.size(),
                ctx_data.cursor_state.zoom_level,
            );
            let uv = egui::Rect::from_min_max(
                egui::pos2(crop.x as f32, crop.y as f32),
                egui::pos2(crop.right() as f32, crop.bottom() as f32),
            );
            painter.image(tex_id, viewport_rect, uv, egui::Color32::WHITE);
        } else {
            let lens_d = ctx_data.cursor_state.lens_size;
            let half = lens_d * 0.5;
            let uv_rect = normalized_lens_contents_rect(
                cursor_local,
                ctx_data.display_frame.size(),
                Size::new(lens_d, lens_d),
                ctx_data.cursor_state.zoom_level,
            );
            let mesh = build_zoom_lens_mesh(
                cursor_local,
                half,
                half,
                ctx_data.config.zoom.lens_shape,
                uv_rect,
                tex_id,
            );
            painter.add(mesh);

            let bw = ctx_data.config.zoom.border_width as f32;
            if bw > 0.0 {
                let ring = lens_polygon_points(
                    cursor_local,
                    half,
                    half,
                    ctx_data.config.zoom.lens_shape,
                    64,
                );
                painter.add(PathShape::closed_line(
                    ring,
                    PathStroke::new(bw, rgba_to_color32(ctx_data.config.zoom.border_color, 1.0)),
                ));
            }
        }
    }

    // 2. Whiteboard background + 3. Annotations
    if ctx_data.annotating {
        if ctx_data.canvas.active_layer() == CanvasLayer::Whiteboard {
            let wb = rgba_to_color32(
                ctx_data.config.whiteboard.background_color,
                ctx_data.config.whiteboard.opacity,
            );
            painter.rect_filled(viewport_rect, 0.0, wb);
        }

        for item in ctx_data
            .canvas
            .active_items()
            .iter()
            .chain(ctx_data.canvas.preview_item())
        {
            paint_annotation_item(&painter, item, origin);
        }

        if let Some(sel_id) = ctx_data.canvas.selected_id()
            && let Some(item) = ctx_data
                .canvas
                .active_items()
                .iter()
                .find(|it| it.id == sel_id)
        {
            let br = item.bounding_rect().inset(-6.0, -6.0);
            let er = egui::Rect::from_min_size(
                to_local_pos2(Point::new(br.x, br.y), origin),
                egui::vec2(br.width as f32, br.height as f32),
            );
            painter.rect_stroke(
                er,
                4,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 122, 255)),
                StrokeKind::Middle,
            );
        }
    }

    // 4. Spotlight
    if ctx_data.cursor_state.spotlight_active && ctx_data.cursor_state.spotlight_opacity > 0.01 {
        let cursor_local = Point::new(
            ctx_data.cursor_state.cursor_global.x - origin.x,
            ctx_data.cursor_state.cursor_global.y - origin.y,
        );
        let half_h = ctx_data.cursor_state.spotlight_size * 0.5;
        let half_w = half_h * ctx_data.config.spotlight.aspect_ratio;
        let dim = rgba_to_color32(
            ctx_data.config.spotlight.dim_color,
            ctx_data.config.spotlight.dim_opacity * ctx_data.cursor_state.spotlight_opacity,
        );
        let mesh = spotlight_annulus_mesh(
            local_bounds,
            cursor_local,
            half_w,
            half_h,
            ctx_data.config.spotlight.shape,
            dim,
        );
        painter.add(mesh);

        if let Some(border_col) = ctx_data.config.spotlight.border_color
            && ctx_data.config.spotlight.border_width > 0.0
        {
            let ring = lens_polygon_points(
                cursor_local,
                half_w,
                half_h,
                ctx_data.config.spotlight.shape,
                64,
            );
            painter.add(PathShape::closed_line(
                ring,
                PathStroke::new(
                    ctx_data.config.spotlight.border_width as f32,
                    rgba_to_color32(border_col, ctx_data.cursor_state.spotlight_opacity),
                ),
            ));
        }
    }

    // 5. Cursor Highlight & Ripples
    let cursor_local = Point::new(
        ctx_data.cursor_state.cursor_global.x - origin.x,
        ctx_data.cursor_state.cursor_global.y - origin.y,
    );
    if ctx_data.cursor_state.highlight_active && ctx_data.cursor_state.highlight_opacity > 0.01 {
        let r = ctx_data.cursor_state.highlight_size * 0.5;
        let pts = shape_polygon_points(
            cursor_local,
            r,
            r,
            ctx_data.config.cursor_highlight.shape,
            48,
        );
        let fill = rgba_to_color32(
            ctx_data.config.cursor_highlight.fill_color,
            ctx_data.cursor_state.highlight_opacity,
        );
        let border = rgba_to_color32(
            ctx_data.config.cursor_highlight.border_color,
            ctx_data.cursor_state.highlight_opacity,
        );
        painter.add(PathShape::convex_polygon(
            pts,
            fill,
            PathStroke::new(
                ctx_data.config.cursor_highlight.border_width as f32,
                border,
            ),
        ));
    }

    for ripple in &ctx_data.cursor_state.ripples {
        let base_col = match ripple.button {
            crate::cursor_state::MouseButton::Left => {
                ctx_data.config.cursor_highlight.left_click_color
            }
            crate::cursor_state::MouseButton::Right => {
                ctx_data.config.cursor_highlight.right_click_color
            }
        };
        let radius =
            (ctx_data.cursor_state.highlight_size * 0.35) + ripple.progress * 38.0;
        let r_local = Point::new(ripple.origin.x - origin.x, ripple.origin.y - origin.y);
        painter.circle_stroke(
            egui::pos2(r_local.x as f32, r_local.y as f32),
            radius as f32,
            egui::Stroke::new(2.5, rgba_to_color32(base_col, ripple.opacity)),
        );
    }

    // 6. Zoom HUD badge
    if ctx_data.cursor_state.is_zoom_hud_visible(ctx_data.now) {
        let mode = if ctx_data.cursor_state.zoom_full_screen {
            "Full Screen"
        } else {
            "Lens"
        };
        let label = format!("{:.2}x  {mode}", ctx_data.cursor_state.zoom_level);
        paint_pill(
            &painter,
            egui::pos2(
                (local_bounds.width * 0.5) as f32,
                (local_bounds.height - 92.0).max(40.0) as f32,
            ),
            &label,
        );
    }

    // 7. Toast pill
    if let Some((ref msg, expires_at)) = ctx_data.state.toast {
        if ctx_data.now < expires_at {
            paint_pill(
                &painter,
                egui::pos2((local_bounds.width * 0.5) as f32, 36.0),
                msg,
            );
        } else {
            ctx_data.state.toast = None;
        }
    }

    // 8. Control Bar
    ctx_data.state.control_bar_rect = None;
    if ctx_data.annotating && ctx_data.controls_visible && !ctx_data.pass_through {
        let default_pos = ctx_data.state.control_bar_pos.unwrap_or_else(|| {
            if let Some((ox, oy)) = ctx_data.config.annotate.control_bar_origin {
                egui::pos2(ox as f32, oy as f32)
            } else {
                egui::pos2(
                    ((local_bounds.width - 760.0) * 0.5).max(16.0) as f32,
                    (local_bounds.height - 76.0).max(20.0) as f32,
                )
            }
        });
        let area_resp = egui::Area::new(egui::Id::unique("cuemark_control_bar"))
            .default_pos(default_pos)
            .movable(true)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(24, 26, 32, 232))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 40),
                    ))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        render_control_bar_contents(
                            ui,
                            ctx_data.config,
                            ctx_data.canvas,
                            ctx_data.hud_visible,
                            &mut actions,
                        );
                    });
            });
        ctx_data.state.control_bar_rect = Some(area_resp.response.rect);
        ctx_data.state.control_bar_pos = Some(area_resp.response.rect.min);
    }

    // 9. Shortcuts HUD
    ctx_data.state.hud_rect = None;
    if ctx_data.hud_visible {
        let hud_resp = egui::Area::new(egui::Id::unique("cuemark_shortcuts_hud"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .order(egui::Order::Tooltip)
            .show(&ctx, |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(20, 22, 28, 242))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 48),
                    ))
                    .corner_radius(14)
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        render_shortcuts_hud(ui, ctx_data.config, &mut actions);
                    });
            });
        ctx_data.state.hud_rect = Some(hud_resp.response.rect);
    }

    // 10. Inline Text Editor
    let mut inline_rect = None;
    if ctx_data.annotating
        && !ctx_data.pass_through
        && let Some(mut draft) = ctx_data.state.inline_text.take()
    {
        let pos = to_local_pos2(draft.origin, origin);
        let mut commit = false;
        let mut cancel = false;

        let resp = egui::Area::new(egui::Id::unique("cuemark_inline_text"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                let edit = egui::TextEdit::multiline(&mut draft.text)
                    .desired_rows(2)
                    .desired_width(280.0)
                    .font(egui::FontId::proportional(
                        ctx_data.canvas.font_size().clamp(12.0, 48.0) as f32,
                    ))
                    .text_color(sample_style(ctx_data.canvas.active_style(), 0.0, 1.0));
                let out = ui.add(edit);
                if draft.needs_focus {
                    out.request_focus();
                    draft.needs_focus = false;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                } else if ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                    // TextEdit::multiline inserts a trailing newline on Enter; strip that last newline.
                    if draft.text.ends_with('\n') {
                        draft.text.pop();
                    }
                    commit = true;
                }
            });
        inline_rect = Some(resp.response.rect);

        if commit {
            let trimmed = draft.text.trim();
            if !trimmed.is_empty() {
                let sz = Size::new(
                    (trimmed.lines().map(|l| l.chars().count()).max().unwrap_or(4) as f64
                        * ctx_data.canvas.font_size()
                        * 0.62)
                        .max(80.0),
                    (trimmed.lines().count().max(1) as f64) * ctx_data.canvas.font_size() * 1.3,
                );
                if let Some(id) = draft.editing_id {
                    ctx_data.canvas.update_text(id, draft.text, sz);
                } else {
                    ctx_data.canvas.add_text(
                        draft.origin,
                        draft.text,
                        sz,
                        Modifiers::default(),
                        ctx_data.now,
                    );
                }
            }
        } else if !cancel {
            ctx_data.state.inline_text = Some(draft);
        }
    }

    // 11. Keyboard & Pointer Input Handling when annotating
    if ctx_data.annotating && !ctx_data.pass_through {
        let text_editing = ctx_data.state.inline_text.is_some();
        if !text_editing {
            handle_overlay_shortcuts(&ctx, ctx_data.config, &mut actions);
        }

        let blocked = [
            ctx_data.state.control_bar_rect,
            ctx_data.state.hud_rect,
            inline_rect,
        ];
        handle_canvas_pointer(
            &ctx,
            origin,
            ctx_data.now,
            ctx_data.canvas,
            ctx_data.state,
            &blocked,
        );
    }

    actions
}

fn paint_pill(painter: &egui::Painter, center: egui::Pos2, label: &str) {
    let font = egui::FontId::proportional(13.0);
    let galley = painter.layout_no_wrap(label.to_string(), font, egui::Color32::WHITE);
    let pad = egui::vec2(14.0, 7.0);
    let rect = egui::Rect::from_center_size(center, galley.size() + pad * 2.0);
    painter.rect_filled(
        rect,
        12,
        egui::Color32::from_rgba_unmultiplied(20, 22, 28, 232),
    );
    painter.rect_stroke(
        rect,
        12,
        egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 46),
        ),
        StrokeKind::Middle,
    );
    painter.galley(rect.min + pad, galley, egui::Color32::WHITE);
}

fn paint_annotation_item(painter: &egui::Painter, item: &AnnotationItem, origin: Point) {
    let opacity = item.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let width = item.line_width as f32;
    match &item.kind {
        AnnotationKind::Freehand { points } => {
            if points.is_empty() {
                return;
            }
            if points.len() == 1 {
                let p = points[0];
                let r = (pressure_width(item.line_width, p.pressure) * 0.5) as f32;
                painter.circle_filled(
                    to_local_pos2(p.to_point(), origin),
                    r,
                    sample_style(item.style, 0.0, opacity),
                );
                return;
            }
            let total = (points.len() - 1) as f64;
            for i in 0..points.len() - 1 {
                let a = points[i];
                let b = points[i + 1];
                let w = ((pressure_width(item.line_width, a.pressure)
                    + pressure_width(item.line_width, b.pressure))
                    * 0.5) as f32;
                let c = sample_style(item.style, (i as f64 + 0.5) / total, opacity);
                painter.line_segment(
                    [
                        to_local_pos2(a.to_point(), origin),
                        to_local_pos2(b.to_point(), origin),
                    ],
                    egui::Stroke::new(w, c),
                );
            }
        }
        AnnotationKind::Highlighter { points } => {
            paint_smooth_polyline(painter, points, width, item.style, opacity, origin);
        }
        AnnotationKind::Arrow { start, end } => {
            let c = sample_style(item.style, 0.5, opacity);
            let stroke = egui::Stroke::new(width, c);
            let s = to_local_pos2(*start, origin);
            let e = to_local_pos2(*end, origin);
            painter.line_segment([s, e], stroke);
            let (lw, rw) = arrowhead_vertices(*start, *end, item.line_width);
            painter.line_segment([to_local_pos2(lw, origin), e], stroke);
            painter.line_segment([to_local_pos2(rw, origin), e], stroke);
        }
        AnnotationKind::Rectangle { rect, filled } => {
            let r = rect.normalized();
            let er = egui::Rect::from_min_size(
                to_local_pos2(Point::new(r.x, r.y), origin),
                egui::vec2(r.width as f32, r.height as f32),
            );
            let col = sample_style(item.style, 0.5, opacity);
            if *filled {
                painter.rect_filled(er, 0, col);
            } else {
                painter.rect_stroke(er, 0, egui::Stroke::new(width, col), StrokeKind::Middle);
            }
        }
        AnnotationKind::Circle { rect, filled } => {
            let r = rect.normalized();
            let center = r.center();
            let rx = (r.width * 0.5).max(1.0);
            let ry = (r.height * 0.5).max(1.0);
            let pts: Vec<egui::Pos2> = (0..64)
                .map(|i| {
                    let th = (i as f64 / 64.0) * TAU;
                    to_local_pos2(
                        Point::new(center.x + rx * th.cos(), center.y + ry * th.sin()),
                        origin,
                    )
                })
                .collect();
            let col = sample_style(item.style, 0.5, opacity);
            if *filled {
                painter.add(PathShape::convex_polygon(pts, col, PathStroke::NONE));
            } else {
                painter.add(PathShape::closed_line(pts, PathStroke::new(width, col)));
            }
        }
        AnnotationKind::Text {
            origin: text_org,
            text,
            font_family,
            font_size,
            ..
        } => {
            let family = if font_family.to_ascii_lowercase().contains("mono") {
                egui::FontFamily::Monospace
            } else {
                egui::FontFamily::Proportional
            };
            painter.text(
                to_local_pos2(*text_org, origin),
                egui::Align2::LEFT_TOP,
                text,
                egui::FontId::new(*font_size as f32, family),
                sample_style(item.style, 0.0, opacity),
            );
        }
    }
}

fn paint_smooth_polyline(
    painter: &egui::Painter,
    points: &[Point],
    width: f32,
    style: StrokeStyle,
    opacity: f64,
    origin: Point,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        painter.circle_filled(
            to_local_pos2(points[0], origin),
            width * 0.5,
            sample_style(style, 0.0, opacity),
        );
        return;
    }
    if points.len() == 2 {
        painter.line_segment(
            [
                to_local_pos2(points[0], origin),
                to_local_pos2(points[1], origin),
            ],
            egui::Stroke::new(width, sample_style(style, 0.5, opacity)),
        );
        return;
    }
    let mids = quadratic_midpoints(points);
    let mut poly = Vec::with_capacity(mids.len() * 4 + 1);
    poly.push(points[0]);
    let mut cur = points[0];
    for (ctrl, end) in mids {
        for s in 1..=4 {
            let t = s as f64 / 4.0;
            let u = 1.0 - t;
            poly.push(Point::new(
                u * u * cur.x + 2.0 * u * t * ctrl.x + t * t * end.x,
                u * u * cur.y + 2.0 * u * t * ctrl.y + t * t * end.y,
            ));
        }
        cur = end;
    }
    let total = (poly.len().saturating_sub(1)).max(1) as f64;
    for i in 0..poly.len().saturating_sub(1) {
        painter.line_segment(
            [
                to_local_pos2(poly[i], origin),
                to_local_pos2(poly[i + 1], origin),
            ],
            egui::Stroke::new(
                width,
                sample_style(style, (i as f64 + 0.5) / total, opacity),
            ),
        );
    }
}

fn render_control_bar_contents(
    ui: &mut egui::Ui,
    cfg: &AppConfig,
    canvas: &CanvasEngine,
    hud_visible: bool,
    actions: &mut Vec<AppAction>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let tools = [
            (Tool::Freehand, "Pen"),
            (Tool::Highlighter, "Hi"),
            (Tool::Arrow, "Arr"),
            (Tool::Rectangle, "Rect"),
            (Tool::Circle, "Oval"),
            (Tool::Text, "Text"),
            (Tool::Eraser, "Erase"),
        ];
        for (tool, label) in tools {
            let active = canvas.active_tool() == tool;
            if ui.selectable_label(active, label).clicked() {
                actions.push(AppAction::SelectTool(tool));
            }
        }

        ui.separator();

        for (idx, &col) in cfg.annotate.favorite_colors.iter().enumerate() {
            let selected = canvas.active_color_slot() == ColorSlot::Favorite(idx);
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
            let fill = rgba_to_color32(col, 1.0);
            ui.painter().circle_filled(rect.center(), 7.5, fill);
            if selected {
                ui.painter()
                    .circle_stroke(rect.center(), 9.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
            if resp.clicked() {
                actions.push(AppAction::SelectFavoriteColor(idx));
            }
        }

        let grad_sel = canvas.active_color_slot() == ColorSlot::Gradient;
        if ui.selectable_label(grad_sel, "Grad").clicked() {
            actions.push(AppAction::SelectGradientColor);
        }

        ui.separator();

        if ui.button("-").clicked() {
            actions.push(AppAction::StepLineWidth(-1.0));
        }
        ui.label(format!("{:.0}pt", canvas.line_width()));
        if ui.button("+").clicked() {
            actions.push(AppAction::StepLineWidth(1.0));
        }

        ui.separator();

        if ui.selectable_label(canvas.auto_erase(), "Auto").clicked() {
            actions.push(AppAction::ToggleAutoErase);
        }
        if ui
            .selectable_label(canvas.active_layer() == CanvasLayer::Whiteboard, "Board")
            .clicked()
        {
            actions.push(AppAction::ToggleWhiteboard);
        }
        if ui
            .add_enabled(canvas.can_undo(), egui::Button::new("Undo"))
            .clicked()
        {
            actions.push(AppAction::Undo);
        }
        if ui
            .add_enabled(canvas.can_redo(), egui::Button::new("Redo"))
            .clicked()
        {
            actions.push(AppAction::Redo);
        }
        if ui.button("Clear").clicked() {
            actions.push(AppAction::ClearCanvas);
        }
        if ui.button("Save").clicked() {
            actions.push(AppAction::SaveScreenshot);
        }
        if ui.selectable_label(hud_visible, "?").clicked() {
            actions.push(AppAction::ToggleShortcutsHud);
        }
        if ui.button("Prefs").clicked() {
            actions.push(AppAction::OpenSettings);
        }
        if ui.button("X").clicked() {
            actions.push(AppAction::ExitAnnotate);
        }
    });
}

fn render_shortcuts_hud(
    ui: &mut egui::Ui,
    cfg: &AppConfig,
    actions: &mut Vec<AppAction>,
) {
    let sc = &cfg.shortcuts;
    ui.horizontal(|ui| {
        ui.heading("CueMark Shortcuts");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Close (Esc)").clicked() {
                actions.push(AppAction::ToggleShortcutsHud);
            }
        });
    });
    ui.separator();
    egui::Grid::new("shortcuts_hud_grid")
        .num_columns(2)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            let rows = [
                ("Toggle Annotate", sc.annotate.desktop_display_label()),
                (
                    "Annotate (No Controls)",
                    sc.annotate_no_controls.desktop_display_label(),
                ),
                (
                    "Cursor Highlight / Spotlight / Zoom",
                    format!(
                        "{} / {} / {}",
                        sc.cursor_highlight.desktop_display_label(),
                        sc.spotlight.desktop_display_label(),
                        sc.zoom.desktop_display_label()
                    ),
                ),
                (
                    "Size Up / Down",
                    format!(
                        "{} / {}",
                        sc.size_up.desktop_display_label(),
                        sc.size_down.desktop_display_label()
                    ),
                ),
                (
                    "Zoom In / Out / Fullscreen",
                    format!(
                        "{} / {} / {}",
                        sc.zoom_in.desktop_display_label(),
                        sc.zoom_out.desktop_display_label(),
                        sc.toggle_fullscreen_zoom.desktop_display_label()
                    ),
                ),
                (
                    "Tools (Freehand..Eraser)",
                    format!(
                        "{} {} {} {} {} {} {}",
                        sc.tool_freehand.desktop_display_label(),
                        sc.tool_highlighter.desktop_display_label(),
                        sc.tool_arrow.desktop_display_label(),
                        sc.tool_rectangle.desktop_display_label(),
                        sc.tool_circle.desktop_display_label(),
                        sc.tool_text.desktop_display_label(),
                        sc.tool_eraser.desktop_display_label()
                    ),
                ),
                ("Whiteboard", sc.toggle_whiteboard.desktop_display_label()),
                (
                    "Colors 1-5 / Gradient",
                    format!(
                        "{}-{} / {}",
                        sc.color_1.desktop_display_label(),
                        sc.color_5.desktop_display_label(),
                        sc.color_gradient.desktop_display_label()
                    ),
                ),
                (
                    "Width - / +",
                    format!(
                        "{} / {}",
                        sc.line_width_down.desktop_display_label(),
                        sc.line_width_up.desktop_display_label()
                    ),
                ),
                ("Undo / Redo", "Ctrl+Z / Ctrl+Shift+Z".to_string()),
                ("Clear / Save / Exit", format!("{} / {} / Esc", sc.clear.desktop_display_label(), sc.save.desktop_display_label())),
            ];
            for (desc, keys) in rows {
                ui.label(desc);
                ui.strong(keys);
                ui.end_row();
            }
        });
}

fn handle_overlay_shortcuts(
    ctx: &egui::Context,
    cfg: &AppConfig,
    actions: &mut Vec<AppAction>,
) {
    let events: Vec<(egui::Key, egui::Modifiers)> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });

    for (key, mods) in events {
        if key == egui::Key::Escape {
            actions.push(AppAction::ExitAnnotate);
            continue;
        }
        if key == egui::Key::Z && (mods.ctrl || mods.command) && !mods.alt {
            if mods.shift {
                actions.push(AppAction::Redo);
            } else {
                actions.push(AppAction::Undo);
            }
            continue;
        }

        let Some(key_name) = egui_key_to_spec_name(key) else {
            continue;
        };
        let sc = &cfg.shortcuts;
        let matches = |spec: &ShortcutSpec| {
            spec.matches_key(key_name, mods.ctrl, mods.alt, mods.shift, mods.mac_cmd)
        };
        if matches(&sc.tool_freehand) {
            actions.push(AppAction::SelectTool(Tool::Freehand));
        } else if matches(&sc.tool_highlighter) {
            actions.push(AppAction::SelectTool(Tool::Highlighter));
        } else if matches(&sc.tool_arrow) {
            actions.push(AppAction::SelectTool(Tool::Arrow));
        } else if matches(&sc.tool_rectangle) {
            actions.push(AppAction::SelectTool(Tool::Rectangle));
        } else if matches(&sc.tool_circle) {
            actions.push(AppAction::SelectTool(Tool::Circle));
        } else if matches(&sc.tool_text) {
            actions.push(AppAction::SelectTool(Tool::Text));
        } else if matches(&sc.tool_eraser) {
            actions.push(AppAction::SelectTool(Tool::Eraser));
        } else if matches(&sc.toggle_whiteboard) {
            actions.push(AppAction::ToggleWhiteboard);
        } else if matches(&sc.color_1) {
            actions.push(AppAction::SelectFavoriteColor(0));
        } else if matches(&sc.color_2) {
            actions.push(AppAction::SelectFavoriteColor(1));
        } else if matches(&sc.color_3) {
            actions.push(AppAction::SelectFavoriteColor(2));
        } else if matches(&sc.color_4) {
            actions.push(AppAction::SelectFavoriteColor(3));
        } else if matches(&sc.color_5) {
            actions.push(AppAction::SelectFavoriteColor(4));
        } else if matches(&sc.color_gradient) {
            actions.push(AppAction::SelectGradientColor);
        } else if matches(&sc.line_width_down) {
            actions.push(AppAction::StepLineWidth(-1.0));
        } else if matches(&sc.line_width_up) {
            actions.push(AppAction::StepLineWidth(1.0));
        } else if matches(&sc.clear) {
            actions.push(AppAction::ClearCanvas);
        } else if matches(&sc.save) {
            actions.push(AppAction::SaveScreenshot);
        } else if matches(&sc.shortcuts_hud) {
            actions.push(AppAction::ToggleShortcutsHud);
        }
    }
}

fn handle_canvas_pointer(
    ctx: &egui::Context,
    origin: Point,
    now: f64,
    canvas: &mut CanvasEngine,
    state: &mut OverlayViewState,
    blocked_rects: &[Option<egui::Rect>],
) {
    let (pos_opt, pressed, down, released, egui_mods) = ctx.input(|i| {
        (
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.modifiers,
        )
    });

    let Some(local_pos) = pos_opt else {
        return;
    };
    let in_ui = blocked_rects
        .iter()
        .flatten()
        .any(|r| r.contains(local_pos));

    let mods = Modifiers {
        shift: egui_mods.shift,
        option: egui_mods.alt,
        control: egui_mods.ctrl,
        command: egui_mods.command,
    };
    let global_pt = to_global_point(local_pos, origin);

    if pressed && !in_ui {
        if canvas.active_tool() == Tool::Text && !mods.command {
            if let Some(existing) = canvas.hit_test_text(global_pt) {
                if let AnnotationKind::Text {
                    origin: text_org,
                    text,
                    ..
                } = &existing.kind
                {
                    state.inline_text = Some(InlineTextDraft {
                        origin: *text_org,
                        text: text.clone(),
                        editing_id: Some(existing.id),
                        needs_focus: true,
                    });
                }
            } else {
                state.inline_text = Some(InlineTextDraft {
                    origin: global_pt,
                    text: String::new(),
                    editing_id: None,
                    needs_focus: true,
                });
            }
            return;
        }
        state.inline_text = None;
        state.pointer_drawing = true;
        canvas.pointer_down(global_pt, 1.0, mods, now);
    } else if down && state.pointer_drawing {
        canvas.pointer_drag(global_pt, 1.0, mods);
    } else if released && state.pointer_drawing {
        state.pointer_drawing = false;
        canvas.pointer_up(global_pt, 1.0, mods, now);
    }
}

pub fn egui_key_to_spec_name(key: egui::Key) -> Option<&'static str> {
    match key {
        egui::Key::A => Some("A"),
        egui::Key::B => Some("B"),
        egui::Key::C => Some("C"),
        egui::Key::D => Some("D"),
        egui::Key::E => Some("E"),
        egui::Key::F => Some("F"),
        egui::Key::G => Some("G"),
        egui::Key::H => Some("H"),
        egui::Key::I => Some("I"),
        egui::Key::J => Some("J"),
        egui::Key::K => Some("K"),
        egui::Key::L => Some("L"),
        egui::Key::M => Some("M"),
        egui::Key::N => Some("N"),
        egui::Key::O => Some("O"),
        egui::Key::P => Some("P"),
        egui::Key::Q => Some("Q"),
        egui::Key::R => Some("R"),
        egui::Key::S => Some("S"),
        egui::Key::T => Some("T"),
        egui::Key::U => Some("U"),
        egui::Key::V => Some("V"),
        egui::Key::W => Some("W"),
        egui::Key::X => Some("X"),
        egui::Key::Y => Some("Y"),
        egui::Key::Z => Some("Z"),
        egui::Key::Num0 => Some("0"),
        egui::Key::Num1 => Some("1"),
        egui::Key::Num2 => Some("2"),
        egui::Key::Num3 => Some("3"),
        egui::Key::Num4 => Some("4"),
        egui::Key::Num5 => Some("5"),
        egui::Key::Num6 => Some("6"),
        egui::Key::Num7 => Some("7"),
        egui::Key::Num8 => Some("8"),
        egui::Key::Num9 => Some("9"),
        egui::Key::Equals => Some("="),
        egui::Key::Minus => Some("-"),
        egui::Key::Period => Some("."),
        egui::Key::Comma => Some(","),
        egui::Key::Slash => Some("/"),
        egui::Key::OpenBracket => Some("["),
        egui::Key::CloseBracket => Some("]"),
        egui::Key::Backslash => Some("\\"),
        egui::Key::Semicolon => Some(";"),
        egui::Key::Quote => Some("'"),
        egui::Key::Backtick => Some("`"),
        egui::Key::Backspace => Some("Backspace"),
        egui::Key::Delete => Some("Delete"),
        egui::Key::Escape => Some("Escape"),
        egui::Key::Enter => Some("Return"),
        egui::Key::Tab => Some("Tab"),
        egui::Key::Space => Some("Space"),
        egui::Key::ArrowUp => Some("ArrowUp"),
        egui::Key::ArrowDown => Some("ArrowDown"),
        egui::Key::ArrowLeft => Some("ArrowLeft"),
        egui::Key::ArrowRight => Some("ArrowRight"),
        egui::Key::Home => Some("Home"),
        egui::Key::End => Some("End"),
        egui::Key::PageUp => Some("PageUp"),
        egui::Key::PageDown => Some("PageDown"),
        egui::Key::F1 => Some("F1"),
        egui::Key::F2 => Some("F2"),
        egui::Key::F3 => Some("F3"),
        egui::Key::F4 => Some("F4"),
        egui::Key::F5 => Some("F5"),
        egui::Key::F6 => Some("F6"),
        egui::Key::F7 => Some("F7"),
        egui::Key::F8 => Some("F8"),
        egui::Key::F9 => Some("F9"),
        egui::Key::F10 => Some("F10"),
        egui::Key::F11 => Some("F11"),
        egui::Key::F12 => Some("F12"),
        egui::Key::F13 => Some("F13"),
        egui::Key::F14 => Some("F14"),
        egui::Key::F15 => Some("F15"),
        egui::Key::F16 => Some("F16"),
        egui::Key::F17 => Some("F17"),
        egui::Key::F18 => Some("F18"),
        egui::Key::F19 => Some("F19"),
        egui::Key::F20 => Some("F20"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_and_lens_polygons_have_expected_vertex_counts_and_bounds() {
        let rhombus = shape_polygon_points(Point::new(50.0, 50.0), 20.0, 10.0, OverlayShape::Rhombus, 32);
        assert_eq!(rhombus.len(), 4);
        assert!((rhombus[0].y - 40.0).abs() < 1e-4);
        assert!((rhombus[1].x - 70.0).abs() < 1e-4);

        for shape in [
            SpotlightShape::Circle,
            SpotlightShape::Squircle,
            SpotlightShape::Rectangle,
        ] {
            let pts = lens_polygon_points(Point::new(100.0, 100.0), 40.0, 30.0, shape, 32);
            assert_eq!(pts.len(), 32);
            for p in pts {
                assert!(p.x >= 59.9 && p.x <= 140.1);
                assert!(p.y >= 69.9 && p.y <= 130.1);
            }
        }
    }

    #[test]
    fn spotlight_annulus_mesh_builds_valid_triangles_for_all_shapes() {
        let bounds = Rect::new(0.0, 0.0, 800.0, 600.0);
        for shape in [
            SpotlightShape::Circle,
            SpotlightShape::Squircle,
            SpotlightShape::Rectangle,
        ] {
            let mesh = spotlight_annulus_mesh(
                bounds,
                Point::new(400.0, 300.0),
                120.0,
                90.0,
                shape,
                egui::Color32::from_black_alpha(180),
            );
            assert!(!mesh.indices.is_empty());
            assert_eq!(mesh.indices.len() % 3, 0);
            for &idx in &mesh.indices {
                assert!((idx as usize) < mesh.vertices.len());
            }
            // Should include outer boundary corners
            let has_tl = mesh.vertices.iter().any(|v| v.pos.x <= 1.0 && v.pos.y <= 1.0);
            let has_br = mesh
                .vertices
                .iter()
                .any(|v| v.pos.x >= 799.0 && v.pos.y >= 599.0);
            assert!(has_tl && has_br);
        }
    }

    #[test]
    fn zoom_lens_mesh_maps_uvs_within_crop_rect() {
        let uv = Rect::new(0.25, 0.25, 0.2, 0.2);
        let mesh = build_zoom_lens_mesh(
            Point::new(300.0, 200.0),
            100.0,
            100.0,
            SpotlightShape::Circle,
            uv,
            egui::TextureId::default(),
        );
        assert_eq!(mesh.indices.len(), 64 * 3);
        for v in &mesh.vertices {
            assert!(v.uv.x >= 0.249 && v.uv.x <= 0.451);
            assert!(v.uv.y >= 0.249 && v.uv.y <= 0.451);
        }
    }
}
