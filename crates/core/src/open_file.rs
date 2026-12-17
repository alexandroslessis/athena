//! Opening a file the page links to (`file:` links: the Artifacts gallery's files, a reply's
//! file links). the browser build drops them ("this browser cannot open it",
//! `lib/browser-desktop-bridge.ts`); here the backend runs on the user's own machine, so
//! `patches/0013` sends them to `POST /api/athena/open-file`, which opens the file with its
//! default app, as the Electron app does (`shell.openExternal`).
//!
//! A link never runs a program: an executable or script (anything Windows would run rather than
//! open) is shown selected in Explorer instead, and a folder opens in Explorer.
//!
//! **Except when the user asks for it:** "Open in default app" of the Files tab's tree
//! ([`open_default`]) is Zed's command of that name and does what Windows associates with the
//! file, a program or script included (the user picked that file in a menu; a link in a reply is
//! not that). It asks the shell itself (`ShellExecuteExW`, verb `open`, as Zed's
//! `open_with_system`), not `explorer.exe`: a path is one argument there (explorer splits on
//! commas) and a failure is reported.

use std::path::{Path, PathBuf};

/// Extensions Windows runs instead of opening (`PATHEXT` and the other shell-executable types).
const RUNS: [&str; 34] = [
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "msi",
    "msp",
    "mst",
    "scr",
    "hta",
    "cpl",
    "lnk",
    "url",
    "reg",
    "jar",
    "pif",
    "appx",
    "msix",
    "appxbundle",
    "application",
    "gadget",
    "inf",
    "scf",
    "sys",
    "dll",
];

#[derive(Debug, PartialEq, Eq)]
pub enum Open {
    /// Open with its default app (or a folder in Explorer).
    Launch(PathBuf),
    /// Show it selected in Explorer: it would run if opened.
    Reveal(PathBuf),
}

/// What to do for a `file:` link (or a plain absolute path); an error for anything else or a
/// file that isn't there.
pub fn plan(link: &str) -> Result<Open, String> {
    let path = file_path(link).ok_or_else(|| format!("Not a local file: {link}"))?;
    if !path.exists() {
        return Err(format!("{} doesn't exist", path.display()));
    }
    let runs = path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| RUNS.contains(&e.to_ascii_lowercase().as_str()));
    Ok(if runs {
        Open::Reveal(path)
    } else {
        Open::Launch(path)
    })
}

/// What to do for a "reveal in Explorer" ask (`patches/0016`): show it selected in
/// its containing folder, a folder included; an error for anything else or a file
/// that isn't there.
pub fn reveal_plan(link: &str) -> Result<Open, String> {
    let path = file_path(link).ok_or_else(|| format!("Not a local file: {link}"))?;
    if !path.exists() {
        return Err(format!("{} doesn't exist", path.display()));
    }
    Ok(Open::Reveal(path))
}

/// `file:///C:/a%20b/c.md`, `file://C:/x`, `file:///c:\x` or `C:\x` → `C:\a b\c.md`. Only
/// absolute paths on this machine (no `file://server/share` hosts other than `localhost`).
fn file_path(link: &str) -> Option<PathBuf> {
    let link = link.trim();
    let rest = match link.get(..5) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file:") => &link[5..],
        _ => {
            let plain = PathBuf::from(link);
            return plain.is_absolute().then_some(plain);
        }
    };
    let rest = rest.trim_start_matches('/');
    let rest = rest.strip_prefix("localhost/").unwrap_or(rest);
    let decoded = crate::files::percent_decode(rest);
    let path = PathBuf::from(decoded.replace('/', "\\"));
    path.is_absolute().then_some(path)
}

/// Extensions the shell tries on a path that has none: opening `README` beside a `README.bat`
/// can run the `.bat`.
const APPENDED: [&str; 6] = ["pif", "com", "exe", "bat", "lnk", "cmd"];

/// The string the shell is given for `path` (absolute, already checked by the caller), so that it
/// opens what was picked and nothing beside it: a folder ends in `\` (else `tools` can run
/// `tools.bat`), and a file without an extension with such a neighbour is refused.
fn shell_target(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| format!("{} doesn't exist", path.display()))?;
    let target = native(path);
    if meta.is_dir() {
        return Ok(format!("{}\\", target.trim_end_matches('\\')));
    }
    if path.extension().is_none() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let beside = APPENDED
            .iter()
            .find(|ext| path.with_file_name(format!("{name}.{ext}")).exists());
        if let Some(ext) = beside {
            return Err(format!(
                "Windows could run {name}.{ext} instead of {name}, so it is not opened."
            ));
        }
    }
    Ok(target)
}

/// "Open in default app" on `path`, with [`system_open`] as `opener` (tests give their own, so
/// nothing is started). Blocks.
pub fn open_default(
    path: &Path,
    opener: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    opener(&shell_target(path)?)
}

/// The shell's `open` on `target`, on a thread of its own with COM initialised (the shell's
/// handlers need it) that ends once the launch is under way (`SEE_MASK_NOASYNC`). Blocks.
#[cfg(windows)]
pub fn system_open(target: &str) -> Result<(), String> {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWDEFAULT;
    use windows::core::{HSTRING, PCWSTR, w};

    let file = HSTRING::from(target);
    std::thread::spawn(move || {
        // SAFETY: the strings outlive the call, `info` is sized as declared, and COM is
        // uninitialised only when this thread initialised it.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOASYNC,
                lpVerb: w!("open"),
                lpFile: PCWSTR(file.as_ptr()),
                nShow: SW_SHOWDEFAULT.0,
                ..Default::default()
            };
            let opened = ShellExecuteExW(&mut info).map_err(|e| e.message());
            if com.is_ok() {
                CoUninitialize();
            }
            opened
        }
    })
    .join()
    .unwrap_or_else(|_| Err("Opening it failed.".to_string()))
}

#[cfg(not(windows))]
pub fn system_open(_target: &str) -> Result<(), String> {
    Err("Athena opens files in their default app on Windows only.".to_string())
}

/// explorer.exe reads `/` as its own switch delimiter: a forward-slash path with a
/// space (the page's tree paths are `C:/…`, `/api/fs/list`'s shape) makes it fall
/// back to the Documents folder instead. Hand it backslashes only.
fn native(path: &Path) -> String {
    path.display().to_string().replace('/', "\\")
}

/// Does it (Explorer runs the default app for a file, opens a folder, or selects with
/// `/select,`). Explorer's exit code doesn't say whether it worked, so only a failure to start
/// it is an error.
pub fn run(open: &Open) -> Result<(), String> {
    let mut command = std::process::Command::new("explorer.exe");
    match open {
        Open::Launch(path) => command.arg(native(path)),
        Open::Reveal(path) => command.arg(format!("/select,{}", native(path))),
    };
    command
        .spawn()
        .map(drop)
        .map_err(|e| format!("Couldn't start Explorer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn link_to(path: &Path) -> String {
        format!(
            "file:///{}",
            path.display()
                .to_string()
                .replace('\\', "/")
                .replace(' ', "%20")
        )
    }

    #[test]
    fn documents_open_and_programs_are_only_shown() {
        let dir = athena_testdir::tempdir().unwrap();
        let doc = dir.path().join("my report.md");
        let script = dir.path().join("setup.PS1");
        std::fs::write(&doc, "# hi").unwrap();
        std::fs::write(&script, "rm -r ~").unwrap();
        assert_eq!(plan(&link_to(&doc)), Ok(Open::Launch(doc.clone())));
        assert_eq!(plan(&link_to(&script)), Ok(Open::Reveal(script.clone())));
        assert_eq!(plan(&doc.display().to_string()), Ok(Open::Launch(doc)));
        assert_eq!(
            plan(&link_to(dir.path())),
            Ok(Open::Launch(dir.path().to_path_buf()))
        );
    }

    #[test]
    fn other_links_are_refused() {
        assert!(plan("https://example.com/a.md").is_err());
        assert!(plan("file://server/share/a.md").is_err());
        assert!(plan("relative/a.md").is_err());
        assert!(plan("file:///C:/definitely/not/here.md").is_err());
    }

    #[test]
    fn link_forms() {
        assert_eq!(
            file_path("file:///C:/a%20b/c.md"),
            Some(PathBuf::from(r"C:\a b\c.md"))
        );
        assert_eq!(file_path("FILE://C:/x"), Some(PathBuf::from(r"C:\x")));
        assert_eq!(
            file_path("file://localhost/C:/x"),
            Some(PathBuf::from(r"C:\x"))
        );
        assert_eq!(file_path(r"C:\x\y.txt"), Some(PathBuf::from(r"C:\x\y.txt")));
    }

    #[test]
    fn open_default_hands_the_shell_only_what_was_picked() {
        let dir = athena_testdir::tempdir().unwrap();
        let script = dir.path().join("my script.ps1");
        let bare = dir.path().join("README");
        let folder = dir.path().join("tools");
        std::fs::write(&script, "exit").unwrap();
        std::fs::write(&bare, "hi").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let asked = |path: &Path| {
            let mut got = None;
            open_default(path, |target| {
                got = Some(target.to_string());
                Ok(())
            })
            .map(|()| got.unwrap())
        };
        // A script is opened as Windows associates it, not only shown.
        assert_eq!(asked(&script), Ok(native(&script)));
        assert_eq!(asked(&bare), Ok(native(&bare)));
        assert_eq!(asked(&folder), Ok(format!("{}\\", native(&folder))));
        assert!(asked(&dir.path().join("missing.txt")).is_err());
        std::fs::write(dir.path().join("README.bat"), "exit").unwrap();
        assert!(asked(&bare).unwrap_err().contains("README.bat"));
        // The shell's refusal reaches the caller.
        let refused = open_default(&script, |_| Err("no app".to_string()));
        assert_eq!(refused, Err("no app".to_string()));
    }

    #[test]
    fn explorer_gets_backslashes() {
        assert_eq!(native(Path::new(r"C:\a b\c.md")), r"C:\a b\c.md");
        // The page's tree paths (`/api/fs/list`'s shape): forward slashes survive the
        // plan, and explorer falls back to Documents for one with a space.
        assert_eq!(native(Path::new("C:/a b/c.md")), r"C:\a b\c.md");
        assert_eq!(
            native(Path::new("C:/Users/x/report.md")),
            r"C:\Users\x\report.md"
        );
    }

    #[test]
    fn reveal_shows_what_is_there_and_refuses_the_rest() {
        let dir = athena_testdir::tempdir().unwrap();
        let doc = dir.path().join("my report.md");
        std::fs::write(&doc, "# hi").unwrap();
        assert_eq!(reveal_plan(&link_to(&doc)), Ok(Open::Reveal(doc)));
        assert!(reveal_plan("relative/a.md").is_err());
        assert!(reveal_plan("file:///C:/definitely/not/here.md").is_err());
    }
}
