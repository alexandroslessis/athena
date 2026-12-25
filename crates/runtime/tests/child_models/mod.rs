//! A model and effort for each subagent (CP11.23): which endpoint and key each child's requests
//! go to, what the user is asked and when, and what refuses a call before anything starts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use athena_runtime::child_models::{FoundModel, ModelHost};
use athena_runtime::ledger::ProviderLimit;
use athena_tools::PythonActivation;
use athena_tools::model_choice::{ModelPick, ModelsOutcome, ModelsRequest};

use super::*;

/// Settings and providers as the core would give them.
#[derive(Default)]
struct Configured {
    providers: Mutex<Vec<(FoundModel, Vec<&'static str>)>>,
    default: Mutex<Option<ModelPick>>,
    dont_ask: AtomicBool,
    python: Option<(String, PythonActivation)>,
}

impl ModelHost for Configured {
    fn choose_first(&self) -> bool {
        !self.dont_ask.load(Ordering::SeqCst)
    }
    fn default_pick(&self) -> Option<ModelPick> {
        self.default.lock().clone()
    }
    fn names(&self) -> Vec<String> {
        let providers = self.providers.lock();
        providers
            .iter()
            .flat_map(|(found, models)| models.iter().map(|m| format!("{}/{m}", found.provider.id)))
            .collect()
    }
    fn parse(&self, name: &str) -> Option<(String, String)> {
        let (provider, model) = name.split_once('/')?;
        Some((provider.to_string(), model.to_string()))
    }
    fn find(&self, provider: &str, model: &str) -> Result<FoundModel, String> {
        let providers = self.providers.lock();
        let (found, models) = providers
            .iter()
            .find(|(found, _)| found.provider.id == provider)
            .ok_or_else(|| format!("There is no provider \"{provider}\"."))?;
        if !models.contains(&model) {
            return Err(format!("{provider} has no model \"{model}\"."));
        }
        Ok(found.clone())
    }
    fn python(&self, _session: &str, folder: &Path) -> Option<PythonActivation> {
        let (place, activation) = self.python.as_ref()?;
        folder.ends_with(place).then(|| activation.clone())
    }
}

/// A user who answers the panel with `answer`; what they were asked is kept.
struct Chooser {
    asked: Mutex<Vec<ModelsRequest>>,
    answer: Box<dyn Fn(&ModelsRequest) -> ModelsOutcome + Send + Sync>,
}

#[async_trait]
impl UserBridge for Chooser {
    async fn clarify(&self, _session_id: &str, _request: ClarifyRequest) -> ClarifyOutcome {
        ClarifyOutcome::Undelivered
    }
    async fn choose_models(&self, _session_id: &str, request: ModelsRequest) -> ModelsOutcome {
        self.asked.lock().push(request.clone());
        (self.answer)(&request)
    }
}

/// One request an endpoint got.
#[derive(Clone, Debug)]
struct Got {
    key: String,
    body: Value,
    at: Instant,
}

struct Endpoint {
    _server: MockServer,
    provider: ProviderConfig,
    got: Arc<Mutex<Vec<Got>>>,
}

struct Recording(Arc<Mutex<Vec<Got>>>, String, Duration);

impl Respond for Recording {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let key = request
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok());
        self.0.lock().push(Got {
            key: key.unwrap_or_default().to_string(),
            body: request.body_json().unwrap(),
            at: Instant::now(),
        });
        streamed_body(text_reply(&self.1)).set_delay(self.2)
    }
}

/// An endpoint that answers every request with `<id> did it`, after `delay`.
async fn endpoint(id: &str, key: &str, delay: Duration) -> Endpoint {
    let server = MockServer::start().await;
    let got: Arc<Mutex<Vec<Got>>> = Arc::default();
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Recording(got.clone(), format!("{id} did it"), delay))
        .mount(&server)
        .await;
    Endpoint {
        provider: ProviderConfig {
            id: id.into(),
            base_url: format!("{}/v1", server.uri()),
            api_key: Some(key.into()),
        },
        _server: server,
        got,
    }
}

fn found(endpoint: &Endpoint, window: usize) -> FoundModel {
    FoundModel {
        provider: endpoint.provider.clone(),
        context_length: Some(window),
        supports_vision: false,
    }
}

fn pick(name: &str, effort: Option<&str>) -> ModelPick {
    let (provider, model) = name.split_once('/').unwrap();
    ModelPick {
        provider: provider.into(),
        model: model.into(),
        effort: effort.map(str::to_string),
    }
}

/// The thread on `mock/test-model`, with `cheap/small` and `smart/big` configured beside it.
struct Rig {
    cheap: Endpoint,
    smart: Endpoint,
    host: Arc<Configured>,
    user: Arc<Chooser>,
    session: String,
    h: Harness,
}

impl Rig {
    async fn new(
        tasks: Value,
        answer: impl Fn(&ModelsRequest) -> ModelsOutcome + Send + Sync + 'static,
    ) -> Self {
        Self::replying(
            vec![
                tool_reply(&[("d1", "delegate_task", json!({"tasks": tasks}))]),
                text_reply("All done."),
            ],
            answer,
        )
        .await
    }

    async fn replying(
        replies: Vec<String>,
        answer: impl Fn(&ModelsRequest) -> ModelsOutcome + Send + Sync + 'static,
    ) -> Self {
        let user = Arc::new(Chooser {
            asked: Mutex::default(),
            answer: Box::new(answer),
        });
        let h = harness_with(replies, user.clone()).await;
        let cheap = endpoint("cheap", "key-of-cheap", Duration::from_millis(1500)).await;
        let smart = endpoint("smart", "key-of-smart", Duration::from_millis(1500)).await;
        let host = Arc::new(Configured {
            providers: Mutex::new(vec![
                (found(&cheap, 32_000), vec!["small"]),
                (found(&smart, 200_000), vec!["big"]),
            ]),
            ..Configured::default()
        });
        h.runtime.set_model_host(host.clone());
        let session = session_in(&h);
        Self {
            cheap,
            smart,
            host,
            user,
            session,
            h,
        }
    }

    /// The turn of a front end with the panel; the thread runs on `high`.
    async fn go(&self) -> Vec<RuntimeEvent> {
        self.go_as(true).await
    }

    async fn go_as(&self, asks_child_models: bool) -> Vec<RuntimeEvent> {
        let options = TurnOptions {
            effort: Some("high".into()),
            asks_child_models,
            ..TurnOptions::default()
        };
        let turn = self
            .h
            .runtime
            .start_turn(&self.session, &self.h.provider, options, "delegate it")
            .unwrap();
        let events = collect(turn).await;
        assert_eq!(finished_status(&events), TurnStatus::Completed);
        events
    }

    /// The result of the call, as the agent reads it.
    fn result(&self) -> String {
        let requests = self.h.requests.lock();
        let messages = sent_messages(requests.last().unwrap());
        messages.last().unwrap()["content"].to_string()
    }

    fn asked(&self) -> Vec<ModelsRequest> {
        self.user.asked.lock().clone()
    }

    fn nothing_started(&self) {
        assert!(self.cheap.got.lock().is_empty() && self.smart.got.lock().is_empty());
        assert_requests(&self.h, Purpose::Delegate, 0..=0);
    }
}

fn as_filled(request: &ModelsRequest) -> ModelsOutcome {
    ModelsOutcome::Start(request.tasks.iter().map(|task| task.pick.clone()).collect())
}

#[tokio::test]
async fn children_run_at_once_on_their_own_endpoints_with_their_own_keys() {
    let rig = Rig::new(
        json!([
            {"goal": "search", "model": "cheap/small", "effort": "low"},
            {"goal": "think", "model": "smart/big", "effort": "off"},
        ]),
        as_filled,
    )
    .await;
    let events = rig.go().await;
    let (cheap, smart) = (rig.cheap.got.lock().clone(), rig.smart.got.lock().clone());
    assert_eq!((cheap.len(), smart.len()), (1, 1));
    // Each endpoint got its own key, its own model and its own task, and nothing of the other's.
    assert_eq!(cheap[0].key, "Bearer key-of-cheap");
    assert_eq!(cheap[0].body["model"], "small");
    assert_eq!(cheap[0].body["reasoning_effort"], "low");
    assert_eq!(first_words(&cheap[0].body), "search");
    assert_eq!(smart[0].key, "Bearer key-of-smart");
    assert_eq!(smart[0].body["model"], "big");
    assert_eq!(
        smart[0].body["reasoning_effort"], "none",
        "`off` is `none` on the wire"
    );
    assert_eq!(first_words(&smart[0].body), "think");
    // Neither waited for the other's answer, and the thread's endpoint saw no child.
    let apart = cheap[0].at.max(smart[0].at) - cheap[0].at.min(smart[0].at);
    assert!(apart < Duration::from_millis(1500), "{apart:?}");
    assert_requests(&rig.h, Purpose::Delegate, 0..=0);
    assert_eq!(rig.h.requests.lock()[0]["reasoning_effort"], "high");
    // Each is counted under its own provider.
    let ledger = rig.h.runtime.ledger();
    // The last request may still be on its way to the ledger's thread.
    ledger.flush_blocking();
    assert_eq!(ledger.usage("cheap").used, 1);
    assert_eq!(ledger.usage("smart").used, 1);
    assert_eq!(ledger.usage("mock").used, 2);
    // The prompt is written for the child's model.
    let prompt = sent_messages(&smart[0].body)[0]["content"].to_string();
    assert!(
        prompt.contains("big") && !prompt.contains("test-model"),
        "{prompt}"
    );
    // The card hears model, provider and effort; the kept log has them too.
    let starts: Vec<(&Value, &Value, &Value)> = events
        .iter()
        .filter_map(|e| match e {
            RuntimeEvent::Agent(AgentEvent::Subagent {
                kind: "subagent.start",
                payload,
            }) => Some((&payload["provider"], &payload["model"], &payload["effort"])),
            _ => None,
        })
        .collect();
    assert!(
        starts.contains(&(&json!("cheap"), &json!("small"), &json!("low"))),
        "{starts:?}"
    );
    assert!(
        starts.contains(&(&json!("smart"), &json!("big"), &json!("off"))),
        "{starts:?}"
    );
    let log = athena_runtime::subagent_log::read(rig.h.data.path(), &rig.session, "d1", 0).unwrap();
    assert_eq!(
        (log.model.as_str(), log.effort.as_deref()),
        ("small", Some("low"))
    );
}

#[tokio::test]
async fn the_users_pick_wins_over_the_argument_the_default_and_the_thread() {
    let rig = Rig::new(
        json!([{"goal": "a", "model": "smart/big"}, {"goal": "b"}, {"goal": "c", "effort": "max"},
               {"goal": "d", "model": "mock/test-model"}]),
        |request| {
            let mut picks: Vec<_> = request.tasks.iter().map(|task| task.pick.clone()).collect();
            picks[0] = pick("cheap/small", Some("ultra"));
            ModelsOutcome::Start(picks)
        },
    )
    .await;
    *rig.host.default.lock() = Some(pick("smart/big", Some("low")));
    rig.go().await;
    // The panel was filled in: the argument (the default's model by its name, so with its effort),
    // the default, the default with the task's effort, and the thread's own by its name.
    let asked = rig.asked();
    assert_eq!(asked.len(), 1);
    let filled: Vec<ModelPick> = asked[0].tasks.iter().map(|t| t.pick.clone()).collect();
    assert_eq!(
        filled,
        [
            pick("smart/big", Some("low")),
            pick("smart/big", Some("low")),
            pick("smart/big", Some("max")),
            pick("mock/test-model", Some("high")),
        ]
    );
    let cheap = rig.cheap.got.lock().clone();
    assert_eq!(cheap.len(), 1);
    assert_eq!(first_words(&cheap[0].body), "a");
    assert_eq!(
        cheap[0].body["reasoning_effort"], "max",
        "there is no more than max on the wire"
    );
    let mut smart: Vec<(String, String)> = rig
        .smart
        .got
        .lock()
        .iter()
        .map(|got| {
            (
                first_words(&got.body),
                got.body["reasoning_effort"].to_string(),
            )
        })
        .collect();
    smart.sort();
    assert_eq!(
        smart,
        [
            ("b".into(), "\"low\"".into()),
            ("c".into(), "\"max\"".into())
        ]
    );
    // The thread's own runs on the turn's endpoint, key and effort.
    assert_requests(&rig.h, Purpose::Delegate, 1..=1);
}

#[tokio::test]
async fn an_unknown_model_or_effort_is_refused_with_the_list_before_anyone_is_asked() {
    for (task, says) in [
        (
            json!({"goal": "a", "model": "cheap/huge"}),
            "cheap has no model \\\"huge\\\"",
        ),
        (
            json!({"goal": "a", "model": "gone/small"}),
            "There is no provider \\\"gone\\\"",
        ),
        (
            json!({"goal": "a", "model": "small"}),
            "there is no model \\\"small\\\"",
        ),
        (json!({"goal": "a", "model": 5}), "`model` must be a string"),
        (
            json!({"goal": "a", "effort": "turbo"}),
            "there is no effort \\\"turbo\\\"",
        ),
    ] {
        let rig = Rig::new(json!([{"goal": "fine"}, task]), as_filled).await;
        rig.go().await;
        let result = rig.result().replace("\\\\\\\"", "\\\"");
        assert!(
            result.contains("Task 1") && result.contains(says),
            "{result}"
        );
        if says.contains("odel \\") || says.contains("provider") {
            assert!(
                result.contains("mock/test-model, cheap/small, smart/big"),
                "{result}"
            );
        }
        assert!(rig.asked().is_empty());
        rig.nothing_started();
    }
}

#[tokio::test]
async fn the_panel_is_skipped_by_the_setting_by_yolo_and_where_there_is_none() {
    let tasks = || json!([{"goal": "a", "model": "cheap/small"}]);
    let never = |_: &ModelsRequest| ModelsOutcome::Declined;
    // Off in Settings.
    let rig = Rig::new(tasks(), never).await;
    rig.host.dont_ask.store(true, Ordering::SeqCst);
    rig.go().await;
    assert!(rig.asked().is_empty());
    assert_eq!(
        rig.cheap.got.lock().len(),
        1,
        "it started on the agent's choice"
    );
    // YOLO.
    let rig = Rig::new(tasks(), never).await;
    rig.h
        .runtime
        .set_approval_mode(&rig.session, ApprovalMode::Yolo)
        .unwrap();
    rig.go().await;
    assert!(rig.asked().is_empty());
    assert_eq!(rig.cheap.got.lock().len(), 1);
    // The editor agent (its turns do not say they can ask).
    let rig = Rig::new(tasks(), never).await;
    rig.go_as(false).await;
    assert!(rig.asked().is_empty());
    assert_eq!(rig.cheap.got.lock().len(), 1);
    // Nobody shows the panel.
    let rig = Rig::new(tasks(), |_| ModelsOutcome::NotAsked).await;
    rig.go().await;
    assert_eq!(rig.asked().len(), 1);
    assert_eq!(rig.cheap.got.lock().len(), 1);
}

#[tokio::test]
async fn dont_start_starts_nothing_and_tells_the_agent() {
    let rig = Rig::new(json!([{"goal": "a"}, {"goal": "b"}]), |_| {
        ModelsOutcome::Declined
    })
    .await;
    rig.go().await;
    rig.nothing_started();
    let result = rig.result();
    assert!(
        result.contains("The user chose not to start these subagents"),
        "{result}"
    );
    assert_eq!(
        last_text(&rig.h, &rig.session),
        "All done.",
        "the turn goes on"
    );
}

#[tokio::test]
async fn a_provider_deleted_while_the_panel_waits_starts_nothing() {
    let host: Arc<Mutex<Option<Arc<Configured>>>> = Arc::default();
    let seen = host.clone();
    let rig = Rig::new(
        json!([{"goal": "a", "model": "smart/big"}, {"goal": "b", "model": "cheap/small"}]),
        move |request| {
            let host = seen.lock().clone().unwrap();
            host.providers
                .lock()
                .retain(|(found, _)| found.provider.id != "cheap");
            as_filled(request)
        },
    )
    .await;
    *host.lock() = Some(rig.host.clone());
    rig.go().await;
    // Not even the one that could, and never on another provider.
    rig.nothing_started();
    let result = rig.result();
    assert!(result.contains("No subagent was started"), "{result}");
    assert!(
        result.contains("Task 1 cannot run on cheap/small"),
        "{result}"
    );
    assert!(result.contains("mock/test-model, smart/big"), "{result}");
}

#[tokio::test]
async fn a_default_that_is_gone_falls_back_to_the_threads_model_and_says_so() {
    let rig = Rig::new(json!([{"goal": "a"}]), as_filled).await;
    *rig.host.default.lock() = Some(pick("gone/m", None));
    let events = rig.go().await;
    assert_eq!(
        rig.asked()[0].tasks[0].pick,
        pick("mock/test-model", Some("high"))
    );
    assert_requests(&rig.h, Purpose::Delegate, 1..=1);
    assert!(events.iter().any(|e| matches!(
        e,
        RuntimeEvent::Agent(AgentEvent::Status { text, .. }) if text.contains("subagent model in Settings")
    )));
}

#[tokio::test]
async fn a_childs_own_providers_daily_limit_holds_for_it() {
    let limit = |provider: &str, n| ProviderLimit {
        provider: provider.into(),
        daily_limit: Some(n),
        reset_offset_minutes: 0,
    };
    let replies = vec![
        tool_reply(&[(
            "d1",
            "delegate_task",
            json!({"tasks": [{"goal": "a", "model": "cheap/small"}]}),
        )]),
        tool_reply(&[(
            "d2",
            "delegate_task",
            json!({"tasks": [{"goal": "b", "model": "cheap/small"}]}),
        )]),
        text_reply("All done."),
    ];
    let rig = Rig::replying(replies, as_filled).await;
    // One request a day there; plenty on the thread's.
    rig.h
        .runtime
        .ledger()
        .configure(vec![limit("cheap", 1), limit("mock", 1000)]);
    rig.go().await;
    assert_eq!(rig.cheap.got.lock().len(), 1);
    let result = rig.result();
    assert!(
        result.contains("daily request limit of cheap is used up"),
        "{result}"
    );
}

#[tokio::test]
async fn the_tool_lists_the_models_once_for_the_threads_life() {
    let rig = Rig::replying(
        vec![text_reply("one"), text_reply("two"), text_reply("three")],
        as_filled,
    )
    .await;
    rig.go().await;
    // A provider is added: the thread's list stays, also after a restart; a new thread has it.
    let more = endpoint("more", "k", Duration::ZERO).await;
    rig.host
        .providers
        .lock()
        .push((found(&more, 8_000), vec!["m"]));
    rig.go().await;
    let runtime = runtime_in(rig.h.data.path());
    runtime.set_model_host(rig.host.clone());
    run_turn_on(&runtime, &rig.h, &rig.session, "again").await;
    let said: Vec<String> = rig
        .h
        .requests
        .lock()
        .iter()
        .map(|request| {
            let tools = request["tools"].as_array().unwrap();
            let tool = tools
                .iter()
                .find(|t| t["function"]["name"] == "delegate_task")
                .unwrap();
            tool["function"]["description"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(said.len(), 3);
    assert!(
        said[0].contains("Models: cheap/small, smart/big. Details:"),
        "{}",
        said[0]
    );
    assert!(said.iter().all(|s| *s == said[0]));
    // The context breakdown counts what is sent.
    let (builtin, _) = runtime.session_tool_definitions(&rig.session);
    let tool = builtin
        .iter()
        .find(|t| t["name"] == "delegate_task")
        .unwrap();
    assert_eq!(tool["description"], said[0].as_str());
    let fresh = session_in(&rig.h);
    let (builtin, _) = runtime.session_tool_definitions(&fresh);
    let tool = builtin
        .iter()
        .find(|t| t["name"] == "delegate_task")
        .unwrap();
    assert!(
        tool["description"]
            .as_str()
            .unwrap()
            .contains("smart/big, more/m.")
    );
}

/// A subagent in another folder has only the Python environment picked for that folder; the
/// thread's own is not taken along.
#[tokio::test]
async fn a_subagent_in_another_folder_gets_only_that_folders_python() {
    let activation = |value: &str| PythonActivation {
        name: format!("{value} env"),
        bash: vec![format!("export ATHENA_PY_TEST={value}")],
        powershell: vec![format!("$env:ATHENA_PY_TEST = '{value}'")],
        path: vec![],
        vars: vec![],
        interpreter: None,
    };
    let echo = json!({"command": "echo \"[$ATHENA_PY_TEST]\"; \"[$env:ATHENA_PY_TEST]\" 2>/dev/null || true"});
    for (folder, sees) in [("picked", "[there]"), ("bare", "[]")] {
        let replies = vec![
            tool_reply(&[("c0", "terminal", json!({"command": format!("cd {folder}")}))]),
            tool_reply(&[(
                "d1",
                "delegate_task",
                json!({"tasks": [{"goal": "check the env"}]}),
            )]),
            tool_reply(&[("c1", "terminal", echo.clone())]),
            text_reply("- checked"),
            text_reply("Done."),
        ];
        let h = harness(replies).await;
        std::fs::create_dir_all(h.work.path().join(folder)).unwrap();
        h.runtime.set_model_host(Arc::new(Configured {
            python: Some(("picked".into(), activation("there"))),
            ..Configured::default()
        }));
        let session = session_in(&h);
        assert!(
            h.runtime
                .set_python_activation(&session, Some(activation("thread")), true)
                .unwrap()
        );
        let events = run_turn(&h, &session, "delegate a check").await;
        assert_eq!(finished_status(&events), TurnStatus::Completed);
        let requests = h.requests.lock().clone();
        let result = requests[3].to_string();
        assert!(
            result.contains(sees) && !result.contains("[thread]"),
            "{folder}: {result}"
        );
    }
}

/// A user who leaves the panel open.
struct Leaves(tokio::sync::Notify);

#[async_trait]
impl UserBridge for Leaves {
    async fn clarify(&self, _session_id: &str, _request: ClarifyRequest) -> ClarifyOutcome {
        ClarifyOutcome::Undelivered
    }
    async fn choose_models(&self, _session_id: &str, _request: ModelsRequest) -> ModelsOutcome {
        self.0.notify_one();
        std::future::pending().await
    }
}

#[tokio::test]
async fn stop_while_the_panel_waits_ends_the_turn_and_starts_nothing() {
    let user = Arc::new(Leaves(tokio::sync::Notify::new()));
    let call = tool_reply(&[("d1", "delegate_task", json!({"tasks": [{"goal": "a"}]}))]);
    let h = harness_with(vec![call], user.clone()).await;
    h.runtime.set_model_host(Arc::new(Configured::default()));
    let session = session_in(&h);
    let options = TurnOptions {
        asks_child_models: true,
        ..TurnOptions::default()
    };
    let turn = h
        .runtime
        .start_turn(&session, &h.provider, options, "delegate it")
        .unwrap();
    let stop = async {
        user.0.notified().await;
        h.runtime.cancel(&session);
    };
    let (events, ()) = tokio::join!(collect(turn), stop);
    assert_eq!(finished_status(&events), TurnStatus::Cancelled);
    assert_requests(&h, Purpose::Delegate, 0..=0);
}

#[tokio::test]
async fn two_delegations_at_once_are_asked_about_and_answered_apart() {
    let one = |goal: &str| json!({"tasks": [{"goal": goal, "model": "cheap/small"}]});
    let replies = vec![
        tool_reply(&[
            ("d1", "delegate_task", one("no")),
            ("d2", "delegate_task", one("yes")),
        ]),
        text_reply("All done."),
    ];
    let rig = Rig::replying(replies, |request| match request.tasks[0].goal.as_str() {
        "no" => ModelsOutcome::Declined,
        _ => as_filled(request),
    })
    .await;
    rig.go().await;
    assert_eq!(rig.asked().len(), 2);
    let cheap = rig.cheap.got.lock().clone();
    assert_eq!(cheap.len(), 1);
    assert_eq!(first_words(&cheap[0].body), "yes");
}

/// CP12.1: a task's title goes to the panel, the events and the log, and never to the subagent.
#[tokio::test]
async fn a_title_names_the_subagent_to_the_user() {
    let rig = Rig::new(
        json!([
            {"goal": "Read every test of the parser", "title": " Parser\n tests ", "model": "cheap/small"},
            {"goal": "think", "model": "smart/big"},
        ]),
        as_filled,
    )
    .await;
    let events = rig.go().await;
    let asked = rig.asked();
    let titles: Vec<&str> = asked[0].tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Parser tests", ""]);
    let mut told: Vec<Value> = events
        .iter()
        .filter_map(|e| match e {
            RuntimeEvent::Agent(AgentEvent::Subagent { payload, .. }) => Some(json!([
                payload["task_index"],
                payload.get("title")
            ])),
            _ => None,
        })
        .collect();
    told.sort_by_key(|t| t[0].as_u64());
    told.dedup();
    assert_eq!(told, [json!([0, "Parser tests"]), json!([1, null])]);
    let log = |index| {
        athena_runtime::subagent_log::read(rig.h.data.path(), &rig.session, "d1", index).unwrap()
    };
    assert_eq!((log(0).title.as_str(), log(1).title.as_str()), ("Parser tests", ""));
    let sent = rig.cheap.got.lock()[0].body.to_string();
    assert!(!sent.contains("Parser tests"), "{sent}");
}

/// Rule 6: a thread from before titles sends the tool as it always did, after a restart too, and
/// so does a branch of it.
#[tokio::test]
async fn only_a_thread_started_since_has_titles() {
    let rig = Rig::replying(vec![text_reply("one"), text_reply("two")], as_filled).await;
    let titled = |tool: &Value| {
        let at = "/properties/tasks/items/properties";
        let task = tool.pointer(at).and_then(Value::as_object).unwrap();
        let names: Vec<String> = task.keys().cloned().collect();
        assert!(names.ends_with(&["goal", "context", "agent", "model", "effort"].map(String::from)));
        names[0] == "title"
    };
    let old = session_in(&rig.h);
    let mark = |session: &str| {
        let folder = rig.h.data.path().join("subagents").join(session);
        folder.join("titles.txt")
    };
    std::fs::remove_file(mark(&old)).unwrap();
    let runtime = runtime_in(rig.h.data.path());
    runtime.set_model_host(rig.host.clone());
    for (session, has) in [(&rig.session, true), (&old, false)] {
        run_turn_on(&runtime, &rig.h, session, "go").await;
        let request = rig.h.requests.lock().last().unwrap().clone();
        let tools = request["tools"].as_array().unwrap();
        let sent = tools.iter().find(|t| t["function"]["name"] == "delegate_task").unwrap();
        assert_eq!(titled(&sent["function"]["parameters"]), has);
        // The context breakdown counts what is sent.
        let (builtin, _) = runtime.session_tool_definitions(session);
        let counted = builtin.iter().find(|t| t["name"] == "delegate_task").unwrap();
        assert_eq!(counted["parameters"], sent["function"]["parameters"]);
        let branch = session_in(&rig.h);
        runtime.copy_agent_list(session, &branch).unwrap();
        assert_eq!(mark(&branch).exists(), has);
    }
}

/// CP12.3: it goes on where it ran, with the key that provider has now, whatever the thread runs on
/// by then; when that provider is gone it is refused, and nobody else is asked.
#[tokio::test]
async fn a_subagent_goes_on_with_its_own_provider_and_key_or_not_at_all() {
    use athena_runtime::Messaged;
    let task = json!([{"goal": "search", "model": "cheap/small", "effort": "low"}]);
    let rig = Rig::new(task, as_filled).await;
    rig.go().await;
    rig.host.providers.lock()[0].0.provider.api_key = Some("new-key-of-cheap".into());
    let write = || {
        let (runtime, thread) = (&rig.h.runtime, &rig.smart.provider);
        let options = TurnOptions::default();
        runtime.message_subagent(&rig.session, "d1", 0, "and?", thread, options, &|| Ok(()))
    };
    assert_eq!(write(), Messaged::Started);
    let running = || !rig.h.runtime.subagents().background_calls(&rig.session).is_empty();
    while running() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let got = rig.cheap.got.lock().clone();
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].key.as_str(), got[1].key.as_str()), ("Bearer key-of-cheap", "Bearer new-key-of-cheap"));
    assert_eq!((&got[1].body["model"], &got[1].body["reasoning_effort"]), (&json!("small"), &json!("low")));
    let (before, after) = (sent_messages(&got[0].body), sent_messages(&got[1].body));
    assert_eq!(before[..], after[..before.len()]);
    assert_eq!(got[0].body["tools"], got[1].body["tools"]);
    // What is kept of it has no key.
    let folder = rig.h.data.path().join("subagents").join(&rig.session);
    let kept: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
        .collect();
    assert!(kept.iter().any(|text| text.contains("\"cheap\"")), "where it ran is");
    assert!(!kept.iter().any(|text| text.contains("key-of-")));

    rig.host.providers.lock().remove(0);
    assert_eq!(write(), Messaged::Refused("There is no provider \"cheap\".".into()));
    assert!(!running());
    assert_eq!(rig.cheap.got.lock().len(), 2);
    assert!(rig.smart.got.lock().is_empty());
}
