use crate::config::{AppConfig, OverlayShape, SpotlightShape};
use crate::cursor_state::{CursorToolsState, MouseButton};
use crate::geometry::{Rect, Rgba};
use crate::platform::overlay_window::{OverlayPanel, appkit_rect_to_nsrect, create_overlay_panel};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGMutablePath, CGPath};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, CAShapeLayer, CATransaction, kCAFillRuleEvenOdd};
use std::f64::consts::PI;

const SPOTLIGHT_LEVEL_OFFSET: isize = 3;
const CURSOR_HIGHLIGHT_LEVEL_OFFSET: isize = 4;

struct DisplaySpotlight {
    display_id: u32,
    frame: Rect,
    scale: f64,
    panel: Retained<OverlayPanel>,
    view: Retained<NSView>,
    root_layer: Retained<CALayer>,
    dim_layer: Retained<CAShapeLayer>,
    border_layer: Retained<CAShapeLayer>,
    visible: bool,
}

pub struct SpotlightOverlayController {
    mtm: MainThreadMarker,
    entries: Vec<DisplaySpotlight>,
}

impl SpotlightOverlayController {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            entries: Vec::new(),
        }
    }

    pub fn sync_displays(&mut self, displays: &[(u32, Rect, f64)]) {
        self.entries.retain(|entry| {
            let keep = displays.iter().any(|(id, _, _)| *id == entry.display_id);
            if !keep && entry.visible {
                entry.panel.orderOut(None);
            }
            keep
        });

        for &(display_id, frame, raw_scale) in displays {
            let scale = sanitize_scale(raw_scale);
            if let Some(existing) = self.entries.iter_mut().find(|e| e.display_id == display_id) {
                if existing.frame != frame || (existing.scale - scale).abs() > 1e-6 {
                    existing.frame = frame;
                    existing.scale = scale;
                    existing
                        .panel
                        .setFrame_display(appkit_rect_to_nsrect(frame), false);
                    let local_nsrect =
                        NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height));
                    existing.view.setFrame(local_nsrect);
                    let layer_bounds =
                        CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));
                    CATransaction::begin();
                    CATransaction::setDisableActions(true);
                    existing.root_layer.setFrame(layer_bounds);
                    existing.root_layer.setContentsScale(scale);
                    existing.dim_layer.setFrame(layer_bounds);
                    existing.dim_layer.setContentsScale(scale);
                    existing.border_layer.setFrame(layer_bounds);
                    existing.border_layer.setContentsScale(scale);
                    CATransaction::commit();
                }
            } else {
                let panel =
                    create_overlay_panel(self.mtm, frame, SPOTLIGHT_LEVEL_OFFSET, false);
                let (view, root_layer) = create_layer_hosting_view(self.mtm, frame, scale);
                let layer_bounds =
                    CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));

                let dim_layer = CAShapeLayer::layer();
                dim_layer.setFrame(layer_bounds);
                dim_layer.setContentsScale(scale);
                dim_layer.setFillRule(unsafe { kCAFillRuleEvenOdd });

                let border_layer = CAShapeLayer::layer();
                border_layer.setFrame(layer_bounds);
                border_layer.setContentsScale(scale);
                border_layer.setFillColor(None);

                root_layer.addSublayer(&dim_layer);
                root_layer.addSublayer(&border_layer);
                panel.setContentView(Some(&view));

                self.entries.push(DisplaySpotlight {
                    display_id,
                    frame,
                    scale,
                    panel,
                    view,
                    root_layer,
                    dim_layer,
                    border_layer,
                    visible: false,
                });
            }
        }
    }

    pub fn update(
        &mut self,
        state: &CursorToolsState,
        config: &AppConfig,
        displays: &[(u32, Rect, f64)],
    ) {
        if (!state.spotlight_active && state.spotlight_opacity <= 1e-6) || displays.is_empty() {
            self.hide_all();
            return;
        }

        let dim_alpha = (config.spotlight.dim_opacity * state.spotlight_opacity).clamp(0.0, 1.0);
        if dim_alpha <= 1e-6 && config.spotlight.border_color.is_none() {
            self.hide_all();
            return;
        }

        self.sync_displays(displays);

        let dim_cg = cg_color_with_alpha(config.spotlight.dim_color, dim_alpha);
        let h = state.spotlight_size.max(20.0);
        let w = (h * config.spotlight.aspect_ratio.clamp(0.25, 4.0)).max(20.0);
        let border_width = config.spotlight.border_width.max(0.0);
        let border_cg = config
            .spotlight
            .border_color
            .filter(|c| c.a > 0.0 && border_width > 0.0)
            .map(|c| cg_color_with_alpha(c, state.spotlight_opacity));

        CATransaction::begin();
        CATransaction::setDisableActions(true);

        for entry in &mut self.entries {
            if !entry.visible {
                entry.panel.orderFrontRegardless();
                entry.visible = true;
            }

            let full_bounds = CGRect::new(
                CGPoint::ZERO,
                CGSize::new(entry.frame.width, entry.frame.height),
            );
            let local_cx = state.cursor_global.x - entry.frame.x;
            let local_cy = state.cursor_global.y - entry.frame.y;
            let cutout_rect = CGRect::new(
                CGPoint::new(local_cx - w * 0.5, local_cy - h * 0.5),
                CGSize::new(w, h),
            );

            let eo_path = CGMutablePath::new();
            unsafe {
                CGMutablePath::add_rect(Some(&eo_path), std::ptr::null(), full_bounds);
            }

            let intersects_cutout =
                rects_intersect_with_margin(full_bounds, cutout_rect, border_width + 2.0);
            if intersects_cutout {
                let cutout_path = build_spotlight_shape_path(config.spotlight.shape, cutout_rect);
                unsafe {
                    CGMutablePath::add_path(Some(&eo_path), std::ptr::null(), Some(&cutout_path));
                }
                if let Some(ref b_color) = border_cg {
                    entry.border_layer.setHidden(false);
                    entry.border_layer.setPath(Some(&cutout_path));
                    entry.border_layer.setStrokeColor(Some(b_color));
                    entry.border_layer.setLineWidth(border_width);
                } else {
                    entry.border_layer.setHidden(true);
                }
            } else {
                entry.border_layer.setHidden(true);
            }

            entry.dim_layer.setPath(Some(eo_path.as_ref()));
            entry.dim_layer.setFillColor(Some(&dim_cg));
        }

        CATransaction::commit();
    }

    pub fn hide_all(&mut self) {
        for entry in &mut self.entries {
            if entry.visible {
                entry.panel.orderOut(None);
                entry.visible = false;
            }
        }
    }
}

impl Drop for SpotlightOverlayController {
    fn drop(&mut self) {
        self.hide_all();
    }
}

struct DisplayHighlight {
    display_id: u32,
    frame: Rect,
    scale: f64,
    panel: Retained<OverlayPanel>,
    view: Retained<NSView>,
    root_layer: Retained<CALayer>,
    halo_layer: Retained<CAShapeLayer>,
    ripple_layers: Vec<Retained<CAShapeLayer>>,
    visible: bool,
}

pub struct CursorHighlightOverlayController {
    mtm: MainThreadMarker,
    entries: Vec<DisplayHighlight>,
}

impl CursorHighlightOverlayController {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            entries: Vec::new(),
        }
    }

    pub fn sync_displays(&mut self, displays: &[(u32, Rect, f64)]) {
        self.entries.retain(|entry| {
            let keep = displays.iter().any(|(id, _, _)| *id == entry.display_id);
            if !keep && entry.visible {
                entry.panel.orderOut(None);
            }
            keep
        });

        for &(display_id, frame, raw_scale) in displays {
            let scale = sanitize_scale(raw_scale);
            if let Some(existing) = self.entries.iter_mut().find(|e| e.display_id == display_id) {
                if existing.frame != frame || (existing.scale - scale).abs() > 1e-6 {
                    existing.frame = frame;
                    existing.scale = scale;
                    existing
                        .panel
                        .setFrame_display(appkit_rect_to_nsrect(frame), false);
                    let local_nsrect =
                        NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height));
                    existing.view.setFrame(local_nsrect);
                    let layer_bounds =
                        CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));
                    CATransaction::begin();
                    CATransaction::setDisableActions(true);
                    existing.root_layer.setFrame(layer_bounds);
                    existing.root_layer.setContentsScale(scale);
                    existing.halo_layer.setFrame(layer_bounds);
                    existing.halo_layer.setContentsScale(scale);
                    for rl in &existing.ripple_layers {
                        rl.setFrame(layer_bounds);
                        rl.setContentsScale(scale);
                    }
                    CATransaction::commit();
                }
            } else {
                let panel = create_overlay_panel(
                    self.mtm,
                    frame,
                    CURSOR_HIGHLIGHT_LEVEL_OFFSET,
                    false,
                );
                let (view, root_layer) = create_layer_hosting_view(self.mtm, frame, scale);
                let layer_bounds =
                    CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));

                let halo_layer = CAShapeLayer::layer();
                halo_layer.setFrame(layer_bounds);
                halo_layer.setContentsScale(scale);

                root_layer.addSublayer(&halo_layer);
                panel.setContentView(Some(&view));

                self.entries.push(DisplayHighlight {
                    display_id,
                    frame,
                    scale,
                    panel,
                    view,
                    root_layer,
                    halo_layer,
                    ripple_layers: Vec::new(),
                    visible: false,
                });
            }
        }
    }

    pub fn update(
        &mut self,
        state: &CursorToolsState,
        config: &AppConfig,
        displays: &[(u32, Rect, f64)],
    ) {
        let has_visible_halo =
            !config.cursor_highlight.show_only_on_clicks && state.highlight_opacity > 1e-6;
        if (!state.highlight_active && state.highlight_opacity <= 1e-6 && state.ripples.is_empty())
            || (!has_visible_halo && state.ripples.is_empty())
            || displays.is_empty()
        {
            self.hide_all();
            return;
        }

        self.sync_displays(displays);

        let size = state.highlight_size.max(16.0);
        let border_width = config.cursor_highlight.border_width.max(0.0);

        CATransaction::begin();
        CATransaction::setDisableActions(true);

        for entry in &mut self.entries {
            if !entry.visible {
                entry.panel.orderFrontRegardless();
                entry.visible = true;
            }

            let panel_bounds = CGRect::new(
                CGPoint::ZERO,
                CGSize::new(entry.frame.width, entry.frame.height),
            );

            // Base cursor halo
            let local_cx = state.cursor_global.x - entry.frame.x;
            let local_cy = state.cursor_global.y - entry.frame.y;
            let halo_rect = CGRect::new(
                CGPoint::new(local_cx - size * 0.5, local_cy - size * 0.5),
                CGSize::new(size, size),
            );

            if has_visible_halo
                && rects_intersect_with_margin(panel_bounds, halo_rect, border_width + 2.0)
            {
                let halo_path = build_overlay_shape_path(config.cursor_highlight.shape, halo_rect);
                let fill =
                    cg_color_with_alpha(config.cursor_highlight.fill_color, state.highlight_opacity);
                entry.halo_layer.setHidden(false);
                entry.halo_layer.setPath(Some(&halo_path));
                entry.halo_layer.setFillColor(Some(&fill));

                if border_width > 0.0 && config.cursor_highlight.border_color.a > 0.0 {
                    let stroke = cg_color_with_alpha(
                        config.cursor_highlight.border_color,
                        state.highlight_opacity,
                    );
                    entry.halo_layer.setStrokeColor(Some(&stroke));
                    entry.halo_layer.setLineWidth(border_width);
                } else {
                    entry.halo_layer.setStrokeColor(None);
                    entry.halo_layer.setLineWidth(0.0);
                }
            } else {
                entry.halo_layer.setHidden(true);
            }

            // Click ripples
            let mut used_ripples = 0usize;
            for ripple in &state.ripples {
                let ease_out = 1.0 - (1.0 - ripple.progress).powi(2);
                let diameter = size * (0.45 + 1.45 * ease_out);
                let rx = ripple.origin.x - entry.frame.x;
                let ry = ripple.origin.y - entry.frame.y;
                let ring_rect = CGRect::new(
                    CGPoint::new(rx - diameter * 0.5, ry - diameter * 0.5),
                    CGSize::new(diameter, diameter),
                );
                if !rects_intersect_with_margin(panel_bounds, ring_rect, 6.0) {
                    continue;
                }

                if used_ripples >= entry.ripple_layers.len() {
                    let rl = CAShapeLayer::layer();
                    rl.setFrame(panel_bounds);
                    rl.setContentsScale(entry.scale);
                    entry.root_layer.addSublayer(&rl);
                    entry.ripple_layers.push(rl);
                }

                let rl = &entry.ripple_layers[used_ripples];
                let base_color = match ripple.button {
                    MouseButton::Left => config.cursor_highlight.left_click_color,
                    MouseButton::Right => config.cursor_highlight.right_click_color,
                };
                let stroke_cg = cg_color_with_alpha(base_color, ripple.opacity);
                let fill_cg = cg_color_with_alpha(base_color, ripple.opacity * 0.14);
                let ring_path = unsafe { CGPath::with_ellipse_in_rect(ring_rect, std::ptr::null()) };
                let ring_width = (3.5 * (1.0 - 0.45 * ripple.progress)).max(1.5);

                rl.setHidden(false);
                rl.setPath(Some(&ring_path));
                rl.setStrokeColor(Some(&stroke_cg));
                rl.setFillColor(Some(&fill_cg));
                rl.setLineWidth(ring_width);

                used_ripples += 1;
            }

            for extra in &entry.ripple_layers[used_ripples..] {
                extra.setHidden(true);
            }
        }

        CATransaction::commit();
    }

    pub fn hide_all(&mut self) {
        for entry in &mut self.entries {
            if entry.visible {
                entry.panel.orderOut(None);
                entry.visible = false;
            }
        }
    }
}

impl Drop for CursorHighlightOverlayController {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn sanitize_scale(raw: f64) -> f64 {
    if raw.is_finite() && raw > 0.0 {
        raw
    } else {
        1.0
    }
}

fn create_layer_hosting_view(
    mtm: MainThreadMarker,
    frame: Rect,
    scale: f64,
) -> (Retained<NSView>, Retained<CALayer>) {
    let local_nsrect = NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height));
    let view = NSView::initWithFrame(NSView::alloc(mtm), local_nsrect);
    let root_layer = CALayer::layer();
    let layer_bounds = CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    root_layer.setFrame(layer_bounds);
    root_layer.setContentsScale(scale);
    CATransaction::commit();
    // Layer-hosting NSView: assign `layer` before `setWantsLayer(true)`.
    view.setLayer(Some(&root_layer));
    view.setWantsLayer(true);
    (view, root_layer)
}

fn cg_color_with_alpha(c: Rgba, alpha_scale: f64) -> CFRetained<CGColor> {
    let alpha = (c.a * alpha_scale).clamp(0.0, 1.0);
    CGColor::new_generic_rgb(c.r, c.g, c.b, alpha)
}

fn rects_intersect_with_margin(a: CGRect, b: CGRect, margin: f64) -> bool {
    let ax1 = a.origin.x - margin;
    let ay1 = a.origin.y - margin;
    let ax2 = a.origin.x + a.size.width + margin;
    let ay2 = a.origin.y + a.size.height + margin;

    let bx1 = b.origin.x;
    let by1 = b.origin.y;
    let bx2 = b.origin.x + b.size.width;
    let by2 = b.origin.y + b.size.height;

    bx2 >= ax1 && bx1 <= ax2 && by2 >= ay1 && by1 <= ay2
}

pub(crate) fn build_overlay_shape_path(shape: OverlayShape, rect: CGRect) -> CFRetained<CGPath> {
    match shape {
        OverlayShape::Circle => unsafe { CGPath::with_ellipse_in_rect(rect, std::ptr::null()) },
        OverlayShape::Squircle => build_superellipse_path(rect),
        OverlayShape::Rhombus => build_rhombus_path(rect),
    }
}

pub(crate) fn build_spotlight_shape_path(
    shape: SpotlightShape,
    rect: CGRect,
) -> CFRetained<CGPath> {
    match shape {
        SpotlightShape::Circle => unsafe { CGPath::with_ellipse_in_rect(rect, std::ptr::null()) },
        SpotlightShape::Squircle => build_superellipse_path(rect),
        SpotlightShape::Rectangle => unsafe { CGPath::with_rect(rect, std::ptr::null()) },
    }
}

fn build_superellipse_path(rect: CGRect) -> CFRetained<CGPath> {
    const STEPS: usize = 64;
    const EXPONENT: f64 = 2.0 / 4.2;

    let cx = rect.origin.x + rect.size.width * 0.5;
    let cy = rect.origin.y + rect.size.height * 0.5;
    let rx = (rect.size.width * 0.5).max(0.5);
    let ry = (rect.size.height * 0.5).max(0.5);

    let path = CGMutablePath::new();
    for i in 0..STEPS {
        let theta = (i as f64) * 2.0 * PI / (STEPS as f64);
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let x = cx + rx * cos_t.signum() * cos_t.abs().powf(EXPONENT);
        let y = cy + ry * sin_t.signum() * sin_t.abs().powf(EXPONENT);
        unsafe {
            if i == 0 {
                CGMutablePath::move_to_point(Some(&path), std::ptr::null(), x, y);
            } else {
                CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), x, y);
            }
        }
    }
    CGMutablePath::close_subpath(Some(&path));
    CGPath::new_copy(Some(path.as_ref())).unwrap_or_else(|| unsafe {
        CGPath::with_ellipse_in_rect(rect, std::ptr::null())
    })
}

fn build_rhombus_path(rect: CGRect) -> CFRetained<CGPath> {
    let cx = rect.origin.x + rect.size.width * 0.5;
    let cy = rect.origin.y + rect.size.height * 0.5;
    let rx = rect.size.width * 0.5;
    let ry = rect.size.height * 0.5;

    let path = CGMutablePath::new();
    unsafe {
        CGMutablePath::move_to_point(Some(&path), std::ptr::null(), cx, cy + ry);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), cx + rx, cy);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), cx, cy - ry);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), cx - rx, cy);
    }
    CGMutablePath::close_subpath(Some(&path));
    CGPath::new_copy(Some(path.as_ref())).unwrap_or_else(|| unsafe {
        CGPath::with_rect(rect, std::ptr::null())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_paths_have_expected_bounding_boxes() {
        let rect = CGRect::new(CGPoint::new(10.0, 20.0), CGSize::new(120.0, 80.0));
        let squircle = build_superellipse_path(rect);
        let sq_bbox = CGPath::bounding_box(Some(&squircle));
        assert!((sq_bbox.origin.x - 10.0).abs() < 1e-3);
        assert!((sq_bbox.origin.y - 20.0).abs() < 1e-3);
        assert!((sq_bbox.size.width - 120.0).abs() < 1e-3);
        assert!((sq_bbox.size.height - 80.0).abs() < 1e-3);

        let rhombus = build_rhombus_path(rect);
        let rh_bbox = CGPath::bounding_box(Some(&rhombus));
        assert!((rh_bbox.origin.x - 10.0).abs() < 1e-6);
        assert!((rh_bbox.size.width - 120.0).abs() < 1e-6);
        assert!((rh_bbox.size.height - 80.0).abs() < 1e-6);

        let sp_rect = build_spotlight_shape_path(SpotlightShape::Rectangle, rect);
        let sp_bbox = CGPath::bounding_box(Some(&sp_rect));
        assert_eq!(sp_bbox.origin.x, 10.0);
        assert_eq!(sp_bbox.size.width, 120.0);

        let a = CGRect::new(CGPoint::ZERO, CGSize::new(1000.0, 800.0));
        let b_in = CGRect::new(CGPoint::new(995.0, 100.0), CGSize::new(40.0, 40.0));
        let b_out = CGRect::new(CGPoint::new(1050.0, 100.0), CGSize::new(40.0, 40.0));
        assert!(rects_intersect_with_margin(a, b_in, 4.0));
        assert!(!rects_intersect_with_margin(a, b_out, 4.0));
    }
}
