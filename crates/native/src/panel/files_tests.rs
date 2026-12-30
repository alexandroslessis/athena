//! The Files tab, headless with real text: the tree (lazy listings, what git ignores, keys, the
//! layout at three window sizes), the file view for every kind of file (source, markdown, SVG,
//! picture, binary, lossy, large), jump to a line, every refusal, "Open in editor", "Diff", and
//! what the app's file-link action does. Over the fixture backend's virtual project, and over real
//! temporary folders ([`Source::Disk`]) where `.gitignore` files or the disk's own behaviour
//! matter. The finder is in `finder_tests.rs`; the disk rules themselves are in `fs.rs`.

use gpui_kit::Entity;

use super::Tab;
use super::files::{self, FilesPanel, Mode};
use super::files::{TreeActivate, TreeCollapse, TreeDown, TreeExpand, TreeFirst, TreeLast, TreeUp};
use super::fixture_files::Source;
use super::fs::Refused;
use super::tests::{LARGE, MEDIUM, Rig, SMALL, rig};
use super::viewer::{FileView, Kind, ViewMode};
use crate::thread::{OpenFileInPanel, OpenSkillInPanel};

pub(super) fn files_rig(window: (f32, f32)) -> Rig {
    let mut rig = rig(window, &[]);
    rig.cx.update(|cx| {
        files::bind(cx);
        super::finder::bind(cx);
    });
    rig
}

/// Opens the Files tab (its first read happens now).
pub(super) fn go_files(rig: &mut Rig) {
    rig.click("panel-tab-files");
}

pub(super) fn files_panel(rig: &mut Rig) -> Entity<FilesPanel> {
    let right = rig.right();
    rig.cx.update(|cx| right.read(cx).files().clone())
}

pub(super) fn view(rig: &mut Rig) -> Entity<FileView> {
    let files = files_panel(rig);
    rig.cx.update(|cx| files.read(cx).view().clone())
}

/// The visible rows as `depth * 2 spaces + name`.
fn rows(rig: &mut Rig) -> Vec<String> {
    let files = files_panel(rig);
    rig.cx.update(|cx| {
        files
            .read(cx)
            .tree()
            .rows()
            .iter()
            .map(|r| format!("{}{}", "  ".repeat(r.depth), r.name))
            .collect()
    })
}

fn row_ix(rig: &mut Rig, path: &str) -> usize {
    let files = files_panel(rig);
    rig.cx
        .update(|cx| files.read(cx).tree().row_of(path))
        .unwrap_or_else(|| panic!("{path} is not a visible row"))
}

fn click_row(rig: &mut Rig, path: &str) {
    let ix = row_ix(rig, path);
    rig.click(&format!("file-row:{ix}"));
}

fn lists(rig: &mut Rig) -> Vec<String> {
    let files = files_panel(rig);
    rig.cx.update(|cx| files.read(cx).lists().to_vec())
}

fn selected(rig: &mut Rig) -> Option<String> {
    let files = files_panel(rig);
    rig.cx
        .update(|cx| files.read(cx).tree().selected().map(str::to_string))
}

fn mode(rig: &mut Rig) -> Mode {
    let files = files_panel(rig);
    rig.cx.update(|cx| files.read(cx).mode())
}

fn open_link(rig: &mut Rig, path: &str, line: Option<u32>) {
    rig.dispatch(OpenFileInPanel {
        path: path.to_string(),
        line,
    });
    // A read, a decode and a tree catching up: a few turns of the executor.
    for _ in 0..4 {
        rig.settle();
    }
}

fn kind(rig: &mut Rig) -> Option<Kind> {
    let v = view(rig);
    rig.cx.update(|cx| v.read(cx).kind())
}

fn refused(rig: &mut Rig) -> Option<Refused> {
    let v = view(rig);
    rig.cx.update(|cx| v.read(cx).refused().cloned())
}

fn editor_text(rig: &mut Rig) -> String {
    let v = view(rig);
    rig.cx.update(|cx| {
        let editor = v.read(cx).editor().expect("a code editor").clone();
        editor.read(cx).text().to_string()
    })
}

fn shown(rig: &mut Rig) -> Option<String> {
    let v = view(rig);
    rig.cx.update(|cx| v.read(cx).shown().map(str::to_string))
}

// --- a skill's text (CP11.11) -----------------------------------------------------------------------

fn open_skill(rig: &mut Rig, name: &str) {
    rig.dispatch(OpenSkillInPanel {
        name: name.to_string(),
    });
    for _ in 0..4 {
        rig.settle();
    }
}

#[core::prelude::v1::test]
fn a_skill_opens_rendered_and_read_only_and_leaves_the_tree_and_the_diff_alone() {
    let mut rig = files_rig(MEDIUM);
    rig.toggle_panel();
    open_skill(&mut rig, "deploy-checklist");
    assert!(rig.state(|s| s.right_panel.open), "the panel opens for it");
    assert_eq!(kind(&mut rig), Some(Kind::Markdown));
    assert_eq!(mode(&mut rig), Mode::File);
    let v = view(&mut rig);
    let (skill, asked) = rig.cx.update(|cx| {
        let v = v.read(cx);
        (v.skill().map(str::to_string), v.asked().map(str::to_string))
    });
    assert_eq!(skill.as_deref(), Some("deploy-checklist"));
    assert_eq!(asked.as_deref(), Some("deploy-checklist/SKILL.md"));
    // It is no file of the project: nothing is revealed, no diff, no editor, no settings button.
    assert_eq!(shown(&mut rig), None);
    assert_eq!(selected(&mut rig), None);
    let l = rig.layout();
    for absent in ["file-editor", "file-diff", "file-skill-settings"] {
        assert!(l.get(absent).is_err(), "{absent}");
    }
    let meta = rig.cx.update(|cx| v.read(cx).skill_meta());
    assert_eq!(meta, ["Built in", "Read only"]);
    l.check()
        .inside("file-subbar", "file-view")
        .no_overflow("file-subbar")
        .assert();
    // The switch shows its source; the copies are the whole text and the file's own path.
    rig.click("file-mode-source");
    assert!(editor_text(&mut rig).starts_with("---\nname: deploy-checklist\n"));
    let clipboard = |rig: &mut Rig| {
        rig.cx
            .update(|cx| cx.read_from_clipboard().and_then(|i| i.text()))
            .unwrap_or_default()
    };
    rig.click("file-copy-contents");
    assert!(clipboard(&mut rig).starts_with("---\nname: deploy-checklist\n"));
    rig.click("file-copy-path");
    assert!(clipboard(&mut rig).ends_with("\\deploy-checklist\\SKILL.md"));
    // Back is the tree, and a file after it is a file again.
    rig.click("file-back");
    assert_eq!(mode(&mut rig), Mode::Tree);
    open_link(&mut rig, "README.md", None);
    assert_eq!(shown(&mut rig).as_deref(), Some("README.md"));
    assert!(rig.layout().get("file-editor").is_ok());
}

#[core::prelude::v1::test]
fn a_skill_of_the_users_own_offers_its_settings_and_a_missing_one_says_so() {
    let mut rig = files_rig(MEDIUM);
    open_skill(&mut rig, "release-notes");
    let v = view(&mut rig);
    let meta = rig.cx.update(|cx| v.read(cx).skill_meta());
    assert_eq!(meta, ["Your skill"]);
    assert!(rig.layout().get("file-skill-settings").is_ok());
    open_skill(&mut rig, "gone");
    let why = refused(&mut rig).expect("a refusal").message();
    assert!(why.contains("no skill named 'gone'"), "{why}");
    let l = rig.layout();
    for absent in ["file-editor", "file-open-editor", "file-copy-path"] {
        assert!(l.get(absent).is_err(), "{absent}");
    }
}

#[core::prelude::v1::test]
fn a_skills_contents_are_copied_as_they_are_in_its_file() {
    let mut rig = files_rig(MEDIUM);
    open_skill(&mut rig, "release-notes");
    let content = "# Ship\n\nA joined \u{1f469}\u{200d}\u{1f4bb} and a \u{200b} space.\n";
    let document = athena_core::skills::SkillDocument {
        name: "release-notes".into(),
        content: content.into(),
        path: String::new(),
        origin: "Bundle",
        read_only: false,
    };
    let v = view(&mut rig);
    rig.cx
        .update(|cx| v.update(cx, |v, cx| v.show_skill("release-notes", Ok(document), cx)));
    rig.settle();
    rig.click("file-copy-contents");
    let copied = rig
        .cx
        .update(|cx| cx.read_from_clipboard().and_then(|i| i.text()));
    assert_eq!(copied.as_deref(), Some(content));
    // A bundle has no file: no path to copy, nothing to edit.
    let l = rig.layout();
    for absent in ["file-copy-path", "file-skill-settings"] {
        assert!(l.get(absent).is_err(), "{absent}");
    }
}

// --- the tree ---------------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn the_tab_reads_only_the_root_and_a_folder_only_when_it_is_opened() {
    let mut rig = files_rig(MEDIUM);
    // Not on the Files tab yet: nothing was read.
    assert!(lists(&mut rig).is_empty());
    go_files(&mut rig);
    assert_eq!(lists(&mut rig), [""]);
    assert_eq!(
        rows(&mut rig),
        [
            "assets",
            "crates",
            "data",
            "docs",
            "outside",
            "src",
            "tools",
            "Cargo.toml",
            "README.md"
        ]
    );
    click_row(&mut rig, "src");
    assert_eq!(lists(&mut rig), ["", "src"]);
    assert!(rows(&mut rig).contains(&"  lib.rs".to_string()));
    // Closed and opened again: not read again. The ignored folders were never read.
    click_row(&mut rig, "src");
    click_row(&mut rig, "src");
    assert_eq!(lists(&mut rig), ["", "src"]);
    // What git ignores is left out until the eye is on, and then marked.
    rig.click("files-hidden");
    let files = files_panel(&mut rig);
    let ignored: Vec<String> = rig.cx.update(|cx| {
        files
            .read(cx)
            .tree()
            .rows()
            .iter()
            .filter(|r| r.ignored)
            .map(|r| r.name.clone())
            .collect()
    });
    assert_eq!(ignored, ["node_modules", "target", "debug.log"]);
    // Opening an ignored folder lists it as ignored (everything in it is).
    click_row(&mut rig, "target");
    let log = rig.backend.project().listed.clone();
    assert_eq!(log.last().unwrap().1, "target");
    assert!(
        log.last().unwrap().2,
        "listed as the inside of an ignored folder"
    );
    assert!(rows(&mut rig).contains(&"  debug".to_string()));
}

#[core::prelude::v1::test]
fn a_hidden_panel_reads_nothing_and_another_thread_starts_over() {
    let mut rig = files_rig(MEDIUM);
    rig.toggle_panel();
    rig.open("t2");
    assert!(lists(&mut rig).is_empty());
    rig.toggle_panel();
    go_files(&mut rig);
    assert_eq!(lists(&mut rig), [""]);
    assert_eq!(rig.backend.project().listed.last().unwrap().0, "t2");
    click_row(&mut rig, "src");
    rig.open("t1");
    // The tree and the file were forgotten; the tab reads the root again for the new thread.
    assert_eq!(rows(&mut rig).len(), 9);
    assert_eq!(lists(&mut rig), [""]);
    assert_eq!(mode(&mut rig), Mode::Tree);
}

#[core::prelude::v1::test]
fn the_tree_lays_out_at_three_window_sizes_with_names_that_never_overflow() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = files_rig(window);
        {
            // A name far longer than the panel.
            let mut project = rig.backend.project();
            if let Source::Virtual(p) = &mut project.source {
                p.files.insert(
                    format!("{}.txt", "very-long-file-name-".repeat(12)),
                    b"x".to_vec(),
                );
            }
        }
        go_files(&mut rig);
        click_row(&mut rig, "src");
        click_row(&mut rig, "src/util");
        let n = rows(&mut rig).len();
        let l = rig.layout();
        let mut c = l.check();
        c.inside("files-panel", "right-panel")
            .inside("files-toolbar", "files-panel")
            .inside("files-list", "files-panel")
            .same_row("files-refresh", "files-search")
            .same_row("files-search", "files-collapse")
            .same_height(&["files-refresh", "files-collapse", "files-search"])
            .inside("files-search", "files-toolbar")
            .no_overflow("files-toolbar");
        for i in 0..n {
            // A row cut by the bottom of the list is drawn only in part.
            let Ok(row) = l.get(&format!("file-row:{i}")) else {
                continue;
            };
            let list = l.bounds("files-list");
            if row.bounds.origin.y + row.bounds.size.height > list.origin.y + list.size.height {
                continue;
            }
            c.inside(&format!("file-row:{i}"), "files-list")
                .same_row(&format!("file-row:{i}"), &format!("file-name:{i}"))
                .same_row(&format!("file-row:{i}"), &format!("file-icon:{i}"))
                .inside(&format!("file-name:{i}"), &format!("file-row:{i}"));
        }
        c.assert();
        assert_eq!(l.bounds("files-toolbar").size.height.as_f32(), 40.);
        let x = |name: &str| l.bounds(name).origin.x.as_f32();
        let y = |name: &str| l.bounds(name).origin.y.as_f32();
        // Rows are stacked at a fixed step; depth 0 rows share an icon column; each level of
        // folders moves its icon right by the same indent.
        for i in 1..n.min(10) {
            assert_eq!(
                y(&format!("file-row:{i}")) - y("file-row:0"),
                i as f32 * files::ROW_HEIGHT
            );
        }
        let src = row_ix(&mut rig, "src");
        let util = row_ix(&mut rig, "src/util");
        let lib = row_ix(&mut rig, "src/lib.rs");
        let strings = row_ix(&mut rig, "src/util/strings.rs");
        let icon = |ix: usize| x(&format!("file-icon:{ix}"));
        assert_eq!(icon(src), icon(0), "depth 0 icons align");
        assert_eq!(icon(lib) - icon(src), files::INDENT);
        assert_eq!(icon(strings) - icon(util), files::INDENT);
        // A folder's chevron sits left of its icon; a file keeps the same column free.
        assert!(x(&format!("file-chevron:{src}")) < icon(src));
        assert_eq!(x(&format!("file-chevron:{src}")), x("file-chevron:0"));
    }
}

#[core::prelude::v1::test]
fn the_keys_walk_the_tree_open_folders_and_open_files() {
    let mut rig = files_rig(MEDIUM);
    go_files(&mut rig);
    // A click on a folder opens it and gives the tree the focus.
    click_row(&mut rig, "docs");
    assert_eq!(selected(&mut rig).as_deref(), Some("docs"));
    rig.dispatch(TreeDown);
    assert_eq!(selected(&mut rig).as_deref(), Some("docs/guide"));
    rig.dispatch(TreeExpand);
    rig.dispatch(TreeExpand);
    assert_eq!(selected(&mut rig).as_deref(), Some("docs/guide/intro.md"));
    rig.dispatch(TreeCollapse);
    assert_eq!(selected(&mut rig).as_deref(), Some("docs/guide"));
    rig.dispatch(TreeCollapse);
    assert!(
        !rows(&mut rig).contains(&"    intro.md".to_string()),
        "Left closed the folder"
    );
    rig.dispatch(TreeLast);
    assert_eq!(selected(&mut rig).as_deref(), Some("README.md"));
    rig.dispatch(TreeDown);
    assert_eq!(
        selected(&mut rig).as_deref(),
        Some("README.md"),
        "the end stays the end"
    );
    rig.dispatch(TreeFirst);
    assert_eq!(selected(&mut rig).as_deref(), Some("assets"));
    // Ctrl+Shift+Enter opens the selected row in its default app (the fixture only notes it).
    rig.dispatch(super::files::TreeOpenDefault);
    assert!(rig.backend.project().shown.contains(&"open-default assets".to_string()));
    rig.dispatch(TreeUp);
    assert_eq!(selected(&mut rig).as_deref(), Some("assets"));
    // Enter on a folder toggles it, on a file opens it.
    rig.dispatch(TreeActivate);
    assert!(rows(&mut rig).contains(&"  logo.png".to_string()));
    rig.dispatch(TreeDown);
    rig.dispatch(TreeActivate);
    for _ in 0..4 {
        rig.settle();
    }
    assert_eq!(mode(&mut rig), Mode::File);
    assert_eq!(shown(&mut rig).as_deref(), Some("assets/data.bin"));
    assert_eq!(kind(&mut rig), Some(Kind::Binary));
}

#[core::prelude::v1::test]
fn refresh_lists_the_open_folders_again_and_keeps_the_rows() {
    let dir = athena_testdir::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/a.rs"), "").unwrap();
    let mut rig = files_rig(MEDIUM);
    rig.backend.project().source = Source::Disk(dir.path().to_path_buf());
    go_files(&mut rig);
    click_row(&mut rig, "src");
    assert_eq!(rows(&mut rig), ["src", "  a.rs"]);
    std::fs::write(dir.path().join("src/b.rs"), "").unwrap();
    std::fs::write(dir.path().join("top.txt"), "").unwrap();
    rig.click("files-refresh");
    assert_eq!(rows(&mut rig), ["src", "  a.rs", "  b.rs", "top.txt"]);
    assert_eq!(lists(&mut rig), ["", "src", "", "src"]);
    // Collapse all closes every folder.
    rig.click("files-collapse");
    assert_eq!(rows(&mut rig), ["src", "top.txt"]);
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn a_real_folders_gitignore_files_shape_the_tree() {
    let dir = super::fs::tests::project();
    let mut rig = files_rig(MEDIUM);
    rig.backend.project().source = Source::Disk(dir.path().to_path_buf());
    go_files(&mut rig);
    click_row(&mut rig, "src");
    click_row(&mut rig, "src/gen");
    // Ignored by the root's, a nested and an ignored folder's rules: left out of the tree.
    let names = rows(&mut rig);
    assert!(!names.iter().any(|n| n.trim() == "a.tmp" || n == "target"), "{names:?}");
    assert!(names.contains(&"    keep.tmp".to_string()), "{names:?}");
    rig.click("files-hidden");
    let files = files_panel(&mut rig);
    let flags: Vec<(String, bool)> = rig.cx.update(|cx| {
        files
            .read(cx)
            .tree()
            .rows()
            .iter()
            .filter(|r| r.depth == 2)
            .map(|r| (r.name.clone(), r.ignored))
            .collect()
    });
    assert_eq!(
        flags,
        [
            ("deep".to_string(), false),
            (".gitignore".to_string(), false),
            ("a.tmp".to_string(), true),
            ("b.rs".to_string(), false),
            ("keep.tmp".to_string(), false),
        ]
    );
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn a_file_committed_although_ignored_is_in_the_tree_from_the_next_refresh() {
    use super::fs::tests::git;
    let dir = athena_testdir::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("build")).unwrap();
    for (file, text) in [
        (".gitignore", "build/\n"),
        ("build/config.mk", ""),
        ("build/junk.o", ""),
        ("main.rs", ""),
    ] {
        std::fs::write(root.join(file), text).unwrap();
    }
    git(root, &["init", "-q"]);
    let mut rig = files_rig(MEDIUM);
    rig.backend.project().source = Source::Disk(root.to_path_buf());
    go_files(&mut rig);
    assert_eq!(rows(&mut rig), ["main.rs"]);
    git(root, &["add", "-f", "build/config.mk"]);
    rig.click("files-refresh");
    assert_eq!(rows(&mut rig), ["build", "main.rs"]);
    click_row(&mut rig, "build");
    assert_eq!(rows(&mut rig), ["build", "  config.mk", "main.rs"]);
    // The eye brings the rest of the folder, dimmed; the folder and the file are not.
    rig.click("files-hidden");
    let files = files_panel(&mut rig);
    let flags: Vec<(String, bool)> = rig.cx.update(|cx| {
        files
            .read(cx)
            .tree()
            .rows()
            .iter()
            .map(|r| (r.path.clone(), r.ignored))
            .collect()
    });
    assert_eq!(
        flags,
        [
            ("build".to_string(), false),
            ("build/config.mk".to_string(), false),
            ("build/junk.o".to_string(), true),
            (".gitignore".to_string(), false),
            ("main.rs".to_string(), false),
        ]
    );
    drop(rig);
    drop(dir);
}

// --- the file view -----------------------------------------------------------------------------------

#[core::prelude::v1::test]
fn a_click_on_a_file_shows_its_source_with_a_header_and_back_returns_to_the_tree() {
    let mut rig = files_rig(MEDIUM);
    go_files(&mut rig);
    click_row(&mut rig, "Cargo.toml");
    for _ in 0..4 {
        rig.settle();
    }
    assert_eq!(mode(&mut rig), Mode::File);
    assert_eq!(kind(&mut rig), Some(Kind::Code));
    assert!(editor_text(&mut rig).starts_with("[package]\nname = \"halo\""));
    let v = view(&mut rig);
    assert_eq!(
        rig.cx
            .update(|cx| v.read(cx).language().map(str::to_string))
            .as_deref(),
        Some("toml")
    );
    let l = rig.layout();
    l.check()
        .inside("file-view", "files-panel")
        .inside("file-header", "file-view")
        .same_row("file-back", "file-path")
        .same_row("file-path", "file-copy-path")
        .same_row("file-copy-path", "file-editor")
        .inside("file-subbar", "file-view")
        .inside("file-code", "file-view")
        .no_overflow("file-header")
        .no_overflow("file-subbar")
        .assert();
    assert_eq!(l.bounds("file-header").size.height.as_f32(), 40.);
    assert!(l.get("file-modes").is_err(), "no switch for plain source");
    // The tree knows where the file is.
    assert_eq!(selected(&mut rig).as_deref(), Some("Cargo.toml"));
    rig.click("file-back");
    assert_eq!(mode(&mut rig), Mode::Tree);
    assert!(rig.layout().get("files-list").is_ok());
}

#[core::prelude::v1::test]
fn a_link_with_a_line_selects_it_scrolls_to_it_and_opens_the_folders_above_it() {
    let mut rig = files_rig(LARGE);
    open_link(&mut rig, "src/generated.rs", Some(1500));
    assert_eq!(mode(&mut rig), Mode::File);
    let v = view(&mut rig);
    let (selection, text) = rig.cx.update(|cx| {
        let editor = v.read(cx).editor().unwrap().clone();
        let e = editor.read(cx);
        (e.selected_range(), e.text().to_string())
    });
    assert_eq!(
        &text[selection],
        "pub fn item_1500(value: u32) -> u32 { value.wrapping_mul(1500) + 1 }"
    );
    // Drawn: the line is among the rows the editor laid out, with context above it.
    for _ in 0..3 {
        rig.settle();
    }
    let range = rig
        .cx
        .update(|cx| v.read(cx).editor().unwrap().read(cx).visible_row_range())
        .expect("the editor laid out");
    assert!(range.contains(&1499), "{range:?}");
    assert!(range.start > 1400, "scrolled, not at the top: {range:?}");
    // The tree followed: folders above are open, the file is selected.
    rig.click("file-back");
    assert_eq!(selected(&mut rig).as_deref(), Some("src/generated.rs"));
    assert!(rows(&mut rig).iter().any(|r| r == "  generated.rs"));
    // A line past the end is the last line drawn (no empty one after the final newline, flaw 66).
    open_link(&mut rig, "src/main.rs", Some(9999));
    let v = view(&mut rig);
    let (text, selection) = rig.cx.update(|cx| {
        let editor = v.read(cx).editor().unwrap().clone();
        let e = editor.read(cx);
        (e.text().to_string(), e.selected_range())
    });
    assert!(!text.ends_with('\n'));
    assert_eq!(Some(&text[selection]), text.lines().last());
}

#[core::prelude::v1::test]
fn markdown_opens_rendered_with_a_switch_to_its_source() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "README.md", None);
    assert_eq!(kind(&mut rig), Some(Kind::Markdown));
    let l = rig.layout();
    assert!(l.get("file-markdown").is_ok() && l.get("file-code").is_err());
    l.check()
        .same_row("file-mode-preview", "file-mode-source")
        .inside("file-modes", "file-subbar")
        .inside("file-markdown", "file-view")
        .assert();
    rig.click("file-mode-source");
    let v = view(&mut rig);
    assert_eq!(rig.cx.update(|cx| v.read(cx).mode()), ViewMode::Source);
    assert!(editor_text(&mut rig).starts_with("# halo"));
    let l = rig.layout();
    assert!(l.get("file-code").is_ok() && l.get("file-markdown").is_err());
    rig.click("file-mode-preview");
    assert!(rig.layout().get("file-markdown").is_ok());
    // A link with a line shows the source (it is the line that was asked for).
    open_link(&mut rig, "README.md", Some(3));
    assert_eq!(rig.cx.update(|cx| v.read(cx).mode()), ViewMode::Source);
}

#[core::prelude::v1::test]
fn an_svg_is_a_picture_with_a_switch_to_its_xml() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "assets/logo.svg", None);
    assert_eq!(kind(&mut rig), Some(Kind::Svg));
    assert!(rig.layout().get("file-svg").is_ok());
    rig.click("file-mode-source");
    assert!(editor_text(&mut rig).starts_with("<svg xmlns"));
    let v = view(&mut rig);
    assert_eq!(
        rig.cx
            .update(|cx| v.read(cx).language().map(str::to_string))
            .as_deref(),
        Some("xml")
    );
}

#[core::prelude::v1::test]
fn a_picture_is_decoded_off_the_ui_thread_and_drawn_with_its_size() {
    let mut rig = files_rig(MEDIUM);
    // Not `dispatch`: that lets the executor run to the end.
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            window.dispatch_action(
                Box::new(OpenFileInPanel {
                    path: "assets/logo.png".into(),
                    line: None,
                }),
                cx,
            )
        })
        .unwrap();
    let v = view(&mut rig);
    assert!(
        rig.cx.update(|cx| v.read(cx).is_loading()),
        "the read is a background task"
    );
    for _ in 0..4 {
        rig.settle();
    }
    assert_eq!(kind(&mut rig), Some(Kind::Picture));
    let picture = rig
        .cx
        .update(|cx| v.read(cx).picture().map(|p| (p.width, p.height, p.shrunk)));
    assert_eq!(picture, Some((160, 100, false)));
    // The decode is a `background_spawn` (the headless test platform runs those on the test's
    // own thread, so a thread id cannot tell; what is checked is that it ran once, after the
    // read had landed
    let decoded = rig
        .cx
        .update(|cx| v.read(cx).decoded_on.lock().unwrap().len());
    assert_eq!(decoded, 1);
    let l = rig.layout();
    l.check()
        .inside("file-picture", "file-view")
        .no_overflow("file-subbar")
        .assert();
    // Deterministic: the read landing does not decode (the decode is a task for later). Right
    // after `show_read`, inside the same update of the UI thread, nothing is decoded yet.
    let png = crate::thread::composer::attach::test_png(4000, 3000);
    let read = super::fs::FileRead {
        rel: "big.png".into(),
        name: "big.png".into(),
        size: png.len() as u64,
        content: super::fs::Content::Image(png),
    };
    let window = rig.window;
    let (decoding, decoded_before) = rig
        .cx
        .update_window(window, |_, window, cx| {
            v.update(cx, |v, cx| {
                let before = v.decoded_on.lock().unwrap().len();
                v.show_read(read, None, window, cx);
                (v.picture().is_none() && v.kind() == Some(Kind::Picture), before)
            })
        })
        .unwrap();
    assert!(decoding, "decoded inside the UI thread's update");
    rig.settle();
    let after = rig.cx.update(|cx| v.read(cx).decoded_on.lock().unwrap().len());
    assert_eq!(after, decoded_before + 1, "then decoded once by the task");
    let shrunk = rig
        .cx
        .update(|cx| v.read(cx).picture().map(|p| (p.width, p.height, p.shrunk)));
    assert_eq!(shrunk, Some((4000, 3000, true)));
}

#[core::prelude::v1::test]
fn a_binary_file_says_so_and_offers_the_editor_which_runs_only_when_clicked() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "assets/data.bin", None);
    assert_eq!(kind(&mut rig), Some(Kind::Binary));
    assert!(rig.layout().get("file-binary").is_ok());
    assert!(rig.backend.project().opened.is_empty());
    rig.click("file-open-editor");
    assert_eq!(
        rig.backend.project().opened,
        [("t1".to_string(), "assets/data.bin".to_string(), None)]
    );
    assert!(rig.toasts().iter().any(|(_, t)| t.starts_with("Opened in")));
}

#[core::prelude::v1::test]
fn text_that_is_not_utf8_and_text_that_is_large_say_how_they_are_shown() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "docs/old.txt", None);
    let v = view(&mut rig);
    assert!(rig.cx.update(|cx| v.read(cx).is_lossy()));
    assert!(editor_text(&mut rig).contains("caf\u{FFFD} au lait"));
    assert!(rig.layout().get("file-notes").is_ok());
    // Over 2 MB: plain text, with a note (40,000 lines).
    {
        let mut project = rig.backend.project();
        if let Source::Virtual(p) = &mut project.source {
            let line = "let value = compute(index) + offset; // a line of some length\n";
            p.files
                .insert("data/big.rs".to_string(), line.repeat(40_000).into_bytes());
        }
    }
    let started = std::time::Instant::now();
    open_link(&mut rig, "data/big.rs", Some(30_000));
    println!(
        "a 2.4 MB, 40,000-line file opened and drawn in {:?} (debug build)",
        started.elapsed()
    );
    assert!(rig.cx.update(|cx| v.read(cx).is_plain()));
    assert_eq!(
        rig.cx
            .update(|cx| v.read(cx).language().map(str::to_string))
            .as_deref(),
        Some("text")
    );
    assert!(rig.layout().get("file-notes").is_ok());
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

/// A minified bundle: one 5 MB line. It opens as plain text and is drawn without freezing (the
/// editor lays out the visible part of the line).
#[core::prelude::v1::test]
fn a_five_megabyte_single_line_opens_as_plain_text_in_bounded_time() {
    let mut rig = files_rig(MEDIUM);
    {
        let mut project = rig.backend.project();
        if let Source::Virtual(p) = &mut project.source {
            let line = "var a=function(b){return b+1};".repeat(5 * 1024 * 1024 / 30);
            p.files
                .insert("dist/bundle.min.js".to_string(), line.into_bytes());
        }
    }
    let started = std::time::Instant::now();
    open_link(&mut rig, "dist/bundle.min.js", None);
    let opened = started.elapsed();
    let frame = std::time::Instant::now();
    let l = rig.layout();
    println!(
        "a 5 MB single-line file opened in {opened:?}, drawn again in {:?} (debug build)",
        frame.elapsed()
    );
    assert!(l.get("file-code").is_ok());
    // Cut for the view, and the view says so.
    assert!(l.get("file-notes").is_ok());
    let text = editor_text(&mut rig);
    assert!(text.len() < super::fs::LINE_MAX + 8 && text.ends_with('…'));
    let v = view(&mut rig);
    assert!(rig.cx.update(|cx| v.read(cx).is_plain()));
    assert!(opened < std::time::Duration::from_secs(30), "{opened:?}");
    assert!(frame.elapsed() < std::time::Duration::from_secs(10));
}

#[core::prelude::v1::test]
fn every_refusal_is_a_message_and_only_a_too_large_file_offers_the_editor() {
    let mut rig = files_rig(MEDIUM);
    let cases: [(&str, fn(&Refused) -> bool); 8] = [
        ("../outside.txt", |r| matches!(r, Refused::Outside(_))),
        ("C:/Windows/win.ini", |r| matches!(r, Refused::Outside(_))),
        ("src/../../x", |r| matches!(r, Refused::Outside(_))),
        (".env", |r| matches!(r, Refused::Sensitive)),
        ("outside/secret.txt", |r| matches!(r, Refused::Escapes(_))),
        ("data/huge.sql", |r| matches!(r, Refused::TooLarge { .. })),
        ("src", |r| matches!(r, Refused::NotAFile(_))),
        ("src/missing.rs", |r| matches!(r, Refused::NotFound(_))),
    ];
    for (path, expected) in cases {
        open_link(&mut rig, path, Some(3));
        let got = refused(&mut rig).unwrap_or_else(|| panic!("{path} was not refused"));
        assert!(expected(&got), "{path}: {got:?}");
        let l = rig.layout();
        assert!(l.get("file-refused").is_ok(), "{path}");
        assert_eq!(
            l.get("file-open-editor").is_ok(),
            matches!(got, Refused::TooLarge { .. }),
            "{path}: the editor is offered only for a file that is too large"
        );
        l.check().no_overflow("file-header").assert();
    }
    assert!(
        rig.backend.project().opened.is_empty(),
        "nothing was opened or run"
    );
    // The editor refuses the same paths.
    assert!(rig.backend.project().open("t1", ".env", None).is_err());
    assert!(rig.backend.project().open("t1", "../x", None).is_err());
}

#[core::prelude::v1::test]
fn open_in_editor_from_the_header_asks_for_this_file_at_its_line() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "src/main.rs", Some(5));
    rig.click("file-editor");
    assert_eq!(
        rig.backend.project().opened,
        [("t1".to_string(), "src/main.rs".to_string(), Some(5))]
    );
    assert!(rig.toasts().iter().any(|(_, t)| t.starts_with("Opened in")));
}

#[core::prelude::v1::test]
fn a_changed_file_offers_its_diff_and_an_unchanged_one_does_not() {
    let mut rig = files_rig(MEDIUM);
    open_link(&mut rig, "README.md", None);
    assert!(rig.layout().get("file-diff").is_err());
    open_link(&mut rig, "Cargo.toml", None);
    assert!(rig.layout().get("file-diff").is_ok());
    rig.click("file-diff");
    let right = rig.right();
    assert_eq!(
        rig.cx.update(|cx| right.read(cx).tabs().active()),
        Tab::Diff
    );
}

#[core::prelude::v1::test]
fn the_file_link_action_opens_the_panel_on_the_files_tab_and_a_second_link_replaces_the_file() {
    let mut rig = files_rig(MEDIUM);
    rig.toggle_panel();
    assert!(!rig.state(|s| s.right_panel.open));
    open_link(&mut rig, "src/lib.rs", Some(2));
    assert!(rig.state(|s| s.right_panel.open));
    let right = rig.right();
    assert_eq!(
        rig.cx.update(|cx| right.read(cx).tabs().active()),
        Tab::Files
    );
    assert_eq!(shown(&mut rig).as_deref(), Some("src/lib.rs"));
    open_link(&mut rig, "docs/guide/intro.md", None);
    assert_eq!(shown(&mut rig).as_deref(), Some("docs/guide/intro.md"));
    assert!(rig.toasts().is_empty());
    // The strip's tabs switch bodies; the file is still there after a round trip.
    rig.click("panel-tab-diff");
    assert!(rig.layout().get("files-panel").is_err());
    rig.click("panel-tab-files");
    assert!(rig.layout().get("file-view").is_ok());
}

// --- hidden files, the right-click menu and the writes (CP10.11) --------------------------------------

use super::files::{Ask, Clip, FilesEvent, TreeCancel, TreeDelete, TreeRename};
use crate::menu::TreeAction;
use gpui_kit::{Context, MouseButton, Window, test::TestEventExt as _};
use std::cell::RefCell;
use std::rc::Rc;

fn on_files<R>(
    rig: &mut Rig,
    f: impl FnOnce(&mut FilesPanel, &mut Window, &mut Context<FilesPanel>) -> R,
) -> R {
    let files = files_panel(rig);
    let out = rig
        .cx
        .update_window(rig.window, |_, window, cx| {
            files.update(cx, |panel, cx| f(panel, window, cx))
        })
        .unwrap();
    rig.settle();
    out
}

/// The events the Files tab emits from now on.
fn events(rig: &mut Rig) -> (Rc<RefCell<Vec<FilesEvent>>>, gpui_kit::Subscription) {
    let files = files_panel(rig);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let subscription = rig.cx.update(|cx| {
        cx.subscribe(&files, move |_, event: &FilesEvent, _| {
            sink.borrow_mut().push(event.clone())
        })
    });
    (seen, subscription)
}

/// A disk project in the tab, the Files tab shown.
fn disk_rig() -> (Rig, athena_testdir::TestDir) {
    let dir = super::fs::tests::project();
    let mut rig = files_rig(MEDIUM);
    rig.backend.project().source = Source::Disk(dir.path().to_path_buf());
    go_files(&mut rig);
    (rig, dir)
}

/// Types `name` into the field of the name being typed and presses Enter.
fn type_name(rig: &mut Rig, name: &str) {
    on_files(rig, |panel, window, cx| {
        let input = panel.edit_input().expect("a name is being typed").clone();
        input.update(cx, |input, cx| input.set_value(name.to_string(), window, cx));
        panel.commit_edit(window, cx);
    });
    for _ in 0..3 {
        rig.settle();
    }
}

fn edits(rig: &mut Rig) -> Vec<String> {
    rig.backend.project().edits.clone()
}

fn error_toasts(rig: &mut Rig) -> Vec<String> {
    rig.toasts()
        .into_iter()
        .filter(|(kind, _)| *kind == crate::design::toast::Kind::Error)
        .map(|(_, title)| title)
        .collect()
}

#[core::prelude::v1::test]
fn dot_files_and_ignored_ones_are_left_out_of_the_tree_until_the_eye_is_on_and_the_choice_is_kept() {
    let mut rig = files_rig(MEDIUM);
    go_files(&mut rig);
    let names = rows(&mut rig);
    assert!(!names.contains(&".env".to_string()) && !names.contains(&".gitignore".to_string()));
    // What git ignores is left out too (CP11.9).
    for ignored in ["node_modules", "target", "debug.log"] {
        assert!(!names.contains(&ignored.to_string()), "{ignored}: {names:?}");
    }
    // The listing itself still holds them: the filter is the tree's.
    assert_eq!(lists(&mut rig), [""]);
    assert!(!rig.state(|s| s.show_hidden));

    rig.click("files-hidden");
    let names = rows(&mut rig);
    assert!(names.contains(&".env".to_string()) && names.contains(&".gitignore".to_string()));
    for ignored in ["node_modules", "target", "debug.log"] {
        assert!(names.contains(&ignored.to_string()), "{ignored}: {names:?}");
    }
    assert_eq!(lists(&mut rig), [""], "nothing was read again");
    assert!(rig.state(|s| s.show_hidden), "kept in native-ui.json's state");
    rig.click("files-hidden");
    assert!(!rows(&mut rig).contains(&".env".to_string()));
    assert!(!rig.state(|s| s.show_hidden));
}

#[core::prelude::v1::test]
fn the_saved_choice_shows_hidden_files_from_the_start_and_another_thread_keeps_it() {
    let mut rig = super::tests::rig_with_state(MEDIUM, |state| state.show_hidden = true);
    rig.cx.update(|cx| files::bind(cx));
    go_files(&mut rig);
    assert!(rows(&mut rig).contains(&".gitignore".to_string()));
    rig.open("t2");
    assert!(
        rows(&mut rig).contains(&".gitignore".to_string()),
        "a thread starts the tree over, not the choice"
    );
}

#[core::prelude::v1::test]
fn a_file_opened_by_name_keeps_the_hidden_folder_it_is_in_on_the_screen() {
    let mut rig = files_rig(MEDIUM);
    go_files(&mut rig);
    open_link(&mut rig, ".gitignore", None);
    assert_eq!(selected(&mut rig).as_deref(), Some(".gitignore"));
    assert!(rows(&mut rig).contains(&".gitignore".to_string()));
    assert!(
        !rows(&mut rig).contains(&".env".to_string()),
        "only what was asked for"
    );
    // A link into an ignored folder: the file is shown, its folders with it, nothing beside them.
    open_link(&mut rig, "node_modules/left-pad/index.js", None);
    let names = rows(&mut rig);
    for shown in ["node_modules", "  left-pad", "    index.js"] {
        assert!(names.contains(&shown.to_string()), "{shown}: {names:?}");
    }
    assert!(
        !names.contains(&"target".to_string()) && !names.contains(&"debug.log".to_string()),
        "{names:?}"
    );
}

#[core::prelude::v1::test]
fn a_new_file_is_typed_in_a_row_at_the_top_of_its_folder_and_made_on_enter() {
    let (mut rig, dir) = disk_rig();
    on_files(&mut rig, |p, window, cx| p.start_new("src", false, window, cx));
    assert!(on_files(&mut rig, |p, _, _| p.editing()));
    let names = rows(&mut rig);
    // The field is the first row of src, before gen/.
    assert_eq!(
        names.iter().position(|n| n == "src").map(|i| names[i + 1].as_str()),
        Some("  "),
        "{names:?}"
    );
    assert!(on_files(&mut rig, |p, _, _| p.tree().draft().is_some()));
    type_name(&mut rig, "new.rs");
    assert!(dir.path().join("src/new.rs").is_file());
    assert_eq!(edits(&mut rig), ["new src new.rs"]);
    assert!(!on_files(&mut rig, |p, _, _| p.editing()));
    assert!(rows(&mut rig).contains(&"  new.rs".to_string()));
    assert_eq!(selected(&mut rig).as_deref(), Some("src/new.rs"));
    assert!(on_files(&mut rig, |p, _, _| p.tree().draft().is_none()));
    // A folder, in the project's own folder.
    on_files(&mut rig, |p, window, cx| p.start_new("", true, window, cx));
    type_name(&mut rig, "assets");
    assert!(dir.path().join("assets").is_dir());
    assert!(rows(&mut rig).contains(&"assets".to_string()));
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn a_name_the_core_refuses_is_said_and_the_field_stays_until_escape() {
    let (mut rig, dir) = disk_rig();
    on_files(&mut rig, |p, window, cx| p.start_new("src", false, window, cx));
    // Taken, outside the folder, a name Windows reads as a device.
    for name in ["main.rs", "a/b", "CON"] {
        type_name(&mut rig, name);
        assert!(on_files(&mut rig, |p, _, _| p.editing()), "{name}: the field stays");
        assert!(!error_toasts(&mut rig).is_empty(), "{name}: said");
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/main.rs")).unwrap(),
        "fn main() {}\n"
    );
    // An empty name makes nothing and closes the field; Escape closes it too.
    on_files(&mut rig, |p, window, cx| p.start_new("src", false, window, cx));
    type_name(&mut rig, "  ");
    assert!(!on_files(&mut rig, |p, _, _| p.editing()));
    on_files(&mut rig, |p, window, cx| p.start_new("src", true, window, cx));
    rig.dispatch(TreeCancel);
    assert!(!on_files(&mut rig, |p, _, _| p.editing()));
    assert!(on_files(&mut rig, |p, _, _| p.tree().draft().is_none()));
    assert_eq!(
        std::fs::read_dir(dir.path().join("src")).unwrap().count(),
        3,
        "main.rs, lib.rs, gen: nothing was made"
    );
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn rename_turns_the_row_into_a_field_with_the_name_and_f2_starts_it() {
    let (mut rig, dir) = disk_rig();
    click_row(&mut rig, "src");
    click_row(&mut rig, "src/main.rs");
    // F2 on the selected row (a file opened it in the view: back to the tree first).
    on_files(&mut rig, |p, window, cx| p.back(window, cx));
    let ix = rows(&mut rig).iter().position(|r| r.trim() == "main.rs").unwrap();
    let name = rig.layout().bounds(&format!("file-name:{ix}"));
    rig.dispatch(TreeRename);
    assert!(on_files(&mut rig, |p, _, _| p.editing()));
    // The field reaches left by its border and padding, so the typed name starts where the
    // row's name was (it does not jump), and it stays inside the row's height.
    let field = rig.layout().bounds("files-name-field");
    assert_eq!(
        field.origin.x.as_f32(),
        name.origin.x.as_f32() - super::files::NAME_FIELD_INSET
    );
    assert!(field.size.height.as_f32() <= super::files::ROW_HEIGHT);
    let text = on_files(&mut rig, |p, _, cx| {
        p.edit_input().unwrap().read(cx).value().to_string()
    });
    assert_eq!(text, "main.rs");
    type_name(&mut rig, "app.rs");
    assert!(!dir.path().join("src/main.rs").exists() && dir.path().join("src/app.rs").is_file());
    assert_eq!(selected(&mut rig).as_deref(), Some("src/app.rs"));
    assert!(rows(&mut rig).contains(&"  app.rs".to_string()));
    // The same name closes the field and asks nothing.
    on_files(&mut rig, |p, window, cx| p.start_rename("src/app.rs", window, cx));
    type_name(&mut rig, "app.rs");
    assert_eq!(edits(&mut rig), ["rename src/main.rs app.rs"]);
    // A name that is taken is refused and nothing moves.
    on_files(&mut rig, |p, window, cx| p.start_rename("src/app.rs", window, cx));
    type_name(&mut rig, "lib.rs");
    assert!(dir.path().join("src/app.rs").is_file());
    assert!(!error_toasts(&mut rig).is_empty());
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn copy_cut_and_paste_go_through_the_core_and_the_tree_lists_again() {
    let (mut rig, dir) = disk_rig();
    click_row(&mut rig, "src");
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/lib.rs"), TreeAction::Copy, window, cx)
    });
    assert_eq!(
        on_files(&mut rig, |p, _, _| p.clip().cloned()),
        Some(Clip {
            items: vec!["src/lib.rs".to_string()],
            cut: false
        })
    );
    // Paste on a file pastes into its folder: a copy of itself, next to it.
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/main.rs"), TreeAction::Paste, window, cx)
    });
    assert!(dir.path().join("src/lib copy.rs").is_file());
    assert_eq!(selected(&mut rig).as_deref(), Some("src/lib copy.rs"));
    // Into a folder.
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/gen"), TreeAction::Paste, window, cx)
    });
    assert!(dir.path().join("src/gen/lib.rs").is_file());
    assert!(rows(&mut rig).contains(&"    lib.rs".to_string()), "src/gen opened");
    assert!(on_files(&mut rig, |p, _, _| p.clip().is_some()), "a copy stays on the clipboard");
    // Cut and paste moves, and empties the clipboard.
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("README.md"), TreeAction::Cut, window, cx)
    });
    on_files(&mut rig, |p, window, cx| p.act(Some("src"), TreeAction::Paste, window, cx));
    assert!(!dir.path().join("README.md").exists() && dir.path().join("src/README.md").is_file());
    assert!(on_files(&mut rig, |p, _, _| p.clip().is_none()));
    // A name taken refuses a move and leaves it.
    std::fs::write(dir.path().join("lib.rs"), "top").unwrap();
    on_files(&mut rig, |p, window, cx| p.act(Some("lib.rs"), TreeAction::Cut, window, cx));
    on_files(&mut rig, |p, window, cx| p.act(Some("src"), TreeAction::Paste, window, cx));
    assert!(dir.path().join("lib.rs").is_file());
    assert!(!error_toasts(&mut rig).is_empty());
    assert!(on_files(&mut rig, |p, _, _| p.clip().is_some()), "still waiting");
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn duplicate_makes_a_copy_beside_the_entry_and_selects_it() {
    let (mut rig, dir) = disk_rig();
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("Cargo.toml"), TreeAction::Duplicate, window, cx)
    });
    assert!(dir.path().join("Cargo copy.toml").is_file());
    assert_eq!(selected(&mut rig).as_deref(), Some("Cargo copy.toml"));
    assert!(rows(&mut rig).contains(&"Cargo copy.toml".to_string()));
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn delete_asks_first_and_goes_to_the_core_only_when_confirmed() {
    let (mut rig, dir) = disk_rig();
    click_row(&mut rig, "src");
    // Delete on the selected row asks; Escape and Cancel leave the file.
    on_files(&mut rig, |p, window, cx| p.back(window, cx));
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/lib.rs"), TreeAction::Delete, window, cx)
    });
    assert_eq!(
        on_files(&mut rig, |p, _, _| p.asking().cloned()),
        Some(Ask {
            path: "src/lib.rs".to_string(),
            folder: false
        })
    );
    assert!(edits(&mut rig).is_empty(), "nothing is done before the answer");
    rig.dispatch(TreeCancel);
    assert!(on_files(&mut rig, |p, _, _| p.asking().is_none()));
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/lib.rs"), TreeAction::Delete, window, cx)
    });
    rig.click("files-confirm-cancel");
    assert!(dir.path().join("src/lib.rs").is_file() && edits(&mut rig).is_empty());
    // Confirm.
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/lib.rs"), TreeAction::Delete, window, cx)
    });
    rig.click("files-confirm-ok");
    for _ in 0..3 {
        rig.settle();
    }
    assert!(!dir.path().join("src/lib.rs").exists());
    assert_eq!(edits(&mut rig), ["delete src/lib.rs"]);
    assert!(!rows(&mut rig).contains(&"  lib.rs".to_string()));
    // A folder says so in its question; the Delete key asks for the selected row.
    on_files(&mut rig, |p, window, cx| {
        p.tree_select("src/gen", cx);
        gpui_kit::Focusable::focus_handle(p, cx).focus(window, cx);
    });
    rig.dispatch(TreeDelete);
    assert_eq!(
        on_files(&mut rig, |p, _, _| p.asking().cloned()),
        Some(Ask {
            path: "src/gen".to_string(),
            folder: true
        })
    );
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn mention_reveal_copy_path_and_open_reach_their_owners() {
    let (mut rig, dir) = disk_rig();
    let (seen, _subscription) = events(&mut rig);
    click_row(&mut rig, "src");
    on_files(&mut rig, |p, window, cx| p.back(window, cx));
    on_files(&mut rig, |p, window, cx| p.act(Some("src"), TreeAction::Mention, window, cx));
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("Cargo.toml"), TreeAction::Mention, window, cx)
    });
    let seen_events: Vec<String> = seen
        .borrow()
        .iter()
        .filter_map(|e| match e {
            FilesEvent::Mention(r) => Some(format!("mention {r}")),
            _ => None,
        })
        .collect();
    assert_eq!(seen_events, ["mention @folder:src/", "mention @file:Cargo.toml"]);
    on_files(&mut rig, |p, window, cx| p.act(Some("src"), TreeAction::Reveal, window, cx));
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("Cargo.toml"), TreeAction::CopyPath, window, cx)
    });
    on_files(&mut rig, |p, window, cx| p.act(Some("src"), TreeAction::OpenDefault, window, cx));
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("Cargo.toml"), TreeAction::OpenDefault, window, cx)
    });
    let shown = rig.backend.project().shown.clone();
    for asked in ["open-default src", "open-default Cargo.toml"] {
        assert!(shown.contains(&asked.to_string()), "{shown:?}");
    }
    let shown = rig.backend.project().shown.clone();
    assert!(shown.contains(&"reveal src".to_string()) && shown.contains(&"abs Cargo.toml".to_string()));
    let copied = rig
        .cx
        .update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
        .unwrap_or_default();
    assert_eq!(
        std::path::Path::new(&copied).file_name().and_then(|n| n.to_str()),
        Some("Cargo.toml")
    );
    assert!(std::path::Path::new(&copied).is_absolute(), "{copied}");
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("src/gen"), TreeAction::CopyRelativePath, window, cx)
    });
    let copied = rig
        .cx
        .update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
        .unwrap_or_default();
    assert_eq!(copied, "src/gen");
    drop(rig);
    drop(dir);
}

#[core::prelude::v1::test]
fn a_right_click_opens_the_menu_on_a_row_and_on_the_empty_part_and_on_nothing_else() {
    let mut rig = super::tests::rig_in_root(MEDIUM, &[]);
    rig.cx.update(|cx| files::bind(cx));
    go_files(&mut rig);
    let right_click = |rig: &mut Rig, at: gpui_kit::Point<gpui_kit::Pixels>| {
        rig.cx
            .update_window(rig.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Right, cx);
                window.pointer_up(at, MouseButton::Right, cx);
            })
            .unwrap();
        rig.settle();
    };
    let menu_up = |rig: &mut Rig| {
        rig.cx
            .update_window(rig.window, |_, window, cx| crate::menu::is_open(window, cx))
            .unwrap()
    };
    // A row: the menu, the row selected, the file not opened.
    let ix = row_ix(&mut rig, "docs");
    let at = rig.layout().bounds(&format!("file-row:{ix}")).center();
    right_click(&mut rig, at);
    assert!(menu_up(&mut rig));
    assert_eq!(selected(&mut rig).as_deref(), Some("docs"));
    assert_eq!(mode(&mut rig), Mode::Tree);
    rig.cx
        .update_window(rig.window, |_, window, cx| crate::menu::close(window, cx))
        .unwrap();
    rig.settle();
    assert!(!menu_up(&mut rig));
    // The empty part of the list, under the last row.
    let list = rig.layout().bounds("files-list");
    let below = gpui_kit::point(list.center().x, list.bottom() - gpui_kit::px(6.));
    let last = rig.layout().bounds(&format!("file-row:{}", rows(&mut rig).len() - 1));
    assert!(below.y > last.bottom(), "there is room under the rows");
    right_click(&mut rig, below);
    assert!(menu_up(&mut rig));
    rig.cx
        .update_window(rig.window, |_, window, cx| crate::menu::close(window, cx))
        .unwrap();
    // A row of a link that leaves the project offers nothing.
    rig.settle();
    assert!(!menu_up(&mut rig));
    let outside = row_ix(&mut rig, "outside");
    let at = rig.layout().bounds(&format!("file-row:{outside}")).center();
    right_click(&mut rig, at);
    assert!(!menu_up(&mut rig), "a link out is not acted on");
}

#[core::prelude::v1::test]
fn the_empty_tree_of_only_hidden_files_says_so_and_the_keys_belong_to_the_field_while_typing() {
    let dir = athena_testdir::tempdir().unwrap();
    std::fs::write(dir.path().join(".only"), "x").unwrap();
    let mut rig = files_rig(MEDIUM);
    rig.backend.project().source = Source::Disk(dir.path().to_path_buf());
    go_files(&mut rig);
    assert!(rows(&mut rig).is_empty());
    let text = rig.layout().get("files-empty").is_ok();
    assert!(text, "the message is there");
    rig.click("files-hidden");
    assert_eq!(rows(&mut rig), [".only"]);
    // While a name is typed, the arrows do not move the tree's selection.
    on_files(&mut rig, |p, window, cx| p.start_new("", false, window, cx));
    let before = selected(&mut rig);
    rig.dispatch(TreeDown);
    rig.dispatch(TreeUp);
    assert_eq!(selected(&mut rig), before);
    drop(rig);
    drop(dir);
}

/// CP12.13: a changed file has the diff's letter, a folder that holds one a dot, the rest
/// nothing; the marks go when the files are no longer changed.
#[core::prelude::v1::test]
fn changed_files_are_marked_and_their_folders_dotted() {
    use super::data::Status;
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = files_rig(window);
        go_files(&mut rig);
        let files = files_panel(&mut rig);
        rig.cx.update(|cx| {
            files.update(cx, |f, cx| {
                f.seed_changes(
                    &[("README.md", Status::Modified), ("src/util/mod.rs", Status::Added)],
                    cx,
                )
            })
        });
        rig.cx.run_until_parked();
        let readme = row_ix(&mut rig, "README.md");
        let src = row_ix(&mut rig, "src");
        let cargo = row_ix(&mut rig, "Cargo.toml");
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .inside(&format!("file-change:{readme}"), &format!("file-row:{readme}"))
            .inside(&format!("file-change-dot:{src}"), &format!("file-row:{src}"));
        check.assert();
        for name in [
            format!("file-change:{cargo}"),
            format!("file-change-dot:{cargo}"),
            format!("file-change-dot:{readme}"),
            format!("file-change:{src}"),
        ] {
            assert!(layout.get(&name).is_err(), "{name}");
        }
        rig.cx.update(|cx| {
            files.update(cx, |f, cx| {
                assert_eq!(f.changed_dir("src/util"), Some(Status::Added));
                f.seed_changes(&[], cx);
                assert_eq!(f.changed_dir("src"), None);
            })
        });
    }
}

/// CP12.13: what is made, copied or renamed in the tree is a change too: the marks are read again
/// after it.
#[core::prelude::v1::test]
fn the_marks_are_read_again_after_a_write_in_the_tree() {
    let (mut rig, dir) = disk_rig();
    let before = on_files(&mut rig, |p, _, _| p.change_reads());
    on_files(&mut rig, |p, window, cx| {
        p.act(Some("Cargo.toml"), TreeAction::Duplicate, window, cx)
    });
    assert!(on_files(&mut rig, |p, _, _| p.change_reads()) > before);
    drop(rig);
    drop(dir);
}
