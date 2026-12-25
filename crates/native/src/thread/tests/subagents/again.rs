//! A subagent that goes on after its end (CP12.3): the message that makes it, its line and its
//! timeline as it runs again, the runs told apart, and a thread opened again since. Those that
//! cannot go on, and what the panel says of them.

use gpui_kit::test::TestWindowExt as _;

use super::*;
use crate::thread::composer::child::PLACEHOLDER;

/// The start and the end of its run `run`.
fn starts(run: u64) -> CoreEvent {
    child("subagent.start", 0, json!({"background": true, "run": run, "tool_count": 1}))
}

fn ends(run: u64, status: &str, summary: &str) -> CoreEvent {
    child(
        "subagent.complete",
        0,
        json!({"background": true, "run": run, "status": status, "summary": summary,
            "duration_seconds": 3.0, "tool_count": 2}),
    )
}

/// The batch that opens its log again, with the message as step `at`.
fn opened(seq: u64, at: u64, text: &str) -> CoreEvent {
    let said = Step::Said { text: text.into(), starts: true };
    steps(0, seq, vec![(0, Change::Again(NOW_MS as u64)), (at, Change::Open(said))])
}

/// One subagent on screen that ran 12 seconds, wrote "Found it." and ended; its turn is over.
fn one_that_ended() -> Both {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.emit(steps(0, 1, vec![(0, said("Found it."))]));
    rig.emit(complete(0, "completed", "Found it."));
    rig.emit(delegated(json!([{"task_index": 0, "status": "completed", "summary": "Found it.",
        "model": "m", "duration_seconds": 12.0}])));
    rig.emit(super::ended());
    rig.backend.starts_subagents(true);
    rig
}

/// Clicks the message box, types and sends.
fn send(rig: &mut Both, text: &str) {
    rig.click("subagent-input");
    let text = text.to_string();
    rig.with_window(|window, cx| {
        window.input(&text, cx);
        window.press("enter", cx);
    });
}

fn state(rig: &mut Both) -> (Status, u64, bool) {
    card(rig, 0, |task, _| (task.status, task.run, task.background))
}

#[core::prelude::v1::test]
fn a_message_after_the_end_makes_it_go_on_in_the_same_timeline() {
    let mut rig = one_that_ended();
    // Its message box is still there, with Send alone, off until something is written.
    assert!(there(&mut rig, "subagent-composer-send-ground"));
    assert!(!there(&mut rig, "subagent-bar") && !there(&mut rig, "subagent-composer-stop-ground"));
    assert_eq!(shows(&mut rig, "subagent-input-hint").as_deref(), Some(PLACEHOLDER));
    rig.click("subagent-composer-send-ground");
    assert!(rig.backend.composer_ops().is_empty());

    send(&mut rig, "and who calls it?");
    let sent = ComposerOp::MessageSubagent {
        session: "s".into(),
        call: "d".into(),
        index: 0,
        text: "and who calls it?".into(),
        declines: Vec::new(),
    };
    assert_eq!(rig.backend.composer_ops(), [sent]);
    // On its way: the last bubble, which does not say that a step is waited for.
    assert_eq!(shows(&mut rig, "subagent-sent:0").as_deref(), Some(""));

    rig.emit(starts(2));
    assert_eq!(state(&mut rig), (Status::Running, 2, true));
    assert!(there(&mut rig, "subagent-composer-stop-ground"));
    assert_eq!(shows(&mut rig, "subagent-sent:0").as_deref(), Some(""), "until its log has it");
    rig.emit(opened(2, 1, "and who calls it?"));
    assert!(!there(&mut rig, "subagent-sent:0"));
    rig.emit(steps(0, 3, vec![(2, said("Two callers."))]));
    assert_eq!(texts(&mut rig, 0), ["Found it.", "Two callers."]);
    let (label, starts) = card(&mut rig, 0, |_, run| match &run.rows[1].kind {
        ChildKind::Said { starts, .. } => (format!("step-said:{}", run.rows[1].key), *starts),
        _ => panic!("not the message"),
    });
    assert!(starts);
    assert_eq!(shows(&mut rig, &label).as_deref(), Some(""), "no word over it");

    rig.emit(ends(2, "completed", "Two callers."));
    assert_eq!(state(&mut rig), (Status::Done, 2, true));
    assert_eq!(facts(&mut rig, 0), "2 tools \u{b7} 3.0s", "the newest run's time");
    assert!(there(&mut rig, "subagent-composer"), "and again");
}

/// It ends as a text is being written to it: the text, the message box and the keyboard stay.
#[core::prelude::v1::test]
fn neither_its_end_nor_its_start_touches_what_is_being_written() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.click("subagent-input");
    rig.with_window(|window, cx| window.input("look", cx));
    rig.emit(complete(0, "completed", "done"));
    rig.with_window(|window, cx| window.input(" in", cx));
    rig.emit(starts(2));
    rig.with_window(|window, cx| window.input(" src", cx));
    let panel = rig.panel.clone();
    let written = rig.cx.update(|cx| {
        let view = panel.read(cx).subagents().read(cx).composer().cloned();
        view.map(|view| view.read(cx).text(cx))
    });
    assert_eq!(written.as_deref(), Some("look in src"));
}

/// News of a run that is over changes nothing in the next one, whatever comes twice or late.
#[core::prelude::v1::test]
fn news_of_an_earlier_run_changes_nothing() {
    let mut rig = one_that_ended();
    rig.emit(starts(2));
    rig.emit(opened(2, 1, "go on"));
    for late in [complete(0, "failed", "late"), start(0), starts(2)] {
        rig.emit(late);
        assert_eq!(state(&mut rig), (Status::Running, 2, true));
    }
    assert_eq!(texts(&mut rig, 0), ["Found it."]);
    rig.emit(ends(2, "interrupted", ""));
    rig.emit(starts(3));
    rig.emit(ends(2, "completed", "late"));
    assert_eq!(state(&mut rig), (Status::Running, 3, true));
    let strip = rig.read(|m, _| m.background_children().to_vec());
    assert_eq!(strip.iter().map(|child| child.run).collect::<Vec<_>>(), [3]);
}

/// It goes on while the others of its call still work: the call's result, which has how its first
/// run ended, does not end it.
#[core::prelude::v1::test]
fn the_calls_result_does_not_end_the_run_after_it() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two"]));
    rig.emit(start(0));
    rig.emit(start(1));
    rig.emit(complete(0, "completed", "Found it."));
    rig.emit(starts(2));
    rig.emit(complete(1, "completed", "And that."));
    rig.emit(delegated(json!([
        {"task_index": 0, "status": "completed", "summary": "Found it.", "model": "m"},
        {"task_index": 1, "status": "completed", "summary": "And that.", "model": "m"},
    ])));
    rig.emit(super::ended());
    assert_eq!(state(&mut rig), (Status::Running, 2, true));
    let drawn = rig.read(|m, _| match &delegation(m).card.detail {
        crate::thread::tools::Detail::Delegate(tasks) => tasks[0].status,
        _ => panic!("no subagents"),
    });
    assert_eq!(drawn, Status::Running, "its line in the conversation says the same");
}

/// Its first Stop was for the run it ended; the next run has its own.
#[core::prelude::v1::test]
fn a_run_after_a_stopped_one_can_be_stopped_too() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.click("subagent-stop");
    rig.emit(complete(0, "interrupted", ""));
    rig.emit(starts(2));
    rig.click("subagent-stop");
    let stop = ComposerOp::StopSubagent { session: "s".into(), id: "sa-0".into() };
    assert_eq!(rig.backend.composer_ops(), [stop.clone(), stop]);
}

/// Its start was missed: the first news of the later run opens it, and its log is read.
#[core::prelude::v1::test]
fn a_run_whose_start_was_missed_is_read_from_its_log() {
    let mut rig = one_that_ended();
    let log = SubagentLog {
        kept: true,
        again: 1,
        background: true,
        ..kept(0, SubagentState::Failed, "The model is gone")
    };
    rig.backend.set_subagent_log(log);
    rig.emit(ends(2, "failed", "The model is gone"));
    assert_eq!(state(&mut rig), (Status::Failed, 2, true));
    assert_eq!(texts(&mut rig, 0), ["What it wrote"]);
}

/// The store has how the first run ended; the log has the newest.
#[core::prelude::v1::test]
fn a_thread_opened_again_shows_the_newest_run() {
    let result = json!([{"task_index": 0, "status": "completed", "summary": "Found it.",
        "model": "m", "duration_seconds": 3.0}]);
    for running in [false, true] {
        let mut rig = both("other", Vec::new());
        rig.backend.set_history("s", stored(&["one"], Some(result.clone())));
        let mut log = SubagentLog {
            kept: true,
            again: 2,
            background: true,
            ..kept(0, SubagentState::Failed, "The model is overloaded")
        };
        if running {
            (log.state, log.ended_ms) = (SubagentState::Running, None);
        }
        rig.backend.set_subagent_log(log);
        rig.backend.set_gone_on(vec![("d".into(), 0)]);
        reopen(&mut rig);
        let status = if running { Status::Running } else { Status::Failed };
        assert_eq!(state(&mut rig), (status, 3, true));
        open(&mut rig, 0);
        assert!(there(&mut rig, "subagent-composer"));
        rig.emit(ends(3, "completed", "There it is."));
        assert_eq!(state(&mut rig).0, if running { Status::Done } else { Status::Failed });
    }
}

/// One of before CP12.3, and one nothing was kept of: the bar says how it ended and why it takes no
/// message, all of it also at the panel's narrowest.
#[core::prelude::v1::test]
fn one_that_cannot_go_on_says_why() {
    let result = json!([
        {"task_index": 0, "status": "completed", "summary": "found", "model": "a-model-with-a-long-name",
            "duration_seconds": 12.0},
        {"task_index": 1, "status": "failed", "error": "refused", "model": "m",
            "duration_seconds": 12.0},
    ]);
    let narrow = crate::ui_state::right_panel::MIN;
    let mut rig = beside(rig("other", Some(Vec::new()), PAGE), narrow);
    rig.backend.set_history("s", stored(&["one", "two"], Some(result)));
    rig.backend.set_subagent_log(kept(0, SubagentState::Completed, "found"));
    reopen(&mut rig);
    for (index, stood, why) in [
        (0, "Completed in 12s", "It ended in an earlier version of Athena and cannot go on."),
        (1, "Failed after 12s", "Nothing was kept of it, so it cannot go on."),
    ] {
        open(&mut rig, index);
        assert!(!there(&mut rig, "subagent-composer"));
        assert_eq!(shows(&mut rig, "subagent-bar-status").as_deref(), Some(stood));
        assert_eq!(shows(&mut rig, "subagent-bar-why").as_deref(), Some(why));
        rig.layout()
            .check()
            .inside("subagent-bar-status", "subagent-bar")
            .inside("subagent-bar-why", "subagent-bar")
            .inside("subagent-bar", "subagent-detail")
            .apart("subagent-bar-why", "subagent-bar-status")
            .assert();
    }
}

/// A call that was cut off in one run is not running in the next, also when the timeline is made
/// anew meanwhile; the next run's own call is.
#[core::prelude::v1::test]
fn a_call_that_an_earlier_run_never_finished_stays_stopped() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    rig.emit(start(0));
    open(&mut rig, 0);
    rig.emit(steps(0, 1, vec![(0, command("k1", None))]));
    let calls = |rig: &mut Both| {
        card(rig, 0, |_, run| {
            let tools = run.rows.iter().filter_map(|row| match &row.kind {
                ChildKind::Tool(entry) => Some(entry.card.status),
                _ => None,
            });
            tools.collect::<Vec<_>>()
        })
    };
    assert_eq!(calls(&mut rig), [Status::Running]);
    rig.emit(complete(0, "interrupted", ""));
    assert_eq!(calls(&mut rig), [Status::Failed]);
    rig.emit(starts(2));
    rig.emit(opened(2, 1, "go on"));
    rig.emit(steps(0, 3, vec![(2, command("k2", None))]));
    assert_eq!(calls(&mut rig), [Status::Failed, Status::Running]);
    rig.click("subagent-back");
    open(&mut rig, 0);
    assert_eq!(calls(&mut rig), [Status::Failed, Status::Running]);
}
