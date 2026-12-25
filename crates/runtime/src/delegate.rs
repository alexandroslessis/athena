//! The `delegate_task` (`tools/delegate_tool*.py`, MIT): each task gets
//! a subagent with its own conversation, terminal session and step budget; they run in parallel
//! and only their final summaries return. Children run the same turn pipeline
//! as the parent, with the parent's prompt (no memory) plus the subagent block, and can't
//! delegate or write memory.
//!
//! **What a child asks goes to the user, in the parent's thread** (CP11.22, [`ChildBridge`]): its
//! questions and its approvals carry its name, and the answer comes back to the call that asked.
//! What asks is the parent's: its permission mode as it is at that moment, what the user allowed for
//! the thread, its reviewer in Auto (`SessionTools::following`). The children run inside one call of
//! the parent's; one that waits for the user holds up neither its siblings nor Stop, and a wait
//! that is dropped (the child or the turn was stopped) takes its question back.
//!
//! **Each child has its own model** (CP11.23, `child_models.rs`): its provider and key, effort,
//! window, prompt and compaction summaries. The user is asked first, unless Settings, YOLO or a
//! front end without the panel says otherwise ([`Delegator::choose`]); what was picked is looked up
//! after the answer, and one that cannot run stops the whole call before anything started.
//!
//! **A task may name an agent** (CP11.26, `agents.rs`): the child gets its text, its model unless
//! the call or the user says another, and only those of the thread's tools its file leaves.
//!
//! **A message from the user goes in at the child's next step** (`ops::DeliverSteer`), and one that
//! comes during its last step makes it go on (CP12.2, `Subagents::go_on`): inside the call for a
//! child the call waits for. Its last reply is what the call hands in, and it is told so.
//!
//! **In the background** (CP11.25, [`Delegator::detach`]), the default since CP12.5: the call returns
//! at once and the children go on by themselves, also after the turn. Each has its own stop: the turn's
//! Stop does not reach it. What they do goes to the front end through the bridge
//! (`UserBridge::background_event`), what they came to waits for the agent (`background.rs`). With
//! `background: false` the call waits for them, for a result its next step needs. It always waits
//! under a front end that cannot show and stop them ([`Delegator::detaches`], the editor agent), and
//! says so.
//!
//! **A thread from before that** ([`Delegator::detaches_by_default`]) keeps the tool its cached
//! requests carry, word for word ([`waits_by_default`]), and there a call that does not say waits.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use async_trait::async_trait;
use athena_agent::events::AgentEvent;
use athena_agent::inference::InferenceRunner;
use athena_agent::operation::Emitter;
use athena_agent::retry::RetryEvent;
use athena_agent::tool::{ToolOperation, ToolProvider};
use athena_llm::conversation::Conversation;
use athena_llm::conversation::message::{Message, MessageContent, MessageErrorKind};
use athena_llm::model::ModelConfig;
use athena_store::Store;
use athena_tools::agent_files::{self, AgentDef, AgentsConfig};
use athena_tools::{
    ApprovalMode, Asker, ClarifyOutcome, ClarifyRequest, PythonActivation, SessionTools, UserBridge,
    approval::{ApprovalChoice, CommandApproval},
    background_results::{BackgroundResults, FinishedJob, JobEnd, JobKind, job_name, run_job_id},
    checkpoints::edits::EditOrigin,
    given_title,
    model_choice::{ModelTask, ModelsOutcome, ModelsRequest},
    title_or_goal,
};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, ErrorData, Role, Tool};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::agents::{self, ToolGate};
use crate::child_models::{self, ChildModel, ChildModels};
use crate::compress;
use crate::kept_child::{self, Hold, Keeper, Kept, KeptChild};
use crate::ops;
use crate::session::{OpenSession, TurnRuntime, TurnSession};
use crate::subagent_log::{self, Recorder, SubagentLog, SubagentState, SubagentSteps};

/// `DEFAULT_MAX_SUMMARY_CHARS`.
const MAX_SUMMARY_CHARS: usize = 24_000;
/// What the agent reads when the user chose "Don't start".
const DECLINED: &str = "The user chose not to start these subagents; nothing was started. Do not start them again unless the user asks. Go on without them, or ask the user how to continue.";
/// What it reads when the turn was stopped while the panel waited, if it reads anything: Stop is
/// not an answer about the subagents, so a later turn may start them.
const STOPPED: &str = "The turn was stopped before any of these subagents was started.";
/// What the agent reads of a background subagent that ran when Athena, or its thread, was closed.
const CLOSED: &str = "Athena was closed while it ran, which ended it. What it did until then is not told here: check that before you start it again.";
/// What the call that started background subagents answers beside their ids.
const DETACHED: &str = "They run in the background. You are told what they came to: of each at your next step while you work, else of all of them once the last has ended. Don't wait or poll for them, and don't do their work yourself: go on with something else, or say what you started and end your turn.";
/// What a call that did not say `background: false` answers where nothing can run on after it.
const JOINED: &str = "Background subagents are not available here, so this call waited for them: these are their results.";
/// What a subagent reads under a message that came after its last step, when it had answered: its
/// call hands in one reply, the last.
const NOT_HANDED_IN: &str = "[Your reply above has not been handed in yet. Act on this message, then give your final reply again, whole: only your last reply is handed in.]";
/// `DELEGATE_BLOCKED_TOOLS` that exist here.
pub const BLOCKED_TOOLS: &[&str] = &["delegate_task", "memory"];

/// `_COMPLETION_INSTRUCTIONS`.
const COMPLETION_INSTRUCTIONS: &str = "\nComplete this task using the tools available to you. When finished, provide a clear, concise summary of:\n- What you did\n- What you found or accomplished\n- Any files you created or modified\n- Any issues encountered\n\nImportant workspace rule: Never assume a repository lives at /workspace/... or any other container-style path unless the task/context explicitly gives that path. If no exact local path is provided, discover it first before issuing git/workdir-specific commands.\n\nKeep your final summary tight: lead with outcomes, prefer bullet points over paragraphs, and don't replay your whole process. Your response is returned to the parent agent as a summary, and overlong summaries crowd out the parent's context window.";

/// `_build_child_system_prompt` (leaf role). The project context files are already in the base
/// prompt the child gets, so they aren't repeated here.
pub fn child_prompt_block(context: Option<&str>, workspace: &Path) -> String {
    let mut parts =
        vec!["You are a focused subagent working on a specific delegated task.".to_string()];
    if let Some(context) = context.filter(|c| !c.trim().is_empty()) {
        parts.push(format!("\nCONTEXT:\n{context}"));
    }
    parts.push(format!(
        "\nWORKSPACE PATH:\n{}\nUse this exact path for local repository/workdir operations unless the task explicitly says otherwise.",
        athena_tools::display_path(workspace)
    ));
    parts.push(COMPLETION_INSTRUCTIONS.to_string());
    parts.join("\n")
}

/// Builds a child's own tools: its session id, working folder, scratch folder and way to the user.
pub type ChildTools =
    Arc<dyn Fn(&str, &Path, &Path, Arc<dyn UserBridge>) -> SessionTools + Send + Sync>;
/// The parent's system prompt without memory (the base of every child's prompt), for a provider's
/// model and its window.
pub type BasePrompt = Arc<dyn Fn(&str, &str, Option<usize>) -> Result<String> + Send + Sync>;

/// Everything a turn needs to start subagents.
pub struct Delegator {
    pub parent: Arc<OpenSession>,
    pub store: Arc<Store>,
    /// Where the children's logs are kept (`subagent_log.rs`).
    pub data_dir: std::path::PathBuf,
    /// What the children run on, and what else they can.
    pub models: Arc<ChildModels>,
    pub child_tools: ChildTools,
    /// The parent's way to the user; the children ask through it by name.
    pub bridge: Arc<dyn UserBridge>,
    /// MCP servers' tools, offered to the parent and inherited by children.
    pub mcp: Arc<crate::mcp::McpManager>,
    /// The running children, for the page to list, steer and stop (`subagents.rs`).
    pub subagents: Arc<crate::subagents::Subagents>,
    /// Tools the user switched off (Settings ▸ Tools) and the ones the thread's agent leaves
    /// out: children too.
    pub disabled: ToolGate,
    /// Where a task's agent is read from.
    pub agent_folders: AgentsConfig,
    /// The turn's budget knobs: how many children, their iteration budget, retry caps.
    pub budget: crate::budget::BudgetKnobs,
    /// The front end can show and stop subagents that run on after their turn; else every call waits
    /// for its own.
    pub detaches: bool,
    /// The parent is a deferred session (Phase 11): the children have no `skill_manage` either
    /// (the background review saves skills), and otherwise the whole small set, no `tool_search`.
    pub no_skill_manage: bool,
}

/// The parent's tools plus `delegate_task`.
pub struct DelegatingTools {
    pub inner: Arc<SessionTools>,
    pub delegator: Arc<Delegator>,
}

#[async_trait]
impl ToolProvider<TurnSession> for DelegatingTools {
    async fn tools(&self, session: &TurnSession) -> Result<Vec<Tool>> {
        let mut tools = self.inner.tools(session).await?;
        if let Some(delegate) = tools.iter_mut().find(|tool| tool.name == "delegate_task") {
            let names = self.delegator.model_names().await;
            let agent_names = self.delegator.agent_names().await;
            let said = delegate.description.clone().unwrap_or_default();
            let said = child_models::describe(&said, &names);
            delegate.description = Some(agents::describe(&said, &agent_names).into());
            if !self.delegator.takes_titles().await {
                let mut schema = Value::Object((*delegate.input_schema).clone());
                without_title(&mut schema);
                if let Value::Object(schema) = schema {
                    delegate.input_schema = Arc::new(schema);
                }
            }
            if !self.delegator.detaches_by_default().await {
                let said = delegate.description.as_deref().unwrap_or_default();
                delegate.description = Some(waits_by_default(said).into());
                let mut schema = Value::Object((*delegate.input_schema).clone());
                background_as_before(&mut schema);
                if let Value::Object(schema) = schema {
                    delegate.input_schema = Arc::new(schema);
                }
            }
        }
        tools.extend(self.delegator.mcp.tools());
        Ok(tools)
    }

    async fn call(
        &self,
        session: &TurnSession,
        request_id: &str,
        call: CallToolRequestParams,
        emit: &Emitter,
    ) -> Result<CallToolResult, ErrorData> {
        if call.name.starts_with("mcp__") {
            return Ok(call_mcp(&self.delegator.mcp, &self.inner, call).await);
        }
        let origin = edit_origin(session, request_id);
        if call.name != "delegate_task" {
            return self.inner.call_from(origin, request_id, call, emit).await;
        }
        let args = Value::Object(call.arguments.unwrap_or_default());
        let origin = origin.map(|origin| EditOrigin {
            within: Some(request_id.to_string()),
            ..origin
        });
        let result = self
            .delegator
            .delegate(&args, request_id, origin, emit)
            .await;
        let failed = result.get("success") == Some(&Value::Bool(false));
        let text = serde_json::to_string(&result).unwrap_or_default();
        Ok(if failed {
            CallToolResult::error(vec![ContentBlock::text(text)])
        } else {
            CallToolResult::success(vec![ContentBlock::text(text)])
        })
    }
}

/// Takes `title` out of `delegate_task`'s parameters: a thread from before CP12.1 keeps the tool
/// its cached requests carry (AGENTS.md, rule 6).
pub(crate) fn without_title(parameters: &mut Value) {
    if let Some(task) = parameters
        .pointer_mut("/properties/tasks/items/properties")
        .and_then(Value::as_object_mut)
    {
        // Not `remove`, which would put the last property in its place.
        task.shift_remove("title");
    }
}

/// What `delegate_task` says of its default, and what it said in its place before CP12.5.
const RETURNS: [&str; 2] = [
    "only its final summary returns. They run in the background: say what you started, then do other work or end your turn.",
    "only its final summary returns, in this call unless `background`.",
];
/// What it said of `background` then.
const BACKGROUND_BEFORE: &str = "Return at once; they run on, also after your turn. For long work you can go on without. Each result comes by itself in a [BACKGROUND WORK ENDED] message: at your next step, or as a new turn once yours is over. Never poll, wait for or redo it.";

/// What a call says of `background`; `None` when it does not say. A small model may write the word
/// as a string: taken for "not said", `"false"` would do the opposite of what it asks.
fn background_asked(args: &Value) -> Result<Option<bool>, String> {
    match args.get("background") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(said)) => Ok(Some(*said)),
        Some(Value::String(said)) if said.trim().eq_ignore_ascii_case("true") => Ok(Some(true)),
        Some(Value::String(said)) if said.trim().eq_ignore_ascii_case("false") => Ok(Some(false)),
        Some(_) => Err("`background` must be true or false.".to_string()),
    }
}

/// `delegate_task`'s description as a thread from before CP12.5 has it, where a call that does not
/// say `background` waits (AGENTS.md, rule 6).
pub(crate) fn waits_by_default(said: &str) -> String {
    let [now, before] = RETURNS;
    said.replacen(now, before, 1)
}

/// [`waits_by_default`] for the parameters.
pub(crate) fn background_as_before(parameters: &mut Value) {
    if let Some(said) = parameters.pointer_mut("/properties/background/description") {
        *said = json!(BACKGROUND_BEFORE);
    }
}

/// The message of the thread that holds the call, for the log of the files it writes
/// (`athena_tools::checkpoints::edits`).
pub(crate) fn edit_origin(session: &TurnSession, request_id: &str) -> Option<EditOrigin> {
    let message = session.conversation.messages().iter().rev().find(|m| {
        m.content
            .iter()
            .filter_map(MessageContent::as_tool_request)
            .any(|request| request.id == request_id)
    })?;
    Some(EditOrigin {
        session: session.id.clone(),
        message: message.id.clone()?,
        within: None,
    })
}

/// Calls an MCP tool. What a server returns is text the user didn't write, so the session is
/// tainted by it unless the server is marked `trusted` (errors count too: the text is the
/// server's).
async fn call_mcp(
    mcp: &crate::mcp::McpManager,
    tools: &SessionTools,
    call: CallToolRequestParams,
) -> CallToolResult {
    // Looked up before the call: a server that disconnects while answering drops its tool list,
    // and what it answered must still taint.
    let server = mcp.server_of(&call.name);
    let arguments = call.arguments.unwrap_or_default();
    let result = mcp.call(&call.name, arguments).await;
    if let Some((server, false)) = server {
        tools
            .mark_tainted(athena_tools::taint::mcp_source(&server))
            .await;
    }
    result
}

/// A child's tools: the session's own, minus the ones subagents can't use.
struct ChildToolProvider {
    inner: Arc<SessionTools>,
    mcp: Arc<crate::mcp::McpManager>,
    no_skill_manage: bool,
}

impl ChildToolProvider {
    fn blocked(&self, name: &str) -> bool {
        BLOCKED_TOOLS.contains(&name)
            || (self.no_skill_manage && name == athena_prompts::deferred::REVIEW_ONLY)
    }
}

#[async_trait]
impl ToolProvider<TurnSession> for ChildToolProvider {
    async fn tools(&self, session: &TurnSession) -> Result<Vec<Tool>> {
        let tools = self.inner.tools(session).await?;
        Ok(tools
            .into_iter()
            .filter(|tool| !self.blocked(tool.name.as_ref()))
            .chain(self.mcp.tools())
            .collect())
    }

    async fn call(
        &self,
        session: &TurnSession,
        request_id: &str,
        call: CallToolRequestParams,
        emit: &Emitter,
    ) -> Result<CallToolResult, ErrorData> {
        if call.name.starts_with("mcp__") {
            return Ok(call_mcp(&self.mcp, &self.inner, call).await);
        }
        if self.blocked(call.name.as_ref()) {
            let text = json!({"success": false, "error": format!("{} is not available to subagents.", call.name)});
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                text.to_string(),
            )]));
        }
        self.inner.call(session, request_id, call, emit).await
    }
}

/// A child's way to the user: the parent's, in the parent's session, with the child's name on what
/// it asks. Each child has its own, and waits in its own call: an answer can reach no other child.
pub struct ChildBridge {
    parent: Arc<dyn UserBridge>,
    session_id: String,
    asker: Asker,
}

#[async_trait]
impl UserBridge for ChildBridge {
    async fn clarify(&self, _session_id: &str, mut request: ClarifyRequest) -> ClarifyOutcome {
        request.asker = Some(self.asker.clone());
        self.parent.clarify(&self.session_id, request).await
    }

    async fn approve_command(
        &self,
        _session_id: &str,
        mut request: CommandApproval,
    ) -> ApprovalChoice {
        request.asker = Some(self.asker.clone());
        self.parent.approve_command(&self.session_id, request).await
    }

    async fn choose_models(&self, _session_id: &str, request: ModelsRequest) -> ModelsOutcome {
        self.parent.choose_models(&self.session_id, request).await
    }
}

/// `work` off the async workers.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(format!("Looking up the models failed: {e}.")))
}

fn new_subagent_id(index: usize) -> String {
    let unique = uuid::Uuid::new_v4().simple().to_string();
    format!("sa-{index}-{}", &unique[..8])
}

/// A background child as the agent is told of its end; `result` is `run_child`'s. `again`: which run
/// of it that was, and the user's message that started it.
fn finished_job(
    subagent_id: &str,
    index: usize,
    title: &str,
    request_id: &str,
    result: &Value,
    again: Option<(u64, &str)>,
) -> FinishedJob {
    let said = |key: &str| {
        let text = result[key].as_str().unwrap_or_default().trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    let (end, text) = match result["status"].as_str() {
        Some("completed") => (JobEnd::Completed, said("summary").unwrap_or_default()),
        Some("interrupted") => {
            let so_far = said("summary").map(|text| format!("\nIts last words:\n{text}"));
            let text = format!("The user stopped it.{}", so_far.unwrap_or_default());
            (JobEnd::Stopped, text)
        }
        _ => {
            let error = said("error").unwrap_or_else(|| NO_ANSWER.into());
            // What it had answered before a message it failed on.
            let answered = said("summary").map(|text| format!("\nBefore that it had answered:\n{text}"));
            (JobEnd::Failed, format!("{error}{}", answered.unwrap_or_default()))
        }
    };
    let cut = match result["truncated"] == true {
        true => "\n(It was at its limit of steps; the work may not be complete.)",
        false => "",
    };
    FinishedJob {
        id: run_job_id(subagent_id, again.map_or(1, |(run, _)| run)),
        kind: JobKind::Subagent,
        name: job_name(title),
        call_id: Some(request_id.to_string()),
        index,
        ended_ms: subagent_log::now_ms() as i64,
        end,
        text: format!("{text}{cut}"),
        message: again.map(|(_, said)| said.to_string()),
    }
}

/// What the agent asks of one subagent.
struct Spec {
    index: usize,
    /// Its name for the user; may be empty.
    title: String,
    goal: String,
    context: Option<String>,
}

/// One task of a batch, as `run_child` takes it.
struct ChildTask<'a> {
    subagent_id: String,
    index: usize,
    task_count: usize,
    title: &'a str,
    goal: &'a str,
    context: Option<&'a str>,
    model: ChildModel,
    agent: Option<Arc<AgentDef>>,
    delegation_id: &'a str,
    /// It has a card in the thread, which shows and keeps what it does; a `/bg` has none.
    logged: bool,
    /// The message the child works for, for the files it writes; none for a `/bg`.
    origin: Option<EditOrigin>,
    /// It outlives the turn that started it.
    background: bool,
    /// It had ended and goes on.
    again: Option<Again>,
    /// Its files are this run's (`kept_child.rs`); taken here for a child that has none yet.
    hold: Option<Hold>,
}

/// What a child that had ended goes on with (`again.rs`).
pub(crate) struct Again {
    /// The user's message, as they wrote it.
    pub said: String,
    pub kept: Kept,
    /// Its log, open again, and the batch that opened it.
    pub log: Arc<parking_lot::Mutex<SubagentLog>>,
    pub opened: Arc<SubagentSteps>,
}

/// The messages of a conversation at some moment, to tell later ones from. Not by their ids alone:
/// some servers give every answer the same one.
#[derive(Default)]
struct Before(HashMap<(Option<String>, i64, bool), usize>);

impl Before {
    /// A compaction that hides or shortens a message leaves this.
    fn key(message: &Message) -> (Option<String>, i64, bool) {
        (message.id.clone(), message.created, message.role == Role::User)
    }

    fn of(messages: &[Arc<Message>]) -> Self {
        let mut all = HashMap::new();
        for message in messages {
            *all.entry(Self::key(message)).or_default() += 1;
        }
        Self(all)
    }

    /// Those of `messages`, which are in their order, that were not there.
    fn since(&self, mut messages: Vec<Arc<Message>>) -> Vec<Arc<Message>> {
        let mut left = self.0.clone();
        messages.retain(|message| match left.get_mut(&Self::key(message)) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        });
        messages
    }
}

impl Again {
    /// Its conversation with the message, and what was there before. Nothing of it is changed: the
    /// request repeats the last one, and the provider's cache holds.
    fn conversation(&mut self) -> (Conversation, Before) {
        let mut messages: Vec<Arc<Message>> =
            std::mem::take(&mut self.kept.messages).into_iter().map(Arc::new).collect();
        // It was cut off in a tool call: no provider takes a request without its result.
        if let Some(cut_off) = crate::agent_loop::interrupted_response(&messages) {
            messages.push(Arc::new(cut_off.with_generated_id_if_missing()));
        }
        let before = Before::of(&messages);
        let said = Message::user().with_text(&self.said);
        messages.push(Arc::new(said.with_generated_id_if_missing()));
        (Conversation::from_arcs(messages), before)
    }

    /// The ids of the calls it made.
    fn calls(&self) -> HashSet<String> {
        crate::background::call_ids(&self.kept.messages)
    }
}

/// `base` with `extra`'s fields over it (a subagent event's payload).
fn with(base: &Value, extra: Value) -> Value {
    let mut payload = base.clone();
    if let (Some(payload), Value::Object(extra)) = (payload.as_object_mut(), extra) {
        payload.extend(extra);
    }
    payload
}

/// Turns a child's events into the parent's: a progress line per tool call (the delegate_task
/// card), and the page's `subagent.*` events. Text and reasoning stream in pieces; each stretch
/// goes out as one `progress` / `thinking` event when the next tool call (or the end) comes. The
/// thread's card follows the `recorder`'s batches instead (CP11.21).
#[derive(Default)]
struct Relay {
    registry: Arc<crate::subagents::Subagents>,
    /// The parent's.
    session_id: String,
    subagent_id: String,
    base: Value,
    emit: Option<Emitter>,
    tool_call_id: String,
    index: usize,
    text: String,
    thinking: String,
    input_tokens: u64,
    output_tokens: u64,
    files_read: Vec<String>,
    files_written: Vec<String>,
    recorder: Option<Recorder>,
    /// The child's, where a message waits for its next step.
    state: ops::SharedTurnState,
}

impl Relay {
    /// Takes the child's events in until it has ended.
    async fn run(mut self, mut events: mpsc::UnboundedReceiver<AgentEvent>) -> Self {
        let every = |period| {
            let mut timer = tokio::time::interval(period);
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            timer
        };
        let (mut flush, mut save) = (every(subagent_log::FLUSH), every(subagent_log::SAVE));
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Some(event) => self.event(event),
                    None => break,
                },
                _ = flush.tick(), if self.recorder.as_ref().is_some_and(Recorder::has_news) => {
                    if let Some(recorder) = &mut self.recorder {
                        recorder.flush();
                    }
                }
                _ = save.tick(), if self.recorder.is_some() => {
                    if let Some(recorder) = &mut self.recorder {
                        recorder.save_if_behind();
                    }
                }
            }
        }
        self.flush();
        // The child was stopped with a message still waiting. Said here, as the turn's Stop drops
        // the child's run before anything after it: only this task is left then.
        if let Some(recorder) = &mut self.recorder
            && let Some(text) = self.state.lock().pending_steer.take()
        {
            recorder.unread(&text);
        }
        self
    }

    fn send(&self, kind: &'static str, extra: Value) {
        if let Some(emit) = &self.emit {
            emit.emit(AgentEvent::Subagent {
                kind,
                payload: with(&self.base, extra),
            });
        }
    }

    fn flush(&mut self) {
        let thinking = std::mem::take(&mut self.thinking);
        if !thinking.trim().is_empty() {
            self.send("subagent.thinking", json!({"text": thinking.trim()}));
        }
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() {
            self.send("subagent.progress", json!({"text": text.trim()}));
        }
    }

    fn event(&mut self, event: AgentEvent) {
        if let Some(recorder) = &mut self.recorder {
            recorder.event(&event);
        }
        match event {
            // A warning from the child's tools ("ran after reading untrusted content") belongs in
            // the parent's transcript.
            AgentEvent::Status { kind, text } => {
                if let Some(emit) = &self.emit {
                    emit.emit(AgentEvent::Status { kind, text });
                }
            }
            AgentEvent::Usage(usage) => {
                self.input_tokens += usage.usage.input_tokens.unwrap_or(0).max(0) as u64;
                self.output_tokens += usage.usage.output_tokens.unwrap_or(0).max(0) as u64;
            }
            AgentEvent::Message(message) if message.role == Role::Assistant => {
                for content in &message.content {
                    match content {
                        MessageContent::Text(t) if !t.text.is_empty() => {
                            self.text.push_str(&t.text);
                            self.registry.append_tail(&self.session_id, &self.subagent_id, &t.text);
                        }
                        MessageContent::Thinking(t) if !t.thinking.is_empty() => {
                            self.thinking.push_str(&t.thinking);
                        }
                        MessageContent::ToolRequest(request) => {
                            let Ok(call) = &request.tool_call else {
                                continue;
                            };
                            self.flush();
                            let args = call.arguments.clone().unwrap_or_default();
                            let detail = tool_detail(&args);
                            if let Some(emit) = &self.emit {
                                emit.emit(AgentEvent::SubagentProgress {
                                    tool_call_id: self.tool_call_id.clone(),
                                    task: self.index,
                                    text: progress_line(&call.name, &args),
                                });
                            }
                            let count = self.registry.tool_started(&self.session_id, &self.subagent_id, &call.name);
                            let path = args.get("path").and_then(Value::as_str).map(str::to_string);
                            match (call.name.as_ref(), path) {
                                ("read_file", Some(path)) if !self.files_read.contains(&path) => {
                                    self.files_read.push(path)
                                }
                                ("write_file" | "patch", Some(path))
                                    if !self.files_written.contains(&path) =>
                                {
                                    self.files_written.push(path)
                                }
                                _ => {}
                            }
                            // `read_file` with `paths` (Phase 10): each file it names.
                            if call.name.as_ref() == "read_file" {
                                for path in args
                                    .get("paths")
                                    .and_then(serde_json::Value::as_array)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(serde_json::Value::as_str)
                                {
                                    if !self.files_read.iter().any(|seen| seen == path) {
                                        self.files_read.push(path.to_string());
                                    }
                                }
                            }
                            self.registry.append_tail(
                                &self.session_id,
                                &self.subagent_id,
                                &format!("\n▸ {}\n", progress_line(&call.name, &args)),
                            );
                            self.send(
                                "subagent.tool",
                                json!({"tool_name": call.name, "tool_preview": detail, "tool_count": count,
                                       "status": "running"}),
                            );
                        }
                        _ => {}
                    }
                }
            }
            // Shown on the child's line of the card.
            AgentEvent::Retry(event) => self.send("subagent.retry", retry_payload(&event)),
            _ => {}
        }
    }
}

/// What a child that left neither an answer nor an error is said to have come to.
const NO_ANSWER: &str = "It ended without an answer.";

/// The child's last message of its own. One nobody is shown is not it: an empty reply after the
/// answer was written beside a todo list is hidden, and the answer is the message before
/// (`ops::EmptyResponseRecovery`).
fn last_said(messages: &[Arc<Message>]) -> Option<usize> {
    messages.iter().rposition(|m| {
        m.role == Role::Assistant && (m.is_user_visible() || m.is_agent_visible())
    })
}

/// The text of the reply at `at`, whole: one that a broken stream cut off is stored as its parts,
/// each but the first asked for with [`CONTINUE_NUDGE`].
fn whole_reply(messages: &[Arc<Message>], mut at: usize) -> String {
    let mut text = messages[at].as_concat_text();
    while crate::ops::goes_on(messages, at) {
        at -= 2;
        text.insert_str(0, &messages[at].as_concat_text());
    }
    text
}

/// The child's answer as it stands, whole; `None` when it has none, or its last request failed.
fn reply_of(messages: &[Arc<Message>]) -> Option<String> {
    let at = last_said(messages).filter(|&at| messages[at].error_kind().is_none())?;
    Some(whole_reply(messages, at)).filter(|reply| !reply.trim().is_empty())
}

/// Adds the user's `text` to a child whose run was over: their own words for the page, and for the
/// model, under them, what becomes of the reply it had `answered` with.
fn go_on_with(runtime: &TurnRuntime, emit: &Emitter, text: &str, answered: bool) -> Result<()> {
    let for_model = match answered {
        true => format!("{text}\n\n{NOT_HANDED_IN}"),
        false => text.to_string(),
    };
    let shown = Message::user().with_text(text).with_visibility(true, false);
    let read = Message::user().with_text(for_model).with_visibility(false, true);
    for message in [shown, read] {
        runtime.append(emit.message(message.with_generated_id_if_missing()))?;
    }
    Ok(())
}

/// What the child's conversation holds of this run: not the messages `before` it, and nothing a
/// compaction wrote.
fn of_run(child: &OpenSession, before: &Before) -> Vec<Arc<Message>> {
    let mut messages = before.since(child.conversation.lock().messages().to_vec());
    messages.retain(|message| !compress::wrote(message));
    messages
}

/// What went wrong, from the message a failed request leaves: its own account when it has text,
/// else the error it carries, else the notice (a used-up account is told in one, with neither
/// text nor error: `Message::from_provider_error`). Never empty: a card that says "Failed" and
/// nothing else leaves the user to guess.
fn failure(message: &Message) -> String {
    let said = |text: &str| (!text.trim().is_empty()).then(|| text.to_string());
    let content = &message.content;
    said(&message.as_concat_text())
        .or_else(|| said(&content.iter().find_map(|c| c.as_error())?.message))
        .or_else(|| {
            let notice = content.iter().find_map(|c| c.as_system_notification())?;
            let text = said(&notice.msg)?;
            Some(match message.error_kind() {
                Some(MessageErrorKind::CreditsExhausted) => {
                    format!("The provider's credits are used up. {text}")
                }
                _ => text,
            })
        })
        .unwrap_or_else(|| "The model's provider failed and gave no reason.".into())
}

/// A child's [`RetryEvent`] for the card: `state` is `waiting`, `trying` or `over`.
fn retry_payload(event: &RetryEvent) -> Value {
    match event {
        RetryEvent::Waiting {
            error,
            attempt,
            of,
            wait,
            ..
        } => json!({"state": "waiting", "error": error, "attempt": attempt, "of": of,
                    "wait_ms": wait.as_millis() as u64}),
        RetryEvent::Trying { attempt, of } => {
            json!({"state": "trying", "attempt": attempt, "of": of})
        }
        RetryEvent::Over => json!({"state": "over"}),
    }
}

/// The detail of a child's tool call: its command, path, query… on one short line.
fn tool_detail(args: &serde_json::Map<String, Value>) -> String {
    let detail = [
        "command",
        "path",
        "query",
        "pattern",
        "urls",
        "image_url",
        "name",
    ]
    .iter()
    .find_map(|key| args.get(*key))
    .map(|value| match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
    .unwrap_or_default();
    let detail: String = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    detail.chars().take(80).collect()
}

/// A short label for a child's tool call in the progress line.
fn progress_line(name: &str, args: &serde_json::Map<String, Value>) -> String {
    let detail = tool_detail(args);
    if detail.is_empty() {
        name.to_string()
    } else {
        format!("{name}: {detail}")
    }
}

fn capped(summary: &str) -> String {
    let total = summary.chars().count();
    if total <= MAX_SUMMARY_CHARS {
        return summary.to_string();
    }
    let head: String = summary.chars().take(MAX_SUMMARY_CHARS * 3 / 4).collect();
    let tail: String = summary
        .chars()
        .skip(total - MAX_SUMMARY_CHARS / 4)
        .collect();
    format!(
        "{head}\n\n[... {} chars of the summary omitted ...]\n\n{tail}",
        total - MAX_SUMMARY_CHARS
    )
}

impl Delegator {
    /// `delegate_task`: validates the tasks, runs one child per task in parallel, and returns
    /// `{"results": [...], "total_duration_seconds"}`; in the background, what [`Self::detach`]
    /// says.
    /// `origin`: the call, for the log of the files the children write.
    pub async fn delegate(
        self: &Arc<Self>,
        args: &Value,
        request_id: &str,
        origin: Option<EditOrigin>,
        emit: &Emitter,
    ) -> Value {
        // The legacy single-goal shape is accepted as a one-task batch.
        let tasks: Vec<Value> = match args.get("tasks") {
            Some(Value::Array(tasks)) => tasks.clone(),
            _ if args.get("goal").is_some() => vec![args.clone()],
            _ => {
                return json!({"success": false, "error": "tasks is required: a list of {goal, context} objects."});
            }
        };
        if tasks.is_empty() {
            return json!({"success": false, "error": "tasks must contain at least one task."});
        }
        if self.subagents.paused() {
            return json!({"success": false, "error": "Delegation is paused by the user: do the work yourself, or ask whether to resume delegation."});
        }
        if tasks.len() > self.budget.delegate_max_children {
            return json!({"success": false, "error": format!(
                "Too many tasks ({}): at most {} subagents run in parallel. Split the work into smaller batches.",
                tasks.len(),
                self.budget.delegate_max_children
            )});
        }
        let wanted = match background_asked(args) {
            Ok(Some(said)) => said,
            Ok(None) => self.detaches_by_default().await,
            Err(refused) => return json!({"success": false, "error": refused}),
        };
        let background = wanted && self.detaches;
        // Taken before the user is asked, and given back should they decline.
        let places = match background {
            false => Vec::new(),
            true => {
                let (session, max) = (
                    self.parent.record.lock().id.clone(),
                    self.budget.delegate_max_children,
                );
                match self.subagents.take_places(&session, request_id, tasks.len(), max) {
                    Ok(places) => places,
                    Err(running) => {
                        return json!({"success": false, "error": format!(
                            "{running} subagents still run in the background: at most {max} may at once. Wait for their results (you are told when each ends), or start fewer."
                        )});
                    }
                }
            }
        };
        let mut specs = Vec::new();
        for (index, task) in tasks.iter().enumerate() {
            let goal = task
                .get("goal")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if goal.is_empty() {
                return json!({"success": false, "error": format!("Task {index} has no goal.")});
            }
            let context = task
                .get("context")
                .and_then(Value::as_str)
                .map(str::to_string);
            specs.push(Spec {
                index,
                title: given_title(task),
                goal: goal.to_string(),
                context,
            });
        }
        let agents = match self.agents_of(&tasks).await {
            Ok(agents) => agents,
            Err(refused) => return json!({"success": false, "error": refused}),
        };
        let models = match self.choose(&tasks, &specs, &agents, emit).await {
            Ok(models) => models,
            Err(refused) => return json!({"success": false, "error": refused}),
        };
        if background {
            return self.detach(specs, models, agents, places, request_id, origin);
        }
        let started = Instant::now();
        // One batch: the page groups its children by this id.
        let delegation_id = format!("dg-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let task_count = specs.len();
        let runs = specs.into_iter().zip(models).zip(agents).map(|((spec, model), agent)| {
            let delegation_id = &delegation_id;
            let origin = origin.clone();
            async move {
                let task = ChildTask {
                    subagent_id: new_subagent_id(spec.index),
                    index: spec.index,
                    task_count,
                    title: &spec.title,
                    goal: &spec.goal,
                    context: spec.context.as_deref(),
                    model,
                    agent,
                    delegation_id,
                    logged: true,
                    origin,
                    background: false,
                    again: None,
                    hold: None,
                };
                self.run_child(task, request_id, emit).await
            }
        });
        // The children run inside this tool call: their requests are `delegate`, not `main`.
        let results = athena_llm::observer::with_purpose(
            athena_llm::observer::Purpose::Delegate,
            futures::future::join_all(runs),
        )
        .await;
        let mut value = json!({
            "results": results,
            "total_duration_seconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        });
        if wanted {
            value["note"] = json!(JOINED);
        }
        value
    }

    /// Starts one child per task on its own and returns at once:
    /// `{"background": true, "subagents": [{"task_index", "subagent_id", "goal", ...}], "note"}`.
    /// Nothing awaits in here: a Stop that drops the call has started either none of them or all,
    /// and those it started are listed with a Stop of their own.
    fn detach(
        self: &Arc<Self>,
        specs: Vec<Spec>,
        models: Vec<ChildModel>,
        agents: Vec<Option<Arc<AgentDef>>>,
        places: Vec<crate::subagents::Place>,
        request_id: &str,
        origin: Option<EditOrigin>,
    ) -> Value {
        let delegation_id = format!("dg-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let task_count = specs.len();
        let mut started = Vec::new();
        let children = specs.into_iter().zip(models).zip(agents).zip(places);
        for (((spec, model), agent), place) in children {
            let subagent_id = new_subagent_id(spec.index);
            let mut told = json!({
                "task_index": spec.index,
                "subagent_id": subagent_id,
                "goal": spec.goal,
                "model": model.pick.model,
                "effort": model.pick.effort,
                "status": "running",
            });
            if let Some(agent) = &agent {
                told["agent"] = json!(agent.name);
            }
            started.push(told);
            let child = Detached {
                delegator: self.clone(),
                subagent_id,
                spec,
                task_count,
                agent,
                delegation_id: delegation_id.clone(),
                request_id: request_id.to_string(),
                origin: origin.clone(),
                again: None,
                hold: None,
            };
            // Counted for the thread, as the children of a joined call are.
            athena_llm::observer::spawn_with_purpose(
                athena_llm::observer::Purpose::Delegate,
                child.run(model, place),
            );
        }
        json!({"background": true, "subagents": started, "note": DETACHED})
    }

    /// The `/bg`: one subagent on `goal`, outside any turn (`task_id` names it). Returns
    /// its result (`status`, `summary`, `error`…), as one entry of `delegate_task`'s results.
    pub async fn background(&self, goal: &str, task_id: &str, emit: &Emitter) -> Value {
        // The user's own words, on the thread's model.
        let models = self.models.clone();
        let model = blocking(move || models.resolve(&models.own())).await;
        let model = match model {
            Ok(model) => model,
            Err(error) => return json!({"status": "failed", "error": error}),
        };
        let task = ChildTask {
            subagent_id: new_subagent_id(0),
            index: 0,
            task_count: 1,
            title: "",
            goal,
            context: None,
            model,
            agent: None,
            delegation_id: task_id,
            logged: false,
            origin: None,
            background: true,
            again: None,
            hold: None,
        };
        self.run_child(task, task_id, emit).await
    }

    /// The models `delegate_task`'s description names in this thread.
    async fn model_names(&self) -> String {
        if let Some(known) = self.parent.child_models.get() {
            return known.clone();
        }
        let host = self.models.host.clone();
        let (data_dir, parent) = (self.data_dir.clone(), self.parent.clone());
        blocking(move || {
            Ok(child_models::listed(
                host.as_ref(),
                &data_dir,
                &parent,
                true,
            ))
        })
        .await
        .unwrap_or_default()
    }

    /// The agents `delegate_task`'s description names in this thread.
    async fn agent_names(&self) -> String {
        if let Some(known) = self.parent.child_agents.get() {
            return known.clone();
        }
        let (data_dir, parent) = (self.data_dir.clone(), self.parent.clone());
        blocking(move || {
            let session = parent.record.lock().id.clone();
            let listed = subagent_log::read_agents(&data_dir, &session).unwrap_or_default();
            Ok(parent.child_agents.get_or_init(|| listed).clone())
        })
        .await
        .unwrap_or_default()
    }

    /// Whether this thread's subagents run in the background when the call does not say (CP12.5).
    async fn detaches_by_default(&self) -> bool {
        if let Some(known) = self.parent.child_background.get() {
            return *known;
        }
        let (data_dir, parent) = (self.data_dir.clone(), self.parent.clone());
        blocking(move || {
            let session = parent.record.lock().id.clone();
            let detaches = subagent_log::has_background(&data_dir, &session);
            Ok(*parent.child_background.get_or_init(|| detaches))
        })
        .await
        .unwrap_or_default()
    }

    /// Whether this thread's `delegate_task` has `title` (CP12.1).
    async fn takes_titles(&self) -> bool {
        if let Some(known) = self.parent.child_titles.get() {
            return *known;
        }
        let (data_dir, parent) = (self.data_dir.clone(), self.parent.clone());
        blocking(move || {
            let session = parent.record.lock().id.clone();
            let takes = subagent_log::has_titles(&data_dir, &session);
            Ok(*parent.child_titles.get_or_init(|| takes))
        })
        .await
        .unwrap_or_default()
    }

    /// The agent each task names, of the ones the thread may use now. The error is for the agent.
    async fn agents_of(&self, tasks: &[Value]) -> Result<Vec<Option<Arc<AgentDef>>>, String> {
        let names = tasks
            .iter()
            .enumerate()
            .map(|(index, task)| match task.get("agent") {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(name)) => {
                    Ok(Some(name.trim().to_string()).filter(|name| !name.is_empty()))
                }
                Some(_) => Err(format!("Task {index}: `agent` must be a string.")),
            })
            .collect::<Result<Vec<_>, String>>()?;
        if names.iter().all(Option::is_none) {
            return Ok(vec![None; names.len()]);
        }
        let folders = self.agent_folders.clone();
        let cwd = self.parent.record.lock().cwd.clone();
        blocking(move || {
            let catalog: Vec<Arc<AgentDef>> = agent_files::catalog(&folders, Some(Path::new(&cwd)))
                .into_iter()
                .filter(|agent| agent.mode.subagent())
                .map(Arc::new)
                .collect();
            let known: Vec<&str> = catalog.iter().map(|agent| agent.name.as_str()).collect();
            names
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    let Some(name) = name else { return Ok(None) };
                    match catalog.iter().find(|agent| agent.name == name) {
                        Some(agent) => Ok(Some(agent.clone())),
                        None if known.is_empty() => Err(format!(
                            "Task {index}: there are no agents here; leave `agent` out."
                        )),
                        None => Err(format!(
                            "Task {index}: there is no agent \"{name}\". Use one of: {}; or leave `agent` out.",
                            agents::names_text(&known)
                        )),
                    }
                })
                .collect()
        })
        .await
    }

    /// What each task runs on: filled in from its arguments and Settings, shown to the user when
    /// they want to be asked, then looked up as configured at that moment. The error is for the
    /// agent; nothing has started then.
    async fn choose(
        &self,
        tasks: &[Value],
        specs: &[Spec],
        agents: &[Option<Arc<AgentDef>>],
        emit: &Emitter,
    ) -> Result<Vec<ChildModel>, String> {
        let (models, tasks) = (self.models.clone(), tasks.to_vec());
        let agent_of = agents.to_vec();
        let (mut picks, notices, ask) = blocking(move || {
            let (default, notice) = models.default_pick();
            let mut notices: Vec<String> = notice.into_iter().collect();
            let picks = tasks
                .iter()
                .enumerate()
                .map(|(index, task)| {
                    // An agent's model comes before Settings' "Subagent model", after what the
                    // call names.
                    let named = task
                        .get("model")
                        .and_then(Value::as_str)
                        .is_some_and(|m| !m.trim().is_empty());
                    let wanted = agent_of
                        .get(index)
                        .and_then(Option::as_deref)
                        .filter(|_| !named)
                        .and_then(|agent| Some((agent, agent.model.as_deref()?)));
                    let own = wanted.and_then(|(agent, model)| {
                        let pick = models.named(model);
                        if pick.is_none() {
                            let said = format!(
                                "The agent \"{}\" asks for the model {model}, which is not set up here; {} is used instead.",
                                agent.name,
                                default.name()
                            );
                            if !notices.contains(&said) {
                                notices.push(said);
                            }
                        }
                        pick
                    });
                    models.of_task(index, task, own.as_ref().unwrap_or(&default))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((picks, notices, models.choose_first()))
        })
        .await?;
        for text in notices {
            emit.emit(AgentEvent::Status {
                kind: "subagents".into(),
                text,
            });
        }
        // YOLO asks nothing.
        if ask && self.parent.tools.mode() != ApprovalMode::Yolo {
            let session = self.parent.record.lock().id.clone();
            let request = ModelsRequest {
                tasks: specs
                    .iter()
                    .zip(&picks)
                    .zip(agents)
                    .map(|((spec, pick), agent)| ModelTask {
                        title: spec.title.clone(),
                        goal: spec.goal.clone(),
                        pick: pick.clone(),
                        agent: agent.as_ref().map(|agent| agent.name.clone()),
                    })
                    .collect(),
            };
            match self.bridge.choose_models(&session, request).await {
                ModelsOutcome::NotAsked => {}
                ModelsOutcome::Start(chosen) if chosen.len() == picks.len() => picks = chosen,
                ModelsOutcome::Start(_) | ModelsOutcome::Declined => {
                    return Err(DECLINED.to_string());
                }
                ModelsOutcome::Stopped => return Err(STOPPED.to_string()),
            }
        }
        let models = self.models.clone();
        blocking(move || models.resolve_all(&picks)).await
    }

    /// The Python environment of a subagent that works in `folder`: the thread's, or in another
    /// folder only one picked for it.
    async fn python_in(&self, folder: &Path) -> Option<PythonActivation> {
        let (session, cwd) = {
            let record = self.parent.record.lock();
            (record.id.clone(), record.cwd.clone())
        };
        if athena_tools::display_path(folder).eq_ignore_ascii_case(cwd.trim_end_matches('/')) {
            return self.parent.tools.python();
        }
        let host = self.models.host.clone()?;
        let folder = folder.to_path_buf();
        blocking(move || Ok(host.python(&session, &folder)))
            .await
            .ok()
            .flatten()
    }

    /// Takes the files of a child that starts ([`crate::kept_child`]). Nothing else can have those
    /// of a new one; should a lock not be had all the same, it runs without.
    async fn hold(&self, session: &str, call: &str, index: usize) -> Option<Hold> {
        let (data_dir, session, call) =
            (self.data_dir.clone(), session.to_string(), call.to_string());
        let taken = move || kept_child::hold(&data_dir, &session, &call, index);
        tokio::task::spawn_blocking(taken).await.ok().flatten()
    }

    /// The next run of a child that had ended, in the background, to its end. `place`: its place
    /// among the thread's background children.
    pub(crate) async fn go_on(
        self: &Arc<Self>,
        again: Again,
        model: ChildModel,
        origin: Option<EditOrigin>,
        place: crate::subagents::Place,
        hold: Hold,
    ) {
        let kept = &again.kept.child;
        let child = Detached {
            delegator: self.clone(),
            subagent_id: kept.subagent_id.clone(),
            spec: Spec {
                index: kept.index,
                title: kept.title.clone(),
                goal: kept.goal.clone(),
                context: None,
            },
            task_count: kept.task_count,
            agent: kept.agent.clone(),
            delegation_id: format!("dg-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
            request_id: kept.call.clone(),
            origin,
            again: Some(again),
            hold: Some(hold),
        };
        child.run(model, place).await;
    }

    async fn run_child(
        &self,
        task: ChildTask<'_>,
        request_id: &str,
        parent_emit: &Emitter,
    ) -> Value {
        let ChildTask {
            subagent_id,
            index,
            task_count,
            title,
            goal,
            context,
            model,
            agent,
            delegation_id,
            logged,
            origin,
            background,
            mut again,
            hold,
        } = task;
        let pick = &model.pick;
        // The thread's ceiling and, under it, this child's.
        let gate = self.disabled.clone().within(agent.clone());
        let started = Instant::now();
        let parent_id = self.parent.record.lock().id.clone();
        let hold = match logged && hold.is_none() {
            true => self.hold(&parent_id, request_id, index).await,
            false => hold,
        };
        let workspace = match &again {
            Some(again) => again.kept.child.folder.clone(),
            None => self.parent.tools.cwd(),
        };
        let scratch = self
            .parent
            .tools
            .scratch_dir()
            .join("subagents")
            .join(&subagent_id);
        let bridge = ChildBridge {
            parent: self.bridge.clone(),
            session_id: parent_id.clone(),
            asker: Asker {
                id: subagent_id.clone(),
                call: logged.then(|| request_id.to_string()),
                index,
                of: task_count,
                title: title_or_goal(title, goal).to_string(),
                background,
            },
        };
        // The thread's permission mode holds for its subagents, also when it changes while they
        // run: Plan and Manual must not be escaped by delegating.
        let tools = Arc::new(
            (self.child_tools)(
                &format!("{parent_id}:{subagent_id}"),
                &workspace,
                &scratch,
                Arc::new(bridge),
            )
            .following(&self.parent.tools),
        );
        tools.begin_turn();
        tools.set_edit_origin(origin);
        // The child sees the skills of its parent's repository, wherever its shell goes.
        tools.inherit_project(&self.parent.tools);
        tools.set_vision(model.supports_vision);
        tools.set_limits(crate::tool_limits(&self.budget));
        tools.set_python(self.python_in(&workspace).await);
        // A child is as careful as its parent; what it reads on its own is reported back below.
        let mut inherited = self.parent.tools.taint();
        // What it had read it still has before it. Its parent heard of that then, or hears it now:
        // a child that a crash ended had no end at which to tell it.
        if let Some(again) = &again {
            for source in &again.kept.taint {
                let told = athena_tools::taint::child_source(source);
                if !inherited.sources.contains(source) && !inherited.sources.contains(&told) {
                    self.parent.tools.mark_tainted(told).await;
                }
            }
            inherited.add_earlier(&again.kept.taint);
        }
        tools.inherit_taint(&inherited);
        if background {
            tools.taints_at_once(self.parent.tools.clone());
        }
        if let Some(agent) = agent.as_ref().filter(|agent| agent.project) {
            tools
                .mark_tainted(athena_tools::taint::project_agent_source(&agent.name))
                .await;
        }
        let mut record = self.parent.record.lock().clone();
        record.provider.clone_from(&pick.provider);
        record.model.clone_from(&pick.model);
        record.system_prompt = match &mut again {
            Some(again) => std::mem::take(&mut again.kept.child.system_prompt),
            None => [
                Some(model.base_prompt.to_string()),
                agent.as_deref().and_then(agents::prompt_section),
                Some(child_prompt_block(context, &workspace)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n"),
        };
        let kept_child = logged.then(|| KeptChild {
            call: request_id.to_string(),
            index,
            subagent_id: subagent_id.clone(),
            task_count,
            title: title.to_string(),
            goal: goal.to_string(),
            provider: pick.provider.clone(),
            model: pick.model.clone(),
            effort: pick.effort.clone(),
            agent: agent.clone(),
            system_prompt: record.system_prompt.clone(),
            folder: workspace.clone(),
        });
        let calls_before = again.as_ref().map(Again::calls).unwrap_or_default();
        let (conversation, before) = match &mut again {
            Some(again) => again.conversation(),
            None => {
                let goal = Message::user().with_text(goal).with_generated_id_if_missing();
                (Conversation::new_unvalidated(vec![goal]), Before::default())
            }
        };
        if let Some(again) = &again {
            tools.reset_todos(crate::restore_todos(&conversation));
            // Where its commands were, as far as that is still there.
            if let Some(cwd) = again.kept.cwd.clone().filter(|cwd| cwd.is_dir()) {
                tools.start_in(cwd);
            }
        }
        let child = Arc::new(OpenSession::new(record, conversation, tools.clone()));
        let state: ops::SharedTurnState = Arc::default();
        let kept = kept_child.map(|kept| {
            let anew = again.is_none();
            Keeper::start(&self.data_dir, &parent_id, kept, child.clone(), anew, hold.clone())
        });
        // Usage counts toward the parent session.
        let runtime = TurnRuntime {
            session: child.clone(),
            store: self.store.clone(),
            state: state.clone(),
            persist: false,
            record_usage: true,
            kept: kept.clone(),
        };
        let cancel = parent_emit.cancel_token().child_token();
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let emit = Emitter::new(events_tx, cancel.clone());
        let (run, tools_before) = again.as_ref().map_or((1, 0), |again| {
            let log = again.log.lock();
            (log.run(), log.tools)
        });
        let (reopened, opened) = again.map(|again| (again.log, again.opened)).unzip();
        let log = logged.then(|| {
            reopened.unwrap_or_else(|| {
                Arc::new(parking_lot::Mutex::new(SubagentLog {
                    call: request_id.to_string(),
                    index,
                    id: subagent_id.clone(),
                    goal: goal.to_string(),
                    title: title.to_string(),
                    model: pick.model.clone(),
                    effort: pick.effort.clone(),
                    background,
                    started_ms: subagent_log::now_ms(),
                    kept: true,
                    ..SubagentLog::default()
                }))
            })
        });
        // Listed while it runs: the page can follow, steer and stop it.
        let listed = self.subagents.list_child(crate::subagents::NewChild {
            subagent_id: subagent_id.clone(),
            session_id: parent_id.clone(),
            goal: goal.to_string(),
            delegation_id: delegation_id.to_string(),
            model: pick.model.clone(),
            cancel: cancel.clone(),
            state: state.clone(),
            log: log.clone(),
            background: background && logged,
        });
        let mut base = json!({
            "goal": goal, "task_count": task_count, "task_index": index,
            "subagent_id": subagent_id, "parent_id": null, "delegation_id": delegation_id,
            "depth": 1, "model": pick.model, "provider": pick.provider, "effort": pick.effort,
            "tool_call_id": logged.then_some(request_id),
            "background": background,
        });
        // Only a subagent run as an agent says so: the events of the others stay as they were.
        if let Some(agent) = &agent {
            base["agent"] = json!(agent.name);
        }
        // So does one that was given a name.
        if !title.is_empty() {
            base["title"] = json!(title);
        }
        // And one that goes on after its end: which run this is.
        if run > 1 {
            base["run"] = json!(run);
        }
        parent_emit.emit(AgentEvent::Subagent {
            kind: "subagent.start",
            payload: with(&base, json!({"status": "running", "tool_count": tools_before})),
        });
        // The child's activity: progress lines under the parent's delegate_task card, and the
        // page's live subagent rows.
        let relay = Relay {
            registry: self.subagents.clone(),
            session_id: parent_id.clone(),
            subagent_id: subagent_id.clone(),
            base: base.clone(),
            emit: Some(parent_emit.clone()),
            tool_call_id: request_id.to_string(),
            index,
            recorder: log.map(|log| {
                let (data, emit) = (&self.data_dir, parent_emit.clone());
                match opened {
                    Some(opened) => {
                        Recorder::again(data, &parent_id, log, emit, hold, calls_before, opened)
                    }
                    None => Recorder::start(data, &parent_id, log, emit, hold),
                }
            }),
            state: state.clone(),
            ..Relay::default()
        };
        let relay = tokio::spawn(relay.run(events_rx));
        let tool_names: Vec<String> = SessionTools::tool_names()
            .into_iter()
            .filter(|name| !BLOCKED_TOOLS.contains(name))
            .filter(|name| !(self.no_skill_manage && *name == athena_prompts::deferred::REVIEW_ONLY))
            .map(str::to_string)
            .chain(self.mcp.tool_names())
            .collect();
        let provider: Arc<dyn ToolProvider<TurnSession>> = Arc::new(ops::GuardedTools {
            inner: Arc::new(ChildToolProvider {
                inner: tools.clone(),
                mcp: self.mcp.clone(),
                no_skill_manage: self.no_skill_manage,
            }),
            scratch_dir: scratch.clone(),
            state: state.clone(),
            result_limit: ops::result_size_limit(model.context_length, &self.budget),
            disabled: gate.clone(),
            taint: Some(tools.clone()),
        });
        let mut model_config = ModelConfig::new(&pick.model)
            .with_context_limit(model.context_length)
            .with_vision_support(model.supports_vision);
        if let Some(params) = model.effort_params.clone() {
            model_config = model_config.with_merged_request_params(params);
        }
        let child_prompt = child.record.lock().system_prompt.clone();
        // One for each message it goes on with: a run's retries are its own.
        let inference = || {
            InferenceRunner::new(model.llm.clone(), model_config.clone())
                .with_empty_response_retries(self.budget.empty_response_retries)
                .with_retries(crate::retries(&self.budget, &state))
        };
        let mut agent = crate::agent_loop::AgentLoop {
            budget: ops::IterationBudget {
                state: state.clone(),
                max_iterations: self.budget.delegate_child_iterations,
            },
            validate: ops::ValidateToolCalls::new(state.clone(), tool_names.clone(), &self.budget),
            tools: ToolOperation::new().with_provider(provider),
            unhandled: ops::UnhandledToolCalls {
                tool_names,
                disabled: gate,
                deferred: None,
            },
            // A steer from the page's subagent row, after the child's next tool results.
            steer: Some(ops::DeliverSteer {
                state: state.clone(),
                queued: None,
                background: None,
            }),
            length: ops::LengthContinuation::new(state.clone(), &self.budget),
            empty: ops::EmptyResponseRecovery {
                state: state.clone(),
            },
            compress: Some(compress::AutoCompress {
                state: state.clone(),
                summarizer: model.summarizer.clone(),
                rebuild_prompt: Arc::new(move || Ok(child_prompt.clone())),
                fallback: None,
            }),
            inference: inference(),
            cancel: cancel.clone(),
        };
        // What it had answered when a message made it go on.
        let mut answered: Option<String> = None;
        let outcome = loop {
            let outcome = agent.run(&runtime, &emit).await;
            if outcome.is_err() {
                break outcome;
            }
            let Some(text) = self.subagents.go_on(&parent_id, &subagent_id) else {
                break outcome;
            };
            tracing::info!("a subagent goes on with a message ({} chars)", text.len());
            let reply = reply_of(&of_run(&child, &before));
            answered = reply.or(answered);
            state.lock().next_message();
            if let Err(error) = go_on_with(&runtime, &emit, &text, answered.is_some()) {
                break Err(error);
            }
            agent.inference = inference();
        };
        drop(agent);
        drop(emit);
        let mut relay = relay.await.unwrap_or_default();
        let unread = self.subagents.end(&parent_id, &subagent_id);
        tools.shutdown().await;
        // What the child read that the parent had not: the parent's own commands are now as
        // suspect as the child's (its summary carries the untrusted content upward).
        for source in tools.taint().sources {
            if !inherited.sources.contains(&source) {
                self.parent
                    .tools
                    .mark_tainted(athena_tools::taint::child_source(&source))
                    .await;
            }
        }

        // Its last step, before anyone hears that it has ended.
        drop(runtime);
        if let Some(kept) = kept {
            kept.finish().await;
        }

        let messages = of_run(&child, &before);
        let replies: Vec<&Arc<Message>> = messages
            .iter()
            .filter(|m| m.role == Role::Assistant && m.is_agent_visible())
            .collect();
        let last = last_said(&messages);
        let failed = last.map(|at| &messages[at]).filter(|m| m.error_kind().is_some());
        let error = match &outcome {
            Err(error) => Some(capped(&format!("{error:#}"))),
            Ok(_) => failed.map(|m| capped(&failure(m))),
        };
        if let Some(error) = &error {
            self.models.learn_limit(&pick.provider, error);
        }
        let mut summary = reply_of(&messages).unwrap_or_default();
        let truncated = state.lock().summary_requested;
        let (status, exit_reason) = if cancel.is_cancelled() {
            ("interrupted", "interrupted")
        } else if error.is_some() || summary.trim().is_empty() {
            ("failed", "error")
        } else if truncated {
            ("completed", "max_iterations")
        } else {
            ("completed", "completed")
        };
        let error = error.or_else(|| (status == "failed").then(|| NO_ANSWER.to_string()));
        // It failed, or was stopped, on a message that came after its answer: its caller still gets
        // the answer, and after it what a stopped one had begun to say.
        if let Some(answered) = answered.filter(|_| status != "completed") {
            summary = match summary.trim().is_empty() || summary == answered {
                true => answered,
                false => format!("{answered}\n\n{summary}"),
            };
        }
        // The tool trace: which tools ran and whether they failed.
        let failed_results: std::collections::HashSet<&str> = messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(MessageContent::as_tool_response)
            .filter(|r| match &r.tool_result {
                Ok(result) => result.is_error == Some(true),
                Err(_) => true,
            })
            .map(|r| r.id.as_str())
            .collect();
        let tool_trace: Vec<Value> = messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(MessageContent::as_tool_request)
            .filter_map(|r| {
                let call = r.tool_call.as_ref().ok()?;
                let status = if failed_results.contains(r.id.as_str()) {
                    "error"
                } else {
                    "ok"
                };
                Some(json!({"tool": call.name, "status": status}))
            })
            .collect();
        let duration = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;
        // Its summary, or what went wrong: the card's last row. One that failed after it had
        // written something says why (what it wrote is among its steps).
        let account = match &error {
            Some(error) if status == "failed" || summary.trim().is_empty() => error.clone(),
            _ => capped(&summary),
        };
        if let Some(mut recorder) = relay.recorder.take() {
            if let Some(text) = &unread {
                recorder.unread(text);
            }
            recorder
                .finish(SubagentState::from_status(status), account.clone())
                .await;
        }
        drop(listed);
        parent_emit.emit(AgentEvent::Subagent {
            kind: "subagent.complete",
            payload: with(
                &base,
                json!({
                    "status": status,
                    "summary": account,
                    "duration_seconds": duration,
                    "api_calls": replies.len(),
                    "tool_count": tools_before + tool_trace.len() as u64,
                    "input_tokens": relay.input_tokens,
                    "output_tokens": relay.output_tokens,
                    "files_read": relay.files_read,
                    "files_written": relay.files_written,
                }),
            ),
        });
        json!({
            "task_index": index,
            "status": status,
            "summary": capped(&summary),
            "error": error,
            "api_calls": replies.len(),
            "duration_seconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            "model": pick.model,
            "effort": pick.effort,
            "exit_reason": exit_reason,
            "truncated": exit_reason == "max_iterations",
            "tool_trace": tool_trace,
        })
    }
}

/// A child that runs on after the call that started it, on a task of its own.
struct Detached {
    delegator: Arc<Delegator>,
    subagent_id: String,
    spec: Spec,
    task_count: usize,
    agent: Option<Arc<AgentDef>>,
    delegation_id: String,
    request_id: String,
    origin: Option<EditOrigin>,
    /// It had ended and goes on.
    again: Option<Again>,
    hold: Option<Hold>,
}

impl Detached {
    /// Runs the child to its end, tells the front end what it does, and leaves what it came to for
    /// the agent. `place`: its place among the thread's background children, with its stop.
    async fn run(mut self, model: ChildModel, place: crate::subagents::Place) {
        let session = self.delegator.parent.record.lock().id.clone();
        // Kept until its result is stored: its next run is told after this one.
        let hold = match self.hold.take() {
            Some(hold) => Some(hold),
            None => self.delegator.hold(&session, &self.request_id, self.spec.index).await,
        };
        let again = self.again.take();
        let run = again.as_ref().map(|again| (again.log.lock().run(), again.said.clone()));
        let run = run.as_ref().map(|(run, said)| (*run, said.as_str()));
        let bridge = self.delegator.bridge.clone();
        let results = self.delegator.parent.tools.background_results().cloned();
        // Noted before its first request: from here on a closed app is told to the agent.
        let running = match results {
            Some(results) => self.begin(results, run).await,
            None => None,
        };
        let (events_tx, mut events_rx) = mpsc::unbounded_channel();
        let emit = Emitter::new(events_tx, place.cancel.clone());
        let forward = tokio::spawn({
            let (bridge, session) = (bridge.clone(), session.clone());
            async move {
                while let Some(event) = events_rx.recv().await {
                    bridge.background_event(&session, event);
                }
            }
        });
        let task = ChildTask {
            subagent_id: self.subagent_id.clone(),
            index: self.spec.index,
            task_count: self.task_count,
            title: &self.spec.title,
            goal: &self.spec.goal,
            context: self.spec.context.as_deref(),
            model,
            agent: self.agent.clone(),
            delegation_id: &self.delegation_id,
            logged: true,
            origin: self.origin.clone(),
            background: true,
            again,
            hold: hold.clone(),
        };
        let child = self.delegator.run_child(task, &self.request_id, &emit);
        let ran = futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(child)).await;
        let result = ran.unwrap_or_else(|_| {
            // Nothing else reports the end of a child that crashed: its card would run for good.
            let error = "The subagent stopped on an internal error (details in the log).";
            tracing::error!("subagent {} of {session} crashed", self.subagent_id);
            emit.emit(AgentEvent::Subagent {
                kind: "subagent.complete",
                payload: json!({
                    "goal": self.spec.goal, "task_count": self.task_count,
                    "task_index": self.spec.index,
                    "subagent_id": self.subagent_id, "delegation_id": self.delegation_id,
                    "tool_call_id": self.request_id, "background": true,
                    "run": run.map_or(1, |(run, _)| run),
                    "status": "failed", "summary": error,
                }),
            });
            json!({"status": "failed", "error": error})
        });
        // Its card has ended before anyone hears of the result.
        drop(emit);
        let _ = forward.await;
        let Some(running) = running else {
            drop((place, hold));
            return bridge.background_left(&session);
        };
        let job = self.job(&result, run);
        let ended = job.clone();
        let waits = tokio::task::spawn_blocking(move || running.finish(&ended)).await;
        // Free again before the agent may start the next one.
        drop((place, hold));
        if waits.unwrap_or(false) {
            bridge.background_finished(&session, &job);
        }
        bridge.background_left(&session);
    }

    /// What the agent is told of it, once it came to `result`.
    fn job(&self, result: &Value, run: Option<(u64, &str)>) -> FinishedJob {
        let title = title_or_goal(&self.spec.title, &self.spec.goal);
        finished_job(&self.subagent_id, self.spec.index, title, &self.request_id, result, run)
    }

    async fn begin(
        &self,
        results: Arc<BackgroundResults>,
        run: Option<(u64, &str)>,
    ) -> Option<athena_tools::background_results::RunningJob> {
        let closed = FinishedJob {
            end: JobEnd::Closed,
            text: CLOSED.to_string(),
            ..self.job(&Value::Null, run)
        };
        tokio::task::spawn_blocking(move || results.begin(&closed))
            .await
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_agent::retry::CONTINUE_NUDGE;

    /// Rule 6: what a thread from before CP12.5 has in its cached requests, word for word.
    #[test]
    fn a_thread_from_before_is_told_what_it_always_was() {
        const BEFORE: &str = "Spawn isolated subagents for parallel or context-heavy work; each gets its own conversation, terminal and toolset, and only its final summary returns, in this call unless `background`. Pass every task in `tasks`: one entry = one subagent, several run in parallel. Use for reasoning-heavy subtasks, work that would flood your context, independent workstreams; not for mechanical steps (use terminal), a single tool call or durable work that must outlive the session (terminal background). Children know nothing of this conversation: put everything needed in `context` (also any required language or tone). Summaries are SELF-REPORTS: verify external side effects (uploads, remote writes) through a URL, ID or path before telling the user. Children can ask the user themselves (questions, approvals); they cannot call delegate_task or memory. Details: skill_view athena-tools-guide";
        let tool = athena_prompts::tools::tool_schema("delegate_task").unwrap();
        assert_eq!(waits_by_default(&tool.description), BEFORE);
        let mut parameters = Value::Object(tool.parameters);
        let now = parameters["properties"]["background"]["description"].clone();
        background_as_before(&mut parameters);
        let said = &parameters["properties"]["background"]["description"];
        assert_eq!(said, BACKGROUND_BEFORE);
        assert_ne!(*said, now);
    }

    #[test]
    fn background_is_read_as_a_model_writes_it() {
        let asked = |said: Value| background_asked(&json!({"background": said}));
        assert_eq!(background_asked(&json!({})), Ok(None));
        assert_eq!(asked(Value::Null), Ok(None));
        for (said, wanted) in [(json!(true), true), (json!("true"), true), (json!("False "), false)] {
            assert_eq!(asked(said), Ok(Some(wanted)));
        }
        assert_eq!(asked(json!(false)), Ok(Some(false)));
        assert!(asked(json!("no")).is_err() && asked(json!(0)).is_err());
    }

    #[test]
    fn child_prompt_has_context_and_workspace() {
        let block = child_prompt_block(Some("the bug is in parser.rs"), Path::new(r"C:\proj"));
        assert!(block.starts_with("You are a focused subagent"));
        assert!(block.contains("CONTEXT:\nthe bug is in parser.rs"));
        assert!(block.contains("WORKSPACE PATH:\nC:/proj"));
        assert!(block.ends_with("parent's context window."));
    }

    /// CP12.3: what a later run came to, also from a server that gives every answer the same id, and
    /// after a compaction has hidden what was before.
    #[test]
    fn a_later_runs_messages_are_told_from_the_earlier_ones() {
        let one = |created: i64, text: &str| {
            let mut message = Message::assistant().with_text(text).with_id("same");
            message.created = created;
            Arc::new(message)
        };
        let before = Before::of(&[one(1, "a"), one(2, "b"), one(2, "c")]);
        let hidden = one(2, "c").as_ref().clone().with_visibility(true, false);
        let now = vec![one(1, "a"), one(2, "b"), Arc::new(hidden), one(2, "d"), one(3, "e")];
        let new: Vec<_> = before.since(now).iter().map(|m| m.as_concat_text()).collect();
        assert_eq!(new, ["d", "e"]);
        assert_eq!(Before::default().since(vec![one(1, "a")]).len(), 1);
    }

    #[test]
    fn a_reply_that_was_cut_off_is_reported_whole() {
        let said = |text: &str| Arc::new(Message::assistant().with_text(text));
        let asked = |text: &str| Arc::new(Message::user().with_text(text));
        let messages = [
            asked("look"),
            said("Earlier. "),
            asked("more"),
            said("The bug "),
            asked(CONTINUE_NUDGE),
            said("is in "),
            asked(CONTINUE_NUDGE),
            said("parser.rs."),
        ];
        let last_reply = |messages: &[Arc<Message>]| {
            last_said(messages).map(|at| whole_reply(messages, at))
        };
        assert_eq!(last_reply(&messages).unwrap(), "The bug is in parser.rs.");
        assert_eq!(last_reply(&messages[..2]).unwrap(), "Earlier. ");
        assert_eq!(last_reply(&messages[..1]), None);
        // An empty reply that was hidden is not the answer: the one before it is.
        let hidden = Arc::new(Message::assistant().with_text("").with_visibility(false, false));
        let with_hidden = [said("All done."), hidden];
        assert_eq!(last_reply(&with_hidden).unwrap(), "All done.");
    }

    /// Flaw 6 of Phase 12: some of these had no text to show, and the card said "Failed" alone.
    #[test]
    fn every_failed_request_has_a_reason() {
        use athena_llm::errors::ProviderError as E;
        let reason = |error: E| failure(&Message::from_provider_error(&error));
        let credits = |url: Option<&str>| E::CreditsExhausted {
            details: "402".into(),
            top_up_url: url.map(str::to_string),
        };
        let used_up = reason(credits(None));
        assert!(used_up.starts_with("The provider's credits are used up. Please check"), "{used_up}");
        assert!(reason(credits(Some("https://x.example"))).contains("add credits"));
        assert!(reason(E::ServerError("it broke".into())).contains("it broke"));
        assert!(!failure(&Message::assistant()).is_empty());
    }

    #[test]
    fn progress_lines_are_short() {
        let mut args = serde_json::Map::new();
        args.insert("command".into(), json!("cargo   test\n --all"));
        assert_eq!(
            progress_line("terminal", &args),
            "terminal: cargo test --all"
        );
        assert_eq!(
            progress_line("todo_list", &serde_json::Map::new()),
            "todo_list"
        );
        let long = "x".repeat(30_000);
        assert!(capped(&long).contains("chars of the summary omitted"));
    }
}
