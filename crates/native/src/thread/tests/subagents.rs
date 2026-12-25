//! CP11.21, a subagent's card: from the core's events to the card (three at once, each its own;
//! what a closed one costs; events twice, out of turn, for no card and after the end), its bounded
//! area that follows its end, one that fails, is stopped or whose parent is stopped, a thread read
//! again or opened in the middle, and Stop and Message. CP11.22: one that waits for the user.

mod in_background;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use athena_core::delegation::{
    Change, Step, SubagentLog, SubagentState, SubagentSteps, ToolStep,
};
use athena_core::CoreEvent;
use athena_runtime::TurnStatus;
use serde_json::{Value, json};

use super::*;
use crate::model::backend::ComposerOp;
use crate::thread::subagent::{ChildKind, ChildRun, Known, SHOWN};
use crate::thread::subagent_view::told;
use crate::thread::tools::{Detail, Status, Subtask};
use crate::thread::work::ToolEntry;

fn empty() -> Rig {
    rig("s", Some(Vec::new()), PAGE)
}

fn delegate(goals: &[&str]) -> CoreEvent {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": tasks}),
    }
}

fn delegated(results: Value) -> CoreEvent {
    CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        text: json!({"results": results}).to_string(),
        is_error: false,
    }
}

fn child(kind: &'static str, index: usize, extra: Value) -> CoreEvent {
    let mut payload = json!({"tool_call_id": "d", "task_index": index,
        "subagent_id": format!("sa-{index}"), "goal": "", "model": "m"});
    for (key, value) in extra.as_object().expect("an object") {
        payload[key] = value.clone();
    }
    CoreEvent::Subagent {
        session_id: "s".into(),
        kind,
        payload,
    }
}

fn start(index: usize) -> CoreEvent {
    child("subagent.start", index, json!({"status": "running"}))
}

fn complete(index: usize, status: &str, summary: &str) -> CoreEvent {
    child(
        "subagent.complete",
        index,
        json!({"status": status, "summary": summary, "duration_seconds": 12.0, "tool_count": 1}),
    )
}

fn steps(index: usize, seq: u64, changes: Vec<(u64, Change)>) -> CoreEvent {
    CoreEvent::SubagentSteps {
        session_id: "s".into(),
        steps: Arc::new(SubagentSteps {
            call: "d".into(),
            index,
            id: format!("sa-{index}"),
            seq,
            changes,
        }),
    }
}

fn said(text: &str) -> Change {
    Change::Open(Step::Text { text: text.into() })
}

fn more(text: &str) -> Change {
    Change::More(text.into())
}

fn command(call: &str, result: Option<&str>) -> Change {
    Change::Open(Step::Tool(ToolStep {
        call: call.into(),
        name: "terminal".into(),
        args: json!({"command": "make"}),
        result: result.map(|out| json!({"output": out, "exit_code": 0}).to_string()),
        ..ToolStep::default()
    }))
}

/// The delegation's entry: its row's key and itself.
fn delegation(m: &ThreadModel) -> (u64, &ToolEntry) {
    m.rows()
        .iter()
        .find_map(|row| match &row.kind {
            RowKind::Work(group) => {
                let entry = group.entries.iter().find(|e| e.call_id == "d")?;
                Some((row.key, entry))
            }
            _ => None,
        })
        .expect("the delegation")
}

/// What `f` says of task `i` and its card.
fn card<R>(rig: &mut Rig, i: usize, f: impl FnOnce(&Subtask, &ChildRun) -> R) -> R {
    rig.read(|m, _| {
        let (_, entry) = delegation(m);
        let Detail::Delegate(tasks) = &entry.card.detail else {
            panic!("a delegation: {:?}", entry.card.detail)
        };
        f(&tasks[i], &entry.runs[i])
    })
}

/// The drawn texts of the card's text rows, in order.
fn texts(rig: &mut Rig, i: usize) -> Vec<String> {
    rig.read(|m, cx| {
        let (_, entry) = delegation(m);
        entry.runs[i]
            .rows
            .iter()
            .filter_map(|row| match &row.kind {
                ChildKind::Text { state, .. } => {
                    Some(Body::Live(state.clone()).text(cx).to_string())
                }
                _ => None,
            })
            .collect()
    })
}

/// `subtask-area:3` for "subtask-area" of the card `i`.
fn name(rig: &mut Rig, part: &str, i: usize) -> String {
    let key = rig.read(|m, _| delegation(m).1.key);
    format!("{part}:{}", (key << 16) | i as u64)
}

fn there(rig: &mut Rig, part: &str, i: usize) -> bool {
    let name = name(rig, part, i);
    rig.layout().get(&name).is_ok()
}

fn press(rig: &mut Rig, part: &str, i: usize) {
    let name = name(rig, part, i);
    rig.click(&name);
}

/// What the right of the card's line says.
fn facts(rig: &mut Rig, i: usize) -> String {
    card(rig, i, |task, _| told(task, NOW_MS))
}

// --- from the events to the cards ---------------------------------------------------------------

#[core::prelude::v1::test]
fn three_at_once_each_show_their_own_timeline_and_close_with_their_own_end() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two", "three"]));
    for i in 0..3 {
        rig.emit(start(i));
    }
    // Interleaved, as three streams are.
    rig.emit(steps(0, 1, vec![(0, said("alpha"))]));
    rig.emit(steps(2, 1, vec![(0, command("t", None))]));
    rig.emit(steps(1, 1, vec![(0, said("beta"))]));
    rig.emit(steps(0, 2, vec![(0, more(" and on")), (1, command("t", None))]));
    rig.emit(steps(2, 2, vec![(0, Change::Progress("compiling".into()))]));
    rig.emit(child("subagent.tool", 2, json!({"tool_name": "terminal", "tool_count": 1})));
    assert_eq!(texts(&mut rig, 0), ["alpha and on"]);
    assert_eq!(texts(&mut rig, 1), ["beta"]);
    assert!(texts(&mut rig, 2).is_empty());
    let output = card(&mut rig, 2, |_, run| match &run.rows[0].kind {
        ChildKind::Tool(entry) => entry.card.plain_text(),
        _ => panic!("a tool card"),
    });
    assert!(output.contains("compiling"), "{output}");
    // All three are open by themselves, one under the other, each with its head's facts.
    let areas: Vec<String> = (0..3).map(|i| name(&mut rig, "subtask-area", i)).collect();
    let layout = rig.layout();
    let mut last = px(0.);
    for area in &areas {
        let at = layout.bounds(area);
        assert!(at.top() >= last, "{area}");
        last = at.bottom();
    }
    assert_eq!(card(&mut rig, 1, |t, _| (t.goal.clone(), t.model.clone())), ("two".into(), "m".into()));
    assert!(facts(&mut rig, 2).starts_with("1 tool \u{b7} "));
    let (title, model) = (name(&mut rig, "subtask-title", 1), name(&mut rig, "subtask-model", 1));
    let (told, head) = (name(&mut rig, "subtask-facts", 1), name(&mut rig, "subtask-head", 1));
    rig.layout()
        .check()
        .same_row(&title, &model)
        .same_row(&title, &told)
        .inside(&told, &head)
        .assert();

    // The second ends: it closes, the others go on.
    rig.emit(complete(1, "completed", "beta it is"));
    assert!(!there(&mut rig, "subtask-area", 1));
    assert!(there(&mut rig, "subtask-area", 0) && there(&mut rig, "subtask-area", 2));
    assert_eq!(facts(&mut rig, 1), "1 tool \u{b7} 12s");
    rig.emit(steps(0, 3, vec![(1, Change::Result { text: "{}".into(), is_error: false, ms: 5 })]));
    assert_eq!(card(&mut rig, 0, |task, run| (task.status, run.rows.len())), (Status::Running, 2));

    // The call's result names the rest.
    rig.emit(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "alpha it is"},
        {"task_index": 1, "status": "completed", "summary": "beta it is"},
        {"task_index": 2, "status": "completed", "summary": "built"},
    ])));
    for i in 0..3 {
        assert_eq!(card(&mut rig, i, |task, _| task.status), Status::Done);
        assert!(!there(&mut rig, "subtask-area", i));
    }
    // Opened again: the timeline is there without reading anything, the answer its last row.
    press(&mut rig, "subtask-head", 0);
    assert_eq!(texts(&mut rig, 0), ["alpha and on"]);
    let (summary, area) = (name(&mut rig, "subtask-summary", 0), name(&mut rig, "subtask-area", 0));
    rig.layout().check().inside(&summary, &area).assert();
    assert_eq!(rig.backend.subagent_reads(), 0);
}

/// The hot path: a batch of a closed card draws nothing, one of an open card changes the rows it
/// names and leaves the others as they are.
#[core::prelude::v1::test]
fn a_closed_card_draws_nothing_and_an_open_one_only_what_changed() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(steps(0, 1, vec![(0, said("first")), (1, command("t", Some("ok"))), (2, said("a"))]));
    let drawn = Rc::new(Cell::new(0));
    let model = rig.model.clone();
    let counter = drawn.clone();
    rig.cx.update(|cx| {
        cx.observe(&model, move |_, _| counter.set(counter.get() + 1)).detach();
    });
    let views = |rig: &mut Rig| {
        card(rig, 0, |_, run| {
            let rows = run.rows.iter();
            rows.map(|row| match &row.kind {
                ChildKind::Text { state, .. } => (row.key, Some(state.entity_id())),
                _ => (row.key, None),
            })
            .collect::<Vec<_>>()
        })
    };
    let before = views(&mut rig);
    rig.emit(steps(0, 2, vec![(2, more("b"))]));
    assert_eq!(views(&mut rig), before, "the same rows, the same parsed text");
    assert_eq!(texts(&mut rig, 0), ["first", "ab"]);
    assert_eq!(drawn.get(), 1);

    press(&mut rig, "subtask-head", 0);
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len()), 0, "a closed card keeps no rows");
    drawn.set(0);
    for seq in 3..43 {
        rig.emit(steps(0, seq, vec![(2, more("."))]));
    }
    assert_eq!(drawn.get(), 0, "forty batches of a closed card");
    // Nothing was missed meanwhile.
    press(&mut rig, "subtask-head", 0);
    assert_eq!(texts(&mut rig, 0)[1], format!("ab{}", ".".repeat(40)));
    assert_eq!(rig.backend.subagent_reads(), 0);
    // The user opened it: it stays open when it ends.
    rig.emit(complete(0, "completed", "done"));
    assert!(there(&mut rig, "subtask-area", 0));
}

#[core::prelude::v1::test]
fn what_comes_twice_out_of_turn_for_no_card_or_after_the_end_changes_nothing() {
    let mut rig = empty();
    rig.emit(started());
    // Before its call, and of a run that has no card (`/bg`).
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, said("early"))]));
    assert!(rig.read(|m, _| m.rows().is_empty()));
    rig.emit(delegate(&["one"]));
    rig.emit(child("subagent.start", 0, json!({"tool_call_id": null, "subagent_id": "bg"})));
    assert_eq!(card(&mut rig, 0, |task, _| task.id.clone()), None);
    // No such task.
    rig.emit(start(7));
    rig.emit(steps(7, 1, vec![(0, said("no one's"))]));

    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, said("a"))]));
    rig.emit(steps(0, 2, vec![(0, more("b"))]));
    rig.emit(steps(0, 2, vec![(0, more("b"))]));
    rig.emit(steps(0, 1, vec![(0, said("a"))]));
    assert_eq!(texts(&mut rig, 0), ["ab"]);
    // A gap: the log is read again, and what came after the gap is added to it.
    let log = SubagentLog {
        call: "d".into(),
        id: "sa-0".into(),
        seq: 3,
        steps: [Step::Text { text: "abc".into() }].into(),
        ..SubagentLog::default()
    };
    rig.backend.set_subagent_log(log);
    rig.emit(steps(0, 4, vec![(0, more("d"))]));
    assert_eq!(rig.backend.subagent_reads(), 1);
    assert_eq!(texts(&mut rig, 0), ["abcd"]);

    rig.emit(complete(0, "completed", "done"));
    press(&mut rig, "subtask-head", 0);
    let ended = card(&mut rig, 0, |task, run| (task.clone(), run.log.clone()));
    rig.emit(steps(0, 5, vec![(0, more("late")), (1, said("later"))]));
    rig.emit(start(0));
    rig.emit(child("subagent.tool", 0, json!({"tool_name": "terminal", "tool_count": 9})));
    rig.emit(complete(0, "failed", "no"));
    assert_eq!(card(&mut rig, 0, |task, run| (task.clone(), run.log.clone())), ended);
    assert_eq!(texts(&mut rig, 0), ["abcd"]);
}

/// A provider that names every call alike: the turn renames the call after its card was made, and
/// everything about it comes under the new id.
#[core::prelude::v1::test]
fn a_call_that_was_renamed_still_finds_its_card() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    let renamed = |mut event: CoreEvent| {
        match &mut event {
            CoreEvent::Subagent { payload, .. } => payload["tool_call_id"] = json!("d_2"),
            CoreEvent::SubagentSteps { steps, .. } => Arc::make_mut(steps).call = "d_2".into(),
            CoreEvent::ToolCompleted { tool_id, .. } => *tool_id = "d_2".into(),
            _ => {}
        }
        event
    };
    rig.emit(renamed(start(0)));
    rig.emit(renamed(steps(0, 1, vec![(0, said("alpha"))])));
    let state = |rig: &mut Rig| {
        rig.read(|m, _| {
            let rows = m.rows().iter();
            rows.filter_map(|row| match &row.kind {
                RowKind::Work(group) => Some(&group.entries[0]),
                _ => None,
            })
            .map(|e| (e.call_id.clone(), e.card.status, e.runs[0].log.steps.len()))
            .collect::<Vec<_>>()
        })
    };
    assert_eq!(state(&mut rig), [("d_2".to_string(), Status::Running, 1)]);
    rig.emit(renamed(complete(0, "completed", "alpha")));
    rig.emit(renamed(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "alpha"},
    ]))));
    assert_eq!(state(&mut rig), [("d_2".to_string(), Status::Done, 1)]);
}

/// Its answer is markdown as what it wrote is; an error is shown as it came.
#[core::prelude::v1::test]
fn the_answer_is_drawn_as_markdown_and_an_error_as_it_is() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(complete(0, "completed", "It is `frame()`"));
    rig.emit(complete(1, "failed", "No `model` here"));
    let answer = |rig: &mut Rig, i: usize| {
        let state = card(rig, i, |_, run| run.answer().cloned());
        state.map(|state| rig.read(|_, cx| Body::Live(state).text(cx).to_string()))
    };
    assert_eq!(answer(&mut rig, 0), None, "a closed card parses nothing");
    press(&mut rig, "subtask-head", 0);
    press(&mut rig, "subtask-head", 1);
    assert_eq!(answer(&mut rig, 0).as_deref(), Some("It is `frame()`"));
    assert_eq!(answer(&mut rig, 1), None);
    assert!(there(&mut rig, "subtask-summary", 0) && there(&mut rig, "subtask-summary", 1));
}

// --- the area -----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_area_is_bounded_follows_its_end_and_stays_where_the_reader_scrolled() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    let many = |from: u64, to: u64| {
        (from..to).map(|n| (n, said(&format!("Paragraph {n}")))).collect::<Vec<_>>()
    };
    rig.emit(steps(0, 1, many(0, 60)));
    let area = name(&mut rig, "subtask-area", 0);
    assert!(rig.layout().bounds(&area).size.height <= px(240.5));
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);
    let from_end = |rig: &mut Rig| {
        card(rig, 0, |_, run| run.scroll.offset().y + run.scroll.max_offset().y)
    };
    assert!(from_end(&mut rig).abs() < px(1.), "at its end");
    rig.emit(steps(0, 2, many(60, 65)));
    assert!(from_end(&mut rig).abs() < px(1.), "it follows");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);

    // The wheel over it scrolls it, not the thread, and it stops following.
    let wheel = |rig: &mut Rig, dy: f32| {
        let at = rig.layout().bounds(&area).center();
        rig.with_window(|window, cx| {
            window.pointer_move(at, None, cx);
            let event = ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
    };
    wheel(&mut rig, 200.);
    assert!(card(&mut rig, 0, |_, run| run.away.load(Ordering::Relaxed)));
    let at = card(&mut rig, 0, |_, run| run.scroll.offset().y);
    let first = card(&mut rig, 0, |_, run| run.rows[0].number);
    rig.emit(steps(0, 3, many(65, 75)));
    assert_eq!(card(&mut rig, 0, |_, run| run.scroll.offset().y), at, "nothing moved");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows[0].number), first, "no row above was taken");
    wheel(&mut rig, -5_000.);
    assert!(!card(&mut rig, 0, |_, run| run.away.load(Ordering::Relaxed)));
    rig.emit(steps(0, 4, many(75, 76)));
    assert!(from_end(&mut rig).abs() < px(1.), "and follows again");
    assert_eq!(card(&mut rig, 0, |_, run| run.rows.len() as u64), SHOWN);

    // The earlier steps are a click away.
    let (row, entry) = rig.read(|m, _| {
        let (row, entry) = delegation(m);
        (row, entry.key)
    });
    rig.model(|m, cx| m.show_earlier(row, entry, 0, cx));
    assert_eq!(card(&mut rig, 0, |_, run| (run.rows.len(), run.earlier())), (76, (0, 0)));
}

// --- how it ends --------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn one_that_fails_says_so_and_why() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    rig.emit(steps(0, 1, vec![(0, command("t", None))]));
    rig.emit(complete(0, "failed", "The provider refused the request"));
    assert_eq!(facts(&mut rig, 0), "Failed \u{b7} 1 tool \u{b7} 12s");
    // Closed, the reason is under its line; open, it is the last row, once.
    let (why, head) = (name(&mut rig, "subtask-why", 0), name(&mut rig, "subtask-head", 0));
    let layout = rig.layout();
    let said = layout.get(&head).expect("the line").label.clone();
    assert_eq!(said.as_deref(), Some("Subagent: one, Failed: The provider refused the request"));
    assert!(layout.bounds(&why).top() >= layout.bounds(&head).bottom());
    layout.check().no_overflow(&why).assert();
    press(&mut rig, "subtask-head", 0);
    assert!(!there(&mut rig, "subtask-why", 0));
    assert!(there(&mut rig, "subtask-summary", 0));
    assert!(!there(&mut rig, "subtask-actions", 0), "nothing to stop");
    // The call it never finished does not spin on.
    let status = card(&mut rig, 0, |_, run| match &run.rows[0].kind {
        ChildKind::Tool(entry) => entry.card.status,
        _ => panic!("a tool card"),
    });
    assert_eq!(status, Status::Failed);
}

#[core::prelude::v1::test]
fn stop_asks_the_core_and_its_end_shows_as_stopped() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    press(&mut rig, "subtask-stop", 1);
    press(&mut rig, "subtask-stop", 1);
    let stop = ComposerOp::StopSubagent {
        session: "s".into(),
        id: "sa-1".into(),
    };
    assert_eq!(rig.backend.composer_ops(), [stop], "asked once");
    assert!(card(&mut rig, 1, |task, run| run.stopping && task.status == Status::Running));
    rig.emit(complete(1, "interrupted", ""));
    assert!(facts(&mut rig, 1).starts_with("Stopped"));
    assert_eq!(card(&mut rig, 0, |task, _| task.status), Status::Running, "the other goes on");
}

#[core::prelude::v1::test]
fn a_parent_that_is_stopped_stops_its_cards_too() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(steps(0, 1, vec![(0, said("half a th"))]));
    rig.emit(complete(1, "completed", "two is done"));
    let mut end = ended();
    if let CoreEvent::TurnEnded { status, .. } = &mut end {
        *status = TurnStatus::Cancelled;
    }
    rig.emit(end);
    assert!(card(&mut rig, 0, |task, run| task.stopped && !run.log.is_running()));
    assert_eq!(card(&mut rig, 1, |task, _| task.status), Status::Done, "it had ended before");
    assert!(!there(&mut rig, "subtask-area", 0) && !there(&mut rig, "subtask-actions", 0));
    // What it was doing is still there to read.
    press(&mut rig, "subtask-head", 0);
    assert_eq!(texts(&mut rig, 0), ["half a th"]);
}

// --- a thread read again ------------------------------------------------------------------------

fn kept(index: usize, state: SubagentState, summary: &str) -> SubagentLog {
    let mut log = SubagentLog {
        call: "d".into(),
        index,
        id: format!("sa-{index}"),
        goal: "one".into(),
        model: "m".into(),
        started_ms: NOW_MS as u64,
        seq: 5,
        first: 4,
        tools: 9,
        steps: [
            Step::Thinking { text: "hmm".into(), ms: Some(800) },
            Step::Text { text: "What it wrote".into() },
        ]
        .into(),
        ..SubagentLog::default()
    };
    log.finish(state, summary.into(), NOW_MS as u64 + 3_000);
    log
}

fn stored(goals: &[&str], result: Option<Value>) -> Vec<HistoryItem> {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    vec![HistoryItem::Tool {
        id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": tasks}),
        result: result.map(|results| json!({"results": results}).to_string()),
        is_error: false,
        at_ms: NOW_MS,
    }]
}

#[core::prelude::v1::test]
fn a_reopened_thread_reads_a_log_when_its_card_is_opened() {
    let mut rig = rig("other", Some(Vec::new()), PAGE);
    rig.backend.set_history(
        "s",
        stored(
            &["one", "two", "three"],
            Some(json!([
                {"task_index": 0, "status": "completed", "summary": "found", "model": "m",
                 "duration_seconds": 3.0},
                {"task_index": 1, "status": "failed", "error": "refused"},
                {"task_index": 2, "status": "completed", "summary": "old",
                 "tool_trace": [{"tool": "read_file", "status": "ok"}]},
            ])),
        ),
    );
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    rig.backend.set_subagent_log(kept(1, SubagentState::Failed, "refused"));
    reopen(&mut rig);
    assert_eq!(rig.backend.subagent_reads(), 0, "nothing is read for a closed card");
    assert_eq!(facts(&mut rig, 0), "3.0s");
    press(&mut rig, "subtask-head", 0);
    assert_eq!(rig.backend.subagent_reads(), 1);
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    assert_eq!(card(&mut rig, 0, |_, run| run.earlier()), (0, 4), "four were not kept");
    assert_eq!(facts(&mut rig, 0), "9 tools \u{b7} 3.0s");
    // Closed and opened: read once.
    press(&mut rig, "subtask-head", 0);
    press(&mut rig, "subtask-head", 0);
    assert_eq!(rig.backend.subagent_reads(), 1);
    press(&mut rig, "subtask-head", 0);
    press(&mut rig, "subtask-head", 1);
    assert!(facts(&mut rig, 1).starts_with("Failed"));
    assert!(there(&mut rig, "subtask-summary", 1));
    // One nothing was kept of: what the result names.
    press(&mut rig, "subtask-head", 2);
    assert_eq!(card(&mut rig, 2, |_, run| run.known()), Known::Nothing);
    assert!(there(&mut rig, "subtask-summary", 2));
}

/// The rig's model becomes a fresh one of the thread `s`, in a view of its own.
fn reopen(rig: &mut Rig) {
    let backend = rig.backend.clone();
    let model = rig
        .cx
        .update(|cx| cx.new(|cx| ThreadModel::new("s", backend, cx).with_clock(|| NOW_MS)));
    let root = model.clone();
    let window = open_window(&mut rig.cx, size(px(800.), px(600.)), move |window, cx| {
        cx.new(|cx| ThreadView::new(root, None, window, cx))
    });
    rig.view = rig.cx.update(|cx| window.entity(cx).expect("the thread view"));
    rig.window = window.into();
    rig.model = model;
    rig.settle();
}

/// The parent's turn was stopped: its call has no result, the logs say what became of each.
#[core::prelude::v1::test]
fn a_call_without_a_result_takes_its_subagents_ends_from_their_logs() {
    let mut rig = rig("other", Some(Vec::new()), PAGE);
    rig.backend.set_history("s", stored(&["one", "two", "three"], None));
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    rig.backend.set_subagent_log(kept(1, SubagentState::Interrupted, ""));
    reopen(&mut rig);
    let ends: Vec<_> = (0..3)
        .map(|i| card(&mut rig, i, |task, _| (task.status, task.stopped)))
        .collect();
    assert_eq!(ends, [(Status::Done, false), (Status::Failed, true), (Status::Failed, true)]);
    assert_eq!(facts(&mut rig, 0), "9 tools \u{b7} 3.0s");
}

#[core::prelude::v1::test]
fn a_thread_opened_in_the_middle_joins_its_subagents() {
    let mut rig = rig("other", Some(Vec::new()), PAGE);
    rig.backend.set_history("s", stored(&["one"], None));
    let running = SubagentLog {
        state: SubagentState::Running,
        ended_ms: None,
        first: 0,
        ..kept(0, SubagentState::Completed, "")
    };
    rig.backend.set_subagent_log(running);
    rig.backend.update_controls("s", |c| c.running = true);
    reopen(&mut rig);
    let head = card(&mut rig, 0, |task, _| (task.status, task.id.clone(), task.started_ms));
    assert_eq!(head, (Status::Running, Some("sa-0".into()), Some(NOW_MS)));
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
    // What the log had already, then what is new.
    rig.emit(steps(0, 5, vec![(1, more(" twice"))]));
    rig.emit(steps(0, 6, vec![(1, more(" and more"))]));
    assert_eq!(texts(&mut rig, 0), ["What it wrote and more"]);
    press(&mut rig, "subtask-stop", 0);
    assert_eq!(rig.backend.composer_ops().len(), 1);
    rig.emit(complete(0, "completed", "found"));
    assert_eq!(card(&mut rig, 0, |task, run| (task.status, run.log.state)),
        (Status::Done, SubagentState::Completed));
}

// --- a message ----------------------------------------------------------------------------------

fn write(rig: &mut Rig, text: &str) {
    let input = card(rig, 0, |_, run| run.message.as_ref().expect("the field").input.clone());
    let text = text.to_string();
    rig.with_window(|window, cx| input.update(cx, |i, cx| i.set_value(&text, window, cx)));
}

fn key(rig: &mut Rig, key: &'static str) {
    let key = gpui_kit::Keystroke::parse(key).unwrap();
    rig.with_window(|window, cx| {
        window.dispatch_keystroke(key, cx);
    });
}

fn field(rig: &mut Rig) -> Option<String> {
    let input = card(rig, 0, |_, run| run.message.as_ref().map(|field| field.input.clone()))?;
    Some(rig.read(|_, cx| input.read(cx).value().to_string()))
}

#[core::prelude::v1::test]
fn a_message_reaches_the_subagent_and_waits_until_it_is_read() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    press(&mut rig, "subtask-message", 0);
    assert!(there(&mut rig, "subtask-field", 0));
    key(&mut rig, "enter");
    assert!(rig.backend.composer_ops().is_empty(), "nothing to send");
    write(&mut rig, "look in src");
    key(&mut rig, "enter");
    let sent = ComposerOp::MessageSubagent {
        session: "s".into(),
        id: "sa-0".into(),
        text: "look in src".into(),
    };
    assert_eq!(rig.backend.composer_ops(), [sent]);
    assert_eq!(field(&mut rig).as_deref(), Some(""));
    assert_eq!(card(&mut rig, 0, |_, run| run.sent.len()), 1, "on its way");
    let read = Change::Open(Step::Said { text: "look in src".into() });
    rig.emit(steps(0, 1, vec![(0, read)]));
    let said = card(&mut rig, 0, |_, run| {
        (run.sent.len(), matches!(run.rows[0].kind, ChildKind::Said(_)))
    });
    assert_eq!(said, (0, true));
    key(&mut rig, "escape");
    assert_eq!(field(&mut rig), None);
}

/// It ended first: the text is not lost, and the card says it was not sent.
#[core::prelude::v1::test]
fn a_message_that_was_not_taken_is_back_in_the_field() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    press(&mut rig, "subtask-message", 0);
    write(&mut rig, "look in src");
    rig.backend.fail_with(Some("it has ended"));
    press(&mut rig, "subtask-send", 0);
    assert_eq!(field(&mut rig).as_deref(), Some("look in src"));
    assert!(card(&mut rig, 0, |_, run| run.sent.is_empty()));
    assert!(there(&mut rig, "subtask-not-taken", 0));
    // Its end does not take the text away with the card.
    rig.emit(complete(0, "completed", "done"));
    assert!(there(&mut rig, "subtask-field", 0));
    assert_eq!(field(&mut rig).as_deref(), Some("look in src"));
    key(&mut rig, "escape");
    assert!(!there(&mut rig, "subtask-field", 0));
}

// --- a subagent that waits for the user (CP11.22) -----------------------------------------------

fn asks(index: usize, id: &str) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "s".into(),
        prompt_id: id.into(),
        command: "rm -rf build".into(),
        description: "recursive delete".into(),
        choices: vec!["once", "deny"],
        asker: Some(athena_core::Asker {
            id: format!("sa-{index}"),
            call: Some("d".into()),
            index,
            of: 2,
            goal: "g".into(),
            background: false,
        }),
    }
}

fn answered(id: &str) -> CoreEvent {
    CoreEvent::Settled {
        session_id: "s".into(),
        prompt_id: id.into(),
        kind: athena_core::QuestionKind::Approval,
    }
}

/// The card says so under its line, open or closed, for as long as something of its own waits; a
/// click on that asks for its own oldest request.
#[core::prelude::v1::test]
fn a_card_whose_subagent_asks_says_waiting_for_you_and_leads_to_its_request() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    let shown = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (sink, model) = (shown.clone(), rig.model.clone());
    rig.cx.update(|cx| {
        cx.subscribe(&model, move |_, event: &ThreadEvent, _| {
            if let ThreadEvent::ShowAsk(id) = event {
                sink.borrow_mut().push(id.clone());
            }
        })
        .detach();
    });
    let waits = |rig: &mut Rig| [0, 1].map(|i| there(rig, "subtask-asks", i));
    assert_eq!(waits(&mut rig), [false, false]);
    // The second card is closed: its line stays under its head all the same.
    press(&mut rig, "subtask-head", 1);
    rig.emit(asks(1, "p1"));
    rig.emit(asks(1, "p2"));
    assert_eq!(waits(&mut rig), [false, true]);
    let (line, head) = (name(&mut rig, "subtask-asks", 1), name(&mut rig, "subtask-head", 1));
    let card = name(&mut rig, "subtask", 1);
    let layout = rig.layout();
    layout.check().inside(&line, &card).apart(&line, &head).assert();
    press(&mut rig, "subtask-asks", 1);
    assert_eq!(*shown.borrow(), ["p1"]);
    assert!(!there(&mut rig, "subtask-area", 1), "the click opened no card");
    rig.emit(asks(0, "p0"));
    press(&mut rig, "subtask-asks", 0);
    assert_eq!(*shown.borrow(), ["p1", "p0"]);
    // One is answered, the other still waits.
    rig.emit(answered("p1"));
    assert_eq!(waits(&mut rig), [true, true]);
    rig.emit(answered("p2"));
    assert_eq!(waits(&mut rig), [true, false]);
    // The subagent was stopped while it waited.
    rig.emit(answered("p0"));
    rig.emit(complete(0, "interrupted", ""));
    assert_eq!(waits(&mut rig), [false, false]);
}

/// The thread is opened while a subagent waits: its card says so from the start.
#[core::prelude::v1::test]
fn a_thread_opened_while_a_subagent_waits_says_so() {
    let mut rig = empty();
    let CoreEvent::ApprovalRequested { asker, .. } = asks(0, "p0") else {
        unreachable!()
    };
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| m.wait_on(vec![("p0".into(), asker)], cx));
    });
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    assert!(there(&mut rig, "subtask-asks", 0));
    assert!(!there(&mut rig, "subtask-asks", 1));
}

/// The effort a subagent was given is on its card, live and from the kept result (CP11.23).
#[core::prelude::v1::test]
fn a_card_shows_its_model_and_its_effort_when_it_has_one() {
    let mut rig = empty();
    rig.emit(delegate(&["one", "two"]));
    rig.emit(child(
        "subagent.start",
        0,
        json!({"model": "big", "effort": "high"}),
    ));
    rig.emit(child(
        "subagent.start",
        1,
        json!({"model": "small", "effort": null}),
    ));
    let effort = |rig: &mut Rig, i| card(rig, i, |t, _| (t.model.clone(), t.effort.clone()));
    assert_eq!(effort(&mut rig, 0), ("big".into(), "high".into()));
    assert_eq!(effort(&mut rig, 1), ("small".into(), String::new()));
    assert!(there(&mut rig, "subtask-effort", 0) && !there(&mut rig, "subtask-effort", 1));
    rig.emit(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "a", "model": "big", "effort": "high"},
        {"task_index": 1, "status": "completed", "summary": "b", "model": "small", "effort": null}
    ])));
    assert_eq!(effort(&mut rig, 0), ("big".into(), "high".into()));
    assert_eq!(effort(&mut rig, 1), ("small".into(), String::new()));
}
