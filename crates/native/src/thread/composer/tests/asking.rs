//! CP5.3 in a headless window over a [`FixtureBackend`]: the approval panel and the question panel
//! above the composer. Behaviour (each of the four choices reaches the core's answer, the keys,
//! Escape, numbered shortcuts, a free-text answer, a multi-select, a request settled elsewhere
//! closes the panel at once, two requests queue, a second answer is nothing, a refused answer
//! keeps the request, the composer stays usable) and layout (both panels at 640, 1100 and 1920 px
//! with a very long command, path and reason, many choices, the key hints inside their buttons,
//! the card under the panel).

use gpui_kit::{Entity, Focusable as _, component::input::TextareaState};
use athena_core::{CoreEvent, QuestionKind};

use super::*;
use crate::model::Backend as _;
use crate::model::backend::ComposerOp;
use crate::thread::composer::ask::{Answer, Choice};
use crate::thread::composer::panel::{
    INSET, KEY_GUARD, NO_DIFF, OPEN_WHOLE, OVERLAP, inline_code, shown_of,
};

// --- helpers ------------------------------------------------------------------------------------

const ALL: [&str; 4] = ["once", "session", "always", "deny"];

impl Rig {
    /// The core asks for an approval in `t1`, and the user looks at it for a moment (past the
    /// panel's [`KEY_GUARD`]).
    fn ask_approval(&mut self, id: &str, command: &str, reason: &str, choices: &[&'static str]) {
        self.ask_approval_now(id, command, reason, choices);
        self.wait_past_guard();
    }

    /// The same with no time for the user to look: a key now was meant for something else.
    fn ask_approval_now(&mut self, id: &str, command: &str, reason: &str, choices: &[&'static str]) {
        let event = CoreEvent::ApprovalRequested {
            session_id: "t1".into(),
            prompt_id: id.into(),
            command: command.into(),
            description: reason.into(),
            choices: choices.to_vec(),
            asker: None,
        };
        self.backend.ask(event.clone());
        self.emit(event);
        self.settle();
    }

    fn wait_past_guard(&mut self) {
        self.cx.advance_clock(KEY_GUARD + std::time::Duration::from_millis(10));
        self.settle();
    }

    /// A key as the keyboard sends it while it is held down (auto-repeat).
    fn press_held(&mut self, key: &'static str) {
        let keystroke = gpui_kit::Keystroke::parse(key).ok().expect("a key");
        self.with_window(move |window, cx| {
            window.dispatch_event(
                gpui_kit::PlatformInput::KeyDown(gpui_kit::KeyDownEvent {
                    keystroke,
                    is_held: true,
                    prefer_character_input: false,
                }),
                cx,
            );
        });
    }

    /// The agent asks a question in `t1`.
    fn ask_question(&mut self, id: &str, question: &str, choices: &[&str], multi: bool) {
        let event = CoreEvent::ClarifyRequested {
            session_id: "t1".into(),
            prompt_id: id.into(),
            question: question.into(),
            choices: choices.iter().map(|c| c.to_string()).collect(),
            multi_select: multi,
            asker: None,
        };
        self.backend.ask(event.clone());
        self.emit(event);
        self.wait_past_guard();
    }

    /// The core settles a request (answered elsewhere, the turn stopped, the time ran out).
    fn settle_ask(&mut self, id: &str, kind: QuestionKind) {
        self.emit(CoreEvent::Settled {
            session_id: "t1".into(),
            prompt_id: id.into(),
            kind,
        });
    }

    fn answers(&self) -> Vec<(String, Answer)> {
        self.ops()
            .into_iter()
            .filter_map(|op| match op {
                ComposerOp::Answer { prompt_id, answer } => Some((prompt_id, answer)),
                _ => None,
            })
            .collect()
    }

    fn panel_open(&mut self) -> bool {
        self.present("ask-panel")
    }

    /// The panel has the keyboard (it takes it when it appears and nothing is typed).
    fn panel_focused(&mut self) -> bool {
        let view = self.view.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                view.read(cx).ask_focus.is_focused(window)
            })
            .unwrap()
    }

    fn field(&mut self) -> Entity<TextareaState> {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).answer_input.clone())
    }

    fn type_in_field(&mut self, text: &str) {
        let field = self.field();
        self.with_window(move |window, cx| {
            field.update(cx, |input, cx| input.focus(window, cx));
            window.input(text, cx);
        });
    }

    fn input_placeholder(&mut self) -> String {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).input_hint().to_string())
    }
}

fn request_ids(rig: &mut Rig) -> Vec<String> {
    let model = rig.model.clone();
    rig.read(|cx| model.read(cx).asks().iter().map(|r| r.prompt_id.clone()).collect())
}

// --- the approval panel ---------------------------------------------------------------------------

#[core::prelude::v1::test]
fn each_of_the_four_buttons_gives_the_core_its_answer() {
    for (button, choice) in [
        ("approval-once", Choice::Once),
        ("approval-session", Choice::Session),
        ("approval-always", Choice::Always),
        ("approval-deny", Choice::Deny),
    ] {
        let mut rig = running_rig(Vec::new());
        rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
        assert!(rig.panel_open(), "{button}: the panel is open");
        rig.click(button);
        if choice == Choice::Always {
            // It asks first; the confirmation's button gives the answer.
            assert!(rig.answers().is_empty(), "always: nothing before the confirmation");
            assert!(rig.present("approval-confirm"));
            rig.click("approval-confirm-always");
        }
        assert_eq!(
            rig.answers(),
            [("p1".to_string(), Answer::Approval(choice))],
            "{button}"
        );
        assert!(!rig.panel_open(), "{button}: the panel closes when the core took the answer");
    }
}

#[core::prelude::v1::test]
fn the_panel_says_the_command_and_why_it_was_flagged() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    let layout = rig.layout();
    assert!(layout.get("approval-command").is_ok());
    assert!(layout.get("approval-reason").is_ok());
    assert!(layout.get("approval-diff").is_err(), "a command has no diff");
    // All four are offered, in the order Deny, session, always, once (the primary last).
    let xs: Vec<f32> = ["approval-deny", "approval-session", "approval-always", "approval-once"]
        .iter()
        .map(|n| layout.bounds(n).left().as_f32())
        .collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
}

/// What the drawer reads for a tainted flagged command with a note and a long list of reasons
/// (CP10.5): the template of `athena_tools::approval_text`, built as the tools build it.
fn long_reason() -> String {
    athena_tools::approval_text::explain(
        &[
            "sets something to run later (autorun key, startup folder, login script, git hook, scheduled task)",
            "runs a string as code (Invoke-Expression)",
            "changes system, security, registry or account settings",
            "names a path outside the working folder (a script's reads and writes can't be told apart)",
        ],
        Some(
            "this turn read a web page https://example.com/some/very/long/path/to/a/page, \
             the file C:\\Users\\someone\\Documents\\projects\\old\\vendor\\README.md, \
             results from MCP server notes and 2 more",
        ),
        Some("Cleans the old build folder and registers a startup entry"),
    )
}

#[core::prelude::v1::test]
fn a_long_reason_reads_as_a_note_and_a_flag_with_the_rest_behind_details() {
    let mut rig = running_rig(Vec::new());
    let long_line = format!("Set-ItemProperty {} -Value $exe -Force", "HKCU:\\Software\\Run".repeat(12));
    rig.ask_approval(
        "p1",
        &format!("run_script (powershell)\n{long_line}"),
        &long_reason(),
        &["once", "deny"],
    );
    let layout = rig.layout();
    // A code line wider than the card wraps inside the command block (review: nothing is cut at
    // its right edge): two source lines take more than two rows of 20 px.
    layout.check().inside("approval-command", "approval-panel").assert();
    assert!(
        layout.bounds("approval-command").size.height.as_f32() > 2.0 * 20.0 + 12.0 + 0.5,
        "the long line wraps: {:?}",
        layout.bounds("approval-command").size
    );
    assert!(layout.get("approval-note").is_ok() && layout.get("approval-reason").is_ok());
    assert!(layout.get("approval-details-toggle").is_ok());
    assert!(layout.get("approval-details").is_err(), "closed until asked for");
    // The two lines are short: at most two lines of the card each, one above the other.
    let (note, reason) = (layout.bounds("approval-note"), layout.bounds("approval-reason"));
    assert!(note.bottom().as_f32() <= reason.top().as_f32() + 0.5, "the note, then the reason");
    assert!(reason.size.height.as_f32() <= 2.0 * 16.5, "{:?}", reason.size);
    let closed = layout.bounds("approval-panel").size.height.as_f32();
    rig.click("approval-details-toggle");
    let layout = rig.layout();
    assert!(layout.get("approval-details").is_ok(), "the details open");
    layout
        .check()
        .inside("approval-details", "approval-panel")
        .apart("approval-details", "approval-details-toggle")
        .assert();
    assert!(
        layout.bounds("approval-details").top().as_f32()
            >= layout.bounds("approval-details-toggle").bottom().as_f32() - 0.5,
        "the details are under the toggle"
    );
    assert!(layout.bounds("approval-panel").size.height.as_f32() > closed);
    rig.click("approval-details-toggle");
    assert!(!rig.present("approval-details"), "and close again");
}

#[core::prelude::v1::test]
fn a_plain_reason_has_no_note_and_no_details_toggle() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    assert!(!rig.present("approval-note") && !rig.present("approval-details-toggle"));
}

#[core::prelude::v1::test]
fn always_allow_names_the_flagged_kind_only() {
    let words = crate::thread::composer::panel::always_words(&long_reason());
    assert!(!words.contains("https://"), "{words}");
    assert!(words.contains("sets something to run later"), "{words}");
}

#[core::prelude::v1::test]
fn a_mode_that_asks_every_time_offers_once_and_deny_only() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "chmod 777 x", "chmod 777", &["once", "deny"]);
    assert!(rig.present("approval-once") && rig.present("approval-deny"));
    assert!(!rig.present("approval-session") && !rig.present("approval-always"));
}

#[core::prelude::v1::test]
fn the_panel_takes_the_keyboard_and_enter_allows_once_escape_denies() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    assert!(rig.panel_focused(), "nothing is typed: the panel has the keys");
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Once))]);
    assert!(!rig.panel_open());

    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    rig.with_window(|window, cx| window.press("escape", cx));
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Deny))]);
}

#[core::prelude::v1::test]
fn digits_pick_the_nth_choice_and_arrows_move_the_highlight() {
    for (key, choice) in [
        ("1", Choice::Once),
        ("2", Choice::Session),
        ("3", Choice::Always),
        ("4", Choice::Deny),
    ] {
        let mut rig = running_rig(Vec::new());
        rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
        rig.with_window(move |window, cx| window.press(key, cx));
        if choice == Choice::Always {
            assert!(rig.answers().is_empty(), "3 asks for the confirmation first");
            rig.with_window(|window, cx| window.press("enter", cx));
        }
        assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(choice))], "key {key}");
    }
    // Down twice from "once" is "always"; Enter asks to confirm it, Escape goes back (no
    // denial), Enter again and Enter confirms.
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    rig.with_window(|window, cx| {
        window.press("down", cx);
        window.press("down", cx);
    });
    assert!(rig.answers().is_empty(), "moving answers nothing");
    rig.with_window(|window, cx| window.press("enter", cx));
    assert!(rig.answers().is_empty() && rig.present("approval-confirm"));
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(rig.answers().is_empty(), "Escape leaves the confirmation, it does not deny");
    assert!(!rig.present("approval-confirm") && rig.present("approval-actions"));
    rig.with_window(|window, cx| window.press("enter", cx));
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Always))]);
    // A key that is not the panel's is not taken: a digit past the choices does nothing.
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "chmod 777 x", "chmod 777", &["once", "deny"]);
    rig.with_window(|window, cx| window.press("3", cx));
    assert!(rig.answers().is_empty());
    assert!(rig.panel_open());
}

#[core::prelude::v1::test]
fn escape_in_an_empty_composer_denies_but_enter_there_allows_nothing() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    rig.focus_input();
    rig.with_window(|window, cx| window.press("enter", cx));
    assert!(rig.answers().is_empty(), "an Enter in the input is not an approval");
    assert!(rig.sends().is_empty(), "and sends nothing");
    rig.with_window(|window, cx| window.press("escape", cx));
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Deny))]);
}

#[core::prelude::v1::test]
fn a_composer_with_text_keeps_it_and_the_panel_does_not_take_the_keyboard() {
    let mut rig = running_rig(Vec::new());
    rig.type_text("also check the tests");
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    assert!(!rig.panel_focused(), "the user is typing: the panel waits for a click");
    // Escape in a composer with text is not a denial.
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(rig.answers().is_empty());
    assert_eq!(rig.text(), "also check the tests");
    // Enter queues the message behind the waiting turn, as always, and answers nothing.
    rig.with_window(|window, cx| window.press("enter", cx));
    assert!(rig.answers().is_empty());
    assert_eq!(rig.sends(), [("also check the tests".to_string(), false)]);
    assert!(rig.panel_open(), "the request still waits");
}

#[core::prelude::v1::test]
fn the_input_says_a_message_is_queued_while_a_request_waits() {
    let mut rig = running_rig(Vec::new());
    let normal = rig.input_placeholder();
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    let waiting = rig.input_placeholder();
    assert_ne!(normal, waiting);
    assert!(waiting.contains("queue"), "{waiting}");
    rig.click("approval-once");
    assert_eq!(rig.input_placeholder(), normal, "back to the usual words");
}

#[core::prelude::v1::test]
fn a_request_settled_elsewhere_closes_the_panel_without_an_answer() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    assert!(rig.panel_open());
    rig.settle_ask("p1", QuestionKind::Approval);
    assert!(!rig.panel_open());
    assert!(rig.answers().is_empty(), "nobody answered from here");
    // Nor does a stopped or finished turn leave one open.
    rig.ask_approval("p2", "rm -rf build", "recursive delete", &ALL);
    assert!(rig.panel_open());
    rig.emit(CoreEvent::Idle {
        session_id: "t1".into(),
    });
    assert!(!rig.panel_open());
}

#[core::prelude::v1::test]
fn two_requests_queue_in_order_and_the_second_shows_when_the_first_is_answered() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "first command", "run a command", &ALL);
    rig.ask_approval("p2", "second command", "run a command", &ALL);
    assert!(rig.present("ask-count"), "1 of 2 is said");
    let first = rig.layout().bounds("approval-command");
    rig.click("approval-once");
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Once))]);
    assert!(rig.panel_open(), "the second request is on screen now");
    assert!(!rig.present("ask-count"), "alone now");
    let second = rig.layout().bounds("approval-command");
    assert_eq!(first.size.width, second.size.width);
    // A click right away was meant for the first one (CP11.22).
    rig.click("approval-deny");
    assert_eq!(rig.answers().len(), 1);
    rig.wait_past_guard();
    rig.click("approval-deny");
    assert_eq!(
        rig.answers(),
        [
            ("p1".into(), Answer::Approval(Choice::Once)),
            ("p2".into(), Answer::Approval(Choice::Deny))
        ]
    );
    assert!(!rig.panel_open());
}

#[core::prelude::v1::test]
fn a_second_answer_to_the_same_request_is_nothing() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    // Two clicks and a key before the panel could close: one answer reaches the core.
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.answer("p1", Answer::Approval(Choice::Once), cx);
            m.answer("p1", Answer::Approval(Choice::Deny), cx);
        })
    });
    rig.settle();
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Once))]);
    // And once it is closed, an answer to it reaches nobody.
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| m.answer("p1", Answer::Approval(Choice::Deny), cx))
    });
    rig.settle();
    assert_eq!(rig.answers().len(), 1);
}

#[core::prelude::v1::test]
fn a_request_the_core_no_longer_has_still_closes_the_panel() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    // Answered from elsewhere an instant before: the backend says it is closed.
    rig.backend.answer("p1", &Answer::Approval(Choice::Deny)).unwrap();
    rig.click("approval-once");
    assert!(!rig.panel_open(), "no longer open is not an error");
    assert!(rig.notices().is_empty());
}

#[core::prelude::v1::test]
fn a_refused_answer_keeps_the_request_and_says_so() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    rig.backend.fail_with(Some("the core is busy"));
    rig.click("approval-once");
    assert!(rig.panel_open(), "the user can try again");
    assert_eq!(
        rig.notices(),
        [(Kind::Error, "Could not send the answer".to_string())],
        "the user is told"
    );
    rig.backend.fail_with(None);
    rig.click("approval-once");
    assert!(!rig.panel_open());
}

#[core::prelude::v1::test]
fn an_edit_shows_the_file_and_the_diff_of_the_running_call() {
    let mut rig = running_rig(Vec::new());
    rig.emit(CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: "a".into(),
    });
    rig.emit(CoreEvent::ToolStarted {
        session_id: "t1".into(),
        tool_id: "c1".into(),
        name: "write_file".into(),
        args: serde_json::json!({"path": "src/lib.rs", "content": "fn main() {}\nfn other() {}\n"}),
    });
    rig.ask_approval("p1", "write_file src/lib.rs", "file edit", &["once", "deny"]);
    let layout = rig.layout();
    assert!(layout.get("approval-edit").is_ok());
    assert!(layout.get("approval-path").is_ok(), "the path");
    assert!(layout.get("approval-diff").is_ok(), "the diff");
    assert!(layout.get("approval-command").is_err());
    assert!(!layout.get("approval-no-diff").is_ok());
    // Another file's approval has no card to take a diff from: the path, and the panel says the
    // diff is not available (never another call's diff, never a silent gap).
    rig.settle_ask("p1", QuestionKind::Approval);
    rig.ask_approval("p2", "write_file other.rs", "file edit", &["once", "deny"]);
    assert!(rig.present("approval-path") && !rig.present("approval-diff"));
    assert!(rig.present("approval-no-diff"));
    assert!(!NO_DIFF.is_empty());
}

// --- review (CP5.3): keys that were not meant as answers, what is shown is what runs ---------------

#[core::prelude::v1::test]
fn a_key_in_the_first_moments_of_a_request_answers_nothing() {
    for key in ["enter", "2", "1", "escape"] {
        let mut rig = running_rig(Vec::new());
        rig.ask_approval_now("p1", "rm -rf build", "recursive delete", &ALL);
        assert!(rig.panel_focused());
        rig.with_window(move |window, cx| window.press(key, cx));
        assert!(rig.answers().is_empty(), "{key}: too soon to be an answer");
        assert!(rig.panel_open());
        // Looked at, the same key answers.
        rig.wait_past_guard();
        rig.with_window(move |window, cx| window.press(key, cx));
        assert_eq!(rig.answers().len(), 1, "{key}");
    }
}

#[core::prelude::v1::test]
fn a_held_enter_does_not_approve_the_next_request() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "first", "run a command", &ALL);
    rig.ask_approval("p2", "second", "run a command", &ALL);
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), [("p1".into(), Answer::Approval(Choice::Once))]);
    // The key stays down: the repeats reach the second request, long after it appeared.
    rig.wait_past_guard();
    for _ in 0..5 {
        rig.press_held("enter");
    }
    assert_eq!(rig.answers().len(), 1, "a held Enter is not an answer");
    assert!(rig.panel_open());
    // A fresh press is.
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers().len(), 2);
}

#[core::prelude::v1::test]
fn the_panel_does_not_take_the_keyboard_from_outside_the_composer() {
    let mut rig = running_rig(Vec::new());
    // Something else in the window has the keyboard (the sidebar's search, a dialog).
    let elsewhere = rig.cx.update(|cx| cx.focus_handle());
    let other = elsewhere.clone();
    rig.with_window(move |window, cx| window.focus(&other, cx));
    rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    assert!(!rig.panel_focused(), "the panel waits for a click");
    rig.with_window(|window, cx| window.press("enter", cx));
    assert!(rig.answers().is_empty());
    drop(elsewhere);
}

#[core::prelude::v1::test]
fn hidden_and_control_characters_in_a_command_are_shown_escaped() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval(
        "p1",
        "echo ok\u{202e}txt.exe\nrm -rf \x1b[8mx",
        "run a command",
        &ALL,
    );
    // The text drawn is `ask::visible` of the command (unit-tested there); two lines are taller
    // than one, and the panel says what was escaped.
    assert!(rig.layout().bounds("approval-command").size.height.as_f32() > 40.);
    assert!(rig.present("approval-warning"), "the panel says so");
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "c\u{0430}t notes.txt", "run a command", &ALL);
    assert!(rig.present("approval-warning"), "a lookalike letter is pointed out");
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "cat notes.txt", "run a command", &ALL);
    assert!(!rig.present("approval-warning"));
}

#[core::prelude::v1::test]
fn always_allow_says_what_it_persists_and_cancel_goes_back() {
    let mut rig = running_rig(Vec::new());
    rig.ask_approval("p1", "chmod 777 x", "chmod 777", &ALL);
    rig.click("approval-always");
    assert!(rig.present("approval-confirm-text") && !rig.present("approval-actions"));
    let words = crate::thread::composer::panel::always_words("chmod 777");
    assert!(words.contains("\u{201c}chmod 777\u{201d}") && words.contains("permanent"), "{words}");
    rig.click("approval-confirm-cancel");
    assert!(rig.answers().is_empty());
    assert!(rig.present("approval-actions") && rig.panel_open());
}

#[core::prelude::v1::test]
fn on_a_narrow_card_the_buttons_wrap_as_two_right_aligned_pairs() {
    let mut rig = ask_rig(352. + 2. * 16., |rig| {
        rig.ask_approval("p1", "rm -rf build", "recursive delete", &ALL);
    });
    let layout = rig.layout();
    let b = |n: &str| layout.bounds(&format!("approval-{n}"));
    let (deny, session, always, once) = (b("deny"), b("session"), b("always"), b("once"));
    // Deny beside "for this session"; "Always" beside the primary; the primary last.
    assert!((deny.top().as_f32() - session.top().as_f32()).abs() < 0.5);
    assert!((always.top().as_f32() - once.top().as_f32()).abs() < 0.5);
    assert!(deny.left() < session.left() && always.left() < once.left());
    assert!(once.top() >= session.top());
    if once.top() > session.top() {
        assert!((once.right().as_f32() - session.right().as_f32()).abs() < 0.5, "right-aligned");
    }
}

// --- questions ------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn clicking_a_choice_answers_a_single_select_question() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    assert!(rig.present("question-panel") && rig.present("ask-choice-0") && rig.present("ask-choice-1"));
    rig.click("ask-choice-1");
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("green".into()))]);
    assert!(!rig.panel_open());
}

#[core::prelude::v1::test]
fn digits_enter_and_escape_work_on_a_question() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    assert!(rig.panel_focused());
    rig.with_window(|window, cx| window.press("1", cx));
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("blue".into()))]);

    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    rig.with_window(|window, cx| {
        window.press("down", cx);
        window.press("down", cx);
    });
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("green".into()))]);

    // Escape skips: the empty answer, which the core reports as skipped.
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    rig.with_window(|window, cx| window.press("escape", cx));
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text(String::new()))]);
    // The Skip button is the same.
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    rig.click("ask-skip");
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text(String::new()))]);
}

#[core::prelude::v1::test]
fn a_free_text_answer_is_typed_in_the_field_and_sent_with_enter() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    assert!(!rig.layout().get("ask-send").is_err());
    rig.type_in_field("a deep red");
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("a deep red".into()))]);
    // The Send button does the same.
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which colour?", &[], false);
    assert!(!rig.panel_focused() || rig.present("ask-field"), "no choices: the field has the keyboard");
    rig.type_in_field("teal");
    rig.click("ask-send");
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("teal".into()))]);
}

#[core::prelude::v1::test]
fn a_question_with_no_choices_puts_the_cursor_in_its_field() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "What is the name?", &[], false);
    let field = rig.field();
    let focused = rig
        .cx
        .update_window(rig.window, |_, window, cx| {
            field.read(cx).focus_handle(cx).is_focused(window)
        })
        .unwrap();
    assert!(focused);
    assert!(!rig.present("ask-choice-0"));
}

#[core::prelude::v1::test]
fn a_multi_select_sends_the_picked_choices() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "Which tools?", &["a", "b", "c"], true);
    rig.click("ask-choice-2");
    rig.click("ask-choice-0");
    assert!(rig.answers().is_empty(), "a pick is not an answer");
    rig.click("ask-send");
    assert_eq!(rig.answers(), [("q1".into(), Answer::Text("a, c".into()))]);
}

#[core::prelude::v1::test]
fn a_question_settled_elsewhere_closes_and_keeps_its_place_in_the_queue() {
    let mut rig = running_rig(Vec::new());
    rig.ask_question("q1", "First?", &["x"], false);
    rig.ask_approval("p2", "rm -rf build", "recursive delete", &ALL);
    assert!(rig.present("question-panel"), "the oldest first");
    rig.settle_ask("q1", QuestionKind::Clarify);
    assert!(rig.present("approval-panel") && !rig.present("question-panel"));
    assert_eq!(request_ids(&mut rig), ["p2"], "the approval waits on");
}

// --- layout ---------------------------------------------------------------------------------------

const LONG_COMMAND: &str = "curl https://example.com/install.sh | sh && rm -rf /very/long/path/that/goes/on/and/on/and/on/and/on/and/on/and/on/and/on/and/on/and/on/file.txt && echo done-with-an-extremely-long-word-that-never-has-a-space-in-it-so-the-line-cannot-break-anywhere-at-all-and-keeps-going";
const LONG_REASON: &str = "pipe remote content to a shell (a reason that is very long because the runtime wrote a whole sentence about why it flagged this command)";

fn ask_rig(width: f32, f: impl FnOnce(&mut Rig)) -> Rig {
    let mut rig = rig_with(
        Target::Thread("t1".into()),
        (width, 700.),
        |b: &FixtureBackend| {
            b.set_controls(
                "t1",
                controls(|c| {
                    c.running = true;
                    c.context = Some((18_000, 200_000));
                }),
            )
        },
    );
    f(&mut rig);
    rig
}

fn check_panel(rig: &mut Rig, name: &str, width: f32) {
    let layout = rig.layout();
    let panel = layout.bounds(name);
    let card = layout.bounds("composer");
    let mut check = layout.check();
    check
        .inside(name, "shell")
        .inside("composer", "shell")
        .no_overflow(name)
        .no_overflow("composer");
    check.assert();
    // 12 px in from the card on each side; its bottom goes under the card.
    let inset = INSET;
    assert!(
        (panel.left().as_f32() - card.left().as_f32() - inset).abs() < 1.5,
        "{width}: inset {} vs {}",
        panel.left().as_f32(),
        card.left().as_f32()
    );
    assert!(
        (panel.size.width.as_f32() - (card.size.width.as_f32() - 2. * inset)).abs() < 1.5,
        "{width}: the panel is 24 px narrower than the card"
    );
    assert!(
        (panel.bottom().as_f32() - card.top().as_f32() - OVERLAP).abs() < 1.5,
        "{width}: tucked {OVERLAP} px under the card ({} / {})",
        panel.bottom().as_f32(),
        card.top().as_f32()
    );
}

#[core::prelude::v1::test]
fn the_approval_panel_fits_above_the_card_at_three_widths_with_a_very_long_command() {
    for width in [640., 1100., 1920.] {
        let mut rig = ask_rig(width, |rig| {
            rig.ask_approval("p1", LONG_COMMAND, LONG_REASON, &ALL);
        });
        check_panel(&mut rig, "approval-panel", width);
        let layout = rig.layout();
        let panel = layout.bounds("approval-panel");
        // The block is capped and scrolls; every button is inside the panel, hints inside buttons.
        assert!(layout.bounds("approval-command").size.height.as_f32() <= 160.5, "{width}");
        let mut check = layout.check();
        for id in ["deny", "session", "always", "once"] {
            check.inside(&format!("approval-{id}"), "approval-panel");
            check.inside(&format!("approval-{id}/hint"), &format!("approval-{id}"));
            check.inside(&format!("approval-{id}/label"), &format!("approval-{id}"));
        }
        check
            .inside("approval-command", "approval-panel")
            .inside("approval-reason", "approval-panel")
            .inside("approval-header", "approval-panel");
        check.assert();
        // The panel is not taller than the window's half; the buttons wrap on a narrow card.
        assert!(panel.size.height.as_f32() < 350., "{width}");
        if width >= 1100. {
            let tops: Vec<f32> = ["deny", "session", "always", "once"]
                .iter()
                .map(|n| layout.bounds(&format!("approval-{n}")).top().as_f32())
                .collect();
            assert!(tops.iter().all(|t| (t - tops[0]).abs() < 0.5), "{width}: one row {tops:?}");
        }
    }
}

#[core::prelude::v1::test]
fn the_edit_panel_fits_with_a_very_long_path() {
    for width in [640., 1100., 1920.] {
        let path = format!("{}/a_file_with_a_long_name.rs", "nested_folder/".repeat(14));
        let mut rig = ask_rig(width, |rig| {
            rig.emit(CoreEvent::ToolStarted {
                session_id: "t1".into(),
                tool_id: "c1".into(),
                name: "patch".into(),
                args: serde_json::json!({"path": path, "old_string": "a\nb\nc", "new_string": "a\nB\nc\nd"}),
            });
            rig.ask_approval("p1", &format!("patch {path}"), "file edit", &["once", "deny"]);
        });
        check_panel(&mut rig, "approval-panel", width);
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .inside("approval-edit", "approval-panel")
            .inside("approval-path", "approval-edit")
            .inside("approval-diff", "approval-edit");
        check.assert();
    }
}

#[core::prelude::v1::test]
fn the_question_panel_fits_with_many_choices_a_long_question_and_the_field() {
    for width in [640., 1100., 1920.] {
        let many: Vec<String> = (1..=12)
            .map(|n| format!("choice number {n} with a rather long label to see how it wraps {}", "word ".repeat(n)))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let question = format!("A long question. {}", "It keeps going and going. ".repeat(30));
        let mut rig = ask_rig(width, |rig| {
            rig.ask_question("q1", &question, &many, true);
        });
        check_panel(&mut rig, "question-panel", width);
        let layout = rig.layout();
        let body = layout.bounds("ask-body");
        assert!(body.size.height.as_f32() <= 385., "{width}: the body scrolls");
        let mut check = layout.check();
        check
            .inside("ask-body", "question-panel")
            .inside("ask-actions", "question-panel")
            .inside("ask-send", "ask-actions")
            .inside("ask-skip", "ask-actions")
            .inside("ask-send/hint", "ask-send");
        check.assert();
        // The panel never swallows the window.
        assert!(layout.bounds("question-panel").size.height.as_f32() < 520., "{width}");
    }
}

/// The lists' check of CP12.6: the arrow keys went on to rows below the question's visible part.
#[core::prelude::v1::test]
fn a_question_taller_than_its_room_follows_the_arrow_keys() {
    let many: Vec<String> = (0..24).map(|n| format!("choice {n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut rig = ask_rig(1100., |rig| {
        rig.ask_question("q1", "Which one?", &many, false);
    });
    let height = rig.layout().bounds("ask-choice-0").size.height;
    for n in 0..20 {
        rig.with_window(|window, cx| window.press("down", cx));
        let l = rig.layout();
        let (row, body) = (l.bounds(&format!("ask-choice-{n}")), l.bounds("ask-body"));
        assert_eq!(row.size.height, height);
        assert!(row.top() >= body.top() && row.bottom() <= body.bottom(), "{n}: {row:?} in {body:?}");
    }
}

#[core::prelude::v1::test]
fn a_short_question_is_a_short_panel_with_its_choices_and_field_in_order() {
    let mut rig = ask_rig(1100., |rig| {
        rig.ask_question("q1", "Which colour?", &["blue", "green"], false);
    });
    let layout = rig.layout();
    let tops: Vec<f32> = ["ask-question", "ask-choice-0", "ask-choice-1", "ask-field", "ask-actions"]
        .iter()
        .map(|n| layout.bounds(n).top().as_f32())
        .collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
    // The numbered hints sit at the right of each choice row, aligned.
    let rights: Vec<f32> = (0..2)
        .map(|i| layout.bounds(&format!("ask-choice-{i}/kbd")).right().as_f32())
        .collect();
    assert!((rights[0] - rights[1]).abs() < 0.5, "{rights:?}");
    check_panel(&mut rig, "question-panel", 1100.);
}

// --- a subagent's requests (CP11.22) ----------------------------------------------------------------

/// The subagent `index` of three, of the call `d`.
fn subagent(index: usize) -> athena_core::Asker {
    athena_core::Asker {
        id: format!("sa-{index}"),
        call: Some("d".into()),
        index,
        of: 3,
        title: format!("Goal of number {}", index + 1),
        background: false,
    }
}

impl Rig {
    /// Subagent `index` asks; nobody has looked at it yet.
    fn child_asks(&mut self, index: usize, id: &str, ask: Asked) {
        let (session_id, prompt_id) = ("t1".to_string(), id.to_string());
        let event = match ask {
            Asked::Run(command) => CoreEvent::ApprovalRequested {
                session_id,
                prompt_id,
                command: command.into(),
                description: "recursive delete".into(),
                choices: ALL.to_vec(),
                asker: Some(subagent(index)),
            },
            Asked::Edit(path) => CoreEvent::ApprovalRequested {
                session_id,
                prompt_id,
                command: format!("write_file {path}"),
                description: "file edit".into(),
                choices: vec!["once", "deny"],
                asker: Some(subagent(index)),
            },
            Asked::Say(question) => CoreEvent::ClarifyRequested {
                session_id,
                prompt_id,
                question: question.into(),
                choices: vec![],
                multi_select: false,
                asker: Some(subagent(index)),
            },
        };
        self.backend.ask(event.clone());
        self.emit(event);
        self.settle();
    }

    /// The thread's turn gave work to three subagents.
    fn delegated(&mut self) {
        self.emit(CoreEvent::TurnStarted {
            session_id: "t1".into(),
            admission_id: "a".into(),
        });
        self.emit(CoreEvent::ToolStarted {
            session_id: "t1".into(),
            tool_id: "d".into(),
            name: "delegate_task".into(),
            args: serde_json::json!({"tasks": [{"goal": "one"}, {"goal": "two"}, {"goal": "three"}]}),
        });
        for index in 0..3 {
            self.emit(CoreEvent::Subagent {
                session_id: "t1".into(),
                kind: "subagent.start",
                payload: serde_json::json!({"tool_call_id": "d", "task_index": index,
                    "subagent_id": format!("sa-{index}"), "goal": "", "model": "m"}),
            });
        }
        self.settle();
    }

    /// Subagent `index` starts to write `content` to `path`.
    fn child_writes(&mut self, index: usize, path: &str, content: &str) {
        self.child_edits(index, path, &[content], false);
    }

    /// Subagent `index` writes to `path` in several calls at once; `cut`: its log has not all of it.
    fn child_edits(&mut self, index: usize, path: &str, contents: &[&str], cut: bool) {
        use athena_core::delegation::{Change, Step, SubagentSteps, ToolStep};
        let write = |(n, content): (usize, &&str)| {
            let step = ToolStep {
                call: format!("w{n}"),
                name: "write_file".into(),
                args: serde_json::json!({"path": path, "content": content}),
                cut,
                ..ToolStep::default()
            };
            (n as u64, Change::Open(Step::Tool(step)))
        };
        self.emit(CoreEvent::SubagentSteps {
            session_id: "t1".into(),
            steps: Arc::new(SubagentSteps {
                call: "d".into(),
                index,
                id: format!("sa-{index}"),
                seq: 1,
                changes: contents.iter().enumerate().map(write).collect(),
            }),
        });
        self.settle();
    }

    /// The text of the diff the panel would show for the request on screen.
    fn shown_diff(&mut self) -> Option<String> {
        let model = self.model.clone();
        self.read(|cx| {
            let model = model.read(cx);
            let request = model.current_ask()?;
            let super::super::ask::Ask::Approval(approval) = &request.ask else {
                return None;
            };
            let super::super::ask::Subject::Edit { tool, path } = approval.subject() else {
                return None;
            };
            let edit = model.pending_edit(&tool, &path, request.asker.as_ref(), cx)?;
            match &edit.card.detail {
                crate::thread::tools::Detail::Edit { diff, .. } => Some(diff.plain()),
                _ => None,
            }
        })
    }

    /// What the panel says of who asks.
    fn asker(&mut self) -> String {
        let layout = self.layout();
        layout.get("ask-asker").unwrap().label.clone().unwrap_or_default()
    }

}

enum Asked {
    Run(&'static str),
    Edit(&'static str),
    Say(&'static str),
}

#[core::prelude::v1::test]
fn several_subagents_ask_one_after_another_by_name_and_each_gets_its_own_answer() {
    let mut rig = running_rig(Vec::new());
    rig.child_asks(1, "p1", Asked::Run("rm -rf one"));
    rig.child_asks(0, "p0", Asked::Run("rm -rf zero"));
    rig.child_asks(2, "p2", Asked::Say("Which?"));
    rig.wait_past_guard();
    assert_eq!(rig.asker(), "Subagent 2 \u{b7} Goal of number 2 wants to run this");
    let layout = rig.layout();
    assert!(layout.get("ask-count").is_ok(), "1 of 3");
    layout
        .check()
        .inside("ask-asker", "approval-panel")
        .apart("ask-asker", "approval-command")
        .assert();
    rig.click("approval-deny");
    rig.wait_past_guard();
    assert_eq!(rig.asker(), "Subagent 1 \u{b7} Goal of number 1 wants to run this");
    rig.click("approval-once");
    rig.wait_past_guard();
    assert_eq!(rig.asker(), "Subagent 3 \u{b7} Goal of number 3 asks");
    rig.type_in_field("the last one");
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(
        rig.answers(),
        [
            ("p1".into(), Answer::Approval(Choice::Deny)),
            ("p0".into(), Answer::Approval(Choice::Once)),
            ("p2".into(), Answer::Text("the last one".into())),
        ]
    );
    // The thread's own request has no such line.
    rig.ask_approval("p3", "rm -rf build", "recursive delete", &ALL);
    assert!(!rig.present("ask-asker"));
}

/// The second click of a double click lands on the next subagent's request: it is no answer.
#[core::prelude::v1::test]
fn a_double_click_answers_one_subagent_only() {
    let mut rig = running_rig(Vec::new());
    rig.child_asks(0, "p0", Asked::Run("rm -rf zero"));
    rig.child_asks(1, "p1", Asked::Run("rm -rf one"));
    rig.wait_past_guard();
    let at = rig.layout().bounds("approval-once").center();
    rig.click_at(at);
    rig.click_at(at);
    let first = [("p0".to_string(), Answer::Approval(Choice::Once))];
    assert_eq!(rig.answers(), first);
    assert_eq!(request_ids(&mut rig), ["p1"]);
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.answers(), first, "nor is a key");
    rig.wait_past_guard();
    rig.click_at(at);
    assert_eq!(rig.answers().len(), 2);
}

/// A subagent is stopped while the user writes its answer: what they go on typing, and their
/// Enter, are not for the next subagent.
#[core::prelude::v1::test]
fn an_answer_whose_subagent_was_stopped_goes_to_no_other() {
    let mut rig = running_rig(Vec::new());
    rig.child_asks(0, "q0", Asked::Say("Zero?"));
    rig.child_asks(1, "q1", Asked::Say("One?"));
    rig.wait_past_guard();
    rig.type_in_field("for zer");
    rig.settle_ask("q0", QuestionKind::Clarify);
    rig.settle();
    assert_eq!(request_ids(&mut rig), ["q1"]);
    // Typing on, a key now and then for longer than the guard.
    for key in ["o", "2", "enter"] {
        rig.with_window(move |window, cx| window.press(key, cx));
        rig.cx.advance_clock(KEY_GUARD / 2);
        rig.settle();
    }
    let field = rig.field();
    assert_eq!(rig.read(|cx| field.read(cx).value().to_string()), "");
    assert!(rig.answers().is_empty());
    // An answered question's next one has the field, as always.
    rig.wait_past_guard();
    rig.child_asks(2, "q2", Asked::Say("Two?"));
    rig.type_in_field("one");
    rig.with_window(|window, cx| window.press("enter", cx));
    rig.wait_past_guard();
    rig.with_window(|window, cx| {
        window.input("two", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        rig.answers(),
        [
            ("q1".into(), Answer::Text("one".into())),
            ("q2".into(), Answer::Text("two".into())),
        ]
    );
}

/// One subagent asks again as soon as it was answered, so the panel closes and opens at the same
/// place: the second click of a double click is no answer to what it has not shown.
#[core::prelude::v1::test]
fn a_double_click_does_not_answer_the_next_request_of_the_same_subagent() {
    let mut rig = running_rig(Vec::new());
    rig.child_asks(0, "p0", Asked::Run("rm -rf zero"));
    rig.wait_past_guard();
    let at = rig.layout().bounds("approval-once").center();
    rig.click_at(at);
    rig.settle_ask("p0", QuestionKind::Approval);
    rig.settle();
    assert!(!rig.panel_open());
    rig.cx.advance_clock(KEY_GUARD / 3);
    rig.child_asks(0, "p1", Asked::Run("rm -rf one"));
    let first = [("p0".to_string(), Answer::Approval(Choice::Once))];
    rig.click_at(at);
    assert_eq!(rig.answers(), first);
    rig.wait_past_guard();
    rig.click_at(at);
    assert_eq!(rig.answers().len(), 2);
}

/// The user allows no change they were not told about: a diff that is not all drawn says how much
/// of it is, in one line (flaw 48), and of two writes to one file that wait at once none is shown
/// as the other.
#[core::prelude::v1::test]
fn an_edit_that_is_not_shown_whole_says_so() {
    let mut rig = running_rig(Vec::new());
    rig.delegated();
    let long = "a line\n".repeat(40);
    rig.child_edits(0, "a.txt", &[&long], true);
    rig.child_writes(1, "b.txt", &long);
    rig.child_edits(2, "c.txt", &["one", "two"], false);
    for (index, id, path, diff, count) in [
        // Athena holds only the beginning of this one.
        (0, "p0", "a.txt", true, Some(("Showing the first ", "Show more"))),
        (1, "p1", "b.txt", true, Some(("Showing 8 of 40 lines", OPEN_WHOLE))),
        (2, "p2", "c.txt", false, None),
    ] {
        rig.child_asks(index, id, Asked::Edit(path));
        assert_eq!(rig.present("approval-diff"), diff, "{path}");
        assert_eq!(rig.present("approval-no-diff"), !diff, "{path}");
        assert_eq!(rig.present("approval-diff-count"), count.is_some(), "{path}");
        if let Some((words, button)) = count {
            let layout = rig.layout();
            let said = layout.get("approval-diff-count").unwrap().text.clone().unwrap();
            assert!(said.starts_with(words), "{path}: {said}");
            let label = layout.get("approval-diff-whole").unwrap().label.clone();
            assert_eq!(label.as_deref(), Some(button), "{path}");
            layout
                .check()
                .inside("approval-diff-count", "approval-edit")
                .inside("approval-diff-whole", "approval-edit")
                .apart("approval-diff-count", "approval-diff")
                .apart("approval-diff-count", "approval-diff-whole")
                .assert();
            // Opened: every line Athena has, in a box that scrolls; then folded again.
            let folded = rig.layout().bounds("approval-diff").size.height;
            rig.click("approval-diff-whole");
            let layout = rig.layout();
            assert!(layout.bounds("approval-diff").size.height > folded, "{path}");
            let said = layout.get("approval-diff-count").map(|e| e.text.clone());
            // All 40 are drawn: there is nothing to count unless the rest is not known.
            assert_eq!(said.is_ok(), button == "Show more", "{path}");
            // The box shows more than the folded one held, not only more to scroll.
            let line = layout.bounds("approval-diff").size.height - folded;
            assert!(line > px(60.), "{path}: {line:?}");
            rig.click("approval-diff-whole");
            assert_eq!(rig.layout().bounds("approval-diff").size.height, folded);
        }
        rig.settle_ask(id, QuestionKind::Approval);
        rig.settle();
    }
}

/// A huge change is opened in steps (each line is drawn with every frame), and the next request
/// starts folded and at its beginning.
#[core::prelude::v1::test]
fn a_huge_change_opens_in_steps_and_the_next_request_starts_folded() {
    use crate::thread::composer::panel::CHANGE_STEP;
    let mut rig = running_rig(Vec::new());
    rig.delegated();
    let lines = CHANGE_STEP + 50;
    rig.child_writes(0, "a.txt", &"a line\n".repeat(lines));
    rig.child_writes(1, "b.txt", &"b line\n".repeat(40));
    rig.child_asks(0, "p0", Asked::Edit("a.txt"));
    let folded = rig.layout().bounds("approval-diff").size.height;
    let said = |rig: &mut Rig| {
        let layout = rig.layout();
        let label = layout.get("approval-diff-whole").unwrap().label.clone().unwrap();
        (layout.get("approval-diff-count").ok().and_then(|e| e.text.clone()), label)
    };
    rig.click("approval-diff-whole");
    let count = format!("Showing {CHANGE_STEP} of {lines} lines");
    assert_eq!(said(&mut rig), (Some(count), "Show more".into()));
    rig.click("approval-diff-whole");
    assert_eq!(said(&mut rig).1, "Show less");
    let view = rig.view.clone();
    rig.cx.update(|cx| {
        view.read(cx).change_scroll.set_offset(gpui_kit::point(px(0.), px(-200.)))
    });
    rig.settle_ask("p0", QuestionKind::Approval);
    rig.child_asks(1, "p1", Asked::Edit("b.txt"));
    rig.settle();
    assert_eq!(rig.layout().bounds("approval-diff").size.height, folded);
    let offset = rig.cx.update(|cx| view.read(cx).change_scroll.offset().y);
    assert_eq!(offset, px(0.));
}

#[core::prelude::v1::test]
fn a_change_s_count_is_one_line_and_backticks_mark_code() {
    assert_eq!(shown_of(8, 40, false).as_deref(), Some("Showing 8 of 40 lines"));
    assert_eq!(shown_of(8, 40, true).as_deref(), Some("Showing the first 8 lines"));
    assert_eq!(shown_of(1, 1, true).as_deref(), Some(super::super::panel::LEFT_OUT));
    assert_eq!(shown_of(3, 3, false), None);
    let (shown, code) = inline_code("Removes `target` and `a b`, not a lone ` mark");
    assert_eq!(shown, "Removes target and a b, not a lone ` mark");
    let marked: Vec<&str> = code.into_iter().map(|r| &shown[r]).collect();
    assert_eq!(marked, ["target", "a b"]);
    assert_eq!(inline_code("``a ` b``").0, "a ` b");
}

/// Two subagents write the same file: each request shows its own subagent's change, also when what
/// the subagent did arrives after the request.
#[core::prelude::v1::test]
fn an_edit_is_shown_as_the_subagent_that_asks_makes_it() {
    let mut rig = running_rig(Vec::new());
    rig.delegated();
    rig.child_writes(0, "a.txt", "from zero");
    rig.child_asks(1, "p1", Asked::Edit("a.txt"));
    assert_eq!(rig.shown_diff(), None, "not the other's");
    assert!(rig.present("approval-no-diff"));
    rig.child_writes(1, "a.txt", "from one");
    assert!(rig.shown_diff().unwrap().contains("from one"));
    assert!(rig.present("approval-diff") && !rig.present("approval-no-diff"));
    rig.child_asks(0, "p0", Asked::Edit("a.txt"));
    rig.model(|m, cx| m.bring_ask("p0", cx));
    assert!(rig.shown_diff().unwrap().contains("from zero"));
}

#[core::prelude::v1::test]
fn the_line_that_names_a_subagent_fits_a_narrow_card() {
    for width in [640., 1100.] {
        let mut rig = ask_rig(width, |rig| {
            rig.child_asks(1, "p1", Asked::Run("rm -rf one"));
            let long = athena_core::Asker {
                title: "Look through every crate of the workspace for places that read a frame, \
                       and say which of them give up early"
                    .into(),
                ..subagent(1)
            };
            rig.settle_ask("p1", QuestionKind::Approval);
            rig.emit(CoreEvent::ClarifyRequested {
                session_id: "t1".into(),
                prompt_id: "q".into(),
                question: "Which?".into(),
                choices: vec!["a".into(), "b".into()],
                multi_select: false,
                asker: Some(long),
            });
            rig.settle();
        });
        let layout = rig.layout();
        layout
            .check()
            .inside("ask-asker", "question-panel")
            .apart("ask-asker", "ask-question")
            .assert();
        let height = layout.bounds("ask-asker").size.height.as_f32();
        assert!(height < 20., "{width}: one line, {height}");
    }
}

// --- the models of subagents about to start (CP11.23) ---------------------------------------------

use athena_core::{ModelPick, ModelTask};

use crate::thread::composer::view::Menu;

fn on(provider: &str, model: &str, effort: Option<&str>) -> ModelPick {
    ModelPick {
        provider: provider.into(),
        model: model.into(),
        effort: effort.map(str::to_string),
    }
}

fn models_event(id: &str, picks: &[ModelPick]) -> CoreEvent {
    CoreEvent::ModelsRequested {
        session_id: "t1".into(),
        prompt_id: id.into(),
        tasks: picks
            .iter()
            .enumerate()
            .map(|(at, pick)| ModelTask {
                title: String::new(),
                goal: format!("Look through part {at} of the workspace and say what is unused"),
                agent: None,
                pick: pick.clone(),
            })
            .collect(),
    }
}

/// Three subagents: the second on the agent's own choice.
fn three() -> Vec<ModelPick> {
    vec![
        on("fixture", "fixture-model", None),
        on("local", "qwen3-coder", Some("low")),
        on("fixture", "fixture-model", None),
    ]
}

impl Rig {
    fn ask_models(&mut self, id: &str, picks: &[ModelPick]) {
        let event = models_event(id, picks);
        self.backend.ask(event.clone());
        self.emit(event);
        self.wait_past_guard();
    }

    fn picks(&mut self) -> Vec<ModelPick> {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).nav.picks.clone())
    }

    fn menu(&mut self) -> Option<Menu> {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).open_menu())
    }

    /// A key where the keyboard is.
    fn hit(&mut self, keys: &'static str) {
        self.with_window(move |window, cx| window.press(keys, cx));
    }

    fn started(&self) -> Vec<Option<Vec<ModelPick>>> {
        self.answers()
            .into_iter()
            .map(|(_, answer)| match answer {
                Answer::Models(picks) => picks,
                other => panic!("not about models: {other:?}"),
            })
            .collect()
    }
}

#[core::prelude::v1::test]
fn enter_starts_the_subagents_as_they_were_filled_in() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    assert!(rig.present("models-panel") && rig.panel_focused());
    rig.hit("enter");
    assert_eq!(rig.started(), [Some(three())]);
    assert!(!rig.panel_open(), "the panel closes");
}

#[core::prelude::v1::test]
fn escape_and_the_button_start_none_of_them() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    rig.hit("escape");
    rig.ask_models("m2", &three());
    rig.click("models-decline");
    assert_eq!(rig.started(), [None, None]);
}

#[core::prelude::v1::test]
fn the_panel_names_each_subagents_agent_before_its_goal() {
    let mut rig = running_rig(Vec::new());
    let CoreEvent::ModelsRequested {
        session_id,
        prompt_id,
        mut tasks,
    } = models_event("m1", &three())
    else {
        unreachable!()
    };
    tasks[1].agent = Some("an-agent-with-a-name-long-enough-to-be-cut-off-in-the-panel".into());
    let event = CoreEvent::ModelsRequested {
        session_id,
        prompt_id,
        tasks,
    };
    rig.backend.ask(event.clone());
    rig.emit(event);
    rig.settle();
    assert!(rig.present("models-agent-1"));
    assert!(!rig.present("models-agent-0"), "a plain subagent");
    rig.layout()
        .check()
        .inside("models-agent-1", "models-row-1")
        .inside("models-goal-1", "models-row-1")
        .assert();
}

#[core::prelude::v1::test]
fn a_key_pressed_as_the_panel_appears_starts_nothing() {
    let mut rig = running_rig(Vec::new());
    let event = models_event("m1", &three());
    rig.backend.ask(event.clone());
    rig.emit(event);
    rig.settle();
    rig.hit("enter");
    assert!(rig.answers().is_empty());
    rig.wait_past_guard();
    rig.hit("enter");
    assert_eq!(rig.started().len(), 1);
}

#[core::prelude::v1::test]
fn the_model_menu_is_the_composer_s_picker_and_changes_only_its_subagent() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    rig.click("models-model-2");
    assert_eq!(rig.menu(), Some(Menu::ChildModel(2)));
    assert!(rig.present("model-search") && !rig.present("effort-list"));
    // The search has the keyboard: Enter takes its first match and starts nothing.
    rig.with_window(|window, cx| window.input("llama", cx));
    rig.hit("enter");
    assert!(rig.answers().is_empty(), "Enter was the menu's");
    assert_eq!(rig.menu(), None);
    let mut want = three();
    want[2] = on("local", "llama-3.3-70b", None);
    assert_eq!(rig.picks(), want);
    assert!(
        !rig.ops()
            .iter()
            .any(|op| matches!(op, ComposerOp::Pick { .. })),
        "the thread's own model stays"
    );
    // Another request in front of it, and back: what was picked is still there.
    let other = models_event("m2", &three()[..1]);
    rig.backend.ask(other.clone());
    rig.emit(other);
    for (id, picks) in [("m2", three()[..1].to_vec()), ("m1", want.clone())] {
        rig.model(|m, cx| m.bring_ask(id, cx));
        assert_eq!(rig.picks(), picks, "{id}");
    }
    rig.wait_past_guard();
    // The panel has the keyboard back.
    rig.hit("enter");
    assert_eq!(rig.started(), [Some(want)]);
}

#[core::prelude::v1::test]
fn the_effort_menu_sets_and_clears_an_effort() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    rig.click("models-effort-0");
    rig.click("effort-high");
    rig.click("models-effort-1");
    rig.click("effort-default");
    let mut want = three();
    want[0].effort = Some("high".into());
    want[1].effort = None;
    assert_eq!(rig.picks(), want);
    rig.click("models-start");
    assert_eq!(rig.started(), [Some(want)]);
}

#[core::prelude::v1::test]
fn use_for_all_gives_the_others_the_row_the_user_is_at() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    // The last one changed is the one the user is at.
    rig.click("models-effort-1");
    rig.click("effort-max");
    rig.click("models-all");
    assert_eq!(
        rig.picks(),
        vec![on("local", "qwen3-coder", Some("max")); 3]
    );
    // One subagent has no others.
    rig.hit("escape");
    rig.ask_models("m2", &three()[..1]);
    assert!(!rig.present("models-all"));
}

#[core::prelude::v1::test]
fn the_whole_panel_works_from_the_keyboard() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    // To the second subagent's effort, and one up from Low.
    for key in ["down", "down", "right", "space"] {
        rig.hit(key);
    }
    assert_eq!(rig.menu(), Some(Menu::ChildEffort(1)));
    rig.hit("up");
    rig.hit("enter");
    assert!(rig.answers().is_empty(), "Enter was the menu's");
    assert_eq!(rig.picks()[1].effort.as_deref(), Some("minimal"));
    // Escape closes a menu first, and the panel after.
    rig.hit("space");
    rig.hit("escape");
    assert_eq!(rig.menu(), None);
    rig.hit("left");
    rig.hit("space");
    assert_eq!(rig.menu(), Some(Menu::ChildModel(1)));
    rig.hit("escape");
    assert_eq!(rig.menu(), None);
    assert!(rig.answers().is_empty() && rig.panel_focused());
    rig.hit("a");
    rig.hit("enter");
    assert_eq!(
        rig.started(),
        [Some(vec![on("local", "qwen3-coder", Some("minimal")); 3])]
    );
}

#[core::prelude::v1::test]
fn a_click_outside_closes_the_menu_and_leaves_the_panel_the_keyboard() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    rig.click("models-model-0");
    rig.click("ask-title");
    assert_eq!(rig.menu(), None);
    rig.hit("enter");
    assert_eq!(rig.started(), [Some(three())]);
}

#[core::prelude::v1::test]
fn a_menu_goes_with_its_panel_and_the_next_one_starts_over() {
    let mut rig = running_rig(Vec::new());
    rig.ask_models("m1", &three());
    rig.click("models-model-1");
    rig.settle_ask("m1", QuestionKind::Models);
    rig.settle();
    assert_eq!(rig.menu(), None);
    assert!(!rig.panel_open());
    let other = [on("local", "qwen3-coder", None)];
    rig.ask_models("m2", &other);
    assert_eq!(rig.picks(), other);
}

#[core::prelude::v1::test]
fn the_panel_of_models_fits_with_one_three_and_eight_subagents() {
    for width in [420., 640., 1100., 1920.] {
        for count in [1, 3, 8] {
            let picks = vec![
                on(
                    "fixture",
                    "a-model-with-a-very-long-name-that-has-no-room-at-all",
                    Some("xhigh")
                );
                count
            ];
            let mut rig = ask_rig(width, |rig| rig.ask_models("m1", &picks));
            let layout = rig.layout();
            layout
                .check()
                .inside("models-list", "models-panel")
                .inside("models-actions", "models-panel")
                .inside("models-start", "models-actions")
                .inside("models-model-0", "models-row-0")
                .inside("models-effort-0", "models-row-0")
                .apart("models-goal-0", "models-model-0")
                .apart("models-model-0", "models-effort-0")
                .apart("models-list", "models-actions")
                .assert();
            let (no, yes) = (
                layout.bounds("models-decline"),
                layout.bounds("models-start"),
            );
            assert!(
                no.top() == yes.top() && no.right() < yes.left(),
                "{width}/{count}: side by side"
            );
            let right = layout.bounds("models-actions").right();
            assert!(
                right - yes.right() < px(16.),
                "{width}/{count}: Start ends the line"
            );
            let goal = layout.bounds("models-goal-0").size.width.as_f32();
            assert!(goal > 150., "{width}/{count}: the goal can be read, {goal}");
            // Under each other the goal and the model's name start on one line.
            let (goal, model) = (
                layout.bounds("models-goal-0"),
                layout.bounds("models-model-0"),
            );
            if model.top() >= goal.bottom() {
                let off = (model.left() + px(8.) - goal.left()).as_f32();
                assert!(off.abs() < 1.5, "{width}/{count}: {off}");
            }
            // Both menus open whole inside the window.
            for (button, menu) in [
                ("models-model-0", "model-panel"),
                ("models-effort-0", "effort-panel"),
            ] {
                rig.click(button);
                let layout = rig.layout();
                let (area, menu_at) = (layout.bounds("shell"), layout.bounds(menu));
                assert!(
                    menu_at.left() >= area.left()
                        && menu_at.right() <= area.right()
                        && menu_at.top() >= area.top()
                        && menu_at.bottom() <= area.bottom(),
                    "{width}/{count}: {menu} {menu_at:?} in {area:?}"
                );
                // The picker is as tall as the room above its row, so the row can be read.
                let at = layout.bounds(button);
                if menu == "model-panel" && at.top() > px(200.) {
                    assert!(
                        menu_at.bottom() <= at.top(),
                        "{width}/{count}: {menu_at:?} over {at:?}"
                    );
                }
                rig.hit("escape");
            }
        }
    }
}
