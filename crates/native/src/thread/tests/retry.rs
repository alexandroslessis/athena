//! CP11.14: a failed request that is tried again, in the thread: the row under the newest one, its
//! countdown and buttons, what the failed try leaves on screen, and a subagent's line.

use std::time::Duration;

use serde_json::json;

use athena_core::{CoreEvent, RetryEvent};

use super::*;
use crate::model::backend::{Backend as _, ComposerOp};

fn retry(retry: RetryEvent) -> CoreEvent {
    CoreEvent::Retry {
        session_id: "s".into(),
        retry,
    }
}

fn waiting(attempt: usize, seconds: u64, dropped_thinking: bool) -> RetryEvent {
    RetryEvent::Waiting {
        error: "Server error (503 Service Unavailable): busy".into(),
        attempt,
        of: 4,
        wait: Duration::from_secs(seconds),
        dropped_thinking,
    }
}

fn trying(attempt: usize) -> CoreEvent {
    retry(RetryEvent::Trying { attempt, of: 4 })
}

fn thinking(text: &str) -> CoreEvent {
    CoreEvent::ReasoningDelta {
        session_id: "s".into(),
        text: text.into(),
    }
}

fn asked(rig: &mut Rig) {
    rig.emit(started());
    rig.model(|m, cx| m.show_user("Why does it stop early?", NOW_MS, cx));
}

fn progress(rig: &mut Rig) -> Option<String> {
    rig.read(|m, _| m.request_retry().map(|retry| retry.progress(m.now_ms())))
}

fn kinds(rig: &mut Rig) -> Vec<&'static str> {
    rig.read(|m, _| {
        m.rows()
            .iter()
            .map(|row| match row.kind {
                RowKind::User { .. } => "user",
                RowKind::Assistant { .. } => "reply",
                RowKind::Reasoning { .. } => "reasoning",
                RowKind::Notice { error: true, .. } => "error",
                RowKind::Notice { .. } => "notice",
                RowKind::Footer(_) => "footer",
                _ => "other",
            })
            .collect()
    })
}

#[core::prelude::v1::test]
fn a_failed_request_counts_down_under_the_newest_row_and_goes_when_it_is_answered() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    assert!(rig.layout().get("activity").is_ok());
    // It failed three seconds ago and waits for twelve.
    rig.model(|m, cx| m.on_event_at(&retry(waiting(2, 12, false)), NOW_MS - 3_000, cx));
    assert_eq!(
        progress(&mut rig).as_deref(),
        Some("Trying again in 9 seconds \u{b7} Attempt 2 of 4")
    );
    let newest = rig.key_of(0);
    let layout = rig.layout();
    // In the place of the dots, on the row's left edge, inside its lane.
    assert!(layout.get("activity").is_err());
    let (row, lane) = (
        layout.bounds("request-retry"),
        layout.bounds(&format!("lane:{newest}")),
    );
    assert!((row.left() - lane.left()).as_f32().abs() < 0.5);
    assert!(
        row.bottom() <= lane.bottom() + px(0.5),
        "the row was measured with it"
    );
    assert!(
        (layout.bounds("request-retry-icon").left() - lane.left())
            .as_f32()
            .abs()
            < 0.5
    );
    // The seconds are counted on screen: the once-a-second redraw runs.
    let view = rig.view.clone();
    assert!(rig.cx.update(|cx| view.read(cx).ticking()));

    // The try: no countdown and nothing to hurry, the row stays until it is answered.
    rig.emit(trying(2));
    assert_eq!(
        progress(&mut rig).as_deref(),
        Some("Trying again \u{b7} Attempt 2 of 4")
    );
    assert!(rig.layout().get("request-retry-now").is_err());
    assert!(rig.layout().get("request-retry-stop").is_ok());
    rig.cx.advance_clock(Duration::from_millis(1_100));
    rig.settle();
    assert!(
        !rig.cx.update(|cx| view.read(cx).ticking()),
        "no clock left to count"
    );

    rig.emit(retry(RetryEvent::Over));
    rig.emit(text_delta("Because of the frame."));
    assert!(rig.layout().get("request-retry").is_err());
    assert!(
        rig.layout().get("activity").is_ok(),
        "the reply is being written"
    );
    assert_eq!(kinds(&mut rig), ["user", "reply"]);
}

#[core::prelude::v1::test]
fn retry_now_and_stop_ask_the_core_for_this_thread() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    rig.emit(retry(waiting(1, 5, false)));
    rig.click("request-retry-now");
    rig.click("request-retry-stop");
    assert_eq!(
        rig.backend.composer_ops(),
        [
            ComposerOp::RetryNow("s".into()),
            ComposerOp::Stop("s".into())
        ]
    );
}

#[core::prelude::v1::test]
fn a_reply_cut_off_goes_on_in_the_row_it_began() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    rig.emit(text_delta("The answer is fo"));
    rig.emit(retry(waiting(1, 5, false)));
    rig.emit(trying(1));
    rig.emit(retry(RetryEvent::Over));
    rig.emit(text_delta("rty-two."));
    assert_eq!(kinds(&mut rig), ["user", "reply"]);
    let whole = rig.read(|m, cx| m.copy_text(m.rows()[1].key, cx));
    assert_eq!(whole.as_deref(), Some("The answer is forty-two."));
}

/// The same with a try between the two that had only thought about it.
#[core::prelude::v1::test]
fn a_reply_goes_on_in_its_row_after_a_try_that_only_thought() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    rig.emit(text_delta("The answer is fo"));
    rig.emit(retry(waiting(1, 5, false)));
    rig.emit(retry(RetryEvent::Over));
    rig.emit(thinking("Where was I"));
    rig.emit(retry(waiting(2, 5, true)));
    assert_eq!(kinds(&mut rig), ["user", "reply"]);
    rig.emit(retry(RetryEvent::Over));
    rig.emit(text_delta("rty-two."));
    assert_eq!(kinds(&mut rig), ["user", "reply"]);
    let whole = rig.read(|m, cx| m.copy_text(m.rows()[1].key, cx));
    assert_eq!(whole.as_deref(), Some("The answer is forty-two."));
}

#[core::prelude::v1::test]
fn the_thinking_of_a_try_that_only_thought_leaves_the_screen() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    rig.emit(thinking("First the frame"));
    rig.emit(retry(waiting(1, 5, true)));
    assert_eq!(kinds(&mut rig), ["user"]);
    assert!(rig.layout().get("request-retry").is_ok());
    rig.emit(retry(RetryEvent::Over));
    rig.emit(thinking("First the frame, then the end"));
    rig.emit(text_delta("Done."));
    assert_eq!(kinds(&mut rig), ["user", "reasoning", "reply"]);

    // Thinking that belongs to a reply that is kept stays.
    rig.emit(retry(waiting(2, 5, false)));
    assert_eq!(kinds(&mut rig), ["user", "reasoning", "reply"]);
}

#[core::prelude::v1::test]
fn the_row_goes_with_the_turn_however_it_ends() {
    for (outcome, error, last) in [
        ("error", Some("Server error (503): busy"), "error"),
        ("interrupted", None, "notice"),
    ] {
        let mut rig = rig("s", Some(Vec::new()), PAGE);
        asked(&mut rig);
        rig.emit(retry(waiting(4, 5, false)));
        rig.emit(
            Recorded::TurnEnded {
                outcome: outcome.into(),
                error: error.map(str::to_string),
                text: String::new(),
                user_row: Some(0),
                last_row: None,
            }
            .to_core("s"),
        );
        assert_eq!(progress(&mut rig), None);
        assert!(rig.layout().get("request-retry").is_err());
        assert_eq!(kinds(&mut rig)[1], last);
    }
}

/// A thread opened while its turn waits shows what is left of the wait.
#[core::prelude::v1::test]
fn a_thread_opened_during_the_wait_shows_the_row() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    let backend = rig.backend.clone();
    backend.set_retrying(Some(waiting(3, 20, false)));
    backend.set_history(
        "running",
        vec![HistoryItem::User {
            text: "Go on".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: None,
            skills: Vec::new(),
        }],
    );
    let mut controls = backend.controls("running").unwrap();
    controls.running = true;
    backend.set_controls("running", controls);
    let running = rig
        .cx
        .update(|cx| cx.new(|cx| ThreadModel::new("running", backend, cx).with_clock(|| NOW_MS)));
    rig.settle();
    let shown = rig.cx.update(|cx| {
        let model = running.read(cx);
        (
            model.request_retry().map(|r| r.progress(NOW_MS)),
            model.retry_row() == model.rows().last().map(|row| row.key),
        )
    });
    assert_eq!(
        shown,
        (
            Some("Trying again in 20 seconds \u{b7} Attempt 3 of 4".to_string()),
            true
        )
    );
}

#[core::prelude::v1::test]
fn a_subagents_retry_is_a_line_under_its_task() {
    let mut rig = rig("s", Some(Vec::new()), PAGE);
    asked(&mut rig);
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        args: json!({"tasks": [{"goal": "one"}, {"goal": "two"}]}),
    });
    let child = |kind: &'static str, payload: serde_json::Value| CoreEvent::Subagent {
        session_id: "s".into(),
        kind,
        payload,
    };
    rig.emit(child(
        "subagent.start",
        json!({"subagent_id": "b", "task_index": 1, "goal": "two"}),
    ));
    rig.model(|m, cx| m.expand_all(cx));
    rig.emit(child(
        "subagent.retry",
        json!({"subagent_id": "b", "task_index": 1, "state": "waiting", "error": "busy",
               "attempt": 1, "of": 4, "wait_ms": 5000}),
    ));
    let line = |rig: &mut Rig| {
        rig.layout()
            .dump()
            .entries
            .iter()
            .filter_map(|e| {
                e.path
                    .last()
                    .filter(|n| n.starts_with("subtask-retry:"))
                    .cloned()
            })
            .collect::<Vec<_>>()
    };
    let subtitle = |rig: &mut Rig| {
        rig.read(|m, _| {
            m.rows()
                .iter()
                .find_map(|row| match &row.kind {
                    RowKind::Work(group) => Some(group.entries[0].card.subtitle.clone()),
                    _ => None,
                })
                .unwrap()
        })
    };
    assert_eq!(line(&mut rig).len(), 1);
    assert_eq!(subtitle(&mut rig), "Trying a request again");
    // No row and no buttons of its own: the turn's own request did not fail.
    assert!(rig.layout().get("request-retry").is_err());
    rig.emit(child(
        "subagent.retry",
        json!({"subagent_id": "b", "task_index": 1, "state": "over"}),
    ));
    assert!(line(&mut rig).is_empty());
    assert_eq!(subtitle(&mut rig), "");
}
