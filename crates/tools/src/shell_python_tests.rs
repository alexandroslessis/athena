//! The thread's Python environment in the agent's shell (`shell_python.rs`): after activation,
//! `python` and `VIRTUAL_ENV` are the chosen environment's, in PowerShell and in Git Bash. The
//! environment is a fake one in a test folder: its `activate` scripts set `VIRTUAL_ENV` and
//! `PATH`, and its `python` only prints where it is. No real interpreter runs.

use std::path::Path;
use std::time::Duration;

use crate::sandbox::Sandbox;
use crate::shell::{RunResult, ShellKind, ShellSession};
use crate::shell_python::PythonActivation;

async fn run(shell: &ShellSession, command: &str) -> RunResult {
    shell
        .run(command, None, Duration::from_secs(60), None, &|_| {})
        .await
}

/// A venv-shaped folder with activation scripts for both shells and a `python` that says where
/// it is.
fn fake_venv(dir: &Path) -> std::path::PathBuf {
    let env = dir.join("proj").join(".venv");
    let scripts = env.join("Scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(env.join("pyvenv.cfg"), "version = 3.12.1\n").unwrap();
    let win = env.display().to_string();
    std::fs::write(
        scripts.join("activate.ps1"),
        format!(
            "$env:VIRTUAL_ENV = '{win}'\n$env:PATH = \"$env:VIRTUAL_ENV\\Scripts;$env:PATH\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        scripts.join("python.cmd"),
        "@echo fake python in %VIRTUAL_ENV%\r\n",
    )
    .unwrap();
    let slashed = win.replace('\\', "/");
    std::fs::write(
        scripts.join("activate"),
        format!(
            "export VIRTUAL_ENV='{slashed}'\nexport PATH=\"$(cygpath -u \"$VIRTUAL_ENV\")/Scripts:$PATH\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        scripts.join("python"),
        "#!/bin/sh\necho \"fake python in $VIRTUAL_ENV\"\n",
    )
    .unwrap();
    env
}

fn activation_of(env: &Path) -> PythonActivation {
    let scripts = env.join("Scripts");
    PythonActivation {
        name: "Python 3.12.1 (venv)".into(),
        bash: vec![format!(
            "source '{}'",
            scripts.join("activate").display().to_string().replace('\\', "/")
        )],
        powershell: vec![format!(
            ". '{}'",
            scripts.join("activate.ps1").display()
        )],
        path: vec![scripts.clone()],
        vars: vec![("VIRTUAL_ENV".into(), env.display().to_string())],
        interpreter: None,
    }
}

#[tokio::test]
async fn powershell_runs_each_command_in_the_chosen_environment() {
    let dir = athena_testdir::tempdir().unwrap();
    let env = fake_venv(dir.path());
    let shell = ShellSession::new(ShellKind::PowerShell, dir.path().to_path_buf(), dir.path().join("scratch"));
    shell.set_sandbox_override(Some(Sandbox::Off));
    assert!(shell.set_python(Some(activation_of(&env))));

    let first = run(&shell, "python\n$env:VIRTUAL_ENV").await;
    assert!(first.output.contains("fake python in"), "{first:?}");
    assert!(first.output.contains(&env.display().to_string()), "{first:?}");
    let note = first.python.clone().expect("the change is told once");
    assert!(note.contains("is active"), "{note}");
    assert_eq!(first.exit_code, Some(0), "{first:?}");

    // Every command (a fresh process each) has it; the note is not repeated.
    let second = run(&shell, "$env:VIRTUAL_ENV").await;
    assert!(second.output.contains(&env.display().to_string()), "{second:?}");
    assert!(second.python.is_none());

    // None: the next command runs without it.
    assert!(shell.set_python(None));
    let third = run(&shell, "\"[$env:VIRTUAL_ENV]\"").await;
    assert!(third.output.contains("[]"), "{third:?}");
    assert!(third.python.unwrap().contains("No Python environment"));
}

#[tokio::test]
async fn a_failed_activation_is_told_and_the_command_still_runs() {
    let dir = athena_testdir::tempdir().unwrap();
    let shell = ShellSession::new(ShellKind::PowerShell, dir.path().to_path_buf(), dir.path().join("scratch"));
    shell.set_sandbox_override(Some(Sandbox::Off));
    shell.set_python(Some(PythonActivation {
        name: "Python 3.11 (gone; Conda)".into(),
        bash: vec![],
        powershell: vec!["no-such-conda-program activate gone".into()],
        path: vec![],
        vars: vec![],
        interpreter: None,
    }));
    let result = run(&shell, "'still ran'").await;
    assert!(result.output.contains("still ran"), "{result:?}");
    let note = result.python.unwrap();
    assert!(note.contains("could not be activated"), "{note}");
    assert!(note.contains("no-such-conda-program"), "{note}");
    assert!(shell.python_error().is_some());
    // The log went with the read.
    let left = std::fs::read_dir(dir.path().join("scratch"))
        .map(|entries| entries.filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().starts_with("python-activate")).count())
        .unwrap_or(0);
    assert_eq!(left, 0);
}

#[tokio::test]
async fn git_bash_activates_once_and_starts_over_when_the_environment_changes() {
    let ShellKind::GitBash(bash) = crate::shell::detect_shell() else {
        return; // no Git Bash on this machine
    };
    let dir = athena_testdir::tempdir().unwrap();
    let env = fake_venv(dir.path());
    let shell = ShellSession::new(ShellKind::GitBash(bash), dir.path().to_path_buf(), dir.path().join("scratch"));
    shell.set_sandbox_override(Some(Sandbox::Off));
    // A variable from before: a later change restarts the shell, and it goes.
    run(&shell, "export ATHENA_BEFORE=1").await;
    shell.set_python(Some(activation_of(&env)));

    let first = run(&shell, "python; echo \"[$VIRTUAL_ENV] [$ATHENA_BEFORE]\"").await;
    let slashed = env.display().to_string().replace('\\', "/");
    assert!(first.output.contains("fake python in"), "{first:?}");
    assert!(first.output.contains(&format!("[{slashed}] [1]")), "{first:?}");
    assert!(first.python.unwrap().contains("is active"));

    let second = run(&shell, "echo \"[$VIRTUAL_ENV]\"").await;
    assert!(second.output.contains(&format!("[{slashed}]")), "{second:?}");
    assert!(second.python.is_none());

    shell.set_python(None);
    let third = run(&shell, "echo \"[$VIRTUAL_ENV] [$ATHENA_BEFORE]\"").await;
    assert!(third.output.contains("[] []"), "{third:?}");
    shell.shutdown().await;
}

/// After CP11.4 (the user): a background process starts in the thread's environment, in
/// whichever shell it runs in.
#[tokio::test]
async fn a_background_process_runs_in_the_environment() {
    let (dir, tools) = crate::tests::tools_in();
    tools.shell.set_sandbox_override(Some(Sandbox::Off));
    tools.set_mode(crate::ApprovalMode::Yolo);
    let env = fake_venv(dir.path());
    tools.set_python(Some(activation_of(&env)));
    let command = match tools.shell.kind() {
        ShellKind::GitBash(_) => "python; echo \"[$VIRTUAL_ENV]\"",
        ShellKind::PowerShell => "python; \"[$env:VIRTUAL_ENV]\"",
    };
    let started = crate::shell::terminal(
        &tools,
        serde_json::json!({"command": command, "background": true}),
        None,
    )
    .await;
    let id = started.value["session_id"].as_str().expect("started").to_string();
    let waited = crate::process::process_manage(
        &tools,
        serde_json::json!({"action": "wait", "session_id": id, "timeout": 60}),
        None,
    )
    .await;
    let output = waited.value["new_output"].as_str().unwrap_or_default().to_string();
    assert!(output.contains("fake python in"), "{:?}", waited.value);
    let shown = match tools.shell.kind() {
        ShellKind::GitBash(_) => env.display().to_string().replace('\\', "/"),
        ShellKind::PowerShell => env.display().to_string(),
    };
    assert!(output.contains(&format!("[{shown}]")), "{:?}", waited.value);
    assert!(started.value.get("python").is_none(), "{:?}", started.value);
}

/// A background process whose picked environment lost its interpreter says so in its start
/// result (the activation's own failure is not shown there).
#[tokio::test]
async fn a_background_process_tells_when_the_picked_interpreter_is_gone() {
    let (dir, tools) = crate::tests::tools_in();
    tools.shell.set_sandbox_override(Some(Sandbox::Off));
    tools.set_mode(crate::ApprovalMode::Yolo);
    let env = dir.path().join("gone");
    let mut activation = activation_of(&env);
    activation.interpreter = Some(env.join("Scripts").join("python.exe"));
    tools.set_python(Some(activation));
    let started = crate::shell::terminal(
        &tools,
        serde_json::json!({"command": "echo hi", "background": true}),
        None,
    )
    .await;
    let note = started.value["python"].as_str().unwrap_or_default();
    assert!(note.contains("Python 3.12.1 (venv)") && note.contains("any more"), "{:?}", started.value);
    let id = started.value["session_id"].as_str().expect("started").to_string();
    let _ = crate::process::process_manage(
        &tools,
        serde_json::json!({"action": "wait", "session_id": id, "timeout": 60}),
        None,
    )
    .await;
}

/// `run_script` starts with what the activation sets (nothing of the environment runs first):
/// `VIRTUAL_ENV`, and the environment's `Scripts` first on `PATH`.
#[tokio::test]
async fn a_script_runs_with_the_environments_variables() {
    let (dir, tools) = crate::tests::tools_in();
    tools.shell.set_sandbox_override(Some(Sandbox::Off));
    tools.set_mode(crate::ApprovalMode::Yolo);
    let env = fake_venv(dir.path());
    tools.set_python(Some(activation_of(&env)));
    let ran = crate::script::run_script(
        &tools,
        serde_json::json!({"language": "powershell", "code": "python\n\"[$env:VIRTUAL_ENV]\""}),
        None,
    )
    .await;
    let text = ran.value.to_string();
    assert!(!ran.is_error, "{text}");
    assert!(text.contains("fake python in"), "{text}");
    assert!(text.contains(&format!("[{}]", env.display()).replace('\\', "\\\\")), "{text}");
    // Without one: nothing set.
    tools.set_python(None);
    let plain = crate::script::run_script(
        &tools,
        serde_json::json!({"language": "powershell", "code": "\"[$env:VIRTUAL_ENV]\""}),
        None,
    )
    .await;
    assert!(plain.value.to_string().contains("[]"), "{:?}", plain.value);
}
