use crate::actions::AppAction;
use crate::config::AppConfig;
use crate::software_render::generate_app_icon_rgba;
use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub struct TrayController {
    _tray: TrayIcon,
    annotate_item: CheckMenuItem,
    whiteboard_item: CheckMenuItem,
    cursor_item: CheckMenuItem,
    spotlight_item: CheckMenuItem,
    zoom_item: CheckMenuItem,
}

impl TrayController {
    pub fn new(
        cfg: &AppConfig,
        action_tx: mpsc::Sender<AppAction>,
        egui_ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        let icon_rgba = generate_app_icon_rgba(32);
        let icon = Icon::from_rgba(icon_rgba, 32, 32)
            .map_err(|e| format!("failed to build tray icon: {e}"))?;

        let menu = Menu::new();
        let sc = &cfg.shortcuts;

        let annotate_item = CheckMenuItem::new(
            format!("Annotate Screen\t{}", sc.annotate.desktop_display_label()),
            true,
            false,
            None,
        );
        let annotate_no_ctrl = MenuItem::new(
            format!(
                "Annotate Without Controls\t{}",
                sc.annotate_no_controls.desktop_display_label()
            ),
            true,
            None,
        );
        let whiteboard_item = CheckMenuItem::new(
            format!("Whiteboard\t{}", sc.toggle_whiteboard.desktop_display_label()),
            true,
            false,
            None,
        );
        let cursor_item = CheckMenuItem::new(
            format!(
                "Cursor Highlight\t{}",
                sc.cursor_highlight.desktop_display_label()
            ),
            true,
            false,
            None,
        );
        let spotlight_item = CheckMenuItem::new(
            format!("Spotlight\t{}", sc.spotlight.desktop_display_label()),
            true,
            false,
            None,
        );
        let zoom_item = CheckMenuItem::new(
            format!("Zoom\t{}", sc.zoom.desktop_display_label()),
            true,
            false,
            None,
        );
        let clear_item = MenuItem::new(
            format!("Clear Canvas\t{}", sc.clear.desktop_display_label()),
            true,
            None,
        );
        let save_item = MenuItem::new(
            format!("Save Screenshot\t{}", sc.save.desktop_display_label()),
            true,
            None,
        );
        let hud_item = MenuItem::new(
            format!("Shortcuts Help\t{}", sc.shortcuts_hud.desktop_display_label()),
            true,
            None,
        );
        let prefs_item = MenuItem::new("Preferences...", true, None);
        let quit_item = MenuItem::new("Quit CueMark", true, None);

        let mut id_map: HashMap<MenuId, AppAction> = HashMap::new();
        id_map.insert(
            annotate_item.id().clone(),
            AppAction::ToggleAnnotate {
                show_controls: None,
            },
        );
        id_map.insert(
            annotate_no_ctrl.id().clone(),
            AppAction::ToggleAnnotate {
                show_controls: Some(false),
            },
        );
        id_map.insert(whiteboard_item.id().clone(), AppAction::ToggleWhiteboard);
        id_map.insert(cursor_item.id().clone(), AppAction::ToggleCursorHighlight);
        id_map.insert(spotlight_item.id().clone(), AppAction::ToggleSpotlight);
        id_map.insert(zoom_item.id().clone(), AppAction::ToggleZoom);
        id_map.insert(clear_item.id().clone(), AppAction::ClearCanvas);
        id_map.insert(save_item.id().clone(), AppAction::SaveScreenshot);
        id_map.insert(hud_item.id().clone(), AppAction::ToggleShortcutsHud);
        id_map.insert(prefs_item.id().clone(), AppAction::OpenSettings);
        id_map.insert(quit_item.id().clone(), AppAction::Quit);

        menu.append(&annotate_item)
            .and_then(|()| menu.append(&annotate_no_ctrl))
            .and_then(|()| menu.append(&whiteboard_item))
            .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
            .and_then(|()| menu.append(&cursor_item))
            .and_then(|()| menu.append(&spotlight_item))
            .and_then(|()| menu.append(&zoom_item))
            .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
            .and_then(|()| menu.append(&clear_item))
            .and_then(|()| menu.append(&save_item))
            .and_then(|()| menu.append(&hud_item))
            .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
            .and_then(|()| menu.append(&prefs_item))
            .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
            .and_then(|()| menu.append(&quit_item))
            .map_err(|e| format!("failed to build tray menu: {e}"))?;

        let tx_menu = action_tx.clone();
        let ctx_menu = egui_ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some(action) = id_map.get(&event.id) {
                let _ = tx_menu.send(action.clone());
                ctx_menu.request_repaint();
            }
        })));

        let tx_tray = action_tx;
        let ctx_tray = egui_ctx;
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let _ = tx_tray.send(AppAction::OpenSettings);
            }
            ctx_tray.request_repaint();
        }));

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("CueMark")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("failed to create system tray icon: {e}"))?;

        Ok(Self {
            _tray: tray,
            annotate_item,
            whiteboard_item,
            cursor_item,
            spotlight_item,
            zoom_item,
        })
    }

    pub fn sync_state(
        &self,
        annotating: bool,
        whiteboard: bool,
        cursor_highlight: bool,
        spotlight: bool,
        zoom: bool,
    ) {
        self.annotate_item.set_checked(annotating);
        self.whiteboard_item.set_checked(whiteboard);
        self.cursor_item.set_checked(cursor_highlight);
        self.spotlight_item.set_checked(spotlight);
        self.zoom_item.set_checked(zoom);
    }
}
