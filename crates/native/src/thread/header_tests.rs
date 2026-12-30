//! The thread header, headless with real text: where it sits in the title bar at three window
//! sizes (sidebar open and collapsed) with names and paths far too long, the chips that leave when
//! there is no room, renaming in place (commit, cancel, empty, unchanged, and that it is the
//! sidebar's rename), the toggles and their shortcuts, the actions menu's entries and what each
//! does at the backend, the git state read in the background (at open, at the end of a turn, when
//! stale, never per frame) and `git_state` against real repositories, and a real core's
//! `header_info` and `export`.

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, HeadlessAppContext, InputEvent as _,
    MouseButton, MouseDownEvent, MouseUpEvent, Window, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};
use athena_core::{CoreEvent, export::Format};
use athena_testdir::tempdir;

use super::data::HistoryItem;
use super::header::ThreadHeader;
use super::header_data::{
    Chips, GitState, GitSummary, HeaderInfo, MenuAction, MenuEntry, menu_entries, title_min_width,
};
use super::model::ThreadModel;
use super::recording::Recorded;
use crate::design::toast;
use crate::model::{
    AppModel, FixtureBackend, Selection,
    fixture::{self, NOW_MS},
};
use crate::sidebar::data::{Op, Snapshot};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::{DesignTheme as _, ThemeChoice};
use crate::ui_state::UiState;
use crate::workspace::Workspace;

const SMALL: (f32, f32) = (640., 480.);
const MEDIUM: (f32, f32) = (1100., 700.);
const LARGE: (f32, f32) = (1920., 1080.);

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    backend: Arc<FixtureBackend>,
    app: Entity<AppModel>,
    workspace: Entity<Workspace>,
}

/// A workspace over the fixture with thread `t1` ("halo", project "structure", branch "master")
/// open, answered once (so it has something to branch from and export).
fn rig(window: (f32, f32), sidebar_open: bool) -> Rig {
    rig_with(window, sidebar_open, |_, _| {})
}

/// The header's tests run with the details card off: the branch is a chip in the bar then (with the
/// card on screen it is the card's, see the section on the card below).
fn rig_with(
    window: (f32, f32),
    sidebar_open: bool,
    tweak: impl FnOnce(&mut Snapshot, &FixtureBackend),
) -> Rig {
    rig_full(window, sidebar_open, Some(false), tweak)
}

fn rig_full(
    window: (f32, f32),
    sidebar_open: bool,
    details: Option<bool>,
    tweak: impl FnOnce(&mut Snapshot, &FixtureBackend),
) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
        super::header::bind(cx);
        super::branch_menu::bind(cx);
        super::python_menu::bind(cx);
        super::item_menu::bind(cx);
        crate::workspace::bind(cx);
    });
    let mut snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let mut items = fixture::history("t1");
    items.push(HistoryItem::TurnFooter {
        files: Vec::new(),
        user_row: Some(1),
        last_row: Some(2),
        broken: false,
    });
    backend.set_history("t1", items);
    tweak(&mut snapshot, &backend);
    backend.set_snapshot(snapshot.clone());
    let app = {
        let backend = backend.clone();
        cx.update(|cx| {
            cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| NOW_MS))
        })
    };
    let root = app.clone();
    let mut state = UiState::default();
    state.sidebar.open = sidebar_open;
    state.details = details;
    // In a Kit root, as in the app: the menu the title opens is one of its layers.
    let mut made = None;
    let slot = &mut made;
    let handle = open_window(&mut cx, size(px(window.0), px(window.1)), |window, cx| {
        let workspace = cx.new(|cx| Workspace::with_model(state, None, root, window, cx));
        *slot = Some(workspace.clone());
        cx.new(|cx| gpui_kit::component::Root::new(workspace, window, cx))
    });
    let workspace = made.expect("the workspace");
    let mut rig = Rig {
        cx,
        window: handle.into(),
        backend,
        app,
        workspace,
    };
    rig.focus_frame();
    rig.open("t1");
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

    fn focus_frame(&mut self) {
        let ws = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.focus(window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn open(&mut self, id: &str) {
        let app = self.app.clone();
        self.cx.update(|cx| app.update(cx, |m, cx| m.open(id, cx)));
        self.settle();
    }

    fn header_entity(&mut self) -> Entity<ThreadHeader> {
        let ws = self.workspace.clone();
        self.cx
            .update(|cx| ws.read(cx).thread_header().cloned())
            .expect("a header")
    }

    fn thread(&mut self) -> Entity<ThreadModel> {
        let header = self.header_entity();
        self.cx.update(|cx| header.read(cx).thread().clone())
    }

    fn header<R>(
        &mut self,
        f: impl FnOnce(&mut ThreadHeader, &mut Window, &mut Context<ThreadHeader>) -> R,
    ) -> R {
        let header = self.header_entity();
        let r = self
            .cx
            .update_window(self.window, |_, window, cx| {
                header.update(cx, |h, cx| f(h, window, cx))
            })
            .unwrap();
        self.settle();
        r
    }

    fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.input(text, cx))
            .unwrap();
        self.settle();
    }

    fn click(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    fn hover(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| window.pointer_move(at, None, cx))
            .unwrap();
        self.settle();
    }

    fn menu_open(&mut self) -> bool {
        self.cx
            .update_window(self.window, |_, window, cx| crate::menu::is_open(window, cx))
            .unwrap()
    }

    /// Tabs until the keyboard is on the title.
    fn focus_title(&mut self) {
        for _ in 0..40 {
            self.press("tab");
            if self.title_focused() {
                return;
            }
        }
        panic!("Tab never reached the title");
    }

    fn title_focused(&mut self) -> bool {
        self.layout().get("header-title").unwrap().focused == Some(true)
    }

    fn double_click(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        // The test helpers always say "one click": the second press says two. A frame is drawn
        // between the clicks, as in the app, so what the first one opened is on the screen.
        for click_count in 1..=2 {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.pointer_move(at, None, cx);
                    window.dispatch_event(
                        MouseDownEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: window.modifiers(),
                            click_count,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    window.dispatch_event(
                        MouseUpEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: window.modifiers(),
                            click_count,
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .unwrap();
            self.settle();
        }
    }

    fn ops(&self) -> Vec<Op> {
        self.backend.ops()
    }

    fn title(&mut self) -> String {
        let app = self.app.clone();
        self.cx.update(|cx| {
            app.read(cx)
                .snapshot()
                .thread("t1")
                .map(|t| t.title.clone())
                .unwrap_or_default()
        })
    }

    fn selected(&mut self) -> Selection {
        let app = self.app.clone();
        self.cx.update(|cx| app.read(cx).selected().clone())
    }

    fn state<R>(&mut self, f: impl FnOnce(&UiState) -> R) -> R {
        let ws = self.workspace.clone();
        self.cx.update(|cx| f(ws.read(cx).state()))
    }

    fn toasts(&mut self) -> Vec<(toast::Kind, String)> {
        let ws = self.workspace.clone();
        self.cx.update(|cx| {
            ws.read(cx)
                .toasts()
                .visible()
                .iter()
                .map(|t| (t.spec.kind, t.spec.title.clone()))
                .collect()
        })
    }
}

fn repo(
    branch: &str,
    ahead: i64,
    behind: i64,
    changed: usize,
    added: u64,
    removed: u64,
) -> GitState {
    GitState::Repo(GitSummary {
        branch: Some(branch.to_string()),
        ahead,
        behind,
        changed,
        unstaged: changed,
        added,
        removed,
        ..GitSummary::default()
    })
}

fn info(git: GitState) -> HeaderInfo {
    HeaderInfo {
        cwd: r"C:\work\structure".into(),
        archived: false,
        git,
        agent: None,
    }
}

// --- placement ---------------------------------------------------------------------------------

/// The header is the title bar's middle at every window size with the sidebar open or collapsed:
/// the project, a slash and the title on one row inside the bar, before the toggles and the caption
/// buttons, with the drag zone keeping its 24 px.
#[core::prelude::v1::test]
fn the_header_sits_in_the_title_bar_at_three_sizes_with_the_sidebar_open_or_collapsed() {
    for window in [SMALL, MEDIUM, LARGE] {
        for sidebar in [true, false] {
            let ctx = format!("{window:?} sidebar {sidebar}");
            let mut rig = rig(window, sidebar);
            let l = rig.layout();
            // The smallest window with the sidebar open leaves no room for the project.
            let crumb = !(window == SMALL && sidebar);
            assert_eq!(l.get("header-project").is_ok(), crumb, "{ctx}");
            let mut check = l.check();
            if crumb {
                check
                    .same_row("header-project", "header-title")
                    .same_row("header-project", "header-sep");
            }
            check
                .inside("thread-header", "titlebar")
                .no_overflow("thread-header")
                .same_row("header-title", "panel-toggles")
                .same_row("header-title", "caption-buttons")
                .inside("panel-toggles", "titlebar")
                .inside("caption-buttons", "titlebar");
            check.assert();
            assert_eq!(l.bounds("titlebar").size.height.as_f32(), 40., "{ctx}");
            // Left to right: project, slash, title (and its menu), drag zone, toggles, caption.
            let b = |name: &str| l.bounds(name);
            if crumb {
                assert!(
                    b("header-project").right() <= b("header-sep").left(),
                    "{ctx}"
                );
                assert!(b("header-sep").right() <= b("header-title").left(), "{ctx}");
            }
            assert!(
                b("header-title-text").right() <= b("header-title-chevron").left() + px(0.5),
                "{ctx}"
            );
            assert!(
                b("header-title-chevron").right() <= b("header-title").right() + px(0.5),
                "{ctx}"
            );
            assert!(
                b("thread-header").right() <= b("drag").left() + px(0.5),
                "{ctx}"
            );
            assert!(
                b("drag").right() <= b("panel-toggles").left() + px(0.5),
                "{ctx}"
            );
            assert!(
                b("drag").size.width.as_f32() >= crate::titlebar::DRAG_MIN - 0.5,
                "{ctx}"
            );
            assert!(
                b("panel-toggles").right() <= b("caption-buttons").left() + px(0.5),
                "{ctx}"
            );
            // The thread's title is not also printed as the drag zone's text.
            assert!(l.get("drag/title").is_err(), "{ctx}");
            // The collapsed sidebar's toggle is before the header.
            if !sidebar {
                assert!(
                    b("toggle-sidebar").right() <= b("thread-header").left() + px(0.5),
                    "{ctx}"
                );
            }
        }
    }
}

/// CP10.9: with a thread open the title bar's right side is Settings, Usage, a thin divider, then
/// the three toggles (details first), at every width down to the smallest: the block is as wide as
/// the frame budgets, nothing overlaps, and the thread's title (long here) gives way before any of
/// them: it is cut with an ellipsis, the buttons are whole.
#[core::prelude::v1::test]
fn settings_and_usage_sit_before_the_toggles_and_the_title_gives_way_first() {
    let long = "an extremely long name that goes on and on ".repeat(8);
    let widths = [SMALL, (760., 600.), (900., 600.), MEDIUM, LARGE];
    // At its default width, closed and, in the smallest window, dragged wider (where the header
    // runs short of room).
    let mut cases = Vec::new();
    for window in widths {
        cases.extend([(window, true, None), (window, false, None)]);
    }
    cases.push((SMALL, true, Some(300.)));
    for (window, sidebar, dragged) in cases {
        let ctx = format!("{window:?} sidebar {sidebar} {dragged:?}");
        let long = long.clone();
        let mut rig = rig_with(window, sidebar, move |snapshot, _| {
            snapshot.threads[0].title = long.clone();
        });
        if let Some(width) = dragged {
            let ws = rig.workspace.clone();
            rig.cx.update(|cx| {
                ws.update(cx, |ws, cx| {
                    let at = gpui_kit::point(px(width), px(100.));
                    ws.drag_border(crate::workspace::Pane::Sidebar, at, size(px(window.0), px(window.1)), cx)
                })
            });
            rig.settle();
        }
        let l = rig.layout();
        let mut check = l.check();
        check
            .inside("panel-toggles", "titlebar")
            .inside("open-settings", "panel-toggles")
            .inside("toggles-divider", "panel-toggles")
            .inside("toggle-details", "panel-toggles")
            .same_row("open-settings", "header-title")
            .same_row("toggles-divider", "toggle-details");
        check.assert();
        let b = |name: &str| l.bounds(name);
        // A header left with under HEADER_NEEDS drops Usage (the smallest window with a wider
        // sidebar; CP11.6 gave the drawer toggle's room back), keeping Settings.
        let compact = l.get("open-usage").is_err();
        assert_eq!(
            compact,
            dragged.is_some(),
            "{ctx}: Usage goes only when the header would be left with too little"
        );
        // ... and the project crumb is gone with the sidebar open in the smallest window: the
        // title has its room.
        assert_eq!(l.get("header-project").is_err(), window == SMALL && sidebar, "{ctx}");
        let mut order = vec!["open-settings", "open-usage", "toggles-divider", "toggle-details", "toggle-right"];
        order.retain(|name| !(compact && *name == "open-usage"));
        for pair in order.windows(2) {
            assert!(
                b(pair[0]).right() <= b(pair[1]).left(),
                "{ctx}: {} overlaps {}",
                pair[0],
                pair[1]
            );
        }
        assert_eq!(
            b("panel-toggles").size.width.as_f32(),
            crate::workspace::TOGGLES_WIDTH + crate::workspace::DETAILS_TOGGLE_WIDTH
                - if compact { crate::workspace::USAGE_BUTTON_WIDTH } else { 0. },
            "{ctx}: the frame budgets this much for the block"
        );
        assert!(
            b("thread-header").right() <= b("open-settings").left() + px(0.5),
            "{ctx}: the header ends before Settings"
        );
        assert!(
            b("panel-toggles").right() <= b("caption-buttons").left() + px(0.5),
            "{ctx}"
        );
        let title = l.get("header-title-text").unwrap();
        assert!(
            title.text_width.unwrap() > title.bounds.size.width,
            "{ctx}: the title is cut, not the buttons"
        );
    }
}
/// A title of 300 characters, a project name and a branch just as long, a folder deeper than the
/// window: nothing leaves the bar, the toggles stay clear, the title keeps its 40 px, the drag zone
/// its 24.
#[core::prelude::v1::test]
fn very_long_titles_names_and_branches_never_overflow() {
    let long = "an extremely long name that goes on and on ".repeat(8);
    let branch = format!("feature/{}", "very-long-branch-name-".repeat(10));
    // The three sizes, and the widths where the chips come in (the tightest fits).
    let widths = [
        SMALL,
        (760., 600.),
        (820., 600.),
        (900., 600.),
        (1000., 600.),
        MEDIUM,
        LARGE,
    ];
    for window in widths {
        for sidebar in [true, false] {
            let ctx = format!("{window:?} sidebar {sidebar}");
            let (long, branch) = (long.clone(), branch.clone());
            let mut rig = rig_with(window, sidebar, |snapshot, backend| {
                snapshot.threads[0].title = long.clone();
                snapshot.projects[0].name = long.clone();
                backend.set_header(
                    "t1",
                    HeaderInfo {
                        cwd: format!(r"C:\work\{}", "deeply\\nested\\".repeat(30)),
                        ..info(repo(&branch, 12, 345, 7, 123_456, 7_890))
                    },
                );
            });
            let l = rig.layout();
            let mut check = l.check();
            check
                .inside("thread-header", "titlebar")
                .no_overflow("thread-header")
                .inside("header-title", "thread-header");
            if l.get("header-project").is_ok() {
                check
                    .same_row("header-project", "header-title")
                    .inside("header-project", "thread-header");
            }
            if l.get("header-git").is_ok() {
                check.inside("header-git", "thread-header");
                check.same_row("header-git", "header-title");
            }
            check.assert();
            let b = |name: &str| l.bounds(name);
            assert!(
                b("thread-header").right() <= b("panel-toggles").left() + px(0.5),
                "{ctx}"
            );
            assert!(
                b("header-title-wrap").size.width.as_f32() >= 40. - 0.5,
                "{ctx}: the title and its menu keep 40 px"
            );
            // The title keeps a readable share (CP4.3 review: it was a bare "..." beside a long
            // project name).
            let shown = Chips {
                git: l.get("header-git").is_ok(),
            };
            // The room the frame told the header (its estimate of the bar's free width).
            let header = rig.header_entity();
            let room = rig.cx.update(|cx| header.read(cx).room());
            let claim = title_min_width(&long, room - shown.reserved());
            assert!(
                b("header-title-wrap").size.width.as_f32() >= claim - 0.5,
                "{ctx}: the title keeps its claim of {claim} in {room}"
            );
            assert!(claim >= 60. || room < 400., "{ctx}: {claim} in {room}");

            // 180 px for the monogram and the name, as before, and 4 px of hover ground each side.
            assert!(
                l.get("header-project").map_or(true, |p| p.bounds.size.width.as_f32() <= 188.5),
                "{ctx}"
            );
            assert!(
                b("drag").size.width.as_f32() >= crate::titlebar::DRAG_MIN - 0.5,
                "{ctx}"
            );
            // The 300-character title shows an ellipsis, not the whole: the text needs more
            // than the room it was given.
            let title = l.get("header-title-text").unwrap();
            assert!(
                title.text_width.unwrap() > title.bounds.size.width,
                "{ctx}: the long title is cut with an ellipsis"
            );
        }
    }
}

/// The git chip leaves when the room is short, and the title bar never names the model (CP12.7:
/// the message box does).
#[core::prelude::v1::test]
fn the_git_chip_comes_and_goes_with_the_room() {
    let mut small = rig(SMALL, true);
    let l = small.layout();
    assert!(l.get("header-git").is_err());
    for window in [(1040., 600.), (1200., 700.), (1600., 900.)] {
        let mut roomy = rig(window, true);
        let l = roomy.layout();
        assert!(l.get("header-git").is_ok(), "{window:?}");
        assert!(l.get("header-model").is_err(), "{window:?}: the model is in the composer");
        let mut check = l.check();
        check
            .same_row("header-title", "header-git")
            .inside("header-git", "thread-header");
        check.assert();
    }
}

// --- the git chip -------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_git_chip_shows_branch_arrows_and_counts_or_nothing_without_a_repository() {
    let cases: Vec<(&str, GitState, bool)> = vec![
        ("clean", repo("main", 0, 0, 0, 0, 0), true),
        ("dirty", repo("main", 2, 1, 4, 6770, 3), true),
        (
            "detached",
            GitState::Repo(GitSummary {
                detached: true,
                ..GitSummary::default()
            }),
            true,
        ),
        ("no repo", GitState::NoRepo, false),
        ("no folder", GitState::NoFolder, true),
    ];
    for (name, git, shown) in cases {
        let mut rig = rig_with(MEDIUM, true, |_, backend| {
            backend.set_header("t1", info(git.clone()))
        });
        let l = rig.layout();
        assert_eq!(l.get("header-git").is_ok(), shown, "{name}");
        if shown {
            l.check().inside("header-git", "thread-header").assert();
        }
        match name {
            "clean" => {
                assert!(
                    l.get("changes").is_err() && l.get("sync").is_err(),
                    "{name}"
                );
            }
            "dirty" => {
                assert!(l.get("changes").is_ok() && l.get("sync").is_ok(), "{name}");
                let (added, removed) = (l.bounds("added"), l.bounds("removed"));
                assert!(added.right() <= removed.left() + px(0.5), "{name}");
            }
            _ => {}
        }
    }
}

/// The colours: additions green, removals red.
#[core::prelude::v1::test]
fn the_change_counts_use_the_success_and_error_colours() {
    use crate::theme::DesignTheme as _;
    let mut rig = rig_with(MEDIUM, true, |_, b| {
        b.set_header("t1", info(repo("main", 0, 0, 2, 10, 2)))
    });
    let palette = rig.cx.update(|cx| cx.design_theme().palette);
    let l = rig.layout();
    let mut check = l.check();
    check
        .text_color("added", palette.success_foreground.hsla())
        .text_color("removed", palette.error_foreground.hsla());
    check.assert();
}

#[core::prelude::v1::test]
fn a_checkout_made_elsewhere_reads_the_header_again() {
    // The repository's git folder, as the backend names it: only its `HEAD` matters.
    let dir = athena_testdir::tempdir().unwrap();
    let git_dir = dir.path().to_path_buf();
    let mut rig = rig_with(MEDIUM, true, |_, b| {
        b.set_header("t1", info(repo("main", 0, 0, 2, 10, 2)));
        b.set_checkout(
            "t1",
            Some(athena_core::git::Checkout {
                head: athena_core::git::Head::Branch("main".into()),
                git_dir: git_dir.clone(),
            }),
        );
    });
    rig.settle();
    assert_eq!(rig.backend.checkout_reads(), 1, "the git folder is asked once");
    let reads = rig.backend.header_reads();
    rig.backend
        .set_header("t1", info(repo("other", 0, 0, 2, 10, 2)));
    std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/other\n").unwrap();
    // The operating system tells the watcher on its own thread: wait for it, then for the writes
    // of the checkout to settle.
    rig.cx.allow_parking();
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        rig.cx
            .advance_clock(std::time::Duration::from_millis(200));
        rig.settle();
        if rig.backend.header_reads() > reads {
            break;
        }
    }
    assert!(rig.backend.header_reads() > reads, "HEAD changed");
    assert_eq!(rig.backend.checkout_reads(), 1, "the same folder is not asked again");
}

// --- the header's data is read in the background -------------------------------------------------

#[core::prelude::v1::test]
fn the_header_is_read_when_the_thread_opens_and_when_a_turn_ends_never_per_frame() {
    let mut rig = rig(MEDIUM, true);
    assert_eq!(
        rig.backend.header_reads(),
        1,
        "once, when the thread opened"
    );
    // Many frames and redraws: no more reads.
    for _ in 0..30 {
        draw(&mut rig.cx, rig.window);
    }
    rig.settle();
    assert_eq!(rig.backend.header_reads(), 1, "drawing never reads");
    // A turn runs: deltas read nothing.
    let before = rig.backend.header_reads();
    rig.backend.emit(CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: "a".into(),
    });
    rig.backend.emit(CoreEvent::TextDelta {
        session_id: "t1".into(),
        text: "done".into(),
    });
    rig.settle();
    assert_eq!(rig.backend.header_reads(), before, "deltas read nothing");
    // The turn ends: the git state may have changed.
    rig.backend
        .set_header("t1", info(repo("after-turn", 0, 0, 1, 1, 0)));
    rig.backend.emit(
        Recorded::TurnEnded {
            outcome: "complete".into(),
            error: None,
            text: String::new(),
            user_row: None,
            last_row: None,
            failure: None,
        }
        .to_core("t1"),
    );
    rig.settle();
    assert_eq!(
        rig.backend.header_reads(),
        before + 1,
        "a turn's end reads once"
    );
    let thread = rig.thread();
    let branch = rig.cx.update(|cx| {
        thread.read(cx).header().and_then(|h| match &h.git {
            GitState::Repo(g) => g.branch.clone(),
            _ => None,
        })
    });
    assert_eq!(branch.as_deref(), Some("after-turn"));
}

#[core::prelude::v1::test]
fn coming_to_the_front_reads_again_only_when_the_last_read_is_old() {
    let mut rig = rig(MEDIUM, true);
    let thread = rig.thread();
    let reads = rig.backend.header_reads();
    // Just read: the window coming forward again does nothing.
    rig.cx
        .update(|cx| thread.update(cx, |t, cx| t.refresh_header_if_stale(cx)));
    rig.settle();
    assert_eq!(rig.backend.header_reads(), reads, "fresh");
    // An old read (the staleness lowered to nothing): it reads.
    rig.cx.update(|cx| {
        thread.update(cx, |t, cx| {
            t.set_header_stale(std::time::Duration::ZERO);
            t.refresh_header_if_stale(cx)
        })
    });
    rig.settle();
    assert_eq!(rig.backend.header_reads(), reads + 1, "stale");
    // Requests made while one runs coalesce into one more.
    rig.cx.update(|cx| {
        thread.update(cx, |t, cx| {
            t.refresh_header(cx);
            t.refresh_header(cx);
            t.refresh_header(cx);
        })
    });
    rig.settle();
    assert_eq!(
        rig.backend.header_reads(),
        reads + 3,
        "a running read plus one more"
    );
}

#[core::prelude::v1::test]
fn a_thread_whose_details_cannot_be_read_still_has_its_title_and_menu() {
    let mut rig = rig(MEDIUM, true);
    // The backend no longer knows the thread; the list (the app model's) still has it.
    rig.backend.update(|s| s.threads.retain(|t| t.id != "t1"));
    let thread = rig.thread();
    rig.cx
        .update(|cx| thread.update(cx, |t, cx| t.refresh_header(cx)));
    rig.settle();
    let error = rig
        .cx
        .update(|cx| thread.read(cx).header_error().map(str::to_string));
    assert_eq!(error.as_deref(), Some("That thread no longer exists."));
    let l = rig.layout();
    assert!(l.get("header-title").is_ok() && l.get("header-title-chevron").is_ok());
    l.check().inside("thread-header", "titlebar").assert();
}

// --- renaming ------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn a_double_click_on_the_title_opens_the_field_and_enter_renames_like_the_sidebar() {
    let mut rig = rig(MEDIUM, true);
    rig.double_click("header-title");
    assert!(rig.header(|h, _, _| h.renaming()));
    assert!(!rig.menu_open(), "the second click took the first one's menu down");
    let l = rig.layout();
    assert!(l.get("header-title-field").is_ok() && l.get("header-title").is_err());
    l.check()
        .inside("header-title-field", "thread-header")
        .same_row("header-title-field", "header-project")
        // Flaw 8 of Phase 12: the field's text, which Kit centres in its input, was lower than
        // the text beside it.
        .same_row("header-title-input", "project-name")
        .assert();
    rig.press("ctrl-a");
    rig.type_text("Shiny new name");
    rig.press("enter");
    // The same operation the sidebar's rename sends.
    assert_eq!(
        rig.ops(),
        vec![Op::Rename {
            id: "t1".into(),
            title: "Shiny new name".into()
        }]
    );
    assert_eq!(rig.title(), "Shiny new name");
    assert!(!rig.header(|h, _, _| h.renaming()));
    let l = rig.layout();
    assert!(l.get("header-title").is_ok() && l.get("header-title-field").is_err());
}

#[core::prelude::v1::test]
fn escape_cancels_an_empty_title_is_refused_and_an_unchanged_one_does_nothing() {
    let mut rig = rig(MEDIUM, true);
    // Escape: the old title stays, nothing is sent.
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("ctrl-a");
    rig.type_text("Dropped");
    rig.press("escape");
    assert!(rig.ops().is_empty());
    assert_eq!(rig.title(), "halo");
    assert!(!rig.header(|h, _, _| h.renaming()));
    assert!(rig.toasts().is_empty());

    // Unchanged (Enter on the old title): nothing.
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("enter");
    assert!(rig.ops().is_empty() && rig.toasts().is_empty());

    // Blanks: refused with a warning, the title stays.
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("ctrl-a");
    rig.type_text("   ");
    rig.press("enter");
    assert!(rig.ops().is_empty());
    assert_eq!(rig.title(), "halo");
    assert_eq!(
        rig.toasts(),
        vec![(
            toast::Kind::Warning,
            "Thread title cannot be empty".to_string()
        )]
    );

    // Spaces around a real change are trimmed.
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("ctrl-a");
    rig.type_text("  Trimmed  ");
    rig.press("enter");
    assert_eq!(
        rig.ops(),
        vec![Op::Rename {
            id: "t1".into(),
            title: "Trimmed".into()
        }]
    );
}

#[core::prelude::v1::test]
fn a_rename_that_the_backend_refuses_comes_back_as_the_old_title_with_a_toast() {
    let mut rig = rig(MEDIUM, true);
    rig.backend.fail_with(Some("disk full"));
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("ctrl-a");
    rig.type_text("Nope");
    rig.press("enter");
    assert_eq!(rig.ops().len(), 1, "it was tried");
    assert_eq!(rig.title(), "halo", "the list went back");
    assert!(
        rig.toasts()
            .iter()
            .any(|(k, t)| *k == toast::Kind::Error && t == "Could not rename the thread")
    );
}

#[core::prelude::v1::test]
fn the_title_in_the_sidebar_follows_the_headers_rename() {
    let mut rig = rig(MEDIUM, true);
    rig.header(|h, window, cx| h.start_rename(window, cx));
    rig.press("ctrl-a");
    rig.type_text("One name");
    rig.press("enter");
    assert_eq!(rig.title(), "One name");
    let l = rig.layout();
    assert!(l.get("title-t1").is_ok() && l.get("header-title").is_ok());
}

// --- the toggles ---------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_toggles_work_the_panel_and_their_tooltips_name_the_shortcuts() {
    assert_eq!(
        crate::keymap::tooltip("rightPanel.toggle", "Toggle right panel"),
        "Toggle right panel (Ctrl+Alt+B)"
    );
    assert_eq!(
        crate::keymap::tooltip("sidebar.toggle", "Toggle sidebar"),
        "Toggle sidebar (Ctrl+B)"
    );
    // A command with no shortcut has the text alone; an unknown one too.
    assert_eq!(
        crate::keymap::tooltip("no.such.command", "Nothing"),
        "Nothing"
    );
    let mut rig = rig(MEDIUM, true);
    assert!(!rig.state(|s| s.right_panel.open));
    assert!(rig.layout().get("toggle-drawer").is_err());
    rig.click("toggle-right");
    assert!(rig.state(|s| s.right_panel.open));
    assert!(rig.layout().get("right-panel").is_ok());
    // The header is still there on one row with the toggle.
    let l = rig.layout();
    l.check()
        .inside("thread-header", "titlebar")
        .same_row("header-title", "toggle-right")
        .assert();
    // The shortcut does the same.
    rig.press("ctrl-alt-b");
    assert!(!rig.state(|s| s.right_panel.open));
}

// --- the actions menu ----------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_menu_entries_follow_the_threads_state() {
    let mut rig = rig(MEDIUM, true);
    let state = rig.header(|h, _, cx| h.menu_state(cx));
    // halo has a finished reply and messages; it is not pinned or archived.
    assert!(state.can_branch && state.can_export && !state.archived && !state.pinned);
    let entries = menu_entries(&state);
    assert!(
        entries
            .iter()
            .filter(|e| e.action().is_some())
            .all(MenuEntry::enabled)
    );

    // A thread with no messages: nothing to export or branch from.
    let mut empty = rig_with(MEDIUM, true, |_, backend| {
        backend.set_history("t1", Vec::new())
    });
    let state = empty.header(|h, _, cx| h.menu_state(cx));
    assert!(!state.can_branch && !state.can_export);
    let entries = menu_entries(&state);
    let enabled = |action| {
        entries
            .iter()
            .find(|e| e.action() == Some(action))
            .is_some_and(MenuEntry::enabled)
    };
    assert!(!enabled(MenuAction::Branch) && !enabled(MenuAction::Export(Format::Markdown)));
    assert!(enabled(MenuAction::Archive) && enabled(MenuAction::Rename));

    // Archived (read from the header): archive is off, and asking does nothing.
    let mut archived = rig_with(MEDIUM, true, |_, backend| {
        backend.set_header(
            "t1",
            HeaderInfo {
                archived: true,
                ..info(GitState::NoRepo)
            },
        )
    });
    let state = archived.header(|h, _, cx| h.menu_state(cx));
    assert!(state.archived);
    archived.header(|h, window, cx| h.run(MenuAction::Archive, window, cx));
    assert!(
        archived.ops().is_empty(),
        "an archived thread is not archived again"
    );

    // While a turn runs, branch waits.
    rig.backend.emit(CoreEvent::TurnStarted {
        session_id: "t1".into(),
        admission_id: "a".into(),
    });
    rig.settle();
    assert!(!rig.header(|h, _, cx| h.menu_state(cx)).can_branch);
}

#[core::prelude::v1::test]
fn each_menu_entry_reaches_the_right_operation() {
    let mut rig = rig(MEDIUM, true);
    // Pin, then (the list says pinned) unpin.
    rig.header(|h, window, cx| h.run(MenuAction::TogglePin, window, cx));
    assert_eq!(
        rig.ops(),
        vec![Op::Pin {
            id: "t1".into(),
            pinned: true
        }]
    );
    assert!(rig.header(|h, _, cx| h.menu_state(cx)).pinned);
    rig.header(|h, window, cx| h.run(MenuAction::TogglePin, window, cx));
    assert_eq!(
        rig.ops()[1],
        Op::Pin {
            id: "t1".into(),
            pinned: false
        }
    );
    // Rename opens the field.
    rig.header(|h, window, cx| h.run(MenuAction::Rename, window, cx));
    assert!(rig.header(|h, _, _| h.renaming()));
    rig.press("escape");
    // Copy the id.
    rig.header(|h, window, cx| h.run(MenuAction::CopyId, window, cx));
    let copied = rig
        .cx
        .update(|cx| cx.read_from_clipboard().and_then(|i| i.text()));
    assert_eq!(copied.as_deref(), Some("t1"));
    // Branch: the footer's operation on the latest reply (row 2).
    rig.header(|h, window, cx| h.run(MenuAction::Branch, window, cx));
    assert_eq!(
        rig.backend.thread_ops(),
        vec![crate::model::backend::ThreadOp::Branch {
            session: "t1".into(),
            through_row: 2
        }]
    );
    // The branch opens as the footer's does.
    assert_eq!(rig.selected(), Selection::Thread("t1-branch".into()));
    // Archive (on the original thread, reopened): the sidebar's operation, and the thread closes.
    rig.open("t1");
    rig.header(|h, window, cx| h.run(MenuAction::Archive, window, cx));
    assert!(rig.ops().contains(&Op::Archive { id: "t1".into() }));
    assert_eq!(rig.selected(), Selection::None);
    let l = rig.layout();
    assert!(
        l.get("thread-header").is_err(),
        "the header goes with the thread"
    );
}

/// A failed branch tells the user (a notice in the thread) and leaves the menu usable.
#[core::prelude::v1::test]
fn a_failed_branch_is_a_notice_in_the_thread() {
    let mut rig = rig(MEDIUM, true);
    rig.backend.fail_with(Some("no room"));
    rig.header(|h, window, cx| h.run(MenuAction::Branch, window, cx));
    let thread = rig.thread();
    let notice = rig.cx.update(|cx| {
        thread.read(cx).rows().iter().any(|r| {
            matches!(&r.kind, super::model::RowKind::Notice { error: true, text, .. }
                if text.contains("no room"))
        })
    });
    assert!(notice);
    assert!(
        rig.header(|h, _, cx| h.menu_state(cx)).can_branch,
        "the footer is free again"
    );
}

/// CP11.9: the title is one button. Hovering it lights it and shows its chevron, and neither the
/// title, its text nor the project moves for it; the project lights the same way.
#[core::prelude::v1::test]
fn hovering_the_title_or_the_project_lights_it_and_moves_nothing() {
    let mut rig = rig(MEDIUM, true);
    let rest = rig.layout();
    assert!(!rest.get("header-title-chevron").unwrap().visible, "no chevron at rest");
    let palette = rig.cx.update(|cx| cx.design_theme().palette);
    let names = ["header-project", "header-sep", "header-title", "header-title-text", "header-title-chevron"];
    let at_rest = names.map(|name| rest.bounds(name));
    for hovered in ["header-title", "header-project"] {
        rig.hover(hovered);
        let l = rig.layout();
        assert_eq!(names.map(|name| l.bounds(name)), at_rest, "{hovered}: nothing shifts");
        l.check().background(hovered, palette.accent.hsla()).assert();
        assert_eq!(
            l.get("header-title-chevron").unwrap().visible,
            hovered == "header-title"
        );
    }
    rig.layout()
        .check()
        .text_color("header-project", palette.foreground.hsla())
        .assert();
}

/// The project's name starts a new thread in it, by a click and by the keyboard.
#[core::prelude::v1::test]
fn the_projects_name_starts_a_new_thread_in_it() {
    let draft = |rig: &mut Rig| matches!(rig.selected(), Selection::Draft(_));
    let mut rig = rig(MEDIUM, true);
    rig.click("header-project");
    assert!(draft(&mut rig), "the new-thread screen");
    rig.open("t1");
    // The keyboard: Tab to the name (before the title), then Enter.
    for _ in 0..40 {
        rig.press("tab");
        if rig.layout().get("header-project").unwrap().focused == Some(true) {
            break;
        }
    }
    rig.press("enter");
    assert!(draft(&mut rig), "Enter on the focused name");
}

/// A click on the title opens the thread's actions under it; another closes them without opening
/// them again.
#[core::prelude::v1::test]
fn a_click_on_the_title_opens_the_menu_and_a_second_closes_it() {
    let mut rig = rig(MEDIUM, true);
    rig.click("header-title");
    assert!(rig.menu_open());
    let l = rig.layout();
    let (title, menu) = (l.bounds("header-title"), l.bounds("context-menu"));
    assert!((menu.left() - title.left()).abs() <= px(1.), "{menu:?} under {title:?}");
    assert!((menu.top() - title.bottom() - px(4.)).abs() <= px(1.), "{menu:?} under {title:?}");
    assert!(l.get("header-title-chevron").unwrap().visible, "the chevron while the menu is up");
    assert!(!rig.header(|h, _, _| h.renaming()));
    rig.click("header-title");
    assert!(!rig.menu_open(), "the second click closes it");
    rig.click("header-title");
    assert!(rig.menu_open(), "and the third opens it again");
    rig.press("escape");
    assert!(!rig.menu_open());
}

/// The keyboard reaches the title: Enter opens the menu, whose first entry (Rename) opens the
/// field, and Escape gives the keyboard back to the title.
#[core::prelude::v1::test]
fn the_keyboard_opens_the_titles_menu_and_uses_it() {
    let mut rig = rig(MEDIUM, true);
    rig.focus_title();
    assert!(rig.layout().get("header-title-chevron").unwrap().visible);
    rig.press("enter");
    assert!(rig.menu_open());
    rig.press("escape");
    assert!(!rig.menu_open());
    assert!(rig.title_focused(), "the keyboard is back on the title");
    rig.press("space");
    assert!(rig.menu_open());
    rig.press("down");
    rig.press("enter");
    assert!(rig.header(|h, _, _| h.renaming()), "Rename thread, from the keyboard");
    assert!(rig.layout().get("header-title-field").is_ok());
}

// --- export --------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn export_writes_the_threads_file_where_the_dialog_says_and_cancel_writes_nothing() {
    let dir = tempdir().unwrap();
    let mut rig = rig(MEDIUM, true);
    let path = dir.path().join("halo.md");
    let target = path.clone();
    rig.header(move |h, _, _| h.set_save_path(Some(target)));
    rig.header(|h, window, cx| h.run(MenuAction::Export(Format::Markdown), window, cx));
    // The background write lands.
    for _ in 0..100 {
        if path.exists() && !rig.toasts().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        rig.settle();
    }
    assert_eq!(
        rig.backend.exports(),
        vec![("t1".to_string(), Format::Markdown)]
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# halo\n");
    assert!(
        rig.toasts()
            .iter()
            .any(|(k, t)| *k == toast::Kind::Success && t == "Thread exported"),
        "{:?}",
        rig.toasts()
    );

    // The dialog cancelled: nothing is written, nothing is said.
    let other = dir.path().join("cancelled.html");
    rig.header(|h, _, _| h.set_save_path(None));
    let before = rig.toasts().len();
    rig.header(|h, window, cx| h.run(MenuAction::Export(Format::Html), window, cx));
    rig.settle();
    assert_eq!(rig.backend.exports().len(), 2);
    assert!(!other.exists());
    assert_eq!(rig.toasts().len(), before);
}

#[core::prelude::v1::test]
fn an_export_that_fails_says_so_and_an_empty_thread_exports_nothing() {
    let mut rig = rig(MEDIUM, true);
    rig.backend.fail_with(Some("the store is locked"));
    rig.header(|h, window, cx| h.run(MenuAction::Export(Format::Markdown), window, cx));
    rig.settle();
    assert!(
        rig.toasts()
            .iter()
            .any(|(k, t)| *k == toast::Kind::Error && t == "Could not export the thread"),
        "{:?}",
        rig.toasts()
    );
    // An empty thread: the entry is off, so asking does nothing at all.
    let mut empty = rig_with(MEDIUM, true, |_, b| b.set_history("t1", Vec::new()));
    empty.header(|h, window, cx| h.run(MenuAction::Export(Format::Html), window, cx));
    assert!(empty.backend.exports().is_empty());
}

/// The file is written whole or not at all: an existing file (the dialog asked before replacing
/// it) is replaced, a unicode path works, a folder that is not there fails and leaves nothing.
#[core::prelude::v1::test]
fn an_export_file_is_written_whole_or_not_at_all() {
    use super::header::write_whole;
    let dir = tempdir().unwrap();
    let path = dir.path().join("Ελληνικά νήμα 🦀.md");
    std::fs::write(&path, "old and longer content").unwrap();
    write_whole(&path, "new".as_bytes()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    let missing = dir.path().join("no-such-folder").join("x.html");
    assert!(write_whole(&missing, b"<p>").is_err());
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 1, "no partial file is left: {left:?}");
}

// --- git_state on real repositories ----------------------------------------------------------------

mod git {
    use athena_core::git::git;

    use super::*;
    use crate::model::backend::git_state;

    #[core::prelude::v1::test]
    fn a_missing_folder_a_plain_folder_and_a_repository_read_differently() {
        let dir = tempdir().unwrap();
        // No folder at all (and an empty path).
        assert_eq!(git_state(""), GitState::NoFolder);
        assert_eq!(
            git_state(&dir.path().join("gone").display().to_string()),
            GitState::NoFolder
        );
        // A plain folder (the test folders are under the temp dir, not in a repository).
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(git_state(&plain.display().to_string()), GitState::NoRepo);

        // A repository with one untracked file: branch main, one change, two lines added.
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(git(&repo, &["init", "-q", "-b", "main"]).0);
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        let GitState::Repo(summary) = git_state(&repo.display().to_string()) else {
            panic!("a repository");
        };
        assert_eq!(summary.branch.as_deref(), Some("main"));
        assert!(!summary.detached && !summary.is_clean());
        assert_eq!((summary.changed, summary.untracked), (1, 1));
        assert_eq!(summary.added, 2);

        // Committed: clean. Edited: modified with +/- counts.
        let commit = |msg: &str| {
            assert!(
                git(
                    &repo,
                    &[
                        "-c",
                        "user.name=test",
                        "-c",
                        "user.email=test@example.com",
                        "-c",
                        "commit.gpgsign=false",
                        "commit",
                        "-q",
                        "--allow-empty",
                        "-am",
                        msg,
                    ]
                )
                .0
            );
        };
        assert!(git(&repo, &["add", "."]).0);
        commit("first");
        let GitState::Repo(clean) = git_state(&repo.display().to_string()) else {
            panic!("a repository");
        };
        assert!(clean.is_clean());
        assert_eq!(clean.change_counts(), None);
        std::fs::write(repo.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        let GitState::Repo(dirty) = git_state(&repo.display().to_string()) else {
            panic!("a repository");
        };
        assert_eq!((dirty.changed, dirty.unstaged, dirty.untracked), (1, 1, 0));
        assert_eq!((dirty.added, dirty.removed), (2, 1));

        // Detached: no branch name.
        commit("second");
        assert!(git(&repo, &["checkout", "-q", "--detach", "HEAD~1"]).0);
        let GitState::Repo(detached) = git_state(&repo.display().to_string()) else {
            panic!("a repository");
        };
        assert!(detached.detached && detached.branch.is_none());
        assert_eq!(detached.branch_label(), "detached HEAD");
        // A subfolder of the repository reads as the repository.
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        assert!(matches!(
            git_state(&repo.join("sub").display().to_string()),
            GitState::Repo(_)
        ));
    }
}

// --- the real core ---------------------------------------------------------------------------------

mod core_backend {
    use athena_core::{Core, NewSession};
    use athena_llm::conversation::message::Message;
    use athena_runtime::{ProviderConfig, RuntimeConfig};

    use super::*;
    use crate::model::{Backend, CoreBackend};

    #[core::prelude::v1::test]
    fn header_info_and_export_come_from_the_stored_thread() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let config_dir = tempdir().unwrap();
        let work = tempdir().unwrap();
        let config = RuntimeConfig {
            data_dir: config_dir.path().to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, runtime.handle().clone()).unwrap();
        let seeded: Vec<Message> = vec![
            Message::user().with_text("my key is sk-proj-abcdefghij1234567890XYZ"),
            Message::assistant().with_text("Noted. <script>alert(1)</script>"),
        ]
        .into_iter()
        .map(Message::with_generated_id)
        .collect();
        let (record, _) = core
            .create_session(NewSession {
                provider: ProviderConfig {
                    id: "mock".into(),
                    base_url: "http://127.0.0.1:9/v1".into(),
                    api_key: None,
                },
                model: "mock-model".into(),
                cwd: work.path().to_path_buf(),
                title: Some("Keys & things".into()),
                seeded,
                parent: None,
            })
            .unwrap();
        let backend = CoreBackend::new(core.clone());

        let header = backend.header_info(&record.id).unwrap();
        assert!(!header.archived);
        assert!(!header.cwd.is_empty());
        // The temp folder is not a repository.
        assert_eq!(header.git, GitState::NoRepo);
        // Archived from elsewhere: the next read says so.
        core.set_archived(&record.id, true).unwrap();
        assert!(backend.header_info(&record.id).unwrap().archived);
        // A thread that is not there.
        assert!(backend.header_info("nope").is_err());

        // Export: Markdown and HTML hold the conversation, with the key masked.
        let md = backend.export(&record.id, Format::Markdown).unwrap();
        assert!(
            md.file_name.ends_with(".md") && md.file_name.contains("keys"),
            "{}",
            md.file_name
        );
        assert!(md.content.starts_with("# Keys & things"));
        assert!(md.content.contains("Noted."));
        assert!(
            md.content.contains("sk-pro...0XYZ"),
            "masked: {}",
            md.content
        );
        assert!(!md.content.contains("sk-proj-abcdefghij1234567890XYZ"));
        let html = backend.export(&record.id, Format::Html).unwrap();
        assert!(html.file_name.ends_with(".html"));
        assert!(html.content.contains("Noted."));
        // Markup in a message or the title is text, never markup.
        assert!(!html.content.contains("<script>"), "{}", html.content);
        assert!(
            html.content
                .contains("&lt;script&gt;alert(1)&lt;/script&gt;")
        );
        assert!(html.content.contains("<title>Keys &amp; things</title>"));
        // JSON is not built by the core: not offered here.
        assert!(backend.export(&record.id, Format::Json).is_err());
        assert!(backend.export("nope", Format::Markdown).is_err());
        drop(backend);
        drop(core);
        drop(runtime);
        drop(work);
        drop(config_dir);
    }

    /// A core with one thread whose folder is `cwd`.
    fn core_with_thread(
        cwd: &std::path::Path,
        config_dir: &std::path::Path,
        runtime: &tokio::runtime::Runtime,
    ) -> (Arc<athena_core::Core>, String) {
        let config = RuntimeConfig {
            data_dir: config_dir.to_path_buf(),
            ..RuntimeConfig::for_current_user().unwrap()
        };
        let core = Core::new(config, runtime.handle().clone()).unwrap();
        let (record, _) = core
            .create_session(NewSession {
                provider: ProviderConfig {
                    id: "mock".into(),
                    base_url: "http://127.0.0.1:9/v1".into(),
                    api_key: None,
                },
                model: "mock-model".into(),
                cwd: cwd.to_path_buf(),
                title: Some("Timing".into()),
                seeded: Vec::new(),
                parent: None,
            })
            .unwrap();
        (core, record.id)
    }

    #[core::prelude::v1::test]
    fn the_switch_and_create_calls_refuse_a_folder_that_is_no_repository_of_the_threads() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let config_dir = tempdir().unwrap();
        let work = tempdir().unwrap();
        let repo = work.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@example.invalid"],
            &["config", "user.name", "t"],
            &["commit", "-q", "--allow-empty", "-m", "one"],
            &["branch", "other"],
        ] {
            assert!(athena_core::git::git(&repo, args).0, "{args:?}");
        }
        let (core, id) = core_with_thread(&repo, config_dir.path(), &runtime);
        let backend = CoreBackend::new(core.clone());
        assert_eq!(backend.branches(&id).unwrap().branches.len(), 2);
        backend.switch_branch(&id, "other", false).unwrap();
        backend.create_branch(&id, "third", Some("main")).unwrap();
        assert_eq!(athena_core::git::git_line(&repo, &["symbolic-ref", "--short", "HEAD"]), "third");
        backend.delete_branch(&id, "other", false).unwrap();
        assert!(backend.branches("nope").is_err());
        std::fs::remove_dir_all(&repo).unwrap();
        assert!(backend.switch_branch(&id, "main", false).is_err());
        drop(backend);
        drop(core);
        drop(runtime);
        drop(work);
        drop(config_dir);
    }

    /// CP10.8: the record stage answers what the store has and leaves git for the second stage,
    /// which gives what the one-step read gave.
    #[core::prelude::v1::test]
    fn the_record_stage_leaves_git_to_the_second_stage() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (config_dir, work) = (tempdir().unwrap(), tempdir().unwrap());
        let (core, id) = core_with_thread(work.path(), config_dir.path(), &runtime);
        let backend = CoreBackend::new(core.clone());
        let record = backend.header_record(&id).unwrap();
        assert_eq!(record.git, GitState::Pending, "no git was run");
        assert_eq!(record.cwd, work.path().display().to_string().replace('\\', "/"));
        let whole = backend.header_info(&id).unwrap();
        assert_eq!(backend.header_git(&record.cwd), whole.git);
        assert_eq!(whole.cwd, record.cwd);
        // A folder that is gone: the second stage says so.
        let gone = work.path().join("gone");
        assert_eq!(backend.header_git(&gone.display().to_string()), GitState::NoFolder);
        assert_eq!(backend.header_git(""), GitState::NoFolder);
        drop(backend);
        drop(core);
        drop(runtime);
        drop(work);
        drop(config_dir);
    }

    /// CP10.8's timing check, against a real repository (`ATHENA_TIMING_CWD`, else this one):
    /// how long each stage takes. Not a test of anything; run it with
    /// `cargo test -p athena --lib timing_of_the_two_stages -- --ignored --nocapture`.
    #[core::prelude::v1::test]
    #[ignore = "a measurement, not a test"]
    fn timing_of_the_two_stages() {
        let cwd = std::env::var("ATHENA_TIMING_CWD").map(std::path::PathBuf::from).unwrap_or_else(
            |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
        );
        let cwd = cwd.canonicalize().unwrap_or(cwd);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let config_dir = tempdir().unwrap();
        let (core, id) = core_with_thread(&cwd, config_dir.path(), &runtime);
        let backend = CoreBackend::new(core.clone());
        for run in 1..=4 {
            let start = std::time::Instant::now();
            let record = backend.header_record(&id).unwrap();
            let record_time = start.elapsed();
            let start = std::time::Instant::now();
            let git = backend.header_git(&record.cwd);
            let git_time = start.elapsed();
            let kind = match &git {
                GitState::Repo(g) => format!("repo, {} changed files", g.changed),
                other => format!("{other:?}"),
            };
            println!(
                "run {run}: record {record_time:?} (the rows shown), git {git_time:?} ({kind}); one step before: {:?}",
                record_time + git_time
            );
        }
        drop(backend);
        drop(core);
        drop(runtime);
        drop(config_dir);
    }
}

// --- the thread details card (CP8.2) ---------------------------------------------------------------

mod details {
    use super::*;
    use crate::keymap;
    use crate::thread::change_kinds::{Breakdown, Kind};
    use crate::thread::details::{
        GAP, MenuEntry, WIDTH, context_ratio, fits_beside_lane, menu_entries, open_label,
        room_beside_lane,
    };
    use crate::thread::header_data::ChangesRow;

    fn branch_info() -> HeaderInfo {
        info(GitState::Repo(GitSummary {
            branch: Some("main".into()),
            upstream: Some("origin/main".into()),
            ahead: 2,
            changed: 4,
            unstaged: 4,
            added: 30,
            removed: 1,
            kinds: Breakdown::of([("src/a.rs", 20, 1), ("tests/a.rs", 10, 0)]),
            ..GitSummary::default()
        }))
    }

    /// A rig whose thread `t1` has the branch above, a context of 27k / 200k, and the card `shown`.
    fn rig_card(window: (f32, f32), shown: Option<bool>) -> Rig {
        rig_full(window, true, shown, |_, backend| {
            backend.set_header("t1", branch_info());
            backend.update_controls("t1", |c| c.context = Some((27_000, 200_000)));
        })
    }

    fn details_shown(rig: &mut Rig) -> bool {
        let ws = rig.workspace.clone();
        rig.cx.update(|cx| ws.read(cx).details_shown())
    }

    fn card_entity(rig: &mut Rig) -> Entity<crate::thread::ThreadDetails> {
        let ws = rig.workspace.clone();
        rig.cx
            .update(|cx| ws.read(cx).thread_details().cloned().expect("a details card"))
    }

    /// The right edge of the text column: the rightmost of the timeline's lanes.
    fn lane_right(l: &Layout) -> f32 {
        l.dump()
            .entries
            .iter()
            .filter(|e| {
                e.name()
                    .rsplit('/')
                    .next()
                    .is_some_and(|n| n.starts_with("lane:"))
            })
            .map(|e| e.bounds.right().as_f32())
            .fold(0., f32::max)
    }

    fn resize(rig: &mut Rig, to: (f32, f32)) {
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                window.resize(size(px(to.0), px(to.1)));
                // The test platform changes the bounds without telling the window.
                window.bounds_changed(cx);
            })
            .unwrap();
        rig.settle();
    }

    fn ws_call(rig: &mut Rig, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        let ws = rig.workspace.clone();
        rig.cx.update(|cx| ws.update(cx, f));
        rig.settle();
    }

    /// The skill whose text the right panel shows.
    fn panel_skill(rig: &mut Rig) -> Option<String> {
        let ws = rig.workspace.clone();
        rig.settle();
        rig.cx.update(|cx| {
            let panel = ws.read(cx).right_panel().read(cx);
            let view = panel.files().read(cx).view().read(cx);
            view.skill().map(str::to_string)
        })
    }

    /// CP12.8: a refused checkout says what to do; git's own words are under "Details".
    #[core::prelude::v1::test]
    fn a_refused_checkout_says_what_to_do_with_gits_words_under_details() {
        const REFUSED: &str = "error: Your local changes to the following files would be overwritten \
             by checkout:\n    crates/a.rs\nAborting";
        let mut rig = rig_card(LARGE, None);
        let card = card_entity(&mut rig);
        rig.cx
            .update(|cx| card.update(cx, |card, cx| card.show_branch_error(REFUSED, cx)));
        rig.settle();
        let l = rig.layout();
        assert!(l.get("details-branch-error-text").is_ok());
        assert!(l.get("details-branch-error:2").is_err(), "closed at first");
        rig.click("details-branch-error:1");
        let l = rig.layout();
        let mut check = l.check();
        check
            .inside("details-branch-error:2", "details-branch-error")
            .inside("details-branch-error", "thread-details");
        check.assert();
        assert_eq!(
            crate::thread::details::checkout_advice(REFUSED).0,
            "Commit or stash your changes, then switch again."
        );
        // Athena's own sentence is shown as it is, with nothing under it.
        assert_eq!(
            crate::thread::details::checkout_advice("The branch x no longer exists."),
            ("The branch x no longer exists.".to_string(), None)
        );
    }

    /// CP11.26: the card names the thread's agent (what it does and its file on hover), cut when
    /// long; a thread without one has no such row.
    #[core::prelude::v1::test]
    fn the_card_names_the_threads_agent() {
        let mut rig = rig_card(LARGE, None);
        assert!(rig.layout().get("details-agent-row").is_err());
        let name = "an-agent-with-a-name-long-enough-to-be-cut-off-in-the-card";
        let mut rig = rig_full(LARGE, true, None, |_, backend| {
            backend.set_header(
                "t1",
                HeaderInfo {
                    agent: Some(crate::thread::header_data::ThreadAgent {
                        name: name.into(),
                        description: "Reviews a change.".into(),
                        file: r"C:\Users\sample\.claude\agents\x.md".into(),
                    }),
                    ..branch_info()
                },
            );
        });
        let layout = rig.layout();
        let row = layout.get("details-agent-row").unwrap();
        assert_eq!(row.label.as_deref(), Some(format!("Agent: {name}").as_str()));
        layout
            .check()
            .inside("details-agent-row", "thread-details")
            .inside("details-agent-name", "details-agent-row")
            .assert();
    }

    /// CP11.12: the card says how many skills the thread's model has; opened it lists them with how
    /// each came in. The list follows what arrives in a turn and is read again after it (so one a
    /// compaction took out goes), and is the same for a reopened thread.
    #[core::prelude::v1::test]
    fn the_card_lists_the_threads_skills_live_and_as_stored() {
        use athena_core::loaded::{LoadedBy, LoadedSkill, ThreadSkill};
        let listed = |name: &str, by: &[LoadedBy]| ThreadSkill {
            name: name.into(),
            by: by.to_vec(),
        };
        let mut rig = rig_full(LARGE, true, None, |_, backend| {
            backend.set_header("t1", branch_info());
            backend.set_loaded_skills(
                "t1",
                vec![
                    listed("lint", &[LoadedBy::Automatically]),
                    listed("deploy-checklist", &[LoadedBy::User, LoadedBy::Agent]),
                ],
            );
        });
        // The row's name says the count; it is drawn beside "Skills".
        let row = |rig: &mut Rig| {
            rig.layout()
                .get("details-skills")
                .unwrap()
                .label
                .clone()
                .unwrap_or_default()
        };
        assert_eq!(row(&mut rig), "Skills: 2 loaded");
        assert!(rig.layout().get("details-skills-count").is_ok());
        assert!(rig.layout().get("details-skills-list").is_err(), "closed");
        rig.click("details-skills");
        let l = rig.layout();
        let entry = |ix: usize| {
            l.get(&format!("details-skill:{ix}"))
                .unwrap()
                .label
                .clone()
                .unwrap_or_default()
        };
        assert_eq!(entry(0), "Open the skill lint, loaded automatically");
        assert_eq!(
            entry(1),
            "Open the skill deploy-checklist, loaded by you and the agent"
        );
        let mut check = l.check();
        check
            .inside("details-skills", "thread-details")
            .inside("details-skills-list", "details-skills-menu");
        check.assert();
        // A list under its row, as the branch's is, not a part of the card.
        assert!(l.bounds("details-skills-menu").top() >= l.bounds("details-skills").bottom());
        // A click opens the skill's text in the right panel and closes the list.
        rig.click("details-skill:1");
        assert_eq!(panel_skill(&mut rig).as_deref(), Some("deploy-checklist"));
        assert!(rig.layout().get("details-skills-menu").is_err());
        // The panel took the card's room: closed, the card is back.
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        // In a turn, what arrives is added.
        rig.backend.emit(CoreEvent::SkillsLoaded {
            session_id: "t1".into(),
            skills: vec![LoadedSkill {
                name: "release-notes".into(),
                by: LoadedBy::Agent,
            }],
        });
        rig.settle();
        assert_eq!(row(&mut rig), "Skills: 3 loaded");
        // The turn ends and the store no longer has "lint" (a compaction): the list follows it.
        rig.backend
            .set_loaded_skills("t1", vec![listed("release-notes", &[LoadedBy::Agent])]);
        rig.backend.emit(
            Recorded::TurnEnded {
                outcome: "complete".into(),
                error: None,
                text: String::new(),
                user_row: None,
                last_row: None,
                failure: None,
            }
            .to_core("t1"),
        );
        rig.settle();
        assert_eq!(row(&mut rig), "Skills: 1 loaded");
        // A thread with none has no row.
        rig.open("t2");
        assert!(rig.layout().get("details-skills").is_err());
        // Reopened, it has its list again.
        rig.open("t1");
        assert_eq!(row(&mut rig), "Skills: 1 loaded");
    }

    /// Twelve skills in a window of `size`.
    fn skills_rig(size: (f32, f32)) -> Rig {
        use athena_core::loaded::{LoadedBy, ThreadSkill};
        rig_full(size, true, None, |_, backend| {
            backend.set_header("t1", branch_info());
            backend.update_controls("t1", |c| c.context = Some((27_000, 200_000)));
            let skills = (0..12).map(|i| ThreadSkill {
                name: format!("skill-{i}"),
                by: vec![LoadedBy::User],
            });
            backend.set_loaded_skills("t1", skills.collect());
        })
    }

    /// In a low window the card keeps its height and the list, which scrolls, stays inside the
    /// window.
    #[core::prelude::v1::test]
    fn the_opened_skills_stay_inside_a_low_window() {
        let mut rig = skills_rig((1920., 480.));
        rig.click("details-skills");
        let l = rig.layout();
        l.check()
            .inside("thread-details", "main")
            .inside("details-skills", "thread-details")
            .inside("details-skills-list", "details-skills-menu")
            .assert();
        let menu = l.bounds("details-skills-menu");
        assert!(menu.top().as_f32() >= 0. && menu.bottom().as_f32() <= 480., "{menu:?}");
        assert!(menu.size.height.as_f32() > 100., "{menu:?}");
    }

    /// The skills' row works as the branch's does: either part opens the list, `Escape` or the row
    /// closes it; the arrow keys go round the rows and `Enter` opens the lit one.
    #[core::prelude::v1::test]
    fn the_skills_list_opens_from_both_parts_and_takes_the_keys() {
        let mut rig = skills_rig(LARGE);
        for part in ["details-skills", "details-skills-chevron"] {
            assert!(rig.layout().get("details-skills-menu").is_err());
            rig.click(part);
            assert!(rig.layout().get("details-skills-menu").is_ok(), "{part}");
            rig.press("escape");
            assert!(rig.layout().get("details-skills-menu").is_err(), "{part}: Escape");
        }
        rig.click("details-skills");
        rig.click("details-skills");
        assert!(rig.layout().get("details-skills-menu").is_err(), "a second click");
        rig.click("details-skills");
        rig.press("down");
        rig.press("down");
        rig.press("up");
        rig.press("enter");
        assert_eq!(panel_skill(&mut rig).as_deref(), Some("skill-1"));
        assert!(rig.layout().get("details-skills-menu").is_err());
        // Up from the first row is the last one, scrolled into view.
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        rig.click("details-skills");
        rig.press("up");
        let l = rig.layout();
        l.check().inside("details-skill:11", "details-skills-list").assert();
        rig.press("enter");
        assert_eq!(panel_skill(&mut rig).as_deref(), Some("skill-11"));
    }

    /// A list whose last skill a compaction took away closes with its row.
    #[core::prelude::v1::test]
    fn an_open_list_goes_with_its_last_item() {
        let mut rig = skills_rig(LARGE);
        rig.click("details-skills");
        rig.backend.set_loaded_skills("t1", Vec::new());
        rig.backend.emit(
            Recorded::TurnEnded {
                outcome: "complete".into(),
                error: None,
                text: String::new(),
                user_row: None,
                last_row: None,
                failure: None,
            }
            .to_core("t1"),
        );
        rig.settle();
        assert!(rig.layout().get("details-skills").is_err());
        let ws = rig.workspace.clone();
        let menu = rig.cx.update(|cx| {
            let card = ws.read(cx).thread_details().cloned().expect("the card");
            card.read(cx).has_menu()
        });
        assert!(!menu, "no list is left open behind the row");
    }

    #[core::prelude::v1::test]
    fn the_card_shows_only_where_it_fits_beside_the_text_column() {
        // The column is 736 wide and centred: the card (280), its margin from the edge (12) and the
        // same margin from the column on each side of it.
        assert_eq!(room_beside_lane(1344.), WIDTH + 2. * GAP);
        assert!(fits_beside_lane(1344.) && !fits_beside_lane(1343.));
        // A narrow area: the column shrinks to the area less its 16 px sides, nothing is left.
        assert_eq!(room_beside_lane(500.), 16.);
        assert_eq!(room_beside_lane(0.), 0.);
        let mut wide = rig_card(LARGE, None);
        assert!(details_shown(&mut wide));
        let l = wide.layout();
        assert!(l.get("thread-details").is_ok());
        // Never over the text: the card starts to the right of the column's right edge.
        let card = l.bounds("thread-details");
        assert!(
            card.left().as_f32() >= lane_right(&l) + GAP - 0.5,
            "card at {} over a column ending at {}",
            card.left().as_f32(),
            lane_right(&l)
        );
        let mut medium = rig_card(MEDIUM, None);
        assert!(!details_shown(&mut medium));
        assert!(medium.layout().get("thread-details").is_err());
        // The card CP8.2 let the user force on over the text is gone: an old `true` is the width's
        // answer; a hidden card stays hidden.
        let mut forced = rig_card(MEDIUM, Some(true));
        assert!(forced.layout().get("thread-details").is_err());
        let mut off = rig_card(LARGE, Some(false));
        assert!(off.layout().get("thread-details").is_err());
    }

    /// CP8.10 (the user: "move chat to the left when left panel is hidden and thread details
    /// block is shown"): with the sidebar hidden, the text column leaves its centre for the card,
    /// down to the navigator's gutter, so the card shows from a 1088 px area instead of 1344; the
    /// card never covers the text or the composer.
    #[core::prelude::v1::test]
    fn with_the_sidebar_hidden_the_text_moves_left_to_make_room_for_the_card() {
        use crate::thread::details::{RESERVED, fits, fits_left_of_card, lane_shift};
        use crate::thread::navigator::GUTTER;
        // The rule: the gutter, the column and the card's room.
        assert_eq!(RESERVED, WIDTH + 2. * GAP);
        assert!(fits_left_of_card(1088.) && !fits_left_of_card(1087.));
        assert!(fits(1088., true) && !fits(1087., true));
        assert!(!fits(1343., false) && fits(1344., false));
        assert_eq!(
            lane_shift(1344.),
            0.,
            "room beside a centred column: it stays"
        );
        // At the smallest area the column's left edge meets the gutter.
        let shift = lane_shift(1088.);
        assert_eq!((1088. - 736.) / 2. - shift, GUTTER);

        let mut rig = rig_full(MEDIUM, false, None, |_, backend| {
            backend.set_header("t1", branch_info());
            backend.update_controls("t1", |c| c.context = Some((27_000, 200_000)));
        });
        assert!(
            details_shown(&mut rig),
            "1100 px with no sidebar: room for the card"
        );
        let ws = rig.workspace.clone();
        let shift = rig.cx.update(|cx| ws.read(cx).lane_shift());
        assert!(shift > 0., "the column moved left");
        let l = rig.layout();
        let card = l.bounds("thread-details");
        let main = l.bounds("main");
        assert!(
            lane_right(&l) > main.left().as_f32(),
            "the timeline's lanes are drawn"
        );
        // Not over the text, nor over the composer.
        assert!(
            card.left().as_f32() >= lane_right(&l) + GAP - 0.5,
            "card at {} over a column ending at {}",
            card.left().as_f32(),
            lane_right(&l)
        );
        let composer = l.bounds("composer");
        assert!(
            composer.right() <= card.left(),
            "the composer is left of the card"
        );
        // The column keeps its full width and its left edge stays clear of the gutter.
        let lane_left = l
            .dump()
            .entries
            .iter()
            .filter(|e| {
                e.name()
                    .rsplit('/')
                    .next()
                    .is_some_and(|n| n.starts_with("lane:"))
            })
            .map(|e| e.bounds.left().as_f32())
            .fold(f32::MAX, f32::min);
        assert!(
            lane_left - main.left().as_f32() >= GUTTER - 0.5,
            "the column starts {} px into the area",
            lane_left - main.left().as_f32()
        );
        // The sidebar comes back: the column is centred again and the card leaves.
        ws_call(&mut rig, |ws, cx| ws.toggle_sidebar(cx));
        assert!(!details_shown(&mut rig));
        assert_eq!(rig.cx.update(|cx| ws.read(cx).lane_shift()), 0.);
        // ... and closes again: the card is back.
        ws_call(&mut rig, |ws, cx| ws.toggle_sidebar(cx));
        assert!(details_shown(&mut rig));
    }

    /// The panes are resized across the threshold, both ways: the card goes by itself and comes
    /// back by itself; a manual hide is kept through all of it.
    #[core::prelude::v1::test]
    fn the_card_goes_and_comes_back_by_itself_as_the_panes_are_resized() {
        let mut rig = rig_card(LARGE, None);
        let main_width = |rig: &mut Rig| rig.layout().bounds("main").size.width.as_f32();
        let card_here = |rig: &mut Rig| rig.layout().get("thread-details").is_ok();
        assert!(main_width(&mut rig) >= 1344. && card_here(&mut rig));
        // The right panel takes room from the thread area: below the threshold the card leaves.
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        let narrowed = main_width(&mut rig);
        assert!(narrowed < 1344., "the panel left {narrowed} px");
        assert!(!card_here(&mut rig), "no room beside the text: hidden");
        // The text column is not covered until the user asks for the card (CP12.8).
        let toggle = rig.layout().get("toggle-details").unwrap().clone();
        assert!(!toggle.disabled, "the toggle opens the card over the text");
        // The panel goes: the card is back, with no click.
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        assert!(main_width(&mut rig) >= 1344. && card_here(&mut rig));
        // The same with the sidebar and with the window itself.
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        assert!(!card_here(&mut rig));
        ws_call(&mut rig, |ws, cx| ws.toggle_sidebar(cx));
        assert!(
            main_width(&mut rig) >= 1344. && card_here(&mut rig),
            "the sidebar closes: room again"
        );
        ws_call(&mut rig, |ws, cx| ws.toggle_sidebar(cx));
        assert!(!card_here(&mut rig));
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        assert!(card_here(&mut rig));
        resize(&mut rig, MEDIUM);
        assert!(!card_here(&mut rig), "the window shrinks below the threshold");
        resize(&mut rig, LARGE);
        assert!(card_here(&mut rig), "the window grows back");
        // A manual hide survives all of it, in both directions.
        rig.click("toggle-details");
        assert!(!card_here(&mut rig));
        assert_eq!(rig.state(|s| s.details), Some(false));
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        resize(&mut rig, MEDIUM);
        resize(&mut rig, LARGE);
        assert!(!card_here(&mut rig), "hidden by the user: it stays hidden");
        rig.click("toggle-details");
        assert!(card_here(&mut rig), "shown again by the user");
        assert_eq!(rig.state(|s| s.details), None);
    }

    /// CP12.8: without room beside the text the toggle opens the card over the conversation; a
    /// press elsewhere, `Esc` or the toggle closes it, and it goes when there is room again.
    #[core::prelude::v1::test]
    fn without_room_the_card_opens_over_the_conversation_and_closes() {
        let mut rig = rig_card(MEDIUM, None);
        let over = |rig: &mut Rig| {
            let ws = rig.workspace.clone();
            let over = rig.cx.update(|cx| ws.read(cx).details_over());
            assert_eq!(rig.layout().get("thread-details").is_ok(), over);
            over
        };
        assert!(!over(&mut rig));
        // The keyboard is in the message box, as after sending a prompt.
        rig.click("composer-input");
        rig.click("toggle-details");
        assert!(over(&mut rig), "opened over the conversation");
        assert_eq!(rig.state(|s| s.details), None, "not a choice to remember");
        let l = rig.layout();
        let (card, main) = (l.bounds("thread-details"), l.bounds("main"));
        let mut check = l.check();
        check.inside("thread-details", "main");
        check.assert();
        assert!(((main.right() - card.right()).as_f32() - GAP).abs() < 0.5);
        assert!(card.left().as_f32() < lane_right(&l), "over the text");
        // A press in the card leaves it.
        rig.click("details-context");
        assert!(over(&mut rig));
        // The toggle closes it, and opens it again.
        rig.click("toggle-details");
        assert!(!over(&mut rig));
        rig.click("toggle-details");
        assert!(over(&mut rig));
        rig.press("escape");
        assert!(!over(&mut rig), "Esc closes it");
        // Also while a request waits, which Esc in the message box would decline.
        rig.backend.ask(athena_core::CoreEvent::ApprovalRequested {
            session_id: "t1".into(),
            prompt_id: "p".into(),
            command: "rm -r build".into(),
            description: "recursive delete".into(),
            choices: vec!["once", "deny"],
            asker: None,
        });
        rig.settle();
        // Past the first moments of the request, whose keys answer nothing.
        rig.cx.background_executor().advance_clock(std::time::Duration::from_secs(5));
        rig.click("composer-input");
        ws_call(&mut rig, |ws, cx| ws.toggle_details(cx));
        assert!(over(&mut rig));
        rig.press("escape");
        assert!(!over(&mut rig), "Esc closes the card first");
        assert!(rig.layout().get("approval-command").is_ok(), "and declines nothing");
        rig.press("escape");
        rig.settle();
        assert!(rig.layout().get("approval-command").is_err(), "the next one does");
        rig.click("toggle-details");
        // A press elsewhere (the message box).
        rig.click("composer-input");
        assert!(!over(&mut rig), "a press elsewhere closes it");
        // A wider window shows it beside the text; narrow again, it is closed.
        rig.click("toggle-details");
        resize(&mut rig, LARGE);
        assert!(details_shown(&mut rig));
        let ws = rig.workspace.clone();
        assert!(!rig.cx.update(|cx| ws.read(cx).details_over()));
        resize(&mut rig, MEDIUM);
        assert!(!over(&mut rig));
    }

    /// CP12.8: a thread being opened leaves the page that was drawn until its history is read;
    /// one that takes long shows its page, which says it is loading.
    #[core::prelude::v1::test]
    fn the_old_thread_stays_until_the_new_one_can_be_drawn() {
        let mut rig = rig_card(LARGE, None);
        let shown = |rig: &mut Rig| {
            let ws = rig.workspace.clone();
            rig.cx.update(|cx| {
                let view = ws.read(cx).thread_view().cloned().unwrap();
                view.read(cx).model().read(cx).session().to_string()
            })
        };
        let app = rig.app.clone();
        assert_eq!(shown(&mut rig), "t1");
        // Opened, and its history not read yet.
        rig.cx.update(|cx| app.update(cx, |m, cx| m.open("t2", cx)));
        draw(&mut rig.cx, rig.window);
        assert_eq!(shown(&mut rig), "t1");
        let l = layout(&mut rig.cx, rig.window);
        l.get("thread-slot").expect("the old thread is drawn");
        l.get("thread-details").expect("with its card");
        // What is typed or sent meanwhile is for the thread that was picked.
        let ws = rig.workspace.clone();
        let writes_to = rig.cx.update(|cx| {
            let view = ws.read(cx).composer_view().cloned().unwrap();
            format!("{:?}", view.read(cx).model().read(cx).target())
        });
        assert!(writes_to.contains("t2"), "{writes_to}");
        rig.settle();
        assert_eq!(shown(&mut rig), "t2");
        assert!(rig.layout().get("thread-loading").is_err());
        // One that takes long: the page changes and says so.
        rig.cx.update(|cx| app.update(cx, |m, cx| m.open("t1", cx)));
        let ws = rig.workspace.clone();
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.stop_holding(window, cx))
            })
            .unwrap();
        draw(&mut rig.cx, rig.window);
        assert_eq!(shown(&mut rig), "t1");
        layout(&mut rig.cx, rig.window)
            .check()
            .inside("thread-loading-text", "thread-slot")
            .assert();
        rig.settle();
        assert!(rig.layout().get("thread-loading").is_err());
    }

    /// 280 px wide, 12 px from the thread area's top and right edges, over the timeline.
    #[core::prelude::v1::test]
    fn the_card_is_in_the_top_right_corner_of_the_thread_area() {
        let mut rig = rig_card(LARGE, None);
        let l = rig.layout();
        let (card, main) = (l.bounds("thread-details"), l.bounds("main"));
        assert!((card.size.width.as_f32() - WIDTH).abs() < 0.5, "{card:?}");
        assert!(
            ((main.right() - card.right()).as_f32() - GAP).abs() < 0.5,
            "{card:?} {main:?}"
        );
        assert!(
            ((card.top() - main.top()).as_f32() - GAP).abs() < 0.5,
            "{card:?} {main:?}"
        );
        let mut check = l.check();
        check
            .inside("thread-details", "main")
            .inside("details-open", "thread-details")
            .inside("details-branch", "thread-details")
            .inside("details-push", "thread-details")
            .inside("details-changes", "thread-details")
            .inside("details-context", "thread-details");
        check.assert();
    }

    /// Rows are 32 px and keep their parts on one row; the context row is last.
    #[core::prelude::v1::test]
    fn the_rows_line_up_and_the_context_row_reads_27k_of_200k() {
        let mut rig = rig_card(LARGE, None);
        let l = rig.layout();
        let h = |name: &str| l.bounds(name).size.height.as_f32();
        for row in [
            "details-open",
            "details-branch",
            "details-push",
            "details-changes",
        ] {
            assert!((h(row) - 32.).abs() < 0.5, "{row}: {}", h(row));
        }
        let mut check = l.check();
        check
            .same_row("details-changes-title", "details-counts")
            .same_row("details-added", "details-removed")
            .same_row("context-title", "context-bar")
            .same_row("context-bar", "context-numbers")
            .inside("context-fill", "context-bar")
            .no_overflow("details-open-label")
            .no_overflow("details-changes-base")
            .no_overflow("context-numbers");
        check.assert();
        let top = |name: &str| l.bounds(name).top().as_f32();
        assert!(
            top("details-open") < top("details-branch")
                && top("details-branch") < top("details-push")
                && top("details-push") < top("details-changes")
                && top("details-changes") < top("details-context"),
            "the t3code order: open, branch, push, changes, context"
        );
        // The share the bar fills: 27k of 200k.
        let fill = l.bounds("context-fill").size.width.as_f32();
        let bar = l.bounds("context-bar").size.width.as_f32();
        assert!((fill / bar - 0.135).abs() < 0.02, "fill {fill} of {bar}");
        assert_eq!(context_ratio(27_000, 200_000), 0.135);
        assert_eq!(context_ratio(5, 0), 0.);
        assert_eq!(context_ratio(300_000, 200_000), 1.);
    }

    #[core::prelude::v1::test]
    fn the_changes_row_says_uncommitted_and_has_a_table_by_kind_of_file() {
        let GitState::Repo(git) = branch_info().git else {
            panic!("a repository")
        };
        let changes = git.changes_row();
        assert_eq!(ChangesRow::LABEL, "Uncommitted");
        assert_eq!(changes.counts(), ("+30".to_string(), "-1".to_string()));
        assert!(changes.has_table());
        assert_eq!(
            changes.kinds.rows(),
            vec![(Kind::Code, 20, 1), (Kind::Tests, 10, 0)]
        );
        // Nothing changed, or nothing sorted: the label alone, no table.
        let clean = GitSummary::default().changes_row();
        assert_eq!(clean.counts(), ("+0".to_string(), "-0".to_string()));
        assert!(!clean.has_table());
        let mut rig = rig_card(LARGE, None);
        let l = rig.layout();
        assert!(l.get("details-sync").is_ok(), "two commits ahead");
        assert!(l.get("details-changes-base").is_ok());
        let label = l.get("details-changes").unwrap().label.clone().unwrap_or_default();
        assert_eq!(label, "Changes, uncommitted: +30 -1");
        assert!(!label.contains("origin/main"), "no comparison with the trunk any more");
    }

    #[core::prelude::v1::test]
    fn the_toggle_hides_the_card_and_shows_it_again_and_remembers_the_choice() {
        let mut rig = rig_card(LARGE, None);
        assert!(rig.layout().get("toggle-details").is_ok(), "a thread is open");
        assert!(rig.layout().get("thread-details").is_ok(), "room: shown");
        rig.click("toggle-details");
        assert!(rig.layout().get("thread-details").is_err());
        assert_eq!(rig.state(|s| s.details), Some(false));
        rig.click("toggle-details");
        assert!(rig.layout().get("thread-details").is_ok());
        assert_eq!(rig.state(|s| s.details), None);
        // The palette's command does the same, and it has no key.
        assert!(keymap::shortcut_label(keymap::find("details.toggle").unwrap()).is_none());
        ws_call(&mut rig, |ws, cx| ws.toggle_details(cx));
        assert!(rig.layout().get("thread-details").is_err());
        // Without room the command opens it over the conversation and keeps no choice.
        let mut medium = rig_card(MEDIUM, None);
        assert!(medium.layout().get("thread-details").is_err());
        ws_call(&mut medium, |ws, cx| ws.toggle_details(cx));
        assert!(medium.layout().get("thread-details").is_ok());
        assert_eq!(medium.state(|s| s.details), None);
        // No thread, no toggle.
        let app = rig.app.clone();
        rig.cx
            .update(|cx| app.update(cx, |m, cx| m.clear_selection(cx)));
        rig.settle();
        assert!(rig.layout().get("toggle-details").is_err());
        assert!(rig.layout().get("thread-details").is_err());
    }

    /// The branch is the card's while it is shown: no second chip in the title bar.
    #[core::prelude::v1::test]
    fn the_title_bar_has_the_git_chip_only_while_the_card_is_not_shown() {
        let mut with_card = rig_card(LARGE, None);
        assert!(with_card.layout().get("header-git").is_err());
        let mut without = rig_card(LARGE, Some(false));
        assert!(without.layout().get("header-git").is_ok());
    }

    /// The pointer on a part of a row: the whole rectangle takes the soft fill, the part under
    /// the pointer a second one on top (t3code: `hover:bg-white/[0.08]` on the group and on each
    /// half). Both themes are asserted by the gallery's story tests; this one is the dark theme.
    fn hover(rig: &mut Rig, name: &str) {
        let at = rig.layout().bounds(name).center();
        rig.cx
            .update_window(rig.window, |_, window, cx| window.pointer_move(at, None, cx))
            .unwrap();
        rig.settle();
    }

    fn alpha(l: &Layout, name: &str) -> u8 {
        l.color_of(name).map_or(0, |c| c.0[3])
    }

    #[core::prelude::v1::test]
    fn a_hovered_row_is_one_rounded_rectangle_lit_whole_and_lighter_under_the_pointer() {
        let mut rig = rig_card(LARGE, None);
        // At rest nothing is lit.
        let l = rig.layout();
        for name in ["details-open-split", "details-open", "details-open-chevron", "details-branch", "details-changes"] {
            assert_eq!(alpha(&l, name), 0, "{name} at rest");
        }
        // The rectangle spans the whole row: the button and the chevron are its two halves.
        let (split, label, chevron) = (
            l.bounds("details-open-split"),
            l.bounds("details-open"),
            l.bounds("details-open-chevron"),
        );
        assert!((split.size.height.as_f32() - 32.).abs() < 0.5);
        assert!((label.left() - split.left()).as_f32().abs() < 0.5);
        assert!((chevron.right() - split.right()).as_f32().abs() < 0.5);
        assert!((label.right() - chevron.left()).as_f32().abs() < 0.5);
        assert!((chevron.size.width.as_f32() - 32.).abs() < 0.5);
        // The chevron's button fills its part (the focus ring and the click target).
        let button = l.bounds("details-open-menu");
        assert!(
            (button.size.width.as_f32() - 32.).abs() < 0.5
                && (button.size.height.as_f32() - 32.).abs() < 0.5,
            "{button:?}"
        );
        // The hairline between the parts shows only while the row is in use.
        assert_eq!(alpha(&l, "details-open-hairline"), 0);
        // The pointer on the label: the rectangle is lit and so is the label; the chevron shows the
        // rectangle's fill only.
        hover(&mut rig, "details-open");
        let l = rig.layout();
        assert!(alpha(&l, "details-open-hairline") > 0, "the hairline shows");
        assert_eq!(alpha(&l, "details-open-split"), 20, "white at 8%");
        assert_eq!(alpha(&l, "details-open"), 20);
        assert_eq!(alpha(&l, "details-open-chevron"), 0);
        // On the chevron: the other way round.
        hover(&mut rig, "details-open-chevron");
        let l = rig.layout();
        assert_eq!(alpha(&l, "details-open-split"), 20);
        assert_eq!(alpha(&l, "details-open-chevron"), 20);
        assert_eq!(alpha(&l, "details-open"), 0);
        // A row with one part is one rectangle with one level.
        for row in ["details-branch", "details-push", "details-changes"] {
            hover(&mut rig, row);
            assert_eq!(alpha(&rig.layout(), row), 20, "{row}");
        }
        // The pointer leaves: nothing stays lit.
        hover(&mut rig, "details-context");
        let l = rig.layout();
        for name in ["details-open-split", "details-open", "details-open-chevron", "details-branch", "details-push", "details-changes"] {
            assert_eq!(alpha(&l, name), 0, "{name} after the pointer left");
        }
    }

    #[core::prelude::v1::test]
    fn open_in_names_the_editor_with_its_logo_and_opens_the_folder_in_it() {
        use crate::settings::editor::{Editor, EditorChoice, EditorIcon};
        let mut rig = rig_card(LARGE, None);
        // Automatic: the first editor found (the fixture finds Zed and VS Code), named, not
        // "Open in editor".
        let l = rig.layout();
        assert_eq!(l.get("details-open").unwrap().label.as_deref(), Some("Open in Zed"));
        assert!(l.get("details-open-label").is_ok());
        // The chevron is named and sits at the right of the button, inside the card.
        assert_eq!(
            l.get("details-open-menu").unwrap().label.as_deref(),
            Some("Choose editor")
        );
        l.check()
            .same_row("details-open", "details-open-chevron")
            .inside("details-open-split", "thread-details")
            .assert();
        rig.click("details-open");
        assert_eq!(rig.backend.folder_ops(), ["open t1 auto"]);
        // Another editor, once (the menu's entries): the setting stays.
        let details = card_entity(&mut rig);
        rig.cx.update(|cx| {
            details.update(cx, |d, cx| d.open_with(Some(Editor::app("vscode")), cx))
        });
        rig.settle();
        assert_eq!(rig.backend.folder_ops(), ["open t1 auto", "open t1 vscode"]);
        assert_eq!(rig.backend.editor(), Editor::Auto);
        // The label names the editor the user picked in Settings, with its logo.
        assert_eq!(open_label(&EditorChoice::zed()), "Open in Zed");
        assert_eq!(open_label(&EditorChoice::vs_code()), "Open in VS Code");
        assert_eq!(open_label(&EditorChoice::file_explorer()), "Open in File Explorer");
        assert_eq!(EditorChoice::zed().icon, EditorIcon::Zed);
        let app = rig.app.clone();
        for (setting, name) in [
            (Editor::app("vscode"), "Open in VS Code"),
            (Editor::System, "Open in File Explorer"),
            (Editor::app("zed"), "Open in Zed"),
            // Chosen but not found on this machine: what Automatic opens, named.
            (Editor::app("cursor"), "Open in Zed"),
        ] {
            rig.cx.update(|cx| app.update(cx, |m, _| m.set_editor(setting)));
            let ws = rig.workspace.clone();
            rig.cx.update(|cx| ws.update(cx, |_, cx| cx.notify()));
            card_notify(&mut rig);
            assert_eq!(
                rig.layout().get("details-open").unwrap().label.as_deref(),
                Some(name)
            );
        }
    }

    /// Opening the editor menu looks for the editors again: one installed meanwhile is in the
    /// menu from then on.
    #[core::prelude::v1::test]
    fn opening_the_editor_menu_looks_for_the_editors_again() {
        use crate::settings::editor::EditorChoice;
        let mut rig = rig_card(LARGE, None);
        let before = rig.backend.editor_refreshes();
        rig.backend.set_editors(vec![EditorChoice::known("cursor")]);
        rig.click("details-open-menu");
        assert_eq!(rig.backend.editor_refreshes(), before + 1);
        // The button names the editor found now.
        card_notify(&mut rig);
        assert_eq!(
            rig.layout().get("details-open").unwrap().label.as_deref(),
            Some("Open in Cursor")
        );
    }

    fn card_notify(rig: &mut Rig) {
        let details = card_entity(rig);
        rig.cx.update(|cx| details.update(cx, |_, cx| cx.notify()));
        rig.settle();
    }

    /// The menu: the editors found, then File Explorer; the default one has the shortcut.
    #[core::prelude::v1::test]
    fn the_editor_menu_lists_the_editors_found_and_file_explorer() {
        use crate::settings::editor::{Editor, EditorChoice};
        let zed = EditorChoice::zed();
        let both = [EditorChoice::zed(), EditorChoice::vs_code()];
        let entries = menu_entries(&both, &zed);
        let names = |entries: &[MenuEntry]| {
            entries.iter().map(|e| e.choice.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(names(&entries), ["Zed", "VS Code", "File Explorer"]);
        assert_eq!(
            entries.iter().map(|e| e.default).collect::<Vec<_>>(),
            [true, false, false]
        );
        // Nothing installed: File Explorer alone, and it is the default.
        let explorer = EditorChoice::file_explorer();
        let none = menu_entries(&[], &explorer);
        assert_eq!(names(&none), ["File Explorer"]);
        assert!(none[0].default);
        // A custom editor of Settings leads the list, once.
        let custom = crate::settings::editor::default_choice(
            &Editor::Custom("C:\\Tools\\my-editor.exe".into()),
            &both,
        );
        let listed = menu_entries(&both, &custom);
        assert_eq!(names(&listed), ["my-editor", "Zed", "VS Code", "File Explorer"]);
        assert!(listed[0].default && !listed[1].default);
        // The shortcut the default entry shows is the real binding of `Ctrl+O`.
        assert_eq!(
            keymap::shortcut_label(keymap::find("editor.openFavorite").unwrap()).as_deref(),
            Some("Ctrl+O")
        );
    }

    /// The bounds of the open menu's row named `label` (a Kit menu item: its role and name).
    fn menu_item(l: &Layout, label: &str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        l.dump()
            .entries
            .iter()
            .find(|e| e.role.as_deref() == Some("MenuItem") && e.label.as_deref() == Some(label))
            .map(|e| e.bounds)
    }

    fn click_menu_item(rig: &mut Rig, label: &str) {
        let at = menu_item(&rig.layout(), label)
            .unwrap_or_else(|| panic!("no menu item {label:?}"))
            .center();
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        rig.settle();
    }

    /// The keyboard: Tab reaches the button and then the chevron, Enter opens the menu, the arrows
    /// move over its entries, Enter opens the folder in the one under the cursor, Escape closes.
    #[core::prelude::v1::test]
    fn the_menu_works_from_the_keyboard() {
        let mut rig = rig_card(LARGE, None);
        // Tab order: the button, then the chevron (the card's own controls are in this order).
        let tab_stops = |rig: &mut Rig| {
            let l = rig.layout();
            let top = |n: &str| l.bounds(n).left().as_f32();
            top("details-open") < top("details-open-menu")
        };
        assert!(tab_stops(&mut rig));
        rig.click("details-open-menu");
        assert!(menu_item(&rig.layout(), "Zed").is_some());
        rig.press("down");
        rig.press("down");
        rig.press("enter");
        assert!(menu_item(&rig.layout(), "Zed").is_none(), "Enter closes the menu");
        assert_eq!(rig.backend.folder_ops().len(), 1, "{:?}", rig.backend.folder_ops());
        assert!(
            rig.backend.folder_ops()[0].starts_with("open t1 "),
            "{:?}",
            rig.backend.folder_ops()
        );
        rig.click("details-open-menu");
        rig.press("escape");
        assert!(menu_item(&rig.layout(), "Zed").is_none());
        assert_eq!(rig.backend.folder_ops().len(), 1, "Escape opens nothing");
    }

    /// The chevron opens the menu: Zed with Ctrl+O, VS Code and File Explorer, from the keyboard
    /// too (arrows move, Enter opens the folder, Escape closes); and Ctrl+O opens the default.
    #[core::prelude::v1::test]
    fn the_chevron_opens_the_menu_and_a_choice_opens_the_folder() {
        let mut rig = rig_card(LARGE, None);
        rig.click("details-open-menu");
        let l = rig.layout();
        for text in ["Zed", "VS Code", "File Explorer"] {
            assert!(menu_item(&l, text).is_some(), "{text}: {}", l.dump().to_text());
        }
        let (zed, code, explorer) = (
            menu_item(&l, "Zed").unwrap(),
            menu_item(&l, "VS Code").unwrap(),
            menu_item(&l, "File Explorer").unwrap(),
        );
        assert!(zed.top() < code.top() && code.top() < explorer.top());
        // The chevron stays lit while the menu is open.
        assert_eq!(alpha(&l, "details-open-chevron"), 20);
        // Escape closes it, and the chevron goes dark.
        rig.press("escape");
        assert!(menu_item(&rig.layout(), "Zed").is_none());
        assert_eq!(alpha(&rig.layout(), "details-open-chevron"), 0);
        // A choice opens the folder in that editor, once.
        rig.click("details-open-menu");
        click_menu_item(&mut rig, "VS Code");
        assert_eq!(rig.backend.folder_ops(), ["open t1 vscode"]);
        rig.click("details-open-menu");
        click_menu_item(&mut rig, "File Explorer");
        assert_eq!(rig.backend.folder_ops(), ["open t1 vscode", "open t1 system"]);
        // Ctrl+O: the default editor, from anywhere.
        rig.press("ctrl-o");
        assert_eq!(
            rig.backend.folder_ops(),
            ["open t1 vscode", "open t1 system", "open t1 auto"]
        );
    }

    #[core::prelude::v1::test]
    fn push_pushes_says_how_it_went_and_reads_git_again() {
        let mut rig = rig_card(LARGE, None);
        let reads = rig.backend.header_reads();
        let details = card_entity(&mut rig);
        assert!(rig.layout().get("details-push-note").is_ok(), "2 commits");
        // The first click only arms it: a push publishes, a mis-click must cost nothing.
        rig.click("details-push");
        assert!(rig.backend.folder_ops().is_empty(), "one click pushes nothing");
        assert!(rig.cx.update(|cx| details.read(cx).push_armed()));
        assert!(rig.layout().get("details-push-note").is_err(), "it asks instead");
        rig.click("details-push");
        assert_eq!(rig.backend.folder_ops(), ["push t1"]);
        assert!(
            rig.toasts()
                .iter()
                .any(|(k, t)| *k == toast::Kind::Success && t == "Pushed the branch."),
            "{:?}",
            rig.toasts()
        );
        assert!(
            rig.backend.header_reads() > reads,
            "the commits ahead are counted again"
        );
        // A refused push says why, and the row is usable again.
        rig.backend.fail_push("rejected: non-fast-forward");
        rig.click("details-push");
        rig.click("details-push");
        assert!(
            rig.toasts().iter().any(|(k, _)| *k == toast::Kind::Error),
            "{:?}",
            rig.toasts()
        );
        assert!(!rig.cx.update(|cx| details.read(cx).pushing()));
        assert_eq!(rig.backend.folder_ops(), ["push t1", "push t1"]);
    }

    /// An armed Push that is not confirmed in time goes back to rest: a later single click does
    /// not push.
    #[core::prelude::v1::test]
    fn an_unconfirmed_push_disarms_after_a_while() {
        let mut rig = rig_card(LARGE, None);
        let details = card_entity(&mut rig);
        rig.click("details-push");
        assert!(rig.cx.update(|cx| details.read(cx).push_armed()));
        rig.cx.advance_clock(
            crate::thread::details::CONFIRM_WINDOW + std::time::Duration::from_millis(100),
        );
        rig.settle();
        assert!(!rig.cx.update(|cx| details.read(cx).push_armed()));
        rig.click("details-push");
        assert!(rig.backend.folder_ops().is_empty(), "armed again, not pushed");
    }

    /// Push is disabled, and says why, without a branch, without an upstream and with nothing
    /// ahead of it.
    #[core::prelude::v1::test]
    fn push_is_disabled_without_a_branch_an_upstream_or_commits_to_push() {
        use crate::thread::header_data::PushState;
        let cases = [
            (
                GitSummary {
                    detached: true,
                    ..GitSummary::default()
                },
                PushState::NoBranch,
            ),
            (
                GitSummary {
                    branch: Some("new-work".into()),
                    ahead: 0,
                    ..GitSummary::default()
                },
                PushState::NoUpstream,
            ),
            (
                GitSummary {
                    branch: Some("main".into()),
                    upstream: Some("origin/main".into()),
                    ..GitSummary::default()
                },
                PushState::UpToDate,
            ),
        ];
        for (git, expected) in cases {
            assert_eq!(git.push_state(), expected);
            assert!(!expected.tooltip().is_empty());
            let mut rig = rig_full(LARGE, true, Some(true), |_, backend| {
                backend.set_header("t1", info(GitState::Repo(git.clone())));
            });
            assert!(rig.layout().get("details-push-note").is_ok(), "{expected:?} says why");
            rig.click("details-push");
            rig.click("details-push");
            assert!(rig.backend.folder_ops().is_empty(), "{expected:?}: nothing was pushed");
        }
        let ready = GitSummary {
            branch: Some("main".into()),
            upstream: Some("origin/main".into()),
            ahead: 1,
            ..GitSummary::default()
        };
        assert_eq!(ready.push_state().note(), "1 commit");
    }

    #[core::prelude::v1::test]
    fn changes_opens_the_diff_in_the_right_panel() {
        let mut rig = rig_card(LARGE, None);
        assert!(!rig.state(|s| s.right_panel.open));
        rig.click("details-changes");
        assert!(rig.state(|s| s.right_panel.open));
        assert!(rig.layout().get("right-panel").is_ok());
        let ws = rig.workspace.clone();
        let tab = rig
            .cx
            .update(|cx| ws.read(cx).right_panel().read(cx).active_tab());
        assert_eq!(tab, crate::panel::Tab::Diff);
    }

    /// A folder that is not a repository: the open row and the context. No folder and no context:
    /// no card at all.
    #[core::prelude::v1::test]
    fn sections_leave_when_there_is_nothing_to_say() {
        let mut no_git = rig_full(LARGE, true, Some(true), |_, backend| {
            backend.set_header("t1", info(GitState::NoRepo));
            backend.update_controls("t1", |c| c.context = Some((18_000, 200_000)));
        });
        let l = no_git.layout();
        assert!(l.get("details-open").is_ok() && l.get("details-context").is_ok());
        assert!(l.get("details-branch").is_err() && l.get("details-push").is_err());
        let mut nothing = rig_full(LARGE, true, Some(true), |_, backend| {
            backend.set_header(
                "t1",
                HeaderInfo {
                    cwd: String::new(),
                    ..info(GitState::NoRepo)
                },
            );
        });
        assert!(
            nothing.layout().get("thread-details").is_err(),
            "no empty box"
        );
        let mut missing = rig_full(LARGE, true, Some(true), |_, backend| {
            backend.set_header("t1", info(GitState::NoFolder));
        });
        assert!(
            missing.layout().get("details-open").is_err(),
            "nowhere to open"
        );
    }

    /// A branch and a base far too long for the card stay inside it.
    #[core::prelude::v1::test]
    fn long_names_stay_inside_the_card() {
        let long = "feature/".to_string() + &"a-very-long-branch-name-".repeat(8);
        let mut rig = rig_full(LARGE, true, Some(true), |_, backend| {
            backend.set_header(
                "t1",
                info(GitState::Repo(GitSummary {
                    branch: Some(long.clone()),
                    ahead: 120,
                    behind: 4,
                    added: 1_234_567,
                    removed: 89_012,
                    ..GitSummary::default()
                })),
            );
            backend.update_controls("t1", |c| c.context = Some((199_000, 200_000)));
        });
        let l = rig.layout();
        let mut check = l.check();
        check
            .inside("details-branch", "thread-details")
            .inside("details-sync", "details-branch")
            .inside("details-counts", "details-changes")
            .inside("context-numbers", "details-context");
        check.assert();
        // With counts this large "Uncommitted" is not cut: it goes to a line under the title's
        // one, which is not drawn (CP12.8).
        let base = l.bounds("details-changes-base");
        assert!(base.top() >= l.bounds("details-changes-title").bottom(), "{base:?}");
        assert!((l.bounds("thread-details").size.width.as_f32() - WIDTH).abs() < 0.5);
    }

    /// Finding 17: the card's context is the last request's prompt from the controls (read again at
    /// each request); the footer's "in" is the sum of the turn, and each says what it counts.
    #[core::prelude::v1::test]
    fn the_context_follows_the_controls_and_not_the_turns_sum() {
        use crate::thread::work::Usage;
        let mut rig = rig_card(LARGE, None);
        rig.backend
            .update_controls("t1", |c| c.context = Some((25_100, 200_000)));
        rig.backend.emit(CoreEvent::Usage {
            session_id: "t1".into(),
            input_tokens: Some(25_100),
            output_tokens: Some(780),
            seconds: None,
        });
        rig.settle();
        let l = rig.layout();
        let fill = l.bounds("context-fill").size.width.as_f32();
        let bar = l.bounds("context-bar").size.width.as_f32();
        assert!((fill / bar - 0.1255).abs() < 0.02, "fill {fill} of {bar}");
        // Ten requests of 24.3k each are "243k in" in the footer, never the context.
        let mut turn = Usage::default();
        for _ in 0..10 {
            turn.add(Some(24_300), Some(780), None);
        }
        assert_eq!(turn.label(), "243k sent in total over 10 requests, 7.8k out");
        assert!(crate::thread::details::context_tooltip(25_100, 200_000).contains("last request"));
    }

    /// `git_state` against a real repository: the working tree's lines against `HEAD` sorted by
    /// kind of file, and the core's own push.
    #[core::prelude::v1::test]
    fn git_state_sorts_the_uncommitted_lines_by_kind_and_the_core_pushes() {
        use athena_core::git::git;
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(git(&repo, &["init", "-q", "-b", "main"]).0);
        let commit = |msg: &str| {
            assert!(git(&repo, &["add", "."]).0);
            assert!(
                git(
                    &repo,
                    &[
                        "-c",
                        "user.name=test",
                        "-c",
                        "user.email=test@example.com",
                        "-c",
                        "commit.gpgsign=false",
                        "commit",
                        "-q",
                        "-m",
                        msg,
                    ]
                )
                .0
            );
        };
        std::fs::write(repo.join("a.rs"), "one\ntwo\n").unwrap();
        commit("first");
        assert!(git(&repo, &["checkout", "-q", "-b", "feature"]).0);
        std::fs::write(repo.join("b.rs"), "1\n2\n3\n").unwrap();
        commit("a branch commit");
        // Uncommitted: one line changed and one added in a tracked file, an untracked test of four
        // lines, an untracked lockfile of two, an untracked note of one.
        std::fs::write(repo.join("a.rs"), "one\nTWO\nthree\n").unwrap();
        std::fs::write(repo.join("c.test.rs"), "w\nx\ny\nz\n").unwrap();
        std::fs::write(repo.join("Cargo.lock"), "l1\nl2\n").unwrap();
        std::fs::write(repo.join("NOTES.md"), "n\n").unwrap();
        let GitState::Repo(summary) =
            crate::model::backend::git_state(&repo.display().to_string())
        else {
            panic!("a repository");
        };
        // Only what is not committed: b.rs, committed on the branch, is not in it.
        assert_eq!(
            summary.kinds.rows(),
            vec![
                (Kind::Code, 2, 1),
                (Kind::Tests, 4, 0),
                (Kind::Generated, 2, 0),
                (Kind::Docs, 1, 0),
            ],
            "{summary:?}"
        );
        assert_eq!(summary.changes_row().counts(), ("+9".to_string(), "-1".to_string()));
        assert_eq!(summary.kinds.total(), (9, 1));

        // With a remote that has the trunk the base is named after it.
        let remote = dir.path().join("remote.git");
        assert!(
            git(
                dir.path(),
                &[
                    "init",
                    "-q",
                    "--bare",
                    "-b",
                    "main",
                    &remote.display().to_string()
                ]
            )
            .0
        );
        assert!(
            git(
                &repo,
                &["remote", "add", "origin", &remote.display().to_string()]
            )
            .0
        );
        assert!(git(&repo, &["push", "-q", "origin", "main"]).0);
        assert!(git(&repo, &["fetch", "-q", "origin"]).0);

        // The core's own push: the feature branch reaches the remote and takes its upstream.
        let pushed = athena_core::git_review::push(&repo);
        assert!(pushed.is_ok(), "{pushed:?}");
        assert!(
            git(
                &remote,
                &["rev-parse", "--verify", "--quiet", "refs/heads/feature"]
            )
            .0
        );
        // The header now knows the upstream: level with it, nothing to push; one commit later the
        // card's Push (`push_upstream`) sends it.
        use crate::thread::header_data::PushState;
        let state = |repo: &std::path::Path| match crate::model::backend::git_state(
            &repo.display().to_string(),
        ) {
            GitState::Repo(summary) => summary.push_state(),
            other => panic!("{other:?}"),
        };
        assert_eq!(state(&repo), PushState::UpToDate);
        commit("one more");
        assert_eq!(
            state(&repo),
            PushState::Ready {
                commits: 1,
                upstream: "origin/feature".into()
            }
        );
        assert_eq!(
            athena_core::git_review::push_upstream(&repo).as_deref(),
            Ok("Pushed feature to origin/feature.")
        );
        assert_eq!(state(&repo), PushState::UpToDate);
    }

    // --- CP10.8: two stages, and the editors' logos -----------------------------------------

    /// Holds the git stage of the open thread's reads (the record is shown, git does not arrive),
    /// for longer than the grace before the rows dim.
    fn hold_git(rig: &mut Rig, hold: bool) {
        hold_git_for(rig, hold);
        if hold {
            rig.cx.advance_clock(
                crate::thread::model::GIT_DIM_AFTER + std::time::Duration::from_millis(10),
            );
            rig.settle();
        }
    }

    /// [`hold_git`] without letting any time pass.
    fn hold_git_for(rig: &mut Rig, hold: bool) {
        let thread = rig.thread();
        rig.cx.update(|cx| {
            thread.update(cx, |t, cx| {
                if hold {
                    t.pause_header_git();
                    t.refresh_header(cx);
                } else {
                    t.resume_header_git(cx);
                }
            })
        });
        rig.settle();
    }

    /// CP10.8 review: a git read that answers within the grace does not dim the rows (the read
    /// after every turn end and refocus); Push waits from its start all the same; a slow one dims
    /// them, and a grace timer that fires after its read ended dims nothing.
    #[core::prelude::v1::test]
    fn a_quick_git_read_does_not_dim_the_rows_a_slow_one_does() {
        let mut rig = rig_card(LARGE, None);
        let card = card_entity(&mut rig);
        hold_git_for(&mut rig, true);
        assert!(refreshing(&mut rig));
        let l = rig.layout();
        assert!(l.get("details-git").is_ok(), "within the grace: not dimmed");
        assert!(l.get("details-git-refreshing").is_err());
        assert!(!rig.cx.update(|cx| card.read(cx).can_push(cx)), "Push waits all the same");
        // The read answers within the grace, then the grace's timer fires: nothing dims.
        hold_git_for(&mut rig, false);
        rig.cx.advance_clock(
            crate::thread::model::GIT_DIM_AFTER + std::time::Duration::from_millis(10),
        );
        rig.settle();
        assert!(rig.layout().get("details-git").is_ok());
        assert!(rig.cx.update(|cx| card.read(cx).can_push(cx)));
        // A read longer than the grace dims them.
        hold_git(&mut rig, true);
        assert!(rig.layout().get("details-git-refreshing").is_ok());
        hold_git(&mut rig, false);
        assert!(rig.layout().get("details-git").is_ok());
    }

    fn git_of(rig: &mut Rig) -> Option<GitState> {
        let thread = rig.thread();
        rig.cx.update(|cx| thread.read(cx).header().map(|h| h.git.clone()))
    }

    fn refreshing(rig: &mut Rig) -> bool {
        let thread = rig.thread();
        rig.cx.update(|cx| thread.read(cx).git_refreshing())
    }

    /// The user's trial (CP10.8): the card's first frame has the folder and the editor rows; the
    /// git rows follow when git is read.
    #[core::prelude::v1::test]
    fn the_first_frame_has_the_folder_and_editor_rows_and_git_follows() {
        let mut rig = rig_card(LARGE, None);
        // A folder this run has not seen: nothing known of its git state.
        rig.backend.set_header(
            "t1",
            HeaderInfo {
                cwd: r"C:\work\never-seen".into(),
                ..branch_info()
            },
        );
        hold_git(&mut rig, true);
        assert_eq!(git_of(&mut rig), Some(GitState::Pending), "git is pending");
        assert!(refreshing(&mut rig));
        let l = rig.layout();
        assert!(l.get("details-open").is_ok(), "the editor row is there at once");
        assert!(l.get("details-open-label").is_ok());
        assert!(l.get("details-branch").is_err(), "no git rows yet");
        assert!(l.get("details-push").is_err());
        assert!(l.get("details-git-refreshing").is_err());
        // The context row (the composer's) never waited for git.
        assert!(l.get("context-fill").is_ok());
        let reads = rig.backend.git_reads();
        // Git arrives.
        hold_git(&mut rig, false);
        assert_eq!(rig.backend.git_reads(), reads + 1);
        assert!(!refreshing(&mut rig));
        let l = rig.layout();
        assert!(l.get("details-branch").is_ok() && l.get("details-push").is_ok());
        assert!(l.get("details-git-refreshing").is_err());
    }

    /// The last git state of a folder is shown, dimmed, until the new one arrives; Push waits.
    #[core::prelude::v1::test]
    fn the_last_git_state_of_the_folder_shows_as_refreshing_until_the_new_one_arrives() {
        let mut rig = rig_card(LARGE, None);
        assert!(!refreshing(&mut rig));
        let l = rig.layout();
        assert!(l.get("details-git").is_ok(), "read once, as it opened");
        let steady = l.bounds("details-branch");
        let push_name = |l: &Layout| l.get("details-push").map(|e| e.name().to_string());
        assert!(push_name(&l).is_ok());
        // A turn ends: git is read again; the old state stays, marked.
        rig.backend.set_header(
            "t1",
            info(GitState::Repo(GitSummary {
                branch: Some("renamed".into()),
                ..GitSummary::default()
            })),
        );
        hold_git(&mut rig, true);
        assert!(refreshing(&mut rig));
        let l = rig.layout();
        assert!(l.get("details-git-refreshing").is_ok(), "the git section is marked");
        assert!(l.get("details-git").is_err());
        assert_eq!(l.bounds("details-branch").size, steady.size, "same rows, not a skeleton");
        let thread = rig.thread();
        let branch = |rig: &mut Rig| {
            rig.cx.update(|cx| match thread.read(cx).header().map(|h| h.git.clone()) {
                Some(GitState::Repo(g)) => g.branch,
                _ => None,
            })
        };
        assert_eq!(branch(&mut rig).as_deref(), Some("main"), "the old state");
        let card = card_entity(&mut rig);
        assert!(
            !rig.cx.update(|cx| card.read(cx).can_push(cx)),
            "Push does not run from a state being read again"
        );
        hold_git(&mut rig, false);
        assert_eq!(branch(&mut rig).as_deref(), Some("renamed"), "the new state replaces it");
        assert!(!refreshing(&mut rig));
        assert!(rig.layout().get("details-git").is_ok());
    }

    /// Another thread in the same folder starts from the state the first one read.
    #[core::prelude::v1::test]
    fn a_thread_in_a_folder_seen_this_run_starts_from_its_last_git_state() {
        let mut rig = rig_card(LARGE, None);
        // t1 read `main` for its folder; t2's is the same folder.
        let first_cwd = {
            let thread = rig.thread();
            rig.cx.update(|cx| thread.read(cx).header().map(|h| h.cwd.clone())).unwrap()
        };
        rig.backend.set_header("t2", HeaderInfo { cwd: first_cwd.to_lowercase(), ..branch_info() });
        rig.open("t2");
        hold_git(&mut rig, true);
        match git_of(&mut rig) {
            Some(GitState::Repo(g)) => assert_eq!(g.branch.as_deref(), Some("main")),
            other => panic!("the folder's last state, got {other:?}"),
        }
        assert!(refreshing(&mut rig));
        assert!(rig.layout().get("details-git-refreshing").is_ok());
    }

    /// The editors are looked for once per app run, not per thread: opening threads asks nothing
    /// more of the machine (the menu opening and Settings do, on purpose).
    #[core::prelude::v1::test]
    fn opening_threads_does_not_look_for_editors_again() {
        let mut rig = rig_card(LARGE, None);
        let refreshes = rig.backend.editor_refreshes();
        for id in ["t2", "t1", "t2", "t1"] {
            rig.open(id);
        }
        assert_eq!(rig.backend.editor_refreshes(), refreshes);
        assert!(refreshes == 0, "the first look at attach is not a refresh");
    }

    /// The editors whose logos the last frame drew.
    fn logos_drawn(rig: &mut Rig) -> Vec<String> {
        let l = rig.layout();
        l.dump()
            .entries
            .iter()
            .filter_map(|e| e.path.last()?.strip_prefix("logo:").map(str::to_string))
            .collect()
    }

    /// CP11.2: each editor's button and its menu row draw the same logo, t3code's; an editor
    /// without one (Sublime Text...) has no logo on either.
    #[core::prelude::v1::test]
    fn the_button_and_the_menu_row_of_each_editor_draw_the_same_logo() {
        let mut rig = rig_card(LARGE, None);
        let explorer = "file-explorer";
        for id in athena_core::editors::ids() {
            let choice = crate::settings::editor::EditorChoice::known(id);
            let has_logo = choice.icon != crate::settings::editor::EditorIcon::Code;
            rig.backend.set_editors(vec![choice]);
            let app = rig.app.clone();
            rig.cx.update(|cx| app.update(cx, |m, cx| m.refresh_editors(cx)));
            rig.settle();
            let button = logos_drawn(&mut rig);
            assert_eq!(button.len(), usize::from(has_logo), "{id}: {button:?}");
            rig.click("details-open-menu");
            let mut open = logos_drawn(&mut rig);
            // File Explorer's row is in every menu.
            let at = open.iter().position(|p| p == explorer).expect("File Explorer's logo");
            open.remove(at);
            if has_logo {
                assert_eq!(open, [id, id], "{id}: the button and its row");
            } else {
                assert!(open.is_empty(), "{id}: {open:?}");
            }
            rig.press("escape");
        }
    }

    // --- the branch selector (CP11.3) ------------------------------------------------------------

    fn menu_of(rig: &mut Rig) -> Option<Entity<crate::thread::branch_menu::BranchMenu>> {
        let card = card_entity(rig);
        rig.cx.update(|cx| card.read(cx).branch_menu().cloned())
    }

    /// The names of the list's rows, the create row as `+name`.
    fn listed(rig: &mut Rig) -> Vec<String> {
        use crate::thread::branch_menu::Entry;
        let menu = menu_of(rig).expect("an open list");
        rig.cx.update(|cx| {
            menu.read(cx)
                .rows(cx)
                .into_iter()
                .map(|row| match row {
                    Entry::Branch(b) => b.name,
                    Entry::Create(name) => format!("+{name}"),
                })
                .collect()
        })
    }

    fn shown_branch(rig: &mut Rig) -> String {
        let thread = rig.thread();
        rig.cx.update(|cx| match thread.read(cx).header().map(|h| &h.git) {
            Some(GitState::Repo(g)) => g.branch_label(),
            other => format!("{other:?}"),
        })
    }

    #[core::prelude::v1::test]
    fn both_parts_of_the_branch_row_open_the_list_and_escape_closes_it() {
        let mut rig = rig_card(LARGE, None);
        for part in ["details-branch", "details-branch-chevron"] {
            assert!(menu_of(&mut rig).is_none());
            rig.click(part);
            assert_eq!(
                listed(&mut rig),
                ["main", "feature/search", "fix/scroll-jump", "origin/release"],
                "{part}"
            );
            let l = rig.layout();
            l.get("branch-menu").expect("the list is drawn");
            assert!(l.bounds("branch-menu").top() >= l.bounds("details-branch").bottom());
            rig.press("escape");
            assert!(menu_of(&mut rig).is_none(), "{part}: Escape");
            assert!(rig.layout().get("branch-menu").is_err());
        }
        // A second click on the row closes it too.
        rig.click("details-branch");
        rig.click("details-branch");
        assert!(menu_of(&mut rig).is_none());
    }

    #[core::prelude::v1::test]
    fn the_filter_narrows_offers_to_create_and_cycles_local_and_remote() {
        let mut rig = rig_card(LARGE, None);
        rig.click("details-branch");
        // The field has the keyboard.
        rig.type_text("sea");
        assert_eq!(listed(&mut rig), ["feature/search", "+sea"]);
        rig.press("ctrl-shift-i");
        assert_eq!(listed(&mut rig), ["feature/search", "+sea"], "local");
        rig.press("ctrl-shift-i");
        assert_eq!(listed(&mut rig), ["+sea"], "remote");
        rig.press("ctrl-shift-i");
        // A branch's whole name offers no new one.
        rig.press("ctrl-a");
        rig.type_text("main");
        assert_eq!(listed(&mut rig), ["main"]);
        assert_eq!(rig.backend.branch_ops(), ["list t1"]);
    }

    #[core::prelude::v1::test]
    fn enter_checks_the_branch_out_and_the_card_and_the_diff_read_again() {
        let mut rig = rig_card(LARGE, None);
        ws_call(&mut rig, |ws, cx| ws.toggle_right_panel(cx));
        resize(&mut rig, (2400., 1080.));
        let before = rig.backend.diffs().reads.len();
        rig.click("details-branch");
        rig.press("down");
        rig.press("enter");
        assert_eq!(
            rig.backend.branch_ops(),
            ["list t1", "switch t1 feature/search"]
        );
        assert!(menu_of(&mut rig).is_none());
        assert_eq!(shown_branch(&mut rig), "feature/search");
        assert!(rig.backend.diffs().reads.len() > before, "the diff read again");
        // The current branch: nothing to do.
        rig.click("details-branch");
        let ops = rig.backend.branch_ops().len();
        rig.type_text("feature/search");
        rig.press("enter");
        assert_eq!(rig.backend.branch_ops().len(), ops);
        assert!(menu_of(&mut rig).is_none());
    }

    #[core::prelude::v1::test]
    fn a_refused_checkout_says_why_under_the_row_and_changes_nothing() {
        let mut rig = rig_card(LARGE, None);
        rig.backend.fail_switch(
            "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt",
        );
        rig.click("details-branch");
        rig.press("down");
        rig.press("enter");
        assert_eq!(shown_branch(&mut rig), "main");
        let l = rig.layout();
        l.get("details-branch-error").expect("the message");
        let mut check = l.check();
        check
            .inside("details-branch-error", "thread-details")
            .inside("details-branch-error", "details-git");
        check.assert();
        rig.click("details-branch-error-close");
        assert!(rig.layout().get("details-branch-error").is_err());
    }

    #[core::prelude::v1::test]
    fn a_new_branch_is_made_from_head_or_from_the_default() {
        let mut rig = rig_card(LARGE, None);
        rig.click("details-branch");
        rig.type_text("try this");
        assert_eq!(listed(&mut rig), ["+try-this"]);
        rig.press("enter");
        assert_eq!(shown_branch(&mut rig), "try-this");
        rig.click("details-branch");
        rig.type_text("second");
        rig.press("ctrl-enter");
        rig.click("details-branch");
        rig.type_text("third");
        rig.click("branch-from-default");
        let ops = rig.backend.branch_ops();
        assert!(ops.contains(&"create t1 try-this".to_string()), "{ops:?}");
        assert!(ops.contains(&"create t1 second from main".to_string()), "{ops:?}");
        assert!(ops.contains(&"create t1 third from main".to_string()), "{ops:?}");
    }

    #[core::prelude::v1::test]
    fn delete_takes_other_local_branches_and_forces_only_after_a_confirm() {
        let mut rig = rig_card(LARGE, None);
        rig.backend.set_unmerged("fix/scroll-jump");
        rig.click("details-branch");
        // The current branch and a remote one are never deleted.
        rig.press("ctrl-shift-backspace");
        rig.press("up");
        rig.press("ctrl-shift-backspace");
        assert_eq!(rig.backend.branch_ops(), ["list t1"]);
        rig.press("down");
        rig.press("down");
        rig.press("ctrl-shift-backspace");
        assert_eq!(
            listed(&mut rig),
            ["main", "fix/scroll-jump", "origin/release"]
        );
        // The unmerged one asks first; Enter answers nothing meanwhile.
        rig.press("ctrl-shift-backspace");
        let menu = menu_of(&mut rig).unwrap();
        let asked = rig.cx.update(|cx| menu.read(cx).confirming().map(str::to_string));
        assert_eq!(asked.as_deref(), Some("fix/scroll-jump"));
        rig.press("enter");
        assert!(menu_of(&mut rig).is_some());
        rig.click("branch-confirm-force");
        assert_eq!(listed(&mut rig), ["main", "origin/release"]);
        assert_eq!(
            rig.backend.branch_ops(),
            [
                "list t1",
                "delete t1 feature/search",
                "delete t1 fix/scroll-jump",
                "delete t1 fix/scroll-jump force",
            ]
        );
    }

    #[core::prelude::v1::test]
    fn a_running_turn_keeps_the_branch_and_says_why() {
        let mut rig = rig_card(LARGE, None);
        rig.click("details-branch");
        rig.backend.emit(CoreEvent::TurnStarted {
            session_id: "t1".into(),
            admission_id: "a".into(),
        });
        rig.settle();
        assert!(menu_of(&mut rig).is_none(), "the open list goes");
        let l = rig.layout();
        let name = l.get("details-branch").unwrap().label.clone().unwrap();
        assert_eq!(name, "Branch main (not available: a turn is running)");
        l.get("details-branch-note").expect("turn running");
        rig.click("details-branch");
        assert!(menu_of(&mut rig).is_none());
        assert!(rig.backend.branch_ops().iter().all(|op| op == "list t1"));
    }

    // --- the Python environment selector (CP11.4) ------------------------------------------------

    /// A rig whose thread `t1` is a Python project: the sample's environments, `tweak`ed.
    fn rig_python(
        git: GitState,
        tweak: impl FnOnce(&mut athena_core::python_env::api::PythonRow, &mut athena_core::python_env::api::PythonMenu),
    ) -> Rig {
        rig_full(LARGE, true, None, |_, backend| {
            backend.set_header("t1", info(git));
            let (mut row, mut menu) = FixtureBackend::sample_python();
            tweak(&mut row, &mut menu);
            backend.set_python(row, menu);
        })
    }

    fn python_menu_of(rig: &mut Rig) -> Option<Entity<crate::thread::python_menu::PythonPicker>> {
        let card = card_entity(rig);
        rig.cx.update(|cx| card.read(cx).python_menu().cloned())
    }

    fn python_listed(rig: &mut Rig) -> Vec<String> {
        let menu = python_menu_of(rig).expect("an open list");
        rig.cx.update(|cx| {
            menu.read(cx)
                .rows(cx)
                .into_iter()
                .map(|row| row.toolchain().name.clone())
                .collect()
        })
    }

    fn python_step(rig: &mut Rig) -> crate::thread::python_menu::Step {
        let menu = python_menu_of(rig).expect("an open list");
        rig.cx.update(|cx| menu.read(cx).step().clone())
    }

    fn python_label(rig: &mut Rig) -> String {
        rig.layout().get("details-python").unwrap().label.clone().unwrap()
    }

    #[core::prelude::v1::test]
    fn the_python_row_shows_only_for_a_python_project_under_the_branch() {
        let mut rig = rig_card(LARGE, None);
        assert!(rig.layout().get("details-python").is_err(), "the fixture's default is none");
        let mut rig = rig_python(branch_info().git, |_, _| {});
        assert_eq!(python_label(&mut rig), "Python environment Python 3.12.7 (athena; uv)");
        let l = rig.layout();
        // Its icon is the Python logo (CP11.9).
        l.check().inside("logo:python", "details-python").assert();
        let mut check = l.check();
        check.inside("details-python", "details-git");
        check.assert();
        assert!(l.bounds("details-python").top() >= l.bounds("details-branch").bottom());
        assert!(l.bounds("details-python").bottom() <= l.bounds("details-push").top());
        // No environment: Zed's words; no repository: under "Open in".
        let mut rig = rig_python(GitState::NoRepo, |row, _| row.active = None);
        assert_eq!(python_label(&mut rig), "Python environment No virtual environment");
        let l = rig.layout();
        let mut check = l.check();
        check.inside("details-python", "details-workspace");
        check.assert();
        assert!(l.bounds("details-python").top() >= l.bounds("details-open").bottom());
    }

    #[core::prelude::v1::test]
    fn the_list_has_the_added_ones_first_opens_at_the_chosen_one_and_enter_chooses() {
        let mut rig = rig_python(branch_info().git, |_, _| {});
        for part in ["details-python", "details-python-chevron"] {
            rig.click(part);
            assert_eq!(
                python_listed(&mut rig),
                [
                    "Tools env",
                    "Python 3.12.7 (athena; uv)",
                    "Python 3.11.9 (ml; Conda)",
                    "Python 3.12.2 (base; Conda)",
                ],
                "{part}"
            );
            let menu = python_menu_of(&mut rig).unwrap();
            assert_eq!(rig.cx.update(|cx| menu.read(cx).highlight()), 1, "at the chosen one");
            let l = rig.layout();
            assert!(l.bounds("python-menu").top() >= l.bounds("details-python").bottom());
            // The path reads from the root; the added one has its scope and a trash button.
            l.get("python-row-0/python-scope").expect("Project");
            l.get("python-row-0/python-delete").expect("the trash button");
            assert!(l.get("python-row-1/python-delete").is_err());
            rig.press("escape");
            assert!(python_menu_of(&mut rig).is_none(), "{part}: Escape");
        }
        rig.click("details-python");
        rig.type_text("conda ml");
        assert_eq!(python_listed(&mut rig), ["Python 3.11.9 (ml; Conda)"]);
        rig.press("enter");
        assert!(python_menu_of(&mut rig).is_none());
        assert_eq!(python_label(&mut rig), "Python environment Python 3.11.9 (ml; Conda)");
        assert_eq!(
            rig.backend.python_ops(),
            ["list t1", "list t1", "list t1", "choose t1 Python 3.11.9 (ml; Conda)"]
        );
    }

    /// After CP11.4 (the user): a found environment nothing is picked over is a suggestion, shown
    /// as not active; picking that same row is a pick.
    #[core::prelude::v1::test]
    fn a_suggestion_is_shown_as_not_active_and_picking_it_is_a_pick() {
        let mut rig = rig_python(branch_info().git, |row, menu| {
            let found = menu.found[0].clone();
            row.active = None;
            row.suggested = Some(found.clone());
            menu.added.clear();
            menu.active = None;
            menu.suggested = Some(found);
        });
        assert_eq!(
            python_label(&mut rig),
            "Python environment Suggested: Python 3.12.7 (athena; uv)"
        );
        // Name and version first; the rest is the tooltip's.
        assert_eq!(
            rig.layout().get("details-python-name").unwrap().text.as_deref(),
            Some("Python 3.12.7 \u{b7} suggested")
        );
        rig.click("details-python");
        let menu = python_menu_of(&mut rig).unwrap();
        assert_eq!(rig.cx.update(|cx| menu.read(cx).highlight()), 0, "at the suggested one");
        let l = rig.layout();
        l.get("python-row-0/python-suggested").expect("tagged");
        let row = l.get("python-row-0").unwrap().label.clone().unwrap();
        assert_eq!(row, "Python 3.12.7 (athena; uv), suggested, not active");
        assert!(l.get("python-row-1/python-suggested").is_err());
        rig.press("enter");
        assert_eq!(python_label(&mut rig), "Python environment Python 3.12.7 (athena; uv)");
        assert_eq!(
            rig.backend.python_ops().last().map(String::as_str),
            Some("choose t1 Python 3.12.7 (athena; uv)")
        );
    }

    #[core::prelude::v1::test]
    fn adding_resolves_a_path_names_it_with_a_scope_and_lists_it_first() {
        use crate::thread::python_menu::Step;
        use athena_core::python_env::Scope;
        let mut rig = rig_python(branch_info().git, |_, _| {});
        rig.click("details-python");
        rig.press("ctrl-shift-a");
        assert!(matches!(python_step(&mut rig), Step::Path { .. }));
        // Nothing there: the path step says so and stays.
        rig.type_text(r"C:\nowhere");
        rig.press("enter");
        assert!(matches!(python_step(&mut rig), Step::Path { error: Some(_), .. }));
        rig.layout().get("python-path-error").expect("why");
        // Escape goes back to the list, not out of it.
        rig.press("escape");
        assert_eq!(python_step(&mut rig), Step::Search);
        let (_, menu) = FixtureBackend::sample_python();
        let mut found = menu.found[1].clone();
        found.name = "Python 3.11.9 (ml; Conda)".into();
        rig.backend.set_python_resolved(Some(athena_core::python_env::api::PythonResolved {
            toolchain: found,
            scope: Scope::Global,
            in_subproject: false,
        }));
        rig.click("python-add");
        rig.type_text(r"C:\Users\me\miniconda3\envs\ml");
        rig.press("enter");
        let Step::Name { scope, .. } = python_step(&mut rig) else {
            panic!("the name step");
        };
        assert_eq!(scope, Scope::Global, "the suggested scope");
        let l = rig.layout();
        for id in ["python-scope-global", "python-scope-project", "python-scope-subproject"] {
            l.get(id).expect(id);
        }
        // Subproject is not offered outside one; Project is.
        rig.click("python-scope-subproject");
        assert!(matches!(python_step(&mut rig), Step::Name { scope: Scope::Global, .. }));
        rig.click("python-scope-project");
        assert!(matches!(python_step(&mut rig), Step::Name { scope: Scope::Project, .. }));
        // The name is prefilled with the environment's; a new one replaces it.
        let menu = python_menu_of(&mut rig).unwrap();
        let prefilled = rig.cx.update(|cx| menu.read(cx).name_field().read(cx).value().to_string());
        assert_eq!(prefilled, "Python 3.11.9 (ml; Conda)");
        rig.press("ctrl-a");
        rig.type_text("ML");
        rig.press("enter");
        assert_eq!(python_step(&mut rig), Step::Search);
        assert_eq!(python_listed(&mut rig)[..2], ["Tools env".to_string(), "ML".to_string()]);
        let ops = rig.backend.python_ops();
        assert!(ops.contains(&r"resolve t1 C:\nowhere".to_string()), "{ops:?}");
        assert!(ops.contains(&"add t1 ML Project".to_string()), "{ops:?}");
        // Added, not chosen (Zed).
        assert!(!ops.iter().any(|op| op.starts_with("choose")), "{ops:?}");
    }

    #[core::prelude::v1::test]
    fn the_trash_button_removes_an_added_one() {
        let mut rig = rig_python(branch_info().git, |_, _| {});
        rig.click("details-python");
        rig.click("python-row-0/python-delete");
        assert_eq!(python_listed(&mut rig)[0], "Python 3.12.7 (athena; uv)");
        assert!(rig.backend.python_ops().contains(&"remove t1 Tools env".to_string()));
        assert!(python_menu_of(&mut rig).is_some(), "the list stays open");
    }

    #[core::prelude::v1::test]
    fn an_activation_the_agents_shell_could_not_run_shows_under_the_row() {
        let mut rig = rig_python(branch_info().git, |row, _| {
            row.warning = Some("The term 'conda' is not recognized".into());
        });
        let l = rig.layout();
        l.get("details-python-warning").expect("the warning");
        let mut check = l.check();
        check.inside("details-python-warning", "thread-details");
        check.assert();
        assert!(l.bounds("details-python-warning").top() >= l.bounds("details-python").bottom());
        // What to do in a sentence; what the shell said is under "Details".
        assert!(l.get("details-python-warning/details-python-warning:2").is_err());
        rig.click("details-python-warning:1");
        let l = rig.layout();
        l.get("details-python-warning:2").expect("the shell's own words");
        let mut check = l.check();
        check.inside("details-python-warning:2", "details-python-warning");
        check.assert();
    }
}

/// CP12.12: the to-do list's row of the card and the steps it opens.
mod todo_row {
    use super::*;
    use athena_tools::{TodoItem, TodoStatus};

    fn steps() -> Vec<TodoItem> {
        use TodoStatus::{Cancelled, Completed, InProgress, Pending};
        [Completed, Completed, Completed, InProgress, Pending, Pending, Pending, Cancelled]
            .into_iter()
            .enumerate()
            .map(|(i, status)| TodoItem {
                id: i.to_string(),
                content: format!("Step {i} of the work, written long enough that it has to wrap"),
                status,
                parent: None,
            })
            .collect()
    }

    #[core::prelude::v1::test]
    fn the_row_says_how_far_the_list_is_and_opens_its_steps() {
        let mut rig = rig_full(LARGE, true, Some(true), |_, backend| {
            backend.set_todos("t1", steps());
        });
        // A cancelled step is not counted.
        let layout = rig.layout();
        let count = layout.get("details-todos-count").expect("the row");
        assert_eq!(count.text.as_deref(), Some("3 of 7"));
        assert!(layout.get("details-todos-popover").is_err(), "closed");
        rig.click("details-todos");
        let layout = rig.layout();
        layout
            .check()
            .inside("details-todos", "thread-details")
            .inside("details-todos-list", "details-todos-menu")
            .inside("details-todo:0", "details-todos-list")
            .apart("details-todo:0", "details-todo:1")
            .assert();
        rig.press("escape");
        assert!(rig.layout().get("details-todos-menu").is_err());
    }

    #[core::prelude::v1::test]
    fn a_thread_with_no_list_has_no_row() {
        let mut rig = rig_full(LARGE, true, Some(true), |_, _| {});
        assert!(rig.layout().get("details-todos").is_err());
    }
}
