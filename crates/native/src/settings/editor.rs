//! The editor "Open in editor" and the thread details' "Open in" button start (CP7.1, CP8.2.5;
//! since v0.5.2 every editor found on this machine). A native-only preference, kept in
//! `native-ui.json` ([`crate::ui_state::UiState::editor`]), handed to the backend
//! ([`crate::model::Backend::set_editor`]) which uses it for the diff tab's and the Files tab's
//! "open in editor" and for the details card's "Open in".
//!
//! The editors are found by `athena_core::editors` (install folders, the `PATH`, App Paths; no
//! program is started to look); this module turns that list into the choices the views show
//! ([`choices`]) and decides what opening does ([`plan`]).
//!
//! **Fallback.** "Automatic" opens in the first editor found (Zed, VS Code, Cursor, ...; the
//! order of `athena_core::editors::KNOWN`), else File Explorer. A default the user chose that is
//! not found right now stays chosen (Settings lists it as "not found" and keeps it), and opening
//! uses what Automatic would until it is back, instead of failing: the button names what will
//! really open ([`default_choice`]) and its tooltip says why ([`unavailable`]).
//!
//! Pure: the command is *built* here from the list found and a way to find programs (`find`, for
//! a custom command), so every case is tested without starting anything ([`plan`]). A custom
//! command is a program and its arguments, **never passed through a shell**: `{file}` and
//! `{line}` in the arguments are replaced by the file and the line (1 when there is none); with no
//! arguments the command gets the file alone.
//!
//! t3code: `apps/web/src/components/settings/SettingsPanels.tsx` (its "Default editor" row, a select
//! of the installed editors) and `packages/shared/src/editors.ts` (the editors' launch arguments).

use std::path::{Path, PathBuf};

use athena_core::editors::{self as found, EditorApp};
use serde::{Deserialize, Serialize};

/// Which editor opens a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub enum Editor {
    /// The first editor found, else the system's default program.
    #[default]
    Auto,
    /// An editor `athena_core::editors` finds, by its id (`zed`, `vscode`, `cursor`, `idea`...).
    App(String),
    /// The program Windows opens the file with (an executable is shown in Explorer, not run).
    System,
    /// A command line: a program, then its arguments (`{file}`, `{line}`).
    Custom(String),
}

/// How [`Editor`] is written in `native-ui.json`. Before v0.5.2 Zed and VS Code had kinds of
/// their own (`{"kind":"zed"}`, `{"kind":"vs_code"}`); they are still read.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "command", rename_all = "snake_case")]
enum Saved {
    Auto,
    Zed,
    VsCode,
    App(String),
    System,
    Custom(String),
}

impl From<Saved> for Editor {
    fn from(saved: Saved) -> Self {
        match saved {
            Saved::Auto => Editor::Auto,
            Saved::Zed => Editor::app("zed"),
            Saved::VsCode => Editor::app("vscode"),
            Saved::App(id) => Editor::App(id),
            Saved::System => Editor::System,
            Saved::Custom(command) => Editor::Custom(command),
        }
    }
}

impl From<Editor> for Saved {
    fn from(editor: Editor) -> Self {
        match editor {
            Editor::Auto => Saved::Auto,
            Editor::App(id) => Saved::App(id),
            Editor::System => Saved::System,
            Editor::Custom(command) => Saved::Custom(command),
        }
    }
}

impl Editor {
    /// An editor by its id.
    pub fn app(id: &str) -> Self {
        Editor::App(id.to_string())
    }

    /// The select's value for this choice: `auto`, `system`, `custom`, or the editor's id.
    pub fn key(&self) -> &str {
        match self {
            Editor::Auto => "auto",
            Editor::App(id) => id,
            Editor::System => "system",
            Editor::Custom(_) => "custom",
        }
    }

    /// The choice a select value names; a custom one keeps `command` (what was typed before). An
    /// editor id must be one `athena_core::editors` knows.
    pub fn from_key(key: &str, command: &str) -> Option<Editor> {
        Some(match key {
            "auto" => Editor::Auto,
            "system" => Editor::System,
            "custom" => Editor::Custom(command.to_string()),
            id if found::name_of(id).is_some() => Editor::app(id),
            _ => return None,
        })
    }

    /// The command line of a custom editor ("" for the others).
    pub fn command(&self) -> &str {
        match self {
            Editor::Custom(command) => command,
            _ => "",
        }
    }
}

/// Whose logo an editor shows (the details card's "Open in" button and its menu, CP8.2.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorIcon {
    Zed,
    VsCode,
    VsCodeInsiders,
    VsCodium,
    Cursor,
    Idea,
    PyCharm,
    WebStorm,
    Rider,
    CLion,
    GoLand,
    RustRover,
    PhpStorm,
    /// The folder of "File Explorer".
    FileExplorer,
    /// An editor found on this machine that t3code has no logo for (Windsurf, Sublime Text,
    /// Notepad++, Visual Studio): a code glyph.
    Code,
    /// An editor the user typed a command for: no logo of its own.
    Generic,
}

impl EditorIcon {
    /// The logo of the editor `id`.
    pub fn of(id: &str) -> Self {
        match id {
            "zed" => EditorIcon::Zed,
            "vscode" => EditorIcon::VsCode,
            "vscode-insiders" => EditorIcon::VsCodeInsiders,
            "vscodium" => EditorIcon::VsCodium,
            "cursor" => EditorIcon::Cursor,
            "idea" => EditorIcon::Idea,
            "pycharm" => EditorIcon::PyCharm,
            "webstorm" => EditorIcon::WebStorm,
            "rider" => EditorIcon::Rider,
            "clion" => EditorIcon::CLion,
            "goland" => EditorIcon::GoLand,
            "rustrover" => EditorIcon::RustRover,
            "phpstorm" => EditorIcon::PhpStorm,
            _ => EditorIcon::Code,
        }
    }
}

/// An editor as the details card and Settings list it: what to open with, its name and its logo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorChoice {
    pub editor: Editor,
    /// "Zed", "VS Code", "File Explorer": what "Open in <name>" says.
    pub name: String,
    pub icon: EditorIcon,
}

impl EditorChoice {
    /// An editor `athena_core::editors` knows, by its id (its name from the core's list).
    pub fn known(id: &str) -> Self {
        Self {
            editor: Editor::app(id),
            name: found::name_of(id).unwrap_or(id).to_string(),
            icon: EditorIcon::of(id),
        }
    }

    pub fn zed() -> Self {
        Self::known("zed")
    }

    pub fn vs_code() -> Self {
        Self::known("vscode")
    }

    /// The system's file manager, which shows the folder.
    pub fn file_explorer() -> Self {
        Self {
            editor: Editor::System,
            name: "File Explorer".into(),
            icon: EditorIcon::FileExplorer,
        }
    }
}

/// The editors found, as choices, in the core's order (the order Automatic picks them).
pub fn choices(apps: &[EditorApp]) -> Vec<EditorChoice> {
    apps.iter()
        .map(|app| EditorChoice {
            editor: Editor::App(app.id.clone()),
            name: app.name.clone(),
            icon: EditorIcon::of(&app.id),
        })
        .collect()
}

/// What "Open in" opens by default, and what it is called: the user's choice in Settings; with
/// Automatic, or a chosen editor that is not found right now, the first of `installed`, else the
/// file manager.
pub fn default_choice(editor: &Editor, installed: &[EditorChoice]) -> EditorChoice {
    let automatic = || {
        installed
            .first()
            .cloned()
            .unwrap_or_else(EditorChoice::file_explorer)
    };
    match editor {
        Editor::Auto => automatic(),
        Editor::App(_) => installed
            .iter()
            .find(|c| &c.editor == editor)
            .cloned()
            .unwrap_or_else(automatic),
        Editor::System => EditorChoice::file_explorer(),
        Editor::Custom(command) => {
            let name = parse_command(command)
                .ok()
                .and_then(|(program, _)| {
                    Path::new(&program)
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().to_string())
                })
                .unwrap_or_else(|| "editor".to_string());
            EditorChoice {
                editor: editor.clone(),
                name,
                icon: EditorIcon::Generic,
            }
        }
    }
}

/// The name of the chosen editor when it is not found right now (and [`default_choice`] fell back).
pub fn unavailable(editor: &Editor, installed: &[EditorChoice]) -> Option<String> {
    match editor {
        Editor::App(id) if !installed.iter().any(|c| &c.editor == editor) => {
            Some(found::name_of(id).unwrap_or(id).to_string())
        }
        _ => None,
    }
}

/// A program to start and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorCommand {
    /// What the user is told opened the file.
    pub editor: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// What opening a file does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Start this.
    Run(EditorCommand),
    /// Open it with the system's default program.
    System,
}

/// What to start for `editor` on `file` (a file, or a folder) at `line`. `installed` is what
/// `athena_core::editors` found; `find` looks a program up by file name on the `PATH` (a custom
/// command's).
pub fn plan(
    editor: &Editor,
    installed: &[EditorApp],
    find: &dyn Fn(&str) -> Option<PathBuf>,
    file: &Path,
    line: Option<u32>,
) -> Result<Plan, String> {
    let run = |app: &EditorApp| {
        Plan::Run(EditorCommand {
            editor: app.name.clone(),
            program: app.program.clone(),
            args: app.args(file, line),
        })
    };
    // Automatic, and the fallback of a chosen editor that is not found right now.
    let automatic = || installed.first().map_or(Plan::System, run);
    match editor {
        Editor::Auto => Ok(automatic()),
        Editor::App(id) => Ok(installed
            .iter()
            .find(|app| &app.id == id)
            .map_or_else(automatic, run)),
        Editor::System => Ok(Plan::System),
        Editor::Custom(command) => {
            let (program, args) = parse_command(command)?;
            let program = resolve(&program, find)?;
            let name = program
                .file_stem()
                .map_or_else(|| "the editor".to_string(), |s| s.to_string_lossy().to_string());
            let line_text = line.unwrap_or(1).to_string();
            let file_text = file.display().to_string();
            let mentions_file = args.iter().any(|a| a.contains("{file}"));
            let mut args: Vec<String> = args
                .iter()
                .map(|a| fill(a, &file_text, &line_text))
                .collect();
            if !mentions_file {
                args.push(file_text);
            }
            Ok(Plan::Run(EditorCommand {
                editor: name,
                program,
                args,
            }))
        }
    }
}

/// `arg` with `{file}` and `{line}` replaced in one pass, so a file whose name holds `{line}`
/// stays as it is.
fn fill(arg: &str, file: &str, line: &str) -> String {
    let mut out = String::with_capacity(arg.len() + file.len());
    let mut rest = arg;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if let Some(after) = tail.strip_prefix("{file}") {
            out.push_str(file);
            rest = after;
        } else if let Some(after) = tail.strip_prefix("{line}") {
            out.push_str(line);
            rest = after;
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The program and the arguments of a custom command line. Double quotes keep a space in one
/// word (a path under `Program Files`); there are no other escapes and no shell.
pub fn parse_command(text: &str) -> Result<(String, Vec<String>), String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in text.trim().chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("A quote is not closed.".into());
    }
    if started {
        words.push(current);
    }
    let mut words = words.into_iter();
    match words.next() {
        Some(program) if !program.trim().is_empty() => Ok((program, words.collect())),
        _ => Err("Enter the program to start, for example: code -g {file}:{line}".into()),
    }
}

/// An existing program: an absolute path to a file, or a name found on the `PATH`.
fn resolve(program: &str, find: &dyn Fn(&str) -> Option<PathBuf>) -> Result<PathBuf, String> {
    let path = PathBuf::from(program);
    if path.is_absolute() {
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("{program} does not exist."))
        };
    }
    // `C:editor.exe` is relative to drive C's current folder (and `Path::join` would make it
    // that whole path): refused like any other relative path.
    if program.contains(['\\', '/', ':']) {
        return Err(format!(
            "{program} is not an absolute path. Give the full path, or a program on the PATH."
        ));
    }
    for name in [program.to_string(), format!("{program}.exe"), format!("{program}.cmd")] {
        if let Some(found) = find(&name) {
            return Ok(found);
        }
    }
    Err(format!("{program} was not found on the PATH."))
}

/// Checks a custom command the way [`plan`] will use it (what the settings row says when the
/// user types a wrong one). `Ok` with what will be started.
pub fn check_custom(
    command: &str,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<PathBuf, String> {
    let (program, _) = parse_command(command)?;
    resolve(&program, find)
}

#[cfg(test)]
#[path = "editor_tests.rs"]
mod tests;
