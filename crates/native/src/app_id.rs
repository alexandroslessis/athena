//! Who the shell thinks we are (CP8.1): the AppUserModelID `hermes-native` sets for its own
//! process, which the installer put on the Start menu shortcut and named "Hermes" in the registry
//! (the Tauri bundle's NSIS script until Phase 9 CP9.1 retired it; an installer that replaces it
//! must register this same id). It groups the taskbar button with the shortcut and heads our
//! notifications "Hermes".
//!
//! Only an installed app is registered, and Windows drops a notification sent under an id it does
//! not know, so a build run from `target/` keeps sending them under Windows PowerShell's id
//! ([`crate::notify`]). Installed means: the installer's `uninstall.exe` lies beside the program
//! (no registry read). Nothing here writes anything to the system.
//!
//! t3code: none (Electron's `app.setAppUserModelId`). Hermes: none.

use std::path::Path;

/// Our AppUserModelID.
pub const APP_USER_MODEL_ID: &str = "com.hermes-rs.native";

/// Whether the program in `folder` was put there by the installer.
pub fn is_installed_in(folder: &Path) -> bool {
    folder.join("uninstall.exe").is_file()
}

/// Whether this program was put where it is by the installer.
pub fn is_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(is_installed_in))
        .unwrap_or(false)
}

/// Sets the id on this process (before its window exists, so the taskbar button gets it).
#[cfg(windows)]
pub fn set_for_this_process() {
    let id = windows::core::HSTRING::from(APP_USER_MODEL_ID);
    // SAFETY: a valid, NUL-terminated string that lives for the call.
    let set = unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) };
    if let Err(error) = set {
        tracing::warn!("could not set the application id: {error}");
    }
}

#[cfg(not(windows))]
pub fn set_for_this_process() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_means_the_uninstaller_is_beside_the_program() {
        let dir = hermes_testdir::tempdir().unwrap();
        assert!(!is_installed_in(dir.path()));
        std::fs::write(dir.path().join("uninstall.exe"), b"").unwrap();
        assert!(is_installed_in(dir.path()));
        assert!(!is_installed(), "a test binary is not installed");
    }
}
