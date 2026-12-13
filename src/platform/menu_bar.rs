use crate::actions::{ActionCallback, AppAction};
use crate::config::{AppConfig, ShortcutSpec};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSImage, NSMenu,
    NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSInteger, NSObject, NSObjectProtocol, NSString};
use std::cell::Cell;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMenuState {
    pub annotating: bool,
    pub whiteboard: bool,
    pub cursor_highlight: bool,
    pub spotlight: bool,
    pub zoom: bool,
    pub can_clear_or_save: bool,
}

impl AppMenuState {
    fn is_any_mode_active(&self) -> bool {
        self.annotating
            || self.whiteboard
            || self.cursor_highlight
            || self.spotlight
            || self.zoom
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum MenuItemTag {
    Annotate = 1,
    AnnotateNoControls = 2,
    Whiteboard = 3,
    HighlightCursor = 5,
    Spotlight = 6,
    Zoom = 7,
    ClearAnnotations = 9,
    SaveScreenshot = 10,
    Settings = 12,
    ShortcutsHud = 13,
    Quit = 14,
}

impl MenuItemTag {
    fn from_raw(tag: isize) -> Option<Self> {
        match tag {
            1 => Some(Self::Annotate),
            2 => Some(Self::AnnotateNoControls),
            3 => Some(Self::Whiteboard),
            5 => Some(Self::HighlightCursor),
            6 => Some(Self::Spotlight),
            7 => Some(Self::Zoom),
            9 => Some(Self::ClearAnnotations),
            10 => Some(Self::SaveScreenshot),
            12 => Some(Self::Settings),
            13 => Some(Self::ShortcutsHud),
            14 => Some(Self::Quit),
            _ => None,
        }
    }

    fn to_action(self) -> AppAction {
        match self {
            Self::Annotate => AppAction::ToggleAnnotate {
                show_controls: None,
            },
            Self::AnnotateNoControls => AppAction::ToggleAnnotate {
                show_controls: Some(false),
            },
            Self::Whiteboard => AppAction::ToggleWhiteboard,
            Self::HighlightCursor => AppAction::ToggleCursorHighlight,
            Self::Spotlight => AppAction::ToggleSpotlight,
            Self::Zoom => AppAction::ToggleZoom,
            Self::ClearAnnotations => AppAction::ClearCanvas,
            Self::SaveScreenshot => AppAction::SaveScreenshot,
            Self::Settings => AppAction::OpenSettings,
            Self::ShortcutsHud => AppAction::ToggleShortcutsHud,
            Self::Quit => AppAction::Quit,
        }
    }
}

struct MenuBarTargetIvars {
    on_action: ActionCallback,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuBarTargetIvars]
    struct MenuBarTarget;

    impl MenuBarTarget {
        #[unsafe(method(handleMenuItem:))]
        fn handle_menu_item(&self, sender: &NSMenuItem) {
            if let Some(tag) = MenuItemTag::from_raw(sender.tag()) {
                (self.ivars().on_action)(tag.to_action());
            }
        }
    }

    unsafe impl NSObjectProtocol for MenuBarTarget {}
);

impl MenuBarTarget {
    fn new(mtm: MainThreadMarker, on_action: ActionCallback) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(MenuBarTargetIvars { on_action });
        unsafe { msg_send![super(this), init] }
    }
}

pub struct MenuBarController {
    mtm: MainThreadMarker,
    status_item: Retained<NSStatusItem>,
    _menu: Retained<NSMenu>,
    _target: Retained<MenuBarTarget>,
    annotate_item: Retained<NSMenuItem>,
    annotate_no_controls_item: Retained<NSMenuItem>,
    whiteboard_item: Retained<NSMenuItem>,
    cursor_highlight_item: Retained<NSMenuItem>,
    spotlight_item: Retained<NSMenuItem>,
    zoom_item: Retained<NSMenuItem>,
    clear_item: Retained<NSMenuItem>,
    save_item: Retained<NSMenuItem>,
    shortcuts_hud_item: Retained<NSMenuItem>,
    last_active_icon: Cell<Option<bool>>,
}

impl MenuBarController {
    pub fn new(mtm: MainThreadMarker, config: &AppConfig, on_action: ActionCallback) -> Self {
        let target = MenuBarTarget::new(mtm, on_action);
        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);

        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("CueMark"));
        menu.setAutoenablesItems(false);

        let annotate_item = make_item(
            mtm,
            "Annotate Screen",
            MenuItemTag::Annotate,
            &target,
            Some(&config.shortcuts.annotate),
            None,
        );
        let annotate_no_controls_item = make_item(
            mtm,
            "Annotate Without Controls",
            MenuItemTag::AnnotateNoControls,
            &target,
            Some(&config.shortcuts.annotate_no_controls),
            None,
        );
        let whiteboard_item = make_item(
            mtm,
            "Whiteboard",
            MenuItemTag::Whiteboard,
            &target,
            Some(&config.shortcuts.toggle_whiteboard),
            None,
        );
        let cursor_highlight_item = make_item(
            mtm,
            "Highlight Cursor",
            MenuItemTag::HighlightCursor,
            &target,
            Some(&config.shortcuts.cursor_highlight),
            None,
        );
        let spotlight_item = make_item(
            mtm,
            "Spotlight",
            MenuItemTag::Spotlight,
            &target,
            Some(&config.shortcuts.spotlight),
            None,
        );
        let zoom_item = make_item(
            mtm,
            "Zoom",
            MenuItemTag::Zoom,
            &target,
            Some(&config.shortcuts.zoom),
            None,
        );
        let clear_item = make_item(
            mtm,
            "Clear Annotations",
            MenuItemTag::ClearAnnotations,
            &target,
            None,
            None,
        );
        let save_item = make_item(
            mtm,
            "Save Screenshot",
            MenuItemTag::SaveScreenshot,
            &target,
            None,
            None,
        );
        let settings_item = make_item(
            mtm,
            "Settings…",
            MenuItemTag::Settings,
            &target,
            None,
            Some((",", NSEventModifierFlags::Command)),
        );
        let shortcuts_hud_item = make_item(
            mtm,
            "Shortcuts Cheat Sheet…",
            MenuItemTag::ShortcutsHud,
            &target,
            Some(&config.shortcuts.shortcuts_hud),
            None,
        );
        let quit_item = make_item(
            mtm,
            "Quit CueMark",
            MenuItemTag::Quit,
            &target,
            None,
            Some(("q", NSEventModifierFlags::Command)),
        );

        menu.addItem(&annotate_item);
        menu.addItem(&annotate_no_controls_item);
        menu.addItem(&whiteboard_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&cursor_highlight_item);
        menu.addItem(&spotlight_item);
        menu.addItem(&zoom_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&clear_item);
        menu.addItem(&save_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&settings_item);
        menu.addItem(&shortcuts_hud_item);
        menu.addItem(&quit_item);

        status_item.setMenu(Some(&menu));

        let controller = Self {
            mtm,
            status_item,
            _menu: menu,
            _target: target,
            annotate_item,
            annotate_no_controls_item,
            whiteboard_item,
            cursor_highlight_item,
            spotlight_item,
            zoom_item,
            clear_item,
            save_item,
            shortcuts_hud_item,
            last_active_icon: Cell::new(None),
        };
        controller.sync_state(&AppMenuState::default(), config);
        controller
    }

    pub fn sync_state(&self, state: &AppMenuState, config: &AppConfig) {
        self.update_status_icon(state.is_any_mode_active());
        self.set_visible(!config.general.hide_menu_bar_icon);

        set_checked(&self.annotate_item, state.annotating);
        set_checked(&self.whiteboard_item, state.whiteboard);
        set_checked(&self.cursor_highlight_item, state.cursor_highlight);
        set_checked(&self.spotlight_item, state.spotlight);
        set_checked(&self.zoom_item, state.zoom);

        self.clear_item.setEnabled(state.can_clear_or_save);
        self.save_item.setEnabled(state.can_clear_or_save);

        apply_shortcut_hint(&self.annotate_item, &config.shortcuts.annotate);
        apply_shortcut_hint(
            &self.annotate_no_controls_item,
            &config.shortcuts.annotate_no_controls,
        );
        apply_shortcut_hint(&self.whiteboard_item, &config.shortcuts.toggle_whiteboard);
        apply_shortcut_hint(
            &self.cursor_highlight_item,
            &config.shortcuts.cursor_highlight,
        );
        apply_shortcut_hint(&self.spotlight_item, &config.shortcuts.spotlight);
        apply_shortcut_hint(&self.zoom_item, &config.shortcuts.zoom);
        apply_shortcut_hint(&self.shortcuts_hud_item, &config.shortcuts.shortcuts_hud);
    }

    pub fn set_visible(&self, visible: bool) {
        if self.status_item.isVisible() != visible {
            self.status_item.setVisible(visible);
        }
    }

    fn update_status_icon(&self, active: bool) {
        if self.last_active_icon.get() == Some(active) {
            return;
        }
        self.last_active_icon.set(Some(active));

        let Some(button) = self.status_item.button(self.mtm) else {
            return;
        };

        let symbol_name = if active {
            "pencil.tip.crop.circle.fill"
        } else {
            "pencil.tip.crop.circle"
        };

        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol_name),
            Some(&NSString::from_str("CueMark")),
        );

        if let Some(img) = image {
            img.setTemplate(true);
            button.setImage(Some(&img));
            button.setTitle(&NSString::from_str(""));
        } else {
            button.setImage(None);
            button.setTitle(&NSString::from_str("CM"));
        }
        button.setToolTip(Some(&NSString::from_str("CueMark")));
    }
}

impl Drop for MenuBarController {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status_item);
    }
}

fn make_item(
    mtm: MainThreadMarker,
    title: &str,
    tag: MenuItemTag,
    target: &MenuBarTarget,
    shortcut: Option<&ShortcutSpec>,
    explicit_equiv: Option<(&str, NSEventModifierFlags)>,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &NSString::from_str(title),
            Some(sel!(handleMenuItem:)),
            &NSString::from_str(""),
        )
    };
    item.setTag(tag as NSInteger);
    unsafe {
        item.setTarget(Some(target));
    }
    item.setEnabled(true);

    if let Some(spec) = shortcut {
        apply_shortcut_hint(&item, spec);
    } else if let Some((key, mask)) = explicit_equiv {
        item.setKeyEquivalent(&NSString::from_str(key));
        item.setKeyEquivalentModifierMask(mask);
    } else {
        item.setKeyEquivalentModifierMask(NSEventModifierFlags::empty());
    }

    item
}

fn set_checked(item: &NSMenuItem, checked: bool) {
    let target_state = if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    };
    if item.state() != target_state {
        item.setState(target_state);
    }
}

fn apply_shortcut_hint(item: &NSMenuItem, spec: &ShortcutSpec) {
    let (equiv, mask) = shortcut_to_key_equivalent(spec);
    item.setKeyEquivalent(&NSString::from_str(&equiv));
    item.setKeyEquivalentModifierMask(mask);
}

/// Converts a `ShortcutSpec` into AppKit `(keyEquivalent, NSEventModifierFlags)` so
/// `NSMenuItem` renders the exact shortcut badge in the right-aligned shortcut column.
fn shortcut_to_key_equivalent(spec: &ShortcutSpec) -> (String, NSEventModifierFlags) {
    let trimmed = spec.key.trim();
    if trimmed.is_empty() {
        return (String::new(), NSEventModifierFlags::empty());
    }

    let mut mask = NSEventModifierFlags::empty();
    if spec.ctrl {
        mask |= NSEventModifierFlags::Control;
    }
    if spec.alt {
        mask |= NSEventModifierFlags::Option;
    }
    if spec.shift {
        mask |= NSEventModifierFlags::Shift;
    }
    if spec.cmd {
        mask |= NSEventModifierFlags::Command;
    }

    let key = match trimmed {
        "\x7f" | "\u{8}" => "\u{0008}".to_string(),
        "\x1b" => "\u{001b}".to_string(),
        "\r" | "\n" => "\r".to_string(),
        "\t" => "\t".to_string(),
        " " => " ".to_string(),
        other => match other.to_ascii_lowercase().as_str() {
            "backspace" | "delete_back" => "\u{0008}".to_string(),
            "delete" | "forwarddelete" => "\u{F728}".to_string(),
            "escape" | "esc" => "\u{001b}".to_string(),
            "enter" | "return" => "\r".to_string(),
            "tab" => "\t".to_string(),
            "space" | "spacebar" => " ".to_string(),
            "up" | "arrowup" => "\u{F700}".to_string(),
            "down" | "arrowdown" => "\u{F701}".to_string(),
            "left" | "arrowleft" => "\u{F702}".to_string(),
            "right" | "arrowright" => "\u{F703}".to_string(),
            fn_key if fn_key.starts_with('f') => {
                if let Ok(num) = fn_key[1..].parse::<u32>()
                    && (1..=20).contains(&num)
                    && let Some(ch) = char::from_u32(0xF704 + (num - 1))
                {
                    ch.to_string()
                } else {
                    fn_key.to_string()
                }
            }
            // Lowercase letters so AppKit does not implicitly add Shift (`⇧`) to `keyEquivalent`.
            lower if lower.len() == 1 && lower.as_bytes()[0].is_ascii_alphabetic() => {
                lower.to_string()
            }
            other_lower => other_lower.to_string(),
        },
    };

    (key, mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_tags_roundtrip_and_actions() {
        assert_eq!(
            MenuItemTag::from_raw(1).map(MenuItemTag::to_action),
            Some(AppAction::ToggleAnnotate {
                show_controls: None
            })
        );
        assert_eq!(
            MenuItemTag::from_raw(2).map(MenuItemTag::to_action),
            Some(AppAction::ToggleAnnotate {
                show_controls: Some(false)
            })
        );
        assert_eq!(
            MenuItemTag::from_raw(3).map(MenuItemTag::to_action),
            Some(AppAction::ToggleWhiteboard)
        );
        assert_eq!(
            MenuItemTag::from_raw(5).map(MenuItemTag::to_action),
            Some(AppAction::ToggleCursorHighlight)
        );
        assert_eq!(
            MenuItemTag::from_raw(6).map(MenuItemTag::to_action),
            Some(AppAction::ToggleSpotlight)
        );
        assert_eq!(
            MenuItemTag::from_raw(7).map(MenuItemTag::to_action),
            Some(AppAction::ToggleZoom)
        );
        assert_eq!(
            MenuItemTag::from_raw(9).map(MenuItemTag::to_action),
            Some(AppAction::ClearCanvas)
        );
        assert_eq!(
            MenuItemTag::from_raw(10).map(MenuItemTag::to_action),
            Some(AppAction::SaveScreenshot)
        );
        assert_eq!(
            MenuItemTag::from_raw(12).map(MenuItemTag::to_action),
            Some(AppAction::OpenSettings)
        );
        assert_eq!(
            MenuItemTag::from_raw(13).map(MenuItemTag::to_action),
            Some(AppAction::ToggleShortcutsHud)
        );
        assert_eq!(
            MenuItemTag::from_raw(14).map(MenuItemTag::to_action),
            Some(AppAction::Quit)
        );
        assert_eq!(MenuItemTag::from_raw(99), None);
    }

    #[test]
    fn shortcut_key_equivalent_mapping_preserves_modifiers_and_lowercase() {
        let ctrl_a = ShortcutSpec::ctrl("A");
        let (k, m) = shortcut_to_key_equivalent(&ctrl_a);
        assert_eq!(k, "a");
        assert_eq!(m, NSEventModifierFlags::Control);

        let plain_w = ShortcutSpec::plain("W");
        let (kw, mw) = shortcut_to_key_equivalent(&plain_w);
        assert_eq!(kw, "w");
        assert_eq!(mw, NSEventModifierFlags::empty());

        let f5 = ShortcutSpec::new("F5", false, true, false, false);
        let (kf5, mf5) = shortcut_to_key_equivalent(&f5);
        assert_eq!(kf5, "\u{F708}");
        assert_eq!(mf5, NSEventModifierFlags::Option);
    }

    #[test]
    fn active_state_detects_any_feature() {
        let mut s = AppMenuState::default();
        assert!(!s.is_any_mode_active());
        s.zoom = true;
        assert!(s.is_any_mode_active());
    }
}
