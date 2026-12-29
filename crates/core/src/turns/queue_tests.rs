//! When a queued prompt runs (CP11.13): at the running turn's next step with Steer on, else after
//! the turn; after a Stop not until the user is back; "Send now" at once. Over a real runtime and
//! a mock provider: the first reply asks a `clarify` question, so the turn runs a tool for as long
//! as the test needs, with no timing assumed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use athena_llm::conversation::message::MessageContent;
use athena_runtime::{ProviderConfig, RuntimeConfig};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::NewSession;

/// The text of every chat request's messages the model reads, in order.
type Bodies = Arc<Mutex<Vec<Value>>>;

/// The first `questions` requests call `clarify`; the rest answer `reply-<n>`.
struct Asks {
    count: AtomicUsize,
    questions: usize,
    bodies: Bodies,
}

impl Respond for Asks {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        // Title requests and the like carry no tools: they are not the turns'.
        if body.get("tools").is_none() {
            return reply("side", json!({"role": "assistant", "content": "Title"}), "stop");
        }
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        self.bodies.lock().unwrap().push(body["messages"].clone());
        if n < self.questions {
            let arguments = json!({"questions": [{"question": "Go on?"}]}).to_string();
            let call = json!({"role": "assistant", "tool_calls": [{"index": 0,
                "id": format!("call_{n}"), "type": "function",
                "function": {"name": "clarify", "arguments": arguments}}]});
            return reply(&format!("r{n}"), call, "tool_calls");
        }
        let words = json!({"role": "assistant", "content": format!("reply-{n}")});
        reply(&format!("r{n}"), words, "stop")
    }
}

fn reply(id: &str, delta: Value, finish: &str) -> ResponseTemplate {
    let chunk = json!({"id": id, "object": "chat.completion.chunk", "model": "mock",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    ResponseTemplate::new(200).set_body_raw(
        format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        "text/event-stream",
    )
}

struct Fixture {
    core: Arc<Core>,
    events: UnboundedReceiver<CoreEvent>,
    hooks: Arc<NoHooks>,
    session: String,
    bodies: Bodies,
    _server: MockServer,
    work: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

/// A session whose first `questions` model requests ask the user a question.
async fn fixture(questions: usize) -> Fixture {
    let server = MockServer::start().await;
    let bodies: Bodies = Arc::default();
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Asks {
            count: AtomicUsize::new(0),
            questions,
            bodies: bodies.clone(),
        })
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let provider = ProviderConfig {
        id: "mock".into(),
        base_url: format!("{}/v1", server.uri()),
        api_key: Some("key".into()),
    };
    let (record, _) = core
        .create_session(NewSession {
            provider: provider.clone(),
            model: "mock".into(),
            cwd: work.path().to_path_buf(),
            title: Some("Queue".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let events = core.subscribe();
    Fixture {
        core,
        events,
        hooks: Arc::new(NoHooks {
            provider: Some(provider),
            options: Default::default(),
        }),
        session: record.id,
        bodies,
        _server: server,
        work,
        _data: data,
    }
}

fn prompt(id: &str) -> SubmitTurn {
    SubmitTurn {
        admission_id: Some(id.into()),
        text: format!("prompt {id}"),
        ..SubmitTurn::default()
    }
}

impl Fixture {
    async fn submit(&self, turn: SubmitTurn) -> Result<Submitted, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
    }

    async fn queue_up(&self, id: &str) {
        let queued = self.submit(prompt(id)).await.unwrap();
        assert_eq!(
            queued,
            Submitted::Queued {
                admission_id: id.into()
            }
        );
    }

    fn steer(&self, id: &str, on: bool) -> bool {
        self.core
            .set_queued_steer(&self.session, id, on, &*self.hooks)
    }

    async fn send_now(&self, id: &str) -> bool {
        let (core, session, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        let id = id.to_string();
        tokio::task::spawn_blocking(move || core.send_now(&session, &id, hooks))
            .await
            .unwrap()
            .unwrap()
    }

    /// Each queued prompt's admission and Steer switch.
    fn queue(&self) -> Vec<(String, bool)> {
        self.core
            .queue(&self.session)
            .into_iter()
            .map(|turn| (turn.admission_id.unwrap(), turn.steer == Some(true)))
            .collect()
    }

    async fn until(&mut self, done: impl Fn(&CoreEvent) -> bool) -> Vec<CoreEvent> {
        let mut seen = Vec::new();
        let events = &mut self.events;
        let wait = async {
            while let Some(event) = events.recv().await {
                let last = done(&event);
                seen.push(event);
                if last {
                    break;
                }
            }
        };
        if tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .is_err()
        {
            panic!("timed out; saw {seen:?}");
        }
        seen
    }

    /// Waits for the turn's question and answers it: the tool was running until now.
    async fn question(&mut self) -> String {
        let seen = self
            .until(|e| matches!(e, CoreEvent::ClarifyRequested { .. }))
            .await;
        let Some(CoreEvent::ClarifyRequested { prompt_id, .. }) = seen.last() else {
            unreachable!()
        };
        prompt_id.clone()
    }

    async fn idle(&mut self) -> Vec<CoreEvent> {
        self.until(|e| matches!(e, CoreEvent::Idle { .. })).await
    }

    /// The prompts the model had been sent by request `n` (0-based), in order.
    fn read_by(&self, n: usize) -> Vec<String> {
        let messages = self.bodies.lock().unwrap()[n].clone();
        messages
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "user")
            .map(|m| match &m["content"] {
                Value::String(text) => text.clone(),
                parts => parts
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part["text"].as_str())
                    .collect(),
            })
            .collect()
    }

    fn requests(&self) -> usize {
        self.bodies.lock().unwrap().len()
    }

    /// The user's messages as the chat shows them.
    fn shown(&self) -> Vec<String> {
        self.core
            .runtime()
            .store()
            .load_messages(&self.session)
            .unwrap()
            .iter()
            .filter(|m| m.is_user_visible() && m.role == rmcp::model::Role::User)
            .filter(|m| {
                m.content
                    .iter()
                    .any(|c| matches!(c, MessageContent::Text(_)))
            })
            .map(|m| transcript::shown_prompt(m, None).text)
            .collect()
    }
}

fn started(events: &[CoreEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::TurnStarted { admission_id, .. } => Some(admission_id.as_str()),
            _ => None,
        })
        .collect()
}

fn delivered(events: &[CoreEvent]) -> Vec<(&str, &str)> {
    events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::SteerDelivered {
                admission_id, text, ..
            } => Some((admission_id.as_str(), text.as_str())),
            _ => None,
        })
        .collect()
}

fn outcomes(events: &[CoreEvent]) -> Vec<(&str, Outcome)> {
    events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::TurnEnded { end, .. } => Some((end.admission_id.as_str(), end.outcome)),
            _ => None,
        })
        .collect()
}

/// Steer on, set while a tool runs: the front goes in after the tool's result, once; the one
/// behind it, with Steer off, waits for the turn to end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steered_prompt_goes_in_at_the_next_step_and_the_rest_wait() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    assert_eq!(f.queue(), [("b".into(), false), ("c".into(), false)]);
    // Toggled while the tool runs: off again, then on.
    assert!(f.steer("b", true));
    assert!(f.steer("b", false));
    assert_eq!(f.queue()[0], ("b".into(), false));
    assert!(f.steer("b", true));
    assert!(!f.steer("nothing", true));
    f.core.answer_clarify(&question, "yes".into());

    let events = f.idle().await;
    assert_eq!(delivered(&events), [("b", "prompt b")]);
    // Only the third became a turn of its own.
    assert_eq!(started(&events), ["c"]);
    let read = f.read_by(1);
    assert!(
        read.last().unwrap().contains("\nprompt b\n[/OUT-OF-BAND USER MESSAGE]"),
        "{read:?}"
    );
    assert!(!read.iter().any(|t| t.contains("prompt c")), "{read:?}");
    assert_eq!(f.requests(), 3);
    assert_eq!(f.shown(), ["prompt a", "prompt b", "prompt c"]);
    assert!(f.queue().is_empty());
    assert!(!f.core.is_live(&f.session));
}

/// [`NoHooks`] with a title model.
struct Titled(NoHooks, ProviderConfig);

impl TurnHooks for Titled {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        TurnSettings {
            titles_configured: true,
            title_model: Some((self.1.clone(), "titles".into(), None)),
            ..self.0.settings(record)
        }
    }

    fn options(&self, session_id: &str) -> TurnOptions {
        self.0.options(session_id)
    }
}

/// CP11.14: a title that is tried again for as long as its provider asks holds nothing up.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_prompt_does_not_wait_for_the_title() {
    let mut f = fixture(1).await;
    let busy = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "600")
                .set_body_json(json!({"error": {"message": "slow down"}})),
        )
        .mount(&busy)
        .await;
    let provider = f.hooks.provider.clone();
    let (record, _) = f
        .core
        .create_session(NewSession {
            provider: provider.clone().unwrap(),
            model: "mock".into(),
            cwd: f.work.path().to_path_buf(),
            title: None,
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    f.session = record.id;
    let titles = ProviderConfig {
        id: "busy".into(),
        base_url: format!("{}/v1", busy.uri()),
        api_key: None,
    };
    let hooks: Arc<dyn TurnHooks> = Arc::new(Titled(
        NoHooks {
            provider,
            options: Default::default(),
        },
        titles,
    ));
    let (core, id) = (f.core.clone(), f.session.clone());
    let submit = |turn: SubmitTurn| {
        let (core, id, hooks) = (core.clone(), id.clone(), hooks.clone());
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
    };
    submit(prompt("a")).await.unwrap().unwrap();
    let question = f.question().await;
    submit(prompt("b")).await.unwrap().unwrap();
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert_eq!(
        outcomes(&events),
        [("a", Outcome::Complete), ("b", Outcome::Complete)]
    );
    // The title was asked for, once: its wait is still going on.
    let asked = tokio::time::timeout(Duration::from_secs(20), async {
        while busy.received_requests().await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    asked.await.expect("a title request");
}

/// Steer off: nothing goes in; the queued prompt is the next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_prompt_with_steer_off_waits_for_the_turn_to_end() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    f.queue_up("b").await;
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert!(delivered(&events).is_empty());
    assert_eq!(started(&events), ["b"]);
    assert_eq!(
        outcomes(&events),
        [("a", Outcome::Complete), ("b", Outcome::Complete)]
    );
    assert!(!f.read_by(1).iter().any(|t| t.contains("prompt b")));
    assert_eq!(f.shown(), ["prompt a", "prompt b"]);
}

/// Order is kept: the second of two has Steer on, and waits behind the first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_front_of_the_queue_goes_in_early() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    assert!(f.steer("c", true));
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert!(delivered(&events).is_empty(), "{events:?}");
    assert_eq!(started(&events), ["b", "c"]);
    assert_eq!(f.shown(), ["prompt a", "prompt b", "prompt c"]);
}

/// A turn that answers without a tool has no step to go in at: the prompt runs after it, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steered_prompt_with_no_next_step_runs_after_the_turn_once() {
    let mut f = fixture(0).await;
    f.core
        .config()
        .set_value("queue.steer_by_default", json!(true));
    // A turn holds the session before the mock can answer: queue while it starts.
    f.submit(prompt("a")).await.unwrap();
    let queued = f.submit(prompt("b")).await.unwrap();
    let events = if matches!(queued, Submitted::Queued { .. }) {
        f.idle().await
    } else {
        // The first turn was already over: nothing to show here.
        return;
    };
    assert!(delivered(&events).is_empty());
    assert_eq!(started(&events), ["a", "b"]);
    assert_eq!(f.shown(), ["prompt a", "prompt b"]);
}

/// Stop with a steered prompt waiting: it is not delivered into the stopping turn and does not
/// run; it stays queued with its switch. The next prompt the user sends runs, then it does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_keeps_the_queue_until_the_user_is_back() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    f.question().await;
    f.queue_up("b").await;
    assert!(f.steer("b", true));
    assert!(f.core.stop(&f.session));
    let events = f.idle().await;
    assert_eq!(outcomes(&events), [("a", Outcome::Interrupted)]);
    assert!(delivered(&events).is_empty());
    assert!(started(&events).is_empty(), "{events:?}");
    assert_eq!(f.queue(), [("b".into(), true)]);
    assert_eq!(f.requests(), 1);
    assert!(!f.core.is_live(&f.session));

    let sent = f.submit(prompt("c")).await.unwrap();
    assert!(matches!(sent, Submitted::Started { .. }), "{sent:?}");
    let events = f.idle().await;
    assert_eq!(started(&events), ["c", "b"]);
    assert_eq!(f.shown(), ["prompt a", "prompt c", "prompt b"]);
    assert!(f.queue().is_empty());
}

/// "Send now" stops the running turn and starts that prompt; the others follow.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_now_stops_the_turn_and_runs_that_prompt_first() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    assert!(f.send_now("c").await);
    let events = f.idle().await;
    assert_eq!(started(&events), ["c", "b"]);
    assert_eq!(
        outcomes(&events),
        [
            ("a", Outcome::Interrupted),
            ("c", Outcome::Complete),
            ("b", Outcome::Complete)
        ]
    );
    assert_eq!(f.shown(), ["prompt a", "prompt c", "prompt b"]);
    assert!(f.queue().is_empty());
    assert!(!f.send_now("c").await, "no longer queued");
}

/// "Send now" on a queue that waits after a Stop: that prompt starts, and the queue runs again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_now_wakes_a_queue_that_waits_after_a_stop() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    f.core.stop(&f.session);
    f.idle().await;
    assert!(f.send_now("c").await);
    let events = f.idle().await;
    assert_eq!(started(&events), ["c", "b"]);
    assert_eq!(f.shown(), ["prompt a", "prompt c", "prompt b"]);
}

/// Hooks that hold the second turn just before it starts: the prompt has left the queue, and no
/// turn holds the session yet.
struct Held {
    inner: Arc<NoHooks>,
    turns: AtomicUsize,
    reached: tokio::sync::mpsc::UnboundedSender<()>,
    go: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl TurnHooks for Held {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        self.inner.settings(record)
    }

    fn options(&self, session_id: &str) -> TurnOptions {
        self.inner.options(session_id)
    }

    fn starting(&self, _record: &SessionRecord) {
        if self.turns.fetch_add(1, Ordering::SeqCst) == 1 {
            self.reached.send(()).unwrap();
            let _ = self.go.lock().unwrap().recv_timeout(Duration::from_secs(30));
        }
    }
}

/// Turn `a` has ended and queued `b` is on its way to its own turn, held there; `c` waits. The
/// sender lets `b` go on.
async fn starting_b(f: &mut Fixture) -> std::sync::mpsc::Sender<()> {
    let (reached, mut at_start) = tokio::sync::mpsc::unbounded_channel();
    let (go, held) = std::sync::mpsc::channel();
    let hooks = Arc::new(Held {
        inner: f.hooks.clone(),
        turns: AtomicUsize::new(0),
        reached,
        go: Mutex::new(held),
    });
    let (core, id) = (f.core.clone(), f.session.clone());
    tokio::task::spawn_blocking(move || core.submit(&id, prompt("a"), hooks))
        .await
        .unwrap()
        .unwrap();
    let question = f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    f.core.answer_clarify(&question, "yes".into());
    at_start.recv().await.unwrap();
    assert_eq!(f.queue(), [("c".into(), false)]);
    assert!(!f.core.runtime().is_running(&f.session));
    go
}

/// "Send now" as another queued prompt is just starting: that one is stopped, not waited for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_now_stops_a_queued_prompt_that_is_just_starting() {
    let mut f = fixture(1).await;
    let go = starting_b(&mut f).await;
    assert!(f.send_now("c").await);
    go.send(()).unwrap();
    let events = f.idle().await;
    assert_eq!(
        outcomes(&events),
        [
            ("a", Outcome::Complete),
            ("b", Outcome::Interrupted),
            ("c", Outcome::Complete)
        ]
    );
    assert_eq!(f.shown(), ["prompt a", "prompt b", "prompt c"]);
    assert!(f.queue().is_empty());
}

/// Stop at the same moment: the prompt that is starting stops, the queue waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_reaches_a_queued_prompt_that_is_just_starting() {
    let mut f = fixture(1).await;
    let go = starting_b(&mut f).await;
    f.core.stop(&f.session);
    go.send(()).unwrap();
    let events = f.idle().await;
    assert_eq!(
        outcomes(&events),
        [("a", Outcome::Complete), ("b", Outcome::Interrupted)]
    );
    assert_eq!(f.queue(), [("c".into(), false)]);
    assert!(!f.core.is_live(&f.session));
    // The next prompt is not stopped with it.
    f.submit(prompt("d")).await.unwrap();
    let events = f.idle().await;
    assert_eq!(
        outcomes(&events),
        [("d", Outcome::Complete), ("c", Outcome::Complete)]
    );
}

/// The last queued prompt is removed while the turn runs: the session still settles.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queue_emptied_during_the_turn_settles_the_session() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    f.queue_up("b").await;
    assert!(
        f.core
            .remove_queued(&f.session, "b", &*f.hooks)
            .is_some()
    );
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert!(started(&events).is_empty());
    assert!(!f.core.is_live(&f.session));
}

/// An edit keeps the queued prompt's images and switch; a `/review` never goes in early.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_keeps_images_and_the_switch_and_review_never_steers() {
    let mut f = fixture(1).await;
    f.core
        .config()
        .set_value("queue.steer_by_default", json!(true));
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    let image = f.work.path().join("shot.png");
    std::fs::write(&image, PNG).unwrap();
    let image = image.display().to_string();
    f.submit(SubmitTurn {
        images: vec![image.clone()],
        ..prompt("b")
    })
    .await
    .unwrap();
    // The setting is the switch's starting position.
    assert_eq!(f.queue(), [("b".into(), true)]);
    f.queue_up("c").await;
    let edited = f.core.replace_queued(
        &f.session,
        "b",
        "prompt b, edited".into(),
        Some("b2".into()),
        &*f.hooks,
    );
    assert_eq!(edited.as_deref(), Some("b2"));
    let queued = f.core.queue(&f.session);
    assert_eq!(queued[1].images, [image]);
    assert_eq!(queued[1].steer, Some(true));
    let review = SubmitTurn {
        text: "/review".into(),
        ..prompt("r")
    };
    f.submit(review).await.unwrap();
    assert_eq!(f.queue().last(), Some(&("r".to_string(), false)));
    assert!(!f.steer("r", true));
    assert!(f.steer("r", false));
    for id in ["b2", "c", "r"] {
        f.core.remove_queued(&f.session, id, &*f.hooks);
    }
    f.core.answer_clarify(&question, "yes".into());
    f.idle().await;
}

/// A queued prompt's images go into the running turn with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steered_prompt_takes_its_image_with_it() {
    use base64::Engine as _;
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    let image = f.work.path().join("shot.png");
    std::fs::write(
        &image,
        base64::engine::general_purpose::STANDARD.decode(PNG).unwrap(),
    )
    .unwrap();
    f.submit(SubmitTurn {
        images: vec![image.display().to_string()],
        ..prompt("b")
    })
    .await
    .unwrap();
    assert!(f.steer("b", true));
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert_eq!(delivered(&events), [("b", "prompt b")]);
    assert!(started(&events).is_empty());
    let with_image = f
        .core
        .runtime()
        .store()
        .load_messages(&f.session)
        .unwrap()
        .iter()
        .filter(|m| {
            m.content
                .iter()
                .any(|c| matches!(c, MessageContent::Image(_)))
        })
        .count();
    assert_eq!(with_image, 2, "what the chat shows and what the model reads");
}

/// A 1 x 1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// CP12.13: a discarded prompt comes back at its place, whatever was discarded after it, and
/// keeps its Steer switch while the same turn runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discarded_prompts_come_back_at_their_places() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    let question = f.question().await;
    for id in ["b", "c", "d"] {
        f.queue_up(id).await;
    }
    assert!(f.steer("c", true));
    let c = f
        .core
        .discard_queued(&f.session, "c", &*f.hooks)
        .unwrap();
    let b = f
        .core
        .discard_queued(&f.session, "b", &*f.hooks)
        .unwrap();
    assert!(f.core.discard_queued(&f.session, "b", &*f.hooks).is_none());
    assert_eq!(f.queue(), [("d".into(), false)]);
    // Undone in either order.
    assert!(f.core.restore_queued(&f.session, &c, &*f.hooks));
    assert_eq!(f.queue(), [("c".into(), true), ("d".into(), false)]);
    assert!(f.core.restore_queued(&f.session, &b, &*f.hooks));
    assert_eq!(
        f.queue(),
        [("b".into(), false), ("c".into(), true), ("d".into(), false)]
    );
    assert!(!f.core.restore_queued(&f.session, &b, &*f.hooks), "queued already");
    f.core.answer_clarify(&question, "yes".into());
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(f.shown(), ["prompt a", "prompt b", "prompt c", "prompt d"]);
}

/// CP12.13: "Undo" after the thread went on. Restored after its turns ended, a prompt waits in
/// the queue with "Send now"; restored into a turn that began meanwhile, it does not go into it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_restored_later_waits_instead_of_going_in() {
    let mut f = fixture(1).await;
    f.submit(prompt("a")).await.unwrap();
    f.question().await;
    f.queue_up("b").await;
    f.queue_up("c").await;
    assert!(f.steer("b", true));
    f.core.stop(&f.session);
    f.idle().await;
    // Discarded while nothing ran.
    let b = f
        .core
        .discard_queued(&f.session, "b", &*f.hooks)
        .unwrap();
    assert!(f.send_now("c").await);
    f.idle().await;
    assert!(f.core.restore_queued(&f.session, &b, &*f.hooks));
    assert_eq!(f.queue(), [("b".into(), true)], "nothing runs: as it was");
    assert_eq!(f.requests(), 2, "a restore starts nothing");
    assert!(f.send_now("b").await);
    f.idle().await;
    assert_eq!(f.shown(), ["prompt a", "prompt c", "prompt b"]);
    f.core.runtime().store().delete_session(&f.session).unwrap();
    assert!(!f.core.restore_queued(&f.session, &b, &*f.hooks), "no thread");
}

/// CP12.13: a prompt discarded behind one turn and put back behind the next one does not go into
/// that one, though a turn ran both times and its Steer was on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_put_back_does_not_go_into_another_turn() {
    let mut f = fixture(2).await;
    f.submit(prompt("a")).await.unwrap();
    f.question().await;
    f.queue_up("b").await;
    assert!(f.steer("b", true));
    let b = f
        .core
        .discard_queued(&f.session, "b", &*f.hooks)
        .unwrap();
    f.core.stop(&f.session);
    f.idle().await;
    f.submit(prompt("next")).await.unwrap();
    let question = f.question().await;
    assert!(f.core.restore_queued(&f.session, &b, &*f.hooks));
    assert_eq!(f.queue(), [("b".into(), false)]);
    f.core.answer_clarify(&question, "yes".into());
    let events = f.idle().await;
    assert!(delivered(&events).is_empty(), "{events:?}");
    assert_eq!(started(&events), ["b"], "a turn of its own");
}
