//! The states that had no story (CP12.14's inventory, `docs/native-ui/progress/phase-12.md`):
//! what a screen shows while it reads, when a read failed, with nothing in it, with too much in
//! it, with the keyboard on it. Each state is the app's own view over the fixture, as the other
//! screen stories are; the layouts are those views' (their headers name their t3code sources).
//!
//! `states-app` (starting, the data would not open), `states-thread` (the history would not
//! read), `states-sidebar` (a long list, long names, the keyboard on a row), `states-files`,
//! `states-settings`, `states-welcome`, `states-composer` (the model picker with no list),
//! `states-palette`, `states-toast`.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window, div, px, size,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    design::{Panel, panel::Edge, toast},
    dev::ProbeExt as _,
    model::{
        models::ModelList,
        AppModel, FixtureBackend,
        fixture::{self, NOW_MS},
    },
    palette::{self, Mode, Palette},
    panel::{RightPanel, Tab, fs::Refused},
    settings::{Load, Section, SettingsView, pages::Native},
    sidebar::data::{ProjectKind, Snapshot},
    thread::composer::Menu,
    ui_state::UiState,
    workspace::Workspace,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

/// The frame's size in the window stories.
const FRAME: (f32, f32) = (900., 600.);
const WINDOW: (f32, f32) = (FRAME.0 + 24., FRAME.1 + 24.);
const SETTINGS: (f32, f32) = (900., 640.);

/// A view made once per story state and kept by the story's window.
fn hosted<T: Render>(
    key: String,
    window: &mut Window,
    cx: &mut App,
    make: impl FnOnce(&mut Window, &mut App) -> Entity<T>,
) -> Entity<T> {
    window
        .use_keyed_state(ElementId::Name(key.into()), cx, |window, cx| make(window, cx))
        .read(cx)
        .clone()
}

/// Whether `key`'s step is still to do; it counts as done after this.
fn first(key: String, window: &mut Window, cx: &mut App) -> bool {
    let done = window.use_keyed_state(ElementId::Name(key.into()), cx, |_, _| false);
    let todo = !*done.read(cx);
    if todo {
        done.update(cx, |done, _| *done = true);
    }
    todo
}

fn framed(view: impl IntoElement, (width, height): (f32, f32)) -> AnyElement {
    div()
        .id("states-frame")
        .relative()
        .w(px(width))
        .h(px(height))
        .child(view)
        .probe()
        .into_any_element()
}

fn model(
    backend: &Arc<FixtureBackend>,
    snapshot: Snapshot,
    cx: &mut App,
) -> Entity<AppModel> {
    let backend = Arc::clone(backend);
    cx.new(|cx| AppModel::with_snapshot(backend as _, snapshot, cx).with_clock(|| NOW_MS))
}

/// The whole frame over `model` with `thread` opened.
fn opened(
    app: Entity<AppModel>,
    thread: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Workspace> {
    let view = frame(app.clone(), window, cx);
    app.update(cx, |app, cx| app.open(thread, cx));
    view
}

/// The whole frame over `model`.
fn frame(model: Entity<AppModel>, window: &mut Window, cx: &mut App) -> Entity<Workspace> {
    let frame = cx.new(|cx| Workspace::with_model(UiState::default(), None, model, window, cx));
    frame.update(cx, |ws, _| {
        ws.set_frame_size(Some(size(px(FRAME.0), px(FRAME.1))));
        ws.skip_welcome();
    });
    frame
}

fn app_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-app-{name}"), window, cx, |window, cx| {
        let model = cx.new(|cx| {
            let mut model = AppModel::starting();
            if name == "failed" {
                model.fail(
                    "sessions.db could not be opened: the database disk image is malformed \
                     (C:\\Users\\you\\AppData\\Roaming\\athena\\sessions.db)"
                        .into(),
                    cx,
                );
            }
            model
        });
        let view = frame(model, window, cx);
        view.update(cx, |ws, cx| {
            ws.name_data_folder(r"C:\Users\you\AppData\Roaming\athena".into());
            ws.say_starting(cx);
        });
        view
    });
    framed(view, FRAME)
}

fn thread_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-thread-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.fail_history(
            "t1",
            Some("database is locked: another program holds sessions.db (close it and open the thread again)"),
        );
        let app = model(&backend, fixture::snapshot(), cx);
        opened(app, "t1", window, cx)
    });
    framed(view, FRAME)
}

/// Names longer than their places.
fn long_names() -> Snapshot {
    let mut snapshot = fixture::snapshot();
    // "No project" is the app's own heading: its name cannot be long.
    for project in snapshot.projects.iter_mut().filter(|p| p.kind != ProjectKind::None) {
        project.name = format!("{} with a very long name that goes on past the sidebar", project.name);
    }
    for thread in &mut snapshot.threads {
        thread.title = format!(
            "{}, and a title that says far more than one row of the sidebar can hold",
            thread.title
        );
        thread.branch = Some("feature/a-branch-name-that-is-much-too-long-for-its-place".into());
    }
    snapshot
}

fn sidebar_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-sidebar-{name}"), window, cx, |window, cx| {
        let snapshot = match name {
            "long-list" => fixture::many(40),
            "long-names" => long_names(),
            _ => fixture::snapshot(),
        };
        let backend = FixtureBackend::new(snapshot.clone());
        let app = model(&backend, snapshot, cx);
        match name {
            "long-names" => opened(app, "t1", window, cx),
            _ => frame(app, window, cx),
        }
    });
    if name == "keyboard" && first(format!("states-sidebar-did-{name}"), window, cx) {
        let sidebar = view.read(cx).sidebar_view().clone();
        // After the frame is drawn: a key can be pressed only then.
        window.defer(cx, move |window, cx| {
            // A key first, so that the window counts the input as the keyboard's.
            if let Ok(key) = gpui_kit::Keystroke::parse("shift") {
                window.dispatch_keystroke(key, cx);
            }
            sidebar.update(cx, |s, cx| {
                s.focus(window, cx);
                s.move_cursor(true, cx);
                s.move_cursor(true, cx);
            });
        });
    }
    framed(view, FRAME)
}

fn files_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-files-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        let app = model(&backend, fixture::snapshot(), cx);
        app.update(cx, |app, cx| app.open("t1", cx));
        let thread = app.read(cx).thread().cloned();
        cx.new(|cx| {
            let mut panel = RightPanel::new(app, window, cx);
            panel.set_thread(thread, cx);
            panel.show_tab(Tab::Files, cx);
            let files = panel.files().clone();
            files.update(cx, |f, cx| {
                use crate::panel::fs::{Entry, Listing};
                match name {
                    "loading" => f.show_root(None, cx),
                    "read-failed" => f.show_root(
                        Some(Err("Could not read the folder: Access is denied. (os error 5)".into())),
                        cx,
                    ),
                    "empty-folder" => f.show_root(Some(Ok(Listing::default())), cx),
                    "long-names" => {
                        let entry = |name: &str, dir: bool| Entry {
                            name: name.into(),
                            dir,
                            ignored: false,
                            link: false,
                            escapes: false,
                        };
                        f.show_root(
                            Some(Ok(Listing {
                                entries: vec![
                                    entry("a-folder-with-a-name-that-does-not-fit-the-panel-at-all", true),
                                    entry("an_extremely_long_file_name_of_a_generated_report_2026_final_v2.md", false),
                                    entry("short.rs", false),
                                ],
                                hidden: 0,
                            })),
                            cx,
                        );
                    }
                    other => {
                        let view = f.view().clone();
                        f.show_file_mode(cx);
                        view.update(cx, |v, cx| match other {
                            "file-loading" => v.show_pending("src/main.rs", cx),
                            _ => v.show_refused(
                                "target/build.log",
                                Refused::TooLarge {
                                    path: "target/build.log".into(),
                                    size: 48 * 1024 * 1024,
                                },
                                cx,
                            ),
                        });
                    }
                }
            });
            panel
        })
    });
    framed(
        Panel::pane("right-panel", Edge::Left)
            .size_full()
            .child(view),
        (super::panel_files::WIDTH, super::panel_files::HEIGHT),
    )
}

fn settings_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-settings-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        let mut data = backend.settings_fixture().data();
        let app = model(&backend, fixture::snapshot(), cx);
        let section = match name {
            "keybindings" => Section::Keybindings,
            "data" => Section::Data,
            "archived-empty" => Section::Archived,
            "memory-loading" | "memory-failed" => Section::Memory,
            "skills-empty" => Section::Skills,
            "staging-loading" => Section::Staging,
            _ => Section::General,
        };
        if name == "archived-empty" {
            data.archived.clear();
        }
        cx.new(|cx| {
            let mut view = SettingsView::new(app, section, Native::default(), window, cx);
            view.set_now(NOW_MS);
            view.set_width(SETTINGS.0);
            view.show_data(data, FixtureBackend::default_choices().entries, cx);
            match name {
                "loading" => view.show_load(Load::Loading, cx),
                "failed" => view.show_load(
                    Load::Failed("config.json is not valid JSON: expected `,` or `}` at line 12".into()),
                    cx,
                ),
                "memory-loading" => view.show_reference(|h| h.memory = None, cx),
                "memory-failed" => view.show_reference(
                    |h| h.memory = Some(Err("memory.db could not be opened: the file is in use".into())),
                    cx,
                ),
                "skills-empty" => {
                    view.show_reference(|h| h.skills = Some(Ok(Default::default())), cx)
                }
                "staging-loading" => view.show_reference(|h| h.staged = None, cx),
                _ => {}
            }
            view
        })
    });
    framed(view, SETTINGS)
}

fn welcome_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-welcome-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::empty());
        let app = model(&backend, fixture::empty(), cx);
        cx.new(|cx| {
            let mut view = SettingsView::welcome(app, Native::default(), window, cx);
            view.set_width(SETTINGS.0);
            view.show_load(
                match name {
                    "failed" => Load::Failed(
                        "config.json is not valid JSON: expected `,` or `}` at line 12".into(),
                    ),
                    _ => Load::Loading,
                },
                cx,
            );
            view
        })
    });
    framed(view, SETTINGS)
}

fn composer_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-composer-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        match name {
            "models-failed" => backend.fail_choices(Some(
                "http://localhost:11434/v1/models: connection refused",
            )),
            "no-models" => backend.set_choices(Default::default()),
            _ => {
                let shared = Arc::clone(&backend) as _;
                ModelList::shared(&shared, cx).update(cx, |list, cx| list.hold_loading(cx));
            }
        }
        let app = model(&backend, fixture::snapshot(), cx);
        opened(app, "t1", window, cx)
    });
    // The picker is opened once the thread's composer is there.
    let composer = view.read(cx).composer_view().cloned();
    if let Some(composer) = composer
        && first(format!("states-composer-did-{name}"), window, cx)
    {
        composer.update(cx, |c, cx| c.toggle_menu(Menu::Model, window, cx));
    }
    framed(view, FRAME)
}

fn palette_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-palette-{name}"), window, cx, |window, cx| {
        cx.new(|cx| {
            let mut items: Vec<palette::Item> = Workspace::palette_items()
                .into_iter()
                .filter(|item| item.kind != palette::Kind::Action)
                .take(4)
                .collect();
            if name == "long-titles" {
                for item in &mut items {
                    item.title = format!("{} {}", item.title, "and then some more words ".repeat(4));
                    item.subtitle = Some("a-project-with-a-very-long-name-indeed".into());
                }
            }
            let mut p = Palette::new(Mode::All, items, window, cx);
            if name == "searching" {
                p.set_query("zzzz", window, cx);
            }
            p
        })
    });
    framed(view, (640., 420.))
}

fn toast_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let view = hosted(format!("states-toast-{name}"), window, cx, |window, cx| {
        let backend = FixtureBackend::new(fixture::snapshot());
        let app = model(&backend, fixture::snapshot(), cx);
        let view = opened(app, "t1", window, cx);
        let day = std::time::Duration::from_secs(86_400);
        view.update(cx, |ws, cx| {
            if name == "long" {
                ws.push_toast(
                    toast::ToastSpec::new(
                        toast::Kind::Error,
                        "The queued message could not be sent to the model",
                    )
                    .description(
                        "The endpoint answered 429: rate limit reached for this key. Wait a \
                         minute, or pick another model in the message box. \
                         https://openrouter.ai/docs/limits#rate-limits-and-credits",
                    )
                    .action("Open thread")
                    .ttl(day),
                    cx,
                );
            } else {
                for (kind, title) in [
                    (toast::Kind::Info, "Skills folder read again"),
                    (toast::Kind::Success, "Review finished: memory updated"),
                    (toast::Kind::Warning, "The fallback model answered"),
                    (toast::Kind::Error, "The export could not be written"),
                ] {
                    ws.push_toast(toast::ToastSpec::new(kind, title).ttl(day), cx);
                }
            }
        });
        view
    });
    framed(view, FRAME)
}

macro_rules! story {
    ($static:ident, $name:literal, $title:literal, $size:expr, $cell:ident, $($state:literal),+) => {
        pub static $static: Story = Story {
            name: $name,
            title: $title,
            size: $size,
            themes: Themes::T3,
            states: &[$(at_rest($state)),+],
            render: $cell,
        };
    };
}

story!(APP, "states-app", "States: the app", WINDOW, app_cell, "starting", "failed");
story!(THREAD, "states-thread", "States: a thread", WINDOW, thread_cell, "load-failed");
story!(
    SIDEBAR, "states-sidebar", "States: sidebar", WINDOW, sidebar_cell,
    "long-list", "long-names", "keyboard"
);
story!(
    FILES, "states-files", "States: files", (404., 644.), files_cell,
    "loading", "read-failed", "empty-folder", "long-names", "file-loading", "file-too-large"
);
story!(
    SETTINGS_PAGES, "states-settings", "States: settings", (924., 664.), settings_cell,
    "keybindings", "data", "loading", "failed", "archived-empty", "memory-loading",
    "memory-failed", "skills-empty", "staging-loading"
);
story!(
    WELCOME, "states-welcome", "States: welcome", (924., 664.), welcome_cell,
    "loading", "failed"
);
story!(
    COMPOSER, "states-composer", "States: model picker", WINDOW, composer_cell,
    "models-loading", "models-failed", "no-models"
);
story!(
    PALETTE, "states-palette", "States: palette", (664., 444.), palette_cell,
    "searching", "long-titles"
);
story!(TOAST, "states-toast", "States: toasts", WINDOW, toast_cell, "long", "stacked");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{draw, headless_app, layout};
    use crate::theme::ThemeChoice;

    /// Each state shows what it is named for.
    #[core::prelude::v1::test]
    fn each_state_shows_what_it_is_named_for() {
        let expected: &[(&Story, &str, &str, &[&str])] = &[
            (&APP, "starting", "starting", &["open-failed", "no-projects"]),
            (&APP, "failed", "open-failed-folder", &[]),
            (&THREAD, "load-failed", "thread-failed", &[]),
            (&SIDEBAR, "long-list", "sidebar", &[]),
            (&SIDEBAR, "long-names", "sidebar", &[]),
            (&SIDEBAR, "keyboard", "sidebar", &[]),
            (&FILES, "loading", "files-loading", &["files-list"]),
            (&FILES, "read-failed", "files-failed", &["files-list"]),
            (&FILES, "empty-folder", "files-empty", &["files-list"]),
            (&FILES, "long-names", "files-list", &["files-empty"]),
            (&FILES, "file-loading", "file-loading", &[]),
            (&FILES, "file-too-large", "file-refused", &[]),
            (&SETTINGS_PAGES, "keybindings", "states-frame", &["load-failed"]),
            (&SETTINGS_PAGES, "data", "states-frame", &["load-failed"]),
            (&SETTINGS_PAGES, "loading", "loading", &[]),
            (&SETTINGS_PAGES, "failed", "load-failed", &[]),
            (&SETTINGS_PAGES, "archived-empty", "empty:list", &["load-failed"]),
            (&SETTINGS_PAGES, "memory-loading", "loading", &[]),
            (&SETTINGS_PAGES, "memory-failed", "load-failed", &[]),
            (&SETTINGS_PAGES, "skills-empty", "states-frame", &["load-failed"]),
            (&SETTINGS_PAGES, "staging-loading", "loading", &[]),
            (&WELCOME, "loading", "states-frame", &["load-failed"]),
            (&WELCOME, "failed", "states-frame", &[]),
            (&COMPOSER, "models-loading", "model-status", &[]),
            (&COMPOSER, "models-failed", "model-status", &[]),
            (&COMPOSER, "no-models", "model-status", &[]),
            (&PALETTE, "searching", "none", &[]),
            (&PALETTE, "long-titles", "results", &["none"]),
            (&TOAST, "long", "toasts", &[]),
            (&TOAST, "stacked", "toasts", &[]),
        ];
        let stories = [
            &APP, &THREAD, &SIDEBAR, &FILES, &SETTINGS_PAGES, &WELCOME, &COMPOSER, &PALETTE,
            &TOAST,
        ];
        let states: usize = stories.iter().map(|s| s.states.len()).sum();
        assert_eq!(expected.len(), states, "a state without a check");
        let mut wrong = Vec::new();
        for (story, state, there, not_there) in expected {
            let mut cx = headless_app();
            let ix = story.states.iter().position(|s| s.name == *state).expect("the state");
            let window = super::super::open_story(&mut cx, story, ix, ThemeChoice::T3Dark);
            cx.run_until_parked();
            draw(&mut cx, window);
            let found = layout(&mut cx, window);
            if found.get(there).is_err() {
                wrong.push(format!("{}/{state}: no `{there}`", story.name));
            }
            for name in *not_there {
                if found.get(name).is_ok() {
                    wrong.push(format!("{}/{state}: `{name}` is there", story.name));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
