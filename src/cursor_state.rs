use crate::config::AppConfig;
use crate::geometry::Point;

pub const ZOOM_STEP: f64 = 0.25;
pub const ZOOM_MIN: f64 = 1.5;
pub const ZOOM_MAX: f64 = 8.0;
const OVERLAY_FADE_SECS: f64 = 0.2;
const RIPPLE_DURATION_SECS: f64 = 0.45;
const ZOOM_HUD_DURATION_SECS: f64 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClickRipple {
    pub origin: Point,
    pub button: MouseButton,
    pub started_at: f64,
    pub progress: f64,
    pub opacity: f64,
}

#[derive(Debug, Clone)]
pub struct CursorToolsState {
    pub highlight_active: bool,
    pub spotlight_active: bool,
    pub zoom_active: bool,
    pub zoom_full_screen: bool,
    pub cursor_global: Point,
    pub last_moved_at: f64,
    pub highlight_opacity: f64,
    pub spotlight_opacity: f64,
    pub ripples: Vec<ClickRipple>,
    pub highlight_size: f64,
    pub spotlight_size: f64,
    pub lens_size: f64,
    pub zoom_level: f64,
    pub zoom_hud_until: f64,
    last_tick_at: f64,
    hud_show_pending: bool,
    show_only_on_clicks: bool,
    hide_highlight_when_inactive: bool,
    hide_spotlight_when_inactive: bool,
    highlight_idle_hidden: bool,
    spotlight_idle_hidden: bool,
}

impl CursorToolsState {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            highlight_active: false,
            spotlight_active: false,
            zoom_active: false,
            zoom_full_screen: config.zoom.default_full_screen,
            cursor_global: Point::ZERO,
            last_moved_at: 0.0,
            highlight_opacity: 0.0,
            spotlight_opacity: 0.0,
            ripples: Vec::new(),
            highlight_size: config.cursor_highlight.size,
            spotlight_size: config.spotlight.size,
            lens_size: config.zoom.lens_size,
            zoom_level: config.zoom.zoom_level.clamp(ZOOM_MIN, ZOOM_MAX),
            zoom_hud_until: 0.0,
            last_tick_at: 0.0,
            hud_show_pending: false,
            show_only_on_clicks: config.cursor_highlight.show_only_on_clicks,
            hide_highlight_when_inactive: config.cursor_highlight.hide_when_inactive,
            hide_spotlight_when_inactive: config.spotlight.hide_when_inactive,
            highlight_idle_hidden: false,
            spotlight_idle_hidden: false,
        }
    }

    pub fn sync_config(&mut self, config: &AppConfig) {
        self.highlight_size = config.cursor_highlight.size;
        self.spotlight_size = config.spotlight.size;
        self.lens_size = config.zoom.lens_size;
        self.zoom_level = config.zoom.zoom_level.clamp(ZOOM_MIN, ZOOM_MAX);
        self.zoom_full_screen = config.zoom.default_full_screen;
        self.show_only_on_clicks = config.cursor_highlight.show_only_on_clicks;
        self.hide_highlight_when_inactive = config.cursor_highlight.hide_when_inactive;
        self.hide_spotlight_when_inactive = config.spotlight.hide_when_inactive;
        if !self.hide_highlight_when_inactive {
            self.highlight_idle_hidden = false;
        }
        if !self.hide_spotlight_when_inactive {
            self.spotlight_idle_hidden = false;
        }
    }

    pub fn toggle_highlight(&mut self, now: f64, config: &AppConfig) -> bool {
        self.highlight_active = !self.highlight_active;
        self.show_only_on_clicks = config.cursor_highlight.show_only_on_clicks;
        self.hide_highlight_when_inactive = config.cursor_highlight.hide_when_inactive;
        self.highlight_idle_hidden = false;
        if self.highlight_active {
            self.last_moved_at = now;
            if !config.cursor_highlight.show_only_on_clicks {
                self.highlight_opacity = 1.0;
            }
        }
        self.highlight_active
    }

    pub fn toggle_spotlight(&mut self, now: f64, config: &AppConfig) -> bool {
        self.spotlight_active = !self.spotlight_active;
        self.hide_spotlight_when_inactive = config.spotlight.hide_when_inactive;
        self.spotlight_idle_hidden = false;
        if self.spotlight_active {
            self.last_moved_at = now;
            self.spotlight_opacity = 1.0;
        }
        self.spotlight_active
    }

    pub fn toggle_zoom(&mut self, now: f64, config: &AppConfig) -> bool {
        self.zoom_active = !self.zoom_active;
        if self.zoom_active {
            self.last_moved_at = now;
            self.zoom_full_screen = config.zoom.default_full_screen;
            self.zoom_hud_until = now + ZOOM_HUD_DURATION_SECS;
            self.hud_show_pending = false;
        } else {
            self.zoom_hud_until = 0.0;
            self.hud_show_pending = false;
        }
        self.zoom_active
    }

    pub fn on_mouse_move(&mut self, global_pt: Point, now: f64) {
        self.cursor_global = global_pt;
        self.last_moved_at = now;
        self.highlight_idle_hidden = false;
        self.spotlight_idle_hidden = false;
    }

    pub fn on_mouse_click(
        &mut self,
        global_pt: Point,
        button: MouseButton,
        now: f64,
        config: &AppConfig,
    ) {
        self.cursor_global = global_pt;
        self.last_moved_at = now;
        if !self.highlight_active {
            return;
        }
        let enabled = match button {
            MouseButton::Left => config.cursor_highlight.left_click_effect,
            MouseButton::Right => config.cursor_highlight.right_click_effect,
        };
        if enabled {
            self.ripples.push(ClickRipple {
                origin: global_pt,
                button,
                started_at: now,
                progress: 0.0,
                opacity: 1.0,
            });
        }
    }

    pub fn step_active_size(&mut self, delta: f64) {
        if self.zoom_active && !self.zoom_full_screen {
            self.lens_size = (self.lens_size + delta).clamp(120.0, 720.0);
        } else if self.spotlight_active {
            self.spotlight_size = (self.spotlight_size + delta).clamp(60.0, 900.0);
        } else if self.highlight_active {
            self.highlight_size = (self.highlight_size + delta).clamp(16.0, 240.0);
        }
    }

    pub fn step_zoom_level(&mut self, delta: f64) -> f64 {
        self.zoom_level = (self.zoom_level + delta).clamp(ZOOM_MIN, ZOOM_MAX);
        self.hud_show_pending = true;
        self.zoom_hud_until = self.last_tick_at + ZOOM_HUD_DURATION_SECS;
        self.zoom_level
    }

    pub fn step_zoom_level_at(&mut self, delta: f64, now: f64) -> f64 {
        self.zoom_level = (self.zoom_level + delta).clamp(ZOOM_MIN, ZOOM_MAX);
        self.hud_show_pending = false;
        self.zoom_hud_until = now + ZOOM_HUD_DURATION_SECS;
        self.zoom_level
    }

    pub fn toggle_full_screen_zoom(&mut self) -> bool {
        self.zoom_full_screen = !self.zoom_full_screen;
        self.zoom_full_screen
    }

    pub fn is_zoom_hud_visible(&self, now: f64) -> bool {
        self.zoom_active && (self.hud_show_pending || now < self.zoom_hud_until)
    }

    pub fn tick(&mut self, now: f64, config: &AppConfig) -> bool {
        let mut changed = false;
        self.show_only_on_clicks = config.cursor_highlight.show_only_on_clicks;
        self.hide_highlight_when_inactive = config.cursor_highlight.hide_when_inactive;
        self.hide_spotlight_when_inactive = config.spotlight.hide_when_inactive;

        let prev_tick = self.last_tick_at;
        let dt = if prev_tick > 0.0 && now >= prev_tick {
            (now - prev_tick).min(1.0)
        } else {
            OVERLAY_FADE_SECS
        };
        self.last_tick_at = now;

        if self.hud_show_pending {
            self.hud_show_pending = false;
            self.zoom_hud_until = now + ZOOM_HUD_DURATION_SECS;
            changed = true;
        } else if self.zoom_active && prev_tick < self.zoom_hud_until && now >= self.zoom_hud_until
        {
            changed = true;
        }

        let step = (dt / OVERLAY_FADE_SECS).clamp(0.0, 1.0);

        // Highlight target opacity
        let highlight_inactive = config.cursor_highlight.hide_when_inactive
            && (now - self.last_moved_at) >= config.cursor_highlight.inactive_timeout_secs;
        let highlight_target = if !self.highlight_active
            || config.cursor_highlight.show_only_on_clicks
            || highlight_inactive
        {
            0.0
        } else {
            1.0
        };
        let next_hl = move_toward(self.highlight_opacity, highlight_target, step);
        if (next_hl - self.highlight_opacity).abs() > 1e-6 {
            self.highlight_opacity = next_hl;
            changed = true;
        }
        self.highlight_idle_hidden =
            self.highlight_active && highlight_inactive && self.highlight_opacity <= 1e-6;

        // Spotlight target opacity
        let spotlight_inactive = config.spotlight.hide_when_inactive
            && (now - self.last_moved_at) >= config.spotlight.inactive_timeout_secs;
        let spotlight_target = if !self.spotlight_active || spotlight_inactive {
            0.0
        } else {
            1.0
        };
        let next_sp = move_toward(self.spotlight_opacity, spotlight_target, step);
        if (next_sp - self.spotlight_opacity).abs() > 1e-6 {
            self.spotlight_opacity = next_sp;
            changed = true;
        }
        self.spotlight_idle_hidden =
            self.spotlight_active && spotlight_inactive && self.spotlight_opacity <= 1e-6;

        // Advance click ripples
        let mut i = 0;
        while i < self.ripples.len() {
            let progress = ((now - self.ripples[i].started_at) / RIPPLE_DURATION_SECS).clamp(0.0, 1.0);
            if progress >= 1.0 {
                self.ripples.remove(i);
                changed = true;
            } else {
                let opacity = (1.0 - progress).powi(2);
                if (self.ripples[i].progress - progress).abs() > 1e-6
                    || (self.ripples[i].opacity - opacity).abs() > 1e-6
                {
                    self.ripples[i].progress = progress;
                    self.ripples[i].opacity = opacity;
                    changed = true;
                }
                i += 1;
            }
        }

        changed
    }

    pub fn needs_timer(&self) -> bool {
        if !self.ripples.is_empty() {
            return true;
        }
        let hl_target = if self.highlight_active
            && !self.show_only_on_clicks
            && !self.highlight_idle_hidden
        {
            1.0
        } else {
            0.0
        };
        if (self.highlight_opacity - hl_target).abs() > 1e-6 {
            return true;
        }
        if self.highlight_active
            && !self.show_only_on_clicks
            && self.hide_highlight_when_inactive
            && !self.highlight_idle_hidden
        {
            return true;
        }

        let sp_target = if self.spotlight_active && !self.spotlight_idle_hidden {
            1.0
        } else {
            0.0
        };
        if (self.spotlight_opacity - sp_target).abs() > 1e-6 {
            return true;
        }
        if self.spotlight_active && self.hide_spotlight_when_inactive && !self.spotlight_idle_hidden
        {
            return true;
        }

        if self.zoom_active && (self.hud_show_pending || self.last_tick_at < self.zoom_hud_until) {
            return true;
        }
        false
    }

    pub fn any_session_active(&self) -> bool {
        self.highlight_active || self.spotlight_active || self.zoom_active
    }
}

#[inline]
fn move_toward(current: f64, target: f64, max_delta: f64) -> f64 {
    if (target - current).abs() <= max_delta {
        target
    } else if target > current {
        (current + max_delta).min(1.0)
    } else {
        (current - max_delta).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_inactivity_fade_and_ripples() {
        let mut cfg = AppConfig::default();
        cfg.cursor_highlight.hide_when_inactive = true;
        cfg.cursor_highlight.inactive_timeout_secs = 2.0;

        let mut state = CursorToolsState::new(&cfg);
        assert!(!state.any_session_active());
        assert!(!state.needs_timer());

        assert!(state.toggle_highlight(1.0, &cfg));
        assert!(state.any_session_active());
        assert_eq!(state.highlight_opacity, 1.0);
        assert!(state.needs_timer());

        state.on_mouse_click(Point::new(100.0, 200.0), MouseButton::Left, 1.1, &cfg);
        assert_eq!(state.ripples.len(), 1);
        assert!(state.tick(1.25, &cfg));
        assert!(state.ripples[0].progress > 0.0 && state.ripples[0].progress < 1.0);

        // Past ripple duration -> ripple pruned
        assert!(state.tick(1.7, &cfg));
        assert!(state.ripples.is_empty());

        // Past inactivity timeout -> highlight fades out
        assert!(state.tick(3.5, &cfg));
        assert_eq!(state.highlight_opacity, 0.0);

        // Moving mouse brings highlight back
        state.on_mouse_move(Point::new(120.0, 210.0), 4.0);
        assert!(state.tick(4.1, &cfg));
        assert!(state.highlight_opacity > 0.0);
    }

    #[test]
    fn zoom_and_sizing_controls() {
        let cfg = AppConfig::default();
        let mut state = CursorToolsState::new(&cfg);

        assert!(state.toggle_zoom(0.5, &cfg));
        assert!(state.is_zoom_hud_visible(1.0));
        assert!(!state.is_zoom_hud_visible(2.5));

        assert_eq!(state.step_zoom_level(ZOOM_STEP), 2.75);
        assert_eq!(state.step_zoom_level(10.0), ZOOM_MAX);
        assert_eq!(state.step_zoom_level(-20.0), ZOOM_MIN);

        let before_lens = state.lens_size;
        state.step_active_size(20.0);
        assert_eq!(state.lens_size, before_lens + 20.0);

        assert!(state.toggle_full_screen_zoom());
        assert!(state.zoom_full_screen);

        // With zoom in fullscreen and spotlight active, step_active_size adjusts spotlight
        state.toggle_spotlight(3.0, &cfg);
        let before_sp = state.spotlight_size;
        state.step_active_size(-30.0);
        assert_eq!(state.spotlight_size, before_sp - 30.0);

        // First tick anchors the pending zoom HUD window; later tick expires it
        assert!(state.tick(10.0, &cfg));
        assert!(state.is_zoom_hud_visible(10.5));
        assert!(state.needs_timer());
        assert!(state.tick(12.0, &cfg)); // zoom HUD expiration notifies redraw
        assert!(!state.is_zoom_hud_visible(12.0));
        assert!(!state.needs_timer());

        // Show only on clicks hides base ring and settles timer once ripples finish
        let mut click_cfg = AppConfig::default();
        click_cfg.cursor_highlight.show_only_on_clicks = true;
        let mut click_state = CursorToolsState::new(&click_cfg);
        click_state.toggle_highlight(1.0, &click_cfg);
        assert_eq!(click_state.highlight_opacity, 0.0);
        assert!(!click_state.needs_timer());
        click_state.on_mouse_click(Point::ZERO, MouseButton::Right, 1.2, &click_cfg);
        assert!(click_state.needs_timer());
        assert!(click_state.tick(2.0, &click_cfg));
        assert!(!click_state.needs_timer());
    }
}
