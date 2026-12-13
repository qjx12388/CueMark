use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{
    CGPreflightListenEventAccess, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
};
use objc2_foundation::{NSString, NSURL};
use objc2_service_management::{
    SMAppService, SMAppServiceStatus, kSMErrorAlreadyRegistered, kSMErrorJobNotFound,
};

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
        for pane in [
            PrivacyPane::ScreenCapture,
            PrivacyPane::InputMonitoring,
            PrivacyPane::Accessibility,
        ] {
            let s = NSString::from_str(pane.settings_url());
            assert!(NSURL::URLWithString(&s).is_some());
        }
    }

    #[test]
    fn permission_preflights_do_not_crash() {
        let _ = has_screen_recording_permission();
        let _ = has_input_monitoring_permission();
        let _ = has_accessibility_permission();
        let _ = launch_at_login_enabled();
    }
}
