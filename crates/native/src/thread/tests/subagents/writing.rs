//! A subagent's composer in the right panel (CP12.2): what is written goes to the subagent on
//! screen; what waits there is that one's own; a message declines it; a draft for each; the bar of
//! one that takes no message; and all of it at the panel's narrowest and in a low window. Both
//! composers at once: `composer/wiring_tests/in_pane.rs`.

use athena_core::Asker;
use gpui_kit::test::TestWindowExt as _;

use super::*;
use crate::thread::composer::ComposerView;
use crate::thread::composer::ask::{Answer, Choice};
use crate::thread::composer::child::{PLACEHOLDER, REDIRECT_HINT};
use crate::thread::composer::panel::KEY_GUARD;

fn running(count: usize) -> Both {
    on(empty(), count)
}

/// `rig` with `count` subagents running and none open.
fn on(mut rig: Both, count: usize) -> Both {
    rig.emit(started());
    rig.emit(delegate(&["one", "two", "three"][..count]));
    for index in 0..count {
        rig.emit(start(index));
    }
    rig
}

fn view(rig: &mut Both) -> Option<Entity<ComposerView>> {
    let panel = rig.panel.clone();
    rig.cx.update(|cx| panel.read(cx).subagents().read(cx).composer().cloned())
}

/// What its input holds; none without a composer.
fn written_there(rig: &mut Both) -> Option<String> {
    let view = view(rig)?;
    Some(rig.cx.update(|cx| view.read(cx).text(cx)))
}

/// Clicks the input and types.
fn write(rig: &mut Both, text: &str) {
    rig.click("subagent-input");
    let text = text.to_string();
    rig.with_window(|window, cx| window.input(&text, cx));
}

/// A key as the keyboard sends it.
fn key(rig: &mut Both, key: &str) {
    rig.with_window(|window, cx| window.press(key, cx));
}

fn message(index: usize, text: &str, declines: &[&str]) -> ComposerOp {
    ComposerOp::MessageSubagent {
        session: "s".into(),
        id: format!("sa-{index}"),
        text: text.into(),
        declines: declines.iter().map(|id| id.to_string()).collect(),
    }
}

fn past_guard(rig: &mut Both) {
    rig.cx.advance_clock(KEY_GUARD + std::time::Duration::from_millis(10));
    rig.settle();
}

fn asker(index: usize) -> Option<Asker> {
    Some(Asker {
        id: format!("sa-{index}"),
        call: Some("d".into()),
        index,
        of: 3,
        title: "g".into(),
        background: false,
    })
}

fn asks_four(index: usize, id: &str) -> CoreEvent {
    CoreEvent::ApprovalRequested {
        session_id: "s".into(),
        prompt_id: id.into(),
        command: format!("cargo run --example {}", "long-name-".repeat(30)),
        description: "runs a program".into(),
        choices: vec!["once", "session", "always", "deny"],
        asker: asker(index),
    }
}

fn asks_which(index: usize, id: &str) -> CoreEvent {
    CoreEvent::ClarifyRequested {
        session_id: "s".into(),
        prompt_id: id.into(),
        question: "Which of the two parsers do you mean?".into(),
        choices: vec!["The one in src/parse.rs".into(), "The one of the tests".into()],
        multi_select: false,
        asker: asker(index),
    }
}

#[core::prelude::v1::test]
fn a_message_reaches_the_subagent_and_waits_until_it_is_read() {
    let mut rig = running(1);
    open(&mut rig, 0);
    assert_eq!(shows(&mut rig, "subagent-input-hint").as_deref(), Some(PLACEHOLDER));
    rig.click("subagent-input");
    key(&mut rig, "enter");
    assert!(rig.backend.composer_ops().is_empty(), "nothing to send");
    assert!(there(&mut rig, "subagent-composer-stop-ground"), "the red Stop while nothing is written");
    write(&mut rig, "look in src");
    assert!(there(&mut rig, "subagent-composer-send-ground") && !there(&mut rig, "subagent-composer-stop-ground"));
    key(&mut rig, "shift-enter");
    rig.with_window(|window, cx| window.input("and in tests", cx));
    assert_eq!(written_there(&mut rig).as_deref(), Some("look in src\nand in tests"));
    key(&mut rig, "enter");
    assert_eq!(rig.backend.composer_ops(), [message(0, "look in src\nand in tests", &[])]);
    assert_eq!(written_there(&mut rig).as_deref(), Some(""));
    assert_eq!(
        shows(&mut rig, "subagent-sent:0").as_deref(),
        Some("Steer \u{b7} read at its next step")
    );
    let read = Change::Open(Step::Said { text: "look in src\nand in tests".into() });
    rig.emit(steps(0, 1, vec![(0, read)]));
    let said = card(&mut rig, 0, |_, run| {
        (run.sent.len(), matches!(run.rows[0].kind, ChildKind::Said(_)), run.rows[0].key)
    });
    assert_eq!((said.0, said.1), (0, true));
    assert!(!there(&mut rig, "subagent-sent:0"), "it is in the timeline now");
    assert_eq!(shows(&mut rig, &format!("step-said:{}", said.2)).as_deref(), Some("Steer"));
    // The keyboard stays for the next one.
    rig.with_window(|window, cx| window.input("more", cx));
    assert_eq!(written_there(&mut rig).as_deref(), Some("more"));
}

/// The hint stands where the typed text does and breaks its lines where that does: nothing jumps on
/// the first letter.
#[core::prelude::v1::test]
fn the_hint_is_where_the_text_goes() {
    for width in [crate::ui_state::right_panel::MIN, 560.] {
        let mut rig = on(beside(rig("s", Some(Vec::new()), PAGE), width), 1);
        rig.emit(asks(0, "p0"));
        open(&mut rig, 0);
        let hint = rig.layout().bounds("subagent-input-hint");
        write(&mut rig, REDIRECT_HINT);
        let input = view(&mut rig).map(|view| rig.cx.update(|cx| view.read(cx).input().clone()));
        let input = input.expect("a composer");
        let (first, last) = rig.cx.update(|cx| {
            let input = input.read(cx);
            let at = |at: usize| input.range_to_bounds(&(at..at)).expect("drawn");
            (at(0), at(REDIRECT_HINT.len()))
        });
        let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() < px(0.6);
        assert!(near(hint.left(), first.left()), "{width}: {hint:?} {first:?}");
        assert!(near(hint.top(), first.top()), "{width}: {hint:?} {first:?}");
        assert!(near(hint.bottom(), last.bottom()), "{width}: {hint:?} {last:?}");
        // Kit's own padding is as wide on the right.
        let area = rig.layout().bounds("subagent-input");
        assert!(near(area.right() - hint.right(), hint.left() - area.left()), "{hint:?} {area:?}");
    }
}

/// Send, then more typing: the button that was clicked is gone, and the keyboard is in the input.
#[core::prelude::v1::test]
fn after_a_click_on_send_the_keyboard_is_in_the_input() {
    let mut rig = running(1);
    open(&mut rig, 0);
    write(&mut rig, "look in src");
    rig.click("subagent-composer-send-ground");
    assert_eq!(rig.backend.composer_ops(), [message(0, "look in src", &[])]);
    rig.with_window(|window, cx| window.input("and in tests", cx));
    assert_eq!(written_there(&mut rig).as_deref(), Some("and in tests"));
}

/// The red Stop comes where Send was: the second click of a double click does not stop the subagent.
#[core::prelude::v1::test]
fn a_double_click_on_send_does_not_stop_the_subagent() {
    let mut rig = running(1);
    open(&mut rig, 0);
    write(&mut rig, "look in src");
    let at = rig.layout().bounds("subagent-composer-send-ground").center();
    rig.click_at(at);
    assert!(there(&mut rig, "subagent-composer-stop-ground"));
    rig.click_at(at);
    assert_eq!(rig.backend.composer_ops(), [message(0, "look in src", &[])]);
    past_guard(&mut rig);
    rig.click_at(at);
    let stop = ComposerOp::StopSubagent { session: "s".into(), id: "sa-0".into() };
    assert_eq!(rig.backend.composer_ops()[1..], [stop]);
}

/// The Stop of the message box was clicked: when the subagent ends the keyboard is in the panel, not
/// on a button that is gone. Back to the list it stays there.
#[core::prelude::v1::test]
fn a_clicked_stop_leaves_the_keyboard_in_the_panel() {
    let mut rig = running(2);
    open(&mut rig, 0);
    rig.click("subagent-composer-stop-ground");
    rig.emit(complete(0, "interrupted", ""));
    assert!(there(&mut rig, "subagent-bar"));
    let panel = rig.panel.clone();
    let mut held = false;
    rig.with_window(|window, cx| {
        held = panel.read(cx).subagents().read(cx).has_keyboard(window);
    });
    assert!(held);
}

/// The user goes to another thread before the core has said that it took the message: it is no draft
/// when they come back.
#[core::prelude::v1::test]
fn a_message_on_its_way_is_no_draft_after_leaving() {
    let mut rig = running(1);
    open(&mut rig, 0);
    write(&mut rig, "look in src");
    let (tab, model) = (rig.panel.clone(), rig.rig.model.clone());
    let tab = rig.cx.update(|cx| tab.read(cx).subagents().clone());
    let left = tab.clone();
    rig.with_window(|window, cx| {
        window.press("enter", cx);
        left.update(cx, |tab, cx| tab.set_thread(None, cx));
    });
    rig.with_window(|_, cx| tab.update(cx, |tab, cx| tab.set_thread(Some(model), cx)));
    assert_eq!(rig.backend.composer_ops(), [message(0, "look in src", &[])]);
    assert_eq!(written_there(&mut rig).as_deref(), Some(""));
}

#[core::prelude::v1::test]
fn it_takes_text_only() {
    let mut rig = running(1);
    open(&mut rig, 0);
    write(&mut rig, "/usage of @src/ma");
    for name in ["composer-suggest", "attach-button", "composer-hint"] {
        assert!(!there(&mut rig, name), "{name}");
    }
    let model = view(&mut rig).map(|view| rig.cx.update(|cx| view.read(cx).model().clone()));
    let model = model.expect("a composer");
    assert!(rig.cx.update(|cx| model.read(cx).mentions().is_none()));
    key(&mut rig, "enter");
    assert_eq!(rig.backend.composer_ops(), [message(0, "/usage of @src/ma", &[])]);
}

/// The red Stop stops the subagent on screen, once, and says that it is being stopped.
#[core::prelude::v1::test]
fn the_red_stop_stops_the_subagent() {
    let mut rig = running(2);
    open(&mut rig, 1);
    rig.click("subagent-composer-stop-ground");
    let stop = ComposerOp::StopSubagent { session: "s".into(), id: "sa-1".into() };
    assert_eq!(rig.backend.composer_ops(), [stop.clone()]);
    rig.click("subagent-composer-stop-ground");
    write(&mut rig, "too late");
    key(&mut rig, "enter");
    assert_eq!(rig.backend.composer_ops().len(), 1, "nothing goes to it now");
    assert_eq!(written_there(&mut rig).as_deref(), Some("too late"));
}

/// It ended first: the text is not lost, and the panel says it was not sent.
#[core::prelude::v1::test]
fn a_message_that_was_not_taken_stays_and_is_kept_after_the_end() {
    let mut rig = running(1);
    open(&mut rig, 0);
    write(&mut rig, "look in src");
    rig.backend.fail_with(Some("it has ended"));
    key(&mut rig, "enter");
    assert_eq!(written_there(&mut rig).as_deref(), Some("look in src"));
    assert!(card(&mut rig, 0, |_, run| run.sent.is_empty()));
    rig.emit(complete(0, "completed", "done"));
    assert_eq!(written_there(&mut rig), None, "no composer for one that has ended");
    assert_eq!(shows(&mut rig, "subagent-unsent-text").as_deref(), Some("look in src"));
    // What is typed on does not land anywhere else.
    let panel = rig.panel.clone();
    let mut held = false;
    rig.with_window(|window, cx| {
        held = panel.read(cx).subagents().read(cx).has_keyboard(window);
    });
    assert!(held);
    rig.click("subagent-unsent-copy");
    let copied = rig.cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("look in src"));
    rig.click("subagent-unsent-close");
    assert!(!there(&mut rig, "subagent-unsent") && there(&mut rig, "subagent-bar"));
}

#[core::prelude::v1::test]
fn each_subagent_keeps_its_own_draft() {
    let mut rig = running(2);
    open(&mut rig, 0);
    write(&mut rig, "for the first");
    open(&mut rig, 1);
    assert_eq!(written_there(&mut rig).as_deref(), Some(""));
    write(&mut rig, "for the second");
    rig.click("subagent-back");
    open(&mut rig, 0);
    assert_eq!(written_there(&mut rig).as_deref(), Some("for the first"));
    // The one sent is gone, the other stays.
    key_in_input(&mut rig, "enter");
    assert_eq!(rig.backend.composer_ops(), [message(0, "for the first", &[])]);
    open(&mut rig, 1);
    assert_eq!(written_there(&mut rig).as_deref(), Some("for the second"));
    open(&mut rig, 0);
    assert_eq!(written_there(&mut rig).as_deref(), Some(""));
}

fn key_in_input(rig: &mut Both, name: &str) {
    rig.click("subagent-input");
    key(rig, name);
}

/// The pane has the requests of the subagent on screen and of no other, and an answer there is that
/// one's.
#[core::prelude::v1::test]
fn what_waits_in_the_pane_is_the_subagents_own() {
    let mut rig = running(3);
    rig.emit(asks(1, "p1"));
    rig.emit(asks(0, "p0"));
    rig.emit(asks(0, "p0b"));
    open(&mut rig, 2);
    assert!(!there(&mut rig, "ask-panel"));
    open(&mut rig, 0);
    assert_eq!(shows(&mut rig, "subagent-input-hint").as_deref(), Some(REDIRECT_HINT));
    assert!(there(&mut rig, "approval-panel") && there(&mut rig, "ask-count"));
    assert!(!there(&mut rig, "ask-asker"), "the pane says whose it is");
    past_guard(&mut rig);
    rig.click("approval-deny");
    past_guard(&mut rig);
    rig.click("approval-once");
    open(&mut rig, 1);
    past_guard(&mut rig);
    rig.click("approval-once");
    let answers: Vec<_> = rig
        .backend
        .composer_ops()
        .into_iter()
        .filter_map(|op| match op {
            ComposerOp::Answer { prompt_id, answer } => Some((prompt_id, answer)),
            _ => None,
        })
        .collect();
    let says = |id: &str, choice| (id.to_string(), Answer::Approval(choice));
    assert_eq!(
        answers,
        [says("p0", Choice::Deny), says("p0b", Choice::Once), says("p1", Choice::Once)]
    );
    // Answered here, it does not come back while the core's word is on its way.
    rig.emit(steps(1, 1, vec![(0, said("on"))]));
    rig.emit(asks(2, "p2"));
    assert!(!there(&mut rig, "ask-panel"));
    rig.emit(answered("p1"));
    assert!(!there(&mut rig, "ask-panel"));
    assert_eq!(shows(&mut rig, "subagent-input-hint").as_deref(), Some(PLACEHOLDER));
    // Settled elsewhere: it goes here too.
    open(&mut rig, 2);
    assert!(there(&mut rig, "ask-panel"));
    rig.emit(answered("p2"));
    assert!(!there(&mut rig, "ask-panel"));
}

/// A message while requests wait declines those the user has seen, all of them and no other's.
#[core::prelude::v1::test]
fn a_message_declines_what_waits_and_says_what_to_do_instead() {
    let mut rig = running(2);
    open(&mut rig, 0);
    write(&mut rig, "use the other branch");
    rig.emit(asks(1, "other"));
    rig.emit(asks(0, "p0"));
    // It appeared as the message was on its way.
    key(&mut rig, "enter");
    assert_eq!(rig.backend.composer_ops(), [message(0, "use the other branch", &[])]);
    assert!(there(&mut rig, "ask-panel"));
    rig.emit(asks(0, "p0b"));
    past_guard(&mut rig);
    // Not taken: nothing is declined.
    write(&mut rig, "do not run it");
    rig.backend.fail_with(Some("it has ended"));
    key(&mut rig, "enter");
    assert!(there(&mut rig, "ask-panel"));
    rig.backend.fail_with(None);
    key(&mut rig, "enter");
    let sent = message(0, "do not run it", &["p0", "p0b"]);
    assert_eq!(rig.backend.composer_ops()[1..], [sent.clone(), sent]);
    assert!(!there(&mut rig, "ask-panel"));
    assert_eq!(written_there(&mut rig).as_deref(), Some(""));
    open(&mut rig, 1);
    assert!(there(&mut rig, "ask-panel"), "the other one still waits");
}

/// The panel in the pane has the keys only when the keyboard is in the pane's composer.
#[core::prelude::v1::test]
fn a_request_takes_the_keyboard_only_from_its_own_composer() {
    let mut rig = running(1);
    open(&mut rig, 0);
    rig.emit(asks(0, "p0"));
    past_guard(&mut rig);
    key(&mut rig, "enter");
    assert!(rig.backend.composer_ops().is_empty(), "the keyboard was not in the pane");
    rig.emit(answered("p0"));
    // Nor when nothing has it: that is the thread's own composer's.
    rig.with_window(|window, cx| window.blur(cx));
    rig.emit(asks(0, "p2"));
    past_guard(&mut rig);
    let mut nowhere = false;
    rig.with_window(|window, cx| nowhere = window.focused(cx).is_none());
    assert!(nowhere, "the pane took the keyboard");
    rig.emit(answered("p2"));
    rig.click("subagent-input");
    rig.emit(asks(0, "p1"));
    past_guard(&mut rig);
    key(&mut rig, "enter");
    let once = ComposerOp::Answer {
        prompt_id: "p1".into(),
        answer: Answer::Approval(Choice::Once),
    };
    assert_eq!(rig.backend.composer_ops(), [once]);
    // The input has it back.
    rig.with_window(|window, cx| window.input("go on", cx));
    assert_eq!(written_there(&mut rig).as_deref(), Some("go on"));
}

/// One that takes no message has the bar in the composer's place.
#[core::prelude::v1::test]
fn one_that_has_ended_has_a_bar_with_its_model_and_how_it_ended() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one", "two", "three"]));
    for index in 0..3 {
        rig.emit(child("subagent.start", index, json!({"model": "big", "effort": "high"})));
    }
    let ends = [("completed", "Completed in 12s"), ("failed", "Failed after 12s"), ("interrupted", "Stopped after 12s")];
    for (index, (status, says)) in ends.into_iter().enumerate() {
        open(&mut rig, index);
        assert!(there(&mut rig, "subagent-composer") && !there(&mut rig, "subagent-bar"));
        assert_eq!(shows(&mut rig, "subagent-runs-on").as_deref(), Some("big \u{b7} High"));
        rig.emit(complete(index, status, "so it is"));
        assert!(!there(&mut rig, "subagent-composer"));
        assert_eq!(shows(&mut rig, "subagent-bar-status").as_deref(), Some(says));
        assert_eq!(shows(&mut rig, "subagent-runs-on").as_deref(), Some("big \u{b7} High"));
        rig.layout().check().inside("subagent-bar-status", "subagent-bar").assert();
    }
}

/// A subagent the core has not started yet cannot be written to.
#[core::prelude::v1::test]
fn one_that_has_not_started_says_so() {
    let mut rig = empty();
    rig.emit(started());
    rig.emit(delegate(&["one"]));
    open(&mut rig, 0);
    assert_eq!(shows(&mut rig, "subagent-bar-status").as_deref(), Some("Starting\u{2026}"));
    rig.emit(start(0));
    assert!(there(&mut rig, "subagent-composer"));
}

/// Nothing is cut or leaves its place at the panel's narrowest, nor in the lowest window.
#[core::prelude::v1::test]
fn everything_fits_the_narrowest_panel_and_the_lowest_window() {
    let narrow = crate::ui_state::right_panel::MIN;
    let low = crate::ui_state::MIN_WINDOW.1;
    for height in [600., low] {
        let made = rig_sized("s", Some(Vec::new()), PAGE, (800., height), false);
        let made = beside_sized(made, narrow, height);
        let mut rig = on(made, 2);
        rig.emit(asks_four(0, "p0"));
        rig.emit(asks_which(1, "q1"));
        for (index, whole) in [
            (0, &["approval-deny", "approval-session", "approval-always", "approval-once"][..]),
            (1, &["ask-question", "ask-skip", "ask-send", "ask-actions"][..]),
        ] {
            open(&mut rig, index);
            let layout = rig.layout();
            let mut check = layout.check();
            for name in ["subagent-input-hint", "subagent-composer-footer", "subagent-composer-stop-ground"] {
                check.inside(name, "subagent-composer");
            }
            check
                .inside("subagent-composer-area", "subagent-detail")
                .inside("subagent-composer", "subagent-composer-area")
                .apart("subagent-header", "subagent-composer-area")
                .apart("subagent-runs-on", "subagent-composer-stop-ground");
            for name in whole {
                let part = layout.bounds(name);
                let area = layout.bounds("subagent-composer-area");
                assert!(part.left() >= area.left() + px(12.), "{name} {part:?} {area:?}");
                assert!(part.right() <= area.right() - px(24.), "{name} {part:?} {area:?}");
                if height > low {
                    check.inside(name, "subagent-composer-area").apart(name, "subagent-composer");
                }
            }
            check.assert();
            // The words go on in the input's second line and no further.
            let (hint, input) =
                (layout.bounds("subagent-input-hint"), layout.bounds("subagent-input"));
            assert!(hint.size.height <= input.size.height, "{hint:?} {input:?}");
        }
    }
}
