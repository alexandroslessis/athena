//! Whether a model takes images (CP8.7): what each kind of endpoint the app supports says, asked
//! by the turn itself whichever front end starts it, and the user's own decision over it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use hermes_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use hermes_store::SessionRecord;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::turns::{SubmitTurn, TurnHooks, TurnSettings};
use crate::{Core, CoreEvent, NewSession};

struct Fixture {
    core: Arc<Core>,
    server: MockServer,
    session: String,
    _work: hermes_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    _data: hermes_testdir::TestDir,
}

/// A core whose one endpoint is a mock server listing `models` at `/v1/models`.
async fn fixture(model: &str, models: Value) -> Fixture {
    let server = MockServer::start().await;
    get(&server, "/v1/models", json!({ "data": models })).await;
    let data = hermes_testdir::tempdir().unwrap();
    let work = hermes_testdir::tempdir().unwrap();
    let base_url = format!("{}/v1", server.uri());
    std::fs::write(
        data.path().join("config.json"),
        json!({"providers": [{"id": "mock", "name": "Mock", "base_url": base_url}],
               "provider": "mock", "model": model})
        .to_string(),
    )
    .unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let (record, _) = core
        .create_session(NewSession {
            provider: ProviderConfig {
                id: "mock".into(),
                base_url,
                api_key: None,
            },
            model: model.into(),
            cwd: work.path().to_path_buf(),
            title: Some("Vision".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    Fixture {
        core,
        server,
        session: record.id,
        _work: work,
        _data: data,
    }
}

async fn get(server: &MockServer, at: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

impl Fixture {
    /// What a turn does before it reads its options.
    async fn ask(&self, model: &str) -> bool {
        let (core, model) = (self.core.clone(), model.to_string());
        tokio::task::spawn_blocking(move || {
            core.ensure_model_facts("mock", &model);
            core.sends_images("mock", &model)
        })
        .await
        .unwrap()
    }

    async fn asked(&self, at: &str) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == at)
            .count()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ollama_says_it_in_its_capabilities() {
    let f = fixture("eyes:7b", json!([{"id": "eyes:7b"}, {"id": "blind:7b"}])).await;
    get(&f.server, "/api/version", json!({"version": "0.9.0"})).await;
    get(&f.server, "/api/ps", json!({"models": []})).await;
    for (model, capabilities) in [
        ("eyes:7b", json!(["completion", "vision"])),
        ("blind:7b", json!(["completion", "tools"])),
    ] {
        Mock::given(method("POST"))
            .and(path("/api/show"))
            .and(body_partial_json(json!({ "model": model })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "capabilities": capabilities })),
            )
            .mount(&f.server)
            .await;
    }
    assert!(!f.core.sends_images("mock", "eyes:7b"), "not asked yet");
    assert!(f.ask("eyes:7b").await);
    // One listing speaks of every model.
    assert!(!f.ask("blind:7b").await);
    assert_eq!(f.asked("/v1/models").await, 1);
    assert_eq!(f.asked("/api/v0/models").await, 0, "Ollama answered");
}

#[tokio::test(flavor = "multi_thread")]
async fn lm_studio_says_it_in_the_models_type() {
    let f = fixture(
        "some/seeing-model",
        json!([{"id": "some/seeing-model"}, {"id": "some/text"}]),
    )
    .await;
    get(
        &f.server,
        "/api/v0/models",
        json!({"data": [
            {"id": "some/seeing-model", "type": "vlm", "max_context_length": 32000},
            {"id": "some/text", "type": "llm", "max_context_length": 8000},
        ]}),
    )
    .await;
    assert!(f.ask("some/seeing-model").await);
    assert!(!f.ask("some/text").await);
    assert_eq!(
        f.core.known_context("mock", "some/seeing-model"),
        Some(32000)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn llama_cpp_says_it_in_its_props() {
    let f = fixture("model.gguf", json!([{"id": "model.gguf"}])).await;
    get(
        &f.server,
        "/props",
        json!({"default_generation_settings": {"n_ctx": 16000}, "modalities": {"vision": true}}),
    )
    .await;
    assert!(f.ask("model.gguf").await);
    assert_eq!(f.core.known_context("mock", "model.gguf"), Some(16000));
}

#[tokio::test(flavor = "multi_thread")]
async fn openrouter_says_it_in_the_listing() {
    let f = fixture(
        "vendor/sees",
        json!([
            {"id": "vendor/sees", "architecture": {"input_modalities": ["text", "image"]}},
            {"id": "vendor/reads", "architecture": {"input_modalities": ["text"]}},
        ]),
    )
    .await;
    assert!(f.ask("vendor/sees").await);
    assert!(!f.ask("vendor/reads").await);
}

#[tokio::test(flavor = "multi_thread")]
async fn where_the_endpoint_says_nothing_the_user_decides() {
    let model = "my-own-finetune-xyz";
    let f = fixture(model, json!([{ "id": model }])).await;
    assert!(!f.ask(model).await);
    assert_eq!(f.core.listed_vision("mock", model), None);
    f.core
        .set_vision_override("mock", model, Some(true))
        .unwrap();
    assert!(f.core.sends_images("mock", model));
    assert!(f.core.turn_options(&f.session).supports_vision);
    // "Images: as text" in the settings still wins over everything.
    f.core
        .config()
        .set_value("agent.image_input_mode", json!("text"));
    assert!(!f.core.sends_images("mock", model));
    f.core
        .config()
        .set_value("agent.image_input_mode", json!("auto"));
    f.core.set_vision_override("mock", model, None).unwrap();
    assert!(!f.core.sends_images("mock", model));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_user_can_switch_images_off_for_a_model_the_endpoint_calls_seeing() {
    let f = fixture(
        "vendor/sees",
        json!([{"id": "vendor/sees", "architecture": {"input_modalities": ["image"]}}]),
    )
    .await;
    assert!(f.ask("vendor/sees").await);
    f.core
        .set_vision_override("mock", "vendor/sees", Some(false))
        .unwrap();
    assert!(!f.core.sends_images("mock", "vendor/sees"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_endpoint_that_does_not_answer_is_not_asked_by_every_turn() {
    let f = fixture("m", json!([])).await;
    f.server.reset().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&f.server)
        .await;
    let started = Instant::now();
    assert!(!f.ask("m").await);
    let first = f.asked("/v1/models").await;
    assert!(!f.ask("m").await);
    assert_eq!(f.asked("/v1/models").await, first, "left alone for a while");
    assert!(started.elapsed() < Duration::from_secs(60));
    // An endpoint that was edited is asked again.
    f.core.forget_model_facts();
    assert!(!f.ask("m").await);
    assert!(f.asked("/v1/models").await > first);
}

/// The hooks of a front end that, like the native app, asks nothing of its own before a turn.
struct Plain {
    core: Arc<Core>,
}

impl TurnHooks for Plain {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let settings = crate::providers::Settings::load(self.core.data_dir());
        TurnSettings {
            provider: settings.provider(&record.provider).map(|p| p.runtime()),
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, session: &str) -> TurnOptions {
        self.core.turn_options(session)
    }
}

/// The trial's fault: the first turn with a picture, on a model that takes pictures, told the
/// model it had no vision, because only the Tauri app ever asked the endpoint.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_turn_with_a_picture_sends_it_to_a_model_that_takes_pictures() {
    let f = fixture(
        "vendor/sees",
        json!([{"id": "vendor/sees", "architecture": {"input_modalities": ["text", "image"]}}]),
    )
    .await;
    let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": "a dot"},
                     "finish_reason": "stop"}]});
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        ))
        .mount(&f.server)
        .await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let mut events = f.core.subscribe();
    let hooks = Arc::new(Plain {
        core: f.core.clone(),
    });
    let (core, id) = (f.core.clone(), f.session.clone());
    let turn = SubmitTurn {
        text: "what is this".into(),
        image_data: vec![png],
        ..Default::default()
    };
    tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = events.recv().await {
            if matches!(event, CoreEvent::TurnEnded { .. }) {
                break;
            }
        }
    })
    .await
    .expect("the turn ends");
    let sent = f.server.received_requests().await.unwrap();
    let chat = sent
        .iter()
        .find(|r| r.url.path() == "/v1/chat/completions")
        .expect("a chat request");
    let body = String::from_utf8_lossy(&chat.body);
    assert!(body.contains("image_url"), "{body}");
    assert!(!body.contains("image omitted"), "{body}");
}
