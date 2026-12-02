//! Keyboard navigation (CP8.1), headless, over the whole frame under Kit's `Root` (which owns Tab
//! and the focus traps, as in the app): Tab goes round every control and comes back, each stop has
//! a name, Enter presses the focused one, the terminal keeps Tab and is left with F6, and only
//! the modal questions (and the palette) hold the focus.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, FocusHandle, HeadlessAppContext,
    component::Root,
    px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};

use crate::a11y_tests::INTERACTIVE;
use crate::dev::Entry;
use crate::testing::{draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
}

fn rig(state: UiState) -> Rig {
    rig_sized(state, (1280., 820.))
}

fn rig_sized(state: UiState, window: (f32, f32)) -> Rig {
    let mut cx = headless_app();
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
        crate::palette::bind(cx);
        crate::panel::files::bind(cx);
        crate::panel::finder::bind(cx);
        crate::sidebar::keys::bind(cx);
        crate::settings::bind(cx);
        crate::thread::header::bind(cx);
        crate::thread::composer::view::bind(cx);
        crate::terminal::bind(cx);
    });
    let mut made = None;
    let slot = &mut made;
    let handle = open_window(&mut cx, size(px(window.0), px(window.1)), |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(state, None, window, cx));
        *slot = Some(workspace.clone());
        cx.new(|cx| Root::new(workspace, window, cx))
    });
    let mut rig = Rig {
        window: handle.into(),
        workspace: made.expect("the workspace"),
        cx,
    };
    let workspace = rig.workspace.clone();
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            workspace.update(cx, |w, cx| w.focus(window, cx))
        })
        .unwrap();
    rig.settle();
    rig
}

impl Rig {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    fn keys(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    fn open_thread(&mut self) {
        let workspace = self.workspace.clone();
        let id = self.cx.update(|cx| {
            let model = workspace.read(cx).model().clone();
            model.read(cx).snapshot().threads[0].id.clone()
        });
        self.cx.update(|cx| {
            let model = workspace.read(cx).model().clone();
            model.update(cx, |m, cx| m.open(&id, cx));
        });
        self.settle();
    }

    fn focus_id(&mut self) -> Option<FocusHandle> {
        self.cx
            .update_window(self.window, |_, window, cx| window.focused(cx))
            .unwrap()
    }

    /// The innermost observed element that holds the focus, control or not (for messages).
    fn focused_any(&mut self) -> String {
        let frame = layout(&mut self.cx, self.window);
        frame
            .dump()
            .entries
            .iter()
            .filter(|e| e.focused == Some(true))
            .max_by_key(|e| e.path.len())
            .map(|e| e.name())
            .unwrap_or_default()
    }

    /// The innermost named control that holds the focus.
    fn focused(&mut self) -> Option<Entry> {
        let frame = layout(&mut self.cx, self.window);
        frame
            .dump()
            .entries
            .iter()
            .filter(|e| {
                e.focused == Some(true)
                    && e.role.as_deref().is_some_and(|r| INTERACTIVE.contains(&r))
            })
            .max_by_key(|e| e.path.len())
            .cloned()
    }

    fn name(&mut self) -> String {
        let found = self.focused();
        found
            .map(|e| {
                format!(
                    "{} {:?} ({})",
                    e.role.unwrap_or_default(),
                    e.label,
                    e.path.last().cloned().unwrap_or_default()
                )
            })
            .unwrap_or_else(|| format!("(no control: {})", self.focused_any()))
    }

    /// Presses `keys` until the focus comes back to where the first press put it: the stops, in
    /// order. Fails when it does not come back within `limit` presses (a trap short of the start).
    fn walk(&mut self, keys: &str, limit: usize) -> Vec<(FocusHandle, String)> {
        self.keys(keys);
        let first = self.focus_id().expect("something is focused");
        let mut stops = vec![(first.clone(), self.name())];
        for _ in 0..limit {
            self.keys(keys);
            let at = self.focus_id().expect("the focus is never lost");
            if at == first {
                return stops;
            }
            assert!(
                !stops.iter().any(|(id, _)| *id == at),
                "{keys} goes round a part of the window without coming back to the start:\n{}",
                listing(&stops)
            );
            stops.push((at, self.name()));
        }
        panic!(
            "{keys} did not come round in {limit} presses:\n{}",
            listing(&stops)
        );
    }
}

fn listing(stops: &[(FocusHandle, String)]) -> String {
    stops
        .iter()
        .map(|(_, n)| n.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[core::prelude::v1::test]
fn tab_goes_round_every_control_of_the_frame_and_comes_back() {
    let mut state = UiState::default();
    state.right_panel.open = true;
    let mut rig = rig(state);
    rig.open_thread();
    let forward = rig.walk("tab", 200);
    let text = listing(&forward);
    assert!(forward.len() > 10, "only {} stops:\n{text}", forward.len());
    // The sidebar, the header's toggles, the message box and the right panel are all reached.
    for wanted in [
        "Toggle sidebar",
        "Projects and threads",
        "Settings",
        "\"Message\"",
        "Toggle right panel",
    ] {
        assert!(
            text.contains(wanted),
            "{wanted:?} is not a Tab stop:\n{text}"
        );
    }
    // Every stop is a control with a name. (One is GPUI Kit's own: the body of its diff view
    // takes the keyboard to scroll and has no role; progress/phase-8.md.)
    let nameless: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("(no control") && !l.ends_with("diff-body)"))
        .collect();
    assert!(
        nameless.is_empty(),
        "a Tab stop with no accessible control: {nameless:?}\n{text}"
    );
    // Shift+Tab goes the other way over the same stops.
    let back = rig.walk("shift-tab", 200);
    let ids = |stops: &[(FocusHandle, String)]| {
        let mut ids: Vec<String> = stops.iter().map(|(_, n)| n.clone()).collect();
        ids.sort();
        ids
    };
    assert_eq!(
        ids(&forward),
        ids(&back),
        "forward:\n{text}\nback:\n{}",
        listing(&back)
    );
}

#[core::prelude::v1::test]
fn enter_presses_the_focused_control() {
    let mut rig = rig(UiState::default());
    let workspace = rig.workspace.clone();
    for _ in 0..200 {
        rig.keys("tab");
        if rig.name().contains("Toggle sidebar") {
            break;
        }
    }
    assert!(rig.name().contains("Toggle sidebar"), "{}", rig.name());
    assert!(rig.cx.update(|cx| workspace.read(cx).state().sidebar.open));
    // GPUI clicks on the key's release.
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.key_down("enter", false, cx);
            window.key_up("enter", cx);
        })
        .unwrap();
    rig.settle();
    assert!(!rig.cx.update(|cx| workspace.read(cx).state().sidebar.open));
}

/// The details card's "Open in" row by keyboard (CP8.2.5): Tab reaches the button, then the
/// chevron; Enter or Space on the chevron opens the editor menu (its items named), Escape closes
/// it and the focus is back on the chevron.
#[core::prelude::v1::test]
fn the_details_cards_editor_menu_opens_from_the_keyboard_and_gives_the_focus_back() {
    let mut rig = rig_sized(UiState::default(), (1920., 1000.));
    rig.open_thread();
    let menu_items = |rig: &mut Rig| -> Vec<String> {
        let frame = layout(&mut rig.cx, rig.window);
        frame
            .dump()
            .entries
            .iter()
            .filter(|e| e.role.as_deref() == Some("MenuItem"))
            .filter_map(|e| e.label.clone())
            .collect()
    };
    let mut seen = Vec::new();
    for _ in 0..200 {
        rig.keys("tab");
        let name = rig.name();
        seen.push(name.clone());
        if name.contains("Open in ") {
            break;
        }
    }
    assert!(
        rig.name().contains("Open in "),
        "never reached:\n{}",
        seen.join("\n")
    );
    rig.keys("tab");
    assert!(rig.name().contains("Choose editor"), "{}", rig.name());
    let chevron = rig.focus_id();
    let press = |rig: &mut Rig, key: &str| {
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                window.key_down(key, false, cx);
                window.key_up(key, cx);
            })
            .unwrap();
        rig.settle();
    };
    for key in ["enter", "space"] {
        press(&mut rig, key);
        let items = menu_items(&mut rig);
        assert!(
            items.iter().any(|i| i == "File Explorer"),
            "{key} opens the menu: {items:?}"
        );
        rig.keys("escape");
        assert!(menu_items(&mut rig).is_empty(), "Escape closes it");
        assert_eq!(rig.focus_id(), chevron, "the focus is back on the chevron");
    }
}

#[core::prelude::v1::test]
fn the_terminal_keeps_tab_and_f6_leaves_it() {
    let mut rig = rig(UiState::default());
    rig.open_thread();
    rig.keys("ctrl-j");
    let terminal = rig.name();
    assert!(terminal.starts_with("Terminal "), "{terminal}");
    let inside = rig.focus_id();
    rig.keys("tab");
    rig.keys("shift-tab");
    assert_eq!(rig.focus_id(), inside, "Tab is the shell's");
    rig.keys("f6");
    assert_ne!(rig.focus_id(), inside, "F6 leaves the terminal");
    rig.keys("shift-f6");
    assert_eq!(rig.focus_id(), inside, "and Shift+F6 comes back");
}

#[core::prelude::v1::test]
fn a_question_holds_the_focus_until_it_is_closed_and_gives_it_back() {
    let mut rig = rig(UiState::default());
    rig.open_thread();
    let workspace = rig.workspace.clone();
    let sidebar = rig
        .cx
        .update(|cx| workspace.read(cx).sidebar_view().clone());
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            sidebar.update(cx, |s, cx| s.focus(window, cx))
        })
        .unwrap();
    rig.settle();
    let before = rig.focus_id();
    let id = rig.cx.update(|cx| {
        let model = workspace.read(cx).model().clone();
        model.read(cx).snapshot().threads[0].id.clone()
    });
    rig.cx
        .update(|cx| sidebar.update(cx, |s, cx| s.request_delete(&id, cx)));
    rig.settle();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..6 {
        rig.keys("tab");
        seen.insert(rig.name());
    }
    let seen: Vec<String> = seen.into_iter().collect();
    assert!(
        seen.iter()
            .all(|n| n.contains("confirm") || n.contains("AlertDialog")),
        "Tab left the question: {seen:?}"
    );
    assert!(
        seen.iter().any(|n| n.contains("confirm-accept")),
        "{seen:?}"
    );
    assert!(
        seen.iter().any(|n| n.contains("confirm-cancel")),
        "{seen:?}"
    );
    rig.keys("escape");
    assert!(rig.cx.update(|cx| sidebar.read(cx).confirming().is_none()));
    assert_eq!(rig.focus_id(), before, "the focus is back where it was");
}

#[core::prelude::v1::test]
fn the_palette_holds_the_focus_and_escape_gives_it_back() {
    let mut rig = rig(UiState::default());
    rig.open_thread();
    let before = rig.focus_id();
    rig.keys("ctrl-k");
    let inside = rig.focus_id();
    for _ in 0..4 {
        rig.keys("tab");
        assert_eq!(rig.focus_id(), inside, "Tab stays in the palette's field");
    }
    rig.keys("escape");
    assert_eq!(rig.focus_id(), before);
}
