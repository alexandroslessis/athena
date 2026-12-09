//! The Usage page's story (CP7.3): the settings screen at 900 x 640 on the sample report
//! ([`crate::settings::usage::sample`]), the same page drawn tall enough to show every table (900
//! and 640 px wide, so the long model name and the partial and unknown costs are in the picture),
//! and the states it can be in: loading, nothing recorded yet, and a failed read. The data is
//! given to the screen directly
//! ([`SettingsView::show_usage`]), as the Athena stories do.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
};
use athena_core::usage::UsageReport;

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    model::{
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    settings::{Section, SettingsView, pages::Native, usage},
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const USAGE: [State; 6] = [
    at_rest("populated"),
    at_rest("whole"),
    at_rest("whole-narrow"),
    at_rest("loading"),
    at_rest("empty"),
    at_rest("failed"),
];

const WIDTH: f32 = 900.;
const HEIGHT: f32 = 640.;
const NARROW: f32 = 640.;
/// Tall enough for the whole populated page.
const WHOLE: f32 = 1960.;

fn size(name: &str) -> (f32, f32) {
    match name {
        "whole" => (WIDTH, WHOLE),
        "whole-narrow" => (NARROW, WHOLE),
        _ => (WIDTH, HEIGHT),
    }
}

fn scene(name: &str, view: &mut SettingsView, cx: &mut gpui_kit::Context<SettingsView>) {
    let report = match name {
        "loading" => None,
        "empty" => Some(Ok(UsageReport {
            days: athena_core::usage::REPORT_DAYS,
            ..Default::default()
        })),
        "failed" => Some(Err("The session database is locked by another process.".to_string())),
        _ => Some(Ok(usage::sample())),
    };
    view.show_usage(report, cx);
}

fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<SettingsView> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    let name = name.to_string();
    cx.new(|cx| {
        let mut view = SettingsView::new(app, Section::Usage, Native::default(), window, cx);
        view.set_now(NOW_MS);
        view.set_width(size(&name).0);
        scene(&name, &mut view, cx);
        view
    })
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("usage-story-{name}").into()),
        cx,
        |window, cx| make(name, window, cx),
    );
    let (width, height) = size(name);
    div()
        .id("usage-frame")
        .w(px(width))
        .h(px(height))
        .child(view.read(cx).clone())
        .probe()
        .into_any_element()
}

pub static USAGE_PAGE: Story = Story {
    name: "usage",
    title: "Usage",
    size: (WIDTH + 24., WHOLE + 24.),
    themes: Themes::T3,
    states: &USAGE,
    render: |state, window, cx| cell(state, window, cx),
};
