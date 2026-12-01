//! Who the shell thinks we are (CP8.1): the AppUserModelID `hermes-native` sets for its own
//! process, which the installer also puts on the Start menu shortcut and names "Hermes" in the
//! registry (`crates/desktop/nsis/installer.nsi`: `NATIVE_AUMID`; a test below keeps the two the
//! same). It groups the taskbar button with the shortcut and heads our notifications "Hermes".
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

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn installed_means_the_uninstaller_is_beside_the_program() {
        let dir = hermes_testdir::tempdir().unwrap();
        assert!(!is_installed_in(dir.path()));
        std::fs::write(dir.path().join("uninstall.exe"), b"").unwrap();
        assert!(is_installed_in(dir.path()));
        assert!(!is_installed(), "a test binary is not installed");
    }

    #[test]
    fn the_installer_registers_the_same_id_and_ships_what_it_names() {
        let installer =
            std::fs::read_to_string(repo().join("crates/desktop/nsis/installer.nsi")).unwrap();
        assert!(installer.contains(&format!("!define NATIVE_AUMID \"{APP_USER_MODEL_ID}\"")));
        assert!(installer.contains("!define NATIVE_EXE \"hermes-native.exe\""));
        // The bundle's overlay: every file it names exists (the program itself is staged there by
        // `scripts/build-installer.ps1`).
        let conf = repo().join("crates/desktop/tauri.native.conf.json");
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(conf).unwrap()).unwrap();
        let resources = conf["bundle"]["resources"].as_object().unwrap();
        assert_eq!(
            resources["../../target/native-bundle/hermes-native.exe"],
            "hermes-native.exe"
        );
        for source in resources.keys().filter(|k| !k.contains("native-bundle")) {
            let file = repo().join("crates/desktop").join(source);
            assert!(file.is_file(), "{source} is missing");
        }
    }
}
