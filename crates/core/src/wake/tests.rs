//! An idle agent woken by its background work (CP11.25), over a real core and a mock provider with
//! scripted answers. A job waits for a file ([`Fixture::release`]), so each test says when it ends.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use athena_runtime::background::WAKES_IN_A_ROW;
use athena_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use athena_store::SessionRecord;
use athena_tools::background_results::{FinishedJob, JobKind};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::transcript::Entry;
use crate::turns::{Outcome, RetryShown, SubmitError, SubmitTurn, Submitted, TurnSettings};
use crate::{NewSession, TurnEnd};

mod again;
mod one_call;

/// One scripted answer of the agent (or, with `delegate` as the purpose, of its subagents).
enum Say {
    Text(&'static str),
    /// A call: its id, the tool, the arguments.
    Call(&'static str, &'static str, Value),
    /// The words, a second late.
    Late(&'static str),
    /// A refusal, a second late.
    Fail,
}

struct Script {
    agent: Mutex<VecDeque<Say>>,
    child: Mutex<VecDeque<Say>>,
    /// What the agent says once its script is over: the next background job, and that it runs.
    endless: bool,
    bodies: Arc<Mutex<Vec<Value>>>,
}

fn sse(n: usize, delta: Value, finish: &str) -> ResponseTemplate {
    let chunk = json!({"id": format!("r{n}"), "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    ResponseTemplate::new(200).set_body_raw(
        format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        "text/event-stream",
    )
}

impl Respond for Script {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let purpose = request.headers.get("x-athena-purpose");
        let child = purpose.is_some_and(|p| p == "delegate");
        let mut bodies = self.bodies.lock().unwrap();
        let n = bodies.len();
        bodies.push(json!({"child": child, "messages": body["messages"]}));
        let next = if child { &self.child } else { &self.agent };
        let next = next.lock().unwrap().pop_front();
        let words = |text: &str| sse(n, json!({"role": "assistant", "content": text}), "stop");
        let call = |id: String, name: &str, args: &Value| {
            let function = json!({"name": name, "arguments": args.to_string()});
            let calls = json!([{"index": 0, "id": id, "type": "function", "function": function}]);
            sse(
                n,
                json!({"role": "assistant", "tool_calls": calls}),
                "tool_calls",
            )
        };
        match next {
            Some(Say::Text(text)) => words(text),
            Some(Say::Late(text)) => words(text).set_delay(Duration::from_secs(1)),
            Some(Say::Call(id, name, args)) => call(id.to_string(), name, &args),
            Some(Say::Fail) => ResponseTemplate::new(400)
                .set_body_json(json!({"error": "no"}))
                .set_delay(Duration::from_secs(1)),
            None if self.endless => {
                let last = body["messages"].as_array().and_then(|m| m.last().cloned());
                match last.is_some_and(|last| last["role"] == "tool") {
                    true => words("It runs."),
                    false => call(format!("n{n}"), "terminal", &job("true")),
                }
            }
            None => words("Nothing."),
        }
    }
}

/// The arguments that run `command` in the background and tell the agent of its end.
fn job(command: &str) -> Value {
    json!({"command": command, "background": true, "notify": true})
}

/// A command that ends when the file `gate` is there.
fn until(gate: &str) -> String {
    format!("until [ -f {gate} ]; do sleep 0.05; done; echo {gate} is built")
}

fn build(id: &'static str, gate: &str) -> Say {
    Say::Call(id, "terminal", job(&until(gate)))
}

fn delegate(id: &'static str) -> Say {
    let args = json!({"tasks": [{"goal": "look"}], "background": true});
    Say::Call(id, "delegate_task", args)
}

/// Holds the next start of a turn just before the turn is to run.
struct Gate {
    reached: std::sync::mpsc::Sender<()>,
    go: std::sync::mpsc::Receiver<()>,
}

type Slow = Arc<Mutex<Option<Gate>>>;

/// Sets a gate: what tells that a start has reached it, and what lets it go on.
fn hold_next(slow: &Slow) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (reached, was_reached) = std::sync::mpsc::channel();
    let (let_go, go) = std::sync::mpsc::channel();
    *slow.lock().unwrap() = Some(Gate { reached, go });
    (was_reached, let_go)
}

/// Waits for a start to reach its gate.
async fn reaches(gate: std::sync::mpsc::Receiver<()>) {
    let wait = move || gate.recv_timeout(Duration::from_secs(30));
    tokio::task::spawn_blocking(wait).await.unwrap().unwrap();
}

/// The app's hooks, as far as a turn needs them.
struct Hooks(Arc<Core>, ProviderConfig, Slow);

impl TurnHooks for Hooks {
    fn settings(&self, _record: &SessionRecord) -> TurnSettings {
        TurnSettings {
            provider: Some(self.1.clone()),
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, session: &str) -> TurnOptions {
        TurnOptions {
            background_subagents: true,
            ..self.0.turn_options(session)
        }
    }

    fn starting(&self, _record: &SessionRecord) {
        let gate = self.2.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.reached.send(()).unwrap();
            gate.go.recv_timeout(Duration::from_secs(30)).unwrap();
        }
    }
}

struct Fixture {
    core: Arc<Core>,
    provider: ProviderConfig,
    events: UnboundedReceiver<CoreEvent>,
    session: String,
    bodies: Arc<Mutex<Vec<Value>>>,
    /// The starts of the turns nobody typed ([`hold_next`]).
    slow_wakes: Slow,
    _server: MockServer,
    work: athena_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

/// Whether the commands of these tests can run.
fn has_git_bash() -> bool {
    let shell = athena_tools::detect_shell();
    matches!(shell, athena_tools::ShellKind::GitBash(_))
}

async fn fixture(agent: Vec<Say>, child: Vec<Say>, endless: bool) -> Fixture {
    let server = MockServer::start().await;
    let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Script {
            agent: Mutex::new(agent.into()),
            child: Mutex::new(child.into()),
            endless,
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
            model: "m".into(),
            cwd: work.path().to_path_buf(),
            title: Some("t".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let events = core.subscribe();
    let slow_wakes = Slow::default();
    let of_wakes = (provider.clone(), slow_wakes.clone());
    core.wake_with(Arc::new(move |core| {
        Arc::new(Hooks(core, of_wakes.0.clone(), of_wakes.1.clone()))
    }));
    Fixture {
        core,
        provider,
        events,
        session: record.id,
        bodies,
        slow_wakes,
        _server: server,
        work,
        _data: data,
    }
}

impl Fixture {
    fn hooks(&self) -> Arc<Hooks> {
        self.slow_hooks(Slow::default())
    }

    fn slow_hooks(&self, slow: Slow) -> Arc<Hooks> {
        Arc::new(Hooks(self.core.clone(), self.provider.clone(), slow))
    }

    /// How many messages the user typed the stored conversation has.
    fn typed(&self) -> usize {
        let stored = self.core.runtime().messages(&self.session).unwrap();
        let typed = |m: &&_| crate::transcript::is_typed(m);
        stored.iter().filter(typed).count()
    }

    async fn submit(&self, text: &str) {
        let (core, id, hooks) = (self.core.clone(), self.session.clone(), self.hooks());
        let turn = SubmitTurn {
            text: text.into(),
            ..SubmitTurn::default()
        };
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
            .unwrap();
    }

    async fn say(&mut self, text: &str) -> Vec<CoreEvent> {
        self.submit(text).await;
        self.idle().await
    }

    fn release(&self, gate: &str) {
        std::fs::write(self.work.path().join(gate), "").unwrap();
    }

    async fn until(&mut self, done: impl Fn(&CoreEvent) -> bool) -> Vec<CoreEvent> {
        let mut seen = Vec::new();
        let wait = async {
            while let Some(event) = self.events.recv().await {
                let last = done(&event);
                seen.push(event);
                if last {
                    break;
                }
            }
        };
        let waited = tokio::time::timeout(Duration::from_secs(30), wait).await;
        assert!(waited.is_ok(), "timed out; saw {seen:?}");
        seen
    }

    async fn idle(&mut self) -> Vec<CoreEvent> {
        self.until(|e| matches!(e, CoreEvent::Idle { .. })).await
    }

    /// Long enough for a wake that must not come, then what came.
    async fn quiet(&mut self) -> Vec<CoreEvent> {
        tokio::time::sleep(GATHER + Duration::from_millis(1500)).await;
        let mut seen = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            seen.push(event);
        }
        seen
    }

    async fn results_wait(&self, count: usize) {
        let waiting = athena_tools::background_results::BackgroundResults::new(
            self.core.data_dir(),
            &self.session,
        );
        for _ in 0..600 {
            if waiting.waiting().len() == count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{:?}", waiting.waiting());
    }

    /// The requests of the agent, not its subagents'.
    fn requests(&self) -> usize {
        let bodies = self.bodies.lock().unwrap();
        bodies.iter().filter(|b| b["child"] == false).count()
    }

    /// How often the stored conversation tells of each job.
    fn told(&self) -> Vec<FinishedJob> {
        let stored = self.core.runtime().messages(&self.session).unwrap();
        stored
            .iter()
            .filter_map(athena_runtime::background::jobs)
            .flatten()
            .collect()
    }
}

fn turns_started(events: &[CoreEvent]) -> usize {
    let started = |e: &&CoreEvent| matches!(e, CoreEvent::TurnStarted { .. });
    events.iter().filter(started).count()
}

/// The jobs of each delivery, and whether it started a turn.
fn delivered(events: &[CoreEvent]) -> Vec<(usize, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::BackgroundDelivered {
                jobs, starts_turn, ..
            } => Some((jobs.len(), *starts_turn)),
            _ => None,
        })
        .collect()
}

fn end_of(events: &[CoreEvent]) -> &TurnEnd {
    let end = events.iter().rev().find_map(|e| match e {
        CoreEvent::TurnEnded { end, .. } => Some(end),
        _ => None,
    });
    end.expect("a turn ended")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jobs_that_end_together_wake_an_idle_agent_once() {
    if !has_git_bash() {
        return;
    }
    let script = vec![
        build("c1", "a"),
        build("c2", "a"),
        Say::Text("Both run."),
        Say::Text("Both are built."),
    ];
    let mut f = fixture(script, vec![], false).await;
    let typed = f.say("build both").await;
    assert_eq!(turns_started(&typed), 1);
    f.release("a");
    let events = f.idle().await;
    assert_eq!(turns_started(&events), 1);
    assert_eq!(delivered(&events), [(2, true)]);
    let end = end_of(&events);
    assert_eq!(
        (end.outcome, end.text.as_str()),
        (Outcome::Complete, "Both are built.")
    );
    // Its rows are the note and the reply, none of them typed.
    assert_eq!(end.persisted.row_ids.len(), 2);
    assert!(end.persisted.user_row_ids.is_empty());
    assert_eq!(
        end.persisted.final_assistant_row_id,
        end.persisted.row_ids.last().copied()
    );
    assert!(f.quiet().await.is_empty());
    assert_eq!((f.requests(), f.told().len()), (4, 2));
    f.core.runtime().store().shutdown().unwrap();
}

/// The job ends while the turn's last answer is written: the turn has no step left to tell it at.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_that_ends_as_the_turn_does_gets_a_turn_of_its_own() {
    if !has_git_bash() {
        return;
    }
    let script = vec![
        build("c1", "a"),
        Say::Late("It runs."),
        Say::Text("It is built."),
    ];
    let mut f = fixture(script, vec![], false).await;
    f.submit("build it").await;
    while f.requests() < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    f.release("a");
    f.results_wait(1).await;
    let first = f.idle().await;
    assert_eq!(end_of(&first).text, "It runs.");
    assert!(delivered(&first).is_empty());
    // The thread is not finished: its next turn is on its way.
    let due = Rest { turn_due: true, ..Rest::default() };
    assert_eq!(one_call::rests(&first), [due]);
    let second = f.idle().await;
    assert_eq!(delivered(&second), [(1, true)]);
    assert_eq!(end_of(&second).text, "It is built.");
    assert!(f.quiet().await.is_empty());
    assert_eq!(f.told().len(), 1);
    f.core.runtime().store().shutdown().unwrap();
}

/// A prompt sent as the agent is woken: one of them starts first, and the result is told once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_prompt_and_a_wake_at_once_tell_it_once() {
    if !has_git_bash() {
        return;
    }
    let script = vec![build("c1", "a"), Say::Text("It runs.")];
    let mut f = fixture(script, vec![], false).await;
    f.say("build it").await;
    f.release("a");
    f.results_wait(1).await;
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    let wake = tokio::task::spawn_blocking(move || core.wake(&id, hooks));
    f.submit("how is it?").await;
    wake.await.unwrap();
    let events = f.idle().await;
    let told: usize = delivered(&events).iter().map(|(jobs, _)| jobs).sum();
    assert_eq!(told, 1);
    assert!(delivered(&f.quiet().await).is_empty());
    assert_eq!(f.told().len(), 1);
    assert_eq!(f.typed(), 2, "the prompt was not lost");
    f.core.runtime().store().shutdown().unwrap();
}

/// A start can take seconds (the provider is asked about its model). A job that ends in that time
/// does not take the thread from the prompt, which would be refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_that_ends_while_a_prompt_is_starting_goes_with_the_prompt() {
    if !has_git_bash() {
        return;
    }
    let script = vec![build("c1", "a"), Say::Text("It runs."), Say::Text("Yes.")];
    let mut f = fixture(script, vec![], false).await;
    f.say("build it").await;
    let slow = Slow::default();
    let (reached, let_go) = hold_next(&slow);
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.slow_hooks(slow));
    let turn = SubmitTurn {
        text: "is it built?".into(),
        ..SubmitTurn::default()
    };
    let sent = tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks));
    reaches(reached).await;
    f.release("a");
    f.results_wait(1).await;
    assert_eq!(turns_started(&f.quiet().await), 0);
    let_go.send(()).unwrap();
    sent.await.unwrap().unwrap();
    let events = f.idle().await;
    assert_eq!(delivered(&events), [(1, false)]);
    assert_eq!(end_of(&events).text, "Yes.");
    assert_eq!(turns_started(&f.quiet().await), 0);
    assert_eq!((f.told().len(), f.typed()), (1, 2));
    f.core.runtime().store().shutdown().unwrap();
}

/// The other way round: a retry sent while a wake is starting must not cut the conversation the
/// woken turn is about to go on with. It is refused as under any running turn, and a prompt waits
/// behind that turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_sent_while_a_wake_is_starting_finds_its_turn_running() {
    if !has_git_bash() {
        return;
    }
    let script = vec![
        build("c1", "a"),
        Say::Text("It runs."),
        Say::Text("Fine."),
        Say::Late("It is built."),
        Say::Text("You are welcome."),
    ];
    let mut f = fixture(script, vec![], false).await;
    f.say("build it").await;
    f.say("how are you?").await;
    let before = f.core.runtime().messages(&f.session).unwrap();
    let second = before
        .iter()
        .rposition(|m| crate::transcript::is_typed(m))
        .unwrap();
    let (reached, let_go) = hold_next(&f.slow_wakes);
    f.release("a");
    reaches(reached).await;
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    let retry = tokio::task::spawn_blocking(move || {
        core.retry_prompt(&id, second + 1, RetryShown::default(), hooks)
    });
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    let turn = SubmitTurn {
        text: "thank you".into(),
        ..SubmitTurn::default()
    };
    let prompt = tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!retry.is_finished() && !prompt.is_finished());
    let now = f.core.runtime().messages(&f.session).unwrap();
    assert_eq!(now.len(), before.len(), "nothing was cut");
    let undone = f.core.rewind_to_row(&f.session, second + 1);
    assert!(matches!(undone, Err(crate::sessions::RewindError::Busy)));
    // Nor is the thread moved to another folder, which would leave this turn in the old one.
    let elsewhere = athena_testdir::tempdir().unwrap();
    let folder = elsewhere.path().to_path_buf();
    let moved = f.core.move_session(&f.session, folder).await;
    assert!(matches!(moved, Err(crate::workspace::MoveError::Busy)));
    let_go.send(()).unwrap();
    assert!(matches!(retry.await.unwrap(), Err(SubmitError::Busy)));
    let prompt = prompt.await.unwrap().unwrap();
    assert!(matches!(prompt, Submitted::Queued { .. }), "{prompt:?}");
    let events = f
        .until(|e| matches!(e, CoreEvent::TurnEnded { end, .. } if end.text == "You are welcome."))
        .await;
    assert_eq!(delivered(&events), [(1, true)]);
    assert_eq!((f.told().len(), f.typed()), (1, 3));
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switched_off_the_result_waits_for_the_next_message() {
    if !has_git_bash() {
        return;
    }
    let script = vec![build("c1", "a"), Say::Text("It runs."), Say::Text("Yes.")];
    let mut f = fixture(script, vec![], false).await;
    f.core.config().set_value(SETTING, json!(false));
    f.say("build it").await;
    f.release("a");
    f.results_wait(1).await;
    assert_eq!(turns_started(&f.quiet().await), 0);
    let events = f.say("is it built?").await;
    assert_eq!(delivered(&events), [(1, false)]);
    assert_eq!((f.requests(), f.told().len()), (3, 1));
    // The thread shows it in the turn of the message it went in with.
    let entries = crate::transcript::entries(&f.core.runtime().messages(&f.session).unwrap());
    let [
        ..,
        Entry::Message(typed),
        Entry::Background(told),
        Entry::Message(reply),
    ] = &entries[..]
    else {
        panic!("{entries:?}")
    };
    assert_eq!(
        (typed.text.as_str(), reply.text.as_str()),
        ("is it built?", "Yes.")
    );
    assert!(!told.starts_turn);
    let line = crate::transcript::background_line(&told.jobs[0]);
    assert!(
        line.starts_with("Background task finished: until [ -f a ]"),
        "{line}"
    );
    f.core.runtime().store().shutdown().unwrap();
}

/// The user stopped the turn: the thread is theirs to go on. So is a job they stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_stop_nothing_wakes_the_agent() {
    if !has_git_bash() {
        return;
    }
    let step = Say::Call("c3", "terminal", json!({"command": until("never")}));
    let script = vec![
        build("c1", "a"),
        build("c2", "never"),
        step,
        Say::Text("Fine."),
    ];
    let mut f = fixture(script, vec![], false).await;
    f.submit("build it").await;
    f.until(|e| matches!(e, CoreEvent::ToolStarted { tool_id, .. } if tool_id == "c3"))
        .await;
    assert!(f.core.stop(&f.session));
    assert_eq!(end_of(&f.idle().await).outcome, Outcome::Interrupted);
    f.release("a");
    f.results_wait(1).await;
    assert_eq!(turns_started(&f.quiet().await), 0);
    let events = f.say("go on").await;
    assert_eq!(delivered(&events), [(1, false)]);
    // The second one, stopped by hand while the agent is idle.
    assert_eq!(f.core.stop_processes(&f.session).await, 1);
    f.results_wait(1).await;
    assert_eq!(turns_started(&f.quiet().await), 0);
    f.core.runtime().store().shutdown().unwrap();
}

/// A failed turn keeps its error and its Retry in front, also when a job ended just before it did,
/// whose look comes after; a job that ends later is news.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_turn_is_not_followed_by_a_wake_but_a_later_end_is_one() {
    if !has_git_bash() {
        return;
    }
    let script = vec![
        build("c1", "a"),
        build("c2", "b"),
        Say::Fail,
        Say::Text("Both are built."),
    ];
    let mut f = fixture(script, vec![], false).await;
    f.submit("build both").await;
    while f.requests() < 3 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    f.release("a");
    f.results_wait(1).await;
    let events = f.idle().await;
    assert_eq!(end_of(&events).outcome, Outcome::Error);
    assert!(delivered(&events).is_empty());
    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    tokio::task::spawn_blocking(move || core.wake(&id, hooks))
        .await
        .unwrap();
    assert_eq!(turns_started(&f.quiet().await), 0);
    f.release("b");
    let events = f.idle().await;
    assert_eq!(delivered(&events), [(2, true)]);
    assert_eq!(f.told().len(), 2);
    f.core.runtime().store().shutdown().unwrap();
}

/// An agent that starts the next job in every turn it is woken for: it ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_never_stops_starting_jobs_is_stopped() {
    if !has_git_bash() {
        return;
    }
    let mut f = fixture(vec![], vec![], true).await;
    f.submit("keep going").await;
    let said = |e: &CoreEvent| matches!(e, CoreEvent::Status { kind, .. } if kind == STATUS_KIND);
    let events = f.until(said).await;
    assert!(turns_started(&events) <= 1 + WAKES_IN_A_ROW);
    let woken = delivered(&events).iter().filter(|(_, wake)| *wake).count();
    assert_eq!(woken, WAKES_IN_A_ROW);
    let requests = f.requests();
    assert_eq!(turns_started(&f.quiet().await), 0);
    assert_eq!(f.requests(), requests);
    // The user writes: it may again.
    let events = f.say("go on").await;
    assert!(!delivered(&events).is_empty());
    f.until(|e| {
        matches!(
            e,
            CoreEvent::BackgroundDelivered {
                starts_turn: true,
                ..
            }
        )
    })
    .await;
    f.core.config().set_value(SETTING, json!(false));
    f.idle().await;
    f.quiet().await;
    f.core.runtime().store().shutdown().unwrap();
}

/// Past the limit the thread says once that a result waits, however many more jobs end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn that_a_result_waits_is_said_once() {
    if !has_git_bash() {
        return;
    }
    const JOBS: [(&str, &str); WAKES_IN_A_ROW + 2] = [
        ("c1", "a"),
        ("c2", "b"),
        ("c3", "c"),
        ("c4", "d"),
        ("c5", "e"),
        ("c6", "f"),
        ("c7", "g"),
    ];
    let mut script: Vec<Say> = JOBS.iter().map(|(id, gate)| build(id, gate)).collect();
    script.push(Say::Text("All run."));
    let mut f = fixture(script, vec![], false).await;
    f.say("build them").await;
    for (_, gate) in &JOBS[..WAKES_IN_A_ROW] {
        f.release(gate);
        assert_eq!(delivered(&f.idle().await), [(1, true)]);
    }
    let waits = |events: &[CoreEvent]| {
        let said = |e: &&CoreEvent| matches!(e, CoreEvent::Status { kind, .. } if kind == STATUS_KIND);
        events.iter().filter(said).count()
    };
    f.release("f");
    f.results_wait(1).await;
    let events = f.quiet().await;
    assert_eq!((waits(&events), turns_started(&events)), (1, 0));
    let waiting = |waiting| Rest { waiting, ..Rest::default() };
    assert_eq!(one_call::rests(&events), [waiting(1)]);
    f.release("g");
    f.results_wait(2).await;
    let events = f.quiet().await;
    assert_eq!((waits(&events), turns_started(&events)), (0, 0));
    assert_eq!(one_call::rests(&events), [waiting(2)]);
    assert_eq!(delivered(&f.say("and?").await), [(2, false)]);
    assert_eq!(f.told().len(), JOBS.len());
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archived_thread_sleeps_on() {
    if !has_git_bash() {
        return;
    }
    let script = vec![build("c1", "a"), Say::Text("It runs.")];
    let mut f = fixture(script, vec![], false).await;
    f.say("build it").await;
    f.core.set_archived(&f.session, true).unwrap();
    f.release("a");
    f.results_wait(1).await;
    assert_eq!(turns_started(&f.quiet().await), 0);
    f.core.runtime().store().shutdown().unwrap();
}

/// CP12.2: a message to a subagent that waits for the user turns its request down, a question with
/// all that would have followed it, and is what it reads next. It keeps to its own requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_to_a_waiting_subagent_declines_and_redirects_it() {
    if !has_git_bash() {
        return;
    }
    let ask = json!({"questions": [{"question": "Which one?"}, {"question": "Why?"}]});
    let child = vec![
        Say::Call("k1", "clarify", ask),
        Say::Call("k2", "terminal", json!({"command": "rm -rf old"})),
        Say::Text("Left alone."),
    ];
    let mut f = fixture(vec![delegate("d1"), Say::Text("One looks.")], child, false).await;
    std::fs::create_dir(f.work.path().join("old")).unwrap();
    f.submit("look").await;
    for text in ["take the blue one", "keep old, list it instead"] {
        let asked = |e: &CoreEvent| {
            matches!(e, CoreEvent::ClarifyRequested { .. } | CoreEvent::ApprovalRequested { .. })
        };
        f.until(asked).await;
        let open = f.core.open_questions(&f.session);
        assert_eq!(open.len(), 1);
        let (id, prompts) = (open[0].asker.clone().unwrap().id, [open[0].prompt_id.clone()]);
        // Another's name, or no text: nothing is taken and nothing is declined.
        assert!(!f.core.redirect_subagent(&f.session, "sa-other", text, &prompts));
        assert!(!f.core.redirect_subagent("other", &id, text, &prompts));
        assert!(!f.core.redirect_subagent(&f.session, &id, "", &prompts));
        assert!(f.core.is_waiting(&f.session));
        assert!(f.core.redirect_subagent(&f.session, &id, text, &prompts));
        assert!(!f.core.answer_clarify(&prompts[0], "too late".into()));
    }
    f.results_wait(1).await;
    assert!(f.work.path().join("old").exists());
    let bodies = f.bodies.lock().unwrap().clone();
    let last = bodies.iter().rfind(|body| body["child"] == true).unwrap();
    let said: Vec<&str> = last["messages"].as_array().unwrap()[1..]
        .iter()
        .map(|m| m["content"].as_str().unwrap_or_default())
        .collect();
    let [_, _, closed, blue, _, denied, keep] = said[..] else {
        panic!("{said:?}");
    };
    assert!(closed.contains("closed the questions without answering"), "{closed}");
    assert!(blue.contains("\ntake the blue one\n"), "{blue}");
    assert!(denied.contains("User denied this command"), "{denied}");
    assert!(keep.contains("\nkeep old, list it instead\n"), "{keep}");
    f.core.runtime().store().shutdown().unwrap();
}

/// A background subagent asks after its turn is over, a Stop leaves its question open, and what it
/// came to wakes the agent. While it runs, the message that started it can't be sent again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_background_subagents_question_outlives_the_turn_and_its_result_wakes_the_agent() {
    let script = vec![
        delegate("d1"),
        Say::Text("One looks."),
        Say::Text("It is blue."),
    ];
    let ask = json!({"questions": [{"question": "Which one?"}]});
    let child = vec![Say::Call("k1", "clarify", ask), Say::Text("The blue one.")];
    let mut f = fixture(script, child, false).await;
    f.submit("look").await;
    let asked = |e: &CoreEvent| matches!(e, CoreEvent::ClarifyRequested { .. });
    let mut events = f.until(asked).await;
    let Some(CoreEvent::ClarifyRequested {
        prompt_id, asker, ..
    }) = events.pop()
    else {
        unreachable!()
    };
    assert!(asker.unwrap().background);
    while f.core.is_live(&f.session) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    f.core.stop(&f.session);
    assert!(f.core.is_waiting(&f.session));

    let (core, id, hooks) = (f.core.clone(), f.session.clone(), f.hooks());
    let refused = tokio::task::spawn_blocking(move || {
        core.retry_prompt(&id, 1, RetryShown::default(), hooks)
    });
    let Err(SubmitError::Invalid(why)) = refused.await.unwrap() else {
        panic!("a retry with its subagent at work")
    };
    assert_eq!(
        why,
        "Nothing was changed: the subagent \"look\", which was started after this message, still \
         works in the background. Stop it first, or wait for it."
    );
    // It may be writing in the thread's folder.
    for refused in [
        f.core.switch_thread_branch(&f.session, "other", false),
        f.core.create_thread_branch(&f.session, "other", None),
    ] {
        let why = refused.unwrap_err();
        assert_eq!(
            why,
            "The subagent \"look\" still works in the background: stop it or wait, then switch."
        );
    }

    assert!(f.core.answer_clarify(&prompt_id, "the blue one".into()));
    let events = f
        .until(|e| matches!(e, CoreEvent::TurnEnded { end, .. } if end.text == "It is blue."))
        .await;
    assert_eq!(delivered(&events), [(1, true)]);
    let told = f.told();
    assert_eq!((told.len(), told[0].kind), (1, JobKind::Subagent));
    assert!(told[0].text.contains("The blue one."));
    f.core.runtime().store().shutdown().unwrap();
}
