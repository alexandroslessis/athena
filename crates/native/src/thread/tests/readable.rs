//! CP12.12, headless with real text: a long code block and a long output are folded and opened by
//! a click or by Find, the wrap switches are kept, the to-do list is a checklist whose step at work
//! is named while the turn runs, and a failed turn says what happened in plain words with its
//! buttons and the provider's text under "Details".

use std::cell::RefCell;
use std::rc::Rc;

use athena_core::{CoreEvent, Outcome};
use athena_llm::conversation::message::MessageErrorKind;
use serde_json::json;

use super::*;
use crate::model::backend::ThreadOp;
use crate::thread::OpenScreen;
use crate::thread::blocks;

fn code_history() -> Vec<HistoryItem> {
    let code = (1..=40)
        .map(|i| format!("let x{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");
    vec![
        HistoryItem::User {
            text: "Show me".into(),
            images: Vec::new(),
            files: Vec::new(),
            at_ms: NOW_MS,
            row: Some(1),
            skills: Vec::new(),
        },
        HistoryItem::Assistant {
            text: format!("```rust\n{code}\n```"),
            at_ms: NOW_MS,
        },
    ]
}

fn row_height(rig: &mut Rig, ix: usize) -> f32 {
    let key = rig.key_of(ix);
    rig.layout()
        .bounds(&format!("lane:{key}"))
        .size
        .height
        .as_f32()
}

#[core::prelude::v1::test]
fn a_long_code_block_is_folded_until_asked() {
    let mut rig = rig_sized("s", Some(code_history()), PAGE, (900., 1400.), false);
    let folded = row_height(&mut rig, 1);
    assert!(folded < 500., "twenty lines of the forty: {folded}");
    assert_eq!(rig.reads("fold-code").as_deref(), Some("Show all 40 lines"));
    rig.click("fold-code");
    assert!(row_height(&mut rig, 1) > folded + 300.);
    assert_eq!(rig.reads("fold-code").as_deref(), Some("Show less"));
    rig.click("fold-code");
    assert!((row_height(&mut rig, 1) - folded).abs() < 1.);
}

#[core::prelude::v1::test]
fn find_opens_the_folded_block_that_holds_a_match() {
    let mut rig = rig_sized("s", Some(code_history()), PAGE, (900., 1400.), false);
    let folded = row_height(&mut rig, 1);
    rig.model(|m, cx| {
        m.open_find(cx);
        m.set_find_query("x39", false, cx);
    });
    rig.cx
        .advance_clock(std::time::Duration::from_millis(500));
    rig.settle();
    assert!(row_height(&mut rig, 1) > folded + 300., "unfolded for the match");
}

#[core::prelude::v1::test]
fn the_wrap_switch_of_code_is_one_choice_for_all_blocks() {
    let mut rig = rig_sized("s", Some(code_history()), PAGE, (900., 1400.), false);
    assert!(rig.cx.update(|cx| blocks::prefs(cx).wrap_code));
    rig.click("wrap-code");
    assert!(!rig.cx.update(|cx| blocks::prefs(cx).wrap_code));
    assert!(!rig.cx.update(|cx| blocks::prefs(cx).wrap_output), "output has its own");
}

#[core::prelude::v1::test]
fn a_long_output_shows_its_end_until_asked() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 1400.), false);
    let output = (1..=40)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let entry = emit_output(&mut rig, &output);
    let list = |rig: &mut Rig| {
        rig.layout()
            .bounds(&format!("output:{entry}"))
            .size
            .height
            .as_f32()
    };
    let folded = list(&mut rig);
    assert_eq!(
        rig.reads(&format!("fold-button:{entry}")).as_deref(),
        Some("Show all 40 lines")
    );
    rig.click(&format!("fold-button:{entry}"));
    assert!((list(&mut rig) - folded * 2.).abs() < 1., "{folded}");
}

#[core::prelude::v1::test]
fn the_to_do_list_is_a_checklist_and_names_its_step_while_the_turn_runs() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 900.), false);
    let todos = json!([
        {"id": "1", "content": "Read the parser", "status": "completed"},
        {"id": "2", "content": "Move it to its own crate", "status": "in_progress"},
        {"id": "3", "content": "Run the tests", "status": "pending"},
    ]);
    rig.emit(started());
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "t".into(),
        name: "todo_list".into(),
        args: json!({"todos": todos}),
    });
    rig.emit(CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "t".into(),
        name: "todo_list".into(),
        text: json!({"todos": todos}).to_string(),
        is_error: false,
    });
    assert_eq!(
        rig.reads("activity-step").as_deref(),
        Some("Move it to its own crate")
    );
    let entry = rig.read(|m, _| {
        assert_eq!(m.todos().len(), 3);
        match &m.rows()[0].kind {
            RowKind::Work(g) => g.entries[0].key,
            _ => panic!("a call"),
        }
    });
    rig.click(&format!("entry-head:{entry}"));
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .apart("todo-step:65536", "todo-step:65537")
        .apart("todo-step:65537", "todo-step:65538")
        .inside("todo-step:65538", "timeline");
    check.assert();
}

/// A turn that ends in a provider's error of `kind`.
fn failed(rig: &mut Rig, kind: MessageErrorKind, detail: &str) {
    rig.model(|m, _| m.expect_prompt("a", "the prompt"));
    rig.emit(CoreEvent::TurnStarted {
        session_id: "s".into(),
        admission_id: "a".into(),
    });
    let mut end = Recording::fixture()
        .events_for("s")
        .into_iter()
        .find(|e| matches!(e, CoreEvent::TurnEnded { .. }))
        .expect("the recording ends its turn");
    if let CoreEvent::TurnEnded { end, .. } = &mut end {
        end.outcome = Outcome::Error;
        end.error = Some(detail.to_string());
        end.failure = Some((kind, detail.to_string()));
        end.persisted.user_row_ids = vec![5];
        end.persisted.final_assistant_row_id = None;
    }
    rig.emit(end);
}

#[core::prelude::v1::test]
fn a_failed_turn_says_what_happened_and_offers_what_helps() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 700.), false);
    let detail = "Authentication error: 401 Unauthorized, invalid x-api-key";
    failed(&mut rig, MessageErrorKind::Authentication, detail);
    let key = rig.read(|m, _| {
        m.rows()
            .iter()
            .find(|r| matches!(r.kind, RowKind::Failure { .. }))
            .expect("the failure")
            .key
    });
    let footer = rig.read(|m, _| m.newest_footer().expect("a footer"));
    assert_eq!(
        rig.reads(&format!("failure-title:{key}")).as_deref(),
        Some("The provider refused the API key.")
    );
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .same_row(
            &format!("failure-providers:{key}"),
            &format!("failure-retry:{key}"),
        )
        .apart(
            &format!("failure-providers:{key}"),
            &format!("failure-retry:{key}"),
        )
        .inside(&format!("failure-actions:{key}"), "timeline");
    check.assert();
    assert!(layout.get(&format!("failure-raw:{key}")).is_err(), "behind Details");

    rig.click(&format!("failure-details:{key}"));
    assert!(rig.layout().get(&format!("failure-raw:{key}")).is_ok());
    rig.clear_clipboard();
    rig.click(&format!("failure-copy:{key}"));
    assert_eq!(rig.clipboard(), detail);

    let sent: Rc<RefCell<Vec<OpenScreen>>> = Rc::default();
    let seen = sent.clone();
    rig.cx.update(|cx| {
        cx.on_action(move |a: &OpenScreen, _| seen.borrow_mut().push(a.clone()));
    });
    rig.click(&format!("failure-providers:{key}"));
    assert_eq!(
        sent.borrow().as_slice(),
        [OpenScreen {
            screen: "providers".into(),
            target: String::new()
        }]
    );

    // One Retry in sight: the error's, not the footer's too.
    assert!(rig.read(|m, _| m.failure_offers_retry(footer)));
    rig.click(&format!("failure-retry:{key}"));
    assert!(matches!(
        rig.backend.thread_ops().as_slice(),
        [ThreadOp::Retry { user_row: 5, .. }]
    ));
}

#[core::prelude::v1::test]
fn a_conversation_too_long_for_the_model_has_no_retry() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 700.), false);
    failed(&mut rig, MessageErrorKind::ContextLengthExceeded, "too many tokens");
    let footer = rig.read(|m, _| m.newest_footer().expect("a footer"));
    assert!(!rig.read(|m, _| m.failure_offers_retry(footer)));
    assert!(
        rig.layout()
            .dump()
            .entries
            .iter()
            .all(|e| !e.path.last().is_some_and(|n| n.starts_with("failure-retry")))
    );
}

fn emit_output(rig: &mut Rig, output: &str) -> u64 {
    rig.emit(started());
    rig.emit(CoreEvent::ToolStarted {
        session_id: "s".into(),
        tool_id: "t".into(),
        name: "terminal".into(),
        args: json!({"command": "make"}),
    });
    rig.emit(CoreEvent::ToolCompleted {
        session_id: "s".into(),
        tool_id: "t".into(),
        name: "terminal".into(),
        text: json!({"output": output, "exit_code": 0, "duration_ms": 5}).to_string(),
        is_error: false,
    });
    let entry = rig.read(|m, _| match &m.rows()[0].kind {
        RowKind::Work(g) => g.entries[0].key,
        _ => panic!("a call"),
    });
    rig.click(&format!("entry-head:{entry}"));
    entry
}

#[core::prelude::v1::test]
fn long_lines_of_output_wrap_once_the_switch_is_on() {
    let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 900.), false);
    let entry = emit_output(&mut rig, &format!("short\n{}\nend", "word ".repeat(80)));
    let height = |rig: &mut Rig| {
        rig.layout()
            .bounds(&format!("output:{entry}"))
            .size
            .height
            .as_f32()
    };
    let line = crate::thread::cards::line_h();
    assert!((height(&mut rig) - 3. * line).abs() < 1., "a line each");
    rig.click(&format!("wrap-output:{entry}"));
    let wrapped = height(&mut rig);
    assert!(wrapped >= 5. * line, "{wrapped}");
    assert!((wrapped / line).fract().min(1. - (wrapped / line).fract()) < 0.05, "{wrapped}");
    rig.click(&format!("wrap-output:{entry}"));
    assert!((height(&mut rig) - 3. * line).abs() < 1.);
}

#[core::prelude::v1::test]
fn a_short_block_cut_with_a_long_one_can_be_shown_whole_too() {
    let mut items = code_history();
    let HistoryItem::Assistant { text, .. } = &mut items[1] else {
        panic!("the reply");
    };
    text.push_str(&format!("\n\n```text\n{}```", format!("{}\n", "word ".repeat(40)).repeat(15)));
    let mut rig = rig_sized("s", Some(items), PAGE, (900., 1800.), false);
    let buttons = rig
        .layout()
        .dump()
        .entries
        .iter()
        .filter(|e| e.path.last().is_some_and(|n| n == "fold-code"))
        .count();
    assert_eq!(buttons, 2);
}

#[core::prelude::v1::test]
fn a_long_step_does_not_shorten_the_working_for_label() {
    let label = |step: String| {
        let mut rig = rig_sized("s", Some(Vec::new()), PAGE, (900., 900.), false);
        let todos = json!([{"id": "1", "content": step, "status": "in_progress"}]);
        rig.emit(started());
        for (id, name, args) in [
            ("a", "todo_list", json!({"todos": todos})),
            ("b", "terminal", json!({"command": "make"})),
        ] {
            rig.emit(CoreEvent::ToolStarted {
                session_id: "s".into(),
                tool_id: id.into(),
                name: name.into(),
                args,
            });
            if id == "a" {
                rig.emit(CoreEvent::ToolCompleted {
                    session_id: "s".into(),
                    tool_id: id.into(),
                    name: name.into(),
                    text: json!({"todos": todos}).to_string(),
                    is_error: false,
                });
            }
        }
        let key = rig.key_of(0);
        let layout = rig.layout();
        layout
            .check()
            .inside(&format!("work-step:{key}"), &format!("work-head:{key}"))
            .apart(&format!("work-label:{key}"), &format!("work-step:{key}"))
            .assert();
        layout.bounds(&format!("work-label:{key}")).size.width
    };
    assert!((label("Move the parser ".repeat(20)) - label("Move".into())).abs() < px(1.));
}

/// A thread opened while its turn runs reads the turn back when it ends; the store has the
/// failure too, and it is said once, with its Retry.
#[core::prelude::v1::test]
fn a_failed_turn_read_back_from_the_store_says_so_once() {
    let question = code_history().remove(0);
    let mut rig = rig_sized("s", Some(vec![question.clone()]), PAGE, (900., 700.), false);
    rig.emit(text_delta("the end"));
    let detail = "Authentication error: 401 Unauthorized";
    rig.backend.set_history(
        "s",
        vec![
            question,
            HistoryItem::Failed {
                text: "Your request was not processed.".into(),
                kind: MessageErrorKind::Authentication,
                error: detail.into(),
            },
            HistoryItem::TurnFooter {
                files: Vec::new(),
                user_row: Some(1),
                last_row: None,
                broken: true,
            },
        ],
    );
    let end = Recorded::TurnEnded {
        outcome: "error".into(),
        error: Some(detail.into()),
        text: String::new(),
        user_row: Some(1),
        last_row: None,
        failure: Some((MessageErrorKind::Authentication, detail.into())),
    };
    rig.emit(end.to_core("s"));
    let failures: Vec<u64> = rig.read(|m, _| {
        let failed = |r: &&crate::thread::model::Row| matches!(r.kind, RowKind::Failure { .. });
        m.rows().iter().filter(failed).map(|r| r.key).collect()
    });
    assert_eq!(failures.len(), 1);
    assert_eq!(rig.read(|m, _| m.rows().len()), 3, "the prompt, the failure, the footer");
    assert!(rig.read(|m, _| m.retry_footer_of(failures[0])).is_some());
    assert_eq!(
        rig.reads(&format!("failure-title:{}", failures[0])).as_deref(),
        Some("The provider refused the API key.")
    );
}
