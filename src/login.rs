//! Start at Login: the app opens when the player logs in. On a Mac it's the app bundle as a login item
//! (ServiceManagement's SMAppService, macOS 13 on: System Settings, General, Login Items lists it); on Windows,
//! the program's path in the user's Run key.

pub use platform::{enabled, set};

#[cfg(target_os = "macos")]
mod platform {
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    /// Whether the app opens at login. (A bare program, not in its bundle, isn't a login item: NotFound.)
    pub fn enabled() -> bool {
        unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
    }

    /// Makes the app open at login, or not.
    pub fn set(on: bool) -> Result<(), String> {
        let service = unsafe { SMAppService::mainAppService() };
        let done = unsafe { if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
        done.map_err(|e| format!("{e:?}"))?;
        // Turned off in System Settings before, it's registered but waits for the player there.
        if on && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
            unsafe { SMAppService::openSystemSettingsLoginItems() };
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Output};

    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "N64 Presence";

    /// reg.exe, without the console window a tray app's child would otherwise open.
    fn reg(args: &[&str]) -> Result<Output, String> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("reg: {e}"))
    }

    pub fn enabled() -> bool {
        reg(&["query", RUN, "/v", NAME]).is_ok_and(|output| output.status.success())
    }

    pub fn set(on: bool) -> Result<(), String> {
        let output = if on {
            let program = std::env::current_exe().map_err(|e| e.to_string())?;
            reg(&["add", RUN, "/v", NAME, "/t", "REG_SZ", "/d", &format!("\"{}\"", program.display()), "/f"])?
        } else {
            reg(&["delete", RUN, "/v", NAME, "/f"])?
        };
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
    }

    /// On Windows (GitHub's runners do it: `cargo test -- --ignored login`), the Run key takes the app and lets
    /// it go again.
    #[test]
    #[ignore]
    fn login_run_key_takes_the_app_and_lets_it_go() {
        set(true).unwrap();
        assert!(enabled());
        let value = reg(&["query", RUN, "/v", NAME]).unwrap();
        let program = std::env::current_exe().unwrap();
        assert!(String::from_utf8_lossy(&value.stdout).contains(&format!("\"{}\"", program.display())), "{value:?}");
        set(false).unwrap();
        assert!(!enabled());
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    pub fn enabled() -> bool {
        false
    }

    pub fn set(_on: bool) -> Result<(), String> {
        Err("Start at Login isn't done on this system yet".into())
    }
}
