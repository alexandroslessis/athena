//! The frame's notices for a thread that waits (CP5.3), headless with a recording [`Notifier`]:
//! nothing is announced while the user looks at the thread, one notice per wait when they do not,
//! a request answered inside the hold makes none, two together are one, `notifications: false`
//! makes none, and a click on the notice opens the thread; a turn that ends with the window behind
//! makes one notice (none for a stopped turn, with the window in front, or switched off). The
//! rules themselves are `notify::tests`; this is the wiring (the model's events, the hold's timer,
//! the window). At the end, the count on the taskbar icon (CP11.16) with a recording [`Taskbar`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, px, size};
use athena_core::{CoreEvent, QuestionKind};

use crate::model::{AppModel, FixtureBackend, fixture};
use crate::notify::{Attention, HOLD, Notifier};
use crate::taskbar::Taskbar;
use crate::testing::{draw, headless_app, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

/// Records what it was asked to show.
#[derive(Default)]
struct Recorder {
    flashes: RefCell<usize>,
    toasts: RefCell<Vec<Attention>>,
    /// Each count the taskbar was given.
    counts: RefCell<Vec<usize>>,
}

impl Taskbar for Recorder {
    fn show(&self, count: usize) {
        self.counts.borrow_mut().push(count);
    }
}

impl Notifier for Recorder {
    fn flash(&self, _: &gpui_kit::Window) {
        *self.flashes.borrow_mut() += 1;
    }

    fn toast(&self, attention: &Attention) {
        self.toasts.borrow_mut().push(attention.clone());
    }
}

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: Arc<FixtureBackend>,
    model: Entity<AppModel>,
    workspace: Entity<Workspace>,
    recorder: Rc<Recorder>,
    clicks: std::sync::mpsc::Sender<String>,
}

fn rig(notifications: bool) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let model = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| fixture::NOW_MS))
        })
    };
    let recorder = Rc::new(Recorder::default());
    let (clicks, clicked) = std::sync::mpsc::channel();
    let (m, r) = (model.clone(), recorder.clone());
    let handle = open_window(&mut cx, size(px(1100.), px(700.)), move |window, cx| {
        cx.new(|cx| {
            let mut state = UiState::default();
            state.notifications = notifications;
            let mut workspace = Workspace::with_model(state, None, m, window, cx);
            workspace.set_notifier(r.clone(), Some(clicked), window, cx);
            workspace.set_taskbar(r, window, cx);
            workspace
        })
    });
    let window: AnyWindowHandle = handle.into();
    let workspace = cx
        .update_window(window, |root, _, _| {
            root.downcast::<Workspace>().expect("the workspace")
        })
        .unwrap();
    let mut rig = Rig {
        cx,
        window,
        backend,
        model,
        workspace,
        recorder,
        clicks,
    };
    rig.settle();
    rig
}

impl Rig {
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    /// Lets the hold run out.
    fn hold(&mut self) {
        self.cx.advance_clock(HOLD + Duration::from_millis(50));
        self.settle();
    }

    fn active(&mut self, active: bool) {
        let ws = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ws.update(cx, |w, cx| w.force_window_active(Some(active), window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn open(&mut self, id: &str) {
        let model = self.model.clone();
        self.cx.update(|cx| model.update(cx, |m, cx| m.open(id, cx)));
        self.settle();
    }

    fn ask(&mut self, id: &str, session: &str) {
        self.backend.ask(CoreEvent::ApprovalRequested {
            session_id: session.into(),
            prompt_id: id.into(),
            command: "rm -rf build".into(),
            description: "recursive delete".into(),
            choices: vec!["once", "deny"],
            asker: None,
        });
        self.settle();
    }

    fn settle_ask(&mut self, id: &str, session: &str) {
        self.backend.emit(CoreEvent::Settled {
            session_id: session.into(),
            prompt_id: id.into(),
            kind: QuestionKind::Approval,
        });
        self.settle();
    }

    fn toasts(&self) -> Vec<Attention> {
        self.recorder.toasts.borrow().clone()
    }

    fn flashes(&self) -> usize {
        *self.recorder.flashes.borrow()
    }

    fn open_thread(&mut self) -> Option<String> {
        let model = self.model.clone();
        self.cx
            .update(|cx| model.read(cx).open_thread().map(str::to_string))
    }
}

#[core::prelude::v1::test]
fn a_background_thread_that_waits_flashes_the_taskbar_and_shows_one_notice() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(true);
    rig.ask("p1", "t2");
    assert!(rig.toasts().is_empty(), "held back first");
    rig.hold();
    let toasts = rig.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].session, "t2");
    // What waits, never the command line itself (a toast shows on the lock screen).
    assert!(toasts[0].body.contains("command"), "{}", toasts[0].body);
    assert!(!toasts[0].text().contains("rm -rf build"), "{}", toasts[0].text());
    assert!(toasts[0].heading().starts_with("Athena: "));
    assert!(!toasts[0].title.is_empty());
    // The window is in front: nothing to flash for.
    assert_eq!(rig.flashes(), 0);
    // A second request of the same wait adds no notice.
    rig.ask("p2", "t2");
    rig.hold();
    assert_eq!(rig.toasts().len(), 1);
}

#[core::prelude::v1::test]
fn a_window_behind_flashes_even_for_the_open_thread() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.ask("p1", "t1");
    rig.hold();
    assert_eq!(rig.flashes(), 1);
    assert_eq!(rig.toasts().len(), 1);
}

#[core::prelude::v1::test]
fn the_open_thread_in_the_window_in_front_makes_no_notice() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(true);
    rig.ask("p1", "t1");
    rig.hold();
    assert!(rig.toasts().is_empty());
    assert_eq!(rig.flashes(), 0);
}

#[core::prelude::v1::test]
fn a_request_settled_before_the_hold_runs_out_makes_no_notice() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.ask("p1", "t2");
    rig.settle_ask("p1", "t2");
    rig.hold();
    assert!(rig.toasts().is_empty());
    assert_eq!(rig.flashes(), 0);
    // The next wait is a new one and is announced.
    rig.ask("p2", "t2");
    rig.hold();
    assert_eq!(rig.toasts().len(), 1);
}

#[core::prelude::v1::test]
fn a_second_wait_after_the_first_was_answered_is_announced_again() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.ask("p1", "t2");
    rig.hold();
    rig.settle_ask("p1", "t2");
    rig.ask("p2", "t2");
    rig.hold();
    assert_eq!(rig.toasts().len(), 2);
}

#[core::prelude::v1::test]
fn two_requests_arriving_together_are_one_notice_that_says_so() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.ask("p1", "t2");
    rig.ask("p2", "t2");
    rig.hold();
    let toasts = rig.toasts();
    assert_eq!(toasts.len(), 1);
    assert!(toasts[0].body.contains("and 1 more"), "{}", toasts[0].body);
}

#[core::prelude::v1::test]
fn notifications_off_in_the_setting_makes_none() {
    let mut rig = rig(false);
    rig.open("t1");
    rig.active(false);
    rig.ask("p1", "t2");
    rig.hold();
    assert!(rig.toasts().is_empty());
    assert_eq!(rig.flashes(), 0);
    // The sidebar still marks the thread.
    let model = rig.model.clone();
    assert!(rig.cx.update(|cx| model.read(cx).snapshot().thread("t2").unwrap().waiting));
    // And switching it on announces the next wait.
    let ws = rig.workspace.clone();
    rig.cx.update(|cx| ws.update(cx, |w, _| w.set_notifications(true)));
    rig.ask("p2", "t3");
    rig.hold();
    assert_eq!(rig.toasts().len(), 1);
}

#[core::prelude::v1::test]
fn a_click_on_the_notice_opens_the_thread() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.ask("p1", "t2");
    rig.clicks.send("t2".into()).unwrap();
    // The frame looks for clicks a few times a second.
    for _ in 0..3 {
        rig.cx.advance_clock(Duration::from_millis(300));
        rig.settle();
    }
    assert_eq!(rig.open_thread().as_deref(), Some("t2"));
}

// --- a turn that ends (0.5.2) -----------------------------------------------------------------

impl Rig {
    /// `session`'s turn ends and the thread goes idle: `outcome` is "complete", "error" or
    /// "interrupted".
    fn end(&mut self, session: &str, outcome: &str) {
        self.turn_ends(session, outcome);
        self.backend
            .emit(crate::thread::recording::Recorded::Idle.to_core(session));
        self.settle();
    }

    /// `session`'s turn ends with prompts still queued behind it (no idle yet).
    fn turn_ends(&mut self, session: &str, outcome: &str) {
        let error = (outcome == "error").then(|| "the endpoint refused".to_string());
        self.backend.emit(
            crate::thread::recording::Recorded::TurnEnded {
                outcome: outcome.into(),
                error,
                text: "Here is the secret path C:\\private\\key.txt".into(),
                user_row: None,
                last_row: None,
                failure: None,
            }
            .to_core(session),
        );
        self.settle();
    }
}

#[core::prelude::v1::test]
fn a_turn_that_ends_with_the_window_behind_shows_a_notice_that_opens_its_thread() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.end("t2", "complete");
    let toasts = rig.toasts();
    assert_eq!(toasts.len(), 1, "no hold for a turn's end");
    assert_eq!(toasts[0].session, "t2");
    assert_eq!(toasts[0].kind, crate::notify::Notice::Finished);
    assert!(toasts[0].heading().starts_with("Athena: "));
    assert!(
        !toasts[0].text().contains("secret"),
        "the reply never goes in a toast"
    );
    // Only a waiting thread flashes the taskbar.
    assert_eq!(rig.flashes(), 0);
    // The open thread's turn too: the user is not looking at the window.
    rig.end("t1", "complete");
    assert_eq!(rig.toasts().len(), 2);
    // A click on it opens the thread.
    rig.clicks.send("t2".into()).unwrap();
    for _ in 0..3 {
        rig.cx.advance_clock(Duration::from_millis(300));
        rig.settle();
    }
    assert_eq!(rig.open_thread().as_deref(), Some("t2"));
}

#[core::prelude::v1::test]
fn a_failed_turn_says_so_and_a_stopped_one_says_nothing() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.end("t2", "error");
    let toasts = rig.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].kind, crate::notify::Notice::Failed);
    assert!(
        !toasts[0].text().contains("refused"),
        "{}",
        toasts[0].text()
    );
    rig.end("t3", "interrupted");
    assert_eq!(rig.toasts().len(), 1, "the user stopped it");
}

#[core::prelude::v1::test]
fn prompts_queued_behind_a_turn_give_one_notice_when_the_thread_goes_idle() {
    let mut rig = rig(true);
    rig.open("t1");
    rig.active(false);
    rig.turn_ends("t2", "complete");
    rig.turn_ends("t2", "error");
    assert!(rig.toasts().is_empty(), "prompts are still queued");
    rig.turn_ends("t2", "complete");
    rig.end("t2", "complete");
    let toasts = rig.toasts();
    assert_eq!(toasts.len(), 1, "one notice for the whole queue");
    assert_eq!(toasts[0].kind, crate::notify::Notice::Failed, "one of them failed");
}

#[core::prelude::v1::test]
fn a_turn_that_ends_with_the_window_in_front_or_notices_off_shows_none() {
    let mut on = rig(true);
    on.open("t1");
    on.active(true);
    on.end("t2", "complete");
    on.end("t1", "error");
    assert!(on.toasts().is_empty(), "the window is in front");
    let mut off = rig(false);
    off.active(false);
    off.end("t2", "complete");
    assert!(off.toasts().is_empty(), "switched off");
}

// --- the count on the taskbar icon (CP11.16) --------------------------------------------------

impl Rig {
    /// The count the taskbar shows now.
    fn badge(&self) -> usize {
        self.recorder.counts.borrow().last().copied().unwrap_or(0)
    }

    /// The threads whose rows are marked as needing the user, as the sidebar draws them.
    fn marked(&mut self) -> Vec<String> {
        use crate::sidebar::data::{RowStatus, status_of};
        let model = self.model.clone();
        self.cx.update(|cx| {
            let model = model.read(cx);
            let mut ids: Vec<String> = model
                .snapshot()
                .threads
                .iter()
                .filter(|t| status_of(t, &model.marks()).is_some_and(RowStatus::needs_you))
                .map(|t| t.id.clone())
                .collect();
            ids.sort();
            ids
        })
    }
}

/// A rig with `t1` open, nothing marked and the window in front (the fixture's own waiting
/// threads are taken out, so that a test counts only its own).
fn quiet_rig() -> Rig {
    let mut rig = rig(true);
    let model = rig.model.clone();
    let marked = rig.marked();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| {
            for id in marked {
                m.apply(crate::sidebar::data::Op::Delete { id }, cx);
            }
        })
    });
    rig.open("t1");
    rig.active(true);
    assert!(rig.marked().is_empty());
    assert_eq!(rig.badge(), 0);
    rig
}

#[core::prelude::v1::test]
fn the_taskbar_counts_threads_until_each_is_opened_or_answered() {
    let mut rig = quiet_rig();
    rig.active(false);
    rig.end("t2", "complete");
    assert_eq!(rig.badge(), 1);
    rig.end("t3", "error");
    rig.ask("p1", "t5");
    assert_eq!(rig.badge(), 3);
    assert_eq!(rig.marked(), ["t2", "t3", "t5"], "the sidebar's marks");
    // A second reason for a thread that counts already.
    rig.ask("p2", "t2");
    assert_eq!(rig.badge(), 3);
    // Coming to the front changes nothing.
    rig.active(true);
    assert_eq!(rig.badge(), 3);
    // Opened, a finished or failed thread is seen, and stays seen when it is left.
    rig.settle_ask("p2", "t2");
    assert_eq!(rig.badge(), 3, "it still finished unseen");
    rig.open("t2");
    assert_eq!(rig.badge(), 2);
    rig.open("t3");
    assert_eq!(rig.badge(), 1);
    rig.open("t1");
    assert_eq!(rig.badge(), 1);
    assert_eq!(rig.marked(), ["t5"]);
    // The question answered.
    rig.settle_ask("p1", "t5");
    assert_eq!(rig.badge(), 0);
    // Only changes were sent.
    let counts = rig.recorder.counts.borrow().clone();
    assert!(counts.windows(2).all(|pair| pair[0] != pair[1]), "{counts:?}");
}

/// Between two queued prompts nothing needs the user: neither the row nor the count blinks.
#[core::prelude::v1::test]
fn a_thread_with_prompts_queued_counts_once_all_have_run() {
    use crate::sidebar::data::{RowStatus, status_of};
    use crate::thread::recording::Recorded;
    let mut rig = quiet_rig();
    rig.backend.emit(Recorded::TurnStarted.to_core("t2"));
    rig.settle();
    for _ in 0..2 {
        rig.turn_ends("t2", "complete");
        let model = rig.model.clone();
        let status = rig.cx.update(|cx| {
            let model = model.read(cx);
            status_of(model.snapshot().thread("t2").unwrap(), &model.marks())
        });
        assert_eq!(status, Some(RowStatus::Working));
        rig.backend.emit(Recorded::TurnStarted.to_core("t2"));
        rig.settle();
    }
    assert!(rig.recorder.counts.borrow().iter().all(|count| *count == 0));
    rig.end("t2", "complete");
    assert_eq!((rig.badge(), rig.marked()), (1, vec!["t2".to_string()]));
}

#[core::prelude::v1::test]
fn the_thread_on_screen_counts_only_while_the_window_is_behind() {
    let mut rig = quiet_rig();
    // Looked at while it happens: no mark, no count, also after the user goes elsewhere.
    rig.end("t1", "error");
    rig.end("t1", "complete");
    assert_eq!(rig.badge(), 0);
    rig.active(false);
    assert_eq!(rig.badge(), 0);
    // Behind another window nobody saw it: marked and counted, until the window shows it.
    rig.end("t1", "complete");
    assert_eq!((rig.badge(), rig.marked()), (1, vec!["t1".to_string()]));
    rig.active(true);
    assert_eq!((rig.badge(), rig.marked()), (0, vec![]));
    // A question on screen is not counted, but it is still there when the user leaves it.
    rig.ask("p1", "t1");
    assert_eq!((rig.badge(), rig.marked()), (0, vec!["t1".to_string()]));
    rig.active(false);
    assert_eq!(rig.badge(), 1);
    rig.active(true);
    rig.open("t2");
    assert_eq!(rig.badge(), 1, "another thread is on screen");
}

#[core::prelude::v1::test]
fn a_thread_that_goes_takes_its_count_with_it_and_the_setting_takes_all() {
    let mut rig = quiet_rig();
    rig.end("t2", "complete");
    rig.end("t3", "complete");
    assert_eq!(rig.badge(), 2);
    let model = rig.model.clone();
    let archive = crate::sidebar::data::Op::Archive { id: "t2".into() };
    rig.cx.update(|cx| model.update(cx, |m, cx| m.apply(archive, cx)));
    rig.settle();
    assert_eq!(rig.badge(), 1);
    // Off: no count, the sidebar keeps its marks. On again: it is back at once.
    for (on, count) in [(false, 0), (true, 1)] {
        let ws = rig.workspace.clone();
        rig.cx
            .update(|cx| ws.update(cx, |w, cx| w.set_taskbar_count(on, cx)));
        rig.settle();
        assert_eq!(rig.badge(), count);
        assert_eq!(rig.marked(), ["t3"]);
    }
}

// --- a thread whose subagents run on after its turn (CP12.5) ------------------------------------

impl Rig {
    /// How `session`'s background work stands now.
    fn rests(&mut self, session: &str, running: bool, turn_due: bool, waiting: usize) {
        let rest = athena_core::wake::Rest {
            running,
            turn_due,
            waiting,
            asleep: false,
        };
        let session_id = session.to_string();
        self.backend.emit(CoreEvent::BackgroundRest { session_id, rest });
        self.settle();
    }

    fn turn_starts(&mut self, session: &str) {
        self.backend.emit(CoreEvent::TurnStarted {
            session_id: session.into(),
            admission_id: "a1".into(),
        });
        self.settle();
    }

    /// A turn that ends with subagents of it still at work: the core says so before `Idle`.
    fn end_with_subagents(&mut self, session: &str, outcome: &str) {
        self.turn_starts(session);
        self.turn_ends(session, outcome);
        self.rests(session, true, false, 0);
        self.backend.emit(CoreEvent::Idle { session_id: session.into() });
        self.settle();
    }
}

#[core::prelude::v1::test]
fn the_notice_comes_after_the_turn_that_reports_the_subagents() {
    let mut rig = quiet_rig();
    rig.active(false);
    rig.end_with_subagents("t2", "complete");
    assert!(rig.toasts().is_empty(), "the thread is not finished");
    assert!(rig.marked().is_empty() && rig.badge() == 0);
    // One of them ended, then the last, whose turn is on its way.
    rig.rests("t2", true, false, 0);
    rig.rests("t2", false, true, 0);
    assert!(rig.toasts().is_empty());
    rig.turn_starts("t2");
    rig.turn_ends("t2", "complete");
    assert!(rig.toasts().is_empty());
    rig.backend.emit(CoreEvent::Idle { session_id: "t2".into() });
    rig.settle();
    assert_eq!(rig.toasts().len(), 1);
    assert_eq!(rig.toasts()[0].kind, crate::notify::Notice::Finished);
    assert_eq!((rig.marked(), rig.badge()), (vec!["t2".to_string()], 1));
    // Nothing that is said later repeats it.
    rig.rests("t2", false, false, 0);
    assert_eq!(rig.toasts().len(), 1);
}

#[core::prelude::v1::test]
fn with_no_turn_to_follow_the_notice_comes_when_the_last_subagent_ends() {
    // Also after a turn the user stopped: its subagents went on.
    for outcome in ["complete", "interrupted"] {
        let mut rig = quiet_rig();
        rig.active(false);
        rig.end_with_subagents("t2", outcome);
        rig.rests("t2", true, false, 1);
        assert!(rig.toasts().is_empty(), "{outcome}");
        rig.rests("t2", false, false, 2);
        assert_eq!(rig.toasts().len(), 1, "{outcome}");
        assert_eq!(rig.marked(), ["t2"], "{outcome}");
        rig.rests("t2", false, false, 0);
        assert_eq!(rig.toasts().len(), 1, "{outcome}");
    }
}

#[core::prelude::v1::test]
fn a_failure_is_told_at_once_and_not_again_when_the_subagents_end() {
    let mut rig = quiet_rig();
    rig.active(false);
    rig.end_with_subagents("t2", "error");
    assert_eq!(rig.toasts().len(), 1);
    assert_eq!(rig.toasts()[0].kind, crate::notify::Notice::Failed);
    assert_eq!(rig.marked(), ["t2"]);
    rig.rests("t2", false, false, 1);
    assert_eq!(rig.toasts().len(), 1);
}

/// The user makes a subagent go on in a thread that is done, and looks elsewhere.
#[core::prelude::v1::test]
fn a_subagent_that_went_on_without_a_turn_is_told_of_once() {
    let mut rig = quiet_rig();
    rig.active(false);
    rig.rests("t2", true, false, 0);
    assert!(rig.toasts().is_empty());
    rig.rests("t2", false, false, 1);
    assert_eq!(rig.toasts().len(), 1);
    // Results alone, with nothing that ran, are no news.
    rig.rests("t3", false, false, 1);
    assert_eq!(rig.toasts().len(), 1);
}
