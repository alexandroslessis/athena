//! Stories of the new-thread screen (CP12.10): the folder and branch under the message box, the
//! branch list and the details card. t3code: `new-thread-composer-row.png`.

use gpui_kit::{
    AnyElement, App, AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div, px,
};

use super::{State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    thread::{
        header_data::{DraftPlace, GitState, GitSummary},
        new_thread::At,
    },
    ui_state::UiState,
    workspace::Workspace,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: super::Interaction::None,
    }
}

const STATES: [State; 4] = [
    at_rest("repository"),
    at_rest("no-repository"),
    at_rest("branches"),
    at_rest("card"),
];

pub static NEW_THREAD: Story = Story {
    name: "new-thread",
    title: "New thread: folder and branch",
    size: (1024., 624.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

/// The fixture's "structure" project on a branch with changes (the current one of the fixture's
/// branch list), or a folder with no repository.
pub(crate) fn backend(repository: bool) -> std::sync::Arc<FixtureBackend> {
    let backend = FixtureBackend::new(fixture::snapshot());
    let git = if repository {
        GitState::Repo(GitSummary {
            branch: Some("main".into()),
            upstream: Some("origin/main".into()),
            ahead: 2,
            changed: 3,
            unstaged: 3,
            added: 120,
            removed: 8,
            ..GitSummary::default()
        })
    } else {
        GitState::NoRepo
    };
    backend.set_draft_place(
        "prj_structure",
        DraftPlace {
            folder: Some(r"C:\work\structure".into()),
            git,
        },
    );
    backend
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let id = |kind: &str| gpui_kit::ElementId::Name(format!("new-thread-{kind}-{name}").into());
    let frame = window.use_keyed_state(id("frame"), cx, |window, cx| {
        let backend = backend(name != "no-repository");
        let model = cx.new(|cx| {
            AppModel::with_snapshot(backend, fixture::snapshot(), cx).with_clock(|| NOW_MS)
        });
        let app = model.clone();
        let frame = cx.new(|cx| Workspace::with_model(UiState::default(), None, app, window, cx));
        frame.update(cx, |ws, _| {
            ws.set_frame_size(Some(gpui_kit::size(px(1000.), px(600.))))
        });
        model.update(cx, |m, cx| m.new_thread("prj_structure", cx));
        frame
    });
    // The list and the card are opened once the screen is there and its folder is read.
    let done = window.use_keyed_state(id("done"), cx, |_, _| false);
    let workspace = frame.read(cx).clone();
    let row = workspace.read(cx).new_thread_row().cloned();
    if !*done.read(cx)
        && let Some(row) = row
        && row.read(cx).place().is_some()
    {
        done.update(cx, |done, _| *done = true);
        match name {
            "branches" => row.update(cx, |row, cx| row.set_branch_menu(At::Row, true, window, cx)),
            "card" => workspace.update(cx, |ws, cx| ws.toggle_details(cx)),
            _ => {}
        }
    }
    div()
        .id("new-thread-frame")
        .w(px(1000.))
        .h(px(600.))
        .child(frame.read(cx).clone())
        .probe()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery::open_story;
    use crate::testing::{draw, headless_app, layout};
    use crate::theme::ThemeChoice;

    #[test]
    fn each_state_shows_what_it_says() {
        for theme in [ThemeChoice::T3Dark, ThemeChoice::T3Light] {
            for (ix, state) in STATES.iter().enumerate() {
                let mut cx = headless_app();
                let window = open_story(&mut cx, &NEW_THREAD, ix, theme);
                // The folder is read, then the list or the card opens.
                for _ in 0..3 {
                    cx.run_until_parked();
                    draw(&mut cx, window);
                }
                let l = layout(&mut cx, window);
                let has = |name: &str| l.get(name).is_ok();
                assert!(has("new-thread-row"), "{}", state.name);
                assert_eq!(has("new-thread-branch"), state.name != "no-repository");
                assert_eq!(has("branch-menu"), state.name == "branches", "{}", state.name);
                assert_eq!(has("thread-details"), state.name == "card", "{}", state.name);
            }
        }
    }
}
