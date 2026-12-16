//! The editors installed on this machine: what the native app's "Open in" button and its menu
//! list, and what Settings ▸ General offers as the default editor.
//!
//! **How it looks.** Every probe is a file check or one registry read, never a program started:
//! for each editor this app knows ([`KNOWN`]) its usual install folders (`%LOCALAPPDATA%\Programs`,
//! `%ProgramFiles%`, `%ProgramFiles(x86)%`), its command-line shim on the `PATH` (`code.cmd`,
//! `cursor.cmd`, `zed.exe`, `subl.exe`...), and the registry's App Paths (`HKCU`, then `HKLM`), in
//! that order. JetBrains IDEs are also found through the Toolbox's scripts folder and the
//! versioned folders under `%ProgramFiles%\JetBrains`; Visual Studio through the
//! `Microsoft Visual Studio\<version>\<edition>` folders (no `vswhere`: that is a program). A
//! whole look takes a few milliseconds of file checks, so it runs on a background thread and its
//! answer is kept for the session ([`installed`]); [`refresh`] looks again (the app asks when the
//! "Open in" menu opens and when Settings opens, so an editor installed meanwhile shows up).
//!
//! **What is started.** An editor's own program where it can be found (`Code.exe`, not the
//! `code.cmd` shim, so no batch file and its quoting rules stand between the path and the
//! editor). A VS Code-family shim found without its own program beside it is not counted (other
//! editors ship a `code.cmd` of their own); a shim with no known program (a JetBrains Toolbox
//! script) is started itself; never through a shell. The arguments open a folder as a project, or a
//! file at a line where the editor can ([`EditorApp::args`]): Zed and Sublime Text take
//! `file:line`, the VS Code family `-g file:line`, JetBrains `--line N file`, Notepad++
//! `-nN file`; Visual Studio opens a file with `/Edit` and has no line on its command line.
//!
//! A relative `PATH` entry is skipped (it would resolve against whatever folder the app runs in,
//! a repository's own `code.cmd` included).
//!
//! t3code: `packages/shared/src/editors.ts` (the list of editors and their launch arguments);
//! `apps/server` probes the `PATH` only, this app also looks where installers put editors, since
//! a program started from the Start menu may not have the user's own `PATH`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// How an editor takes what to open on its command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// `path` or `file:line` (Zed, Sublime Text).
    Colon,
    /// `path`, or `-g file:line` (VS Code and the editors built on it).
    VsCode,
    /// `path`, or `--line N file` (IntelliJ IDEA, PyCharm and the other JetBrains IDEs).
    JetBrains,
    /// `-openFoldersAsWorkspace folder`, or `-nN file` (Notepad++).
    NotepadPlusPlus,
    /// `folder`, or `/Edit file` (Visual Studio; no line).
    VisualStudio,
}

/// An editor found on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorApp {
    /// Stable across runs and versions (`zed`, `vscode`, `cursor`, `idea`...): what a saved
    /// default names.
    pub id: String,
    /// What the button says: "Open in <name>".
    pub name: String,
    /// What is started.
    pub program: PathBuf,
    pub launch: Launch,
}

impl EditorApp {
    /// The arguments that open `target` (a folder, or a file at `line`).
    pub fn args(&self, target: &Path, line: Option<u32>) -> Vec<String> {
        let path = target.display().to_string();
        let folder = target.is_dir();
        match (self.launch, line) {
            (_, _) if folder => match self.launch {
                Launch::NotepadPlusPlus => vec!["-openFoldersAsWorkspace".into(), path],
                _ => vec![path],
            },
            (Launch::Colon, Some(line)) => vec![format!("{path}:{line}")],
            (Launch::VsCode, Some(line)) => vec!["-g".into(), format!("{path}:{line}")],
            (Launch::JetBrains, Some(line)) => vec!["--line".into(), line.to_string(), path],
            (Launch::NotepadPlusPlus, Some(line)) => vec![format!("-n{line}"), path],
            (Launch::VisualStudio, _) => vec!["/Edit".into(), path],
            (_, None) => vec![path],
        }
    }
}

/// Where an install folder is.
#[derive(Clone, Copy, Debug)]
enum Base {
    /// `%LOCALAPPDATA%\Programs` (per-user installers: Zed, VS Code's user setup, Cursor...).
    LocalPrograms,
    /// `%ProgramFiles%`.
    ProgramFiles,
    /// `%ProgramFiles(x86)%`.
    ProgramFilesX86,
}

impl Base {
    const ALL: [Base; 3] = [
        Base::LocalPrograms,
        Base::ProgramFiles,
        Base::ProgramFilesX86,
    ];
}

/// An editor this app knows how to find and start.
pub struct Known {
    pub id: &'static str,
    pub name: &'static str,
    launch: Launch,
    /// Its program, relative to an install folder (`Microsoft VS Code\Code.exe`), most wanted
    /// first; looked for under every [`Base`].
    installs: &'static [&'static str],
    /// Its shims and programs on the `PATH`, and the names App Paths knows it by.
    path_names: &'static [&'static str],
    /// The main program next to a shim found on the `PATH` (`..\Code.exe` beside `bin\code.cmd`),
    /// started instead of the shim.
    beside_shim: Option<&'static str>,
}

const fn known(
    id: &'static str,
    name: &'static str,
    launch: Launch,
    installs: &'static [&'static str],
    path_names: &'static [&'static str],
    beside_shim: Option<&'static str>,
) -> Known {
    Known {
        id,
        name,
        launch,
        installs,
        path_names,
        beside_shim,
    }
}

/// The editors this app looks for, in the order "Automatic" picks them (Zed, then VS Code, as
/// before; then the other VS Code builds, Sublime Text, Notepad++).
pub const KNOWN: &[Known] = &[
    known(
        "zed",
        "Zed",
        Launch::Colon,
        &[r"Zed\bin\zed.exe"],
        &["zed.exe"],
        None,
    ),
    known(
        "vscode",
        "VS Code",
        Launch::VsCode,
        &[r"Microsoft VS Code\Code.exe"],
        &["code.cmd", "Code.exe"],
        Some(r"..\Code.exe"),
    ),
    known(
        "cursor",
        "Cursor",
        Launch::VsCode,
        &[r"cursor\Cursor.exe", r"Cursor\Cursor.exe"],
        &["cursor.cmd", "Cursor.exe"],
        Some(r"..\..\..\Cursor.exe"),
    ),
    known(
        "windsurf",
        "Windsurf",
        Launch::VsCode,
        &[r"Windsurf\Windsurf.exe"],
        &["windsurf.cmd", "Windsurf.exe"],
        Some(r"..\Windsurf.exe"),
    ),
    known(
        "vscode-insiders",
        "VS Code Insiders",
        Launch::VsCode,
        &[r"Microsoft VS Code Insiders\Code - Insiders.exe"],
        &["code-insiders.cmd", "Code - Insiders.exe"],
        Some(r"..\Code - Insiders.exe"),
    ),
    known(
        "vscodium",
        "VSCodium",
        Launch::VsCode,
        &[r"VSCodium\VSCodium.exe"],
        &["codium.cmd", "VSCodium.exe"],
        Some(r"..\VSCodium.exe"),
    ),
    known(
        "sublime",
        "Sublime Text",
        Launch::Colon,
        &[r"Sublime Text\subl.exe", r"Sublime Text 3\subl.exe"],
        &["subl.exe", "sublime_text.exe"],
        None,
    ),
    known(
        "notepad++",
        "Notepad++",
        Launch::NotepadPlusPlus,
        &[r"Notepad++\notepad++.exe"],
        &["notepad++.exe"],
        None,
    ),
];

/// A JetBrains IDE: its id and name, its program (`idea64.exe`), the Toolbox's script for it
/// (`idea.cmd`) and the names its install folders start with (`IntelliJ IDEA 2025.2`,
/// `IntelliJ IDEA Ultimate`).
struct JetBrains {
    id: &'static str,
    name: &'static str,
    exe: &'static str,
    script: &'static str,
    folders: &'static [&'static str],
}

const JETBRAINS: &[JetBrains] = &[
    JetBrains {
        id: "idea",
        name: "IntelliJ IDEA",
        exe: "idea64.exe",
        script: "idea.cmd",
        folders: &["IntelliJ IDEA"],
    },
    JetBrains {
        id: "pycharm",
        name: "PyCharm",
        exe: "pycharm64.exe",
        script: "pycharm.cmd",
        folders: &["PyCharm"],
    },
    JetBrains {
        id: "webstorm",
        name: "WebStorm",
        exe: "webstorm64.exe",
        script: "webstorm.cmd",
        folders: &["WebStorm"],
    },
    JetBrains {
        id: "rustrover",
        name: "RustRover",
        exe: "rustrover64.exe",
        script: "rustrover.cmd",
        folders: &["RustRover"],
    },
    JetBrains {
        id: "clion",
        name: "CLion",
        exe: "clion64.exe",
        script: "clion.cmd",
        folders: &["CLion"],
    },
    JetBrains {
        id: "goland",
        name: "GoLand",
        exe: "goland64.exe",
        script: "goland.cmd",
        folders: &["GoLand"],
    },
    JetBrains {
        id: "rider",
        name: "Rider",
        exe: "rider64.exe",
        script: "rider.cmd",
        folders: &["JetBrains Rider", "Rider"],
    },
    JetBrains {
        id: "phpstorm",
        name: "PhpStorm",
        exe: "phpstorm64.exe",
        script: "phpstorm.cmd",
        folders: &["PhpStorm"],
    },
];

/// Visual Studio's id.
const VISUAL_STUDIO: (&str, &str) = ("visualstudio", "Visual Studio");

/// The name of an editor this app knows, found or not (a saved default that is not installed
/// right now is still named in Settings).
pub fn name_of(id: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .map(|k| (k.id, k.name))
        .chain(JETBRAINS.iter().map(|j| (j.id, j.name)))
        .chain(std::iter::once(VISUAL_STUDIO))
        .find(|(known, _)| *known == id)
        .map(|(_, name)| name)
}

/// The ids of every editor this app knows how to find, found or not.
pub fn ids() -> impl Iterator<Item = &'static str> {
    KNOWN
        .iter()
        .map(|k| k.id)
        .chain(JETBRAINS.iter().map(|j| j.id))
        .chain(std::iter::once(VISUAL_STUDIO.0))
}

/// Deletes the folder where 0.5.5 cached the editors' own icons (`editor-icons/` in the data
/// folder; CP11.2 bundles t3code's logos instead). Only that folder, only the files the cache
/// wrote (`.png`, `.none`, `.part`), never through a link: a link in its place is left alone, and
/// so is anything else found in it (the folder then stays). Blocking: files.
pub(crate) fn remove_icon_cache(data_dir: &Path) {
    let folder = data_dir.join("editor-icons");
    // `symlink_metadata` does not follow: a symlink or junction is not a directory here.
    if !std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = path
            .extension()
            .is_some_and(|e| ["png", "none", "part"].iter().any(|x| e.eq_ignore_ascii_case(x)));
        if ours && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(&path);
        }
    }
    // Fails, and keeps the folder, when something else is in it.
    let _ = std::fs::remove_dir(&folder);
}

/// What a look at the machine reads: environment variables (`LOCALAPPDATA`, `ProgramFiles`,
/// `ProgramFiles(x86)`, `PATH`) and the registry's App Paths. The disk is read as it is; tests
/// point the variables into a temporary folder and give no registry.
pub struct Probe<'a> {
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    /// The program App Paths names for `name` (`notepad++.exe`), if any.
    pub app_path: &'a dyn Fn(&str) -> Option<PathBuf>,
}

impl Probe<'_> {
    /// An absolute folder from a variable; a relative or empty value is not trusted.
    fn dir(&self, key: &str) -> Option<PathBuf> {
        (self.env)(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }

    fn base(&self, base: Base) -> Option<PathBuf> {
        match base {
            Base::LocalPrograms => self.dir("LOCALAPPDATA").map(|d| d.join("Programs")),
            Base::ProgramFiles => self.dir("ProgramFiles"),
            Base::ProgramFilesX86 => self.dir("ProgramFiles(x86)"),
        }
    }

    /// `name` in the first absolute `PATH` folder that has it.
    fn on_path(&self, name: &str) -> Option<PathBuf> {
        let path = (self.env)("PATH")?;
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    }
}

/// The editors found through `probe`, in [`KNOWN`]'s order, then the JetBrains IDEs, then Visual
/// Studio. Reads the disk: call it off the interface thread.
pub fn detect(probe: &Probe) -> Vec<EditorApp> {
    let mut found: Vec<EditorApp> = KNOWN.iter().filter_map(|k| find_known(k, probe)).collect();
    found.extend(JETBRAINS.iter().filter_map(|j| find_jetbrains(j, probe)));
    found.extend(find_visual_studio(probe));
    found
}

fn find_known(known: &Known, probe: &Probe) -> Option<EditorApp> {
    let app = |program: PathBuf| EditorApp {
        id: known.id.to_string(),
        name: known.name.to_string(),
        program,
        launch: known.launch,
    };
    for base in Base::ALL {
        if let Some(dir) = probe.base(base) {
            if let Some(program) = known
                .installs
                .iter()
                .map(|rel| dir.join(rel))
                .find(|p| p.is_file())
            {
                return Some(app(program));
            }
        }
    }
    for name in known.path_names {
        if let Some(found) = probe.on_path(name) {
            // A shim counts only with its own editor beside it: other editors ship a `code.cmd`
            // of their own (Cursor's `resources\app\bin`), which would list a "VS Code" that
            // opens something else.
            match known.beside_shim.filter(|_| is_shim(&found)) {
                Some(rel) => {
                    let main = found
                        .parent()
                        .map(|bin| normalise(&bin.join(rel)))
                        .filter(|p| p.is_file());
                    if let Some(main) = main {
                        return Some(app(main));
                    }
                }
                None => return Some(app(found)),
            }
        }
    }
    known
        .path_names
        .iter()
        .find_map(|name| (probe.app_path)(name).filter(|p| p.is_absolute() && p.is_file()))
        .map(app)
}

fn find_jetbrains(ide: &JetBrains, probe: &Probe) -> Option<EditorApp> {
    let app = |program: PathBuf| EditorApp {
        id: ide.id.to_string(),
        name: ide.name.to_string(),
        program,
        launch: Launch::JetBrains,
    };
    // An install folder: `<base>\<name...>\bin\<exe>` (Toolbox 2 puts them in
    // `%LOCALAPPDATA%\Programs`, the standalone installer in `%ProgramFiles%\JetBrains`); the
    // newest version when there are several.
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(local) = probe.base(Base::LocalPrograms) {
        roots.push(local);
    }
    for base in [Base::ProgramFiles, Base::ProgramFilesX86] {
        if let Some(dir) = probe.base(base) {
            roots.push(dir.join("JetBrains"));
        }
    }
    let mut best: Option<(String, PathBuf)> = None;
    for root in &roots {
        for (name, dir) in subfolders(root) {
            if !ide.folders.iter().any(|prefix| name.starts_with(prefix)) {
                continue;
            }
            let program = dir.join("bin").join(ide.exe);
            if program.is_file()
                && best
                    .as_ref()
                    .is_none_or(|(b, _)| version_key(&name) > version_key(b))
            {
                best = Some((name, program));
            }
        }
    }
    if let Some((_, program)) = best {
        return Some(app(program));
    }
    // The Toolbox's shell scripts (`%LOCALAPPDATA%\JetBrains\Toolbox\scripts\idea.cmd`), then the
    // `PATH`.
    let script = probe
        .dir("LOCALAPPDATA")
        .map(|d| d.join(r"JetBrains\Toolbox\scripts").join(ide.script))
        .filter(|p| p.is_file());
    script
        .or_else(|| probe.on_path(ide.script))
        .or_else(|| probe.on_path(ide.exe))
        .map(app)
}

fn find_visual_studio(probe: &Probe) -> Option<EditorApp> {
    // `Microsoft Visual Studio\<2022 or 18>\<Enterprise, Professional, Community...>\Common7\IDE`.
    let mut best: Option<(u32, PathBuf)> = None;
    for base in [Base::ProgramFiles, Base::ProgramFilesX86] {
        let Some(dir) = probe.base(base) else {
            continue;
        };
        for (version, version_dir) in subfolders(&dir.join("Microsoft Visual Studio")) {
            let Ok(number) = version.parse::<u32>() else {
                continue;
            };
            // Folders are years up to 2022 and version numbers from 18 (2026).
            let year = if number < 100 { 2008 + number } else { number };
            for (_, edition) in subfolders(&version_dir) {
                let devenv = edition.join(r"Common7\IDE\devenv.exe");
                if devenv.is_file() && best.as_ref().is_none_or(|(y, _)| year > *y) {
                    best = Some((year, devenv));
                }
            }
        }
    }
    best.map(|(_, program)| EditorApp {
        id: VISUAL_STUDIO.0.to_string(),
        name: VISUAL_STUDIO.1.to_string(),
        program,
        launch: Launch::VisualStudio,
    })
}

/// A folder's subfolders, by name, sorted (none when it cannot be read).
fn subfolders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.path()))
        .collect();
    out.sort();
    out
}

/// The numbers in a folder name, for "newest": `PyCharm 2025.10` after `PyCharm 2025.9`.
fn version_key(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// A command-line shim rather than the editor itself.
fn is_shim(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// `..` taken out of a path without touching the disk (`canonicalize` would add `\\?\`).
fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// This machine: the process's environment and its registry.
pub fn detect_here() -> Vec<EditorApp> {
    detect(&Probe {
        env: &|key| std::env::var_os(key),
        app_path: &registry_app_path,
    })
}

/// What `HKCU`, else `HKLM`, `...\CurrentVersion\App Paths\<name>` names (its default value),
/// without its quotes.
#[cfg(windows)]
fn registry_app_path(name: &str) -> Option<PathBuf> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    let key = HSTRING::from(format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{name}"
    ));
    let read = |root: HKEY| -> Option<PathBuf> {
        let mut size: u32 = 0;
        // SAFETY: the key and value names are valid NUL-terminated strings; the first call only
        // asks for the size, the second writes at most `size` bytes into a buffer that large.
        let status = unsafe {
            RegGetValueW(
                root,
                &key,
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS || size == 0 || size > 64 * 1024 {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        let status = unsafe {
            RegGetValueW(
                root,
                &key,
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let text = String::from_utf16_lossy(&buffer[..end]);
        // The value may be `"C:\x\a.exe" --flag`: keep the quoted program only.
        let text = text.trim();
        let text = match text.strip_prefix('"') {
            Some(rest) => rest.split('"').next().unwrap_or(""),
            None => text,
        };
        (!text.is_empty()).then(|| PathBuf::from(text))
    };
    read(HKEY_CURRENT_USER).or_else(|| read(HKEY_LOCAL_MACHINE))
}

#[cfg(not(windows))]
fn registry_app_path(_name: &str) -> Option<PathBuf> {
    None
}

/// The answer kept for the session.
static CACHE: Mutex<Option<Arc<Vec<EditorApp>>>> = Mutex::new(None);

/// The editors on this machine, looked for once per session (see [`refresh`]). Blocks on the
/// first call: call it off the interface thread.
pub fn installed() -> Arc<Vec<EditorApp>> {
    if let Some(found) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return found;
    }
    refresh()
}

/// The editors found so far this session, without looking (`None` before the first look).
pub fn cached() -> Option<Arc<Vec<EditorApp>>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Looks again and keeps the new answer. Blocks.
pub fn refresh() -> Arc<Vec<EditorApp>> {
    let found = Arc::new(detect_here());
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A fake machine in a temporary folder: `Local` (LOCALAPPDATA), `PF` (ProgramFiles), `PF86`
    /// and `bin` (the only PATH folder).
    struct Machine {
        root: PathBuf,
        registry: HashMap<String, PathBuf>,
        _dir: athena_testdir::TestDir,
    }

    impl Machine {
        fn new() -> Self {
            let dir = athena_testdir::tempdir().unwrap();
            let root = dir.path().to_path_buf();
            for sub in ["Local", "PF", "PF86", "bin"] {
                std::fs::create_dir_all(root.join(sub)).unwrap();
            }
            Self {
                root,
                registry: HashMap::new(),
                _dir: dir,
            }
        }

        /// Puts an empty file at `rel` (under the fake machine's root).
        fn file(&self, rel: &str) -> PathBuf {
            let path = self.root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"").unwrap();
            path
        }

        fn env(&self, key: &str) -> Option<OsString> {
            let sub = match key {
                "LOCALAPPDATA" => "Local",
                "ProgramFiles" => "PF",
                "ProgramFiles(x86)" => "PF86",
                "PATH" => {
                    // A relative entry first: never looked in.
                    let mut path = OsString::from("relative;");
                    path.push(self.root.join("bin"));
                    return Some(path);
                }
                _ => return None,
            };
            Some(self.root.join(sub).into_os_string())
        }

        fn detect(&self) -> Vec<EditorApp> {
            detect(&Probe {
                env: &|key| self.env(key),
                app_path: &|name| self.registry.get(name).cloned(),
            })
        }

        fn ids(&self) -> Vec<String> {
            self.detect().into_iter().map(|e| e.id).collect()
        }
    }

    #[test]
    fn an_empty_machine_has_no_editors() {
        let machine = Machine::new();
        assert!(machine.detect().is_empty());
        // No variables at all: nothing, and no panic.
        assert!(
            detect(&Probe {
                env: &|_| None,
                app_path: &|_| None
            })
            .is_empty()
        );
    }

    #[test]
    fn editors_are_found_where_their_installers_put_them_in_automatic_order() {
        let machine = Machine::new();
        machine.file(r"PF\Notepad++\notepad++.exe");
        machine.file(r"Local\Programs\cursor\Cursor.exe");
        let code = machine.file(r"Local\Programs\Microsoft VS Code\Code.exe");
        machine.file(r"Local\Programs\Zed\bin\zed.exe");
        machine.file(r"PF\Sublime Text\subl.exe");
        machine.file(r"Local\Programs\Windsurf\Windsurf.exe");
        machine.file(r"Local\Programs\Microsoft VS Code Insiders\Code - Insiders.exe");
        machine.file(r"PF86\VSCodium\VSCodium.exe");
        assert_eq!(
            machine.ids(),
            [
                "zed",
                "vscode",
                "cursor",
                "windsurf",
                "vscode-insiders",
                "vscodium",
                "sublime",
                "notepad++"
            ]
        );
        let found = machine.detect();
        let vscode = found.iter().find(|e| e.id == "vscode").unwrap();
        assert_eq!((vscode.name.as_str(), &vscode.program), ("VS Code", &code));
    }

    #[test]
    fn a_shim_on_the_path_starts_the_editor_beside_it() {
        // A `code.cmd` on the PATH with no `Code.exe` in the folder above (Cursor ships one): not
        // VS Code.
        let machine = Machine::new();
        machine.file(r"bin\code.cmd");
        assert!(machine.detect().iter().all(|e| e.id != "vscode"));
        // The usual layout (`<install>\bin\code.cmd` beside `<install>\Code.exe`): the editor.
        let main = machine.file("Code.exe");
        let found = machine.detect();
        assert_eq!((found[0].id.as_str(), &found[0].program), ("vscode", &main));
        // Zed's CLI on the PATH.
        let machine3 = Machine::new();
        let zed = machine3.file(r"bin\zed.exe");
        assert_eq!(machine3.detect()[0].program, zed);
        assert_eq!(machine3.ids(), ["zed"]);
    }

    #[test]
    fn app_paths_find_an_editor_installed_somewhere_else() {
        let mut machine = Machine::new();
        let program = machine.file(r"D\Tools\npp\notepad++.exe");
        machine
            .registry
            .insert("notepad++.exe".into(), program.clone());
        // A registered path that does not exist is ignored.
        machine
            .registry
            .insert("subl.exe".into(), machine.root.join(r"gone\subl.exe"));
        let found = machine.detect();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].id.as_str(), &found[0].program),
            ("notepad++", &program)
        );
    }

    #[test]
    fn jetbrains_ides_are_found_in_install_folders_and_the_toolbox_scripts() {
        let machine = Machine::new();
        // Two PyCharm versions: the newest.
        machine.file(r"PF\JetBrains\PyCharm 2025.9\bin\pycharm64.exe");
        let newest = machine.file(r"PF\JetBrains\PyCharm 2025.10\bin\pycharm64.exe");
        // Toolbox 2: `%LOCALAPPDATA%\Programs\IntelliJ IDEA Ultimate`.
        let idea = machine.file(r"Local\Programs\IntelliJ IDEA Ultimate\bin\idea64.exe");
        // Only the Toolbox script for RustRover.
        let rover = machine.file(r"Local\JetBrains\Toolbox\scripts\rustrover.cmd");
        // A folder that only looks like one.
        machine.file(r"PF\JetBrains\CLion 2025.1\readme.txt");
        let found = machine.detect();
        let by = |id: &str| found.iter().find(|e| e.id == id).map(|e| e.program.clone());
        assert_eq!(by("pycharm"), Some(newest));
        assert_eq!(by("idea"), Some(idea));
        assert_eq!(by("rustrover"), Some(rover));
        assert_eq!(by("clion"), None);
        assert!(found.iter().all(|e| e.launch == Launch::JetBrains));
    }

    #[test]
    fn visual_studio_is_found_by_its_newest_version_folder() {
        let machine = Machine::new();
        machine.file(r"PF86\Microsoft Visual Studio\2019\Community\Common7\IDE\devenv.exe");
        machine.file(r"PF\Microsoft Visual Studio\2022\Professional\Common7\IDE\devenv.exe");
        let newest =
            machine.file(r"PF\Microsoft Visual Studio\18\Community\Common7\IDE\devenv.exe");
        machine.file(r"PF\Microsoft Visual Studio\Installer\vs_installer.exe");
        let found = machine.detect();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].id.as_str(), &found[0].program),
            ("visualstudio", &newest)
        );
    }

    #[test]
    fn each_editor_gets_the_arguments_that_open_a_file_at_a_line_or_a_folder() {
        let dir = athena_testdir::tempdir().unwrap();
        let folder = dir.path().to_path_buf();
        let file = folder.join("main.rs");
        std::fs::write(&file, b"").unwrap();
        let f = file.display().to_string();
        let d = folder.display().to_string();
        let app = |launch| EditorApp {
            id: "x".into(),
            name: "X".into(),
            program: PathBuf::from("x.exe"),
            launch,
        };
        let cases = [
            (Launch::Colon, vec![format!("{f}:7")], vec![d.clone()]),
            (
                Launch::VsCode,
                vec!["-g".into(), format!("{f}:7")],
                vec![d.clone()],
            ),
            (
                Launch::JetBrains,
                vec!["--line".into(), "7".into(), f.clone()],
                vec![d.clone()],
            ),
            (
                Launch::NotepadPlusPlus,
                vec!["-n7".into(), f.clone()],
                vec!["-openFoldersAsWorkspace".into(), d.clone()],
            ),
            (
                Launch::VisualStudio,
                vec!["/Edit".into(), f.clone()],
                vec![d.clone()],
            ),
        ];
        for (launch, at_line, on_folder) in cases {
            assert_eq!(app(launch).args(&file, Some(7)), at_line, "{launch:?}");
            assert_eq!(app(launch).args(&folder, None), on_folder, "{launch:?}");
        }
        // A file with no line: the file alone (Visual Studio keeps `/Edit`).
        assert_eq!(app(Launch::VsCode).args(&file, None), vec![f.clone()]);
        assert_eq!(
            app(Launch::VisualStudio).args(&file, None),
            vec!["/Edit".to_string(), f]
        );
    }

    #[test]
    fn the_old_icon_cache_is_deleted_and_nothing_else() {
        let data = athena_testdir::tempdir().unwrap();
        let cache = data.path().join("editor-icons");
        std::fs::create_dir(&cache).unwrap();
        for name in ["a-1.png", "b-2.none", "c-3.png.part"] {
            std::fs::write(cache.join(name), b"x").unwrap();
        }
        let beside = data.path().join("native-ui.json");
        std::fs::write(&beside, b"{}").unwrap();
        remove_icon_cache(data.path());
        assert!(!cache.exists());
        assert!(beside.exists() && data.path().is_dir());
        // Gone already: nothing happens.
        remove_icon_cache(data.path());

        // Something the cache did not write stays, and its folder with it.
        std::fs::create_dir_all(cache.join("kept")).unwrap();
        std::fs::write(cache.join("kept").join("x.png"), b"x").unwrap();
        std::fs::write(cache.join("notes.txt"), b"x").unwrap();
        std::fs::write(cache.join("a-1.png"), b"x").unwrap();
        remove_icon_cache(data.path());
        assert!(!cache.join("a-1.png").exists());
        assert!(cache.join("notes.txt").exists() && cache.join("kept").join("x.png").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_link_in_the_icon_caches_place_is_not_followed() {
        let data = athena_testdir::tempdir().unwrap();
        let elsewhere = data.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("photo.png"), b"x").unwrap();
        let link = data.path().join("editor-icons");
        // A junction needs no privilege, unlike a symlink.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&elsewhere)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made, "a junction for the test");
        remove_icon_cache(data.path());
        assert!(elsewhere.join("photo.png").exists() && link.exists());
        std::fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn every_known_editor_has_a_name_and_ids_are_unique() {
        let mut ids: Vec<&str> = KNOWN.iter().map(|k| k.id).collect();
        ids.extend(JETBRAINS.iter().map(|j| j.id));
        ids.push(VISUAL_STUDIO.0);
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        assert!(ids.iter().all(|id| name_of(id).is_some()));
        assert_eq!(name_of("cursor"), Some("Cursor"));
        assert_eq!(name_of("emacs"), None);
    }
}
