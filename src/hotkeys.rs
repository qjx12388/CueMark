use crate::actions::AppAction;
use crate::config::{ShortcutSpec, ShortcutsConfig};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;

const CURSOR_SIZE_STEP: f64 = 20.0;

#[derive(Debug, Clone)]
struct RegisteredEntry {
    name: String,
    hotkey: HotKey,
    action: AppAction,
}

pub struct HotkeyManager {
    manager: GlobalHotKeyManager,
    global_entries: Vec<RegisteredEntry>,
    session_entries: Vec<RegisteredEntry>,
    session_active: bool,
    registered_session_specs: Option<[ShortcutSpec; 5]>,
    id_to_action: HashMap<u32, AppAction>,
    global_errors: Vec<(String, String)>,
    session_errors: Vec<(String, String)>,
    combined_errors: Vec<(String, String)>,
}

impl HotkeyManager {
    pub fn new() -> Result<Self, String> {
        let manager =
            GlobalHotKeyManager::new().map_err(|e| format!("failed to init hotkey manager: {e}"))?;
        Ok(Self {
            manager,
            global_entries: Vec::new(),
            session_entries: Vec::new(),
            session_active: false,
            registered_session_specs: None,
            id_to_action: HashMap::new(),
            global_errors: Vec::new(),
            session_errors: Vec::new(),
            combined_errors: Vec::new(),
        })
    }

    pub fn apply_shortcuts(&mut self, shortcuts: &ShortcutsConfig) {
        self.unregister_global();
        self.global_errors.clear();

        let was_session_active = self.session_active;
        if was_session_active {
            self.unregister_session();
            self.session_errors.clear();
        }

        let specs: [(&str, &ShortcutSpec, AppAction); 5] = [
            (
                "annotate",
                &shortcuts.annotate,
                AppAction::ToggleAnnotate {
                    show_controls: None,
                },
            ),
            (
                "annotate_no_controls",
                &shortcuts.annotate_no_controls,
                AppAction::ToggleAnnotate {
                    show_controls: Some(false),
                },
            ),
            (
                "cursor_highlight",
                &shortcuts.cursor_highlight,
                AppAction::ToggleCursorHighlight,
            ),
            (
                "spotlight",
                &shortcuts.spotlight,
                AppAction::ToggleSpotlight,
            ),
            ("zoom", &shortcuts.zoom, AppAction::ToggleZoom),
        ];

        for (name, spec, action) in specs {
            if spec.key.trim().is_empty() && spec.key != " " {
                continue;
            }
            match shortcut_to_hotkey(spec) {
                Ok(hotkey) => {
                    if self.has_registered_id(hotkey.id()) {
                        self.global_errors.push((
                            name.to_string(),
                            format!(
                                "shortcut {} duplicates another active shortcut",
                                spec.display_label()
                            ),
                        ));
                        continue;
                    }
                    match self.manager.register(hotkey) {
                        Ok(()) => {
                            self.global_entries.push(RegisteredEntry {
                                name: name.to_string(),
                                hotkey,
                                action,
                            });
                        }
                        Err(err) => {
                            self.global_errors.push((
                                name.to_string(),
                                format!(
                                    "could not register {} ({err})",
                                    spec.display_label()
                                ),
                            ));
                        }
                    }
                }
                Err(msg) => {
                    self.global_errors.push((name.to_string(), msg));
                }
            }
        }

        if was_session_active {
            self.register_session_entries(shortcuts);
        }

        self.rebuild_lookup_and_errors();
    }

    pub fn set_cursor_session_active(&mut self, active: bool, shortcuts: &ShortcutsConfig) {
        let next_specs = session_specs_array(shortcuts);
        if self.session_active == active {
            if !active {
                return;
            }
            if self.registered_session_specs.as_ref() == Some(&next_specs) {
                return;
            }
        }

        self.unregister_session();
        self.session_errors.clear();
        self.session_active = active;

        if active {
            self.register_session_entries(shortcuts);
            self.registered_session_specs = Some(next_specs);
        } else {
            self.registered_session_specs = None;
        }

        self.rebuild_lookup_and_errors();
    }

    pub fn poll_actions(&self) -> Vec<AppAction> {
        let mut actions = Vec::new();
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state == HotKeyState::Pressed
                && let Some(action) = self.id_to_action.get(&event.id)
            {
                actions.push(action.clone());
            }
        }
        actions
    }

    pub fn registration_errors(&self) -> &[(String, String)] {
        &self.combined_errors
    }

    fn register_session_entries(&mut self, shortcuts: &ShortcutsConfig) {
        let specs: [(&str, &ShortcutSpec, AppAction); 5] = [
            (
                "size_up",
                &shortcuts.size_up,
                AppAction::StepCursorSize(CURSOR_SIZE_STEP),
            ),
            (
                "size_down",
                &shortcuts.size_down,
                AppAction::StepCursorSize(-CURSOR_SIZE_STEP),
            ),
            (
                "zoom_in",
                &shortcuts.zoom_in,
                AppAction::StepZoomLevel(crate::cursor_state::ZOOM_STEP),
            ),
            (
                "zoom_out",
                &shortcuts.zoom_out,
                AppAction::StepZoomLevel(-crate::cursor_state::ZOOM_STEP),
            ),
            (
                "toggle_fullscreen_zoom",
                &shortcuts.toggle_fullscreen_zoom,
                AppAction::ToggleFullScreenZoom,
            ),
        ];

        for (name, spec, action) in specs {
            if spec.key.trim().is_empty() && spec.key != " " {
                continue;
            }
            match shortcut_to_hotkey(spec) {
                Ok(hotkey) => {
                    if self.has_registered_id(hotkey.id()) {
                        self.session_errors.push((
                            name.to_string(),
                            format!(
                                "shortcut {} conflicts with another active shortcut",
                                spec.display_label()
                            ),
                        ));
                        continue;
                    }
                    match self.manager.register(hotkey) {
                        Ok(()) => {
                            self.session_entries.push(RegisteredEntry {
                                name: name.to_string(),
                                hotkey,
                                action,
                            });
                        }
                        Err(err) => {
                            self.session_errors.push((
                                name.to_string(),
                                format!(
                                    "could not register {} ({err})",
                                    spec.display_label()
                                ),
                            ));
                        }
                    }
                }
                Err(msg) => {
                    self.session_errors.push((name.to_string(), msg));
                }
            }
        }
    }

    fn unregister_global(&mut self) {
        if !self.global_entries.is_empty() {
            let hotkeys: Vec<HotKey> = self.global_entries.iter().map(|e| e.hotkey).collect();
            let _ = self.manager.unregister_all(&hotkeys);
            self.global_entries.clear();
        }
    }

    fn unregister_session(&mut self) {
        if !self.session_entries.is_empty() {
            let hotkeys: Vec<HotKey> = self.session_entries.iter().map(|e| e.hotkey).collect();
            let _ = self.manager.unregister_all(&hotkeys);
            self.session_entries.clear();
        }
    }

    fn has_registered_id(&self, id: u32) -> bool {
        self.global_entries.iter().any(|e| e.hotkey.id() == id)
            || self.session_entries.iter().any(|e| e.hotkey.id() == id)
    }

    fn rebuild_lookup_and_errors(&mut self) {
        self.id_to_action.clear();
        for entry in self
            .global_entries
            .iter()
            .chain(self.session_entries.iter())
        {
            let _ = (&entry.name, entry.hotkey);
            self.id_to_action
                .insert(entry.hotkey.id(), entry.action.clone());
        }

        self.combined_errors.clear();
        self.combined_errors
            .extend(self.global_errors.iter().cloned());
        self.combined_errors
            .extend(self.session_errors.iter().cloned());
    }
}

fn session_specs_array(shortcuts: &ShortcutsConfig) -> [ShortcutSpec; 5] {
    [
        shortcuts.size_up.clone(),
        shortcuts.size_down.clone(),
        shortcuts.zoom_in.clone(),
        shortcuts.zoom_out.clone(),
        shortcuts.toggle_fullscreen_zoom.clone(),
    ]
}

pub(crate) fn shortcut_to_hotkey(spec: &ShortcutSpec) -> Result<HotKey, String> {
    let code = parse_key_code(&spec.key)
        .ok_or_else(|| format!("unsupported hotkey key '{}'", spec.key))?;
    let mut mods = Modifiers::empty();
    if spec.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if spec.alt {
        mods |= Modifiers::ALT;
    }
    if spec.shift {
        mods |= Modifiers::SHIFT;
    }
    if spec.cmd {
        mods |= Modifiers::META;
    }
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok(HotKey::new(mods_opt, code))
}

fn parse_key_code(raw: &str) -> Option<Code> {
    if raw == " " {
        return Some(Code::Space);
    }
    let trimmed = raw.trim();
    match trimmed {
        "\x7f" | "\u{8}" => return Some(Code::Backspace),
        "\x1b" => return Some(Code::Escape),
        "\r" | "\n" => return Some(Code::Enter),
        "\t" => return Some(Code::Tab),
        _ => {}
    }

    let upper = trimmed.to_ascii_uppercase();
    match upper.as_str() {
        "A" | "KEYA" => Some(Code::KeyA),
        "B" | "KEYB" => Some(Code::KeyB),
        "C" | "KEYC" => Some(Code::KeyC),
        "D" | "KEYD" => Some(Code::KeyD),
        "E" | "KEYE" => Some(Code::KeyE),
        "F" | "KEYF" => Some(Code::KeyF),
        "G" | "KEYG" => Some(Code::KeyG),
        "H" | "KEYH" => Some(Code::KeyH),
        "I" | "KEYI" => Some(Code::KeyI),
        "J" | "KEYJ" => Some(Code::KeyJ),
        "K" | "KEYK" => Some(Code::KeyK),
        "L" | "KEYL" => Some(Code::KeyL),
        "M" | "KEYM" => Some(Code::KeyM),
        "N" | "KEYN" => Some(Code::KeyN),
        "O" | "KEYO" => Some(Code::KeyO),
        "P" | "KEYP" => Some(Code::KeyP),
        "Q" | "KEYQ" => Some(Code::KeyQ),
        "R" | "KEYR" => Some(Code::KeyR),
        "S" | "KEYS" => Some(Code::KeyS),
        "T" | "KEYT" => Some(Code::KeyT),
        "U" | "KEYU" => Some(Code::KeyU),
        "V" | "KEYV" => Some(Code::KeyV),
        "W" | "KEYW" => Some(Code::KeyW),
        "X" | "KEYX" => Some(Code::KeyX),
        "Y" | "KEYY" => Some(Code::KeyY),
        "Z" | "KEYZ" => Some(Code::KeyZ),
        "0" | "DIGIT0" => Some(Code::Digit0),
        "1" | "DIGIT1" => Some(Code::Digit1),
        "2" | "DIGIT2" => Some(Code::Digit2),
        "3" | "DIGIT3" => Some(Code::Digit3),
        "4" | "DIGIT4" => Some(Code::Digit4),
        "5" | "DIGIT5" => Some(Code::Digit5),
        "6" | "DIGIT6" => Some(Code::Digit6),
        "7" | "DIGIT7" => Some(Code::Digit7),
        "8" | "DIGIT8" => Some(Code::Digit8),
        "9" | "DIGIT9" => Some(Code::Digit9),
        "=" | "+" | "EQUAL" => Some(Code::Equal),
        "-" | "_" | "MINUS" => Some(Code::Minus),
        "." | "PERIOD" => Some(Code::Period),
        "," | "COMMA" => Some(Code::Comma),
        "/" | "?" | "SLASH" => Some(Code::Slash),
        "[" | "{" | "BRACKETLEFT" => Some(Code::BracketLeft),
        "]" | "}" | "BRACKETRIGHT" => Some(Code::BracketRight),
        "\\" | "|" | "BACKSLASH" => Some(Code::Backslash),
        ";" | ":" | "SEMICOLON" => Some(Code::Semicolon),
        "'" | "\"" | "QUOTE" => Some(Code::Quote),
        "`" | "~" | "BACKQUOTE" => Some(Code::Backquote),
        "BACKSPACE" | "DELETE_BACK" | "⌫" => Some(Code::Backspace),
        "DELETE" | "FORWARDDELETE" | "⌦" => Some(Code::Delete),
        "ESC" | "ESCAPE" | "⎋" => Some(Code::Escape),
        "ENTER" | "RETURN" | "↩" => Some(Code::Enter),
        "TAB" | "⇥" => Some(Code::Tab),
        "SPACE" | "SPACEBAR" | "␣" => Some(Code::Space),
        "UP" | "ARROWUP" | "↑" => Some(Code::ArrowUp),
        "DOWN" | "ARROWDOWN" | "↓" => Some(Code::ArrowDown),
        "LEFT" | "ARROWLEFT" | "←" => Some(Code::ArrowLeft),
        "RIGHT" | "ARROWRIGHT" | "→" => Some(Code::ArrowRight),
        "HOME" => Some(Code::Home),
        "END" => Some(Code::End),
        "PAGEUP" => Some(Code::PageUp),
        "PAGEDOWN" => Some(Code::PageDown),
        "F1" => Some(Code::F1),
        "F2" => Some(Code::F2),
        "F3" => Some(Code::F3),
        "F4" => Some(Code::F4),
        "F5" => Some(Code::F5),
        "F6" => Some(Code::F6),
        "F7" => Some(Code::F7),
        "F8" => Some(Code::F8),
        "F9" => Some(Code::F9),
        "F10" => Some(Code::F10),
        "F11" => Some(Code::F11),
        "F12" => Some(Code::F12),
        "F13" => Some(Code::F13),
        "F14" => Some(Code::F14),
        "F15" => Some(Code::F15),
        "F16" => Some(Code::F16),
        "F17" => Some(Code::F17),
        "F18" => Some(Code::F18),
        "F19" => Some(Code::F19),
        "F20" => Some(Code::F20),
        "NUMPAD0" => Some(Code::Numpad0),
        "NUMPAD1" => Some(Code::Numpad1),
        "NUMPAD2" => Some(Code::Numpad2),
        "NUMPAD3" => Some(Code::Numpad3),
        "NUMPAD4" => Some(Code::Numpad4),
        "NUMPAD5" => Some(Code::Numpad5),
        "NUMPAD6" => Some(Code::Numpad6),
        "NUMPAD7" => Some(Code::Numpad7),
        "NUMPAD8" => Some(Code::Numpad8),
        "NUMPAD9" => Some(Code::Numpad9),
        "NUMPADADD" => Some(Code::NumpadAdd),
        "NUMPADSUBTRACT" => Some(Code::NumpadSubtract),
        "NUMPADMULTIPLY" => Some(Code::NumpadMultiply),
        "NUMPADDIVIDE" => Some(Code::NumpadDivide),
        "NUMPADDECIMAL" => Some(Code::NumpadDecimal),
        "NUMPADEQUAL" => Some(Code::NumpadEqual),
        "NUMPADENTER" => Some(Code::NumpadEnter),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_global_and_session_shortcuts_map_to_valid_hotkeys() {
        let cfg = ShortcutsConfig::default();
        for spec in [
            &cfg.annotate,
            &cfg.annotate_no_controls,
            &cfg.cursor_highlight,
            &cfg.spotlight,
            &cfg.zoom,
            &cfg.size_up,
            &cfg.size_down,
            &cfg.zoom_in,
            &cfg.zoom_out,
            &cfg.toggle_fullscreen_zoom,
        ] {
            let hk = shortcut_to_hotkey(spec).expect("valid default shortcut");
            assert_ne!(hk.id(), 0);
        }
    }

    #[test]
    fn hotkey_conversion_preserves_modifiers_and_special_keys() {
        let a = shortcut_to_hotkey(&ShortcutSpec::ctrl_alt("a")).unwrap();
        assert_eq!(a.mods, Modifiers::CONTROL | Modifiers::ALT);
        assert_eq!(a.key, Code::KeyA);

        let fs = shortcut_to_hotkey(&ShortcutSpec::ctrl("/")).unwrap();
        assert_eq!(fs.mods, Modifiers::CONTROL);
        assert_eq!(fs.key, Code::Slash);

        let space = shortcut_to_hotkey(&ShortcutSpec::new(" ", false, false, true, true)).unwrap();
        assert_eq!(space.mods, Modifiers::SHIFT | Modifiers::META);
        assert_eq!(space.key, Code::Space);

        assert!(shortcut_to_hotkey(&ShortcutSpec::plain("")).is_err());

        let f12 = shortcut_to_hotkey(&ShortcutSpec::new("F12", true, false, false, true)).unwrap();
        assert_eq!(f12.mods, Modifiers::CONTROL | Modifiers::META);
        assert_eq!(f12.key, Code::F12);

        let arrows = shortcut_to_hotkey(&ShortcutSpec::plain("ArrowUp")).unwrap();
        assert_eq!(arrows.key, Code::ArrowUp);

        let del = shortcut_to_hotkey(&ShortcutSpec::plain("Delete")).unwrap();
        assert_eq!(del.key, Code::Delete);

        let eq = shortcut_to_hotkey(&ShortcutSpec::ctrl("=")).unwrap();
        assert_eq!(eq.key, Code::Equal);
    }
}
