#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyPane {
    ScreenCapture,
    InputMonitoring,
    Accessibility,
}

impl PrivacyPane {
    pub fn settings_url(self) -> &'static str {
        match self {
            Self::ScreenCapture => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            Self::InputMonitoring => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
            }
            Self::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::PrivacyPane;
    use objc2_app_kit::NSWorkspace;
    use objc2_core_graphics::{
        CGPreflightListenEventAccess, CGPreflightScreenCaptureAccess,
        CGRequestScreenCaptureAccess,
    };
    use objc2_foundation::{NSString, NSURL};
    use objc2_service_management::{
        SMAppService, SMAppServiceStatus, kSMErrorAlreadyRegistered, kSMErrorJobNotFound,
    };

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }

    pub fn has_screen_recording_permission() -> bool {
        CGPreflightScreenCaptureAccess()
    }

    pub fn request_screen_recording_permission() -> bool {
        CGRequestScreenCaptureAccess()
    }

    pub fn has_input_monitoring_permission() -> bool {
        CGPreflightListenEventAccess()
    }

    pub fn has_accessibility_permission() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub fn open_privacy_settings(pane: PrivacyPane) {
        let ns_url_str = NSString::from_str(pane.settings_url());
        if let Some(url) = NSURL::URLWithString(&ns_url_str) {
            let workspace = NSWorkspace::sharedWorkspace();
            let _ = workspace.openURL(&url);
        }
    }

    pub fn launch_at_login_enabled() -> bool {
        let service = unsafe { SMAppService::mainAppService() };
        unsafe { service.status() == SMAppServiceStatus::Enabled }
    }

    pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
        let service = unsafe { SMAppService::mainAppService() };
        let status = unsafe { service.status() };

        if enabled {
            if status == SMAppServiceStatus::Enabled {
                return Ok(());
            }
            match unsafe { service.registerAndReturnError() } {
                Ok(()) => Ok(()),
                Err(err) if err.code() == kSMErrorAlreadyRegistered as isize => Ok(()),
                Err(err) => Err(err.localizedDescription().to_string()),
            }
        } else {
            if status == SMAppServiceStatus::NotRegistered {
                return Ok(());
            }
            match unsafe { service.unregisterAndReturnError() } {
                Ok(()) => Ok(()),
                Err(err) if err.code() == kSMErrorJobNotFound as isize => Ok(()),
                Err(err) => Err(err.localizedDescription().to_string()),
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::PrivacyPane;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "CueMark";

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn has_screen_recording_permission() -> bool {
        true
    }

    pub fn request_screen_recording_permission() -> bool {
        true
    }

    pub fn has_input_monitoring_permission() -> bool {
        true
    }

    pub fn has_accessibility_permission() -> bool {
        true
    }

    pub fn open_privacy_settings(_pane: PrivacyPane) {}

    pub fn launch_at_login_enabled() -> bool {
        let subkey = to_wide(RUN_SUBKEY);
        let value = to_wide(VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != ERROR_SUCCESS {
            return false;
        }
        let mut data_len = 0u32;
        let query_rc = unsafe {
            RegQueryValueExW(
                hkey,
                value.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut data_len,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        query_rc == ERROR_SUCCESS && data_len > 0
    }

    pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
        let subkey = to_wide(RUN_SUBKEY);
        let value = to_wide(VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("failed to locate executable path: {e}"))?;
            let cmd = format!("\"{}\"", exe.display());
            let wide_cmd = to_wide(&cmd);
            let rc = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    std::ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    std::ptr::null(),
                    &mut hkey,
                    std::ptr::null_mut(),
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(format!("RegCreateKeyExW failed with error {rc}"));
            }
            let bytes_len = (wide_cmd.len() * std::mem::size_of::<u16>()) as u32;
            let set_rc = unsafe {
                RegSetValueExW(
                    hkey,
                    value.as_ptr(),
                    0,
                    REG_SZ,
                    wide_cmd.as_ptr().cast::<u8>(),
                    bytes_len,
                )
            };
            unsafe {
                RegCloseKey(hkey);
            }
            if set_rc != ERROR_SUCCESS {
                return Err(format!("RegSetValueExW failed with error {set_rc}"));
            }
            Ok(())
        } else {
            let rc = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    KEY_SET_VALUE,
                    &mut hkey,
                )
            };
            if rc == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if rc != ERROR_SUCCESS {
                return Err(format!("RegOpenKeyExW failed with error {rc}"));
            }
            let del_rc = unsafe { RegDeleteValueW(hkey, value.as_ptr()) };
            unsafe {
                RegCloseKey(hkey);
            }
            if del_rc == ERROR_SUCCESS || del_rc == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed with error {del_rc}"))
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::PrivacyPane;
    use std::fs;
    use std::path::{Path, PathBuf};

    pub(crate) fn autostart_file_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|s| !s.is_empty())
                    .map(|h| PathBuf::from(h).join(".config"))
            })?;
        Some(base.join("autostart").join("cuemark.desktop"))
    }

    pub(crate) fn desktop_entry_contents(exe: &Path) -> String {
        let escaped = exe.display().to_string().replace('"', "\\\"");
        format!(
            "[Desktop Entry]\nType=Application\nName=CueMark\nComment=Screen annotation, whiteboard, cursor highlight, spotlight, and zoom\nExec=\"{escaped}\"\nIcon=cuemark\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        )
    }

    pub fn has_screen_recording_permission() -> bool {
        true
    }

    pub fn request_screen_recording_permission() -> bool {
        true
    }

    pub fn has_input_monitoring_permission() -> bool {
        true
    }

    pub fn has_accessibility_permission() -> bool {
        true
    }

    pub fn open_privacy_settings(_pane: PrivacyPane) {}

    pub fn launch_at_login_enabled() -> bool {
        autostart_file_path().is_some_and(|p| p.exists())
    }

    pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
        let path = autostart_file_path()
            .ok_or_else(|| "cannot resolve XDG autostart directory".to_string())?;
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create autostart dir: {e}"))?;
            }
            let exe = std::env::current_exe()
                .map_err(|e| format!("failed to locate executable path: {e}"))?;
            fs::write(&path, desktop_entry_contents(&exe))
                .map_err(|e| format!("failed to write autostart entry: {e}"))?;
            Ok(())
        } else if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("failed to remove autostart entry: {e}"))
        } else {
            Ok(())
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod imp {
    use super::PrivacyPane;

    pub fn has_screen_recording_permission() -> bool {
        true
    }

    pub fn request_screen_recording_permission() -> bool {
        true
    }

    pub fn has_input_monitoring_permission() -> bool {
        true
    }

    pub fn has_accessibility_permission() -> bool {
        true
    }

    pub fn open_privacy_settings(_pane: PrivacyPane) {}

    pub fn launch_at_login_enabled() -> bool {
        false
    }

    pub fn set_launch_at_login(_enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{
    has_accessibility_permission, has_input_monitoring_permission, has_screen_recording_permission,
    launch_at_login_enabled, open_privacy_settings, request_screen_recording_permission,
    set_launch_at_login,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_pane_urls_are_valid() {
        assert_eq!(
            PrivacyPane::ScreenCapture.settings_url(),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        );
        assert_eq!(
            PrivacyPane::InputMonitoring.settings_url(),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        );
        assert_eq!(
            PrivacyPane::Accessibility.settings_url(),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        );
        #[cfg(target_os = "macos")]
        for pane in [
            PrivacyPane::ScreenCapture,
            PrivacyPane::InputMonitoring,
            PrivacyPane::Accessibility,
        ] {
            let s = objc2_foundation::NSString::from_str(pane.settings_url());
            assert!(objc2_foundation::NSURL::URLWithString(&s).is_some());
        }
    }

    #[test]
    fn permission_preflights_do_not_crash() {
        let _ = has_screen_recording_permission();
        let _ = has_input_monitoring_permission();
        let _ = has_accessibility_permission();
        let _ = launch_at_login_enabled();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_autostart_desktop_entry_formats_cleanly() {
        use std::path::Path;
        let path = imp::autostart_file_path();
        if let Some(p) = path {
            assert!(p.ends_with("autostart/cuemark.desktop"));
        }
        let body = imp::desktop_entry_contents(Path::new("/usr/bin/cuemark"));
        assert!(body.contains("[Desktop Entry]"));
        assert!(body.contains("Exec=\"/usr/bin/cuemark\""));
        assert!(body.contains("X-GNOME-Autostart-enabled=true"));
    }
}
