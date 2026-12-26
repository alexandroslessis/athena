//! The diff tab's two pages over the fixture repository (`super::fixture`, whose backend answers the
//! list and the hunks in two steps like the real core and records every read of hunks): the list
//! has the panel to itself and reads no hunk; a row opens its file's diff in the list's place, read
//! then and alone, inline first, with a way back by the pointer and the keys; the chosen scope is
//! lifted in the switcher; an open file stays open across refreshes while it is changed (Kit
//! untouched when its hunks did not change), and an answer nobody waits for any more is dropped.
//! The same over a real core and real repositories is in `real_tests.rs` (every kind of file) and
//! `folder_tests.rs` (another folder of the project).

use super::data::Scope;
use super::diff::FileShow;
use super::tests::{MEDIUM, Rig, SMALL, rig, rig_in_root};
use crate::theme::DesignTheme as _;
use gpui_kit::test::TestWindowExt as _;

const MAIN: &str = "src/main.rs";
/// The rows are `assets/logo.png`, `Cargo.toml`, `data/long.json`, `docs/guide/intro.md`,
/// `notes/old.md`, `src/main.rs`, `tools/greet.py`.
const MAIN_ROW: &str = "diff-row:5";

impl Rig {
    fn show(&mut self) -> Option<FileShow> {
        self.panel_do(|p, _| p.file_show())
    }

    fn open_path(&mut self) -> Option<String> {
        self.panel_do(|p, _| p.open_path().map(str::to_string))
    }

    /// The files Kit holds, with their added and removed lines.
    fn kit_lines(&mut self) -> Vec<(String, usize)> {
        let panel = self.panel();
        self.cx.update(|cx| {
            let state = panel.read(cx).state().read(cx);
            state
                .files()
                .iter()
                .map(|f| (f.path().to_string(), f.additions() + f.deletions()))
                .collect()
        })
    }

    fn file_reads(&mut self) -> Vec<Vec<String>> {
        self.backend.diffs().file_reads.clone()
    }

    pub(super) fn press(&mut self, keys: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        self.settle();
    }

    /// Presses Tab until `name` has the keyboard.
    fn tab_to(&mut self, name: &str) {
        let mut stops = Vec::new();
        for _ in 0..200 {
            self.press("tab");
            let l = self.layout();
            if l.get(name).ok().and_then(|e| e.focused) == Some(true) {
                return;
            }
            let focused = l.dump().entries.iter().rfind(|e| e.focused == Some(true));
            stops.extend(focused.map(|e| e.name()));
        }
        panic!("Tab does not reach {name}; it went: {stops:?}");
    }
}

#[core::prelude::v1::test]
fn a_row_opens_its_files_diff_in_the_lists_place_and_back_returns() {
    let mut rig = rig(MEDIUM, &[]);
    assert_eq!(rig.entries().len(), 7);
    // The list is read; no hunk is, and Kit holds nothing to prepare.
    assert!(rig.file_reads().is_empty(), "{:?}", rig.file_reads());
    assert!(rig.kit_lines().is_empty());
    assert_eq!(rig.show(), None);

    // Opening a file reads that file's hunks, and only those.
    rig.click(MAIN_ROW);
    assert_eq!(rig.file_reads(), [[MAIN]]);
    assert_eq!(rig.show(), Some(FileShow::Open));
    assert_eq!(rig.kit_lines(), [(MAIN.to_string(), 6)]);
    let l = rig.layout();
    assert!(l.get("diff-list").is_err() && l.get("diff-toolbar").is_err());
    let (code, panel) = (l.bounds("diff-code"), l.bounds("diff-panel"));
    assert_eq!(code.top(), l.bounds("diff-subbar").bottom());
    assert_eq!(code.bottom(), panel.bottom(), "the diff has the rest of the panel");

    // Back: the list as it was, and Kit has let go of the file.
    rig.click("diff-back");
    assert_eq!(rig.show(), None);
    assert!(rig.kit_lines().is_empty());
    assert!(rig.layout().get(MAIN_ROW).is_ok());

    // A binary file and a renamed one open as well.
    rig.click("diff-row:0");
    assert_eq!(rig.open_path().as_deref(), Some("assets/logo.png"));
    assert_eq!(rig.show(), Some(FileShow::Open));
    rig.click("diff-back");
    rig.click("diff-row:3");
    assert_eq!(rig.open_path().as_deref(), Some("docs/guide/intro.md"));
}

#[core::prelude::v1::test]
fn a_file_opens_inline_and_the_switch_shows_it_side_by_side() {
    for window in [SMALL, MEDIUM] {
        let mut rig = rig(window, &[]);
        rig.click(MAIN_ROW);
        let l = rig.layout();
        let mut c = l.check();
        for name in ["diff-back", "diff-file-path", "diff-open", "diff-revert"] {
            c.inside(name, "diff-file-header");
        }
        for name in ["diff-file-letter", "diff-file-stat", "diff-wrap", "diff-modes"] {
            c.inside(name, "diff-subbar");
        }
        c.apart("diff-file-stat", "diff-wrap")
            .no_overflow("diff-file-header")
            .no_overflow("diff-subbar");
        c.assert();
        let flags = |rig: &mut Rig| rig.panel_do(|p, _| (p.is_split(), p.is_wrapped()));
        assert_eq!(flags(&mut rig), (false, true), "inline, wrapped");
        rig.click("diff-mode-split");
        assert_eq!(flags(&mut rig), (true, true));
        // It holds for the next file too, and the way back is there.
        rig.click("diff-back");
        rig.click("diff-row:1");
        assert_eq!(flags(&mut rig).0, true);
        rig.click("diff-mode-inline");
        assert_eq!(flags(&mut rig).0, false);
        rig.click("diff-wrap");
        assert_eq!(flags(&mut rig), (false, false));
    }
}

#[core::prelude::v1::test]
fn the_keys_open_a_file_and_go_back() {
    // Under Kit's `Root`, which owns Tab, as in the app.
    let mut rig = rig_in_root(MEDIUM, &[]);
    rig.tab_to("diff-row:1");
    rig.press("enter");
    assert_eq!(rig.open_path().as_deref(), Some("Cargo.toml"));
    // The keyboard is in the panel still: the next stop is Back.
    rig.press("tab");
    let l = rig.layout();
    assert_eq!(l.get("diff-back").unwrap().focused, Some(true));
    rig.press("enter");
    assert_eq!(rig.open_path(), None);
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
    let mut small = self::rig(SMALL, &[]);
    let l = small.layout();
    let mut c = l.check();
    c.no_overflow("diff-toolbar")
        .inside("diff-scope-branch", "diff-toolbar");
    c.assert();
}

#[core::prelude::v1::test]
fn an_open_file_stays_open_across_refreshes_while_it_is_changed() {
    let mut rig = rig(MEDIUM, &[]);
    rig.click("diff-row:1");
    let first = rig.panel_do(|p, _| p.load_id());
    assert!(first.is_some());
    // A turn ends: the list is read again, and the open file's hunks with it.
    rig.panel_do(|p, cx| p.invalidate(cx));
    assert_eq!(rig.file_reads(), [["Cargo.toml"], ["Cargo.toml"]]);
    assert_eq!(rig.show(), Some(FileShow::Open));
    // Same hunks: Kit kept its file, so nothing moved.
    assert_eq!(rig.panel_do(|p, _| p.load_id()), first);

    // The agent changes the file: its new hunks show.
    {
        let mut diffs = rig.backend.diffs();
        assert!(diffs.working.contains("features = [\"rt\"]"));
        diffs.working = diffs
            .working
            .replace("features = [\"rt\"]", "features = [\"rt\", \"fs\"]");
    }
    rig.panel_do(|p, cx| p.invalidate(cx));
    assert_eq!(rig.open_path().as_deref(), Some("Cargo.toml"));
    assert_eq!(rig.show(), Some(FileShow::Open));
    assert_ne!(rig.panel_do(|p, _| p.load_id()), first, "the new hunks are shown");

    // It is committed: no longer changed, so the list shows again.
    rig.backend.diffs().working = super::fixture::rust_file();
    rig.panel_do(|p, cx| p.invalidate(cx));
    assert_eq!(rig.open_path(), None);
    assert_eq!(rig.paths(), [MAIN]);
}

#[core::prelude::v1::test]
fn an_answer_nobody_waits_for_is_dropped_and_a_failed_read_can_be_tried_again() {
    let mut rig = rig(MEDIUM, &[]);
    // A file opened, and another scope chosen before its hunks land; and the other way round
    // (the list still shown is the old scope's).
    for scope_first in [false, true] {
        rig.panel_do(|p, cx| p.set_scope(Scope::WorkingTree, cx));
        rig.panel_do(|p, cx| {
            if scope_first {
                p.set_scope(Scope::Branch, cx);
            }
            p.open_file("notes/old.md", cx);
            p.set_scope(Scope::Branch, cx);
        });
        assert_eq!(rig.paths(), ["Cargo.toml", MAIN, "tools/greet.py"]);
        assert_eq!(rig.open_path(), None, "not a file of this scope");
        assert!(rig.kit_lines().is_empty());
    }
    // One file, then another before the first lands: the second is shown.
    rig.panel_do(|p, cx| {
        p.open_file("Cargo.toml", cx);
        p.open_file(MAIN, cx);
    });
    assert_eq!(rig.kit_lines(), [(MAIN.to_string(), 6)]);
    rig.click("diff-back");
    // A read of hunks that fails says so, and is tried again.
    rig.backend.diffs().files_failure = Some("git did not answer".into());
    rig.click("diff-row:0");
    assert!(matches!(rig.show(), Some(FileShow::Failed(_))), "{:?}", rig.show());
    assert!(rig.layout().get("diff-file-failed").is_ok());
    rig.click("diff-file-retry");
    assert_eq!(rig.show(), Some(FileShow::Open));
}

#[core::prelude::v1::test]
fn opening_a_file_from_a_card_while_the_working_tree_is_read_shows_the_turn() {
    // The panel is hidden; "Open diff" on a card shows it: the first read (the working tree)
    // starts, then the scope moves to the turn: the turn must be read, not left under it.
    let mut rig = rig(MEDIUM, &[MAIN]);
    rig.toggle_panel();
    let card = |path: &str| crate::thread::OpenDiffTab {
        path: Some(path.into()),
    };
    rig.dispatch(card(MAIN));
    assert_eq!(rig.scope(), Scope::Turn);
    let reads = rig.backend.diffs().reads.clone();
    assert_eq!(
        reads.last().map(|r| r.scope),
        Some(Scope::Turn),
        "{reads:?}"
    );
    assert_eq!(rig.paths(), [MAIN]);
    assert_eq!(rig.open_path().as_deref(), Some(MAIN), "opened from the card");
    assert_eq!(rig.show(), Some(FileShow::Open));
    // A file that is not among the changes read: they are read again, and the list shows. It does
    // not open by itself later.
    rig.dispatch(card("Cargo.toml"));
    assert_eq!(rig.backend.diffs().reads.len(), reads.len() + 1);
    assert_eq!(rig.open_path(), None);
    rig.panel_do(|p, cx| p.set_scope(Scope::WorkingTree, cx));
    assert!(rig.paths().contains(&"Cargo.toml".to_string()));
    assert_eq!(rig.open_path(), None);
}
