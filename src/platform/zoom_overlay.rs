use crate::config::AppConfig;
use crate::cursor_state::CursorToolsState;
use crate::geometry::{self, Rect, Size};
use crate::permissions;
use crate::platform::cursor_overlay::build_spotlight_shape_path;
use crate::platform::overlay_window::{
    OverlayPanel, active_screen_index, appkit_rect_to_nsrect, create_overlay_panel,
};
use crate::platform::screen_capture::LiveScreenCapturer;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{
    CALayer, CAShapeLayer, CATextLayer, CATransaction, kCAAlignmentCenter, kCAGravityResize,
    kCATruncationEnd,
};

const ZOOM_LEVEL_OFFSET: isize = 1;
const RETRY_COOLDOWN_SECS: f64 = 1.0;

struct ZoomLayers {
    panel: Retained<OverlayPanel>,
    view: Retained<NSView>,
    root_layer: Retained<CALayer>,
    shadow_layer: Retained<CALayer>,
    image_layer: Retained<CALayer>,
    mask_layer: Retained<CAShapeLayer>,
    border_layer: Retained<CAShapeLayer>,
    hud_bg_layer: Retained<CALayer>,
    hud_text_layer: Retained<CATextLayer>,
    banner_bg_layer: Retained<CALayer>,
    banner_text_layer: Retained<CATextLayer>,
}

pub struct ZoomOverlayController {
    mtm: MainThreadMarker,
    layers: Option<ZoomLayers>,
    active_display: Option<(u32, Rect, f64)>,
    visible: bool,
    last_start_attempt: Option<(u32, f64, Option<String>)>,
}

impl ZoomOverlayController {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            layers: None,
            active_display: None,
            visible: false,
            last_start_attempt: None,
        }
    }

    pub fn update(
        &mut self,
        state: &CursorToolsState,
        config: &AppConfig,
        capturer: &mut LiveScreenCapturer,
        displays: &[(u32, Rect, f64)],
        now: f64,
    ) {
        if !state.zoom_active || displays.is_empty() {
            self.hide(capturer);
            return;
        }

        let idx = active_screen_index(displays, state.cursor_global);
        let (display_id, display_frame, raw_scale) = displays[idx];
        let scale = sanitize_scale(raw_scale);

        self.ensure_panel_for_display(display_id, display_frame, scale);
        let Some(ref layers) = self.layers else {
            return;
        };

        let display_changed = self
            .active_display
            .map(|(id, _, _)| id != display_id)
            .unwrap_or(true);
        self.active_display = Some((display_id, display_frame, scale));

        if !self.visible {
            layers.panel.orderFrontRegardless();
            self.visible = true;
        }

        let has_perm = permissions::has_screen_recording_permission();
        let mut capture_error: Option<String> = None;

        if !has_perm {
            if capturer.active_display_id().is_some() {
                capturer.stop();
            }
            self.last_start_attempt = None;
        } else {
            let needs_start = capturer.active_display_id() != Some(display_id);
            if needs_start {
                let should_attempt = match &self.last_start_attempt {
                    Some((prev_id, prev_t, _)) if *prev_id == display_id => {
                        (now - *prev_t) >= RETRY_COOLDOWN_SECS
                    }
                    _ => true,
                };

                if should_attempt {
                    let width_px = ((display_frame.width * scale).round() as usize).max(1);
                    let height_px = ((display_frame.height * scale).round() as usize).max(1);
                    match capturer.start_for_display(display_id, width_px, height_px) {
                        Ok(()) => {
                            self.last_start_attempt = Some((display_id, now, None));
                        }
                        Err(err) => {
                            capture_error = Some(err.clone());
                            self.last_start_attempt = Some((display_id, now, Some(err)));
                        }
                    }
                } else if let Some((_, _, Some(prev_err))) = &self.last_start_attempt {
                    capture_error = Some(prev_err.clone());
                }
            }
        }

        let latest_surface = if has_perm && capture_error.is_none() {
            capturer.take_or_get_latest_surface()
        } else {
            None
        };

        CATransaction::begin();
        CATransaction::setDisableActions(true);

        if display_changed || !has_perm || capture_error.is_some() {
            unsafe {
                layers.image_layer.setContents(None);
            }
        }

        if let Some(ref surface) = latest_surface {
            unsafe {
                layers.image_layer.setContents(Some(surface.as_ref()));
            }
        }

        let show_zoom_image = has_perm && capture_error.is_none() && latest_surface.is_some();
        let cursor_local =
            geometry::appkit_global_to_flipped_local(state.cursor_global, display_frame);

        if show_zoom_image {
            layers.image_layer.setHidden(false);
            layers.image_layer.setContentsScale(scale);

            if state.zoom_full_screen {
                layers.shadow_layer.setHidden(true);
                layers.border_layer.setHidden(true);
                unsafe {
                    layers.image_layer.setMask(None);
                }

                let full_rect = CGRect::new(
                    CGPoint::ZERO,
                    CGSize::new(display_frame.width, display_frame.height),
                );
                layers.image_layer.setFrame(full_rect);

                let crop = geometry::normalized_fullscreen_zoom_rect(
                    cursor_local,
                    display_frame.size(),
                    state.zoom_level,
                );
                layers.image_layer.setContentsRect(to_calayer_contents_rect(
                    crop,
                    layers.image_layer.contentsAreFlipped(),
                ));
            } else {
                let lens_size = state.lens_size.max(80.0);
                let lx = state.cursor_global.x - display_frame.x;
                let ly = state.cursor_global.y - display_frame.y;
                let lens_frame = CGRect::new(
                    CGPoint::new(lx - lens_size * 0.5, ly - lens_size * 0.5),
                    CGSize::new(lens_size, lens_size),
                );
                let local_bounds =
                    CGRect::new(CGPoint::ZERO, CGSize::new(lens_size, lens_size));
                let shape_path = build_spotlight_shape_path(config.zoom.lens_shape, local_bounds);

                layers.mask_layer.setFrame(local_bounds);
                layers.mask_layer.setContentsScale(scale);
                layers.mask_layer.setPath(Some(&shape_path));
                unsafe {
                    layers.image_layer.setMask(Some(&layers.mask_layer));
                }
                layers.image_layer.setFrame(lens_frame);

                layers.shadow_layer.setHidden(false);
                layers.shadow_layer.setFrame(lens_frame);
                layers.shadow_layer.setShadowPath(Some(&shape_path));

                let bw = config.zoom.border_width.max(0.0);
                if bw > 0.0 && config.zoom.border_color.a > 0.0 {
                    let bc = config.zoom.border_color;
                    let border_cg = CGColor::new_generic_rgb(bc.r, bc.g, bc.b, bc.a);
                    layers.border_layer.setHidden(false);
                    layers.border_layer.setFrame(lens_frame);
                    layers.border_layer.setContentsScale(scale);
                    layers.border_layer.setPath(Some(&shape_path));
                    layers.border_layer.setStrokeColor(Some(&border_cg));
                    layers.border_layer.setLineWidth(bw);
                } else {
                    layers.border_layer.setHidden(true);
                }

                let crop = geometry::normalized_lens_contents_rect(
                    cursor_local,
                    display_frame.size(),
                    Size::new(lens_size, lens_size),
                    state.zoom_level,
                );
                layers.image_layer.setContentsRect(to_calayer_contents_rect(
                    crop,
                    layers.image_layer.contentsAreFlipped(),
                ));
            }
        } else {
            layers.image_layer.setHidden(true);
            layers.shadow_layer.setHidden(true);
            layers.border_layer.setHidden(true);
        }

        // Zoom magnification HUD pill
        if state.is_zoom_hud_visible(now) {
            let hud_w = 96.0;
            let hud_h = 34.0;
            let hud_x = ((display_frame.width - hud_w) * 0.5).max(16.0);
            let hud_y = (display_frame.height - 84.0).max(16.0);
            layers
                .hud_bg_layer
                .setFrame(CGRect::new(CGPoint::new(hud_x, hud_y), CGSize::new(hud_w, hud_h)));
            layers.hud_bg_layer.setContentsScale(scale);
            layers.hud_bg_layer.setHidden(false);

            layers
                .hud_text_layer
                .setFrame(CGRect::new(CGPoint::new(0.0, 6.0), CGSize::new(hud_w, 22.0)));
            layers.hud_text_layer.setContentsScale(scale);
            let label = NSString::from_str(&format_zoom_label(state.zoom_level));
            unsafe {
                layers.hud_text_layer.setString(Some(label.as_ref()));
            }
        } else {
            layers.hud_bg_layer.setHidden(true);
        }

        // Non-blocking Screen Recording permission / capture notice banner
        if !has_perm || capture_error.is_some() {
            let banner_w = 460.0_f64.min((display_frame.width - 32.0).max(240.0));
            let banner_h = 58.0;
            let banner_x = ((display_frame.width - banner_w) * 0.5).max(16.0);
            let banner_y = (display_frame.height - 160.0).max(24.0);
            layers.banner_bg_layer.setFrame(CGRect::new(
                CGPoint::new(banner_x, banner_y),
                CGSize::new(banner_w, banner_h),
            ));
            layers.banner_bg_layer.setContentsScale(scale);
            layers.banner_bg_layer.setHidden(false);

            layers.banner_text_layer.setFrame(CGRect::new(
                CGPoint::new(14.0, 8.0),
                CGSize::new((banner_w - 28.0).max(40.0), 42.0),
            ));
            layers.banner_text_layer.setContentsScale(scale);

            let msg = if !has_perm {
                "Screen Recording permission required for live Zoom.\nEnable CueMark in Settings → General → Screen Recording."
                    .to_string()
            } else {
                format!(
                    "Live Zoom unavailable: {}",
                    capture_error.as_deref().unwrap_or("capture stopped")
                )
            };
            let ns_msg = NSString::from_str(&msg);
            unsafe {
                layers.banner_text_layer.setString(Some(ns_msg.as_ref()));
            }
        } else {
            layers.banner_bg_layer.setHidden(true);
        }

        CATransaction::commit();
    }

    pub fn hide(&mut self, capturer: &mut LiveScreenCapturer) {
        if capturer.active_display_id().is_some() {
            capturer.stop();
        }
        self.last_start_attempt = None;

        if let Some(ref layers) = self.layers {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            unsafe {
                layers.image_layer.setContents(None);
            }
            layers.image_layer.setHidden(true);
            layers.shadow_layer.setHidden(true);
            layers.border_layer.setHidden(true);
            layers.hud_bg_layer.setHidden(true);
            layers.banner_bg_layer.setHidden(true);
            CATransaction::commit();

            if self.visible {
                layers.panel.orderOut(None);
                self.visible = false;
            }
        }
    }

    fn ensure_panel_for_display(&mut self, display_id: u32, frame: Rect, scale: f64) {
        if let Some(ref layers) = self.layers {
            if self
                .active_display
                .is_some_and(|(id, old_frame, old_scale)| {
                    id == display_id && old_frame == frame && (old_scale - scale).abs() <= 1e-6
                })
            {
                return;
            }
            layers
                .panel
                .setFrame_display(appkit_rect_to_nsrect(frame), false);
            layers
                .view
                .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height)));
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            layers
                .root_layer
                .setFrame(CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height)));
            layers.root_layer.setContentsScale(scale);
            CATransaction::commit();
            return;
        }

        let panel = create_overlay_panel(self.mtm, frame, ZOOM_LEVEL_OFFSET, false);
        let view = NSView::initWithFrame(
            NSView::alloc(self.mtm),
            NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height)),
        );
        let root_layer = CALayer::layer();
        let layer_bounds = CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height));

        let shadow_layer = CALayer::layer();
        let shadow_color = CGColor::new_generic_rgb(0.0, 0.0, 0.0, 1.0);
        shadow_layer.setShadowColor(Some(&shadow_color));
        shadow_layer.setShadowOpacity(0.35);
        shadow_layer.setShadowOffset(CGSize::new(0.0, -4.0));
        shadow_layer.setShadowRadius(12.0);
        shadow_layer.setHidden(true);

        let image_layer = CALayer::layer();
        image_layer.setContentsGravity(unsafe { kCAGravityResize });
        image_layer.setContentsScale(scale);
        image_layer.setHidden(true);

        let mask_layer = CAShapeLayer::layer();
        mask_layer.setContentsScale(scale);

        let border_layer = CAShapeLayer::layer();
        border_layer.setFillColor(None);
        border_layer.setContentsScale(scale);
        border_layer.setHidden(true);

        let hud_bg_layer = CALayer::layer();
        let hud_bg_color = CGColor::new_generic_rgb(0.08, 0.08, 0.10, 0.84);
        let hud_border_color = CGColor::new_generic_rgb(1.0, 1.0, 1.0, 0.22);
        hud_bg_layer.setBackgroundColor(Some(&hud_bg_color));
        hud_bg_layer.setBorderColor(Some(&hud_border_color));
        hud_bg_layer.setBorderWidth(1.0);
        hud_bg_layer.setCornerRadius(17.0);
        hud_bg_layer.setHidden(true);

        let hud_text_layer = CATextLayer::layer();
        let white = CGColor::new_generic_rgb(1.0, 1.0, 1.0, 0.96);
        hud_text_layer.setForegroundColor(Some(&white));
        hud_text_layer.setFontSize(16.0);
        hud_text_layer.setAlignmentMode(unsafe { kCAAlignmentCenter });
        hud_text_layer.setContentsScale(scale);
        hud_bg_layer.addSublayer(&hud_text_layer);

        let banner_bg_layer = CALayer::layer();
        let banner_bg_color = CGColor::new_generic_rgb(0.11, 0.11, 0.14, 0.92);
        let banner_border_color = CGColor::new_generic_rgb(1.0, 0.72, 0.15, 0.7);
        banner_bg_layer.setBackgroundColor(Some(&banner_bg_color));
        banner_bg_layer.setBorderColor(Some(&banner_border_color));
        banner_bg_layer.setBorderWidth(1.5);
        banner_bg_layer.setCornerRadius(12.0);
        banner_bg_layer.setHidden(true);

        let banner_text_layer = CATextLayer::layer();
        banner_text_layer.setForegroundColor(Some(&white));
        banner_text_layer.setFontSize(13.0);
        banner_text_layer.setWrapped(true);
        banner_text_layer.setAlignmentMode(unsafe { kCAAlignmentCenter });
        banner_text_layer.setTruncationMode(unsafe { kCATruncationEnd });
        banner_text_layer.setContentsScale(scale);
        banner_bg_layer.addSublayer(&banner_text_layer);

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        root_layer.setFrame(layer_bounds);
        root_layer.setContentsScale(scale);
        root_layer.addSublayer(&shadow_layer);
        root_layer.addSublayer(&image_layer);
        root_layer.addSublayer(&border_layer);
        root_layer.addSublayer(&hud_bg_layer);
        root_layer.addSublayer(&banner_bg_layer);
        CATransaction::commit();

        view.setLayer(Some(&root_layer));
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));

        self.layers = Some(ZoomLayers {
            panel,
            view,
            root_layer,
            shadow_layer,
            image_layer,
            mask_layer,
            border_layer,
            hud_bg_layer,
            hud_text_layer,
            banner_bg_layer,
            banner_text_layer,
        });
    }
}

impl Drop for ZoomOverlayController {
    fn drop(&mut self) {
        if let Some(ref layers) = self.layers
            && self.visible
        {
            layers.panel.orderOut(None);
            self.visible = false;
        }
    }
}

fn sanitize_scale(raw: f64) -> f64 {
    if raw.is_finite() && raw > 0.0 {
        raw
    } else {
        1.0
    }
}

/// Converts a top-left normalized `[0, 1]` crop rectangle from `geometry` into CoreAnimation
/// `CALayer.contentsRect` coordinates (bottom-left origin when `contentsAreFlipped` is `false`).
pub(crate) fn to_calayer_contents_rect(crop: Rect, contents_are_flipped: bool) -> CGRect {
    let y = if contents_are_flipped {
        crop.y.clamp(0.0, 1.0)
    } else {
        (1.0 - crop.y - crop.height).clamp(0.0, 1.0)
    };
    CGRect::new(
        CGPoint::new(crop.x.clamp(0.0, 1.0), y),
        CGSize::new(crop.width.clamp(0.0, 1.0), crop.height.clamp(0.0, 1.0)),
    )
}

pub(crate) fn format_zoom_label(zoom: f64) -> String {
    let tenths = zoom * 10.0;
    if (tenths - tenths.round()).abs() < 1e-3 {
        format!("{zoom:.1}×")
    } else {
        format!("{zoom:.2}×")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_label_and_contents_rect_conversion() {
        assert_eq!(format_zoom_label(2.5), "2.5×");
        assert_eq!(format_zoom_label(3.0), "3.0×");
        assert_eq!(format_zoom_label(2.25), "2.25×");
        assert_eq!(format_zoom_label(2.75), "2.75×");

        // Top-left crop (y=0.0, h=0.25) maps to y=0.75 in non-flipped CALayer unit space
        let top_crop = Rect::new(0.1, 0.0, 0.25, 0.25);
        let ca_top = to_calayer_contents_rect(top_crop, false);
        assert!((ca_top.origin.x - 0.1).abs() < 1e-9);
        assert!((ca_top.origin.y - 0.75).abs() < 1e-9);
        assert!((ca_top.size.width - 0.25).abs() < 1e-9);
        assert!((ca_top.size.height - 0.25).abs() < 1e-9);

        // Flipped layer keeps y=0.0 directly
        let ca_flipped = to_calayer_contents_rect(top_crop, true);
        assert!((ca_flipped.origin.y - 0.0).abs() < 1e-9);

        // Bottom-right crop (x=0.75, y=0.75, w=0.25, h=0.25) -> y=0.0 in non-flipped CALayer
        let bottom_crop = Rect::new(0.75, 0.75, 0.25, 0.25);
        let ca_bottom = to_calayer_contents_rect(bottom_crop, false);
        assert!((ca_bottom.origin.x - 0.75).abs() < 1e-9);
        assert!((ca_bottom.origin.y - 0.0).abs() < 1e-9);
    }
}
