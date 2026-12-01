//! The first-run welcome page's story (CP8.1, [`crate::onboarding`]): as the app draws it in the
//! main area, a fresh install with the endpoint form open (`new`), one endpoint saved and a few
//! folders added (`ready`), and a narrow window, where the bands' labels go above their rows
//! (`narrow`). t3code: `components/onboarding/WelcomePage.tsx`.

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
    settings::{SettingsView, pages::Native},
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const WELCOME: [State; 3] = [at_rest("new"), at_rest("ready"), at_rest("narrow")];

const WIDTH: f32 = 900.;
const HEIGHT: f32 = 820.;
const NARROW: f32 = 400.;

fn width(name: &str) -> f32 {
    if name == "narrow" { NARROW } else { WIDTH }
}

fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<SettingsView> {
    let mut snapshot = fixture::snapshot();
    if name != "ready" {
        snapshot.projects.clear();
        snapshot.threads.clear();
    }
    let backend = FixtureBackend::new(snapshot.clone());
    if name != "ready" {
        backend.settings_fixture().without_endpoints();
    }
    let data = backend.settings_fixture().data();
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    let name = name.to_string();
    cx.new(|cx| {
        let mut view = SettingsView::welcome(app, Native::default(), window, cx);
        view.set_width(width(&name));
        view.show_data(data, Vec::new(), cx);
        if name != "ready" {
            view.open_form("", window, cx);
        }
        view
    })
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("welcome-story-{name}").into()),
        cx,
        |window, cx| make(name, window, cx),
    );
    div()
        .id("welcome-frame")
        .w(px(width(name)))
        .h(px(HEIGHT))
        .child(view.read(cx).clone())
        .probe()
        .into_any_element()
}

pub static WELCOME_PAGE: Story = Story {
    name: "welcome",
    title: "Welcome (first run)",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &WELCOME,
    render: |state, window, cx| cell(state, window, cx),
};
