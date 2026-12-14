pub mod native;
pub mod overlay;
pub mod settings;
pub mod tray;

use crate::actions::AppAction;
use crate::canvas::{CanvasEngine, CanvasLayer, ColorSlot};
use crate::config::{AnnotateMode, AppConfig};
use crate::cursor_state::{CursorToolsState, MouseButton};
use crate::geometry::{Point, Rect};
use crate::hotkeys::HotkeyManager;
use crate::software_render::{RgbaBuffer, export_canvas_png, generate_app_icon_rgba};
use eframe::egui;
use native::{DisplayInfo, active_display_for_point};
use overlay::{OverlayContext, OverlayViewState, render_overlay_ui};
use settings::{SettingsWindowState, render_settings_viewport};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tray::TrayController;

const ZOOM_REFRESH_INTERVAL_SECS: f64 = 1.0 / 30.0;
const TOAST_DURATION_SECS: f64 = 2.4;

struct DesktopApp {
    start_instant: Instant,
    config: AppConfig,
    canvas: CanvasEngine,
    cursor_state: CursorToolsState,

    annotating: bool,
    controls_visible: bool,
    hud_visible: bool,
    pass_through: bool,

    displays: Vec<DisplayInfo>,
    active_display: DisplayInfo,

    hotkeys: Option<HotkeyManager>,
    tray: Option<TrayController>,
    action_tx: mpsc::Sender<AppAction>,
    action_rx: mpsc::Receiver<AppAction>,

    overlay_state: OverlayViewState,
    settings_state: SettingsWindowState,

    zoom_texture: Option<egui::TextureHandle>,
    cached_backdrop: Option<RgbaBuffer>,
    last_zoom_capture_at: f64,

    last_left_down: bool,
    last_right_down: bool,
    last_cursor: Point,

    last_visible: Option<bool>,
    last_passthrough: Option<bool>,
    last_frame: Option<Rect>,

    active_mode_flag: Arc<AtomicBool>,
    shutdown_flag: Arc<AtomicBool>,
    wakeup_thread: Option<std::thread::JoinHandle<()>>,
}

impl DesktopApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        native::exclude_window_from_capture(cc);

        let config = AppConfig::load_or_default();
        let canvas = CanvasEngine::new(&config);
        let cursor_state = CursorToolsState::new(&config);
        let displays = native::enumerate_displays();
        let active_display = displays.first().copied().unwrap_or(DisplayInfo {
            id: 0,
            frame: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        });

        let (action_tx, action_rx) = mpsc::channel();
        let mut settings_state = SettingsWindowState::new(&config);

        let tray = match TrayController::new(&config, action_tx.clone(), cc.egui_ctx.clone()) {
            Ok(t) => Some(t),
            Err(err) => {
                eprintln!("CueMark tray unavailable ({err}); opening Preferences window.");
                settings_state.open = true;
                None
            }
        };

        let hotkeys = match HotkeyManager::new() {
            Ok(mut mgr) => {
                mgr.apply_shortcuts(&config.shortcuts);
                for (name, err) in mgr.registration_errors() {
                    eprintln!("CueMark hotkey warning ({name}): {err}");
                }
                Some(mgr)
            }
            Err(err) => {
                eprintln!("CueMark global hotkeys unavailable: {err}");
                None
            }
        };

        let active_mode_flag = Arc::new(AtomicBool::new(settings_state.open));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let wakeup_active = Arc::clone(&active_mode_flag);
        let wakeup_shutdown = Arc::clone(&shutdown_flag);
        let wakeup_ctx = cc.egui_ctx.clone();
        let wakeup_thread = std::thread::Builder::new()
            .name("cuemark-wakeup".to_string())
            .spawn(move || {
                while !wakeup_shutdown.load(Ordering::Relaxed) {
                    let sleep_ms = if wakeup_active.load(Ordering::Relaxed) {
                        16
                    } else {
                        50
                    };
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                    wakeup_ctx.request_repaint();
                }
            })
            .ok();

        Self {
            start_instant: Instant::now(),
            config,
            canvas,
            cursor_state,
            annotating: false,
            controls_visible: true,
            hud_visible: false,
            pass_through: false,
            displays,
            active_display,
            hotkeys,
            tray,
            action_tx,
            action_rx,
            overlay_state: OverlayViewState::default(),
            settings_state,
            zoom_texture: None,
            cached_backdrop: None,
            last_zoom_capture_at: -10.0,
            last_left_down: false,
            last_right_down: false,
            last_cursor: Point::ZERO,
            last_visible: None,
            last_passthrough: None,
            last_frame: None,
            active_mode_flag,
            shutdown_flag,
            wakeup_thread,
        }
    }

    fn overlay_visible(&self, now: f64) -> bool {
        self.annotating
            || self.hud_visible
            || self.cursor_state.any_session_active()
            || self.cursor_state.highlight_opacity > 0.01
            || self.cursor_state.spotlight_opacity > 0.01
            || !self.cursor_state.ripples.is_empty()
            || self.overlay_state.toast.as_ref().is_some_and(|(_, t)| now < *t)
    }

    fn sync_tray_and_hotkeys(&mut self) {
        if let Some(ref tray) = self.tray {
            tray.sync_state(
                self.annotating,
                self.annotating && self.canvas.active_layer() == CanvasLayer::Whiteboard,
                self.cursor_state.highlight_active,
                self.cursor_state.spotlight_active,
                self.cursor_state.zoom_active,
            );
        }
        if let Some(ref mut mgr) = self.hotkeys {
            mgr.set_cursor_session_active(
                self.cursor_state.any_session_active(),
                &self.config.shortcuts,
            );
        }
    }

    fn refresh_active_display(&mut self, cursor: Point) {
        self.displays = native::enumerate_displays();
        self.active_display = active_display_for_point(&self.displays, cursor);
    }

    fn capture_display_backdrop(&mut self) -> Option<RgbaBuffer> {
        let f = self.active_display.frame;
        let s = self.active_display.scale.max(1.0);
        let phys = Rect::new(f.x * s, f.y * s, f.width * s, f.height * s);
        native::capture_region_rgba(phys)
    }

    fn update_zoom_texture(&mut self, ctx: &egui::Context, now: f64, force: bool) {
        if !self.cursor_state.zoom_active {
            self.zoom_texture = None;
            return;
        }
        let allow_continuous = cfg!(target_os = "windows");
        if !force && (!allow_continuous || (now - self.last_zoom_capture_at) < ZOOM_REFRESH_INTERVAL_SECS)
        {
            return;
        }
        if let Some(buf) = self.capture_display_backdrop() {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [buf.width as usize, buf.height as usize],
                &buf.pixels,
            );
            match &mut self.zoom_texture {
                Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.zoom_texture = Some(ctx.load_texture(
                        "cuemark_zoom_frame",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            self.last_zoom_capture_at = now;
        }
    }

    fn save_current_screenshot(&mut self, now: f64, show_toast: bool) {
        let backdrop = if self.canvas.active_layer() == CanvasLayer::Desktop {
            if cfg!(target_os = "windows") || self.last_visible != Some(true) {
                self.capture_display_backdrop()
            } else {
                self.cached_backdrop.clone()
            }
        } else {
            None
        };

        match export_canvas_png(
            &self.canvas,
            &self.config,
            self.active_display.frame.size(),
            self.active_display.scale,
            backdrop,
        ) {
            Ok((path, rendered)) => {
                if self.config.annotate.copy_screenshot_to_clipboard
                    && let Err(err) = native::copy_rgba_to_clipboard(&rendered)
                {
                    eprintln!("CueMark clipboard copy warning: {err}");
                }
                if show_toast {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    self.overlay_state.toast =
                        Some((format!("Saved {name}"), now + TOAST_DURATION_SECS));
                }
            }
            Err(err) => {
                eprintln!("CueMark screenshot export error: {err}");
                if show_toast {
                    self.overlay_state.toast =
                        Some((format!("Save failed: {err}"), now + TOAST_DURATION_SECS));
                }
            }
        }
    }

    fn handle_action(&mut self, action: AppAction, ctx: &egui::Context, now: f64) {
        match action {
            AppAction::ToggleAnnotate { show_controls } => {
                if self.annotating {
                    if self.config.annotate.auto_save_on_exit
                        && !self.canvas.active_items().is_empty()
                    {
                        self.save_current_screenshot(now, true);
                    }
                    self.annotating = false;
                    self.hud_visible = false;
                    self.pass_through = false;
                    self.overlay_state.inline_text = None;
                    if let Some(pos) = self.overlay_state.control_bar_pos {
                        self.config.annotate.control_bar_origin =
                            Some((f64::from(pos.x), f64::from(pos.y)));
                        let _ = self.config.save();
                    }
                } else {
                    if let Some(ptr) = native::poll_global_pointer(self.config.annotate.hold_key) {
                        self.last_cursor = ptr.position;
                    }
                    self.refresh_active_display(self.last_cursor);
                    if !cfg!(target_os = "windows") && self.last_visible != Some(true) {
                        self.cached_backdrop = self.capture_display_backdrop();
                    }
                    self.annotating = true;
                    self.controls_visible =
                        show_controls.unwrap_or(self.config.annotate.show_controls_by_default);
                    self.pass_through = self.config.annotate.mode == AnnotateMode::Interactive;
                }
                self.sync_tray_and_hotkeys();
            }
            AppAction::ExitAnnotate => {
                if self.annotating {
                    self.handle_action(
                        AppAction::ToggleAnnotate { show_controls: None },
                        ctx,
                        now,
                    );
                } else if self.hud_visible {
                    self.hud_visible = false;
                }
            }
            AppAction::ToggleWhiteboard => {
                if self.annotating {
                    self.overlay_state.inline_text = None;
                    self.canvas.toggle_whiteboard();
                    self.sync_tray_and_hotkeys();
                } else {
                    self.canvas.set_active_layer(CanvasLayer::Whiteboard);
                    self.handle_action(
                        AppAction::ToggleAnnotate { show_controls: None },
                        ctx,
                        now,
                    );
                }
            }
            AppAction::ToggleCursorHighlight => {
                if let Some(ptr) = native::poll_global_pointer(self.config.annotate.hold_key) {
                    self.cursor_state.cursor_global = ptr.position;
                    self.refresh_active_display(ptr.position);
                }
                self.cursor_state.toggle_highlight(now, &self.config);
                self.sync_tray_and_hotkeys();
            }
            AppAction::ToggleSpotlight => {
                if let Some(ptr) = native::poll_global_pointer(self.config.annotate.hold_key) {
                    self.cursor_state.cursor_global = ptr.position;
                    self.refresh_active_display(ptr.position);
                }
                self.cursor_state.toggle_spotlight(now, &self.config);
                self.sync_tray_and_hotkeys();
            }
            AppAction::ToggleZoom => {
                if let Some(ptr) = native::poll_global_pointer(self.config.annotate.hold_key) {
                    self.cursor_state.cursor_global = ptr.position;
                    self.refresh_active_display(ptr.position);
                }
                let active = self.cursor_state.toggle_zoom(now, &self.config);
                if active {
                    self.update_zoom_texture(ctx, now, true);
                } else {
                    self.zoom_texture = None;
                }
                self.sync_tray_and_hotkeys();
            }
            AppAction::ToggleFullScreenZoom => {
                self.cursor_state.toggle_full_screen_zoom();
            }
            AppAction::StepCursorSize(delta) => {
                self.cursor_state.step_active_size(delta);
            }
            AppAction::StepZoomLevel(delta) => {
                self.cursor_state.step_zoom_level_at(delta, now);
            }
            AppAction::SelectTool(tool) => {
                self.overlay_state.inline_text = None;
                self.canvas.set_tool(tool);
            }
            AppAction::SelectFavoriteColor(idx) => {
                self.canvas.select_favorite_color(idx);
            }
            AppAction::SelectGradientColor => {
                if self.canvas.active_color_slot() == ColorSlot::Gradient {
                    self.canvas.cycle_gradient_palette();
                } else {
                    self.canvas.select_gradient_color();
                }
            }
            AppAction::StepLineWidth(delta) => {
                self.canvas.step_line_width(delta);
            }
            AppAction::ToggleAutoErase => {
                self.canvas.toggle_auto_erase();
            }
            AppAction::Undo => {
                self.canvas.undo();
            }
            AppAction::Redo => {
                self.canvas.redo();
            }
            AppAction::ClearCanvas => {
                if self.config.annotate.auto_save_on_exit && !self.canvas.active_items().is_empty()
                {
                    self.save_current_screenshot(now, true);
                }
                self.overlay_state.inline_text = None;
                self.canvas.clear();
            }
            AppAction::SaveScreenshot => {
                self.overlay_state.inline_text = None;
                self.save_current_screenshot(now, true);
            }
            AppAction::ToggleShortcutsHud => {
                self.hud_visible = !self.hud_visible;
            }
            AppAction::SetControlsVisible(visible) => {
                self.controls_visible = visible;
            }
            AppAction::OpenSettings => {
                self.settings_state.sync_from_config(&self.config);
                self.settings_state.open = true;
            }
            AppAction::ConfigChanged(next_cfg) => {
                let clean = next_cfg.sanitized();
                self.config = clean.clone();
                self.canvas.sync_config(&clean);
                self.cursor_state.sync_config(&clean);
                if let Some(ref mut mgr) = self.hotkeys {
                    mgr.apply_shortcuts(&clean.shortcuts);
                }
                if let Err(err) = clean.save() {
                    eprintln!("CueMark failed to save config: {err}");
                }
                self.sync_tray_and_hotkeys();
            }
            AppAction::ResetAllSettings => {
                let defaults = AppConfig::default();
                self.settings_state.sync_from_config(&defaults);
                self.handle_action(AppAction::ConfigChanged(defaults), ctx, now);
            }
            AppAction::ResetShortcuts => {
                let mut next = self.config.clone();
                next.shortcuts = crate::config::ShortcutsConfig::default();
                self.settings_state.sync_from_config(&next);
                self.handle_action(AppAction::ConfigChanged(next), ctx, now);
            }
            AppAction::Quit => {
                self.shutdown_flag.store(true, Ordering::Relaxed);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn drain_actions(&mut self, ctx: &egui::Context, now: f64) {
        let pending: Vec<AppAction> = self.action_rx.try_iter().collect();
        for act in pending {
            self.handle_action(act, ctx, now);
        }
        if let Some(ref mgr) = self.hotkeys {
            let hk_actions = mgr.poll_actions();
            for act in hk_actions {
                self.handle_action(act, ctx, now);
            }
        }
    }
}

impl eframe::App for DesktopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = self.start_instant.elapsed().as_secs_f64();
        self.drain_actions(ctx, now);

        if let Some(ptr) = native::poll_global_pointer(self.config.annotate.hold_key) {
            if ptr.position.distance_to(self.last_cursor) > 0.5 {
                self.last_cursor = ptr.position;
                self.cursor_state.on_mouse_move(ptr.position, now);
            }
            if ptr.left_down && !self.last_left_down {
                self.cursor_state
                    .on_mouse_click(ptr.position, MouseButton::Left, now, &self.config);
            }
            if ptr.right_down && !self.last_right_down {
                self.cursor_state
                    .on_mouse_click(ptr.position, MouseButton::Right, now, &self.config);
            }
            self.last_left_down = ptr.left_down;
            self.last_right_down = ptr.right_down;

            if self.annotating {
                self.pass_through = match self.config.annotate.mode {
                    AnnotateMode::Default => ptr.hold_key_down,
                    AnnotateMode::Interactive => !ptr.hold_key_down,
                };
            }
        }

        self.canvas.tick(now);
        self.cursor_state.tick(now, &self.config);

        if self.cursor_state.zoom_active {
            self.update_zoom_texture(ctx, now, false);
        }

        let visible = self.overlay_visible(now);
        let passthrough = !((self.annotating && !self.pass_through) || self.hud_visible);

        if self.last_visible != Some(visible) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(visible));
            if visible {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::AlwaysOnTop,
                ));
                if !passthrough {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
            self.last_visible = Some(visible);
        }

        if self.last_passthrough != Some(passthrough) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(passthrough));
            self.last_passthrough = Some(passthrough);
        }

        if visible {
            let f = self.active_display.frame;
            if self.last_frame != Some(f) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    f.x as f32, f.y as f32,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    f.width as f32,
                    f.height as f32,
                )));
                self.last_frame = Some(f);
            }
        }

        let active = visible
            || self.settings_state.open
            || self.cursor_state.needs_timer()
            || self.canvas.has_active_fades();
        self.active_mode_flag.store(active, Ordering::Relaxed);

        if !visible && self.settings_state.open {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = self.start_instant.elapsed().as_secs_f64();
        let ctx = ui.ctx().clone();

        let hk_errors: Vec<(String, String)> = self
            .hotkeys
            .as_ref()
            .map(|m| m.registration_errors().to_vec())
            .unwrap_or_default();
        let settings_actions =
            render_settings_viewport(&ctx, &mut self.settings_state, &hk_errors);
        for act in settings_actions {
            let _ = self.action_tx.send(act);
        }

        if self.overlay_visible(now) {
            let tex_id = self.zoom_texture.as_ref().map(|t| t.id());
            let overlay_actions = egui::CentralPanel::no_frame()
                .show(ui, |ui| {
                    render_overlay_ui(
                        ui,
                        OverlayContext {
                            display_frame: self.active_display.frame,
                            now,
                            annotating: self.annotating,
                            controls_visible: self.controls_visible,
                            hud_visible: self.hud_visible,
                            pass_through: self.pass_through,
                            config: &self.config,
                            canvas: &mut self.canvas,
                            cursor_state: &self.cursor_state,
                            zoom_texture: tex_id,
                            state: &mut self.overlay_state,
                        },
                    )
                })
                .inner;
            for act in overlay_actions {
                let _ = self.action_tx.send(act);
            }
        }

        self.drain_actions(&ctx, now);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.wakeup_thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn run_app() {
    let icon_rgba = generate_app_icon_rgba(64);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("CueMark")
            .with_transparent(true)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_visible(false)
            .with_inner_size([1280.0, 720.0])
            .with_icon(Arc::new(egui::IconData {
                rgba: icon_rgba,
                width: 64,
                height: 64,
            })),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "CueMark",
        options,
        Box::new(|cc| Ok(Box::new(DesktopApp::new(cc)))),
    ) {
        eprintln!("CueMark desktop runtime exited with error: {err}");
    }
}
