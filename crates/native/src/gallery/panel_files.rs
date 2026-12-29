//! The Files tab's stories (CP6.2): `panel-files`, the right panel as the app draws it (a 380 x 620
//! pane) on the Files tab over the fake project ([`crate::panel::fixture_files`]) in seven states:
//! `tree` (two folders open, a file selected, what git ignores dimmed), `code` (a Rust file with
//! line 5 selected, syntax colours, line numbers), `markdown` (a rendered README), `image` (a
//! decoded picture), `svg`, `binary`, and `refused` (a credentials file). And `file-finder`, the
//! `Ctrl+P` dialog in three states: results with the matched characters bold, no match, and an
//! index still being built. `panel-skill` (CP11.11) is a skill's text in the same view, and
//! `panel-folders` (CP11.15) the Files and Diff tabs' split buttons and their folder menus. References:
//! `sidebar-filetree.png` (the tree), `sidebar-right.png` (the strip); t3code has no capture of
//! the file view or the finder (the progress note says so), and no folder menu (its threads have
//! one folder; the split button is the details card's, `threadDetailsPanelStyles.ts`).
//!
//! The panels are given their data directly ([`crate::panel::files::FilesPanel::seed`],
//! [`crate::panel::viewer::FileView::show_read`]): a story is drawn twice by the harness and cannot
//! wait for a background read.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    design::{Panel, panel::Edge},
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    panel::{
        RightPanel, Tab,
        data::{DiffData, Revert, Scope, Status},
        finder::{FileFinder, Indexing},
        fixture::FixtureDiffs,
        fixture_files::sample_project,
        fs::Refused,
    },
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const STATES: [State; 8] = [
    at_rest("tree"),
    // CP12.13: new and changed files with the diff's letter, their folders with a dot.
    at_rest("changes"),
    at_rest("code"),
    at_rest("markdown"),
    at_rest("image"),
    at_rest("svg"),
    at_rest("binary"),
    at_rest("refused"),
];

pub const WIDTH: f32 = 380.;
pub const HEIGHT: f32 = 620.;

fn app(cx: &mut App) -> Entity<AppModel> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    app.update(cx, |app, cx| app.open("t1", cx));
    app
}

fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<RightPanel> {
    let app = app(cx);
    let thread = app.read(cx).thread().cloned();
    let project = sample_project();
    let name = name.to_string();
    cx.new(|cx| {
        let mut panel = RightPanel::new(app, window, cx);
        panel.set_thread(thread, cx);
        panel.show_tab(Tab::Files, cx);
        let files = panel.files().clone();
        files.update(cx, |f, cx| match name.as_str() {
            "tree" | "changes" => {
                if name == "changes" {
                    f.seed_changes(
                        &[
                            ("src/lib.rs", Status::Modified),
                            ("src/main.rs", Status::Added),
                            ("src/util/strings.rs", Status::Renamed),
                            ("docs/guide/intro.md", Status::Added),
                            ("README.md", Status::Modified),
                        ],
                        cx,
                    );
                }
                let listing = |dir: &str| (dir.to_string(), project.list(dir, false).unwrap());
                f.seed(
                    vec![listing(""), listing("src"), listing("docs"), listing("docs/guide")],
                    &["src", "docs", "docs/guide"],
                    Some("src/lib.rs"),
                    cx,
                );
            }
            other => {
                let view = f.view().clone();
                f.show_file_mode(cx);
                view.update(cx, |v, cx| {
                    let read = |path: &str| project.read(path).unwrap();
                    match other {
                        "code" => v.show_read(read("src/main.rs"), Some(5), window, cx),
                        "markdown" => v.show_read(read("README.md"), None, window, cx),
                        "image" => {
                            v.set_inline_decode(true);
                            v.show_read(read("assets/logo.png"), None, window, cx)
                        }
                        "svg" => v.show_read(read("assets/logo.svg"), None, window, cx),
                        "binary" => v.show_read(read("assets/data.bin"), None, window, cx),
                        "skill-bundled" | "skill-own" | "skill-gone" => {
                            let skill = match other {
                                "skill-bundled" => "deploy-checklist",
                                "skill-own" => "release-notes",
                                _ => "gone",
                            };
                            let read = fixture::skill_document(skill)
                                .ok_or_else(|| format!("There is no skill named '{skill}' any more."));
                            v.show_skill(skill, read, cx)
                        }
                        _ => v.show_refused(".env", Refused::Sensitive, cx),
                    }
                });
            }
        });
        panel
    })
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let panel = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("panel-files-story-{name}").into()),
        cx,
        |window, cx| make(name, window, cx),
    );
    div()
        .id("panel-frame")
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .child(
            Panel::pane("right-panel", Edge::Left)
                .size_full()
                .child(panel.read(cx).clone()),
        )
        .probe()
        .into_any_element()
}

/// The Files tab in seven states.
pub static PANEL_FILES: Story = Story {
    name: "panel-files",
    title: "Right panel: files",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

// --- a skill's text (CP11.11) -----------------------------------------------------------------------

const SKILL_STATES: [State; 3] = [
    at_rest("skill-bundled"),
    at_rest("skill-own"),
    at_rest("skill-gone"),
];

/// A skill's SKILL.md, opened from its chip: a bundled one (read only), the user's own (with
/// "Edit"), and one that is gone.
pub static PANEL_SKILL: Story = Story {
    name: "panel-skill",
    title: "Right panel: a skill",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &SKILL_STATES,
    render: cell,
};

// --- hidden files, a name being typed, the question (CP10.11) ---------------------------------------

const EDIT_STATES: [State; 6] = [
    at_rest("hidden-off"),
    at_rest("hidden-on"),
    at_rest("new-file"),
    at_rest("rename"),
    at_rest("cut"),
    at_rest("delete"),
];

fn make_edit(name: &str, window: &mut Window, cx: &mut App) -> Entity<RightPanel> {
    let app = app(cx);
    let thread = app.read(cx).thread().cloned();
    let project = sample_project();
    let name = name.to_string();
    cx.new(|cx| {
        let mut panel = RightPanel::new(app, window, cx);
        panel.set_thread(thread, cx);
        panel.show_tab(Tab::Files, cx);
        let files = panel.files().clone();
        files.update(cx, |f, cx| {
            let listing = |dir: &str| (dir.to_string(), project.list(dir, false).unwrap());
            f.seed(
                vec![listing(""), listing("src"), listing("docs")],
                &["src", "docs"],
                Some("src/lib.rs"),
                cx,
            );
            match name.as_str() {
                "hidden-on" => f.set_show_hidden(true, cx),
                "new-file" => f.start_new("src", false, window, cx),
                "rename" => f.start_rename("src/lib.rs", window, cx),
                "cut" => f.act(Some("src/lib.rs"), crate::menu::TreeAction::Cut, window, cx),
                "delete" => f.ask_delete("src/lib.rs", cx),
                _ => {}
            }
        });
        panel
    })
}

fn edit_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let panel = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("panel-files-edit-{name}").into()),
        cx,
        |window, cx| make_edit(name, window, cx),
    );
    div()
        .id("panel-edit-frame")
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .child(
            Panel::pane("right-panel", Edge::Left)
                .size_full()
                .child(panel.read(cx).clone()),
        )
        .probe()
        .into_any_element()
}

/// The Files tab with "Show hidden and ignored files" off and on, a new file's name being typed, a
/// rename, a cut entry (dimmed) and the question before a delete.
pub static PANEL_FILES_EDIT: Story = Story {
    name: "panel-files-edit",
    title: "Right panel: files, hidden files and editing",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &EDIT_STATES,
    render: edit_cell,
};

// --- a project of more than one folder (CP11.15) ----------------------------------------------------

const FOLDER_STATES: [State; 7] = [
    at_rest("split"),
    State {
        name: "hover",
        interaction: Interaction::Hover("panel-files-chevron"),
    },
    State {
        name: "menu",
        interaction: Interaction::Click("panel-folders"),
    },
    State {
        name: "menu-same-names",
        interaction: Interaction::Click("panel-folders"),
    },
    at_rest("other-folder"),
    State {
        name: "diff-menu",
        interaction: Interaction::Click("panel-diff-folders"),
    },
    at_rest("diff-other-folder"),
];

/// [`app`] with `t1`'s project holding `folders`.
fn app_with(folders: &[&str], cx: &mut App) -> Entity<AppModel> {
    let mut snapshot = fixture::snapshot();
    let project = snapshot
        .thread("t1")
        .map(|t| t.project.clone())
        .unwrap_or_default();
    for p in &mut snapshot.projects {
        if p.id == project {
            p.folders = folders.iter().map(|f| f.to_string()).collect();
        }
    }
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    app.update(cx, |app, cx| app.open("t1", cx));
    app
}

fn make_folders(name: &str, window: &mut Window, cx: &mut App) -> Entity<RightPanel> {
    let folders: [&str; 3] = if name == "menu-same-names" {
        [
            r"C:\work\structure",
            r"C:\work\clients\the-first-company-of-all\services\structure",
            r"C:\work\web",
        ]
    } else {
        [r"C:\work\structure", r"C:\work\web", r"C:\work\shared"]
    };
    let app = app_with(&folders, cx);
    let thread = app.read(cx).thread().cloned();
    let project = sample_project();
    let other = name == "other-folder";
    let (on_diff, diff_other) = (name.starts_with("diff-"), name == "diff-other-folder");
    cx.new(|cx| {
        let mut panel = RightPanel::new(app, window, cx);
        panel.set_thread(thread, cx);
        if on_diff {
            let diff = panel.diff().clone();
            let sample = FixtureDiffs::sample();
            diff.update(cx, |d, cx| {
                if diff_other {
                    d.choose_folder(folders[1], cx);
                }
                let patch = if diff_other { sample.branch } else { sample.working };
                let data = DiffData { patch, revert: Revert::ToHead, ..DiffData::default() };
                d.show_data(Scope::WorkingTree, data, cx);
            });
            return panel;
        }
        panel.show_tab(Tab::Files, cx);
        let files = panel.files().clone();
        files.update(cx, |f, cx| {
            if other {
                // `web`, with files of its own (the fake project's `docs`).
                f.choose_folder(folders[1], cx);
                let listing = project.list("docs", false).unwrap();
                f.seed(vec![(String::new(), listing)], &[], None, cx);
                return;
            }
            let listing = |dir: &str| (dir.to_string(), project.list(dir, false).unwrap());
            f.seed(vec![listing(""), listing("src")], &["src"], Some("src/lib.rs"), cx);
        });
        panel
    })
}

fn folders_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let panel = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("panel-folders-{name}").into()),
        cx,
        |window, cx| make_folders(name, window, cx),
    );
    div()
        .id("panel-folders-frame")
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .child(
            Panel::pane("right-panel", Edge::Left)
                .size_full()
                .child(panel.read(cx).clone()),
        )
        .probe()
        .into_any_element()
}

/// The Files tab of a thread whose project has three folders: the split button at rest and
/// hovered, its menu, the menu with two folders of one name, and another folder chosen; then the
/// Diff tab's menu, and its list for another folder.
pub static PANEL_FOLDERS: Story = Story {
    name: "panel-folders",
    title: "Right panel: a project's folders",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &FOLDER_STATES,
    render: folders_cell,
};

// --- the finder -------------------------------------------------------------------------------------

const FINDER_STATES: [State; 3] = [at_rest("results"), at_rest("none"), at_rest("indexing")];

fn finder_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let finder = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("finder-story-{name}").into()),
        cx,
        |window, cx| {
            let app = app(cx);
            let paths: Vec<String> = {
                let mut all = Vec::new();
                sample_project().index(&mut |b| {
                    all.extend(b);
                    true
                });
                all
            };
            cx.new(|cx| match name {
                "results" => FileFinder::with_files(
                    app,
                    paths,
                    Indexing::Done { truncated: false },
                    "ma",
                    window,
                    cx,
                ),
                "none" => FileFinder::with_files(
                    app,
                    paths,
                    Indexing::Done { truncated: false },
                    "zzzz",
                    window,
                    cx,
                ),
                _ => FileFinder::with_files(app, paths, Indexing::Running, "", window, cx),
            })
        },
    );
    div()
        .id("finder-frame")
        .child(finder.read(cx).clone())
        .probe()
        .into_any_element()
}

/// The file finder in three states.
pub static FILE_FINDER: Story = Story {
    name: "file-finder",
    title: "File finder",
    size: (crate::panel::finder::WIDTH + 24., 450.),
    themes: Themes::T3,
    states: &FINDER_STATES,
    render: finder_cell,
};
