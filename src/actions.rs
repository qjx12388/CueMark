use crate::canvas::Tool;
use crate::config::AppConfig;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum AppAction {
    // Toggles
    ToggleAnnotate { show_controls: Option<bool> },
    ExitAnnotate,
    ToggleWhiteboard,
    ToggleCursorHighlight,
    ToggleSpotlight,
    ToggleZoom,
    ToggleFullScreenZoom,

    // Session sizing & zoom
    StepCursorSize(f64),
    StepZoomLevel(f64),

    // Canvas
    SelectTool(Tool),
    SelectFavoriteColor(usize),
    SelectGradientColor,
    StepLineWidth(f64),
    ToggleAutoErase,
    Undo,
    Redo,
    ClearCanvas,
    SaveScreenshot,
    ToggleShortcutsHud,
    SetControlsVisible(bool),

    // App / settings
    OpenSettings,
    ConfigChanged(AppConfig),
    ResetAllSettings,
    ResetShortcuts,
    Quit,
}

pub type ActionCallback = Rc<dyn Fn(AppAction)>;
