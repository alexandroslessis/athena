//! The editor "Open in editor" starts (CP7.1; Phase 6's panel had none and tried Zed, then VS Code,
//! then the system's default program). A native-only preference, kept in `native-ui.json`
//! ([`crate::ui_state::UiState::editor`]), handed to the backend ([`crate::model::Backend::set_editor`])
//! which uses it for the diff tab's and the Files tab's "open in editor".
//!
//! Pure: the command is *built* here from a way to find programs (`find`), so every case is tested
//! without starting anything ([`plan`]). A custom command is a program and its arguments, **never
//! passed through a shell**: `{file}` and `{line}` in the arguments are replaced by the file and the
//! line (1 when there is none); with no arguments the command gets the file alone.
//!
//! t3code: `apps/web/src/components/settings/SettingsPanels.tsx` (its "Default editor" row, a select
//! of the installed editors) and `packages/shared/src/editors.ts` (the editors' launch arguments:
//! Zed `file:line`, VS Code `-g file:line`). Hermes: none.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Which editor opens a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "command", rename_all = "snake_case")]
pub enum Editor {
    /// Zed when it is installed, else VS Code, else the system's default program.
    #[default]
    Auto,
    Zed,
    VsCode,
    /// The program Windows opens the file with (an executable is shown in Explorer, not run).
    System,
    /// A command line: a program, then its arguments (`{file}`, `{line}`).
    Custom(String),
}

impl Editor {
    /// The choices of the select, in order.
    pub const CHOICES: [(&'static str, &'static str); 5] = [
        ("auto", "Automatic"),
        ("zed", "Zed"),
        ("vscode", "VS Code"),
        ("system", "System default"),
        ("custom", "Custom command"),
    ];

    /// The select's value for this choice.
    pub fn key(&self) -> &'static str {
        match self {
            Editor::Auto => "auto",
            Editor::Zed => "zed",
            Editor::VsCode => "vscode",
            Editor::System => "system",
            Editor::Custom(_) => "custom",
        }
    }

    /// The choice a select value names; a custom one keeps `command` (what was typed before).
    pub fn from_key(key: &str, command: &str) -> Option<Editor> {
        Some(match key {
            "auto" => Editor::Auto,
            "zed" => Editor::Zed,
            "vscode" => Editor::VsCode,
            "system" => Editor::System,
            "custom" => Editor::Custom(command.to_string()),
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
    /// The folder of "File Explorer".
    FileExplorer,
    /// An editor the user typed a command for: no logo of its own.
    Generic,
}

/// An editor as the details card lists it: what to open with, its name and its logo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorChoice {
    pub editor: Editor,
    /// "Zed", "VS Code", "File Explorer": what "Open in <name>" says.
    pub name: String,
    pub icon: EditorIcon,
}

impl EditorChoice {
    pub fn zed() -> Self {
        Self {
            editor: Editor::Zed,
            name: "Zed".into(),
            icon: EditorIcon::Zed,
        }
    }

    pub fn vs_code() -> Self {
        Self {
            editor: Editor::VsCode,
            name: "VS Code".into(),
            icon: EditorIcon::VsCode,
        }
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

/// The editors found on this machine, in the order Automatic picks them (Zed, VS Code). `find`
/// looks a program up by file name, as for [`plan`].
pub fn installed(find: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<EditorChoice> {
    let mut found = Vec::new();
    if find("zed.exe").is_some() {
        found.push(EditorChoice::zed());
    }
    if ["code.cmd", "code.exe"].iter().any(|name| find(name).is_some()) {
        found.push(EditorChoice::vs_code());
    }
    found
}

/// What "Open in" opens by default, and what it is called: the user's choice in Settings; with
/// Automatic the first of `installed`, or the file manager when there is none. A chosen editor
/// that is not installed keeps its name (opening it says why it cannot).
pub fn default_choice(editor: &Editor, installed: &[EditorChoice]) -> EditorChoice {
    match editor {
        Editor::Auto => installed
            .first()
            .cloned()
            .unwrap_or_else(EditorChoice::file_explorer),
        Editor::Zed => EditorChoice::zed(),
        Editor::VsCode => EditorChoice::vs_code(),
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

/// What to start for `editor` on `file` at `line`. `find` looks a program up by file name
/// (`zed.exe`) on the `PATH`.
pub fn plan(
    editor: &Editor,
    find: &dyn Fn(&str) -> Option<PathBuf>,
    file: &Path,
    line: Option<u32>,
) -> Result<Plan, String> {
    let target = match line {
        Some(line) => format!("{}:{line}", file.display()),
        None => file.display().to_string(),
    };
    let zed = || {
        find("zed.exe").map(|program| EditorCommand {
            editor: "Zed".into(),
            program,
            args: vec![target.clone()],
        })
    };
    let code = || {
        ["code.cmd", "code.exe"].iter().find_map(|name| {
            find(name).map(|program| EditorCommand {
                editor: "VS Code".into(),
                program,
                args: vec!["-g".to_string(), target.clone()],
            })
        })
    };
    match editor {
        Editor::Auto => Ok(zed().or_else(code).map_or(Plan::System, Plan::Run)),
        Editor::Zed => zed()
            .map(Plan::Run)
            .ok_or_else(|| {
                "Zed was not found (zed.exe, on the PATH or in its install folder). Pick another editor in Settings.".into()
            }),
        Editor::VsCode => code().map(Plan::Run).ok_or_else(|| {
            "VS Code was not found (code.cmd, on the PATH or in its install folder). Pick another editor in Settings.".into()
        }),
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
mod tests {
    use super::*;

    fn only(name: &'static str) -> impl Fn(&str) -> Option<PathBuf> {
        move |asked: &str| (asked == name).then(|| PathBuf::from(format!(r"C:\bin\{name}")))
    }

    fn run(plan: Result<Plan, String>) -> EditorCommand {
        match plan.unwrap() {
            Plan::Run(command) => command,
            Plan::System => panic!("expected a program to start"),
        }
    }

    #[test]
    fn the_open_button_names_the_editor_that_will_open() {
        let both = |_: &str| Some(PathBuf::from("x"));
        let found = installed(&both);
        assert_eq!(
            found.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["Zed", "VS Code"]
        );
        assert_eq!(installed(&only("code.cmd")), vec![EditorChoice::vs_code()]);
        assert!(installed(&|_: &str| None).is_empty());
        // Automatic: the first found (Zed's logo for Zed), else the file manager.
        let zed = default_choice(&Editor::Auto, &found);
        assert_eq!((zed.name.as_str(), zed.icon), ("Zed", EditorIcon::Zed));
        assert_eq!(
            default_choice(&Editor::Auto, &installed(&only("code.cmd"))).name,
            "VS Code"
        );
        assert_eq!(
            default_choice(&Editor::Auto, &[]),
            EditorChoice::file_explorer()
        );
        // A chosen one is named even when it is not installed; the system's is the file manager.
        assert_eq!(default_choice(&Editor::VsCode, &[]).name, "VS Code");
        assert_eq!(default_choice(&Editor::System, &found).name, "File Explorer");
        // A custom command is named after its program, with no logo of its own.
        let custom = default_choice(&Editor::Custom(r#""C:\Tools\my editor.exe" {file}"#.into()), &found);
        assert_eq!((custom.name.as_str(), custom.icon), ("my editor", EditorIcon::Generic));
        assert_eq!(
            default_choice(&Editor::Custom(String::new()), &found).name,
            "editor"
        );
    }

    #[test]
    fn automatic_picks_zed_then_vs_code_then_the_system() {
        let file = Path::new(r"C:\proj\src\main.rs");
        let zed = run(plan(&Editor::Auto, &only("zed.exe"), file, Some(12)));
        assert_eq!(zed.editor, "Zed");
        assert_eq!(zed.args, vec![r"C:\proj\src\main.rs:12".to_string()]);
        let code = run(plan(&Editor::Auto, &only("code.cmd"), file, Some(3)));
        assert_eq!(code.editor, "VS Code");
        assert_eq!(code.args, vec!["-g".to_string(), r"C:\proj\src\main.rs:3".to_string()]);
        let both = |asked: &str| Some(PathBuf::from(asked));
        assert_eq!(run(plan(&Editor::Auto, &both, file, None)).editor, "Zed");
        assert_eq!(plan(&Editor::Auto, &|_: &str| None, file, None), Ok(Plan::System));
    }

    #[test]
    fn a_chosen_editor_that_is_missing_says_so_instead_of_opening_another() {
        let file = Path::new(r"C:\a.rs");
        let none = |_: &str| None;
        assert!(plan(&Editor::Zed, &none, file, None).unwrap_err().contains("Zed"));
        assert!(plan(&Editor::VsCode, &only("zed.exe"), file, None).is_err());
        // Zed chosen, VS Code installed too: Zed it is.
        let both = |asked: &str| Some(PathBuf::from(asked));
        assert_eq!(run(plan(&Editor::Zed, &both, file, None)).editor, "Zed");
        assert_eq!(run(plan(&Editor::VsCode, &both, file, None)).editor, "VS Code");
        assert_eq!(plan(&Editor::System, &both, file, None), Ok(Plan::System));
    }

    #[test]
    fn a_custom_command_has_its_placeholders_filled_and_no_shell() {
        let dir = hermes_testdir::tempdir().unwrap();
        let program = dir.path().join("my editor.exe");
        std::fs::write(&program, b"").unwrap();
        let file = Path::new(r"C:\proj\a b.rs");
        let command = format!("\"{}\" --goto {{file}}:{{line}} --reuse", program.display());
        let found = run(plan(&Editor::Custom(command), &|_: &str| None, file, Some(7)));
        assert_eq!(found.program, program);
        assert_eq!(found.editor, "my editor");
        assert_eq!(
            found.args,
            vec!["--goto".to_string(), r"C:\proj\a b.rs:7".to_string(), "--reuse".to_string()]
        );
        // No placeholder: the file is added; no line: 1.
        let bare = format!("\"{}\"", program.display());
        assert_eq!(
            run(plan(&Editor::Custom(bare), &|_: &str| None, file, None)).args,
            vec![r"C:\proj\a b.rs".to_string()]
        );
        let go = format!("\"{}\" -l {{line}}", program.display());
        assert_eq!(
            run(plan(&Editor::Custom(go), &|_: &str| None, file, None)).args,
            vec!["-l".to_string(), "1".to_string(), r"C:\proj\a b.rs".to_string()]
        );
        // A file whose name holds a placeholder or a quote is one argument, untouched.
        let odd = Path::new(r#"C:\proj\{line} "x" & y.rs"#);
        let go = format!("\"{}\" {{file}}:{{line}}", program.display());
        assert_eq!(
            run(plan(&Editor::Custom(go), &|_: &str| None, odd, Some(3))).args,
            vec![r#"C:\proj\{line} "x" & y.rs:3"#.to_string()]
        );
    }

    #[test]
    fn a_wrong_custom_command_is_refused_with_a_reason() {
        let none = |_: &str| None;
        assert!(check_custom("", &none).unwrap_err().contains("Enter the program"));
        assert!(check_custom("\"C:\\x", &none).unwrap_err().contains("quote"));
        assert!(check_custom(r"C:\no\such\editor.exe", &none).unwrap_err().contains("does not exist"));
        assert!(check_custom(r"tools\editor.exe", &none).unwrap_err().contains("absolute"));
        // Drive-relative: not looked up on the PATH (joining it would give C:'s current folder).
        let any = |asked: &str| Some(PathBuf::from(asked));
        assert!(check_custom("C:editor.exe", &any).unwrap_err().contains("absolute"));
        assert!(check_custom("nosuchprogram", &none).unwrap_err().contains("PATH"));
        // A bare name is found with or without the extension.
        assert!(check_custom("notepad", &only("notepad.exe")).is_ok());
    }

    #[test]
    fn the_choice_round_trips_through_json_and_its_select_key() {
        for editor in [Editor::Auto, Editor::Zed, Editor::VsCode, Editor::System, Editor::Custom("x {file}".into())] {
            let json = serde_json::to_value(&editor).unwrap();
            assert_eq!(serde_json::from_value::<Editor>(json).unwrap(), editor);
            assert_eq!(Editor::from_key(editor.key(), editor.command()), Some(editor));
        }
        assert_eq!(Editor::from_key("emacs", ""), None);
    }
}
