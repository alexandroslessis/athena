//! Tests of `process.rs`: the output's bounds, what a watched process tells and keeps, and Stop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use athena_agent::events::AgentEvent;
use athena_agent::operation::Emitter;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::tests::{TestBridge, tools_in, tools_with_bridge};
use crate::{ClarifyOutcome, ClarifyRequest, process_records};

/// A bridge that watches processes and keeps what it was told.
#[derive(Default)]
struct Watcher {
    told: Mutex<Vec<ProcessSnapshot>>,
}

#[async_trait]
impl UserBridge for Watcher {
    async fn clarify(&self, _session_id: &str, _request: ClarifyRequest) -> ClarifyOutcome {
        ClarifyOutcome::Undelivered
    }

    fn watches_processes(&self) -> bool {
        true
    }

    fn process_changed(&self, _session_id: &str, process: ProcessSnapshot) {
        self.told.lock().push(process);
    }
}

impl Watcher {
    fn of(&self, id: &str) -> Vec<ProcessSnapshot> {
        self.told
            .lock()
            .iter()
            .filter(|p| p.id == id)
            .cloned()
            .collect()
    }

    /// The process's last word, once it has ended.
    async fn end_of(&self, id: &str) -> ProcessSnapshot {
        let started = Instant::now();
        loop {
            if let Some(last) = self.of(id).pop()
                && last.state != ProcessState::Running
            {
                return last;
            }
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "it did not end"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn says(&self, id: &str, text: &str) {
        let started = Instant::now();
        while !self.of(id).iter().any(|p| p.tail.contains(text)) {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "never said {text}: {:?}",
                self.of(id)
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// `text` without Git Bash's own complaint: tests run side by side, and the first MSYS program
/// sets `/tmp` for all of them from its temporary folder, which may be gone again.
fn said(text: &str) -> String {
    text.lines()
        .filter(|line| !line.starts_with("bash.exe: warning"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn watched() -> Option<(athena_testdir::TestDir, SessionTools, Arc<Watcher>)> {
    let watcher = Arc::new(Watcher::default());
    let (dir, tools) = tools_with_bridge(watcher.clone());
    matches!(tools.shell.kind(), ShellKind::GitBash(_)).then_some((dir, tools, watcher))
}

async fn start(tools: &SessionTools, command: &str, call: &str) -> String {
    let started = spawn(tools, command, None, false, Some(call)).await;
    started.value["session_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{:?}", started.value))
        .to_string()
}

async fn manage(tools: &SessionTools, args: Value) -> Value {
    process_manage(tools, args, None).await.value
}

/// Whether a Windows process with this id is still there.
fn alive(pid: u32) -> bool {
    let listed = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
}

/// The numbers of the lines `pid <n>` a command printed.
fn pids(tail: &str) -> Vec<u32> {
    tail.lines()
        .filter_map(|line| line.strip_prefix("pid ")?.trim().parse().ok())
        .collect()
}

#[tokio::test]
async fn background_process_lifecycle() {
    let (_dir, tools) = tools_in();
    if !matches!(tools.shell.kind(), ShellKind::GitBash(_)) {
        return;
    }
    let started = crate::shell::terminal(
        &tools,
        json!({"command": "echo one; sleep 1; echo two", "background": true}),
        None,
    )
    .await;
    let id = started.value["session_id"].as_str().unwrap().to_string();

    let waited = manage(
        &tools,
        json!({"action": "wait", "session_id": &id[5..9], "timeout": 20}),
    )
    .await;
    assert_eq!(waited["status"], "exited", "{waited:?}");
    assert_eq!(waited["exit_code"], 0);
    assert_eq!(waited["new_output"], "one\ntwo");

    let log = manage(&tools, json!({"action": "log", "session_id": id})).await;
    assert_eq!(log["output"], "one\ntwo");
}

#[tokio::test]
async fn stdin_submit_and_kill() {
    let (_dir, tools) = tools_in();
    if !matches!(tools.shell.kind(), ShellKind::GitBash(_)) {
        return;
    }
    let started = crate::shell::terminal(
        &tools,
        json!({"command": "read line; echo got:$line; sleep 60", "background": true}),
        None,
    )
    .await;
    let id = started.value["session_id"].as_str().unwrap().to_string();
    manage(
        &tools,
        json!({"action": "submit", "session_id": id, "data": "hi"}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let polled = manage(&tools, json!({"action": "poll", "session_id": id})).await;
    assert_eq!(polled["new_output"], "got:hi");
    let killed = manage(&tools, json!({"action": "kill", "session_id": id})).await;
    assert_eq!(killed["status"], "exited");
}

/// A thread's tools (their results wait for the agent) and who is told; `None` without Git Bash.
fn with_results() -> Option<(athena_testdir::TestDir, SessionTools, Arc<TestBridge>)> {
    let bridge = Arc::new(TestBridge::default());
    let (dir, tools) = tools_with_bridge(bridge.clone());
    let results = BackgroundResults::new(&tools.data_dir, "ses_test");
    let bash = matches!(tools.shell.kind(), ShellKind::GitBash(_));
    bash.then(|| (dir, tools.with_results(results), bridge))
}

async fn start_with(tools: &SessionTools, command: &str, notify: bool) -> Value {
    crate::shell::terminal(
        tools,
        json!({"command": command, "background": true, "notify": notify}),
        None,
    )
    .await
    .value
}

/// The jobs the bridge was told of, once there are `count`.
async fn finished(bridge: &TestBridge, count: usize) -> Vec<FinishedJob> {
    for _ in 0..300 {
        if bridge.finished.lock().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let jobs = bridge.finished.lock().clone();
    assert_eq!(jobs.len(), count, "{jobs:?}");
    jobs
}

#[tokio::test]
async fn a_process_with_notify_leaves_its_result_for_the_agent() {
    let Some((_dir, tools, bridge)) = with_results() else {
        return;
    };
    let started = start_with(&tools, "echo done; exit 4", true).await;
    assert_eq!(started["notify"], true);
    let jobs = finished(&bridge, 1).await;
    let job = &jobs[0];
    assert_eq!(job.id, started["session_id"].as_str().unwrap());
    assert_eq!((job.end, job.name.as_str()), (JobEnd::Failed, "echo done; exit 4"));
    assert_eq!(said(&job.text), "Exit code: 4\nLast output:\ndone");
    // It waited before the bridge heard of it, and does until the agent has it.
    assert_eq!(tools.background_results().unwrap().waiting(), jobs);

    // One without `notify` is the agent's to ask for.
    let quiet = start_with(&tools, "echo quiet", false).await;
    assert_eq!(quiet["notify"], false);
    let stopped = start_with(&tools, "sleep 60", true).await;
    let id = stopped["session_id"].as_str().unwrap();
    tools.kill_process(id).await;
    let jobs = finished(&bridge, 2).await;
    assert_eq!((jobs[1].id.as_str(), jobs[1].end), (id, JobEnd::Stopped));
    assert!(!jobs[1].wakes());
}

/// A closed thread's processes are ended with it, which is not their result: the agent is told
/// that they were cut off.
#[tokio::test]
async fn a_process_of_a_closed_thread_is_told_as_cut_off() {
    let Some((_dir, tools, bridge)) = with_results() else {
        return;
    };
    let started = start_with(&tools, "sleep 60", true).await;
    let results = tools.background_results().unwrap().clone();
    let began = Instant::now();
    let running = |results: &BackgroundResults| {
        // The marker is there and held open: the job runs.
        results.waiting().is_empty() && tools.processes.running() == 1
    };
    assert!(running(&results));
    tokio::time::sleep(Duration::from_millis(300)).await;
    tools.shutdown().await;
    let left = loop {
        if let Some(job) = results.waiting().pop() {
            break job;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "never told");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(left.id, started["session_id"].as_str().unwrap());
    assert_eq!(left.end, JobEnd::Closed);
    assert!(bridge.finished.lock().is_empty(), "nobody is to be woken");
}

#[tokio::test]
async fn notify_in_a_subagent_says_that_it_has_no_effect() {
    let (_dir, tools) = tools_in();
    if !matches!(tools.shell.kind(), ShellKind::GitBash(_)) {
        return;
    }
    let started = start_with(&tools, "echo done", true).await;
    assert_eq!(started["notify"], false);
    assert!(started["hint"].as_str().unwrap().contains("no effect in a subagent"));
}

#[tokio::test]
async fn a_process_that_prints_is_told_as_it_goes_and_at_its_end() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    let began = Instant::now();
    let id = start(
        &tools,
        "echo one; sleep 1.5; echo two; sleep 1.5; echo three; exit 3",
        "call_1",
    )
    .await;
    let last = watcher.end_of(&id).await;
    assert_eq!(last.state, ProcessState::Exited { code: Some(3) });
    assert_eq!(said(&last.tail), "one\ntwo\nthree");
    assert!(last.lines >= 3, "{}", last.lines);
    assert_eq!(last.call_id.as_deref(), Some("call_1"));
    assert!(last.ended_ms.is_some_and(|at| at >= last.started_ms));

    let told = watcher.of(&id);
    assert_eq!(told[0].state, ProcessState::Running);
    assert!(
        told.iter()
            .any(|p| p.state == ProcessState::Running && said(&p.tail) == "one"),
        "the output came while it ran: {told:?}"
    );
    assert!(told.windows(2).all(|w| w[0].seq < w[1].seq), "{told:?}");
    // At most one in half a second, and the first and last.
    let most = began.elapsed().as_millis() / RELAY_INTERVAL.as_millis() + 3;
    assert!(
        (told.len() as u128) <= most,
        "{} in {:?}",
        told.len(),
        began.elapsed()
    );

    // The record says the same, once written.
    let data = tools.data_dir.clone();
    for _ in 0..200 {
        let kept = process_records::read(&data, "ses_test");
        if kept.first().is_some_and(|p| p.seq == last.seq) {
            assert_eq!(kept, [last]);
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{:?}", process_records::read(&data, "ses_test"));
}

#[tokio::test]
async fn a_process_that_exits_at_once_is_told_and_kept() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    let id = start(&tools, "exit 0", "c").await;
    let last = watcher.end_of(&id).await;
    assert_eq!(last.state, ProcessState::Exited { code: Some(0) });
    assert_eq!(said(&last.tail), "");
    for _ in 0..200 {
        let kept = process_records::read(&tools.data_dir, "ses_test");
        if kept.first().is_some_and(|p| p.state == last.state) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the end was not written");
}

#[tokio::test]
async fn a_bridge_that_does_not_watch_is_told_nothing_and_nothing_is_kept() {
    let bridge = Arc::new(TestBridge::default());
    let (_dir, tools) = tools_with_bridge(bridge);
    if !matches!(tools.shell.kind(), ShellKind::GitBash(_)) {
        return;
    }
    let id = start(&tools, "echo hi", "c").await;
    manage(
        &tools,
        json!({"action": "wait", "session_id": id, "timeout": 30}),
    )
    .await;
    assert!(!tools.data_dir.join("processes").exists());
    // Its state can still be asked for.
    let asked = tools.process_snapshots();
    assert_eq!(said(&asked[0].tail), "hi");
    assert_eq!(asked[0].state, ProcessState::Exited { code: Some(0) });
}

/// The review focus: a process that never stops printing holds a bounded amount of it, whether
/// it prints lines or one line without an end.
#[tokio::test]
async fn a_flood_is_held_bounded() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    let line = "x".repeat(300);
    let began = Instant::now();
    let lines = start(&tools, &format!("yes {line} | head -n 100000"), "lines").await;
    let last = watcher.end_of(&lines).await;
    assert_eq!(last.state, ProcessState::Exited { code: Some(0) });
    assert!((100_000..=100_001).contains(&last.lines), "{}", last.lines);
    assert!(
        last.tail.len() <= SNAPSHOT_TAIL_CHARS,
        "{}",
        last.tail.len()
    );
    let most = began.elapsed().as_millis() / RELAY_INTERVAL.as_millis() + 3;
    assert!((watcher.of(&lines).len() as u128) <= most);
    {
        let process = tools.processes.find(&lines).unwrap();
        let output = process.output.lock();
        assert!(output.lines.len() <= MAX_BUFFERED_LINES);
        assert!(output.bytes <= MAX_BUFFERED_BYTES, "{}", output.bytes);
        assert_eq!(
            output.bytes,
            output.lines.iter().map(String::len).sum::<usize>()
        );
    }

    // Twenty megabytes and no line break.
    let one = start(&tools, "head -c 20000000 /dev/zero | tr '\\0' a", "one").await;
    let last = watcher.end_of(&one).await;
    assert!(last.lines <= 2, "{}", last.lines);
    let tail = said(&last.tail);
    assert!(tail.ends_with("a…"), "{tail:.200}");
    assert!(tail.chars().count() <= MAX_LINE_CHARS + 1);
    let process = tools.processes.find(&one).unwrap();
    let output = process.output.lock();
    assert!(output.bytes <= MAX_LINE_BYTES + 200, "{}", output.bytes);
}

/// The review focus: Stop leaves nothing the process started, not even a program whose output
/// went elsewhere, or one a shell that already ended had left behind.
#[tokio::test]
async fn stop_ends_everything_the_process_started() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    let tree = "sleep 77 & echo pid $(cat /proc/$!/winpid); \
                sleep 78 > /dev/null 2>&1 & echo pid $(cat /proc/$!/winpid); echo ready; wait";
    // Its shell ends; the program it left holds its output, so it still runs.
    let orphan = "sleep 79 & echo pid $(cat /proc/$!/winpid); echo ready";
    for command in [tree, orphan] {
        let id = start(&tools, command, "c").await;
        watcher.says(&id, "ready").await;
        let started = pids(&watcher.of(&id).last().unwrap().tail);
        assert!(!started.is_empty());
        assert!(started.iter().all(|&pid| alive(pid)), "{started:?}");
        let process = tools.processes.find(&id).unwrap();
        assert!(process.tree.active() > started.len() as u32 - 1);
        assert_eq!(watcher.of(&id).last().unwrap().state, ProcessState::Running);

        let killed = manage(&tools, json!({"action": "kill", "session_id": id})).await;
        assert_eq!(killed["status"], "exited", "{killed:?}");
        assert_eq!(watcher.end_of(&id).await.state, ProcessState::Stopped);
        assert_eq!(process.tree.active(), 0);
        assert!(
            started.iter().all(|&pid| !alive(pid)),
            "{started:?} still run"
        );
    }

    // A shell that ended leaving a program with its output elsewhere: it reads as ended, and
    // closing the thread (Stop all) still ends what it left.
    let id = start(
        &tools,
        "sleep 80 > /dev/null 2>&1 & echo pid $(cat /proc/$!/winpid)",
        "c",
    )
    .await;
    let last = watcher.end_of(&id).await;
    assert_eq!(last.state, ProcessState::Exited { code: Some(0) });
    let left = pids(&last.tail);
    assert!(left.iter().all(|&pid| alive(pid)), "{left:?}");
    tools.shutdown().await;
    let started = Instant::now();
    while left.iter().any(|&pid| alive(pid)) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{left:?} still run"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A turn stopped while a command is being started drops the call at any of its waits: a process
/// that was started by then is still told of and kept to its end.
#[tokio::test]
async fn a_process_whose_call_was_dropped_is_still_watched() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    for polls in 1..40 {
        let mut call = Box::pin(spawn(&tools, "echo hi", None, false, Some("c")));
        let mut left = polls;
        let over = std::future::poll_fn(|cx| {
            if call.as_mut().poll(cx).is_ready() {
                return std::task::Poll::Ready(true);
            }
            left -= 1;
            match left {
                0 => std::task::Poll::Ready(false),
                _ => std::task::Poll::Pending,
            }
        })
        .await;
        drop(call);
        if over {
            break;
        }
    }
    let started = tools.process_snapshots();
    assert!(started.len() > 1, "one was dropped after its start: {started:?}");
    for process in started {
        let last = watcher.end_of(&process.id).await;
        assert_eq!(last.state, ProcessState::Exited { code: Some(0) });
        assert_eq!(watcher.of(&process.id)[0].state, ProcessState::Running);
    }
}

#[tokio::test]
async fn only_the_newest_ended_processes_keep_their_whole_output() {
    let Some((_dir, tools, watcher)) = watched() else {
        return;
    };
    let mut ids = Vec::new();
    for _ in 0..ENDED_WHOLE + 2 {
        let id = start(&tools, "seq 1 1000", "c").await;
        watcher.end_of(&id).await;
        ids.push(id);
    }
    tools.processes.trim_ended();
    let held = |id: &String| tools.processes.find(id).unwrap().output.lock().lines.len();
    assert!(ids[..2].iter().all(|id| held(id) == STATUS_TAIL_LINES));
    assert!(ids[2..].iter().all(|id| held(id) >= 1000));
    // Its end is what is left, under the numbers the lines had.
    let log = manage(
        &tools,
        json!({"action": "log", "session_id": ids[0], "limit": 2}),
    )
    .await;
    assert_eq!(log["output"], "999\n1000", "{log}");
    assert!(log["output_lines"].as_u64().unwrap() >= 1000);
}

#[tokio::test]
async fn each_thread_stops_only_its_own_processes() {
    let (Some((_a, one, first)), Some((_b, two, second))) = (watched(), watched()) else {
        return;
    };
    let a = start(&one, "echo a; sleep 60", "c").await;
    let b = start(&two, "echo b; sleep 60", "c").await;
    first.says(&a, "a").await;
    second.says(&b, "b").await;
    assert_eq!(one.process_snapshots().len(), 1);
    assert!(manage(&one, json!({"action": "kill", "session_id": b})).await["error"].is_string());
    assert_eq!(one.kill_all_processes().await, 1);
    assert_eq!(first.end_of(&a).await.state, ProcessState::Stopped);
    assert_eq!(two.process_snapshots()[0].state, ProcessState::Running);
    assert_eq!(two.kill_all_processes().await, 1);
    second.end_of(&b).await;
}

#[tokio::test]
async fn a_wait_shows_what_the_process_prints_meanwhile() {
    let (_dir, tools) = tools_in();
    if !matches!(tools.shell.kind(), ShellKind::GitBash(_)) {
        return;
    }
    let id = start(&tools, "sleep 1; echo b; sleep 1.5; echo c; sleep 1", "c").await;
    let (tx, mut events) = mpsc::unbounded_channel();
    let emit = Emitter::new(tx, CancellationToken::new());
    let waited = process_manage(
        &tools,
        json!({"action": "wait", "session_id": id, "timeout": 30}),
        Some(("wait_1", &emit)),
    )
    .await
    .value;
    assert_eq!(said(waited["new_output"].as_str().unwrap()), "b\nc");
    let relayed: Vec<String> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            AgentEvent::ToolProgress {
                tool_call_id,
                name,
                message,
                ..
            } => {
                assert_eq!(
                    (tool_call_id.as_str(), name.as_str()),
                    ("wait_1", "process_manage")
                );
                Some(message)
            }
            _ => None,
        })
        .collect();
    // A message that was only Git Bash's complaint says nothing.
    let relayed: Vec<String> = relayed
        .iter()
        .map(|m| said(m))
        .filter(|m| !m.is_empty())
        .collect();
    assert_eq!(
        relayed.first().map(String::as_str),
        Some("b"),
        "{relayed:?}"
    );
    assert_eq!(
        relayed.last().map(String::as_str),
        Some("b\nc"),
        "{relayed:?}"
    );
}

#[test]
fn rolling_buffer_drops_the_oldest_lines() {
    let mut buffer = OutputBuffer::default();
    for n in 0..MAX_BUFFERED_LINES + 10 {
        buffer.push(n.to_string());
    }
    let (lines, next, skipped) = buffer.since(0);
    assert!(skipped);
    assert_eq!(lines.first().unwrap(), "10");
    assert_eq!(next, MAX_BUFFERED_LINES + 10);

    // And by size: long lines are held to two megabytes, the newest one always.
    let mut buffer = OutputBuffer::default();
    for n in 0..1_000 {
        buffer.push(format!("{n:05}{}", "y".repeat(10_000)));
    }
    assert!(buffer.bytes <= MAX_BUFFERED_BYTES);
    assert_eq!(buffer.total, 1_000);
    assert!(buffer.range(999, 1)[0].starts_with("00999"));
    let mut huge = OutputBuffer::default();
    huge.push("z".repeat(MAX_BUFFERED_BYTES + 1));
    assert_eq!(huge.lines.len(), 1);
}

#[test]
fn lines_are_split_as_they_come() {
    let mut lines = LineSplitter::default();
    let mut done = Vec::new();
    for chunk in [
        "a\r\nb\r", "\r\nhalf", " a line", "\n", "10%\r", "20%\r30%", "\ntail",
    ] {
        lines.push(chunk.as_bytes(), &mut done);
    }
    assert_eq!(done, ["a", "b", "half a line", "30%"]);
    assert_eq!(lines.unfinished(), "tail");

    let mut long = LineSplitter::default();
    let mut done = Vec::new();
    for _ in 0..100 {
        long.push(&[b'q'; 1_000], &mut done);
    }
    assert!(long.line.len() <= MAX_LINE_BYTES);
    long.push(b"\nnext\n", &mut done);
    assert_eq!(done[0].chars().count(), MAX_LINE_CHARS + 1);
    assert!(done[0].ends_with('…'));
    assert_eq!(done[1], "next");
}

#[test]
fn the_tail_holds_the_newest_lines() {
    let mut buffer = OutputBuffer::default();
    for n in 1..=5 {
        buffer.push(format!("line {n}"));
    }
    buffer.partial = [String::new(), "and".into()];
    assert_eq!(buffer.tail(3, 1_000), "line 4\nline 5\nand");
    assert_eq!(buffer.tail(100, 12), "line 5\nand");
    // A newest line longer than the whole allowance keeps its end.
    buffer.partial = [String::new(), "é".repeat(50)];
    assert_eq!(buffer.tail(100, 10), "é".repeat(10));
}

#[test]
fn a_cut_after_masking_starts_at_a_line() {
    assert_eq!(newest("one\ntwo\nthree", 100, 100), "one\ntwo\nthree");
    assert_eq!(newest("one\ntwo\nthree", 100, 10), "two\nthree");
    assert_eq!(newest("one\ntwo\nthree", 100, 9), "two\nthree");
    assert_eq!(newest("one\ntwo\nthree", 100, 8), "three");
    assert_eq!(newest("one\ntwo\nthree", 2, 100), "two\nthree");
    assert_eq!(newest("ééééé", 100, 3), "ééé");
    assert_eq!(newest("", 100, 3), "");
}

#[test]
fn a_wait_copies_only_the_end_of_a_flood() {
    let mut buffer = OutputBuffer::default();
    for n in 0..1_000 {
        buffer.push(format!("{n:04}"));
    }
    let (text, bytes, next) = buffer.newest_since(0, 12);
    assert_eq!(
        (text.as_str(), bytes, next),
        ("0997\n0998\n0999\n", 5_000, 1_000)
    );
    let (text, bytes, next) = buffer.newest_since(998, 1_000);
    assert_eq!((text.as_str(), bytes, next), ("0998\n0999\n", 10, 1_000));
    assert_eq!(buffer.newest_since(1_000, 12), (String::new(), 0, 1_000));
}

#[test]
fn a_snapshot_keeps_its_shape_in_a_file() {
    let exited = ProcessSnapshot {
        id: "proc_1".into(),
        call_id: None,
        command: "x".into(),
        cwd: "C:/".into(),
        started_ms: 1,
        ended_ms: Some(2),
        state: ProcessState::Exited { code: None },
        tail: String::new(),
        lines: 0,
        seq: 1,
    };
    let text = serde_json::to_string(&exited).unwrap();
    assert!(text.contains("\"state\":\"exited\""), "{text}");
    assert_eq!(
        serde_json::from_str::<ProcessSnapshot>(&text).unwrap(),
        exited
    );
    for state in [
        ProcessState::Running,
        ProcessState::Stopped,
        ProcessState::Closed,
    ] {
        let record = ProcessSnapshot {
            state,
            ..exited.clone()
        };
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(
            serde_json::from_str::<ProcessSnapshot>(&text).unwrap(),
            record
        );
    }
}
