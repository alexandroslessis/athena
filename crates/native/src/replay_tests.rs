//! The fixture's replayed turn (`--fixture --dev`, CP12.14, `model/replay.rs`) through the real
//! frame and composer: the sent message is shown, Stop is there while the turn plays and goes with
//! it, a queued message runs after, and the thread keeps what was said.

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};

use crate::model::fixture::{self, NOW_MS};
use crate::model::{AppModel, Backend as _, FixtureBackend};
use crate::testing::{draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::thread::model::RowKind;
use crate::thread::recording::Recording;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    backend: Arc<FixtureBackend>,
}

impl Rig {
    /// The app over the fixture with a replay played by hand, thread "t1" open.
    fn new() -> Self {
        let mut cx = headless_app();
        cx.update(|cx| {
            crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
            crate::keymap::bind(cx);
            crate::palette::bind(cx);
        });
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.replay_by_hand(Recording::fixture());
        let shared = backend.clone();
        let mut made = None;
        let window: AnyWindowHandle = open_window(&mut cx, size(px(1100.), px(700.)), |window, cx| {
            let model = cx.new(|cx| {
                AppModel::with_snapshot(shared, fixture::snapshot(), cx).with_clock(|| NOW_MS)
            });
            let workspace =
                cx.new(|cx| Workspace::with_model(UiState::default(), None, model, window, cx));
            made = Some(workspace.clone());
            workspace
        })
        .into();
        let mut rig = Self {
            cx,
            window,
            workspace: made.expect("the workspace"),
            backend,
        };
        rig.open("t1");
        rig
    }

    fn open(&mut self, id: &str) {
        let workspace = self.workspace.clone();
        self.cx.update(|cx| {
            let model = workspace.read(cx).model().clone();
            model.update(cx, |m, cx| m.open(id, cx));
        });
        self.settle();
        let workspace = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                workspace.update(cx, |w, cx| w.focus(window, cx));
            })
            .expect("focus");
        self.settle();
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        draw(&mut self.cx, self.window);
        self.cx.run_until_parked();
        draw(&mut self.cx, self.window);
    }

    /// Writes `text` in the message box and sends it, as Enter does.
    fn say(&mut self, text: &str) {
        let workspace = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                let composer = workspace.read(cx).composer_view().expect("a composer").clone();
                composer.update(cx, |c, cx| {
                    c.set_typed(&crate::thread::composer::mention::Typed::new(text, &[]), window, cx);
                    c.submit(false, window, cx);
                });
            })
            .expect("send");
        self.settle();
        assert!(
            self.backend.sent().iter().any(|(_, sent)| sent == text)
                || !self.backend.controls("t1").expect("controls").queue.is_empty(),
            "nothing was sent: {:?}",
            self.backend.composer_ops()
        );
    }

    fn play(&mut self, events: usize) -> bool {
        let more = self.backend.play("t1", events);
        self.settle();
        more
    }

    fn has(&mut self, name: &str) -> bool {
        layout(&mut self.cx, self.window).get(name).is_ok()
    }

    /// The user messages the thread shows.
    fn said(&mut self) -> Vec<String> {
        let workspace = self.workspace.clone();
        self.cx.update(|cx| {
            let thread = workspace.read(cx).model().read(cx).thread().cloned();
            let thread = thread.expect("an open thread");
            thread
                .read(cx)
                .rows()
                .iter()
                .filter_map(|row| match &row.kind {
                    RowKind::User { text, .. } => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        })
    }
}

#[core::prelude::v1::test]
fn a_sent_message_is_shown_and_there_is_a_stop_button_while_the_turn_plays() {
    let mut rig = Rig::new();
    assert!(!rig.has("composer-stop"));
    rig.say("Show me the notes");
    // The turn's start names the prompt: its row shows, as with a real core.
    assert!(rig.play(1));
    assert_eq!(rig.said(), ["halo", "Show me the notes"]);
    assert!(rig.has("composer-stop"), "Stop while the turn plays");
    assert!(rig.backend.is_running("t1"));
    assert!(rig.play(20));
    assert!(rig.has("composer-stop"), "still playing");
    while rig.play(1) {}
    assert!(!rig.has("composer-stop"), "the turn is over");
    assert!(!rig.backend.is_running("t1"));
    assert_eq!(rig.said(), ["halo", "Show me the notes"], "said once");
    // Left and opened again, the thread still has it.
    rig.open("t2");
    rig.open("t1");
    assert_eq!(rig.said(), ["halo", "Show me the notes"]);
}

#[core::prelude::v1::test]
fn stop_ends_a_replayed_turn() {
    let mut rig = Rig::new();
    rig.say("Show me the notes");
    assert!(rig.play(5));
    // Past the guard against a double click on Send stopping what it started.
    rig.cx.advance_clock(crate::thread::composer::panel::KEY_GUARD * 2);
    let center = layout(&mut rig.cx, rig.window)
        .bounds("composer-stop")
        .center();
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.hover("composer-stop", cx);
            window.pointer_down(center, gpui_kit::MouseButton::Left, cx);
            window.pointer_up(center, gpui_kit::MouseButton::Left, cx);
        })
        .expect("press Stop");
    rig.settle();
    assert!(!rig.backend.is_running("t1"));
    assert!(!rig.has("composer-stop"));
    assert!(!rig.play(1), "nothing is left to play");
}

#[core::prelude::v1::test]
fn a_message_queued_behind_a_replayed_turn_runs_after_it() {
    let mut rig = Rig::new();
    rig.say("First");
    assert!(rig.play(3));
    rig.say("Second");
    let queued = rig.backend.controls("t1").expect("controls").queue;
    assert_eq!(queued.len(), 1);
    // To the first turn's end: the second starts at once.
    for _ in 0..100 {
        if rig.backend.controls("t1").expect("controls").queue.is_empty() {
            break;
        }
        rig.play(1);
    }
    assert!(rig.backend.is_running("t1"), "the queued message keeps it running");
    assert!(rig.play(1));
    assert_eq!(rig.said(), ["halo", "First", "Second"]);
    assert!(rig.has("composer-stop"));
    while rig.play(1) {}
    assert!(!rig.backend.is_running("t1"));
}

/// What `--fixture --dev` does: the turn plays by itself on a thread of its own.
#[core::prelude::v1::test]
fn a_replayed_turn_plays_by_itself() {
    let backend = FixtureBackend::new(fixture::snapshot());
    backend.replay_on_submit(Recording::fixture().truncated(3));
    let mut events = backend.events().expect("events");
    backend.submit("t1", "Go").expect("submit");
    let first = events.blocking_recv().expect("the turn starts");
    assert!(matches!(
        first,
        athena_core::CoreEvent::TurnStarted { .. }
    ));
    assert!(events.blocking_recv().is_some(), "and goes on");
}
