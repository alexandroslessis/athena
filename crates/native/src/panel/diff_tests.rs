//! The diff tab's CP8.8 behaviour over the fixture repository (`super::fixture`, whose backend
//! answers the list and the hunks in two steps like the real core and records every read of
//! hunks): every file opens collapsed and a collapsed file's hunks are never read, a click anywhere
//! on a file's header (or Enter on it) opens and closes it while its buttons keep their own
//! clicks, the header is lit on hover and says whether it is open, the chosen scope is lifted in
//! the switcher, an opened file stays open across refreshes (Kit untouched when its hunks did not
//! change), and a load answered after a newer read is dropped. The same over a real core and real
//! repositories is in `real_tests.rs` (every kind of file).

use gpui_kit::{
    MouseButton,
    test::{TestEventExt as _, TestWindowExt as _},
};

use super::data::Scope;
use super::diff::{FileShow, HEADER_ROW, SCROLLBAR_STRIP};
use super::tests::{MEDIUM, Rig, rig, rig_in_root};
use crate::theme::DesignTheme as _;

/// The header of entry `ix` (the fixture's order: `assets/logo.png`, `Cargo.toml`,
/// `data/long.json`, `docs/guide/intro.md`, `notes/old.md`, `src/main.rs`, `tools/greet.py`).
fn header(ix: usize) -> String {
    format!("diff-file-row:{ix}")
}

const MAIN: &str = "src/main.rs";
const MAIN_IX: usize = 5;

impl Rig {
    fn show(&mut self, path: &str) -> FileShow {
        let panel = self.panel();
        self.cx.update(|cx| panel.read(cx).file_show(path))
    }

    /// The added and removed lines Kit holds for each file (0 for a header-only stub).
    fn kit_lines(&mut self) -> Vec<(String, usize)> {
        let panel = self.panel();
        self.cx.update(|cx| {
            panel
                .read(cx)
                .state()
                .read(cx)
                .files()
                .iter()
                .map(|f| (f.path().to_string(), f.additions() + f.deletions()))
                .collect()
        })
    }

    fn kit_collapsed(&mut self, path: &str) -> bool {
        let panel = self.panel();
        self.cx
            .update(|cx| panel.read(cx).state().read(cx).is_file_collapsed(path))
    }

    fn file_reads(&mut self) -> Vec<Vec<String>> {
        self.backend.diffs().file_reads.clone()
    }

    fn hover(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx)
            })
            .unwrap();
        self.settle();
    }

    pub(super) fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }
}

#[core::prelude::v1::test]
fn every_file_opens_collapsed_and_a_collapsed_files_hunks_are_never_read() {
    let mut rig = rig(MEDIUM, &[]);
    assert_eq!(rig.entries().len(), 7);
    // The list is read; no hunk is, and Kit holds header-only stubs (nothing to prepare).
    assert!(rig.file_reads().is_empty(), "{:?}", rig.file_reads());
    assert!(
        rig.kit_lines().iter().all(|(_, n)| *n == 0),
        "{:?}",
        rig.kit_lines()
    );
    assert_eq!(rig.show(MAIN), FileShow::Collapsed);

    // Opening one file reads that file's hunks, and only those.
    rig.click(&header(MAIN_IX));
    assert_eq!(rig.file_reads(), vec![vec![MAIN.to_string()]]);
    assert_eq!(rig.show(MAIN), FileShow::Open);
    assert!(!rig.kit_collapsed(MAIN));
    let lines = rig.kit_lines();
    assert_eq!(
        lines.iter().find(|(p, _)| p == MAIN).unwrap().1,
        6,
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .filter(|(p, _)| p != MAIN)
            .all(|(_, n)| *n == 0),
        "every other file is still a stub: {lines:?}"
    );
    // Closing and opening again reads nothing more.
    rig.click(&header(MAIN_IX));
    assert_eq!(rig.show(MAIN), FileShow::Collapsed);
    assert!(rig.kit_collapsed(MAIN));
    rig.click(&header(MAIN_IX));
    assert_eq!(rig.file_reads().len(), 1);
    assert!(!rig.kit_collapsed(MAIN));
}

#[core::prelude::v1::test]
fn a_click_anywhere_on_a_header_toggles_its_file_and_its_buttons_keep_their_clicks() {
    let mut rig = rig(MEDIUM, &[]);
    // Near the left edge (the letter), in the middle (the path), at the counts.
    let row = rig.layout().bounds(&header(MAIN_IX));
    for x in [row.origin.x + gpui_kit::px(4.), row.center().x] {
        let at = gpui_kit::point(x, row.center().y);
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        rig.settle();
        assert_eq!(rig.show(MAIN), FileShow::Open, "clicked at x {x:?}");
        rig.click(&header(MAIN_IX));
        assert_eq!(rig.show(MAIN), FileShow::Collapsed);
    }
    // "Open in editor" on a header opens the editor and leaves the file as it was. (A name
    // without `/`: the dump's names are paths of ids.)
    rig.click("diff-open:Cargo.toml");
    assert_eq!(rig.backend.diffs().opened.len(), 1);
    assert_eq!(
        rig.show("Cargo.toml"),
        FileShow::Collapsed,
        "the button's click is its own"
    );
    // So does Revert (it opens the file to show what would be reverted, and asks).
    rig.click("diff-revert:Cargo.toml");
    let panel = rig.panel();
    let asked = rig
        .cx
        .update(|cx| panel.read(cx).confirm().map(|c| c.path.clone()));
    assert_eq!(asked.as_deref(), Some("Cargo.toml"));
    assert_eq!(
        rig.show("Cargo.toml"),
        FileShow::Open,
        "a revert shows what it reverts"
    );
    let seen = rig
        .cx
        .update(|cx| panel.read(cx).confirm().and_then(|c| c.seen.clone()));
    assert!(seen.is_some(), "the confirmation is for the hunks read");
}

#[core::prelude::v1::test]
fn a_header_is_one_lit_row_without_an_arrow_and_says_whether_it_is_open() {
    let mut rig = rig(MEDIUM, &[]);
    let l = rig.layout();
    let palette = rig.cx.update(|cx| cx.design_theme().palette);
    let name = header(MAIN_IX);
    let row = l.bounds(&name);
    assert!(
        (row.size.height.as_f32() - HEADER_ROW).abs() < 0.5,
        "{row:?}"
    );
    // The row spans the diff's width (Kit's scrollbar aside).
    let code = l.bounds("diff-code");
    assert!(
        row.size.width.as_f32() >= code.size.width.as_f32() - 16.,
        "{row:?} in {code:?}"
    );
    // Its buttons are clear of Kit's scrollbar strip (it would take their clicks).
    let button = l.bounds("diff-revert:Cargo.toml");
    assert!(
        button.right().as_f32() <= code.right().as_f32() - SCROLLBAR_STRIP.as_f32(),
        "{button:?} under the scrollbar of {code:?}"
    );
    // Kit's collapse arrow is gone.
    assert!(
        l.dump()
            .entries
            .iter()
            .all(|e| !e.is_named("collapse-file")),
        "no arrow button"
    );
    let entry = l.get(&name).unwrap();
    assert_eq!(entry.role.as_deref(), Some("Button"));
    assert_eq!(entry.label.as_deref(), Some(MAIN));
    let mut c = l.check();
    c.background(&name, palette.background.hsla())
        .no_overflow(&name)
        .inside("diff-open:Cargo.toml", &header(1));
    c.assert();
    // Hovered anywhere: the whole row is lit.
    rig.hover(&name);
    let l = rig.layout();
    let mut c = l.check();
    c.state(&name, Some(true), None, None)
        .background(&name, palette.sidebar_accent.hsla());
    c.assert();
    // The keyboard (under Kit's `Root`, which owns Tab, as in the app): Tab reaches the header,
    // Enter opens it, Space closes it.
    let mut rig = rig_in_root(MEDIUM, &[]);
    let mut stops = Vec::new();
    let mut reached = false;
    for _ in 0..200 {
        rig.press("tab");
        let l = rig.layout();
        if l.get(&header(0)).ok().and_then(|e| e.focused) == Some(true) {
            reached = true;
            break;
        }
        if let Some(e) = l
            .dump()
            .entries
            .iter()
            .filter(|e| e.focused == Some(true))
            .last()
        {
            stops.push(e.name());
        }
    }
    assert!(
        reached,
        "Tab reaches the first file's header; it went: {stops:?}"
    );
    rig.press("enter");
    assert_eq!(rig.show("assets/logo.png"), FileShow::Open);
    rig.press("space");
    assert_eq!(rig.show("assets/logo.png"), FileShow::Collapsed);
}

#[core::prelude::v1::test]
fn the_chosen_scope_is_lifted_in_the_switcher() {
    let mut rig = rig(MEDIUM, &["src/main.rs"]);
    let palette = rig.cx.update(|cx| cx.design_theme().palette);
    let check = |rig: &mut Rig, chosen: &str| {
        let l = rig.layout();
        let mut c = l.check();
        for scope in Scope::ALL {
            let name = format!("diff-scope-{}", scope.id());
            if scope.id() == chosen {
                c.background(&name, palette.background.hsla())
                    .text_color(&name, palette.foreground.hsla());
            } else {
                c.text_color(&name, palette.muted_foreground.hsla());
                assert_ne!(
                    l.color_of(&name),
                    l.color_of(&format!("diff-scope-{chosen}")),
                    "{name} must not look chosen"
                );
            }
            c.inside(&name, "diff-scopes");
        }
        c.no_overflow("diff-scopes");
        c.assert();
        assert_eq!(
            l.get(&format!("diff-scope-{chosen}"))
                .unwrap()
                .role
                .as_deref(),
            Some("Tab")
        );
    };
    check(&mut rig, "tree");
    rig.click("diff-scope-turn");
    assert_eq!(rig.scope(), Scope::Turn);
    check(&mut rig, "turn");
    rig.click("diff-scope-branch");
    assert_eq!(rig.scope(), Scope::Branch);
    check(&mut rig, "branch");
    // At the narrowest window the segments wrap inside the toolbar.
    let mut small = rig_small();
    let l = small.layout();
    let mut c = l.check();
    c.no_overflow("diff-toolbar")
        .inside("diff-scope-branch", "diff-toolbar");
    c.assert();
}

fn rig_small() -> Rig {
    rig(super::tests::SMALL, &[])
}

#[core::prelude::v1::test]
fn an_open_file_stays_open_across_refreshes_and_kit_is_left_alone_when_nothing_changed() {
    let mut rig = rig(MEDIUM, &[]);
    rig.click(&header(1));
    rig.click(&header(3));
    assert_eq!(rig.file_reads().len(), 2);
    let before = rig.layout().bounds(&header(3));
    // A turn ends: the list is read again, and the opened files' hunks with it (one read).
    let panel = rig.panel();
    let id = |rig: &mut Rig| {
        let panel = panel.clone();
        rig.cx.update(|cx| panel.read(cx).load_id("Cargo.toml"))
    };
    let first = id(&mut rig);
    rig.cx
        .update(|cx| panel.update(cx, |p, cx| p.invalidate(cx)));
    rig.settle();
    let reads = rig.file_reads();
    assert_eq!(reads.len(), 3);
    let mut last = reads[2].clone();
    last.sort();
    assert_eq!(
        last,
        ["Cargo.toml", "docs/guide/intro.md"],
        "only the open files"
    );
    assert_eq!(rig.show("Cargo.toml"), FileShow::Open);
    assert_eq!(rig.show("docs/guide/intro.md"), FileShow::Open);
    // Same hunks: Kit kept its files, so nothing moved.
    assert_eq!(id(&mut rig), first);
    assert_eq!(rig.layout().bounds(&header(3)), before);

    // The agent changes an open file: its new hunks show, the file stays open.
    {
        let mut diffs = rig.backend.diffs();
        assert!(diffs.working.contains("features = [\"rt\"]"));
        diffs.working = diffs
            .working
            .replace("features = [\"rt\"]", "features = [\"rt\", \"fs\"]");
    }
    rig.cx
        .update(|cx| panel.update(cx, |p, cx| p.invalidate(cx)));
    rig.settle();
    assert_eq!(rig.show("Cargo.toml"), FileShow::Open);
    assert!(!rig.kit_collapsed("Cargo.toml"));
    assert_ne!(id(&mut rig), first, "the new hunks are shown");
}

#[core::prelude::v1::test]
fn a_load_answered_after_a_newer_read_is_dropped() {
    let mut rig = rig(MEDIUM, &[]);
    let panel = rig.panel();
    // Open a file of the working tree and switch to the branch's changes before it lands.
    rig.cx.update(|cx| {
        panel.update(cx, |p, cx| {
            p.set_expanded("notes/old.md", true, cx);
            p.set_scope(Scope::Branch, cx);
        })
    });
    rig.settle();
    assert_eq!(rig.scope(), Scope::Branch);
    assert_eq!(rig.paths(), ["Cargo.toml", "src/main.rs", "tools/greet.py"]);
    let kit: Vec<String> = rig.kit_lines().into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        kit,
        ["Cargo.toml", "src/main.rs", "tools/greet.py"],
        "no file of the old scope"
    );
    assert!(!rig.cx.update(|cx| panel.read(cx).is_loaded("notes/old.md")));
    // A read of hunks that fails says so under the header, and opening the file again retries.
    rig.backend.diffs().files_failure = Some("git did not answer".into());
    rig.click(&header(0));
    assert!(
        matches!(rig.show("Cargo.toml"), FileShow::Failed(_)),
        "{:?}",
        rig.show("Cargo.toml")
    );
    assert!(rig.layout().get("diff-file-note:0").is_ok());
    rig.click(&header(0));
    rig.click(&header(0));
    assert_eq!(rig.show("Cargo.toml"), FileShow::Open);
}

#[core::prelude::v1::test]
fn a_file_opened_while_another_scope_is_read_does_not_land_in_it() {
    // CP8.8 review: the scope switches first, then a file of the list still shown (the working
    // tree's) is opened; its hunks must not be kept once the new scope's list is shown.
    let mut rig = rig(MEDIUM, &[]);
    let panel = rig.panel();
    rig.cx.update(|cx| {
        panel.update(cx, |p, cx| {
            p.set_scope(Scope::Branch, cx);
            p.set_expanded("notes/old.md", true, cx);
        })
    });
    rig.settle();
    assert_eq!(rig.paths(), ["Cargo.toml", "src/main.rs", "tools/greet.py"]);
    assert!(!rig.cx.update(|cx| panel.read(cx).is_loaded("notes/old.md")));
}

#[core::prelude::v1::test]
fn opening_a_file_from_a_card_while_the_working_tree_is_read_shows_the_turn() {
    // The panel is hidden; "Open diff" on a card shows it: the first read (the working tree)
    // starts, then the scope moves to the turn: the turn must be read, not left under it.
    let mut rig = rig(MEDIUM, &["src/main.rs"]);
    rig.toggle_panel();
    rig.dispatch(crate::thread::OpenDiffTab {
        path: Some(MAIN.into()),
    });
    assert_eq!(rig.scope(), Scope::Turn);
    let reads = rig.backend.diffs().reads.clone();
    assert_eq!(
        reads.last().map(|r| r.scope),
        Some(Scope::Turn),
        "{reads:?}"
    );
    assert_eq!(rig.paths(), ["src/main.rs"]);
    assert_eq!(rig.show(MAIN), FileShow::Open, "opened from the card");
}

// --- the divider between the file list and the diff ---------------------------------------------

impl Rig {
    fn list_h(&mut self) -> f32 {
        self.layout().bounds("diff-list").size.height.as_f32()
    }

    fn drag_divider_to(&mut self, y: f32) {
        let from = self.layout().bounds("diff-divider").center();
        let to = gpui_kit::point(from.x, gpui_kit::px(y));
        self.cx
            .update_window(self.window, |_, window, cx| window.drag(from, to, cx))
            .unwrap();
        self.settle();
    }

    fn double_click_divider(&mut self) {
        use gpui_kit::{Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        let at = self.layout().bounds("diff-divider").center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                for count in [1, 2] {
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: Modifiers::default(),
                            click_count: count,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    window.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: Modifiers::default(),
                            click_count: count,
                        }),
                        cx,
                    );
                }
            })
            .unwrap();
        self.settle();
    }

    fn remembered(&mut self) -> Option<f32> {
        let ws = self.workspace.clone();
        self.cx.update(|cx| ws.read(cx).state().diff_list)
    }
}

#[core::prelude::v1::test]
fn the_divider_under_the_file_list_drags_within_its_limits_and_is_remembered() {
    use super::diff::{DIFF_MIN, LIST_MIN, LIST_ROW};
    let mut rig = rig(MEDIUM, &[]);
    // Seven files: the list is as tall as its rows, the divider on its lower border.
    assert_eq!(rig.list_h(), 7. * LIST_ROW);
    let l = rig.layout();
    let mut check = l.check();
    check.inside("diff-divider", "diff-sections");
    check.assert();
    let border = l.bounds("diff-list-box").bottom().as_f32();
    let divider = l.bounds("diff-divider");
    assert!(divider.top().as_f32() < border && divider.bottom().as_f32() > border);
    assert_eq!(rig.remembered(), None);

    // Down: the list ends at the pointer, and the frame remembers it.
    let top = l.bounds("diff-sections").top().as_f32();
    rig.drag_divider_to(top + 300.);
    assert_eq!(rig.list_h(), 300.);
    assert_eq!(rig.remembered(), Some(300.));

    // Far down: the diff keeps its share. Far up: two rows.
    rig.drag_divider_to(2000.);
    let l = rig.layout();
    let area = l.bounds("diff-sections").size.height.as_f32();
    assert_eq!(rig.list_h(), area - DIFF_MIN);
    assert!(l.bounds("diff-view").size.height.as_f32() >= DIFF_MIN - 2.);
    rig.drag_divider_to(0.);
    assert_eq!(rig.list_h(), LIST_MIN);
    assert_eq!(rig.remembered(), Some(LIST_MIN));

    // A double click: as tall as its rows again, and nothing is remembered.
    rig.double_click_divider();
    assert_eq!(rig.list_h(), 7. * LIST_ROW);
    assert_eq!(rig.remembered(), None);
}

#[core::prelude::v1::test]
fn a_window_too_small_for_the_height_chosen_shrinks_the_list_and_keeps_the_choice() {
    use super::diff::DIFF_MIN;
    // What `native-ui.json` gives a window lower than the one it was chosen in.
    let mut rig = rig(super::tests::SMALL, &[]);
    rig.panel_do(|p, cx| p.set_list_height(Some(400.), cx));
    let l = rig.layout();
    let area = l.bounds("diff-sections").size.height.as_f32();
    assert!(area - DIFF_MIN < 400.);
    assert_eq!(rig.list_h(), area - DIFF_MIN);
    assert!(l.bounds("diff-view").size.height.as_f32() >= DIFF_MIN - 2.);
    assert_eq!(rig.panel_do(|p, _| p.list_height()), Some(400.), "kept for a larger window");
}

#[core::prelude::v1::test]
fn the_list_height_follows_the_rules() {
    use super::diff::{DIFF_MIN, LIST_MIN, LIST_ROW, list_height_for};
    // Not dragged: as tall as the rows, up to seven; one file is one row.
    assert_eq!(list_height_for(None, 3, 0.), 3. * LIST_ROW);
    assert_eq!(list_height_for(None, 30, 0.), 7. * LIST_ROW);
    assert_eq!(list_height_for(None, 1, 0.), LIST_ROW);
    // Dragged: what was chosen, never under two rows.
    assert_eq!(list_height_for(Some(300.), 3, 0.), 300.);
    assert_eq!(list_height_for(Some(10.), 3, 0.), LIST_MIN);
    // Little room: the diff keeps its share, the list its minimum.
    assert_eq!(list_height_for(Some(300.), 3, 350.), 350. - DIFF_MIN);
    assert_eq!(list_height_for(Some(300.), 3, 100.), LIST_MIN);
    assert_eq!(list_height_for(None, 30, 250.), 250. - DIFF_MIN);
}
