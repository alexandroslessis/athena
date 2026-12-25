//! A subagent's composer in the right panel beside the thread's own, in the app (CP12.2): the same
//! request in both, an answer in each, two at the same moment, and which of the two the keyboard and
//! a message belong to.

use athena_core::Asker;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, Pixels};

use super::*;
use crate::testing::Layout;
use crate::thread::composer::ask::{Answer, Choice};
use crate::thread::composer::panel::KEY_GUARD;

/// The two composers, by the element each is in.
const MAIN: &str = "composer-area";
const PANE: &str = "subagent-composer-area";

fn asks(index: usize) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "t2".into(),
        prompt_id: format!("p{index}"),
        command: "rm -rf build".into(),
        description: "recursive delete".into(),
        choices: vec!["once", "session", "always", "deny"],
        asker: Some(Asker {
            id: format!("sa-{index}"),
            call: Some("d".into()),
            index,
            of: 2,
            title: "g".into(),
            background: false,
        }),
    }
}

/// The thread `t2` with two subagents that each ask (`p0`, then `p1`), and none in the panel.
fn two_ask() -> Ws {
    let mut ws = workspace((1200., 800.), UiState::default(), None);
    ws.open("t2");
    ws.backend.emit(CoreEvent::TurnStarted {
        session_id: "t2".into(),
        admission_id: "a".into(),
    });
    ws.backend.emit(CoreEvent::ToolStarted {
        session_id: "t2".into(),
        tool_id: "d".into(),
        name: "delegate_task".into(),
        args: serde_json::json!({"tasks": [{"goal": "one"}, {"goal": "two"}]}),
    });
    for index in 0..2usize {
        ws.backend.emit(CoreEvent::Subagent {
            session_id: "t2".into(),
            kind: "subagent.start",
            payload: serde_json::json!({"tool_call_id": "d", "task_index": index,
                "subagent_id": format!("sa-{index}"), "goal": "", "model": "m"}),
        });
        ws.backend.ask(asks(index));
    }
    ws.settle();
    ws
}

impl Ws {
    fn screen(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    /// Where `name` is in the composer `area`; none when it is not there.
    fn within(&mut self, area: &str, name: &str) -> Option<Bounds<Pixels>> {
        let screen = self.screen();
        let mut there = screen.dump().entries.iter().filter(|entry| {
            entry.path.iter().any(|part| part == area)
                && entry.path.last().is_some_and(|last| last == name)
        });
        let found = there.next().map(|entry| entry.bounds);
        assert!(there.next().is_none(), "two of {name} in {area}");
        found
    }

    fn click_on(&mut self, at: Bounds<Pixels>) {
        self.press_on(at);
        self.settle();
    }

    /// A click whose consequences are still to come.
    fn press_on(&mut self, at: Bounds<Pixels>) {
        let at = at.center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
                window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
            })
            .unwrap();
    }

    fn click_in(&mut self, area: &str, name: &str) {
        let at = self.within(area, name).unwrap_or_else(|| panic!("{name} in {area}"));
        self.click_on(at);
    }

    /// Clicks the line of subagent `index`: the panel opens on it.
    fn open_child(&mut self, index: u64) {
        let model = self.model.clone();
        let line = self.cx.update(|cx| {
            let thread = model.read(cx).thread().cloned().expect("open");
            let rows = thread.read(cx).rows();
            let entry = rows.iter().find_map(|row| match &row.kind {
                RowKind::Work(group) => group.entries.iter().find(|e| e.call_id == "d"),
                _ => None,
            });
            format!("subtask:{}", (entry.expect("the call").key << 16) | index)
        });
        let at = self.screen().bounds(&line);
        self.click_on(at);
    }

    fn past_guard(&mut self) {
        self.cx.advance_clock(KEY_GUARD + std::time::Duration::from_millis(10));
        self.settle();
    }

    fn hit(&mut self, key: &str) {
        self.cx.update_window(self.window, |_, window, cx| window.press(key, cx)).unwrap();
        self.settle();
    }

    fn typed(&mut self, text: &str) {
        self.cx.update_window(self.window, |_, window, cx| window.input(text, cx)).unwrap();
        self.settle();
    }

    fn pane_text(&mut self) -> String {
        let ws = self.ws.clone();
        self.cx.update(|cx| {
            let panel = ws.read(cx).right_panel().read(cx).subagents().read(cx);
            panel.composer().expect("a composer in the pane").read(cx).text(cx)
        })
    }

    /// The first request of each of the two composers: the thread's, the pane's.
    fn first_asks(&mut self) -> [Option<String>; 2] {
        let (model, ws) = (self.model.clone(), self.ws.clone());
        self.cx.update(|cx| {
            let main = model.read(cx).composer().cloned();
            let panel = ws.read(cx).right_panel().read(cx).subagents().read(cx);
            let pane = panel.composer().map(|view| view.read(cx).model().clone());
            [main, pane].map(|composer| {
                composer?.read(cx).current_ask().map(|request| request.prompt_id.clone())
            })
        })
    }

    fn answers(&self) -> Vec<(String, Answer)> {
        let ops = self.backend.composer_ops().into_iter();
        ops.filter_map(|op| match op {
            ComposerOp::Answer { prompt_id, answer } => Some((prompt_id, answer)),
            _ => None,
        })
        .collect()
    }
}

fn first(main: &str, pane: &str) -> [Option<String>; 2] {
    [main, pane].map(|id| (!id.is_empty()).then(|| id.to_string()))
}

fn said(id: &str, choice: Choice) -> (String, Answer) {
    (id.into(), Answer::Approval(choice))
}

/// CP11.22: a subagent's request marks its thread as the thread's own does. Its line leads to it:
/// the panel opens on that subagent, with its request and not the other one's.
#[core::prelude::v1::test]
fn a_waiting_subagent_marks_its_thread_and_its_line_leads_to_its_request() {
    let mut ws = two_ask();
    let model = ws.model.clone();
    let marked = |ws: &mut Ws| {
        let model = model.clone();
        ws.cx.update(|cx| {
            let row = model.read(cx).snapshot().thread("t2").unwrap().clone();
            (row.waiting, row.asking)
        })
    };
    assert_eq!(marked(&mut ws), (true, false));
    assert!(ws.screen().get("right-panel").is_err(), "it opens by a click");
    ws.open_child(1);
    assert_eq!(ws.first_asks(), first("p0", "p1"));
    ws.past_guard();
    ws.click_in(PANE, "approval-once");
    assert_eq!(marked(&mut ws).0, true, "the other still waits");
    ws.click_in(MAIN, "approval-once");
    assert_eq!(marked(&mut ws), (false, false));
}

#[core::prelude::v1::test]
fn an_answer_in_either_place_closes_the_request_in_both() {
    let mut ws = two_ask();
    ws.open_child(0);
    assert_eq!(ws.first_asks(), first("p0", "p0"));
    assert!(ws.within(MAIN, "ask-asker").is_some() && ws.within(PANE, "ask-asker").is_none());
    ws.past_guard();
    ws.click_in(PANE, "approval-deny");
    assert_eq!(ws.first_asks(), first("p1", ""));
    assert!(ws.within(PANE, "ask-panel").is_none());
    ws.open_child(1);
    ws.past_guard();
    ws.click_in(MAIN, "approval-once");
    assert_eq!(ws.first_asks(), first("", ""));
    assert!(ws.within(MAIN, "ask-panel").is_none() && ws.within(PANE, "ask-panel").is_none());
    assert_eq!(ws.answers(), [said("p0", Choice::Deny), said("p1", Choice::Once)]);
}

/// Both reach the core, which takes the first; the second is nothing, and no error.
#[core::prelude::v1::test]
fn two_answers_at_the_same_moment_are_one() {
    let mut ws = two_ask();
    ws.open_child(0);
    ws.past_guard();
    let deny = ws.within(PANE, "approval-deny").unwrap();
    let once = ws.within(MAIN, "approval-once").unwrap();
    ws.press_on(deny);
    ws.press_on(once);
    ws.settle();
    assert_eq!(ws.answers(), [said("p0", Choice::Deny), said("p0", Choice::Once)]);
    assert_eq!(ws.first_asks(), first("p1", ""), "the other subagent's is not answered");
    assert!(ws.screen().get("toast").is_err());
}

/// The keyboard is in one of the two, and its keys and its text are that one's.
#[core::prelude::v1::test]
fn keys_and_text_go_to_the_composer_that_has_the_keyboard() {
    let mut ws = two_ask();
    ws.open_child(1);
    ws.past_guard();
    // Escape in the pane's empty input denies what waits there, not the thread's first.
    ws.click_in(PANE, "subagent-input");
    ws.hit("escape");
    assert_eq!(ws.answers(), [said("p1", Choice::Deny)]);
    assert_eq!(ws.first_asks(), first("p0", ""));
    // The keyboard stays in the pane.
    ws.typed("for the subagent");
    assert_eq!((ws.pane_text().as_str(), ws.composer_text().as_str()), ("for the subagent", ""));
    // A new request does not take it from a text being written.
    ws.backend.ask(CoreEvent::ApprovalRequested {
        session_id: "t2".into(),
        prompt_id: "p2".into(),
        command: "ls".into(),
        description: "d".into(),
        choices: vec!["once", "deny"],
        asker: match asks(1) {
            CoreEvent::ApprovalRequested { asker, .. } => asker,
            _ => None,
        },
    });
    ws.settle();
    ws.typed("!");
    assert_eq!(ws.pane_text(), "for the subagent!");
    // And in the thread's composer the keys are its own.
    ws.click_in(MAIN, "composer-input");
    ws.past_guard();
    ws.typed("for the thread");
    assert_eq!(ws.composer_text(), "for the thread");
    assert_eq!(ws.pane_text(), "for the subagent!");
    assert_eq!(ws.answers().len(), 1);
}

/// A message in the pane declines the subagent's own requests, in both places; the other
/// subagent's and what is written to the thread stay.
#[core::prelude::v1::test]
fn a_message_in_the_pane_declines_only_its_subagents_requests() {
    let mut ws = two_ask();
    ws.type_into_composer("for the thread");
    ws.open_child(0);
    ws.past_guard();
    ws.click_in(PANE, "subagent-input");
    ws.typed("only look at it");
    ws.hit("enter");
    let sent = ComposerOp::MessageSubagent {
        session: "t2".into(),
        call: "d".into(),
        index: 0,
        text: "only look at it".into(),
        declines: vec!["p0".into()],
    };
    assert!(ws.backend.composer_ops().contains(&sent), "{:?}", ws.backend.composer_ops());
    assert!(ws.answers().is_empty(), "the core answers it, with the message");
    assert_eq!(ws.first_asks(), first("p1", ""));
    assert_eq!((ws.pane_text().as_str(), ws.composer_text().as_str()), ("", "for the thread"));
}

/// The subagent ends while it is written to: the words that follow go on where they were (CP12.3),
/// and above all not into the thread's message.
#[core::prelude::v1::test]
fn what_is_typed_as_the_subagent_ends_does_not_land_in_the_threads_message() {
    let mut ws = two_ask();
    ws.open_child(1);
    ws.past_guard();
    ws.click_in(PANE, "subagent-input");
    ws.typed("look in");
    ws.backend.emit(CoreEvent::Subagent {
        session_id: "t2".into(),
        kind: "subagent.complete",
        payload: serde_json::json!({"tool_call_id": "d", "task_index": 1, "subagent_id": "sa-1",
            "status": "completed", "summary": "done", "duration_seconds": 3.0}),
    });
    ws.settle();
    ws.typed(" src");
    assert_eq!((ws.pane_text().as_str(), ws.composer_text().as_str()), ("look in src", ""));
}
