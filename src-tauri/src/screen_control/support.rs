//! Whether the assistant can control this device's screen (P026 SCN-05).

/// The server's own names for it.
const READY: &str = "ready";
#[cfg(target_os = "macos")]
const PERMISSION_REQUIRED: &str = "permission_required";
#[cfg(target_os = "linux")]
const UNSUPPORTED: &str = "unsupported";

/// X11 lets an app see and use the screen. Wayland does so through a portal the app
/// doesn't use yet, and its XWayland display would show only a part of the screen.
#[cfg(target_os = "linux")]
fn support_of(session: Option<&str>, has_wayland: bool, has_x11: bool) -> &'static str {
    if has_wayland || session == Some("wayland") || !has_x11 {
        UNSUPPORTED
    } else {
        READY
    }
}

#[cfg(target_os = "macos")]
mod permissions {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    pub fn can_use_input() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub fn can_see_screen() -> bool {
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    /// Puts the app in the system's list, where the user can allow it.
    pub fn ask_to_see_screen() {
        unsafe { CGRequestScreenCaptureAccess() };
    }
}

#[tauri::command]
pub fn screen_control_support() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        let is_set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        support_of(
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            is_set("WAYLAND_DISPLAY"),
            is_set("DISPLAY"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        if permissions::can_see_screen() && permissions::can_use_input() {
            READY
        } else {
            PERMISSION_REQUIRED
        }
    }
    #[cfg(target_os = "windows")]
    READY
}

/// Opens the system's page of the first permission that is missing. Only macOS has one.
#[tauri::command]
pub fn open_screen_control_permissions() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let page = if permissions::can_see_screen() {
            "Privacy_Accessibility"
        } else {
            permissions::ask_to_see_screen();
            "Privacy_ScreenCapture"
        };
        std::process::Command::new("open")
            .arg(format!(
                "x-apple.systempreferences:com.apple.preference.security?{page}"
            ))
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn only_a_session_of_x11_is_supported() {
        assert_eq!(support_of(Some("x11"), false, true), READY);
        assert_eq!(support_of(None, false, true), READY);
        assert_eq!(support_of(Some("wayland"), false, true), UNSUPPORTED);
        assert_eq!(support_of(Some("x11"), true, true), UNSUPPORTED);
        assert_eq!(support_of(Some("tty"), false, false), UNSUPPORTED);
    }
}
