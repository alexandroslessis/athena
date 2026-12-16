//! The thread details card's story (CP8.2, CP8.2.5): the box at the top right of the thread, in
//! the states that differ. `default`: a branch ahead of its remote, "Changes Uncommitted +233 -2"
//! and the context at 27k / 200k, as in `thread-details-card-dark.jpg`; and the same repository with
//! the working tree clean and a hot context. `edge`: a branch name far too long for the card, a
//! detached `HEAD`, a folder that is not a repository (the card has the open row and the context
//! only), no folder at all and no context yet (the card is empty and draws nothing). Then the
//! hover shapes of CP8.2.5, as in t3code's `details-*` screenshots: `hover-label` (the pointer on
//! the "Open in Zed" part: the whole rectangle lit a little, the part under it more), `hover-chevron`
//! (the same on the chevron), `hover-branch` and `hover-changes` (rows with one part), `menu` (the
//! chevron clicked: the editor menu open, the chevron kept lit), `menu-editors` (the same menu on a
//! machine with many editors, the default one, Cursor, chosen in Settings), and `changes-tip` (the
//! Changes tooltip, drawn beside the card). `usage` (CP10.1): the Requests row under the context
//! row, a prompt above the window ("over the window") and requests with no context yet. `stages`,
//! `logos` and `menu-logos` (CP10.8): a card whose git is still being read (the folder, editor and
//! context rows only) and one whose last git state is shown dimmed while the new one is read; the
//! editors' own logos on the button, and in the menu. t3code's two themes.
//!
//! Each card lives in the story window's element state (`use_keyed_state`), so its model reads
//! survive the frames the harness draws.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    thread::{
        ThreadDetails,
        change_kinds::Breakdown,
        details_tip,
        header_data::{ChangesRow, GitState, GitSummary, HeaderInfo},
    },
    settings::editor::{Editor, EditorChoice},
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const fn on(name: &'static str, interaction: Interaction) -> State {
    State { name, interaction }
}

const STATES: [State; 14] = [
    at_rest("default"),
    at_rest("edge"),
    at_rest("usage"),
    at_rest("stages"),
    at_rest("logos"),
    on("menu-logos", Interaction::Click("details-open-menu")),
    on("hover-label", Interaction::Hover("details-open")),
    on("hover-chevron", Interaction::Hover("details-open-chevron")),
    on("hover-branch", Interaction::Hover("details-branch")),
    on("hover-changes", Interaction::Hover("details-changes")),
    on("menu", Interaction::Click("details-open-menu")),
    on("menu-editors", Interaction::Click("details-open-menu")),
    at_rest("changes-tip"),
    at_rest("changes-tip-small"),
];

/// One card of a story.
struct Card {
    info: HeaderInfo,
    context: Option<(usize, usize)>,
    requests: Option<u64>,
}

fn info(cwd: &str, git: GitState) -> HeaderInfo {
    HeaderInfo {
        cwd: cwd.to_string(),
        model: "openrouter/free".to_string(),
        provider: "openrouter".to_string(),
        archived: false,
        git,
    }
}

/// The lines of the working tree, by kind of file, as t3code's screenshot has them.
fn kinds() -> Breakdown {
    Breakdown::of([
        ("crates/native/src/thread/details.rs", 6_145, 0),
        ("crates/native/tests/header.rs", 149, 0),
        ("Cargo.lock", 476, 0),
    ])
}

fn repo(branch: &str, ahead: i64, files: usize, now: (u64, u64), kinds: Breakdown) -> GitState {
    GitState::Repo(GitSummary {
        branch: Some(branch.to_string()),
        upstream: Some(format!("origin/{branch}")),
        ahead,
        changed: files,
        unstaged: files,
        added: now.0,
        removed: now.1,
        kinds,
        ..GitSummary::default()
    })
}

fn cards(state: &str) -> Vec<Card> {
    match state {
        // CP10.8: git still being read (nothing of git yet), and the last state shown while the
        // new one is read (dimmed).
        "stages" => vec![
            Card {
                info: info("C:\\work\\just-opened", GitState::Pending),
                context: Some((27_000, 200_000)),
                requests: Some(12),
            },
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.rs", 233, 2)])),
                ),
                context: Some((27_000, 200_000)),
                requests: Some(12),
            },
        ],
        "edge" => vec![
            Card {
                info: info(
                    "C:\\work\\a-folder",
                    repo(
                        "feature/a-very-long-branch-name-that-keeps-going-and-going-and-going",
                        12,
                        3,
                        (12_345, 6_789),
                        Breakdown::of([("src/a.rs", 12_345, 6_789)]),
                    ),
                ),
                context: Some((190_000, 200_000)),
                requests: None,
            },
            Card {
                info: info(
                    "C:\\work\\a-folder",
                    GitState::Repo(GitSummary {
                        detached: true,
                        ..GitSummary::default()
                    }),
                ),
                context: Some((1_200, 128_000)),
                requests: None,
            },
            Card {
                info: info("C:\\work\\no-git-here", GitState::NoRepo),
                context: Some((18_000, 200_000)),
                requests: None,
            },
            Card {
                info: info("", GitState::NoRepo),
                context: None,
                requests: None,
            },
        ],
        "default" => vec![
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("main", 2, 4, (233, 2), Breakdown::of([("src/a.rs", 233, 2)])),
                ),
                context: Some((27_000, 200_000)),
                requests: None,
            },
            Card {
                info: info(
                    "C:\\work\\athena",
                    repo("native/p8-trial", 0, 0, (0, 0), Breakdown::default()),
                ),
                context: Some((182_000, 200_000)),
                requests: None,
            },
        ],
        // CP10.1: the Requests row under the context row; a prompt above the window ("over the
        // window": a full warning bar and the request's own number); requests with no context yet.
        "usage" => vec![
            Card {
                info: info("C:\\work\\athena", repo("main", 0, 0, (0, 0), Breakdown::default())),
                context: Some((27_000, 200_000)),
                requests: Some(100),
            },
            Card {
                info: info("C:\\work\\athena", repo("main", 0, 0, (0, 0), Breakdown::default())),
                context: Some((750_000, 256_000)),
                requests: Some(37),
            },
            Card {
                info: info("C:\\work\\no-git-here", GitState::NoRepo),
                context: None,
                requests: Some(1),
            },
        ],
        // The hover and menu states: one card, so the element a state points at is the only one.
        _ => vec![Card {
            info: info("C:\\work\\athena", repo("master", 2, 4, (6_770, 0), kinds())),
            context: Some((16_000, 200_000)),
            requests: None,
        }],
    }
}

/// A machine with many editors (`menu-editors`), as `athena_core::editors` lists them.
pub fn many_editors() -> Vec<EditorChoice> {
    ["zed", "vscode", "cursor", "windsurf", "vscode-insiders", "sublime", "idea", "visualstudio"]
        .into_iter()
        .map(EditorChoice::known)
        .collect()
}

/// The editors' own logos of a story: a coloured disc each, as PNG files (the real ones are read
/// from the programs, `athena_core::editor_icons`).
fn story_logos() -> Vec<(String, std::path::PathBuf)> {
    let dir = std::env::temp_dir().join("athena-gallery-editor-logos");
    let _ = std::fs::create_dir_all(&dir);
    [
        ("zed", [30u8, 110, 240]),
        ("vscode", [0, 120, 215]),
        ("cursor", [40, 40, 40]),
        ("windsurf", [0, 170, 150]),
        ("vscode-insiders", [40, 170, 90]),
        ("sublime", [255, 150, 30]),
        ("idea", [235, 60, 120]),
        ("visualstudio", [120, 80, 200]),
    ]
    .into_iter()
    .map(|(id, [r, g, b])| {
        let path = dir.join(format!("{id}.png"));
        let disc = image::RgbaImage::from_fn(64, 64, |x, y| {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            let inside = (dx * dx + dy * dy).sqrt() < 28.;
            image::Rgba([r, g, b, if inside { 255 } else { 0 }])
        });
        let _ = disc.save(&path);
        (id.to_string(), path)
    })
    .collect()
}

/// The card of one description, over the fixture thread `t1`; `ix` is its place in the story.
fn make(card: &Card, state: &str, ix: usize, cx: &mut App) -> Entity<ThreadDetails> {
    let many = matches!(state, "menu-editors" | "menu-logos");
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    if many {
        backend.set_editors(many_editors());
    }
    if matches!(state, "logos" | "menu-logos") {
        backend.set_editor_icons(story_logos());
    }
    backend.set_header("t1", card.info.clone());
    let mut controls = FixtureBackend::default_controls();
    controls.context = card.context;
    controls.requests = card.requests;
    backend.set_controls("t1", controls);
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    if many {
        app.update(cx, |app, _| app.set_editor(Editor::app("cursor")));
    }
    if state == "stages" && ix == 1 {
        // This folder was read before: its last state shows while the new one is read.
        crate::thread::remember_git(cx, &card.info.cwd, card.info.git.clone());
    }
    app.update(cx, |app, cx| app.open("t1", cx));
    let thread = app
        .read(cx)
        .thread()
        .cloned()
        .expect("the open thread's model");
    if state == "stages" {
        // Git is not read: the record's rows are all there is, as in the first frame.
        // No grace before the dimming: the story draws the slow read's card at once.
        thread.update(cx, |thread, _| {
            thread.pause_header_git();
            thread.set_git_grace(std::time::Duration::ZERO);
        });
    }
    let composer = app.read(cx).composer().cloned();
    cx.new(|cx| ThreadDetails::new(app, thread, composer, cx))
}

/// The Changes tooltip beside nothing: the label and the table (`changes-tip`), or only the label
/// for a clean tree (`changes-tip-small`).
fn tooltip(state: &str, cx: &App) -> AnyElement {
    let row = if state == "changes-tip-small" {
        ChangesRow {
            added: 0,
            removed: 0,
            kinds: Breakdown::default(),
        }
    } else {
        ChangesRow {
            added: 6_770,
            removed: 0,
            kinds: kinds(),
        }
    };
    div()
        .id("details-frame")
        .p(px(12.))
        .child(details_tip::bubble(&row, cx))
        .probe()
        .into_any_element()
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    if name.starts_with("changes-tip") {
        return tooltip(name, cx);
    }
    let details = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("thread-details-story-{name}").into()),
        cx,
        |_, cx| {
            // The menu draws the key of the default row from the binding of its action.
            crate::keymap::bind(cx);
            cards(name)
                .iter()
                .enumerate()
                .map(|(ix, card)| make(card, name, ix, cx))
                .collect::<Vec<_>>()
        },
    );
    let rows: Vec<AnyElement> = details
        .read(cx)
        .clone()
        .into_iter()
        .enumerate()
        .map(|(ix, card)| {
            div()
                .id(gpui_kit::ElementId::Name(format!("card-{ix}").into()))
                .child(card)
                .into_any_element()
        })
        .collect();
    div()
        .id("details-frame")
        .flex()
        .flex_col()
        .gap(px(12.))
        // Room under the card for the long menu (the story is as tall as what it draws).
        .when(matches!(name, "menu-editors" | "menu-logos"), |d| d.min_h(px(380.)))
        .children(rows)
        .probe()
        .into_any_element()
}

/// The thread details card: a branch ahead with changes and a calm context, a clean tree and a
/// hot context; a long branch, a detached `HEAD`, a folder without git and a thread with nothing
/// to show; the hovered label, chevron and rows; the open editor menu; the Changes tooltip.
pub static THREAD_DETAILS: Story = Story {
    name: "thread-details",
    title: "Thread details",
    size: (320., 760.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery::open_story;
    use crate::testing::{Layout, headless_app, layout};
    use crate::theme::ThemeChoice;
    use crate::thread::details::ROW;

    fn state_of(name: &str) -> usize {
        STATES.iter().position(|s| s.name == name).expect("a state")
    }

    fn open(cx: &mut gpui_kit::HeadlessAppContext, state: &str, theme: ThemeChoice) -> Layout {
        let window = open_story(cx, &THREAD_DETAILS, state_of(state), theme);
        layout(cx, window)
    }

    fn alpha(l: &Layout, name: &str) -> u8 {
        l.color_of(name).map_or(0, |c| c.0[3])
    }

    /// The fills of the hover shapes in both themes: white at 8% on a dark card, black at 3.5% on a
    /// light one; the whole rectangle and the part under the pointer, which stack.
    #[core::prelude::v1::test]
    fn the_hover_fills_are_t3codes_in_both_themes() {
        let mut cx = headless_app();
        for (theme, channel, a) in [
            (ThemeChoice::T3Dark, 255u8, 20u8),
            (ThemeChoice::T3Light, 0, 9),
        ] {
            let l = open(&mut cx, "hover-label", theme);
            for name in ["details-open-split", "details-open"] {
                let c = l.color_of(name).unwrap_or_else(|| panic!("{name} is not lit"));
                assert_eq!((c.0[0], c.0[3]), (channel, a), "{name}, {}", theme.label());
            }
            assert_eq!(alpha(&l, "details-open-chevron"), 0);
            let l = open(&mut cx, "hover-chevron", theme);
            for name in ["details-open-split", "details-open-chevron"] {
                assert_eq!(alpha(&l, name), a, "{name}, {}", theme.label());
            }
            assert_eq!(alpha(&l, "details-open"), 0);
            for (state, row) in [("hover-branch", "details-branch"), ("hover-changes", "details-changes")] {
                let l = open(&mut cx, state, theme);
                assert_eq!(alpha(&l, row), a, "{row}, {}", theme.label());
            }
            // Nothing lit at rest.
            let l = open(&mut cx, "default", theme);
            assert_eq!(alpha(&l, "details-branch"), 0);
        }
    }


    /// How many elements of a story are named `name` (a story has more than one card).
    fn count(l: &Layout, name: &str) -> usize {
        l.dump()
            .entries
            .iter()
            .filter(|e| e.name().rsplit('/').next() == Some(name))
            .count()
    }

    /// CP10.8: a card whose git is being read has the open row and no git rows; one that shows the
    /// last state while the new one is read has them, in a section of its own marked as such.
    #[core::prelude::v1::test]
    fn the_stages_story_shows_a_card_without_git_and_one_with_the_last_state_dimmed() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "stages", theme);
            assert_eq!(count(&l, "details-open"), 2, "{}", theme.label());
            assert_eq!(count(&l, "details-branch"), 1, "only the card with a last state");
            assert_eq!(count(&l, "details-git-refreshing"), 1);
            assert_eq!(count(&l, "details-git"), 0);
        }
    }

    /// CP10.8: with the editors' own logos the button and the menu draw pictures.
    #[core::prelude::v1::test]
    fn the_logos_stories_draw_the_editors_own_logos() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "logos", theme);
            assert_eq!(count(&l, "details-editor-logo"), 1, "{}", theme.label());
            let l = open(&mut cx, "menu-logos", theme);
            assert!(count(&l, "details-editor-logo") >= 1, "the button's logo, {}", theme.label());
        }
    }
    /// The menu state: the chevron clicked, the menu open under the row with the three entries
    /// (Kit menu items, each with a name), inside the story, the default one with its key.
    #[core::prelude::v1::test]
    fn the_menu_state_shows_the_entries_under_the_open_row() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "menu", theme);
            let item = |name: &str| {
                l.dump()
                    .entries
                    .iter()
                    .find(|e| e.role.as_deref() == Some("MenuItem") && e.label.as_deref() == Some(name))
                    .unwrap_or_else(|| panic!("no menu item {name}: {}", l.dump().to_text()))
                    .bounds
            };
            let (zed, code, explorer) = (item("Zed"), item("VS Code"), item("File Explorer"));
            assert!(zed.top() >= l.bounds("details-open-split").bottom());
            assert!(zed.top() < code.top() && code.top() < explorer.top());
            assert!(l.bounds("story").contains(&explorer.center()));
            assert!(alpha(&l, "details-open-chevron") > 0, "the chevron stays lit");
        }
    }

    /// Many editors found: every one in the menu, in the order found, then File Explorer, each
    /// row the menu's height; Cursor, chosen in Settings, is the default (the button names it).
    #[core::prelude::v1::test]
    fn the_menu_lists_every_editor_found() {
        let mut cx = headless_app();
        let l = open(&mut cx, "menu-editors", ThemeChoice::T3Dark);
        let rows: Vec<_> = l
            .dump()
            .entries
            .iter()
            .filter(|e| e.role.as_deref() == Some("MenuItem"))
            .map(|e| (e.label.clone().unwrap_or_default(), e.bounds))
            .collect();
        let names: Vec<&str> = rows.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Zed", "VS Code", "Cursor", "Windsurf", "VS Code Insiders", "Sublime Text",
                "IntelliJ IDEA", "Visual Studio", "File Explorer"
            ]
        );
        let row = crate::design::menu::row_height().as_f32();
        for (name, bounds) in &rows {
            assert_eq!(bounds.size.height.as_f32(), row, "{name}");
            assert!(l.bounds("story").contains(&bounds.center()), "{name} inside the story");
        }
        assert_eq!(l.get("details-open").unwrap().label.as_deref(), Some("Open in Cursor"));
    }

    /// The Changes tooltip: the label, then the table with the kinds that have changes in the
    /// order Code, Tests, Generated, a rule and Total; additions green, deletions red.
    #[core::prelude::v1::test]
    fn the_changes_tooltip_is_a_table_by_kind_with_a_total() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "changes-tip", theme);
            let names = ["kind-code", "kind-tests", "kind-generated", "kind-total"];
            let tops: Vec<f32> = names.iter().map(|n| l.bounds(n).top().as_f32()).collect();
            assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
            assert!(l.get("kind-docs").is_err() && l.get("kind-mocks").is_err());
            // Three columns: labels, additions, deletions, each aligned across the rows.
            l.check()
                .same_row("kind-code", "added-code")
                .same_row("added-code", "removed-code")
                .same_row("kind-total", "added-total")
                .inside("changes-table", "story")
                .assert();
            assert!(
                (l.bounds("added-code").right() - l.bounds("added-total").right())
                    .as_f32()
                    .abs()
                    < 0.5,
                "the numbers line up on their right edge"
            );
            let palette = if theme.is_dark() {
                crate::design::tokens::Palette::dark()
            } else {
                crate::design::tokens::Palette::light()
            };
            assert_eq!(
                l.text_color_of("added-code").map(|c| c.0),
                Some([palette.success_foreground.r, palette.success_foreground.g, palette.success_foreground.b, 255])
            );
            assert_eq!(
                l.text_color_of("removed-code").map(|c| c.0),
                Some([palette.error_foreground.r, palette.error_foreground.g, palette.error_foreground.b, 255])
            );
            // The label bubble is above the table.
            assert!(l.get("changes-tip").is_ok());
            // A clean tree: the label only.
            let small = open(&mut cx, "changes-tip-small", theme);
            assert!(small.get("changes-table").is_err(), "no table without changes");
        }
    }

    /// CP10.1: the Requests row sits under the context row, the card's row height, its number at
    /// the right edge, and says "N requests"; a prompt above the window is drawn as it is, a full
    /// bar and "over the window" in its name; with no context yet the row is alone in the section.
    #[core::prelude::v1::test]
    fn the_requests_row_is_under_the_context_and_an_over_the_window_prompt_is_said() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            let l = open(&mut cx, "usage", theme);
            let requests = l.dump().named("details-requests");
            let contexts = l.dump().named("details-context");
            assert_eq!(requests.len(), 3, "{}", l.dump().to_text());
            assert_eq!(contexts.len(), 2);
            let labels: Vec<_> = requests.iter().map(|e| e.label.clone().unwrap_or_default()).collect();
            assert_eq!(labels, ["100 requests", "37 requests", "1 request"]);
            for (request, context) in requests.iter().zip(&contexts) {
                assert_eq!(request.bounds.size.height.as_f32(), ROW);
                assert_eq!(request.bounds.top(), context.bounds.bottom(), "under the context row");
                assert_eq!(request.bounds.left(), context.bounds.left());
            }
            for number in l.dump().named("requests-number") {
                let row = requests
                    .iter()
                    .find(|r| r.bounds.contains(&number.bounds.center()))
                    .expect("a number inside its row");
                assert!(
                    (row.bounds.right().as_f32() - 16. - number.bounds.right().as_f32()).abs() < 0.5,
                    "the number is at the row's right padding"
                );
            }
            // The over card: 750k of 256k, named so, the bar full.
            let names: Vec<_> = contexts.iter().map(|e| e.label.clone().unwrap_or_default()).collect();
            assert_eq!(names[0], "Context 27k / 200k (13%)");
            assert_eq!(names[1], "Context 750k / 256k (over the window)");
            let (fills, bars) = (l.dump().named("context-fill"), l.dump().named("context-bar"));
            assert!((fills[1].bounds.size.width.as_f32() - bars[1].bounds.size.width.as_f32()).abs() < 0.5);
            // No context yet: the Requests row alone, as wide as a context row.
            let alone = requests[2];
            assert!((alone.bounds.size.width.as_f32() - contexts[0].bounds.size.width.as_f32()).abs() < 0.5);
        }
    }
}
