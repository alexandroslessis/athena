//! Session tabs over the workspace (CP11.5), headless with real text and the fixture's threads:
//! with tabs off the frame is as it was (no bar, the thread's top, the tab keys, the sidebar's
//! double click, the palette); with them on the bar's height and place at three sizes, the title
//! bar unchanged, the preview tab from the sidebar and a send keeping it, clicks on tabs and close
//! buttons, the middle click, the keys (`Ctrl+Tab`, `Ctrl+W`, `Ctrl+Shift+T`, `Alt+2`, and `Alt+1`
//! left to "Show project files"), pins, the menu's entries and what they do, and the tabs coming
//! back after a restart.

use athena_testdir::tempdir;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, InputEvent as _, MouseButton,
    MouseDownEvent, MouseUpEvent, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};

use crate::model::{AppModel, FixtureBackend, Selection, fixture};
use crate::tabs::bar::{self, BarAction};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

const SMALL: (f32, f32) = (640., 480.);
const MEDIUM: (f32, f32) = (1100., 700.);
const LARGE: (f32, f32) = (1920., 1080.);

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    app: Entity<AppModel>,
    ws: Entity<Workspace>,
}

fn rig(window: (f32, f32), tabs: bool) -> Rig {
    let mut state = UiState::default();
    state.thread_tabs = tabs;
    rig_with(window, state, None)
}

fn rig_with(window: (f32, f32), state: UiState, data: Option<std::path::PathBuf>) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind_all(cx);
    });
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.update(|cx| {
        cx.new(|cx| AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| fixture::NOW_MS))
    });
    let root = app.clone();
    let handle = open_window(
        &mut cx,
        size(px(window.0), px(window.1)),
        move |window, cx| cx.new(|cx| Workspace::with_model(state, data, root, window, cx)),
    );
    let ws = cx
        .update_window(handle.into(), |root, _, _| {
            root.downcast::<Workspace>().unwrap()
        })
        .unwrap();
    let mut rig = Rig {
        cx,
        window: handle.into(),
        app,
        ws,
    };
    rig.focus_frame();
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
        let ws = self.ws.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.focus(window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    fn click_with(&mut self, name: &str, button: MouseButton, count: usize) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                // The test helpers always say "one click": each press says its count.
                for click_count in 1..=count {
                    window.dispatch_event(
                        MouseDownEvent {
                            button,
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
                            button,
                            position: at,
                            modifiers: window.modifiers(),
                            click_count,
                        }
                        .to_platform_input(),
                        cx,
                    );
                }
            })
            .unwrap();
        self.settle();
    }

    fn click(&mut self, name: &str) {
        self.click_with(name, MouseButton::Left, 1);
    }

    fn double_click(&mut self, name: &str) {
        self.click_with(name, MouseButton::Left, 2);
    }

    fn open(&mut self, id: &str) {
        let app = self.app.clone();
        self.cx.update(|cx| app.update(cx, |m, cx| m.open(id, cx)));
        self.settle();
    }

    /// Opens each thread and keeps its tab.
    fn open_kept(&mut self, ids: &[&str]) {
        for id in ids {
            self.open(id);
            self.act(BarAction::Keep(id.to_string()));
        }
    }

    fn selected(&mut self) -> Selection {
        let app = self.app.clone();
        self.cx.update(|cx| app.read(cx).selected().clone())
    }

    fn shown(&mut self, id: &str) -> bool {
        self.selected() == Selection::Thread(id.to_string())
    }

    /// The tabs as `id`, `id*` (pinned), `id~` (preview), the active one in brackets.
    fn tabs(&mut self) -> Vec<String> {
        let ws = self.ws.clone();
        self.cx.update(|cx| {
            let tabs = ws.read(cx).tabs();
            tabs.open()
                .iter()
                .map(|t| {
                    let mut s = t.id.clone();
                    if t.pinned {
                        s.push('*');
                    }
                    if t.preview {
                        s.push('~');
                    }
                    if tabs.active() == Some(t.id.as_str()) {
                        s = format!("[{s}]");
                    }
                    s
                })
                .collect()
        })
    }

    fn act(&mut self, action: BarAction) {
        let ws = self.ws.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.tab_action(action, window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn end_walk(&mut self) {
        let ws = self.ws.clone();
        self.cx
            .update(|cx| ws.update(cx, |ws, cx| ws.end_tab_walk(cx)));
        self.settle();
    }

    fn send(&mut self, text: &str) {
        let app = self.app.clone();
        self.cx.update(|cx| {
            let composer = app.read(cx).composer().cloned().expect("a composer");
            composer.update(cx, |c, cx| c.send(text, false, cx));
        });
        self.settle();
    }

    fn renaming(&mut self) -> Option<crate::sidebar::RenameTarget> {
        let ws = self.ws.clone();
        self.cx
            .update(|cx| ws.read(cx).sidebar_view().read(cx).renaming().cloned())
    }

    fn spec(&mut self) -> bar::BarSpec {
        let ws = self.ws.clone();
        self.cx.update(|cx| ws.read(cx).tab_bar_spec(cx))
    }
}

// --- tabs off: as before ------------------------------------------------------------------------

#[test]
fn with_tabs_off_the_frame_the_keys_and_the_sidebar_are_as_they_were() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = rig(window, false);
        rig.click("title-t1");
        assert!(rig.shown("t1"));
        let l = rig.layout();
        assert!(l.get("tab-bar").is_err(), "no bar with tabs off");
        assert!(l.get("main-tabs").is_err());
        assert_eq!(
            l.bounds("thread-slot").top(),
            l.bounds("titlebar").bottom(),
            "{window:?}: the thread starts under the title bar"
        );
        assert!(rig.tabs().is_empty(), "no tab is made while tabs are off");
    }
    let mut rig = rig(MEDIUM, false);
    rig.click("title-t1");
    rig.focus_frame();
    // The tab keys do nothing.
    for keys in [
        "ctrl-w",
        "ctrl-tab",
        "ctrl-shift-tab",
        "ctrl-shift-t",
        "alt-2",
    ] {
        rig.press(keys);
        assert!(rig.shown("t1"), "{keys}");
    }
    // A double click on a row renames it, as before.
    rig.double_click("title-t2");
    assert_eq!(
        rig.renaming(),
        Some(crate::sidebar::RenameTarget::Thread("t2".into()))
    );
    assert!(rig.tabs().is_empty());
    // The palette lists the tab commands only while tabs are on.
    let items = Workspace::palette_items_with(&fixture::snapshot(), false, false, None);
    assert!(!items.iter().any(|i| crate::keymap::is_tab_command(&i.id)));
    assert_eq!(
        Workspace::palette_items_for(&fixture::snapshot()).len(),
        items.len()
    );
    let items = Workspace::palette_items_with(&fixture::snapshot(), true, false, None);
    let tab_commands = items
        .iter()
        .filter(|i| crate::keymap::is_tab_command(&i.id))
        .count();
    assert_eq!(tab_commands, 4);
    // So is "Show subagents" only in a thread that has had one (CP12.1).
    assert!(!items.iter().any(|i| i.id == "subagents.show"));
    let items = Workspace::palette_items_with(&fixture::snapshot(), false, true, None);
    assert_eq!(items.iter().filter(|i| i.id == "subagents.show").count(), 1);
}

// --- the bar --------------------------------------------------------------------------------------

#[test]
fn the_bar_is_32_px_over_the_thread_and_the_title_bar_does_not_move() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut off = rig(window, false);
        off.open("t1");
        let title_off = off.layout().bounds("titlebar");
        let mut rig = rig(window, true);
        rig.open("t1");
        let l = rig.layout();
        let bar = l.bounds("tab-bar");
        let title = l.bounds("titlebar");
        assert_eq!(title, title_off, "{window:?}: the title bar is unchanged");
        assert_eq!(bar.size.height.as_f32(), bar::HEIGHT, "{window:?}");
        assert_eq!(
            bar.top(),
            title.bottom(),
            "{window:?}: right under the title bar"
        );
        assert_eq!(
            l.bounds("thread-slot").top(),
            bar.bottom(),
            "{window:?}: the thread starts under the bar"
        );
        assert_eq!(bar.left(), l.bounds("main").left());
        assert_eq!(bar.right(), l.bounds("main").right());
        assert_eq!(
            l.bounds("tab-t1").size.height.as_f32(),
            bar::HEIGHT,
            "a tab is the bar's height"
        );
        l.check()
            .inside("tab-back", "tab-bar")
            .inside("tab-forward", "tab-bar")
            .inside("tab-new", "tab-bar")
            .inside("tab-title-t1", "tab-t1")
            .inside("tab-close-t1", "tab-t1")
            .same_row("tab-back", "tab-t1")
            .same_row("tab-t1", "tab-new")
            .assert();
        // The details card's corner is below the bar, where it is shown.
        if let Ok(card) = l.get("details-slot") {
            assert!(card.bounds.top() > bar.bottom(), "{window:?}");
        }
    }
}

#[test]
fn many_tabs_scroll_sideways_and_keep_the_buttons_in_view() {
    let mut rig = rig(SMALL, true);
    rig.open_kept(&["t1", "t2", "t3", "t4", "t5", "t6", "t7"]);
    assert_eq!(rig.tabs().len(), 7);
    let l = rig.layout();
    let bar = l.bounds("tab-bar");
    for name in ["tab-back", "tab-forward", "tab-new"] {
        let b = l.bounds(name);
        assert!(
            b.left() >= bar.left() && b.right() <= bar.right(),
            "{name} in view"
        );
    }
    // Seven tabs at their least are wider than the room: the list scrolls, and the active (last)
    // tab is brought into view.
    let scroll = l.bounds("tab-scroll");
    let active = l.bounds("tab-t7");
    assert!(
        active.right() <= scroll.right() + px(1.),
        "{active:?} in {scroll:?}"
    );
    let first = l.bounds("tab-t1");
    assert!(
        first.left() < scroll.left(),
        "the first tab scrolled out: {first:?}"
    );
    for id in ["t1", "t4", "t7"] {
        let w = l.bounds(&format!("tab-{id}")).size.width.as_f32();
        assert!((bar::MIN_WIDTH..=bar::MAX_WIDTH).contains(&w), "{id}: {w}");
    }
}

// --- the preview tab ------------------------------------------------------------------------------

#[test]
fn a_sidebar_click_opens_the_preview_tab_and_a_send_or_a_double_click_keeps_it() {
    let mut rig = rig(MEDIUM, true);
    rig.click("title-t1");
    assert_eq!(rig.tabs(), ["[t1~]"]);
    rig.click("title-t2");
    assert_eq!(rig.tabs(), ["[t2~]"], "the preview is replaced");
    rig.send("hello");
    assert_eq!(rig.tabs(), ["[t2]"], "a message sent keeps the tab");
    rig.click("title-t3");
    assert_eq!(rig.tabs(), ["t2", "[t3~]"]);
    // A double click on a row keeps its tab (and does not rename while tabs are on).
    rig.double_click("title-t4");
    assert_eq!(rig.tabs(), ["t2", "[t4]"]);
    assert_eq!(rig.renaming(), None);
    // A double click on the preview tab keeps it.
    rig.click("title-t5");
    assert_eq!(rig.tabs(), ["t2", "t4", "[t5~]"]);
    rig.double_click("tab-t5");
    assert_eq!(rig.tabs(), ["t2", "t4", "[t5]"]);
    // The preview tab says so to a screen reader too (its title is in italics).
    rig.click("title-t6");
    let label = rig
        .layout()
        .get("tab-t6")
        .unwrap()
        .label
        .clone()
        .unwrap_or_default();
    assert!(label.contains("preview"), "{label}");
}

#[test]
fn a_thread_made_from_the_new_thread_screen_gets_a_kept_tab() {
    let mut rig = rig(MEDIUM, true);
    rig.open("t1");
    let app = rig.app.clone();
    rig.cx
        .update(|cx| app.update(cx, |m, cx| m.new_thread("prj_athena", cx)));
    rig.settle();
    assert_eq!(rig.tabs(), ["t1~"], "the new-thread screen has no tab");
    rig.send("make a thing");
    let Selection::Thread(made) = rig.selected() else {
        panic!("the new thread opens");
    };
    assert!(
        rig.tabs().contains(&format!("[{made}]")),
        "{:?}",
        rig.tabs()
    );
}

// --- clicks ---------------------------------------------------------------------------------------

#[test]
fn clicks_show_close_and_middle_click_close_tabs_and_the_thread_stays_listed() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2", "t3"]);
    rig.click("tab-t1");
    assert!(rig.shown("t1"));
    assert_eq!(rig.tabs(), ["[t1]", "t2", "t3"]);
    // The active tab's close button: the most recent other is shown.
    rig.click("tab-close-t1");
    assert_eq!(rig.tabs(), ["t2", "[t3]"]);
    assert!(rig.shown("t3"));
    // A middle click on a tab that is not the active one closes only it.
    rig.click_with("tab-t2", MouseButton::Middle, 1);
    assert_eq!(rig.tabs(), ["[t3]"]);
    assert!(rig.shown("t3"));
    // The last one: nothing is shown, and the thread is still in the sidebar.
    rig.click("tab-close-t3");
    assert!(rig.tabs().is_empty());
    assert_eq!(rig.selected(), Selection::None);
    assert!(rig.layout().get("title-t3").is_ok());
    // The bar stays, with `+`: a new thread in the current project.
    assert!(rig.layout().get("tab-bar").is_ok());
    rig.click("tab-new");
    assert!(matches!(rig.selected(), Selection::Draft(_)));
}

#[test]
fn back_and_forward_go_through_what_was_shown() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2", "t3"]);
    assert!(rig.spec().can_go_back && !rig.spec().can_go_forward);
    rig.click("tab-back");
    assert!(rig.shown("t2"));
    rig.click("tab-back");
    assert!(rig.shown("t1"));
    rig.click("tab-forward");
    assert!(rig.shown("t2"));
}

// --- keys -----------------------------------------------------------------------------------------

#[test]
fn the_tab_keys_walk_close_reopen_and_pick_and_alt_1_stays_the_files_tab() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2", "t3"]);
    rig.focus_frame();
    // Ctrl+Tab: the most recent other tab; again, once Ctrl was let go: back.
    rig.press("ctrl-tab");
    assert!(rig.shown("t2"));
    rig.end_walk();
    rig.press("ctrl-tab");
    assert!(rig.shown("t3"));
    rig.end_walk();
    // Ctrl held: two presses go two back.
    rig.press("ctrl-tab");
    rig.press("ctrl-tab");
    assert!(rig.shown("t1"));
    rig.end_walk();
    // Ctrl+Shift+Tab: the least recent.
    rig.press("ctrl-shift-tab");
    assert!(rig.shown("t2"), "{:?}", rig.selected());
    rig.end_walk();
    // Alt+2: the second tab. Alt+1 is still "Show project files".
    rig.press("alt-3");
    assert!(rig.shown("t3"));
    rig.press("alt-2");
    assert!(rig.shown("t2"));
    rig.press("alt-1");
    assert!(rig.shown("t2"));
    let ws = rig.ws.clone();
    let files = rig.cx.update(|cx| {
        let ws = ws.read(cx);
        ws.state().right_panel.open
            && ws.right_panel().read(cx).tabs().active() == crate::panel::Tab::Files
    });
    assert!(files, "Alt+1 opened the Files tab");
    rig.press("alt-1");
    rig.focus_frame();
    // Ctrl+W closes, Ctrl+Shift+T brings it back where it was.
    rig.press("ctrl-w");
    assert_eq!(rig.tabs().len(), 2);
    assert!(
        !rig.tabs().iter().any(|t| t.contains("t2")),
        "{:?}",
        rig.tabs()
    );
    rig.press("ctrl-shift-t");
    assert_eq!(rig.tabs(), ["t1", "[t2]", "t3"]);
    assert!(rig.shown("t2"));
    // Alt+9 with three tabs: nothing.
    rig.press("alt-9");
    assert!(rig.shown("t2"));
}

// --- pins and the menu ----------------------------------------------------------------------------

#[test]
fn a_pinned_tab_goes_first_has_no_close_button_and_stays_on_close_all() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2", "t3"]);
    rig.act(BarAction::Pin("t3".into(), true));
    assert_eq!(rig.tabs(), ["[t3*]", "t1", "t2"]);
    let l = rig.layout();
    assert!(l.get("tab-close-t3").is_err() && l.get("tab-pin-t3").is_ok());
    assert!(l.get("tab-close-t1").is_ok());
    assert!(l.bounds("tab-t3").left() < l.bounds("tab-t1").left());
    // Ctrl+W and a middle click leave it.
    rig.focus_frame();
    rig.press("ctrl-w");
    rig.click_with("tab-t3", MouseButton::Middle, 1);
    assert_eq!(rig.tabs(), ["[t3*]", "t1", "t2"]);
    // Close All leaves it, and shows it.
    rig.click("tab-t1");
    rig.act(BarAction::CloseAll);
    assert_eq!(rig.tabs(), ["[t3*]"]);
    assert!(rig.shown("t3"));
    // The menu's Close closes it.
    rig.act(BarAction::Close("t3".into()));
    assert!(rig.tabs().is_empty());
}

#[test]
fn the_menu_offers_what_would_close_something_and_its_entries_do_it() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2", "t3", "t4"]);
    let noop: bar::Act = std::rc::Rc::new(|_, _, _| {});
    let labels = |spec: &bar::BarSpec, ix| {
        bar::menu_items(&spec.tabs, ix, noop.clone())
            .iter()
            .map(|i| i.describe())
            .collect::<Vec<_>>()
    };
    let spec = rig.spec();
    assert_eq!(
        labels(&spec, 3),
        [
            "Close",
            "Close Others",
            "Close to the Right (off)",
            "Close All",
            "---",
            "Pin"
        ]
    );
    rig.act(BarAction::CloseRight("t2".into()));
    assert_eq!(rig.tabs(), ["t1", "[t2]"]);
    rig.act(BarAction::CloseOthers("t1".into()));
    assert_eq!(rig.tabs(), ["[t1]"]);
    rig.act(BarAction::Pin("t1".into(), true));
    let spec = rig.spec();
    assert_eq!(
        labels(&spec, 0),
        [
            "Close",
            "Close Others (off)",
            "Close to the Right (off)",
            "Close All (off)",
            "---",
            "Unpin"
        ]
    );
    // A drop on another tab's place moves it there; among the pinned it is pinned.
    rig.open_kept(&["t5"]);
    rig.act(BarAction::Move("t5".into(), 0));
    assert_eq!(rig.tabs(), ["[t5*]", "t1*"]);
}

#[test]
fn a_tab_shows_the_sidebars_status_and_title() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1"]);
    rig.open("t2");
    let app = rig.app.clone();
    rig.cx
        .update(|cx| app.update(cx, |m, cx| m.set_failed("t1", true, cx)));
    rig.settle();
    let spec = rig.spec();
    assert_eq!(
        spec.tabs[0].status,
        Some(crate::sidebar::data::RowStatus::Failed)
    );
    assert_eq!(spec.tabs[0].title.as_ref(), "halo");
    let l = rig.layout();
    assert!(l.get("tab-status-t1").is_ok());
    assert!(l.get("tab-status-t2").is_err());
}

// --- kept -----------------------------------------------------------------------------------------

#[test]
fn the_open_tabs_and_their_order_come_back_after_a_restart() {
    let dir = tempdir().unwrap();
    let data = dir.path().to_path_buf();
    {
        let mut state = UiState::default();
        state.thread_tabs = true;
        let mut rig = rig_with(MEDIUM, state, Some(data.clone()));
        rig.open_kept(&["t1", "t2", "t3"]);
        rig.act(BarAction::Pin("t2".into(), true));
        rig.click("tab-t1");
        let ws = rig.ws.clone();
        rig.cx.update(|cx| ws.read(cx).save_now());
    }
    let state = UiState::load(&data);
    assert!(state.thread_tabs);
    let mut rig = rig_with(MEDIUM, state, None);
    assert_eq!(rig.tabs(), ["t2*", "[t1]", "t3"]);
    assert!(rig.shown("t1"), "the active tab's thread is shown");
    assert!(rig.layout().get("tab-t3").is_ok());
    // A tab of a thread that is gone since is dropped.
    let mut state = UiState::load(&data);
    state.tabs.show("gone", true);
    let mut rig = rig_with(MEDIUM, state, None);
    assert!(
        !rig.tabs().iter().any(|t| t.contains("gone")),
        "{:?}",
        rig.tabs()
    );
}

#[test]
fn switching_tabs_on_gives_the_open_thread_a_tab_and_off_takes_the_bar_away() {
    let mut rig = rig(MEDIUM, false);
    rig.open("t1");
    let ws = rig.ws.clone();
    rig.cx
        .update(|cx| ws.update(cx, |ws, cx| ws.set_thread_tabs(true, cx)));
    rig.settle();
    assert_eq!(rig.tabs(), ["[t1~]"]);
    let l = rig.layout();
    assert_eq!(l.bounds("thread-slot").top(), l.bounds("tab-bar").bottom());
    rig.cx
        .update(|cx| ws.update(cx, |ws, cx| ws.set_thread_tabs(false, cx)));
    rig.settle();
    let l = rig.layout();
    assert!(l.get("tab-bar").is_err());
    assert_eq!(l.bounds("thread-slot").top(), l.bounds("titlebar").bottom());
    // Kept for the next time, and nothing follows while off.
    rig.open("t2");
    assert_eq!(rig.tabs(), ["[t1~]"]);
}

#[test]
fn a_thread_archived_or_deleted_loses_its_tab_and_the_next_tab_is_shown() {
    let mut rig = rig(MEDIUM, true);
    rig.open_kept(&["t1", "t2"]);
    let app = rig.app.clone();
    rig.cx.update(|cx| {
        app.update(cx, |m, cx| {
            m.apply(crate::sidebar::data::Op::Archive { id: "t2".into() }, cx)
        })
    });
    rig.settle();
    // The shown thread's tab went: the most recent other tab is shown, as on a close.
    assert_eq!(rig.tabs(), ["[t1]"]);
    assert!(rig.shown("t1"));
    // A thread that is not shown: only its tab goes.
    rig.open_kept(&["t3"]);
    rig.cx.update(|cx| {
        app.update(cx, |m, cx| {
            m.apply(crate::sidebar::data::Op::Delete { id: "t1".into() }, cx)
        })
    });
    rig.settle();
    assert_eq!(rig.tabs(), ["[t3]"]);
    assert!(rig.shown("t3"));
    // The last tab's thread: nothing is shown.
    rig.cx.update(|cx| {
        app.update(cx, |m, cx| {
            m.apply(crate::sidebar::data::Op::Archive { id: "t3".into() }, cx)
        })
    });
    rig.settle();
    assert!(rig.tabs().is_empty());
    assert_eq!(rig.selected(), Selection::None);
}
