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
