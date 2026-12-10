//! Who the shell thinks we are (CP8.1): the AppUserModelID `athena` sets for its own process,
//! which the installer (`installer/athena.nsi`, CP9.5) puts on the Start menu and desktop shortcuts
//! and names "Athena" in the registry (`HKCU\Software\Classes\AppUserModelId\<id>`). It groups the
//! taskbar button with the shortcut and heads our notifications "Athena".
//!
//! The id is `Athena.LocalAgent` (CP9.5; `com.athena.app` until then, never registered by an
//! installer). Microsoft's form for these ids is `Company.Product`, without spaces; a reverse-DNS
//! id would claim a domain we do not own, and a short generic one ("Athena.App") is likely to be
//! taken by some other "Athena" on the same machine, which would merge the two apps' taskbar
//! buttons and notifications. Changing it after a release orphans the registered name, so it is
//! fixed from v0.5 on.
//!
//! Only an installed app is registered, and Windows drops a notification sent under an id it does
//! not know, so a build run from `target/` keeps sending them under Windows PowerShell's id
//! ([`crate::notify`]). Installed means: the installer's `uninstall.exe` lies beside the program
//! (no registry read). Nothing here writes anything to the system.
//!
//! t3code: none (Electron's `app.setAppUserModelId`).

use std::path::Path;

/// Our AppUserModelID (the installer registers the same: see the tests).
pub const APP_USER_MODEL_ID: &str = "Athena.LocalAgent";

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

    /// The installer script (CP9.5), read as text.
    const INSTALLER: &str = include_str!("../../../installer/athena.nsi");

    /// The value of `!define <name> "<value>"` in the installer script.
    fn define(name: &str) -> String {
        let prefix = format!("!define {name} ");
        let line = INSTALLER
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("the installer has no `!define {name}`"));
        line[prefix.len()..].trim().trim_matches('"').to_string()
    }

    #[test]
    fn installed_means_the_uninstaller_is_beside_the_program() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(!is_installed_in(dir.path()));
        std::fs::write(dir.path().join("uninstall.exe"), b"").unwrap();
        assert!(is_installed_in(dir.path()));
        assert!(!is_installed(), "a test binary is not installed");
    }

    #[test]
    fn the_installer_registers_this_id_and_installs_what_exists() {
        // The same id on the shortcuts and in the registry as the process sets for itself.
        assert_eq!(define("APPID"), APP_USER_MODEL_ID);
        assert!(INSTALLER.contains(r"Software\Classes\AppUserModelId\${APPID}"));
        assert_eq!(define("PRODUCTNAME"), "Athena", "notifications are headed with this name");
        // `is_installed` looks for the uninstaller beside the program.
        assert!(INSTALLER.contains(r#"WriteUninstaller "$INSTDIR\uninstall.exe""#));
        // The two programs are the binaries these crates build.
        assert_eq!(define("MAINEXE"), "athena.exe");
        assert_eq!(define("ACPEXE"), "athena-acp.exe");
        let manifests = [include_str!("../Cargo.toml"), include_str!("../../acp/Cargo.toml")]
            .map(|manifest| manifest.replace("\r\n", "\n"));
        for exe in ["athena", "athena-acp"] {
            assert!(
                manifests.iter().any(|m| m.contains(&format!("[[bin]]\nname = \"{exe}\""))),
                "no binary {exe} in the crates the installer ships"
            );
        }
        // Every file the script takes from the repository (`"${ROOT}\..."`) exists.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut named = 0;
        for line in INSTALLER.lines().map(str::trim) {
            if !line.starts_with("File ") {
                continue;
            }
            let Some(start) = line.find(r#""${ROOT}\"#) else { continue };
            let rest = &line[start + r#""${ROOT}\"#.len()..];
            let path = &rest[..rest.find('"').expect("a closing quote")];
            // A wildcard names a folder's files: the folder must exist.
            let path = path.split(r"\*").next().unwrap();
            assert!(root.join(path.replace('\\', "/")).exists(), "the installer names a missing {path}");
            named += 1;
        }
        assert!(named >= 4, "the icon, the licence, the notices and the licence texts: found {named}");
    }
}
