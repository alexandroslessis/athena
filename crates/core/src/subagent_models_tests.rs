//! Subagents' models against real settings files and a local endpoint: which provider and key a
//! name gets, what is refused, and the panel's question through the core.

use std::path::Path;
use std::sync::Arc;

use athena_runtime::child_models::ModelHost;
use athena_tools::UserBridge;
use athena_tools::model_choice::{ModelPick, ModelTask, ModelsOutcome, ModelsRequest};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::subagent_models::{CHOOSE_KEY, SubagentModels};
use crate::{Ask, Core, CoreEvent, QuestionKind};

struct Fixture {
    core: Arc<Core>,
    dir: athena_testdir::TestDir,
}

fn fixture(config: Value) -> Fixture {
    let dir = athena_testdir::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("config.json"), config.to_string()).unwrap();
    let config = athena_runtime::RuntimeConfig {
        data_dir: data,
        shell: athena_tools::detect_shell(),
        budget: Default::default(),
        memory: Default::default(),
        skills: Default::default(),
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    Fixture { core, dir }
}

impl Fixture {
    fn host(&self) -> SubagentModels {
        SubagentModels(Arc::downgrade(&self.core))
    }

    fn write(&self, config: Value) {
        std::fs::write(self.core.data_dir().join("config.json"), config.to_string()).unwrap();
    }
}

/// `find` as the runtime calls it: off the async workers.
async fn find(
    f: &Fixture,
    provider: &str,
    model: &str,
) -> Result<athena_runtime::child_models::FoundModel, String> {
    let (host, provider, model) = (f.host(), provider.to_string(), model.to_string());
    tokio::task::spawn_blocking(move || host.find(&provider, &model))
        .await
        .unwrap()
}

async fn listing(models: &[&str]) -> MockServer {
    let server = MockServer::start().await;
    let data: Vec<Value> = models
        .iter()
        .map(|id| json!({"id": id, "context_length": 64_000}))
        .collect();
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": data})))
        .mount(&server)
        .await;
    server
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_comes_with_its_own_providers_address_key_and_window() {
    // SAFETY: names of this test's own; nothing else reads them.
    unsafe {
        std::env::set_var("ATHENA_TEST_KEY_ONE_1123", "one's key");
        std::env::set_var("ATHENA_TEST_KEY_TWO_1123", "two's key");
    }
    let config = json!({"providers": [
        {"id": "t1123-one", "name": "One", "base_url": "http://127.0.0.1:1/v1", "discover_models": false,
         "models": ["a"], "api_key_env": "ATHENA_TEST_KEY_ONE_1123", "context_length": 16_000},
        {"id": "t1123-two", "name": "Two", "base_url": "http://127.0.0.1:2/v1", "discover_models": false,
         "models": ["a", "b"], "api_key_env": "ATHENA_TEST_KEY_TWO_1123", "context_length": 32_000},
    ], "provider": "t1123-one", "model": "a"});
    let f = fixture(config);
    let two = find(&f, "t1123-two", "a").await.unwrap();
    assert_eq!(two.provider.id, "t1123-two");
    assert_eq!(two.provider.base_url, "http://127.0.0.1:2/v1");
    assert_eq!(two.provider.api_key.as_deref(), Some("two's key"));
    assert_eq!(two.context_length, Some(32_000));
    let one = find(&f, "t1123-one", "a").await.unwrap();
    assert_eq!(one.provider.api_key.as_deref(), Some("one's key"));
    // A model its fixed list does not have.
    assert!(
        find(&f, "t1123-one", "b")
            .await
            .unwrap_err()
            .contains("no model \"b\"")
    );
    // Deleted: refused, not moved to the default provider (whose key is not two's).
    f.write(json!({"providers": [
        {"id": "t1123-one", "name": "One", "base_url": "http://127.0.0.1:1/v1", "models": ["a"]},
    ], "provider": "t1123-one", "model": "a"}));
    let gone = find(&f, "t1123-two", "a").await.unwrap_err();
    assert_eq!(gone, "There is no provider \"t1123-two\" in Settings.");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_the_endpoint_does_not_list_is_refused_and_a_silent_endpoint_is_trusted() {
    let server = listing(&["small", "big"]).await;
    let f = fixture(json!({"providers": [
        {"id": "live", "name": "Live", "base_url": format!("{}/v1", server.uri()), "models": ["mine"]},
        {"id": "down", "name": "Down", "base_url": "http://127.0.0.1:9/v1"},
        {"id": "keyless", "name": "K", "base_url": "https://api.example.com/v1",
         "api_key_env": "ATHENA_TEST_NO_SUCH_KEY", "models": ["k"]},
        {"id": "shelf", "name": "Shelf", "base_url": "http://192.168.7.9:11434/v1",
         "discover_models": false, "models": ["s"]},
    ], "provider": "live", "model": "mine"}));
    // Before anything was asked only what is written down is named; no key, no name, but for a
    // server on the user's own network, which needs none.
    assert_eq!(f.core.subagent_model_names(), ["live/mine", "shelf/s"]);
    assert_eq!(
        find(&f, "live", "big").await.unwrap().context_length,
        Some(64_000)
    );
    assert!(
        find(&f, "live", "huge")
            .await
            .unwrap_err()
            .contains("live has no model \"huge\"")
    );
    // Still refused the second time (the cache must not take what it was asked for as listed).
    assert!(find(&f, "live", "huge").await.is_err());
    // Written down by the user, whatever the endpoint lists.
    assert!(find(&f, "live", "mine").await.is_ok());
    assert!(find(&f, "down", "anything").await.is_ok());
    assert!(
        find(&f, "keyless", "k")
            .await
            .unwrap_err()
            .contains("no API key")
    );
    let mut names = f.core.subagent_model_names();
    names.sort();
    assert_eq!(names, ["live/big", "live/mine", "live/small", "shelf/s"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_settings_ask_first_and_follow_the_thread_until_changed() {
    let f = fixture(json!({"providers": []}));
    assert!(f.host().choose_first());
    assert_eq!(f.host().default_pick(), None);
    f.core.config().set_value(CHOOSE_KEY, json!(false));
    assert!(!f.host().choose_first());
    let pick = ModelPick {
        provider: "p".into(),
        model: "org/m".into(),
        effort: Some("low".into()),
    };
    assert!(f.core.set_subagent_model(Some(&pick)));
    assert_eq!(f.host().default_pick(), Some(pick));
    assert!(!f.host().choose_first(), "the other key is left alone");
    assert!(f.core.set_subagent_model(None));
    assert_eq!(f.host().default_pick(), None);
}

fn request() -> ModelsRequest {
    ModelsRequest {
        tasks: vec![ModelTask {
            title: String::new(),
            goal: "look".into(),
            agent: None,
            pick: ModelPick {
                provider: "p".into(),
                model: "m".into(),
                effort: None,
            },
        }],
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_panel_is_a_question_of_the_thread() {
    let f = fixture(json!({"providers": []}));
    let mut events = f.core.subscribe();
    let bridge = f.core.bridge_for_tests();
    let ask = || {
        let bridge = bridge.clone();
        tokio::spawn(async move { bridge.choose_models("s", request()).await })
    };
    let chosen = vec![ModelPick {
        provider: "q".into(),
        model: "n".into(),
        effort: Some("high".into()),
    }];
    for (answer, outcome) in [
        (Some(chosen.clone()), ModelsOutcome::Start(chosen)),
        (None, ModelsOutcome::Declined),
    ] {
        let asked = ask();
        let Some(CoreEvent::ModelsRequested {
            session_id,
            prompt_id,
            tasks,
        }) = events.recv().await
        else {
            panic!("no question")
        };
        assert_eq!((session_id.as_str(), tasks), ("s", request().tasks));
        assert!(f.core.is_waiting("s"), "the thread waits for the user");
        assert!(matches!(
            f.core.open_questions("s")[0].ask,
            Ask::Models { .. }
        ));
        assert!(f.core.answer_models(&prompt_id, answer.clone()));
        assert!(!f.core.answer_models(&prompt_id, answer), "answered once");
        assert_eq!(asked.await.unwrap(), outcome);
        assert!(matches!(
            events.recv().await,
            Some(CoreEvent::Settled {
                kind: QuestionKind::Models,
                ..
            })
        ));
    }
    // Stop drops it: nothing starts, and that is not the user's "Don't start".
    let asked = ask();
    events.recv().await.unwrap();
    f.core.drop_questions("s");
    assert_eq!(asked.await.unwrap(), ModelsOutcome::Stopped);
    // No front end: they start as filled in.
    drop(events);
    assert_eq!(ask().await.unwrap(), ModelsOutcome::NotAsked);
}

/// Decided 2026-12-17: in another folder only an environment picked for that folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subagent_elsewhere_gets_only_the_python_picked_there() {
    let f = fixture(json!({"providers": []}));
    let folder = |name: &str| {
        let folder = f.dir.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (thread, other, bare) = (folder("thread"), folder("other"), folder("bare"));
    let inside = folder("thread/src");
    let package = folder("thread/pkg");
    std::fs::write(package.join("pyproject.toml"), "").unwrap();
    let provider = athena_runtime::ProviderConfig {
        id: "p".into(),
        base_url: "http://127.0.0.1:1/v1".into(),
        api_key: None,
    };
    let session = |cwd: &Path| {
        let runtime = f.core.runtime();
        runtime
            .create_session(&provider, "m", None, cwd)
            .unwrap()
            .id
    };
    let (id, there) = (session(&thread), session(&other));
    let env = |name: &str| crate::python_env::Toolchain {
        name: name.into(),
        path: format!("C:/envs/{name}/python.exe"),
        environment: Default::default(),
    };
    f.core.python_choose(&id, Some(&env("mine"))).unwrap();
    f.core.python_choose(&there, Some(&env("theirs"))).unwrap();
    let python = |folder: &Path| f.host().python(&id, folder).map(|a| a.name);
    assert_eq!(python(&thread).as_deref(), Some("mine"));
    assert_eq!(python(&inside).as_deref(), Some("mine"), "the same place");
    assert_eq!(python(&other).as_deref(), Some("theirs"));
    assert_eq!(python(&bare), None);
    assert_eq!(
        python(&package),
        None,
        "a subproject of its own, with nothing picked"
    );
}

/// CP11.26: an endpoint's long list is not named to the agent, but an agent file's model in it is
/// set up here all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agents_model_is_found_in_an_endpoints_long_list() {
    let many: Vec<String> = (0..30).map(|n| format!("maker/m{n}")).collect();
    let server = listing(&many.iter().map(String::as_str).collect::<Vec<_>>()).await;
    let f = fixture(json!({"providers": [
        {"id": "mine", "name": "Mine", "base_url": "http://127.0.0.1:9/v1",
         "discover_models": false, "models": ["own"]},
        {"id": "router", "name": "Router", "base_url": format!("{}/v1", server.uri())},
        {"id": "keyless", "name": "K", "base_url": "https://api.example.com/v1",
         "api_key_env": "ATHENA_TEST_NO_SUCH_KEY", "models": ["k"]},
    ], "provider": "mine", "model": "own"}));
    // The endpoint is asked for its list.
    assert!(find(&f, "router", "maker/m7").await.is_ok());
    assert_eq!(f.core.subagent_model_names(), ["mine/own"]);
    let named = |name: &str| f.host().named(name);
    let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(named("router/maker/m7"), pair("router", "maker/m7"));
    assert_eq!(named("maker/m7"), pair("router", "maker/m7"));
    assert_eq!(named("own"), pair("mine", "own"));
    for unknown in ["router/maker/other", "mine/other", "sonnet", "k", "keyless/k"] {
        assert_eq!(named(unknown), None, "{unknown}");
    }
}
