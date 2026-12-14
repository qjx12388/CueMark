#[cfg(target_os = "macos")]
pub mod annotate_view;
#[cfg(target_os = "macos")]
pub mod control_bar;
#[cfg(target_os = "macos")]
pub mod cursor_overlay;
#[cfg(target_os = "macos")]
pub mod menu_bar;
#[cfg(target_os = "macos")]
pub mod overlay_window;
#[cfg(target_os = "macos")]
pub mod screen_capture;
#[cfg(target_os = "macos")]
pub mod settings_window;
#[cfg(target_os = "macos")]
pub mod zoom_overlay;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(any(not(target_os = "macos"), feature = "desktop-backend"))]
pub mod desktop;

pub fn run_app() {
    #[cfg(target_os = "macos")]
    {
        macos::run_app();
    }
    #[cfg(not(target_os = "macos"))]
    {
        desktop::run_app();
    }
}
