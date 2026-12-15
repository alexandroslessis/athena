//! Live output of every tool that runs a process (native CP10.3): while a call runs, its output
//! reaches the card as `tool.progress` events, not only in the result at the end.
//!
//! Each case runs a real child that prints a line a second for about three seconds and notes when
//! the first event that carries output arrives, against when the call ends. A tool is live when
//! the first line is relayed well before the end. `the_reproduction_table` prints the table
//! (`cargo test -p athena_tools live_tests::the_reproduction_table -- --ignored --nocapture`); the other tests assert it, so a tool
//! that stops streaming fails here and not on the user's screen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use athena_agent::events::AgentEvent;
use athena_agent::operation::Emitter;
use serde_json::{Value, json};

use crate::tests::TestBridge;
use crate::{SessionTools, SessionToolsConfig, ToolOutput, detect_shell, shell::ShellKind};

/// What one call showed: the events that carried output and when the call ended.
struct Seen {
    /// (time since the start, the tail the event carried)
    events: Vec<(Duration, String)>,
    total: Duration,
    out: ToolOutput,
}

impl Seen {
    /// When the first event with `needle` in it arrived.
    fn first(&self, needle: &str) -> Option<Duration> {
        self.events
            .iter()
            .find(|(_, tail)| tail.contains(needle))
            .map(|(at, _)| *at)
    }

    /// Live: the first line came at least a second before the end.
    fn live(&self) -> bool {
        self.first("line 1")
            .is_some_and(|at| self.total.saturating_sub(at) >= Duration::from_millis(1500))
    }

    fn row(&self, label: &str) -> String {
        format!(
            "| {label} | {} | {} | {:.1} s | {} |",
            if self.live() { "yes" } else { "NO" },
            self.events.len(),
            self.total.as_secs_f64(),
            self.first("line 1")
                .map_or("never".to_string(), |at| format!(
                    "{:.1} s",
                    at.as_secs_f64()
                )),
        )
    }
}

fn tools_with(shell: ShellKind) -> (athena_testdir::TestDir, SessionTools) {
    let dir = athena_testdir::tempdir().unwrap();
    let tools = SessionTools::new(SessionToolsConfig {
        session_id: "ses_live".into(),
        cwd: dir.path().to_path_buf(),
        home: dir.path().to_path_buf(),
        data_dir: dir.path().join(".data"),
        scratch_dir: dir.path().join(".scratch"),
        shell,
        bridge: Arc::new(TestBridge::default()),
        todos: Vec::new(),
        memory: None,
        history: None,
        skills: None,
        approvals: None,
        checkpoints: None,
        web: None,
    });
    (dir, tools)
}

fn bash_tools() -> Option<(athena_testdir::TestDir, SessionTools)> {
    matches!(detect_shell(), ShellKind::GitBash(_)).then(|| tools_with(detect_shell()))
}

fn powershell_tools() -> (athena_testdir::TestDir, SessionTools) {
    tools_with(ShellKind::PowerShell)
}

/// Runs one call with an emitter and records the events.
async fn watch(tools: &SessionTools, name: &str, args: Value) -> Seen {
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let emit = Emitter::new(events, tokio_util::sync::CancellationToken::new());
    let started = Instant::now();
    let mut seen = Vec::new();
    let call = tools.dispatch(name, args, Some(("call", &emit)));
    tokio::pin!(call);
    let out = loop {
        tokio::select! {
            biased;
            Some(event) = received.recv() => {
                if let AgentEvent::ToolProgress { message, .. } = event
                    && !message.trim().is_empty()
                {
                    seen.push((started.elapsed(), message));
                }
            }
            out = &mut call => break out,
        }
    };
    let total = started.elapsed();
    while let Ok(event) = received.try_recv() {
        if let AgentEvent::ToolProgress { message, .. } = event
            && !message.trim().is_empty()
        {
            seen.push((started.elapsed(), message));
        }
    }
    Seen {
        events: seen,
        total,
        out,
    }
}

const BASH_COUNT: &str = "for i in 1 2 3 4; do echo line $i; sleep 1; done";
const POWERSHELL_COUNT: &str = "1..4 | ForEach-Object { \"line $_\"; Start-Sleep -Seconds 1 }";
const PYTHON_COUNT: &str =
    "import time\nfor i in range(1, 5):\n    print('line', i)\n    time.sleep(1)\n";

fn uv() -> Option<PathBuf> {
    let path = dirs::home_dir()?.join(".local").join("bin").join("uv.exe");
    path.is_file().then_some(path)
}

/// A Python child that is not run with `-u`, as a shell command line (`uv run python -c`).
fn python_child(uv: &std::path::Path) -> String {
    format!(
        "\"{}\" run --no-project python -c \"import time\nfor i in range(1,5):\n print('line', i)\n time.sleep(1)\"",
        uv.display().to_string().replace('\\', "/")
    )
}

fn script(language: &str, code: &str) -> Value {
    json!({"language": language, "code": code, "timeout": 60})
}

/// Prints the table the progress note carries. Not an assertion: the tests below are.
#[tokio::test]
#[ignore = "prints a table; run with --ignored --nocapture"]
async fn the_reproduction_table() {
    let mut rows = vec![
        "| Call | Live | Events | Total | First line shown |".to_string(),
        "|---|---|---|---|---|".to_string(),
    ];
    if let Some((_dir, tools)) = bash_tools() {
        let seen = watch(&tools, "terminal", json!({"command": BASH_COUNT})).await;
        rows.push(seen.row("terminal, Git Bash, a counting loop"));
        if let Some(uv) = uv() {
            let command = python_child(&uv);
            let seen = watch(&tools, "terminal", json!({"command": command})).await;
            rows.push(seen.row("terminal, Git Bash, a Python child (no -u)"));
        }
        let seen = watch(&tools, "run_script", script("bash", BASH_COUNT)).await;
        rows.push(seen.row("run_script, bash"));
        let started = watch(
            &tools,
            "terminal",
            json!({"command": BASH_COUNT, "background": true}),
        )
        .await;
        rows.push(started.row("terminal, background=true (the start call)"));
        let id = started.out.value["session_id"]
            .as_str()
            .unwrap()
            .to_string();
        let seen = watch(
            &tools,
            "process_manage",
            json!({"action": "wait", "session_id": id, "timeout": 30}),
        )
        .await;
        rows.push(seen.row("process_manage wait (a background process)"));
        tools.shutdown().await;
    }
    let (_dir, tools) = powershell_tools();
    let seen = watch(&tools, "terminal", json!({"command": POWERSHELL_COUNT})).await;
    rows.push(seen.row("terminal, PowerShell host, a counting pipeline"));
    let seen = watch(&tools, "run_script", script("powershell", POWERSHELL_COUNT)).await;
    rows.push(seen.row("run_script, powershell"));
    let seen = watch(&tools, "run_script", script("python", PYTHON_COUNT)).await;
    rows.push(seen.row("run_script, python"));
    tools.shutdown().await;
    println!("\n{}", rows.join("\n"));
}

#[tokio::test]
async fn terminal_in_git_bash_streams_a_counting_loop() {
    let Some((_dir, tools)) = bash_tools() else {
        return;
    };
    let seen = watch(&tools, "terminal", json!({"command": BASH_COUNT})).await;
    assert!(seen.live(), "{}", seen.row("terminal bash"));
    tools.shutdown().await;
}

#[tokio::test]
async fn terminal_in_powershell_streams_a_counting_pipeline() {
    let (_dir, tools) = powershell_tools();
    let seen = watch(&tools, "terminal", json!({"command": POWERSHELL_COUNT})).await;
    assert!(seen.live(), "{}", seen.row("terminal powershell"));
    tools.shutdown().await;
}

#[tokio::test]
async fn terminal_streams_a_python_child_that_is_not_run_unbuffered() {
    let Some((_dir, tools)) = bash_tools() else {
        return;
    };
    let Some(uv) = uv() else {
        return;
    };
    let command = python_child(&uv);
    let seen = watch(&tools, "terminal", json!({"command": command})).await;
    assert!(seen.live(), "{}", seen.row("terminal python"));
    tools.shutdown().await;
}

#[tokio::test]
async fn run_script_streams_powershell() {
    let (_dir, tools) = powershell_tools();
    let seen = watch(&tools, "run_script", script("powershell", POWERSHELL_COUNT)).await;
    assert!(seen.live(), "{}", seen.row("run_script powershell"));
    // The result is whole, too.
    assert!(
        seen.out.value["output"]
            .as_str()
            .unwrap()
            .contains("line 4")
    );
    tools.shutdown().await;
}

#[tokio::test]
async fn run_script_streams_python() {
    let (_dir, tools) = powershell_tools();
    if uv().is_none() {
        return;
    }
    let seen = watch(&tools, "run_script", script("python", PYTHON_COUNT)).await;
    assert!(seen.live(), "{}", seen.row("run_script python"));
    tools.shutdown().await;
}

#[tokio::test]
async fn run_script_streams_bash() {
    let Some((_dir, tools)) = bash_tools() else {
        return;
    };
    let seen = watch(&tools, "run_script", script("bash", BASH_COUNT)).await;
    assert!(seen.live(), "{}", seen.row("run_script bash"));
    tools.shutdown().await;
}

const SECRET: &str = "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789";

/// Everything the relay carried, joined.
fn relayed(seen: &Seen) -> String {
    seen.events
        .iter()
        .map(|(_, tail)| tail.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn a_secret_a_script_prints_is_masked_in_the_relay_too() {
    let (_dir, tools) = powershell_tools();
    let code = format!("Write-Output 'key {SECRET}'\nStart-Sleep -Seconds 2\nWrite-Output done");
    let seen = watch(&tools, "run_script", script("powershell", &code)).await;
    let text = relayed(&seen);
    assert!(text.contains("key"), "nothing was relayed: {text:?}");
    assert!(
        !text.contains("abcdefghijklmnopqrstuvwxyz0123456789"),
        "{text}"
    );
    assert!(
        !seen.out.value["output"]
            .as_str()
            .unwrap()
            .contains("abcdefghijklmnopqrstuvwxyz0123456789")
    );
    tools.shutdown().await;
}

#[tokio::test]
async fn a_secret_the_terminal_prints_is_masked_in_the_relay_too() {
    let (_dir, tools) = powershell_tools();
    let command = format!("Write-Output 'key {SECRET}'; Start-Sleep -Seconds 2; Write-Output done");
    let seen = watch(&tools, "terminal", json!({"command": command})).await;
    let text = relayed(&seen);
    assert!(text.contains("key"), "nothing was relayed: {text:?}");
    assert!(
        !text.contains("abcdefghijklmnopqrstuvwxyz0123456789"),
        "{text}"
    );
    tools.shutdown().await;
}

/// A script that prints as fast as it can does not flood the channel: at most one event per
/// interval (and one at the start), and the tail stays small.
#[tokio::test]
async fn a_script_printing_as_fast_as_it_can_is_throttled() {
    let (_dir, tools) = powershell_tools();
    if uv().is_none() {
        return;
    }
    let code = "import sys, time\nstart = time.time()\nn = 0\nwhile time.time() - start < 3:\n    sys.stdout.write('a line of fast output %d\\n' % n)\n    n += 1\n";
    let seen = watch(&tools, "run_script", script("python", code)).await;
    let allowed = (seen.total.as_millis() / 500) as usize + 3;
    assert!(
        seen.events.len() <= allowed,
        "{} events in {:?}",
        seen.events.len(),
        seen.total
    );
    assert!(seen.events.len() >= 3, "{} events", seen.events.len());
    for (_, tail) in &seen.events {
        assert!(
            tail.chars().count() <= 4_096,
            "a tail of {} characters",
            tail.chars().count()
        );
    }
    tools.shutdown().await;
}

/// A line without its newline is shown after a moment (a prompt, a dot per step), and a
/// multi-byte character is never cut in two.
#[tokio::test]
async fn an_unfinished_line_is_relayed_after_a_moment_and_whole_characters() {
    let (_dir, tools) = powershell_tools();
    if uv().is_none() {
        return;
    }
    let code = "import sys, time\nsys.stdout.write('step one \\u00e9\\u00e8')\nsys.stdout.flush()\ntime.sleep(2)\nprint(' step two')\n";
    let seen = watch(&tools, "run_script", script("python", code)).await;
    let first = seen.events.first().expect("an event");
    assert!(
        first.1.contains("step one \u{e9}\u{e8}") && !first.1.contains("two"),
        "{first:?}"
    );
    assert!(first.0 < Duration::from_millis(1800), "{first:?}");
    assert!(!relayed(&seen).contains('\u{fffd}'));
    tools.shutdown().await;
}
