//! The first run: over a real `hermes_core::Core` on an **empty** temporary data folder
//! (`hermes_testdir`; the user's own folder is never touched), and over the fixture for the layout
//! at three window sizes.
//!
//! The endpoints' ids come from their names and the core asks Windows Credential Manager for a
//! key by id, so a test endpoint has a name no real one would have, and no test types a key (that
//! would store it in the user's credential store).

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, MouseButton, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};
use hermes_core::Core;
use hermes_runtime::RuntimeConfig;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::model::{AppModel, CoreBackend, FixtureBackend, fixture};
use crate::settings::{SettingsView, spec::Press};
use crate::testing::{Layout, draw, headless_app, layout, open_window};
use crate::theme::ThemeChoice;
use crate::ui_state::UiState;
use crate::workspace::Workspace;

struct Rig {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
}

impl Rig {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            draw(&mut self.cx, self.window);
        }
    }

    /// Settles until `done` (the core's events come from its own threads).
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Rig) -> bool) {
        let start = Instant::now();
        loop {
            self.settle();
            if done(self) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "timed out waiting for {what}:\n{}",
                self.layout().dump().to_text()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn layout(&mut self) -> Layout {
        layout(&mut self.cx, self.window)
    }

    fn has(&mut self, name: &str) -> bool {
        !self.layout().dump().named(name).is_empty()
    }

    fn view(&mut self) -> Option<Entity<SettingsView>> {
        let workspace = self.workspace.clone();
        self.cx.update(|cx| workspace.read(cx).settings().cloned())
    }

    fn welcome(&mut self) -> bool {
        match self.view() {
            Some(view) => self.cx.update(|cx| view.read(cx).is_welcome()),
            None => false,
        }
    }

    fn click(&mut self, name: &str) {
        let at = self.layout().bounds(name).center();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .unwrap();
        self.settle();
    }

    fn type_field(&mut self, id: &str, text: &str) {
        let view = self.view().expect("the welcome page");
        self.cx
            .update_window(self.window, |_, window, cx| {
                view.update(cx, |v, cx| v.type_into(id, text, window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn press(&mut self, row: &str, button: &str) {
        let view = self.view().expect("the welcome page");
        let (row, button) = (row.to_string(), button.to_string());
        self.cx
            .update_window(self.window, |_, window, cx| {
                view.update(cx, |v, cx| v.press(&row, Press::Button(button), window, cx))
            })
            .unwrap();
        self.settle();
    }
}

fn bind(cx: &mut HeadlessAppContext) {
    cx.update(|cx| {
        crate::theme::apply_theme(ThemeChoice::T3Dark, cx);
        crate::keymap::bind(cx);
        crate::settings::bind(cx);
    });
}

fn open(
    window: (f32, f32),
    state: UiState,
    data_dir: Option<std::path::PathBuf>,
    model: impl FnOnce(&mut HeadlessAppContext) -> Entity<AppModel>,
) -> Rig {
    let mut cx = headless_app();
    bind(&mut cx);
    let model = model(&mut cx);
    let handle = open_window(
        &mut cx,
        size(px(window.0), px(window.1)),
        move |window, cx| cx.new(|cx| Workspace::with_model(state, data_dir, model, window, cx)),
    );
    let workspace = cx
        .update_window(handle.into(), |root, _, _| {
            root.downcast::<Workspace>().expect("the workspace")
        })
        .unwrap();
    let mut rig = Rig {
        cx,
        window: handle.into(),
        workspace,
    };
    rig.settle();
    rig
}

/// A real core on a data folder, and what keeps it alive.
struct World {
    core: Arc<Core>,
    // Drop order: the core, the runtime that ran it, then the folder (last in the struct).
    _runtime: tokio::runtime::Runtime,
    _data: hermes_testdir::TestDir,
}

fn world(config: Option<serde_json::Value>) -> World {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = hermes_testdir::tempdir().unwrap();
    if let Some(config) = config {
        std::fs::write(data.path().join("config.json"), config.to_string()).unwrap();
    }
    let runtime_config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = runtime
        .block_on(async { Core::new(runtime_config, tokio::runtime::Handle::current()) })
        .unwrap();
    core.start(false);
    World {
        core,
        _runtime: runtime,
        _data: data,
    }
}

fn open_real(window: (f32, f32), world: &World, state: UiState) -> Rig {
    let core = world.core.clone();
    let dir = core.data_dir().to_path_buf();
    open(window, state, Some(dir), move |cx| {
        cx.update(|cx| cx.new(|cx| AppModel::with_backend(Arc::new(CoreBackend::new(core)), cx)))
    })
}

#[test]
fn an_empty_data_folder_asks_for_an_endpoint_then_a_folder() {
    let world = world(None);
    let server_runtime = tokio::runtime::Runtime::new().unwrap();
    let server = server_runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [{"id": "welcome-model"}]
            })))
            .mount(&server)
            .await;
        server
    });
    let mut rig = open_real((1100., 1700.), &world, UiState::default());
    rig.until("the welcome page with its form", |r| {
        r.welcome() && r.has("row:form.url")
    });
    // Nothing to start yet; the page can be skipped.
    assert!(rig.has("welcome-skip") && rig.has("welcome-hint"));
    assert!(rig.layout().get("welcome-start").unwrap().disabled);
    // Escape does not skip it.
    rig.cx
        .update_window(rig.window, |_, window, cx| window.press("escape", cx))
        .unwrap();
    rig.settle();
    assert!(rig.welcome());

    // A refused form says why and stays.
    rig.type_field("form.name", "welcome-test-endpoint-cp81");
    rig.type_field("form.url", "not a url");
    rig.press("form.actions", "save");
    let view = rig.view().unwrap();
    rig.until("the refusal", |r| {
        r.cx.update(|cx| {
            matches!(
                view.read(cx).state_of("form.actions"),
                Some(crate::settings::spec::RowState::Failed(_))
            )
        })
    });

    // A real one, with no model named: the server's is taken and it becomes the default.
    rig.type_field("form.url", &format!("{}/v1", server.uri()));
    rig.press("form.actions", "save");
    rig.until("the saved endpoint", |r| {
        r.has("row:ep:welcome-test-endpoint-cp81") && !r.has("row:form.url")
    });
    rig.until("an enabled Start", |r| {
        !r.layout().get("welcome-start").unwrap().disabled
    });
    let settings = hermes_core::providers::Settings::load(world.core.data_dir());
    assert_eq!(
        settings.provider.as_deref(),
        Some("welcome-test-endpoint-cp81")
    );
    assert_eq!(settings.model.as_deref(), Some("welcome-model"));
    assert!(!rig.has("welcome-skip"));

    // Add a folder from the sidebar's own operation (the button opens the system's dialog).
    let folder = hermes_testdir::tempdir().unwrap();
    let path = folder.path().to_path_buf();
    let workspace = rig.workspace.clone();
    rig.cx.update(|cx| {
        let sidebar = workspace.read(cx).sidebar_view().clone();
        sidebar.update(cx, |s, cx| s.add_project(path, cx));
    });
    rig.until("the folder in the welcome page", |r| {
        r.has("welcome-project:0")
    });

    // Start: the page goes, and is remembered as passed.
    rig.click("welcome-start");
    assert!(rig.view().is_none());
    assert!(rig.cx.update(|cx| workspace.read(cx).state().welcome_done));
    rig.cx.update(|cx| workspace.read(cx).save_now());
    assert!(UiState::load(world.core.data_dir()).welcome_done);

    // The next start shows no welcome page.
    let mut again = open_real((1100., 800.), &world, UiState::load(world.core.data_dir()));
    again.until("the threads read", |r| r.has("sidebar"));
    assert!(again.view().is_none());
}

#[test]
fn skipping_leaves_the_add_a_folder_hero() {
    let world = world(None);
    let mut rig = open_real((1100., 1700.), &world, UiState::default());
    rig.until("the welcome page", |r| r.welcome() && r.has("welcome-skip"));
    rig.click("welcome-skip");
    assert!(rig.view().is_none());
    // No project and no thread: the main area asks for a folder.
    rig.until("the add-a-folder hero", |r| r.has("add-project-hero"));
}

#[test]
fn a_configured_data_folder_never_sees_the_page() {
    let world = world(Some(json!({
        "providers": [{"id": "welcome-test-mock", "name": "Mock", "base_url": "http://127.0.0.1:9/v1",
                       "models": ["m"], "discover_models": false}],
        "provider": "welcome-test-mock", "model": "m"
    })));
    let mut rig = open_real((1100., 1700.), &world, UiState::default());
    rig.until("the hero", |r| r.has("add-project-hero"));
    // Time for the background read to have answered.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        rig.settle();
    }
    assert!(rig.view().is_none());
}

#[test]
fn a_config_that_does_not_parse_is_never_written_over_by_the_page() {
    let world = world(None);
    let broken = "{ \"providers\": [ { \"id\": \"mine\", } ], \"theme\": \"One Dark\"";
    let config = world.core.data_dir().join("config.json");
    std::fs::write(&config, broken).unwrap();
    assert!(crate::onboarding::config_unreadable(world.core.data_dir()));
    let mut rig = open_real((1100., 1700.), &world, UiState::default());
    rig.until("the hero", |r| r.has("add-project-hero"));
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        rig.settle();
    }
    assert!(rig.view().is_none());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), broken);

    let empty = hermes_testdir::tempdir().unwrap();
    assert!(!crate::onboarding::config_unreadable(empty.path()));
    std::fs::write(empty.path().join("config.json"), "{}").unwrap();
    assert!(!crate::onboarding::config_unreadable(empty.path()));
}

#[test]
fn opening_the_settings_replaces_the_welcome_page() {
    let world = world(None);
    let mut rig = open_real((1100., 1700.), &world, UiState::default());
    rig.until("the welcome page", |r| r.welcome());
    let workspace = rig.workspace.clone();
    // The title bar names the page, not "Settings".
    assert_eq!(
        rig.cx.update(|cx| workspace.read(cx).topbar_title(cx)),
        "Welcome"
    );
    rig.cx
        .update_window(rig.window, |_, window, cx| {
            workspace.update(cx, |w, cx| w.run_command("settings.open", window, cx))
        })
        .unwrap();
    rig.settle();
    assert!(rig.view().is_some() && !rig.welcome());
    // The settings are a modal: the title bar keeps the thread's (or "No active thread").
    assert_ne!(
        rig.cx.update(|cx| workspace.read(cx).topbar_title(cx)),
        "Welcome"
    );
}

/// The fixture with no endpoint: the first run without a core.
fn fixture_rig(window: (f32, f32)) -> Rig {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    backend.settings_fixture().without_endpoints();
    open(window, UiState::default(), None, move |cx| {
        cx.update(|cx| {
            cx.new(|cx| {
                AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| fixture::NOW_MS)
            })
        })
    })
}

#[test]
fn the_page_fits_every_window_size_and_every_control_has_a_name() {
    for window in [(640., 480.), (1100., 700.), (1920., 1080.)] {
        let mut rig = fixture_rig(window);
        assert!(rig.welcome(), "{window:?}");
        let frame = rig.layout();
        let mut check = frame.check();
        check.no_overflow("settings-slot/settings");
        check.inside("welcome-title", "welcome");
        for row in ["row:form.name", "row:form.url", "row:form.key"] {
            check.inside(row, "welcome-column");
        }
        // The form is taller than a small window: the actions stay in view below it.
        for button in ["welcome-skip", "welcome-start"] {
            check.inside(button, "welcome-foot");
            check.inside(button, "welcome");
        }
        check.assert();
        let unnamed: Vec<String> = frame
            .dump()
            .entries
            .iter()
            .filter_map(crate::a11y_tests::problem)
            .collect();
        assert!(unnamed.is_empty(), "{unnamed:?}");
    }
}

#[test]
fn a_skipped_page_stays_skipped_and_developer_runs_never_show_it() {
    let snapshot = fixture::snapshot();
    let backend = FixtureBackend::new(snapshot.clone());
    backend.settings_fixture().without_endpoints();
    let state = UiState {
        welcome_done: true,
        ..UiState::default()
    };
    let mut rig = open((1100., 700.), state, None, move |cx| {
        cx.update(|cx| {
            cx.new(|cx| {
                AppModel::with_snapshot(backend, snapshot, cx).with_clock(|| fixture::NOW_MS)
            })
        })
    });
    assert!(rig.view().is_none());
}
