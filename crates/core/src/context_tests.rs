//! A model's context window set by the user (Settings ▸ Models ▸ Context window, `config.json`'s
//! `model_settings`): it wins over the endpoint's own setting and over what the endpoint lists,
//! it reaches the turn's options, the context meter and compression, and it applies from the next
//! turn. Absent, everything is as before.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use athena_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use athena_store::SessionRecord;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::turns::{SubmitTurn, TurnHooks, TurnSettings};
use crate::{Core, CoreEvent, NewSession};

/// What the endpoint lists for the model: a window far too large to compress at.
const LISTED: usize = 1_000_000;
/// The prompt every reply says it was sent: past 75% of a 40k window (`balanced`), nowhere near
/// half of the listed million.
const PROMPT_TOKENS: u64 = 35_000;

struct Fixture {
    core: Arc<Core>,
    session: String,
    data: std::path::PathBuf,
    base_url: String,
    /// The prompt size the next replies report.
    prompt: Arc<AtomicU64>,
    _server: MockServer,
    _work: athena_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

/// Answers a compaction with a summary, anything else with a long reply that reports
/// [`PROMPT_TOKENS`] of prompt.
struct Replies(Arc<AtomicU64>);

impl Respond for Replies {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = String::from_utf8_lossy(&request.body);
        let prompt = self.0.load(Ordering::SeqCst);
        let text = if body.contains("TURNS TO SUMMARIZE") {
            "## Goal\nthe summary".to_string()
        } else {
            format!("reply {}", "x".repeat(8_000))
        };
        let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "big",
            "choices": [{"index": 0, "delta": {"role": "assistant", "content": text},
                         "finish_reason": "stop"}]});
        let usage = json!({"id": "r", "object": "chat.completion.chunk", "model": "big",
            "choices": [], "usage": {"prompt_tokens": prompt, "completion_tokens": 10,
                                      "total_tokens": prompt + 10}});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

async fn fixture() -> Fixture {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"data": [{"id": "big", "context_length": LISTED}, {"id": "other"}]}),
        ))
        .mount(&server)
        .await;
    let prompt = Arc::new(AtomicU64::new(PROMPT_TOKENS));
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Replies(prompt.clone()))
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    let base_url = format!("{}/v1", server.uri());
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let (record, _) = core
        .create_session(NewSession {
            provider: ProviderConfig {
                id: "mock".into(),
                base_url: base_url.clone(),
                api_key: None,
            },
            model: "big".into(),
            cwd: work.path().to_path_buf(),
            title: Some("Window".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let f = Fixture {
        core,
        session: record.id,
        data: data.path().to_path_buf(),
        base_url,
        prompt,
        _server: server,
        _work: work,
        _data: data,
    };
    f.endpoint(json!({}));
    f
}

impl Fixture {
    /// `config.json` with the one endpoint, `extra` merged into its entry.
    fn endpoint(&self, extra: Value) {
        let mut entry = json!({"id": "mock", "name": "Mock", "base_url": self.base_url});
        for (key, value) in extra.as_object().unwrap() {
            entry[key] = value.clone();
        }
        std::fs::write(
            self.data.join("config.json"),
            json!({"providers": [entry], "provider": "mock", "model": "big"}).to_string(),
        )
        .unwrap();
    }

    /// The window a turn of the session would run with now.
    async fn turn_window(&self) -> Option<usize> {
        let (core, id) = (self.core.clone(), self.session.clone());
        tokio::task::spawn_blocking(move || {
            core.ensure_model_facts("mock", "big");
            core.turn_options(&id).context_length
        })
        .await
        .unwrap()
    }

    /// Runs one turn and gives the kinds of the status lines it showed.
    async fn turn(&self, text: &str) -> Vec<String> {
        let mut events = self.core.subscribe();
        let hooks = Arc::new(Plain {
            core: self.core.clone(),
        });
        let (core, id) = (self.core.clone(), self.session.clone());
        let turn = SubmitTurn {
            text: text.into(),
            ..Default::default()
        };
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
            .unwrap();
        let mut kinds = Vec::new();
        tokio::time::timeout(Duration::from_secs(60), async {
            while let Some(event) = events.recv().await {
                match event {
                    CoreEvent::Status { kind, .. } => kinds.push(kind),
                    CoreEvent::TurnEnded { .. } => break,
                    _ => {}
                }
            }
        })
        .await
        .expect("the turn ends");
        kinds
    }
}

/// The hooks of a front end that asks nothing of its own before a turn (the native app's).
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

#[tokio::test(flavor = "multi_thread")]
async fn the_model_s_window_wins_over_the_endpoint_and_the_listing_and_goes_back_when_cleared() {
    let f = fixture().await;
    // Nothing set: what the endpoint lists, as before.
    assert_eq!(f.turn_window().await, Some(LISTED));
    assert_eq!(f.core.auto_context("mock", "big"), Some(LISTED));
    assert_eq!(f.core.model_window("mock", "big"), None);
    // The endpoint's window wins over the listing (as before).
    f.endpoint(json!({"context_length": 65_536}));
    assert_eq!(f.turn_window().await, Some(65_536));
    // The model's own wins over both, and is "Auto"'s replacement only for that model.
    f.core
        .set_model_window("mock", "big", Some(40_000))
        .unwrap();
    assert_eq!(f.turn_window().await, Some(40_000));
    assert_eq!(f.core.known_context("mock", "big"), Some(40_000));
    assert_eq!(f.core.auto_context("mock", "big"), Some(65_536));
    assert_eq!(f.core.known_context("mock", "other"), Some(65_536));
    let ctx = f.core.context_length("mock", "big").await;
    assert_eq!(ctx, 40_000, "the /usage and editor gauge's window");
    assert_eq!(
        f.core
            .model_windows()
            .iter()
            .map(|w| (w.model.as_str(), w.tokens))
            .collect::<Vec<_>>(),
        [("big", 40_000)]
    );
    // A bad value is refused and changes nothing.
    assert!(f.core.set_model_window("mock", "big", Some(12)).is_err());
    assert_eq!(f.turn_window().await, Some(40_000));
    // Cleared: the endpoint's again; without that, the listing's.
    f.core.set_model_window("mock", "big", None).unwrap();
    assert_eq!(f.turn_window().await, Some(65_536));
    f.endpoint(json!({}));
    assert_eq!(f.turn_window().await, Some(LISTED));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_meter_and_compression_use_the_model_s_window_from_the_next_turn() {
    let f = fixture().await;
    // `balanced` compresses at 75% of a window under 512k (the default profile waits for 90%).
    f.core
        .config()
        .set_value("budget.profile", json!("balanced"));
    f.core.apply_settings();
    // With the listed million, 35k of prompt is nothing: three turns, no compaction.
    for text in ["first", "second", "third"] {
        let kinds = f.turn(text).await;
        assert!(
            !kinds.iter().any(|k| k == "compacting"),
            "{text}: {kinds:?}"
        );
    }
    let meter = f.core.usage_snapshot(&f.session, None).context.unwrap();
    assert_eq!(meter.max, LISTED);
    // The user says the model really holds 40k: the meter shows it, and the next turn
    // compresses before it sends.
    f.core
        .set_model_window("mock", "big", Some(40_000))
        .unwrap();
    let meter = f.core.usage_snapshot(&f.session, None).context.unwrap();
    assert_eq!(meter.max, 40_000);
    let kinds = f.turn("fourth").await;
    assert!(kinds.iter().any(|k| k == "compacting"), "{kinds:?}");
}

/// CP10.1, the 750k. A turn's window (1M here, as the user's `glm-5.3-flash` listed) is fixed in
/// its options when it starts, so a prompt of 750k is nowhere near its compression threshold:
/// the agent legitimately kept working with no compaction. What was wrong was the meter: Settings
/// emptied the whole model cache after the user set a daily request limit, the meter's window
/// fell back to the 256k guess and its `used.min(window)` showed 256k of 256k (full) for what was
/// one request's real 750k prompt. Setting the window by hand brought the 1M back and with it the
/// real number. The number was never anyone else's; it was hidden.
#[tokio::test(flavor = "multi_thread")]
async fn a_daily_limit_keeps_the_known_window_and_the_real_prompt_shows() {
    let f = fixture().await;
    f.turn("first").await;
    f.prompt.store(750_000, Ordering::SeqCst);
    let kinds = f.turn("second").await;
    assert!(!kinds.iter().any(|k| k == "compacting"), "{kinds:?}");
    let meter = f.core.usage_snapshot(&f.session, None).context.unwrap();
    assert_eq!((meter.used, meter.max), (750_000, LISTED));

    // The user sets the provider's request limit to 800 in Settings.
    let before = crate::providers::Settings::load(f.core.data_dir());
    f.endpoint(json!({"daily_request_limit": 800}));
    f.core.endpoints_changed(&before);
    assert_eq!(f.core.known_context("mock", "big"), Some(LISTED));
    let meter = f.core.usage_snapshot(&f.session, None).context.unwrap();
    assert_eq!((meter.used, meter.max), (750_000, LISTED), "no 256k fallback");
    assert!(!meter.over());
    // The next turn's options carry the window, so compression is not a guess either.
    assert_eq!(f.turn_window().await, Some(LISTED));
}

/// A window the meter knows that is smaller than the prompt is shown as "over", with the
/// request's own number, not cut to the window.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_above_the_window_is_shown_as_it_is_and_says_over() {
    let f = fixture().await;
    f.turn("first").await;
    f.core
        .set_model_window("mock", "big", Some(256_000))
        .unwrap();
    let meter = f
        .core
        .usage_snapshot(&f.session, Some(750_000))
        .context
        .unwrap();
    assert_eq!((meter.used, meter.max), (750_000, 256_000));
    assert!(meter.over());
    assert_eq!(meter.percent(), 100);
}

/// Saving an endpoint with a new address asks it again in the background; until it answers the
/// last known window stays. Removing it forgets its models.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_address_is_asked_again_and_a_removed_endpoint_is_forgotten() {
    let f = fixture().await;
    f.turn("first").await;
    assert_eq!(f.core.known_context("mock", "big"), Some(LISTED));
    // The same models behind another address, with another window.
    let other = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"data": [{"id": "big", "context_length": 500_000}]}),
        ))
        .mount(&other)
        .await;
    let before = crate::providers::Settings::load(f.core.data_dir());
    let mut entry = json!({"id": "mock", "name": "Mock", "base_url": format!("{}/v1", other.uri())});
    entry["daily_request_limit"] = json!(800);
    std::fs::write(
        f.data.join("config.json"),
        json!({"providers": [entry], "provider": "mock", "model": "big"}).to_string(),
    )
    .unwrap();
    f.core.endpoints_changed(&before);
    // Never empty while it is asked: the old window, then the new one.
    let mut seen = Vec::new();
    for _ in 0..100 {
        let window = f.core.known_context("mock", "big");
        assert!(window.is_some(), "the last known window stays: {seen:?}");
        if seen.last() != Some(&window) {
            seen.push(window);
        }
        if window == Some(500_000) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(seen.last(), Some(&Some(500_000)), "{seen:?}");

    // Removed: its facts go (and `known_context` has nothing to say of it).
    let before = crate::providers::Settings::load(f.core.data_dir());
    std::fs::write(
        f.data.join("config.json"),
        json!({"providers": []}).to_string(),
    )
    .unwrap();
    f.core.endpoints_changed(&before);
    assert_eq!(f.core.known_context("mock", "big"), None);
}

/// CP10.1: each model call's usage event carries the seconds it took (the footer's tokens per
/// second), and the store's totals count the thread's requests (the details card's Requests row).
#[tokio::test(flavor = "multi_thread")]
async fn a_calls_usage_event_carries_its_seconds_and_the_thread_counts_its_requests() {
    let f = fixture().await;
    let mut events = f.core.subscribe();
    f.turn("first").await;
    f.turn("second").await;
    let mut calls = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let CoreEvent::Usage {
            input_tokens,
            output_tokens,
            seconds,
            ..
        } = event
        {
            calls.push((input_tokens, output_tokens, seconds));
        }
    }
    assert_eq!(calls.len(), 2, "{calls:?}");
    for (input, output, seconds) in calls {
        assert_eq!((input, output), (Some(PROMPT_TOKENS as i64), Some(10)));
        assert!(seconds.is_some_and(|s| s > 0.0), "{seconds:?}");
    }
    let totals = f.core.usage_snapshot(&f.session, None).totals;
    assert_eq!(totals.calls, 2);
}
