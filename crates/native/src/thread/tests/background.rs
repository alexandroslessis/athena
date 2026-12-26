//! Background commands in the thread (CP11.24): the card that goes on after its call, its Stop
//! and its end; a card read back after a restart; a `process_manage` card; a folded run; and the
//! line under the conversation with its jump.

use std::sync::Arc;

use athena_core::CoreEvent;
use athena_core::delegation::{ProcessSnapshot, ProcessState};
use serde_json::json;

use super::*;
use crate::model::backend::ComposerOp;
use crate::thread::tools::{Status, ToolKind};
use crate::thread::work::ToolEntry;

fn snapshot(
    id: &str,
    call: &str,
    command: &str,
    state: ProcessState,
    tail: &str,
    seq: u64,
) -> ProcessSnapshot {
    ProcessSnapshot {
        id: id.into(),
        call_id: Some(call.into()),
        command: command.into(),
        cwd: "C:/work".into(),
        started_ms: NOW_MS - 12_000,
        ended_ms: (state != ProcessState::Running).then_some(NOW_MS),
        state,
        tail: tail.into(),
        lines: tail.lines().count() as u64,
        seq,
    }
}

fn running(tail: &str, seq: u64) -> ProcessSnapshot {
    snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Running,
        tail,
        seq,
    )
}

fn changed(process: ProcessSnapshot) -> CoreEvent {
    CoreEvent::ProcessChanged {
        session_id: "s".into(),
        process: Arc::new(process),
    }
}

fn started(id: &str, name: &str, args: serde_json::Value) -> CoreEvent {
    CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: name.into(),
        args,
    }
}

fn completed(id: &str, name: &str, result: serde_json::Value) -> CoreEvent {
    CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: id.into(),
        name: name.into(),
        text: result.to_string(),
        is_error: false,
    }
}

fn background_args(command: &str) -> serde_json::Value {
    json!({"command": command, "background": true})
}

fn background_result(process: &str) -> serde_json::Value {
    json!({"session_id": process, "status": "running", "cwd": "C:/work", "notify": false})
}

/// A rig over `items`, the core knowing `processes` of the thread.
fn rig_with(items: Vec<HistoryItem>, processes: Vec<ProcessSnapshot>, page: usize) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
    let backend = FixtureBackend::new(fixture::snapshot());
    backend.set_history("s", items);
    backend.set_background_processes("s", processes);
    let model = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| ThreadModel::with_page_size("s", backend, page, cx).with_clock(|| NOW_MS))
        })
    };
    let root = model.clone();
    let window = open_window(&mut cx, size(px(800.), px(600.)), move |window, cx| {
        cx.new(|cx| ThreadView::new(root, None, window, cx))
    });
    let view = cx.update(|cx| window.entity(cx).expect("the thread view"));
    let mut rig = Rig {
        cx,
        view,
        window: window.into(),
        backend,
        model,
    };
    rig.settle();
    rig
}

fn empty() -> Rig {
    rig_with(Vec::new(), Vec::new(), PAGE)
}

/// The entry of the call `call`, and its row's key.
fn entry<R>(rig: &mut Rig, call: &str, f: impl FnOnce(u64, &ToolEntry) -> R) -> R {
    rig.read(|m, _| {
        let (row, entry) = m
            .rows()
            .iter()
            .find_map(|row| match &row.kind {
                RowKind::Work(group) => {
                    let entry = group.entries.iter().find(|e| e.call_id == call)?;
                    Some((row.key, entry))
                }
                _ => None,
            })
            .expect("the call");
        f(row, entry)
    })
}

fn name(rig: &mut Rig, part: &str, call: &str) -> String {
    let key = entry(rig, call, |_, e| e.key);
    format!("{part}:{key}")
}

fn there(rig: &mut Rig, part: &str, call: &str) -> bool {
    let name = name(rig, part, call);
    rig.layout().get(&name).is_ok()
}

fn press(rig: &mut Rig, part: &str, call: &str) {
    let name = name(rig, part, call);
    rig.click(&name);
}

fn text(rig: &mut Rig, call: &str) -> String {
    entry(rig, call, |_, e| e.card.plain_text())
}

fn kills(rig: &Rig) -> usize {
    rig.backend
        .composer_ops()
        .iter()
        .filter(|op| matches!(op, ComposerOp::KillProcess { .. }))
        .count()
}

/// A rig with one background command running, its call over and its card as it comes: folded.
fn dev_server() -> Rig {
    let mut rig = empty();
    rig.emit(started("c1", "terminal", background_args("npm run dev")));
    rig.emit(changed(running("", 1)));
    rig.emit(completed("c1", "terminal", background_result("proc_1")));
    rig
}

/// The same with the card opened by a click.
fn opened_dev_server() -> Rig {
    let mut rig = dev_server();
    press(&mut rig, "entry-head", "c1");
    rig
}

/// From the call's start to the command's end the card is one line; only a click unfolds it, and
/// what the user opened stays open.
#[core::prelude::v1::test]
fn a_background_commands_card_stays_folded_until_it_is_clicked() {
    let mut rig = empty();
    let folded = |rig: &mut Rig| {
        assert!(!entry(rig, "c1", |_, e| e.shown_open()));
        assert!(there(rig, "entry-head", "c1") && !there(rig, "entry-body", "c1"));
    };
    rig.emit(started("c1", "terminal", background_args("npm run dev")));
    folded(&mut rig);
    rig.emit(changed(running("starting", 1)));
    folded(&mut rig);
    rig.emit(completed("c1", "terminal", background_result("proc_1")));
    rig.emit(changed(running("listening on 5173", 2)));
    folded(&mut rig);
    assert!(there(&mut rig, "process-state", "c1"), "its line says that it runs");
    press(&mut rig, "entry-head", "c1");
    assert!(there(&mut rig, "entry-body", "c1") && there(&mut rig, "process-stop", "c1"));
    rig.emit(changed(snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Exited { code: Some(0) },
        "bye",
        3,
    )));
    assert!(there(&mut rig, "entry-body", "c1"), "opened by the user: open after its end");
}

/// A command that is not in the background still opens by itself on its output.
#[core::prelude::v1::test]
fn a_command_the_agent_waits_for_still_opens_by_itself() {
    let mut rig = empty();
    rig.emit(started("c1", "terminal", json!({"command": "cargo build"})));
    assert!(there(&mut rig, "entry-body", "c1"));
}

#[core::prelude::v1::test]
fn the_card_goes_on_after_its_call_with_the_output_as_it_comes() {
    let mut rig = dev_server();
    let (status, live, open, label) = entry(&mut rig, "c1", |_, e| {
        (
            e.card.status,
            e.card.is_live(),
            e.shown_open(),
            e.card.process_label(),
        )
    });
    assert_eq!(
        (status, live, open, label),
        (Status::Done, true, false, Some("Running in background"))
    );
    press(&mut rig, "entry-head", "c1");
    assert!(there(&mut rig, "process-state", "c1") && there(&mut rig, "process-stop", "c1"));
    assert!(rig.read(|m, _| m.counting()), "its time counts");

    let before = entry(&mut rig, "c1", |_, e| e.card.live_rows());
    rig.emit(changed(running("listening on 5173\nready", 2)));
    assert!(text(&mut rig, "c1").contains("listening on 5173"));
    assert!(entry(&mut rig, "c1", |_, e| e.card.live_rows()) > before);
    // The note under the output says the state and, when lines were dropped, how many there were.
    let mut many = running("the last line", 3);
    many.lines = 4000;
    rig.emit(changed(many));
    let note = entry(&mut rig, "c1", |_, e| e.card.shown_note().unwrap());
    assert!(note.contains("Running in the background."), "{note}");
    assert!(note.contains("newest of 4000 lines"), "{note}");
    // Older news changes nothing.
    rig.emit(changed(running("listening on 5173", 2)));
    assert!(!text(&mut rig, "c1").contains("5173"));
}

#[core::prelude::v1::test]
fn stop_on_the_card_asks_the_core_once_and_says_so_until_it_ends() {
    let mut rig = opened_dev_server();
    press(&mut rig, "process-stop", "c1");
    assert_eq!(kills(&rig), 1);
    assert!(rig.read(|m, _| m.is_stopping("proc_1")));
    press(&mut rig, "process-stop", "c1");
    assert_eq!(kills(&rig), 1, "a button being waited for does nothing");

    rig.emit(changed(snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Stopped,
        "bye",
        2,
    )));
    let (live, open, label, exit) = entry(&mut rig, "c1", |_, e| {
        (
            e.card.is_live(),
            e.shown_open(),
            e.card.process_label(),
            e.card.shown_exit(),
        )
    });
    assert_eq!(
        (live, open, label, exit),
        (false, true, Some("Stopped"), None)
    );
    assert!(!rig.read(|m, _| m.counting() || m.is_stopping("proc_1")));
    assert!(there(&mut rig, "process-state", "c1") && !there(&mut rig, "process-stop", "c1"));
    // Still open: its last output, and no Stop.
    assert!(there(&mut rig, "command-text", "c1"));
    assert!(text(&mut rig, "c1").contains("bye"));
}

#[core::prelude::v1::test]
fn at_the_end_the_card_shows_the_exit_code_and_how_long_it_ran() {
    let mut rig = dev_server();
    rig.emit(changed(snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Exited { code: Some(3) },
        "failed to bind",
        2,
    )));
    let (label, exit, time) = entry(&mut rig, "c1", |_, e| {
        (
            e.card.process_label(),
            e.card.shown_exit(),
            e.card.shown_duration(NOW_MS + 60_000),
        )
    });
    assert_eq!((label, exit, time), (None, Some(3), Some(12_000)));
    assert!(there(&mut rig, "exit-code", "c1") && !there(&mut rig, "process-state", "c1"));
    assert!(
        !there(&mut rig, "command-text", "c1"),
        "nobody opened it"
    );
}

#[core::prelude::v1::test]
fn a_card_the_user_closed_stays_closed_while_it_runs() {
    let mut rig = opened_dev_server();
    press(&mut rig, "entry-head", "c1");
    assert!(!there(&mut rig, "command-text", "c1"));
    rig.emit(changed(running("more", 2)));
    assert!(!there(&mut rig, "command-text", "c1"));
    press(&mut rig, "entry-head", "c1");
    assert!(there(&mut rig, "process-stop", "c1"));
}

#[core::prelude::v1::test]
fn after_a_restart_the_card_shows_the_last_output_and_says_athena_closed() {
    let items = vec![
        HistoryItem::User {
            text: "run it".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 20_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Tool {
            id: "c1".into(),
            name: "terminal".into(),
            args: background_args("npm run dev"),
            result: Some(background_result("proc_1").to_string()),
            is_error: false,
            at_ms: NOW_MS - 12_000,
        },
    ];
    let mut kept = snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Closed,
        "the last words",
        4,
    );
    kept.ended_ms = None;
    let mut rig = rig_with(items, vec![kept], PAGE);
    let (label, time, live) = entry(&mut rig, "c1", |_, e| {
        (
            e.card.process_label(),
            e.card.shown_duration(NOW_MS),
            e.card.is_live(),
        )
    });
    assert_eq!(
        (label, time, live),
        (Some("Ended when Athena closed"), None, false)
    );
    assert!(!rig.read(|m, _| m.counting()));
    press(&mut rig, "entry-head", "c1");
    assert!(text(&mut rig, "c1").contains("the last words"));
    assert!(!there(&mut rig, "process-stop", "c1"));
    let note = entry(&mut rig, "c1", |_, e| e.card.shown_note().unwrap());
    assert!(note.starts_with("Ended when Athena closed."), "{note}");
}

#[core::prelude::v1::test]
fn a_call_that_looks_at_a_process_reads_as_its_command() {
    let mut rig = empty();
    rig.emit(started(
        "w",
        "process_manage",
        json!({"action": "wait", "session_id": "proc_1", "timeout": 30}),
    ));
    let (kind, title) = entry(&mut rig, "w", |_, e| (e.card.kind, e.card.title.clone()));
    assert_eq!(
        (kind, title.as_str()),
        (ToolKind::Command, "Wait for proc_1")
    );
    // The wait relays what the process prints while it waits.
    rig.emit(CoreEvent::ToolProgress {
        session_id: "s".into(),
        tool_id: "w".into(),
        name: "process_manage".into(),
        progress: 0.,
        message: "compiling".into(),
    });
    assert!(there(&mut rig, "entry-title", "w"));
    assert!(text(&mut rig, "w").contains("compiling"));
    rig.emit(completed(
        "w",
        "process_manage",
        json!({"session_id": "proc_1", "command": "cargo build", "status": "exited",
               "exit_code": 101, "new_output": "compiling\nerror: no"}),
    ));
    let (title, exit) = entry(&mut rig, "w", |_, e| {
        (e.card.title.clone(), e.card.exit_code)
    });
    assert_eq!((title.as_str(), exit), ("Wait for cargo build", Some(101)));
    let text = text(&mut rig, "w");
    assert!(
        text.contains("cargo build") && text.contains("error: no"),
        "{text}"
    );
    // It started nothing: no process of its own.
    assert!(entry(&mut rig, "w", |_, e| e.card.process_id.is_none()));

    // Other actions stay what they were.
    rig.emit(started("l", "process_manage", json!({"action": "list"})));
    assert_eq!(entry(&mut rig, "l", |_, e| e.card.kind), ToolKind::Generic);
}

#[core::prelude::v1::test]
fn a_folded_run_keeps_the_running_command_on_screen() {
    let mut rig = dev_server();
    rig.emit(started("r", "read_file", json!({"path": "a.rs"})));
    rig.emit(completed(
        "r",
        "read_file",
        json!({"content": "1|a", "total_lines": 1}),
    ));
    // Two calls: folded under "Worked", with the one that still runs under the header.
    let row = entry(&mut rig, "c1", |row, _| row);
    let header = format!("work:{row}");
    assert!(rig.layout().get(&header).is_ok());
    assert!(there(&mut rig, "process-state", "c1"));
    assert!(!there(&mut rig, "entry-head", "r"));
    rig.emit(changed(snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Stopped,
        "",
        2,
    )));
    assert!(!there(&mut rig, "entry-head", "c1"));
}

#[core::prelude::v1::test]
fn another_threads_process_is_not_listed() {
    let mut rig = empty();
    let mut other = running("elsewhere", 1);
    other.id = "proc_9".into();
    rig.emit(CoreEvent::ProcessChanged {
        session_id: "another".into(),
        process: Arc::new(other),
    });
    assert!(rig.read(|m, _| m.processes().is_empty() && !m.counting()));
}

/// A provider may name every call `call_0`: another command's news does not land on a card that
/// waits for its own.
#[core::prelude::v1::test]
fn a_call_id_used_again_does_not_show_another_commands_process() {
    let mut rig = dev_server();
    rig.emit(changed(running("ready", 40)));
    rig.emit(CoreEvent::TextDelta {
        session_id: "s".into(),
        text: "And the build.".into(),
    });
    rig.emit(started("c1", "terminal", background_args("cargo build")));
    rig.emit(changed(running("still the server", 41)));
    let cards = |rig: &mut Rig| {
        rig.read(|m, _| {
            m.rows()
                .iter()
                .filter_map(|row| match &row.kind {
                    RowKind::Work(group) => Some(&group.entries),
                    _ => None,
                })
                .flatten()
                .map(|e| e.card.process.as_ref().map(|p| p.id.clone()))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(cards(&mut rig), [Some("proc_1".into()), None]);
    let build = |seq| {
        snapshot(
            "proc_2",
            "c1",
            "cargo build",
            ProcessState::Running,
            "compiling",
            seq,
        )
    };
    rig.emit(changed(build(1)));
    rig.emit(completed("c1", "terminal", background_result("proc_2")));
    rig.emit(changed(build(2)));
    assert_eq!(
        cards(&mut rig),
        [Some("proc_1".into()), Some("proc_2".into())]
    );
}

/// The turn makes such an id unique (`c1_2`) after the call went out: the process names the new
/// one, and its card takes it, and the result with it.
#[core::prelude::v1::test]
fn a_card_follows_the_new_id_its_call_was_given() {
    let mut rig = empty();
    rig.emit(started("c1", "terminal", background_args("npm run dev")));
    let mut process = running("ready", 1);
    process.call_id = Some("c1_2".into());
    rig.emit(changed(process));
    rig.emit(completed("c1_2", "terminal", background_result("proc_1")));
    let (status, running) = entry(&mut rig, "c1_2", |_, e| {
        (e.card.status, e.card.process_running())
    });
    assert_eq!((status, running), (Status::Done, true));
    assert!(there(&mut rig, "process-state", "c1_2"));
}

#[core::prelude::v1::test]
fn a_command_that_ends_while_a_retry_is_refused_ends_on_its_card() {
    let items = vec![
        HistoryItem::User {
            text: "run it".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS - 20_000,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Tool {
            id: "c1".into(),
            name: "terminal".into(),
            args: background_args("npm run dev"),
            result: Some(background_result("proc_1").to_string()),
            is_error: false,
            at_ms: NOW_MS - 12_000,
        },
    ];
    let mut rig = rig_with(items, vec![running("ready", 1)], PAGE);
    assert!(entry(&mut rig, "c1", |_, e| e.card.process_running()));
    rig.backend.fail_with(Some("Not now."));
    let prompt = rig.key_of(0);
    let ended = changed(snapshot(
        "proc_1",
        "c1",
        "npm run dev",
        ProcessState::Exited { code: Some(1) },
        "failed",
        2,
    ));
    rig.model(|m, cx| {
        m.retry_prompt(prompt, cx);
        m.on_event(&ended, cx);
    });
    assert_eq!(
        entry(&mut rig, "c1", |_, e| (
            e.card.process_running(),
            e.card.shown_exit()
        )),
        (false, Some(1))
    );
}

#[core::prelude::v1::test]
fn a_stop_that_did_not_end_it_can_be_pressed_again() {
    let mut rig = opened_dev_server();
    rig.backend.fail_with(Some("still running"));
    press(&mut rig, "process-stop", "c1");
    assert!(!rig.read(|m, _| m.is_stopping("proc_1")));
    press(&mut rig, "process-stop", "c1");
    assert_eq!(kills(&rig), 2);
}

// --- the line under the conversation (CP12.4) -----------------------------------------------

#[core::prelude::v1::test]
fn the_line_names_what_runs_and_its_details_have_each_with_its_output_and_stop() {
    let mut rig = dev_server();
    rig.emit(changed(snapshot(
        "proc_2",
        "c2",
        "cargo watch -x check\nsecond line",
        ProcessState::Running,
        "",
        1,
    )));
    let title = |rig: &mut Rig| rig.reads("now-title");
    assert_eq!(title(&mut rig).as_deref(), Some("Running 2 commands"));
    let names = rig.reads("now-names");
    assert_eq!(names.as_deref(), Some("npm run dev, cargo watch -x check"));
    assert!(rig.layout().get("now-list").is_err());
    rig.click("now-details");
    assert_eq!(rig.reads("now-details").as_deref(), Some("Hide"));
    let layout = rig.layout();
    layout
        .check()
        .inside("now-command-block:0", "now-list")
        .inside("now-command-block:1", "now-list")
        .apart("now-command-block:0", "now-command-block:1")
        .same_row("now-command:0", "now-command-stop:0")
        .same_row("now-command-stop:0", "now-command-show:0")
        .inside("now-output:0", "now-command-block:0")
        .assert();
    // The newest output is read with the list open.
    rig.emit(changed(running("ready in 412 ms", 2)));
    assert!(rig.layout().get("now-output:0").is_ok());

    rig.click("now-command-stop:0");
    assert_eq!(kills(&rig), 1);
    assert_eq!(rig.reads("now-command-stop:0").as_deref(), Some("Stopping..."));
    assert_eq!(rig.reads("now-stop").as_deref(), Some("Stop"), "one still runs on");
    // It ends: gone from the line; with none left, the line is gone.
    rig.emit(changed(snapshot("proc_1", "c1", "npm run dev", ProcessState::Stopped, "", 3)));
    assert_eq!(title(&mut rig).as_deref(), Some("Running 1 command"));
    rig.emit(changed(snapshot(
        "proc_2",
        "c2",
        "cargo watch -x check",
        ProcessState::Exited { code: Some(0) },
        "",
        2,
    )));
    assert!(rig.layout().get("now").is_err());
    // The next one starts with the list closed.
    rig.emit(changed(snapshot("proc_3", "c3", "sleep 60", ProcessState::Running, "", 1)));
    assert!(rig.layout().get("now-line").is_ok());
    assert!(rig.layout().get("now-list").is_err());
}

#[core::prelude::v1::test]
fn the_lines_stop_ends_every_command_and_not_the_turn() {
    let mut rig = dev_server();
    rig.emit(super::started());
    rig.emit(changed(snapshot("proc_2", "c2", "sleep 60", ProcessState::Running, "", 1)));
    rig.click("now-stop");
    assert_eq!(kills(&rig), 2);
    assert_eq!(rig.backend.composer_ops().len(), 2, "no Stop of the turn");
    assert_eq!(rig.reads("now-stop").as_deref(), Some("Stopping..."));
    assert!(rig.read(|m, _| m.is_live()));
}

#[core::prelude::v1::test]
fn the_jump_loads_older_pages_until_the_card_is_in_and_opens_it() {
    let mut items = vec![HistoryItem::Tool {
        id: "c1".into(),
        name: "terminal".into(),
        args: background_args("npm run dev"),
        result: Some(background_result("proc_1").to_string()),
        is_error: false,
        at_ms: NOW_MS - 90_000,
    }];
    items.extend(fixture::long_history(120));
    let mut rig = rig_with(items, vec![running("ready", 1)], 10);
    assert!(rig.read(|m, _| m.has_older()));
    rig.click("now-details");
    rig.click("now-command-show:0");
    for _ in 0..10 {
        rig.settle();
    }
    let open = entry(&mut rig, "c1", |_, e| e.open);
    assert!(open, "the jump opens the card");
    assert!(
        there(&mut rig, "process-stop", "c1"),
        "and brings it into view"
    );
}

/// In a run of calls the opened list scrolls by itself: the card is in view there too, also when
/// it is before the last calls the list draws.
#[core::prelude::v1::test]
fn the_jump_shows_the_card_inside_a_long_run_of_calls() {
    let read = |n: usize| HistoryItem::Tool {
        id: format!("r{n}"),
        name: "read_file".into(),
        args: json!({"path": format!("src/{n}.rs")}),
        result: Some(json!({"content": "1|a", "total_lines": 1}).to_string()),
        is_error: false,
        at_ms: NOW_MS - 90_000,
    };
    let server = HistoryItem::Tool {
        id: "c1".into(),
        name: "terminal".into(),
        args: background_args("npm run dev"),
        result: Some(background_result("proc_1").to_string()),
        is_error: false,
        at_ms: NOW_MS - 90_000,
    };
    for (before, after) in [(30, 0), (30, 30), (5, 170)] {
        let mut items: Vec<_> = (0..before).map(read).collect();
        items.push(server.clone());
        items.extend((before..before + after).map(read));
        let mut rig = rig_with(items, vec![running("ready", 1)], 400);
        rig.click("now-details");
        rig.click("now-command-show:0");
        for _ in 0..5 {
            rig.settle();
        }
        let row = entry(&mut rig, "c1", |row, _| row);
        let stop = name(&mut rig, "process-stop", "c1");
        let layout = rig.layout();
        layout
            .check()
            .inside(&stop, &format!("work-list:{row}"))
            .assert();
    }
}
