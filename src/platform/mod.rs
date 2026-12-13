pub mod annotate_view;
pub mod control_bar;
pub mod cursor_overlay;
pub mod menu_bar;
pub mod overlay_window;
pub mod screen_capture;
pub mod settings_window;
pub mod zoom_overlay;

use crate::actions::{ActionCallback, AppAction};
use crate::canvas::{CanvasEngine, CanvasLayer, ColorSlot};
use crate::config::{AnnotateMode, AppConfig, HoldKey, ShortcutsConfig};
use crate::cursor_state::{CursorToolsState, MouseButton};
use crate::geometry::{Point, Rect};
use crate::hotkeys::HotkeyManager;
use crate::permissions;
use annotate_view::{AnnotateView, draw_canvas_in_context};
use block2::RcBlock;
use control_bar::{ControlBarController, ShortcutsHudController};
use core::ptr::NonNull;
use cursor_overlay::{CursorHighlightOverlayController, SpotlightOverlayController};
use menu_bar::{AppMenuState, MenuBarController};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameVibrantDark, NSApplication,
    NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationDidChangeScreenParametersNotification,
    NSColor, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSFont, NSFontWeightMedium,
    NSTextAlignment, NSTextField, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSOperationQueue, NSPoint,
    NSRect, NSSize, NSString, NSTimer,
};
use objc2_quartz_core::CACurrentMediaTime;
use overlay_window::{OverlayPanel, active_screen_index, create_overlay_panel, display_frames};
use screen_capture::LiveScreenCapturer;
use settings_window::SettingsWindowController;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use zoom_overlay::ZoomOverlayController;

const IDLE_POLL_INTERVAL_SECS: f64 = 0.05;
const ACTIVE_TICK_INTERVAL_SECS: f64 = 1.0 / 60.0;
const TOAST_DURATION_SECS: f64 = 2.2;
const ANNOTATE_LEVEL_OFFSET: isize = 2;
const NX_DEVICERALTKEYMASK: usize = 0x0000_0040;

#[derive(Debug, Clone, Copy, PartialEq)]
struct CanvasSyncSnapshot {
    layer: CanvasLayer,
    tool: crate::canvas::Tool,
    color_slot: ColorSlot,
    gradient_index: usize,
    line_width_tenths: i64,
    auto_erase: bool,
    can_undo: bool,
    can_redo: bool,
    active_items_len: usize,
}

impl CanvasSyncSnapshot {
    fn capture(canvas: &CanvasEngine) -> Self {
        Self {
            layer: canvas.active_layer(),
            tool: canvas.active_tool(),
            color_slot: canvas.active_color_slot(),
            gradient_index: canvas.gradient_index(),
            line_width_tenths: (canvas.line_width() * 10.0).round() as i64,
            auto_erase: canvas.auto_erase(),
            can_undo: canvas.can_undo(),
            can_redo: canvas.can_redo(),
            active_items_len: canvas.active_items().len(),
        }
    }
}

struct AnnotateSurface {
    frame: Rect,
    panel: Retained<OverlayPanel>,
    view: Retained<AnnotateView>,
}

struct ToastOverlay {
    panel: Retained<OverlayPanel>,
    effect: Retained<NSVisualEffectView>,
    label: Retained<NSTextField>,
    expires_at: f64,
    visible: bool,
}

impl ToastOverlay {
    fn new(mtm: MainThreadMarker) -> Self {
        let initial = Rect::new(100.0, 100.0, 320.0, 38.0);
        let panel = create_overlay_panel(mtm, initial, 6, false);
        panel.setHasShadow(true);

        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(320.0, 38.0));
        let root = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        root.setWantsLayer(true);
        if let Some(layer) = root.layer() {
            layer.setCornerRadius(12.0);
            layer.setMasksToBounds(true);
            let border = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.18).CGColor();
            layer.setBorderWidth(1.0);
            layer.setBorderColor(Some(&border));
        }

        let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
        effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameVibrantDark }) {
            effect.setAppearance(Some(&dark));
        }
        root.addSubview(&effect);

        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        label.setFrame(NSRect::new(NSPoint::new(14.0, 9.0), NSSize::new(292.0, 20.0)));
        label.setAlignment(NSTextAlignment::Center);
        label.setFont(Some(&NSFont::systemFontOfSize_weight(12.5, unsafe {
            NSFontWeightMedium
        })));
        label.setTextColor(Some(&NSColor::whiteColor()));
        root.addSubview(&label);

        panel.setContentView(Some(&root));

        Self {
            panel,
            effect,
            label,
            expires_at: 0.0,
            visible: false,
        }
    }

    fn show(&mut self, display_frame: Rect, message: &str, now: f64) {
        let width = ((message.chars().count() as f64) * 7.6 + 44.0)
            .clamp(190.0, (display_frame.width - 40.0).max(200.0));
        let height = 38.0;
        let x = display_frame.x + (display_frame.width - width) * 0.5;
        let y = display_frame.y + display_frame.height - 96.0;
        let clamped_y = y.clamp(
            display_frame.y + 12.0,
            (display_frame.bottom() - height - 12.0).max(display_frame.y + 12.0),
        );

        self.panel.setFrame_display(
            NSRect::new(NSPoint::new(x, clamped_y), NSSize::new(width, height)),
            true,
        );
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(width, height));
        if let Some(content) = self.panel.contentView() {
            content.setFrame(bounds);
        }
        self.effect.setFrame(bounds);
        self.label.setFrame(NSRect::new(
            NSPoint::new(14.0, 9.0),
            NSSize::new((width - 28.0).max(40.0), 20.0),
        ));
        self.label.setStringValue(&NSString::from_str(message));
        self.expires_at = now + TOAST_DURATION_SECS;
        self.panel.orderFrontRegardless();
        self.panel.invalidateShadow();
        self.visible = true;
    }

    fn hide(&mut self) {
        if self.visible {
            self.panel.orderOut(None);
            self.visible = false;
        }
    }
}

struct TimerController {
    timer: Option<Retained<NSTimer>>,
    fast_mode: bool,
}

pub struct AppController {
    mtm: MainThreadMarker,
    config: Rc<RefCell<AppConfig>>,
    canvas: Rc<RefCell<CanvasEngine>>,
    cursor_state: RefCell<CursorToolsState>,

    annotating: Cell<bool>,
    controls_visible: Cell<bool>,
    hold_key_down: Cell<bool>,
    pass_through: Cell<bool>,
    annotating_display_id: Cell<Option<u32>>,
    last_canvas_snapshot: Cell<Option<CanvasSyncSnapshot>>,

    last_displays: RefCell<Vec<(u32, Rect, f64)>>,
    annotate_panels: RefCell<Vec<AnnotateSurface>>,

    hotkeys: RefCell<Option<HotkeyManager>>,
    capturer: RefCell<LiveScreenCapturer>,
    spotlight_overlay: RefCell<SpotlightOverlayController>,
    cursor_overlay: RefCell<CursorHighlightOverlayController>,
    zoom_overlay: RefCell<ZoomOverlayController>,
    menu_bar: RefCell<Option<MenuBarController>>,
    control_bar: RefCell<Option<ControlBarController>>,
    shortcuts_hud: RefCell<Option<ShortcutsHudController>>,
    settings_window: RefCell<Option<SettingsWindowController>>,
    toast: RefCell<Option<ToastOverlay>>,

    timer: RefCell<TimerController>,
    global_monitor: RefCell<Option<Retained<AnyObject>>>,
    local_monitor: RefCell<Option<Retained<AnyObject>>>,
    screen_observer: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,

    action_queue: RefCell<VecDeque<AppAction>>,
    draining_actions: Cell<bool>,
    self_weak: Weak<Self>,
}

impl AppController {
    fn start(mtm: MainThreadMarker) -> Rc<Self> {
        let config = AppConfig::load_or_default();
        apply_activation_policy(mtm, config.general.show_in_dock);

        let cursor_state = CursorToolsState::new(&config);
        let canvas = CanvasEngine::new(&config);
        let displays = display_frames(mtm);

        let config_rc = Rc::new(RefCell::new(config));
        let canvas_rc = Rc::new(RefCell::new(canvas));

        let controller = Rc::new_cyclic(|weak| Self {
            mtm,
            config: Rc::clone(&config_rc),
            canvas: Rc::clone(&canvas_rc),
            cursor_state: RefCell::new(cursor_state),
            annotating: Cell::new(false),
            controls_visible: Cell::new(true),
            hold_key_down: Cell::new(false),
            pass_through: Cell::new(false),
            annotating_display_id: Cell::new(None),
            last_canvas_snapshot: Cell::new(None),
            last_displays: RefCell::new(displays),
            annotate_panels: RefCell::new(Vec::new()),
            hotkeys: RefCell::new(None),
            capturer: RefCell::new(LiveScreenCapturer::new()),
            spotlight_overlay: RefCell::new(SpotlightOverlayController::new(mtm)),
            cursor_overlay: RefCell::new(CursorHighlightOverlayController::new(mtm)),
            zoom_overlay: RefCell::new(ZoomOverlayController::new(mtm)),
            menu_bar: RefCell::new(None),
            control_bar: RefCell::new(None),
            shortcuts_hud: RefCell::new(None),
            settings_window: RefCell::new(None),
            toast: RefCell::new(Some(ToastOverlay::new(mtm))),
            timer: RefCell::new(TimerController {
                timer: None,
                fast_mode: false,
            }),
            global_monitor: RefCell::new(None),
            local_monitor: RefCell::new(None),
            screen_observer: RefCell::new(None),
            action_queue: RefCell::new(VecDeque::new()),
            draining_actions: Cell::new(false),
            self_weak: weak.clone(),
        });

        let on_action = controller.make_action_callback();
        let cfg_snapshot = controller.config.borrow().clone();

        let menu_bar = MenuBarController::new(mtm, &cfg_snapshot, Rc::clone(&on_action));
        let control_bar = ControlBarController::new(mtm, &cfg_snapshot, Rc::clone(&on_action));
        let shortcuts_hud = ShortcutsHudController::new(mtm, &cfg_snapshot.shortcuts);
        let settings_window =
            SettingsWindowController::new(mtm, Rc::clone(&config_rc), Rc::clone(&on_action));

        *controller.menu_bar.borrow_mut() = Some(menu_bar);
        *controller.control_bar.borrow_mut() = Some(control_bar);
        *controller.shortcuts_hud.borrow_mut() = Some(shortcuts_hud);
        *controller.settings_window.borrow_mut() = Some(settings_window);

        match HotkeyManager::new() {
            Ok(mut mgr) => {
                mgr.apply_shortcuts(&cfg_snapshot.shortcuts);
                for (name, err) in mgr.registration_errors() {
                    eprintln!("CueMark hotkey warning ({name}): {err}");
                }
                *controller.hotkeys.borrow_mut() = Some(mgr);
            }
            Err(err) => {
                eprintln!("CueMark hotkey manager unavailable: {err}");
            }
        }

        controller.install_event_monitors();
        controller.install_screen_observer();
        controller.schedule_timer(false);
        controller.sync_menu_bar();

        controller
    }

    fn make_action_callback(&self) -> ActionCallback {
        let weak = self.self_weak.clone();
        Rc::new(move |action| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.dispatch(action);
            }
        })
    }

    pub fn dispatch(&self, action: AppAction) {
        self.action_queue.borrow_mut().push_back(action);
        if self.draining_actions.get() {
            return;
        }
        self.draining_actions.set(true);
        loop {
            let next = self.action_queue.borrow_mut().pop_front();
            let Some(act) = next else {
                break;
            };
            self.handle_action(act);
        }
        self.draining_actions.set(false);
    }

    fn handle_action(&self, action: AppAction) {
        let now = CACurrentMediaTime();

        match action {
            AppAction::ToggleAnnotate { show_controls } => {
                if self.annotating.get() {
                    self.exit_annotate(now);
                } else {
                    self.enter_annotate(show_controls);
                }
            }
            AppAction::ExitAnnotate => {
                if self.annotating.get() {
                    self.exit_annotate(now);
                }
                if let Some(hud) = self.shortcuts_hud.borrow().as_ref()
                    && hud.is_visible()
                {
                    hud.hide();
                }
            }
            AppAction::ToggleWhiteboard => {
                if self.annotating.get() {
                    self.cancel_all_inline_text();
                    {
                        let mut canvas = self.canvas.borrow_mut();
                        canvas.toggle_whiteboard();
                    }
                    self.refresh_annotate_views();
                    self.sync_control_bar();
                    self.sync_menu_bar();
                } else {
                    {
                        let mut canvas = self.canvas.borrow_mut();
                        canvas.set_active_layer(CanvasLayer::Whiteboard);
                    }
                    self.enter_annotate(None);
                }
            }
            AppAction::ToggleCursorHighlight => {
                let cfg = self.config.borrow().clone();
                {
                    let mut st = self.cursor_state.borrow_mut();
                    let loc = NSEvent::mouseLocation();
                    st.cursor_global = Point::new(loc.x, loc.y);
                    st.toggle_highlight(now, &cfg);
                }
                self.sync_cursor_session_hotkeys();
                self.update_cursor_overlays(now);
                self.sync_menu_bar();
                self.update_timer_cadence();
            }
            AppAction::ToggleSpotlight => {
                let cfg = self.config.borrow().clone();
                {
                    let mut st = self.cursor_state.borrow_mut();
                    let loc = NSEvent::mouseLocation();
                    st.cursor_global = Point::new(loc.x, loc.y);
                    st.toggle_spotlight(now, &cfg);
                }
                self.sync_cursor_session_hotkeys();
                self.update_cursor_overlays(now);
                self.sync_menu_bar();
                self.update_timer_cadence();
            }
            AppAction::ToggleZoom => {
                let cfg = self.config.borrow().clone();
                {
                    let mut st = self.cursor_state.borrow_mut();
                    let loc = NSEvent::mouseLocation();
                    st.cursor_global = Point::new(loc.x, loc.y);
                    st.toggle_zoom(now, &cfg);
                }
                self.sync_cursor_session_hotkeys();
                self.update_cursor_overlays(now);
                self.sync_menu_bar();
                self.update_timer_cadence();
            }
            AppAction::ToggleFullScreenZoom => {
                {
                    let mut st = self.cursor_state.borrow_mut();
                    st.toggle_full_screen_zoom();
                }
                self.update_cursor_overlays(now);
                self.update_timer_cadence();
            }
            AppAction::StepCursorSize(delta) => {
                {
                    let mut st = self.cursor_state.borrow_mut();
                    st.step_active_size(delta);
                }
                self.update_cursor_overlays(now);
            }
            AppAction::StepZoomLevel(delta) => {
                {
                    let mut st = self.cursor_state.borrow_mut();
                    st.step_zoom_level_at(delta, now);
                }
                self.update_cursor_overlays(now);
                self.update_timer_cadence();
            }
            AppAction::SelectTool(tool) => {
                self.commit_all_inline_text();
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.set_tool(tool);
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
            }
            AppAction::SelectFavoriteColor(idx) => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.select_favorite_color(idx);
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
            }
            AppAction::SelectGradientColor => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    if canvas.active_color_slot() == ColorSlot::Gradient {
                        canvas.cycle_gradient_palette();
                    } else {
                        canvas.select_gradient_color();
                    }
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
            }
            AppAction::StepLineWidth(delta) => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.step_line_width(delta);
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
            }
            AppAction::ToggleAutoErase => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.toggle_auto_erase();
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
                self.update_timer_cadence();
            }
            AppAction::Undo => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.undo();
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
                self.sync_menu_bar();
            }
            AppAction::Redo => {
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.redo();
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
                self.sync_menu_bar();
            }
            AppAction::ClearCanvas => {
                let (auto_save, has_items) = {
                    let cfg = self.config.borrow();
                    let canvas = self.canvas.borrow();
                    (cfg.annotate.auto_save_on_exit, !canvas.active_items().is_empty())
                };
                if auto_save && has_items {
                    self.save_current_screenshot(now, true);
                }
                self.cancel_all_inline_text();
                {
                    let mut canvas = self.canvas.borrow_mut();
                    canvas.clear();
                }
                self.refresh_annotate_views();
                self.sync_control_bar();
                self.sync_menu_bar();
                self.update_timer_cadence();
            }
            AppAction::SaveScreenshot => {
                self.commit_all_inline_text();
                self.save_current_screenshot(now, true);
            }
            AppAction::ToggleShortcutsHud => {
                let displays = self.refresh_displays();
                let cursor_pt = current_cursor_point();
                let idx = active_screen_index(&displays, cursor_pt);
                if let Some(&(_, frame, _)) = displays.get(idx) {
                    let shortcuts = self.config.borrow().shortcuts.clone();
                    let take_focus = !self.annotating.get() || self.pass_through.get();
                    if let Some(hud) = self.shortcuts_hud.borrow().as_ref() {
                        hud.toggle_with_focus(frame, &shortcuts, take_focus);
                    }
                }
            }
            AppAction::SetControlsVisible(visible) => {
                self.controls_visible.set(visible);
                if self.annotating.get() {
                    if visible {
                        self.show_control_bar_on_active_screen();
                    } else if let Some(bar) = self.control_bar.borrow().as_ref() {
                        bar.hide();
                    }
                }
            }
            AppAction::OpenSettings => {
                if let Some(settings) = self.settings_window.borrow().as_ref() {
                    settings.show();
                }
            }
            AppAction::ConfigChanged(new_cfg) => {
                self.apply_config_change(new_cfg.sanitized(), now, false);
            }
            AppAction::ResetAllSettings => {
                let defaults = AppConfig::default();
                if permissions::launch_at_login_enabled() {
                    let _ = permissions::set_launch_at_login(false);
                }
                self.apply_config_change(defaults, now, true);
                if let Some(settings) = self.settings_window.borrow().as_ref() {
                    settings.refresh_permissions();
                }
            }
            AppAction::ResetShortcuts => {
                let mut cfg = self.config.borrow().clone();
                cfg.shortcuts = ShortcutsConfig::default();
                self.apply_config_change(cfg, now, false);
            }
            AppAction::Quit => {
                self.cleanup_before_quit();
                NSApplication::sharedApplication(self.mtm).terminate(None);
            }
        }
    }

    fn apply_config_change(&self, new_cfg: AppConfig, now: f64, force_reset_runtime: bool) {
        let prev = self.config.borrow().clone();
        *self.config.borrow_mut() = new_cfg.clone();

        if let Err(err) = new_cfg.save() {
            eprintln!("CueMark failed to save config: {err}");
        }

        if new_cfg.general.show_in_dock != prev.general.show_in_dock {
            apply_activation_policy(self.mtm, new_cfg.general.show_in_dock);
        }

        if new_cfg.general.launch_at_login != prev.general.launch_at_login
            && permissions::launch_at_login_enabled() != new_cfg.general.launch_at_login
        {
            let _ = permissions::set_launch_at_login(new_cfg.general.launch_at_login);
        }

        if new_cfg.shortcuts != prev.shortcuts {
            if let Some(mgr) = self.hotkeys.borrow_mut().as_mut() {
                mgr.apply_shortcuts(&new_cfg.shortcuts);
                for (name, err) in mgr.registration_errors() {
                    eprintln!("CueMark hotkey warning ({name}): {err}");
                }
            }
            if let Some(hud) = self.shortcuts_hud.borrow().as_ref() {
                hud.sync_shortcuts(&new_cfg.shortcuts);
            }
        }

        {
            let mut canvas = self.canvas.borrow_mut();
            let prev_line_width = canvas.line_width();
            let prev_auto_erase = canvas.auto_erase();
            canvas.sync_config(&new_cfg);
            if !force_reset_runtime {
                if (new_cfg.annotate.line_width - prev.annotate.line_width).abs() <= 1e-9 {
                    canvas.set_line_width(prev_line_width);
                }
                if new_cfg.annotate.auto_erase == prev.annotate.auto_erase {
                    canvas.set_auto_erase(prev_auto_erase);
                }
            }
        }
        {
            let mut cursor_state = self.cursor_state.borrow_mut();
            let prev_hl = cursor_state.highlight_size;
            let prev_sp = cursor_state.spotlight_size;
            let prev_lens = cursor_state.lens_size;
            let prev_zoom = cursor_state.zoom_level;
            let prev_fs = cursor_state.zoom_full_screen;
            cursor_state.sync_config(&new_cfg);
            if !force_reset_runtime {
                if (new_cfg.cursor_highlight.size - prev.cursor_highlight.size).abs() <= 1e-9 {
                    cursor_state.highlight_size = prev_hl;
                }
                if (new_cfg.spotlight.size - prev.spotlight.size).abs() <= 1e-9 {
                    cursor_state.spotlight_size = prev_sp;
                }
                if (new_cfg.zoom.lens_size - prev.zoom.lens_size).abs() <= 1e-9 {
                    cursor_state.lens_size = prev_lens;
                }
                if (new_cfg.zoom.zoom_level - prev.zoom.zoom_level).abs() <= 1e-9 {
                    cursor_state.zoom_level = prev_zoom;
                }
                if new_cfg.zoom.default_full_screen == prev.zoom.default_full_screen {
                    cursor_state.zoom_full_screen = prev_fs;
                }
            }
        }

        if self.annotating.get()
            && new_cfg.general.annotate_active_screen_only
                != prev.general.annotate_active_screen_only
        {
            self.rebuild_annotate_panels();
        }

        if self.annotating.get() {
            self.update_annotate_pass_through();
            self.refresh_annotate_views();
        }

        if let Some(bar) = self.control_bar.borrow().as_ref() {
            let canvas = self.canvas.borrow();
            bar.sync_state(&canvas, &new_cfg);
        }
        if let Some(settings) = self.settings_window.borrow().as_ref() {
            settings.sync_from_config(&new_cfg);
        }

        self.update_cursor_overlays(now);
        self.sync_menu_bar();
        self.update_timer_cadence();
    }

    fn enter_annotate(&self, show_controls: Option<bool>) {
        let cfg = self.config.borrow().clone();
        self.annotating.set(true);
        self.controls_visible
            .set(show_controls.unwrap_or(cfg.annotate.show_controls_by_default));

        let flags = NSEvent::modifierFlags_class();
        self.hold_key_down
            .set(is_hold_key_held(cfg.annotate.hold_key, flags, None, false));

        self.rebuild_annotate_panels();
        self.update_annotate_pass_through();
        self.refresh_annotate_views();

        if self.controls_visible.get() {
            self.show_control_bar_on_active_screen();
        } else if let Some(bar) = self.control_bar.borrow().as_ref() {
            bar.hide();
        }

        self.sync_menu_bar();
        self.update_timer_cadence();
    }

    fn exit_annotate(&self, now: f64) {
        let (auto_save, has_items) = {
            let cfg = self.config.borrow();
            let canvas = self.canvas.borrow();
            (cfg.annotate.auto_save_on_exit, !canvas.active_items().is_empty())
        };
        if auto_save && has_items {
            self.save_current_screenshot(now, true);
        }

        self.cancel_all_inline_text();
        self.annotating.set(false);
        self.annotating_display_id.set(None);
        self.pass_through.set(false);
        self.hold_key_down.set(false);

        {
            let mut panels = self.annotate_panels.borrow_mut();
            for entry in panels.drain(..) {
                entry.panel.setIgnoresMouseEvents(true);
                entry.panel.set_accepts_key(false);
                entry.panel.orderOut(None);
                entry.panel.close();
            }
        }

        if let Some(bar) = self.control_bar.borrow().as_ref() {
            bar.set_drawing_dimmed(false);
            bar.hide();
        }

        {
            let mut canvas = self.canvas.borrow_mut();
            canvas.clear_selection();
            canvas.set_active_layer(CanvasLayer::Desktop);
        }

        self.sync_menu_bar();
        self.update_timer_cadence();
    }

    fn rebuild_annotate_panels(&self) {
        let displays = self.refresh_displays();
        if displays.is_empty() {
            return;
        }
        let cfg = self.config.borrow().clone();

        let target_displays: Vec<(u32, Rect, f64)> = if cfg.general.annotate_active_screen_only {
            let cursor_pt = current_cursor_point();
            let idx = active_screen_index(&displays, cursor_pt);
            let chosen = displays[idx];
            self.annotating_display_id.set(Some(chosen.0));
            vec![chosen]
        } else {
            self.annotating_display_id.set(None);
            displays
        };

        {
            let mut old = self.annotate_panels.borrow_mut();
            for entry in old.drain(..) {
                entry.view.cancel_inline_text();
                entry.panel.orderOut(None);
                entry.panel.close();
            }
        }

        let on_action = self.make_action_callback();
        let mut new_panels = Vec::with_capacity(target_displays.len());
        for (display_id, frame, _scale) in target_displays {
            let panel = create_overlay_panel(self.mtm, frame, ANNOTATE_LEVEL_OFFSET, false);
            let local_rect = NSRect::new(NSPoint::ZERO, NSSize::new(frame.width, frame.height));
            let view = AnnotateView::new(
                self.mtm,
                local_rect,
                display_id,
                Rc::clone(&self.canvas),
                Rc::clone(&self.config),
                Rc::clone(&on_action),
            );
            panel.setContentView(Some(&view));
            panel.orderFrontRegardless();
            new_panels.push(AnnotateSurface {
                frame,
                panel,
                view,
            });
        }

        *self.annotate_panels.borrow_mut() = new_panels;
    }

    fn update_annotate_pass_through(&self) {
        if !self.annotating.get() {
            return;
        }
        let mode = self.config.borrow().annotate.mode;
        let hold_down = self.hold_key_down.get();
        let pass = match mode {
            AnnotateMode::Default => hold_down,
            AnnotateMode::Interactive => !hold_down,
        };
        let was_pass = self.pass_through.replace(pass);

        if pass {
            self.finish_all_active_drags();
            self.commit_all_inline_text();
        }

        let cursor_pt = current_cursor_point();
        let panels = self.annotate_panels.borrow();
        let target_idx = panels
            .iter()
            .position(|p| p.frame.contains(cursor_pt))
            .unwrap_or(0);

        for (idx, entry) in panels.iter().enumerate() {
            entry.panel.setIgnoresMouseEvents(pass);
            entry.panel.setAcceptsMouseMovedEvents(!pass);
            entry.panel.set_accepts_key(!pass);

            if pass {
                if entry.panel.isKeyWindow() {
                    entry.panel.orderOut(None);
                    entry.panel.orderFrontRegardless();
                }
            } else if idx == target_idx
                && (was_pass || !entry.panel.isKeyWindow())
                && !entry.view.has_active_text_editor()
            {
                entry.panel.orderFrontRegardless();
                entry.panel.makeKeyWindow();
                entry.panel.makeFirstResponder(Some(&entry.view));
            }
        }
    }

    fn show_control_bar_on_active_screen(&self) {
        let displays = self.refresh_displays();
        if displays.is_empty() {
            return;
        }
        let target_frame = if let Some(active_id) = self.annotating_display_id.get()
            && let Some(&(_, frame, _)) = displays.iter().find(|(id, _, _)| *id == active_id)
        {
            frame
        } else {
            let idx = active_screen_index(&displays, current_cursor_point());
            displays[idx].1
        };

        let cfg = self.config.borrow().clone();
        let canvas = self.canvas.borrow();
        if let Some(bar) = self.control_bar.borrow().as_ref() {
            bar.show_on_screen(target_frame, &cfg);
            bar.sync_state(&canvas, &cfg);
            bar.set_drawing_dimmed(false);
        }
        self.last_canvas_snapshot
            .set(Some(CanvasSyncSnapshot::capture(&canvas)));
    }

    fn save_current_screenshot(&self, now: f64, show_toast: bool) {
        let displays = self.refresh_displays();
        if displays.is_empty() {
            return;
        }
        let target = if let Some(active_id) = self.annotating_display_id.get()
            && let Some(&d) = displays.iter().find(|(id, _, _)| *id == active_id)
        {
            d
        } else {
            let idx = active_screen_index(&displays, current_cursor_point());
            displays[idx]
        };

        let (display_id, display_frame, scale) = target;
        let cfg = self.config.borrow().clone();
        let canvas = self.canvas.borrow();
        let is_whiteboard = canvas.active_layer() == CanvasLayer::Whiteboard;

        let result = screen_capture::capture_annotated_screenshot(
            display_id,
            display_frame.size(),
            scale,
            &cfg,
            is_whiteboard,
            |ctx| {
                draw_canvas_in_context(ctx, display_frame.size(), &canvas, &cfg);
            },
        );
        drop(canvas);

        if show_toast {
            let msg = match result {
                Ok(path) => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("screenshot.png");
                    format!("Saved {name}")
                }
                Err(err) => {
                    eprintln!("CueMark screenshot error: {err}");
                    format!("Save failed: {err}")
                }
            };
            if let Some(toast) = self.toast.borrow_mut().as_mut() {
                toast.show(display_frame, &msg, now);
            }
            self.update_timer_cadence();
        }
    }

    fn refresh_annotate_views(&self) {
        let panels = self.annotate_panels.borrow();
        for entry in panels.iter() {
            entry.view.refresh();
        }
    }

    fn finish_all_active_drags(&self) {
        let dragging_views: Vec<Retained<AnnotateView>> = self
            .annotate_panels
            .borrow()
            .iter()
            .filter(|e| e.view.is_drawing())
            .map(|e| e.view.clone())
            .collect();
        if dragging_views.is_empty() {
            return;
        }
        for view in dragging_views {
            view.finish_active_drag();
        }
        if let Some(bar) = self.control_bar.borrow().as_ref() {
            bar.set_drawing_dimmed(false);
        }
        self.sync_control_bar();
        self.sync_menu_bar();
    }

    fn commit_all_inline_text(&self) {
        let views: Vec<Retained<AnnotateView>> = self
            .annotate_panels
            .borrow()
            .iter()
            .filter(|e| e.view.has_active_text_editor())
            .map(|e| e.view.clone())
            .collect();
        for view in views {
            view.commit_inline_text();
        }
    }

    fn cancel_all_inline_text(&self) {
        let views: Vec<Retained<AnnotateView>> = self
            .annotate_panels
            .borrow()
            .iter()
            .filter(|e| e.view.has_active_text_editor())
            .map(|e| e.view.clone())
            .collect();
        for view in views {
            view.cancel_inline_text();
        }
    }

    fn sync_control_bar(&self) {
        if !self.annotating.get() {
            return;
        }
        let cfg = self.config.borrow().clone();
        let canvas = self.canvas.borrow();
        if self.controls_visible.get()
            && let Some(bar) = self.control_bar.borrow().as_ref()
        {
            bar.sync_state(&canvas, &cfg);
        }
        self.last_canvas_snapshot
            .set(Some(CanvasSyncSnapshot::capture(&canvas)));
    }

    fn sync_menu_bar(&self) {
        let cfg = self.config.borrow().clone();
        let st = self.cursor_state.borrow();
        let canvas = self.canvas.borrow();
        let menu_state = AppMenuState {
            annotating: self.annotating.get(),
            whiteboard: self.annotating.get() && canvas.active_layer() == CanvasLayer::Whiteboard,
            cursor_highlight: st.highlight_active,
            spotlight: st.spotlight_active,
            zoom: st.zoom_active,
            can_clear_or_save: self.annotating.get() && !canvas.active_items().is_empty(),
        };
        drop(canvas);
        drop(st);

        if let Some(menu) = self.menu_bar.borrow().as_ref() {
            menu.sync_state(&menu_state, &cfg);
        }
    }

    fn sync_cursor_session_hotkeys(&self) {
        let active = self.cursor_state.borrow().any_session_active();
        let shortcuts = self.config.borrow().shortcuts.clone();
        if let Some(mgr) = self.hotkeys.borrow_mut().as_mut() {
            mgr.set_cursor_session_active(active, &shortcuts);
        }
    }

    fn refresh_displays(&self) -> Vec<(u32, Rect, f64)> {
        let displays = display_frames(self.mtm);
        *self.last_displays.borrow_mut() = displays.clone();
        displays
    }

    fn update_cursor_overlays(&self, now: f64) {
        let displays = self.last_displays.borrow().clone();
        let cfg = self.config.borrow().clone();
        let st = self.cursor_state.borrow();
        self.spotlight_overlay
            .borrow_mut()
            .update(&st, &cfg, &displays);
        self.cursor_overlay
            .borrow_mut()
            .update(&st, &cfg, &displays);
        let mut capturer = self.capturer.borrow_mut();
        self.zoom_overlay
            .borrow_mut()
            .update(&st, &cfg, &mut capturer, &displays, now);
    }

    fn handle_screen_parameters_changed(&self) {
        let displays = self.refresh_displays();
        self.spotlight_overlay.borrow_mut().sync_displays(&displays);
        self.cursor_overlay.borrow_mut().sync_displays(&displays);
        if self.annotating.get() {
            self.rebuild_annotate_panels();
            self.update_annotate_pass_through();
            self.refresh_annotate_views();
            if self.controls_visible.get() {
                self.show_control_bar_on_active_screen();
            }
        }
        self.update_cursor_overlays(CACurrentMediaTime());
    }

    fn handle_monitor_event(&self, event: &NSEvent) {
        let ev_type = event.r#type();
        let now = CACurrentMediaTime();

        match ev_type {
            NSEventType::FlagsChanged => {
                let hold_key = self.config.borrow().annotate.hold_key;
                let prev = self.hold_key_down.get();
                let next = is_hold_key_held(
                    hold_key,
                    event.modifierFlags(),
                    Some(event.keyCode()),
                    prev,
                );
                if next != prev {
                    self.hold_key_down.set(next);
                    if self.annotating.get() {
                        self.update_annotate_pass_through();
                    }
                }
            }
            NSEventType::MouseMoved
            | NSEventType::LeftMouseDragged
            | NSEventType::RightMouseDragged => {
                let active = self.cursor_state.borrow().any_session_active();
                if !active {
                    return;
                }
                let pt = current_cursor_point();
                {
                    let mut st = self.cursor_state.borrow_mut();
                    st.on_mouse_move(pt, now);
                }
                self.update_cursor_overlays(now);
                self.update_timer_cadence();
            }
            NSEventType::LeftMouseDown | NSEventType::RightMouseDown => {
                let active = self.cursor_state.borrow().highlight_active;
                if !active {
                    return;
                }
                let button = if ev_type == NSEventType::RightMouseDown {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                let pt = current_cursor_point();
                let cfg = self.config.borrow().clone();
                {
                    let mut st = self.cursor_state.borrow_mut();
                    st.on_mouse_click(pt, button, now, &cfg);
                }
                self.update_cursor_overlays(now);
                self.update_timer_cadence();
            }
            _ => {}
        }
    }

    fn on_timer_tick(&self) {
        let pending = self
            .hotkeys
            .borrow()
            .as_ref()
            .map(|mgr| mgr.poll_actions())
            .unwrap_or_default();
        for act in pending {
            self.dispatch(act);
        }

        let now = CACurrentMediaTime();

        // Advance cursor highlight fades, ripples, spotlight fade, zoom HUD expiration, and poll cursor position.
        let (cursor_changed, zoom_active) = {
            let cfg = self.config.borrow();
            let mut st = self.cursor_state.borrow_mut();
            let mut moved = false;
            if st.any_session_active() {
                let pt = current_cursor_point();
                if (pt.x - st.cursor_global.x).abs() > 0.25
                    || (pt.y - st.cursor_global.y).abs() > 0.25
                {
                    st.on_mouse_move(pt, now);
                    moved = true;
                }
            }
            let ticked = st.tick(now, &cfg);
            (moved || ticked, st.zoom_active)
        };
        if cursor_changed || zoom_active {
            self.update_cursor_overlays(now);
        }

        // Advance auto-erase stroke fade-outs and detect canvas mutations made directly inside `AnnotateView`.
        if self.annotating.get() {
            let faded = {
                let mut canvas = self.canvas.borrow_mut();
                canvas.tick(now)
            };
            if faded {
                self.refresh_annotate_views();
            }

            let snap = {
                let canvas = self.canvas.borrow();
                CanvasSyncSnapshot::capture(&canvas)
            };
            if self.last_canvas_snapshot.get() != Some(snap) {
                self.sync_control_bar();
                self.sync_menu_bar();
            }

            let hide_while_drawing = self.config.borrow().annotate.hide_controls_while_drawing;
            if self.controls_visible.get()
                && let Some(bar) = self.control_bar.borrow().as_ref()
            {
                let any_drawing = self
                    .annotate_panels
                    .borrow()
                    .iter()
                    .any(|p| p.view.is_drawing());
                bar.set_drawing_dimmed(hide_while_drawing && any_drawing);
            }
        }

        if let Some(toast) = self.toast.borrow_mut().as_mut()
            && toast.visible
            && now >= toast.expires_at
        {
            toast.hide();
        }

        self.update_timer_cadence();
    }

    fn needs_fast_timer(&self) -> bool {
        let cursor_needs = {
            let st = self.cursor_state.borrow();
            st.needs_timer() || st.any_session_active()
        };
        let canvas_fades = self.canvas.borrow().has_active_fades();
        let toast_visible = self.toast.borrow().as_ref().is_some_and(|t| t.visible);
        let hide_controls_active =
            self.annotating.get() && self.config.borrow().annotate.hide_controls_while_drawing;

        cursor_needs || canvas_fades || toast_visible || hide_controls_active
    }

    fn update_timer_cadence(&self) {
        let want_fast = self.needs_fast_timer();
        let current_fast = self.timer.borrow().fast_mode;
        if want_fast != current_fast {
            self.schedule_timer(want_fast);
        }
    }

    fn schedule_timer(&self, fast: bool) {
        let old = self.timer.borrow_mut().timer.take();
        if let Some(t) = old {
            t.invalidate();
        }
        let interval = if fast {
            ACTIVE_TICK_INTERVAL_SECS
        } else {
            IDLE_POLL_INTERVAL_SECS
        };
        let weak = self.self_weak.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.on_timer_tick();
            }
        });
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(interval, true, &block) };
        let mut state = self.timer.borrow_mut();
        state.timer = Some(timer);
        state.fast_mode = fast;
    }

    fn install_event_monitors(&self) {
        let mask = NSEventMask::FlagsChanged
            | NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDragged
            | NSEventMask::RightMouseDragged;

        let weak_global = self.self_weak.clone();
        let global_block = RcBlock::new(move |ev_ptr: NonNull<NSEvent>| {
            let ev = unsafe { ev_ptr.as_ref() };
            if let Some(ctrl) = weak_global.upgrade() {
                ctrl.handle_monitor_event(ev);
            }
        });
        let global_mon = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global_block);
        *self.global_monitor.borrow_mut() = global_mon;

        let weak_local = self.self_weak.clone();
        let local_block = RcBlock::new(move |ev_ptr: NonNull<NSEvent>| -> *mut NSEvent {
            let ev = unsafe { ev_ptr.as_ref() };
            if let Some(ctrl) = weak_local.upgrade() {
                ctrl.handle_monitor_event(ev);
            }
            ev_ptr.as_ptr()
        });
        let local_mon =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local_block) };
        *self.local_monitor.borrow_mut() = local_mon;
    }

    fn install_screen_observer(&self) {
        let weak = self.self_weak.clone();
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.handle_screen_parameters_changed();
            }
        });
        let center = NSNotificationCenter::defaultCenter();
        let queue = NSOperationQueue::mainQueue();
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidChangeScreenParametersNotification),
                None,
                Some(&queue),
                &block,
            )
        };
        *self.screen_observer.borrow_mut() = Some(observer);
    }

    fn cleanup_before_quit(&self) {
        if let Some(timer) = self.timer.borrow_mut().timer.take() {
            timer.invalidate();
        }
        if let Some(mon) = self.global_monitor.borrow_mut().take() {
            unsafe { NSEvent::removeMonitor(&mon) };
        }
        if let Some(mon) = self.local_monitor.borrow_mut().take() {
            unsafe { NSEvent::removeMonitor(&mon) };
        }
        if let Some(obs) = self.screen_observer.borrow_mut().take() {
            let center = NSNotificationCenter::defaultCenter();
            unsafe { center.removeObserver(obs.as_ref()) };
        }
        {
            let mut capturer = self.capturer.borrow_mut();
            self.zoom_overlay.borrow_mut().hide(&mut capturer);
            capturer.stop();
        }
        self.spotlight_overlay.borrow_mut().hide_all();
        self.cursor_overlay.borrow_mut().hide_all();
        if let Some(bar) = self.control_bar.borrow().as_ref() {
            bar.hide();
        }
        if let Some(hud) = self.shortcuts_hud.borrow().as_ref() {
            hud.hide();
        }
        if let Some(toast) = self.toast.borrow_mut().as_mut() {
            toast.hide();
        }
        for entry in self.annotate_panels.borrow_mut().drain(..) {
            entry.panel.orderOut(None);
            entry.panel.close();
        }
    }
}

fn current_cursor_point() -> Point {
    let loc = NSEvent::mouseLocation();
    Point::new(loc.x, loc.y)
}

fn apply_activation_policy(mtm: MainThreadMarker, show_in_dock: bool) {
    let policy = if show_in_dock {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(policy);
}

fn is_hold_key_held(
    hold_key: HoldKey,
    flags: NSEventModifierFlags,
    key_code: Option<u16>,
    prev_held: bool,
) -> bool {
    match hold_key {
        HoldKey::Fn => flags.contains(NSEventModifierFlags::Function),
        HoldKey::CapsLock => flags.contains(NSEventModifierFlags::CapsLock),
        HoldKey::RightOption => {
            if !flags.contains(NSEventModifierFlags::Option) {
                false
            } else if (flags.0 & NX_DEVICERALTKEYMASK) != 0 {
                true
            } else if key_code == Some(61) {
                // Fallback if device-dependent mask is absent on synthetic/virtual keyboards.
                !prev_held && (flags.0 & 0x20) == 0
            } else {
                prev_held
            }
        }
    }
}

struct AppDelegateIvars {
    mtm: MainThreadMarker,
    controller: RefCell<Option<Rc<AppController>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CueMarkAppDelegate"]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn application_did_finish_launching(&self, _notification: &NSNotification) {
            let ctrl = AppController::start(self.ivars().mtm);
            *self.ivars().controller.borrow_mut() = Some(ctrl);
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn application_will_terminate(&self, _notification: &NSNotification) {
            if let Some(ctrl) = self.ivars().controller.borrow_mut().take() {
                ctrl.cleanup_before_quit();
            }
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn application_should_terminate_after_last_window_closed(
            &self,
            _sender: &NSApplication,
        ) -> bool {
            false
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn application_should_handle_reopen_has_visible_windows(
            &self,
            _sender: &NSApplication,
            has_visible_windows: bool,
        ) -> bool {
            if !has_visible_windows
                && let Some(ctrl) = self.ivars().controller.borrow().as_ref()
            {
                ctrl.dispatch(AppAction::OpenSettings);
            }
            true
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn application_supports_secure_restorable_state(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AppDelegateIvars {
            mtm,
            controller: RefCell::new(None),
        });
        unsafe { msg_send![super(this), init] }
    }
}

pub fn run_app() {
    let mtm = MainThreadMarker::new().expect("CueMark must start on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    let initial_cfg = AppConfig::load_or_default();
    apply_activation_policy(mtm, initial_cfg.general.show_in_dock);

    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_key_matching_handles_fn_capslock_and_right_option() {
        assert!(is_hold_key_held(
            HoldKey::Fn,
            NSEventModifierFlags::Function,
            None,
            false
        ));
        assert!(!is_hold_key_held(
            HoldKey::Fn,
            NSEventModifierFlags::Shift,
            None,
            false
        ));

        assert!(is_hold_key_held(
            HoldKey::CapsLock,
            NSEventModifierFlags::CapsLock,
            None,
            false
        ));

        // Left Option (0x20) must not trigger HoldKey::RightOption
        let left_opt = NSEventModifierFlags(NSEventModifierFlags::Option.0 | 0x20);
        assert!(!is_hold_key_held(
            HoldKey::RightOption,
            left_opt,
            Some(58),
            false
        ));

        // Right Option (0x40) triggers HoldKey::RightOption
        let right_opt = NSEventModifierFlags(NSEventModifierFlags::Option.0 | NX_DEVICERALTKEYMASK);
        assert!(is_hold_key_held(
            HoldKey::RightOption,
            right_opt,
            Some(61),
            false
        ));
        assert!(!is_hold_key_held(
            HoldKey::RightOption,
            NSEventModifierFlags::empty(),
            Some(61),
            true
        ));
    }
}
