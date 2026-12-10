//! The right panel's diff story (CP6.1): the panel as the app draws it (a 380 x 620 pane: the tab
//! strip, the toolbar, the changed files, the diff) over a fake repository
//! ([`crate::panel::fixture`]). `working`: the working tree as it opens, every file collapsed
//! (CP8.8); `hover`: the pointer on a file's header, the whole row lit; `open`: two files opened;
//! `tree`: the folder tree, `src/main.rs` open; `split`: side by side; `confirm`: a file's revert
//! waiting for its confirmation (the file opens to show what is reverted); `empty`: a turn that
//! changed nothing, with the note. (CP6.2 moved the Files tab to its own story, `panel-files`.)
//! The story `panel-diff-divider`: the divider between the list and the diff dragged up (`short`:
//! three rows) and down (`tall`).
//! References: `sidebar-diff.png`, `sidebar-diff-content.png`, `sidebar-right.png`.
//!
//! The panel is given its data directly ([`crate::panel::diff::DiffPanel::show_data`], and
//! `show_open` for the files opened): a story is drawn twice by the harness and must not wait
//! for a background read. The panels live in the story window's element state, so what Kit
//! prepares in the background (syntax colours, word-level emphasis) is there for the second frame.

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
        RightPanel,
        data::{DiffData, Revert, Scope},
        fixture::FixtureDiffs,
    },
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const STATES: [State; 7] = [
    at_rest("working"),
    State {
        name: "hover",
        interaction: Interaction::Hover("diff-file-row:1"),
    },
    at_rest("open"),
    at_rest("tree"),
    at_rest("split"),
    at_rest("confirm"),
    at_rest("empty"),
];

/// The width of the pane in the app at its default size, and a height that shows a diff.
pub const WIDTH: f32 = 380.;
pub const HEIGHT: f32 = 620.;

fn data(patch: String, revert: Revert) -> DiffData {
    DiffData {
        patch,
        revert,
        ..DiffData::default()
    }
}

/// The right panel of one state, over the fixture thread `t1`.
fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<RightPanel> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    app.update(cx, |app, cx| app.open("t1", cx));
    let thread = app.read(cx).thread().cloned();
    let name = name.to_string();
    cx.new(|cx| {
        let mut panel = RightPanel::new(app, window, cx);
        panel.set_thread(thread, cx);
        let sample = FixtureDiffs::sample();
        let diff = panel.diff().clone();
        diff.update(cx, |d, cx| match name.as_str() {
            "empty" => {
                d.set_scope_quietly(Scope::Turn);
                d.show_data(
                    Scope::Turn,
                    DiffData {
                        note: Some("No edits of the latest turn are known.".to_string()),
                        ..DiffData::default()
                    },
                    cx,
                );
            }
            _ => {
                d.show_data(
                    Scope::WorkingTree,
                    data(sample.working.clone(), Revert::ToHead),
                    cx,
                );
                match name.as_str() {
                    "open" => d.show_open(&["Cargo.toml", "src/main.rs"], cx),
                    "tree" => {
                        d.set_tree(true, cx);
                        d.show_open(&["src/main.rs"], cx);
                    }
                    "split" => {
                        d.set_split(true, cx);
                        d.show_open(&["src/main.rs"], cx);
                    }
                    "confirm" => {
                        d.show_open(&["src/main.rs"], cx);
                        d.ask_revert("src/main.rs", cx);
                    }
                    // The divider between the list and the diff dragged up (three rows show, the
                    // list scrolls) and down (the list taller than its seven rows).
                    "short" => {
                        d.set_list_height(Some(3. * crate::panel::diff::LIST_ROW), cx);
                        d.show_open(&["src/main.rs"], cx);
                    }
                    "tall" => {
                        d.set_list_height(Some(260.), cx);
                        d.show_open(&["src/main.rs"], cx);
                    }
                    _ => {}
                }
            }
        });
        panel
    })
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let panel = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("panel-diff-story-{name}").into()),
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

/// The right panel's diff in seven states.
pub static PANEL_DIFF: Story = Story {
    name: "panel-diff",
    title: "Right panel: diff",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

const DIVIDER_STATES: [State; 2] = [at_rest("short"), at_rest("tall")];

/// The divider between the diff tab's file list and its diff, dragged up and down.
pub static PANEL_DIFF_DIVIDER: Story = Story {
    name: "panel-diff-divider",
    title: "Right panel: diff, the list resized",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &DIVIDER_STATES,
    render: cell,
};
