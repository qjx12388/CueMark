use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPanel, NSResponder, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWindowLevel, NSWindowStyleMask, NSScreenSaverWindowLevel,
};
use objc2_foundation::{ns_string, NSNumber, NSObject, NSPoint, NSRect, NSSize};

use crate::geometry::{Point, Rect};

#[derive(Debug)]
pub struct OverlayPanelIvars {
    accepts_key: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CueMarkOverlayPanel"]
    #[ivars = OverlayPanelIvars]
    pub struct OverlayPanel;

    impl OverlayPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn __can_become_key_window(&self) -> bool {
            self.ivars().accepts_key.get()
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn __can_become_main_window(&self) -> bool {
            false
        }
    }
);

impl OverlayPanel {
    /// Controls whether the panel can become key window (e.g. for annotation keyboard & text input).
    pub fn set_accepts_key(&self, accepts: bool) {
        self.ivars().accepts_key.set(accepts);
    }
}

/// Converts a CueMark `geometry::Rect` in AppKit global coordinates to an `NSRect`.
#[inline]
pub fn appkit_rect_to_nsrect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
}

/// Creates a transparent, borderless, non-activating overlay `NSPanel` spanning `frame`
/// at `NSScreenSaverWindowLevel + level_offset`, across all Spaces and full-screen apps.
pub fn create_overlay_panel(
    mtm: MainThreadMarker,
    frame: Rect,
    level_offset: isize,
    accepts_input: bool,
) -> Retained<OverlayPanel> {
    let style_mask = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let this = OverlayPanel::alloc(mtm).set_ivars(OverlayPanelIvars {
        accepts_key: Cell::new(accepts_input),
    });
    let panel: Retained<OverlayPanel> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: appkit_rect_to_nsrect(frame),
            styleMask: style_mask,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };

    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(false);
    panel.setHidesOnDeactivate(false);
    unsafe {
        panel.setReleasedWhenClosed(false);
    }
    panel.setLevel(NSScreenSaverWindowLevel + level_offset as NSWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setIgnoresMouseEvents(!accepts_input);
    panel.setAcceptsMouseMovedEvents(accepts_input);
    panel.set_accepts_key(accepts_input);
    panel
}

/// Returns `(CGDirectDisplayID, AppKit global screen frame, backing_scale_factor)` for every display.
pub fn display_frames(mtm: MainThreadMarker) -> Vec<(u32, Rect, f64)> {
    let screens = NSScreen::screens(mtm);
    let key = ns_string!("NSScreenNumber");
    let mut out = Vec::with_capacity(screens.count());
    for screen in screens.iter() {
        let desc = screen.deviceDescription();
        let display_id = desc
            .objectForKey(key)
            .and_then(|obj| obj.downcast::<NSNumber>().ok())
            .map(|num| num.unsignedIntValue())
            .unwrap_or(0);
        let frame = screen.frame();
        let rect = Rect::new(
            frame.origin.x,
            frame.origin.y,
            frame.size.width,
            frame.size.height,
        );
        let scale = screen.backingScaleFactor();
        let backing_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        out.push((display_id, rect, backing_scale));
    }
    out
}

/// Returns the index of the display containing `cursor_global`, falling back to `0`.
pub fn active_screen_index(displays: &[(u32, Rect, f64)], cursor_global: Point) -> usize {
    displays
        .iter()
        .position(|(_, r, _)| {
            cursor_global.x >= r.x
                && cursor_global.x < r.x + r.width
                && cursor_global.y >= r.y
                && cursor_global.y < r.y + r.height
        })
        .or_else(|| displays.iter().position(|(_, r, _)| r.contains(cursor_global)))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_conversion_preserves_geometry() {
        let r = Rect::new(-1920.0, 120.0, 1440.0, 900.0);
        let ns = appkit_rect_to_nsrect(r);
        assert_eq!(ns.origin.x, -1920.0);
        assert_eq!(ns.origin.y, 120.0);
        assert_eq!(ns.size.width, 1440.0);
        assert_eq!(ns.size.height, 900.0);
    }

    #[test]
    fn active_screen_handles_multimonitor_and_edges() {
        let displays = vec![
            (1, Rect::new(0.0, 0.0, 1728.0, 1117.0), 2.0),
            (2, Rect::new(1728.0, 0.0, 2560.0, 1440.0), 2.0),
            (3, Rect::new(-1920.0, 0.0, 1920.0, 1080.0), 1.0),
        ];

        assert_eq!(active_screen_index(&displays, Point::new(500.0, 500.0)), 0);
        assert_eq!(active_screen_index(&displays, Point::new(1728.0, 500.0)), 1);
        assert_eq!(active_screen_index(&displays, Point::new(-100.0, 300.0)), 2);
        assert_eq!(active_screen_index(&displays, Point::new(9999.0, 9999.0)), 0);
        assert_eq!(active_screen_index(&[], Point::new(10.0, 10.0)), 0);
    }
}
