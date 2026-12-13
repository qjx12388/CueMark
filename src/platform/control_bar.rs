use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameVibrantDark, NSApplication, NSButton,
    NSCellImagePosition, NSColor, NSControl, NSEvent, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration,
    NSImageSymbolScale, NSResponder, NSTextAlignment, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::{ns_string, NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{kCAGradientLayerAxial, CAGradientLayer, CALayer, CATransaction};

use crate::actions::{ActionCallback, AppAction};
use crate::canvas::{CanvasEngine, CanvasLayer, ColorSlot, Tool};
use crate::config::{AppConfig, ShortcutSpec, ShortcutsConfig};
use crate::geometry::{Rect, Rgba};
use crate::platform::annotate_view::shortcut_key_from_event;
use crate::platform::overlay_window::{create_overlay_panel, OverlayPanel};

const BAR_WIDTH: f64 = 755.0;
const BAR_HEIGHT: f64 = 44.0;
const BAR_CORNER_RADIUS: f64 = 16.0;

const HUD_WIDTH: f64 = 700.0;
const HUD_HEIGHT: f64 = 462.0;
const HUD_CORNER_RADIUS: f64 = 16.0;

const TAG_TOOL_FREEHAND: isize = 1;
const TAG_TOOL_HIGHLIGHTER: isize = 2;
const TAG_TOOL_ARROW: isize = 3;
const TAG_TOOL_RECTANGLE: isize = 4;
const TAG_TOOL_CIRCLE: isize = 5;
const TAG_TOOL_TEXT: isize = 6;
const TAG_TOOL_ERASER: isize = 7;

const TAG_COLOR_BASE: isize = 10; // 10..=14
const TAG_COLOR_GRADIENT: isize = 15;

const TAG_WIDTH_DOWN: isize = 20;
const TAG_WIDTH_UP: isize = 21;
const TAG_AUTO_ERASE: isize = 22;
const TAG_WHITEBOARD: isize = 23;
const TAG_UNDO: isize = 24;
const TAG_REDO: isize = 25;
const TAG_CLEAR: isize = 26;
const TAG_SAVE: isize = 27;
const TAG_CLOSE: isize = 28;

struct ControlBarSurfaceIvars {
    config: Rc<RefCell<AppConfig>>,
    display_frame: Cell<Rect>,
    on_action: ActionCallback,
    drag_start_mouse: Cell<NSPoint>,
    drag_start_origin: Cell<NSPoint>,
    dragging: Cell<bool>,
    did_drag: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CueMarkControlBarSurface"]
    #[ivars = ControlBarSurfaceIvars]
    struct ControlBarSurface;

    impl ControlBarSurface {
        #[unsafe(method(isFlipped))]
        fn __is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn __accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn __mouse_down(&self, _event: &NSEvent) {
            let Some(win) = self.window() else {
                return;
            };
            self.ivars().drag_start_mouse.set(NSEvent::mouseLocation());
            self.ivars().drag_start_origin.set(win.frame().origin);
            self.ivars().dragging.set(true);
            self.ivars().did_drag.set(false);
        }

        #[unsafe(method(mouseDragged:))]
        fn __mouse_dragged(&self, _event: &NSEvent) {
            if !self.ivars().dragging.get() {
                return;
            }
            let Some(win) = self.window() else {
                return;
            };
            let start_mouse = self.ivars().drag_start_mouse.get();
            let start_origin = self.ivars().drag_start_origin.get();
            let cur = NSEvent::mouseLocation();
            let dx = cur.x - start_mouse.x;
            let dy = cur.y - start_mouse.y;
            if dx.hypot(dy) > 2.0 {
                self.ivars().did_drag.set(true);
            }

            let df = self.ivars().display_frame.get();
            let win_size = win.frame().size;
            let clamped = clamp_origin_to_display(
                start_origin.x + dx,
                start_origin.y + dy,
                win_size.width,
                win_size.height,
                df,
            );
            win.setFrameOrigin(clamped);
        }

        #[unsafe(method(mouseUp:))]
        fn __mouse_up(&self, _event: &NSEvent) {
            let was_dragged = self.ivars().did_drag.get();
            self.ivars().dragging.set(false);
            self.ivars().did_drag.set(false);
            if !was_dragged {
                return;
            }
            let Some(win) = self.window() else {
                return;
            };
            let origin = win.frame().origin;
            let next_cfg = {
                let mut cfg = self.ivars().config.borrow_mut();
                cfg.annotate.control_bar_origin = Some((origin.x, origin.y));
                cfg.clone()
            };
            (self.ivars().on_action)(AppAction::ConfigChanged(next_cfg));
        }

        #[unsafe(method(onControlClicked:))]
        fn __on_control_clicked(&self, sender: &NSControl) {
            let tag = sender.tag();
            let action = match tag {
                TAG_TOOL_FREEHAND => Some(AppAction::SelectTool(Tool::Freehand)),
                TAG_TOOL_HIGHLIGHTER => Some(AppAction::SelectTool(Tool::Highlighter)),
                TAG_TOOL_ARROW => Some(AppAction::SelectTool(Tool::Arrow)),
                TAG_TOOL_RECTANGLE => Some(AppAction::SelectTool(Tool::Rectangle)),
                TAG_TOOL_CIRCLE => Some(AppAction::SelectTool(Tool::Circle)),
                TAG_TOOL_TEXT => Some(AppAction::SelectTool(Tool::Text)),
                TAG_TOOL_ERASER => Some(AppAction::SelectTool(Tool::Eraser)),
                t if (TAG_COLOR_BASE..TAG_COLOR_BASE + 5).contains(&t) => {
                    Some(AppAction::SelectFavoriteColor((t - TAG_COLOR_BASE) as usize))
                }
                TAG_COLOR_GRADIENT => Some(AppAction::SelectGradientColor),
                TAG_WIDTH_DOWN => Some(AppAction::StepLineWidth(-1.0)),
                TAG_WIDTH_UP => Some(AppAction::StepLineWidth(1.0)),
                TAG_AUTO_ERASE => Some(AppAction::ToggleAutoErase),
                TAG_WHITEBOARD => Some(AppAction::ToggleWhiteboard),
                TAG_UNDO => Some(AppAction::Undo),
                TAG_REDO => Some(AppAction::Redo),
                TAG_CLEAR => Some(AppAction::ClearCanvas),
                TAG_SAVE => Some(AppAction::SaveScreenshot),
                TAG_CLOSE => Some(AppAction::ExitAnnotate),
                _ => None,
            };
            if let Some(act) = action {
                (self.ivars().on_action)(act);
            }
        }
    }
);

pub struct ControlBarController {
    panel: Retained<OverlayPanel>,
    surface: Retained<ControlBarSurface>,
    config_cache: Rc<RefCell<AppConfig>>,
    tool_buttons: [(Tool, Retained<NSButton>); 7],
    color_buttons: [Retained<NSButton>; 5],
    gradient_button: Retained<NSButton>,
    gradient_layer: Retained<CAGradientLayer>,
    width_label: Retained<NSTextField>,
    auto_erase_button: Retained<NSButton>,
    whiteboard_button: Retained<NSButton>,
    undo_button: Retained<NSButton>,
    redo_button: Retained<NSButton>,
}

impl ControlBarController {
    pub fn new(mtm: MainThreadMarker, config: &AppConfig, on_action: ActionCallback) -> Self {
        let initial_rect = Rect::new(100.0, 100.0, BAR_WIDTH, BAR_HEIGHT);
        let panel = create_overlay_panel(mtm, initial_rect, 5, true);
        // Never steal key focus away from the annotation canvas / inline text editor.
        panel.set_accepts_key(false);
        panel.setHasShadow(true);

        let root_bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BAR_WIDTH, BAR_HEIGHT));
        let root = NSView::initWithFrame(NSView::alloc(mtm), root_bounds);
        root.setWantsLayer(true);
        if let Some(layer) = root.layer() {
            layer.setCornerRadius(BAR_CORNER_RADIUS);
            layer.setMasksToBounds(true);
            let border = cg_rgba(Rgba::new(1.0, 1.0, 1.0, 0.18));
            layer.setBorderWidth(1.0);
            layer.setBorderColor(Some(&border));
        }

        let effect = make_hud_visual_effect(mtm, root_bounds);
        root.addSubview(&effect);

        let config_cache = Rc::new(RefCell::new(config.clone()));
        let surface_alloc = ControlBarSurface::alloc(mtm).set_ivars(ControlBarSurfaceIvars {
            config: Rc::clone(&config_cache),
            display_frame: Cell::new(Rect::new(0.0, 0.0, 1440.0, 900.0)),
            on_action,
            drag_start_mouse: Cell::new(NSPoint::new(0.0, 0.0)),
            drag_start_origin: Cell::new(NSPoint::new(0.0, 0.0)),
            dragging: Cell::new(false),
            did_drag: Cell::new(false),
        });
        let surface: Retained<ControlBarSurface> =
            unsafe { msg_send![super(surface_alloc), initWithFrame: root_bounds] };
        root.addSubview(&surface);

        let target: &AnyObject = &surface;
        let mut x = 12.0;
        let btn_y = (BAR_HEIGHT - 28.0) * 0.5;

        let tool_specs = [
            (Tool::Freehand, "pencil", "Pen (F)", TAG_TOOL_FREEHAND),
            (Tool::Highlighter, "highlighter", "Highlighter (H)", TAG_TOOL_HIGHLIGHTER),
            (Tool::Arrow, "arrow.up.right", "Arrow (A)", TAG_TOOL_ARROW),
            (Tool::Rectangle, "rectangle", "Rectangle (R)", TAG_TOOL_RECTANGLE),
            (Tool::Circle, "circle", "Circle (C)", TAG_TOOL_CIRCLE),
            (Tool::Text, "textformat", "Text (T)", TAG_TOOL_TEXT),
            (Tool::Eraser, "eraser", "Eraser (E)", TAG_TOOL_ERASER),
        ];

        let mut tool_buttons_vec = Vec::with_capacity(7);
        for (idx, &(tool, symbol, tip, tag)) in tool_specs.iter().enumerate() {
            let btn = make_symbol_button(
                mtm,
                NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
                symbol,
                tip,
                tag,
                target,
                14.0,
            );
            surface.addSubview(&btn);
            tool_buttons_vec.push((tool, btn));
            x += 28.0;
            if idx + 1 < tool_specs.len() {
                x += 2.0;
            }
        }
        let tool_buttons: [(Tool, Retained<NSButton>); 7] =
            tool_buttons_vec.try_into().expect("7 tool buttons");

        x = add_divider(mtm, &surface, x);

        let swatch_y = (BAR_HEIGHT - 22.0) * 0.5;
        let mut color_vec = Vec::with_capacity(5);
        for i in 0..5 {
            let tip = format!("Color {} ({})", i + 1, i + 1);
            let btn = make_swatch_button(
                mtm,
                NSRect::new(NSPoint::new(x, swatch_y), NSSize::new(22.0, 22.0)),
                &tip,
                TAG_COLOR_BASE + i as isize,
                target,
            );
            if let Some(layer) = btn.layer() {
                let c = cg_rgba(config.annotate.favorite_colors[i]);
                layer.setBackgroundColor(Some(&c));
            }
            surface.addSubview(&btn);
            color_vec.push(btn);
            x += 22.0 + 4.0;
        }
        let color_buttons: [Retained<NSButton>; 5] = color_vec.try_into().expect("5 color buttons");

        let gradient_button = make_swatch_button(
            mtm,
            NSRect::new(NSPoint::new(x, swatch_y), NSSize::new(22.0, 22.0)),
            "Gradient (6)",
            TAG_COLOR_GRADIENT,
            target,
        );
        let gradient_layer = CAGradientLayer::new();
        gradient_layer.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(22.0, 22.0)));
        gradient_layer.setCornerRadius(11.0);
        gradient_layer.setStartPoint(CGPoint::new(0.0, 0.0));
        gradient_layer.setEndPoint(CGPoint::new(1.0, 1.0));
        gradient_layer.setType(unsafe { kCAGradientLayerAxial });
        if let Some((c1, c2)) = config.annotate.gradient_palettes.first().copied() {
            set_gradient_layer_colors(&gradient_layer, c1, c2);
        }
        if let Some(layer) = gradient_button.layer() {
            layer.addSublayer(&gradient_layer);
        }
        surface.addSubview(&gradient_button);
        x += 22.0;

        x = add_divider(mtm, &surface, x);

        let width_down = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y + 2.0), NSSize::new(24.0, 24.0)),
            "minus",
            "Decrease Width ([)",
            TAG_WIDTH_DOWN,
            target,
            12.0,
        );
        surface.addSubview(&width_down);
        x += 24.0;

        let width_label = make_hud_label(
            mtm,
            NSRect::new(NSPoint::new(x, (BAR_HEIGHT - 16.0) * 0.5), NSSize::new(34.0, 16.0)),
            &format!("{:.0}pt", config.annotate.line_width),
            NSFont::monospacedDigitSystemFontOfSize_weight(11.5, unsafe { NSFontWeightMedium }),
            NSColor::whiteColor(),
            NSTextAlignment::Center,
        );
        surface.addSubview(&width_label);
        x += 34.0;

        let width_up = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y + 2.0), NSSize::new(24.0, 24.0)),
            "plus",
            "Increase Width (])",
            TAG_WIDTH_UP,
            target,
            12.0,
        );
        surface.addSubview(&width_up);
        x += 24.0;

        x = add_divider(mtm, &surface, x);

        let auto_erase_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "timer",
            "Auto-Erase Strokes (Hold ⌃ to invert)",
            TAG_AUTO_ERASE,
            target,
            14.0,
        );
        surface.addSubview(&auto_erase_button);
        x += 30.0;

        let whiteboard_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "rectangle.inset.filled",
            "Toggle Whiteboard (W)",
            TAG_WHITEBOARD,
            target,
            14.0,
        );
        surface.addSubview(&whiteboard_button);
        x += 28.0;

        x = add_divider(mtm, &surface, x);

        let undo_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "arrow.uturn.backward",
            "Undo (⌘Z)",
            TAG_UNDO,
            target,
            13.5,
        );
        surface.addSubview(&undo_button);
        x += 30.0;

        let redo_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "arrow.uturn.forward",
            "Redo (⇧⌘Z)",
            TAG_REDO,
            target,
            13.5,
        );
        surface.addSubview(&redo_button);
        x += 30.0;

        let clear_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "trash",
            "Clear Canvas (⌫)",
            TAG_CLEAR,
            target,
            13.5,
        );
        surface.addSubview(&clear_button);
        x += 28.0;

        x = add_divider(mtm, &surface, x);

        let save_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "camera",
            "Save Annotated Screenshot (S)",
            TAG_SAVE,
            target,
            13.5,
        );
        surface.addSubview(&save_button);
        x += 30.0;

        let close_button = make_symbol_button(
            mtm,
            NSRect::new(NSPoint::new(x, btn_y), NSSize::new(28.0, 28.0)),
            "xmark",
            "Exit Annotate (⎋)",
            TAG_CLOSE,
            target,
            13.0,
        );
        surface.addSubview(&close_button);

        panel.setContentView(Some(&root));

        Self {
            panel,
            surface,
            config_cache,
            tool_buttons,
            color_buttons,
            gradient_button,
            gradient_layer,
            width_label,
            auto_erase_button,
            whiteboard_button,
            undo_button,
            redo_button,
        }
    }

    pub fn show_on_screen(&self, display_frame: Rect, config: &AppConfig) {
        *self.config_cache.borrow_mut() = config.clone();
        self.surface.ivars().display_frame.set(display_frame);

        let origin = match config.annotate.control_bar_origin {
            Some((sx, sy)) => {
                clamp_origin_to_display(sx, sy, BAR_WIDTH, BAR_HEIGHT, display_frame)
            }
            None => {
                let cx = display_frame.x + (display_frame.width - BAR_WIDTH) * 0.5;
                let cy = display_frame.y + 48.0;
                clamp_origin_to_display(cx, cy, BAR_WIDTH, BAR_HEIGHT, display_frame)
            }
        };
        self.panel.setFrame_display(
            NSRect::new(origin, NSSize::new(BAR_WIDTH, BAR_HEIGHT)),
            true,
        );
        self.panel.setAlphaValue(1.0);
        self.panel.setIgnoresMouseEvents(false);
        self.panel.orderFront(None);
        self.panel.invalidateShadow();
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn sync_state(&self, canvas: &CanvasEngine, config: &AppConfig) {
        *self.config_cache.borrow_mut() = config.clone();

        CATransaction::begin();
        CATransaction::setDisableActions(true);

        let active_tool = canvas.active_tool();
        for (tool, btn) in &self.tool_buttons {
            set_button_active_style(btn, *tool == active_tool, true);
        }

        let active_slot = canvas.active_color_slot();
        for (i, btn) in self.color_buttons.iter().enumerate() {
            let selected = active_slot == ColorSlot::Favorite(i);
            let color = config.annotate.favorite_colors[i];
            if let Some(layer) = btn.layer() {
                let bg = cg_rgba(color);
                layer.setBackgroundColor(Some(&bg));
                apply_swatch_ring(&layer, selected);
            }
        }

        let grad_selected = active_slot == ColorSlot::Gradient;
        let palettes = &config.annotate.gradient_palettes;
        if let Some(&(c1, c2)) = palettes
            .get(canvas.gradient_index())
            .or_else(|| palettes.first())
        {
            set_gradient_layer_colors(&self.gradient_layer, c1, c2);
        }
        if let Some(layer) = self.gradient_button.layer() {
            apply_swatch_ring(&layer, grad_selected);
        }

        self.width_label
            .setStringValue(&NSString::from_str(&format!("{:.0}pt", canvas.line_width())));

        set_button_active_style(&self.auto_erase_button, canvas.auto_erase(), true);
        set_button_active_style(
            &self.whiteboard_button,
            canvas.active_layer() == CanvasLayer::Whiteboard,
            true,
        );
        set_button_active_style(&self.undo_button, false, canvas.can_undo());
        set_button_active_style(&self.redo_button, false, canvas.can_redo());

        CATransaction::commit();
    }

    pub fn set_drawing_dimmed(&self, dimmed: bool) {
        if !self.is_visible() {
            return;
        }
        self.panel.setAlphaValue(if dimmed { 0.16 } else { 1.0 });
        self.panel.setIgnoresMouseEvents(dimmed);
    }
}

#[derive(Clone, Copy)]
enum HudBinding {
    GlobalAnnotate,
    GlobalAnnotateNoControls,
    GlobalCursorHighlight,
    GlobalSpotlight,
    GlobalZoom,
    SessionSizeUp,
    SessionSizeDown,
    SessionZoomIn,
    SessionZoomOut,
    SessionFullScreenZoom,
    ToolFreehand,
    ToolHighlighter,
    ToolArrow,
    ToolRectangle,
    ToolCircle,
    ToolText,
    ToolEraser,
    ToggleWhiteboard,
    ColorsFavorites,
    ColorGradient,
    LineWidthRange,
    Clear,
    Save,
    ShortcutsHud,
}

impl HudBinding {
    fn label(self, s: &ShortcutsConfig) -> String {
        match self {
            Self::GlobalAnnotate => s.annotate.display_label(),
            Self::GlobalAnnotateNoControls => s.annotate_no_controls.display_label(),
            Self::GlobalCursorHighlight => s.cursor_highlight.display_label(),
            Self::GlobalSpotlight => s.spotlight.display_label(),
            Self::GlobalZoom => s.zoom.display_label(),
            Self::SessionSizeUp => s.size_up.display_label(),
            Self::SessionSizeDown => s.size_down.display_label(),
            Self::SessionZoomIn => s.zoom_in.display_label(),
            Self::SessionZoomOut => s.zoom_out.display_label(),
            Self::SessionFullScreenZoom => s.toggle_fullscreen_zoom.display_label(),
            Self::ToolFreehand => s.tool_freehand.display_label(),
            Self::ToolHighlighter => s.tool_highlighter.display_label(),
            Self::ToolArrow => s.tool_arrow.display_label(),
            Self::ToolRectangle => s.tool_rectangle.display_label(),
            Self::ToolCircle => s.tool_circle.display_label(),
            Self::ToolText => s.tool_text.display_label(),
            Self::ToolEraser => s.tool_eraser.display_label(),
            Self::ToggleWhiteboard => s.toggle_whiteboard.display_label(),
            Self::ColorsFavorites => format!(
                "{}–{}",
                s.color_1.display_label(),
                s.color_5.display_label()
            ),
            Self::ColorGradient => s.color_gradient.display_label(),
            Self::LineWidthRange => format!(
                "{} / {}",
                s.line_width_down.display_label(),
                s.line_width_up.display_label()
            ),
            Self::Clear => s.clear.display_label(),
            Self::Save => s.save.display_label(),
            Self::ShortcutsHud => s.shortcuts_hud.display_label(),
        }
    }
}

pub struct ShortcutsHudController {
    panel: Retained<OverlayPanel>,
    root: Retained<ShortcutsHudView>,
    subtitle: Retained<NSTextField>,
    dynamic_badges: Vec<(HudBinding, Retained<NSTextField>)>,
}

impl ShortcutsHudController {
    pub fn new(mtm: MainThreadMarker, shortcuts: &ShortcutsConfig) -> Self {
        let panel = create_overlay_panel(
            mtm,
            Rect::new(100.0, 100.0, HUD_WIDTH, HUD_HEIGHT),
            5,
            true,
        );
        panel.set_accepts_key(false);
        panel.setHasShadow(true);

        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(HUD_WIDTH, HUD_HEIGHT));
        let root = ShortcutsHudView::new(mtm, bounds, shortcuts.clone());
        root.setWantsLayer(true);
        if let Some(layer) = root.layer() {
            layer.setCornerRadius(HUD_CORNER_RADIUS);
            layer.setMasksToBounds(true);
            let border = cg_rgba(Rgba::new(1.0, 1.0, 1.0, 0.18));
            layer.setBorderWidth(1.0);
            layer.setBorderColor(Some(&border));
        }

        let effect = make_hud_visual_effect(mtm, bounds);
        root.addSubview(&effect);

        let title = make_hud_label(
            mtm,
            NSRect::new(NSPoint::new(24.0, 18.0), NSSize::new(360.0, 22.0)),
            "CueMark Keyboard Shortcuts",
            NSFont::boldSystemFontOfSize(15.0),
            NSColor::whiteColor(),
            NSTextAlignment::Left,
        );
        root.addSubview(&title);

        let subtitle = make_hud_label(
            mtm,
            NSRect::new(
                NSPoint::new(HUD_WIDTH - 280.0, 21.0),
                NSSize::new(256.0, 16.0),
            ),
            &hud_subtitle_text(shortcuts),
            NSFont::systemFontOfSize(11.5),
            NSColor::secondaryLabelColor(),
            NSTextAlignment::Right,
        );
        root.addSubview(&subtitle);

        let mut dynamic_badges = Vec::new();
        let left_x = 24.0;
        let right_x = HUD_WIDTH * 0.5 + 12.0;
        let col_w = HUD_WIDTH * 0.5 - 36.0;

        // Left column: Global, Cursor Session, Live Modifiers
        let mut ly = 56.0;
        ly = add_hud_section(
            mtm,
            &root,
            left_x,
            ly,
            col_w,
            "GLOBAL",
            &[
                ("Annotate Screen", Some(HudBinding::GlobalAnnotate), ""),
                (
                    "Annotate Without Controls",
                    Some(HudBinding::GlobalAnnotateNoControls),
                    "",
                ),
                ("Cursor Highlight", Some(HudBinding::GlobalCursorHighlight), ""),
                ("Spotlight", Some(HudBinding::GlobalSpotlight), ""),
                ("Zoom", Some(HudBinding::GlobalZoom), ""),
            ],
            shortcuts,
            &mut dynamic_badges,
        );

        ly += 14.0;
        ly = add_hud_section(
            mtm,
            &root,
            left_x,
            ly,
            col_w,
            "CURSOR SESSION",
            &[
                ("Increase Active Size", Some(HudBinding::SessionSizeUp), ""),
                ("Decrease Active Size", Some(HudBinding::SessionSizeDown), ""),
                ("Zoom In", Some(HudBinding::SessionZoomIn), ""),
                ("Zoom Out", Some(HudBinding::SessionZoomOut), ""),
                (
                    "Toggle Full-Screen Zoom",
                    Some(HudBinding::SessionFullScreenZoom),
                    "",
                ),
            ],
            shortcuts,
            &mut dynamic_badges,
        );

        ly += 14.0;
        let _ = add_hud_section(
            mtm,
            &root,
            left_x,
            ly,
            col_w,
            "LIVE MODIFIERS",
            &[
                ("Straight Line / 15° / Square", None, "⇧"),
                ("Fill Rectangle / Circle", None, "⌥"),
                ("Invert Auto-Erase", None, "⌃"),
                ("Select / Move / Delete", None, "⌘"),
                ("Pass-Through While Held", None, "Hold Fn"),
            ],
            shortcuts,
            &mut dynamic_badges,
        );

        // Right column: Annotate Tools & Actions
        let mut ry = 56.0;
        ry = add_hud_section(
            mtm,
            &root,
            right_x,
            ry,
            col_w,
            "ANNOTATE TOOLS",
            &[
                ("Pen", Some(HudBinding::ToolFreehand), ""),
                ("Highlighter", Some(HudBinding::ToolHighlighter), ""),
                ("Arrow", Some(HudBinding::ToolArrow), ""),
                ("Rectangle", Some(HudBinding::ToolRectangle), ""),
                ("Circle", Some(HudBinding::ToolCircle), ""),
                ("Text", Some(HudBinding::ToolText), ""),
                ("Eraser", Some(HudBinding::ToolEraser), ""),
                ("Whiteboard", Some(HudBinding::ToggleWhiteboard), ""),
            ],
            shortcuts,
            &mut dynamic_badges,
        );

        ry += 14.0;
        let _ = add_hud_section(
            mtm,
            &root,
            right_x,
            ry,
            col_w,
            "COLORS & ACTIONS",
            &[
                ("Favorite Colors", Some(HudBinding::ColorsFavorites), ""),
                ("Gradient Color", Some(HudBinding::ColorGradient), ""),
                ("Line Width − / +", Some(HudBinding::LineWidthRange), ""),
                ("Undo / Redo", None, "⌘Z / ⇧⌘Z"),
                ("Clear Canvas", Some(HudBinding::Clear), ""),
                ("Save Screenshot", Some(HudBinding::Save), ""),
                ("Shortcuts Cheat Sheet", Some(HudBinding::ShortcutsHud), ""),
                ("Exit Annotate", None, "⎋"),
            ],
            shortcuts,
            &mut dynamic_badges,
        );

        panel.setContentView(Some(&root));

        Self {
            panel,
            root,
            subtitle,
            dynamic_badges,
        }
    }

    pub fn show_on_screen(&self, display_frame: Rect, shortcuts: &ShortcutsConfig) {
        self.show_on_screen_with_focus(display_frame, shortcuts, false);
    }

    pub fn show_on_screen_with_focus(
        &self,
        display_frame: Rect,
        shortcuts: &ShortcutsConfig,
        take_key_focus: bool,
    ) {
        self.sync_shortcuts(shortcuts);
        let x = display_frame.x + (display_frame.width - HUD_WIDTH) * 0.5;
        let y = display_frame.y + (display_frame.height - HUD_HEIGHT) * 0.5;
        let clamped = clamp_origin_to_display(x, y, HUD_WIDTH, HUD_HEIGHT, display_frame);
        self.panel.setFrame_display(
            NSRect::new(clamped, NSSize::new(HUD_WIDTH, HUD_HEIGHT)),
            true,
        );
        self.panel.setIgnoresMouseEvents(false);
        self.panel.set_accepts_key(take_key_focus);
        if take_key_focus {
            let mtm = MainThreadMarker::from(&*self.panel);
            let app = NSApplication::sharedApplication(mtm);
            if app.respondsToSelector(sel!(activate)) {
                app.activate();
            } else {
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
            }
            self.panel.makeKeyAndOrderFront(None);
            self.panel.makeFirstResponder(Some(&self.root));
        } else {
            self.panel.orderFront(None);
        }
        self.panel.invalidateShadow();
    }

    pub fn hide(&self) {
        self.panel.set_accepts_key(false);
        self.panel.orderOut(None);
    }

    pub fn toggle(&self, display_frame: Rect, shortcuts: &ShortcutsConfig) {
        self.toggle_with_focus(display_frame, shortcuts, false);
    }

    pub fn toggle_with_focus(
        &self,
        display_frame: Rect,
        shortcuts: &ShortcutsConfig,
        take_key_focus: bool,
    ) {
        if self.is_visible() {
            self.hide();
        } else {
            self.show_on_screen_with_focus(display_frame, shortcuts, take_key_focus);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn sync_shortcuts(&self, shortcuts: &ShortcutsConfig) {
        *self.root.ivars().shortcuts.borrow_mut() = shortcuts.clone();
        self.subtitle
            .setStringValue(&NSString::from_str(&hud_subtitle_text(shortcuts)));
        for (binding, badge) in &self.dynamic_badges {
            let text = binding.label(shortcuts);
            badge.setStringValue(&NSString::from_str(&text));
        }
    }
}

struct ShortcutsHudViewIvars {
    shortcuts: RefCell<ShortcutsConfig>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CueMarkShortcutsHudView"]
    #[ivars = ShortcutsHudViewIvars]
    struct ShortcutsHudView;

    impl ShortcutsHudView {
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

        #[unsafe(method(mouseDown:))]
        fn __mouse_down(&self, _event: &NSEvent) {
            if let Some(win) = self.window() {
                win.orderOut(None);
            }
        }

        #[unsafe(method(keyDown:))]
        fn __key_down(&self, event: &NSEvent) {
            let key_code = event.keyCode();
            let (key, ctrl, alt, shift, cmd) = shortcut_key_from_event(event);
            let dismiss = {
                let sc = self.ivars().shortcuts.borrow();
                key_code == 53
                    || key == "\x1b"
                    || sc.shortcuts_hud.matches_key(&key, ctrl, alt, shift, cmd)
                    || ((key == "/" || key == "?")
                        && !ctrl
                        && !alt
                        && !cmd
                        && sc.shortcuts_hud == ShortcutSpec::plain("/"))
            };
            if dismiss && let Some(win) = self.window() {
                win.orderOut(None);
            }
        }
    }
);

impl ShortcutsHudView {
    fn new(mtm: MainThreadMarker, frame: NSRect, shortcuts: ShortcutsConfig) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ShortcutsHudViewIvars {
            shortcuts: RefCell::new(shortcuts),
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

fn hud_subtitle_text(shortcuts: &ShortcutsConfig) -> String {
    format!(
        "Press {}, ⎋, or click to close",
        shortcuts.shortcuts_hud.display_label()
    )
}

#[allow(clippy::too_many_arguments)]
fn add_hud_section(
    mtm: MainThreadMarker,
    parent: &NSView,
    x: f64,
    mut y: f64,
    width: f64,
    heading: &str,
    rows: &[(&str, Option<HudBinding>, &str)],
    shortcuts: &ShortcutsConfig,
    badges_out: &mut Vec<(HudBinding, Retained<NSTextField>)>,
) -> f64 {
    let header = make_hud_label(
        mtm,
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, 14.0)),
        heading,
        NSFont::systemFontOfSize_weight(10.5, unsafe { NSFontWeightSemibold }),
        NSColor::secondaryLabelColor(),
        NSTextAlignment::Left,
    );
    parent.addSubview(&header);
    y += 18.0;

    for &(title, binding, static_key) in rows {
        let row_h = 20.0;
        let badge_w = 82.0;
        let label = make_hud_label(
            mtm,
            NSRect::new(
                NSPoint::new(x, y + 2.0),
                NSSize::new(width - badge_w - 8.0, 16.0),
            ),
            title,
            NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightRegular }),
            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.90),
            NSTextAlignment::Left,
        );
        parent.addSubview(&label);

        let key_text = match binding {
            Some(b) => b.label(shortcuts),
            None => static_key.to_string(),
        };
        let badge = make_hud_label(
            mtm,
            NSRect::new(
                NSPoint::new(x + width - badge_w, y + 1.0),
                NSSize::new(badge_w, 18.0),
            ),
            &key_text,
            NSFont::monospacedSystemFontOfSize_weight(11.0, unsafe { NSFontWeightMedium }),
            NSColor::whiteColor(),
            NSTextAlignment::Center,
        );
        badge.setWantsLayer(true);
        if let Some(layer) = badge.layer() {
            layer.setCornerRadius(5.0);
            let bg = cg_rgba(Rgba::new(1.0, 1.0, 1.0, 0.14));
            layer.setBackgroundColor(Some(&bg));
        }
        parent.addSubview(&badge);
        if let Some(b) = binding {
            badges_out.push((b, badge));
        }

        y += row_h;
    }

    y
}

fn clamp_origin_to_display(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    display_frame: Rect,
) -> NSPoint {
    let min_x = display_frame.x + 8.0;
    let max_x = (display_frame.right() - width - 8.0).max(min_x);
    let min_y = display_frame.y + 8.0;
    let max_y = (display_frame.bottom() - height - 8.0).max(min_y);
    NSPoint::new(x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

fn make_hud_visual_effect(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSVisualEffectView> {
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::Active);
    if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameVibrantDark }) {
        effect.setAppearance(Some(&dark));
    }
    effect
}

fn make_symbol_button(
    mtm: MainThreadMarker,
    frame: NSRect,
    symbol_name: &str,
    tooltip: &str,
    tag: isize,
    target: &AnyObject,
    point_size: CGFloat,
) -> Retained<NSButton> {
    let btn = NSButton::initWithFrame(NSButton::alloc(mtm), frame);
    btn.setTitle(ns_string!(""));
    btn.setBordered(false);
    btn.setImagePosition(NSCellImagePosition::ImageOnly);
    btn.setWantsLayer(true);
    if let Some(layer) = btn.layer() {
        layer.setCornerRadius(8.0);
    }

    let sym = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol_name),
        Some(&NSString::from_str(tooltip)),
    )
    .or_else(|| {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(ns_string!("circle"), None)
    });

    if let Some(img) = sym {
        let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
            point_size,
            unsafe { NSFontWeightMedium },
            NSImageSymbolScale::Medium,
        );
        let configured = img.imageWithSymbolConfiguration(&cfg).unwrap_or(img);
        btn.setImage(Some(&configured));
    }

    btn.setContentTintColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        1.0, 1.0, 1.0, 0.84,
    )));
    btn.setToolTip(Some(&NSString::from_str(tooltip)));
    btn.setTag(tag);
    unsafe {
        btn.setTarget(Some(target));
        btn.setAction(Some(sel!(onControlClicked:)));
    }
    btn
}

fn make_swatch_button(
    mtm: MainThreadMarker,
    frame: NSRect,
    tooltip: &str,
    tag: isize,
    target: &AnyObject,
) -> Retained<NSButton> {
    let btn = NSButton::initWithFrame(NSButton::alloc(mtm), frame);
    btn.setTitle(ns_string!(""));
    btn.setBordered(false);
    btn.setWantsLayer(true);
    if let Some(layer) = btn.layer() {
        layer.setCornerRadius(frame.size.width * 0.5);
        layer.setMasksToBounds(true);
        apply_swatch_ring(&layer, false);
    }
    btn.setToolTip(Some(&NSString::from_str(tooltip)));
    btn.setTag(tag);
    unsafe {
        btn.setTarget(Some(target));
        btn.setAction(Some(sel!(onControlClicked:)));
    }
    btn
}

fn make_hud_label(
    mtm: MainThreadMarker,
    frame: NSRect,
    text: &str,
    font: Retained<NSFont>,
    color: Retained<NSColor>,
    alignment: NSTextAlignment,
) -> Retained<NSTextField> {
    let label = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame);
    label.setBordered(false);
    label.setBezeled(false);
    label.setDrawsBackground(false);
    label.setEditable(false);
    label.setSelectable(false);
    label.setFont(Some(&font));
    label.setTextColor(Some(&color));
    label.setAlignment(alignment);
    label.setStringValue(&NSString::from_str(text));
    label
}

fn add_divider(mtm: MainThreadMarker, parent: &NSView, x: f64) -> f64 {
    let div_x = x + 8.0;
    let div = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::new(div_x, (BAR_HEIGHT - 20.0) * 0.5),
            NSSize::new(1.0, 20.0),
        ),
    );
    div.setWantsLayer(true);
    if let Some(layer) = div.layer() {
        let c = cg_rgba(Rgba::new(1.0, 1.0, 1.0, 0.16));
        layer.setBackgroundColor(Some(&c));
    }
    parent.addSubview(&div);
    x + 17.0
}

fn set_button_active_style(btn: &NSButton, active: bool, enabled: bool) {
    btn.setEnabled(enabled);
    if !enabled {
        btn.setContentTintColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            1.0, 1.0, 1.0, 0.30,
        )));
        if let Some(layer) = btn.layer() {
            let clear = cg_rgba(Rgba::TRANSPARENT);
            layer.setBackgroundColor(Some(&clear));
        }
        return;
    }

    if active {
        btn.setContentTintColor(Some(&NSColor::whiteColor()));
        if let Some(layer) = btn.layer() {
            let bg = cg_rgba(Rgba::new(0.04, 0.52, 1.0, 0.48));
            layer.setBackgroundColor(Some(&bg));
        }
    } else {
        btn.setContentTintColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            1.0, 1.0, 1.0, 0.84,
        )));
        if let Some(layer) = btn.layer() {
            let clear = cg_rgba(Rgba::TRANSPARENT);
            layer.setBackgroundColor(Some(&clear));
        }
    }
}

fn apply_swatch_ring(layer: &CALayer, selected: bool) {
    if selected {
        let white = cg_rgba(Rgba::WHITE);
        layer.setBorderWidth(2.5);
        layer.setBorderColor(Some(&white));
    } else {
        let subtle = cg_rgba(Rgba::new(1.0, 1.0, 1.0, 0.35));
        layer.setBorderWidth(1.0);
        layer.setBorderColor(Some(&subtle));
    }
}

fn set_gradient_layer_colors(layer: &CAGradientLayer, c1: Rgba, c2: Rgba) {
    let cg1 = cg_rgba(c1);
    let cg2 = cg_rgba(c2);
    let o1: &AnyObject = cg1.as_ref();
    let o2: &AnyObject = cg2.as_ref();
    let arr = NSArray::from_slice(&[o1, o2]);
    unsafe {
        layer.setColors(Some(&arr));
    }
}

fn cg_rgba(c: Rgba) -> CFRetained<CGColor> {
    CGColor::new_generic_rgb(c.r, c.g, c.b, c.a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_origin_keeps_bar_within_display_margins() {
        let display = Rect::new(1920.0, 0.0, 1440.0, 900.0);
        let low = clamp_origin_to_display(1800.0, -50.0, BAR_WIDTH, BAR_HEIGHT, display);
        assert_eq!(low.x, 1928.0);
        assert_eq!(low.y, 8.0);

        let high = clamp_origin_to_display(5000.0, 2000.0, BAR_WIDTH, BAR_HEIGHT, display);
        assert_eq!(high.x, 1920.0 + 1440.0 - BAR_WIDTH - 8.0);
        assert_eq!(high.y, 900.0 - BAR_HEIGHT - 8.0);
    }

    #[test]
    fn hud_bindings_reflect_shortcuts_config() {
        let sc = ShortcutsConfig::default();
        assert_eq!(HudBinding::GlobalAnnotate.label(&sc), "⌃A");
        assert_eq!(HudBinding::ColorsFavorites.label(&sc), "1–5");
        assert_eq!(HudBinding::LineWidthRange.label(&sc), "[ / ]");
        assert_eq!(HudBinding::Clear.label(&sc), "⌫");
    }
}
