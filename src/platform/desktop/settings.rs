use crate::actions::AppAction;
use crate::config::{
    AnnotateMode, AppConfig, HoldKey, OverlayShape, ShortcutSpec, SpotlightShape,
};
use crate::geometry::Rgba;
use crate::permissions;
use crate::software_render::generate_app_icon_rgba;
use eframe::egui;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Annotate,
    Whiteboard,
    Cursor,
    Spotlight,
    Zoom,
    Shortcuts,
}

impl SettingsTab {
    const ALL: [Self; 7] = [
        Self::General,
        Self::Annotate,
        Self::Whiteboard,
        Self::Cursor,
        Self::Spotlight,
        Self::Zoom,
        Self::Shortcuts,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Annotate => "Annotate",
            Self::Whiteboard => "Whiteboard",
            Self::Cursor => "Cursor",
            Self::Spotlight => "Spotlight",
            Self::Zoom => "Zoom",
            Self::Shortcuts => "Shortcuts",
        }
    }
}

pub struct SettingsWindowState {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: AppConfig,
    pub status_msg: Option<String>,
    save_folder_buf: String,
    icon: Arc<egui::IconData>,
}

impl SettingsWindowState {
    pub fn new(cfg: &AppConfig) -> Self {
        let rgba = generate_app_icon_rgba(64);
        Self {
            open: false,
            tab: SettingsTab::General,
            draft: cfg.clone(),
            status_msg: None,
            save_folder_buf: cfg.annotate.save_folder.display().to_string(),
            icon: Arc::new(egui::IconData {
                rgba,
                width: 64,
                height: 64,
            }),
        }
    }

    pub fn sync_from_config(&mut self, cfg: &AppConfig) {
        self.draft = cfg.clone();
        self.save_folder_buf = cfg.annotate.save_folder.display().to_string();
    }
}

pub fn render_settings_viewport(
    ctx: &egui::Context,
    state: &mut SettingsWindowState,
    hotkey_errors: &[(String, String)],
) -> Vec<AppAction> {
    if !state.open {
        return Vec::new();
    }

    let mut actions = Vec::new();
    let builder = egui::ViewportBuilder::default()
        .with_title("CueMark Preferences")
        .with_inner_size([640.0, 520.0])
        .with_min_inner_size([520.0, 400.0])
        .with_icon(Arc::clone(&state.icon));

    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("cuemark_preferences"),
        builder,
        |ui, _class| {
            if ui.input(|i| i.viewport().close_requested()) {
                state.open = false;
                return;
            }

            let mut changed = false;
            egui::CentralPanel::default_margins().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for tab in SettingsTab::ALL {
                        if ui
                            .selectable_label(state.tab == tab, tab.title())
                            .clicked()
                        {
                            state.tab = tab;
                        }
                    }
                });
                ui.separator();

                if let Some(ref msg) = state.status_msg {
                    ui.colored_label(egui::Color32::from_rgb(255, 160, 64), msg);
                    ui.separator();
                }

                egui::ScrollArea::vertical().show(ui, |ui| match state.tab {
                    SettingsTab::General => {
                        changed |= render_general_tab(ui, state, &mut actions);
                    }
                    SettingsTab::Annotate => {
                        changed |= render_annotate_tab(ui, state);
                    }
                    SettingsTab::Whiteboard => {
                        changed |= render_whiteboard_tab(ui, &mut state.draft);
                    }
                    SettingsTab::Cursor => {
                        changed |= render_cursor_tab(ui, &mut state.draft);
                    }
                    SettingsTab::Spotlight => {
                        changed |= render_spotlight_tab(ui, &mut state.draft);
                    }
                    SettingsTab::Zoom => {
                        changed |= render_zoom_tab(ui, &mut state.draft);
                    }
                    SettingsTab::Shortcuts => {
                        changed |= render_shortcuts_tab(
                            ui,
                            &mut state.draft,
                            hotkey_errors,
                            &mut actions,
                        );
                    }
                });
            });

            if changed {
                let sanitized = state.draft.clone().sanitized();
                state.draft = sanitized.clone();
                actions.push(AppAction::ConfigChanged(sanitized));
            }
        },
    );

    actions
}

fn render_general_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    actions: &mut Vec<AppAction>,
) -> bool {
    let mut changed = false;
    ui.heading("General");
    ui.add_space(6.0);

    let mut launch = state.draft.general.launch_at_login;
    if ui.checkbox(&mut launch, "Launch CueMark at login").changed() {
        match permissions::set_launch_at_login(launch) {
            Ok(()) => {
                state.draft.general.launch_at_login = launch;
                state.status_msg = None;
                changed = true;
            }
            Err(err) => {
                state.status_msg = Some(format!("Launch at login update failed: {err}"));
            }
        }
    }

    changed |= ui
        .checkbox(
            &mut state.draft.general.annotate_active_screen_only,
            "Annotate active display only",
        )
        .changed();

    ui.add_space(12.0);
    ui.heading("Quick Actions");
    ui.horizontal_wrapped(|ui| {
        if ui.button("Toggle Annotate").clicked() {
            actions.push(AppAction::ToggleAnnotate {
                show_controls: None,
            });
        }
        if ui.button("Toggle Whiteboard").clicked() {
            actions.push(AppAction::ToggleWhiteboard);
        }
        if ui.button("Cursor Highlight").clicked() {
            actions.push(AppAction::ToggleCursorHighlight);
        }
        if ui.button("Spotlight").clicked() {
            actions.push(AppAction::ToggleSpotlight);
        }
        if ui.button("Live Zoom").clicked() {
            actions.push(AppAction::ToggleZoom);
        }
        if ui.button("Save Screenshot").clicked() {
            actions.push(AppAction::SaveScreenshot);
        }
    });

    ui.add_space(14.0);
    ui.separator();
    ui.label(format!("CueMark v{}", env!("CARGO_PKG_VERSION")));
    ui.label(format!("Config file: {}", AppConfig::config_path().display()));

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.button("Reset All Settings").clicked() {
            actions.push(AppAction::ResetAllSettings);
        }
        if ui.button("Quit CueMark").clicked() {
            actions.push(AppAction::Quit);
        }
    });

    changed
}

fn render_annotate_tab(ui: &mut egui::Ui, state: &mut SettingsWindowState) -> bool {
    let mut changed = false;
    let ann = &mut state.draft.annotate;
    ui.heading("Annotation");
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Mode:");
        changed |= ui
            .selectable_value(&mut ann.mode, AnnotateMode::Default, "Default (Draw)")
            .changed();
        changed |= ui
            .selectable_value(
                &mut ann.mode,
                AnnotateMode::Interactive,
                "Interactive (Hold Key to Draw)",
            )
            .changed();
    });

    ui.horizontal(|ui| {
        ui.label("Hold-Key Pass-Through:");
        changed |= ui
            .selectable_value(&mut ann.hold_key, HoldKey::CapsLock, "Caps Lock")
            .changed();
        changed |= ui
            .selectable_value(&mut ann.hold_key, HoldKey::RightOption, "Right Alt")
            .changed();
        changed |= ui
            .selectable_value(&mut ann.hold_key, HoldKey::Fn, "Fn")
            .changed();
    });
    if ann.hold_key == HoldKey::Fn {
        ui.small("Note: Fn is not exposed to apps on Windows/Linux; use Caps Lock or Right Alt.");
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Favorite Colors:");
        for c in &mut ann.favorite_colors {
            changed |= edit_rgba(ui, c);
        }
    });

    changed |= ui
        .add(egui::Slider::new(&mut ann.line_width, 1.0..=32.0).text("Line Width (pt)"))
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut ann.highlighter_width, 4.0..=96.0)
                .text("Highlighter Width (pt)"),
        )
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut ann.highlighter_opacity, 0.05..=1.0)
                .text("Highlighter Opacity"),
        )
        .changed();

    ui.horizontal(|ui| {
        ui.label("Font Family:");
        if ui
            .add(egui::TextEdit::singleline(&mut ann.font_family).desired_width(180.0))
            .changed()
        {
            changed = true;
        }
    });
    changed |= ui
        .add(egui::Slider::new(&mut ann.font_size, 8.0..=144.0).text("Font Size (pt)"))
        .changed();

    changed |= ui
        .checkbox(&mut ann.auto_erase, "Auto-erase strokes")
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut ann.auto_erase_delay_secs, 0.2..=30.0)
                .text("Auto-erase Delay (s)"),
        )
        .changed();

    changed |= ui
        .checkbox(&mut ann.show_controls_by_default, "Show floating Control Bar")
        .changed();
    changed |= ui
        .checkbox(
            &mut ann.hide_controls_while_drawing,
            "Hide Control Bar while drawing",
        )
        .changed();

    ui.horizontal(|ui| {
        ui.label("Screenshot Folder:");
        if ui
            .add(egui::TextEdit::singleline(&mut state.save_folder_buf).desired_width(300.0))
            .lost_focus()
        {
            let trimmed = state.save_folder_buf.trim();
            if !trimmed.is_empty() {
                ann.save_folder = std::path::PathBuf::from(trimmed);
                changed = true;
            }
        }
    });
    changed |= ui
        .checkbox(&mut ann.auto_save_on_exit, "Auto-save screenshot on clear/exit")
        .changed();
    changed |= ui
        .checkbox(
            &mut ann.copy_screenshot_to_clipboard,
            "Copy saved screenshot to clipboard",
        )
        .changed();

    changed
}

fn render_whiteboard_tab(ui: &mut egui::Ui, draft: &mut AppConfig) -> bool {
    let mut changed = false;
    let wb = &mut draft.whiteboard;
    ui.heading("Whiteboard");
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Background Color:");
        changed |= edit_rgba(ui, &mut wb.background_color);
    });
    changed |= ui
        .add(egui::Slider::new(&mut wb.opacity, 0.0..=1.0).text("Opacity"))
        .changed();

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label("Presets:");
        for preset in wb.presets.clone() {
            if ui.button(&preset.name).clicked() {
                wb.background_color = preset.color;
                changed = true;
            }
        }
    });

    changed
}

fn render_cursor_tab(ui: &mut egui::Ui, draft: &mut AppConfig) -> bool {
    let mut changed = false;
    let cur = &mut draft.cursor_highlight;
    ui.heading("Cursor Highlight");
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Shape:");
        changed |= ui
            .selectable_value(&mut cur.shape, OverlayShape::Circle, "Circle")
            .changed();
        changed |= ui
            .selectable_value(&mut cur.shape, OverlayShape::Squircle, "Squircle")
            .changed();
        changed |= ui
            .selectable_value(&mut cur.shape, OverlayShape::Rhombus, "Rhombus")
            .changed();
    });

    changed |= ui
        .add(egui::Slider::new(&mut cur.size, 16.0..=240.0).text("Halo Size (pt)"))
        .changed();
    ui.horizontal(|ui| {
        ui.label("Fill Color:");
        changed |= edit_rgba(ui, &mut cur.fill_color);
        ui.label("Border Color:");
        changed |= edit_rgba(ui, &mut cur.border_color);
    });
    changed |= ui
        .add(egui::Slider::new(&mut cur.border_width, 0.0..=16.0).text("Border Width (pt)"))
        .changed();

    ui.horizontal(|ui| {
        changed |= ui
            .checkbox(&mut cur.left_click_effect, "Left-click ripple")
            .changed();
        changed |= edit_rgba(ui, &mut cur.left_click_color);
    });
    ui.horizontal(|ui| {
        changed |= ui
            .checkbox(&mut cur.right_click_effect, "Right-click ripple")
            .changed();
        changed |= edit_rgba(ui, &mut cur.right_click_color);
    });

    changed |= ui
        .checkbox(&mut cur.show_only_on_clicks, "Show only on clicks")
        .changed();
    changed |= ui
        .checkbox(&mut cur.hide_when_inactive, "Hide when inactive")
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut cur.inactive_timeout_secs, 0.2..=30.0)
                .text("Inactive Timeout (s)"),
        )
        .changed();

    changed
}

fn render_spotlight_tab(ui: &mut egui::Ui, draft: &mut AppConfig) -> bool {
    let mut changed = false;
    let sp = &mut draft.spotlight;
    ui.heading("Spotlight");
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Shape:");
        changed |= ui
            .selectable_value(&mut sp.shape, SpotlightShape::Circle, "Circle")
            .changed();
        changed |= ui
            .selectable_value(&mut sp.shape, SpotlightShape::Squircle, "Squircle")
            .changed();
        changed |= ui
            .selectable_value(&mut sp.shape, SpotlightShape::Rectangle, "Rectangle")
            .changed();
    });

    changed |= ui
        .add(egui::Slider::new(&mut sp.size, 60.0..=900.0).text("Cutout Size (pt)"))
        .changed();
    changed |= ui
        .add(egui::Slider::new(&mut sp.aspect_ratio, 0.25..=4.0).text("Aspect Ratio"))
        .changed();

    ui.horizontal(|ui| {
        ui.label("Dim Color:");
        changed |= edit_rgba(ui, &mut sp.dim_color);
    });
    changed |= ui
        .add(egui::Slider::new(&mut sp.dim_opacity, 0.0..=0.98).text("Dim Opacity"))
        .changed();

    let mut has_border = sp.border_color.is_some();
    if ui.checkbox(&mut has_border, "Show cutout border").changed() {
        sp.border_color = if has_border {
            Some(Rgba::WHITE)
        } else {
            None
        };
        changed = true;
    }
    if let Some(ref mut col) = sp.border_color {
        ui.horizontal(|ui| {
            ui.label("Border Color:");
            changed |= edit_rgba(ui, col);
        });
        changed |= ui
            .add(egui::Slider::new(&mut sp.border_width, 0.0..=16.0).text("Border Width (pt)"))
            .changed();
    }

    changed |= ui
        .checkbox(&mut sp.hide_when_inactive, "Hide when inactive")
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut sp.inactive_timeout_secs, 0.2..=30.0)
                .text("Inactive Timeout (s)"),
        )
        .changed();

    changed
}

fn render_zoom_tab(ui: &mut egui::Ui, draft: &mut AppConfig) -> bool {
    let mut changed = false;
    let zm = &mut draft.zoom;
    ui.heading("Live Screen Zoom");
    ui.add_space(6.0);

    changed |= ui
        .checkbox(&mut zm.default_full_screen, "Default to Full-Screen Zoom")
        .changed();
    ui.horizontal(|ui| {
        ui.label("Lens Shape:");
        changed |= ui
            .selectable_value(&mut zm.lens_shape, SpotlightShape::Circle, "Circle")
            .changed();
        changed |= ui
            .selectable_value(&mut zm.lens_shape, SpotlightShape::Squircle, "Squircle")
            .changed();
        changed |= ui
            .selectable_value(&mut zm.lens_shape, SpotlightShape::Rectangle, "Rectangle")
            .changed();
    });
    changed |= ui
        .add(egui::Slider::new(&mut zm.lens_size, 120.0..=720.0).text("Lens Size (pt)"))
        .changed();
    changed |= ui
        .add(egui::Slider::new(&mut zm.zoom_level, 1.5..=8.0).text("Zoom Magnification"))
        .changed();
    ui.horizontal(|ui| {
        ui.label("Border Color:");
        changed |= edit_rgba(ui, &mut zm.border_color);
    });
    changed |= ui
        .add(egui::Slider::new(&mut zm.border_width, 0.0..=16.0).text("Border Width (pt)"))
        .changed();

    changed
}

fn render_shortcuts_tab(
    ui: &mut egui::Ui,
    draft: &mut AppConfig,
    hotkey_errors: &[(String, String)],
    actions: &mut Vec<AppAction>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.heading("Shortcuts");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Reset Shortcuts").clicked() {
                actions.push(AppAction::ResetShortcuts);
            }
        });
    });

    let conflicts = draft.shortcuts.conflicts();
    if !conflicts.is_empty() {
        for (a, b) in &conflicts {
            ui.colored_label(
                egui::Color32::from_rgb(255, 110, 90),
                format!("Shortcut conflict within scope: {a} vs {b}"),
            );
        }
    }
    for (name, err) in hotkey_errors {
        ui.colored_label(
            egui::Color32::from_rgb(255, 165, 64),
            format!("Hotkey warning ({name}): {err}"),
        );
    }
    ui.add_space(6.0);

    let sc = &mut draft.shortcuts;
    ui.strong("Global Shortcuts");
    changed |= shortcut_row(ui, "Annotate", &mut sc.annotate);
    changed |= shortcut_row(ui, "Annotate (No Controls)", &mut sc.annotate_no_controls);
    changed |= shortcut_row(ui, "Cursor Highlight", &mut sc.cursor_highlight);
    changed |= shortcut_row(ui, "Spotlight", &mut sc.spotlight);
    changed |= shortcut_row(ui, "Live Zoom", &mut sc.zoom);

    ui.add_space(6.0);
    ui.strong("Session Shortcuts");
    changed |= shortcut_row(ui, "Size Up", &mut sc.size_up);
    changed |= shortcut_row(ui, "Size Down", &mut sc.size_down);
    changed |= shortcut_row(ui, "Zoom In", &mut sc.zoom_in);
    changed |= shortcut_row(ui, "Zoom Out", &mut sc.zoom_out);
    changed |= shortcut_row(
        ui,
        "Toggle Fullscreen Zoom",
        &mut sc.toggle_fullscreen_zoom,
    );

    ui.add_space(6.0);
    ui.strong("Annotate Shortcuts");
    changed |= shortcut_row(ui, "Freehand", &mut sc.tool_freehand);
    changed |= shortcut_row(ui, "Highlighter", &mut sc.tool_highlighter);
    changed |= shortcut_row(ui, "Arrow", &mut sc.tool_arrow);
    changed |= shortcut_row(ui, "Rectangle", &mut sc.tool_rectangle);
    changed |= shortcut_row(ui, "Circle", &mut sc.tool_circle);
    changed |= shortcut_row(ui, "Text", &mut sc.tool_text);
    changed |= shortcut_row(ui, "Eraser", &mut sc.tool_eraser);
    changed |= shortcut_row(ui, "Toggle Whiteboard", &mut sc.toggle_whiteboard);
    changed |= shortcut_row(ui, "Color 1", &mut sc.color_1);
    changed |= shortcut_row(ui, "Color 2", &mut sc.color_2);
    changed |= shortcut_row(ui, "Color 3", &mut sc.color_3);
    changed |= shortcut_row(ui, "Color 4", &mut sc.color_4);
    changed |= shortcut_row(ui, "Color 5", &mut sc.color_5);
    changed |= shortcut_row(ui, "Gradient Palette", &mut sc.color_gradient);
    changed |= shortcut_row(ui, "Line Width -", &mut sc.line_width_down);
    changed |= shortcut_row(ui, "Line Width +", &mut sc.line_width_up);
    changed |= shortcut_row(ui, "Clear Canvas", &mut sc.clear);
    changed |= shortcut_row(ui, "Save Screenshot", &mut sc.save);
    changed |= shortcut_row(ui, "Shortcuts HUD", &mut sc.shortcuts_hud);

    changed
}

fn shortcut_row(ui: &mut egui::Ui, label: &str, spec: &mut ShortcutSpec) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([170.0, 20.0], egui::Label::new(label));
        changed |= ui.checkbox(&mut spec.ctrl, "Ctrl").changed();
        changed |= ui.checkbox(&mut spec.alt, "Alt").changed();
        changed |= ui.checkbox(&mut spec.shift, "Shift").changed();
        changed |= ui.checkbox(&mut spec.cmd, "Super").changed();
        changed |= ui
            .add(egui::TextEdit::singleline(&mut spec.key).desired_width(88.0))
            .changed();
        ui.weak(spec.desktop_display_label());
    });
    changed
}

fn edit_rgba(ui: &mut egui::Ui, color: &mut Rgba) -> bool {
    let c = color.clamped();
    let mut srgba = [
        (c.r * 255.0).round() as u8,
        (c.g * 255.0).round() as u8,
        (c.b * 255.0).round() as u8,
        (c.a * 255.0).round() as u8,
    ];
    if ui.color_edit_button_srgba_unmultiplied(&mut srgba).changed() {
        *color = Rgba::new(
            f64::from(srgba[0]) / 255.0,
            f64::from(srgba[1]) / 255.0,
            f64::from(srgba[2]) / 255.0,
            f64::from(srgba[3]) / 255.0,
        );
        return true;
    }
    false
}
