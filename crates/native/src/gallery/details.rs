//! The thread details card's story (CP8.2): the box at the top right of the thread, in the states
//! that differ. `default`: a branch ahead of its remote, "Changes vs origin/main +233 -2" and the
//! context at 27k / 200k, as in `thread-details-card-dark.jpg`; and the same repository with the
//! working tree clean and a hot context. `edge`: a branch name and a base far too long for the
//! card, a detached `HEAD`, a folder that is not a repository (the card has the open row and the
//! context only), no folder at all and no context yet (the card is empty and draws nothing).
//! t3code's two themes.
//!
//! Each card lives in the story window's element state (`use_keyed_state`), so its model reads
//! survive the frames the harness draws.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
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
        header_data::{BaseChanges, GitState, GitSummary, HeaderInfo},
    },
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const STATES: [State; 2] = [at_rest("default"), at_rest("edge")];

/// One card of a story.
struct Card {
    info: HeaderInfo,
    context: Option<(usize, usize)>,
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

fn repo(branch: &str, base: &str, ahead: i64, files: usize, vs: (u64, u64), now: (u64, u64)) -> GitState {
    GitState::Repo(GitSummary {
        branch: Some(branch.to_string()),
        upstream: Some(format!("origin/{branch}")),
        ahead,
        changed: files,
        unstaged: files,
        added: now.0,
        removed: now.1,
        vs_base: Some(BaseChanges {
            base: base.to_string(),
            added: vs.0,
            removed: vs.1,
        }),
        ..GitSummary::default()
    })
}

fn cards(state: &str) -> Vec<Card> {
    match state {
        "edge" => vec![
            Card {
                info: info(
                    "C:\\work\\a-folder",
                    repo(
                        "feature/a-very-long-branch-name-that-keeps-going-and-going-and-going",
                        "origin/a-trunk-with-an-unusually-long-name",
                        12,
                        3,
                        (12_345, 6_789),
                        (3, 4),
                    ),
                ),
                context: Some((190_000, 200_000)),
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
            },
            Card {
                info: info("C:\\work\\no-git-here", GitState::NoRepo),
                context: Some((18_000, 200_000)),
            },
            Card {
                info: info("", GitState::NoRepo),
                context: None,
            },
        ],
        _ => vec![
            Card {
                info: info(
                    "C:\\work\\hermes-rs",
                    repo("main", "origin/main", 2, 4, (233, 2), (30, 1)),
                ),
                context: Some((27_000, 200_000)),
            },
            Card {
                info: info(
                    "C:\\work\\hermes-rs",
                    repo("native/p8-trial", "origin/main", 0, 0, (0, 0), (0, 0)),
                ),
                context: Some((182_000, 200_000)),
            },
        ],
    }
}

/// The card of one description, over the fixture thread `t1`.
fn make(card: &Card, cx: &mut App) -> Entity<ThreadDetails> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    backend.set_header("t1", card.info.clone());
    let mut controls = FixtureBackend::default_controls();
    controls.context = card.context;
    backend.set_controls("t1", controls);
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    app.update(cx, |app, cx| app.open("t1", cx));
    let thread = app
        .read(cx)
        .thread()
        .cloned()
        .expect("the open thread's model");
    let composer = app.read(cx).composer().cloned();
    cx.new(|cx| ThreadDetails::new(app, thread, composer, cx))
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let details = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("thread-details-story-{name}").into()),
        cx,
        |_, cx| {
            cards(name)
                .iter()
                .map(|card| make(card, cx))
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
        .children(rows)
        .probe()
        .into_any_element()
}

/// The thread details card: a branch ahead with changes and a calm context, a clean tree and a
/// hot context; then a long branch and base, a detached `HEAD`, a folder without git and a thread
/// with nothing to show.
pub static THREAD_DETAILS: Story = Story {
    name: "thread-details",
    title: "Thread details",
    size: (320., 760.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};
