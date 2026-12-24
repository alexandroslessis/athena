//! Background processes live (CP11.24) over a real core on a temporary data folder, with a mock
//! provider whose turns start them: events by thread, records, a restart, a delete and a branch.

use std::sync::Arc;
use std::time::Duration;

use athena_runtime::{ProviderConfig, RuntimeConfig, TurnOptions};
use athena_store::SessionRecord;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::delegation::{KillOutcome, ProcessSnapshot, ProcessState};
use crate::turns::{SubmitTurn, TurnHooks, TurnSettings};
use crate::{Core, CoreEvent, NewSession};

/// A prompt `RUN <command>` starts `<command>` in the background, then says so.
struct Replies;

fn sse(delta: Value, finish: &str) -> ResponseTemplate {
    let chunk = json!({"id": "r", "object": "chat.completion.chunk", "model": "m",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    ResponseTemplate::new(200).set_body_raw(
        format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        "text/event-stream",
    )
}

impl Respond for Replies {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let messages = body["messages"].as_array().cloned().unwrap_or_default();
        let last = messages.last().cloned().unwrap_or_default();
        let said = last["content"].as_str().unwrap_or_default();
        if last["role"] == "user"
            && let Some((_, command)) = said.split_once("RUN ")
        {
            let args = json!({"command": command.trim(), "background": true}).to_string();
            return sse(
                json!({"role": "assistant", "tool_calls": [{"index": 0,
                    "id": format!("call_{}", messages.len()), "type": "function",
                    "function": {"name": "terminal", "arguments": args}}]}),
                "tool_calls",
            );
        }
        sse(json!({"role": "assistant", "content": "done"}), "stop")
    }
}

struct Plain(Arc<Core>);

impl TurnHooks for Plain {
    fn settings(&self, record: &SessionRecord) -> TurnSettings {
        let settings = crate::providers::Settings::load(self.0.data_dir());
        TurnSettings {
            provider: settings.provider(&record.provider).map(|p| p.runtime()),
            titles_configured: false,
            title_model: None,
        }
    }

    fn options(&self, session: &str) -> TurnOptions {
        self.0.turn_options(session)
    }
}

struct Fixture {
    core: Arc<Core>,
    provider: ProviderConfig,
    events: mpsc::UnboundedReceiver<CoreEvent>,
    /// Every snapshot the events carried, with the thread they named.
    told: Vec<(String, Arc<ProcessSnapshot>)>,
    _server: MockServer,
    work: athena_testdir::TestDir,
    // Last: the core holds files in it until it drops.
    data: athena_testdir::TestDir,
}

fn core_over(data: &std::path::Path, app: bool) -> Arc<Core> {
    let config = RuntimeConfig {
        data_dir: data.to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    tokio::task::block_in_place(|| core.start(app));
    core
}

async fn fixture(app: bool) -> Fixture {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m"}]})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Replies)
        .mount(&server)
        .await;
    let data = athena_testdir::tempdir().unwrap();
    let base_url = format!("{}/v1", server.uri());
    std::fs::write(
        data.path().join("config.json"),
        json!({"providers": [{"id": "mock", "name": "Mock", "base_url": base_url}],
               "provider": "mock", "model": "m", "approvals": {"mode": "yolo"}})
        .to_string(),
    )
    .unwrap();
    let core = core_over(data.path(), app);
    let events = core.subscribe();
    Fixture {
        core,
        provider: ProviderConfig {
            id: "mock".into(),
            base_url,
            api_key: None,
        },
        events,
        told: Vec::new(),
        _server: server,
        work: athena_testdir::tempdir().unwrap(),
        data,
    }
}

impl Fixture {
    fn thread(&self) -> String {
        let (record, _) = self
            .core
            .create_session(NewSession {
                provider: self.provider.clone(),
                model: "m".into(),
                cwd: self.work.path().to_path_buf(),
                title: Some("t".into()),
                seeded: vec![],
                parent: None,
            })
            .unwrap();
        record.id
    }

    /// Sends a prompt and waits until the turn it started is over.
    async fn run(&self, session: &str, command: &str) {
        let hooks = Arc::new(Plain(self.core.clone()));
        let (core, id) = (self.core.clone(), session.to_string());
        let turn = SubmitTurn {
            text: format!("RUN {command}"),
            ..Default::default()
        };
        tokio::task::spawn_blocking(move || core.submit(&id, turn, hooks))
            .await
            .unwrap()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(60), async {
            while self.core.is_live(session) || self.core.runtime().is_running(session) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the turn ends");
    }

    fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            if let CoreEvent::ProcessChanged {
                session_id,
                process,
            } = event
            {
                self.told.push((session_id, process));
            }
        }
    }

    /// Waits until the events told of a process of `session` that `is` so.
    async fn until(
        &mut self,
        session: &str,
        is: impl Fn(&ProcessSnapshot) -> bool,
    ) -> Arc<ProcessSnapshot> {
        for _ in 0..3000 {
            self.drain();
            if let Some((_, process)) = self
                .told
                .iter()
                .rev()
                .find(|(of, process)| of == session && is(process))
            {
                return process.clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("not told: {:?}", self.told);
    }

    async fn processes(&self, session: &str) -> Vec<ProcessSnapshot> {
        let (core, id) = (self.core.clone(), session.to_string());
        tokio::task::spawn_blocking(move || core.background_processes(&id))
            .await
            .unwrap()
    }

    /// Waits until the record of the thread's process says `state`.
    async fn kept(&self, session: &str, state: ProcessState) {
        for _ in 0..500 {
            let kept = athena_tools::process_records::read(self.data.path(), session);
            if kept.first().is_some_and(|p| p.state == state) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!(
            "{:?}",
            athena_tools::process_records::read(self.data.path(), session)
        );
    }
}

fn has_git_bash() -> bool {
    matches!(
        athena_tools::detect_shell(),
        athena_tools::ShellKind::GitBash(_)
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_thread_sees_and_stops_its_own_processes() {
    if !has_git_bash() {
        return;
    }
    let mut f = fixture(true).await;
    let (one, two) = (f.thread(), f.thread());
    f.run(&one, "echo of one; sleep 120").await;
    f.run(&two, "echo of two; sleep 120").await;
    let first = f.until(&one, |p| p.tail.contains("of one")).await;
    let second = f.until(&two, |p| p.tail.contains("of two")).await;
    assert_eq!(first.state, ProcessState::Running);
    assert!(
        f.told
            .iter()
            .all(|(session, p)| (session == &one) == (p.command.contains("of one")))
    );

    let listed = f.processes(&one).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, first.id);
    assert!(
        listed[0]
            .call_id
            .as_deref()
            .is_some_and(|c| c.starts_with("call_"))
    );
    assert_eq!(f.processes(&two).await[0].id, second.id);

    // Another thread's process is not this one's to stop.
    assert_eq!(
        f.core.kill_process(&one, &second.id).await,
        KillOutcome::NotFound
    );
    assert!(matches!(
        f.core.kill_process(&one, &first.id).await,
        KillOutcome::Killed { .. }
    ));
    let ended = f.until(&one, |p| p.state != ProcessState::Running).await;
    assert_eq!(ended.state, ProcessState::Stopped);
    assert_eq!(f.processes(&one).await[0].state, ProcessState::Stopped);
    assert_eq!(f.processes(&two).await[0].state, ProcessState::Running);
    f.kept(&one, ProcessState::Stopped).await;
    assert_eq!(f.core.stop_processes(&two).await, 1);
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_restart_a_running_one_reads_as_ended_with_athena() {
    if !has_git_bash() {
        return;
    }
    let mut f = fixture(true).await;
    let (running, done) = (f.thread(), f.thread());
    f.run(&running, "echo still here; sleep 120").await;
    f.run(&done, "echo all done; exit 2").await;
    f.until(&running, |p| p.tail.contains("still here")).await;
    f.until(&done, |p| p.state != ProcessState::Running).await;
    f.kept(&done, ProcessState::Exited { code: Some(2) }).await;
    // Written within a second of the output, without the app closing.
    for _ in 0..300 {
        let kept = athena_tools::process_records::read(f.data.path(), &running);
        if kept.first().is_some_and(|p| p.tail.contains("still here")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let again = core_over(f.data.path(), true);
    let (core, id) = (again.clone(), running.clone());
    let closed = tokio::task::spawn_blocking(move || core.background_processes(&id))
        .await
        .unwrap();
    assert_eq!(closed[0].state, ProcessState::Closed);
    assert!(closed[0].tail.contains("still here"), "{closed:?}");
    let (core, id) = (again.clone(), done.clone());
    let ended = tokio::task::spawn_blocking(move || core.background_processes(&id))
        .await
        .unwrap();
    assert_eq!(ended[0].state, ProcessState::Exited { code: Some(2) });
    assert_eq!(f.core.stop_processes(&running).await, 1);
    again.runtime().store().shutdown().unwrap();
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_takes_the_ended_records_and_a_delete_takes_them_away() {
    if !has_git_bash() {
        return;
    }
    let mut f = fixture(true).await;
    let thread = f.thread();
    f.run(&thread, "echo branched; exit 0").await;
    f.until(&thread, |p| p.state != ProcessState::Running).await;
    f.kept(&thread, ProcessState::Exited { code: Some(0) })
        .await;

    let messages = f.core.runtime().store().load_messages(&thread).unwrap();
    let branch = f.thread();
    f.core
        .runtime()
        .copy_call_files(&thread, &branch, &messages);
    assert_eq!(f.processes(&branch).await[0].tail, "branched");

    let data = f.data.path().to_path_buf();
    f.core.runtime().delete_session(&thread).await.unwrap();
    assert!(athena_tools::process_records::read(&data, &thread).is_empty());
    assert_eq!(
        f.processes(&branch).await.len(),
        1,
        "the branch keeps its own"
    );

    // A cut takes the record of a call it removes.
    f.core.runtime().prune_call_files(&branch, &[]);
    assert!(f.processes(&branch).await.is_empty());
    f.core.runtime().store().shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_editor_agent_keeps_no_records() {
    if !has_git_bash() {
        return;
    }
    let mut f = fixture(false).await;
    let thread = f.thread();
    f.run(&thread, "echo quiet; sleep 120").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    f.drain();
    assert!(f.told.is_empty(), "{:?}", f.told);
    assert!(!f.data.path().join("processes").exists());
    assert_eq!(f.core.stop_processes(&thread).await, 1);
    f.core.runtime().store().shutdown().unwrap();
}
