use crate::geometry::Rgba;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
    Serialize(toml::ser::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "config I/O error: {err}"),
            Self::Parse(err) => write!(f, "config parse error: {err}"),
            Self::Serialize(err) => write!(f, "config serialize error: {err}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<std::io::Error> for ConfigError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<toml::de::Error> for ConfigError {
    fn from(value: toml::de::Error) -> Self {
        Self::Parse(value)
    }
}

impl From<toml::ser::Error> for ConfigError {
    fn from(value: toml::ser::Error) -> Self {
        Self::Serialize(value)
    }
}

fn hex(s: &str) -> Rgba {
    Rgba::from_hex(s).expect("valid static hex color")
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|s| !s.is_empty()))
        .map(PathBuf::from)
}

pub fn default_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Helvetica Neue"
    }
    #[cfg(target_os = "windows")]
    {
        "Segoe UI"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Sans"
    }
}

fn default_save_folder() -> PathBuf {
    match home_dir() {
        Some(home) => home.join("Pictures").join("CueMark"),
        None => PathBuf::from("Pictures").join("CueMark"),
    }
}

pub fn expand_tilde(path: &Path) -> PathBuf {
    if let Ok(stripped) = path.strip_prefix("~")
        && let Some(home) = home_dir()
    {
        return home.join(stripped);
    }
    path.to_path_buf()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub launch_at_login: bool,
    pub show_in_dock: bool,
    pub hide_menu_bar_icon: bool,
    pub annotate_active_screen_only: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            show_in_dock: false,
            hide_menu_bar_icon: false,
            annotate_active_screen_only: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotateMode {
    #[default]
    Default,
    Interactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldKey {
    #[default]
    Fn,
    CapsLock,
    RightOption,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnotateConfig {
    pub mode: AnnotateMode,
    pub hold_key: HoldKey,
    pub favorite_colors: [Rgba; 5],
    pub gradient_palettes: Vec<(Rgba, Rgba)>,
    pub line_width: f64,
    pub highlighter_width: f64,
    pub highlighter_opacity: f64,
    pub font_family: String,
    pub font_size: f64,
    pub auto_erase: bool,
    pub auto_erase_delay_secs: f64,
    pub show_controls_by_default: bool,
    pub hide_controls_while_drawing: bool,
    pub save_folder: PathBuf,
    pub auto_save_on_exit: bool,
    pub copy_screenshot_to_clipboard: bool,
    pub control_bar_origin: Option<(f64, f64)>,
}

impl Default for AnnotateConfig {
    fn default() -> Self {
        Self {
            mode: AnnotateMode::Default,
            hold_key: HoldKey::Fn,
            favorite_colors: [
                hex("#FF3B30"), // Red
                hex("#007AFF"), // Blue
                hex("#34C759"), // Green
                hex("#FFB800"), // Yellow/Amber
                hex("#AF52DE"), // Purple
            ],
            gradient_palettes: vec![
                (hex("#FF512F"), hex("#DD2476")),
                (hex("#007AFF"), hex("#00D2FF")),
                (hex("#11998E"), hex("#38EF7D")),
                (hex("#FF9966"), hex("#AF52DE")),
                (hex("#7F00FF"), hex("#E100FF")),
                (hex("#F7971E"), hex("#FFD200")),
            ],
            line_width: 4.0,
            highlighter_width: 22.0,
            highlighter_opacity: 0.38,
            font_family: default_font_family().to_string(),
            font_size: 24.0,
            auto_erase: false,
            auto_erase_delay_secs: 2.5,
            show_controls_by_default: true,
            hide_controls_while_drawing: false,
            save_folder: default_save_folder(),
            auto_save_on_exit: false,
            copy_screenshot_to_clipboard: true,
            control_bar_origin: None,
        }
    }
}

impl AnnotateConfig {
    pub fn resolved_save_folder(&self) -> PathBuf {
        expand_tilde(&self.save_folder)
    }

    fn sanitize(&mut self) {
        self.line_width = self.line_width.clamp(1.0, 32.0);
        self.highlighter_width = self.highlighter_width.clamp(4.0, 96.0);
        self.highlighter_opacity = self.highlighter_opacity.clamp(0.05, 1.0);
        self.font_size = self.font_size.clamp(8.0, 144.0);
        self.auto_erase_delay_secs = self.auto_erase_delay_secs.clamp(0.2, 30.0);
        for c in &mut self.favorite_colors {
            *c = c.clamped();
        }
        if self.gradient_palettes.is_empty() {
            self.gradient_palettes = Self::default().gradient_palettes;
        } else {
            for (a, b) in &mut self.gradient_palettes {
                *a = a.clamped();
                *b = b.clamped();
            }
        }
        if self.font_family.trim().is_empty() {
            self.font_family = default_font_family().to_string();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardPreset {
    pub name: String,
    pub color: Rgba,
}

impl Default for BoardPreset {
    fn default() -> Self {
        Self {
            name: "White".to_string(),
            color: hex("#FFFFFF"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WhiteboardConfig {
    pub background_color: Rgba,
    pub opacity: f64,
    pub presets: Vec<BoardPreset>,
}

impl Default for WhiteboardConfig {
    fn default() -> Self {
        Self {
            background_color: hex("#FFFFFF"),
            opacity: 1.0,
            presets: vec![
                BoardPreset {
                    name: "White".to_string(),
                    color: hex("#FFFFFF"),
                },
                BoardPreset {
                    name: "Blackboard".to_string(),
                    color: hex("#141416"),
                },
                BoardPreset {
                    name: "Chalk Green".to_string(),
                    color: hex("#1E3A2F"),
                },
            ],
        }
    }
}

impl WhiteboardConfig {
    fn sanitize(&mut self) {
        self.background_color = self.background_color.clamped();
        self.opacity = self.opacity.clamp(0.0, 1.0);
        for p in &mut self.presets {
            p.color = p.color.clamped();
        }
        if self.presets.is_empty() {
            self.presets = Self::default().presets;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayShape {
    #[default]
    Circle,
    Squircle,
    Rhombus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotlightShape {
    #[default]
    Circle,
    Squircle,
    Rectangle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorHighlightConfig {
    pub shape: OverlayShape,
    pub size: f64,
    pub fill_color: Rgba,
    pub border_color: Rgba,
    pub border_width: f64,
    pub left_click_effect: bool,
    pub left_click_color: Rgba,
    pub right_click_effect: bool,
    pub right_click_color: Rgba,
    pub show_only_on_clicks: bool,
    pub hide_when_inactive: bool,
    pub inactive_timeout_secs: f64,
}

impl Default for CursorHighlightConfig {
    fn default() -> Self {
        Self {
            shape: OverlayShape::Circle,
            size: 56.0,
            fill_color: hex("#FFB800").with_alpha(0.32),
            border_color: hex("#FFB800").with_alpha(0.9),
            border_width: 3.0,
            left_click_effect: true,
            left_click_color: hex("#007AFF").with_alpha(0.85),
            right_click_effect: true,
            right_click_color: hex("#FF3B30").with_alpha(0.85),
            show_only_on_clicks: false,
            hide_when_inactive: true,
            inactive_timeout_secs: 2.0,
        }
    }
}

impl CursorHighlightConfig {
    fn sanitize(&mut self) {
        self.size = self.size.clamp(16.0, 240.0);
        self.border_width = self.border_width.clamp(0.0, 16.0);
        self.inactive_timeout_secs = self.inactive_timeout_secs.clamp(0.2, 30.0);
        self.fill_color = self.fill_color.clamped();
        self.border_color = self.border_color.clamped();
        self.left_click_color = self.left_click_color.clamped();
        self.right_click_color = self.right_click_color.clamped();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpotlightConfig {
    pub shape: SpotlightShape,
    pub size: f64,
    pub aspect_ratio: f64,
    pub dim_color: Rgba,
    pub dim_opacity: f64,
    pub border_color: Option<Rgba>,
    pub border_width: f64,
    pub hide_when_inactive: bool,
    pub inactive_timeout_secs: f64,
}

impl Default for SpotlightConfig {
    fn default() -> Self {
        Self {
            shape: SpotlightShape::Circle,
            size: 260.0,
            aspect_ratio: 1.0,
            dim_color: Rgba::BLACK,
            dim_opacity: 0.65,
            border_color: None,
            border_width: 2.0,
            hide_when_inactive: false,
            inactive_timeout_secs: 3.0,
        }
    }
}

impl SpotlightConfig {
    fn sanitize(&mut self) {
        self.size = self.size.clamp(60.0, 900.0);
        self.aspect_ratio = self.aspect_ratio.clamp(0.25, 4.0);
        self.dim_opacity = self.dim_opacity.clamp(0.0, 0.98);
        self.border_width = self.border_width.clamp(0.0, 16.0);
        self.inactive_timeout_secs = self.inactive_timeout_secs.clamp(0.2, 30.0);
        self.dim_color = self.dim_color.clamped();
        self.border_color = self.border_color.map(Rgba::clamped);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomConfig {
    pub default_full_screen: bool,
    pub lens_shape: SpotlightShape,
    pub lens_size: f64,
    pub zoom_level: f64,
    pub border_color: Rgba,
    pub border_width: f64,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        Self {
            default_full_screen: false,
            lens_shape: SpotlightShape::Circle,
            lens_size: 280.0,
            zoom_level: 2.5,
            border_color: Rgba::new(1.0, 1.0, 1.0, 0.85),
            border_width: 3.0,
        }
    }
}

impl ZoomConfig {
    fn sanitize(&mut self) {
        self.lens_size = self.lens_size.clamp(120.0, 720.0);
        self.zoom_level = self.zoom_level.clamp(1.5, 8.0);
        self.border_width = self.border_width.clamp(0.0, 16.0);
        self.border_color = self.border_color.clamped();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSpec {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

impl ShortcutSpec {
    pub fn new(key: impl Into<String>, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Self {
        Self {
            key: key.into(),
            ctrl,
            alt,
            shift,
            cmd,
        }
    }

    pub fn plain(key: impl Into<String>) -> Self {
        Self::new(key, false, false, false, false)
    }

    pub fn ctrl(key: impl Into<String>) -> Self {
        Self::new(key, true, false, false, false)
    }

    pub fn ctrl_alt(key: impl Into<String>) -> Self {
        Self::new(key, true, true, false, false)
    }

    pub fn display_label(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push('⌃');
        }
        if self.alt {
            out.push('⌥');
        }
        if self.shift {
            out.push('⇧');
        }
        if self.cmd {
            out.push('⌘');
        }
        out.push_str(&format_key_label(&self.key));
        out
    }

    pub fn desktop_display_label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.cmd {
            parts.push("Super");
        }
        let key = format_desktop_key_label(&self.key);
        if parts.is_empty() {
            key
        } else {
            format!("{}+{key}", parts.join("+"))
        }
    }

    pub fn matches_key(&self, key: &str, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> bool {
        if self.key.trim().is_empty() {
            return false;
        }
        self.ctrl == ctrl
            && self.alt == alt
            && self.shift == shift
            && self.cmd == cmd
            && normalize_key(&self.key) == normalize_key(key)
    }

    fn normalized_signature(&self) -> Option<(String, bool, bool, bool, bool)> {
        let k = normalize_key(&self.key);
        if k.is_empty() {
            return None;
        }
        Some((k, self.ctrl, self.alt, self.shift, self.cmd))
    }
}

fn normalize_key(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed {
        "\x7f" | "\u{8}" => "backspace".to_string(),
        "\x1b" => "escape".to_string(),
        "\r" | "\n" => "return".to_string(),
        "\t" => "tab".to_string(),
        " " => "space".to_string(),
        _ => {
            let lower = trimmed.to_ascii_lowercase();
            match lower.as_str() {
                "backspace" | "delete_back" => "backspace".to_string(),
                "esc" | "escape" => "escape".to_string(),
                "enter" | "return" => "return".to_string(),
                "space" | "spacebar" => "space".to_string(),
                _ => lower,
            }
        }
    }
}

fn format_key_label(raw: &str) -> String {
    match normalize_key(raw).as_str() {
        "backspace" => "⌫".to_string(),
        "delete" | "forwarddelete" => "⌦".to_string(),
        "escape" => "⎋".to_string(),
        "return" => "↩".to_string(),
        "tab" => "⇥".to_string(),
        "space" => "␣".to_string(),
        "up" | "arrowup" => "↑".to_string(),
        "down" | "arrowdown" => "↓".to_string(),
        "left" | "arrowleft" => "←".to_string(),
        "right" | "arrowright" => "→".to_string(),
        other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphabetic() => {
            other.to_ascii_uppercase()
        }
        other
            if other
                .strip_prefix('f')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=20).contains(&n)) =>
        {
            other.to_ascii_uppercase()
        }
        other => other.to_string(),
    }
}

fn format_desktop_key_label(raw: &str) -> String {
    match normalize_key(raw).as_str() {
        "backspace" => "Backspace".to_string(),
        "delete" | "forwarddelete" => "Del".to_string(),
        "escape" => "Esc".to_string(),
        "return" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "up" | "arrowup" => "Up".to_string(),
        "down" | "arrowdown" => "Down".to_string(),
        "left" | "arrowleft" => "Left".to_string(),
        "right" | "arrowright" => "Right".to_string(),
        other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphabetic() => {
            other.to_ascii_uppercase()
        }
        other
            if other
                .strip_prefix('f')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=20).contains(&n)) =>
        {
            other.to_ascii_uppercase()
        }
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutsConfig {
    // Global shortcuts
    pub annotate: ShortcutSpec,
    pub annotate_no_controls: ShortcutSpec,
    pub cursor_highlight: ShortcutSpec,
    pub spotlight: ShortcutSpec,
    pub zoom: ShortcutSpec,

    // Session shortcuts
    pub size_up: ShortcutSpec,
    pub size_down: ShortcutSpec,
    pub zoom_in: ShortcutSpec,
    pub zoom_out: ShortcutSpec,
    pub toggle_fullscreen_zoom: ShortcutSpec,

    // Annotate shortcuts
    pub tool_freehand: ShortcutSpec,
    pub tool_highlighter: ShortcutSpec,
    pub tool_arrow: ShortcutSpec,
    pub tool_rectangle: ShortcutSpec,
    pub tool_circle: ShortcutSpec,
    pub tool_text: ShortcutSpec,
    pub tool_eraser: ShortcutSpec,
    pub toggle_whiteboard: ShortcutSpec,
    pub color_1: ShortcutSpec,
    pub color_2: ShortcutSpec,
    pub color_3: ShortcutSpec,
    pub color_4: ShortcutSpec,
    pub color_5: ShortcutSpec,
    pub color_gradient: ShortcutSpec,
    pub line_width_down: ShortcutSpec,
    pub line_width_up: ShortcutSpec,
    pub clear: ShortcutSpec,
    pub save: ShortcutSpec,
    pub shortcuts_hud: ShortcutSpec,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            annotate: ShortcutSpec::ctrl("A"),
            annotate_no_controls: ShortcutSpec::ctrl_alt("A"),
            cursor_highlight: ShortcutSpec::ctrl("S"),
            spotlight: ShortcutSpec::ctrl("L"),
            zoom: ShortcutSpec::ctrl("Z"),

            size_up: ShortcutSpec::ctrl("="),
            size_down: ShortcutSpec::ctrl("-"),
            zoom_in: ShortcutSpec::ctrl("."),
            zoom_out: ShortcutSpec::ctrl(","),
            toggle_fullscreen_zoom: ShortcutSpec::ctrl("/"),

            tool_freehand: ShortcutSpec::plain("F"),
            tool_highlighter: ShortcutSpec::plain("H"),
            tool_arrow: ShortcutSpec::plain("A"),
            tool_rectangle: ShortcutSpec::plain("R"),
            tool_circle: ShortcutSpec::plain("C"),
            tool_text: ShortcutSpec::plain("T"),
            tool_eraser: ShortcutSpec::plain("E"),
            toggle_whiteboard: ShortcutSpec::plain("W"),
            color_1: ShortcutSpec::plain("1"),
            color_2: ShortcutSpec::plain("2"),
            color_3: ShortcutSpec::plain("3"),
            color_4: ShortcutSpec::plain("4"),
            color_5: ShortcutSpec::plain("5"),
            color_gradient: ShortcutSpec::plain("6"),
            line_width_down: ShortcutSpec::plain("["),
            line_width_up: ShortcutSpec::plain("]"),
            clear: ShortcutSpec::plain("Backspace"),
            save: ShortcutSpec::plain("S"),
            shortcuts_hud: ShortcutSpec::plain("/"),
        }
    }
}

impl ShortcutsConfig {
    pub fn conflicts(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();

        let global: [(&str, &ShortcutSpec); 5] = [
            ("annotate", &self.annotate),
            ("annotate_no_controls", &self.annotate_no_controls),
            ("cursor_highlight", &self.cursor_highlight),
            ("spotlight", &self.spotlight),
            ("zoom", &self.zoom),
        ];
        collect_scope_conflicts(&global, &mut out);

        let session: [(&str, &ShortcutSpec); 5] = [
            ("size_up", &self.size_up),
            ("size_down", &self.size_down),
            ("zoom_in", &self.zoom_in),
            ("zoom_out", &self.zoom_out),
            ("toggle_fullscreen_zoom", &self.toggle_fullscreen_zoom),
        ];
        collect_scope_conflicts(&session, &mut out);

        let annotate: [(&str, &ShortcutSpec); 19] = [
            ("tool_freehand", &self.tool_freehand),
            ("tool_highlighter", &self.tool_highlighter),
            ("tool_arrow", &self.tool_arrow),
            ("tool_rectangle", &self.tool_rectangle),
            ("tool_circle", &self.tool_circle),
            ("tool_text", &self.tool_text),
            ("tool_eraser", &self.tool_eraser),
            ("toggle_whiteboard", &self.toggle_whiteboard),
            ("color_1", &self.color_1),
            ("color_2", &self.color_2),
            ("color_3", &self.color_3),
            ("color_4", &self.color_4),
            ("color_5", &self.color_5),
            ("color_gradient", &self.color_gradient),
            ("line_width_down", &self.line_width_down),
            ("line_width_up", &self.line_width_up),
            ("clear", &self.clear),
            ("save", &self.save),
            ("shortcuts_hud", &self.shortcuts_hud),
        ];
        collect_scope_conflicts(&annotate, &mut out);

        out
    }
}

fn collect_scope_conflicts(items: &[(&str, &ShortcutSpec)], out: &mut Vec<(String, String)>) {
    let mut seen: HashMap<(String, bool, bool, bool, bool), Vec<&str>> = HashMap::new();
    for &(name, spec) in items {
        if let Some(sig) = spec.normalized_signature() {
            let group = seen.entry(sig).or_default();
            for &prev in group.iter() {
                out.push((prev.to_string(), name.to_string()));
            }
            group.push(name);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub annotate: AnnotateConfig,
    pub whiteboard: WhiteboardConfig,
    pub cursor_highlight: CursorHighlightConfig,
    pub spotlight: SpotlightConfig,
    pub zoom: ZoomConfig,
    pub shortcuts: ShortcutsConfig,
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            match home_dir() {
                Some(home) => home
                    .join("Library")
                    .join("Application Support")
                    .join("CueMark")
                    .join("config.toml"),
                None => PathBuf::from("config.toml"),
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = std::env::var_os("APPDATA").filter(|s| !s.is_empty()) {
                return PathBuf::from(appdata).join("CueMark").join("config.toml");
            }
            match home_dir() {
                Some(home) => home
                    .join("AppData")
                    .join("Roaming")
                    .join("CueMark")
                    .join("config.toml"),
                None => PathBuf::from("config.toml"),
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()) {
                return PathBuf::from(xdg).join("cuemark").join("config.toml");
            }
            match home_dir() {
                Some(home) => home.join(".config").join("cuemark").join("config.toml"),
                None => PathBuf::from("config.toml"),
            }
        }
    }

    pub fn sanitized(mut self) -> Self {
        self.annotate.sanitize();
        self.whiteboard.sanitize();
        self.cursor_highlight.sanitize();
        self.spotlight.sanitize();
        self.zoom.sanitize();
        self
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let raw = fs::read_to_string(path)?;
        let parsed: Self = toml::from_str(&raw)?;
        Ok(parsed.sanitized())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let clean = self.clone().sanitized();
        let body = toml::to_string_pretty(&clean)?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml");
        let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));

        {
            let mut f = fs::File::create(&tmp_path)?;
            f.write_all(body.as_bytes())?;
            f.sync_all()?;
        }

        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io(err));
        }

        Ok(())
    }

    pub fn load_or_default() -> Self {
        let path = Self::config_path();
        if !path.exists() {
            return Self::default();
        }
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&Self::config_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_conflict_free() {
        let cfg = AppConfig::default();
        assert!(cfg.shortcuts.conflicts().is_empty());
        assert_eq!(cfg.annotate.line_width, 4.0);
        assert_eq!(cfg.annotate.font_family, default_font_family());
        assert_eq!(cfg.whiteboard.presets.len(), 3);
        assert_eq!(cfg.whiteboard.presets[0].color, hex("#FFFFFF"));
        assert_eq!(cfg.whiteboard.presets[1].color, hex("#141416"));
        assert_eq!(cfg.whiteboard.presets[2].color, hex("#1E3A2F"));
        assert!(cfg.annotate.gradient_palettes.len() >= 5);
        assert_eq!(cfg.zoom.zoom_level, 2.5);
    }

    #[test]
    fn partial_toml_preserves_defaults_and_sanitizes_bounds() {
        let partial = r#"
[annotate]
line_width = 999.0
auto_erase = true

[zoom]
zoom_level = 0.25
"#;
        let parsed: AppConfig = toml::from_str(partial).unwrap();
        let clean = parsed.sanitized();
        assert_eq!(clean.annotate.line_width, 32.0);
        assert!(clean.annotate.auto_erase);
        assert_eq!(clean.annotate.font_family, default_font_family());
        assert_eq!(clean.zoom.zoom_level, 1.5);
        assert!(clean.shortcuts.conflicts().is_empty());
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cuemark-cfg-test-{}", std::process::id()));
        let path = dir.join("nested").join("config.toml");

        let mut cfg = AppConfig::default();
        cfg.general.show_in_dock = true;
        cfg.annotate.auto_erase = true;
        cfg.annotate.control_bar_origin = Some((120.5, 42.0));
        cfg.zoom.zoom_level = 3.5;

        cfg.save_to(&path).unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded, cfg);

        // Verify saving again cleanly overwrites existing config file across OSes
        cfg.zoom.zoom_level = 4.25;
        cfg.save_to(&path).unwrap();
        let reloaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(reloaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shortcut_labels_matching_and_conflicts() {
        let cfg = ShortcutsConfig::default();
        assert_eq!(cfg.annotate.display_label(), "⌃A");
        assert_eq!(cfg.annotate_no_controls.display_label(), "⌃⌥A");
        assert_eq!(cfg.clear.display_label(), "⌫");
        assert_eq!(cfg.save.display_label(), "S");
        assert_eq!(cfg.annotate.desktop_display_label(), "Ctrl+A");
        assert_eq!(cfg.annotate_no_controls.desktop_display_label(), "Ctrl+Alt+A");
        assert_eq!(cfg.clear.desktop_display_label(), "Backspace");
        assert_eq!(cfg.save.desktop_display_label(), "S");

        assert!(cfg.annotate.matches_key("a", true, false, false, false));
        assert!(!cfg.annotate.matches_key("a", false, false, false, false));
        assert!(cfg.clear.matches_key("Backspace", false, false, false, false));
        assert!(cfg.clear.matches_key("\x7f", false, false, false, false));

        let mut dup = cfg.clone();
        dup.spotlight = ShortcutSpec::ctrl("s");
        let conflicts = dup.conflicts();
        assert_eq!(
            conflicts,
            vec![("cursor_highlight".to_string(), "spotlight".to_string())]
        );

        // Cross-scope identical shortcuts do not report as intra-scope conflict
        let mut cross = cfg;
        cross.save = ShortcutSpec::ctrl("A");
        assert!(cross.conflicts().is_empty());
    }
}
