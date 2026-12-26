//! Turns over a real runtime and a mock provider, with no gateway: the core alone streams the
//! turn, queues behind it, runs the queue and stops.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use athena_runtime::{ProviderConfig, RuntimeConfig};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::NewSession;

/// Answers every chat request with `reply-<n>`; the first one only once the test releases it
/// (sends on, or drops, the fixture's `release`): the first turn runs for as long as the test
/// needs, with no timing assumed. (Blocking here stalls the mock server's own thread, which has
/// nothing else to answer until the first reply goes out.)
struct Replies {
    count: AtomicUsize,
    /// The request (0-based) that waits for the release.
    hold_at: usize,
    hold: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl Respond for Replies {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        if n == self.hold_at
            && let Some(hold) = self.hold.lock().unwrap().take()
        {
            let _ = hold.recv_timeout(Duration::from_secs(60));
        }
        let chunk = |delta: Value, finish: Option<&str>| {
            json!({"id": format!("r{n}"), "object": "chat.completion.chunk", "model": "mock",
                   "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        };
        let usage = json!({"id": format!("r{n}"), "object": "chat.completion.chunk",
            "model": "mock", "choices": [],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110}});
        let body = format!(
            "data: {}\n\ndata: {usage}\n\ndata: [DONE]\n\n",
            chunk(
                json!({"role": "assistant", "content": format!("reply-{n}")}),
                Some("stop")
            ),
        );
        ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
    }
}

struct Fixture {
    core: Arc<Core>,
    events: UnboundedReceiver<CoreEvent>,
    hooks: Arc<NoHooks>,
    session: String,
    /// Lets the first reply go (dropped before the server, so a held reply never outlives it).
    release: Option<std::sync::mpsc::Sender<()>>,
    _server: MockServer,
    _work: athena_testdir::TestDir,
    // Last: the runtime above holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

async fn fixture() -> Fixture {
    fixture_holding(0).await
}

/// A fixture whose `hold_at`-th request waits for the test to release it (a compaction's summary
/// request is the fifth after four turns: `hold_at` 4).
async fn fixture_holding(hold_at: usize) -> Fixture {
    let server = MockServer::start().await;
    let (release, hold) = std::sync::mpsc::channel();
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Replies {
            count: AtomicUsize::new(0),
            hold_at,
            hold: Mutex::new(Some(hold)),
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
        release: Some(release),
        _server: server,
        _work: work,
        _data: data,
    }
}

impl Fixture {
    /// Submits on a blocking thread, as a front end must.
    async fn submit(&self, turn: SubmitTurn) -> Result<Submitted, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
    }

    /// The events up to (and with) the first that `done` accepts.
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
            panic!("timed out waiting for the turn's events");
        }
        seen
    }
}

fn prompt(text: &str) -> SubmitTurn {
    SubmitTurn {
        text: text.into(),
        ..SubmitTurn::default()
    }
}

/// Flaw 5 of Phase 12: t3code wraps the first prompt, and the thread was named by the wrapper's tag.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_is_not_named_by_the_block_an_editor_puts_before_the_prompt() {
    let mut f = fixture().await;
    let title = |f: &Fixture, id: &str| {
        f.core.runtime().store().session(id).unwrap().unwrap().title
    };
    let mut named = Vec::new();
    for text in [
        "<t3_code_instructions>\nBe an editor's agent.\n</t3_code_instructions>\n\n\
         <user_request>\nPlease introduce yourself\n</user_request>",
        "Please introduce yourself",
    ] {
        let (record, _) = f
            .core
            .create_session(NewSession {
                provider: f.hooks.provider.clone().unwrap(),
                model: "mock".into(),
                cwd: f._work.path().to_path_buf(),
                title: None,
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        f.session = record.id.clone();
        drop(f.release.take());
        f.submit(prompt(text)).await.unwrap();
        f.until(|event| matches!(event, CoreEvent::TurnEnded { .. })).await;
        named.push(title(&f, &record.id).unwrap());
        // The model still gets the whole prompt.
        let sent = &f.core.runtime().messages(&record.id).unwrap()[0];
        assert!(sent.as_concat_text().contains(text));
    }
    assert_eq!(named, ["Introduce Yourself", "Introduce Yourself"]);
}

fn texts(events: &[CoreEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::TextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn ended(events: &[CoreEvent]) -> Vec<(Outcome, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::TurnEnded { end, .. } => Some((end.outcome, end.admission_id.clone())),
            _ => None,
        })
        .collect()
}

/// A core whose endpoint answers 503 to the first `failures` requests, then `fine`; the waits
/// before a try are a minute (nothing here sits one out: Stop and Retry now end them).
async fn failing(failures: usize) -> Fixture {
    struct Flaky(AtomicUsize, usize);
    impl Respond for Flaky {
        fn respond(&self, _request: &Request) -> ResponseTemplate {
            if self.0.fetch_add(1, Ordering::SeqCst) < self.1 {
                return ResponseTemplate::new(503)
                    .set_body_json(json!({"error": {"message": "busy"}}));
            }
            let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "mock",
                "choices": [{"index": 0, "delta": {"role": "assistant", "content": "fine"},
                             "finish_reason": "stop"}]});
            ResponseTemplate::new(200)
                .set_body_raw(format!("data: {chunk}\n\ndata: [DONE]\n\n"), "text/event-stream")
        }
    }
    athena_llm::retry::set_turn_wait_for_tests(Duration::from_secs(60));
    let mut f = fixture().await;
    f._server.reset().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Flaky(AtomicUsize::new(0), failures))
        .mount(&f._server)
        .await;
    f.release.take();
    f
}

fn waits(event: &CoreEvent) -> bool {
    matches!(event, CoreEvent::Retry { retry: RetryEvent::Waiting { .. }, .. })
}

/// CP11.14: the failure and its wait are events, a thread opened meanwhile is told, and Retry now
/// ends the wait.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_request_waits_in_sight_until_retry_now() {
    let mut f = failing(1).await;
    assert!(!f.core.retry_now(&f.session), "nothing waits");
    f.submit(prompt("hello")).await.unwrap();
    let before = f.until(waits).await;
    let Some(CoreEvent::Retry {
        session_id,
        retry: RetryEvent::Waiting { error, attempt, of, wait, .. },
    }) = before.last()
    else {
        panic!("no wait");
    };
    assert_eq!((session_id, *attempt, *of), (&f.session, 1, 4));
    assert!(error.contains("busy") && !error.contains('\n'), "{error}");
    assert!(*wait >= Duration::from_secs(60));
    assert!(matches!(
        f.core.retrying(&f.session),
        Some(RetryEvent::Waiting { attempt: 1, wait: left, .. }) if left <= *wait
    ));
    assert!(f.core.retry_now(&f.session));
    let after = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let steps: Vec<&RetryEvent> = after
        .iter()
        .filter_map(|e| match e {
            CoreEvent::Retry { retry, .. } => Some(retry),
            _ => None,
        })
        .collect();
    assert_eq!(steps, [&RetryEvent::Trying { attempt: 1, of: 4 }, &RetryEvent::Over]);
    assert_eq!(texts(&after), "fine");
    assert_eq!(ended(&after)[0].0, Outcome::Complete);
    assert_eq!(f.core.retrying(&f.session), None);
    assert!(!f.core.retry_now(&f.session));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_during_a_retrys_wait_ends_the_turn_at_once() {
    let mut f = failing(usize::MAX).await;
    f.submit(prompt("hello")).await.unwrap();
    f.until(waits).await;
    f.core.stop(&f.session);
    // `until` gives up after 30 s, half the wait.
    let after = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(ended(&after)[0].0, Outcome::Interrupted);
    assert_eq!(f.core.retrying(&f.session), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_sent_while_a_turn_runs_queues_and_runs_next_with_no_gateway() {
    let mut f = fixture().await;
    let first = f
        .submit(SubmitTurn {
            admission_id: Some("a1".into()),
            ..prompt("first")
        })
        .await
        .unwrap();
    assert_eq!(
        first,
        Submitted::Started {
            admission_id: "a1".into()
        }
    );
    let second = f.submit(prompt("second")).await.unwrap();
    let Submitted::Queued { admission_id } = second else {
        panic!("not queued: {second:?}");
    };
    let queued = f.core.queue(&f.session);
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].text, "second");
    assert_eq!(
        queued[0].admission_id.as_deref(),
        Some(admission_id.as_str())
    );
    // A cut can't wait behind the running turn.
    let cut = SubmitTurn {
        truncate: Some(Truncate::Nothing),
        ..prompt("again")
    };
    assert_eq!(f.submit(cut).await, Err(SubmitError::Busy));
    // The first reply goes now.
    f.release.take();

    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    // Both turns streamed through the core alone, in order, the queued one under its admission.
    let started: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::TurnStarted { admission_id, .. } => Some(admission_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(started, ["a1", admission_id.as_str()]);
    assert_eq!(texts(&events), "reply-0reply-1");
    assert_eq!(
        ended(&events),
        [
            (Outcome::Complete, "a1".to_string()),
            (Outcome::Complete, admission_id.clone())
        ]
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CoreEvent::QueueChanged { .. }))
    );
    // The second turn's end names the rows it stored: its prompt and its reply.
    let end = events
        .iter()
        .rev()
        .find_map(|e| match e {
            CoreEvent::TurnEnded { end, .. } => Some(end),
            _ => None,
        })
        .unwrap();
    assert_eq!(end.text, "reply-1");
    assert_eq!(end.persisted.user_row_ids.len(), 1);
    assert!(end.persisted.final_assistant_row_id.is_some());
    assert!(f.core.queue(&f.session).is_empty());
    assert!(!f.core.is_live(&f.session));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_prompt_is_removed_and_a_stopped_turn_ends_interrupted() {
    // The first reply is held until the fixture drops: the turn runs until it is stopped.
    let mut f = fixture().await;
    f.submit(prompt("first")).await.unwrap();
    let Submitted::Queued { admission_id } = f.submit(prompt("second")).await.unwrap() else {
        panic!("not queued");
    };
    let hooks = f.hooks.clone();
    let removed = f
        .core
        .remove_queued(&f.session, &admission_id, &*hooks)
        .unwrap();
    assert_eq!(removed.text, "second");
    assert!(
        f.core
            .remove_queued(&f.session, &admission_id, &*hooks)
            .is_none()
    );
    // The Steer switch of a prompt that is no longer queued is refused.
    assert!(
        !f.core
            .set_queued_steer(&f.session, &admission_id, true, &*hooks)
    );
    assert!(f.core.stop(&f.session), "a turn was running");
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let outcomes: Vec<Outcome> = ended(&events).into_iter().map(|(o, _)| o).collect();
    assert_eq!(outcomes, [Outcome::Interrupted]);
    assert_eq!(texts(&events), "", "the delayed reply never streamed");
    // Idle now: nothing to redirect.
    assert!(!f.core.redirect(&f.session, "instead", &*hooks));
}

/// CP12.8: the store does not say that a turn was stopped in the middle of its text; the mark does,
/// also to the next start, until the prompt is retried or the thread deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_turn_is_known_after_a_restart_until_it_is_retried() {
    let mut f = fixture().await;
    f.submit(prompt("first")).await.unwrap();
    assert!(f.core.stop(&f.session));
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let id = f.stored()[0].id.clone().unwrap();
    let marked = std::collections::HashSet::from([id.clone()]);
    assert_eq!(f.core.stopped_prompts(&f.session), marked);
    // Another core on the same data folder, as after a restart.
    let config = RuntimeConfig {
        data_dir: f._data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let next = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    assert_eq!(next.stopped_prompts(&f.session), marked);
    // A branch has it as well; its messages keep their ids.
    let (core, parent, provider) = (f.core.clone(), f.session.clone(), f.hooks.provider.clone());
    let branch = tokio::task::spawn_blocking(move || {
        core.branch(
            crate::BranchRequest {
                parent,
                point: crate::BranchPoint::Whole,
                cwd: None,
                name: None,
                idempotency_key: None,
            },
            || Ok::<_, ()>(provider.unwrap()),
        )
    })
    .await
    .unwrap();
    let Ok(branch) = branch else {
        panic!("no branch");
    };
    assert_eq!(next.stopped_prompts(&branch.child), marked);
    // Retried, and this time it ends.
    f.release.take();
    assert!(matches!(f.retry(1).await, Ok(Submitted::Started { .. })));
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert!(f.core.stopped_prompts(&f.session).is_empty());
    f.core.delete_session(&branch.child).await.unwrap();
    assert!(next.stopped_prompts(&branch.child).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_prompt_that_cannot_start_says_why_and_the_session_settles() {
    let mut f = fixture().await;
    f.submit(prompt("first")).await.unwrap();
    // Queued with an image that is gone by the time it runs: its turn can't start.
    let missing = f.core.data_dir().join("no-such-image.png");
    let Submitted::Queued { admission_id } = f
        .submit(SubmitTurn {
            images: vec![missing.display().to_string()],
            ..prompt("second")
        })
        .await
        .unwrap()
    else {
        panic!("not queued");
    };
    f.release.take();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let failed: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::QueuedFailed {
                admission_id,
                error,
                ..
            } => Some((admission_id.as_str(), error.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(failed.len(), 1, "{events:?}");
    assert_eq!(failed[0].0, admission_id);
    assert!(failed[0].1.contains("can't be read"), "{}", failed[0].1);
    // Only the first turn started and ended.
    assert_eq!(ended(&events).len(), 1);
    assert!(f.core.queue(&f.session).is_empty());
    assert!(!f.core.is_live(&f.session));
}

/// A 1 x 1 PNG.
const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

impl Fixture {
    async fn retry(&self, row: usize) -> Result<Submitted, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        tokio::task::spawn_blocking(move || {
            core.retry_prompt(&id, row, RetryShown::default(), hooks)
        })
        .await
        .unwrap()
    }

    fn stored(&self) -> Vec<athena_llm::conversation::message::Message> {
        self.core
            .runtime()
            .store()
            .load_messages(&self.session)
            .unwrap()
    }
}

fn has_image(message: &athena_llm::conversation::message::Message) -> bool {
    message.content.iter().any(|c| {
        matches!(
            c,
            athena_llm::conversation::message::MessageContent::Image(_)
        )
    })
}

/// CP8.4's Retry on a user message: refused while a turn runs and for a row that holds no typed
/// prompt (nothing changes), then every row after the prompt is deleted and the prompt (with its
/// image) runs again as a new turn; the store holds exactly the kept rows and the new turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_drops_everything_after_the_prompt_and_sends_it_again_with_its_image() {
    use base64::Engine as _;
    let mut f = fixture().await;
    let image = f._work.path().join("shot.png");
    std::fs::write(
        &image,
        base64::engine::general_purpose::STANDARD
            .decode(PNG_1X1)
            .unwrap(),
    )
    .unwrap();
    f.submit(SubmitTurn {
        images: vec![image.display().to_string()],
        ..prompt("first")
    })
    .await
    .unwrap();
    // The first reply is held: the turn runs, and a retry is refused without a cut.
    assert_eq!(f.retry(1).await, Err(SubmitError::Busy));
    f.release.take();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    for text in ["second", "third"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    let before = f.stored();
    assert_eq!(before.len(), 6, "three prompts and three replies");
    assert!(has_image(&before[0]));
    // Row 2 is a reply: not a prompt, nothing changes.
    assert!(matches!(f.retry(2).await, Err(SubmitError::Invalid(_))));
    assert_eq!(f.stored().len(), 6);

    // Retry the first prompt: the two later turns and its own reply go, the prompt runs again.
    assert!(matches!(f.retry(1).await, Ok(Submitted::Started { .. })));
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(texts(&events), "reply-3");
    let after = f.stored();
    assert_eq!(after.len(), 2, "the prompt and its new reply: {after:?}");
    assert_eq!(
        athena_tools::references::typed_text(&after[0]),
        Some("first"),
        "what was typed, without the first send's attachment note"
    );
    assert_eq!(
        after[0].as_concat_text().matches("[Attached image").count(),
        1,
        "one note for the one image"
    );
    assert!(has_image(&after[0]), "the image went with the prompt again");
    assert!(
        after[1]
            .content
            .iter()
            .any(|c| matches!(c, athena_llm::conversation::message::MessageContent::Text(t) if t.text == "reply-3"))
    );
    // Nothing else was kept: no row of the dropped turns is left.
    let all: String = after.iter().map(|m| format!("{:?}", m.content)).collect();
    assert!(!all.contains("second") && !all.contains("third") && !all.contains("reply-0"));
}

/// Hooks whose provider is there for the first question only: the retry's own check passes, and
/// the submit after its cut is refused (as a used-up daily quota or another window's turn would
/// refuse it).
struct ProviderGoesAway {
    inner: Arc<NoHooks>,
    asked: AtomicUsize,
}

impl TurnHooks for ProviderGoesAway {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let mut settings = self.inner.settings(record);
        if self.asked.fetch_add(1, Ordering::SeqCst) > 0 {
            settings.provider = None;
        }
        settings
    }

    fn options(&self, session_id: &str) -> TurnOptions {
        self.inner.options(session_id)
    }
}

/// A retry whose turn cannot start after the cut: the conversation is put back whole (the prompt
/// and every later turn), so nothing the user had is lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_refused_after_its_cut_puts_the_conversation_back() {
    let mut f = fixture().await;
    f.release.take();
    for text in ["first", "second"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    let before = f.stored();
    assert_eq!(before.len(), 4);
    let hooks: Arc<dyn TurnHooks> = Arc::new(ProviderGoesAway {
        inner: f.hooks.clone(),
        asked: AtomicUsize::new(0),
    });
    let (core, id) = (f.core.clone(), f.session.clone());
    let refused = tokio::task::spawn_blocking(move || {
        core.retry_prompt(&id, 1, RetryShown::default(), hooks)
    })
    .await
    .unwrap();
    assert!(
        matches!(refused, Err(SubmitError::Failed(_))),
        "{refused:?}"
    );
    let after = f.stored();
    assert_eq!(
        after
            .iter()
            .map(|m| (m.id.clone(), m.as_concat_text()))
            .collect::<Vec<_>>(),
        before
            .iter()
            .map(|m| (m.id.clone(), m.as_concat_text()))
            .collect::<Vec<_>>(),
        "the store holds every row again"
    );
    // The runtime reads it back too: the next turn continues the whole conversation.
    assert_eq!(f.core.runtime().messages(&f.session).unwrap().len(), 4);
    f.submit(prompt("third")).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(f.stored().len(), 6);
}

/// The same with a compaction in the way: the cut takes its summary with it, which brings the
/// summarized turns back under other rows, and the refused start still puts back all of it, the
/// summary too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_retry_of_a_compacted_thread_puts_the_conversation_back() {
    let mut f = fixture().await;
    f.release.take();
    four_turns(&mut f).await;
    f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let before = f.stored();
    let visible = |messages: &[athena_llm::conversation::message::Message]| -> Vec<bool> {
        messages.iter().map(|m| m.is_agent_visible()).collect()
    };
    // The first row the compaction hid, and the last prompt, after the summary.
    let last = before
        .iter()
        .rposition(|m| m.as_concat_text() == "fourth")
        .unwrap();
    for row in [5, last + 1] {
        let hooks: Arc<dyn TurnHooks> = Arc::new(ProviderGoesAway {
            inner: f.hooks.clone(),
            asked: AtomicUsize::new(0),
        });
        let (core, id) = (f.core.clone(), f.session.clone());
        let refused = tokio::task::spawn_blocking(move || {
            core.retry_prompt(&id, row, RetryShown::default(), hooks)
        })
        .await
        .unwrap();
        assert!(
            matches!(refused, Err(SubmitError::Failed(_))),
            "{refused:?}"
        );
        assert_eq!(ids(&f.stored()), ids(&before), "row {row}");
        assert_eq!(visible(&f.stored()), visible(&before), "row {row}");
    }
}

/// The app closed after a retry's cut that took a compaction with it: what the cut left is not the
/// beginning of what there was, and the next start still knows it and puts everything back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_through_a_compaction_is_taken_back_at_the_next_start() {
    let mut f = fixture().await;
    f.release.take();
    four_turns(&mut f).await;
    f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let before = f.stored();
    for keep in [0, 4] {
        let mut cut = f.core.begin_cut(&f.session, before.clone(), keep).unwrap();
        f.core.make_cut(&f.session, &mut cut).unwrap();
        assert!(f.stored().len() < before.len());
        drop(cut);
        f.core.finish_cuts();
        assert_eq!(ids(&f.stored()), ids(&before), "keep {keep}");
    }
    // Only the messages that were set aside may go.
    let mut other = before.clone();
    other.pop();
    let mut cut = f.core.begin_cut(&f.session, other, 0).unwrap();
    let refused = f.core.make_cut(&f.session, &mut cut);
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    cut.drop_unused();
    assert_eq!(ids(&f.stored()), ids(&before));
}

/// A prompt with a picture is stored by its turn, once the picture is prepared. One that cannot
/// be leaves no prompt, and the cut made for it is undone when the turn ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_ends_before_its_prompt_is_stored_puts_the_conversation_back() {
    let mut f = fixture().await;
    f.release.take();
    for text in ["first", "second"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    let before = ids(&f.stored());
    f.submit(SubmitTurn {
        image_data: vec![b"no picture".to_vec()],
        truncate: Some(Truncate::BeforeRow(1)),
        ..prompt("in other words")
    })
    .await
    .unwrap();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let end = events
        .iter()
        .find_map(|e| match e {
            CoreEvent::TurnEnded { end, .. } => Some(end.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(end.outcome, Outcome::Error);
    assert!(end.restored);
    assert!(end.persisted.user_row_ids.is_empty(), "{:?}", end.persisted);
    assert_eq!(ids(&f.stored()), before);
    // The next one goes on from there.
    f.submit(prompt("third")).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(f.stored().len(), 6);
}

/// A row that no longer holds the prompt the front end shows (a compaction inserted rows before it,
/// another window cut the thread) is refused, and nothing is deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_of_a_row_that_holds_another_prompt_deletes_nothing() {
    let mut f = fixture().await;
    f.release.take();
    for text in ["first", "second"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks.clone());
    let retry = move |row: usize, shown: &'static str| {
        let (core, id, hooks) = (core.clone(), id.clone(), hooks.clone());
        tokio::task::spawn_blocking(move || {
            let shown = RetryShown {
                message_id: None,
                text: Some(shown),
            };
            core.retry_prompt(&id, row, shown, hooks)
        })
    };
    // Row 3 holds "second"; the front end believes it is "first".
    let refused = retry(3, "first").await.unwrap();
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    assert_eq!(f.stored().len(), 4, "nothing deleted");
    // The right text goes ahead.
    assert!(matches!(
        retry(3, "second").await.unwrap(),
        Ok(Submitted::Started { .. })
    ));
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(f.stored().len(), 4);
}

/// The stored ids of the messages, in order.
fn ids(messages: &[athena_llm::conversation::message::Message]) -> Vec<Option<String>> {
    messages.iter().map(|m| m.id.clone()).collect()
}

impl Fixture {
    /// Retry with what a window that read the thread holds: the row, its message's id and text.
    async fn retry_shown(
        &self,
        row: usize,
        message_id: Option<String>,
        text: &str,
    ) -> Result<Submitted, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        let text = text.to_string();
        tokio::task::spawn_blocking(move || {
            let shown = RetryShown {
                message_id: message_id.as_deref(),
                text: Some(&text),
            };
            core.retry_prompt(&id, row, shown, hooks)
        })
        .await
        .unwrap()
    }
}

/// Another window cut the thread and sent the same words again: the text is the same, the message
/// is not, and a retry from the old row would cut somewhere the window never showed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_of_a_thread_cut_in_another_window_deletes_nothing() {
    let mut f = fixture().await;
    f.release.take();
    for text in ["first", "again"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    // What this window read: "again" at row 3.
    let shown = f.stored()[2].id.clone();
    // The other window: everything from row 1 goes and "again" is sent twice.
    f.submit(SubmitTurn {
        truncate: Some(Truncate::BeforeRow(1)),
        ..prompt("again")
    })
    .await
    .unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    f.submit(prompt("again")).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let before = ids(&f.stored());
    let refused = f.retry_shown(3, shown, "again").await;
    assert!(
        matches!(&refused, Err(SubmitError::Invalid(why)) if why.contains("changed since")),
        "{refused:?}"
    );
    assert_eq!(ids(&f.stored()), before, "nothing deleted");
    // The message that is there now is retried.
    let now = f.stored()[2].id.clone();
    assert!(matches!(
        f.retry_shown(3, now, "again").await,
        Ok(Submitted::Started { .. })
    ));
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
}

/// The sentence of the refusal is one sentence (it had a run of stray spaces in it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_retry_says_why_in_one_line() {
    let mut f = fixture().await;
    f.release.take();
    f.submit(prompt("first")).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let Err(SubmitError::Invalid(why)) = f.retry_shown(1, None, "another").await else {
        panic!("not refused");
    };
    assert_eq!(
        why,
        "This thread changed since it was shown (compacted, or changed in another window): \
         nothing was deleted. Open it again, then retry."
    );
    assert!(!why.contains("  "), "{why}");
}

/// A compaction inserted its summary before the tail: the row the window showed holds something
/// else now, and nothing is deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_of_a_compacted_thread_deletes_nothing() {
    let mut f = fixture().await;
    f.release.take();
    four_turns(&mut f).await;
    // What the window read: the fourth prompt at row 7.
    let stored = f.stored();
    assert_eq!(stored[6].as_concat_text(), "fourth");
    let shown = stored[6].id.clone();
    f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let before = ids(&f.stored());
    assert_ne!(before[6], shown, "the summary moved the rows");
    let refused = f.retry_shown(7, shown, "fourth").await;
    assert!(
        matches!(refused, Err(SubmitError::Invalid(_))),
        "{refused:?}"
    );
    assert_eq!(ids(&f.stored()), before, "nothing deleted");
}

/// A prompt a compaction hid from the model is still the message its row shows: the row did not
/// move, so Retry cuts where the window shows it. The summary goes with the cut, and what is kept
/// is the model's again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_of_a_prompt_the_summary_covers_gives_the_kept_turns_back() {
    let mut f = fixture().await;
    f.release.take();
    four_turns(&mut f).await;
    let shown = f.stored();
    f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    // The third prompt (row 5) is summarized, and still at its row.
    let compacted = f.stored();
    assert_eq!(compacted[4].id, shown[4].id);
    assert!(compacted[4].is_user_visible() && !compacted[4].is_agent_visible());
    let text = shown[4].as_concat_text();
    let retried = f.retry_shown(5, shown[4].id.clone(), &text).await;
    assert!(
        matches!(retried, Ok(Submitted::Started { .. })),
        "{retried:?}"
    );
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let after = f.stored();
    assert_eq!(
        ids(&after[..4]),
        ids(&shown[..4]),
        "the turns before it stay"
    );
    assert_eq!(after.len(), 6, "{after:?}");
    assert_eq!(after[4].as_concat_text(), text);
    assert!(
        after
            .iter()
            .all(|m| m.is_user_visible() && m.is_agent_visible())
    );
}

impl Fixture {
    /// `/compact` on a blocking thread, as a front end must.
    async fn compact(&self, focus: Option<&str>) -> Result<String, SubmitError> {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks.clone());
        let focus = focus.map(str::to_string);
        tokio::task::spawn_blocking(move || core.compact_session(&id, focus, hooks))
            .await
            .unwrap()
    }
}

fn statuses(events: &[CoreEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Status { kind, text, .. } => Some((kind.clone(), text.clone())),
            _ => None,
        })
        .collect()
}

/// `/compact` runs as a turn of its own: started and ended under its admission, its status lines,
/// the conversation summarized in the store, the session settled after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_summarizes_the_conversation_as_a_turn_of_its_own() {
    let mut f = fixture().await;
    f.release.take();
    // A prompt too long for the kept tail (and past the protected opening) is summarized.
    let long = format!("third {}", "x".repeat(40_000));
    for text in ["first", "second", long.as_str(), "fourth"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
    let shown_before = transcript::entries(&f.stored()).len();
    let admission = f.compact(Some("the parser")).await.unwrap();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let started: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::TurnStarted { admission_id, .. } => Some(admission_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(started, [admission.as_str()]);
    assert_eq!(
        ended(&events),
        [(Outcome::Complete, admission.clone())],
        "{events:?}"
    );
    let kinds: Vec<String> = statuses(&events).into_iter().map(|(k, _)| k).collect();
    assert_eq!(kinds, ["compacting", "compacted"], "{events:?}");
    let (_, done) = statuses(&events).pop().unwrap();
    assert!(!done.contains("continuing"), "{done}");
    // The context meter reads the size the summary left, not the request before it (the mock
    // reports 100 input tokens for every call).
    let after: usize = done
        .split("about ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("the status line names the size");
    let context = f.core.usage_snapshot(&f.session, None).context.unwrap();
    assert_eq!(context.used, after.min(context.max), "{context:?}");
    assert_ne!(context.used, 100);
    // It names no rows: nothing in it is a prompt or a reply.
    let end = events
        .iter()
        .find_map(|e| match e {
            CoreEvent::TurnEnded { end, .. } => Some(end),
            _ => None,
        })
        .unwrap();
    assert!(end.persisted.row_ids.is_empty());
    assert!(end.persisted.final_assistant_row_id.is_none());
    // The store holds the summary, and the chat the user sees is all still there.
    let stored = f.stored();
    assert!(
        stored.iter().any(athena_runtime::compress::is_handoff),
        "no summary stored"
    );
    assert!(transcript::entries(&stored).len() >= shown_before);
    // The thread's history shows the compaction as a lasting divider (CP10.4): the marker the
    // compression stored, with the sizes it went between, after the last turn (`/compact` puts it
    // at the end). No table of its own: the store already holds it.
    let entries = transcript::entries(&stored);
    let markers: Vec<transcript::Compaction> = entries
        .iter()
        .filter_map(|e| match e {
            transcript::Entry::Message(m) => m.compaction,
            transcript::Entry::Tool(_) | transcript::Entry::Background(_) => None,
        })
        .collect();
    assert_eq!(markers.len(), 1, "{entries:?}");
    assert!(
        markers[0].tokens_after > 0 && markers[0].tokens_after < markers[0].tokens_before,
        "{markers:?}"
    );
    assert!(matches!(
        entries.last(),
        Some(transcript::Entry::Message(m)) if m.compaction.is_some()
    ));
    // The navigator's index still names every prompt, by the rows the history shows.
    let index = f.core.user_messages(&f.session).unwrap();
    let words: Vec<&str> = index
        .iter()
        .map(|m| m.text.split(' ').next().unwrap_or_default())
        .collect();
    assert_eq!(words, ["first", "second", "third", "fourth"]);
    let shown: Vec<usize> = entries
        .iter()
        .filter_map(|e| match e {
            transcript::Entry::Message(m) if m.speaker == transcript::Speaker::User => {
                Some(m.row_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(index.iter().map(|m| m.row).collect::<Vec<_>>(), shown);
    // Find in the thread (CP10.7) reads the whole store: the prompts before the compaction are
    // found where the history shows them, the summary (shown as the divider, no text) is not.
    let found = f.core.find_in_thread(&f.session, "FOURTH", false).unwrap();
    assert_eq!(found.hits.len(), 1, "{found:?}");
    assert_eq!(found.hits[0].turn_row, Some(shown[3]));
    assert_eq!(found.hits[0].reply, None);
    let summary = entries
        .iter()
        .find_map(|e| match e {
            transcript::Entry::Message(m) if m.compaction.is_some() => Some(m.text.clone()),
            _ => None,
        })
        .unwrap();
    let words: String = summary.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    assert!(!words.is_empty());
    assert!(
        f.core.find_in_thread(&f.session, &words, true).unwrap().hits.is_empty(),
        "the summary {words:?} is not searched"
    );
    assert!(!f.core.is_live(&f.session));
    assert!(!f.core.runtime().is_running(&f.session));
    // The next prompt runs as usual.
    f.submit(prompt("fifth")).await.unwrap();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(ended(&events).len(), 1);
    assert_eq!(ended(&events)[0].0, Outcome::Complete);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_is_refused_while_a_turn_runs_and_changes_nothing() {
    // The first reply is held: the turn runs until it is stopped.
    let mut f = fixture().await;
    f.submit(prompt("first")).await.unwrap();
    assert_eq!(f.compact(None).await, Err(SubmitError::Busy));
    assert!(f.core.queue(&f.session).is_empty(), "nothing was queued");
    assert!(f.core.stop(&f.session));
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    // Only the turn ended; no compaction ran.
    assert_eq!(ended(&events).len(), 1);
    assert!(statuses(&events).is_empty(), "{events:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_with_nothing_to_summarize_ends_failed_and_settles() {
    let mut f = fixture().await;
    f.release.take();
    f.submit(prompt("only")).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let before = f.stored().len();
    let admission = f.compact(None).await.unwrap();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(ended(&events), [(Outcome::Error, admission)]);
    let error = events.iter().find_map(|e| match e {
        CoreEvent::TurnEnded { end, .. } => end.error.clone(),
        _ => None,
    });
    assert_eq!(error.as_deref(), Some("Nothing to compress yet."));
    assert_eq!(f.stored().len(), before, "nothing changed");
    assert!(!f.core.is_live(&f.session));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_without_a_provider_is_refused() {
    let f = fixture().await;
    let (core, id) = (f.core.clone(), f.session.clone());
    let hooks = Arc::new(NoHooks {
        provider: None,
        options: Default::default(),
    });
    let refused = tokio::task::spawn_blocking(move || core.compact_session(&id, None, hooks))
        .await
        .unwrap();
    assert!(
        matches!(refused, Err(SubmitError::Failed(_))),
        "{refused:?}"
    );
    assert!(!f.core.is_live(&f.session));
    // An unknown session is refused too.
    let (core, hooks) = (f.core.clone(), f.hooks.clone());
    let unknown = tokio::task::spawn_blocking(move || core.compact_session("nope", None, hooks))
        .await
        .unwrap();
    assert!(
        matches!(unknown, Err(SubmitError::Invalid(_))),
        "{unknown:?}"
    );
}

/// Four turns, so the next model request is a compaction's summary (the fixture holds it).
async fn four_turns(f: &mut Fixture) {
    let long = format!("third {}", "x".repeat(40_000));
    for text in ["first", "second", long.as_str(), "fourth"] {
        f.submit(prompt(text)).await.unwrap();
        f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    }
}

/// Stop during a compaction: it ends interrupted, the stored conversation is as it was, and the
/// session is settled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_a_compaction_leaves_the_conversation_as_it_was() {
    let mut f = fixture_holding(4).await;
    four_turns(&mut f).await;
    let before: Vec<Option<String>> = f.stored().iter().map(|m| m.id.clone()).collect();
    let admission = f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Status { kind, .. } if kind == "compacting"))
        .await;
    assert!(f.core.is_live(&f.session) && f.core.runtime().is_running(&f.session));
    assert!(f.core.stop(&f.session));
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    assert_eq!(ended(&events), [(Outcome::Interrupted, admission)]);
    let after: Vec<Option<String>> = f.stored().iter().map(|m| m.id.clone()).collect();
    assert_eq!(before, after, "the store is unchanged");
    assert!(!f.stored().iter().any(athena_runtime::compress::is_handoff));
    assert!(!f.core.is_live(&f.session));
    assert!(!f.core.runtime().is_running(&f.session));
}

/// A prompt sent while a compaction runs waits behind it and runs after it; one `Idle` ends both.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_sent_during_a_compaction_queues_and_runs_after_it() {
    let mut f = fixture_holding(4).await;
    four_turns(&mut f).await;
    let compaction = f.compact(None).await.unwrap();
    f.until(|e| matches!(e, CoreEvent::Status { kind, .. } if kind == "compacting"))
        .await;
    let Submitted::Queued { admission_id } = f.submit(prompt("fifth")).await.unwrap() else {
        panic!("not queued behind the compaction");
    };
    // The summary request goes now.
    f.release.take();
    let events = f.until(|e| matches!(e, CoreEvent::Idle { .. })).await;
    let started: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::TurnStarted { admission_id, .. } => Some(admission_id.as_str()),
            _ => None,
        })
        .collect();
    // The compaction's own start went by before the prompt was sent.
    assert_eq!(started, [admission_id.as_str()]);
    assert_eq!(
        ended(&events),
        [
            (Outcome::Complete, compaction),
            (Outcome::Complete, admission_id)
        ]
    );
    // The prompt ran on the summarized conversation and the thread settled once.
    assert!(f.stored().iter().any(athena_runtime::compress::is_handoff));
    assert_eq!(f.stored().last().unwrap().as_concat_text(), "reply-5");
    let more = tokio::time::timeout(Duration::from_millis(300), f.events.recv()).await;
    assert!(more.is_err(), "a second Idle or event: {more:?}");
    assert!(!f.core.is_live(&f.session));
}

/// Asks for `skill_view` once, then answers in words.
struct ViewsASkill {
    count: AtomicUsize,
}

impl Respond for ViewsASkill {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        let delta = if n == 0 {
            json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                "function": {"name": "skill_view", "arguments": "{\"name\": \"tidy\"}"}}]})
        } else {
            json!({"role": "assistant", "content": "done"})
        };
        let finish = if n == 0 { "tool_calls" } else { "stop" };
        let chunk = json!({"id": format!("v{n}"), "object": "chat.completion.chunk",
            "model": "mock",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        ResponseTemplate::new(200).set_body_raw(
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            "text/event-stream",
        )
    }
}

/// CP11.12: a skill the user named and one the agent reads are each an event of the turn, and the
/// thread's list is read back from what is stored, so it is there after a restart too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_skills_a_turn_loads_are_events_and_are_still_listed_after_a_restart() {
    use crate::loaded::{LoadedBy, LoadedSkill};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ViewsASkill {
            count: AtomicUsize::new(0),
        })
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let work = athena_testdir::tempdir().unwrap();
    let config = || RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config(), tokio::runtime::Handle::current()).unwrap();
    for name in ["demo", "tidy"] {
        let skill = format!(
            "---\nname: {name}\ndescription: A {name} skill.\n---\n\n# {name}\n\nDo the {name}.\n"
        );
        let created = core.runtime().skills().manage_tool(
            &json!({"operations": [{"action": "create", "name": name, "content": skill}]}),
        );
        assert_eq!(created["success"], true, "{created}");
    }
    // Only what is asked for: the index attaches nothing by itself.
    let mut knobs = core.runtime().budget();
    knobs.skills_preload = 0;
    core.runtime().set_budget(knobs);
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
            title: Some("Skills".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let mut events = core.subscribe();
    let hooks = Arc::new(NoHooks {
        provider: Some(provider),
        options: Default::default(),
    });
    // As the composer sends a chip: the text with the skill loaded under it.
    let typed = core
        .skill_prompt("please /demo this", &["demo".to_string()])
        .unwrap();
    let (at, id) = (core.clone(), record.id.clone());
    tokio::task::spawn_blocking(move || at.submit(&id, prompt(&typed), hooks))
        .await
        .unwrap()
        .unwrap();
    let mut loaded = Vec::new();
    tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(event) = events.recv().await {
            match event {
                CoreEvent::SkillsLoaded { skills, .. } => loaded.extend(skills),
                CoreEvent::TurnEnded { .. } => break,
                _ => {}
            }
        }
    })
    .await
    .expect("the turn ends");
    let skill = |name: &str, by: LoadedBy| LoadedSkill {
        name: name.into(),
        by,
    };
    assert_eq!(
        loaded,
        [
            skill("demo", LoadedBy::User),
            skill("tidy", LoadedBy::Agent)
        ]
    );
    let listed = |core: &Core| -> Vec<(String, Vec<LoadedBy>)> {
        core.loaded_skills(&record.id)
            .unwrap()
            .into_iter()
            .map(|s| (s.name, s.by))
            .collect()
    };
    let expected = vec![
        ("demo".to_string(), vec![LoadedBy::User]),
        ("tidy".to_string(), vec![LoadedBy::Agent]),
    ];
    assert_eq!(listed(&core), expected);
    // A click on a loaded name reads the skill, also one of the thread's repository.
    let walrus = work.path().join(".agents").join("skills").join("walrus");
    std::fs::create_dir_all(&walrus).unwrap();
    std::fs::create_dir_all(work.path().join(".git")).unwrap();
    std::fs::write(work.path().join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(
        walrus.join("SKILL.md"),
        "---\nname: walrus\ndescription: A walrus skill.\n---\n\n# Walrus\n",
    )
    .unwrap();
    let read = core.skill_document(Some(&record.id), "walrus").unwrap();
    assert!(read.content.contains("# Walrus"));
    assert!(core.skill_document(None, "walrus").is_err());
    drop(core);
    let reopened = Core::new(config(), tokio::runtime::Handle::current()).unwrap();
    assert_eq!(listed(&reopened), expected);
}
