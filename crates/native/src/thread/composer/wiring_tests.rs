//! The composer in the app: the app model makes it with the thread's model and hands it the
//! core's events; the new-thread screen creates a thread, opens it and sends the first prompt
//! there with the picks made on the screen; the workspace keeps the drafts in `native-ui.json`
//! (per thread, bounded) and lays the card out under the open thread and in the new-thread
//! screen at three window widths, with the sidebar open or collapsed and the right panel open.

use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, px, size};
use athena_core::CoreEvent;
use athena_testdir::tempdir;

use super::data::{Drafts, Mode};
use super::*;
use crate::model::{
    AppModel, FixtureBackend, Selection,
    backend::ComposerOp,
    fixture::{self, NOW_MS},
};
use crate::testing::{draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::thread::model::RowKind;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

struct App {
    cx: HeadlessAppContext,
    backend: Arc<FixtureBackend>,
    model: Entity<AppModel>,
}

fn app() -> App {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::thread::composer::view::bind(cx);
    });
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let model = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS))
        })
    };
    App { cx, backend, model }
}

impl App {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
        }
    }

    fn composer(&mut self) -> Entity<ComposerModel> {
        let model = self.model.clone();
        self.cx
            .update(|cx| model.read(cx).composer().cloned())
            .expect("a composer is open")
    }
}

#[core::prelude::v1::test]
fn opening_a_thread_makes_its_composer_and_the_cores_events_reach_it() {
    let mut app = app();
    let model = app.model.clone();
    assert!(app.cx.update(|cx| model.read(cx).composer().is_none()));
    app.cx
        .update(|cx| model.update(cx, |m, cx| m.open("t1", cx)));
    app.settle();
    let composer = app.composer();
    let target = app.cx.update(|cx| composer.read(cx).target().clone());
    assert_eq!(target, Target::Thread("t1".into()));
    assert!(!app.cx.update(|cx| composer.read(cx).running()));
    // A turn starts in the core: the composer shows it runs (Stop) and, with the queue changed,
    // lists what waits.
    app.backend.update_controls("t1", |c| {
        c.running = true;
        c.queue.push(data::QueuedItem {
            id: "q".into(),
            text: "later".into(),
            shown: false,
            skills: Vec::new(),
            steer: false,
            can_steer: true,
        });
    });
    app.backend.emit(CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: "x".into(),
    });
    app.settle();
    assert!(app.cx.update(|cx| composer.read(cx).running()));
    assert_eq!(app.cx.update(|cx| composer.read(cx).queue().len()), 1);
    // An event of another thread changes nothing here.
    app.backend.update_controls("t1", |c| c.running = false);
    app.backend.emit(CoreEvent::Idle {
        session_id: "t2".into(),
    });
    app.settle();
    assert!(app.cx.update(|cx| composer.read(cx).running()));
    app.backend.emit(CoreEvent::Idle {
        session_id: "t1".into(),
    });
    app.settle();
    assert!(!app.cx.update(|cx| composer.read(cx).running()));
    // Another thread, another composer; none when nothing is open.
    app.cx
        .update(|cx| model.update(cx, |m, cx| m.open("t2", cx)));
    app.settle();
    let second = app.composer();
    assert_eq!(
        app.cx.update(|cx| second.read(cx).target().clone()),
        Target::Thread("t2".into())
    );
    app.cx
        .update(|cx| model.update(cx, |m, cx| m.clear_selection(cx)));
    assert!(app.cx.update(|cx| model.read(cx).composer().is_none()));
}

#[core::prelude::v1::test]
fn the_new_thread_screen_creates_the_thread_opens_it_and_sends_the_first_prompt_with_its_picks() {
    let mut app = app();
    let model = app.model.clone();
    app.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
    app.settle();
    let composer = app.composer();
    assert_eq!(
        app.cx.update(|cx| composer.read(cx).target().clone()),
        Target::Draft("prj_structure".into())
    );
    app.cx.update(|cx| {
        composer.update(cx, |c, cx| {
            c.pick_mode(Mode::Plan, cx);
            c.pick_effort(Some("high"), cx);
            c.send("build it", false, cx);
        })
    });
    app.settle();
    let ops = app.backend.composer_ops();
    let created = match &ops[0] {
        ComposerOp::Create { project, model } => {
            assert_eq!((project.as_str(), model), ("prj_structure", &None));
            "new-7".to_string()
        }
        other => panic!("first, a thread is made: {other:?}"),
    };
    // The thread is open (the fixture names it `new-<n>`) and its composer sent the prompt.
    let selected = app.cx.update(|cx| model.read(cx).selected().clone());
    let Selection::Thread(id) = selected else {
        panic!(
            "the new thread is open: {:?}",
            app.cx.update(|cx| model.read(cx).selected().clone())
        )
    };
    assert!(id.starts_with("new-"), "{id} ({created})");
    match &ops[1] {
        ComposerOp::Send {
            session,
            request,
            picks,
        } => {
            assert_eq!(session, &id);
            assert_eq!(request.text, "build it");
            assert_eq!(picks.mode, Some(Mode::Plan));
            assert_eq!(picks.effort, Some(Some("high".to_string())));
        }
        other => panic!("then the first prompt: {other:?}"),
    }
    assert_eq!(ops.len(), 2, "{ops:?}");
    // The new thread's composer is a thread's; its timeline shows the prompt when the turn starts.
    let second = app.composer();
    assert_eq!(
        app.cx.update(|cx| second.read(cx).target().clone()),
        Target::Thread(id.clone())
    );
    let admission = match &ops[1] {
        ComposerOp::Send { request, .. } => request.admission_id.clone(),
        _ => unreachable!(),
    };
    app.backend.emit(CoreEvent::TurnStarted {
        session_id: id,
        admission_id: admission,
    });
    app.settle();
    let thread = app
        .cx
        .update(|cx| model.read(cx).thread().cloned())
        .unwrap();
    let last = app
        .cx
        .update(|cx| match &thread.read(cx).rows().last().unwrap().kind {
            RowKind::User { text, .. } => text.to_string(),
            _ => String::new(),
        });
    assert_eq!(last, "build it");
}

#[core::prelude::v1::test]
fn a_new_thread_that_cannot_be_made_stays_on_the_screen_with_its_text() {
    let mut app = app();
    let model = app.model.clone();
    app.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
    app.settle();
    app.backend.fail_with(Some("No provider is configured."));
    let composer = app.composer();
    app.cx
        .update(|cx| composer.update(cx, |c, cx| c.send("build it", false, cx)));
    app.settle();
    assert_eq!(
        app.cx.update(|cx| model.read(cx).selected().clone()),
        Selection::Draft("prj_structure".into())
    );
    assert_eq!(app.backend.composer_ops().len(), 1);
}

// --- the workspace: drafts and layout -------------------------------------------------------------

struct Ws {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: Arc<FixtureBackend>,
    model: Entity<AppModel>,
    ws: Entity<Workspace>,
}

fn workspace(size_px: (f32, f32), state: UiState, data_dir: Option<std::path::PathBuf>) -> Ws {
    let mut app = app();
    let model = app.model.clone();
    let root_model = model.clone();
    let window = open_window(
        &mut app.cx,
        size(px(size_px.0), px(size_px.1)),
        move |window, cx| {
            cx.new(|cx| Workspace::with_model(state, data_dir, root_model, window, cx))
        },
    );
    let handle: AnyWindowHandle = window.into();
    let ws = app
        .cx
        .update_window(handle, |root, _, _| {
            root.downcast::<Workspace>().expect("the workspace")
        })
        .unwrap();
    Ws {
        cx: app.cx,
        window: handle,
        backend: app.backend,
        model,
        ws,
    }
}

impl Ws {
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    fn open(&mut self, id: &str) {
        let model = self.model.clone();
        self.cx
            .update(|cx| model.update(cx, |m, cx| m.open(id, cx)));
        self.settle();
    }

    fn type_into_composer(&mut self, text: &str) {
        let ws = self.ws.clone();
        let view = self
            .cx
            .update(|cx| ws.read(cx).composer_view().cloned())
            .expect("a composer view");
        self.cx
            .update_window(self.window, |_, window, cx| {
                view.update(cx, |v, cx| v.set_text(text, window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn composer_text(&mut self) -> String {
        let ws = self.ws.clone();
        self.cx.update(|cx| {
            let view = ws
                .read(cx)
                .composer_view()
                .cloned()
                .expect("a composer view");
            view.read(cx).text(cx)
        })
    }

    /// The open thread's first message opens in its editor.
    fn edit_first_message(&mut self) {
        let model = self.model.clone();
        self.cx.update(|cx| {
            let thread = model.read(cx).thread().cloned().expect("a thread");
            thread.update(cx, |t, cx| {
                let key = t
                    .rows()
                    .iter()
                    .find(|r| matches!(r.kind, RowKind::User { row: Some(_), .. }))
                    .expect("a message")
                    .key;
                t.begin_edit(key, cx);
            });
        });
        self.settle();
    }

    fn editor(&mut self) -> Option<Entity<ComposerView>> {
        let ws = self.ws.clone();
        self.cx.update(|cx| {
            let view = ws.read(cx).thread_view().cloned()?;
            view.read(cx).editor().cloned()
        })
    }

    fn write_in_editor(&mut self, text: &str) {
        let editor = self.editor().expect("an editor");
        self.cx
            .update_window(self.window, |_, window, cx| {
                editor.update(cx, |e, cx| e.set_text(text, window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn edited_text(&mut self) -> Option<String> {
        let editor = self.editor()?;
        Some(self.cx.update(|cx| editor.read(cx).text(cx)))
    }

    fn draft(&mut self, key: &str) -> Option<String> {
        let ws = self.ws.clone();
        self.cx
            .update(|cx| ws.read(cx).state().drafts.get(key).map(str::to_string))
    }
}

#[core::prelude::v1::test]
fn drafts_are_kept_per_thread_restored_on_return_saved_to_the_file_and_removed_when_empty() {
    let dir = tempdir().unwrap();
    let mut ws = workspace(
        (1100., 700.),
        UiState::default(),
        Some(dir.path().to_path_buf()),
    );
    ws.open("t1");
    assert_eq!(ws.composer_text(), "");
    ws.type_into_composer("half of t1");
    assert_eq!(ws.draft("t1").as_deref(), Some("half of t1"));
    // Another thread has its own composer, empty; its own draft.
    ws.open("t2");
    assert_eq!(ws.composer_text(), "", "t2 starts empty");
    ws.type_into_composer("t2 thing");
    assert_eq!(ws.draft("t2").as_deref(), Some("t2 thing"));
    // Back: what was typed is there.
    ws.open("t1");
    assert_eq!(ws.composer_text(), "half of t1");
    // The file has them (written debounced in the app; now, on quit).
    let wsc = ws.ws.clone();
    ws.cx.update(|cx| wsc.read(cx).save_now());
    let saved = UiState::load(dir.path());
    assert_eq!(saved.drafts.get("t1"), Some("half of t1"));
    assert_eq!(saved.drafts.get("t2"), Some("t2 thing"));
    // A new run starts from them.
    let mut again = workspace((1100., 700.), saved, None);
    again.open("t2");
    assert_eq!(again.composer_text(), "t2 thing");
    // Emptied: removed, not kept as "".
    ws.type_into_composer("");
    assert_eq!(ws.draft("t1"), None);
    ws.cx.update(|cx| wsc.read(cx).save_now());
    assert_eq!(UiState::load(dir.path()).drafts.get("t1"), None);
    assert_eq!(UiState::load(dir.path()).drafts.get("t2"), Some("t2 thing"));
}

#[core::prelude::v1::test]
fn a_sent_message_leaves_no_draft_behind() {
    let mut ws = workspace((1100., 700.), UiState::default(), None);
    ws.open("t1");
    ws.type_into_composer("send me");
    assert_eq!(ws.draft("t1").as_deref(), Some("send me"));
    let wsc = ws.ws.clone();
    let composer = ws
        .cx
        .update(|cx| ws.model.read(cx).composer().cloned())
        .unwrap();
    ws.cx
        .update_window(ws.window, |_, _, cx| {
            let _ = wsc;
            composer.update(cx, |c, cx| c.send("send me", false, cx))
        })
        .unwrap();
    ws.settle();
    assert_eq!(ws.composer_text(), "");
    assert_eq!(ws.draft("t1"), None);
}

/// CP11.17: an edit of a sent message that was not sent is there again when its thread is.
#[core::prelude::v1::test]
fn an_unsent_edit_waits_for_its_thread() {
    let mut ws = workspace((1100., 700.), UiState::default(), None);
    ws.open("t1");
    ws.edit_first_message();
    let sent = ws.edited_text().unwrap();
    // Nothing was written: there is nothing to go on with.
    ws.open("t2");
    ws.open("t1");
    assert_eq!(ws.edited_text(), None);
    ws.edit_first_message();
    ws.write_in_editor("in other words");
    ws.open("t2");
    assert_eq!(ws.edited_text(), None, "it is t1's");
    assert_eq!(ws.composer_text(), "", "and no draft of the message box");
    ws.open("t1");
    assert_eq!(ws.edited_text().as_deref(), Some("in other words"));
    assert_eq!(ws.draft("t1"), None);
    // A turn runs when the thread is opened: the message cannot be edited, its pencil opens the
    // edit later.
    ws.open("t2");
    ws.backend.update_controls("t1", |c| c.running = true);
    ws.open("t1");
    assert_eq!(ws.edited_text(), None);
    ws.open("t2");
    ws.backend.update_controls("t1", |c| c.running = false);
    ws.open("t1");
    assert_eq!(ws.edited_text().as_deref(), Some("in other words"));
    // Cancelled, it is gone.
    let editor = ws.editor().unwrap();
    ws.cx
        .update(|cx| editor.update(cx, |e, cx| e.cancel_edit(cx)));
    ws.settle();
    ws.open("t2");
    ws.open("t1");
    assert_eq!(ws.edited_text(), None);
    ws.edit_first_message();
    assert_eq!(ws.edited_text(), Some(sent));
}

#[core::prelude::v1::test]
fn drafts_of_threads_the_list_no_longer_has_are_dropped_after_a_week() {
    let now = crate::model::system_now_ms();
    let mut state = UiState::default();
    state
        .drafts
        .set("gone-old", "old", now - Drafts::STALE_MS - 1000);
    state.drafts.set("gone-recent", "recent", now - 1000);
    state
        .drafts
        .set("t2", "kept: still listed", now - 30 * 24 * 3600 * 1000);
    state
        .drafts
        .set("new:prj_missing", "old", now - Drafts::STALE_MS - 1000);
    state
        .drafts
        .set("new:prj_structure", "kept", now - Drafts::STALE_MS - 1000);
    let mut ws = workspace((1100., 700.), state, None);
    ws.open("t1");
    assert_eq!(ws.draft("gone-old"), None);
    assert_eq!(ws.draft("new:prj_missing"), None);
    assert_eq!(ws.draft("gone-recent").as_deref(), Some("recent"));
    assert_eq!(ws.draft("t2").as_deref(), Some("kept: still listed"));
    assert_eq!(ws.draft("new:prj_structure").as_deref(), Some("kept"));
}

#[core::prelude::v1::test]
fn the_composer_sits_at_the_bottom_of_the_thread_whatever_the_window_and_the_panels() {
    for window in [(640., 480.), (1100., 700.), (1920., 1080.)] {
        for (sidebar, right) in [(true, false), (false, false), (true, true), (false, true)] {
            let mut state = UiState::default();
            state.sidebar.open = sidebar;
            state.right_panel.open = right;
            let mut ws = workspace(window, state, None);
            ws.open("t1");
            let l = layout(&mut ws.cx, ws.window);
            let ctx = format!("{window:?} sidebar {sidebar} right {right}");
            let (main, card) = (l.bounds("main"), l.bounds("composer"));
            let mut check = l.check();
            check
                .inside("composer", "main")
                .inside("composer", "thread")
                .inside("composer-footer", "composer")
                .same_row("model-chip", "composer-send")
                .no_overflow("mode-chip/label");
            let failures = check.failures().to_vec();
            assert!(failures.is_empty(), "{ctx}: {failures:?}");
            // 16 px of margin each side at the least, centred in the main area (or `shift` px to
            // the left of its centre, when the sidebar is hidden and the details card sits on the
            // right, CP8.10), the lane's width at the most, 16 px above the main area's bottom.
            let shift = ws.cx.update(|cx| ws.ws.read(cx).lane_shift());
            assert_eq!(
                shift > 0.,
                !sidebar && !right && window.0 == 1100.,
                "{ctx}: shift {shift}"
            );
            let (left, right_gap) = (
                (card.left() - main.left()).as_f32(),
                (main.right() - card.right()).as_f32(),
            );
            assert!(
                left >= 15.9 && right_gap >= 15.9,
                "{ctx}: margins {left} {right_gap}"
            );
            assert!(
                (left + 2. * shift - right_gap).abs() < 1.,
                "{ctx}: centred, {shift} px to the left"
            );
            assert!(card.size.width.as_f32() <= super::view::LANE + 0.5, "{ctx}");
            assert!(
                (main.bottom() - card.bottom()).as_f32() > 15.5
                    && (main.bottom() - card.bottom()).as_f32() < 16.5,
                "{ctx}: bottom"
            );
            // The timeline above it is still there and above the card.
            let timeline = l.bounds("timeline");
            assert!(timeline.bottom() <= card.top() + px(1.), "{ctx}");
        }
    }
}

#[core::prelude::v1::test]
fn the_new_thread_screen_centres_the_headline_and_the_composer() {
    for window in [(640., 480.), (1100., 700.), (1920., 1080.)] {
        let mut ws = workspace(window, UiState::default(), None);
        let model = ws.model.clone();
        ws.cx
            .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
        ws.settle();
        let l = layout(&mut ws.cx, ws.window);
        let (main, card, head) = (
            l.bounds("main"),
            l.bounds("composer"),
            l.bounds("new-thread-headline"),
        );
        let mut check = l.check();
        check
            .inside("composer", "new-thread-screen")
            .inside("new-thread-headline", "new-thread-screen")
            .inside("composer", "main");
        check.assert();
        assert!(
            head.bottom() <= card.top(),
            "{window:?}: the headline is above the card"
        );
        // Centred together: the group's middle is the main area's middle.
        let middle = (head.top().as_f32() + card.bottom().as_f32()) / 2.;
        let want = (main.top().as_f32() + main.bottom().as_f32()) / 2.;
        assert!(
            (middle - want).abs() < 40.,
            "{window:?}: {middle} vs {want}"
        );
        assert!(
            ((card.center().x - main.center().x).as_f32()).abs() < 1.,
            "{window:?}: centred across"
        );
    }
}

#[core::prelude::v1::test]
fn the_new_thread_screen_keeps_its_own_draft_per_project() {
    let mut ws = workspace((1100., 700.), UiState::default(), None);
    let model = ws.model.clone();
    ws.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
    ws.settle();
    ws.type_into_composer("an idea for structure");
    assert_eq!(
        ws.draft("new:prj_structure").as_deref(),
        Some("an idea for structure")
    );
    ws.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_engine", cx)));
    ws.settle();
    assert_eq!(ws.composer_text(), "");
    ws.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
    ws.settle();
    assert_eq!(ws.composer_text(), "an idea for structure");
    let _ = &ws.backend;
}

/// CP11.8: an automatic project made the user's gets another id; what was typed on its new-thread
/// screen stays there, open or not.
#[core::prelude::v1::test]
fn an_adopted_projects_new_thread_screen_keeps_what_was_typed() {
    const AUTO: &str = r"C:\repos\scratch-repo";
    for open in [true, false] {
        let mut ws = workspace((1100., 700.), UiState::default(), None);
        let model = ws.model.clone();
        let show = |ws: &mut Ws, project: &str| {
            ws.cx
                .update(|cx| model.update(cx, |m, cx| m.new_thread(project, cx)));
            ws.settle();
        };
        show(&mut ws, AUTO);
        ws.type_into_composer("a long prompt");
        if !open {
            ws.open("t1");
        }
        let wsc = ws.ws.clone();
        ws.cx
            .update_window(ws.window, |_, window, cx| {
                let sidebar = wsc.read(cx).sidebar_view().clone();
                sidebar.update(cx, |s, cx| s.open_edit_project(AUTO, window, cx));
                let dialog = sidebar.read(cx).dialog().cloned().expect("the dialog");
                dialog.update(cx, |d, cx| d.save(cx));
            })
            .unwrap();
        ws.settle();
        // The core's list names it by its own id (the fixture's keeps the folder).
        ws.backend.update(|s| {
            for project in s.projects.iter_mut().filter(|p| p.id == AUTO) {
                project.id = "prj_mine".into();
            }
            for thread in s.threads.iter_mut().filter(|t| t.project == AUTO) {
                thread.project = "prj_mine".into();
            }
        });
        ws.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
        ws.settle();
        if !open {
            show(&mut ws, "prj_mine");
        }
        assert_eq!(
            ws.cx.update(|cx| model.read(cx).selected().clone()),
            Selection::Draft("prj_mine".into())
        );
        assert_eq!(ws.composer_text(), "a long prompt", "open: {open}");
        assert_eq!(ws.draft(&format!("new:{AUTO}")), None);
    }
}

#[core::prelude::v1::test]
fn a_draft_with_a_mention_is_kept_as_text_and_comes_back_with_its_chip() {
    let mut ws = workspace((1100., 700.), UiState::default(), None);
    ws.open("t1");
    ws.type_into_composer("see @file:src/main.rs now");
    assert_eq!(ws.draft("t1").as_deref(), Some("see @file:src/main.rs now"));
    ws.open("t2");
    ws.open("t1");
    assert_eq!(ws.composer_text(), "see @file:src/main.rs now");
    let wsc = ws.ws.clone();
    let chips = ws.cx.update(|cx| {
        let view = wsc.read(cx).composer_view().cloned().unwrap();
        view.read(cx).input().read(cx).tokens().len()
    });
    assert_eq!(chips, 1, "the chip is back");
}

#[core::prelude::v1::test]
fn an_app_command_typed_in_the_composer_reaches_the_frame() {
    let mut ws = workspace((1100., 700.), UiState::default(), None);
    ws.open("t1");
    let wsc = ws.ws.clone();
    let composer = ws
        .cx
        .update(|cx| ws.model.read(cx).composer().cloned())
        .unwrap();
    // `/settings` opens the settings screen (CP7.1), as the palette and Ctrl+, do.
    ws.cx.update(|cx| composer.update(cx, |c, cx| c.send("/settings", false, cx)));
    ws.settle();
    assert!(ws.cx.update(|cx| wsc.read(cx).settings().is_some()), "the settings screen is open");
}

// --- CP8.7: files dropped anywhere on the thread ------------------------------------------------

mod dropping {
    use gpui_kit::{ExternalPaths, FileDropEvent, PlatformInput, Pixels, Point, point};

    use super::*;

    impl Ws {
        fn file_drag(&mut self, event: FileDropEvent) {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.dispatch_event(PlatformInput::FileDrop(event), cx);
                })
                .unwrap();
            self.settle();
        }

        /// Files from outside brought over `at`.
        fn hover_files(&mut self, at: Point<Pixels>, paths: &[std::path::PathBuf]) {
            self.file_drag(FileDropEvent::Entered {
                position: at,
                paths: ExternalPaths(paths.iter().cloned().collect()),
            });
            self.file_drag(FileDropEvent::Pending { position: at });
        }

        fn drop_files(&mut self, at: Point<Pixels>, paths: &[std::path::PathBuf]) {
            self.hover_files(at, paths);
            self.file_drag(FileDropEvent::Submit { position: at });
        }

        fn attached(&mut self) -> Vec<String> {
            let model = self.model.clone();
            self.cx.update(|cx| {
                let composer = model.read(cx).composer().expect("a composer").read(cx);
                composer
                    .attachments()
                    .iter()
                    .map(|a| a.name.clone())
                    .collect()
            })
        }

        fn clear_attached(&mut self) {
            let model = self.model.clone();
            self.cx.update(|cx| {
                let composer = model.read(cx).composer().cloned().expect("a composer");
                composer.update(cx, |c, cx| {
                    let ids: Vec<u64> = c.attachments().iter().map(|a| a.id).collect();
                    for id in ids {
                        c.remove_attachment(id, cx);
                    }
                });
            });
            self.settle();
        }

        fn bounds(&mut self, name: &str) -> gpui_kit::Bounds<Pixels> {
            draw(&mut self.cx, self.window);
            layout(&mut self.cx, self.window).bounds(name)
        }

        fn shows(&mut self, name: &str) -> bool {
            draw(&mut self.cx, self.window);
            layout(&mut self.cx, self.window).get(name).is_ok()
        }
    }

    fn files(dir: &athena_testdir::TestDir) -> Vec<std::path::PathBuf> {
        let a = dir.path().join("a.pdf");
        std::fs::write(&a, b"%PDF-1.4").unwrap();
        let b = dir.path().join("b.txt");
        std::fs::write(&b, "b").unwrap();
        vec![a, b]
    }

    #[core::prelude::v1::test]
    fn files_are_dropped_anywhere_on_the_thread_and_a_layer_says_so_while_they_are_over_it() {
        let dir = tempdir().unwrap();
        let paths = files(&dir);
        let mut ws = workspace((1200., 800.), UiState::default(), None);
        ws.open("t1");
        assert!(!ws.shows("drop-layer"));
        let main = ws.bounds("main");
        // The top of the timeline, its left edge (the navigator's), the card, the corner the
        // details card sits in.
        let places = [
            point(main.center().x, main.top() + px(60.)),
            point(main.left() + px(8.), main.center().y),
            ws.bounds("composer").center(),
            point(main.right() - px(40.), main.top() + px(40.)),
        ];
        for at in places {
            ws.hover_files(at, &paths);
            let (layer, card) = (ws.bounds("drop-layer"), ws.bounds("drop-card"));
            assert_eq!(layer, main, "the whole main area");
            assert!(card.left() >= layer.left() && card.right() <= layer.right());
            ws.file_drag(FileDropEvent::Submit { position: at });
            assert_eq!(ws.attached(), ["a.pdf", "b.txt"], "dropped at {at:?}");
            assert!(!ws.shows("drop-layer"), "gone after the drop");
            ws.clear_attached();
        }
        // Taken back out of the window: the layer goes and nothing is attached.
        ws.hover_files(main.center(), &paths);
        assert!(ws.shows("drop-layer"));
        ws.file_drag(FileDropEvent::Exited);
        assert!(!ws.shows("drop-layer"));
        assert!(ws.attached().is_empty());
    }

    /// CP11.17: an open edit takes them, wherever they are dropped, and the layer says so. Not
    /// once it is being sent.
    #[core::prelude::v1::test]
    fn files_dropped_while_a_sent_message_is_edited_go_to_it() {
        let dir = tempdir().unwrap();
        let paths = files(&dir);
        let mut ws = workspace((1200., 800.), UiState::default(), None);
        ws.open("t1");
        ws.edit_first_message();
        let main = ws.bounds("main");
        for at in [main.center(), ws.bounds("composer").center()] {
            ws.hover_files(at, &paths);
            assert!(ws.shows("drop-layer"));
            let editor = ws.editor().unwrap();
            let goes = ws
                .cx
                .update(|cx| crate::thread::composer::drop::goes_with(&editor, cx));
            assert_eq!(goes, crate::thread::composer::drop::GoesWith::Edited);
            ws.file_drag(FileDropEvent::Submit { position: at });
            assert!(ws.attached().is_empty(), "the message box has none");
            let editor = ws.editor().unwrap();
            let names = ws.cx.update(|cx| {
                let model = editor.read(cx).model().clone();
                let names: Vec<String> = model
                    .read(cx)
                    .attachments()
                    .iter()
                    .map(|a| a.name.clone())
                    .collect();
                model.update(cx, |m, cx| {
                    for id in m.attachments().iter().map(|a| a.id).collect::<Vec<_>>() {
                        m.remove_attachment(id, cx);
                    }
                });
                names
            });
            assert!(
                names.ends_with(&["a.pdf".into(), "b.txt".into()]),
                "{names:?}"
            );
        }
        let editor = ws.editor().unwrap();
        ws.cx
            .update_window(ws.window, |_, window, cx| {
                editor.update(cx, |e, cx| e.submit(false, window, cx))
            })
            .unwrap();
        ws.settle();
        let at = ws.bounds("main").center();
        ws.drop_files(at, &paths);
        assert_eq!(ws.attached(), ["a.pdf", "b.txt"]);
    }

    #[core::prelude::v1::test]
    fn a_folder_among_the_dropped_files_is_left_out_and_the_rest_is_attached() {
        let dir = tempdir().unwrap();
        let mut paths = files(&dir);
        let folder = dir.path().join("sub");
        std::fs::create_dir(&folder).unwrap();
        paths.insert(1, folder);
        let mut ws = workspace((1100., 700.), UiState::default(), None);
        ws.open("t1");
        let at = ws.bounds("main").center();
        ws.drop_files(at, &paths);
        assert_eq!(ws.attached(), ["a.pdf", "b.txt"]);
    }

    #[core::prelude::v1::test]
    fn files_are_dropped_while_a_turn_runs_while_an_approval_waits_and_on_the_new_thread_screen() {
        let dir = tempdir().unwrap();
        let paths = files(&dir);
        let mut ws = workspace((1100., 700.), UiState::default(), None);
        ws.backend.update_controls("t2", |c| c.running = true);
        ws.open("t2");
        ws.backend.ask(CoreEvent::ApprovalRequested {
            session_id: "t2".into(),
            prompt_id: "p1".into(),
            command: "rm -rf build".into(),
            description: "recursive delete".into(),
            choices: vec!["once", "deny"],
            asker: None,
        });
        ws.settle();
        let panel = ws.bounds("ask-panel").center();
        ws.drop_files(panel, &paths);
        assert_eq!(ws.attached(), ["a.pdf", "b.txt"]);
        // The approval is still there to answer, the files wait for the next message.
        assert!(ws.shows("ask-panel"));
        let model = ws.model.clone();
        ws.cx
            .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
        ws.settle();
        let at = ws.bounds("main").center() - point(px(0.), px(200.));
        ws.drop_files(at, &paths);
        assert_eq!(ws.attached(), ["a.pdf", "b.txt"]);
    }
}

// --- CP5.3: approvals and questions in the app -------------------------------------------------

mod asking {
    use std::cell::RefCell;
    use std::rc::Rc;

    use athena_core::QuestionKind;
    use gpui_kit::test::TestEventExt as _;

    use super::*;
    use crate::model::ModelEvent;
    use crate::sidebar::data::{RowStatus, status_of};
    use crate::thread::composer::ask::{Answer, Choice};

    fn approval(id: &str, session: &str, command: &str) -> CoreEvent {
        CoreEvent::ApprovalRequested {
            session_id: session.into(),
            prompt_id: id.into(),
            command: command.into(),
            description: "recursive delete".into(),
            choices: vec!["once", "session", "always", "deny"],
            asker: None,
        }
    }

    fn question(id: &str, session: &str) -> CoreEvent {
        CoreEvent::ClarifyRequested {
            session_id: session.into(),
            prompt_id: id.into(),
            question: "Which one?".into(),
            choices: vec!["a".into(), "b".into()],
            multi_select: false,
            asker: None,
        }
    }

    fn settled(id: &str, session: &str, kind: QuestionKind) -> CoreEvent {
        CoreEvent::Settled {
            session_id: session.into(),
            prompt_id: id.into(),
            kind,
        }
    }

    fn record(app: &mut App) -> Rc<RefCell<Vec<ModelEvent>>> {
        let events = Rc::new(RefCell::new(Vec::new()));
        let (sink, model) = (events.clone(), app.model.clone());
        app.cx.update(|cx| {
            cx.subscribe(&model, move |_, event: &ModelEvent, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
        });
        events
    }

    fn waiting(app: &mut App, id: &str) -> (bool, bool) {
        let model = app.model.clone();
        app.cx.update(|cx| {
            let t = model.read(cx).snapshot().thread(id).unwrap().clone();
            (t.waiting, t.asking)
        })
    }

    fn open(app: &mut App, id: &str) {
        let model = app.model.clone();
        app.cx.update(|cx| model.update(cx, |m, cx| m.open(id, cx)));
        app.settle();
    }

    fn pending(app: &mut App) -> Vec<String> {
        let composer = app.composer();
        app.cx.update(|cx| {
            composer
                .read(cx)
                .asks()
                .iter()
                .map(|r| r.prompt_id.clone())
                .collect()
        })
    }

    #[core::prelude::v1::test]
    fn a_request_for_a_thread_that_is_not_open_is_kept_and_shown_when_it_is_opened() {
        let mut app = app();
        open(&mut app, "t1");
        app.backend.ask(approval("p1", "t2", "rm -rf build"));
        app.settle();
        // Nothing on screen for t1; t2 is marked in the list.
        assert!(pending(&mut app).is_empty());
        assert_eq!(waiting(&mut app, "t2"), (true, false), "an approval");
        assert_eq!(waiting(&mut app, "t1"), (false, false));
        // Opening t2 shows it in the composer.
        open(&mut app, "t2");
        assert_eq!(pending(&mut app), ["p1"]);
        // Going away and coming back still has it: the app model keeps what the core has.
        open(&mut app, "t1");
        open(&mut app, "t2");
        assert_eq!(pending(&mut app), ["p1"]);
    }

    /// CP11.22: a subagent's request marks its thread as the thread's own does, and its line in the
    /// timeline leads, by the right panel, to it in the drawer.
    #[core::prelude::v1::test]
    fn a_waiting_subagent_marks_its_thread_and_its_line_leads_to_its_request() {
        let mut ws = workspace((1100., 800.), UiState::default(), None);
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
            let mut event = approval(&format!("p{index}"), "t2", "rm -rf build");
            if let CoreEvent::ApprovalRequested { asker, .. } = &mut event {
                *asker = Some(athena_core::Asker {
                    id: format!("sa-{index}"),
                    call: Some("d".into()),
                    index,
                    of: 2,
                    title: "g".into(),
                    background: false,
                });
            }
            ws.backend.ask(event);
        }
        ws.settle();
        let model = ws.model.clone();
        let thread = |ws: &mut Ws| {
            let model = model.clone();
            ws.cx.update(|cx| {
                let model = model.read(cx);
                let row = model.snapshot().thread("t2").unwrap().clone();
                (row.waiting, row.asking)
            })
        };
        assert_eq!(thread(&mut ws), (true, false));
        // The second one's line, by its key.
        let line = {
            let model = model.clone();
            ws.cx.update(|cx| {
                let thread = model.read(cx).thread().cloned().expect("open");
                let rows = thread.read(cx).rows();
                let entry = rows.iter().find_map(|row| match &row.kind {
                    RowKind::Work(group) => group.entries.iter().find(|e| e.call_id == "d"),
                    _ => None,
                });
                format!("subtask:{}", (entry.expect("the call").key << 16) | 1)
            })
        };
        assert!(layout(&mut ws.cx, ws.window).get("right-panel").is_err(), "it opens by a click");
        for name in [line.as_str(), "subagent-asks"] {
            let at = layout(&mut ws.cx, ws.window).bounds(name).center();
            ws.cx
                .update_window(ws.window, |_, window, cx| {
                    window.pointer_move(at, None, cx);
                    window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
                    window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
                })
                .unwrap();
            ws.settle();
        }
        let first = {
            let model = model.clone();
            ws.cx.update(|cx| {
                let composer = model.read(cx).composer().cloned().unwrap();
                let first = composer.read(cx).current_ask().map(|r| r.prompt_id.clone());
                first
            })
        };
        assert_eq!(first.as_deref(), Some("p1"));
        // The thread opened again shows them in the order they came: the core is told each time
        // which one the user has in front of them.
        ws.open("t1");
        ws.open("t2");
        let brought: Vec<_> = ws
            .backend
            .composer_ops()
            .into_iter()
            .filter(|op| matches!(op, ComposerOp::BringAsk(_)))
            .collect();
        assert_eq!(
            brought,
            ["p1", "p0"].map(|id| ComposerOp::BringAsk(id.into()))
        );
        for id in ["p1", "p0"] {
            assert_eq!(thread(&mut ws).0, true, "{id} still waits");
            ws.backend.emit(settled(id, "t2", QuestionKind::Approval));
            ws.settle();
        }
        assert_eq!(thread(&mut ws), (false, false));
    }

    #[core::prelude::v1::test]
    fn settled_clears_the_mark_and_the_panel_two_requests_keep_the_mark_until_both_are_gone() {
        let mut app = app();
        open(&mut app, "t2");
        app.backend.ask(approval("p1", "t2", "first"));
        app.backend.ask(question("q2", "t2"));
        app.settle();
        assert_eq!(pending(&mut app), ["p1", "q2"], "in the order they came");
        assert_eq!(waiting(&mut app, "t2"), (true, false), "an approval waits among them");
        // The first is settled: one still waits, and it is a question.
        app.backend.emit(settled("p1", "t2", QuestionKind::Approval));
        app.settle();
        assert_eq!(pending(&mut app), ["q2"]);
        assert_eq!(waiting(&mut app, "t2"), (true, true), "only a question waits: Input");
        app.backend.emit(settled("q2", "t2", QuestionKind::Clarify));
        app.settle();
        assert!(pending(&mut app).is_empty());
        assert_eq!(waiting(&mut app, "t2"), (false, false));
    }

    #[core::prelude::v1::test]
    fn the_sidebar_status_is_approval_or_input_and_a_finished_turn_clears_it() {
        let mut app = app();
        let marks_of = |app: &mut App, id: &str| {
            let model = app.model.clone();
            app.cx.update(|cx| {
                let m = model.read(cx);
                let t = m.snapshot().thread(id).unwrap().clone();
                status_of(&t, &m.marks())
            })
        };
        app.backend.ask(question("q1", "t2"));
        app.settle();
        assert_eq!(marks_of(&mut app, "t2"), Some(RowStatus::Input));
        app.backend.ask(approval("p1", "t2", "x"));
        app.settle();
        assert_eq!(
            marks_of(&mut app, "t2"),
            Some(RowStatus::Approval),
            "an approval is the more urgent"
        );
        // The turn ended (stopped): nothing waits any more, whatever Settled said.
        app.backend.emit(CoreEvent::Idle {
            session_id: "t2".into(),
        });
        app.settle();
        assert_eq!(waiting(&mut app, "t2"), (false, false));
        assert_eq!(marks_of(&mut app, "t2"), None);
    }

    /// Subagents that wait for their models (CP11.23) are a question of the thread's: marked while
    /// it is not open, and in its panel when it is.
    #[core::prelude::v1::test]
    fn subagents_about_to_start_mark_their_thread_and_are_asked_when_it_opens() {
        let mut app = app();
        let events = record(&mut app);
        app.backend.ask(CoreEvent::ModelsRequested {
            session_id: "t2".into(),
            prompt_id: "m1".into(),
            tasks: vec![athena_core::ModelTask {
                title: String::new(),
                goal: "look".into(),
                agent: None,
                pick: athena_core::ModelPick {
                    provider: "fixture".into(),
                    model: "fixture-model".into(),
                    effort: None,
                },
            }],
        });
        app.settle();
        assert_eq!(waiting(&mut app, "t2"), (true, true), "Input");
        assert!(
            events
                .borrow()
                .iter()
                .any(|event| matches!(event, ModelEvent::Waiting { session } if session == "t2"))
        );
        open(&mut app, "t2");
        assert_eq!(pending(&mut app), ["m1"]);
        // What was picked so far is there again after a look at another thread.
        let composer = app.composer();
        let mine = [athena_core::ModelPick {
            provider: "local".into(),
            model: "qwen3-coder".into(),
            effort: Some("low".into()),
        }];
        app.cx
            .update(|cx| composer.update(cx, |c, cx| c.keep_picks("m1", &mine, cx)));
        app.settle();
        open(&mut app, "t1");
        open(&mut app, "t2");
        let composer = app.composer();
        let kept = app
            .cx
            .update(|cx| match &composer.read(cx).current_ask().unwrap().ask {
                crate::thread::composer::ask::Ask::Models(tasks) => tasks[0].pick.clone(),
                other => panic!("{other:?}"),
            });
        assert_eq!(kept, mine[0]);
        app.cx
            .update(|cx| composer.update(cx, |c, cx| c.answer("m1", Answer::Models(None), cx)));
        app.settle();
        assert!(pending(&mut app).is_empty());
        assert_eq!(waiting(&mut app, "t2"), (false, false));
    }

    #[core::prelude::v1::test]
    fn the_model_says_when_a_thread_starts_and_stops_waiting() {
        let mut app = app();
        let events = record(&mut app);
        app.backend.ask(approval("p1", "t2", "x"));
        app.backend.ask(approval("p2", "t2", "y"));
        app.settle();
        // Said for each request; the frame announces a thread once.
        let waits = |events: &Rc<RefCell<Vec<ModelEvent>>>| {
            events
                .borrow()
                .iter()
                .filter(|e| matches!(e, ModelEvent::Waiting { session } if session == "t2"))
                .count()
        };
        assert_eq!(waits(&events), 2);
        app.backend.emit(settled("p1", "t2", QuestionKind::Approval));
        app.settle();
        assert!(
            !events
                .borrow()
                .iter()
                .any(|e| matches!(e, ModelEvent::Resumed { .. })),
            "one still waits"
        );
        app.backend.emit(settled("p2", "t2", QuestionKind::Approval));
        app.settle();
        assert!(
            events
                .borrow()
                .iter()
                .any(|e| matches!(e, ModelEvent::Resumed { session } if session == "t2"))
        );
        // A repeated event is not a new wait.
        let before = waits(&events);
        app.backend.emit(approval("p3", "t2", "z"));
        app.backend.emit(approval("p3", "t2", "z"));
        app.settle();
        assert_eq!(waits(&events), before + 1);
    }

    #[core::prelude::v1::test]
    fn answering_from_the_open_composer_reaches_the_backend_and_settles_everywhere() {
        let mut app = app();
        open(&mut app, "t2");
        app.backend.ask(approval("p1", "t2", "rm -rf build"));
        app.settle();
        let composer = app.composer();
        app.cx.update(|cx| {
            composer.update(cx, |c, cx| {
                c.answer("p1", Answer::Approval(Choice::Session), cx)
            })
        });
        app.settle();
        assert!(app.backend.composer_ops().iter().any(|op| matches!(
            op,
            ComposerOp::Answer { prompt_id, answer: Answer::Approval(Choice::Session) } if prompt_id == "p1"
        )));
        // The fixture settled it like the core does: the mark and the panel are gone.
        assert!(pending(&mut app).is_empty());
        assert_eq!(waiting(&mut app, "t2"), (false, false));
    }
}
