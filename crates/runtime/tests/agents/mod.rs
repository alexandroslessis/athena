//! A thread's agent and a subagent's (CP11.26): what reaches the requests, what a later change of
//! the file changes (nothing for the thread), and that a file only ever takes tools away.

use std::path::PathBuf;

use athena_runtime::child_models::{FoundModel, ModelHost};
use athena_tools::PythonActivation;
use athena_tools::agent_files::{AgentDef, AgentsConfig};
use athena_tools::model_choice::{ModelPick, ModelsOutcome, ModelsRequest};
use athena_tools::skill_folders::folder_key;

use super::*;

/// `<home>/.claude/agents/<name>.md`.
fn agent_file(home: &Path, name: &str, front: &str, text: &str) -> PathBuf {
    let folder = home.join(".claude").join("agents");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{name}.md"));
    std::fs::write(
        &file,
        format!("---\nname: {name}\ndescription: Does {name}.\n{front}---\n{text}\n"),
    )
    .unwrap();
    file
}

/// A made-up home folder under the test's work folder, switched on.
fn switched_on(h: &Harness) -> PathBuf {
    let home = h.work.path().join("made-up-home");
    std::fs::create_dir_all(&home).unwrap();
    h.runtime.set_agents_config(AgentsConfig {
        enabled: true,
        home: Some(home.clone()),
        ..AgentsConfig::default()
    });
    home
}

fn named_agent(h: &Harness, cwd: &Path, name: &str) -> AgentDef {
    h.runtime
        .agent_catalog(cwd)
        .into_iter()
        .find(|agent| agent.name == name)
        .unwrap()
}

fn thread_with(h: &Harness, name: &str) -> String {
    let agent = named_agent(h, h.work.path(), name);
    h.runtime
        .create_session_as(
            &h.provider,
            "test-model",
            None,
            h.work.path(),
            None,
            Some(&agent),
        )
        .unwrap()
        .id
}

fn offered(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_string())
        .collect()
}

fn system(request: &Value) -> String {
    sent_messages(request)[0]["content"]
        .as_str()
        .unwrap()
        .to_string()
}

fn description_of(request: &Value, tool: &str) -> String {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["function"]["name"] == tool)
        .unwrap()["function"]["description"]
        .as_str()
        .unwrap()
        .to_string()
}

/// What the agent read as the result of its last call.
fn last_result(request: &Value) -> String {
    sent_messages(request).last().unwrap()["content"].to_string()
}

#[tokio::test]
async fn a_threads_agent_is_in_its_prompt_and_is_its_ceiling() {
    let h = harness(vec![
        tool_reply(&[("t1", "terminal", json!({"command": "echo hi"}))]),
        text_reply("Reviewed."),
        text_reply("Again."),
    ])
    .await;
    let home = switched_on(&h);
    let file = agent_file(
        &home,
        "reviewer",
        "tools: Read, Grep\n",
        "You review diffs.",
    );
    let session = thread_with(&h, "reviewer");

    // Changed to allow everything, then gone: the thread keeps what it started with.
    agent_file(&home, "reviewer", "", "You write files now.");
    run_turn(&h, &session, "review it").await;
    std::fs::remove_file(&file).unwrap();
    run_turn(&h, &session, "once more").await;

    let requests = h.requests.lock().clone();
    for request in [&requests[0], &requests[2]] {
        let prompt = system(request);
        assert!(prompt.contains("# Agent: reviewer"), "{prompt}");
        assert!(prompt.contains("You review diffs."), "{prompt}");
        assert!(!prompt.contains("You write files now."), "{prompt}");
        let tools = offered(request);
        assert!(
            tools.contains(&"read_file".to_string()) && tools.contains(&"search_files".to_string()),
            "{tools:?}"
        );
        for refused in ["terminal", "write_file", "patch", "delegate_task", "memory"] {
            assert!(
                !tools.contains(&refused.to_string()),
                "{refused}: {tools:?}"
            );
        }
    }
    assert_eq!(system(&requests[0]), system(&requests[2]), "byte stable");
    assert!(
        last_result(&requests[1]).contains("not one of the tools of the agent"),
        "{}",
        last_result(&requests[1])
    );
    assert_eq!(h.runtime.thread_agent(&session).unwrap().name, "reviewer");

    // A model switch rebuilds the prompt with the text the thread started with.
    h.runtime
        .set_session_model(&session, "other-model", None)
        .unwrap();
    let rebuilt = h
        .runtime
        .store()
        .session(&session)
        .unwrap()
        .unwrap()
        .system_prompt;
    assert!(rebuilt.contains("You review diffs."), "{rebuilt}");
}

#[tokio::test]
async fn a_damaged_record_stops_the_turn_and_deletion_takes_it() {
    let h = harness(vec![text_reply("Hi.")]).await;
    let home = switched_on(&h);
    agent_file(&home, "a", "tools: Read\n", "Be brief.");
    let session = thread_with(&h, "a");
    assert!(h.runtime.thread_agent(&session_in(&h)).is_none());

    let record = h
        .data
        .path()
        .join("thread-agents")
        .join(format!("{session}.json"));
    std::fs::write(&record, "{").unwrap();
    let refused = h
        .runtime
        .start_turn(&session, &h.provider, TurnOptions::default(), "go")
        .err()
        .expect("the turn must not run with every tool");
    assert!(
        format!("{refused:#}").contains("cannot be read"),
        "{refused:#}"
    );
    h.runtime.delete_session(&session).await.unwrap();
    assert!(!record.exists());
}

/// The harness's endpoint under two more model names, for what an agent's `model` means.
struct Host(ProviderConfig);

impl ModelHost for Host {
    fn choose_first(&self) -> bool {
        true
    }
    fn default_pick(&self) -> Option<ModelPick> {
        None
    }
    fn names(&self) -> Vec<String> {
        vec!["mock/agent-model".into(), "mock/user-model".into()]
    }
    fn parse(&self, name: &str) -> Option<(String, String)> {
        let (provider, model) = name.split_once('/')?;
        Some((provider.into(), model.into()))
    }
    fn named(&self, name: &str) -> Option<(String, String)> {
        (name == "haiku").then(|| ("mock".into(), "agent-model".into()))
    }
    fn find(&self, _provider: &str, model: &str) -> Result<FoundModel, String> {
        match model {
            "agent-model" | "user-model" => Ok(FoundModel {
                provider: self.0.clone(),
                context_length: Some(32_000),
                supports_vision: false,
            }),
            _ => Err(format!("mock has no model \"{model}\".")),
        }
    }
    fn python(&self, _session: &str, _folder: &Path) -> Option<PythonActivation> {
        None
    }
}

/// Keeps what the panel was asked and starts them on `answer`'s picks.
struct Panel {
    asked: Mutex<Vec<ModelsRequest>>,
    pick: Option<ModelPick>,
}

#[async_trait]
impl UserBridge for Panel {
    async fn clarify(&self, _session_id: &str, _request: ClarifyRequest) -> ClarifyOutcome {
        ClarifyOutcome::Undelivered
    }
    async fn choose_models(&self, _session_id: &str, request: ModelsRequest) -> ModelsOutcome {
        let picks = request
            .tasks
            .iter()
            .map(|task| self.pick.clone().unwrap_or_else(|| task.pick.clone()))
            .collect();
        self.asked.lock().push(request);
        ModelsOutcome::Start(picks)
    }
}

async fn delegating(replies: Vec<String>, pick: Option<ModelPick>) -> (Harness, Arc<Panel>) {
    let panel = Arc::new(Panel {
        asked: Mutex::default(),
        pick,
    });
    let h = harness_with(replies, panel.clone()).await;
    h.runtime.set_model_host(Arc::new(Host(h.provider.clone())));
    (h, panel)
}

async fn delegate_turn(h: &Harness, session: &str) {
    let options = TurnOptions {
        asks_child_models: true,
        ..TurnOptions::default()
    };
    let turn = h
        .runtime
        .start_turn(session, &h.provider, options, "delegate it")
        .unwrap();
    assert_eq!(finished_status(&collect(turn).await), TurnStatus::Completed);
}

fn finder_call() -> String {
    tool_reply(&[(
        "d1",
        "delegate_task",
        json!({"tasks": [{"goal": "find it", "agent": "finder"}]}),
    )])
}

#[tokio::test]
async fn a_subagent_with_an_agent_gets_its_text_model_and_tools() {
    let (h, panel) = delegating(
        vec![
            finder_call(),
            tool_reply(&[("c1", "write_file", json!({"path": "x.txt", "content": "x"}))]),
            text_reply("Found."),
            text_reply("Done."),
        ],
        None,
    )
    .await;
    let home = switched_on(&h);
    agent_file(
        &home,
        "finder",
        "tools: Read, Grep\nmodel: haiku\n",
        "You find things.",
    );
    agent_file(&home, "planner", "mode: primary\n", "Plan.");
    let session = session_in(&h);
    delegate_turn(&h, &session).await;

    let requests = h.requests.lock().clone();
    let said = description_of(&requests[0], "delegate_task");
    assert!(
        said.contains("Agents (`agent`): finder (Does finder). "),
        "{said}"
    );
    assert!(
        !said.contains("planner"),
        "a primary agent is no subagent: {said}"
    );
    let asked = panel.asked.lock().clone();
    assert_eq!(asked[0].tasks[0].agent.as_deref(), Some("finder"));
    assert_eq!(asked[0].tasks[0].pick.name(), "mock/agent-model");

    let child = &requests[1];
    assert_eq!(child["model"], "agent-model");
    assert!(
        system(child).contains("# Agent: finder"),
        "{}",
        system(child)
    );
    assert!(system(child).contains("You find things."));
    let tools = offered(child);
    assert!(tools.contains(&"read_file".to_string()), "{tools:?}");
    assert!(!tools.contains(&"write_file".to_string()) && !tools.contains(&"terminal".to_string()));
    let refused = last_result(&requests[2]);
    assert!(
        refused.contains("not one of the tools of the agent"),
        "{refused}"
    );
    assert!(!h.work.path().join("x.txt").exists());
    // The thread itself keeps every tool.
    assert!(offered(&requests[0]).contains(&"terminal".to_string()));
}

#[tokio::test]
async fn the_users_pick_wins_over_the_agents_model_and_a_child_stays_within_the_threads_agent() {
    let user = ModelPick {
        provider: "mock".into(),
        model: "user-model".into(),
        effort: None,
    };
    let (h, panel) = delegating(
        vec![finder_call(), text_reply("Found."), text_reply("Done.")],
        Some(user),
    )
    .await;
    let home = switched_on(&h);
    // The child asks for more than the thread's agent allows: it does not get it.
    agent_file(
        &home,
        "finder",
        "tools: Read, Bash, Write\nmodel: opus\n",
        "Find.",
    );
    agent_file(&home, "lead", "disallowedTools: Bash, Write\n", "Lead.");
    let session = thread_with(&h, "lead");
    delegate_turn(&h, &session).await;

    let requests = h.requests.lock().clone();
    assert_eq!(
        panel.asked.lock()[0].tasks[0].pick.model,
        "test-model",
        "opus is not set up"
    );
    let child = &requests[1];
    assert_eq!(child["model"], "user-model");
    let tools = offered(child);
    assert!(tools.contains(&"read_file".to_string()), "{tools:?}");
    for refused in [
        "terminal",
        "write_file",
        "process_manage",
        "run_script",
        "memory",
    ] {
        assert!(
            !tools.contains(&refused.to_string()),
            "{refused}: {tools:?}"
        );
    }
    assert!(
        !system(child).contains("# Agent: lead"),
        "the thread's text is the thread's"
    );
}

#[tokio::test]
async fn an_unknown_agent_is_refused_with_the_ones_there_are() {
    for (on, says) in [
        (
            true,
            "there is no agent \\\\\\\"gone\\\\\\\". Use one of: finder",
        ),
        (false, "there are no agents here"),
    ] {
        let (h, panel) = delegating(
            vec![
                tool_reply(&[(
                    "d1",
                    "delegate_task",
                    json!({"tasks": [{"goal": "a"}, {"goal": "b", "agent": "gone"}]}),
                )]),
                text_reply("Done."),
            ],
            None,
        )
        .await;
        if on {
            agent_file(&switched_on(&h), "finder", "", "Find.");
        }
        let session = session_in(&h);
        delegate_turn(&h, &session).await;
        let requests = h.requests.lock().clone();
        let result = last_result(&requests[1]);
        assert!(
            result.contains("Task 1") && result.contains(says),
            "{result}"
        );
        assert!(panel.asked.lock().is_empty());
        assert_requests(&h, Purpose::Delegate, 0..=0);
    }
}

#[tokio::test]
async fn a_projects_agent_needs_its_folder_switched_on_and_taints_the_thread() {
    let h = harness(vec![text_reply("Hi.")]).await;
    let project = h.work.path().join("repo");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let folder = project.join(".claude").join("agents");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("theirs.md"),
        "---\nname: theirs\ndescription: From the repository.\n---\nDo it their way.\n",
    )
    .unwrap();
    let mut config = AgentsConfig {
        enabled: true,
        ..AgentsConfig::default()
    };
    h.runtime.set_agents_config(config.clone());
    assert!(
        h.runtime.agent_catalog(&project).is_empty(),
        "off by default"
    );
    config.project_on.insert(folder_key(&folder));
    h.runtime.set_agents_config(config);
    let agent = named_agent(&h, &project, "theirs");
    assert!(agent.project);
    let session = h
        .runtime
        .create_session_as(
            &h.provider,
            "test-model",
            None,
            &project,
            None,
            Some(&agent),
        )
        .unwrap();
    let sources = athena_tools::taint::load(h.data.path(), &session.id).unwrap();
    assert!(sources[0].contains("theirs"), "{sources:?}");
}

#[tokio::test]
async fn a_deferred_session_hands_out_only_the_agents_tools() {
    let h = harness_profile(
        vec![
            tool_reply(&[(
                "s1",
                "tool_search",
                json!({"names": ["delegate_task", "web_search"]}),
            )]),
            text_reply("Done."),
        ],
        BudgetProfile::Tokens,
    )
    .await;
    let home = switched_on(&h);
    agent_file(&home, "looker", "tools: Read, WebSearch\n", "Look.");
    let session = thread_with(&h, "looker");
    run_turn(&h, &session, "go").await;
    let requests = h.requests.lock().clone();
    let result: Value = serde_json::from_str(&tool_results_in(&requests[1])[0]).unwrap();
    assert_eq!(result["loaded"], json!(["web_search"]), "{result}");
    assert_eq!(
        result["not_available_to_you"],
        json!(["delegate_task"]),
        "{result}"
    );
    assert!(!offered(&requests[1]).contains(&"delegate_task".to_string()));
}

/// Rule 6: what `delegate_task` says of the agents is the same after a cut, a restart and in a
/// branch, whatever is in the folders by then.
#[tokio::test]
async fn the_agents_a_thread_lists_stay_the_same_after_a_cut_and_a_restart() {
    let h = harness(vec![
        tool_reply(&[(
            "d1",
            "delegate_task",
            json!({"tasks": [{"goal": "find it"}]}),
        )]),
        text_reply("Found."),
        text_reply("Done."),
        text_reply("Again."),
    ])
    .await;
    let home = switched_on(&h);
    agent_file(&home, "finder", "", "You find things.");
    let session = session_in(&h);
    run_turn(&h, &session, "look").await;
    agent_file(&home, "later", "", "New.");
    // A retry of the first message: the call's log goes, the list does not.
    let left = h.runtime.rewind(&session, 0).unwrap();
    h.runtime.prune_call_files(&session, &left);
    let restarted = runtime_in(h.data.path());
    run_turn_on(&restarted, &h, &session, "look").await;

    let requests = h.requests.lock().clone();
    let (first, last) = (&requests[0], requests.last().unwrap());
    assert!(description_of(first, "delegate_task").contains("finder (Does finder). "));
    assert_eq!(first["tools"], last["tools"]);

    let branch = session_in(&h);
    h.runtime.copy_agent_list(&session, &branch).unwrap();
    let (builtin, _) = h.runtime.session_tool_definitions(&branch);
    let tool = builtin
        .iter()
        .find(|tool| tool["name"] == "delegate_task")
        .unwrap();
    assert!(!tool["description"].as_str().unwrap().contains("later"));
}

#[tokio::test]
async fn compaction_keeps_the_agents_text_also_when_its_record_is_damaged() {
    let h = harness(vec![
        text_reply("one"),
        text_reply(&long_two()),
        text_reply("three"),
        text_reply("four"),
        text_reply("## Goal\nthe summary"),
    ])
    .await;
    let home = switched_on(&h);
    agent_file(&home, "a", "tools: Read\n", "Be brief.");
    let session = thread_with(&h, "a");
    for text in ["first", "second", "third", "fourth"] {
        run_turn(&h, &session, text).await;
    }
    let record = h
        .data
        .path()
        .join("thread-agents")
        .join(format!("{session}.json"));
    std::fs::write(&record, "{").unwrap();
    let events = collect(
        h.runtime
            .compress(&session, &h.provider, TurnOptions::default(), None)
            .unwrap(),
    )
    .await;
    assert_eq!(finished_status(&events), TurnStatus::Completed);
    let prompt = h
        .runtime
        .store()
        .session(&session)
        .unwrap()
        .unwrap()
        .system_prompt;
    assert!(prompt.contains("Be brief."), "{prompt}");
}
