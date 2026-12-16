//! The Python environment the agent's shell runs in (CP11.4): the thread's chosen environment
//! (`athena_core::python_env`) is activated in the persistent shell before the next command after
//! it is set or changed, so `python`, `pip` and `VIRTUAL_ENV` are the environment's, as in Zed's
//! terminal.
//!
//! - **Git Bash** (one process for the session): the activation runs once, as its own step before
//!   the command, its output to a log file in the scratch folder (kept only when it fails). A
//!   change from one environment to another (or to none) restarts the shell first, so nothing of
//!   the old one is left on `PATH`; the folder is kept, exported variables go (as on any restart).
//! - **PowerShell** (a fresh `powershell.exe` per command, and every command under
//!   `terminal.sandbox = "low"`): the activation lines run at the top of each command's script,
//!   errors written to the same log file. The process starts with `-ExecutionPolicy Bypass`, so
//!   `activate.ps1` runs without the user's policy being changed.
//!
//! The model learns of it from the next `terminal` result's `python` field, once per change
//! ("activated ..." or why it failed); the system prompt and past messages are not touched
//! (AGENTS.md rule 6). Background processes (`process.rs`) start without it.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;

/// What activates an environment in each shell the agent may use (built by `athena_core`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonActivation {
    /// The environment's name as the details card shows it (`Python 3.12.1 (.venv; uv)`).
    pub name: String,
    /// Lines for Git Bash (`source '.../Scripts/activate'`).
    pub bash: Vec<String>,
    /// Lines for PowerShell (`. '...\Scripts\activate.ps1'`).
    pub powershell: Vec<String>,
}

#[derive(Default)]
pub(crate) struct State {
    activation: Option<PythonActivation>,
    /// Bumped on every change: a bash process remembers which one it applied.
    generation: u64,
    /// The model has not been told about the latest change yet.
    note_pending: bool,
    /// Why the last activation failed, for the details card's warning.
    error: Option<String>,
}

pub(crate) struct Python {
    state: Mutex<State>,
}

/// What a bash process must do before its next command.
pub(crate) enum BashStep {
    /// Nothing changed.
    None,
    /// Restart (an older activation is in the process), then activate the current one if any.
    Restart,
    /// Activate in the running process.
    Activate(PythonActivation, u64),
}

impl Python {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
        }
    }

    /// Sets the environment; `false` when it is the one already set.
    pub(crate) fn set(&self, activation: Option<PythonActivation>) -> bool {
        let mut state = self.state.lock();
        if state.activation == activation {
            return false;
        }
        state.activation = activation;
        state.generation += 1;
        state.note_pending = true;
        state.error = None;
        true
    }

    pub(crate) fn current(&self) -> Option<PythonActivation> {
        self.state.lock().activation.clone()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.state.lock().generation
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.state.lock().error.clone()
    }

    /// What a bash process that applied generation `applied` (0: none, a fresh process) does now.
    pub(crate) fn bash_step(&self, applied: u64) -> BashStep {
        let state = self.state.lock();
        match applied {
            generation if generation == state.generation => BashStep::None,
            // A process that ran an older activation starts over.
            generation if generation > 0 => BashStep::Restart,
            _ => match &state.activation {
                Some(activation) => BashStep::Activate(activation.clone(), state.generation),
                None => BashStep::None,
            },
        }
    }

    /// Records how the activation went (`error`: its output when it failed).
    pub(crate) fn record(&self, generation: u64, error: Option<String>) {
        let mut state = self.state.lock();
        if state.generation == generation {
            state.error = error;
        }
    }

    /// The `python` line for the model, once per change.
    pub(crate) fn take_note(&self) -> Option<String> {
        let mut state = self.state.lock();
        if !state.note_pending {
            return None;
        }
        state.note_pending = false;
        Some(match (&state.activation, &state.error) {
            (Some(activation), None) => format!(
                "The thread's Python environment, {}, is active in this shell (`python` and `pip` are its own).",
                activation.name
            ),
            (Some(activation), Some(error)) => format!(
                "The thread's Python environment, {}, could not be activated in this shell: {error}",
                activation.name
            ),
            (None, _) => "No Python environment is chosen for this thread any more; the shell runs without one.".to_string(),
        })
    }
}

/// The log an activation writes to (removed when it succeeds).
pub(crate) fn log_file(scratch: &Path) -> PathBuf {
    scratch.join(format!(
        "python-activate-{}.log",
        uuid::Uuid::new_v4().simple()
    ))
}

/// Reads and removes the log: its text when the activation failed (the file is there).
pub(crate) fn read_failure(log: &Path) -> Option<String> {
    let text = std::fs::read_to_string(log).ok()?;
    let _ = std::fs::remove_file(log);
    let text = text.trim();
    let text = if text.is_empty() { "it failed without a message" } else { text };
    // A line or two is enough for the card and the model.
    Some(text.lines().take(6).collect::<Vec<_>>().join(" ").chars().take(600).collect())
}

/// The bash step that activates: the lines, output to `log`, the log removed when they succeed.
pub(crate) fn bash_script(activation: &PythonActivation, log: &str) -> String {
    format!(
        "{{\n{}\n}} </dev/null >{log} 2>&1\nif [ $? -eq 0 ]; then rm -f {log}; fi\n",
        activation.bash.join("\n")
    )
}

/// The PowerShell lines at the top of a command's script: the activation, its failure (the
/// error's own message, without PowerShell's position and category lines, or a native program's
/// nonzero exit) written to `log`.
pub(crate) fn powershell_prelude(activation: &PythonActivation, log: &str) -> String {
    format!(
        "$athenaPyPref = $ErrorActionPreference\n\
         $global:LASTEXITCODE = 0\n\
         $athenaPyErr = try {{ $ErrorActionPreference = 'Stop'; . {{\n{}\n}} *>&1 | Out-Null; if ($LASTEXITCODE) {{ \"exit code $LASTEXITCODE\" }} }} catch {{ $_.Exception.Message }}\n\
         $ErrorActionPreference = $athenaPyPref\n\
         $global:LASTEXITCODE = $null\n\
         if ($athenaPyErr) {{ Set-Content -LiteralPath {log} -Value $athenaPyErr -Encoding UTF8 }}\n",
        activation.powershell.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activation(name: &str) -> PythonActivation {
        PythonActivation {
            name: name.into(),
            bash: vec!["true".into()],
            powershell: vec!["$null".into()],
        }
    }

    #[test]
    fn a_change_is_noted_once_and_a_repeat_is_no_change() {
        let python = Python::new();
        assert!(python.take_note().is_none());
        assert!(python.set(Some(activation("Python 3.12 (.venv; uv)"))));
        assert!(!python.set(Some(activation("Python 3.12 (.venv; uv)"))));
        let note = python.take_note().unwrap();
        assert!(note.contains("Python 3.12 (.venv; uv)"), "{note}");
        assert!(python.take_note().is_none());
        assert!(python.set(None));
        assert!(python.take_note().unwrap().contains("No Python environment"));
    }

    #[test]
    fn a_failure_is_kept_for_its_own_generation_only() {
        let python = Python::new();
        python.set(Some(activation("a")));
        let first = python.generation();
        python.record(first, Some("nope".into()));
        assert_eq!(python.error().as_deref(), Some("nope"));
        assert!(python.take_note().unwrap().contains("could not be activated in this shell: nope"));
        python.set(Some(activation("b")));
        python.record(first, Some("late".into()));
        assert_eq!(python.error(), None);
    }

    #[test]
    fn bash_activates_a_fresh_shell_and_restarts_one_with_an_older_environment() {
        let python = Python::new();
        assert!(matches!(python.bash_step(0), BashStep::None));
        python.set(Some(activation("a")));
        let generation = python.generation();
        assert!(matches!(python.bash_step(0), BashStep::Activate(_, g) if g == generation));
        assert!(matches!(python.bash_step(generation), BashStep::None));
        python.set(Some(activation("b")));
        assert!(matches!(python.bash_step(generation), BashStep::Restart));
        python.set(None);
        assert!(matches!(python.bash_step(0), BashStep::None));
    }
}
