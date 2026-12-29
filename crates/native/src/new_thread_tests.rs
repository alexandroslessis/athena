//! The new-thread screen's folder and branch (CP12.10), headless, in the whole frame.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, HeadlessAppContext, Window,
    test::{TestEventExt as _, TestWindowExt as _},
};

use crate::{
    keymap,
    model::{
        AppModel, FixtureBackend, Selection,
        fixture::{self, NOW_MS},
    },
    sidebar::data::Op,
    testing::{draw, headless_app, layout, open_window},
    theme::ThemeChoice,
    thread::{
        branch_menu::Entry,
        composer::{
            attach::{Kind, Prepared, Source},
            data::Mode,
        },
        header_data::{DraftPlace, GitState},
        new_thread::{At, NewThreadEvent, ROW_HEIGHT},
    },
    ui_state::UiState,
    workspace::Workspace,
};

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: std::sync::Arc<FixtureBackend>,
    model: Entity<AppModel>,
}

/// The frame on the new-thread screen of `project`, `size` px.
fn rig(project: &str, size: (f32, f32)) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        keymap::bind_all(cx);
    });
    let backend = crate::gallery::new_thread_backend(true);
    let model = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| {
                AppModel::with_snapshot(backend, fixture::snapshot(), cx).with_clock(|| NOW_MS)
            })
        })
    };
    let app = model.clone();
    let handle = open_window(
        &mut cx,
        gpui_kit::size(gpui_kit::px(size.0), gpui_kit::px(size.1)),
        move |window, cx| {
            cx.new(|cx| Workspace::with_model(UiState::default(), None, app, window, cx))
        },
    );
    let mut rig = Rig {
        cx,
        window: handle.into(),
        backend,
        model,
    };
    let project = project.to_string();
    let model = rig.model.clone();
    rig.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread(&project, cx)));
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

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let r = self
            .cx
            .update_window(self.window, |root, window, cx| {
                let ws: Entity<Workspace> = root.downcast().expect("the root is the workspace");
                ws.update(cx, |ws, cx| f(ws, window, cx))
            })
            .expect("update the workspace");
        self.settle();
        r
    }

    fn click(&mut self, name: &'static str) {
        let at = layout(&mut self.cx, self.window).bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
                window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    fn selected(&mut self) -> Selection {
        let model = self.model.clone();
        self.cx.update(|cx| model.read(cx).selected().clone())
    }

    fn has(&mut self, name: &str) -> bool {
        layout(&mut self.cx, self.window).get(name).is_ok()
    }
}

#[core::prelude::v1::test]
fn the_folder_and_the_branch_stand_under_the_message_box() {
    for size in [(1100., 700.), (640., 480.)] {
        let mut rig = rig("prj_structure", size);
        let l = layout(&mut rig.cx, rig.window);
        let (card, row) = (l.bounds("composer"), l.bounds("new-thread-row"));
        assert!(row.top() >= card.bottom(), "{size:?}: under the box");
        assert_eq!(row.size.width, card.size.width, "{size:?}");
        assert_eq!(row.size.height.as_f32(), ROW_HEIGHT);
        let (folder, branch) = (l.bounds("new-thread-folder"), l.bounds("new-thread-branch"));
        assert!(
            folder.right() < branch.left(),
            "{size:?}: folder left, branch right"
        );
        assert!(
            (folder.center().y - branch.center().y).abs().as_f32() < 1.,
            "one line"
        );
        assert!(folder.left() >= row.left() && branch.right() <= row.right());
        // The mode stays in the message box.
        assert!(card.contains(&l.bounds("mode-chip").center()));
    }
}

#[core::prelude::v1::test]
fn no_project_has_a_folder_button_only_and_no_details_button() {
    let mut rig = rig(crate::sidebar::data::NO_PROJECT, (1100., 700.));
    assert!(rig.has("new-thread-folder"));
    assert!(!rig.has("new-thread-branch"));
    assert!(!rig.has("toggle-details"));
}

#[core::prelude::v1::test]
fn the_folder_list_has_every_project_and_no_project_and_takes_the_draft_along() {
    let mut rig = rig("prj_structure", (1100., 700.));
    let names = rig.with(|ws, _, cx| {
        ws.new_thread_row()
            .unwrap()
            .read(cx)
            .projects(cx)
            .into_iter()
            .map(|(_, name)| name)
            .collect::<Vec<_>>()
    });
    assert_eq!(
        names,
        [
            "structure",
            "engine",
            "athena",
            "docs",
            "scratch-repo",
            "No project"
        ]
    );
    rig.click("new-thread-folder");
    assert!(rig.with(|ws, _, cx| ws.new_thread_row().unwrap().read(cx).has_menu()));
    rig.cx
        .update_window(rig.window, |_, window, cx| window.press("escape", cx))
        .unwrap();
    rig.settle();
    // What was typed goes to the picked project.
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.input("fix the build", cx)
        })
        .unwrap();
    rig.settle();
    let row = rig.with(|ws, _, _| ws.new_thread_row().unwrap().clone());
    rig.cx.update(|cx| {
        row.update(cx, |_, cx| {
            cx.emit(NewThreadEvent::Pick("prj_engine".into()))
        })
    });
    rig.settle();
    assert_eq!(rig.selected(), Selection::Draft("prj_engine".into()));
    let typed = rig.with(|ws, _, cx| {
        ws.composer_view()
            .unwrap()
            .read(cx)
            .input()
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(typed, "fix the build");
}

#[core::prelude::v1::test]
fn the_branch_button_opens_the_list_and_a_pick_checks_it_out() {
    let mut rig = rig("prj_structure", (1100., 700.));
    rig.click("new-thread-branch");
    assert_eq!(
        rig.with(|ws, _, cx| ws
            .new_thread_row()
            .unwrap()
            .read(cx)
            .branch_menu()
            .map(|(at, _)| at)),
        Some(At::Row)
    );
    assert!(rig.has("branch-menu"));
    let other = rig.with(|ws, _, cx| {
        let row = ws.new_thread_row().unwrap().read(cx);
        let (_, menu) = row.branch_menu().unwrap();
        let rows = menu.read(cx).rows(cx);
        rows.iter()
            .position(|e| {
                matches!(e, crate::thread::branch_menu::Entry::Branch(b) if !b.current && !b.remote)
            })
            .expect("another local branch")
    });
    rig.with(|ws, _, cx| {
        let row = ws.new_thread_row().unwrap().read(cx);
        let menu = row.branch_menu().unwrap().1.clone();
        menu.update(cx, |menu, cx| menu.activate(other, false, cx));
    });
    let ops = rig.backend.branch_ops();
    assert!(
        ops.iter().any(|op| op.starts_with("switch prj_structure ")),
        "{ops:?}"
    );
    assert!(rig.with(|ws, _, cx| {
        ws.new_thread_row()
            .unwrap()
            .read(cx)
            .branch_menu()
            .is_none()
    }));
}

#[core::prelude::v1::test]
fn the_details_card_opens_from_its_button_only() {
    let mut rig = rig("prj_structure", (1500., 800.));
    // Room beside the text, and still not shown by itself.
    assert!(!rig.has("thread-details"));
    rig.click("toggle-details");
    let l = layout(&mut rig.cx, rig.window);
    let card = l.bounds("thread-details");
    for part in ["details-open", "draft-branch", "details-changes"] {
        assert!(card.contains(&l.bounds(part).center()), "{part}");
    }
    assert_eq!(card.size.width.as_f32(), crate::thread::details::WIDTH);
    // It stays where there is room, and Esc closes it.
    rig.settle();
    assert!(rig.has("thread-details"));
    rig.cx
        .update_window(rig.window, |_, window, cx| window.press("escape", cx))
        .unwrap();
    rig.settle();
    assert!(!rig.has("thread-details"));
}

/// What stands beside the text is part of the same message: a folder pick keeps it (it was lost,
/// with the mode, when the composer was made anew for the other project).
#[core::prelude::v1::test]
fn a_folder_pick_keeps_the_attachments_the_mode_and_the_effort() {
    let mut rig = rig("prj_structure", (1100., 700.));
    let composer = |rig: &mut Rig| {
        let model = rig.model.clone();
        rig.cx.update(|cx| model.read(cx).composer().unwrap().clone())
    };
    let first = composer(&mut rig);
    let mode = Mode::ALL
        .into_iter()
        .find(|m| *m != rig.cx.update(|cx| first.read(cx).controls().mode))
        .unwrap();
    rig.cx.update(|cx| {
        first.update(cx, |c, cx| {
            c.seed_attachments(vec![notes()], cx);
            c.pick_mode(mode, cx);
            c.pick_effort(Some("high"), cx);
        })
    });
    rig.settle();
    let row = rig.with(|ws, _, _| ws.new_thread_row().unwrap().clone());
    rig.cx.update(|cx| {
        row.update(cx, |_, cx| {
            cx.emit(NewThreadEvent::Pick("prj_engine".into()))
        })
    });
    rig.settle();
    let second = composer(&mut rig);
    assert_ne!(first, second, "a composer of the other project");
    rig.cx.update(|cx| {
        let c = second.read(cx);
        assert_eq!(c.attachments().len(), 1);
        assert_eq!(c.attachments()[0].name, "notes.txt");
        assert_eq!(c.controls().mode, mode);
        assert_eq!(c.controls().effort, "high");
        assert_eq!(c.picks().mode, Some(mode));
    });
}

#[core::prelude::v1::test]
fn send_waits_while_the_folder_is_checked_out() {
    let mut rig = rig("prj_structure", (1100., 700.));
    rig.click("new-thread-branch");
    let (menu, composer) = rig.with(|ws, _, cx| {
        let row = ws.new_thread_row().unwrap().read(cx);
        let menu = row.branch_menu().unwrap().1.clone();
        (menu, ws.composer_view().unwrap().read(cx).model().clone())
    });
    let other = rig.cx.update(|cx| {
        menu.read(cx)
            .rows(cx)
            .iter()
            .position(|e| matches!(e, Entry::Branch(b) if !b.current && !b.remote))
            .expect("another local branch")
    });
    // The checkout is asked for and has not run yet.
    rig.cx
        .update_window(rig.window, |_, _, cx| {
            menu.update(cx, |menu, cx| menu.activate(other, false, cx))
        })
        .unwrap();
    rig.cx.update(|cx| {
        assert!(composer.read(cx).held());
        composer.update(cx, |c, cx| c.send("go", false, cx));
        assert!(!composer.read(cx).sending(), "nothing left while held");
    });
    // Left for a thread and back before git has answered: the new box holds Send too.
    let model = rig.model.clone();
    rig.cx
        .update(|cx| model.update(cx, |m, cx| m.open("t1", cx)));
    draw(&mut rig.cx, rig.window);
    rig.cx
        .update(|cx| model.update(cx, |m, cx| m.new_thread("prj_structure", cx)));
    draw(&mut rig.cx, rig.window);
    let back = rig
        .cx
        .update(|cx| model.read(cx).composer().cloned())
        .expect("the message box");
    assert!(rig.cx.update(|cx| back.read(cx).held()), "held again");
    rig.settle();
    assert!(!rig.cx.update(|cx| back.read(cx).held()));
    assert!(!rig.cx.update(|cx| composer.read(cx).held()) || composer != back);
}

#[core::prelude::v1::test]
fn a_changed_project_folder_is_read_again() {
    let mut rig = rig("prj_structure", (1100., 700.));
    rig.backend.set_draft_place(
        "prj_structure",
        DraftPlace {
            folder: Some(r"C:\work\moved".into()),
            git: GitState::NoRepo,
        },
    );
    let model = rig.model.clone();
    rig.cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.apply(
                Op::EditProject {
                    id: "prj_structure".into(),
                    name: "structure".into(),
                    folders: vec![r"C:\work\moved".into()],
                    icon: None,
                },
                cx,
            )
        })
    });
    rig.settle();
    let folder = rig.with(|ws, _, cx| {
        let row = ws.new_thread_row().unwrap().read(cx);
        row.place().and_then(|p| p.folder.clone())
    });
    assert_eq!(folder.as_deref(), Some(r"C:\work\moved"));
    assert!(!rig.has("new-thread-branch"), "no repository there");
}

fn notes() -> Prepared {
    Prepared {
        name: "notes.txt".into(),
        size: 3,
        kind: Kind::File,
        source: Source::Bytes {
            data: std::sync::Arc::new(vec![1, 2, 3]),
            mime: "text/plain".into(),
        },
        thumb: None,
        key: "notes".into(),
    }
}
