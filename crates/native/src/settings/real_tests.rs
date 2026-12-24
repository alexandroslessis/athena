//! The settings operations over a real `athena_core::Core` on a temporary data folder
//! (`athena_testdir`; `ATHENA_HOME` and the user's own folder are never touched): each setting
//! round-trips through the core and is there after a restart, a refused value says why and changes
//! nothing, secrets are masked, archived threads come back or go, the curator runs and reports.
//!
//! Not exercised here, on purpose: storing an API key (Windows Credential Manager is the
//! user's, whatever the provider id). It is the core's own tested code; the fixture tests cover the screen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use athena_core::{Core, CoreEvent};
use athena_runtime::RuntimeConfig;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::api::{EndpointForm, Op, SettingsApi};
use super::backend::CoreSettings;

struct World {
    core: Arc<Core>,
    api: CoreSettings,
    dir: std::path::PathBuf,
    // Drop order: the core, then the runtime that ran it, then the folder.
    _runtime: tokio::runtime::Runtime,
    _data: athena_testdir::TestDir,
}

fn start(runtime: &tokio::runtime::Runtime, dir: &std::path::Path) -> Arc<Core> {
    let config = RuntimeConfig {
        data_dir: dir.to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = runtime
        .block_on(async { Core::new(config, tokio::runtime::Handle::current()) })
        .unwrap();
    core.start(false);
    core
}

fn world() -> World {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = athena_testdir::tempdir().unwrap();
    std::fs::write(
        data.path().join("config.json"),
        json!({
            "providers": [{"id": "mock", "name": "Mock", "base_url": "http://127.0.0.1:9/v1",
                           "models": ["m1", "m2"], "discover_models": false}],
            "provider": "mock", "model": "m1"
        })
        .to_string(),
    )
    .unwrap();
    let dir = data.path().to_path_buf();
    let core = start(&runtime, &dir);
    World {
        api: CoreSettings::new(core.clone()),
        core,
        dir,
        _runtime: runtime,
        _data: data,
    }
}

fn config(key: &str, value: serde_json::Value) -> Op {
    Op::Config { key: key.into(), value }
}

#[test]
fn a_setting_reaches_the_runtime_and_is_there_after_a_restart() {
    let w = world();
    assert!(w.core.runtime().approvals().asks());
    w.api.apply(&config("approvals.mode", json!("yolo"))).unwrap();
    w.api.apply(&config("budget.profile", json!("tokens"))).unwrap();
    w.api.apply(&config("budget.max_iterations", json!(42))).unwrap();
    w.api.apply(&config("checkpoints.enabled", json!(false))).unwrap();
    w.api.apply(&config("sessions.auto_archive_days", json!(9))).unwrap();
    w.api.apply(&config("memory.write_approval", json!(true))).unwrap();
    w.api.apply(&config("agent.image_input_mode", json!("native"))).unwrap();
    assert!(w.api.apply(&config("agent.image_input_mode", json!("sometimes"))).is_err());
    // On the runtime at once.
    assert!(!w.core.runtime().approvals().asks());
    assert!(w.core.sends_images("mock", "m1"), "images go as images from the next turn");
    let data = w.api.read().unwrap();
    assert_eq!(data.text("approvals.mode"), "yolo");
    assert_eq!(data.text("budget.profile"), "tokens");
    assert_eq!(data.number("budget.max_iterations"), "42");
    assert!(!data.flag("checkpoints.enabled") && data.flag("memory.write_approval"));
    // After a restart: a new core on the same folder reads it and applies it.
    let again = start(&w._runtime, &w.dir);
    assert!(!again.runtime().approvals().asks());
    let reread = CoreSettings::new(again).read().unwrap();
    assert_eq!(reread.text("budget.profile"), "tokens");
    assert_eq!(reread.number("sessions.auto_archive_days"), "9");
    // Clearing an override puts the profile's own back.
    w.api.apply(&config("budget.max_iterations", json!(""))).unwrap();
    assert!(w.api.read().unwrap().get("budget.max_iterations").is_null());
}

#[test]
fn the_default_mode_picked_in_general_is_what_a_new_thread_starts_in() {
    use athena_tools::ApprovalMode as A;
    let w = world();
    for (value, mode) in [("plan", A::Plan), ("manual", A::Manual), ("accept_edits", A::AcceptEdits)] {
        w.api.apply(&config("approvals.mode", json!(value))).unwrap();
        assert_eq!(w.core.runtime().approvals().settings_mode(), mode, "{value}");
    }
}

#[test]
fn a_write_that_fails_is_an_error_not_saved_and_changes_nothing() {
    let w = world();
    w.api.apply(&config("checkpoints.enabled", json!(true))).unwrap();
    // The record's file is replaced by a folder: every write fails.
    let file = w.dir.join("desktop-config.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let error = w.api.apply(&config("checkpoints.enabled", json!(false))).unwrap_err();
    assert!(error.contains("desktop-config.json"), "{error}");
    assert!(w.api.read().unwrap().flag("checkpoints.enabled"), "the old value stays");
    assert!(w.api.apply(&Op::Toolset { name: "terminal".into(), enabled: false }).is_err());
    std::fs::remove_dir(&file).unwrap();
}

#[test]
fn a_value_the_core_refuses_is_refused_with_its_text_and_nothing_changes() {
    let w = world();
    let before = w.api.read().unwrap().config;
    for (key, value, needle) in [
        ("budget.max_iterations", json!(0), "1 to 10000"),
        ("budget.profile", json!("fast"), "requests, balanced or tokens"),
        ("approvals.mode", json!("never"), "manual, accept_edits, plan, auto, yolo"),
        ("terminal.sandbox", json!("high"), "off, low"),
        ("sessions.auto_archive_days", json!(0), "1 to 3650"),
        ("terminal.sandbox_grants", json!(["relative\\path"]), "absolute"),
        ("display.timestamps", json!(true), "not a setting"),
    ] {
        let why = w.api.apply(&config(key, value)).unwrap_err();
        assert!(why.contains(needle), "{key}: {why}");
    }
    assert_eq!(w.api.read().unwrap().config, before);
    assert!(w.core.runtime().approvals().asks());
}

#[test]
fn toolsets_the_allowlist_and_the_side_jobs_round_trip() {
    let w = world();
    w.api.apply(&Op::Toolset { name: "terminal".into(), enabled: false }).unwrap();
    assert!(w.api.read().unwrap().toolsets.iter().any(|t| t.name == "terminal" && !t.enabled));
    assert!(w.api.apply(&Op::Toolset { name: "nope".into(), enabled: false }).is_err());
    w.api.apply(&Op::Toolset { name: "terminal".into(), enabled: true }).unwrap();
    assert!(w.api.read().unwrap().toolsets.iter().all(|t| t.enabled));

    w.core.runtime().approvals().allow_always("git status");
    assert_eq!(w.api.read().unwrap().allowlist, vec!["git status".to_string()]);
    w.api.apply(&Op::ForgetAllowed("git status".into())).unwrap();
    assert!(w.api.read().unwrap().allowlist.is_empty());

    w.api
        .apply(&Op::AssignAux { task: "compression".into(), provider: "mock".into(), model: "m2".into(), effort: Some("high".into()) })
        .unwrap();
    let row = w.api.read().unwrap().aux.tasks.into_iter().find(|t| t.slot == "compression").unwrap();
    assert_eq!((row.provider.as_str(), row.model.as_str(), row.effort.as_deref()), ("mock", "m2", Some("high")));
    let why = w
        .api
        .apply(&Op::AssignAux { task: "compression".into(), provider: "ghost".into(), model: "x".into(), effort: None })
        .unwrap_err();
    assert!(why.contains("Unknown provider"), "{why}");
    w.api.apply(&Op::ResetAux).unwrap();
    assert!(w.api.read().unwrap().aux.tasks.iter().all(|t| t.provider == "auto"));
}

#[test]
fn a_model_s_context_window_is_written_to_config_json_read_back_and_reaches_the_turns() {
    let w = world();
    let row = |w: &World, model: &str| {
        w.api
            .read()
            .unwrap()
            .context
            .into_iter()
            .find(|c| c.provider == "mock" && c.model == model)
    };
    // The default model has its row on Auto (the endpoint lists nothing: not known).
    let first = row(&w, "m1").expect("the default model's row");
    assert_eq!((first.set, first.auto), (None, None));
    assert!(row(&w, "m2").is_none());
    let set = |tokens| Op::ModelContext {
        provider: "mock".into(),
        model: "m2".into(),
        tokens,
    };
    w.api.apply(&set(Some(40_960))).unwrap();
    assert_eq!(row(&w, "m2").unwrap().set, Some(40_960));
    assert_eq!(w.core.known_context("mock", "m2"), Some(40_960));
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(w.dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(
        file["providers"][0]["model_settings"],
        json!({"m2": {"context_length": 40960}})
    );
    // Refused with the core's text; nothing changes.
    let why = w.api.apply(&set(Some(100))).unwrap_err();
    assert!(why.contains("1,024"), "{why}");
    assert_eq!(row(&w, "m2").unwrap().set, Some(40_960));
    // It is the file that holds it: a fresh reader sees it.
    let again = CoreSettings::new(w.core.clone());
    assert_eq!(
        again
            .read()
            .unwrap()
            .context
            .iter()
            .find(|c| c.model == "m2")
            .unwrap()
            .set,
        Some(40_960)
    );
    // Taken back: the row goes, the turns are on Auto again.
    w.api.apply(&set(None)).unwrap();
    assert!(row(&w, "m2").is_none());
    assert_eq!(w.core.known_context("mock", "m2"), None);
}

#[test]
fn endpoints_are_added_edited_limited_defaulted_and_removed_with_the_cores_rules() {
    let w = world();
    let form = |name: &str, url: &str| EndpointForm {
        name: name.into(),
        base_url: url.into(),
        model: "qwen".into(),
        discover_models: false,
        ..EndpointForm::default()
    };
    let why = w.api.apply(&Op::SaveEndpoint(form("", "http://x"))).unwrap_err();
    assert!(why.contains("name and a base URL"), "{why}");
    let why = w.api.apply(&Op::SaveEndpoint(form("A", "ftp://x"))).unwrap_err();
    assert!(why.contains("http://"), "{why}");
    w.api.apply(&Op::SaveEndpoint(form("Local box", "http://127.0.0.1:1234/v1/"))).unwrap();
    let data = w.api.read().unwrap();
    let added = data.endpoints.iter().find(|e| e.id == "local-box").expect("a new endpoint");
    assert_eq!(added.base_url, "http://127.0.0.1:1234/v1");
    // No key was given: nothing is stored, nothing is masked.
    assert!(!added.has_api_key && added.api_key_preview.is_none());
    assert_eq!(data.current.provider, "mock");
    w.api.apply(&Op::EndpointLimit { id: "local-box".into(), limit: Some(800) }).unwrap();
    assert_eq!(w.api.read().unwrap().endpoints.iter().find(|e| e.id == "local-box").unwrap().daily_request_limit, Some(800));
    w.api.apply(&Op::ActivateEndpoint("local-box".into())).unwrap();
    assert_eq!(w.api.read().unwrap().current.provider, "local-box");
    w.api.apply(&Op::DefaultModel { provider: "mock".into(), model: "m2".into() }).unwrap();
    assert_eq!((w.api.read().unwrap().current.provider, w.api.read().unwrap().current.model), ("mock".to_string(), "m2".to_string()));
    assert!(w.api.apply(&Op::DefaultModel { provider: "ghost".into(), model: "m".into() }).is_err());
    w.api.apply(&Op::DeleteEndpoint("local-box".into())).unwrap();
    assert!(w.api.read().unwrap().endpoints.iter().all(|e| e.id != "local-box"));
    assert!(w.api.apply(&Op::DeleteEndpoint("local-box".into())).is_err());
}

#[test]
fn fallbacks_are_checked_against_the_configured_endpoints() {
    let w = world();
    w.api
        .apply(&Op::SaveEndpoint(EndpointForm {
            name: "Backup".into(),
            base_url: "http://127.0.0.1:2/v1".into(),
            model: "b1".into(),
            discover_models: false,
            ..EndpointForm::default()
        }))
        .unwrap();
    let why = w.api.apply(&Op::Fallbacks(vec![("ghost".into(), "x".into())])).unwrap_err();
    assert!(why.contains("not configured"), "{why}");
    // Two endpoints that swapped names, and a model called as an endpoint: the refusal is about
    // the second entry, by the name it has now, and the model's id is left as it is (CP11.7).
    let config = w.dir.join("config.json");
    let stored = std::fs::read(&config).unwrap();
    let endpoint = |id: &str, name: &str| {
        json!({"id": id, "name": name, "base_url": "http://127.0.0.1:2/v1",
               "discover_models": false, "models": ["m"]})
    };
    std::fs::write(
        &config,
        json!({"providers": [endpoint("one", "two"), endpoint("two", "one")]}).to_string(),
    )
    .unwrap();
    let chain = vec![("one".into(), "m".into()), ("two".into(), "two".into())];
    let why = w.api.apply(&Op::Fallbacks(chain)).unwrap_err();
    assert_eq!(
        why,
        "fallback entry 2: provider \"one\" does not list the model \"two\"; dropped"
    );
    std::fs::write(&config, stored).unwrap();
    w.api.apply(&Op::Fallbacks(vec![("backup".into(), "b1".into())])).unwrap();
    let rows = w.api.read().unwrap().fallbacks;
    assert_eq!((rows[0].provider.as_str(), rows[0].model.as_str()), ("backup", "b1"));
    assert!(rows[0].warning.is_none());
    w.api.apply(&Op::Fallbacks(vec![])).unwrap();
    assert!(w.api.read().unwrap().fallbacks.is_empty());
}

#[test]
fn archived_threads_are_listed_restored_and_deleted() {
    let w = world();
    let make = |title: &str| {
        let (record, _) = w
            .core
            .create_session(athena_core::NewSession {
                provider: athena_runtime::ProviderConfig { id: "mock".into(), base_url: "http://127.0.0.1:9/v1".into(), api_key: None },
                model: "m1".into(),
                cwd: w.dir.clone(),
                title: Some(title.into()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    };
    let (keep, gone) = (make("Keep me"), make("Drop me"));
    w.core.set_archived(&keep, true).unwrap();
    w.core.set_archived(&gone, true).unwrap();
    let titles: Vec<String> = w.api.read().unwrap().archived.iter().map(|a| a.title.clone()).collect();
    assert!(titles.contains(&"Keep me".to_string()) && titles.contains(&"Drop me".to_string()), "{titles:?}");
    w.api.apply(&Op::Unarchive(keep.clone())).unwrap();
    assert!(!w.core.archive().is_archived(&keep));
    w.api.apply(&Op::DeleteArchived(gone.clone())).unwrap();
    assert!(w.core.runtime().store().session(&gone).unwrap().is_none());
    assert!(w.api.read().unwrap().archived.is_empty());
    assert!(w.api.apply(&Op::Unarchive("nope".into())).is_err());
}

#[test]
fn the_curator_runs_on_request_and_the_core_reports_it() {
    let w = world();
    let mut events = w.core.subscribe();
    w.api.apply(&Op::CuratorPaused(true)).unwrap();
    assert!(w.api.read().unwrap().curator.paused);
    w.api.apply(&Op::RunCurator).unwrap();
    let (mut started, mut finished) = (false, false);
    let until = Instant::now() + Duration::from_secs(60);
    while !finished && Instant::now() < until {
        match events.try_recv() {
            Ok(CoreEvent::CuratorStarted) => started = true,
            Ok(CoreEvent::CuratorFinished { .. }) => finished = true,
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    assert!(started && finished, "started {started}, finished {finished}");
}

#[test]
fn export_writes_markdown_and_the_data_folder_is_the_cores() {
    let w = world();
    let out = athena_testdir::tempdir().unwrap();
    let done = w.api.apply(&Op::ExportAll(out.path().join("exports"))).unwrap();
    assert!(done.message.contains("Saved 0 thread(s)"), "{}", done.message);
    assert!(out.path().join("exports").is_dir());
    assert_eq!(w.api.read().unwrap().data_dir, w.dir.display().to_string());
}

#[test]
fn testing_an_endpoint_asks_its_models_and_says_when_it_cannot_be_reached() {
    let w = world();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let server = runtime.block_on(MockServer::start());
    runtime.block_on(
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m1"}, {"id": "m2"}]})))
            .mount(&server),
    );
    // The URL without /v1: the core finds it.
    let tested = w.api.test_endpoint("", &server.uri(), None).unwrap();
    assert!(tested.ok && tested.models == 2 && tested.url.ends_with("/v1"), "{tested:?}");
    let down = w.api.test_endpoint("", "http://127.0.0.1:9", None).unwrap();
    assert!(!down.ok && down.message.starts_with("Could not reach it"), "{down:?}");
    assert!(w.api.test_endpoint("", " ", None).is_err());
}

#[test]
fn the_subagents_model_round_trips_and_a_removed_endpoint_is_refused() {
    let w = world();
    assert!(
        w.api.read().unwrap().flag("subagents.choose_models"),
        "on by default"
    );
    let pick = athena_core::ModelPick {
        provider: "mock".into(),
        model: "m2".into(),
        effort: Some("high".into()),
    };
    w.api.apply(&Op::SubagentModel(Some(pick.clone()))).unwrap();
    assert_eq!(w.core.subagent_model(), Some(pick.clone()));
    assert_eq!(w.api.read().unwrap().text("subagents.model"), "m2");
    let ghost = athena_core::ModelPick {
        provider: "ghost".into(),
        ..pick
    };
    assert!(w.api.apply(&Op::SubagentModel(Some(ghost))).is_err());
    w.api.apply(&Op::SubagentModel(None)).unwrap();
    assert_eq!(w.core.subagent_model(), None);
}
