//! The sidebar, headless: layout of its rows over fixture data (heights, alignment of the status
//! icons, folder headers against their rows, nothing overflowing), and behaviour through real key
//! presses and clicks (keyboard navigation, rename, delete with its question, archive, pin,
//! move to a project, the filter, closed folders) checking which operation reaches the backend;
//! then [`CoreBackend`] on a real core over a temporary data folder, the model's reaction to core
//! events, and the app lock.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, Window,
    test::{TestEventExt as _, TestWindowExt as _},
};
use athena_core::CoreEvent;

use super::data::{NO_PROJECT, Op, ProjectKind, RowKey, Snapshot};
use super::*;
use crate::model::{
    AppModel, FixtureBackend, ModelEvent, Selection,
    fixture::{self, NOW_MS},
};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::design::tokens::control;
use crate::theme::ThemeChoice;

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: Arc<FixtureBackend>,
    model: Entity<AppModel>,
    sidebar: Entity<Sidebar>,
}

fn rig_with(snapshot: Snapshot, size: (f32, f32), theme: ThemeChoice) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(theme, cx);
        keys::bind(cx);
    });
    let backend = FixtureBackend::new(snapshot.clone());
    let model = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS))
        })
    };
    let sidebar = {
        let model = model.clone();
        cx.update(|cx| cx.new(|cx| Sidebar::new(model, Default::default(), cx)))
    };
    let root = sidebar.clone();
    let window = open_window(
        &mut cx,
        gpui_kit::size(gpui_kit::px(size.0), gpui_kit::px(size.1)),
        move |_, _| root,
    );
    let window: AnyWindowHandle = window.into();
    let mut rig = Rig {
        cx,
        window,
        backend,
        model,
        sidebar,
    };
    rig.settle();
    rig
}

fn rig() -> Rig {
    rig_with(fixture::snapshot(), (256., 720.), ThemeChoice::T3Dark)
}

impl Rig {
    /// Lets background work finish and draws.
    fn settle(&mut self) {
        self.cx.run_until_parked();
        draw(&mut self.cx, self.window);
    }

    fn layout(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Sidebar, &mut Window, &mut gpui_kit::Context<Sidebar>) -> R,
    ) -> R {
        let sidebar = self.sidebar.clone();
        let r = self
            .cx
            .update_window(self.window, |_, window, cx| {
                sidebar.update(cx, |s, cx| f(s, window, cx))
            })
            .expect("update the sidebar");
        self.settle();
        r
    }

    /// Presses and lets go of the keys (Kit's `press` sends the key-up too, as a person does).
    fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    /// The key-up of `key`.
    fn release(&mut self, key: &str) {
        // `parse` wants a `'static` text.
        let keystroke = gpui_kit::Keystroke::parse(String::leak(key.to_string())).unwrap();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_event(
                    gpui_kit::PlatformInput::KeyUp(gpui_kit::KeyUpEvent { keystroke }),
                    cx,
                );
            })
            .unwrap();
        self.settle();
    }

    /// A key held down: its key-down, then `repeats` auto-repeats (`is_held`), and no key-up.
    fn hold(&mut self, key: &str, repeats: usize) {
        for held in std::iter::once(false).chain(std::iter::repeat_n(true, repeats)) {
            let keystroke = gpui_kit::Keystroke::parse(String::leak(key.to_string())).unwrap();
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.dispatch_event(
                        gpui_kit::PlatformInput::KeyDown(gpui_kit::KeyDownEvent {
                            keystroke,
                            is_held: held,
                            prefer_character_input: false,
                        }),
                        cx,
                    );
                })
                .unwrap();
            self.settle();
        }
    }

    fn type_text(&mut self, text: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.input(text, cx))
            .unwrap();
        self.settle();
    }

    fn focus(&mut self) {
        self.with(|s, window, cx| s.focus(window, cx));
    }

    fn ops(&self) -> Vec<Op> {
        self.backend.ops()
    }

    fn selected(&mut self) -> Selection {
        let model = self.model.clone();
        self.cx.update(|cx| model.read(cx).selected().clone())
    }

    fn cursor(&mut self) -> Option<RowKey> {
        self.with(|s, _, _| s.cursor().cloned())
    }

    fn snapshot(&mut self) -> Snapshot {
        let model = self.model.clone();
        self.cx.update(|cx| model.read(cx).snapshot().clone())
    }

    fn click(&mut self, name: &str) {
        let center = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(center, None, cx);
                window.pointer_down(center, gpui_kit::MouseButton::Left, cx);
                window.pointer_up(center, gpui_kit::MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }
}

// --- layout ---------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn rows_have_t3codes_heights_and_line_up_with_their_folder() {
    let mut rig = rig();
    let layout = rig.layout();
    let threads = [
        "thread-t1",
        "thread-t2",
        "thread-t3",
        "thread-t4",
        "thread-t5",
    ];
    let mut check = layout.check();
    check.same_height(&threads);
    check.same_height(&[
        "folder-prj_structure",
        "folder-prj_engine",
        "folder-prj_athena",
    ]);
    check.assert();
    assert_eq!(
        layout.bounds("thread-t1").size.height.as_f32(),
        super::ROW_HEIGHT
    );
    assert_eq!(
        layout.bounds("folder-prj_engine").size.height.as_f32(),
        super::FOLDER_HEIGHT
    );
    // The title starts 36 px into its row (under the folder's name), the folder's name 10 + 16 + 10.
    let row = layout.bounds("thread-t1");
    let title = layout.bounds("title-t1");
    assert_eq!(
        title.origin.x.as_f32() - row.origin.x.as_f32(),
        super::ROW_INSET
    );
    let folder = layout.bounds("folder-prj_structure");
    let name = layout.bounds("name-prj_structure");
    assert_eq!(
        name.origin.x.as_f32() - folder.origin.x.as_f32(),
        super::ROW_PAD + 16. + 10.
    );
    // Rows and headers share their left edge and width.
    let edges = [
        layout.bounds("thread-t1"),
        layout.bounds("thread-t4"),
        layout.bounds("folder-prj_athena"),
    ];
    for b in &edges {
        assert_eq!(b.origin.x, edges[0].origin.x);
        assert_eq!(b.size.width, edges[0].size.width);
    }
    // Inside the sidebar, and nothing clipped.
    let mut check = layout.check();
    check
        .inside("thread-t1", "sidebar")
        .inside("title-t1", "thread-t1")
        .inside("slot-t1", "thread-t1")
        .no_overflow("name-prj_athena")
        .same_row("title-t1", "slot-t1");
    check.assert();
}

#[core::prelude::v1::test]
fn status_icons_and_times_line_up_down_the_list() {
    let mut snapshot = fixture::snapshot();
    snapshot.threads[0].working = true; // t1
    snapshot.threads[1].waiting = true; // t2
    snapshot.threads[3].working = true; // t4
    let mut rig = rig_with(snapshot, (256., 720.), ThemeChoice::T3Dark);
    let layout = rig.layout();
    let icons = ["status-icon-t1", "status-icon-t2", "status-icon-t4"];
    let first = layout.bounds(icons[0]);
    for name in icons {
        assert_eq!(layout.bounds(name).size, first.size, "{name}");
    }
    // A status and a time end at the same right edge (the slot is right-aligned).
    let right = |name: &str| {
        let b = layout.bounds(name);
        (b.origin.x + b.size.width).as_f32()
    };
    let time = right("time-t3");
    for status in ["status-t1", "status-t2", "status-t4"] {
        assert!((right(status) - time).abs() < 0.6, "{status}");
    }
    // The icon sits level with its word, and the status level with the title.
    let mut check = layout.check();
    check
        .same_row("status-icon-t1", "status-word-t1")
        .same_row("status-t1", "title-t1");
    check.assert();
}

#[core::prelude::v1::test]
fn a_long_title_is_cut_before_the_slot_and_never_pushes_it() {
    let mut snapshot = fixture::snapshot();
    snapshot.threads[3].title =
        "An extremely long title that cannot possibly fit in a 256 pixel sidebar row".into();
    snapshot.threads[3].working = true;
    let mut rig = rig_with(snapshot, (256., 720.), ThemeChoice::T3Light);
    let layout = rig.layout();
    let mut check = layout.check();
    check
        .inside("title-t4", "thread-t4")
        .inside("slot-t4", "thread-t4");
    check.assert();
    let title = layout.bounds("title-t4");
    let slot = layout.bounds("slot-t4");
    assert!(title.origin.x + title.size.width <= slot.origin.x + gpui_kit::px(0.6));
}

/// A closed folder whose thread works, in a sidebar `width` wide, the pointer on its header when
/// `hover`: the rig and the folder's id.
fn working_closed_folder(name: &str, width: f32, hover: bool) -> Rig {
    let mut snapshot = fixture::snapshot();
    snapshot.threads[3].working = true; // t4, in athena
    if let Some(project) = snapshot.projects.iter_mut().find(|p| p.id == "prj_athena") {
        project.name = name.into();
    }
    let mut rig = rig_with(snapshot, (width, 720.), ThemeChoice::T3Dark);
    rig.with(|s, _, cx| s.toggle_folder("prj_athena", cx));
    if hover {
        rig.hover("folder-prj_athena");
    }
    rig
}

#[core::prelude::v1::test]
fn a_closed_folders_dot_never_lies_under_its_gear_or_new_thread_button() {
    let long = "a project name far too long to fit in the sidebar beside its buttons";
    for (name, width) in [
        ("athena", 256.),
        (long, 256.),
        (long, 200.),
        ("athena", 200.),
    ] {
        for hover in [false, true] {
            let mut rig = working_closed_folder(name, width, hover);
            let layout = rig.layout();
            let mut check = layout.check();
            check
                .inside("dot-prj_athena", "folder-prj_athena")
                .same_row("dot-prj_athena", "name-prj_athena")
                .apart("dot-prj_athena", "new-thread-slot-prj_athena/edit-project")
                .apart("dot-prj_athena", "new-thread-slot-prj_athena/new-thread")
                .apart("dot-prj_athena", "name-prj_athena")
                .apart("dot-prj_athena", "chevron-prj_athena");
            if check.failures().is_empty() {
                continue;
            }
            panic!(
                "{name:?} at {width} px, hover {hover}: {:?}",
                check.failures()
            );
        }
    }
}

#[core::prelude::v1::test]
fn pinned_threads_are_listed_first_with_their_project_tile() {
    let mut snapshot = fixture::snapshot();
    snapshot.threads[2].pinned = true; // t3 "hi"
    let mut rig = rig_with(snapshot, (256., 720.), ThemeChoice::T3Dark);
    let layout = rig.layout();
    let pinned = layout.bounds("thread-t3");
    let first_folder = layout.bounds("folder-prj_structure");
    assert!(
        pinned.origin.y < first_folder.origin.y,
        "pinned above the folders"
    );
    assert!(layout.get("pinned-label").is_ok());
    assert!(layout.get("pin-t3").is_ok());
    // A pinned row is not indented like a thread in a folder: its tile takes the place.
    let row = layout.bounds("thread-t3");
    let tile = layout.bounds("monogram-t3");
    assert_eq!(
        tile.origin.x.as_f32() - row.origin.x.as_f32(),
        super::ROW_PAD
    );
}

/// CP8.10: a line under the search (the list's fade no longer covers the first project at rest)
/// and a line between the pinned threads and the projects, only when both are there; in both
/// themes.
#[core::prelude::v1::test]
fn lines_part_the_search_the_pinned_threads_and_the_projects() {
    for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
        // No pinned thread: the search line, no pinned line, no fade at rest.
        let mut rig = rig_with(fixture::snapshot(), (256., 720.), theme);
        let l = rig.layout();
        let search = l.bounds("sidebar-search");
        let line = l.bounds("search-divider");
        let first = l.bounds("folder-prj_structure");
        assert_eq!(line.size.height.as_f32(), 1., "{theme:?}: a 1 px line");
        assert!(line.top() >= search.bottom(), "{theme:?}: under the search");
        assert!(
            (first.top() - line.bottom()).as_f32() >= 7.5,
            "{theme:?}: room between the line and the first project"
        );
        assert!(
            l.get("fade-top").is_err(),
            "{theme:?}: no fade over the list at rest"
        );
        assert!(
            l.get("pinned-divider").is_err(),
            "{theme:?}: nothing pinned, no line"
        );
        assert!(
            l.color_of("search-divider").is_some(),
            "{theme:?}: the line is painted"
        );

        // A pinned thread: its line sits between it and the first project.
        let mut snapshot = fixture::snapshot();
        snapshot.threads[2].pinned = true; // t3
        let mut rig = rig_with(snapshot, (256., 720.), theme);
        let l = rig.layout();
        let pinned = l.bounds("thread-t3");
        let line = l.bounds("pinned-divider");
        let first = l.bounds("folder-prj_structure");
        assert!(
            pinned.bottom() <= line.top(),
            "{theme:?}: under the pinned threads"
        );
        assert!(
            line.bottom() <= first.top(),
            "{theme:?}: above the projects"
        );
        assert_eq!(line.size.height.as_f32(), 1.);
        assert!(l.color_of("pinned-divider").is_some());

        // Pinned threads and no project left: no line under them.
        let mut snapshot = fixture::snapshot();
        for t in &mut snapshot.threads {
            t.pinned = true;
        }
        snapshot.projects.clear();
        let mut rig = rig_with(snapshot, (256., 720.), theme);
        let l = rig.layout();
        let folders = l.dump().entries.iter().any(|e| {
            e.name()
                .rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("folder-"))
        });
        assert!(l.get("thread-t3").is_ok());
        assert_eq!(
            l.get("pinned-divider").is_ok(),
            folders,
            "{theme:?}: a line only when folders follow"
        );
    }
}

#[core::prelude::v1::test]
fn the_empty_project_says_so_and_no_project_is_last() {
    let mut rig = rig();
    let layout = rig.layout();
    assert!(layout.get("empty-prj_docs").is_ok());
    let none = layout.bounds(&format!("folder-{NO_PROJECT}"));
    for folder in ["prj_structure", "prj_engine", "prj_athena", "prj_docs"] {
        assert!(layout.bounds(&format!("folder-{folder}")).origin.y < none.origin.y);
    }
}

// --- behaviour ------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn arrow_keys_move_the_cursor_and_enter_opens_the_thread() {
    let mut rig = rig();
    rig.focus();
    rig.press("down");
    let first = rig.cursor().expect("a cursor");
    assert!(matches!(first, RowKey::Folder(_)));
    rig.press("down");
    let second = rig.cursor().unwrap();
    assert!(matches!(second, RowKey::Thread(_)));
    rig.press("enter");
    let RowKey::Thread(id) = second else {
        unreachable!()
    };
    assert_eq!(rig.selected(), Selection::Thread(id));
    rig.press("up");
    assert_eq!(rig.cursor(), Some(first));
    rig.press("end");
    assert!(
        matches!(rig.cursor(), Some(RowKey::Thread(_))),
        "the last row is a thread"
    );
    rig.press("home");
    assert!(matches!(rig.cursor(), Some(RowKey::Folder(_))));
}

#[core::prelude::v1::test]
fn left_and_right_close_and_open_a_folder_and_the_choice_is_reported() {
    let mut rig = rig();
    let events = Rc::new(RefCell::new(Vec::new()));
    {
        let events = events.clone();
        let sidebar = rig.sidebar.clone();
        rig.cx.update(|cx| {
            cx.subscribe(&sidebar, move |_, event: &SidebarEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
        });
    }
    rig.focus();
    rig.press("down"); // the first folder: athena (its newest thread is the newest)
    let RowKey::Folder(project) = rig.cursor().unwrap() else {
        panic!("a folder")
    };
    rig.press("left");
    assert!(rig.with(|s, _, _| s.prefs().collapsed.contains(&project)));
    assert!(matches!(
        events.borrow().last(),
        Some(SidebarEvent::PrefsChanged(p)) if p.collapsed.contains(&project)
    ));
    let layout = rig.layout();
    assert!(
        layout.get(&format!("count-{project}")).is_ok(),
        "a closed folder counts"
    );
    assert!(layout.get("thread-t4").is_err() || project != "prj_athena");
    rig.press("right");
    assert!(!rig.with(|s, _, _| s.prefs().collapsed.contains(&project)));
    assert!(rig.layout().get(&format!("count-{project}")).is_err());
}

#[core::prelude::v1::test]
fn f2_renames_in_place_and_enter_sends_the_new_title() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, _, cx| s.set_cursor(Some(RowKey::Thread("t2".into())), cx));
    rig.press("f2");
    assert_eq!(
        rig.with(|s, _, _| s.renaming().cloned()),
        Some(RenameTarget::Thread("t2".into()))
    );
    assert!(rig.layout().get("rename-t2").is_ok());
    rig.press("ctrl-a");
    rig.type_text("Shiny new name");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        vec![Op::Rename {
            id: "t2".into(),
            title: "Shiny new name".into()
        }]
    );
    assert_eq!(rig.snapshot().thread("t2").unwrap().title, "Shiny new name");
    assert!(rig.with(|s, _, _| s.renaming().is_none()));
}

#[core::prelude::v1::test]
fn escape_cancels_a_rename_and_an_unchanged_or_empty_name_sends_nothing() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, window, cx| s.start_rename_thread("t2", window, cx));
    rig.press("ctrl-a");
    rig.type_text("Dropped");
    rig.press("escape");
    assert!(rig.ops().is_empty());
    assert_eq!(rig.snapshot().thread("t2").unwrap().title, "ayo");
    rig.with(|s, window, cx| s.start_rename_thread("t2", window, cx));
    rig.press("enter"); // the same name
    assert!(rig.ops().is_empty());
    rig.with(|s, window, cx| s.start_rename_thread("t2", window, cx));
    rig.press("ctrl-a");
    rig.press("backspace");
    rig.press("enter"); // empty
    assert!(rig.ops().is_empty());
}

#[core::prelude::v1::test]
fn delete_asks_first_and_only_the_answer_deletes() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, _, cx| s.open_thread("t5", cx));
    rig.press("delete");
    assert!(rig.ops().is_empty(), "nothing is deleted by the key alone");
    let confirm = rig
        .with(|s, _, _| s.confirming().cloned())
        .expect("a question");
    assert!(confirm.title.contains("Port the command palette"));
    assert!(rig.layout().get("confirm").is_ok());
    rig.press("escape");
    assert!(rig.ops().is_empty() && rig.with(|s, _, _| s.confirming().is_none()));
    rig.press("delete");
    rig.click("confirm-accept");
    assert_eq!(rig.ops(), vec![Op::Delete { id: "t5".into() }]);
    assert!(rig.snapshot().thread("t5").is_none());
    assert_eq!(rig.selected(), Selection::None, "the open thread is gone");
}

/// A question asked from the keyboard is not answered by the key still held down (Enter on a
/// menu item or on the dialog's "Remove project…" repeating): Enter counts after a key-up.
#[core::prelude::v1::test]
fn a_held_key_never_answers_the_question_it_opened() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, _, cx| s.open_thread("t5", cx));
    rig.hold("delete", 0);
    assert!(rig.with(|s, _, _| s.confirming().is_some()));
    rig.hold("enter", 5);
    assert!(
        rig.ops().is_empty(),
        "Enter before any key-up deleted: {:?}",
        rig.ops()
    );
    assert!(rig.with(|s, _, _| s.confirming().is_some()));
    rig.release("enter");
    rig.press("enter");
    assert_eq!(rig.ops(), vec![Op::Delete { id: "t5".into() }]);
}

/// A folderless thread's delete question says its own folder goes too (`Runtime::delete_session`).
#[core::prelude::v1::test]
fn deleting_a_scratch_thread_says_its_folder_goes_too() {
    let mut rig = rig_with(fixture::containers(), (256., 900.), ThemeChoice::T3Dark);
    rig.with(|s, _, cx| s.request_delete("t8", cx));
    let scratch = rig.with(|s, _, _| s.confirming().cloned()).unwrap();
    assert!(scratch.detail.contains("own folder"), "{}", scratch.detail);
    rig.press("escape");
    rig.with(|s, _, cx| s.request_delete("t1", cx));
    let plain = rig.with(|s, _, _| s.confirming().cloned()).unwrap();
    assert!(!plain.detail.contains("folder"), "{}", plain.detail);
}

#[core::prelude::v1::test]
fn archive_pin_and_move_reach_the_backend_as_the_right_operations() {
    let mut rig = rig();
    rig.with(|s, _, cx| s.archive("t1", cx));
    rig.with(|s, _, cx| s.toggle_pin("t2", cx));
    rig.with(|s, _, cx| s.toggle_pin("t2", cx));
    rig.with(|s, _, cx| s.move_to_project("t3", "prj_engine", cx));
    // Not moves: the same project, a group without a folder.
    rig.with(|s, _, cx| s.move_to_project("t4", "prj_athena", cx));
    rig.with(|s, _, cx| s.move_to_project("t4", NO_PROJECT, cx));
    assert_eq!(
        rig.ops(),
        vec![
            Op::Archive { id: "t1".into() },
            Op::Pin {
                id: "t2".into(),
                pinned: true
            },
            Op::Pin {
                id: "t2".into(),
                pinned: false
            },
            Op::Move {
                id: "t3".into(),
                project: "prj_engine".into()
            },
        ]
    );
    let snapshot = rig.snapshot();
    assert!(snapshot.thread("t1").is_none());
    assert_eq!(snapshot.thread("t3").unwrap().project, "prj_engine");
}

#[core::prelude::v1::test]
fn dragging_a_thread_onto_a_project_header_moves_it() {
    let mut rig = rig();
    let layout = rig.layout();
    let from = layout.bounds("thread-t3").center();
    let to = layout.bounds("folder-prj_engine").center();
    rig.cx
        .update_window(rig.window, |_, window, cx| window.drag(from, to, cx))
        .unwrap();
    rig.settle();
    assert_eq!(
        rig.ops(),
        vec![Op::Move {
            id: "t3".into(),
            project: "prj_engine".into()
        }]
    );
}

fn record(rig: &mut Rig) -> Rc<RefCell<Vec<ModelEvent>>> {
    let toasts = Rc::new(RefCell::new(Vec::new()));
    let (sink, model) = (toasts.clone(), rig.model.clone());
    rig.cx.update(|cx| {
        cx.subscribe(&model, move |_, event: &ModelEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    toasts
}

#[core::prelude::v1::test]
fn a_failed_edit_shows_a_toast_and_the_list_goes_back() {
    let mut rig = rig();
    let toasts = record(&mut rig);
    rig.backend.fail_with(Some("disk full"));
    rig.with(|s, _, cx| s.archive("t1", cx));
    {
        let toasts = toasts.borrow();
        let ModelEvent::Toast { spec, .. } = &toasts[0] else {
            panic!("a toast");
        };
        assert!(spec.title.contains("archive"));
        assert_eq!(spec.description.as_deref(), Some("disk full"));
    }
    // The backend did not apply it: the re-read puts the thread back.
    assert!(rig.snapshot().thread("t1").is_some());
}

#[core::prelude::v1::test]
fn the_filter_narrows_by_title_and_closes_with_escape() {
    let mut rig = rig();
    rig.focus();
    rig.press("ctrl-f");
    assert!(rig.with(|s, _, _| s.filter_open()));
    assert!(rig.layout().get("filter-box").is_ok());
    rig.type_text("palette");
    assert_eq!(rig.with(|s, _, cx| s.filter_text(cx)), "palette");
    let layout = rig.layout();
    assert!(layout.get("thread-t5").is_ok());
    assert!(layout.get("thread-t1").is_err());
    rig.press("enter"); // the first match opens
    assert_eq!(rig.selected(), Selection::Thread("t5".into()));
    rig.with(|s, window, cx| s.set_filter("zzz", window, cx));
    assert!(rig.layout().get("list-empty").is_ok());
    rig.with(|s, window, cx| s.on_cancel(window, cx));
    assert!(!rig.with(|s, _, _| s.filter_open()));
    assert!(rig.layout().get("thread-t1").is_ok());
}

#[core::prelude::v1::test]
fn a_project_is_added_renamed_and_removed_through_the_model() {
    let mut rig = rig();
    rig.with(|s, _, cx| s.add_project(r"C:\work\new-thing".into(), cx));
    rig.with(|s, window, cx| s.start_rename_project("prj_docs", window, cx));
    rig.press("ctrl-a");
    rig.type_text("manuals");
    rig.press("enter");
    rig.with(|s, _, cx| s.request_remove_project("prj_engine", cx));
    rig.click("confirm-accept");
    assert_eq!(
        rig.ops(),
        vec![
            Op::AddProject {
                folder: r"C:\work\new-thing".into(),
                name: "new-thing".into()
            },
            Op::RenameProject {
                id: "prj_docs".into(),
                name: "manuals".into()
            },
            Op::RemoveProject {
                id: "prj_engine".into()
            },
        ]
    );
    assert!(
        rig.snapshot()
            .projects
            .iter()
            .any(|p| p.name == "new-thing")
    );
    // Only the user's own projects can be renamed.
    rig.with(|s, window, cx| s.start_rename_project(NO_PROJECT, window, cx));
    assert!(rig.with(|s, _, _| s.renaming().is_none()));
}

#[core::prelude::v1::test]
fn show_more_lists_the_rest_of_a_big_folder() {
    let mut rig = rig_with(fixture::many(12), (256., 900.), ThemeChoice::T3Dark);
    let layout = rig.layout();
    assert!(layout.get("thread-m7").is_ok());
    assert!(layout.get("thread-m8").is_err());
    rig.click("more-prj_big");
    let layout = rig.layout();
    assert!(layout.get("thread-m11").is_ok());
    assert!(layout.get("more-prj_big").is_err());
}

// --- the model and the core's events --------------------------------------------------------

#[core::prelude::v1::test]
fn core_events_set_the_marks_and_a_few_become_toasts() {
    let mut rig = rig();
    let toasts = record(&mut rig);
    rig.backend.emit(CoreEvent::TurnStarted {
        session_id: "t2".into(),
        admission_id: "a".into(),
    });
    rig.backend.emit(CoreEvent::ApprovalRequested {
        session_id: "t3".into(),
        prompt_id: "p".into(),
        command: "rm".into(),
        description: String::new(),
        choices: vec![],
        asker: None,
    });
    rig.settle();
    let layout = rig.layout();
    assert!(layout.get("status-word-t2").is_ok(), "working");
    assert!(layout.get("status-word-t3").is_ok(), "approval");
    rig.backend.emit(CoreEvent::Settled {
        session_id: "t3".into(),
        prompt_id: "p".into(),
        kind: athena_core::QuestionKind::Approval,
    });
    rig.backend.emit(CoreEvent::TitleChanged {
        session_id: "t1".into(),
        title: "A fresh title".into(),
    });
    rig.backend.emit(CoreEvent::QueuedFailed {
        session_id: "t2".into(),
        admission_id: "a".into(),
        error: "Another turn is running.".into(),
    });
    rig.backend.emit(CoreEvent::CuratorFinished {
        ok: true,
        lines: vec!["Merged 2 skills".into()],
    });
    rig.backend.emit(CoreEvent::CuratorFinished {
        ok: false,
        lines: vec!["no model".into()],
    });
    rig.backend.emit(CoreEvent::ReviewFinished {
        session_id: "t1".into(),
        actions: vec!["saved a note".into()],
        requested: false,
    });
    rig.settle();
    assert!(rig.layout().get("status-word-t3").is_err(), "settled");
    assert_eq!(rig.snapshot().thread("t1").unwrap().title, "A fresh title");
    let toasts = toasts.borrow();
    let titles: Vec<String> = toasts
        .iter()
        .filter_map(|event| match event {
            ModelEvent::Toast { spec, .. } => Some(spec.title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        [
            "A queued prompt could not start",
            "The skills curator finished",
            "The skills curator failed",
            "Review finished"
        ]
    );
    let Some(ModelEvent::Toast { open, .. }) = toasts
        .iter()
        .find(|e| matches!(e, ModelEvent::Toast { .. }))
    else {
        panic!("a toast");
    };
    assert_eq!(
        *open,
        Some(crate::model::ToastLink::Thread("t2".into())),
        "its action opens the thread"
    );
}

#[core::prelude::v1::test]
fn opening_a_thread_and_a_new_thread_choose_what_the_main_area_shows() {
    let mut rig = rig();
    rig.with(|s, _, cx| s.new_thread("prj_engine", cx));
    assert_eq!(rig.selected(), Selection::Draft("prj_engine".into()));
    rig.with(|s, _, cx| s.new_thread_here(cx));
    assert_eq!(
        rig.selected(),
        Selection::Draft("prj_engine".into()),
        "in the same project"
    );
    rig.with(|s, _, cx| s.open_thread("nope", cx));
    assert_eq!(
        rig.selected(),
        Selection::Draft("prj_engine".into()),
        "an unknown id is ignored"
    );
}

// --- the app lock ---------------------------------------------------------------------------

#[cfg(windows)]
#[core::prelude::v1::test]
fn a_second_app_on_the_data_folder_is_told_athena_is_open() {
    let dir = athena_testdir::tempdir().unwrap();
    let first = athena_core::AppLock::acquire(dir.path()).unwrap();
    assert!(first.is_held());
    let refused = athena_core::AppLock::acquire(dir.path())
        .err()
        .expect("refused");
    assert!(refused.to_string().contains("Athena is already open"));
    drop(first);
    assert!(athena_core::AppLock::acquire(dir.path()).unwrap().is_held());
}

// --- review (CP3.1): ordering, focus, side data ---------------------------------------------

/// A backend whose first edit is slow: edits run in parallel would reach it out of order.
struct SlowFirst {
    inner: Arc<FixtureBackend>,
    seen: std::sync::atomic::AtomicUsize,
}

impl crate::model::Backend for SlowFirst {
    fn snapshot(&self) -> Result<Snapshot, String> {
        self.inner.snapshot()
    }

    fn run(&self, op: &Op) -> Result<(), String> {
        if self.seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        self.inner.run(op)
    }
}

#[core::prelude::v1::test]
fn edits_reach_the_backend_one_at_a_time_in_the_users_order() {
    let mut cx = headless_app();
    let snapshot = fixture::snapshot();
    let inner = FixtureBackend::new(snapshot.clone());
    let backend = Arc::new(SlowFirst {
        inner: inner.clone(),
        seen: Default::default(),
    });
    let model = cx.update(|cx| cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx)));
    for title in ["Second name", "Third name"] {
        let model = model.clone();
        cx.update(|cx| {
            model.update(cx, |m, cx| {
                m.apply(
                    Op::Rename {
                        id: "t1".into(),
                        title: title.into(),
                    },
                    cx,
                )
            })
        });
    }
    assert_eq!(cx.update(|cx| model.read(cx).pending_edits()), 2);
    for _ in 0..50 {
        cx.run_until_parked();
        if cx.update(|cx| model.read(cx).pending_edits()) == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let titles: Vec<String> = inner
        .ops()
        .into_iter()
        .map(|op| match op {
            Op::Rename { title, .. } => title,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(titles, ["Second name", "Third name"]);
    assert_eq!(
        crate::model::Backend::snapshot(&*inner)
            .unwrap()
            .thread("t1")
            .unwrap()
            .title,
        "Third name"
    );
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| model
            .read(cx)
            .snapshot()
            .thread("t1")
            .unwrap()
            .title
            .clone()),
        "Third name",
        "the re-read after the last edit shows the last name"
    );
}

#[core::prelude::v1::test]
fn archiving_the_row_under_the_cursor_moves_the_cursor_to_its_neighbour() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, _, cx| s.set_cursor(Some(RowKey::Thread("t1".into())), cx));
    let keys = rig.with(|s, _, cx| s.tree(cx).keys());
    let at = keys
        .iter()
        .position(|k| *k == RowKey::Thread("t1".into()))
        .unwrap();
    let next = keys[at + 1].clone();
    rig.with(|s, _, cx| s.archive("t1", cx));
    assert_eq!(rig.cursor(), Some(next));
}

#[core::prelude::v1::test]
fn removing_a_project_forgets_its_colour_and_closed_folder() {
    let mut rig = rig();
    rig.with(|s, _, cx| s.set_project_color("prj_engine", Some("red"), cx));
    rig.with(|s, _, cx| s.set_folder_closed("prj_engine", true, cx));
    rig.with(|s, _, cx| s.set_project_color("prj_docs", Some("lime"), cx));
    rig.with(|s, _, cx| s.request_remove_project("prj_engine", cx));
    rig.click("confirm-accept");
    let prefs = rig.with(|s, _, _| s.prefs().clone());
    assert!(!prefs.colors.contains_key("prj_engine"));
    assert!(!prefs.collapsed.contains("prj_engine"));
    assert_eq!(
        prefs.colors.get("prj_docs").map(String::as_str),
        Some("lime")
    );
}

// --- removing a project (CP11.8) ------------------------------------------------------------

/// The fixture's automatic project (its id is its folder).
const AUTO: &str = r"C:\repos\scratch-repo";

impl Rig {
    fn right_click(&mut self, name: &str) {
        let center = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(center, None, cx);
                window.pointer_down(center, gpui_kit::MouseButton::Right, cx);
                window.pointer_up(center, gpui_kit::MouseButton::Right, cx);
            })
            .unwrap();
        self.settle();
    }

    /// Presses the keys one at a time, drawing between: a menu's next key goes to what the last
    /// one left.
    fn press_each(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            self.press(key);
        }
    }

    fn confirm(&mut self) -> Option<Confirm> {
        self.with(|s, _, _| s.confirming().cloned())
    }

    fn open_in_model(&mut self, open: impl FnOnce(&mut AppModel, &mut gpui_kit::Context<AppModel>)) {
        let model = self.model.clone();
        self.cx.update(|cx| model.update(cx, open));
        self.settle();
    }
}

#[core::prelude::v1::test]
fn remove_says_how_many_threads_it_archives_and_they_go_with_the_project() {
    for (id, name, detail) in [
        (
            "prj_athena",
            "athena",
            "Its 3 threads are archived. Nothing on disk is touched.",
        ),
        (
            "prj_engine",
            "engine",
            "Its thread is archived. Nothing on disk is touched.",
        ),
        ("prj_docs", "docs", "Nothing on disk is touched."),
        (
            AUTO,
            "scratch-repo",
            "Its thread is archived. Nothing on disk is touched.",
        ),
    ] {
        let mut rig = rig();
        let before = rig.snapshot();
        rig.with(|s, _, cx| s.request_remove_project(id, cx));
        let question = rig.confirm().expect("a question");
        assert_eq!(question.title, format!("Remove \"{name}\"?"));
        assert_eq!(question.detail, detail);
        assert_eq!(question.accept, "Remove");
        assert!(rig.ops().is_empty(), "nothing before the answer");
        rig.click("confirm-accept");
        assert_eq!(rig.ops(), vec![Op::RemoveProject { id: id.into() }]);
        let after = rig.snapshot();
        assert!(after.project(id).is_none(), "{id}");
        for thread in &before.threads {
            assert_eq!(
                after.thread(&thread.id).is_some(),
                thread.project != id,
                "{id}: {}",
                thread.id
            );
        }
    }
}

#[core::prelude::v1::test]
fn removing_closes_what_was_open_of_the_project_and_nothing_else() {
    for (open, project, stays) in [
        ("t4", "prj_athena", false),
        ("t2", "prj_athena", true),
        ("draft:prj_athena", "prj_athena", false),
        ("draft:prj_engine", "prj_athena", true),
    ] {
        let mut rig = rig();
        rig.open_in_model(|model, cx| match open.strip_prefix("draft:") {
            Some(project) => model.new_thread(project, cx),
            None => model.open(open, cx),
        });
        let before = rig.selected();
        rig.with(|s, _, cx| s.request_remove_project(project, cx));
        rig.click("confirm-accept");
        let expected = if stays { before } else { Selection::None };
        assert_eq!(rig.selected(), expected, "{open}");
    }
}

#[core::prelude::v1::test]
fn a_project_with_running_work_asks_to_stop_it_first() {
    // A thread the list shows working or waiting.
    for waiting in [false, true] {
        let mut snapshot = fixture::snapshot();
        snapshot.threads[2].working = !waiting; // t3, "hi", in athena
        snapshot.threads[2].waiting = waiting;
        let mut rig = rig_with(snapshot, (256., 720.), ThemeChoice::T3Dark);
        rig.with(|s, _, cx| s.request_remove_project("prj_athena", cx));
        let card = rig.confirm().expect("a card");
        assert_eq!(
            card.detail,
            "\"hi\" is running. Stop it, then remove the project."
        );
        assert_eq!(card.accept, "OK");
        assert!(rig.layout().get("confirm-cancel").is_err(), "one button");
        rig.click("confirm-accept");
        assert!(rig.confirm().is_none() && rig.ops().is_empty());
        assert!(rig.snapshot().project("prj_athena").is_some());
    }
    // Background work only the core knows of: the question turns into the card.
    let mut rig = rig();
    let why = "\"hi\" has a background process running. Ask it to stop the process, then remove \
               the project.";
    rig.backend.block_removal(Some(why));
    rig.with(|s, _, cx| s.request_remove_project("prj_athena", cx));
    let card = rig.confirm().expect("a card");
    assert_eq!(card.detail, why);
    let layout = rig.layout();
    assert!(layout.get("confirm-cancel").is_err());
    let mut check = layout.check();
    check
        .inside("confirm", "sidebar")
        .inside("confirm-detail", "confirm")
        .inside("confirm-accept", "confirm");
    check.assert();
    rig.press("escape");
    assert!(rig.confirm().is_none() && rig.ops().is_empty());
}

/// The list says a thread runs, the core that none does: the card keeps its OK (a click meant for
/// it must not answer a question that took its place).
#[core::prelude::v1::test]
fn a_stop_first_card_never_turns_into_the_question() {
    let mut snapshot = fixture::snapshot();
    snapshot.threads[2].working = true;
    let mut rig = rig_with(snapshot, (256., 720.), ThemeChoice::T3Dark);
    rig.backend.update(|s| s.threads[2].working = false);
    rig.with(|s, _, cx| s.request_remove_project("prj_athena", cx));
    assert_eq!(rig.confirm().expect("a card").accept, "OK");
    rig.click("confirm-accept");
    assert!(rig.confirm().is_none() && rig.ops().is_empty());
    // Work the core names instead does change what it says.
    rig.backend.block_removal(Some("\"hi\" has a subagent running."));
    rig.with(|s, _, cx| s.request_remove_project("prj_athena", cx));
    let card = rig.confirm().expect("a card");
    assert_eq!((card.accept, card.detail.as_str()), ("OK", "\"hi\" has a subagent running."));
}

/// The core refuses after the question was answered: the project is as it was, and what was open
/// of it is open.
#[core::prelude::v1::test]
fn a_refused_removal_puts_the_project_back_as_it_was() {
    for draft in [false, true] {
        let mut rig = rig();
        rig.with(|s, _, cx| s.set_project_color("prj_athena", Some("red"), cx));
        rig.with(|s, _, cx| s.set_folder_closed("prj_athena", true, cx));
        rig.open_in_model(|model, cx| match draft {
            true => model.new_thread("prj_athena", cx),
            false => model.open("t4", cx),
        });
        let open = rig.selected();
        rig.backend.fail_with(Some("\"hi\" has a subagent running."));
        rig.with(|s, _, cx| s.request_remove_project("prj_athena", cx));
        rig.click("confirm-accept");
        assert_eq!(rig.ops().len(), 1);
        assert!(rig.snapshot().project("prj_athena").is_some());
        assert_eq!(rig.selected(), open);
        let prefs = rig.with(|s, _, _| s.prefs().clone());
        assert_eq!(prefs.colors.get("prj_athena").map(String::as_str), Some("red"));
        assert!(prefs.collapsed.contains("prj_athena"));
    }
}

#[core::prelude::v1::test]
fn an_automatic_projects_menu_removes_renames_and_colours_it() {
    let header = format!("folder-{AUTO}");
    // The last item is Remove.
    let mut rig = rig();
    rig.right_click(&header);
    rig.press_each("up enter");
    let question = rig.confirm().expect("Remove project…");
    assert_eq!(question.title, "Remove \"scratch-repo\"?");
    // New thread, Copy path, Change icon…, Rename project.
    let mut rig = self::rig();
    rig.right_click(&header);
    rig.press_each("down down down down enter");
    assert!(
        rig.with(|s, _, _| s.rename.as_ref().map(|r| r.target.clone()))
            == Some(RenameTarget::Project(AUTO.into())),
        "Rename project"
    );
    // The third opens the dialog on its one folder.
    let mut rig = self::rig();
    rig.right_click(&header);
    rig.press_each("down down down enter");
    let folders = rig.in_dialog(|d, _, _| d.folders().to_vec());
    assert_eq!(folders, [AUTO]);
    // "No project" has New thread alone.
    let mut rig = self::rig();
    rig.right_click(&format!("folder-{NO_PROJECT}"));
    rig.press_each("up enter");
    assert!(rig.confirm().is_none() && rig.dialog().is_none() && rig.ops().is_empty());
}

#[core::prelude::v1::test]
fn renaming_or_saving_an_automatic_project_makes_it_the_users() {
    // F2 on its row, a new name.
    let mut rig = rig();
    rig.focus();
    rig.with(|s, _, cx| s.set_cursor(Some(RowKey::Folder(AUTO.into())), cx));
    rig.press("f2");
    rig.type_text("mine");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        vec![Op::RenameProject {
            id: AUTO.into(),
            name: "mine".into()
        }]
    );
    let made = rig.snapshot().project(AUTO).cloned().unwrap();
    assert_eq!((made.kind, made.folders), (ProjectKind::User, vec![AUTO.to_string()]));
    // Opening the field and leaving the name changes nothing; nor does Cancel in the dialog.
    let mut rig = self::rig();
    rig.with(|s, window, cx| s.start_rename_project(AUTO, window, cx));
    rig.press("enter");
    rig.with(|s, window, cx| s.open_edit_project(AUTO, window, cx));
    rig.in_dialog(|d, _, cx| d.cancel(cx));
    assert!(rig.ops().is_empty());
    assert_eq!(rig.snapshot().project(AUTO).unwrap().kind, ProjectKind::Auto);
    // Change icon…, saved.
    rig.with(|s, window, cx| s.open_edit_project(AUTO, window, cx));
    rig.in_dialog(|d, _, cx| {
        d.pick_glyph("rocket", cx);
        d.save(cx);
    });
    assert_eq!(
        rig.ops(),
        vec![Op::EditProject {
            id: AUTO.into(),
            name: "scratch-repo".into(),
            folders: vec![AUTO.into()],
            icon: Some(IconChoice::Glyph("rocket".into())),
        }]
    );
    assert_eq!(rig.snapshot().project(AUTO).unwrap().kind, ProjectKind::User);
    // Delete on an automatic project's row asks, as on a user's.
    let mut rig = self::rig();
    rig.focus();
    rig.with(|s, _, cx| s.set_cursor(Some(RowKey::Folder(AUTO.into())), cx));
    rig.press("delete");
    assert!(matches!(
        rig.confirm().map(|c| c.kind),
        Some(ConfirmKind::RemoveProject(id)) if id == AUTO
    ));
}

#[core::prelude::v1::test]
fn a_folder_that_already_is_a_project_is_not_added_again() {
    let mut rig = rig();
    // The fixture's engine is C:\work\engine: another case and a trailing separator are the same.
    rig.with(|s, _, cx| s.add_project(r"c:\WORK\engine\".into(), cx));
    assert!(rig.ops().is_empty());
    assert_eq!(rig.cursor(), Some(RowKey::Folder("prj_engine".into())));
}

// --- projects as containers (CP8.3) ---------------------------------------------------------

use super::data::{IconChoice, ProjectIcon};
use super::project_dialog::{DialogTarget, ProjectDialog};
use crate::theme::DesignTheme as _;

impl Rig {
    fn dialog(&mut self) -> Option<Entity<ProjectDialog>> {
        self.with(|s, _, _| s.dialog().cloned())
    }

    /// Works on the open dialog (inside the sidebar's window, as the workspace draws it there).
    fn in_dialog<R>(
        &mut self,
        f: impl FnOnce(&mut ProjectDialog, &mut Window, &mut gpui_kit::Context<ProjectDialog>) -> R,
    ) -> R {
        let dialog = self.dialog().expect("an open dialog");
        let r = self
            .cx
            .update_window(self.window, |_, window, cx| {
                dialog.update(cx, |d, cx| f(d, window, cx))
            })
            .expect("update the dialog");
        self.settle();
        r
    }

    /// The open dialog drawn in a window of its own, focused, for clicks and keys on it.
    fn dialog_window(&mut self) -> AnyWindowHandle {
        let dialog = self.dialog().expect("an open dialog");
        let root = dialog.clone();
        let handle: AnyWindowHandle = open_window(
            &mut self.cx,
            gpui_kit::size(gpui_kit::px(600.), gpui_kit::px(900.)),
            move |_, _| root,
        )
        .into();
        self.cx
            .update_window(handle, |_, window, cx| {
                dialog.update(cx, |d, cx| d.focus(window, cx))
            })
            .unwrap();
        self.cx.run_until_parked();
        draw(&mut self.cx, handle);
        handle
    }

    fn click_in(&mut self, window: AnyWindowHandle, name: &str) {
        let center = layout(&mut self.cx, window).bounds(name).center();
        self.cx
            .update_window(window, |_, window, cx| {
                window.pointer_move(center, None, cx);
                window.pointer_down(center, gpui_kit::MouseButton::Left, cx);
                window.pointer_up(center, gpui_kit::MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
        let _ = self.cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn hover(&mut self, name: &str) {
        let center = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(center, None, cx)
            })
            .unwrap();
        self.settle();
    }
}

#[core::prelude::v1::test]
fn new_project_makes_an_empty_project_with_a_glyph_and_its_folders_in_order() {
    let mut rig = rig();
    rig.with(|s, window, cx| s.open_new_project(window, cx));
    assert_eq!(
        rig.in_dialog(|d, _, _| d.target().clone()),
        DialogTarget::New
    );
    // An empty name is refused with a sentence, nothing is sent.
    rig.in_dialog(|d, _, cx| d.save(cx));
    assert!(
        rig.in_dialog(|d, _, _| d.error().map(str::to_string))
            .is_some()
    );
    assert!(rig.ops().is_empty() && rig.dialog().is_some());
    rig.in_dialog(|d, window, cx| {
        d.set_name("  Ideas  ", window, cx);
        d.pick_glyph("rocket", cx);
        d.pick_glyph("not-a-glyph", cx); // ignored
        d.add_folder(r"C:\work\a", cx);
        d.add_folder(r"C:\work\b", cx);
        d.add_folder(r"c:\WORK\a\", cx); // the same folder
        d.make_primary(1, cx);
        d.save(cx);
    });
    assert!(rig.dialog().is_none(), "Save closes the dialog");
    assert_eq!(
        rig.ops(),
        vec![Op::NewProject {
            name: "Ideas".into(),
            folders: vec![r"C:\work\b".into(), r"C:\work\a".into()],
            icon: IconChoice::Glyph("rocket".into()),
        }]
    );
    let snap = rig.snapshot();
    let ideas = snap.projects.iter().find(|p| p.name == "Ideas").unwrap();
    assert_eq!(ideas.icon, Some(ProjectIcon::Glyph("rocket".into())));

    // A project with no folder at all is allowed: a container for threads.
    rig.with(|s, window, cx| s.open_new_project(window, cx));
    rig.in_dialog(|d, window, cx| {
        d.set_name("Notes", window, cx);
        d.save(cx);
    });
    assert_eq!(
        rig.ops().last(),
        Some(&Op::NewProject {
            name: "Notes".into(),
            folders: vec![],
            icon: IconChoice::Automatic,
        })
    );
}

#[core::prelude::v1::test]
fn edit_project_changes_folders_and_remove_asks_first() {
    let mut rig = rig();
    // Only the user's own projects open the dialog.
    rig.with(|s, window, cx| s.open_edit_project(NO_PROJECT, window, cx));
    assert!(rig.dialog().is_none());
    rig.with(|s, window, cx| s.open_edit_project("prj_engine", window, cx));
    let folders = rig.in_dialog(|d, _, _| d.folders().to_vec());
    assert_eq!(folders, vec![r"C:\work\engine".to_string()]);
    rig.in_dialog(|d, _, cx| {
        d.add_folder(r"C:\work\engine-assets", cx);
        d.move_folder(1, true, cx);
        d.remove_folder(1, cx);
        d.save(cx);
    });
    assert_eq!(
        rig.ops(),
        vec![Op::EditProject {
            id: "prj_engine".into(),
            name: "engine".into(),
            folders: vec![r"C:\work\engine-assets".into()],
            icon: None,
        }]
    );
    // Cancel sends nothing.
    rig.with(|s, window, cx| s.open_edit_project("prj_engine", window, cx));
    rig.in_dialog(|d, _, cx| d.cancel(cx));
    assert!(rig.dialog().is_none());
    assert_eq!(rig.ops().len(), 1);
    // Remove closes the dialog and asks; only the answer removes.
    rig.with(|s, window, cx| s.open_edit_project("prj_engine", window, cx));
    rig.in_dialog(|d, _, cx| d.remove(cx));
    assert!(rig.dialog().is_none());
    assert_eq!(rig.ops().len(), 1, "nothing removed before the answer");
    let confirm = rig
        .with(|s, _, _| s.confirming().cloned())
        .expect("a question");
    assert!(confirm.detail.ends_with("Nothing on disk is touched."), "{}", confirm.detail);
    rig.click("confirm-accept");
    assert_eq!(
        rig.ops().last(),
        Some(&Op::RemoveProject {
            id: "prj_engine".into()
        })
    );
}

#[core::prelude::v1::test]
fn the_dialog_is_driven_by_clicks_and_escape_closes_it() {
    let mut rig = rig();
    rig.with(|s, window, cx| s.open_new_project(window, cx));
    let window = rig.dialog_window();
    let layout = layout(&mut rig.cx, window);
    for name in [
        "glyph-rocket",
        "dialog-save",
        "dialog-cancel",
        "add-folder",
        "icon-picture",
        "icon-automatic",
    ] {
        assert!(
            layout.get(name).is_ok(),
            "{name}: {}",
            layout.dump().to_text()
        );
    }
    assert!(layout.get("remove-project").is_err(), "only when editing");
    rig.click_in(window, "glyph-rocket");
    assert_eq!(
        rig.in_dialog(|d, _, _| d.shown_icon()),
        Some(ProjectIcon::Glyph("rocket".into()))
    );
    // Escape: closed, nothing sent.
    rig.cx
        .update_window(window, |_, window, cx| window.press("escape", cx))
        .unwrap();
    rig.settle();
    assert!(rig.dialog().is_none());
    assert!(rig.ops().is_empty());
}

#[core::prelude::v1::test]
fn a_refused_picture_says_why_and_is_not_kept() {
    let mut rig = rig();
    rig.with(|s, window, cx| s.open_new_project(window, cx));
    let dir = athena_testdir::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "not a picture").unwrap();
    rig.in_dialog(|d, _, cx| d.set_picture(text.clone(), cx));
    assert!(
        rig.in_dialog(|d, _, _| d.error().map(str::to_string))
            .is_some()
    );
    assert_eq!(rig.in_dialog(|d, _, _| d.shown_icon()), None);
    rig.in_dialog(|d, _, cx| d.set_picture(r"\\server\share\logo.png".into(), cx));
    assert!(
        rig.in_dialog(|d, _, _| d.error().map(str::to_string))
            .unwrap()
            .contains("network")
    );
    // Named like a picture, not one: refused once the core has tried to decode it.
    let fake = dir.path().join("fake.png");
    std::fs::write(&fake, "not a picture").unwrap();
    rig.in_dialog(|d, _, cx| d.set_picture(fake.clone(), cx));
    wait_for(&mut rig, |d| !d.checking_picture());
    assert!(rig.in_dialog(|d, _, _| d.error().is_some()));
    assert_eq!(rig.in_dialog(|d, _, _| d.shown_icon()), None);
    // A real one: kept, and Save waits while it is being checked.
    let real = dir.path().join("logo.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([10, 200, 30, 255]))
        .save(&real)
        .unwrap();
    rig.in_dialog(|d, window, cx| {
        d.set_name("Pics", window, cx);
        d.set_picture(real.clone(), cx);
    });
    wait_for(&mut rig, |d| !d.checking_picture());
    assert_eq!(
        rig.in_dialog(|d, _, _| d.shown_icon()),
        Some(ProjectIcon::Picture(real.clone()))
    );
    assert!(rig.in_dialog(|d, _, _| d.error().is_none()));
}

/// Waits (a few seconds at most) until the open dialog is in a state: the picture check runs on
/// a background thread.
fn wait_for(rig: &mut Rig, done: impl Fn(&project_dialog::ProjectDialog) -> bool) {
    for _ in 0..300 {
        if rig.in_dialog(|d, _, _| done(d)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the dialog never got there");
}

#[core::prelude::v1::test]
fn a_folderless_project_shows_its_threads_and_takes_a_moved_one() {
    let mut rig = rig_with(fixture::containers(), (256., 900.), ThemeChoice::T3Dark);
    let layout = rig.layout();
    assert!(layout.get("folder-prj_ideas").is_ok());
    assert!(layout.get("thread-t8").is_ok());
    assert!(layout.get("folder-prj_notes").is_ok());
    // Dropping a thread on the empty project's header moves it there.
    let from = layout.bounds("thread-t3").center();
    let to = layout.bounds("folder-prj_notes").center();
    rig.cx
        .update_window(rig.window, |_, window, cx| window.drag(from, to, cx))
        .unwrap();
    rig.settle();
    assert_eq!(
        rig.ops(),
        vec![Op::Move {
            id: "t3".into(),
            project: "prj_notes".into()
        }]
    );
    assert_eq!(rig.snapshot().thread("t3").unwrap().project, "prj_notes");
}

#[core::prelude::v1::test]
fn rows_headers_and_buttons_light_up_under_the_pointer() {
    for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
        let mut rig = rig_with(fixture::snapshot(), (256., 720.), theme);
        let palette = rig.cx.update(|cx| cx.design_theme().palette);
        let row_hover = palette.sidebar_row_hover.over(palette.sidebar).hsla();
        let header_hover = palette.sidebar_row_hover.hsla();
        let before = rig.layout();
        assert_ne!(
            before.color_of("thread-t3"),
            Some(crate::dev::Color::from(row_hover))
        );
        rig.hover("thread-t3");
        let layout = rig.layout();
        layout.check().background("thread-t3", row_hover).assert();
        rig.hover("folder-prj_engine");
        let layout = rig.layout();
        layout
            .check()
            .background("folder-prj_engine", header_hover)
            .assert();
        // A sidebar button: its fill changes under the pointer, and is visible on the sidebar.
        let at_rest = rig.layout().color_of("add-project");
        rig.hover("add-project");
        let hovered = rig.layout().color_of("add-project");
        assert_ne!(hovered, at_rest, "{theme:?}");
        assert!(hovered.is_some_and(|c| c.0[3] > 0), "{theme:?}");
    }
}

#[core::prelude::v1::test]
fn a_rename_starts_with_the_name_selected_so_typing_replaces_it() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, window, cx| s.start_rename_thread("t2", window, cx));
    // An inset field with a border, inside its row.
    let layout = rig.layout();
    layout.check().inside("rename-t2", "thread-t2").assert();
    rig.type_text("Typed over");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        vec![Op::Rename {
            id: "t2".into(),
            title: "Typed over".into()
        }]
    );
    // The same for a project.
    rig.with(|s, window, cx| s.start_rename_project("prj_docs", window, cx));
    rig.type_text("manuals");
    rig.press("enter");
    assert_eq!(
        rig.ops().last(),
        Some(&Op::RenameProject {
            id: "prj_docs".into(),
            name: "manuals".into()
        })
    );
}

#[core::prelude::v1::test]
fn a_click_elsewhere_commits_a_rename() {
    let mut rig = rig();
    rig.focus();
    rig.with(|s, window, cx| s.start_rename_thread("t2", window, cx));
    rig.type_text("Kept by the click");
    // Zed: a blur because the window lost the OS focus keeps the field open; a click elsewhere
    // in the active window commits it.
    rig.cx
        .update_window(rig.window, |_, window, _| window.activate_window())
        .unwrap();
    rig.settle();
    rig.click("thread-t4");
    assert!(rig.with(|s, _, _| s.renaming().is_none()));
    assert_eq!(
        rig.ops(),
        vec![Op::Rename {
            id: "t2".into(),
            title: "Kept by the click".into()
        }]
    );
}

struct Unreadable;

impl crate::model::Backend for Unreadable {
    fn snapshot(&self) -> Result<Snapshot, String> {
        Err("database disk image is malformed".into())
    }

    fn run(&self, _: &Op) -> Result<(), String> {
        Err("no".into())
    }
}

#[core::prelude::v1::test]
fn a_store_that_cannot_be_read_says_so_instead_of_an_empty_list() {
    let mut cx = headless_app();
    let model = cx.update(|cx| cx.new(|_| AppModel::starting()));
    {
        let model = model.clone();
        cx.update(|cx| model.update(cx, |m, cx| m.connect(Arc::new(Unreadable), cx)));
    }
    cx.run_until_parked();
    let phase = cx.update(|cx| model.read(cx).phase().clone());
    assert_eq!(
        phase,
        crate::model::Phase::Failed("database disk image is malformed".into())
    );
}

// --- the real core --------------------------------------------------------------------------

mod core_backend {
    use athena_core::{Core, NewSession};
    use athena_runtime::{ProviderConfig, RuntimeConfig};

    use super::super::data::{NO_PROJECT, Op, ProjectKind};
    use crate::model::{Backend, CoreBackend};

    struct Fx {
        core: std::sync::Arc<Core>,
        backend: CoreBackend,
        // After the core: the runtime holds files in these until it drops. The folders last.
        _runtime: tokio::runtime::Runtime,
        work: athena_testdir::TestDir,
        _data: athena_testdir::TestDir,
    }

    fn fx() -> Fx {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let data = athena_testdir::tempdir().unwrap();
        let config = RuntimeConfig {
            data_dir: data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, runtime.handle().clone()).unwrap();
        core.start(false);
        Fx {
            backend: CoreBackend::new(core.clone()),
            core,
            work: athena_testdir::tempdir().unwrap(),
            _runtime: runtime,
            _data: data,
        }
    }

    fn session(f: &Fx, folder: &std::path::Path, title: &str) -> String {
        let (record, _) = f
            .core
            .create_session(NewSession {
                provider: ProviderConfig {
                    id: "mock".into(),
                    base_url: "http://127.0.0.1:1/v1".into(),
                    api_key: None,
                },
                model: "mock".into(),
                cwd: folder.to_path_buf(),
                title: Some(title.into()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    }

    /// The sidebar over a real core.
    struct Live {
        cx: gpui_kit::HeadlessAppContext,
        model: gpui_kit::Entity<crate::model::AppModel>,
        sidebar: gpui_kit::Entity<crate::sidebar::Sidebar>,
        window: gpui_kit::AnyWindowHandle,
    }

    fn live(f: &Fx) -> Live {
        use gpui_kit::AppContext as _;

        use crate::model::AppModel;
        use crate::sidebar::Sidebar;

        let mut cx = crate::testing::headless_app();
        cx.update(|cx| crate::theme::apply_theme(crate::theme::ThemeChoice::T3Dark, cx));
        let model = cx.update(|cx| cx.new(|_| AppModel::starting()));
        let backend = std::sync::Arc::new(CoreBackend::new(f.core.clone()));
        cx.update(|cx| model.update(cx, |m, cx| m.connect(backend, cx)));
        let sidebar = {
            let model = model.clone();
            cx.update(|cx| cx.new(|cx| Sidebar::new(model, Default::default(), cx)))
        };
        let window: gpui_kit::AnyWindowHandle = {
            let root = sidebar.clone();
            crate::testing::open_window(
                &mut cx,
                gpui_kit::size(gpui_kit::px(256.), gpui_kit::px(720.)),
                move |_, _| root,
            )
            .into()
        };
        let mut live = Live {
            cx,
            model,
            sidebar,
            window,
        };
        live.wait();
        live
    }

    impl Live {
        /// Until the edits are answered and the list is read again.
        fn wait(&mut self) {
            for _ in 0..200 {
                self.cx.run_until_parked();
                if self.cx.update(|cx| self.model.read(cx).pending_edits()) == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    self.cx.run_until_parked();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("the edits did not finish");
        }
    }

    /// Two automatic projects renamed before either is answered, the first one twice and removed
    /// under its old id once more: each becomes one project and keeps its own colour.
    #[core::prelude::v1::test]
    fn edits_made_before_the_list_has_the_new_project_are_that_projects() {
        let f = fx();
        let repos = ["one", "two"].map(|name| {
            let repo = f.work.path().join(name);
            std::fs::create_dir_all(repo.join(".git")).unwrap();
            session(&f, &repo, name);
            repo
        });
        let mut l = live(&f);
        let autos: Vec<String> = l.cx.update(|cx| {
            let snapshot = l.model.read(cx).snapshot();
            ["one", "two"]
                .iter()
                .map(|name| {
                    let project = snapshot.projects.iter().find(|p| p.name == *name);
                    project.expect("listed").id.clone()
                })
                .collect()
        });
        let (sidebar, ids) = (l.sidebar.clone(), autos.clone());
        l.cx
            .update_window(l.window, |_, window, cx| {
                sidebar.update(cx, |s, cx| {
                    s.set_project_color(&ids[0], Some("red"), cx);
                    s.set_project_color(&ids[1], Some("lime"), cx);
                    for (id, name) in [(&ids[0], "First"), (&ids[1], "Second"), (&ids[0], "Again")] {
                        s.start_rename_project(id, window, cx);
                        let input = s.rename.as_ref().expect("the field").input.clone();
                        input.update(cx, |input, cx| input.set_value(name, window, cx));
                        s.commit_rename(window, cx);
                    }
                })
            })
            .unwrap();
        l.wait();
        let made = f.core.projects();
        assert_eq!(made.len(), 2, "{made:?}");
        let prefs = l.cx.update(|cx| l.sidebar.read(cx).prefs().clone());
        for (name, color) in [("Again", "red"), ("Second", "lime")] {
            let project = made.iter().find(|p| p.name == name).expect(name);
            assert_eq!(prefs.colors.get(&project.id).map(String::as_str), Some(color), "{name}");
        }
        assert!(autos.iter().all(|id| !prefs.colors.contains_key(id)));
        // Edited and removed under the folder still.
        f.backend
            .run(&Op::EditProject {
                id: autos[0].clone(),
                name: "Edited".into(),
                folders: vec![autos[0].clone()],
                icon: Some(athena_core::project_data::IconChoice::Glyph("rocket".into())),
            })
            .unwrap();
        let made = f.core.projects();
        assert_eq!(made.len(), 2, "{made:?}");
        let edited = made.iter().find(|p| p.name == "Edited").expect("edited");
        assert!(f.core.project_icons().contains_key(&edited.id));
        f.backend
            .run(&Op::RemoveProject {
                id: autos[0].clone(),
            })
            .unwrap();
        assert_eq!(f.core.projects().len(), 1);
        assert!(repos.iter().all(|repo| repo.is_dir()));
    }

    /// CP11.8 on a real core: an automatic project renamed is the user's (threads and all), and
    /// its colour and closed state follow it to the new id; removed, nothing rebuilds it.
    #[core::prelude::v1::test]
    fn an_adopted_project_keeps_its_colour_and_a_removed_one_stays_gone() {
        let f = fx();
        let repo = f.work.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let t = session(&f, &repo, "Work");
        let mut l = live(&f);
        let (model, sidebar, window) = (l.model.clone(), l.sidebar.clone(), l.window);
        let auto = l.cx.update(|cx| {
            let snapshot = model.read(cx).snapshot();
            snapshot.thread(&t).expect("listed").project.clone()
        });
        l.cx.update_window(window, |_, window, cx| {
            sidebar.update(cx, |s, cx| {
                s.set_project_color(&auto, Some("red"), cx);
                s.set_folder_closed(&auto, true, cx);
                s.start_rename_project(&auto, window, cx);
                let input = s.rename.as_ref().expect("the field").input.clone();
                input.update(cx, |input, cx| input.set_value("mine", window, cx));
                s.commit_rename(window, cx);
            })
        })
        .unwrap();
        l.wait();
        let made = f.core.projects();
        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0].name, "mine");
        let id = made[0].id.clone();
        let (project, prefs) = l.cx.update(|cx| {
            let project = model.read(cx).snapshot().thread(&t).unwrap().project.clone();
            (project, sidebar.read(cx).prefs().clone())
        });
        assert_eq!(project, id, "the thread is the project's");
        assert_eq!(prefs.colors.get(&id).map(String::as_str), Some("red"));
        assert!(!prefs.colors.contains_key(&auto));
        assert!(prefs.collapsed.contains(&id) && !prefs.collapsed.contains(&auto));

        l.cx.update_window(window, |_, _, cx| {
            sidebar.update(cx, |s, cx| s.request_remove_project(&id, cx))
        })
        .unwrap();
        l.cx.run_until_parked();
        l.cx.update_window(window, |_, _, cx| sidebar.update(cx, |s, cx| s.accept_confirm(cx)))
            .unwrap();
        l.wait();
        assert!(f.core.projects().is_empty());
        l.cx.update(|cx| {
            let snapshot = model.read(cx).snapshot();
            assert!(snapshot.projects.is_empty(), "{:?}", snapshot.projects);
        });
        assert!(f.core.runtime().store().session(&t).unwrap().is_some());
        f.core.set_archived(&t, false).unwrap();
        let snapshot = f.backend.snapshot().unwrap();
        assert_eq!(snapshot.thread(&t).unwrap().project, NO_PROJECT);
        assert!(snapshot.projects.iter().all(|p| p.kind == ProjectKind::None));
    }

    #[core::prelude::v1::test]
    fn the_core_backend_groups_edits_and_reads_back() {
        let f = fx();
        let one = f.work.path().join("one");
        let two = f.work.path().join("two");
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let canon = |p: &std::path::Path| {
            let c = std::fs::canonicalize(p).unwrap().display().to_string();
            // Without the verbatim prefix canonicalize adds.
            c.trim_start_matches(['\\', '?']).to_string()
        };
        let (one_s, two_s) = (canon(&one), canon(&two));
        let a = session(&f, std::path::Path::new(&one_s), "First");
        let b = session(&f, std::path::Path::new(&two_s), "Second");
        let c = session(&f, f.work.path(), "Third");

        f.backend
            .run(&Op::AddProject {
                folder: one_s,
                name: "one".into(),
            })
            .unwrap();
        f.backend
            .run(&Op::AddProject {
                folder: two_s,
                name: "two".into(),
            })
            .unwrap();
        let snap = f.backend.snapshot().unwrap();
        let project = |name: &str| {
            snap.projects
                .iter()
                .find(|p| p.name == name)
                .unwrap()
                .clone()
        };
        assert_eq!(snap.thread(&a).unwrap().project, project("one").id);
        assert_eq!(snap.thread(&b).unwrap().project, project("two").id);
        assert_eq!(project("one").kind, ProjectKind::User);
        let (one_id, two_id) = (project("one").id, project("two").id);

        f.backend
            .run(&Op::Rename {
                id: a.clone(),
                title: "Renamed".into(),
            })
            .unwrap();
        f.backend
            .run(&Op::Pin {
                id: a.clone(),
                pinned: true,
            })
            .unwrap();
        let snap = f.backend.snapshot().unwrap();
        assert_eq!(snap.thread(&a).unwrap().title, "Renamed");
        assert!(snap.thread(&a).unwrap().pinned);

        // Move to a project: the thread's folder becomes the project's.
        f.backend
            .run(&Op::Move {
                id: a.clone(),
                project: two_id.clone(),
            })
            .unwrap();
        let snap = f.backend.snapshot().unwrap();
        assert_eq!(
            snap.thread(&a).unwrap().project,
            two_id,
            "{:?}",
            snap.thread(&a)
        );

        f.backend
            .run(&Op::RenameProject {
                id: two_id,
                name: "deux".into(),
            })
            .unwrap();
        assert!(
            f.backend
                .snapshot()
                .unwrap()
                .projects
                .iter()
                .any(|p| p.name == "deux")
        );

        // Archive leaves the list (the session stays); delete removes the session.
        f.backend.run(&Op::Archive { id: b.clone() }).unwrap();
        f.backend.run(&Op::Delete { id: c.clone() }).unwrap();
        let snap = f.backend.snapshot().unwrap();
        assert!(snap.thread(&b).is_none() && snap.thread(&c).is_none());
        assert!(f.core.runtime().store().session(&c).unwrap().is_none());
        assert!(f.core.runtime().store().session(&b).unwrap().is_some());

        // Removing a project keeps its threads.
        f.backend.run(&Op::RemoveProject { id: one_id }).unwrap();
        assert!(f.backend.snapshot().unwrap().thread(&a).is_some());

        // Failures are messages, not panics.
        assert!(
            f.backend
                .run(&Op::Archive {
                    id: "missing".into()
                })
                .is_err()
        );
        assert!(
            f.backend
                .run(&Op::Move {
                    id: a,
                    project: NO_PROJECT.into()
                })
                .is_err()
        );
    }

    /// A `projects.json` that does not parse is never written over, and the list says so (the
    /// threads it put in a project with no folder show elsewhere meanwhile); a network folder is
    /// refused when a project is made or edited.
    #[core::prelude::v1::test]
    fn a_broken_projects_file_is_said_and_kept_and_network_folders_are_refused() {
        let f = fx();
        assert!(f.backend.snapshot().unwrap().problem.is_none());
        let file = f._data.path().join(athena_core::project_data::FILE);
        std::fs::write(&file, "{ \"sessions\": ").unwrap();
        let snap = f.backend.snapshot().unwrap();
        assert!(
            snap.problem
                .as_deref()
                .is_some_and(|p| p.contains("not overwritten")),
            "{:?}",
            snap.problem
        );
        let refused = f.backend.run(&Op::NewProject {
            name: "ideas".into(),
            folders: vec![],
            icon: super::super::data::IconChoice::Glyph("rocket".into()),
        });
        assert!(refused.is_err(), "the icon could not be recorded: said");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"sessions\": ");

        for remote in [r"\\server\share\work", "//server/share/work"] {
            assert!(
                f.backend
                    .run(&Op::NewProject {
                        name: "remote".into(),
                        folders: vec![remote.into()],
                        icon: super::super::data::IconChoice::Automatic,
                    })
                    .is_err(),
                "{remote}"
            );
            let ideas = f
                .core
                .projects()
                .into_iter()
                .find(|p| p.name == "ideas")
                .unwrap();
            assert!(
                f.backend
                    .run(&Op::EditProject {
                        id: ideas.id.clone(),
                        name: "ideas".into(),
                        folders: vec![remote.into()],
                        icon: None,
                    })
                    .is_err(),
                "{remote}"
            );
        }
        assert!(!f.core.projects().iter().any(|p| p.name == "remote"));
    }

    /// The model says a broken `projects.json` once, as a warning.
    #[core::prelude::v1::test]
    fn the_model_warns_once_about_a_broken_projects_file() {
        let mut snapshot = crate::model::fixture::snapshot();
        snapshot.problem = Some("projects.json in the data folder can't be read".into());
        let mut cx = crate::testing::headless_app();
        let backend = crate::model::FixtureBackend::new(snapshot);
        let model = cx.update(|cx| {
            gpui_kit::AppContext::new(cx, |cx| {
                crate::model::AppModel::with_snapshot(backend, Default::default(), cx)
            })
        });
        let toasts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = toasts.clone();
        let _watch = cx.update(|cx| {
            cx.subscribe(&model, move |_, event: &crate::model::ModelEvent, _| {
                if let crate::model::ModelEvent::Toast { spec, .. } = event {
                    seen.borrow_mut().push(format!("{spec:?}"));
                }
            })
        });
        for _ in 0..3 {
            cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
            cx.run_until_parked();
        }
        let toasts = toasts.borrow();
        assert_eq!(toasts.len(), 1, "{toasts:?}");
        assert!(toasts[0].contains("projects.json"), "{toasts:?}");
    }

    /// CP8.3 on a real core: a project with no folder and a glyph, a scratch thread in it, a thread
    /// moved onto it, a folder added later; all of it read back by a restarted core; removing the
    /// project keeps every thread and every folder.
    #[core::prelude::v1::test]
    fn a_folderless_project_holds_threads_across_a_restart() {
        use super::super::data::{IconChoice, ProjectIcon};

        let f = fx();
        f.backend
            .run(&Op::NewProject {
                name: "ideas".into(),
                folders: vec![],
                icon: IconChoice::Glyph("rocket".into()),
            })
            .unwrap();
        let snap = f.backend.snapshot().unwrap();
        let ideas = snap
            .projects
            .iter()
            .find(|p| p.name == "ideas")
            .unwrap()
            .clone();
        assert!(
            ideas.folders.is_empty() && ideas.path.is_none(),
            "{ideas:?}"
        );
        assert_eq!(ideas.icon, Some(ProjectIcon::Glyph("rocket".into())));
        assert_eq!(ideas.kind, ProjectKind::User);

        // A new thread there works in its own scratch folder, inside the data folder.
        let (scratch, _) = f
            .core
            .create_scratch_session(
                NewSession {
                    provider: ProviderConfig {
                        id: "mock".into(),
                        base_url: "http://127.0.0.1:1/v1".into(),
                        api_key: None,
                    },
                    model: "mock".into(),
                    cwd: std::path::PathBuf::new(),
                    title: Some("Brainstorm".into()),
                    seeded: vec![],
                    parent: None,
                },
                Some(&ideas.id),
            )
            .unwrap();
        assert!(std::path::Path::new(&scratch.cwd).is_dir());
        assert!(std::path::Path::new(&scratch.cwd).starts_with(f._data.path()));
        // A thread in a loose folder, moved onto the project: membership only, its folder stays.
        let loose = f.work.path().join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        let moved = session(&f, &loose, "Moved");
        f.backend
            .run(&Op::Move {
                id: moved.clone(),
                project: ideas.id.clone(),
            })
            .unwrap();
        let snap = f.backend.snapshot().unwrap();
        assert_eq!(snap.thread(&scratch.id).unwrap().project, ideas.id);
        assert_eq!(snap.thread(&moved).unwrap().project, ideas.id);
        assert_eq!(
            std::path::Path::new(&snap.thread(&moved).unwrap().cwd),
            loose.as_path()
        );

        // A folder added later, through the edit dialog's op.
        let one = f.work.path().join("one");
        std::fs::create_dir_all(&one).unwrap();
        f.backend
            .run(&Op::EditProject {
                id: ideas.id.clone(),
                name: "ideas".into(),
                folders: vec![one.display().to_string()],
                icon: None,
            })
            .unwrap();

        // A restart: another core on the same folder.
        let config = RuntimeConfig {
            data_dir: f._data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let again = Core::new(config, f._runtime.handle().clone()).unwrap();
        let backend = CoreBackend::new(again.clone());
        let snap = backend.snapshot().unwrap();
        let read = snap.project(&ideas.id).expect("the project");
        assert_eq!(read.folders.len(), 1, "{read:?}");
        assert_eq!(read.icon, Some(ProjectIcon::Glyph("rocket".into())), "kept");
        assert_eq!(snap.thread(&scratch.id).unwrap().project, ideas.id);
        assert_eq!(snap.thread(&moved).unwrap().project, ideas.id);

        // Removing it archives the threads and keeps the folders and the scratch folder.
        backend
            .run(&Op::RemoveProject {
                id: ideas.id.clone(),
            })
            .unwrap();
        let snap = backend.snapshot().unwrap();
        assert!(snap.project(&ideas.id).is_none());
        assert!(snap.thread(&scratch.id).is_none() && snap.thread(&moved).is_none());
        for id in [&scratch.id, &moved] {
            assert!(again.runtime().store().session(id).unwrap().is_some(), "kept");
            again.set_archived(id, false).unwrap();
            let project = backend.snapshot().unwrap().thread(id).unwrap().project.clone();
            assert_eq!(project, NO_PROJECT, "restored under No project");
        }
        assert!(one.is_dir() && loose.is_dir());
        assert!(std::path::Path::new(&scratch.cwd).is_dir());
        assert!(again.project_members().is_empty(), "membership forgotten");
        assert!(again.project_icons().is_empty(), "icon forgotten");
    }

    /// The app's path end to end on a real core: the model (as the sidebar drives it) sends the
    /// edits, they land in the store, and a core opened afterwards on the same folder (a restart)
    /// lists them.
    #[core::prelude::v1::test]
    fn edits_through_the_model_survive_a_restart() {
        use gpui_kit::AppContext as _;

        use crate::model::AppModel;

        let f = fx();
        let one = f.work.path().join("one");
        std::fs::create_dir_all(&one).unwrap();
        let one_s = std::fs::canonicalize(&one)
            .unwrap()
            .display()
            .to_string()
            .trim_start_matches(['\\', '?'])
            .to_string();
        let loose = f.work.path().join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        let a = session(&f, &loose, "Alpha");
        let b = session(&f, &loose, "Bravo");
        let c = session(&f, &loose, "Charlie");
        let d = session(&f, &loose, "Delta\nwith a newline 🚀");

        let mut cx = crate::testing::headless_app();
        let model = cx.update(|cx| cx.new(|_| AppModel::starting()));
        let backend = std::sync::Arc::new(CoreBackend::new(f.core.clone()));
        {
            let model = model.clone();
            cx.update(|cx| model.update(cx, |m, cx| m.connect(backend, cx)));
        }
        let wait = |cx: &mut gpui_kit::HeadlessAppContext| {
            for _ in 0..100 {
                cx.run_until_parked();
                if cx.update(|cx| model.read(cx).pending_edits()) == 0 {
                    cx.run_until_parked();
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    cx.run_until_parked();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("the edits did not finish");
        };
        wait(&mut cx);
        let apply = |cx: &mut gpui_kit::HeadlessAppContext, op: Op| {
            let model = model.clone();
            cx.update(|cx| model.update(cx, |m, cx| m.apply(op, cx)));
        };
        apply(
            &mut cx,
            Op::AddProject {
                folder: one_s,
                name: "one".into(),
            },
        );
        apply(
            &mut cx,
            Op::Rename {
                id: a.clone(),
                title: "Alpha renamed".into(),
            },
        );
        apply(
            &mut cx,
            Op::Pin {
                id: a.clone(),
                pinned: true,
            },
        );
        apply(&mut cx, Op::Archive { id: b.clone() });
        apply(&mut cx, Op::Delete { id: c.clone() });
        wait(&mut cx);
        let project = cx.update(|cx| {
            model
                .read(cx)
                .snapshot()
                .projects
                .iter()
                .find(|p| p.name == "one")
                .map(|p| p.id.clone())
                .expect("the project, re-read with its store id")
        });
        apply(
            &mut cx,
            Op::Move {
                id: d.clone(),
                project: project.clone(),
            },
        );
        wait(&mut cx);
        let listed = cx.update(|cx| model.read(cx).snapshot().clone());
        assert_eq!(listed.thread(&d).unwrap().project, project);
        assert_eq!(
            listed.thread(&d).unwrap().display_title(),
            "Delta with a newline 🚀"
        );
        drop(cx);

        // A restart: another core on the same folder.
        let config = RuntimeConfig {
            data_dir: f._data.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let again = Core::new(config, f._runtime.handle().clone()).unwrap();
        let snap = CoreBackend::new(again.clone()).snapshot().unwrap();
        let alpha = snap.thread(&a).expect("alpha");
        assert_eq!(alpha.title, "Alpha renamed");
        assert!(alpha.pinned);
        assert!(snap.thread(&b).is_none(), "archived");
        assert!(
            again.runtime().store().session(&b).unwrap().is_some(),
            "kept"
        );
        assert!(
            again.runtime().store().session(&c).unwrap().is_none(),
            "deleted"
        );
        assert_eq!(snap.thread(&d).unwrap().project, project);
        assert!(
            snap.projects
                .iter()
                .any(|p| p.name == "one" && p.kind == ProjectKind::User)
        );

        // Removing the project archives its thread and keeps the folder; restored, the thread is
        // under No project and nothing rebuilds the project.
        let backend = CoreBackend::new(again.clone());
        backend
            .run(&Op::RemoveProject { id: project })
            .unwrap();
        assert!(one.is_dir());
        assert!(backend.snapshot().unwrap().thread(&d).is_none());
        again.set_archived(&d, false).unwrap();
        let snap = backend.snapshot().unwrap();
        assert_eq!(snap.thread(&d).unwrap().project, NO_PROJECT);
        assert!(!snap.projects.iter().any(|p| p.name == "one"));
    }

    /// Fills a data folder with a synthetic history for running the app on it
    /// (`ATHENA_NATIVE_SEED=<folder>`: an empty folder of your own such as
    /// `target\native-test-seed`, never the real one): three projects, fifty threads with mixed
    /// titles (emoji, a newline, a very long one, an untitled one), some pinned, some archived,
    /// eight in no project. `cargo test -p athena seed_synthetic -- --ignored --nocapture`.
    #[core::prelude::v1::test]
    #[ignore = "needs ATHENA_NATIVE_SEED"]
    fn seed_synthetic_data_folder() {
        let Some(folder) = std::env::var_os("ATHENA_NATIVE_SEED") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        assert!(
            !folder.join("sessions.db").exists(),
            "seed an empty folder only"
        );
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let config = RuntimeConfig {
            data_dir: folder.clone(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, runtime.handle().clone()).unwrap();
        let backend = CoreBackend::new(core.clone());
        let work = folder.join("work");
        let mut ids = Vec::new();
        for name in ["alpha", "beta-tools", "gamma 2"] {
            let dir = work.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            backend
                .run(&Op::AddProject {
                    folder: dir.display().to_string(),
                    name: name.into(),
                })
                .unwrap();
            for n in 0..14 {
                let title = match n {
                    0 => format!("{name}: very long title {}", "that goes on ".repeat(12)),
                    1 => format!("{name}: two\nlines"),
                    2 => format!("{name}: emoji 🚀✨"),
                    3 => String::new(),
                    _ => format!("{name} thread {n}"),
                };
                ids.push(raw_session(&core, &dir, &title));
            }
        }
        let loose = work.join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        for n in 0..8 {
            ids.push(raw_session(
                &core,
                &loose,
                &format!("No project thread {n}"),
            ));
        }
        // CP8.3: a project with no folder and a glyph, holding a thread in its scratch folder,
        // and an empty one.
        for (name, icon) in [
            (
                "ideas",
                super::super::data::IconChoice::Glyph("rocket".into()),
            ),
            ("notes", super::super::data::IconChoice::Automatic),
        ] {
            backend
                .run(&Op::NewProject {
                    name: name.into(),
                    folders: vec![],
                    icon,
                })
                .unwrap();
        }
        let ideas = backend
            .snapshot()
            .unwrap()
            .projects
            .iter()
            .find(|p| p.name == "ideas")
            .map(|p| p.id.clone())
            .unwrap();
        let (scratch, _) = core
            .create_scratch_session(
                NewSession {
                    provider: ProviderConfig {
                        id: "mock".into(),
                        base_url: "http://127.0.0.1:1/v1".into(),
                        api_key: None,
                    },
                    model: "mock".into(),
                    cwd: std::path::PathBuf::new(),
                    title: Some("Brainstorm the launch".into()),
                    seeded: vec![],
                    parent: None,
                },
                Some(&ideas),
            )
            .unwrap();
        ids.push(scratch.id);
        for id in ids.iter().step_by(9) {
            backend
                .run(&Op::Pin {
                    id: id.clone(),
                    pinned: true,
                })
                .unwrap();
        }
        for id in ids.iter().skip(4).step_by(11) {
            backend.run(&Op::Archive { id: id.clone() }).unwrap();
        }
        let snap = backend.snapshot().unwrap();
        println!(
            "seeded {} threads ({} listed, {} pinned) in {} groups",
            ids.len(),
            snap.threads.len(),
            snap.threads.iter().filter(|t| t.pinned).count(),
            snap.projects.len()
        );
    }

    fn raw_session(core: &std::sync::Arc<Core>, folder: &std::path::Path, title: &str) -> String {
        let (record, _) = core
            .create_session(NewSession {
                provider: ProviderConfig {
                    id: "mock".into(),
                    base_url: "http://127.0.0.1:1/v1".into(),
                    api_key: None,
                },
                model: "mock".into(),
                cwd: folder.to_path_buf(),
                title: (!title.is_empty()).then(|| title.to_string()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    }
}

/// Opens the core on a COPY of a data folder (`ATHENA_NATIVE_COPY=<folder>`, never the real one)
/// and prints what the sidebar would list. `cargo test -p athena real_copy -- --ignored --nocapture`.
#[core::prelude::v1::test]
#[ignore = "needs ATHENA_NATIVE_COPY"]
fn real_copy_lists_projects_and_threads() {
    use crate::model::{Backend, CoreBackend};
    let Some(folder) = std::env::var_os("ATHENA_NATIVE_COPY") else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let config = athena_runtime::RuntimeConfig {
        data_dir: folder.into(),
        ..athena_runtime::RuntimeConfig::for_current_user().unwrap()
    };
    let core = athena_core::Core::new(config, runtime.handle().clone()).unwrap();
    println!(
        "raw sessions: {:?}",
        core.runtime().store().list_sessions(5).map(|v| v.len())
    );
    let snapshot = CoreBackend::new(core).snapshot().unwrap();
    println!(
        "{} projects, {} threads, {} pinned",
        snapshot.projects.len(),
        snapshot.threads.len(),
        snapshot.threads.iter().filter(|t| t.pinned).count()
    );
    for p in &snapshot.projects {
        let n = snapshot
            .threads
            .iter()
            .filter(|t| t.project == p.id)
            .count();
        println!("  {:?} {} ({} threads)", p.kind, p.name, n);
    }
}

// --- running subagents (CP12.4) ------------------------------------------------------------

fn subagent(session: &str, kind: &'static str, id: &str, background: bool) -> athena_core::CoreEvent {
    athena_core::CoreEvent::Subagent {
        session_id: session.into(),
        kind,
        payload: serde_json::json!({"tool_call_id": "d", "subagent_id": id, "background": background}),
    }
}

impl Rig {
    fn event(&mut self, event: athena_core::CoreEvent) {
        let model = self.model.clone();
        self.cx.update(|cx| model.update(cx, |m, cx| m.on_event(event, cx)));
        self.settle();
    }

    /// The number a thread's row shows for its running subagents.
    fn running(&mut self, id: &str) -> Option<String> {
        let layout = self.layout();
        layout.get(&format!("subagents-{id}")).ok().and_then(|e| e.text.clone())
    }
}

#[core::prelude::v1::test]
fn a_row_says_how_many_of_its_subagents_run() {
    let mut rig = rig();
    assert_eq!(rig.running("t1"), None);
    rig.event(subagent("t1", "subagent.start", "sa-0", false));
    rig.event(subagent("t1", "subagent.start", "sa-1", true));
    // Heard twice, it is one.
    rig.event(subagent("t1", "subagent.start", "sa-1", true));
    assert_eq!(rig.running("t1").as_deref(), Some("2"));
    assert_eq!(rig.running("t2"), None);
    let layout = rig.layout();
    layout
        .check()
        .inside("subagents-t1", "thread-t1")
        .apart("title-t1", "subagents-t1")
        .apart("subagents-t1", "slot-t1")
        .assert();
    // A list read again keeps the count.
    let model = rig.model.clone();
    rig.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
    rig.settle();
    assert_eq!(rig.running("t1").as_deref(), Some("2"));
    // Archived it is in no list; back again while they run, it still counts them.
    let whole = fixture::snapshot();
    let mut without = whole.clone();
    without.threads.retain(|t| t.id != "t1");
    for (archived, listed, count) in [(true, without, None), (false, whole, Some("2"))] {
        rig.backend.set_snapshot(listed);
        let model = rig.model.clone();
        rig.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
        rig.settle();
        assert_eq!(rig.running("t1").as_deref(), count, "archived: {archived}");
    }
    // The turn is over: what was not in the background has ended with it.
    rig.event(athena_core::CoreEvent::Idle { session_id: "t1".into() });
    assert_eq!(rig.running("t1").as_deref(), Some("1"));
    rig.event(subagent("t1", "subagent.complete", "sa-1", true));
    assert_eq!(rig.running("t1"), None);
}

/// CP12.5: the turn is over, the thread is not.
#[core::prelude::v1::test]
fn a_row_waits_for_its_subagents_after_the_turn() {
    use athena_core::{CoreEvent, wake::Rest};
    let says = |rig: &mut Rig| {
        let layout = rig.layout();
        layout.get("status-word-t1").ok().and_then(|e| e.text.clone())
    };
    let rest = |rest| CoreEvent::BackgroundRest { session_id: "t1".into(), rest };
    let runs = Rest { running: true, ..Rest::default() };
    let mut rig = rig();
    rig.event(CoreEvent::TurnStarted { session_id: "t1".into(), admission_id: "a".into() });
    rig.event(subagent("t1", "subagent.start", "sa-0", true));
    rig.event(rest(runs));
    assert_eq!(says(&mut rig).as_deref(), Some("Working"), "until it is idle");
    rig.event(CoreEvent::Idle { session_id: "t1".into() });
    assert_eq!(says(&mut rig).as_deref(), Some("Waiting"));
    let layout = rig.layout();
    layout
        .check()
        .inside("status-t1", "thread-t1")
        .apart("title-t1", "subagents-t1")
        .apart("subagents-t1", "status-t1")
        .assert();
    // A list read again keeps it.
    let model = rig.model.clone();
    rig.cx.update(|cx| model.update(cx, |m, cx| m.refresh(cx)));
    rig.settle();
    assert_eq!(says(&mut rig).as_deref(), Some("Waiting"));
    rig.event(subagent("t1", "subagent.complete", "sa-0", true));
    rig.event(rest(Rest::default()));
    assert_ne!(says(&mut rig).as_deref(), Some("Waiting"));
}

/// CP12.7: every state's right-hand mark (a time, a status, a folder's chevron, a hovered row's
/// last button) ends on one edge, at the default and the narrowest width, in folders and pinned,
/// with a long title, a pin and a count of subagents before it.
#[core::prelude::v1::test]
fn times_statuses_chevrons_and_buttons_share_one_right_edge_in_every_state() {
    for width in [256., crate::ui_state::sidebar::MIN] {
        let mut snapshot = fixture::snapshot();
        let long = "An extremely long title that cannot possibly fit in a sidebar row";
        for (ix, thread) in snapshot.threads.iter_mut().enumerate() {
            thread.title = long.into();
            match ix {
                0 => {
                    thread.pinned = true;
                    thread.waiting = true;
                    thread.subagents = 3;
                }
                1 => thread.working = true,
                3 => {
                    thread.waiting = true;
                    thread.subagents = 1;
                }
                _ => {}
            }
        }
        let mut rig = rig_with(snapshot, (width, 720.), ThemeChoice::T3Dark);
        let model = rig.model.clone();
        rig.cx
            .update(|cx| model.update(cx, |m, cx| m.set_failed("t5", true, cx)));
        rig.settle();
        rig.hover("thread-t3");
        let layout = rig.layout();
        let right = |name: &str| layout.bounds(name).right().as_f32();
        let edge = right("chevron-prj_athena");
        for name in [
            "status-t1",
            "status-t2",
            "status-t4",
            "status-t5",
            "chevron-prj_structure",
        ] {
            assert!(
                (right(name) - edge).abs() < 0.6,
                "{width}: {name} ends at {} and the chevron at {edge}",
                right(name)
            );
        }
        // The last button of a hovered row: its icon ends where the times do.
        let button = right("actions-t3/delete") - (control::XS.as_f32() - 14.) / 2.;
        assert!((button - edge).abs() <= 1.5, "{width}: {button} / {edge}");
        // A title is never squeezed to nothing.
        for id in ["t1", "t2", "t4", "t5"] {
            let title = layout.bounds(&format!("title-{id}")).size.width.as_f32();
            assert!(title >= 47.5, "{width}: title-{id} is {title} px");
        }
        // The status word shows beside its icon where there is room, and wraps out of sight
        // (not cut) where there is not: pinned, with a pin and a count, at the narrowest.
        let (status, word) = (layout.bounds("status-t1"), layout.bounds("status-word-t1"));
        if width < 256. {
            assert!(word.top() >= status.bottom(), "{width}: {word:?} / {status:?}");
        } else {
            assert!(word.bottom() <= status.bottom(), "{width}: {word:?} / {status:?}");
        }
    }
}

/// CP12.7 (flaw 35): an empty group says why it is empty, "All threads are pinned" when its threads
/// are above, in Pinned (the old condition never said so).
#[core::prelude::v1::test]
fn an_empty_group_says_whether_its_threads_are_pinned() {
    let mut snapshot = fixture::snapshot();
    for thread in snapshot.threads.iter_mut().filter(|t| t.project == "prj_athena") {
        thread.pinned = true;
    }
    let mut rig = rig_with(snapshot, (256., 900.), ThemeChoice::T3Dark);
    let layout = rig.layout();
    let note = |id: &str| layout.get(&format!("empty-{id}")).unwrap().text.clone();
    assert_eq!(note("prj_athena").as_deref(), Some("All threads are pinned"));
    assert_eq!(note("prj_docs").as_deref(), Some("No threads yet"));
}

/// Flaw 65: a missing name is said under the name field, and the field is marked.
#[core::prelude::v1::test]
fn a_missing_name_is_said_under_its_field_which_is_marked() {
    let story = crate::gallery::all()
        .into_iter()
        .find(|s| s.name == "project-dialog")
        .expect("the dialog's story");
    let index = |name: &str| story.states.iter().position(|s| s.name == name).expect("a state");
    let mut cx = crate::testing::headless_app();
    let mut layout = |state: &str| {
        let window =
            crate::gallery::open_story(&mut cx, story, index(state), ThemeChoice::T3Light);
        crate::testing::layout(&mut cx, window)
    };
    let (empty, refused) = (layout("new"), layout("empty-name"));
    refused.check().inside("dialog-error", "name-section").assert();
    assert!(refused.bounds("dialog-error").top() >= refused.bounds("name-field").bottom());
    let edge = |l: &crate::testing::Layout| l.get("name-field").expect("the field").border;
    assert_ne!(edge(&refused), edge(&empty), "its edge is red");
}
