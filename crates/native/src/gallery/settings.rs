//! The settings screen's story (CP7.1): the screen as the app draws it at 900 x 640 over the
//! fixture settings ([`crate::settings::fixture`]), one state per page that has something to
//! look at, and the control states (an unsaved field, a refusal, "Saved", the question card), plus
//! the section list as the icon rail at 640 px. The masked key field is in `form`.
//!
//! No t3code screenshot of its settings exists (its window cannot be driven from here); the
//! layout follows `components/settings/settingsLayout.tsx` and `SettingsSidebarNav.tsx`
//! (see `crates/native/src/settings/mod.rs`).
//!
//! The screen is given its data directly ([`SettingsView::show_data`]) and lives in the story
//! window's element state, as the panel's story does.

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
    settings::{
        Confirm, Section, SettingsView,
        api::Op,
        pages::{ModelOpt, Native},
        spec::RowState,
    },
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const STATES: [State; 15] = [
    at_rest("general"),
    at_rest("general-end"),
    at_rest("providers"),
    at_rest("form"),
    at_rest("models"),
    at_rest("context"),
    at_rest("budget"),
    at_rest("sandbox"),
    at_rest("archived"),
    at_rest("maintenance"),
    at_rest("confirm"),
    at_rest("narrow"),
    // The default model's list open, with a favourite and a recent pick (CP12.9).
    at_rest("model-list"),
    at_rest("model-list-narrow"),
    // Each tool said once, in words, under one line about all of them (CP12.11).
    at_rest("tools"),
];

pub const WIDTH: f32 = 900.;
pub const HEIGHT: f32 = 640.;
const NARROW: f32 = 640.;

fn models() -> Vec<ModelOpt> {
    FixtureBackend::default_choices().entries
}

/// The fixture's models and a provider with readable names, long ids and one of its own name.
fn named_models() -> Vec<ModelOpt> {
    let entry = |model: &str, name: Option<&str>| ModelOpt {
        provider: "openrouter".into(),
        provider_name: "OpenRouter".into(),
        model: model.into(),
        name: name.map(Into::into),
    };
    let mut models = models();
    models.extend([
        entry("anthropic/claude-sonnet-5.6", Some("Anthropic: Claude Sonnet 5.6")),
        entry("openrouter/auto", None),
        entry("aion-labs/aion-rp-llama-3.1-8b-instruct-extended-context-preview", None),
    ]);
    models
}

/// How wide a state's screen is.
fn width_of(name: &str) -> f32 {
    if name.ends_with("narrow") { NARROW } else { WIDTH }
}

fn make(name: &str, window: &mut Window, cx: &mut App) -> Entity<SettingsView> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let data = backend.settings_fixture().data();
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    let section = match name {
        "providers" | "form" => Section::Providers,
        "models" | "context" | "model-list" | "model-list-narrow" => Section::Models,
        "budget" => Section::Budget,
        "sandbox" => Section::Sandbox,
        "tools" => Section::Tools,
        "archived" | "confirm" => Section::Archived,
        "maintenance" => Section::Maintenance,
        _ => Section::General,
    };
    let name = name.to_string();
    cx.new(|cx| {
        let mut view = SettingsView::new(app, section, Native::default(), window, cx);
        view.set_now(NOW_MS);
        view.set_width(width_of(&name));
        view.show_data(data, models(), cx);
        match name.as_str() {
            "form" => view.open_form("fixture", window, cx),
            "budget" => {
                view.preset_text("cfg:budget.max_iterations", "0");
                view.preset_state(
                    "cfg:budget.result_size_pct",
                    RowState::Failed(
                        "budget.result_size_pct must be a whole number from 1 to 400".into(),
                    ),
                );
                view.preset_state("cfg:budget.profile", RowState::Saved(String::new()));
            }
            "model-list" | "model-list-narrow" => {
                let mut memory = crate::thread::composer::data::ModelMemory::default();
                memory.toggle_favourite("openrouter", "openrouter/auto");
                memory.used("openrouter", "anthropic/claude-sonnet-5.6");
                view.models = named_models();
                view.model_memory = memory.clone();
                view.listed_memory = memory;
                view.open_select = Some("model.default".into());
            }
            "maintenance" => view.preset_state("maint.schedule", RowState::Saved(String::new())),
            // Models ▸ Context window: the default model on Auto (the endpoint's 32k as the
            // placeholder), one model with its own window and the Custom badge,
            // Another model (the page scrolled to its end).
            // General's last group: how a turn runs, Steer and the retries (CP11.14).
            "context" | "general-end" => view.pin_page_to_end(),
            "confirm" => view.preset_confirm(Confirm {
                title: "Delete \"Old spike: websocket reconnect\"?".into(),
                detail:
                    "The thread and all its messages are deleted for good. This cannot be undone."
                        .into(),
                accept: "Delete".into(),
                danger: true,
                row: "arch:a1".into(),
                op: Some(Op::DeleteArchived("a1".into())),
            }),
            _ => {}
        }
        view
    })
}

fn cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("settings-story-{name}").into()),
        cx,
        |window, cx| make(name, window, cx),
    );
    let width = width_of(name);
    div()
        .id("settings-frame")
        .w(px(width))
        .h(px(HEIGHT))
        .child(view.read(cx).clone())
        .probe()
        .into_any_element()
}

/// The settings screen in its states.
pub static SETTINGS: Story = Story {
    name: "settings",
    title: "Settings",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

// --- Settings ▸ About ▸ Updates (CP10.6) ------------------------------------------------------------

const UPDATE_STATES: [State; 6] = [
    at_rest("idle"),
    at_rest("up-to-date"),
    at_rest("available"),
    at_rest("downloading"),
    at_rest("ready"),
    at_rest("failed"),
];

const UPDATE_HEIGHT: f32 = 560.;

fn update_state(name: &str) -> crate::model::update::UpdateState {
    use crate::model::update::{UpdateProgress, UpdateState};
    use crate::settings::fixture::FixtureUpdate;
    let release = FixtureUpdate::sample_release();
    match name {
        "up-to-date" => UpdateState::UpToDate { latest: env!("CARGO_PKG_VERSION").into(), ahead: false },
        "available" => UpdateState::Available(release),
        "downloading" => {
            let progress = Arc::new(UpdateProgress::default());
            progress.set(12_400_000, Some(34_000_000));
            UpdateState::Downloading { release, progress }
        }
        "ready" => UpdateState::Ready {
            release,
            path: r"C:\fixture\updates\Athena_0.9.0_x64-setup.exe".into(),
        },
        "failed" => UpdateState::Failed {
            error: "The downloaded installer does not match the release's SHA-256 file, so it was deleted.".into(),
            release: Some(release),
        },
        _ => UpdateState::Idle,
    }
}

fn make_update(name: &str, window: &mut Window, cx: &mut App) -> Entity<SettingsView> {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let data = backend.settings_fixture().data();
    let state = update_state(name);
    let app = cx.new(|cx| {
        let mut app = AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS);
        app.set_update(state, cx);
        app
    });
    cx.new(|cx| {
        let mut view = SettingsView::new(app, Section::About, Native::default(), window, cx);
        view.set_now(NOW_MS);
        view.set_width(WIDTH);
        view.show_data(data, models(), cx);
        view
    })
}

fn update_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("settings-update-story-{name}").into()),
        cx,
        |window, cx| make_update(name, window, cx),
    );
    div()
        .id("settings-update-frame")
        .w(px(WIDTH))
        .h(px(UPDATE_HEIGHT))
        .child(view.read(cx).clone())
        .probe()
        .into_any_element()
}

/// Settings ▸ About ▸ Updates in its six states.
pub static SETTINGS_UPDATES: Story = Story {
    name: "settings-updates",
    title: "Settings: check for updates",
    size: (WIDTH + 24., UPDATE_HEIGHT + 24.),
    themes: Themes::T3,
    states: &UPDATE_STATES,
    render: update_cell,
};

// --- Settings ▸ General ▸ Import threads (CP11.19) ---------------------------------------------------

const IMPORT_STATES: [State; 6] = [
    at_rest("pick"),
    at_rest("list"),
    at_rest("running"),
    at_rest("done"),
    at_rest("failed"),
    at_rest("narrow"),
];

fn make_import(name: &str, window: &mut Window, cx: &mut App) -> Entity<SettingsView> {
    use crate::model::import::{ImportRun, Running};
    use crate::settings::fixture::FixtureImport;
    use crate::settings::import::{List, Stage};
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    let data = backend.settings_fixture().data();
    let app = cx.new(|cx| {
        AppModel::with_snapshot(Arc::clone(&backend) as _, snapshot, cx).with_clock(|| NOW_MS)
    });
    let name = name.to_string();
    cx.new(|cx| {
        let mut view = SettingsView::new(app.clone(), Section::General, Native::default(), window, cx);
        view.set_now(NOW_MS);
        view.set_width(if name == "narrow" { NARROW } else { WIDTH });
        view.show_data(data, models(), cx);
        let usual = FixtureImport::default().usual;
        let stage = match name.as_str() {
            "list" | "narrow" => Stage::List(List::new(
                usual[0].clone(),
                FixtureImport::sample_scan(),
            )),
            _ => Stage::Pick,
        };
        view.preset_import(stage, usual, cx);
        let sources = crate::settings::api::SettingsApi::import_sources(
            backend.settings_fixture().as_ref(),
        );
        let run = match name.as_str() {
            "running" => Some(ImportRun::Running(Running::preset(sources[0], 3, 10))),
            "done" => Some(ImportRun::Done(athena_core::import::Outcome {
                imported: (0..7).map(|n| format!("ses_{n}")).collect(),
                failed: vec![(
                    "A thread with a very long name that does not fit on one line of the card".into(),
                    "reading the thread: database disk image is malformed".into(),
                )],
                unreadable: 2,
                cancelled: false,
            })),
            "failed" => Some(ImportRun::Failed(
                r"C:\fixture\other-app\state.db can't be read as a database".into(),
            )),
            _ => None,
        };
        if let Some(run) = run {
            app.update(cx, |app, cx| app.set_import_run(run, cx));
        }
        view
    })
}

fn import_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("settings-import-story-{name}").into()),
        cx,
        |window, cx| make_import(name, window, cx),
    );
    let width = if name == "narrow" { NARROW } else { WIDTH };
    div()
        .id("settings-frame")
        .w(px(width))
        .h(px(HEIGHT))
        .child(view.read(cx).clone())
        .probe()
        .into_any_element()
}

/// Import threads in its stages.
pub static SETTINGS_IMPORT: Story = Story {
    name: "settings-import",
    title: "Settings: import threads",
    size: (WIDTH + 24., HEIGHT + 24.),
    themes: Themes::T3,
    states: &IMPORT_STATES,
    render: import_cell,
};
