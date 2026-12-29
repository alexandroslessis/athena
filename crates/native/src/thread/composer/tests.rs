//! The composer, headless with real text (`testing::headless_app`) over a [`FixtureBackend`]: its
//! behaviour (Enter sends, Shift+Enter is a new line, nothing for white space, an IME
//! composition's Enter is the IME's, undo, a failed send keeps the text and toasts, the queue
//! behind a running turn comes from the core's, Stop, steer, edit a queued prompt, the model,
//! effort and mode menus) and its layout (the card at three window widths, the input growing to
//! its maximum and then scrolling, the footer on one row, nothing wider than the card). The
//! wiring to the app model and the workspace is `wiring_tests.rs`; a real core is `real_tests.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, EntityInputHandler as _, HeadlessAppContext,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Point, Render,
    Styled as _, Subscription, Window, div, point, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};
use athena_core::CoreEvent;

use super::data::{Controls, Mode, QueueOp, QueuedItem};
use super::view::{LANE, bind};
use super::*;
use crate::design::toast::Kind;
use crate::dev::ProbeExt as _;
use crate::model::{
    FixtureBackend,
    backend::ComposerOp,
    fixture::{self, NOW_MS},
};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::{DesignTheme as _, ThemeChoice};
use crate::thread::ThreadModel;
use crate::thread::model::RowKind;

/// The window's root: the composer at the bottom of the window, as under a timeline.
struct Shell {
    composer: Entity<ComposerView>,
    _events: Subscription,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        div()
            .id("shell")
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .bg(palette.background.hsla())
            .child(self.composer.clone())
            .probe()
    }
}

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: Arc<FixtureBackend>,
    thread: Option<Entity<ThreadModel>>,
    model: Entity<ComposerModel>,
    view: Entity<ComposerView>,
    events: Rc<RefCell<Vec<ComposerViewEvent>>>,
}

fn controls(f: impl FnOnce(&mut Controls)) -> Controls {
    let mut c = FixtureBackend::default_controls();
    f(&mut c);
    c
}

fn queued(id: &str, text: &str) -> QueuedItem {
    QueuedItem {
        id: id.into(),
        text: text.into(),
        shown: false,
        skills: Vec::new(),
        steer: false,
        can_steer: true,
    }
}

/// A composer for thread `t1` in an 800 x 600 window.
fn rig() -> Rig {
    rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        |_: &FixtureBackend| {},
    )
}

/// A composer of `t1` whose turn is running, with `queue` waiting.
fn running_rig(queue: Vec<QueuedItem>) -> Rig {
    rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        move |b: &FixtureBackend| {
            b.set_controls(
                "t1",
                controls(|c| {
                    c.running = true;
                    c.queue = queue;
                    c.context = Some((18_000, 200_000));
                }),
            )
        },
    )
}

fn rig_with(target: Target, (w, h): (f32, f32), prep: impl FnOnce(&FixtureBackend)) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        bind(cx);
    });
    let backend = FixtureBackend::new(fixture::snapshot());
    prep(&backend);
    let thread =
        match &target {
            Target::Thread(id) => {
                let (backend, id) = (backend.clone(), id.clone());
                Some(cx.update(|cx| {
                    cx.new(|cx| ThreadModel::new(&id, backend, cx).with_clock(|| NOW_MS))
                }))
            }
            Target::Draft(_) => None,
            Target::Edit(_) | Target::Subagent(_) => unreachable!("not made here"),
        };
    let model = {
        let (backend, thread, target) = (backend.clone(), thread.clone(), target.clone());
        cx.update(|cx| cx.new(|cx| ComposerModel::new(target, backend, thread, cx)))
    };
    let events = Rc::new(RefCell::new(Vec::new()));
    let key = match &target {
        Target::Thread(id) => id.clone(),
        Target::Draft(project) => data::new_thread_key(project),
        Target::Edit(sent) => sent.session.clone(),
        Target::Subagent(subagent) => subagent.session.clone(),
    };
    let (shared, m) = (events.clone(), model.clone());
    let window = open_window(&mut cx, size(px(w), px(h)), move |window, cx| {
        let composer = cx.new(|cx| ComposerView::new(m, key, None, window, cx));
        cx.new(|cx| Shell {
            _events: cx.subscribe(&composer, move |_, _, e: &ComposerViewEvent, _| {
                shared.borrow_mut().push(e.clone())
            }),
            composer,
        })
    });
    let view = cx
        .update_window(window.into(), |root, _, cx| {
            root.downcast::<Shell>()
                .expect("the root is the shell")
                .read(cx)
                .composer
                .clone()
        })
        .unwrap();
    let mut rig = Rig {
        cx,
        window: window.into(),
        backend,
        thread,
        model,
        view,
        events,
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

    fn layout(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    fn read<R>(&mut self, f: impl FnOnce(&gpui_kit::App) -> R) -> R {
        self.cx.update(|cx| f(cx))
    }

    fn with_window(&mut self, f: impl FnOnce(&mut Window, &mut gpui_kit::App)) {
        self.cx
            .update_window(self.window, |_, window, cx| f(window, cx))
            .unwrap();
        self.settle();
    }

    fn text(&mut self) -> String {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).text(cx))
    }

    fn set_text(&mut self, text: &str) {
        let (view, text) = (self.view.clone(), text.to_string());
        self.with_window(move |window, cx| {
            view.update(cx, |v, cx| {
                v.set_text(&text, window, cx);
                v.focus_input(window, cx);
            })
        });
    }

    fn focus_input(&mut self) {
        let view = self.view.clone();
        self.with_window(move |window, cx| view.update(cx, |v, cx| v.focus_input(window, cx)));
    }

    fn press(&mut self, keys: &str) {
        self.focus_input();
        self.with_window(|window, cx| window.press(keys, cx));
    }

    fn type_text(&mut self, text: &str) {
        self.focus_input();
        self.with_window(|window, cx| window.input(text, cx));
    }

    fn click_at(&mut self, at: Point<gpui_kit::Pixels>) {
        self.with_window(|window, cx| {
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
    }

    fn click(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.click_at(at);
    }

    fn present(&mut self, name: &str) -> bool {
        self.layout().get(name).is_ok()
    }

    fn model<R>(
        &mut self,
        f: impl FnOnce(&mut ComposerModel, &mut Context<ComposerModel>) -> R,
    ) -> R {
        let model = self.model.clone();
        let r = self.cx.update(|cx| model.update(cx, f));
        self.settle();
        r
    }

    /// An event of the core for `t1`, taken in by the thread's model and the composer's, as the
    /// app model hands it on.
    fn emit(&mut self, event: CoreEvent) {
        if let Some(thread) = self.thread.clone() {
            let e = event.clone();
            self.cx
                .update(|cx| thread.update(cx, |t, cx| t.on_event(&e, cx)));
        }
        self.model(|m, cx| m.on_event(&event, cx));
    }

    fn ops(&self) -> Vec<ComposerOp> {
        self.backend.composer_ops()
    }

    fn sends(&self) -> Vec<(String, bool)> {
        self.ops()
            .into_iter()
            .filter_map(|op| match op {
                ComposerOp::Send { request, .. } => Some((request.text, request.steer)),
                _ => None,
            })
            .collect()
    }

    fn rows(&mut self) -> usize {
        let thread = self.thread.clone().unwrap();
        self.read(|cx| thread.read(cx).rows().len())
    }

    fn last_user_row(&mut self) -> Option<String> {
        let thread = self.thread.clone().unwrap();
        self.read(|cx| match &thread.read(cx).rows().last()?.kind {
            RowKind::User { text, .. } => Some(text.to_string()),
            _ => None,
        })
    }

    fn expected(&mut self) -> usize {
        let thread = self.thread.clone().unwrap();
        self.read(|cx| thread.read(cx).expected_prompts())
    }

    fn notices(&self) -> Vec<(Kind, String)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|e| match e {
                ComposerViewEvent::Notice(spec) => Some((spec.kind, spec.title.clone())),
                _ => None,
            })
            .collect()
    }

    fn drafts(&self) -> Vec<(String, String)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|e| match e {
                ComposerViewEvent::Draft { key, draft } => Some((key.clone(), draft.text.clone())),
                _ => None,
            })
            .collect()
    }

    fn admission_of_last_send(&self) -> String {
        self.ops()
            .into_iter()
            .rev()
            .find_map(|op| match op {
                ComposerOp::Send { request, .. } => Some(request.admission_id),
                _ => None,
            })
            .expect("a send")
    }

    fn controls(&mut self) -> Controls {
        let model = self.model.clone();
        self.read(|cx| model.read(cx).controls().clone())
    }

    fn read_model<R>(&mut self, f: impl FnOnce(&ComposerModel) -> R) -> R {
        let model = self.model.clone();
        self.read(|cx| f(model.read(cx)))
    }

    fn open_menu(&mut self) -> Option<Menu> {
        let view = self.view.clone();
        self.read(|cx| view.read(cx).open_menu())
    }
}

fn started(id: &str) -> CoreEvent {
    CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: id.into(),
    }
}

// --- Enter, Shift+Enter, nothing, the IME, undo ----------------------------------------------

#[core::prelude::v1::test]
fn enter_sends_the_trimmed_text_clears_the_input_and_the_row_shows_when_the_turn_starts() {
    let mut rig = rig();
    let rows = rig.rows();
    rig.set_text("  hello there \n");
    rig.press("enter");
    assert_eq!(rig.sends(), [("hello there".to_string(), false)]);
    assert_eq!(
        rig.text(),
        "",
        "the input is cleared once the send went through"
    );
    // No row yet: it shows when the turn with this prompt starts.
    assert_eq!(rig.rows(), rows);
    assert_eq!(rig.expected(), 1);
    let id = rig.admission_of_last_send();
    assert!(!id.is_empty());
    rig.emit(started(&id));
    assert_eq!(rig.last_user_row().as_deref(), Some("hello there"));
    assert_eq!(rig.expected(), 0);
    // A turn that was not the composer's shows no row of its own.
    let rows = rig.rows();
    rig.emit(started("someone-else"));
    assert_eq!(rig.rows(), rows);
}

#[core::prelude::v1::test]
fn shift_enter_is_a_new_line_and_sends_nothing() {
    let mut rig = rig();
    rig.type_text("one");
    rig.press("shift-enter");
    rig.type_text("two");
    assert_eq!(rig.text(), "one\ntwo");
    assert!(rig.sends().is_empty());
    // Enter then sends both lines.
    rig.press("enter");
    assert_eq!(rig.sends(), [("one\ntwo".to_string(), false)]);
}

#[core::prelude::v1::test]
fn empty_and_white_space_only_text_is_not_sent() {
    let mut rig = rig();
    rig.press("enter");
    rig.set_text("   \n\t ");
    rig.press("enter");
    assert!(rig.ops().is_empty(), "{:?}", rig.ops());
    assert_eq!(rig.text(), "   \n\t ", "and the input is left alone");
    // The send button is disabled for both.
    assert!(rig.layout().get("composer-send").unwrap().disabled);
    rig.set_text("go");
    assert!(!rig.layout().get("composer-send").unwrap().disabled);
}

#[core::prelude::v1::test]
fn an_enter_that_ends_an_ime_composition_does_not_send() {
    let mut rig = rig();
    rig.set_text("");
    let view = rig.view.clone();
    let input = rig.read(|cx| view.read(cx).input().clone());
    // The IME is composing "ni": marked text.
    let marked = input.clone();
    rig.with_window(move |window, cx| {
        marked.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, "ni", None, window, cx)
        });
    });
    assert_eq!(rig.text(), "ni");
    rig.press("enter");
    assert!(
        rig.sends().is_empty(),
        "Enter belongs to the IME while composing"
    );
    // The composition ends; now Enter sends.
    rig.with_window(move |window, cx| {
        input.update(cx, |state, cx| state.unmark_text(window, cx));
    });
    rig.press("enter");
    assert_eq!(rig.sends(), [("ni".to_string(), false)]);
}

#[core::prelude::v1::test]
fn undo_takes_back_what_was_typed() {
    let mut rig = rig();
    rig.type_text("hello");
    assert_eq!(rig.text(), "hello");
    rig.press("ctrl-z");
    assert_ne!(rig.text(), "hello", "undo changed the text");
    rig.press("ctrl-y");
    assert_eq!(rig.text(), "hello", "and redo brings it back");
}

// --- a failed send ---------------------------------------------------------------------------

#[core::prelude::v1::test]
fn a_failed_send_keeps_the_draft_and_shows_a_toast_and_the_next_try_works() {
    let mut rig = rig();
    rig.backend.fail_with(Some("No provider is configured."));
    rig.set_text("keep me");
    rig.press("enter");
    assert_eq!(rig.text(), "keep me", "the text stays");
    assert_eq!(
        rig.notices(),
        [(Kind::Error, "Could not send the message".to_string())]
    );
    let spec = rig
        .events
        .borrow()
        .iter()
        .find_map(|e| match e {
            ComposerViewEvent::Notice(spec) => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert!(spec.description.unwrap().contains("No provider"));
    assert_eq!(rig.expected(), 0, "no row is waited for");
    let model = rig.model.clone();
    assert!(!rig.read(|cx| model.read(cx).sending()));
    // Fixed: the same text goes through.
    rig.backend.fail_with(None);
    rig.press("enter");
    assert_eq!(rig.sends().len(), 2);
    assert_eq!(rig.text(), "");
}

#[core::prelude::v1::test]
fn what_was_typed_while_the_send_was_on_its_way_is_not_cleared() {
    let mut rig = rig();
    rig.set_text("second thought");
    rig.model(|_, cx| {
        cx.emit(ComposerEvent::Sent {
            text: "first".into(),
        })
    });
    assert_eq!(rig.text(), "second thought");
    rig.set_text("first");
    rig.model(|_, cx| {
        cx.emit(ComposerEvent::Sent {
            text: "first".into(),
        })
    });
    assert_eq!(rig.text(), "");
}

// --- running: stop, queue, steer ----------------------------------------------------------------

#[core::prelude::v1::test]
fn the_stop_button_is_readable_on_every_bundled_theme() {
    use crate::design::button::contrast;
    for def in crate::theme::Themes::new(Vec::new()).all() {
        let (ground, ink, hover) = super::view::stop_colors(&def.palette);
        assert!(contrast(ink, ground) >= 3., "{}: {ink:?} on {ground:?}", def.name);
        // Hover lightens or darkens a little; the icon stays visible.
        assert!(contrast(ink, hover) >= 2.5, "{}: {ink:?} on {hover:?}", def.name);
        assert_ne!(ground, def.palette.message_action, "{}", def.name);
    }
}

#[core::prelude::v1::test]
fn while_a_turn_runs_an_empty_composer_offers_stop_and_stop_stops_it() {
    let mut rig = running_rig(Vec::new());
    assert!(rig.present("composer-stop"));
    assert!(!rig.present("composer-send"));
    // Stop is red: the theme's error colour (CP11.9).
    let palette = rig.cx.update(|cx| cx.design_theme().palette);
    rig.layout()
        .check()
        .background("composer-stop-ground", palette.error.hsla())
        // Its mark is t3code's: a filled 8 px square in the middle.
        .background("composer-stop-mark", super::view::stop_colors(&palette).1.hsla())
        .width_within("composer-stop-mark", 8., 8.)
        .assert();
    let (mark, ground) = (
        rig.layout().bounds("composer-stop-mark").center(),
        rig.layout().bounds("composer-stop-ground").center(),
    );
    assert!((mark.x - ground.x).abs() < px(0.6) && (mark.y - ground.y).abs() < px(0.6));
    rig.click("composer-stop");
    assert_eq!(rig.ops(), [ComposerOp::Stop("t1".into())]);
    // With text to send the same place is the queue button.
    rig.set_text("and then");
    assert!(rig.present("composer-send"));
    assert!(!rig.present("composer-stop"));
    // Queue keeps the send button's colour (the pointer is moved off it first).
    rig.with_window(|window, cx| window.pointer_move(point(px(1.), px(1.)), None, cx));
    rig.layout()
        .check()
        .background("composer-send-ground", palette.message_action.hsla())
        .assert();
    // A failing stop says so.
    rig.backend.fail_with(Some("no such turn"));
    rig.set_text("");
    rig.click("composer-stop");
    assert_eq!(
        rig.notices(),
        [(Kind::Error, "Could not stop the turn".to_string())]
    );
}

/// Stop comes where Send was: the second click of a double click must not stop the turn, and the
/// keyboard stays in the message box for the next message.
#[core::prelude::v1::test]
fn a_double_click_on_send_does_not_stop_and_the_keyboard_stays_with_the_message() {
    let mut rig = rig();
    rig.type_text("go");
    rig.click("composer-send");
    rig.settle();
    assert_eq!(rig.text(), "", "sent");
    rig.with_window(|window, cx| window.input("next", cx));
    assert_eq!(rig.text(), "next", "the keyboard is in the message box");
    rig.set_text("");
    rig.backend.set_controls("t1", controls(|c| c.running = true));
    rig.emit(CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: "a".into(),
    });
    rig.settle();
    assert!(rig.present("composer-stop"), "Stop stands where Send did");
    let stops = |rig: &Rig| {
        let stopped = |op: &ComposerOp| matches!(op, ComposerOp::Stop(_));
        rig.ops().iter().filter(|op| stopped(op)).count()
    };
    rig.click("composer-stop");
    assert_eq!(stops(&rig), 0, "right after the send");
    rig.with_window(|window, cx| window.input("more", cx));
    assert_eq!(rig.text(), "more", "the second click left the keyboard with the message");
    rig.set_text("");
    rig.cx.advance_clock(crate::thread::composer::panel::KEY_GUARD);
    rig.click("composer-stop");
    assert_eq!(stops(&rig), 1);
}

#[core::prelude::v1::test]
fn sending_while_a_turn_runs_queues_it_and_the_strip_shows_what_the_core_queued() {
    let mut rig = running_rig(Vec::new());
    assert!(!rig.present("composer-queue"));
    let rows = rig.rows();
    rig.set_text("then this");
    rig.press("enter");
    // The core queued it (the fixture lists it as the core's queue does) ...
    assert!(rig.present("composer-queue"));
    assert!(rig.present("queued-0"));
    assert_eq!(rig.text(), "");
    assert_eq!(rig.rows(), rows, "no row yet");
    assert_eq!(rig.expected(), 1, "its row waits for its turn");
    let ours = rig.admission_of_last_send();
    // ... and a prompt the core queued without this composer (another front end, a retry) shows
    // too, as soon as the core says its queue changed.
    rig.backend
        .update_controls("t1", |c| c.queue.push(queued("other", "from elsewhere")));
    rig.emit(CoreEvent::QueueChanged {
        session_id: "t1".into(),
    });
    assert!(rig.present("queued-1"));
    // Each is removable.
    rig.click("queued-remove-0");
    assert_eq!(
        rig.ops().last(),
        Some(&ComposerOp::Queue {
            session: "t1".into(),
            op: QueueOp::Remove(ours.clone()),
        })
    );
    assert!(!rig.present("queued-1"), "one left");
    assert!(rig.present("queued-0"));
    // The removed prompt's row is not waited for; the other's is.
    let thread = rig.thread.clone().expect("the thread's model");
    let expects = |rig: &mut Rig, id: &str| rig.cx.update(|cx| thread.read(cx).expects(id));
    assert!(!expects(&mut rig, &ours));
    assert!(expects(&mut rig, "other"));
}

#[core::prelude::v1::test]
fn a_queued_prompt_that_starts_shows_its_row_then() {
    let mut rig = running_rig(Vec::new());
    rig.set_text("queued one");
    rig.press("enter");
    let id = rig.admission_of_last_send();
    let rows = rig.rows();
    rig.emit(started(&id));
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("queued one"));
}

#[core::prelude::v1::test]
fn a_long_queue_shows_two_and_all_when_asked() {
    let items = ["a", "b", "c", "d"]
        .map(|n| queued(n, &format!("prompt {n}")))
        .to_vec();
    let mut rig = running_rig(items);
    assert!(rig.present("queued-0") && rig.present("queued-1"));
    assert!(!rig.present("queued-2"), "two of four");
    rig.click("queue-toggle");
    assert!(rig.present("queued-3"));
    rig.click("queue-toggle");
    assert!(!rig.present("queued-2"));
}

/// One paragraph of about 25 lines at the widest bubble.
fn long_prompt() -> String {
    "words ".repeat(340).trim_end().to_string()
}

fn box_height(rig: &mut Rig, ix: usize) -> f32 {
    rig.layout()
        .bounds(&format!("queued-text-box-{ix}"))
        .size
        .height
        .as_f32()
}

#[core::prelude::v1::test]
fn a_queued_prompt_shows_two_lines_then_an_ellipsis_and_a_click_unfolds_it() {
    let items = vec![
        queued("short", "Then run the tests"),
        queued("long", &long_prompt()),
    ];
    let mut rig = running_rig(items);
    // One line: whole, no ellipsis. A long one: two lines and the ellipsis.
    assert!(!rig.present("queued-more-0"));
    assert!(rig.present("queued-more-1"));
    let line = box_height(&mut rig, 0);
    let folded = box_height(&mut rig, 1);
    assert!(folded > line * 1.6 && folded < line * 2.4, "{folded} vs {line}");
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("queued-more-1", "queued-text-1")
        .inside("queued-text-box-1", "queued-text-1")
        .same_row("queued-send-1", "queued-remove-1")
        .inside("queued-text-1", "composer-queue");
    check.assert();
    // A click on the bubble: the whole prompt.
    rig.click("queued-text-1");
    assert!(rig.read_model(|m| m.queued_expanded("long")));
    assert!(!rig.present("queued-more-1"));
    let whole = box_height(&mut rig, 1);
    assert!(whole > folded * 5., "{whole} vs {folded}");
    // The controls are still there, beside it.
    assert!(rig.present("queued-send-1") && rig.present("queued-edit-1"));
    // Another click folds it again.
    rig.click("queued-text-1");
    assert!(!rig.read_model(|m| m.queued_expanded("long")));
    assert!(rig.present("queued-more-1"));
    let again = box_height(&mut rig, 1);
    assert!((again - folded).abs() < 1., "{again} vs {folded}");
    // A short one has nothing to unfold.
    rig.click("queued-text-0");
    assert!(!rig.read_model(|m| m.queued_expanded("short")));
}

/// Two lines are shown whole; a third is cut.
#[core::prelude::v1::test]
fn a_queued_prompt_of_three_lines_is_cut_and_one_of_two_is_not() {
    let items = vec![
        // Markdown line breaks (a backslash at the end of a line).
        queued("two", "one\\\ntwo"),
        queued("three", "one\\\ntwo\\\nthree"),
    ];
    let mut rig = running_rig(items);
    assert!(!rig.present("queued-more-0"));
    assert!(rig.present("queued-more-1"));
    let (two, three) = (box_height(&mut rig, 0), box_height(&mut rig, 1));
    assert!((two - three).abs() < 1., "{two} vs {three}");
}

/// A gap between paragraphs is not one of the two lines: two short paragraphs show whole, and a
/// list after a sentence shows its first item.
#[core::prelude::v1::test]
fn the_two_lines_of_a_queued_prompt_both_hold_text() {
    let items = vec![
        queued("paragraphs", "one\n\ntwo"),
        queued("list", "Go through these:\n\n- one\n- two"),
    ];
    let mut rig = running_rig(items);
    assert!(!rig.present("queued-more-0"), "both paragraphs fit");
    assert!(rig.present("queued-more-1"));
    let (paragraphs, list) = (box_height(&mut rig, 0), box_height(&mut rig, 1));
    assert!((paragraphs - list).abs() < 1., "{paragraphs} vs {list}");
}

#[core::prelude::v1::test]
fn an_opened_queued_prompt_forgets_its_fold_when_it_leaves_the_queue() {
    let mut rig = running_rig(vec![queued("long", &long_prompt())]);
    rig.click("queued-text-0");
    assert!(rig.read_model(|m| m.queued_expanded("long")));
    // It ran: the core's queue no longer lists it.
    rig.backend
        .set_controls("t1", controls(|c| c.running = true));
    rig.emit(CoreEvent::QueueChanged {
        session_id: "t1".into(),
    });
    assert!(!rig.present("queued-0"));
    assert!(!rig.read_model(|m| m.queued_expanded("long")));
}

#[core::prelude::v1::test]
fn send_now_stops_the_turn_and_the_prompts_row_shows_when_its_turn_starts() {
    // Queued by another front end (not this composer): its text is the queue's.
    let mut rig = running_rig(vec![queued("q1", "do it now")]);
    let rows = rig.rows();
    rig.click("queued-send-0");
    assert_eq!(
        rig.ops(),
        [ComposerOp::Queue {
            session: "t1".into(),
            op: QueueOp::SendNow("q1".into())
        }]
    );
    assert!(!rig.present("queued-0"));
    assert_eq!(rig.rows(), rows, "the running turn is stopped first");
    assert_eq!(rig.expected(), 1);
    rig.emit(started("q1"));
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("do it now"));
}

#[core::prelude::v1::test]
fn the_steer_switch_turns_on_and_off_and_a_review_has_none() {
    let review = QueuedItem {
        can_steer: false,
        ..queued("r", "/review")
    };
    let mut rig = running_rig(vec![queued("q1", "use the other file"), review]);
    assert!(rig.present("queued-steer-0"));
    assert!(!rig.present("queued-steer-1"), "a review is its own turn");
    let on = |rig: &mut Rig| rig.read_model(|m| m.controls().queue[0].steer);
    assert!(!on(&mut rig), "off until pressed");
    rig.click("queued-steer-0");
    assert!(on(&mut rig));
    rig.click("queued-steer-0");
    assert!(!on(&mut rig));
    let steer = |on| ComposerOp::Queue {
        session: "t1".into(),
        op: QueueOp::SetSteer {
            id: "q1".into(),
            on,
        },
    };
    assert_eq!(rig.ops(), [steer(true), steer(false)]);
}

/// A queued prompt that joins the running turn: it leaves the strip and its row shows, once.
#[core::prelude::v1::test]
fn a_steered_prompt_that_joins_the_turn_shows_its_row_then() {
    let mut rig = running_rig(Vec::new());
    rig.set_text("then this");
    rig.press("enter");
    let id = rig.admission_of_last_send();
    let rows = rig.rows();
    rig.backend
        .set_controls("t1", controls(|c| c.running = true));
    rig.emit(CoreEvent::SteerDelivered {
        session_id: "t1".into(),
        admission_id: id.clone(),
        text: "then this".into(),
        skills: Vec::new(),
        message_id: None,
    });
    assert!(!rig.present("queued-0"));
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("then this"));
    assert_eq!(rig.expected(), 0);
}

/// A prompt queued by a view of the thread that is gone (another thread was opened meanwhile):
/// this one learns of it from the queue, shows its row when it runs, and gives it back when it
/// cannot start.
#[core::prelude::v1::test]
fn a_prompt_queued_before_the_thread_was_opened_again_shows_its_row_and_comes_back() {
    let queue = vec![queued("q1", "first"), queued("q2", "second")];
    let mut rig = running_rig(queue);
    let rows = rig.rows();
    assert_eq!(rig.expected(), 2);
    rig.emit(started("q1"));
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("first"));
    rig.emit(CoreEvent::QueuedFailed {
        session_id: "t1".into(),
        admission_id: "q2".into(),
        error: "the image is gone".into(),
    });
    assert_eq!(rig.text(), "second");
}

/// The queued prompt being edited is sent first, as a steer or as the next turn: nothing typed is
/// lost, and the edit is a message of its own, not a replacement of what is gone.
#[core::prelude::v1::test]
fn an_edit_overtaken_by_its_prompt_stays_in_the_input_as_a_new_message() {
    let steered = CoreEvent::SteerDelivered {
        session_id: "t1".into(),
        admission_id: "q1".into(),
        text: "first".into(),
        skills: Vec::new(),
        message_id: None,
    };
    for event in [steered, started("q1")] {
        let mut rig = running_rig(vec![queued("q1", "first")]);
        rig.set_text("my draft");
        rig.click("queued-edit-0");
        rig.set_text("first, and much more");
        rig.backend
            .set_controls("t1", controls(|c| c.running = true));
        rig.emit(event.clone());
        assert_eq!(rig.text(), "my draft\n\nfirst, and much more");
        assert!(rig.read_model(|m| m.editing().is_none()));
        let told = "The message was sent before your edit".to_string();
        assert_eq!(rig.notices(), [(Kind::Info, told)]);
        rig.press("enter");
        assert_eq!(rig.sends().len(), 1, "a send, not a replacement");
        // Nothing was changed yet: the draft comes back, and what was sent is not left to be
        // sent again.
        let mut rig = running_rig(vec![queued("q1", "first")]);
        rig.set_text("my draft");
        rig.click("queued-edit-0");
        rig.backend
            .set_controls("t1", controls(|c| c.running = true));
        rig.emit(event);
        assert_eq!(rig.text(), "my draft");
        assert!(rig.notices().is_empty());
    }
}

/// The replacement of a prompt that has just been sent is refused: the edit is not stuck as one.
#[core::prelude::v1::test]
fn an_edit_sent_too_late_ends_as_a_message_of_its_own() {
    let mut rig = running_rig(vec![queued("q1", "first")]);
    rig.click("queued-edit-0");
    rig.set_text("first, edited");
    // The core has sent it; its event is still on its way.
    rig.backend
        .set_controls("t1", controls(|c| c.running = true));
    rig.backend.fail_with(Some("That prompt has already started."));
    rig.press("enter");
    assert_eq!(rig.text(), "first, edited");
    assert!(rig.read_model(|m| m.editing().is_none()));
    rig.backend.fail_with(None);
    rig.press("enter");
    assert_eq!(rig.sends(), [("first, edited".to_string(), false)]);
}

/// After a Stop the queue waits, and says so; while a turn runs there is nothing to say.
#[core::prelude::v1::test]
fn a_queue_no_turn_will_take_says_that_it_waits() {
    let mut rig = running_rig(vec![queued("q1", "later")]);
    assert!(!rig.present("queue-waits"));
    let item = queued("q1", "later");
    rig.backend
        .set_controls("t1", controls(|c| c.queue = vec![item]));
    rig.emit(CoreEvent::Idle {
        session_id: "t1".into(),
    });
    assert!(rig.present("queue-waits"));
    assert!(rig.present("queued-send-0") && rig.present("queued-remove-0"));
}

#[core::prelude::v1::test]
fn ctrl_enter_steers_the_running_turn_and_its_row_shows_at_once() {
    let mut rig = running_rig(Vec::new());
    let rows = rig.rows();
    rig.set_text("change course");
    rig.press("ctrl-enter");
    assert_eq!(rig.sends(), [("change course".to_string(), true)]);
    assert_eq!(rig.text(), "");
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("change course"));
    assert!(!rig.present("composer-queue"), "a steer is not queued");
    // Not running: Ctrl+Enter is a plain send.
    let mut idle = rig_with(Target::Thread("t1".into()), (800., 600.), |_| {});
    idle.set_text("plain");
    idle.press("ctrl-enter");
    assert_eq!(idle.sends(), [("plain".to_string(), false)]);
}

#[core::prelude::v1::test]
fn a_queued_prompt_the_core_cannot_start_comes_back_with_a_toast() {
    let mut rig = running_rig(Vec::new());
    rig.set_text("this will fail");
    rig.press("enter");
    let id = rig.admission_of_last_send();
    assert_eq!(rig.text(), "");
    // It left the queue to start.
    rig.backend
        .set_controls("t1", controls(|c| c.running = true));
    rig.emit(CoreEvent::QueuedFailed {
        session_id: "t1".into(),
        admission_id: id,
        error: "the image is gone".into(),
    });
    assert_eq!(rig.text(), "this will fail");
    assert_eq!(
        rig.notices(),
        [(
            Kind::Warning,
            "A queued message could not start".to_string()
        )]
    );
    assert_eq!(rig.expected(), 0);
}

#[core::prelude::v1::test]
fn a_queued_prompt_is_edited_in_the_composer_and_the_edit_replaces_it() {
    let mut rig = running_rig(Vec::new());
    // Queued by this composer: its row is waited for under its admission.
    rig.set_text("first");
    rig.press("enter");
    let q1 = rig.admission_of_last_send();
    assert_eq!(rig.expected(), 1);
    rig.set_text("my draft");
    rig.click("queued-edit-0");
    assert_eq!(rig.text(), "first");
    assert!(rig.present("queued-cancel-0"));
    rig.set_text("first, edited");
    rig.press("enter");
    let ops = rig.ops();
    let new_id = match ops.last() {
        Some(ComposerOp::Queue {
            session,
            op: QueueOp::Replace { id, text, new_id },
        }) if session == "t1" && *id == q1 && text == "first, edited" => new_id.clone(),
        other => panic!("a replacement: {other:?}"),
    };
    assert!(!new_id.is_empty() && new_id != q1, "a new admission");
    assert_eq!(rig.text(), "my draft", "the draft in progress comes back");
    assert_eq!(rig.expected(), 1, "the edit is waited for, the replaced one is not");
    // The edit's row shows when its turn starts (under the new admission), once.
    let rows = rig.rows();
    rig.emit(started(&q1));
    assert_eq!(rig.rows(), rows, "the replaced admission never shows");
    // The edit leaves the queue as it starts.
    rig.backend
        .set_controls("t1", controls(|c| c.running = true));
    rig.emit(started(&new_id));
    assert_eq!(rig.rows(), rows + 1);
    assert_eq!(rig.last_user_row().as_deref(), Some("first, edited"));
    assert_eq!(rig.expected(), 0, "nothing left waiting");
    // Cancelling gives the draft back too and leaves the prompt as it was.
    let mut rig = running_rig(vec![queued("q1", "first")]);
    rig.set_text("draft two");
    rig.click("queued-edit-0");
    assert_eq!(rig.text(), "first");
    rig.click("queued-cancel-0");
    assert_eq!(rig.text(), "draft two");
    assert!(rig.ops().is_empty());
    assert!(rig.present("queued-edit-0"));
}

// --- the footer's picks -------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_model_picker_lists_the_endpoints_models_searches_and_a_pick_is_the_threads() {
    let mut rig = rig();
    let before = rig.controls();
    assert_eq!(
        (before.model.as_str(), before.effort.as_str()),
        ("fixture-model", "medium")
    );
    rig.click("model-chip");
    assert!(rig.present("model-panel"));
    for ix in 0..4 {
        assert!(rig.present(&format!("model-option-{ix}")), "option {ix}");
    }
    // Search narrows the list.
    let view = rig.view.clone();
    let search = rig.read(|cx| view.read(cx).search().clone());
    rig.with_window(|window, cx| search.update(cx, |s, cx| s.set_value("llama", window, cx)));
    assert!(rig.present("model-option-0"));
    assert!(!rig.present("model-option-1"));
    // Enter in the search takes the first match; the picker stays open, for the effort.
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(
        rig.ops(),
        [ComposerOp::Pick {
            session: "t1".into(),
            pick: data::Pick::Model {
                provider: "local".into(),
                model: "llama-3.3-70b".into()
            }
        }]
    );
    assert!(rig.present("model-panel"), "a model keeps the picker open");
    assert_eq!(rig.controls().model, "llama-3.3-70b");
    // The cursor is still in the search box: Escape closes from there.
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(!rig.present("model-panel"));
    // A refused pick says so.
    rig.backend.fail_with(Some("unknown provider"));
    rig.click("model-chip");
    rig.click("model-option-1");
    assert_eq!(
        rig.notices(),
        [(Kind::Error, "Could not change the model".to_string())]
    );
}

/// Forty models, the thread's the thirty-first.
fn many_models() -> Rig {
    rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        |b: &FixtureBackend| {
            b.set_choices(data::ModelChoices {
                entries: (0..40)
                    .map(|n| data::ModelEntry {
                        provider: "fixture".into(),
                        provider_name: "Fixture".into(),
                        model: format!("model-{n:02}"),
                        name: None,
                    })
                    .collect(),
            });
            b.set_controls("t1", controls(|c| c.model = "model-30".into()));
        },
    )
}

/// The row is wholly inside the picker's list, so it is seen.
fn in_view(rig: &mut Rig, row: usize) -> bool {
    let layout = rig.layout();
    let list = layout.bounds("model-list");
    let row = layout.bounds(&format!("model-option-{row}"));
    row.top() >= list.top() && row.bottom() <= list.bottom()
}

/// The row lit as the one Enter takes.
fn lit(rig: &mut Rig) -> Vec<usize> {
    let accent = rig.cx.update(|cx| cx.design_theme().palette.accent);
    let layout = rig.layout();
    (0..40)
        .filter(|n| {
            layout
                .check()
                .background(&format!("model-option-{n}"), accent.hsla())
                .failures()
                .is_empty()
        })
        .collect()
}

#[core::prelude::v1::test]
fn the_picker_keeps_its_order_and_opens_on_the_current_model() {
    let mut rig = many_models();
    rig.click("model-chip");
    // The order is the endpoints': the current model is not moved to the top.
    let layout = rig.layout();
    for (row, name) in [(0, "model-00"), (30, "model-30"), (39, "model-39")] {
        let entry = layout.get(&format!("model-option-{row}")).unwrap();
        assert_eq!(entry.label.as_deref(), Some(format!("{name}, Fixture").as_str()));
    }
    // The list is scrolled to it, and the keyboard starts there.
    assert!(in_view(&mut rig, 30));
    assert!(!in_view(&mut rig, 0));
    assert_eq!(lit(&mut rig), [30]);
    rig.with_window(|window, cx| window.press("down", cx));
    assert_eq!(lit(&mut rig), [31]);
    rig.with_window(|window, cx| window.press("up", cx));
    rig.with_window(|window, cx| window.press("up", cx));
    assert_eq!(lit(&mut rig), [29]);
    // The arrows go round, and the list follows.
    for _ in 0..11 {
        rig.with_window(|window, cx| window.press("down", cx));
    }
    assert_eq!(lit(&mut rig), [0]);
    assert!(in_view(&mut rig, 0));
    rig.with_window(|window, cx| window.press("up", cx));
    assert_eq!(lit(&mut rig), [39]);
    assert!(in_view(&mut rig, 39));
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.controls().model, "model-39");
    // Opened again: it is on the new current one, which now stands first, under "Recent".
    rig.with_window(|window, cx| window.press("escape", cx));
    rig.click("model-chip");
    assert!(in_view(&mut rig, 0));
    assert_eq!(lit(&mut rig), [0]);
    assert_eq!(
        rig.layout().get("model-option-0").unwrap().label.as_deref(),
        Some("model-39, Fixture")
    );
    // A search (typed) highlights its first match; emptied, the current model again.
    rig.with_window(|window, cx| window.input("model-1", cx));
    assert_eq!(lit(&mut rig), [0]);
    rig.with_window(|window, cx| window.press("ctrl-a", cx));
    rig.with_window(|window, cx| window.press("backspace", cx));
    assert_eq!(lit(&mut rig), [0]);
    assert!(in_view(&mut rig, 0));
}

#[core::prelude::v1::test]
fn a_current_model_past_the_pickers_cut_is_still_listed() {
    let count = data::MODELS_SHOWN + 30;
    let mut rig = rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        move |b: &FixtureBackend| {
            b.set_choices(data::ModelChoices {
                entries: (0..count)
                    .map(|n| data::ModelEntry {
                        provider: "fixture".into(),
                        provider_name: "Fixture".into(),
                        model: format!("model-{n:03}"),
                        name: None,
                    })
                    .collect(),
            });
            let current = format!("model-{:03}", data::MODELS_SHOWN + 10);
            b.set_controls("t1", controls(|c| c.model = current));
        },
    );
    rig.click("model-chip");
    assert!(in_view(&mut rig, data::MODELS_SHOWN + 10));
    // The ones after it are there too: Down goes on, not round to the first.
    rig.with_window(|window, cx| window.press("down", cx));
    assert!(in_view(&mut rig, data::MODELS_SHOWN + 11));
}

/// The app's model list is usually read long before a thread's own model: a picker opened in
/// between still ends up on the current model once that is known.
#[core::prelude::v1::test]
fn a_picker_opened_before_the_threads_model_is_known_still_opens_on_it() {
    let mut rig = many_models();
    // The list is read now, and shared by every composer of this backend.
    rig.click("model-chip");
    rig.with_window(|window, cx| window.press("escape", cx));
    let backend = rig.backend.clone();
    let model = rig
        .cx
        .update(|cx| cx.new(|cx| ComposerModel::new(Target::Thread("t1".into()), backend, None, cx)));
    let window = open_window(&mut rig.cx, size(px(800.), px(600.)), |window, cx| {
        let composer = cx.new(|cx| ComposerView::new(model.clone(), "t1".into(), None, window, cx));
        composer.update(cx, |c, cx| {
            assert!(!c.model().read(cx).loaded());
            c.toggle_menu(super::Menu::Model, window, cx);
        });
        cx.new(|cx| Shell {
            _events: cx.subscribe(&composer, |_, _, _: &ComposerViewEvent, _| {}),
            composer,
        })
    });
    rig.window = window.into();
    rig.settle();
    assert_eq!(lit(&mut rig), [30]);
    assert!(in_view(&mut rig, 30));
}

/// The list read again behind an open picker (a model pulled meanwhile): the highlight stays on
/// the model it was on, so Enter takes that one.
#[core::prelude::v1::test]
fn the_pickers_highlight_stays_on_its_model_when_the_list_is_read_again() {
    let mut rig = many_models();
    rig.click("model-chip");
    rig.with_window(|window, cx| window.press("down", cx));
    assert_eq!(lit(&mut rig), [31]);
    let entry = |model: String| data::ModelEntry {
        provider: "fixture".into(),
        provider_name: "Fixture".into(),
        model,
        name: None,
    };
    rig.backend.set_choices(data::ModelChoices {
        entries: std::iter::once(entry("a-new-one".into()))
            .chain((0..40).map(|n| entry(format!("model-{n:02}"))))
            .collect(),
    });
    let backend: std::sync::Arc<dyn crate::model::Backend> = rig.backend.clone();
    rig.cx
        .update(|cx| crate::model::models::invalidate(&backend, cx));
    rig.settle();
    assert_eq!(lit(&mut rig), [32]);
    rig.with_window(|window, cx| window.press("enter", cx));
    assert_eq!(rig.controls().model, "model-31");
}

#[core::prelude::v1::test]
fn a_clicked_model_keeps_the_picker_open_and_an_effort_closes_it() {
    let mut rig = rig();
    rig.click("model-chip");
    for id in [
        "off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
    ] {
        assert!(rig.present(&format!("effort-{id}")), "{id}");
    }
    rig.click("effort-high");
    assert_eq!(
        rig.ops(),
        [ComposerOp::Pick {
            session: "t1".into(),
            pick: data::Pick::Effort(Some("high".into()))
        }]
    );
    assert_eq!(rig.controls().effort, "high");
    assert!(!rig.present("model-panel"), "an effort closes the menu");
    assert_eq!(rig.controls().effort_text(), "High");
    // A model by click: the menu stays for the effort, and the next effort closes it.
    rig.click("model-chip");
    rig.click("model-option-2");
    assert!(rig.present("model-panel"), "a model keeps the menu open");
    assert_eq!(rig.controls().model, "qwen3-coder");
    rig.click("effort-low");
    assert!(!rig.present("model-panel"));
}

#[core::prelude::v1::test]
fn the_mode_menu_picks_a_mode_and_closes() {
    let mut rig = rig();
    assert_eq!(rig.controls().mode, Mode::Auto, "a thread starts in Auto");
    rig.click("mode-chip");
    assert!(rig.present("mode-panel"));
    for mode in Mode::ALL {
        assert!(
            rig.present(&format!("mode-option-{}", mode.id())),
            "{mode:?}"
        );
    }
    rig.click("mode-option-plan");
    assert_eq!(
        rig.ops(),
        [ComposerOp::Pick {
            session: "t1".into(),
            pick: data::Pick::Mode(Mode::Plan)
        }]
    );
    assert!(!rig.present("mode-panel"));
    assert_eq!(rig.controls().mode, Mode::Plan);
}

impl Rig {
    /// The permissions menu's row that has the keyboard.
    fn focused_mode(&mut self) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| {
            let layout = self.layout();
            layout
                .get(&format!("mode-option-{}", mode.id()))
                .is_ok_and(|row| row.focused == Some(true))
        })
    }

    /// A key where the focus is (`press` puts it in the message box first).
    fn key(&mut self, keys: &'static str) {
        self.with_window(move |window, cx| window.press(keys, cx));
    }
}

/// Flaw 50: each mode is listed with its name and what it asks, one row under the other, and the
/// arrows go along them.
#[core::prelude::v1::test]
fn the_permissions_menu_says_what_every_mode_asks() {
    // A thread in Accept edits (the arrows start from its row).
    let mut rig = rig_with(Target::Thread("t1".into()), (800., 600.), |b: &FixtureBackend| {
        b.set_controls("t1", controls(|c| c.mode = Mode::AcceptEdits))
    });
    rig.click("mode-chip");
    let layout = rig.layout();
    let mut check = layout.check();
    let rows: Vec<String> = Mode::ALL
        .iter()
        .map(|mode| format!("mode-option-{}", mode.id()))
        .collect();
    for row in &rows {
        check
            .inside(row, "mode-panel")
            .inside(&format!("{row}/mode-name"), row)
            .inside(&format!("{row}/mode-description"), row);
    }
    for pair in rows.windows(2) {
        check.apart(&pair[0], &pair[1]);
        assert!(
            layout.bounds(&pair[0]).bottom() <= layout.bounds(&pair[1]).top() + px(0.5),
            "one under the other"
        );
    }
    check.assert();
    rig.key("down");
    assert_eq!(rig.focused_mode(), Some(Mode::Auto));
    rig.key("down");
    assert_eq!(rig.focused_mode(), Some(Mode::Yolo));
    rig.key("down");
    assert_eq!(rig.focused_mode(), Some(Mode::Manual), "round the end");
    rig.key("up");
    assert_eq!(rig.focused_mode(), Some(Mode::Yolo));
    rig.key("up");
    rig.key("up");
    rig.key("up");
    assert_eq!(rig.focused_mode(), Some(Mode::Plan));
    rig.key("enter");
    assert!(!rig.present("mode-panel"));
    assert_eq!(rig.controls().mode, Mode::Plan);
}

impl Rig {
}

fn on_head(head: athena_core::git::Head) -> Option<athena_core::git::Checkout> {
    Some(athena_core::git::Checkout {
        head,
        git_dir: "C:/no/such/repository/.git".into(),
    })
}

#[core::prelude::v1::test]
fn there_is_no_branch_line_under_the_card() {
    use athena_core::git::Head;
    let mut rig = rig_with(Target::Thread("t1".into()), (800., 600.), |backend| {
        backend.set_checkout("t1", on_head(Head::Branch("main".into())));
    });
    assert!(!rig.present("composer-branch"));
    let l = rig.layout();
    let (card, area) = (l.bounds("composer"), l.bounds("composer-area"));
    assert!(area.bottom() - card.bottom() < px(24.), "nothing under the card: {card:?} {area:?}");
}

#[core::prelude::v1::test]
fn a_menu_closes_on_escape_and_on_a_click_outside_and_the_chip_toggles_it() {
    let mut rig = rig();
    rig.click("model-chip");
    assert_eq!(rig.open_menu(), Some(Menu::Model));
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(!rig.present("model-panel"));
    // Outside the menu.
    rig.click("mode-chip");
    assert!(rig.present("mode-panel"));
    rig.click_at(point(px(5.), px(5.)));
    assert!(!rig.present("mode-panel"));
    // At once, with no pause: the next press on the chip is another press, so it opens.
    // The chip that is clicked while its menu is open closes it (the menu closed itself on the
    // press; the click of that same press does not reopen it).
    rig.click("mode-chip");
    assert!(rig.present("mode-panel"));
    rig.click("mode-chip");
    assert!(!rig.present("mode-panel"));
    // Only one menu at a time.
    rig.click("mode-chip");
    rig.click("model-chip");
    assert!(!rig.present("mode-panel"));
    assert!(rig.present("model-panel"));
}

#[core::prelude::v1::test]
fn a_model_change_while_a_turn_runs_neither_stops_nor_starts_a_turn() {
    // The fixture stands in for the core's deferral (`real_tests` has the real one): the footer
    // shows the pick at once and the only thing asked of the core is the pick.
    let mut rig = running_rig(Vec::new());
    rig.click("model-chip");
    rig.click("model-option-2");
    assert_eq!(rig.controls().model, "qwen3-coder");
    assert!(rig.controls().running);
    assert!(
        rig.ops()
            .iter()
            .all(|op| matches!(op, ComposerOp::Pick { .. })),
        "{:?}",
        rig.ops()
    );
}

// --- the new-thread screen ----------------------------------------------------------------------

fn draft_rig() -> Rig {
    rig_with(
        Target::Draft("prj_structure".into()),
        (800., 600.),
        |b: &FixtureBackend| {
            b.set_controls(
                "",
                controls(|c| {
                    c.provider = "fixture".into();
                    c.model = "fixture-model".into();
                }),
            )
        },
    )
}

#[core::prelude::v1::test]
fn a_send_from_the_new_thread_screen_creates_the_thread_first() {
    let mut rig = draft_rig();
    rig.set_text("build it");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        [ComposerOp::Create {
            project: "prj_structure".into(),
            model: None
        }]
    );
    // The first prompt is sent by the app model once the thread is open (`wiring_tests`); the
    // draft of this screen is forgotten.
    assert_eq!(
        rig.drafts().last(),
        Some(&("new:prj_structure".to_string(), String::new()))
    );
    // Until the new thread opens, the screen keeps the text and a second Enter makes nothing.
    assert_eq!(rig.text(), "build it");
    rig.press("enter");
    assert_eq!(rig.ops().len(), 1, "one thread: {:?}", rig.ops());
    assert!(rig.layout().get("composer-send").unwrap().disabled);
}

#[core::prelude::v1::test]
fn a_one_megabyte_paste_is_sent_whole_without_a_long_stall() {
    let mut rig = rig();
    let big = "0123456789abcdef ".repeat(64 * 1024); // 1.1 MB on one long wrapped line
    let started = std::time::Instant::now();
    rig.set_text(&big);
    rig.press("enter");
    let took = started.elapsed();
    let sent = rig.sends();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, big.trim());
    assert_eq!(rig.text(), "", "cleared once the send went through");
    // Generous for a debug build on a loaded machine; a freeze is many times this.
    assert!(took < std::time::Duration::from_secs(20), "took {took:?}");
    eprintln!("1 MB paste, laid out and sent in {took:?}");
}

#[core::prelude::v1::test]
fn a_second_enter_while_the_send_is_on_its_way_sends_nothing() {
    let mut rig = rig();
    rig.model(|m, cx| {
        m.send("once", false, cx);
        m.send("once", false, cx);
    });
    assert_eq!(rig.sends(), [("once".to_string(), false)]);
}

#[core::prelude::v1::test]
fn a_refused_new_thread_keeps_the_text_and_toasts() {
    let mut rig = draft_rig();
    rig.backend.fail_with(Some("No provider is configured."));
    rig.set_text("build it");
    rig.press("enter");
    assert_eq!(rig.text(), "build it");
    assert_eq!(
        rig.notices(),
        [(Kind::Error, "Could not send the message".to_string())]
    );
}

#[core::prelude::v1::test]
fn picks_on_the_new_thread_screen_wait_for_the_thread_and_the_model_becomes_the_default() {
    let mut rig = draft_rig();
    rig.click("mode-chip");
    rig.click("mode-option-auto");
    rig.click("model-chip");
    rig.click("effort-low");
    rig.click("model-chip");
    rig.click("model-option-3");
    // No thread yet: mode and effort are kept for it; the model is the default for new threads.
    let model = rig.model.clone();
    let picks = rig.read(|cx| model.read(cx).picks().clone());
    assert_eq!(picks.mode, Some(Mode::Auto));
    assert_eq!(picks.effort, Some(Some("low".to_string())));
    assert_eq!(
        rig.ops(),
        [ComposerOp::DefaultModel {
            provider: "local".into(),
            model: "llama-3.3-70b".into()
        }]
    );
    let shown = rig.controls();
    assert_eq!(
        (shown.mode, shown.effort.as_str(), shown.model.as_str()),
        (Mode::Auto, "low", "llama-3.3-70b")
    );
    // The thread is made with that model.
    rig.set_text("go");
    rig.press("enter");
    assert!(rig.ops().iter().any(|op| matches!(
        op,
        ComposerOp::Create { model: Some((p, m)), .. } if p == "local" && m == "llama-3.3-70b"
    )));
}

// --- a new thread's agent (CP11.26) -----------------------------------------------------------------

fn agent_rig(window: (f32, f32)) -> Rig {
    rig_with(
        Target::Draft("prj_structure".into()),
        window,
        |b: &FixtureBackend| {
            b.set_agents(fixture::agents());
            b.set_controls(
                "",
                controls(|c| {
                    c.provider = "fixture".into();
                    c.model = "fixture-model".into();
                }),
            )
        },
    )
}

#[core::prelude::v1::test]
fn the_agent_chip_shows_only_for_a_new_thread_with_agents() {
    let mut none = draft_rig();
    assert!(none.layout().get("agent-chip").is_err(), "no agents, no chip");
    let mut thread = rig_with(Target::Thread("t1".into()), (800., 600.), |b| {
        b.set_agents(fixture::agents())
    });
    assert!(thread.layout().get("agent-chip").is_err(), "fixed once started");
    let mut draft = agent_rig((800., 600.));
    let layout = draft.layout();
    assert!(layout.get("agent-chip").is_ok());
    layout.check().inside("agent-chip", "composer").assert();
}

#[core::prelude::v1::test]
fn a_picked_agent_gives_its_model_and_makes_the_thread_with_it() {
    let mut rig = agent_rig((800., 600.));
    rig.click("agent-chip");
    for row in 0..4 {
        assert!(rig.layout().get(&format!("agent-option-{row}")).is_ok(), "{row}");
    }
    rig.layout().check().inside("agent-panel", "shell").assert();
    let panel = rig.layout().bounds("agent-panel").size.width;
    assert_eq!(f32::from(panel), 320., "as wide as a menu is, not as its chip");
    // Its model is the thread's, and not the default for new threads.
    rig.click("agent-option-2");
    assert!(rig.layout().get("agent-panel").is_err(), "closed");
    assert_eq!(rig.controls().model, "fixture-model-large");
    assert_eq!(rig.ops(), []);
    // One without a model, and "No agent": the model is Settings' again.
    rig.click("agent-chip");
    rig.click("agent-option-3");
    assert_eq!(rig.controls().model, "fixture-model");
    rig.click("agent-chip");
    rig.click("agent-option-2");
    rig.click("agent-chip");
    rig.click("agent-option-0");
    assert_eq!(rig.controls().model, "fixture-model");

    rig.click("agent-chip");
    rig.click("agent-option-2");
    rig.set_text("go");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        [ComposerOp::CreateAs {
            project: "prj_structure".into(),
            model: Some(("fixture".into(), "fixture-model-large".into())),
            agent: "orchestrator".into(),
        }]
    );
}

#[core::prelude::v1::test]
fn a_model_picked_after_the_agent_wins_and_a_gone_agent_is_dropped() {
    let mut rig = agent_rig((800., 600.));
    rig.click("agent-chip");
    rig.click("agent-option-2");
    rig.model(|m, cx| m.pick_model("local", "llama-3.3-70b", cx));
    // Reading the agents again (the menu opens) keeps the pick of a model.
    rig.click("agent-chip");
    assert_eq!(rig.controls().model, "llama-3.3-70b");
    // Gone meanwhile: no agent, when the list is read again.
    rig.backend.set_agents(Vec::new());
    rig.model(|m, cx| m.refresh_agents(cx));
    assert!(rig.layout().get("agent-chip").is_err());
    assert!(rig.layout().get("agent-panel").is_err());
    let model = rig.model.clone();
    assert!(rig.read(|cx| model.read(cx).agent().is_none()));
    // The keyboard is back in the message.
    rig.with_window(|window, cx| {
        for key in ["h", "i"] {
            window.press(key, cx)
        }
    });
    assert_eq!(rig.text(), "hi");
}

#[core::prelude::v1::test]
fn an_agents_model_set_up_after_the_pick_is_used_and_a_shorter_list_keeps_the_keyboard() {
    let mut rig = agent_rig((800., 600.));
    rig.click("agent-chip");
    rig.click("agent-option-1");
    assert_eq!(rig.controls().model, "fixture-model", "sonnet is not set up");
    let mut agents = fixture::agents();
    agents[0].model_missing = None;
    agents[0].model = Some(("fixture".into(), "sonnet".into()));
    rig.backend.set_agents(agents.clone());
    rig.model(|m, cx| m.refresh_agents(cx));
    assert_eq!(rig.controls().model, "sonnet");

    rig.click("agent-chip");
    for key in ["down", "down"] {
        rig.with_window(|window, cx| window.press(key, cx));
    }
    agents.truncate(1);
    rig.backend.set_agents(agents);
    rig.model(|m, cx| m.refresh_agents(cx));
    for key in ["up", "enter"] {
        rig.with_window(|window, cx| window.press(key, cx));
    }
    let model = rig.model.clone();
    assert!(rig.read(|cx| model.read(cx).agent().is_none()), "No agent");
}

#[core::prelude::v1::test]
fn the_agent_menu_works_by_keyboard_and_fits_a_narrow_window() {
    let mut rig = agent_rig((420., 600.));
    rig.click("agent-chip");
    rig.layout().check().inside("agent-panel", "shell").assert();
    // (`press` focuses the input first; the menu's keys are the menu's.)
    for key in ["down", "down", "enter"] {
        rig.with_window(|window, cx| window.press(key, cx));
    }
    let model = rig.model.clone();
    assert_eq!(
        rig.read(|cx| model.read(cx).agent().map(|a| a.name.clone())),
        Some("orchestrator".to_string())
    );
    rig.click("agent-chip");
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(rig.layout().get("agent-panel").is_err());
}

// --- the draft ------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn typing_reports_the_draft_and_a_send_clears_it() {
    let mut rig = rig();
    rig.type_text("half a thought");
    assert_eq!(
        rig.drafts().last(),
        Some(&("t1".to_string(), "half a thought".to_string()))
    );
    rig.press("enter");
    assert_eq!(
        rig.drafts().last(),
        Some(&("t1".to_string(), String::new())),
        "sent: no draft"
    );
}

// --- layout ---------------------------------------------------------------------------------------

fn card_width(window: f32) -> f32 {
    (window - 32.).min(LANE)
}

fn long_model(c: &mut Controls) {
    c.model = format!("openrouter/{}", "very-long-model-name-".repeat(14));
    c.context = Some((150_000, 200_000));
}

#[core::prelude::v1::test]
fn the_card_is_the_lane_wide_centred_and_its_footer_is_one_row_at_three_window_widths() {
    for w in [640., 1100., 1920.] {
        let mut rig = rig_with(
            Target::Thread("t1".into()),
            (w, 600.),
            |b: &FixtureBackend| {
                b.set_controls("t1", controls(|c| c.context = Some((18_000, 200_000))))
            },
        );
        let layout = rig.layout();
        let card = layout.bounds("composer");
        assert!(
            (card.size.width.as_f32() - card_width(w)).abs() < 1.,
            "{w}: card {}",
            card.size.width.as_f32()
        );
        let left = card.left().as_f32();
        let right = w - card.right().as_f32();
        assert!((left - right).abs() < 1., "{w}: centred ({left} / {right})");
        assert!(
            (layout.bounds("shell").bottom().as_f32() - card.bottom().as_f32() - 16.).abs() < 1.,
            "{w}: 16 px under the card"
        );
        let mut check = layout.check();
        check
            .inside("composer-footer", "composer")
            .inside("composer-input", "composer")
            .inside("composer-send", "composer")
            .inside("mode-chip", "composer-footer")
            .inside("model-chip", "composer-footer")
            .same_row("mode-chip", "model-chip")
            .same_row("model-chip", "composer-send")
            .no_overflow("mode-chip/label")
            .no_overflow("model-chip/label");
        check.assert();
        // The send button is a 32 px circle at the footer's right end.
        let send = layout.bounds("composer-send");
        assert_eq!(
            (send.size.width.as_f32(), send.size.height.as_f32()),
            (32., 32.)
        );
        assert!(layout.bounds("model-chip").right() < send.left());
    }
}

#[core::prelude::v1::test]
fn a_very_long_model_name_is_cut_and_never_pushes_the_send_button_out_of_the_card() {
    for w in [384., 640., 1100.] {
        let mut rig = rig_with(
            Target::Thread("t1".into()),
            (w, 600.),
            |b: &FixtureBackend| b.set_controls("t1", controls(long_model)),
        );
        let layout = rig.layout();
        let card = layout.bounds("composer");
        let send = layout.bounds("composer-send");
        let chip = layout.bounds("model-chip");
        assert!(send.right() <= card.right(), "{w}: send inside the card");
        assert!(
            chip.right() <= send.left(),
            "{w}: chip before the send button"
        );
        assert!(chip.left() >= card.left(), "{w}: chip inside the card");
        let mut check = layout.check();
        check.same_row("model-chip", "composer-send");
        check.assert();
    }
}

#[core::prelude::v1::test]
fn the_input_grows_to_its_maximum_and_then_scrolls() {
    let mut rig = rig();
    let height = |rig: &mut Rig, lines: usize| {
        let text = (1..=lines)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        rig.set_text(&text);
        let layout = rig.layout();
        (
            layout.bounds("composer-input").size.height.as_f32(),
            layout.bounds("composer").size.height.as_f32(),
            layout.bounds("composer").bottom().as_f32(),
        )
    };
    let (one, card_one, bottom_one) = height(&mut rig, 1);
    let (two, ..) = height(&mut rig, 2);
    let (five, ..) = height(&mut rig, 5);
    let (nine, ..) = height(&mut rig, view::MAX_ROWS);
    let (twelve, card_twelve, bottom_twelve) = height(&mut rig, 12);
    let (thirty, ..) = height(&mut rig, 30);
    assert!((one - two).abs() < 1., "two lines at least: {one} {two}");
    assert!(five > two + 20., "it grows: {two} {five}");
    assert!(nine > five, "{five} {nine}");
    assert!(
        (twelve - nine).abs() < 1. && (thirty - nine).abs() < 1.,
        "and stops at its maximum ({nine}): {twelve} {thirty}"
    );
    // The card grows upward: its bottom edge stays where it was.
    assert!(
        (bottom_one - bottom_twelve).abs() < 1.,
        "{bottom_one} {bottom_twelve}"
    );
    assert!(card_twelve > card_one + 100.);
    // The maximum is about t3code's `max-h-52` (208 px).
    assert!((170.0..=240.0).contains(&nine), "maximum height {nine}");
    // Scrolled, not cut: the whole text is still in the input.
    assert!(rig.text().ends_with("line 30"));
}

#[core::prelude::v1::test]
fn the_queue_sits_above_the_card_and_each_item_has_its_buttons_on_its_row() {
    let items = vec![
        queued("a", "Then run the tests"),
        queued(
            "b",
            &"a very long prompt that wants more than two lines ".repeat(12),
        ),
    ];
    let mut rig = running_rig(items);
    let layout = rig.layout();
    let card = layout.bounds("composer");
    let queue = layout.bounds("composer-queue");
    assert!(queue.bottom() <= card.top(), "the queue is above the card");
    assert!(queue.right() <= card.right() + px(1.));
    let mut check = layout.check();
    check
        .inside("composer-queue", "composer-area")
        // Under the message, at its right edge (flaw 49).
        .apart("queued-send-0", "queued-text-0")
        .apart("queued-remove-0", "queued-text-0")
        .same_row("queued-remove-0", "queued-send-0")
        .same_row("queued-steer-0", "queued-send-0")
        .same_row("queued-send-1", "queued-remove-1")
        .inside("queued-text-1", "composer-queue")
        .no_overflow("queued-send-0/label")
        .no_overflow("queued-steer-0/label");
    check.assert();
    // The long prompt is cut at two lines.
    let long = layout.bounds("queued-text-1").size.height.as_f32();
    let short = layout.bounds("queued-text-0").size.height.as_f32();
    assert!(long > short * 1.2 && long < short * 2., "{long} vs {short}");
    assert!(rig.present("queued-more-1") && !rig.present("queued-more-0"));
    // One column: the last button of every row ends where the messages do (flaw 49).
    let (first, second) = (layout.bounds("queued-remove-0"), layout.bounds("queued-remove-1"));
    assert!((first.right() - second.right()).abs() < px(0.6), "{first:?} {second:?}");
    assert!((first.right() - layout.bounds("queued-text-0").right()).abs() < px(8.));
    // The bubbles are right-aligned like the user's own messages.
    assert!((layout.bounds("queued-0").right() - card.right()).abs() < px(1.));
}

#[core::prelude::v1::test]
fn the_menus_open_above_the_card_inside_the_window() {
    let mut rig = rig();
    rig.click("model-chip");
    let layout = rig.layout();
    let (panel, card) = (layout.bounds("model-panel"), layout.bounds("composer"));
    assert!(
        panel.bottom() <= card.bottom() - px(20.),
        "above the footer"
    );
    assert!(panel.right() <= card.right() + px(1.));
    assert!(panel.top() >= px(0.) && panel.left() >= px(0.));
    let mut check = layout.check();
    check
        .inside("model-search", "model-panel")
        .inside("effort-list", "model-panel");
    check.assert();
    rig.click("mode-chip");
    let layout = rig.layout();
    let panel = layout.bounds("mode-panel");
    assert!(panel.left() >= card.left() - px(1.));
    let mut check = layout.check();
    check
        .inside("mode-option-plan", "mode-panel")
        .inside("mode-option-yolo", "mode-panel");
    check.assert();
}

/// The label of an element, as its menu row names it.
fn label_of(rig: &mut Rig, name: &str) -> String {
    rig.layout().get(name).unwrap().label.clone().unwrap()
}

/// CP12.9 (flaw 18): a star keeps a model on top under "Favourites", a pick under "Recent", and
/// the rest follow under their provider's name, each model listed once.
#[core::prelude::v1::test]
fn the_picker_keeps_favourites_and_recent_picks_on_top() {
    let mut rig = many_models();
    rig.click("model-chip");
    assert!(rig.present("model-heading-0"));
    assert!(!rig.present("model-heading-1"), "one provider, nothing kept yet");
    // The lit row (the current model) shows its star.
    rig.click("model-star-30");
    assert!(rig.present("model-panel"), "a star does not close the list");
    assert_eq!(rig.controls().model, "model-30", "nor pick");
    // No row moves while the list is open: a second click takes the star off the same model.
    assert_eq!(label_of(&mut rig, "model-option-30"), "model-30, Fixture");
    rig.click("model-star-30");
    let favourite = |rig: &mut Rig| {
        let view = rig.view.clone();
        rig.read(|cx| view.read(cx).model().read(cx).model_memory(cx))
            .is_favourite("fixture", "model-30")
    };
    assert!(!favourite(&mut rig));
    rig.click("model-star-30");
    assert!(favourite(&mut rig));
    // Opened again, the list is at its current model, which stands first.
    rig.with_window(|window, cx| window.press("escape", cx));
    assert!(!rig.present("model-panel"), "Escape still closes it after a star");
    rig.click("model-chip");
    rig.settle();
    assert_eq!(label_of(&mut rig, "model-option-0"), "model-30, Fixture");
    let said = |rig: &mut Rig, name: &str| rig.layout().get(name).unwrap().text.clone().unwrap();
    assert_eq!(said(&mut rig, "model-heading-0"), "Favourites");
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("model-heading-0", "model-panel")
        .inside("model-option-0", "model-panel")
        .inside("model-star-0", "model-option-0")
        .apart("model-heading-0", "model-option-0");
    check.assert();
    let view = rig.view.clone();
    let kept = rig.read(|cx| view.read(cx).model().read(cx).model_memory(cx));
    assert!(kept.is_favourite("fixture", "model-30"));
}

/// A favourite or a recent pick says whose it is, as the rows under a provider's name need not.
#[core::prelude::v1::test]
fn a_kept_model_names_its_provider() {
    let mut rig = many_models();
    rig.click("model-chip");
    rig.click("model-star-30");
    assert!(!rig.present("model-provider-30"), "it stands under the provider's name");
    rig.with_window(|window, cx| window.press("escape", cx));
    rig.click("model-chip");
    rig.settle();
    let layout = rig.layout();
    assert_eq!(layout.get("model-provider-0").unwrap().text.as_deref(), Some("Fixture"));
    layout
        .check()
        .inside("model-provider-0", "model-option-0")
        .apart("model-provider-0", "model-star-0")
        .assert();
}

/// The permissions menu and the picker stay below the title bar of a low window; what has no room
/// scrolls.
#[core::prelude::v1::test]
fn the_footers_menus_fit_a_low_window() {
    let low = crate::ui_state::MIN_WINDOW.1;
    let mut rig = rig_with(Target::Thread("t1".into()), (352., low), |_: &FixtureBackend| {});
    for (chip, panel) in [("mode-chip", "mode-panel"), ("model-chip", "model-panel")] {
        rig.click(chip);
        rig.settle();
        let top = rig.layout().bounds(panel).top().as_f32();
        assert!(top >= crate::titlebar::HEIGHT, "{panel}: {top}");
    }
}

/// CP12.9 (flaw 16): `/` alone lists the commands and then the skills under their headings; a
/// search has no headings.
#[core::prelude::v1::test]
fn a_bare_slash_lists_commands_then_skills_under_headings() {
    let mut rig = rig();
    rig.type_text("/");
    rig.settle();
    let layout = rig.layout();
    assert_eq!(
        layout.get("suggest-heading:0").unwrap().text.as_deref(),
        Some("Commands")
    );
    rig.type_text("in");
    rig.settle();
    assert!(!rig.present("suggest-heading:0"), "a search is one list");
    assert!(rig.present("suggest-item:0"));
}

/// CP8.2: the context meter left the footer for the thread details card.
#[core::prelude::v1::test]
fn the_context_meter_is_not_in_the_composer_any_more() {
    let mut rig = running_rig(Vec::new());
    assert!(!rig.present("context-meter"), "it is in the thread details");
    assert!(rig.present("composer-footer"));
}

/// Each request of a turn reports its usage: the controls (and the meter that reads them) are read
/// again, not only at the turn's end.
#[core::prelude::v1::test]
fn a_request_reporting_its_usage_reads_the_context_again() {
    let mut rig = running_rig(Vec::new());
    rig.settle();
    let before = rig.backend.control_reads("t1");
    rig.emit(CoreEvent::Usage {
        session_id: "t1".into(),
        input_tokens: Some(25_100),
        output_tokens: Some(780),
        seconds: Some(7.8),
    });
    rig.settle();
    assert!(rig.backend.control_reads("t1") > before);
}

mod input;

mod asking;

mod skills;

/// CP12.13: the ring shows from 70% of the window, with its panel's "Compact now".
#[test]
fn the_context_ring_shows_from_seventy_percent_and_compacts() {
    let ringed = |used: usize| {
        rig_with(
            Target::Thread("t1".into()),
            (800., 600.),
            move |b: &FixtureBackend| {
                b.set_controls("t1", controls(|c| c.context = Some((used, 200_000))))
            },
        )
    };
    assert!(ringed(139_000).layout().get("context-ring").is_err());
    let mut rig = ringed(188_000);
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("context-ring", "composer")
        .same_row("context-ring", "model-chip");
    check.assert();
    rig.click("context-ring");
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("context-panel-numbers", "context-panel")
        .inside("compact-now", "context-panel");
    check.assert();
    rig.click("compact-now");
    assert!(
        rig.ops().iter().any(|op| matches!(
            op,
            ComposerOp::Compact { focus, .. } if focus.is_empty()
        )),
        "{:?}",
        rig.ops()
    );
    assert!(rig.layout().get("context-panel").is_err(), "closed");
}

/// CP12.13: "Compact now" is no message: the edit of a queued prompt in the input stays, and so
/// does the draft it put aside.
#[test]
fn compact_now_leaves_what_is_in_the_input() {
    let mut rig = rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        |b: &FixtureBackend| {
            b.set_controls(
                "t1",
                controls(|c| {
                    c.context = Some((188_000, 200_000));
                    c.queue = vec![queued("q1", "first")];
                }),
            )
        },
    );
    rig.set_text("my draft");
    rig.click("queued-edit-0");
    rig.set_text("first, edited");
    rig.click("context-ring");
    rig.click("compact-now");
    assert!(rig.ops().iter().any(|op| matches!(op, ComposerOp::Compact { .. })));
    assert_eq!(rig.text(), "first, edited");
    assert_eq!(rig.read_model(|m| m.editing().map(str::to_string)).as_deref(), Some("q1"));
    rig.click("queued-cancel-0");
    assert_eq!(rig.text(), "my draft");
}

/// CP12.13: a turn compacted the thread with the ring's panel open: the panel goes with the ring
/// and does not come back by itself.
#[test]
fn the_context_panel_closes_with_its_ring() {
    let full = |used: usize| controls(|c| c.context = Some((used, 200_000)));
    let mut rig = rig_with(
        Target::Thread("t1".into()),
        (800., 600.),
        |b: &FixtureBackend| b.set_controls("t1", full(188_000)),
    );
    rig.click("context-ring");
    assert_eq!(rig.open_menu(), Some(Menu::Context));
    rig.backend.set_controls("t1", full(20_000));
    rig.model(|m, cx| m.invalidate(cx));
    assert_eq!(rig.open_menu(), None);
    rig.type_text("typed on");
    assert_eq!(rig.text(), "typed on", "the keyboard is in the input again");
    rig.backend.set_controls("t1", full(188_000));
    rig.model(|m, cx| m.invalidate(cx));
    assert!(rig.present("context-ring") && !rig.present("context-panel"));
}

/// CP12.13: a queued prompt taken out and put back shows its row when its turn starts, with the
/// files that went with it.
#[test]
fn a_prompt_put_back_in_the_queue_shows_its_row_with_its_files() {
    let mut rig = running_rig(vec![queued("q1", "read this")]);
    let thread = rig.thread.clone().unwrap();
    let file = crate::thread::data::FileChip {
        name: "notes.txt".into(),
        size: Some(12),
    };
    rig.cx.update(|cx| {
        thread.update(cx, |t, _| {
            t.forget_prompt("q1");
            t.expect_prompt_with("q1", "read this", Vec::new(), vec![file.clone()]);
        })
    });
    rig.click("queued-remove-0");
    assert_eq!(rig.expected(), 0);
    let discarded = rig.events.borrow().iter().any(|e| {
        matches!(e, ComposerViewEvent::Discarded { admission_id, text, .. }
            if admission_id == "q1" && text == "read this")
    });
    assert!(discarded, "the frame is told, to offer Undo");
    let restore = QueueOp::Restore("q1".into());
    crate::model::Backend::queue_op(&*rig.backend, "t1", &restore).unwrap();
    rig.model(|m, cx| m.invalidate(cx));
    assert_eq!(rig.expected(), 1);
    assert_eq!(rig.controls().queue[0].id, "q1");
    rig.emit(started("q1"));
    let shown = rig.read(|cx| match &thread.read(cx).rows().last().unwrap().kind {
        RowKind::User { text, files, .. } => Some((text.to_string(), files.clone())),
        _ => None,
    });
    assert_eq!(shown, Some(("read this".to_string(), vec![file])));
}
