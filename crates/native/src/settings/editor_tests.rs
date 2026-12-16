//! The editor choice's rules (`super`): what each choice opens and is called, the fallback of a
//! default that is not found, custom commands, and the saved form.

use super::*;
use athena_core::editors::Launch;

fn app(id: &str, launch: Launch) -> EditorApp {
    EditorApp {
        id: id.to_string(),
        name: found::name_of(id).unwrap_or(id).to_string(),
        program: PathBuf::from(format!(r"C:\Programs\{id}.exe")),
        launch,
    }
}

fn zed() -> EditorApp {
    app("zed", Launch::Colon)
}

fn code() -> EditorApp {
    app("vscode", Launch::VsCode)
}

fn cursor() -> EditorApp {
    app("cursor", Launch::VsCode)
}

fn none(_: &str) -> Option<PathBuf> {
    None
}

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
    let found = choices(&[zed(), code(), cursor()]);
    assert_eq!(
        found.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["Zed", "VS Code", "Cursor"]
    );
    assert_eq!(
        found.iter().map(|c| c.icon).collect::<Vec<_>>(),
        [EditorIcon::Zed, EditorIcon::VsCode, EditorIcon::Cursor]
    );
    // Automatic: the first found (Zed's logo for Zed), else the file manager.
    let zed = default_choice(&Editor::Auto, &found);
    assert_eq!((zed.name.as_str(), zed.icon), ("Zed", EditorIcon::Zed));
    assert_eq!(default_choice(&Editor::Auto, &found[1..]).name, "VS Code");
    assert_eq!(
        default_choice(&Editor::Auto, &[]),
        EditorChoice::file_explorer()
    );
    // A chosen one that is found: that one; the system's is the file manager.
    assert_eq!(
        default_choice(&Editor::app("cursor"), &found).name,
        "Cursor"
    );
    assert_eq!(
        default_choice(&Editor::System, &found).name,
        "File Explorer"
    );
    // A custom command is named after its program, with no logo of its own.
    let custom = default_choice(
        &Editor::Custom(r#""C:\Tools\my editor.exe" {file}"#.into()),
        &found,
    );
    assert_eq!(
        (custom.name.as_str(), custom.icon),
        ("my editor", EditorIcon::Generic)
    );
    assert_eq!(
        default_choice(&Editor::Custom(String::new()), &found).name,
        "editor"
    );
}

#[test]
fn a_chosen_editor_that_is_not_found_falls_back_to_automatic_and_says_so() {
    let found = choices(&[zed(), code()]);
    // Cursor chosen, not installed: the button names Zed (what will open), and why.
    let chosen = Editor::app("cursor");
    assert_eq!(default_choice(&chosen, &found).name, "Zed");
    assert_eq!(unavailable(&chosen, &found).as_deref(), Some("Cursor"));
    assert_eq!(unavailable(&Editor::app("zed"), &found), None);
    assert_eq!(unavailable(&Editor::Auto, &[]), None);
    // Nothing found at all: the file manager.
    assert_eq!(default_choice(&chosen, &[]), EditorChoice::file_explorer());
    // Opening does the same: Zed, or the system's default with nothing found.
    let file = Path::new(r"C:\proj\a.rs");
    assert_eq!(
        run(plan(&chosen, &[zed(), code()], &none, file, None)).editor,
        "Zed"
    );
    assert_eq!(plan(&chosen, &[], &none, file, None), Ok(Plan::System));
}

#[test]
fn automatic_picks_the_first_editor_found_then_the_system() {
    let file = Path::new(r"C:\proj\src\main.rs");
    let zed_run = run(plan(&Editor::Auto, &[zed(), code()], &none, file, Some(12)));
    assert_eq!(zed_run.editor, "Zed");
    assert_eq!(zed_run.program, PathBuf::from(r"C:\Programs\zed.exe"));
    assert_eq!(zed_run.args, vec![r"C:\proj\src\main.rs:12".to_string()]);
    let code_run = run(plan(&Editor::Auto, &[code()], &none, file, Some(3)));
    assert_eq!(code_run.editor, "VS Code");
    assert_eq!(
        code_run.args,
        vec!["-g".to_string(), r"C:\proj\src\main.rs:3".to_string()]
    );
    assert_eq!(
        plan(&Editor::Auto, &[], &none, file, None),
        Ok(Plan::System)
    );
    // A chosen editor that is found opens, whatever comes first.
    assert_eq!(
        run(plan(
            &Editor::app("vscode"),
            &[zed(), code()],
            &none,
            file,
            None
        ))
        .editor,
        "VS Code"
    );
    assert_eq!(
        plan(&Editor::System, &[zed()], &none, file, None),
        Ok(Plan::System)
    );
}

#[test]
fn a_custom_command_has_its_placeholders_filled_and_no_shell() {
    let dir = athena_testdir::tempdir().unwrap();
    let program = dir.path().join("my editor.exe");
    std::fs::write(&program, b"").unwrap();
    let file = Path::new(r"C:\proj\a b.rs");
    let command = format!("\"{}\" --goto {{file}}:{{line}} --reuse", program.display());
    let found = run(plan(
        &Editor::Custom(command),
        &[zed()],
        &none,
        file,
        Some(7),
    ));
    assert_eq!(found.program, program);
    assert_eq!(found.editor, "my editor");
    assert_eq!(
        found.args,
        vec![
            "--goto".to_string(),
            r"C:\proj\a b.rs:7".to_string(),
            "--reuse".to_string()
        ]
    );
    // No placeholder: the file is added; no line: 1.
    let bare = format!("\"{}\"", program.display());
    assert_eq!(
        run(plan(&Editor::Custom(bare), &[], &none, file, None)).args,
        vec![r"C:\proj\a b.rs".to_string()]
    );
    let go = format!("\"{}\" -l {{line}}", program.display());
    assert_eq!(
        run(plan(&Editor::Custom(go), &[], &none, file, None)).args,
        vec![
            "-l".to_string(),
            "1".to_string(),
            r"C:\proj\a b.rs".to_string()
        ]
    );
    // A file whose name holds a placeholder or a quote is one argument, untouched.
    let odd = Path::new(r#"C:\proj\{line} "x" & y.rs"#);
    let go = format!("\"{}\" {{file}}:{{line}}", program.display());
    assert_eq!(
        run(plan(&Editor::Custom(go), &[], &none, odd, Some(3))).args,
        vec![r#"C:\proj\{line} "x" & y.rs:3"#.to_string()]
    );
}

#[test]
fn a_wrong_custom_command_is_refused_with_a_reason() {
    assert!(
        check_custom("", &none)
            .unwrap_err()
            .contains("Enter the program")
    );
    assert!(
        check_custom("\"C:\\x", &none)
            .unwrap_err()
            .contains("quote")
    );
    assert!(
        check_custom(r"C:\no\such\editor.exe", &none)
            .unwrap_err()
            .contains("does not exist")
    );
    assert!(
        check_custom(r"tools\editor.exe", &none)
            .unwrap_err()
            .contains("absolute")
    );
    // Drive-relative: not looked up on the PATH (joining it would give C:'s current folder).
    let any = |asked: &str| Some(PathBuf::from(asked));
    assert!(
        check_custom("C:editor.exe", &any)
            .unwrap_err()
            .contains("absolute")
    );
    assert!(
        check_custom("nosuchprogram", &none)
            .unwrap_err()
            .contains("PATH")
    );
    // A bare name is found with or without the extension.
    assert!(check_custom("notepad", &only("notepad.exe")).is_ok());
}

#[test]
fn the_choice_round_trips_through_json_and_its_select_key() {
    for editor in [
        Editor::Auto,
        Editor::app("zed"),
        Editor::app("cursor"),
        Editor::app("idea"),
        Editor::System,
        Editor::Custom("x {file}".into()),
    ] {
        let json = serde_json::to_value(&editor).unwrap();
        assert_eq!(serde_json::from_value::<Editor>(json).unwrap(), editor);
        assert_eq!(
            Editor::from_key(editor.key(), editor.command()),
            Some(editor)
        );
    }
    assert_eq!(Editor::from_key("emacs", ""), None);
}

#[test]
fn a_choice_saved_before_v0_5_2_is_still_read() {
    let read = |json: &str| serde_json::from_str::<Editor>(json).unwrap();
    assert_eq!(read(r#"{"kind":"zed"}"#), Editor::app("zed"));
    assert_eq!(read(r#"{"kind":"vs_code"}"#), Editor::app("vscode"));
    assert_eq!(read(r#"{"kind":"auto"}"#), Editor::Auto);
    assert_eq!(read(r#"{"kind":"system"}"#), Editor::System);
    assert_eq!(
        read(r#"{"kind":"custom","command":"code -g {file}"}"#),
        Editor::Custom("code -g {file}".into())
    );
    assert_eq!(
        serde_json::to_string(&Editor::app("cursor")).unwrap(),
        r#"{"kind":"app","command":"cursor"}"#
    );
}
