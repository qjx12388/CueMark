use crate::actions::{ActionCallback, AppAction};
use crate::config::{
    AnnotateMode, AppConfig, HoldKey, OverlayShape, ShortcutSpec, ShortcutsConfig, SpotlightShape,
};
use crate::geometry::Rgba;
use crate::permissions::{self, PrivacyPane};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSBackingStoreType,
    NSBezelStyle, NSBezierPath, NSBorderType, NSBox, NSBoxType, NSButton, NSColor, NSColorPanel,
    NSColorSpace, NSColorWell, NSColorWellStyle, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSFont, NSFontManager, NSGradient,
    NSImage, NSLayoutAttribute, NSLayoutConstraint, NSLayoutConstraintOrientation, NSLayoutGuide,
    NSLayoutPriorityDefaultHigh, NSLayoutPriorityDefaultLow, NSLineBreakMode, NSModalResponseOK,
    NSOpenPanel, NSPopUpButton, NSResponder, NSScrollView, NSSlider, NSStackView, NSSwitch,
    NSTextAlignment, NSTextField, NSTitlePosition, NSToolbar, NSToolbarDelegate,
    NSToolbarDisplayMode, NSToolbarIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
    NSWindowToolbarStyle,
};
use objc2_foundation::{
    NSArray, NSEdgeInsets, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString, NSURL,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

const WINDOW_WIDTH: f64 = 660.0;
const WINDOW_HEIGHT: f64 = 560.0;
const LABEL_WIDTH: f64 = 198.0;
const VALUE_LABEL_WIDTH: f64 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Annotate,
    Whiteboard,
    Cursor,
    Spotlight,
    Zoom,
    Shortcuts,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::General,
        Self::Annotate,
        Self::Whiteboard,
        Self::Cursor,
        Self::Spotlight,
        Self::Zoom,
        Self::Shortcuts,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Annotate => "annotate",
            Self::Whiteboard => "whiteboard",
            Self::Cursor => "cursor",
            Self::Spotlight => "spotlight",
            Self::Zoom => "zoom",
            Self::Shortcuts => "shortcuts",
        }
    }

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

    fn symbol(self) -> &'static str {
        match self {
            Self::General => "gearshape",
            Self::Annotate => "pencil.tip",
            Self::Whiteboard => "rectangle.on.rectangle",
            Self::Cursor => "cursorarrow.rays",
            Self::Spotlight => "flashlight.on.fill",
            Self::Zoom => "magnifyingglass",
            Self::Shortcuts => "keyboard",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.id() == id)
    }

    fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Annotate => 1,
            Self::Whiteboard => 2,
            Self::Cursor => 3,
            Self::Spotlight => 4,
            Self::Zoom => 5,
            Self::Shortcuts => 6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum SwitchField {
    LaunchAtLogin = 1,
    ShowInDock = 2,
    HideMenuBarIcon = 3,
    AnnotateActiveScreenOnly = 4,
    AutoErase = 5,
    ShowControlsByDefault = 6,
    HideControlsWhileDrawing = 7,
    AutoSaveOnExit = 8,
    CopyScreenshotToClipboard = 9,
    CursorLeftClickEffect = 10,
    CursorRightClickEffect = 11,
    CursorShowOnlyOnClicks = 12,
    CursorHideWhenInactive = 13,
    SpotlightBorderEnabled = 14,
    SpotlightHideWhenInactive = 15,
    ZoomDefaultFullScreen = 16,
}

impl SwitchField {
    const ALL: [Self; 16] = [
        Self::LaunchAtLogin,
        Self::ShowInDock,
        Self::HideMenuBarIcon,
        Self::AnnotateActiveScreenOnly,
        Self::AutoErase,
        Self::ShowControlsByDefault,
        Self::HideControlsWhileDrawing,
        Self::AutoSaveOnExit,
        Self::CopyScreenshotToClipboard,
        Self::CursorLeftClickEffect,
        Self::CursorRightClickEffect,
        Self::CursorShowOnlyOnClicks,
        Self::CursorHideWhenInactive,
        Self::SpotlightBorderEnabled,
        Self::SpotlightHideWhenInactive,
        Self::ZoomDefaultFullScreen,
    ];

    fn from_tag(tag: isize) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| *f as isize == tag)
    }

    fn get(self, cfg: &AppConfig) -> bool {
        match self {
            Self::LaunchAtLogin => cfg.general.launch_at_login,
            Self::ShowInDock => cfg.general.show_in_dock,
            Self::HideMenuBarIcon => cfg.general.hide_menu_bar_icon,
            Self::AnnotateActiveScreenOnly => cfg.general.annotate_active_screen_only,
            Self::AutoErase => cfg.annotate.auto_erase,
            Self::ShowControlsByDefault => cfg.annotate.show_controls_by_default,
            Self::HideControlsWhileDrawing => cfg.annotate.hide_controls_while_drawing,
            Self::AutoSaveOnExit => cfg.annotate.auto_save_on_exit,
            Self::CopyScreenshotToClipboard => cfg.annotate.copy_screenshot_to_clipboard,
            Self::CursorLeftClickEffect => cfg.cursor_highlight.left_click_effect,
            Self::CursorRightClickEffect => cfg.cursor_highlight.right_click_effect,
            Self::CursorShowOnlyOnClicks => cfg.cursor_highlight.show_only_on_clicks,
            Self::CursorHideWhenInactive => cfg.cursor_highlight.hide_when_inactive,
            Self::SpotlightBorderEnabled => cfg.spotlight.border_color.is_some(),
            Self::SpotlightHideWhenInactive => cfg.spotlight.hide_when_inactive,
            Self::ZoomDefaultFullScreen => cfg.zoom.default_full_screen,
        }
    }

    fn set(self, cfg: &mut AppConfig, val: bool, fallback_spotlight_border: Rgba) {
        match self {
            Self::LaunchAtLogin => cfg.general.launch_at_login = val,
            Self::ShowInDock => cfg.general.show_in_dock = val,
            Self::HideMenuBarIcon => cfg.general.hide_menu_bar_icon = val,
            Self::AnnotateActiveScreenOnly => cfg.general.annotate_active_screen_only = val,
            Self::AutoErase => cfg.annotate.auto_erase = val,
            Self::ShowControlsByDefault => cfg.annotate.show_controls_by_default = val,
            Self::HideControlsWhileDrawing => cfg.annotate.hide_controls_while_drawing = val,
            Self::AutoSaveOnExit => cfg.annotate.auto_save_on_exit = val,
            Self::CopyScreenshotToClipboard => cfg.annotate.copy_screenshot_to_clipboard = val,
            Self::CursorLeftClickEffect => cfg.cursor_highlight.left_click_effect = val,
            Self::CursorRightClickEffect => cfg.cursor_highlight.right_click_effect = val,
            Self::CursorShowOnlyOnClicks => cfg.cursor_highlight.show_only_on_clicks = val,
            Self::CursorHideWhenInactive => cfg.cursor_highlight.hide_when_inactive = val,
            Self::SpotlightBorderEnabled => {
                if val {
                    if cfg.spotlight.border_color.is_none() {
                        cfg.spotlight.border_color = Some(fallback_spotlight_border);
                    }
                } else {
                    cfg.spotlight.border_color = None;
                }
            }
            Self::SpotlightHideWhenInactive => cfg.spotlight.hide_when_inactive = val,
            Self::ZoomDefaultFullScreen => cfg.zoom.default_full_screen = val,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum SliderField {
    AnnotateLineWidth = 101,
    AnnotateHighlighterWidth = 102,
    AnnotateHighlighterOpacity = 103,
    AnnotateFontSize = 104,
    AnnotateAutoEraseDelay = 105,
    WhiteboardOpacity = 106,
    CursorSize = 107,
    CursorBorderWidth = 108,
    CursorInactiveTimeout = 109,
    SpotlightSize = 110,
    SpotlightAspectRatio = 111,
    SpotlightDimOpacity = 112,
    SpotlightBorderWidth = 113,
    SpotlightInactiveTimeout = 114,
    ZoomLensSize = 115,
    ZoomLevel = 116,
    ZoomBorderWidth = 117,
}

impl SliderField {
    const ALL: [Self; 17] = [
        Self::AnnotateLineWidth,
        Self::AnnotateHighlighterWidth,
        Self::AnnotateHighlighterOpacity,
        Self::AnnotateFontSize,
        Self::AnnotateAutoEraseDelay,
        Self::WhiteboardOpacity,
        Self::CursorSize,
        Self::CursorBorderWidth,
        Self::CursorInactiveTimeout,
        Self::SpotlightSize,
        Self::SpotlightAspectRatio,
        Self::SpotlightDimOpacity,
        Self::SpotlightBorderWidth,
        Self::SpotlightInactiveTimeout,
        Self::ZoomLensSize,
        Self::ZoomLevel,
        Self::ZoomBorderWidth,
    ];

    fn from_tag(tag: isize) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| *f as isize == tag)
    }

    fn bounds(self) -> (f64, f64) {
        match self {
            Self::AnnotateLineWidth => (1.0, 32.0),
            Self::AnnotateHighlighterWidth => (8.0, 64.0),
            Self::AnnotateHighlighterOpacity => (0.15, 0.85),
            Self::AnnotateFontSize => (12.0, 72.0),
            Self::AnnotateAutoEraseDelay => (0.5, 10.0),
            Self::WhiteboardOpacity => (0.2, 1.0),
            Self::CursorSize => (24.0, 160.0),
            Self::CursorBorderWidth => (0.0, 12.0),
            Self::CursorInactiveTimeout => (0.5, 10.0),
            Self::SpotlightSize => (80.0, 700.0),
            Self::SpotlightAspectRatio => (0.5, 2.0),
            Self::SpotlightDimOpacity => (0.2, 0.95),
            Self::SpotlightBorderWidth => (0.0, 8.0),
            Self::SpotlightInactiveTimeout => (0.5, 10.0),
            Self::ZoomLensSize => (140.0, 640.0),
            Self::ZoomLevel => (1.5, 8.0),
            Self::ZoomBorderWidth => (0.0, 10.0),
        }
    }

    fn get(self, cfg: &AppConfig) -> f64 {
        match self {
            Self::AnnotateLineWidth => cfg.annotate.line_width,
            Self::AnnotateHighlighterWidth => cfg.annotate.highlighter_width,
            Self::AnnotateHighlighterOpacity => cfg.annotate.highlighter_opacity,
            Self::AnnotateFontSize => cfg.annotate.font_size,
            Self::AnnotateAutoEraseDelay => cfg.annotate.auto_erase_delay_secs,
            Self::WhiteboardOpacity => cfg.whiteboard.opacity,
            Self::CursorSize => cfg.cursor_highlight.size,
            Self::CursorBorderWidth => cfg.cursor_highlight.border_width,
            Self::CursorInactiveTimeout => cfg.cursor_highlight.inactive_timeout_secs,
            Self::SpotlightSize => cfg.spotlight.size,
            Self::SpotlightAspectRatio => cfg.spotlight.aspect_ratio,
            Self::SpotlightDimOpacity => cfg.spotlight.dim_opacity,
            Self::SpotlightBorderWidth => cfg.spotlight.border_width,
            Self::SpotlightInactiveTimeout => cfg.spotlight.inactive_timeout_secs,
            Self::ZoomLensSize => cfg.zoom.lens_size,
            Self::ZoomLevel => cfg.zoom.zoom_level,
            Self::ZoomBorderWidth => cfg.zoom.border_width,
        }
    }

    fn set(self, cfg: &mut AppConfig, raw_val: f64) {
        let (min, max) = self.bounds();
        let val = raw_val.clamp(min, max);
        match self {
            Self::AnnotateLineWidth => cfg.annotate.line_width = val.round(),
            Self::AnnotateHighlighterWidth => cfg.annotate.highlighter_width = val.round(),
            Self::AnnotateHighlighterOpacity => {
                cfg.annotate.highlighter_opacity = (val * 100.0).round() / 100.0;
            }
            Self::AnnotateFontSize => cfg.annotate.font_size = val.round(),
            Self::AnnotateAutoEraseDelay => {
                cfg.annotate.auto_erase_delay_secs = (val * 10.0).round() / 10.0;
            }
            Self::WhiteboardOpacity => cfg.whiteboard.opacity = (val * 100.0).round() / 100.0,
            Self::CursorSize => cfg.cursor_highlight.size = val.round(),
            Self::CursorBorderWidth => {
                cfg.cursor_highlight.border_width = (val * 2.0).round() / 2.0;
            }
            Self::CursorInactiveTimeout => {
                cfg.cursor_highlight.inactive_timeout_secs = (val * 10.0).round() / 10.0;
            }
            Self::SpotlightSize => cfg.spotlight.size = val.round(),
            Self::SpotlightAspectRatio => {
                cfg.spotlight.aspect_ratio = (val * 20.0).round() / 20.0;
            }
            Self::SpotlightDimOpacity => {
                cfg.spotlight.dim_opacity = (val * 100.0).round() / 100.0;
            }
            Self::SpotlightBorderWidth => {
                cfg.spotlight.border_width = (val * 2.0).round() / 2.0;
            }
            Self::SpotlightInactiveTimeout => {
                cfg.spotlight.inactive_timeout_secs = (val * 10.0).round() / 10.0;
            }
            Self::ZoomLensSize => cfg.zoom.lens_size = val.round(),
            Self::ZoomLevel => cfg.zoom.zoom_level = (val * 4.0).round() / 4.0,
            Self::ZoomBorderWidth => cfg.zoom.border_width = (val * 2.0).round() / 2.0,
        }
    }

    fn format_value(self, val: f64) -> String {
        match self {
            Self::AnnotateLineWidth
            | Self::AnnotateHighlighterWidth
            | Self::AnnotateFontSize
            | Self::CursorSize
            | Self::SpotlightSize
            | Self::ZoomLensSize => format!("{:.0} pt", val),
            Self::CursorBorderWidth | Self::SpotlightBorderWidth | Self::ZoomBorderWidth => {
                format!("{val:.1} pt")
            }
            Self::AnnotateHighlighterOpacity
            | Self::WhiteboardOpacity
            | Self::SpotlightDimOpacity => format!("{:.0}%", val * 100.0),
            Self::AnnotateAutoEraseDelay
            | Self::CursorInactiveTimeout
            | Self::SpotlightInactiveTimeout => format!("{val:.1} s"),
            Self::SpotlightAspectRatio => format!("{val:.2}"),
            Self::ZoomLevel => {
                let rounded = (val * 4.0).round() / 4.0;
                if (rounded * 10.0).fract().abs() < 1e-6 {
                    format!("{rounded:.1}×")
                } else {
                    format!("{rounded:.2}×")
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum ColorField {
    Favorite1 = 201,
    Favorite2 = 202,
    Favorite3 = 203,
    Favorite4 = 204,
    Favorite5 = 205,
    WhiteboardBackground = 206,
    CursorFill = 207,
    CursorBorder = 208,
    CursorLeftClick = 209,
    CursorRightClick = 210,
    SpotlightDim = 211,
    SpotlightBorder = 212,
    ZoomBorder = 213,
}

impl ColorField {
    const ALL: [Self; 13] = [
        Self::Favorite1,
        Self::Favorite2,
        Self::Favorite3,
        Self::Favorite4,
        Self::Favorite5,
        Self::WhiteboardBackground,
        Self::CursorFill,
        Self::CursorBorder,
        Self::CursorLeftClick,
        Self::CursorRightClick,
        Self::SpotlightDim,
        Self::SpotlightBorder,
        Self::ZoomBorder,
    ];

    fn from_tag(tag: isize) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| *f as isize == tag)
    }

    fn get(self, cfg: &AppConfig, fallback_spotlight_border: Rgba) -> Rgba {
        match self {
            Self::Favorite1 => cfg.annotate.favorite_colors[0],
            Self::Favorite2 => cfg.annotate.favorite_colors[1],
            Self::Favorite3 => cfg.annotate.favorite_colors[2],
            Self::Favorite4 => cfg.annotate.favorite_colors[3],
            Self::Favorite5 => cfg.annotate.favorite_colors[4],
            Self::WhiteboardBackground => cfg.whiteboard.background_color,
            Self::CursorFill => cfg.cursor_highlight.fill_color,
            Self::CursorBorder => cfg.cursor_highlight.border_color,
            Self::CursorLeftClick => cfg.cursor_highlight.left_click_color,
            Self::CursorRightClick => cfg.cursor_highlight.right_click_color,
            Self::SpotlightDim => cfg.spotlight.dim_color,
            Self::SpotlightBorder => cfg
                .spotlight
                .border_color
                .unwrap_or(fallback_spotlight_border),
            Self::ZoomBorder => cfg.zoom.border_color,
        }
    }

    fn set(self, cfg: &mut AppConfig, color: Rgba) {
        match self {
            Self::Favorite1 => cfg.annotate.favorite_colors[0] = color,
            Self::Favorite2 => cfg.annotate.favorite_colors[1] = color,
            Self::Favorite3 => cfg.annotate.favorite_colors[2] = color,
            Self::Favorite4 => cfg.annotate.favorite_colors[3] = color,
            Self::Favorite5 => cfg.annotate.favorite_colors[4] = color,
            Self::WhiteboardBackground => cfg.whiteboard.background_color = color,
            Self::CursorFill => cfg.cursor_highlight.fill_color = color,
            Self::CursorBorder => cfg.cursor_highlight.border_color = color,
            Self::CursorLeftClick => cfg.cursor_highlight.left_click_color = color,
            Self::CursorRightClick => cfg.cursor_highlight.right_click_color = color,
            Self::SpotlightDim => cfg.spotlight.dim_color = color,
            Self::SpotlightBorder => cfg.spotlight.border_color = Some(color),
            Self::ZoomBorder => cfg.zoom.border_color = color,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum PopupField {
    AnnotateMode = 301,
    HoldKey = 302,
    FontFamily = 303,
    CursorShape = 304,
    SpotlightShape = 305,
    ZoomLensShape = 306,
}

impl PopupField {
    fn from_tag(tag: isize) -> Option<Self> {
        match tag {
            301 => Some(Self::AnnotateMode),
            302 => Some(Self::HoldKey),
            303 => Some(Self::FontFamily),
            304 => Some(Self::CursorShape),
            305 => Some(Self::SpotlightShape),
            306 => Some(Self::ZoomLensShape),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum ActionButtonTag {
    GrantScreenRecording = 401,
    OpenScreenRecordingSettings = 402,
    OpenInputMonitoringSettings = 403,
    OpenAccessibilitySettings = 404,
    RefreshPermissions = 405,
    ResetAllSettings = 406,
    ChooseSaveFolder = 407,
    ResetShortcuts = 408,
}

impl ActionButtonTag {
    fn from_tag(tag: isize) -> Option<Self> {
        match tag {
            401 => Some(Self::GrantScreenRecording),
            402 => Some(Self::OpenScreenRecordingSettings),
            403 => Some(Self::OpenInputMonitoringSettings),
            404 => Some(Self::OpenAccessibilitySettings),
            405 => Some(Self::RefreshPermissions),
            406 => Some(Self::ResetAllSettings),
            407 => Some(Self::ChooseSaveFolder),
            408 => Some(Self::ResetShortcuts),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShortcutScope {
    Global,
    Session,
    Annotate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ShortcutField {
    // Global (5)
    Annotate,
    AnnotateNoControls,
    CursorHighlight,
    Spotlight,
    Zoom,
    // Session (5)
    SizeUp,
    SizeDown,
    ZoomIn,
    ZoomOut,
    ToggleFullscreenZoom,
    // Annotate (19)
    ToolFreehand,
    ToolHighlighter,
    ToolArrow,
    ToolRectangle,
    ToolCircle,
    ToolText,
    ToolEraser,
    ToggleWhiteboard,
    Color1,
    Color2,
    Color3,
    Color4,
    Color5,
    ColorGradient,
    LineWidthDown,
    LineWidthUp,
    Clear,
    Save,
    ShortcutsHud,
}

impl ShortcutField {
    const ALL: [Self; 29] = [
        Self::Annotate,
        Self::AnnotateNoControls,
        Self::CursorHighlight,
        Self::Spotlight,
        Self::Zoom,
        Self::SizeUp,
        Self::SizeDown,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ToggleFullscreenZoom,
        Self::ToolFreehand,
        Self::ToolHighlighter,
        Self::ToolArrow,
        Self::ToolRectangle,
        Self::ToolCircle,
        Self::ToolText,
        Self::ToolEraser,
        Self::ToggleWhiteboard,
        Self::Color1,
        Self::Color2,
        Self::Color3,
        Self::Color4,
        Self::Color5,
        Self::ColorGradient,
        Self::LineWidthDown,
        Self::LineWidthUp,
        Self::Clear,
        Self::Save,
        Self::ShortcutsHud,
    ];

    fn key_name(self) -> &'static str {
        match self {
            Self::Annotate => "annotate",
            Self::AnnotateNoControls => "annotate_no_controls",
            Self::CursorHighlight => "cursor_highlight",
            Self::Spotlight => "spotlight",
            Self::Zoom => "zoom",
            Self::SizeUp => "size_up",
            Self::SizeDown => "size_down",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ToggleFullscreenZoom => "toggle_fullscreen_zoom",
            Self::ToolFreehand => "tool_freehand",
            Self::ToolHighlighter => "tool_highlighter",
            Self::ToolArrow => "tool_arrow",
            Self::ToolRectangle => "tool_rectangle",
            Self::ToolCircle => "tool_circle",
            Self::ToolText => "tool_text",
            Self::ToolEraser => "tool_eraser",
            Self::ToggleWhiteboard => "toggle_whiteboard",
            Self::Color1 => "color_1",
            Self::Color2 => "color_2",
            Self::Color3 => "color_3",
            Self::Color4 => "color_4",
            Self::Color5 => "color_5",
            Self::ColorGradient => "color_gradient",
            Self::LineWidthDown => "line_width_down",
            Self::LineWidthUp => "line_width_up",
            Self::Clear => "clear",
            Self::Save => "save",
            Self::ShortcutsHud => "shortcuts_hud",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Annotate => "Annotate Screen",
            Self::AnnotateNoControls => "Annotate Without Controls",
            Self::CursorHighlight => "Highlight Cursor",
            Self::Spotlight => "Spotlight",
            Self::Zoom => "Zoom",
            Self::SizeUp => "Increase Cursor / Spotlight Size",
            Self::SizeDown => "Decrease Cursor / Spotlight Size",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::ToggleFullscreenZoom => "Toggle Full-Screen Zoom",
            Self::ToolFreehand => "Freehand Pen",
            Self::ToolHighlighter => "Highlighter",
            Self::ToolArrow => "Arrow",
            Self::ToolRectangle => "Rectangle",
            Self::ToolCircle => "Circle / Oval",
            Self::ToolText => "Text",
            Self::ToolEraser => "Eraser",
            Self::ToggleWhiteboard => "Toggle Whiteboard",
            Self::Color1 => "Favorite Color 1",
            Self::Color2 => "Favorite Color 2",
            Self::Color3 => "Favorite Color 3",
            Self::Color4 => "Favorite Color 4",
            Self::Color5 => "Favorite Color 5",
            Self::ColorGradient => "Gradient Color",
            Self::LineWidthDown => "Decrease Line Width",
            Self::LineWidthUp => "Increase Line Width",
            Self::Clear => "Clear Canvas",
            Self::Save => "Save Screenshot",
            Self::ShortcutsHud => "Shortcuts Cheat Sheet",
        }
    }

    fn scope(self) -> ShortcutScope {
        match self {
            Self::Annotate
            | Self::AnnotateNoControls
            | Self::CursorHighlight
            | Self::Spotlight
            | Self::Zoom => ShortcutScope::Global,
            Self::SizeUp
            | Self::SizeDown
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ToggleFullscreenZoom => ShortcutScope::Session,
            _ => ShortcutScope::Annotate,
        }
    }

    fn label_for_key_name(name: &str) -> &str {
        Self::ALL
            .iter()
            .find(|f| f.key_name() == name)
            .map(|f| f.label())
            .unwrap_or(name)
    }

    fn get(self, shortcuts: &ShortcutsConfig) -> &ShortcutSpec {
        match self {
            Self::Annotate => &shortcuts.annotate,
            Self::AnnotateNoControls => &shortcuts.annotate_no_controls,
            Self::CursorHighlight => &shortcuts.cursor_highlight,
            Self::Spotlight => &shortcuts.spotlight,
            Self::Zoom => &shortcuts.zoom,
            Self::SizeUp => &shortcuts.size_up,
            Self::SizeDown => &shortcuts.size_down,
            Self::ZoomIn => &shortcuts.zoom_in,
            Self::ZoomOut => &shortcuts.zoom_out,
            Self::ToggleFullscreenZoom => &shortcuts.toggle_fullscreen_zoom,
            Self::ToolFreehand => &shortcuts.tool_freehand,
            Self::ToolHighlighter => &shortcuts.tool_highlighter,
            Self::ToolArrow => &shortcuts.tool_arrow,
            Self::ToolRectangle => &shortcuts.tool_rectangle,
            Self::ToolCircle => &shortcuts.tool_circle,
            Self::ToolText => &shortcuts.tool_text,
            Self::ToolEraser => &shortcuts.tool_eraser,
            Self::ToggleWhiteboard => &shortcuts.toggle_whiteboard,
            Self::Color1 => &shortcuts.color_1,
            Self::Color2 => &shortcuts.color_2,
            Self::Color3 => &shortcuts.color_3,
            Self::Color4 => &shortcuts.color_4,
            Self::Color5 => &shortcuts.color_5,
            Self::ColorGradient => &shortcuts.color_gradient,
            Self::LineWidthDown => &shortcuts.line_width_down,
            Self::LineWidthUp => &shortcuts.line_width_up,
            Self::Clear => &shortcuts.clear,
            Self::Save => &shortcuts.save,
            Self::ShortcutsHud => &shortcuts.shortcuts_hud,
        }
    }

    fn set(self, shortcuts: &mut ShortcutsConfig, spec: ShortcutSpec) {
        match self {
            Self::Annotate => shortcuts.annotate = spec,
            Self::AnnotateNoControls => shortcuts.annotate_no_controls = spec,
            Self::CursorHighlight => shortcuts.cursor_highlight = spec,
            Self::Spotlight => shortcuts.spotlight = spec,
            Self::Zoom => shortcuts.zoom = spec,
            Self::SizeUp => shortcuts.size_up = spec,
            Self::SizeDown => shortcuts.size_down = spec,
            Self::ZoomIn => shortcuts.zoom_in = spec,
            Self::ZoomOut => shortcuts.zoom_out = spec,
            Self::ToggleFullscreenZoom => shortcuts.toggle_fullscreen_zoom = spec,
            Self::ToolFreehand => shortcuts.tool_freehand = spec,
            Self::ToolHighlighter => shortcuts.tool_highlighter = spec,
            Self::ToolArrow => shortcuts.tool_arrow = spec,
            Self::ToolRectangle => shortcuts.tool_rectangle = spec,
            Self::ToolCircle => shortcuts.tool_circle = spec,
            Self::ToolText => shortcuts.tool_text = spec,
            Self::ToolEraser => shortcuts.tool_eraser = spec,
            Self::ToggleWhiteboard => shortcuts.toggle_whiteboard = spec,
            Self::Color1 => shortcuts.color_1 = spec,
            Self::Color2 => shortcuts.color_2 = spec,
            Self::Color3 => shortcuts.color_3 = spec,
            Self::Color4 => shortcuts.color_4 = spec,
            Self::Color5 => shortcuts.color_5 = spec,
            Self::ColorGradient => shortcuts.color_gradient = spec,
            Self::LineWidthDown => shortcuts.line_width_down = spec,
            Self::LineWidthUp => shortcuts.line_width_up = spec,
            Self::Clear => shortcuts.clear = spec,
            Self::Save => shortcuts.save = spec,
            Self::ShortcutsHud => shortcuts.shortcuts_hud = spec,
        }
    }
}

// ============================================================================
// Helper custom AppKit views
// ============================================================================

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }

    unsafe impl NSObjectProtocol for FlippedView {}
);

impl FlippedView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

struct GradientSwatchIvars {
    start: Cell<Rgba>,
    end: Cell<Rgba>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = GradientSwatchIvars]
    struct GradientSwatchView;

    impl GradientSwatchView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            let bounds = self.bounds();
            let rect = NSRect::new(
                NSPoint::new(bounds.origin.x + 0.5, bounds.origin.y + 0.5),
                NSSize::new(
                    (bounds.size.width - 1.0).max(1.0),
                    (bounds.size.height - 1.0).max(1.0),
                ),
            );
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 5.0, 5.0);
            let c1 = rgba_to_nscolor(self.ivars().start.get());
            let c2 = rgba_to_nscolor(self.ivars().end.get());
            if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
                NSGradient::alloc(),
                &c1,
                &c2,
            ) {
                gradient.drawInBezierPath_angle(&path, 0.0);
            } else {
                c1.setFill();
                path.fill();
            }
            NSColor::separatorColor().setStroke();
            path.setLineWidth(1.0);
            path.stroke();
        }
    }

    unsafe impl NSObjectProtocol for GradientSwatchView {}
);

impl GradientSwatchView {
    fn new(mtm: MainThreadMarker, start: Rgba, end: Rgba) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(GradientSwatchIvars {
            start: Cell::new(start),
            end: Cell::new(end),
        });
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    fn set_colors(&self, start: Rgba, end: Rgba) {
        self.ivars().start.set(start);
        self.ivars().end.set(end);
        self.setNeedsDisplay(true);
    }
}

struct ShortcutRecorderIvars {
    field: ShortcutField,
    shared: Weak<SettingsShared>,
    is_recording: Cell<bool>,
    is_conflicted: Cell<bool>,
    normal_label: RefCell<String>,
}

define_class!(
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ShortcutRecorderIvars]
    struct ShortcutRecorderButton;

    impl ShortcutRecorderButton {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned && self.ivars().is_recording.get() {
                self.set_recording(false);
                if let Some(shared) = self.ivars().shared.upgrade() {
                    shared.clear_recording_if(self.ivars().field);
                }
            }
            resigned
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            if self.ivars().is_recording.get() {
                self.handle_capture_event(event);
                true
            } else {
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.ivars().is_recording.get() {
                self.handle_capture_event(event);
            } else {
                let (): () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }

    unsafe impl NSObjectProtocol for ShortcutRecorderButton {}
);

impl ShortcutRecorderButton {
    fn new(mtm: MainThreadMarker, field: ShortcutField, shared: Weak<SettingsShared>) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ShortcutRecorderIvars {
            field,
            shared,
            is_recording: Cell::new(false),
            is_conflicted: Cell::new(false),
            normal_label: RefCell::new(String::new()),
        });
        let button: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        button.setBezelStyle(NSBezelStyle::Push);
        button.setRefusesFirstResponder(false);
        button.setTranslatesAutoresizingMaskIntoConstraints(false);
        button.setWantsLayer(true);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            button.widthAnchor().constraintEqualToConstant(148.0),
            button.heightAnchor().constraintEqualToConstant(24.0),
        ]));
        button
    }

    fn set_shortcut_label(&self, label: &str, conflicted: bool) {
        *self.ivars().normal_label.borrow_mut() = label.to_string();
        self.ivars().is_conflicted.set(conflicted);
        if !self.ivars().is_recording.get() {
            let shown = if label.is_empty() { "Unassigned" } else { label };
            self.setTitle(&NSString::from_str(shown));
        }
        self.refresh_border();
    }

    fn set_recording(&self, recording: bool) {
        self.ivars().is_recording.set(recording);
        if recording {
            self.setTitle(&NSString::from_str("Press shortcut…"));
        } else {
            let normal = self.ivars().normal_label.borrow();
            let shown = if normal.is_empty() {
                "Unassigned"
            } else {
                normal.as_str()
            };
            self.setTitle(&NSString::from_str(shown));
        }
        self.refresh_border();
    }

    fn is_recording(&self) -> bool {
        self.ivars().is_recording.get()
    }

    fn refresh_border(&self) {
        let Some(layer) = self.layer() else {
            return;
        };
        if self.ivars().is_recording.get() {
            layer.setCornerRadius(5.0);
            layer.setBorderWidth(1.5);
            layer.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
        } else if self.ivars().is_conflicted.get() {
            layer.setCornerRadius(5.0);
            layer.setBorderWidth(1.5);
            layer.setBorderColor(Some(&NSColor::systemRedColor().CGColor()));
        } else {
            layer.setBorderWidth(0.0);
            layer.setBorderColor(None);
        }
    }

    fn handle_capture_event(&self, event: &NSEvent) {
        if event.isARepeat() {
            return;
        }
        let key_code = event.keyCode();
        // Escape cancels recording immediately without changing shortcut.
        if key_code == 53 {
            self.set_recording(false);
            if let Some(shared) = self.ivars().shared.upgrade() {
                shared.cancel_recording_restore_focus();
            }
            return;
        }

        let flags = event.modifierFlags();
        let ctrl = flags.contains(NSEventModifierFlags::Control);
        let alt = flags.contains(NSEventModifierFlags::Option);
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let cmd = flags.contains(NSEventModifierFlags::Command);
        let chars = event
            .charactersIgnoringModifiers()
            .map(|s| s.to_string())
            .unwrap_or_default();

        let Some(spec) = key_event_parts_to_shortcut_spec(key_code, &chars, ctrl, alt, shift, cmd)
        else {
            return;
        };

        if let Some(shared) = self.ivars().shared.upgrade() {
            shared.commit_recorded_shortcut(self.ivars().field, spec);
        }
    }
}

// ============================================================================
// Coordinator NSObject (NSToolbarDelegate, NSWindowDelegate, Target/Action)
// ============================================================================

struct CoordinatorIvars {
    mtm: MainThreadMarker,
    shared: Weak<SettingsShared>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CoordinatorIvars]
    struct SettingsCoordinator;

    impl SettingsCoordinator {
        #[unsafe(method(selectToolbarTab:))]
        fn select_toolbar_tab(&self, sender: &NSToolbarItem) {
            if let Some(tab) = Tab::from_id(&sender.itemIdentifier().to_string())
                && let Some(shared) = self.ivars().shared.upgrade()
            {
                shared.select_tab(tab);
            }
        }

        #[unsafe(method(handleSwitch:))]
        fn handle_switch(&self, sender: &NSSwitch) {
            let Some(field) = SwitchField::from_tag(sender.tag()) else {
                return;
            };
            if let Some(shared) = self.ivars().shared.upgrade() {
                let on = sender.state() == NSControlStateValueOn;
                shared.on_switch_changed(field, on);
            }
        }

        #[unsafe(method(handleSlider:))]
        fn handle_slider(&self, sender: &NSSlider) {
            let Some(field) = SliderField::from_tag(sender.tag()) else {
                return;
            };
            if let Some(shared) = self.ivars().shared.upgrade() {
                shared.on_slider_changed(field, sender.doubleValue());
            }
        }

        #[unsafe(method(handlePopup:))]
        fn handle_popup(&self, sender: &NSPopUpButton) {
            let Some(field) = PopupField::from_tag(sender.tag()) else {
                return;
            };
            if let Some(shared) = self.ivars().shared.upgrade() {
                let idx = sender.indexOfSelectedItem();
                let title = sender.titleOfSelectedItem().map(|s| s.to_string());
                shared.on_popup_changed(field, idx, title);
            }
        }

        #[unsafe(method(handleColorWell:))]
        fn handle_color_well(&self, sender: &NSColorWell) {
            let Some(field) = ColorField::from_tag(sender.tag()) else {
                return;
            };
            NSColorPanel::sharedColorPanel(self.ivars().mtm).setShowsAlpha(true);
            if let Some(shared) = self.ivars().shared.upgrade() {
                let rgba = nscolor_to_rgba(&sender.color());
                shared.on_color_changed(field, rgba);
            }
        }

        #[unsafe(method(handleActionButton:))]
        fn handle_action_button(&self, sender: &NSButton) {
            let Some(tag) = ActionButtonTag::from_tag(sender.tag()) else {
                return;
            };
            if let Some(shared) = self.ivars().shared.upgrade() {
                shared.on_action_button(tag);
            }
        }

        #[unsafe(method(handlePresetButton:))]
        fn handle_preset_button(&self, sender: &NSButton) {
            let idx = sender.tag();
            if idx >= 0
                && let Some(shared) = self.ivars().shared.upgrade()
            {
                shared.on_whiteboard_preset(idx as usize);
            }
        }

        #[unsafe(method(handleShortcutButton:))]
        fn handle_shortcut_button(&self, sender: &ShortcutRecorderButton) {
            if let Some(shared) = self.ivars().shared.upgrade() {
                shared.on_shortcut_button_clicked(sender);
            }
        }
    }

    unsafe impl NSObjectProtocol for SettingsCoordinator {}

    #[allow(non_snake_case)]
    unsafe impl NSToolbarDelegate for SettingsCoordinator {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_itemForItemIdentifier_willBeInsertedIntoToolbar(
            &self,
            _toolbar: &NSToolbar,
            item_identifier: &NSToolbarItemIdentifier,
            _flag: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            self.make_toolbar_item(item_identifier)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbarDefaultItemIdentifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            tab_identifiers_array()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbarAllowedItemIdentifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            tab_identifiers_array()
        }

        #[unsafe(method_id(toolbarSelectableItemIdentifiers:))]
        fn toolbarSelectableItemIdentifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            tab_identifiers_array()
        }
    }

    unsafe impl NSWindowDelegate for SettingsCoordinator {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            if let Some(shared) = self.ivars().shared.upgrade() {
                shared.cancel_all_shortcut_recording();
            }
        }
    }
);

impl SettingsCoordinator {
    fn new(mtm: MainThreadMarker, shared: Weak<SettingsShared>) -> Retained<Self> {
        let this = mtm
            .alloc::<Self>()
            .set_ivars(CoordinatorIvars { mtm, shared });
        unsafe { msg_send![super(this), init] }
    }

    fn make_toolbar_item(
        &self,
        item_identifier: &NSToolbarItemIdentifier,
    ) -> Option<Retained<NSToolbarItem>> {
        let tab = Tab::from_id(&item_identifier.to_string())?;
        let mtm = self.ivars().mtm;
        let item = NSToolbarItem::initWithItemIdentifier(mtm.alloc(), item_identifier);
        let title = NSString::from_str(tab.title());
        item.setLabel(&title);
        item.setPaletteLabel(&title);
        item.setToolTip(Some(&title));
        if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(tab.symbol()),
            Some(&title),
        ) {
            item.setImage(Some(&img));
        }
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(sel!(selectToolbarTab:)));
        }
        item.setAutovalidates(false);
        item.setEnabled(true);
        Some(item)
    }
}

fn tab_identifiers_array() -> Retained<NSArray<NSToolbarItemIdentifier>> {
    let ids: Vec<Retained<NSString>> = Tab::ALL.iter().map(|t| NSString::from_str(t.id())).collect();
    NSArray::from_retained_slice(&ids)
}

// ============================================================================
// UI Registry & Shared State
// ============================================================================

struct SettingsUi {
    window: Retained<NSWindow>,
    toolbar: Retained<NSToolbar>,
    _coordinator: Retained<SettingsCoordinator>,
    tab_views: [Retained<NSScrollView>; 7],
    active_tab: Cell<Tab>,

    // Tagged maps for generic sync
    switches: Vec<(SwitchField, Retained<NSSwitch>)>,
    sliders: Vec<(SliderField, Retained<NSSlider>, Retained<NSTextField>)>,
    color_wells: Vec<(ColorField, Retained<NSColorWell>)>,

    // General
    launch_at_login_note: Retained<NSTextField>,
    hide_menu_bar_note: Retained<NSTextField>,
    screen_recording_status: Retained<NSTextField>,
    screen_recording_grant_btn: Retained<NSButton>,
    input_monitoring_status: Retained<NSTextField>,
    accessibility_status: Retained<NSTextField>,

    // Annotate
    mode_popup: Retained<NSPopUpButton>,
    hold_key_popup: Retained<NSPopUpButton>,
    font_family_popup: Retained<NSPopUpButton>,
    gradient_row: Retained<NSStackView>,
    gradient_swatches: RefCell<Vec<Retained<GradientSwatchView>>>,
    save_folder_label: Retained<NSTextField>,

    // Whiteboard
    preset_buttons: Vec<(Retained<NSButton>, Retained<GradientSwatchView>)>,

    // Cursor / Spotlight / Zoom popups
    cursor_shape_popup: Retained<NSPopUpButton>,
    spotlight_shape_popup: Retained<NSPopUpButton>,
    zoom_shape_popup: Retained<NSPopUpButton>,

    // Shortcuts
    shortcut_banner: Retained<NSTextField>,
    shortcut_buttons: Vec<(ShortcutField, Retained<ShortcutRecorderButton>, Retained<NSTextField>)>,
}

struct SettingsShared {
    mtm: MainThreadMarker,
    config: Rc<RefCell<AppConfig>>,
    on_action: ActionCallback,
    is_syncing: Cell<bool>,
    last_spotlight_border_color: Cell<Rgba>,
    ui: RefCell<Option<SettingsUi>>,
}

impl SettingsShared {
    fn mutate_and_emit<F>(&self, f: F)
    where
        F: FnOnce(&mut AppConfig),
    {
        if self.is_syncing.get() {
            return;
        }
        let updated = {
            let mut cfg = self.config.borrow_mut();
            f(&mut cfg);
            *cfg = cfg.clone().sanitized();
            cfg.clone()
        };
        (self.on_action)(AppAction::ConfigChanged(updated));
    }

    fn select_tab(&self, tab: Tab) {
        self.cancel_all_shortcut_recording();
        let ui_ref = self.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };
        ui.active_tab.set(tab);
        for (idx, scroll) in ui.tab_views.iter().enumerate() {
            let hidden = idx != tab.index();
            scroll.setHidden(hidden);
            if !hidden && let Some(doc) = scroll.documentView() {
                doc.scrollPoint(NSPoint::ZERO);
            }
        }
        ui.toolbar
            .setSelectedItemIdentifier(Some(&NSString::from_str(tab.id())));
        ui.window
            .setTitle(&NSString::from_str(&format!("CueMark — {}", tab.title())));
    }

    fn on_switch_changed(&self, field: SwitchField, on: bool) {
        if self.is_syncing.get() {
            return;
        }
        if field == SwitchField::LaunchAtLogin {
            match permissions::set_launch_at_login(on) {
                Ok(()) => {
                    if let Some(ui) = self.ui.borrow().as_ref() {
                        ui.launch_at_login_note.setStringValue(&NSString::from_str(
                            "Automatically starts CueMark when you log in.",
                        ));
                        ui.launch_at_login_note
                            .setTextColor(Some(&NSColor::secondaryLabelColor()));
                    }
                    self.mutate_and_emit(|cfg| {
                        cfg.general.launch_at_login = on;
                    });
                }
                Err(err) => {
                    let actual = permissions::launch_at_login_enabled();
                    if let Some(ui) = self.ui.borrow().as_ref() {
                        ui.launch_at_login_note.setStringValue(&NSString::from_str(&err));
                        ui.launch_at_login_note
                            .setTextColor(Some(&NSColor::systemOrangeColor()));
                        for (sf, sw) in &ui.switches {
                            if *sf == SwitchField::LaunchAtLogin {
                                sw.setState(if actual {
                                    NSControlStateValueOn
                                } else {
                                    NSControlStateValueOff
                                });
                            }
                        }
                    }
                    self.mutate_and_emit(|cfg| {
                        cfg.general.launch_at_login = actual;
                    });
                }
            }
            return;
        }

        let fallback_border = self.last_spotlight_border_color.get();
        self.mutate_and_emit(|cfg| {
            field.set(cfg, on, fallback_border);
        });

        if field == SwitchField::SpotlightBorderEnabled
            && let Some(ui) = self.ui.borrow().as_ref()
        {
            set_color_well_enabled(&ui.color_wells, ColorField::SpotlightBorder, on);
        }
    }

    fn on_slider_changed(&self, field: SliderField, raw_val: f64) {
        if self.is_syncing.get() {
            return;
        }
        self.mutate_and_emit(|cfg| {
            field.set(cfg, raw_val);
        });
        let cfg = self.config.borrow().clone();
        if let Some(ui) = self.ui.borrow().as_ref() {
            let current = field.get(&cfg);
            for (sf, _slider, readout) in &ui.sliders {
                if *sf == field {
                    readout.setStringValue(&NSString::from_str(&field.format_value(current)));
                }
            }
        }
    }

    fn on_popup_changed(&self, field: PopupField, idx: isize, title: Option<String>) {
        if self.is_syncing.get() {
            return;
        }
        self.mutate_and_emit(|cfg| match field {
            PopupField::AnnotateMode => {
                cfg.annotate.mode = match idx {
                    1 => AnnotateMode::Interactive,
                    _ => AnnotateMode::Default,
                };
            }
            PopupField::HoldKey => {
                cfg.annotate.hold_key = match idx {
                    1 => HoldKey::CapsLock,
                    2 => HoldKey::RightOption,
                    _ => HoldKey::Fn,
                };
            }
            PopupField::FontFamily => {
                if let Some(font) = title
                    && !font.trim().is_empty()
                {
                    cfg.annotate.font_family = font;
                }
            }
            PopupField::CursorShape => {
                cfg.cursor_highlight.shape = index_to_overlay_shape(idx);
            }
            PopupField::SpotlightShape => {
                cfg.spotlight.shape = index_to_spotlight_shape(idx);
            }
            PopupField::ZoomLensShape => {
                cfg.zoom.lens_shape = index_to_spotlight_shape(idx);
            }
        });
    }

    fn on_color_changed(&self, field: ColorField, rgba: Rgba) {
        if self.is_syncing.get() {
            return;
        }
        if field == ColorField::SpotlightBorder {
            self.last_spotlight_border_color.set(rgba);
        }
        self.mutate_and_emit(|cfg| {
            field.set(cfg, rgba);
        });
        if field == ColorField::SpotlightBorder
            && let Some(ui) = self.ui.borrow().as_ref()
        {
            for (sf, sw) in &ui.switches {
                if *sf == SwitchField::SpotlightBorderEnabled {
                    sw.setState(NSControlStateValueOn);
                }
            }
            set_color_well_enabled(&ui.color_wells, ColorField::SpotlightBorder, true);
        }
    }

    fn on_whiteboard_preset(&self, idx: usize) {
        let preset_color = {
            let cfg = self.config.borrow();
            cfg.whiteboard.presets.get(idx).map(|p| p.color)
        };
        let Some(color) = preset_color else {
            return;
        };
        self.mutate_and_emit(|cfg| {
            cfg.whiteboard.background_color = color;
        });
        if let Some(ui) = self.ui.borrow().as_ref() {
            for (cf, well) in &ui.color_wells {
                if *cf == ColorField::WhiteboardBackground {
                    well.setColor(&rgba_to_nscolor(color));
                }
            }
        }
    }

    fn on_action_button(&self, tag: ActionButtonTag) {
        match tag {
            ActionButtonTag::GrantScreenRecording => {
                let granted = permissions::request_screen_recording_permission();
                self.refresh_permissions();
                if !granted {
                    permissions::open_privacy_settings(PrivacyPane::ScreenCapture);
                }
            }
            ActionButtonTag::OpenScreenRecordingSettings => {
                permissions::open_privacy_settings(PrivacyPane::ScreenCapture);
            }
            ActionButtonTag::OpenInputMonitoringSettings => {
                permissions::open_privacy_settings(PrivacyPane::InputMonitoring);
            }
            ActionButtonTag::OpenAccessibilitySettings => {
                permissions::open_privacy_settings(PrivacyPane::Accessibility);
            }
            ActionButtonTag::RefreshPermissions => {
                self.refresh_permissions();
            }
            ActionButtonTag::ChooseSaveFolder => {
                self.choose_save_folder();
            }
            ActionButtonTag::ResetAllSettings => {
                self.confirm_reset_all_settings();
            }
            ActionButtonTag::ResetShortcuts => {
                self.cancel_all_shortcut_recording();
                (self.on_action)(AppAction::ResetShortcuts);
                let cfg = self.config.borrow().clone();
                self.sync_from_config(&cfg);
            }
        }
    }

    fn choose_save_folder(&self) {
        let current_folder = self.config.borrow().annotate.resolved_save_folder();
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(false);
        panel.setCanChooseDirectories(true);
        panel.setAllowsMultipleSelection(false);
        panel.setCanCreateDirectories(true);
        if current_folder.exists()
            && let Some(path_str) = current_folder.to_str()
        {
            let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path_str), true);
            panel.setDirectoryURL(Some(&url));
        }

        if panel.runModal() == NSModalResponseOK
            && let Some(url) = panel.URL()
            && let Some(path_ns) = url.path()
        {
            let chosen = PathBuf::from(path_ns.to_string());
            self.mutate_and_emit(|cfg| {
                cfg.annotate.save_folder = chosen.clone();
            });
            if let Some(ui) = self.ui.borrow().as_ref() {
                update_save_folder_label(&ui.save_folder_label, &chosen);
            }
        }
    }

    fn confirm_reset_all_settings(&self) {
        self.cancel_all_shortcut_recording();
        let alert = NSAlert::new(self.mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str("Reset All Settings?"));
        alert.setInformativeText(&NSString::from_str(
            "All CueMark preferences, colors, and keyboard shortcuts will be restored to their defaults.",
        ));
        alert.addButtonWithTitle(&NSString::from_str("Reset"));
        alert.addButtonWithTitle(&NSString::from_str("Cancel"));

        if alert.runModal() == NSAlertFirstButtonReturn {
            (self.on_action)(AppAction::ResetAllSettings);
            let cfg = self.config.borrow().clone();
            self.sync_from_config(&cfg);
        }
    }

    fn on_shortcut_button_clicked(&self, button: &ShortcutRecorderButton) {
        let field = button.ivars().field;
        let already_recording = button.is_recording();

        let ui_ref = self.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };

        for (f, btn, _) in &ui.shortcut_buttons {
            if *f != field && btn.is_recording() {
                btn.set_recording(false);
            }
        }

        if already_recording {
            button.set_recording(false);
            ui.window.makeFirstResponder(None);
        } else {
            button.set_recording(true);
            ui.window.makeFirstResponder(Some(button));
        }
    }

    fn cancel_all_shortcut_recording(&self) {
        let ui_ref = self.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };
        for (_, btn, _) in &ui.shortcut_buttons {
            if btn.is_recording() {
                btn.set_recording(false);
            }
        }
    }

    fn clear_recording_if(&self, field: ShortcutField) {
        let ui_ref = self.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };
        for (f, btn, _) in &ui.shortcut_buttons {
            if *f == field && btn.is_recording() {
                btn.set_recording(false);
            }
        }
    }

    fn cancel_recording_restore_focus(&self) {
        let cfg = self.config.borrow().clone();
        if let Some(ui) = self.ui.borrow().as_ref() {
            ui.window.makeFirstResponder(None);
            refresh_shortcuts_ui(ui, &cfg.shortcuts);
        }
    }

    fn commit_recorded_shortcut(&self, field: ShortcutField, spec: ShortcutSpec) {
        if matches!(
            field.scope(),
            ShortcutScope::Global | ShortcutScope::Session
        ) && !spec.ctrl
            && !spec.alt
            && !spec.shift
            && !spec.cmd
            && !is_function_key_name(&spec.key)
        {
            if let Some(ui) = self.ui.borrow().as_ref() {
                ui.shortcut_banner.setStringValue(&NSString::from_str(
                    "Global and session shortcuts require a modifier key (⌃, ⌥, ⇧, ⌘) or function key (F1–F20). Press Esc to cancel.",
                ));
                ui.shortcut_banner
                    .setTextColor(Some(&NSColor::systemOrangeColor()));
            }
            return;
        }

        if let Some(ui) = self.ui.borrow().as_ref() {
            for (f, btn, _) in &ui.shortcut_buttons {
                if *f == field {
                    btn.set_recording(false);
                }
            }
            ui.window.makeFirstResponder(None);
        }

        self.mutate_and_emit(|cfg| {
            field.set(&mut cfg.shortcuts, spec);
        });

        let cfg = self.config.borrow().clone();
        if let Some(ui) = self.ui.borrow().as_ref() {
            refresh_shortcuts_ui(ui, &cfg.shortcuts);
            update_hide_menu_bar_note(&ui.hide_menu_bar_note, &cfg);
        }
    }

    fn sync_from_config(&self, config: &AppConfig) {
        self.is_syncing.set(true);
        if let Some(border) = config.spotlight.border_color {
            self.last_spotlight_border_color.set(border);
        }

        if let Some(ui) = self.ui.borrow().as_ref() {
            for (field, sw) in &ui.switches {
                let on = field.get(config);
                sw.setState(if on {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
            }

            for (field, slider, readout) in &ui.sliders {
                let val = field.get(config);
                let (min, max) = field.bounds();
                slider.setDoubleValue(val.clamp(min, max));
                readout.setStringValue(&NSString::from_str(&field.format_value(val)));
            }

            let fallback_border = self.last_spotlight_border_color.get();
            for (field, well) in &ui.color_wells {
                well.setColor(&rgba_to_nscolor(field.get(config, fallback_border)));
            }
            set_color_well_enabled(
                &ui.color_wells,
                ColorField::SpotlightBorder,
                config.spotlight.border_color.is_some(),
            );

            ui.mode_popup.selectItemAtIndex(match config.annotate.mode {
                AnnotateMode::Default => 0,
                AnnotateMode::Interactive => 1,
            });
            ui.hold_key_popup
                .selectItemAtIndex(match config.annotate.hold_key {
                    HoldKey::Fn => 0,
                    HoldKey::CapsLock => 1,
                    HoldKey::RightOption => 2,
                });

            select_or_insert_font(&ui.font_family_popup, &config.annotate.font_family);
            sync_gradient_swatches(
                self.mtm,
                &ui.gradient_row,
                &ui.gradient_swatches,
                &config.annotate.gradient_palettes,
            );
            update_save_folder_label(&ui.save_folder_label, &config.annotate.save_folder);
            update_hide_menu_bar_note(&ui.hide_menu_bar_note, config);

            for (idx, (btn, swatch)) in ui.preset_buttons.iter().enumerate() {
                if let Some(preset) = config.whiteboard.presets.get(idx) {
                    btn.setTitle(&NSString::from_str(&preset.name));
                    btn.setHidden(false);
                    swatch.set_colors(preset.color, preset.color);
                    swatch.setHidden(false);
                } else {
                    btn.setHidden(true);
                    swatch.setHidden(true);
                }
            }

            ui.cursor_shape_popup
                .selectItemAtIndex(overlay_shape_to_index(config.cursor_highlight.shape));
            ui.spotlight_shape_popup
                .selectItemAtIndex(spotlight_shape_to_index(config.spotlight.shape));
            ui.zoom_shape_popup
                .selectItemAtIndex(spotlight_shape_to_index(config.zoom.lens_shape));

            refresh_shortcuts_ui(ui, &config.shortcuts);
        }

        self.is_syncing.set(false);
    }

    fn refresh_permissions(&self) {
        let screen_ok = permissions::has_screen_recording_permission();
        let input_ok = permissions::has_input_monitoring_permission();
        let ax_ok = permissions::has_accessibility_permission();
        let login_ok = permissions::launch_at_login_enabled();

        let ui_ref = self.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };

        set_permission_status(&ui.screen_recording_status, screen_ok);
        ui.screen_recording_grant_btn.setHidden(screen_ok);
        set_permission_status(&ui.input_monitoring_status, input_ok);
        set_permission_status(&ui.accessibility_status, ax_ok);

        self.is_syncing.set(true);
        for (field, sw) in &ui.switches {
            if *field == SwitchField::LaunchAtLogin {
                sw.setState(if login_ok {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
            }
        }
        self.is_syncing.set(false);
    }
}

// ============================================================================
// Public Controller
// ============================================================================

pub struct SettingsWindowController {
    shared: Rc<SettingsShared>,
}

impl SettingsWindowController {
    pub fn new(
        mtm: MainThreadMarker,
        config: Rc<RefCell<AppConfig>>,
        on_action: ActionCallback,
    ) -> Self {
        NSColorPanel::sharedColorPanel(mtm).setShowsAlpha(true);

        let initial_cfg = config.borrow().clone();
        let initial_border = initial_cfg
            .spotlight
            .border_color
            .unwrap_or(Rgba::new(1.0, 1.0, 1.0, 0.85));

        let shared = Rc::new(SettingsShared {
            mtm,
            config,
            on_action,
            is_syncing: Cell::new(false),
            last_spotlight_border_color: Cell::new(initial_border),
            ui: RefCell::new(None),
        });

        let ui = build_settings_ui(mtm, &shared, &initial_cfg);
        *shared.ui.borrow_mut() = Some(ui);

        let controller = Self { shared };
        controller.sync_from_config(&initial_cfg);
        controller.refresh_permissions();
        controller.shared.select_tab(Tab::General);
        controller
    }

    pub fn show(&self) {
        NSColorPanel::sharedColorPanel(self.shared.mtm).setShowsAlpha(true);
        self.refresh_permissions();
        let cfg = self.shared.config.borrow().clone();
        self.sync_from_config(&cfg);

        let ui_ref = self.shared.ui.borrow();
        let Some(ui) = ui_ref.as_ref() else {
            return;
        };

        let app = NSApplication::sharedApplication(self.shared.mtm);
        if app.respondsToSelector(sel!(activate)) {
            app.activate();
        } else {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
        ui.window.makeKeyAndOrderFront(None);
    }

    pub fn sync_from_config(&self, config: &AppConfig) {
        self.shared.sync_from_config(config);
    }

    pub fn refresh_permissions(&self) {
        self.shared.refresh_permissions();
    }
}

impl Drop for SettingsWindowController {
    fn drop(&mut self) {
        self.shared.cancel_all_shortcut_recording();
        if let Some(ui) = self.shared.ui.borrow_mut().take() {
            ui.window.setDelegate(None);
            ui.toolbar.setDelegate(None);
            ui.window.close();
        }
    }
}

// ============================================================================
// UI Builder
// ============================================================================

struct UiBuilder<'a> {
    mtm: MainThreadMarker,
    coordinator: &'a SettingsCoordinator,
    shared_weak: Weak<SettingsShared>,
    switches: Vec<(SwitchField, Retained<NSSwitch>)>,
    sliders: Vec<(SliderField, Retained<NSSlider>, Retained<NSTextField>)>,
    color_wells: Vec<(ColorField, Retained<NSColorWell>)>,
}

impl<'a> UiBuilder<'a> {
    fn new(
        mtm: MainThreadMarker,
        coordinator: &'a SettingsCoordinator,
        shared_weak: Weak<SettingsShared>,
    ) -> Self {
        Self {
            mtm,
            coordinator,
            shared_weak,
            switches: Vec::new(),
            sliders: Vec::new(),
            color_wells: Vec::new(),
        }
    }

    fn make_switch(&mut self, field: SwitchField) -> Retained<NSSwitch> {
        let sw = NSSwitch::initWithFrame(self.mtm.alloc(), NSRect::ZERO);
        sw.setTranslatesAutoresizingMaskIntoConstraints(false);
        sw.setTag(field as NSInteger);
        unsafe {
            sw.setTarget(Some(self.coordinator));
            sw.setAction(Some(sel!(handleSwitch:)));
        }
        self.switches.push((field, sw.clone()));
        sw
    }

    fn make_slider_row(&mut self, label: &str, field: SliderField) -> Retained<NSView> {
        let (min, max) = field.bounds();
        let slider = NSSlider::initWithFrame(self.mtm.alloc(), NSRect::ZERO);
        slider.setTranslatesAutoresizingMaskIntoConstraints(false);
        slider.setMinValue(min);
        slider.setMaxValue(max);
        slider.setContinuous(true);
        slider.setTag(field as NSInteger);
        unsafe {
            slider.setTarget(Some(self.coordinator));
            slider.setAction(Some(sel!(handleSlider:)));
        }
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            slider.widthAnchor().constraintEqualToConstant(210.0),
        ]));

        let readout = make_value_label(self.mtm, &field.format_value(min));
        self.sliders.push((field, slider.clone(), readout.clone()));

        let right = make_hstack(self.mtm, 10.0);
        right.addArrangedSubview(&slider);
        right.addArrangedSubview(&readout);
        make_form_row(self.mtm, label, &right, None)
    }

    fn make_color_well(&mut self, field: ColorField) -> Retained<NSColorWell> {
        let well = NSColorWell::colorWellWithStyle(NSColorWellStyle::Default, self.mtm);
        well.setTranslatesAutoresizingMaskIntoConstraints(false);
        if well.respondsToSelector(sel!(setSupportsAlpha:)) {
            well.setSupportsAlpha(true);
        }
        well.setTag(field as NSInteger);
        unsafe {
            well.setTarget(Some(self.coordinator));
            well.setAction(Some(sel!(handleColorWell:)));
        }
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            well.widthAnchor().constraintEqualToConstant(44.0),
            well.heightAnchor().constraintEqualToConstant(24.0),
        ]));
        self.color_wells.push((field, well.clone()));
        well
    }

    fn make_popup(&self, field: PopupField, items: &[&str]) -> Retained<NSPopUpButton> {
        let popup = NSPopUpButton::initWithFrame_pullsDown(self.mtm.alloc(), NSRect::ZERO, false);
        popup.setTranslatesAutoresizingMaskIntoConstraints(false);
        popup.setTag(field as NSInteger);
        for item in items {
            popup.addItemWithTitle(&NSString::from_str(item));
        }
        unsafe {
            popup.setTarget(Some(self.coordinator));
            popup.setAction(Some(sel!(handlePopup:)));
        }
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            popup.widthAnchor().constraintEqualToConstant(200.0),
        ]));
        popup
    }

    fn make_action_button(&self, title: &str, tag: ActionButtonTag) -> Retained<NSButton> {
        let btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(self.coordinator),
                Some(sel!(handleActionButton:)),
                self.mtm,
            )
        };
        btn.setTranslatesAutoresizingMaskIntoConstraints(false);
        btn.setBezelStyle(NSBezelStyle::Push);
        btn.setTag(tag as NSInteger);
        btn
    }
}

fn build_settings_ui(
    mtm: MainThreadMarker,
    shared: &Rc<SettingsShared>,
    initial_cfg: &AppConfig,
) -> SettingsUi {
    let coordinator = SettingsCoordinator::new(mtm, Rc::downgrade(shared));

    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(WINDOW_WIDTH, WINDOW_HEIGHT),
            ),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    window.setTitle(&NSString::from_str("CueMark — General"));
    window.setToolbarStyle(NSWindowToolbarStyle::Preference);
    unsafe {
        window.setReleasedWhenClosed(false);
    }
    window.setDelegate(Some(ProtocolObject::from_ref(&*coordinator)));
    window.center();

    let toolbar = NSToolbar::initWithIdentifier(
        mtm.alloc(),
        &NSToolbarIdentifier::from_str("CueMarkSettingsToolbar"),
    );
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconAndLabel);
    toolbar.setAllowsUserCustomization(false);
    toolbar.setAutosavesConfiguration(false);
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*coordinator)));
    window.setToolbar(Some(&toolbar));
    toolbar.setSelectedItemIdentifier(Some(&NSString::from_str(Tab::General.id())));

    let root = NSView::initWithFrame(mtm.alloc(), NSRect::ZERO);
    window.setContentView(Some(&root));

    let mut builder = UiBuilder::new(mtm, &coordinator, Rc::downgrade(shared));

    // ---- Tab 1: General ----
    let (general_scroll, general_stack) = make_tab_scroll(mtm);
    let (startup_box, startup_stack) = make_section_box(mtm, "Startup & Appearance");
    let launch_sw = builder.make_switch(SwitchField::LaunchAtLogin);
    let launch_note = make_helper_note(mtm, "Automatically starts CueMark when you log in.");
    startup_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Launch at Login:",
        &launch_sw,
        Some(&launch_note),
    ));

    let dock_sw = builder.make_switch(SwitchField::ShowInDock);
    startup_stack.addArrangedSubview(&make_form_row(mtm, "Show in Dock:", &dock_sw, None));

    let hide_menu_sw = builder.make_switch(SwitchField::HideMenuBarIcon);
    let hide_menu_bar_note = make_helper_note(
        mtm,
        "When hidden, reach CueMark via ⌃A, the Dock icon, or Settings.",
    );
    startup_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Hide Menu Bar Icon:",
        &hide_menu_sw,
        Some(&hide_menu_bar_note),
    ));

    let active_screen_sw = builder.make_switch(SwitchField::AnnotateActiveScreenOnly);
    let active_note = make_helper_note(
        mtm,
        "Restricts the annotation canvas to the display containing your cursor.",
    );
    startup_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Annotate Active Screen Only:",
        &active_screen_sw,
        Some(&active_note),
    ));
    add_section(&general_stack, &startup_box);

    let (perm_box, perm_stack) = make_section_box(mtm, "Permissions");
    let screen_recording_status = make_status_label(mtm);
    let screen_recording_grant_btn =
        builder.make_action_button("Grant", ActionButtonTag::GrantScreenRecording);
    let screen_open_btn =
        builder.make_action_button("Open Settings", ActionButtonTag::OpenScreenRecordingSettings);
    let screen_row_controls = make_hstack(mtm, 8.0);
    screen_row_controls.addArrangedSubview(&screen_recording_status);
    screen_row_controls.addArrangedSubview(&screen_recording_grant_btn);
    screen_row_controls.addArrangedSubview(&screen_open_btn);
    perm_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Screen Recording:",
        &screen_row_controls,
        Some(&make_helper_note(
            mtm,
            "Required for live Zoom capture and desktop screenshots.",
        )),
    ));

    let input_monitoring_status = make_status_label(mtm);
    let input_open_btn =
        builder.make_action_button("Open Settings", ActionButtonTag::OpenInputMonitoringSettings);
    let input_row_controls = make_hstack(mtm, 8.0);
    input_row_controls.addArrangedSubview(&input_monitoring_status);
    input_row_controls.addArrangedSubview(&input_open_btn);
    perm_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Input Monitoring:",
        &input_row_controls,
        Some(&make_helper_note(
            mtm,
            "Enables global cursor clicks and hold-key monitoring.",
        )),
    ));

    let accessibility_status = make_status_label(mtm);
    let ax_open_btn =
        builder.make_action_button("Open Settings", ActionButtonTag::OpenAccessibilitySettings);
    let ax_row_controls = make_hstack(mtm, 8.0);
    ax_row_controls.addArrangedSubview(&accessibility_status);
    ax_row_controls.addArrangedSubview(&ax_open_btn);
    perm_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Accessibility:",
        &ax_row_controls,
        Some(&make_helper_note(
            mtm,
            "Allows system-wide hotkeys and pointer tracking.",
        )),
    ));

    let refresh_btn = builder.make_action_button("Refresh Status", ActionButtonTag::RefreshPermissions);
    perm_stack.addArrangedSubview(&make_form_row(mtm, "", &refresh_btn, None));
    add_section(&general_stack, &perm_box);

    let reset_all_btn =
        builder.make_action_button("Reset All Settings…", ActionButtonTag::ResetAllSettings);
    general_stack.addArrangedSubview(&make_form_row(mtm, "", &reset_all_btn, None));

    // ---- Tab 2: Annotate ----
    let (annotate_scroll, annotate_stack) = make_tab_scroll(mtm);
    let (ann_behavior_box, ann_behavior_stack) = make_section_box(mtm, "Drawing Behavior");
    let mode_popup = builder.make_popup(PopupField::AnnotateMode, &["Default", "Interactive"]);
    ann_behavior_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Mode:",
        &mode_popup,
        Some(&make_helper_note(
            mtm,
            "Default draws continuously; Interactive passes clicks through until you hold the Draw Key.",
        )),
    ));
    let hold_key_popup = builder.make_popup(
        PopupField::HoldKey,
        &["Fn", "Caps Lock", "Right Option"],
    );
    ann_behavior_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Pass-Through / Draw Hold Key:",
        &hold_key_popup,
        None,
    ));

    let show_ctrl_sw = builder.make_switch(SwitchField::ShowControlsByDefault);
    ann_behavior_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Show Controls by Default:",
        &show_ctrl_sw,
        None,
    ));
    let hide_ctrl_sw = builder.make_switch(SwitchField::HideControlsWhileDrawing);
    ann_behavior_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Hide Controls While Drawing:",
        &hide_ctrl_sw,
        None,
    ));
    add_section(&annotate_stack, &ann_behavior_box);

    let (ann_style_box, ann_style_stack) = make_section_box(mtm, "Colors, Strokes & Text");
    let fav_row = make_hstack(mtm, 10.0);
    let fav_fields = [
        ColorField::Favorite1,
        ColorField::Favorite2,
        ColorField::Favorite3,
        ColorField::Favorite4,
        ColorField::Favorite5,
    ];
    for (idx, cf) in fav_fields.iter().enumerate() {
        let cell = make_vstack(mtm, 2.0);
        cell.setAlignment(NSLayoutAttribute::CenterX);
        let well = builder.make_color_well(*cf);
        let num = NSTextField::labelWithString(&NSString::from_str(&format!("{}", idx + 1)), mtm);
        num.setFont(Some(&NSFont::systemFontOfSize(10.0)));
        num.setTextColor(Some(&NSColor::secondaryLabelColor()));
        cell.addArrangedSubview(&well);
        cell.addArrangedSubview(&num);
        fav_row.addArrangedSubview(&cell);
    }
    ann_style_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Favorite Colors:",
        &fav_row,
        None,
    ));

    let gradient_row = make_hstack(mtm, 8.0);
    let gradient_swatches = RefCell::new(Vec::new());
    sync_gradient_swatches(
        mtm,
        &gradient_row,
        &gradient_swatches,
        &initial_cfg.annotate.gradient_palettes,
    );
    ann_style_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Gradient Palettes:",
        &gradient_row,
        None,
    ));

    ann_style_stack.addArrangedSubview(
        &builder.make_slider_row("Default Line Width:", SliderField::AnnotateLineWidth),
    );
    ann_style_stack.addArrangedSubview(
        &builder.make_slider_row("Highlighter Width:", SliderField::AnnotateHighlighterWidth),
    );
    ann_style_stack.addArrangedSubview(
        &builder.make_slider_row("Highlighter Opacity:", SliderField::AnnotateHighlighterOpacity),
    );

    let font_family_popup = make_font_family_popup(mtm, &coordinator);
    ann_style_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Text Font Family:",
        &font_family_popup,
        None,
    ));
    ann_style_stack.addArrangedSubview(
        &builder.make_slider_row("Font Size:", SliderField::AnnotateFontSize),
    );
    add_section(&annotate_stack, &ann_style_box);

    let (ann_erase_box, ann_erase_stack) = make_section_box(mtm, "Auto-Erase & Screenshots");
    let auto_erase_sw = builder.make_switch(SwitchField::AutoErase);
    ann_erase_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Auto-Erase Strokes:",
        &auto_erase_sw,
        None,
    ));
    ann_erase_stack.addArrangedSubview(
        &builder.make_slider_row("Auto-Erase Delay:", SliderField::AnnotateAutoEraseDelay),
    );

    let save_folder_label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    save_folder_label.setTranslatesAutoresizingMaskIntoConstraints(false);
    save_folder_label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    save_folder_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    save_folder_label.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        save_folder_label.widthAnchor().constraintEqualToConstant(240.0),
    ]));
    let choose_btn = builder.make_action_button("Choose…", ActionButtonTag::ChooseSaveFolder);
    let save_row = make_hstack(mtm, 8.0);
    save_row.addArrangedSubview(&save_folder_label);
    save_row.addArrangedSubview(&choose_btn);
    ann_erase_stack.addArrangedSubview(&make_form_row(mtm, "Save Folder:", &save_row, None));

    let auto_save_sw = builder.make_switch(SwitchField::AutoSaveOnExit);
    ann_erase_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Auto-Save on Clear/Exit:",
        &auto_save_sw,
        None,
    ));
    let copy_clip_sw = builder.make_switch(SwitchField::CopyScreenshotToClipboard);
    ann_erase_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Copy Screenshot to Clipboard:",
        &copy_clip_sw,
        None,
    ));
    add_section(&annotate_stack, &ann_erase_box);

    // ---- Tab 3: Whiteboard ----
    let (wb_scroll, wb_stack) = make_tab_scroll(mtm);
    let (wb_box, wb_inner) = make_section_box(mtm, "Whiteboard Surface");
    let presets_row = make_hstack(mtm, 10.0);
    let mut preset_buttons = Vec::new();
    for (idx, preset) in initial_cfg.whiteboard.presets.iter().enumerate() {
        let item = make_hstack(mtm, 4.0);
        let swatch = GradientSwatchView::new(mtm, preset.color, preset.color);
        swatch.setTranslatesAutoresizingMaskIntoConstraints(false);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            swatch.widthAnchor().constraintEqualToConstant(16.0),
            swatch.heightAnchor().constraintEqualToConstant(16.0),
        ]));
        let btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(&preset.name),
                Some(&*coordinator),
                Some(sel!(handlePresetButton:)),
                mtm,
            )
        };
        btn.setTranslatesAutoresizingMaskIntoConstraints(false);
        btn.setBezelStyle(NSBezelStyle::Push);
        btn.setTag(idx as NSInteger);
        item.addArrangedSubview(&swatch);
        item.addArrangedSubview(&btn);
        presets_row.addArrangedSubview(&item);
        preset_buttons.push((btn, swatch));
    }
    wb_inner.addArrangedSubview(&make_form_row(mtm, "Quick Presets:", &presets_row, None));
    let wb_color_well = builder.make_color_well(ColorField::WhiteboardBackground);
    wb_inner.addArrangedSubview(&make_form_row(mtm, "Background Color:", &wb_color_well, None));
    wb_inner.addArrangedSubview(
        &builder.make_slider_row("Board Opacity:", SliderField::WhiteboardOpacity),
    );
    add_section(&wb_stack, &wb_box);

    // ---- Tab 4: Cursor ----
    let (cursor_scroll, cursor_stack) = make_tab_scroll(mtm);
    let (cur_halo_box, cur_halo_stack) = make_section_box(mtm, "Cursor Halo");
    let cursor_shape_popup =
        builder.make_popup(PopupField::CursorShape, &["Circle", "Squircle", "Rhombus"]);
    cur_halo_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Highlight Shape:",
        &cursor_shape_popup,
        None,
    ));
    cur_halo_stack.addArrangedSubview(&builder.make_slider_row("Size:", SliderField::CursorSize));
    let cur_fill_well = builder.make_color_well(ColorField::CursorFill);
    cur_halo_stack.addArrangedSubview(&make_form_row(mtm, "Fill Color:", &cur_fill_well, None));
    let cur_border_well = builder.make_color_well(ColorField::CursorBorder);
    cur_halo_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Border Color:",
        &cur_border_well,
        None,
    ));
    cur_halo_stack.addArrangedSubview(
        &builder.make_slider_row("Border Width:", SliderField::CursorBorderWidth),
    );
    add_section(&cursor_stack, &cur_halo_box);

    let (cur_click_box, cur_click_stack) = make_section_box(mtm, "Click Ripples & Activity");
    let left_click_sw = builder.make_switch(SwitchField::CursorLeftClickEffect);
    let left_click_well = builder.make_color_well(ColorField::CursorLeftClick);
    let left_row = make_hstack(mtm, 12.0);
    left_row.addArrangedSubview(&left_click_sw);
    left_row.addArrangedSubview(&left_click_well);
    cur_click_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Left Click Animation:",
        &left_row,
        None,
    ));

    let right_click_sw = builder.make_switch(SwitchField::CursorRightClickEffect);
    let right_click_well = builder.make_color_well(ColorField::CursorRightClick);
    let right_row = make_hstack(mtm, 12.0);
    right_row.addArrangedSubview(&right_click_sw);
    right_row.addArrangedSubview(&right_click_well);
    cur_click_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Right Click Animation:",
        &right_row,
        None,
    ));

    let clicks_only_sw = builder.make_switch(SwitchField::CursorShowOnlyOnClicks);
    cur_click_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Show Only on Clicks:",
        &clicks_only_sw,
        None,
    ));
    let cur_idle_sw = builder.make_switch(SwitchField::CursorHideWhenInactive);
    cur_click_stack.addArrangedSubview(&make_form_row(
        mtm,
        "Turn Off When Inactive:",
        &cur_idle_sw,
        None,
    ));
    cur_click_stack.addArrangedSubview(
        &builder.make_slider_row("Idle Timeout:", SliderField::CursorInactiveTimeout),
    );
    add_section(&cursor_stack, &cur_click_box);

    // ---- Tab 5: Spotlight ----
    let (spot_scroll, spot_stack) = make_tab_scroll(mtm);
    let (spot_box, spot_inner) = make_section_box(mtm, "Spotlight Aperture & Dimming");
    let spotlight_shape_popup = builder.make_popup(
        PopupField::SpotlightShape,
        &["Circle", "Squircle", "Rectangle"],
    );
    spot_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Spotlight Shape:",
        &spotlight_shape_popup,
        None,
    ));
    spot_inner.addArrangedSubview(&builder.make_slider_row("Size:", SliderField::SpotlightSize));
    spot_inner.addArrangedSubview(
        &builder.make_slider_row("Aspect Ratio:", SliderField::SpotlightAspectRatio),
    );
    let spot_dim_well = builder.make_color_well(ColorField::SpotlightDim);
    spot_inner.addArrangedSubview(&make_form_row(mtm, "Dim Color:", &spot_dim_well, None));
    spot_inner.addArrangedSubview(
        &builder.make_slider_row("Dim Opacity:", SliderField::SpotlightDimOpacity),
    );

    let spot_border_sw = builder.make_switch(SwitchField::SpotlightBorderEnabled);
    let spot_border_well = builder.make_color_well(ColorField::SpotlightBorder);
    let spot_border_row = make_hstack(mtm, 12.0);
    spot_border_row.addArrangedSubview(&spot_border_sw);
    spot_border_row.addArrangedSubview(&spot_border_well);
    spot_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Border Color:",
        &spot_border_row,
        None,
    ));
    spot_inner.addArrangedSubview(
        &builder.make_slider_row("Border Width:", SliderField::SpotlightBorderWidth),
    );

    let spot_idle_sw = builder.make_switch(SwitchField::SpotlightHideWhenInactive);
    spot_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Hide When Inactive:",
        &spot_idle_sw,
        None,
    ));
    spot_inner.addArrangedSubview(
        &builder.make_slider_row("Idle Timeout:", SliderField::SpotlightInactiveTimeout),
    );
    add_section(&spot_stack, &spot_box);

    // ---- Tab 6: Zoom ----
    let (zoom_scroll, zoom_stack) = make_tab_scroll(mtm);
    let (zoom_box, zoom_inner) = make_section_box(mtm, "Live Screen Zoom");
    let zoom_fs_sw = builder.make_switch(SwitchField::ZoomDefaultFullScreen);
    zoom_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Start in Full-Screen Zoom:",
        &zoom_fs_sw,
        None,
    ));
    let zoom_shape_popup =
        builder.make_popup(PopupField::ZoomLensShape, &["Circle", "Squircle", "Rectangle"]);
    zoom_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Lens Shape:",
        &zoom_shape_popup,
        None,
    ));
    zoom_inner.addArrangedSubview(&builder.make_slider_row("Lens Size:", SliderField::ZoomLensSize));
    zoom_inner.addArrangedSubview(
        &builder.make_slider_row("Default Zoom Level:", SliderField::ZoomLevel),
    );
    let zoom_border_well = builder.make_color_well(ColorField::ZoomBorder);
    zoom_inner.addArrangedSubview(&make_form_row(
        mtm,
        "Lens Border Color:",
        &zoom_border_well,
        None,
    ));
    zoom_inner.addArrangedSubview(
        &builder.make_slider_row("Border Width:", SliderField::ZoomBorderWidth),
    );
    add_section(&zoom_stack, &zoom_box);

    // ---- Tab 7: Shortcuts ----
    let (shortcuts_scroll, shortcuts_stack) = make_tab_scroll(mtm);
    let shortcut_banner = NSTextField::wrappingLabelWithString(
        &NSString::from_str("Click any shortcut button and press a key combination. Press Esc to cancel."),
        mtm,
    );
    shortcut_banner.setTranslatesAutoresizingMaskIntoConstraints(false);
    shortcut_banner.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    shortcut_banner.setTextColor(Some(&NSColor::secondaryLabelColor()));
    shortcut_banner.setPreferredMaxLayoutWidth(580.0);
    shortcuts_stack.addArrangedSubview(&shortcut_banner);

    let mut shortcut_buttons = Vec::new();
    let scopes = [
        ("Global Shortcuts", ShortcutScope::Global),
        ("Cursor Session Shortcuts", ShortcutScope::Session),
        ("Annotate Mode Shortcuts", ShortcutScope::Annotate),
    ];
    for (section_title, scope) in scopes {
        let (box_view, box_stack) = make_section_box(mtm, section_title);
        for field in ShortcutField::ALL.iter().copied().filter(|f| f.scope() == scope) {
            let btn = ShortcutRecorderButton::new(mtm, field, builder.shared_weak.clone());
            unsafe {
                btn.setTarget(Some(&*coordinator));
                btn.setAction(Some(sel!(handleShortcutButton:)));
            }
            let conflict_badge = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            conflict_badge.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            conflict_badge.setTextColor(Some(&NSColor::systemRedColor()));
            conflict_badge.setHidden(true);

            let right = make_hstack(mtm, 8.0);
            right.addArrangedSubview(&btn);
            right.addArrangedSubview(&conflict_badge);
            box_stack.addArrangedSubview(&make_form_row(
                mtm,
                &format!("{}:", field.label()),
                &right,
                None,
            ));
            shortcut_buttons.push((field, btn, conflict_badge));
        }
        add_section(&shortcuts_stack, &box_view);
    }

    let reset_shortcuts_btn = builder.make_action_button(
        "Reset Shortcuts to Defaults",
        ActionButtonTag::ResetShortcuts,
    );
    shortcuts_stack.addArrangedSubview(&make_form_row(mtm, "", &reset_shortcuts_btn, None));

    let tab_views = [
        general_scroll,
        annotate_scroll,
        wb_scroll,
        cursor_scroll,
        spot_scroll,
        zoom_scroll,
        shortcuts_scroll,
    ];

    let top_anchor = window
        .contentLayoutGuide()
        .and_then(|g| g.downcast::<NSLayoutGuide>().ok())
        .map(|g| g.topAnchor())
        .unwrap_or_else(|| root.topAnchor());

    for (idx, scroll) in tab_views.iter().enumerate() {
        scroll.setHidden(idx != 0);
        root.addSubview(scroll);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            scroll.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            scroll.topAnchor().constraintEqualToAnchor(&top_anchor),
            scroll.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
        ]));
    }

    let switches = builder.switches;
    let sliders = builder.sliders;
    let color_wells = builder.color_wells;

    SettingsUi {
        window,
        toolbar,
        _coordinator: coordinator,
        tab_views,
        active_tab: Cell::new(Tab::General),
        switches,
        sliders,
        color_wells,
        launch_at_login_note: launch_note,
        hide_menu_bar_note,
        screen_recording_status,
        screen_recording_grant_btn,
        input_monitoring_status,
        accessibility_status,
        mode_popup,
        hold_key_popup,
        font_family_popup,
        gradient_row,
        gradient_swatches,
        save_folder_label,
        preset_buttons,
        cursor_shape_popup,
        spotlight_shape_popup,
        zoom_shape_popup,
        shortcut_banner,
        shortcut_buttons,
    }
}

// ============================================================================
// Layout & Sync Helpers
// ============================================================================

fn make_tab_scroll(mtm: MainThreadMarker) -> (Retained<NSScrollView>, Retained<NSStackView>) {
    let scroll = NSScrollView::initWithFrame(mtm.alloc(), NSRect::ZERO);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setBorderType(NSBorderType::NoBorder);
    scroll.setAutomaticallyAdjustsContentInsets(false);

    let doc = FlippedView::new(mtm);
    doc.setTranslatesAutoresizingMaskIntoConstraints(false);

    let stack = make_vstack(mtm, 14.0);
    doc.addSubview(&stack);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        stack.topAnchor().constraintEqualToAnchor_constant(&doc.topAnchor(), 18.0),
        stack.bottomAnchor().constraintEqualToAnchor_constant(&doc.bottomAnchor(), -18.0),
        stack.leadingAnchor().constraintEqualToAnchor_constant(&doc.leadingAnchor(), 20.0),
        stack.trailingAnchor().constraintEqualToAnchor_constant(&doc.trailingAnchor(), -20.0),
    ]));

    scroll.setDocumentView(Some(&doc));
    let clip = scroll.contentView();
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        doc.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        doc.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()),
        doc.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
    ]));

    (scroll, stack)
}

fn make_section_box(mtm: MainThreadMarker, title: &str) -> (Retained<NSBox>, Retained<NSStackView>) {
    let bx = NSBox::initWithFrame(mtm.alloc(), NSRect::ZERO);
    bx.setTranslatesAutoresizingMaskIntoConstraints(false);
    bx.setBoxType(NSBoxType::Primary);
    bx.setTitlePosition(NSTitlePosition::AtTop);
    bx.setTitle(&NSString::from_str(title));
    bx.setContentViewMargins(NSSize::new(14.0, 12.0));

    let stack = make_vstack(mtm, 10.0);
    stack.setEdgeInsets(NSEdgeInsets {
        top: 4.0,
        left: 2.0,
        bottom: 4.0,
        right: 2.0,
    });
    if let Some(content) = bx.contentView() {
        content.addSubview(&stack);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            stack.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            stack.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            stack.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            stack.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        ]));
    }
    (bx, stack)
}

fn add_section(parent: &NSStackView, bx: &NSBox) {
    parent.addArrangedSubview(bx);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        bx.widthAnchor().constraintEqualToAnchor(&parent.widthAnchor()),
    ]));
}

fn make_vstack(mtm: MainThreadMarker, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::initWithFrame(mtm.alloc(), NSRect::ZERO);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(spacing);
    stack
}

fn make_hstack(mtm: MainThreadMarker, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::initWithFrame(mtm.alloc(), NSRect::ZERO);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setAlignment(NSLayoutAttribute::CenterY);
    stack.setSpacing(spacing);
    stack
}

fn make_form_row(
    mtm: MainThreadMarker,
    label_text: &str,
    control: &NSView,
    note: Option<&NSTextField>,
) -> Retained<NSView> {
    let container = make_vstack(mtm, 4.0);

    let row = make_hstack(mtm, 12.0);
    let label = NSTextField::labelWithString(&NSString::from_str(label_text), mtm);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    label.setAlignment(NSTextAlignment::Right);
    label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    label.setContentHuggingPriority_forOrientation(
        NSLayoutPriorityDefaultHigh,
        NSLayoutConstraintOrientation::Horizontal,
    );
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        label.widthAnchor().constraintEqualToConstant(LABEL_WIDTH),
    ]));

    control.setContentHuggingPriority_forOrientation(
        NSLayoutPriorityDefaultLow,
        NSLayoutConstraintOrientation::Horizontal,
    );
    row.addArrangedSubview(&label);
    row.addArrangedSubview(control);
    container.addArrangedSubview(&row);

    if let Some(note_field) = note {
        let note_row = make_hstack(mtm, 12.0);
        let spacer = NSView::initWithFrame(mtm.alloc(), NSRect::ZERO);
        spacer.setTranslatesAutoresizingMaskIntoConstraints(false);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            spacer.widthAnchor().constraintEqualToConstant(LABEL_WIDTH),
            spacer.heightAnchor().constraintEqualToConstant(1.0),
        ]));
        note_row.addArrangedSubview(&spacer);
        note_row.addArrangedSubview(note_field);
        container.addArrangedSubview(&note_row);
    }

    container.into_super()
}

fn make_helper_note(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let note = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    note.setTranslatesAutoresizingMaskIntoConstraints(false);
    note.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.setPreferredMaxLayoutWidth(350.0);
    note
}

fn make_value_label(mtm: MainThreadMarker, initial: &str) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(initial), mtm);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    label.setAlignment(NSTextAlignment::Right);
    label.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        12.0, 0.0,
    )));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        label.widthAnchor().constraintEqualToConstant(VALUE_LABEL_WIDTH),
    ]));
    label
}

fn make_status_label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str("Checking…"), mtm);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    label.setFont(Some(&NSFont::boldSystemFontOfSize(12.0)));
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        label.widthAnchor().constraintEqualToConstant(88.0),
    ]));
    label
}

fn set_permission_status(label: &NSTextField, granted: bool) {
    if granted {
        label.setStringValue(&NSString::from_str("Granted"));
        label.setTextColor(Some(&NSColor::systemGreenColor()));
    } else {
        label.setStringValue(&NSString::from_str("Not Granted"));
        label.setTextColor(Some(&NSColor::systemOrangeColor()));
    }
}

fn make_font_family_popup(
    mtm: MainThreadMarker,
    coordinator: &SettingsCoordinator,
) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(mtm.alloc(), NSRect::ZERO, false);
    popup.setTranslatesAutoresizingMaskIntoConstraints(false);
    popup.setTag(PopupField::FontFamily as NSInteger);
    unsafe {
        popup.setTarget(Some(coordinator));
        popup.setAction(Some(sel!(handlePopup:)));
    }
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        popup.widthAnchor().constraintEqualToConstant(220.0),
    ]));

    let curated = [
        "Helvetica Neue",
        "SF Pro",
        "SF Mono",
        "Menlo",
        "Avenir Next",
        "Georgia",
        "Times New Roman",
        "Courier New",
    ];
    let mut seen = HashSet::new();
    for name in curated {
        popup.addItemWithTitle(&NSString::from_str(name));
        seen.insert(name.to_string());
    }

    let families = NSFontManager::sharedFontManager(mtm).availableFontFamilies();
    let mut system_fonts: Vec<String> = families
        .iter()
        .map(|s| s.to_string())
        .filter(|s| !seen.contains(s))
        .collect();
    system_fonts.sort();
    for family in system_fonts {
        popup.addItemWithTitle(&NSString::from_str(&family));
    }
    popup
}

fn select_or_insert_font(popup: &NSPopUpButton, family: &str) {
    let title = NSString::from_str(family);
    popup.selectItemWithTitle(&title);
    if popup.titleOfSelectedItem().map(|s| s.to_string()).as_deref() != Some(family) {
        popup.insertItemWithTitle_atIndex(&title, 0);
        popup.selectItemAtIndex(0);
    }
}

fn sync_gradient_swatches(
    mtm: MainThreadMarker,
    row: &NSStackView,
    swatches_ref: &RefCell<Vec<Retained<GradientSwatchView>>>,
    palettes: &[(Rgba, Rgba)],
) {
    let mut swatches = swatches_ref.borrow_mut();
    if swatches.len() != palettes.len() {
        for view in swatches.drain(..) {
            view.removeFromSuperview();
        }
        for &(c1, c2) in palettes.iter().take(8) {
            let swatch = GradientSwatchView::new(mtm, c1, c2);
            swatch.setTranslatesAutoresizingMaskIntoConstraints(false);
            swatch.setToolTip(Some(&NSString::from_str(&format!(
                "{} → {}",
                c1.to_hex(),
                c2.to_hex()
            ))));
            NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
                swatch.widthAnchor().constraintEqualToConstant(36.0),
                swatch.heightAnchor().constraintEqualToConstant(20.0),
            ]));
            row.addArrangedSubview(&swatch);
            swatches.push(swatch);
        }
    } else {
        for (swatch, &(c1, c2)) in swatches.iter().zip(palettes.iter()) {
            swatch.set_colors(c1, c2);
            swatch.setToolTip(Some(&NSString::from_str(&format!(
                "{} → {}",
                c1.to_hex(),
                c2.to_hex()
            ))));
        }
    }
}

fn update_save_folder_label(label: &NSTextField, path: &std::path::Path) {
    let display = path.display().to_string();
    label.setStringValue(&NSString::from_str(&display));
    label.setToolTip(Some(&NSString::from_str(&display)));
}

fn update_hide_menu_bar_note(label: &NSTextField, config: &AppConfig) {
    let shortcut = config.shortcuts.annotate.display_label();
    let msg = format!(
        "When hidden, reach CueMark via {shortcut}, the Dock icon, or Settings."
    );
    label.setStringValue(&NSString::from_str(&msg));
}

fn set_color_well_enabled(wells: &[(ColorField, Retained<NSColorWell>)], target: ColorField, enabled: bool) {
    for (field, well) in wells {
        if *field == target {
            well.setEnabled(enabled);
        }
    }
}

fn refresh_shortcuts_ui(ui: &SettingsUi, shortcuts: &ShortcutsConfig) {
    let conflicts = shortcuts.conflicts();
    let mut conflicted_keys = HashSet::new();
    for (a, b) in &conflicts {
        conflicted_keys.insert(a.as_str());
        conflicted_keys.insert(b.as_str());
    }

    for (field, btn, badge) in &ui.shortcut_buttons {
        let spec = field.get(shortcuts);
        let conflicted = conflicted_keys.contains(field.key_name());
        btn.set_shortcut_label(&spec.display_label(), conflicted);
        if conflicted {
            badge.setStringValue(&NSString::from_str("Conflict"));
            badge.setHidden(false);
        } else {
            badge.setHidden(true);
        }
    }

    if conflicts.is_empty() {
        ui.shortcut_banner.setStringValue(&NSString::from_str(
            "Click any shortcut button and press a key combination. Press Esc to cancel.",
        ));
        ui.shortcut_banner
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
    } else {
        let details: Vec<String> = conflicts
            .iter()
            .take(3)
            .map(|(a, b)| {
                format!(
                    "{} ↔ {}",
                    ShortcutField::label_for_key_name(a),
                    ShortcutField::label_for_key_name(b)
                )
            })
            .collect();
        let extra = if conflicts.len() > 3 {
            format!(" (+{} more)", conflicts.len() - 3)
        } else {
            String::new()
        };
        let msg = format!("Shortcut conflict: {}{}", details.join(", "), extra);
        ui.shortcut_banner
            .setStringValue(&NSString::from_str(&msg));
        ui.shortcut_banner
            .setTextColor(Some(&NSColor::systemRedColor()));
    }
}

// ============================================================================
// Pure Conversion Helpers
// ============================================================================

fn rgba_to_nscolor(c: Rgba) -> Retained<NSColor> {
    let c = c.clamped();
    NSColor::colorWithSRGBRed_green_blue_alpha(c.r, c.g, c.b, c.a)
}

fn nscolor_to_rgba(color: &NSColor) -> Rgba {
    let srgb = color
        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
        .unwrap_or_else(|| NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 1.0));
    Rgba::new(
        srgb.redComponent(),
        srgb.greenComponent(),
        srgb.blueComponent(),
        srgb.alphaComponent(),
    )
}

fn overlay_shape_to_index(shape: OverlayShape) -> isize {
    match shape {
        OverlayShape::Circle => 0,
        OverlayShape::Squircle => 1,
        OverlayShape::Rhombus => 2,
    }
}

fn index_to_overlay_shape(idx: isize) -> OverlayShape {
    match idx {
        1 => OverlayShape::Squircle,
        2 => OverlayShape::Rhombus,
        _ => OverlayShape::Circle,
    }
}

fn spotlight_shape_to_index(shape: SpotlightShape) -> isize {
    match shape {
        SpotlightShape::Circle => 0,
        SpotlightShape::Squircle => 1,
        SpotlightShape::Rectangle => 2,
    }
}

fn index_to_spotlight_shape(idx: isize) -> SpotlightShape {
    match idx {
        1 => SpotlightShape::Squircle,
        2 => SpotlightShape::Rectangle,
        _ => SpotlightShape::Circle,
    }
}

fn is_function_key_name(key: &str) -> bool {
    key.strip_prefix('F')
        .or_else(|| key.strip_prefix('f'))
        .and_then(|rest| rest.parse::<u8>().ok())
        .is_some_and(|n| (1..=20).contains(&n))
}

fn key_event_parts_to_shortcut_spec(
    key_code: u16,
    chars_ignoring_modifiers: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
) -> Option<ShortcutSpec> {
    let key = match key_code {
        53 => return None, // Escape cancels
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
            // Preserve unshifted base digit/symbol when Shift is held on ANSI keys.
            if shift && let Some(base) = ansi_unshifted_symbol(key_code) {
                base.to_string()
            } else {
                let mut ch_iter = chars_ignoring_modifiers.chars();
                let ch = ch_iter.next()?;
                if ch.is_control() {
                    ansi_unshifted_symbol(key_code)?.to_string()
                } else if ch.is_ascii_alphabetic() {
                    ch.to_ascii_uppercase().to_string()
                } else if ch == ' ' {
                    "Space".to_string()
                } else {
                    ch.to_string()
                }
            }
        }
    };

    Some(ShortcutSpec::new(key, ctrl, alt, shift, cmd))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_29_shortcut_fields_roundtrip_and_match_config_keys() {
        let mut cfg = ShortcutsConfig::default();
        for (i, field) in ShortcutField::ALL.iter().enumerate() {
            let new_spec = ShortcutSpec::new(format!("F{}", (i % 12) + 1), true, false, false, false);
            field.set(&mut cfg, new_spec.clone());
            assert_eq!(field.get(&cfg), &new_spec);
            assert!(!field.label().is_empty());
            assert!(!field.key_name().is_empty());
        }
        assert_eq!(ShortcutField::ALL.len(), 29);
    }

    #[test]
    fn key_event_conversion_handles_special_and_shifted_keys() {
        assert_eq!(
            key_event_parts_to_shortcut_spec(53, "\x1b", false, false, false, false),
            None
        );
        assert_eq!(
            key_event_parts_to_shortcut_spec(51, "\x7f", false, false, false, false),
            Some(ShortcutSpec::plain("Backspace"))
        );
        assert_eq!(
            key_event_parts_to_shortcut_spec(0, "a", true, true, false, false),
            Some(ShortcutSpec::ctrl_alt("A"))
        );
        assert_eq!(
            key_event_parts_to_shortcut_spec(18, "!", false, false, true, true),
            Some(ShortcutSpec::new("1", false, false, true, true))
        );
        assert_eq!(
            key_event_parts_to_shortcut_spec(122, "", false, false, false, false),
            Some(ShortcutSpec::plain("F1"))
        );
        assert!(is_function_key_name("F12"));
        assert!(!is_function_key_name("A"));
    }

    #[test]
    fn slider_and_switch_fields_update_config_cleanly() {
        let mut cfg = AppConfig::default();
        for field in SliderField::ALL {
            let (min, max) = field.bounds();
            let mid = (min + max) * 0.5;
            field.set(&mut cfg, mid);
            let got = field.get(&cfg);
            assert!(got >= min && got <= max);
            assert!(!field.format_value(got).is_empty());
        }

        let fallback = Rgba::WHITE;
        for field in SwitchField::ALL {
            field.set(&mut cfg, true, fallback);
            assert!(field.get(&cfg));
            field.set(&mut cfg, false, fallback);
            assert!(!field.get(&cfg));
        }
    }
}
