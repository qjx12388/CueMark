use std::cell::{Cell, RefCell};
use std::ptr;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSCursor, NSEvent, NSEventModifierFlags,
    NSFocusRingType, NSFont, NSFontWeightRegular, NSGraphicsContext, NSResponder,
    NSStandardKeyBindingResponding, NSTextField, NSTextFieldDelegate, NSTextInputClient,
    NSTextView, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_core_foundation::{
    CGAffineTransform, CFAttributedString, CFDictionary, CGFloat, CGPoint, CGRect, CFRetained,
    CGSize, CFString, CFType,
};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBlendMode, CGColor, CGColorSpace, CGContext, CGGradient,
    CGGradientDrawingOptions, CGLineCap, CGLineJoin, CGTextDrawingMode,
};
use objc2_core_text::{
    kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTLine,
};
use objc2_foundation::{ns_string, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CACurrentMediaTime;

use crate::actions::{ActionCallback, AppAction};
use crate::canvas::{AnnotationItem, AnnotationKind, CanvasEngine, CanvasLayer, Modifiers, Tool};
use crate::config::AppConfig;
use crate::geometry::{
    arrowhead_vertices, decimate_points, pressure_width, quadratic_midpoints, Point, Rect, Rgba,
    Size, StrokePoint, StrokeStyle,
};

struct TextEditSession {
    field: Retained<NSTextField>,
    origin: Point,
    editing_id: Option<u64>,
    modifiers: Modifiers,
    font_family: String,
    font_size: f64,
}

pub struct AnnotateViewIvars {
    display_id: u32,
    canvas: Rc<RefCell<CanvasEngine>>,
    config: Rc<RefCell<AppConfig>>,
    on_action: ActionCallback,
    text_session: RefCell<Option<TextEditSession>>,
    is_dragging: Cell<bool>,
    last_drag_state: Cell<(Point, f64, Modifiers)>,
    tracking_area: RefCell<Option<Retained<NSTrackingArea>>>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CueMarkAnnotateView"]
    #[ivars = AnnotateViewIvars]
    pub struct AnnotateView;

    unsafe impl NSObjectProtocol for AnnotateView {}

    unsafe impl NSControlTextEditingDelegate for AnnotateView {
        #[unsafe(method(controlTextDidChange:))]
        fn __control_text_did_change(&self, _obj: &NSNotification) {
            self.resize_active_text_field();
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn __control_text_did_end_editing(&self, _obj: &NSNotification) {
            self.commit_inline_text();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        unsafe fn __control_text_view_do_command_by_selector(
            &self,
            _control: &NSControl,
            text_view: &NSTextView,
            command_selector: Sel,
        ) -> bool {
            if text_view.hasMarkedText() {
                false
            } else if command_selector == sel!(cancelOperation:) {
                self.cancel_inline_text();
                true
            } else if command_selector == sel!(insertNewline:) {
                if NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift) {
                    unsafe {
                        text_view.insertNewlineIgnoringFieldEditor(None);
                    }
                } else {
                    self.commit_inline_text();
                }
                true
            } else {
                false
            }
        }
    }

    unsafe impl NSTextFieldDelegate for AnnotateView {}

    impl AnnotateView {
        #[unsafe(method(isFlipped))]
        fn __is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn __accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn __accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn __draw_rect(&self, _dirty_rect: NSRect) {
            let Some(ns_ctx) = NSGraphicsContext::currentContext() else {
                return;
            };
            let cg_ctx = ns_ctx.CGContext();
            let bounds = self.bounds();
            let size = Size::new(bounds.size.width, bounds.size.height);
            let editing_id = self
                .ivars()
                .text_session
                .borrow()
                .as_ref()
                .and_then(|s| s.editing_id);
            let canvas = self.ivars().canvas.borrow();
            let config = self.ivars().config.borrow();
            draw_canvas_in_context_filtered(&cg_ctx, size, &canvas, &config, editing_id);
        }

        #[unsafe(method(updateTrackingAreas))]
        fn __update_tracking_areas(&self) {
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            self.update_tracking();
        }

        #[unsafe(method(resetCursorRects))]
        fn __reset_cursor_rects(&self) {
            let cursor = self.desired_cursor(NSEvent::modifierFlags_class());
            self.addCursorRect_cursor(self.bounds(), &cursor);
        }

        #[unsafe(method(cursorUpdate:))]
        fn __cursor_update(&self, event: &NSEvent) {
            let cursor = self.desired_cursor(event.modifierFlags());
            cursor.set();
        }

        #[unsafe(method(mouseDown:))]
        fn __mouse_down(&self, event: &NSEvent) {
            if self.has_active_text_editor() {
                self.commit_inline_text();
            }

            let pt = self.event_point(event);
            let mods = modifiers_from_flags(event.modifierFlags());
            let pressure = event_pressure(event);
            let now = CACurrentMediaTime();

            let (active_tool, existing_text) = {
                let canvas = self.ivars().canvas.borrow();
                let existing = if !mods.command
                    && (event.clickCount() >= 2 || canvas.active_tool() == Tool::Text)
                {
                    canvas.hit_test_text(pt).cloned()
                } else {
                    None
                };
                (canvas.active_tool(), existing)
            };

            if let Some(item) = existing_text
                && let AnnotationKind::Text {
                    origin,
                    text,
                    font_family,
                    font_size,
                    ..
                } = item.kind
            {
                let color = item.style.primary_color();
                self.open_inline_text(
                    origin,
                    &text,
                    Some(item.id),
                    mods,
                    font_family,
                    font_size,
                    color,
                );
                return;
            }

            if active_tool == Tool::Text && !mods.command {
                let (font_family, font_size, color) = {
                    let canvas = self.ivars().canvas.borrow();
                    (
                        canvas.font_family().to_string(),
                        canvas.font_size(),
                        canvas.active_style().primary_color(),
                    )
                };
                let max_y = (self.bounds().size.height - font_size * 1.5).max(4.0);
                let origin = Point::new(pt.x, (pt.y - font_size * 0.55).clamp(4.0, max_y));
                self.open_inline_text(origin, "", None, mods, font_family, font_size, color);
                return;
            }

            self.ivars().is_dragging.set(true);
            self.ivars().last_drag_state.set((pt, pressure, mods));
            {
                let mut canvas = self.ivars().canvas.borrow_mut();
                canvas.pointer_down(pt, pressure, mods, now);
            }
            self.apply_cursor(event.modifierFlags());
            self.refresh();
        }

        #[unsafe(method(mouseDragged:))]
        fn __mouse_dragged(&self, event: &NSEvent) {
            if !self.ivars().is_dragging.get() {
                return;
            }
            let pt = self.event_point(event);
            let mods = modifiers_from_flags(event.modifierFlags());
            let pressure = event_pressure(event);
            self.ivars().last_drag_state.set((pt, pressure, mods));
            {
                let mut canvas = self.ivars().canvas.borrow_mut();
                canvas.pointer_drag(pt, pressure, mods);
            }
            self.refresh();
        }

        #[unsafe(method(mouseUp:))]
        fn __mouse_up(&self, event: &NSEvent) {
            if !self.ivars().is_dragging.get() {
                return;
            }
            self.ivars().is_dragging.set(false);
            let pt = self.event_point(event);
            let mods = modifiers_from_flags(event.modifierFlags());
            let pressure = event_pressure(event);
            let now = CACurrentMediaTime();
            {
                let mut canvas = self.ivars().canvas.borrow_mut();
                canvas.pointer_up(pt, pressure, mods, now);
            }
            self.apply_cursor(event.modifierFlags());
            self.refresh();
        }

        #[unsafe(method(flagsChanged:))]
        fn __flags_changed(&self, event: &NSEvent) {
            self.apply_cursor(event.modifierFlags());
            self.refresh();
        }

        #[unsafe(method(keyDown:))]
        fn __key_down(&self, event: &NSEvent) {
            if self.has_active_text_editor() {
                return;
            }

            let key_code = event.keyCode();
            let (key, ctrl, alt, shift, cmd) = shortcut_key_from_event(event);

            // Escape always exits annotation mode (when not editing inline text).
            if key == "\x1b" || key_code == 53 {
                (self.ivars().on_action)(AppAction::ExitAnnotate);
                return;
            }

            // Cmd+Z / Shift+Cmd+Z -> Undo / Redo.
            if cmd && !ctrl && !alt && key.eq_ignore_ascii_case("z") {
                let action = if shift {
                    AppAction::Redo
                } else {
                    AppAction::Undo
                };
                (self.ivars().on_action)(action);
                return;
            }

            // Backspace/Delete with an active selection deletes only the selected item.
            if !cmd && !ctrl && !alt && (key_code == 51 || key_code == 117) {
                let deleted = {
                    let mut canvas = self.ivars().canvas.borrow_mut();
                    canvas.delete_selected()
                };
                if deleted {
                    self.refresh();
                    return;
                }
            }

            // Match configured annotate shortcuts without holding any RefCell borrow across on_action.
            let matched_action = {
                let cfg = self.ivars().config.borrow();
                let sc = &cfg.shortcuts;
                if sc.tool_freehand.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Freehand))
                } else if sc.tool_highlighter.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Highlighter))
                } else if sc.tool_arrow.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Arrow))
                } else if sc.tool_rectangle.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Rectangle))
                } else if sc.tool_circle.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Circle))
                } else if sc.tool_text.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Text))
                } else if sc.tool_eraser.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectTool(Tool::Eraser))
                } else if sc.toggle_whiteboard.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::ToggleWhiteboard)
                } else if sc.color_1.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectFavoriteColor(0))
                } else if sc.color_2.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectFavoriteColor(1))
                } else if sc.color_3.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectFavoriteColor(2))
                } else if sc.color_4.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectFavoriteColor(3))
                } else if sc.color_5.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectFavoriteColor(4))
                } else if sc.color_gradient.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SelectGradientColor)
                } else if sc.line_width_down.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::StepLineWidth(-1.0))
                } else if sc.line_width_up.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::StepLineWidth(1.0))
                } else if sc.clear.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::ClearCanvas)
                } else if sc.save.matches_key(&key, ctrl, alt, shift, cmd) {
                    Some(AppAction::SaveScreenshot)
                } else if sc.shortcuts_hud.matches_key(&key, ctrl, alt, shift, cmd)
                    || ((key == "/" || key == "?")
                        && !ctrl
                        && !alt
                        && !cmd
                        && sc.shortcuts_hud == crate::config::ShortcutSpec::plain("/"))
                {
                    Some(AppAction::ToggleShortcutsHud)
                } else {
                    None
                }
            };

            if let Some(action) = matched_action {
                (self.ivars().on_action)(action);
            }
        }
    }
);

impl AnnotateView {
    pub fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        display_id: u32,
        canvas: Rc<RefCell<CanvasEngine>>,
        config: Rc<RefCell<AppConfig>>,
        on_action: ActionCallback,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AnnotateViewIvars {
            display_id,
            canvas,
            config,
            on_action,
            text_session: RefCell::new(None),
            is_dragging: Cell::new(false),
            last_drag_state: Cell::new((Point::ZERO, 1.0, Modifiers::default())),
            tracking_area: RefCell::new(None),
        });
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.update_tracking();
        view
    }

    pub fn display_id(&self) -> u32 {
        self.ivars().display_id
    }

    pub fn is_drawing(&self) -> bool {
        self.ivars().is_dragging.get()
    }

    pub fn finish_active_drag(&self) {
        if !self.ivars().is_dragging.replace(false) {
            return;
        }
        let (pt, pressure, mods) = self.ivars().last_drag_state.get();
        let now = CACurrentMediaTime();
        {
            let mut canvas = self.ivars().canvas.borrow_mut();
            canvas.pointer_up(pt, pressure, mods, now);
        }
        self.apply_cursor(NSEvent::modifierFlags_class());
        self.refresh();
    }

    pub fn refresh(&self) {
        self.setNeedsDisplay(true);
        if let Some(win) = self.window() {
            win.invalidateCursorRectsForView(self);
        }
    }

    pub fn update_tracking(&self) {
        let old = self.ivars().tracking_area.borrow_mut().take();
        if let Some(area) = old {
            self.removeTrackingArea(&area);
        }
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::CursorUpdate
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                self.bounds(),
                options,
                Some(self.as_super_any()),
                None,
            )
        };
        self.addTrackingArea(&area);
        *self.ivars().tracking_area.borrow_mut() = Some(area);
    }

    pub fn has_active_text_editor(&self) -> bool {
        self.ivars().text_session.borrow().is_some()
    }

    pub fn cancel_inline_text(&self) {
        let session = self.ivars().text_session.borrow_mut().take();
        let Some(session) = session else {
            return;
        };
        unsafe {
            session.field.setDelegate(None);
        }
        session.field.removeFromSuperview();
        if let Some(win) = self.window() {
            win.makeFirstResponder(Some(self));
        }
        self.refresh();
    }

    pub fn commit_inline_text(&self) {
        let session = self.ivars().text_session.borrow_mut().take();
        let Some(session) = session else {
            return;
        };
        let text = session.field.stringValue().to_string();
        unsafe {
            session.field.setDelegate(None);
        }
        session.field.removeFromSuperview();
        if let Some(win) = self.window() {
            win.makeFirstResponder(Some(self));
        }

        let bounds = measure_text_bounds(&text, &session.font_family, session.font_size);
        let now = CACurrentMediaTime();
        {
            let mut canvas = self.ivars().canvas.borrow_mut();
            if let Some(id) = session.editing_id {
                canvas.update_text(id, text, bounds);
            } else {
                canvas.add_text(session.origin, text, bounds, session.modifiers, now);
            }
        }
        self.refresh();
    }

    #[allow(clippy::too_many_arguments)]
    fn open_inline_text(
        &self,
        origin: Point,
        initial_text: &str,
        editing_id: Option<u64>,
        modifiers: Modifiers,
        font_family: String,
        font_size: f64,
        color: Rgba,
    ) {
        self.cancel_inline_text();

        let mtm = MainThreadMarker::from(self);
        let view_bounds = self.bounds();
        let measured = measure_text_bounds(initial_text, &font_family, font_size);
        let max_w = (view_bounds.size.width - origin.x - 16.0).max(100.0);
        let width = (measured.width + 24.0).max(180.0).min(max_w);
        let min_h = (font_size * 1.4).max(28.0);
        let height = (measured.height + 6.0).max(min_h);
        let field_rect = NSRect::new(
            NSPoint::new(origin.x - 2.0, origin.y),
            NSSize::new(width, height),
        );

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), field_rect);
        field.setBordered(false);
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setEditable(true);
        field.setSelectable(true);
        field.setUsesSingleLineMode(false);

        let ns_font = resolve_ns_font(&font_family, font_size);
        field.setFont(Some(&ns_font));

        let ns_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
            color.r,
            color.g,
            color.b,
            color.a.max(0.15),
        );
        field.setTextColor(Some(&ns_color));
        field.setStringValue(&NSString::from_str(initial_text));
        field.setPlaceholderString(Some(ns_string!("Type text…")));

        unsafe {
            field.setDelegate(Some(ProtocolObject::from_ref(self)));
        }

        let session = TextEditSession {
            field: field.clone(),
            origin,
            editing_id,
            modifiers,
            font_family,
            font_size,
        };
        *self.ivars().text_session.borrow_mut() = Some(session);

        self.addSubview(&field);
        if let Some(win) = self.window() {
            win.makeFirstResponder(Some(&field));
            if !initial_text.is_empty() {
                unsafe {
                    field.selectText(None);
                }
            }
        }
        self.refresh();
    }

    fn resize_active_text_field(&self) {
        let layout = {
            let borrow = self.ivars().text_session.borrow();
            borrow.as_ref().map(|session| {
                let text = session.field.stringValue().to_string();
                let measured = measure_text_bounds(&text, &session.font_family, session.font_size);
                (
                    session.field.clone(),
                    session.origin,
                    session.font_size,
                    measured,
                )
            })
        };
        let Some((field, origin, font_size, measured)) = layout else {
            return;
        };
        let view_bounds = self.bounds();
        let max_w = (view_bounds.size.width - origin.x - 16.0).max(100.0);
        let width = (measured.width + 28.0).max(180.0).min(max_w);
        let min_h = (font_size * 1.4).max(28.0);
        let height = (measured.height + 6.0).max(min_h);
        field.setFrame(NSRect::new(
            NSPoint::new(origin.x - 2.0, origin.y),
            NSSize::new(width, height),
        ));
    }

    fn as_super_any(&self) -> &AnyObject {
        let obj: &NSObject = self;
        obj
    }

    fn event_point(&self, event: &NSEvent) -> Point {
        let local = self.convertPoint_fromView(event.locationInWindow(), None);
        Point::new(local.x, local.y)
    }

    fn desired_cursor(&self, flags: NSEventModifierFlags) -> Retained<NSCursor> {
        if flags.contains(NSEventModifierFlags::Command) {
            if self.ivars().is_dragging.get() {
                NSCursor::closedHandCursor()
            } else {
                NSCursor::openHandCursor()
            }
        } else {
            let tool = self.ivars().canvas.borrow().active_tool();
            match tool {
                Tool::Text => NSCursor::IBeamCursor(),
                _ => NSCursor::crosshairCursor(),
            }
        }
    }

    fn apply_cursor(&self, flags: NSEventModifierFlags) {
        let cursor = self.desired_cursor(flags);
        cursor.set();
        if let Some(win) = self.window() {
            win.invalidateCursorRectsForView(self);
        }
    }
}

/// Renders the full active layer (optional Whiteboard backdrop, committed items, live preview,
/// and selection outline) into `ctx`.
pub fn draw_canvas_in_context(
    ctx: &CGContext,
    size: Size,
    canvas: &CanvasEngine,
    config: &AppConfig,
) {
    draw_canvas_in_context_filtered(ctx, size, canvas, config, None);
}

fn draw_canvas_in_context_filtered(
    ctx: &CGContext,
    size: Size,
    canvas: &CanvasEngine,
    config: &AppConfig,
    skip_item_id: Option<u64>,
) {
    if canvas.active_layer() == CanvasLayer::Whiteboard {
        let bg = config.whiteboard.background_color;
        let alpha = (bg.a * config.whiteboard.opacity).clamp(0.0, 1.0);
        CGContext::save_g_state(Some(ctx));
        CGContext::set_rgb_fill_color(Some(ctx), bg.r, bg.g, bg.b, alpha);
        CGContext::fill_rect(
            Some(ctx),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(size.width, size.height)),
        );
        CGContext::restore_g_state(Some(ctx));
    }

    let is_desktop = canvas.active_layer() == CanvasLayer::Desktop;
    for item in canvas.active_items() {
        if skip_item_id == Some(item.id) {
            continue;
        }
        draw_item(ctx, item, is_desktop);
    }
    if let Some(preview) = canvas.preview_item() {
        draw_item(ctx, preview, is_desktop);
    }

    if let Some(sel_id) = canvas.selected_id()
        && skip_item_id != Some(sel_id)
        && let Some(item) = canvas.active_items().iter().find(|it| it.id == sel_id)
    {
        draw_selection_box(ctx, item);
    }
}

fn draw_item(ctx: &CGContext, item: &AnnotationItem, is_desktop: bool) {
    let opacity = item.opacity.clamp(0.0, 1.0);
    if opacity <= 0.001 {
        return;
    }

    CGContext::save_g_state(Some(ctx));
    match &item.kind {
        AnnotationKind::Freehand { points } => {
            draw_freehand(ctx, points, item.style, item.line_width, opacity);
        }
        AnnotationKind::Highlighter { points } => {
            draw_highlighter(ctx, points, item.style, item.line_width, opacity);
        }
        AnnotationKind::Arrow { start, end } => {
            draw_arrow(ctx, *start, *end, item.style, item.line_width, opacity);
        }
        AnnotationKind::Rectangle { rect, filled } => {
            draw_shape(ctx, *rect, *filled, false, item.style, item.line_width, opacity);
        }
        AnnotationKind::Circle { rect, filled } => {
            draw_shape(ctx, *rect, *filled, true, item.style, item.line_width, opacity);
        }
        AnnotationKind::Text {
            origin,
            text,
            font_family,
            font_size,
            bounds,
        } => {
            draw_text(
                ctx,
                *origin,
                text,
                font_family,
                *font_size,
                *bounds,
                item.style,
                opacity,
                is_desktop,
            );
        }
    }
    CGContext::restore_g_state(Some(ctx));
}

fn draw_freehand(
    ctx: &CGContext,
    points: &[StrokePoint],
    style: StrokeStyle,
    line_width: f64,
    opacity: f64,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        let p = points[0];
        let d = pressure_width(line_width, p.pressure);
        let r = CGRect::new(
            CGPoint::new(p.x - d * 0.5, p.y - d * 0.5),
            CGSize::new(d, d),
        );
        let c = style.primary_color();
        CGContext::set_rgb_fill_color(Some(ctx), c.r, c.g, c.b, c.a * opacity);
        CGContext::fill_ellipse_in_rect(Some(ctx), r);
        return;
    }

    let has_pressure_variation = points.iter().any(|p| (p.pressure - 1.0).abs() > 0.02);
    CGContext::set_line_cap(Some(ctx), CGLineCap::Round);
    CGContext::set_line_join(Some(ctx), CGLineJoin::Round);

    if has_pressure_variation {
        draw_variable_pressure_freehand(ctx, points, style, line_width, opacity);
        return;
    }

    let smoothed = if points.len() > 3 {
        decimate_points(points, 1.25)
    } else {
        points.to_vec()
    };
    let pts: Vec<Point> = smoothed.iter().map(|p| p.to_point()).collect();
    if pts.len() < 2 {
        return;
    }

    CGContext::set_line_width(Some(ctx), line_width.max(0.5));
    CGContext::begin_path(Some(ctx));
    CGContext::move_to_point(Some(ctx), pts[0].x, pts[0].y);
    for (ctrl, end) in quadratic_midpoints(&pts) {
        CGContext::add_quad_curve_to_point(Some(ctx), ctrl.x, ctrl.y, end.x, end.y);
    }

    stroke_current_path(ctx, style, opacity, pts[0], pts[pts.len() - 1]);
}

fn draw_variable_pressure_freehand(
    ctx: &CGContext,
    points: &[StrokePoint],
    style: StrokeStyle,
    line_width: f64,
    opacity: f64,
) {
    let smoothed = if points.len() > 3 {
        decimate_points(points, 1.5)
    } else {
        points.to_vec()
    };
    if smoothed.len() < 2 {
        return;
    }

    let pts: Vec<Point> = smoothed.iter().map(|p| p.to_point()).collect();
    let segs = quadratic_midpoints(&pts);
    let total_segs = segs.len().max(1);
    let mut cur_pt = pts[0];
    let mut cur_pressure = smoothed[0].pressure;

    for (idx, &(ctrl, end)) in segs.iter().enumerate() {
        let next_pressure = if idx + 1 < smoothed.len() {
            if idx + 2 < smoothed.len() {
                (smoothed[idx + 1].pressure + smoothed[idx + 2].pressure) * 0.5
            } else {
                smoothed[idx + 1].pressure
            }
        } else {
            smoothed[smoothed.len() - 1].pressure
        };

        let steps = 3usize;
        let mut sub_prev = cur_pt;
        for s in 1..=steps {
            let u = s as f64 / steps as f64;
            let inv = 1.0 - u;
            let nx = inv * inv * cur_pt.x + 2.0 * inv * u * ctrl.x + u * u * end.x;
            let ny = inv * inv * cur_pt.y + 2.0 * inv * u * ctrl.y + u * u * end.y;
            let p = cur_pressure + (next_pressure - cur_pressure) * u;
            let w = pressure_width(line_width, p);

            let global_t = (idx as f64 + u) / total_segs as f64;
            let c = match style {
                StrokeStyle::Solid(c) => c,
                StrokeStyle::Gradient(c1, c2) => c1.lerp(c2, global_t),
            };
            CGContext::set_rgb_stroke_color(Some(ctx), c.r, c.g, c.b, c.a * opacity);
            CGContext::set_line_width(Some(ctx), w);
            CGContext::begin_path(Some(ctx));
            CGContext::move_to_point(Some(ctx), sub_prev.x, sub_prev.y);
            CGContext::add_line_to_point(Some(ctx), nx, ny);
            CGContext::stroke_path(Some(ctx));
            sub_prev = Point::new(nx, ny);
        }

        cur_pt = end;
        cur_pressure = next_pressure;
    }
}

fn draw_highlighter(
    ctx: &CGContext,
    points: &[Point],
    style: StrokeStyle,
    line_width: f64,
    opacity: f64,
) {
    if points.is_empty() {
        return;
    }
    CGContext::set_blend_mode(Some(ctx), CGBlendMode::Normal);
    if points.len() == 1 {
        let p = points[0];
        let r = CGRect::new(
            CGPoint::new(p.x - line_width * 0.5, p.y - line_width * 0.5),
            CGSize::new(line_width, line_width),
        );
        let c = style.primary_color();
        CGContext::set_rgb_fill_color(Some(ctx), c.r, c.g, c.b, c.a * opacity);
        CGContext::fill_ellipse_in_rect(Some(ctx), r);
        return;
    }

    CGContext::set_line_cap(Some(ctx), CGLineCap::Round);
    CGContext::set_line_join(Some(ctx), CGLineJoin::Round);
    CGContext::set_line_width(Some(ctx), line_width.max(4.0));
    CGContext::begin_path(Some(ctx));
    CGContext::move_to_point(Some(ctx), points[0].x, points[0].y);
    for (ctrl, end) in quadratic_midpoints(points) {
        CGContext::add_quad_curve_to_point(Some(ctx), ctrl.x, ctrl.y, end.x, end.y);
    }

    stroke_current_path(ctx, style, opacity, points[0], points[points.len() - 1]);
}

fn draw_arrow(
    ctx: &CGContext,
    start: Point,
    end: Point,
    style: StrokeStyle,
    line_width: f64,
    opacity: f64,
) {
    let dist = start.distance_to(end);
    if dist < 0.5 {
        return;
    }

    let (lw, rw) = arrowhead_vertices(start, end, line_width);
    let head_base = lw.midpoint(rw);
    let w = line_width.max(1.0);
    let r = w * 0.5;

    let draw_shaft_and_head = |ctx: &CGContext| {
        // Round tail dot at `start` + flat-ended shaft to `head_base` so thick short arrows
        // never protrude past the sharp arrowhead tip.
        CGContext::fill_ellipse_in_rect(
            Some(ctx),
            CGRect::new(CGPoint::new(start.x - r, start.y - r), CGSize::new(w, w)),
        );
        CGContext::set_line_width(Some(ctx), w);
        CGContext::set_line_cap(Some(ctx), CGLineCap::Butt);
        CGContext::set_line_join(Some(ctx), CGLineJoin::Round);
        CGContext::begin_path(Some(ctx));
        CGContext::move_to_point(Some(ctx), start.x, start.y);
        CGContext::add_line_to_point(Some(ctx), head_base.x, head_base.y);
        CGContext::stroke_path(Some(ctx));

        CGContext::begin_path(Some(ctx));
        CGContext::move_to_point(Some(ctx), end.x, end.y);
        CGContext::add_line_to_point(Some(ctx), lw.x, lw.y);
        CGContext::add_line_to_point(Some(ctx), rw.x, rw.y);
        CGContext::close_path(Some(ctx));
        CGContext::fill_path(Some(ctx));
    };

    match style {
        StrokeStyle::Solid(c) => {
            let alpha = (c.a * opacity).clamp(0.0, 1.0);
            let use_layer = alpha < 0.999;
            if use_layer {
                CGContext::set_alpha(Some(ctx), alpha);
                unsafe {
                    CGContext::begin_transparency_layer(Some(ctx), None);
                }
            }
            CGContext::set_rgb_stroke_color(Some(ctx), c.r, c.g, c.b, 1.0);
            CGContext::set_rgb_fill_color(Some(ctx), c.r, c.g, c.b, 1.0);
            draw_shaft_and_head(ctx);
            if use_layer {
                CGContext::end_transparency_layer(Some(ctx));
            }
        }
        StrokeStyle::Gradient(c1, c2) => {
            let theta = (end.y - start.y).atan2(end.x - start.x);
            let nx = -theta.sin();
            let ny = theta.cos();

            // Build a single non-overlapping rounded-tail, flat-ended shaft plus separate
            // arrowhead triangle so CGContext::clip never cancels opposing subpath windings.
            CGContext::begin_path(Some(ctx));
            const CAP_STEPS: usize = 16;
            for i in 0..=CAP_STEPS {
                let a = theta + std::f64::consts::FRAC_PI_2
                    + (i as f64 / CAP_STEPS as f64) * std::f64::consts::PI;
                let px = start.x + r * a.cos();
                let py = start.y + r * a.sin();
                if i == 0 {
                    CGContext::move_to_point(Some(ctx), px, py);
                } else {
                    CGContext::add_line_to_point(Some(ctx), px, py);
                }
            }
            CGContext::add_line_to_point(Some(ctx), head_base.x - nx * r, head_base.y - ny * r);
            CGContext::add_line_to_point(Some(ctx), head_base.x + nx * r, head_base.y + ny * r);
            CGContext::close_path(Some(ctx));

            CGContext::move_to_point(Some(ctx), end.x, end.y);
            CGContext::add_line_to_point(Some(ctx), lw.x, lw.y);
            CGContext::add_line_to_point(Some(ctx), rw.x, rw.y);
            CGContext::close_path(Some(ctx));

            CGContext::clip(Some(ctx));
            draw_linear_gradient(
                ctx,
                c1.with_alpha(c1.a * opacity),
                c2.with_alpha(c2.a * opacity),
                start,
                end,
            );
        }
    }
}

fn draw_shape(
    ctx: &CGContext,
    rect: Rect,
    filled: bool,
    is_circle: bool,
    style: StrokeStyle,
    line_width: f64,
    opacity: f64,
) {
    let r = rect.normalized();
    let cg_rect = CGRect::new(CGPoint::new(r.x, r.y), CGSize::new(r.width, r.height));
    let grad_p0 = Point::new(r.x, r.y);
    let grad_p1 = Point::new(r.right(), r.bottom());

    if filled {
        match style {
            StrokeStyle::Solid(c) => {
                CGContext::set_rgb_fill_color(Some(ctx), c.r, c.g, c.b, c.a * 0.25 * opacity);
                if is_circle {
                    CGContext::fill_ellipse_in_rect(Some(ctx), cg_rect);
                } else {
                    CGContext::fill_rect(Some(ctx), cg_rect);
                }
            }
            StrokeStyle::Gradient(c1, c2) => {
                CGContext::save_g_state(Some(ctx));
                CGContext::begin_path(Some(ctx));
                if is_circle {
                    CGContext::add_ellipse_in_rect(Some(ctx), cg_rect);
                } else {
                    CGContext::add_rect(Some(ctx), cg_rect);
                }
                CGContext::clip(Some(ctx));
                draw_linear_gradient(
                    ctx,
                    c1.with_alpha(c1.a * 0.25 * opacity),
                    c2.with_alpha(c2.a * 0.25 * opacity),
                    grad_p0,
                    grad_p1,
                );
                CGContext::restore_g_state(Some(ctx));
            }
        }
    }

    CGContext::set_line_width(Some(ctx), line_width.max(1.0));
    CGContext::set_line_join(Some(ctx), CGLineJoin::Round);
    CGContext::begin_path(Some(ctx));
    if is_circle {
        CGContext::add_ellipse_in_rect(Some(ctx), cg_rect);
    } else {
        CGContext::add_rect(Some(ctx), cg_rect);
    }

    stroke_current_path(ctx, style, opacity, grad_p0, grad_p1);
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    ctx: &CGContext,
    origin: Point,
    text: &str,
    font_family: &str,
    font_size: f64,
    bounds: Size,
    style: StrokeStyle,
    opacity: f64,
    is_desktop: bool,
) {
    if text.is_empty() {
        return;
    }

    let ns_font = resolve_ns_font(font_family, font_size);
    let ct_font: &CTFont = ns_font.as_ref();
    let ascent = unsafe { ct_font.ascent() };
    let descent = unsafe { ct_font.descent() };
    let leading = unsafe { ct_font.leading() };
    let line_height = (ascent + descent + leading.max(2.0)).max(font_size * 1.2);

    if is_desktop {
        let shadow = CGColor::new_generic_rgb(0.0, 0.0, 0.0, 0.65 * opacity);
        CGContext::set_shadow_with_color(Some(ctx), CGSize::new(0.0, 0.0), 4.0, Some(&shadow));
    }

    for (idx, line_str) in text.split('\n').enumerate() {
        if line_str.is_empty() {
            continue;
        }
        let baseline_y = origin.y + ascent + (idx as f64) * line_height;
        CGContext::save_g_state(Some(ctx));
        CGContext::translate_ctm(Some(ctx), origin.x, baseline_y);
        CGContext::scale_ctm(Some(ctx), 1.0, -1.0);
        CGContext::set_text_matrix(
            Some(ctx),
            CGAffineTransform {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                tx: 0.0,
                ty: 0.0,
            },
        );
        CGContext::set_text_position(Some(ctx), 0.0, 0.0);

        match style {
            StrokeStyle::Solid(c) => {
                let cg_color = CGColor::new_generic_rgb(c.r, c.g, c.b, c.a * opacity);
                if let Some(ct_line) = make_ct_line(line_str, ct_font, &cg_color) {
                    CGContext::set_text_drawing_mode(Some(ctx), CGTextDrawingMode::Fill);
                    unsafe {
                        ct_line.draw(ctx);
                    }
                }
            }
            StrokeStyle::Gradient(c1, c2) => {
                if is_desktop {
                    let dark_base = CGColor::new_generic_rgb(0.0, 0.0, 0.0, 0.35 * opacity);
                    if let Some(shadow_line) = make_ct_line(line_str, ct_font, &dark_base) {
                        CGContext::set_text_drawing_mode(Some(ctx), CGTextDrawingMode::Fill);
                        unsafe {
                            shadow_line.draw(ctx);
                        }
                    }
                    CGContext::set_text_position(Some(ctx), 0.0, 0.0);
                }
                let white = CGColor::new_generic_rgb(1.0, 1.0, 1.0, 1.0);
                if let Some(ct_line) = make_ct_line(line_str, ct_font, &white) {
                    let line_w = unsafe {
                        ct_line.typographic_bounds(ptr::null_mut(), ptr::null_mut(), ptr::null_mut())
                    }
                    .max(bounds.width)
                    .max(1.0);
                    CGContext::set_text_drawing_mode(Some(ctx), CGTextDrawingMode::Clip);
                    unsafe {
                        ct_line.draw(ctx);
                    }
                    draw_linear_gradient(
                        ctx,
                        c1.with_alpha(c1.a * opacity),
                        c2.with_alpha(c2.a * opacity),
                        Point::new(0.0, ascent),
                        Point::new(line_w, -descent),
                    );
                }
            }
        }

        CGContext::restore_g_state(Some(ctx));
    }
}

fn draw_selection_box(ctx: &CGContext, item: &AnnotationItem) {
    let r = item.bounding_rect().inset(-6.0, -6.0);
    let cg_rect = CGRect::new(CGPoint::new(r.x, r.y), CGSize::new(r.width, r.height));

    CGContext::save_g_state(Some(ctx));
    let dash: [CGFloat; 2] = [5.0, 4.0];
    unsafe {
        CGContext::set_line_dash(Some(ctx), 0.0, dash.as_ptr(), dash.len());
    }
    CGContext::set_line_width(Some(ctx), 1.5);
    CGContext::set_rgb_stroke_color(Some(ctx), 0.04, 0.52, 1.0, 0.95);
    CGContext::stroke_rect(Some(ctx), cg_rect);

    unsafe {
        CGContext::set_line_dash(Some(ctx), 0.0, ptr::null(), 0);
    }
    let handle_r = 3.0;
    let corners = [
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.x, r.bottom()),
        Point::new(r.right(), r.bottom()),
    ];
    for c in corners {
        let hr = CGRect::new(
            CGPoint::new(c.x - handle_r, c.y - handle_r),
            CGSize::new(handle_r * 2.0, handle_r * 2.0),
        );
        CGContext::set_rgb_fill_color(Some(ctx), 1.0, 1.0, 1.0, 1.0);
        CGContext::fill_ellipse_in_rect(Some(ctx), hr);
        CGContext::set_rgb_stroke_color(Some(ctx), 0.04, 0.52, 1.0, 1.0);
        CGContext::set_line_width(Some(ctx), 1.25);
        CGContext::stroke_ellipse_in_rect(Some(ctx), hr);
    }
    CGContext::restore_g_state(Some(ctx));
}

fn stroke_current_path(
    ctx: &CGContext,
    style: StrokeStyle,
    opacity: f64,
    p0: Point,
    p1: Point,
) {
    match style {
        StrokeStyle::Solid(c) => {
            CGContext::set_rgb_stroke_color(Some(ctx), c.r, c.g, c.b, c.a * opacity);
            CGContext::stroke_path(Some(ctx));
        }
        StrokeStyle::Gradient(c1, c2) => {
            CGContext::replace_path_with_stroked_path(Some(ctx));
            let bbox = CGContext::path_bounding_box(Some(ctx));
            CGContext::clip(Some(ctx));
            let (g0, g1) = if p0.distance_to(p1) >= 2.0 {
                (p0, p1)
            } else {
                (
                    Point::new(bbox.origin.x, bbox.origin.y),
                    Point::new(bbox.origin.x + bbox.size.width, bbox.origin.y + bbox.size.height),
                )
            };
            draw_linear_gradient(
                ctx,
                c1.with_alpha(c1.a * opacity),
                c2.with_alpha(c2.a * opacity),
                g0,
                g1,
            );
        }
    }
}

fn draw_linear_gradient(ctx: &CGContext, c1: Rgba, c2: Rgba, p0: Point, p1: Point) {
    let Some(space) = srgb_color_space() else {
        return;
    };
    let components: [CGFloat; 8] = [c1.r, c1.g, c1.b, c1.a, c2.r, c2.g, c2.b, c2.a];
    let locations: [CGFloat; 2] = [0.0, 1.0];
    let Some(gradient) = (unsafe {
        CGGradient::with_color_components(Some(&space), components.as_ptr(), locations.as_ptr(), 2)
    }) else {
        return;
    };
    let opts = CGGradientDrawingOptions::DrawsBeforeStartLocation
        | CGGradientDrawingOptions::DrawsAfterEndLocation;
    CGContext::draw_linear_gradient(
        Some(ctx),
        Some(&gradient),
        CGPoint::new(p0.x, p0.y),
        CGPoint::new(p1.x, p1.y),
        opts,
    );
}

fn srgb_color_space() -> Option<CFRetained<CGColorSpace>> {
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).or_else(CGColorSpace::new_device_rgb)
}

fn resolve_ns_font(family: &str, size: f64) -> Retained<NSFont> {
    let clamped = size.clamp(8.0, 144.0);
    let trimmed = family.trim();
    if trimmed.eq_ignore_ascii_case("SF Pro")
        || trimmed.eq_ignore_ascii_case(".AppleSystemUIFont")
        || trimmed.eq_ignore_ascii_case("System")
    {
        return NSFont::systemFontOfSize(clamped);
    }
    if trimmed.eq_ignore_ascii_case("SF Mono") {
        return NSFont::monospacedSystemFontOfSize_weight(clamped, unsafe { NSFontWeightRegular });
    }
    let ns_name = NSString::from_str(trimmed);
    NSFont::fontWithName_size(&ns_name, clamped).unwrap_or_else(|| NSFont::systemFontOfSize(clamped))
}

fn make_ct_line(text: &str, font: &CTFont, color: &CGColor) -> Option<CFRetained<CTLine>> {
    let cf_str = CFString::from_str(text);
    let keys: [&CFString; 2] = unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
    let font_cf: &CFType = font.as_ref();
    let color_cf: &CFType = color.as_ref();
    let values: [&CFType; 2] = [font_cf, color_cf];
    let attrs = CFDictionary::from_slices(&keys, &values);
    let attr_str = unsafe { CFAttributedString::new(None, Some(&cf_str), Some(attrs.as_ref())) }?;
    Some(unsafe { CTLine::with_attributed_string(&attr_str) })
}

fn measure_text_bounds(text: &str, font_family: &str, font_size: f64) -> Size {
    let ns_font = resolve_ns_font(font_family, font_size);
    let ct_font: &CTFont = ns_font.as_ref();
    let ascent = unsafe { ct_font.ascent() };
    let descent = unsafe { ct_font.descent() };
    let leading = unsafe { ct_font.leading() };
    let line_height = (ascent + descent + leading.max(2.0)).max(font_size * 1.2);
    let white = CGColor::new_generic_rgb(1.0, 1.0, 1.0, 1.0);

    let mut max_w = 0.0f64;
    let mut lines = 0usize;
    for line_str in text.split('\n') {
        lines += 1;
        if !line_str.is_empty()
            && let Some(ct_line) = make_ct_line(line_str, ct_font, &white)
        {
            let w = unsafe {
                ct_line.typographic_bounds(ptr::null_mut(), ptr::null_mut(), ptr::null_mut())
            };
            max_w = max_w.max(w);
        }
    }
    Size::new(max_w.max(24.0), (lines.max(1) as f64) * line_height)
}

pub(crate) fn shortcut_key_from_event(event: &NSEvent) -> (String, bool, bool, bool, bool) {
    let flags = event.modifierFlags();
    let ctrl = flags.contains(NSEventModifierFlags::Control);
    let alt = flags.contains(NSEventModifierFlags::Option);
    let shift = flags.contains(NSEventModifierFlags::Shift);
    let cmd = flags.contains(NSEventModifierFlags::Command);
    let key_code = event.keyCode();
    let raw_chars = event
        .charactersIgnoringModifiers()
        .map(|s| s.to_string())
        .unwrap_or_default();

    (
        shortcut_key_from_parts(key_code, &raw_chars, shift),
        ctrl,
        alt,
        shift,
        cmd,
    )
}

fn shortcut_key_from_parts(key_code: u16, chars_ignoring_modifiers: &str, shift: bool) -> String {
    match key_code {
        53 => "\x1b".to_string(),
        51 => "Backspace".to_string(),
        117 => "Delete".to_string(),
        36 | 76 => "Return".to_string(),
        48 => "Tab".to_string(),
        49 => "Space".to_string(),
        126 => "Up".to_string(),
        125 => "Down".to_string(),
        123 => "Left".to_string(),
        124 => "Right".to_string(),
        122 => "F1".to_string(),
        120 => "F2".to_string(),
        99 => "F3".to_string(),
        118 => "F4".to_string(),
        96 => "F5".to_string(),
        97 => "F6".to_string(),
        98 => "F7".to_string(),
        100 => "F8".to_string(),
        101 => "F9".to_string(),
        109 => "F10".to_string(),
        103 => "F11".to_string(),
        111 => "F12".to_string(),
        105 => "F13".to_string(),
        107 => "F14".to_string(),
        113 => "F15".to_string(),
        106 => "F16".to_string(),
        64 => "F17".to_string(),
        79 => "F18".to_string(),
        80 => "F19".to_string(),
        90 => "F20".to_string(),
        _ => {
            if shift && let Some(base) = ansi_unshifted_symbol(key_code) {
                return base.to_string();
            }
            if let Some(ch) = chars_ignoring_modifiers.chars().next() {
                if ch.is_control() {
                    if let Some(base) = ansi_unshifted_symbol(key_code) {
                        return base.to_string();
                    }
                } else if ch == ' ' {
                    return "Space".to_string();
                }
            }
            chars_ignoring_modifiers.to_string()
        }
    }
}

fn ansi_unshifted_symbol(key_code: u16) -> Option<&'static str> {
    match key_code {
        29 => Some("0"),
        18 => Some("1"),
        19 => Some("2"),
        20 => Some("3"),
        21 => Some("4"),
        23 => Some("5"),
        22 => Some("6"),
        26 => Some("7"),
        28 => Some("8"),
        25 => Some("9"),
        24 => Some("="),
        27 => Some("-"),
        33 => Some("["),
        30 => Some("]"),
        41 => Some(";"),
        39 => Some("'"),
        43 => Some(","),
        47 => Some("."),
        44 => Some("/"),
        42 => Some("\\"),
        50 => Some("`"),
        _ => None,
    }
}

fn modifiers_from_flags(flags: NSEventModifierFlags) -> Modifiers {
    Modifiers {
        shift: flags.contains(NSEventModifierFlags::Shift),
        option: flags.contains(NSEventModifierFlags::Option),
        control: flags.contains(NSEventModifierFlags::Control),
        command: flags.contains(NSEventModifierFlags::Command),
    }
}

fn event_pressure(event: &NSEvent) -> f64 {
    let p = event.pressure() as f64;
    if !p.is_finite() || p <= 0.0 {
        1.0
    } else {
        p.clamp(0.05, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextGetData, CGImageAlphaInfo};

    fn with_flipped_bitmap_ctx(w: usize, h: usize, f: impl FnOnce(&CGContext)) -> Vec<u8> {
        let space = srgb_color_space().expect("sRGB color space");
        let bytes_per_row = w * 4;
        let mut buf = vec![0u8; bytes_per_row * h];
        let ctx = unsafe {
            CGBitmapContextCreate(
                buf.as_mut_ptr().cast(),
                w,
                h,
                8,
                bytes_per_row,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }
        .expect("bitmap context");

        CGContext::translate_ctm(Some(&ctx), 0.0, h as f64);
        CGContext::scale_ctm(Some(&ctx), 1.0, -1.0);
        f(&ctx);
        let _ = CGBitmapContextGetData(Some(&ctx));
        buf
    }

    #[test]
    fn draws_all_annotation_kinds_and_whiteboard_into_cgcontext() {
        let mut cfg = AppConfig::default();
        cfg.whiteboard.background_color = Rgba::rgb(0.95, 0.96, 0.98);
        cfg.whiteboard.opacity = 1.0;

        let mut engine = CanvasEngine::new(&cfg);
        let m = Modifiers::default();

        // 1. Freehand variable pressure
        engine.set_tool(Tool::Freehand);
        engine.pointer_down(Point::new(20.0, 20.0), 0.25, m, 1.0);
        engine.pointer_drag(Point::new(60.0, 45.0), 0.7, m);
        engine.pointer_drag(Point::new(110.0, 30.0), 1.0, m);
        engine.pointer_up(Point::new(140.0, 60.0), 0.5, m, 1.1);

        // 2. Gradient Highlighter
        engine.select_gradient_color();
        engine.set_tool(Tool::Highlighter);
        engine.pointer_down(Point::new(20.0, 100.0), 1.0, m, 2.0);
        engine.pointer_drag(Point::new(160.0, 100.0), 1.0, m);
        engine.pointer_up(Point::new(200.0, 100.0), 1.0, m, 2.1);

        // 3. Solid Arrow + Gradient Arrow
        engine.select_favorite_color(0);
        engine.set_tool(Tool::Arrow);
        engine.pointer_down(Point::new(30.0, 150.0), 1.0, m, 3.0);
        engine.pointer_up(Point::new(180.0, 190.0), 1.0, m, 3.1);

        engine.select_gradient_color();
        engine.pointer_down(Point::new(30.0, 210.0), 1.0, m, 3.2);
        engine.pointer_up(Point::new(180.0, 220.0), 1.0, m, 3.3);

        // 4. Filled Rectangle & Circle + selection
        let opt = Modifiers {
            option: true,
            ..Default::default()
        };
        engine.select_favorite_color(1);
        engine.set_tool(Tool::Rectangle);
        engine.pointer_down(Point::new(220.0, 20.0), 1.0, opt, 4.0);
        engine.pointer_up(Point::new(300.0, 90.0), 1.0, opt, 4.1);

        engine.select_gradient_color();
        engine.set_tool(Tool::Circle);
        engine.pointer_down(Point::new(220.0, 110.0), 1.0, opt, 4.2);
        engine.pointer_up(Point::new(300.0, 190.0), 1.0, opt, 4.3);

        // 5. Text with ASCII, CJK, and emoji
        engine.select_favorite_color(2);
        engine.add_text(
            Point::new(40.0, 235.0),
            "CueMark 标注 🎯".to_string(),
            Size::new(200.0, 32.0),
            m,
            5.0,
        );

        // Select an item to verify selection box drawing
        let cmd = Modifiers {
            command: true,
            ..Default::default()
        };
        engine.pointer_down(Point::new(250.0, 50.0), 1.0, cmd, 5.5);
        engine.pointer_up(Point::new(250.0, 50.0), 1.0, cmd, 5.6);

        let desktop_pixels = with_flipped_bitmap_ctx(340, 280, |ctx| {
            draw_canvas_in_context(ctx, Size::new(340.0, 280.0), &engine, &cfg);
        });
        assert!(desktop_pixels.iter().any(|&b| b != 0));

        // Whiteboard layer should fill backdrop even with zero items
        engine.toggle_whiteboard();
        let wb_pixels = with_flipped_bitmap_ctx(100, 100, |ctx| {
            draw_canvas_in_context(ctx, Size::new(100.0, 100.0), &engine, &cfg);
        });
        // Alpha byte of top-left pixel must be 255
        assert_eq!(wb_pixels[3], 255);
        assert!(wb_pixels[0] > 200);
    }

    #[test]
    fn resolves_sf_pro_and_sf_mono_without_helvetica_fallback() {
        let sf_pro = resolve_ns_font("SF Pro", 24.0);
        assert_ne!(sf_pro.fontName().to_string(), "Helvetica");

        let sf_mono = resolve_ns_font("SF Mono", 24.0);
        let mono_name = sf_mono.fontName().to_string();
        assert_ne!(mono_name, "Helvetica");
        assert!(mono_name.contains("Mono"));
    }

    #[test]
    fn key_mapping_matches_f_keys_arrows_and_shifted_symbols() {
        use crate::config::ShortcutSpec;

        assert_eq!(shortcut_key_from_parts(96, "\u{F708}", false), "F5");
        assert_eq!(shortcut_key_from_parts(126, "\u{F700}", false), "Up");
        assert_eq!(shortcut_key_from_parts(18, "!", true), "1");
        assert_eq!(shortcut_key_from_parts(44, "?", true), "/");
        assert_eq!(shortcut_key_from_parts(33, "{", true), "[");
        assert_eq!(shortcut_key_from_parts(36, "\r", false), "Return");

        let spec_f5 = ShortcutSpec::plain("F5");
        assert!(spec_f5.matches_key(
            &shortcut_key_from_parts(96, "\u{F708}", false),
            false,
            false,
            false,
            false
        ));
        let spec_shift_1 = ShortcutSpec::new("1", false, false, true, false);
        assert!(spec_shift_1.matches_key(
            &shortcut_key_from_parts(18, "!", true),
            false,
            false,
            true,
            false
        ));
    }
}
