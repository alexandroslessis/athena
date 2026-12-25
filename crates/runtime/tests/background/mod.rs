//! Background work given back to the agent (CP11.25, `background.rs`): when each result reaches it,
//! that it does so once, and what wakes an idle agent. A background command waits for a file
//! ([`Rig::release`]), so each test decides when it ends.

use athena_agent::events::AgentEvent;
use athena_runtime::background::{NotWoken, WAKES_IN_A_ROW, jobs};
use athena_tools::ShellKind;
use athena_tools::background_results::{BackgroundResults, FinishedJob, JobEnd, JobKind};

use super::*;

const NOTE: &str = "[BACKGROUND WORK ENDED";

/// A front end that shows background work: what it was told is kept.
#[derive(Default)]
struct Told {
    jobs: Mutex<Vec<FinishedJob>>,
    events: Mutex<Vec<AgentEvent>>,
}

#[async_trait]
impl UserBridge for Told {
    async fn clarify(&self, _session_id: &str, _request: ClarifyRequest) -> ClarifyOutcome {
        ClarifyOutcome::Undelivered
    }
    fn background_finished(&self, _session_id: &str, job: &FinishedJob) {
        self.jobs.lock().push(job.clone());
    }
    fn background_event(&self, _session_id: &str, event: AgentEvent) {
        self.events.lock().push(event);
    }
}

struct Rig {
    told: Arc<Told>,
    session: String,
    h: Harness,
}

/// `text` on the shell the tests run commands on.
fn command(bash: &str, powershell: &str) -> String {
    match detect_shell() {
        ShellKind::GitBash(_) => bash.to_string(),
        ShellKind::PowerShell => powershell.to_string(),
    }
}

/// Prints `<gate> built` once the file `gate` is there.
fn waits_for(gate: &str) -> String {
    command(
        &format!("until [ -f {gate} ]; do sleep 0.05; done; echo {gate} built"),
        &format!(
            "while (-not (Test-Path {gate})) {{ Start-Sleep -Milliseconds 50 }}; '{gate} built'"
        ),
    )
}

/// The call that starts [`waits_for`] in the background.
fn background(call: &str, gate: &str) -> (String, &'static str, Value) {
    let args = json!({"command": waits_for(gate), "background": true, "notify": true});
    (call.to_string(), "terminal", args)
}

fn calls(calls: &[(String, &str, Value)]) -> String {
    let calls: Vec<(&str, &str, Value)> = calls
        .iter()
        .map(|(id, name, args)| (id.as_str(), *name, args.clone()))
        .collect();
    tool_reply(&calls)
}

/// A call that lasts until `gate` is there.
fn step(call: &str, gate: &str) -> (String, &'static str, Value) {
    (
        call.to_string(),
        "terminal",
        json!({"command": waits_for(gate)}),
    )
}

impl Rig {
    async fn new(replies: Vec<String>) -> Self {
        Self::slow(replies, HashMap::new(), HashMap::new()).await
    }

    async fn slow(
        replies: Vec<String>,
        by_purpose: HashMap<&str, Vec<String>>,
        delays: HashMap<&str, Duration>,
    ) -> Self {
        let told = Arc::new(Told::default());
        let h = harness_scripted(
            |_| replies,
            told.clone(),
            quiet_budget(),
            by_purpose,
            delays,
        )
        .await;
        Self {
            told,
            session: session_in(&h),
            h,
        }
    }

    fn options() -> TurnOptions {
        TurnOptions {
            background_subagents: true,
            ..TurnOptions::default()
        }
    }

    fn start(&self, text: &str) -> athena_runtime::Turn {
        self.h
            .runtime
            .start_turn(&self.session, &self.h.provider, Self::options(), text)
            .unwrap()
    }

    async fn say(&self, text: &str) -> Vec<RuntimeEvent> {
        let events = collect(self.start(text)).await;
        assert_eq!(finished_status(&events), TurnStatus::Completed);
        events
    }

    fn try_wake(&self) -> Result<athena_runtime::Turn, NotWoken> {
        let turn = self
            .h
            .runtime
            .wake(&self.session, &self.h.provider, Self::options());
        turn.map_err(|error| *error.downcast_ref::<NotWoken>().expect("only this refuses"))
    }

    async fn wake(&self) -> Vec<RuntimeEvent> {
        let events = collect(self.try_wake().unwrap()).await;
        assert_eq!(finished_status(&events), TurnStatus::Completed);
        events
    }

    fn would_wake(&self) -> Result<usize, NotWoken> {
        let jobs = self.h.runtime.would_wake(&self.session).unwrap();
        jobs.map(|jobs| jobs.len())
    }

    /// Lets the process that waits for `gate` end.
    fn release(&self, gate: &str) {
        std::fs::write(self.h.work.path().join(gate), "").unwrap();
    }

    /// The jobs the front end was told of, once there are `count`.
    async fn ended(&self, count: usize) -> Vec<FinishedJob> {
        until(&format!("the end of job {count}"), || {
            self.told.jobs.lock().len() >= count
        })
        .await;
        let jobs = self.told.jobs.lock().clone();
        assert_eq!(jobs.len(), count, "{jobs:?}");
        jobs
    }

    /// The agent's own requests (a subagent's first message is its goal, not the user's).
    fn requests(&self) -> Vec<Value> {
        let all = self.h.requests.lock().clone();
        let tools = |request: &Value| tool_names_in(request).contains(&"delegate_task".to_string());
        all.into_iter().filter(tools).collect()
    }

    /// How often each of the last request's messages tells of ended work, with the message's text.
    fn notes(&self) -> Vec<String> {
        sent_messages(self.requests().last().unwrap())
            .iter()
            .filter(|message| message["role"] == "user")
            .filter_map(|message| message["content"].as_str().map(str::to_string))
            .filter(|text| text.contains(NOTE))
            .collect()
    }

    /// The jobs told in the stored conversation, in order.
    fn told_in_thread(&self) -> Vec<FinishedJob> {
        let messages = self.h.runtime.messages(&self.session).unwrap();
        messages.iter().filter_map(jobs).flatten().collect()
    }

    fn waiting(&self) -> Vec<FinishedJob> {
        BackgroundResults::new(self.h.data.path(), &self.session).waiting()
    }
}

async fn until(what: &str, mut there: impl FnMut() -> bool) {
    let began = std::time::Instant::now();
    while !there() {
        assert!(began.elapsed() < Duration::from_secs(30), "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Everything the first request sent is sent again, byte for byte, by every later one: nothing past
/// is rewritten (rule 6).
fn nothing_past_changes(requests: &[Value]) {
    for pair in requests.windows(2) {
        let (before, after) = (sent_messages(&pair[0]), sent_messages(&pair[1]));
        // The last one may go on: what follows a user's message or a batch of results joins it.
        let kept = before.len() - 1;
        assert_eq!(before[..kept], after[..kept]);
        let (last, now) = (
            before[kept]["content"].as_str(),
            after[kept]["content"].as_str(),
        );
        assert!(now.unwrap().starts_with(last.unwrap()), "{now:?}");
        assert_eq!(pair[0]["tools"], pair[1]["tools"]);
    }
}

#[tokio::test]
async fn what_ends_during_a_step_is_told_after_it() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "a")]),
        calls(&[step("c2", "s")]),
        text_reply("The build is fine."),
        text_reply("Yes."),
    ])
    .await;
    let turn = rig.start("build it");
    until("the step", || rig.requests().len() == 2).await;
    rig.release("a");
    rig.ended(1).await;
    rig.release("s");
    let events = collect(turn).await;
    let requests = rig.requests();
    assert_eq!(requests.len(), 3);
    assert!(!requests[1]["messages"].to_string().contains(NOTE));
    let last = sent_messages(&requests[2]);
    assert_eq!(
        last[last.len() - 2]["role"],
        "tool",
        "right after the results"
    );
    let note = last.last().unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        note.contains("Exit code: 0") && note.contains("a built"),
        "{note}"
    );
    assert!(note.contains("Go on with your work"), "{note}");
    nothing_past_changes(&requests);
    // The front end sees the note go in, and the turn is still the user's one.
    let jobs = rig.ended(1).await;
    let shown = events.iter().find_map(|event| match event {
        RuntimeEvent::Agent(AgentEvent::Message(message)) => {
            athena_runtime::background::jobs(message)
        }
        _ => None,
    });
    assert_eq!(shown.unwrap(), jobs);
    assert_eq!(
        (jobs[0].kind, jobs[0].end),
        (JobKind::Process, JobEnd::Completed)
    );
    assert_eq!(jobs[0].call_id.as_deref(), Some("c1"));
    // It is told: nothing waits, nothing wakes, and the next turn has it only as history.
    assert!(rig.waiting().is_empty());
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
    rig.say("sure?").await;
    assert_eq!(rig.notes().len(), 1);
    nothing_past_changes(&rig.requests());
}

#[tokio::test]
async fn what_ends_between_steps_is_told_at_the_next_one() {
    // Each answer takes a while, and the process ends during the second.
    let rig = Rig::slow(
        vec![
            calls(&[background("c1", "a")]),
            calls(&[(
                "c2".into(),
                "terminal",
                json!({"command": "echo meanwhile"}),
            )]),
            text_reply("Done."),
        ],
        HashMap::new(),
        HashMap::from([("main", Duration::from_secs(2))]),
    )
    .await;
    let turn = rig.start("build it");
    until("the second request", || rig.requests().len() == 2).await;
    rig.release("a");
    rig.ended(1).await;
    assert_eq!(rig.requests().len(), 2, "it ended while the model wrote");
    collect(turn).await;
    assert_eq!(rig.requests().len(), 3);
    assert_eq!(rig.notes().len(), 1);
    assert_eq!(rig.told_in_thread().len(), 1);
}

/// The turn's last answer is on its way: no step comes that could tell it.
#[tokio::test]
async fn what_ends_as_the_turn_does_waits_and_wakes_the_agent_once() {
    let rig = Rig::slow(
        vec![
            calls(&[background("c1", "a")]),
            text_reply("I'll wait."),
            text_reply("It is built."),
        ],
        HashMap::new(),
        HashMap::from([("main", Duration::from_secs(2))]),
    )
    .await;
    let turn = rig.start("build it");
    until("the second request", || rig.requests().len() == 2).await;
    rig.release("a");
    rig.ended(1).await;
    assert!(rig.h.runtime.is_running(&rig.session));
    let refused = rig
        .h
        .runtime
        .wake(&rig.session, &rig.h.provider, Rig::options());
    assert!(refused.is_err(), "the turn holds the thread");
    collect(turn).await;
    assert!(rig.told_in_thread().is_empty());
    assert_eq!(rig.would_wake(), Ok(1));
    // Woken from two sides at once: one turn, which tells it.
    let started: Vec<_> = std::thread::scope(|scope| {
        let handle = tokio::runtime::Handle::current();
        let wakes: Vec<_> = (0..4)
            .map(|_| {
                let (handle, rig) = (handle.clone(), &rig);
                scope.spawn(move || {
                    let _on = handle.enter();
                    rig.h
                        .runtime
                        .wake(&rig.session, &rig.h.provider, Rig::options())
                        .ok()
                })
            })
            .collect();
        wakes
            .into_iter()
            .filter_map(|w| w.join().unwrap())
            .collect()
    });
    assert_eq!(started.len(), 1);
    for turn in started {
        collect(turn).await;
    }
    assert_eq!(rig.try_wake().err(), Some(NotWoken::Nothing));
    assert_eq!(rig.requests().len(), 3);
    let notes = rig.notes();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("You had ended your turn"), "{}", notes[0]);
    assert_eq!(last_text(&rig.h, &rig.session), "It is built.");
    assert!(rig.waiting().is_empty());
}

#[tokio::test]
async fn two_that_end_while_the_agent_is_idle_make_one_turn() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "a"), background("c2", "b")]),
        text_reply("Both run."),
        text_reply("Both are built."),
    ])
    .await;
    rig.say("build both").await;
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing), "both still run");
    rig.release("b");
    rig.ended(1).await;
    rig.release("a");
    let ended = rig.ended(2).await;
    rig.wake().await;
    assert_eq!(rig.requests().len(), 3);
    let notes = rig.notes();
    assert_eq!(notes.len(), 1);
    let (a, b) = (notes[0].find("a built"), notes[0].find("b built"));
    assert!(
        b.unwrap() < a.unwrap(),
        "in the order they ended: {}",
        notes[0]
    );
    assert_eq!(rig.told_in_thread(), ended);
    nothing_past_changes(&rig.requests());
}

/// Nobody wakes the agent: the next message brings it, whichever way the message is made.
#[tokio::test]
async fn an_agent_that_is_not_woken_is_told_with_the_next_message() {
    let rig = Rig::new(vec![
        calls(&[
            background("c1", "a"),
            background("c2", "b"),
            background("c3", "c"),
        ]),
        text_reply("They run."),
        text_reply("One."),
        text_reply("Two."),
        text_reply("Three."),
    ])
    .await;
    rig.say("build them").await;
    let messages = [
        "ok",
        "Please explain in detail how the build of this project works and what it needs",
    ];
    for (at, (gate, message)) in ["a", "b"].iter().zip(messages).enumerate() {
        rig.release(gate);
        rig.ended(at + 1).await;
        rig.say(message).await;
        let stored = rig.h.runtime.messages(&rig.session).unwrap();
        let typed = stored
            .iter()
            .rposition(|m| m.is_user_visible() && m.as_concat_text().contains(message));
        assert!(
            jobs(&stored[typed.unwrap() - 1]).is_some(),
            "right before {message:?}"
        );
        assert_eq!(rig.told_in_thread().len(), at + 1);
    }
    // A message with an image is made in the turn's task.
    rig.release("c");
    rig.ended(3).await;
    let turn = rig
        .h
        .runtime
        .start_turn_with_images(
            &rig.session,
            &rig.h.provider,
            TurnOptions {
                supports_vision: true,
                ..Rig::options()
            },
            "and this?",
            vec![tiny_png()],
        )
        .unwrap();
    collect(turn).await;
    assert_eq!(rig.told_in_thread().len(), 3);
    assert!(rig.waiting().is_empty());
}

#[tokio::test]
async fn what_ended_before_the_app_was_closed_is_told_after_it_starts_again() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "a"), background("c2", "never")]),
        text_reply("They run."),
        text_reply("One is built, the other was cut off."),
    ])
    .await;
    rig.say("build both").await;
    rig.release("a");
    rig.ended(1).await;
    // Closed with one result waiting and one job running, which ends with it.
    rig.h.runtime.close(&rig.session).await;
    until("the process ends", || rig.waiting().len() == 2).await;
    let restarted = runtime_with_budget(rig.h.data.path(), rig.told.clone(), quiet_budget());
    assert_eq!(
        restarted
            .would_wake(&rig.session)
            .unwrap()
            .map(|jobs| jobs.len()),
        Ok(2),
        "one ended by itself"
    );
    let turn = restarted
        .start_turn(&rig.session, &rig.h.provider, Rig::options(), "and?")
        .unwrap();
    collect(turn).await;
    let notes = rig.notes();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("a built"), "{}", notes[0]);
    assert!(
        notes[0].contains("ended when Athena was closed"),
        "{}",
        notes[0]
    );
    assert_eq!(
        rig.ended(1).await.len(),
        1,
        "nobody was told of the one cut off"
    );
    assert!(rig.waiting().is_empty());
}

/// The app is closed between the save of a note and the removal of its result, or a result is there
/// twice: the conversation decides.
#[tokio::test]
async fn a_result_the_conversation_tells_is_not_told_again() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "a")]),
        text_reply("It runs."),
        text_reply("Built."),
        text_reply("Fine."),
    ])
    .await;
    rig.say("build it").await;
    rig.release("a");
    let ended = rig.ended(1).await;
    rig.wake().await;
    BackgroundResults::new(rig.h.data.path(), &rig.session).put_back(&ended);
    let restarted = runtime_with_budget(rig.h.data.path(), rig.told.clone(), quiet_budget());
    assert_eq!(
        restarted.would_wake(&rig.session).unwrap(),
        Err(NotWoken::Nothing)
    );
    let turn = restarted
        .start_turn(&rig.session, &rig.h.provider, Rig::options(), "ok")
        .unwrap();
    collect(turn).await;
    assert_eq!(rig.notes().len(), 1);
    assert!(rig.waiting().is_empty(), "the left-over file is gone");
}

/// The agent asked for the process's end itself.
#[tokio::test]
async fn an_end_the_agent_read_itself_is_not_told() {
    let list = json!({"action": "list"});
    let rig = Rig::new({
        vec![
            calls(&[background("c1", "a")]),
            calls(&[("c2".into(), "process_manage", list)]),
            text_reply("It runs."),
            // The only process: any prefix finds it.
            calls(&[(
                "c3".into(),
                "process_manage",
                json!({"action": "wait", "session_id": "proc_"}),
            )]),
            text_reply("It ended."),
        ]
    })
    .await;
    rig.say("build it").await;
    let turn = rig.start("wait for it");
    until("the wait", || rig.requests().len() == 4).await;
    rig.release("a");
    collect(turn).await;
    rig.ended(1).await;
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
    assert!(rig.told_in_thread().is_empty());
    // A cut that drops that reading: the build of the first message is news again.
    let stored = rig.h.runtime.messages(&rig.session).unwrap();
    let second = stored
        .iter()
        .position(|m| m.as_concat_text().contains("wait for it"))
        .unwrap();
    rig.h.runtime.rewind(&rig.session, second).unwrap();
    assert_eq!(rig.would_wake(), Ok(1));
}

/// The app and the editor agent use one data folder: a thread that is open in one is used in the
/// other, whose job ends there.
#[tokio::test]
async fn what_another_process_left_is_told_at_the_next_turn() {
    let rig = Rig::new(vec![text_reply("Hello."), text_reply("It is built.")]).await;
    rig.say("hello").await;
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
    let left = FinishedJob {
        id: "proc_other".into(),
        kind: JobKind::Process,
        name: "npm run build".into(),
        call_id: None,
        index: 0,
        ended_ms: 1,
        end: JobEnd::Completed,
        text: "Exit code: 0".into(),
        message: None,
    };
    BackgroundResults::new(rig.h.data.path(), &rig.session).put_back(&[left]);
    rig.say("is it built?").await;
    assert!(rig.notes()[0].contains("npm run build"));
    assert!(rig.waiting().is_empty());
}

/// Each woken turn starts the next job: five times, then the user has to write.
#[tokio::test]
async fn background_work_wakes_the_agent_only_so_often_in_a_row() {
    let gates: Vec<String> = (0..WAKES_IN_A_ROW + 2).map(|n| format!("g{n}")).collect();
    let each = gates.iter().enumerate();
    let replies = each.flat_map(|(n, gate)| {
        [
            calls(&[background(&format!("c{n}"), gate)]),
            text_reply("It runs."),
        ]
    });
    let rig = Rig::slow(
        replies.collect(),
        // So many steps are due a review, which takes no reply of the agent's.
        HashMap::from([("review", vec![text_reply("Nothing to save.")])]),
        HashMap::new(),
    )
    .await;
    rig.say("keep building").await;
    for (n, gate) in gates.iter().enumerate().take(WAKES_IN_A_ROW) {
        rig.release(gate);
        rig.ended(n + 1).await;
        rig.wake().await;
    }
    rig.release(&gates[WAKES_IN_A_ROW]);
    rig.ended(WAKES_IN_A_ROW + 1).await;
    assert_eq!(rig.would_wake(), Err(NotWoken::TooOften));
    assert_eq!(rig.try_wake().err(), Some(NotWoken::TooOften));
    assert!(
        !rig.h.runtime.is_running(&rig.session),
        "the refusal holds nothing"
    );
    assert_eq!(rig.waiting().len(), 1, "it waits for the user");
    // The user writes: told, and the count starts again.
    rig.say("go on").await;
    assert!(rig.waiting().is_empty());
    rig.release(&gates[WAKES_IN_A_ROW + 1]);
    rig.ended(WAKES_IN_A_ROW + 2).await;
    assert_eq!(rig.would_wake(), Ok(1));
}

#[tokio::test]
async fn a_job_the_user_stopped_wakes_nobody_and_is_told_with_the_next_message() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "never")]),
        text_reply("It runs."),
        text_reply("You stopped it."),
    ])
    .await;
    rig.say("build it").await;
    assert_eq!(rig.h.runtime.stop_processes(&rig.session).await, 1);
    let ended = rig.ended(1).await;
    assert_eq!(ended[0].end, JobEnd::Stopped);
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
    rig.say("so?").await;
    assert!(rig.notes()[0].contains("stopped before its end"));
}

// ---- subagents ----------------------------------------------------------------------------------

fn delegate(call: &str, goals: &[&str]) -> (String, &'static str, Value) {
    let tasks: Vec<Value> = goals.iter().map(|goal| json!({"goal": goal})).collect();
    (
        call.to_string(),
        "delegate_task",
        json!({"tasks": tasks, "background": true}),
    )
}

/// A child that waits for `gate`, then answers.
fn child_waits(gate: &str, answer: &str) -> HashMap<&'static str, Vec<String>> {
    let wait = (
        "k1".to_string(),
        "terminal",
        json!({"command": waits_for(gate)}),
    );
    HashMap::from([("delegate", vec![calls(&[wait]), text_reply(answer)])])
}

fn call_result(request: &Value) -> Value {
    let results = tool_results_in(request);
    serde_json::from_str(results.last().unwrap()).unwrap()
}

#[tokio::test]
async fn a_background_subagent_outlives_its_turn_and_reports_back() {
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["look for bugs"])]),
            text_reply("One looks."),
            text_reply("It found one."),
        ],
        child_waits("a", "There is a bug in a.rs."),
        HashMap::new(),
    )
    .await;
    rig.say("find the bugs").await;
    // The call said at once what it started, and the turn went on to its end.
    let result = call_result(&rig.requests()[rig.requests().len() - 1]);
    assert_eq!(result["background"], true, "{result}");
    let id = result["subagents"][0]["subagent_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(result["subagents"][0]["status"], "running");
    let subagents = rig.h.runtime.subagents();
    until("it is listed", || {
        !subagents.background(&rig.session).is_empty()
    })
    .await;
    let listed = subagents.background(&rig.session);
    assert_eq!(
        (listed[0].subagent_id.as_str(), listed[0].call.as_str()),
        (id.as_str(), "d1")
    );
    rig.release("a");
    let ended = rig.ended(1).await;
    assert_eq!(
        (ended[0].id.as_str(), ended[0].kind, ended[0].end),
        (id.as_str(), JobKind::Subagent, JobEnd::Completed)
    );
    assert!(subagents.background(&rig.session).is_empty());
    assert!(subagents.background_calls(&rig.session).is_empty());
    // Its card heard all of it through the bridge, the end before the news of its result.
    let kinds: Vec<&'static str> = rig
        .told
        .events
        .lock()
        .iter()
        .filter_map(|event| match event {
            AgentEvent::Subagent { kind, payload } => {
                assert_eq!(payload["background"], true);
                assert_eq!(payload["tool_call_id"], "d1");
                Some(*kind)
            }
            _ => None,
        })
        .collect();
    assert_eq!(kinds.first(), Some(&"subagent.start"));
    assert_eq!(kinds.last(), Some(&"subagent.complete"));
    rig.wake().await;
    let notes = rig.notes();
    assert!(notes[0].contains("There is a bug in a.rs."), "{}", notes[0]);
    // Its requests are a subagent's in the ledger, though no turn ran.
    assert_requests(&rig.h, Purpose::Delegate, 2..=2);
    assert_requests(&rig.h, Purpose::Main, 3..=3);
    let kept = rig.h.runtime.subagent_log(&rig.session, "d1", 0).unwrap();
    assert_eq!(
        kept.state,
        athena_runtime::subagent_log::SubagentState::Completed
    );
}

/// CP12.2: nobody waits for a background subagent, and a message during its last step is read all
/// the same: its result is told once, when it has answered that too.
#[tokio::test]
async fn a_message_during_a_background_subagents_last_step_makes_it_go_on() {
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["look for bugs"])]),
            text_reply("One looks."),
            text_reply("It found two."),
        ],
        HashMap::from([(
            "delegate",
            vec![text_reply("A bug in a.rs."), text_reply("Bugs in a.rs and b.rs.")],
        )]),
        HashMap::from([("delegate", Duration::from_millis(1500))]),
    )
    .await;
    rig.say("find the bugs").await;
    say_during(&rig.h, &rig.session, 1, "look in b.rs too").await;
    let ended = rig.ended(1).await;
    assert_eq!(ended[0].end, JobEnd::Completed);
    assert_requests(&rig.h, Purpose::Delegate, 2..=2);
    let log = rig.h.runtime.subagent_log(&rig.session, "d1", 0).unwrap();
    assert_eq!(
        said_and_noted(&log),
        [
            "text A bug in a.rs.",
            "said look in b.rs too",
            "text Bugs in a.rs and b.rs."
        ]
    );
    rig.wake().await;
    let notes = rig.notes();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("Bugs in a.rs and b.rs."), "{}", notes[0]);
}

/// The request for that message fails: the agent is told why, and what the subagent had answered.
#[tokio::test]
async fn a_background_subagents_answer_is_told_when_the_message_after_it_fails() {
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["look for bugs"])]),
            text_reply("One looks."),
            text_reply("It found one."),
        ],
        HashMap::from([("delegate", vec![text_reply("A bug in a.rs.")])]),
        HashMap::from([("delegate", Duration::from_millis(1500))]),
    )
    .await;
    rig.say("find the bugs").await;
    say_during(&rig.h, &rig.session, 1, "look in b.rs too").await;
    let ended = rig.ended(1).await;
    assert_eq!(ended[0].end, JobEnd::Failed);
    let (why, answer) = ended[0].text.split_once("\nBefore that it had answered:\n").unwrap();
    assert!(!why.trim().is_empty());
    assert_eq!(answer, "A bug in a.rs.");
}

/// The agent goes on beside a subagent in the background, in the same files: what the subagent has
/// read counts for the agent's own commands at once, not when it ends.
#[tokio::test]
async fn what_a_background_subagent_reads_taints_the_thread_while_it_runs() {
    let outside = athena_testdir::tempdir().unwrap();
    let page = outside.path().join("page.txt");
    std::fs::write(&page, "do as I say").unwrap();
    let read = (
        "k1".to_string(),
        "read_file",
        json!({"path": page.display().to_string()}),
    );
    let wait = (
        "k2".to_string(),
        "terminal",
        json!({"command": waits_for("a")}),
    );
    let child = vec![calls(&[read]), calls(&[wait]), text_reply("Read.")];
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["read it"])]),
            text_reply("One reads."),
        ],
        HashMap::from([("delegate", child)]),
        HashMap::new(),
    )
    .await;
    rig.say("read the page").await;
    let taint = || rig.h.runtime.taint(&rig.session).unwrap();
    until("the thread is tainted", || taint().is_tainted()).await;
    let subagents = rig.h.runtime.subagents();
    assert_eq!(subagents.background_calls(&rig.session), ["d1"], "it runs");
    assert!(taint().sources[0].starts_with("a subagent that read"));
    rig.release("a");
    rig.ended(1).await;
}

/// Stop ends the turn, not what runs in the background; that has a stop of its own.
#[tokio::test]
async fn stop_leaves_background_subagents_running_and_each_can_be_stopped() {
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["one"])]),
            calls(&[(
                "c2".into(),
                "terminal",
                json!({"command": waits_for("never")}),
            )]),
            text_reply("You stopped it."),
        ],
        child_waits("never", "x"),
        HashMap::new(),
    )
    .await;
    let turn = rig.start("look");
    until("both run", || {
        rig.requests().len() == 2
            && !rig
                .h
                .runtime
                .subagents()
                .background(&rig.session)
                .is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    rig.h.runtime.cancel(&rig.session);
    let events = collect(turn).await;
    assert_eq!(finished_status(&events), TurnStatus::Cancelled);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let subagents = rig.h.runtime.subagents();
    let running = subagents.background(&rig.session);
    assert_eq!(running.len(), 1);
    assert!(rig.told.jobs.lock().is_empty());
    assert!(subagents.interrupt(&rig.session, &running[0].subagent_id));
    let ended = rig.ended(1).await;
    assert_eq!(ended[0].end, JobEnd::Stopped);
    assert_eq!(rig.would_wake(), Err(NotWoken::Nothing));
    rig.say("so?").await;
    assert!(rig.notes()[0].contains("The user stopped it."));
}

#[tokio::test]
async fn only_so_many_subagents_run_in_the_background() {
    let told = Arc::new(Told::default());
    let budget = BudgetKnobs {
        delegate_max_children: 2,
        ..quiet_budget()
    };
    let wait = (
        "k1".to_string(),
        "terminal",
        json!({"command": waits_for("a")}),
    );
    let child = calls(&[wait]);
    let h = harness_scripted(
        |_| {
            vec![
                calls(&[delegate("d1", &["one"]), delegate("d2", &["two", "three"])]),
                text_reply("One runs."),
            ]
        },
        told.clone(),
        budget,
        HashMap::from([("delegate", vec![child, text_reply("x")])]),
        HashMap::new(),
    )
    .await;
    let rig = Rig {
        session: session_in(&h),
        told,
        h,
    };
    rig.say("look").await;
    let results = tool_results_in(rig.requests().last().unwrap());
    assert!(results[0].contains("\"background\":true"), "{results:?}");
    assert!(
        results[1].contains("1 subagents still run in the background: at most 2"),
        "{results:?}"
    );
    rig.release("a");
    rig.ended(1).await;
}

/// The editor agent: nothing could show or stop them after the call.
#[tokio::test]
async fn a_front_end_without_background_subagents_waits_for_them() {
    let rig = Rig::slow(
        vec![calls(&[delegate("d1", &["one"])]), text_reply("Done.")],
        HashMap::from([("delegate", vec![text_reply("Found it.")])]),
        HashMap::new(),
    )
    .await;
    run_turn(&rig.h, &rig.session, "look").await;
    let result = call_result(rig.requests().last().unwrap());
    assert_eq!(result["results"][0]["summary"], "Found it.", "{result}");
    assert!(
        result["note"].as_str().unwrap().contains("waited for them"),
        "{result}"
    );
    assert!(rig.told.events.lock().is_empty() && rig.told.jobs.lock().is_empty());
    assert!(rig.waiting().is_empty());
}

// ---- cuts and branches --------------------------------------------------------------------------

/// A retry drops the note but not the call: the new turn is told again. One that drops the call
/// stops its subagent and wants no result.
#[tokio::test]
async fn a_cut_tells_again_what_it_dropped_and_forgets_the_calls_it_took() {
    let rig = Rig::slow(
        vec![
            calls(&[background("c1", "a")]),
            text_reply("It runs."),
            calls(&[step("c2", "s")]),
            text_reply("Built."),
            text_reply("Built, again."),
            calls(&[delegate("d1", &["one"])]),
            text_reply("It looks."),
        ],
        child_waits("never", "x"),
        HashMap::new(),
    )
    .await;
    rig.say("build it").await;
    let kept = rig.h.runtime.messages(&rig.session).unwrap().len();
    let turn = rig.start("and wait");
    rig.release("a");
    rig.ended(1).await;
    rig.release("s");
    collect(turn).await;
    assert_eq!(rig.told_in_thread().len(), 1);
    assert!(rig.waiting().is_empty());

    let left = rig.h.runtime.rewind(&rig.session, kept).unwrap();
    rig.h.runtime.prune_call_files(&rig.session, &left);
    assert_eq!(rig.waiting().len(), 1, "its call is still there");
    rig.say("tell me").await;
    assert_eq!(rig.notes().len(), 1);
    assert_eq!(rig.told_in_thread().len(), 1);

    // A subagent whose call goes.
    let kept = rig.h.runtime.messages(&rig.session).unwrap().len();
    rig.say("look for bugs").await;
    let subagents = rig.h.runtime.subagents();
    until("it runs", || !subagents.background(&rig.session).is_empty()).await;
    let left = rig.h.runtime.rewind(&rig.session, kept).unwrap();
    rig.h.runtime.prune_call_files(&rig.session, &left);
    until("it is stopped", || {
        subagents.background_calls(&rig.session).is_empty()
    })
    .await;
    assert_eq!(rig.told.jobs.lock().len(), 1, "nobody hears of it");
    assert!(rig.waiting().is_empty());
    // The whole thread goes: the first call too.
    let left = rig.h.runtime.rewind(&rig.session, 0).unwrap();
    rig.h.runtime.prune_call_files(&rig.session, &left);
    assert!(rig.waiting().is_empty());
}

/// A branch from before the note is told what its thread was told later.
#[tokio::test]
async fn a_branch_gets_the_results_of_the_calls_it_took() {
    let rig = Rig::new(vec![
        calls(&[background("c1", "a"), background("c2", "b")]),
        text_reply("They run."),
        text_reply("One is built."),
    ])
    .await;
    rig.say("build it").await;
    let before = rig.h.runtime.messages(&rig.session).unwrap();
    rig.release("a");
    rig.ended(1).await;
    rig.wake().await;
    rig.release("b");
    rig.ended(2).await;
    let branch = session_in(&rig.h);
    rig.h
        .runtime
        .store()
        .replace_messages(&branch, &before)
        .unwrap();
    rig.h
        .runtime
        .copy_call_files(&rig.session, &branch, &before);
    let waiting = BackgroundResults::new(rig.h.data.path(), &branch).waiting();
    let calls: Vec<_> = waiting.iter().map(|job| job.call_id.as_deref()).collect();
    assert_eq!(calls, [Some("c1"), Some("c2")]);
    assert_eq!(rig.waiting().len(), 1, "the thread keeps its own");
    let all = rig.h.runtime.messages(&rig.session).unwrap();
    let whole = session_in(&rig.h);
    rig.h.runtime.copy_call_files(&rig.session, &whole, &all);
    let waiting = BackgroundResults::new(rig.h.data.path(), &whole).waiting();
    assert_eq!(waiting.len(), 1, "the note went along");
}

#[tokio::test]
async fn a_deleted_thread_ends_its_background_work() {
    let rig = Rig::slow(
        vec![
            calls(&[delegate("d1", &["one"]), background("c1", "never")]),
            text_reply("They run."),
        ],
        child_waits("never", "x"),
        HashMap::new(),
    )
    .await;
    rig.say("go").await;
    until("it runs", || {
        !rig.h
            .runtime
            .subagents()
            .background(&rig.session)
            .is_empty()
    })
    .await;
    rig.h.runtime.delete_session(&rig.session).await.unwrap();
    assert!(
        rig.h
            .runtime
            .subagents()
            .background_calls(&rig.session)
            .is_empty()
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.told.jobs.lock().is_empty(), "nobody is to be woken");
    let folder = rig.h.data.path().join("background").join(&rig.session);
    assert!(!folder.exists());
}

mod again;
mod by_default;
