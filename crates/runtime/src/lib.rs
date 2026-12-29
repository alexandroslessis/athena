//! The agent runtime the desktop app talks to: create and open sessions, start a turn and
//! receive its events, cancel it, list a provider's models.

mod adapt;
mod again;
pub mod agent_loop;
pub mod agents;
pub mod background;
pub mod budget;
pub mod child_models;
mod commands;
pub mod compress;
pub mod context_pack;
mod curator;
mod delegate;
pub mod deferred;
pub mod fallback;
mod guards;
pub mod governor;
mod kept_child;
pub mod ledger;
pub mod mcp;
pub mod memory_hygiene;
mod ops;
pub mod preinject;
pub mod queued_steer;
mod review;
pub mod review_once;
pub mod review_schedule;
mod session;
pub mod session_actor;
pub mod signals;
mod skill_outcomes;
pub mod subagent_log;
pub mod subagents;
pub mod titles;
mod turnlock;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result};
use athena_agent::events::AgentEvent;
use athena_agent::inference::InferenceRunner;
use athena_agent::operation::Emitter;
use athena_agent::retry::Retries;
use athena_agent::tool::{ToolOperation, ToolProvider};
use athena_llm::api_client::{ApiClient, AuthMethod};
use athena_llm::base::Provider;
use athena_llm::conversation::Conversation;
use athena_llm::conversation::message::{Message, MessageContent};
use athena_llm::discovery::DiscoveredModel;
use athena_llm::observer::Purpose;
use athena_llm::model::ModelConfig;
use athena_llm::openai_compatible::OpenAiCompatibleProvider;
use athena_memory::{MemoryConfig, MemoryStore};
use athena_prompts::{Shell, SystemPromptInput, build_system_prompt};
use athena_store::{NewSession, SessionRecord, Store};
use athena_tools::agent_files::{self, AgentDef, AgentsConfig};
use athena_tools::{
    SessionTools, SessionToolsConfig, ShellKind, SkillStore, SkillsConfig, TodoItem, UserBridge,
};
use parking_lot::Mutex;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub use adapt::AdaptOutcome;
pub use again::Messaged;
pub use curator::{CuratorModel, CuratorOutcome};
pub use athena_tools::{
    ClarifyAnswer, ClarifyOutcome, ClarifyQuestion, ClarifyRequest, ClarifyResponse,
    ProcessSnapshot, ProcessState,
};
/// The operation note on a command report (`/rollback`, `/diff`) in the chat.
pub const COMMAND_NOTE: &str = "command";

pub use ops::{EMPTY_TERMINAL_MESSAGE, SUMMARY_REQUEST, TRUNCATED_MESSAGE};
use session::{OpenSession, TurnRuntime, TurnSession};

/// An OpenAI-compatible endpoint, e.g. OpenRouter at `https://openrouter.ai/api/v1`.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub id: String,
    pub base_url: String,
    pub api_key: Option<String>,
}

impl ProviderConfig {
    fn client(&self) -> Result<ApiClient> {
        let auth = match &self.api_key {
            Some(key) if !key.is_empty() => AuthMethod::BearerToken(key.clone()),
            _ => AuthMethod::NoAuth,
        };
        Ok(ApiClient::new(self.base_url.trim_end_matches('/').to_string(), auth)?
            .with_provider_id(self.id.clone()))
    }

    /// A provider whose side jobs (`Provider::complete`) try a failed request again
    /// `http_retries` times, silently (the budget knob). The requests of an agent loop are
    /// tried again by the loop, by the same knob ([`retries`]).
    fn provider_with(&self, http_retries: usize) -> Result<Arc<dyn Provider>> {
        Ok(Arc::new(
            OpenAiCompatibleProvider::new(self.id.clone(), self.client()?, String::new())
                .with_max_retries(http_retries),
        ))
    }

    /// Every model the endpoint serves, with context length, pricing and capabilities when known.
    pub async fn list_models(&self) -> Result<Vec<DiscoveredModel>> {
        let mut models =
            athena_llm::discovery::list_models(&self.client()?, &self.base_url).await?;
        // Local servers list bare ids; their native APIs, beside `/v1`, know the context windows
        // and whether a model takes images. What a server says of its own model beats the
        // catalog's guess from the name, so one's own servers are always asked.
        let base = self.base_url.trim_end_matches('/');
        let local = athena_llm::discovery::is_local_network(base);
        let root = base.strip_suffix("/v1");
        if local || (root.is_some() && models.iter().any(|m| m.context_length.is_none())) {
            let root = root.unwrap_or(base).to_string();
            let root = ApiClient::new(root, AuthMethod::NoAuth)?;
            if !athena_llm::discovery::enrich_from_ollama(&root, &mut models).await
                && local
                && !athena_llm::discovery::enrich_from_lmstudio(&root, &mut models).await
            {
                athena_llm::discovery::enrich_from_llamacpp(&root, &mut models).await;
            }
        }
        Ok(models)
    }
}

/// Per-turn request settings.
#[derive(Debug, Clone, Default)]
pub struct TurnOptions {
    /// The model's context window, when known (sizes context-file caps and compaction).
    pub context_length: Option<usize>,
    /// Reasoning effort for thinking models: `none`, `minimal`, `low`, `medium`, `high` or
    /// `xhigh`. `None` sends nothing and leaves the provider's default.
    pub effort: Option<String>,
    /// The model accepts images (its discovered input modalities): attached images and
    /// `vision_analyze` results are sent to it.
    pub supports_vision: bool,
    /// Models for side jobs; each falls back to the turn's model.
    pub aux: AuxModels,
    /// The providers the turn's requests move to, in order, when the main provider cannot serve
    /// one (backend v2 Phase 12, `fallback.rs`). Empty: no fallback, nothing changes.
    pub fallback: Vec<fallback::FallbackModel>,
    /// The turn's front end can ask the user which models its subagents run on
    /// (`UserBridge::choose_models`); it still asks only when Settings and the mode say so.
    pub asks_child_models: bool,
    /// The turn's front end shows and stops subagents that run on after the turn: `delegate_task`
    /// sends them to the background unless it says `background: false`. Without it every call waits
    /// for them.
    pub background_subagents: bool,
}

/// What a turn starts with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start<'a> {
    /// The user's message.
    Prompt(&'a str),
    /// Nothing new: the failed turn goes on.
    Again,
    /// What background work came to.
    Wake,
}

/// A model for a side job, on its own provider.
#[derive(Debug, Clone)]
pub struct AuxModel {
    pub provider: ProviderConfig,
    pub model: String,
    pub context_length: Option<usize>,
    /// The job's own reasoning effort; `None`
    /// keeps the job's default (the provider's, or off for the approval judge).
    pub effort: Option<String>,
}

/// The `auxiliary.compression` and `auxiliary.background_review` (the curator's model is
/// chosen with [`CuratorModel`]).
#[derive(Debug, Clone, Default)]
pub struct AuxModels {
    pub compression: Option<AuxModel>,
    pub review: Option<AuxModel>,
    /// Judges flagged commands under smart approvals (`auxiliary.approval`).
    pub approval: Option<AuxModel>,
}

/// The smart-approval reviewer (`_smart_approve`): one word from a model, reasoning off.
struct SmartGuard {
    llm: Arc<dyn Provider>,
    model: String,
    base_url: String,
    /// The approval model's own effort (Settings ▸ Models ▸ Side jobs); off when unset.
    effort: Option<String>,
    /// The quota governor and the id of the provider the judge calls; `None` = no accounting.
    governor: Option<(governor::Governor, String)>,
}

#[async_trait::async_trait]
impl athena_tools::approval::ApprovalGuard for SmartGuard {
    async fn assess(&self, command: &str, description: &str) -> athena_tools::approval::Verdict {
        use athena_tools::approval::{self, Verdict};
        // One word, but a reasoning model needs room to think first when effort is on.
        let thinking = self
            .effort
            .as_deref()
            .is_some_and(|effort| effort != "none");
        let config = ModelConfig::new(&self.model)
            .with_max_tokens(Some(if thinking { 4096 } else { 64 }))
            .with_temperature(Some(0.0))
            .with_merged_request_params(effort_request_params(
                &self.base_url,
                self.effort.as_deref().unwrap_or("none"),
            ));
        // Low on quota: don't spend a request on the judge, ask the user instead.
        if let Some((governor, provider)) = &self.governor
            && let governor::Verdict::Deny(why) = governor.check(provider, Purpose::Approval)
        {
            tracing::info!("smart approval skipped: {why}");
            return Verdict::Escalate;
        }
        let request = [Arc::new(
            Message::user().with_text(approval::smart_user_prompt(command, description)),
        )];
        let reply = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            athena_llm::observer::with_purpose(
                Purpose::Approval,
                self.llm
                    .complete(&config, approval::SMART_SYSTEM_PROMPT, &request, &[]),
            ),
        )
        .await;
        match reply {
            Ok(Ok((message, _))) => {
                let text: String = message
                    .content
                    .iter()
                    .filter_map(|c| match c {
                        MessageContent::Text(t) => Some(t.text.as_str()),
                        _ => None,
                    })
                    .collect();
                let verdict = approval::parse_verdict(&text);
                tracing::info!("smart approval: {verdict:?} for {description}");
                verdict
            }
            _ => {
                tracing::warn!("smart approval: reviewer failed or timed out, escalating");
                Verdict::Escalate
            }
        }
    }
}

/// Who writes compaction summaries: the auxiliary compression model, else the session's.
/// `window` stays the session model's (it decides when to compress).
fn summarizer_for(
    aux: &AuxModels,
    llm: &Arc<dyn Provider>,
    model: &str,
    context_length: Option<usize>,
    budget: &budget::BudgetKnobs,
) -> Result<compress::Summarizer> {
    let session = compress::Summarizer {
        llm: llm.clone(),
        model: model.to_string(),
        context_length,
        window: context_length,
        request_params: None,
        compress_at: budget.compress_at,
        fallback: None,
        deadline: None,
    };
    Ok(match &aux.compression {
        // A local server that is down must not cost the compaction: one retry at most (a
        // refused connection answers at once, backing off would stall the turn for seconds),
        // then the session's model writes the summary, as it does with no aux model.
        Some(aux) => compress::Summarizer {
            llm: aux.provider.provider_with(budget.http_retries.min(1))?,
            model: aux.model.clone(),
            context_length: aux.context_length,
            window: context_length,
            request_params: aux_effort_params(aux),
            compress_at: budget.compress_at,
            fallback: Some(Box::new(session)),
            // A hung server (connection taken, no answer) is bounded too.
            deadline: Some(compress::AUX_SUMMARY_DEADLINE),
        },
        None => session,
    })
}

/// How a turn's loop tries a failed request again; `state` holds the user's Retry now.
fn retries(budget: &budget::BudgetKnobs, state: &ops::SharedTurnState) -> Retries {
    Retries {
        limit: budget.http_retries,
        now: state.lock().retry_now.clone(),
    }
}

/// The tools' share of the budget knobs (`athena_tools` doesn't know the profiles).
fn tool_limits(budget: &budget::BudgetKnobs) -> athena_tools::ToolLimits {
    athena_tools::ToolLimits {
        read_file_max_lines: budget.read_file_max_lines,
        search_context_factor: budget.search_context_factor,
    }
}

/// A side job's request fields for its chosen effort, if it has one.
fn aux_effort_params(aux: &AuxModel) -> Option<HashMap<String, serde_json::Value>> {
    aux.effort
        .as_deref()
        .map(|effort| effort_request_params(&aux.provider.base_url, effort))
}

/// The `generate_title`: a 3–7 word name for a session from its opening message, written by
/// `model` (reasoning turned off). `None` when the model gave nothing usable.
pub async fn generate_title(
    provider: &ProviderConfig,
    model: &str,
    opening: &str,
) -> Result<Option<String>> {
    let http_retries = budget::BudgetKnobs::BALANCED.http_retries;
    generate_title_with_effort(provider, model, None, opening, http_retries).await
}

/// [`generate_title`] with the title model's own reasoning effort (`auxiliary.title_generation`;
/// `None` turns reasoning off for titles) and the user's limit of retries.
pub async fn generate_title_with_effort(
    provider: &ProviderConfig,
    model: &str,
    effort: Option<&str>,
    opening: &str,
    http_retries: usize,
) -> Result<Option<String>> {
    use athena_prompts::titles;
    let llm = provider.provider_with(http_retries)?;
    let snippet: String = opening
        .chars()
        .take(titles::MAX_TITLE_INPUT_CHARS)
        .collect();
    let config = ModelConfig::new(model)
        .with_max_tokens(Some(if effort.is_some_and(|e| e != "none") {
            // A thinking model spends tokens before the title.
            4096
        } else {
            titles::TITLE_MAX_TOKENS
        }))
        .with_merged_request_params(effort_request_params(
            &provider.base_url,
            effort.unwrap_or("none"),
        ));
    let (reply, _) = llm
        .complete(
            &config,
            titles::TITLE_PROMPT,
            &[Arc::new(Message::user().with_text(snippet))],
            &[],
        )
        .await
        .map_err(|error| anyhow::anyhow!("title request failed: {error}"))?;
    let text: String = reply
        .content
        .iter()
        .filter_map(|content| match content {
            MessageContent::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect();
    Ok(titles::parse_title(&text))
}

/// The request field that carries reasoning effort: OpenRouter normalizes it as
/// `reasoning: {effort}`; other OpenAI-compatible servers (vLLM, DeepSeek, LM Studio) take
/// `reasoning_effort`.
pub fn effort_request_params(base_url: &str, effort: &str) -> HashMap<String, serde_json::Value> {
    let openrouter = athena_llm::discovery::catalog_provider_for(base_url) == "openrouter";
    if openrouter {
        HashMap::from([(
            "reasoning".to_string(),
            serde_json::json!({ "effort": effort }),
        )])
    } else {
        HashMap::from([("reasoning_effort".to_string(), serde_json::json!(effort))])
    }
}

/// What a thread from another app is stored as ([`Runtime::import_session`]).
pub struct ImportedSession {
    /// A new id ([`athena_store::Store::new_session_id`]).
    pub id: String,
    pub title: Option<String>,
    pub provider: String,
    pub model: String,
    /// Milliseconds since the epoch, as the other app had them.
    pub created_at: i64,
    pub updated_at: i64,
}

pub struct RuntimeConfig {
    /// `%APPDATA%\athena`: sessions.db, SOUL.md, scratch/.
    pub data_dir: PathBuf,
    pub shell: ShellKind,
    /// The budget knobs a run starts with (iteration budget, retries, compression thresholds,
    /// limits; see [`budget`]): the default profile, `requests`. The desktop replaces them from
    /// the `budget` config ([`Runtime::set_budget`]); every turn copies the current ones once as
    /// it starts.
    pub budget: budget::BudgetKnobs,
    /// `MEMORY.md` / `USER.md` limits and the write-approval gate.
    pub memory: MemoryConfig,
    /// Skill write approval and extra skill folders.
    pub skills: SkillsConfig,
}

impl RuntimeConfig {
    pub fn for_current_user() -> Result<Self> {
        // ATHENA_HOME points a run at another data folder (testing without touching the
        // real sessions and memory).
        let data_dir = match std::env::var_os("ATHENA_HOME") {
            Some(home) => PathBuf::from(home),
            None => dirs::data_dir()
                .context("no application data directory")?
                .join("athena"),
        };
        Ok(Self {
            data_dir,
            shell: athena_tools::detect_shell(),
            budget: budget::BudgetKnobs::default(),
            memory: MemoryConfig::default(),
            skills: SkillsConfig::default(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    Agent(AgentEvent),
    /// A `/steer` message the turn ended before delivering; it is sent as the next message.
    SteerUndelivered(String),
    /// Something the user should know before the turn goes on (the daily request quota is nearly
    /// used up); the turn is not affected.
    Notice(String),
    TurnFinished(TurnStatus),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnStatus {
    /// The agent finished, or stopped because of a provider error (shown as a message).
    Completed,
    Cancelled,
    /// The runtime itself failed (database, invalid state).
    Failed(String),
}

/// Commits what a turn queued for its session (the store's writer batches it, Phase 13 CP13b),
/// off the async workers. Every turn calls it before the page hears the turn ended, so a turn
/// shown as finished is in the database even if the app is killed right after.
async fn flush_turn(store: &Arc<Store>, session_id: &str) -> Result<()> {
    let (store, id) = (store.clone(), session_id.to_string());
    tokio::task::spawn_blocking(move || store.flush_session(&id))
        .await
        .unwrap_or_else(|error| Err(anyhow::anyhow!("{error}")))
}

/// The turn's status once its writes are committed: a write that failed makes it `Failed`,
/// saying so, instead of a turn that looks saved (the reply stays on screen; the page shows the
/// reason as it shows any failed turn).
fn after_save(session_id: &str, status: TurnStatus, saved: Result<()>) -> TurnStatus {
    let Err(error) = saved else {
        return status;
    };
    tracing::error!("session {session_id}: {error:#}");
    let unsaved = format!(
        "This turn was not fully saved to the session database: {error:#}. \
         What is shown may be missing after a restart."
    );
    TurnStatus::Failed(match status {
        TurnStatus::Failed(reason) => format!("{reason}\n{unsaved}"),
        TurnStatus::Completed | TurnStatus::Cancelled => unsaved,
    })
}

/// Estimated tokens per part of the request.
#[derive(Debug, Clone, Copy, Default)]
pub struct ContextBreakdown {
    pub system_prompt: usize,
    pub tool_definitions: usize,
    pub skills: usize,
    pub memory: usize,
    pub conversation: usize,
}

impl ContextBreakdown {
    pub fn total(&self) -> usize {
        self.system_prompt + self.tool_definitions + self.skills + self.memory + self.conversation
    }
}

pub struct Turn {
    pub events: mpsc::UnboundedReceiver<RuntimeEvent>,
    pub cancel: CancellationToken,
}

/// A `/bg` task (`Runtime::background`): its id, its subagent's events, and its answer.
pub struct Background {
    pub task_id: String,
    pub events: mpsc::UnboundedReceiver<AgentEvent>,
    pub done: tokio::task::JoinHandle<String>,
}

/// Session id to the id of the project it was put in by choice, if any.
pub type ProjectLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub struct Runtime {
    store: Arc<Store>,
    memory: Arc<MemoryStore>,
    skills: Arc<SkillStore>,
    /// The FTS5 index of skills and memory (`index.db`); `None` when the file can't be opened.
    index: Option<Arc<athena_tools::index::LocalIndex>>,
    /// The dangerous-command policy every session shares.
    approvals: Arc<athena_tools::approval::ApprovalStore>,
    /// Filesystem checkpoints every session shares.
    checkpoints: Arc<athena_tools::checkpoints::Checkpoints>,
    /// The web tools every session shares.
    web: Arc<athena_tools::web::Web>,
    /// Counts every model request per provider and purpose (`requests.json`).
    ledger: ledger::Ledger,
    /// The sessions' learning signals (`signals/<id>.json`), written by their own thread.
    signals: signals::SignalStore,
    /// The configured MCP servers (Settings), shared by every session.
    mcp: Arc<mcp::McpManager>,
    config: RuntimeConfig,
    bridge: Arc<dyn UserBridge>,
    windows_version: String,
    /// Every session's actor (`session_actor.rs`): its control state, and its loaded data.
    sessions: Arc<session_actor::SessionRegistry>,
    /// When the evidence review runs (`review_schedule.rs`): per-session idle timers, the
    /// one-review-at-a-time slot, back-off and the hourly cap.
    scheduler: review_schedule::Scheduler,
    /// The `background_review.enabled`: review memory and skills after turns.
    background_review: Arc<AtomicBool>,
    /// When a turn last started or ended: the curator waits for the app to be idle.
    last_activity: Arc<Mutex<std::time::Instant>>,
    /// The `delegate_task` children running now (the page lists, steers and stops them).
    subagents: Arc<subagents::Subagents>,
    /// Tools the user switched off (Settings ▸ Tools); each turn takes them as it starts.
    disabled_tools: Mutex<std::collections::HashSet<String>>,
    /// Where agent definitions are read from (Settings ▸ Agents, `agents.rs`).
    agent_folders: Mutex<AgentsConfig>,
    /// The knobs now (the config's `budget`): each turn and each new session takes them as it
    /// starts.
    budget: Arc<Mutex<budget::BudgetKnobs>>,
    /// Which project a session was put in by choice (`projects.json`, set by the core): the
    /// prompt names that project's folders before it guesses from the session's folder.
    project_of: Mutex<Option<ProjectLookup>>,
    /// What the app knows of the models a subagent can run on; none: the thread's only.
    model_host: Mutex<Option<Arc<dyn child_models::ModelHost>>>,
    curator_running: AtomicBool,
    /// `curator.auto_apply`: the curator's merge and repair proposals are applied at once (through
    /// the same validated paths) instead of waiting in the staging area.
    curator_auto_apply: AtomicBool,
    /// The per-cluster curator's hourly cap and back-off (`curator/gate.rs`).
    curator_gate: Mutex<curator::Gate>,
}

impl Drop for Runtime {
    /// Review timers and scheduled reviews stop with the runtime (an app exit). Nothing is lost:
    /// signals are on disk, and an interrupted review marked nothing reviewed, so it runs again.
    fn drop(&mut self) {
        self.scheduler.shutdown();
    }
}

/// [`Runtime::compress`] refused because a turn holds the session; a caller tells it from other
/// failures with `downcast_ref::<TurnBusy>()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnBusy;

impl std::fmt::Display for TurnBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a turn is running in this session; compress it when it ends"
        )
    }
}

impl std::error::Error for TurnBusy {}

impl Runtime {
    pub fn new(config: RuntimeConfig, bridge: Arc<dyn UserBridge>) -> Result<Self> {
        let store = Store::open(&config.data_dir.join("sessions.db"))?;
        // MEMORY.md / USER.md are the exported view of `memory.db` (Phase 9); the first use
        // migrates them (after a backup copy), nothing happens here.
        let memory = Arc::new(MemoryStore::open(
            config.data_dir.join("memories"),
            config.data_dir.join("memory.db"),
            config.memory.clone(),
        ));
        let skills = Arc::new(SkillStore::new(
            config.data_dir.join("skills"),
            config.skills.clone(),
        ));
        // The files now; their git history off the startup path.
        skills.seed_bundled_in_background();
        // The index follows every skill and memory write; the first refresh runs in the background.
        let index = match athena_tools::index::LocalIndex::open(
            &config.data_dir.join("index.db"),
            skills.clone(),
            memory.clone(),
        ) {
            Ok(index) => {
                index.attach();
                index.notify_changed();
                Some(index)
            }
            Err(e) => {
                tracing::warn!("local index unavailable: {e:#}");
                None
            }
        };
        let approvals = Arc::new(athena_tools::approval::ApprovalStore::new(&config.data_dir));
        let checkpoints = Arc::new(athena_tools::checkpoints::Checkpoints::new(
            config.data_dir.join("checkpoints"),
            false,
        ));
        let ledger = ledger::Ledger::open(config.data_dir.join("requests.json"));
        let signals = signals::SignalStore::open(config.data_dir.join("signals"));
        let budget = Arc::new(Mutex::new(config.budget));
        let store = Arc::new(store);
        let sessions: Arc<session_actor::SessionRegistry> = Arc::default();
        let background_review = Arc::new(AtomicBool::new(true));
        let scheduler = review_schedule::Scheduler::new(review_schedule::Env {
            store: store.clone(),
            memory: memory.clone(),
            skills: skills.clone(),
            index: index.clone(),
            ledger: ledger.clone(),
            signals: signals.clone(),
            data_dir: config.data_dir.clone(),
            bridge: bridge.clone(),
            budget: budget.clone(),
            enabled: background_review.clone(),
            open: sessions.clone(),
        });
        Ok(Self {
            store,
            memory,
            skills,
            index,
            approvals,
            checkpoints,
            mcp: Arc::default(),
            web: Arc::new(athena_tools::web::Web::new(athena_tools::web::cache_dir(
                &config.data_dir,
            ))),
            windows_version: windows_version(),
            ledger,
            signals,
            config,
            bridge,
            sessions,
            scheduler,
            background_review,
            last_activity: Arc::new(Mutex::new(std::time::Instant::now())),
            subagents: Arc::default(),
            disabled_tools: Mutex::new(Default::default()),
            agent_folders: Mutex::new(Default::default()),
            budget,
            project_of: Mutex::new(None),
            model_host: Mutex::new(None),
            curator_running: AtomicBool::new(false),
            curator_auto_apply: AtomicBool::new(false),
            curator_gate: Mutex::new(Default::default()),
        })
    }

    /// Lets the prompt know which project a session was put in by choice (the core's
    /// `projects.json`). Set once, right after [`Runtime::new`].
    pub fn set_project_lookup(&self, lookup: ProjectLookup) {
        *self.project_of.lock() = Some(lookup);
    }

    /// Lets subagents run on the configured models (the core's settings and providers). Set once,
    /// right after the core is made.
    pub fn set_model_host(&self, host: Arc<dyn child_models::ModelHost>) {
        *self.model_host.lock() = Some(host);
    }

    /// The folders besides the session's own that `@file:` / `@folder:` references in `text` may
    /// reach: the other folders of the session's project (`Project::other_folders`). Empty
    /// without such a reference, so a message without one reads neither the store nor the
    /// project file.
    fn reference_roots(&self, open: &OpenSession, session_id: &str, text: &str) -> Vec<PathBuf> {
        if !has_references(text) {
            return Vec::new();
        }
        reference_roots_of(&self.store, self.project_of(session_id).as_deref(), open)
    }

    fn project_of(&self, session_id: &str) -> Option<String> {
        let lookup = self.project_of.lock().clone()?;
        lookup(session_id)
    }

    /// The budget knobs as they are now. A turn copies them once as it starts; a session's
    /// system prompt takes its budget wording from them when it is made.
    pub fn budget(&self) -> budget::BudgetKnobs {
        *self.budget.lock()
    }

    /// Replaces the budget knobs (the `budget` config changed). Applies from the next turn;
    /// what changes the prompt or the tool list applies from the next session, because a
    /// session's prompt is frozen (prompt caching).
    pub fn set_budget(&self, knobs: budget::BudgetKnobs) {
        *self.budget.lock() = knobs;
    }

    /// `curator.auto_apply` (Settings): the curator's proposals are applied directly, through the
    /// same validated paths as an approval, instead of waiting in the staging area.
    pub fn set_curator_auto_apply(&self, on: bool) {
        self.curator_auto_apply.store(on, Ordering::Relaxed);
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The request ledger: today's model requests per provider and purpose.
    pub fn ledger(&self) -> &ledger::Ledger {
        &self.ledger
    }

    /// The quota governor over the ledger (see [`governor`]).
    pub fn governor(&self) -> governor::Governor {
        governor::Governor::new(self.ledger.clone())
    }

    /// The local FTS5 index over skills and memory (kept fresh on every write); `None` when its
    /// file couldn't be opened. Its calls block: use `spawn_blocking` (or its `*_async` methods).
    pub fn index(&self) -> Option<Arc<athena_tools::index::LocalIndex>> {
        self.index.clone()
    }

    /// The skills folder every session shares (the Skills screen edits it too).
    pub fn skills(&self) -> Arc<SkillStore> {
        self.skills.clone()
    }

    /// The skill slash commands: `/skill-name instruction` becomes the message that loads
    /// the skill, and `/bundle-name instruction` the one that loads a bundle's skills (a bundle
    /// wins over a skill of the same name). `None` when `text` names neither.
    pub fn skill_command(&self, text: &str) -> Option<String> {
        let rest = text.trim().strip_prefix('/')?;
        let (name, instruction) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        self.skills
            .bundle_message(name, instruction)
            .or_else(|| self.skills.invocation_message(name, instruction))
    }

    /// Turns automatic background reviews (memory and skills, after turns) on or off.
    pub fn set_background_review(&self, enabled: bool) {
        self.background_review.store(enabled, Ordering::Relaxed);
    }

    /// The dangerous-command policy (Settings shows and edits it).
    pub fn approvals(&self) -> Arc<athena_tools::approval::ApprovalStore> {
        self.approvals.clone()
    }

    /// The memory store every session shares (the Memory screen edits it too).
    pub fn memory(&self) -> Arc<MemoryStore> {
        self.memory.clone()
    }

    /// The writes waiting for the user's review (`staging/` in the data folder): what a tainted
    /// session's `memory` and `skill_manage` calls leave there. Its calls block: use
    /// `spawn_blocking`, or [`Self::apply_staged`].
    pub fn staging(&self) -> athena_tools::staging::StagingStore {
        athena_tools::staging::StagingStore::new(&self.config.data_dir)
    }

    /// Applies a staged item (the user clicked Apply) through the memory and skill stores, so the
    /// limits, the threat scan and the index hooks run as for a direct write. The user's own
    /// action: not a tool call, so taint doesn't stage it again.
    pub async fn apply_staged(&self, id: &str) -> athena_tools::staging::Applied {
        let (staging, memory, skills) = (self.staging(), self.memory.clone(), self.skills.clone());
        let id = id.to_string();
        tokio::task::spawn_blocking(move || staging.apply(&id, &memory, &skills))
            .await
            .unwrap_or_else(|e| athena_tools::staging::Applied::Failed {
                error: format!("The write did not finish: {e}."),
                stale: false,
            })
    }

    fn scratch_dir(&self, session_id: &str) -> PathBuf {
        self.config.data_dir.join("scratch").join(session_id)
    }

    /// Creates a session and freezes its system prompt.
    pub fn create_session(
        &self,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
    ) -> Result<SessionRecord> {
        self.create_session_in(provider, model, context_length, cwd, None)
    }

    /// [`Self::create_session`] for a session put in project `project` by choice: its prompt names
    /// that project's folders, not those of another project that holds the same folder.
    pub fn create_session_in(
        &self,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
        project: Option<&str>,
    ) -> Result<SessionRecord> {
        self.create_session_as(provider, model, context_length, cwd, project, None)
    }

    /// [`Self::create_session_in`] for a thread with an agent ([`Self::agent_catalog`]): its text
    /// is in the frozen prompt and its tools are the thread's ceiling.
    pub fn create_session_as(
        &self,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
        project: Option<&str>,
        agent: Option<&AgentDef>,
    ) -> Result<SessionRecord> {
        let id = athena_store::Store::new_session_id();
        self.insert_new_session(&id, provider, model, context_length, cwd, project, agent)
    }

    /// Freezes the prompt and stores a new session `id`, with what an agent leaves beside it.
    #[allow(clippy::too_many_arguments)]
    fn insert_new_session(
        &self,
        id: &str,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
        project: Option<&str>,
        agent: Option<&AgentDef>,
    ) -> Result<SessionRecord> {
        let mut source = self.prompt_source(self.budget());
        source.project_id = project.map(str::to_string);
        source.agent = agent.map(|agent| Arc::new(agent.clone()));
        let prompt = source.build(&provider.id, model, context_length, cwd, true)?;
        let data_dir = &self.config.data_dir;
        // The subagents' agents this thread's `delegate_task` lists, as they are now: the tool
        // list is part of the cached prompt, so a later change adds none to an open thread.
        let subagents: Vec<AgentDef> = self
            .agent_catalog(cwd)
            .into_iter()
            .filter(|a| a.mode.subagent())
            .collect();
        let listed = agents::listed_text(&subagents);
        if !listed.is_empty() {
            subagent_log::write_agents(data_dir, id, &listed);
        }
        subagent_log::set_titles(data_dir, id, true);
        subagent_log::set_background(data_dir, id, true);
        if let Some(agent) = agent {
            agents::save(data_dir, id, agent)?;
            if agent.project {
                athena_tools::taint::save(
                    data_dir,
                    id,
                    &[athena_tools::taint::project_agent_source(&agent.name)],
                );
            }
        }
        let created = self.store.create_session_with_id(
            id,
            NewSession {
                cwd: cwd.display().to_string().replace('\\', "/"),
                provider: provider.id.clone(),
                model: model.to_string(),
                system_prompt: prompt,
            },
        );
        if created.is_err() {
            agents::forget(data_dir, id);
            athena_tools::taint::forget(data_dir, id);
            subagent_log::forget(data_dir, id);
        }
        created
    }

    /// Creates a session with no folder of its own (a thread of a project with no folder, or of
    /// "No project"): it works in its own scratch folder, `<data>/scratch/<id>`, made here. The path
    /// policy counts that folder as the session's workspace (and the rest of the data folder as
    /// not), and deleting the session removes it unless another session (a branch) works in it,
    /// so such a session never starts in the app's folder, the user's profile or system32.
    /// t3code: `apps/server/src/project/ManagedProjectFolders.ts` (a managed folder per chat).
    pub fn create_scratch_session(
        &self,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
    ) -> Result<SessionRecord> {
        self.create_scratch_session_as(provider, model, context_length, None)
    }

    /// [`Self::create_scratch_session`] for a thread with an agent.
    pub fn create_scratch_session_as(
        &self,
        provider: &ProviderConfig,
        model: &str,
        context_length: Option<usize>,
        agent: Option<&AgentDef>,
    ) -> Result<SessionRecord> {
        let id = athena_store::Store::new_session_id();
        let cwd = self.scratch_dir(&id);
        std::fs::create_dir_all(&cwd)?;
        let created =
            self.insert_new_session(&id, provider, model, context_length, &cwd, None, agent);
        if created.is_err() {
            let _ = std::fs::remove_dir_all(&cwd);
        }
        created
    }

    /// A thread brought in from another app (`athena_core::import`): the caller's id, title,
    /// times and messages, written whole. Like a thread of "No project" it works in its own
    /// scratch folder ([`Self::create_scratch_session`]), and its system prompt is Athena's,
    /// built now; the one it had there is not used. Blocking.
    pub fn import_session(
        &self,
        thread: ImportedSession,
        messages: &[Message],
    ) -> Result<SessionRecord> {
        let cwd = self.scratch_dir(&thread.id);
        std::fs::create_dir_all(&cwd)?;
        let stored = self
            .system_prompt(&thread.provider, &thread.model, None, &cwd)
            .and_then(|system_prompt| {
                let record = SessionRecord {
                    id: thread.id,
                    title: thread.title,
                    cwd: cwd.display().to_string().replace('\\', "/"),
                    provider: thread.provider,
                    model: thread.model,
                    system_prompt,
                    created_at: thread.created_at,
                    updated_at: thread.updated_at,
                    pinned: false,
                };
                self.store.insert_session(&record, messages)?;
                Ok(record)
            });
        if stored.is_err() {
            let _ = std::fs::remove_dir_all(&cwd);
        }
        stored
    }

    /// Whether `cwd` is session `id`'s own scratch folder (a session with no project folder).
    pub fn is_scratch_cwd(&self, id: &str, cwd: &str) -> bool {
        let key = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
        key(cwd) == key(&self.scratch_dir(id).display().to_string())
    }

    /// Switches a session to another model. This rebuilds the frozen system
    /// prompt (model-family guidance differs), so the next request misses the prompt cache.
    pub fn set_session_model(
        &self,
        session_id: &str,
        model: &str,
        context_length: Option<usize>,
    ) -> Result<()> {
        self.set_session_route(session_id, None, model, context_length)
    }

    /// Switches a session to another model, on another provider when `provider` names one (the
    /// next turn is sent there). Rebuilds the frozen prompt like [`Self::set_session_model`].
    pub fn set_session_route(
        &self,
        session_id: &str,
        provider: Option<&str>,
        model: &str,
        context_length: Option<usize>,
    ) -> Result<()> {
        let open = self.open(session_id)?;
        anyhow::ensure!(
            !self.is_running(session_id),
            "the model can't change while a turn is running"
        );
        let (provider, cwd) = {
            let record = open.record.lock();
            (
                provider.map_or_else(|| record.provider.clone(), str::to_string),
                PathBuf::from(&record.cwd),
            )
        };
        // The session keeps its kind of tool list (Phase 11): a model switch under another
        // profile rewrites the prompt but never adds or removes the deferred block.
        let mode = PromptTools::of_session(&open.record.lock().system_prompt);
        let mut source = self.prompt_source(self.budget());
        source.tools = mode;
        source.project_id = self.project_of(session_id);
        source.agent = agents::load(&self.config.data_dir, session_id)?;
        let prompt = source.build(&provider, model, context_length, &cwd, true)?;
        self.store
            .set_provider_model(session_id, &provider, model, &prompt)?;
        let mut record = open.record.lock();
        record.provider = provider;
        record.model = model.to_string();
        record.system_prompt = prompt;
        Ok(())
    }

    fn system_prompt(
        &self,
        provider: &str,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
    ) -> Result<String> {
        self.system_prompt_with(provider, model, context_length, cwd, true)
    }

    /// The frozen prompt; `with_memory` false leaves the memory snapshot out (the curator
    /// runs with `skip_memory`).
    fn system_prompt_with(
        &self,
        provider: &str,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
        with_memory: bool,
    ) -> Result<String> {
        self.prompt_source(self.budget())
            .build(provider, model, context_length, cwd, with_memory)
    }

    /// The curator's prompt: no memory, and no repository's skills (see `curator.rs`).
    fn curator_system_prompt(
        &self,
        provider: &str,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
    ) -> Result<String> {
        let mut source = self.prompt_source(self.budget());
        source.project_skills = false;
        // The curator has its own tool set (the skill tools): nothing deferred, nothing hidden.
        source.tools = PromptTools::All;
        source.build(provider, model, context_length, cwd, false)
    }

    /// Builds a throwaway system prompt on a background thread, so what's set up on first use
    /// (the threat-scan patterns, the skills index) is ready before the first new session.
    pub fn warm_up(&self) {
        let source = self.prompt_source(self.budget());
        std::thread::spawn(move || {
            if let Some(home) = dirs::home_dir() {
                let _ = source.build("warm-up", "warm-up", None, &home, true);
            }
        });
    }

    /// `budget`: the knobs whose wording the prompt takes (a new session: the current ones; a
    /// turn's rebuilds: the turn's own copy, so a turn never mixes two profiles).
    fn prompt_source(&self, budget: budget::BudgetKnobs) -> PromptSource {
        PromptSource {
            project_id: None,
            data_dir: self.config.data_dir.clone(),
            shell: self.config.shell.clone(),
            windows_version: self.windows_version.clone(),
            store: self.store.clone(),
            memory: self.memory.clone(),
            skills: self.skills.clone(),
            project_skills: true,
            budget,
            mcp: self.mcp.clone(),
            tools: match budget.tool_schemas {
                budget::ToolSchemas::All => PromptTools::All,
                budget::ToolSchemas::Deferred => PromptTools::Deferred,
            },
            agent: None,
            agent_text: true,
        }
    }

    /// A subagent's base prompt: the session's, built now without memory (children are
    /// built with `skip_memory`).
    fn child_base_prompt(
        &self,
        open: &OpenSession,
        budget: budget::BudgetKnobs,
        agent: Option<Arc<AgentDef>>,
    ) -> delegate::BasePrompt {
        let mut budget = budget;
        // Only a user message gets the relevant skills attached: a subagent's task doesn't, so
        // its prompt keeps the full list (what `requests` showed before Phase 5).
        if budget.skills_index == budget::SkillsIndex::CategoriesAndRetrieval {
            budget.skills_index = budget::SkillsIndex::Full;
        }
        let mut source = self.prompt_source(budget);
        // A subagent has the whole small set (no `tool_search`: it makes few requests); without
        // `skill_manage` when its parent has none (Phase 11).
        source.tools = if deferred::is_deferred_session(&open.record.lock().system_prompt) {
            PromptTools::NoSkillManage
        } else {
            PromptTools::All
        };
        let (id, cwd) = {
            let record = open.record.lock();
            (record.id.clone(), PathBuf::from(&record.cwd))
        };
        // Read outside the record's lock (it reads `projects.json`).
        source.project_id = self.project_of(&id);
        // Within the thread agent's tools, without its text (a subagent has its own).
        source.agent = agent;
        source.agent_text = false;
        Arc::new(move |provider, model, context_length| {
            source.build(provider, model, context_length, &cwd, false)
        })
    }

    /// How a subagent's own tools are made: the session's kinds of tools, no memory.
    fn child_tools(&self) -> delegate::ChildTools {
        let shell = self.config.shell.clone();
        let store = self.store.clone();
        let skills = self.skills.clone();
        let approvals = self.approvals.clone();
        let checkpoints = self.checkpoints.clone();
        let data_dir = self.config.data_dir.clone();
        let web = self.web.clone();
        Arc::new(move |session_id, cwd, scratch_dir, bridge| {
            SessionTools::new(SessionToolsConfig {
                session_id: session_id.to_string(),
                cwd: cwd.to_path_buf(),
                home: dirs::home_dir().unwrap_or_default(),
                data_dir: data_dir.clone(),
                scratch_dir: scratch_dir.to_path_buf(),
                shell: shell.clone(),
                bridge,
                todos: Vec::new(),
                memory: None,
                history: Some(store.clone()),
                skills: Some(skills.clone()),
                approvals: Some(approvals.clone()),
                checkpoints: Some(checkpoints.clone()),
                web: Some(web.clone()),
            })
        })
    }

    /// Rebuilds a session's frozen prompt as it would be built now (after a compaction), with
    /// the budget wording of the turn's knobs: compaction already rewrites the prompt, so it
    /// follows the profile the session now runs under (no per-session profile is stored).
    fn prompt_rebuild(
        &self,
        open: &OpenSession,
        context_length: Option<usize>,
        budget: budget::BudgetKnobs,
    ) -> compress::PromptRebuild {
        let mut source = self.prompt_source(budget);
        let (id, provider, model, cwd) = {
            let record = open.record.lock();
            // Phase 11: the session keeps its kind of tool list across a compaction (the budget
            // wording follows the profile, the deferred block does not: a session's tools never
            // flip between the full list and the deferred one).
            source.tools = PromptTools::of_session(&record.system_prompt);
            (
                record.id.clone(),
                record.provider.clone(),
                record.model.clone(),
                PathBuf::from(&record.cwd),
            )
        };
        // Read outside the record's lock (it reads `projects.json`).
        source.project_id = self.project_of(&id);
        // A record that cannot be read fails the rebuild, which keeps the prompt there is: one
        // without the agent's text would stay with the thread.
        let unread = match agents::load(&self.config.data_dir, &id) {
            Ok(agent) => {
                source.agent = agent;
                None
            }
            Err(error) => Some(format!("{error:#}")),
        };
        Arc::new(move || match &unread {
            Some(why) => anyhow::bail!("{why}"),
            None => source.build(&provider, &model, context_length, &cwd, true),
        })
    }

    /// The session's loaded data, if it is loaded in this process (nothing is loaded or started).
    fn loaded(&self, session_id: &str) -> Option<Arc<OpenSession>> {
        self.sessions.get(session_id)?.open()
    }

    /// The session's actor (`session_actor.rs`), started on first use: its control state lives
    /// there. Starting it does no store or file work.
    fn handle(&self, session_id: &str) -> Result<session_actor::SessionHandle> {
        self.sessions
            .get_or_spawn(session_id)
            .with_context(|| format!("the session {session_id} could not get its thread"))
    }

    /// The session's actor, started on first use (no store or file work): what the desktop
    /// gateway keeps for the session lives there too (`session_actor::PageState`).
    pub fn session_handle(&self, session_id: &str) -> Result<session_actor::SessionHandle> {
        self.handle(session_id)
    }

    /// The session's actor if it runs (a read: never starts one).
    pub fn existing_session_handle(&self, session_id: &str) -> Option<session_actor::SessionHandle> {
        self.sessions.get(session_id)
    }

    /// The session's loaded data, loading it from the store first if needed (store reads: from
    /// async code, call it off the async workers). Two callers loading at once keep the first.
    fn open(&self, session_id: &str) -> Result<Arc<OpenSession>> {
        if let Some(open) = self.loaded(session_id) {
            return Ok(open);
        }
        let record = self
            .store
            .session(session_id)?
            .with_context(|| format!("no session {session_id}"))?;
        let conversation = Conversation::new_unvalidated(self.store.load_messages(session_id)?);
        let tools = SessionTools::new(SessionToolsConfig {
            session_id: session_id.to_string(),
            cwd: PathBuf::from(&record.cwd),
            home: dirs::home_dir().context("no home directory")?,
            data_dir: self.config.data_dir.clone(),
            scratch_dir: self.scratch_dir(session_id),
            shell: self.config.shell.clone(),
            bridge: self.bridge.clone(),
            todos: restore_todos(&conversation),
            memory: Some(self.memory.clone()),
            history: Some(self.store.clone()),
            skills: Some(self.skills.clone()),
            approvals: Some(self.approvals.clone()),
            checkpoints: Some(self.checkpoints.clone()),
            web: Some(self.web.clone()),
        });
        let user_turns = conversation
            .messages()
            .iter()
            .filter(|m| m.role == rmcp::model::Role::User)
            .filter(|m| {
                m.content
                    .iter()
                    .any(|c| matches!(c, MessageContent::Text(_)))
            })
            .count();
        let tools = tools.with_results(athena_tools::background_results::BackgroundResults::new(
            &self.config.data_dir,
            session_id,
        ));
        let open = OpenSession::new(record, conversation, Arc::new(tools));
        // The actor starts only for a session the store has (an unknown id asked for its
        // messages must not leave a thread behind).
        let handle = self.handle(session_id)?;
        Ok(handle.attach(Arc::new(open), review::Nudges::resumed(user_turns))?)
    }

    /// `open`, with the conversation brought up to date when it is idle: the desktop app and an
    /// editor's agent are separate processes on one store, and either may have written to the
    /// thread since this one loaded it.
    fn open_fresh(&self, session_id: &str) -> Result<Arc<OpenSession>> {
        let open = self.open(session_id)?;
        if !self.is_running(session_id) {
            self.reload_if_stale(&open, session_id);
        }
        Ok(open)
    }

    /// Reloads the conversation from the store when it no longer matches it (another process
    /// wrote): same count and same last message means nothing changed.
    fn reload_if_stale(&self, open: &OpenSession, session_id: &str) {
        let (len, last) = {
            let conversation = open.conversation.lock();
            let messages = conversation.messages();
            (messages.len(), messages.last().and_then(|m| m.id.clone()))
        };
        let (Ok(count), Ok(stored_last)) = (
            self.store.message_count(session_id),
            self.store.last_message_id(session_id),
        ) else {
            return;
        };
        if count == len && stored_last == last {
            return;
        }
        let Ok(messages) = self.store.load_messages(session_id) else {
            return;
        };
        tracing::info!(
            "session {session_id}: the stored conversation changed elsewhere ({len} -> {} messages); reloaded",
            messages.len()
        );
        let conversation = Conversation::new_unvalidated(messages);
        open.tools.reset_todos(restore_todos(&conversation));
        *open.conversation.lock() = conversation;
        *open.context.lock() = None;
    }

    pub fn messages(&self, session_id: &str) -> Result<Vec<Message>> {
        Ok(self.open_fresh(session_id)?.conversation.lock().to_vec())
    }

    /// The edit-and-resend: drops message `keep` and everything after it, so the next
    /// turn continues from the conversation as it was before that message. The todo list goes
    /// back to what it was then. Refused while a turn runs.
    pub fn rewind(&self, session_id: &str, keep: usize) -> Result<Vec<Message>> {
        self.rewind_as(session_id, keep, "rewind")
    }

    /// [`Self::rewind`], saying what asked for it (`rewind`: the page's edit, regenerate,
    /// `/undo` and `/retry`; `undo`: the typed `/undo`; `rollback`: a checkpoint restore) for
    /// the learning signal it leaves: dropping something the agent did is a strong signal that
    /// it got something wrong (`signals.rs`). Earlier signals stay.
    fn rewind_as(&self, session_id: &str, keep: usize, via: &str) -> Result<Vec<Message>> {
        let open = self.open_fresh(session_id)?;
        if self.is_running(session_id) {
            anyhow::bail!("a turn is running in this session");
        }
        // Not under another window's running turn either: rows are keyed by position, so cutting
        // them while it appends would leave a mix of both.
        let _lock = turnlock::TurnLock::acquire(&self.config.data_dir, session_id)?;
        self.reload_if_stale(&open, session_id);
        let (conversation, signal, untold) = {
            let mut conversation = open.conversation.lock();
            let signal = signals::rewind_signal(conversation.messages(), keep, via, |m| {
                m.metadata.operation_note(COMMAND_NOTE, "command").is_some()
            });
            let before = conversation.to_vec();
            compress::cut(&mut conversation, keep);
            let untold = background::dropped(&before, &conversation.to_vec());
            (conversation.clone(), signal, untold)
        };
        // What the dropped messages told of background work that stays is told again (should the
        // cut be undone, the conversation says that it was told).
        if let Some(results) = open.tools.background_results() {
            results.put_back(&untold);
        }
        *open.context.lock() = None;
        self.store
            .replace_messages(session_id, conversation.messages())?;
        // For the files written since a message: which of them came before the one that is sent
        // in the place of what was cut (`athena_tools::checkpoints::edits`).
        self.checkpoints.log_cut(session_id, conversation.len());
        open.tools.reset_todos(restore_todos(&conversation));
        if let Some(signal) = signal {
            // The skills used in the dropped turns didn't work out (`skill_outcomes.rs`).
            skill_outcomes::apply_rewind(&self.skills, session_id, &signal);
            self.signals.record(
                session_id,
                signals::Analysis {
                    signals: vec![signal],
                    denial_reason: None,
                },
            );
        }
        // Activity: the idle clock starts again (a rewind may be what made the review due).
        self.scheduler.idle_from_now(session_id);
        Ok(conversation.to_vec())
    }

    /// The tool definitions every request carries, as sent: the built-in tools and the
    /// connected MCP servers' tools (for a context breakdown).
    pub fn tool_definitions(&self) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
        let builtin = athena_prompts::tools::tool_names()
            .filter_map(|name| athena_prompts::tools::tool_schema(name).ok())
            .map(|schema| {
                serde_json::json!({
                    "name": schema.name,
                    "description": schema.description,
                    "parameters": schema.parameters,
                })
            })
            .collect();
        let mcp = self
            .mcp
            .tools()
            .iter()
            .filter_map(|tool| serde_json::to_value(tool).ok())
            .collect();
        (builtin, mcp)
    }

    /// [`Self::tool_definitions`] as one session's requests carry them: a deferred session
    /// (Phase 11) sends its core tools, `tool_search` and what it loaded, not all of them, so the
    /// page's context breakdown counts that. Any other session (or an unknown id): every tool.
    pub fn session_tool_definitions(
        &self,
        session_id: &str,
    ) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
        let (mut builtin, mcp) = self.tool_definitions();
        let Ok(open) = self.open(session_id) else {
            return (builtin, mcp);
        };
        // The models and agents its `delegate_task` names.
        let host = self.model_host.lock().clone();
        let names = child_models::listed(host.as_ref(), &self.config.data_dir, &open, false);
        let agent_names =
            subagent_log::read_agents(&self.config.data_dir, session_id).unwrap_or_default();
        for tool in builtin
            .iter_mut()
            .filter(|tool| tool["name"] == "delegate_task")
        {
            let said = tool["description"].as_str().unwrap_or_default();
            tool["description"] =
                agents::describe(&child_models::describe(said, &names), &agent_names).into();
            if !subagent_log::has_titles(&self.config.data_dir, session_id) {
                delegate::without_title(&mut tool["parameters"]);
            }
            if !subagent_log::has_background(&self.config.data_dir, session_id) {
                let said = tool["description"].as_str().unwrap_or_default();
                tool["description"] = delegate::waits_by_default(said).into();
                delegate::background_as_before(&mut tool["parameters"]);
            }
        }
        // Without what the thread's agent leaves out.
        let mut mcp = mcp;
        if let Ok(Some(agent)) = agents::load(&self.config.data_dir, session_id) {
            let allowed = |tool: &serde_json::Value| {
                agent.tools.allows(tool["name"].as_str().unwrap_or_default())
            };
            builtin.retain(allowed);
            mcp.retain(allowed);
        }
        let prompt = open.record.lock().system_prompt.clone();
        if !deferred::is_deferred_session(&prompt) {
            return (builtin, mcp);
        }
        let as_tool = |value: &serde_json::Value| {
            let parameters = value["parameters"]
                .as_object()
                .or_else(|| value["inputSchema"].as_object())
                .cloned()
                .unwrap_or_default();
            rmcp::model::Tool::new(
                value["name"].as_str().unwrap_or_default().to_string(),
                value["description"].as_str().unwrap_or_default().to_string(),
                Arc::new(parameters),
            )
        };
        let all: Vec<rmcp::model::Tool> = builtin.iter().chain(&mcp).map(as_tool).collect();
        let conversation = open.conversation.lock().clone();
        let Some(listed) = deferred::listed(all, &prompt, &conversation) else {
            return (builtin, mcp);
        };
        let names: std::collections::HashSet<&str> =
            listed.iter().map(|tool| tool.name.as_ref()).collect();
        let keep = |value: &serde_json::Value| {
            names.contains(value["name"].as_str().unwrap_or_default())
        };
        let mut builtin: Vec<serde_json::Value> = builtin.into_iter().filter(keep).collect();
        if let Ok(search) = athena_prompts::deferred::tool_search_schema() {
            builtin.push(serde_json::json!({
                "name": search.name,
                "description": search.description,
                "parameters": search.parameters,
            }));
        }
        (builtin, mcp.into_iter().filter(keep).collect())
    }

    /// The session's background processes (empty when it isn't open in this process).
    pub fn processes(&self, session_id: &str) -> Vec<serde_json::Value> {
        self.loaded(session_id)
            .map(|open| open.tools.process_list())
            .unwrap_or_default()
    }

    /// The session's background processes as a window shows them (CP11.24), oldest first: the
    /// running ones and the ones that ended in this run as they are now, and what is kept of
    /// those of earlier runs. Blocking.
    pub fn background_processes(&self, session_id: &str) -> Vec<ProcessSnapshot> {
        // The records first: a process that starts in between is then in the live list.
        let mut all = athena_tools::process_records::read(&self.config.data_dir, session_id);
        let live = self
            .loaded(session_id)
            .map(|open| open.tools.process_snapshots())
            .unwrap_or_default();
        all.retain(|kept| live.iter().all(|now| now.id != kept.id));
        all.extend(live);
        all.sort_by(|a, b| (a.started_ms, &a.id).cmp(&(b.started_ms, &b.id)));
        all
    }

    /// Kills one of the session's background processes: its final status (`None` when the
    /// session isn't open here).
    pub async fn kill_process(
        &self,
        session_id: &str,
        process_id: &str,
    ) -> Option<serde_json::Value> {
        let tools = self.loaded(session_id).map(|open| open.tools.clone())?;
        Some(tools.kill_process(process_id).await)
    }

    /// Kills all of the session's background processes; how many were running.
    pub async fn stop_processes(&self, session_id: &str) -> usize {
        let tools = self.loaded(session_id).map(|open| open.tools.clone());
        match tools {
            Some(tools) => tools.kill_all_processes().await,
            None => 0,
        }
    }

    pub fn is_running(&self, session_id: &str) -> bool {
        self.sessions
            .get(session_id)
            .is_some_and(|handle| handle.is_running())
    }

    /// Adds the user's message and runs the agent until it finishes, stops or is cancelled.
    pub fn start_turn(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        text: &str,
    ) -> Result<Turn> {
        self.begin_turn(session_id, provider, options, Start::Prompt(text), Vec::new(), None)
    }

    /// Starts a turn with what background work came to, for an agent that is idle (`background.rs`).
    /// [`background::NotWoken`] (`downcast_ref`) when there is no reason to, seen while the session
    /// is held: a turn that ran meanwhile may have told the agent.
    pub fn wake(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
    ) -> Result<Turn> {
        self.begin_turn(session_id, provider, options, Start::Wake, Vec::new(), None)
    }

    /// Whether [`Self::wake`] would start a turn now: the results that are the reason. It tells the
    /// agent of all that wait ([`Self::background_waiting`]). Blocking.
    pub fn would_wake(
        &self,
        session_id: &str,
    ) -> Result<Result<Vec<athena_tools::background_results::FinishedJob>, background::NotWoken>>
    {
        Ok(self.background_waiting(session_id)?.reasons())
    }

    /// Whether [`Self::background_waiting`] may find anything: a thread that has nothing there is
    /// not loaded for it. Blocking.
    pub fn may_have_background_results(&self, session_id: &str) -> bool {
        match self.loaded(session_id) {
            Some(open) => open.tools.background_results().is_some_and(|r| r.may_wait()),
            None => athena_tools::background_results::any(&self.config.data_dir, session_id),
        }
    }

    /// The results of background work that the agent has not been told of. Blocking.
    pub fn background_waiting(&self, session_id: &str) -> Result<background::Waiting> {
        let open = self.open_fresh(session_id)?;
        Ok(background::waiting(&open, &self.subagents))
    }

    /// [`Self::start_turn`] whose first step is a tool call made for the user (the scripted
    /// prelude: `/review` starts its reviewer with `delegate_task`); the model goes on from its
    /// result.
    pub fn start_turn_with_call(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        text: &str,
        tool: &str,
        arguments: serde_json::Map<String, serde_json::Value>,
    ) -> Result<Turn> {
        let call =
            rmcp::model::CallToolRequestParams::new(tool.to_string()).with_arguments(arguments);
        self.begin_turn(
            session_id,
            provider,
            options,
            Start::Prompt(text),
            Vec::new(),
            Some(call),
        )
    }

    /// [`Self::start_turn`] with images the user attached (raw file bytes, any common format).
    pub fn start_turn_with_images(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        text: &str,
        images: Vec<Vec<u8>>,
    ) -> Result<Turn> {
        self.begin_turn(session_id, provider, options, Start::Prompt(text), images, None)
    }

    /// The `/retry`: drops the provider error that ended the last turn and runs the agent
    /// again from where it stopped, without a new user message.
    pub fn retry_turn(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
    ) -> Result<Turn> {
        self.begin_turn(session_id, provider, options, Start::Again, Vec::new(), None)
    }

    fn begin_turn(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        start: Start<'_>,
        images: Vec<Vec<u8>>,
        prelude: Option<rmcp::model::CallToolRequestParams>,
    ) -> Result<Turn> {
        let text = match start {
            Start::Prompt(text) => Some(text),
            Start::Again | Start::Wake => None,
        };
        // The session's review route, should its review run once it goes quiet.
        let review_route = options.clone();
        let TurnOptions {
            context_length,
            effort,
            supports_vision,
            aux,
            fallback,
            asks_child_models,
            background_subagents,
        } = options;
        let effort_params = effort
            .as_deref()
            .map(|effort| effort_request_params(&provider.base_url, effort));
        let open = self.open(session_id)?;
        let handle = self.handle(session_id)?;
        let cancel = CancellationToken::new();
        // The daily request quota: refused only when it is used up, warned when nearly so.
        let quota_notice = match self.governor().check(&provider.id, Purpose::Main) {
            // A used-up provider with a fallback that may still be used is not a refusal: the
            // turn's first request moves to the fallback (and says so).
            governor::Verdict::Deny(_)
                if fallback.iter().any(|model| {
                    !self
                        .governor()
                        .check(&model.provider.id, Purpose::Main)
                        .is_denied()
                }) =>
            {
                None
            }
            governor::Verdict::Deny(why) => anyhow::bail!("{why}"),
            governor::Verdict::Warn(text) => Some(text),
            governor::Verdict::Allow => None,
        };
        // The turn's loop state: where `/steer` text waits, published with the claim.
        let state: ops::SharedTurnState = Arc::default();
        // The session's run slot (its actor's), then the cross-process lock. Every way out of
        // this function and of the turn's task drops `run`, which frees both.
        let mut run = session::RunGuard::claim(&handle, cancel.clone(), Some(state.clone()))?
            .map_err(|session_actor::Busy| {
                anyhow::anyhow!("a turn is already running in this session")
            })?;
        run.hold(turnlock::TurnLock::acquire(&self.config.data_dir, session_id)?);
        // Another process may have added to the conversation since it was loaded.
        self.reload_if_stale(&open, session_id);
        // The thread's agent: its tools are the ceiling of this turn and of its subagents. A
        // record that cannot be read fails the turn here, before anything is added.
        let agent = agents::load(&self.config.data_dir, session_id)?;
        // Asked while the session is held: no other turn can tell the agent the same.
        let woken = match start {
            Start::Wake => background::wake(&open, &self.subagents)?,
            _ => Vec::new(),
        };
        // Activity: no review timer while the turn runs (its end arms one again).
        self.scheduler
            .turn_started(session_id, provider, &review_route);
        let model = open.record.lock().model.clone();
        // The budget knobs, read once: everything this turn builds takes them from this copy.
        let budget = self.budget();
        let models = provider.provider_with(budget.http_retries).and_then(|llm| {
            let summarizer = summarizer_for(&aux, &llm, &model, context_length, &budget)?;
            let review = match &aux.review {
                Some(aux) => (
                    aux.provider.provider_with(budget.http_retries)?,
                    aux.model.clone(),
                    aux.context_length,
                    aux_effort_params(aux),
                ),
                None => (
                    llm.clone(),
                    model.clone(),
                    context_length,
                    effort_params.clone(),
                ),
            };
            Ok((llm, summarizer, review))
        });
        let (llm, summarizer, review_model) = models?;
        // The providers a request moves to when this one cannot serve it (Phase 12).
        let fallback_chain = fallback::build(&provider.id, &fallback, &budget, &self.ledger);
        let fallback_shared = fallback_chain.as_ref().map(|chain| chain.shared.clone());
        open.tools.begin_turn();
        open.tools.set_vision(supports_vision);
        open.tools.set_limits(tool_limits(&budget));
        open.tools.set_guard(self.approval_guard(&aux, provider, &model, &budget));
        let runtime = TurnRuntime {
            session: open.clone(),
            store: self.store.clone(),
            state: state.clone(),
            persist: true,
            record_usage: true,
            kept: None,
        };
        // A review still running from the last turn is left alone (cancelling it would waste the requests it already made, Phase 4):
        // one that hasn't made its first request waits for this turn to end, one that has is on
        // its own copy of the conversation and finishes. See `session::ReviewHandle`.
        let review_memory = text.is_some()
            && handle
                .ask(|reply| session_actor::Command::TickMemory { reply })
                .unwrap_or(false);
        let review_provider_id = aux
            .review
            .as_ref()
            .map_or_else(|| provider.id.clone(), |aux| aux.provider.id.clone());
        // The background review runs on the auxiliary review model when one is set.
        let (review_llm, review_name, review_context, review_effort) = review_model;
        let review_setup = ReviewSetup {
            store: self.store.clone(),
            bridge: self.bridge.clone(),
            llm: review_llm,
            model: review_name,
            context_length: review_context,
            effort_params: review_effort,
            enabled: self.background_review.clone(),
            ledger: self.ledger.clone(),
            provider_id: review_provider_id,
            budget,
            scheduler: self.scheduler.clone(),
            signals: self.signals.clone(),
        };
        let scheduler = self.scheduler.clone();
        // The local index may attach relevant skills and memory to the message (Phase 5). Its
        // query blocks (SQLite), so a message that gets one is added in the turn's task, like
        // the ones with `@url:` references or images below. Not for a scripted first step (the
        // prelude is added by the synchronous path) nor for the prompts a slash command writes.
        let retrieve =
            (budget.skills_preload > 0 || budget.memory_preload > 0) && self.index.is_some();
        // The first message of a session in a git repository also carries a repository overview
        // (Phase 10, `context_pack.rs`): once, while the conversation has no user message yet, so
        // a resumed session or a later message gets none (the stored block is replayed).
        let pack_target: Option<(PathBuf, PathBuf)> = if budget.context_pack
            && text.is_some_and(preinject::eligible)
            && prelude.is_none()
            && !open
                .conversation
                .lock()
                .messages()
                .iter()
                .any(|m| m.role == rmcp::model::Role::User)
        {
            let cwd = PathBuf::from(open.record.lock().cwd.clone());
            open.tools
                .project_root()
                .or_else(|| athena_tools::project_skills::find_root(&cwd))
                .map(|root| (root, cwd))
        } else {
            None
        };
        let inject = text.is_some_and(preinject::eligible)
            && prelude.is_none()
            && (retrieve || pack_target.is_some());
        let index_for_turn = self.index.clone().filter(|_| inject && retrieve);
        let pack_cache = self.config.data_dir.join("cache").join("context-pack");
        // Another process may have left results since this one last looked (`background.rs`).
        if let Some(results) = open.tools.background_results() {
            results.look_again();
        }
        // A message with `@url:` references or images is added once its pages are fetched and
        // its images prepared, in the turn's task (that can take seconds).
        let deferred = text
            .filter(|t| {
                !images.is_empty() || !athena_tools::references::url_targets(t).is_empty()
            })
            .map(|t| (t.to_string(), images));
        // The message of a turn that gets a block is built now (a refused `@` reference still
        // fails `start_turn`) and added in the task, once the index has answered.
        let mut held: Option<Message> = None;
        // The project's other folders, which an `@file:` reference may name by its full path.
        let roots = text.map(|t| self.reference_roots(&open, session_id, t)).unwrap_or_default();
        let query_text = text.map(str::to_string);
        // What the learning signals need from before the message is added (`signals.rs`); the
        // rest is gathered when the turn ends. No request, nothing the model sees.
        let signal_base = signals::TurnBase::before(open.conversation.lock().messages(), text);
        let mut signal_message_id: Option<String> = None;
        let first_events = match text {
            Some(_) if deferred.is_some() => Ok(Vec::new()),
            Some(text) if inject => {
                user_message(&open, &roots, text, context_length, &Default::default(), &[]).map(|user| {
                    held = Some(user);
                    Vec::new()
                })
            }
            Some(text) => user_message(&open, &roots, text, context_length, &Default::default(), &[])
                .and_then(|user| {
                    // What background work came to since the last turn, right before the message.
                    let ended = background::untold_in(&open);
                    let note = (!ended.is_empty())
                        .then(|| background::note(&ended, background::How::Start));
                    let mut events = Vec::new();
                    if let Some(note) = note {
                        runtime.append(note.clone())?;
                        events.push(AgentEvent::Message(note));
                    }
                    runtime.append(user.clone())?;
                    signal_message_id = user.id.clone();
                    events.push(AgentEvent::Message(user));
                    // A scripted first step: the assistant's tool call, which the turn's tool
                    // step runs before any model call.
                    if let Some(call) = prelude {
                        let id =
                            format!("call_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                        let request = Message::assistant()
                            .with_tool_request(id, Ok(call))
                            .with_generated_id_if_missing();
                        runtime.append(request.clone())?;
                        events.push(AgentEvent::Message(request));
                    }
                    Ok(events)
                }),
            None if start == Start::Wake => {
                let note = background::note(&woken, background::How::Wake);
                runtime
                    .append(note.clone())
                    .map(|()| vec![AgentEvent::Message(note)])
            }
            None => runtime
                .drop_trailing_errors()
                .and_then(|conversation| conversation.context("there is no failed turn to retry"))
                .map(|conversation| vec![AgentEvent::HistoryReplaced(conversation)]),
        };
        let first_events = first_events?;
        let mut turn_start = open.conversation.lock().messages().len();
        let web = self.web.clone();
        let rebuild_prompt = self.prompt_rebuild(&open, context_length, budget);
        let delegator = self.delegator(
            &open,
            child_models::TurnModel {
                llm: llm.clone(),
                provider: provider.clone(),
                model: model.clone(),
                effort: effort.clone(),
                context_length,
                supports_vision,
                summarizer: summarizer.clone(),
            },
            aux.clone(),
            asks_child_models,
            background_subagents,
            budget,
            agent.clone(),
        );
        let self_mcp = self.mcp.clone();
        // The tools switched off as this turn starts (a switch applies from the next turn), and
        // the ones the thread's agent leaves out.
        let disabled = agents::ToolGate::new(Arc::new(self.disabled_tools.lock().clone()))
            .within(agent);
        *self.last_activity.lock() = std::time::Instant::now();
        let last_activity = self.last_activity.clone();

        let (events_tx, events_rx) = mpsc::unbounded_channel();
        for event in first_events {
            let _ = events_tx.send(RuntimeEvent::Agent(event));
        }
        if let Some(text) = quota_notice {
            let _ = events_tx.send(RuntimeEvent::Notice(text));
        }
        let session_id = session_id.to_string();
        let turn_cancel = cancel.clone();
        // A turn that panics (a bug in a tool, say) must still end: otherwise the session stays
        // "running", Stop finds nothing to stop, and every new prompt waits behind it forever.
        let guard_session = runtime.session.clone();
        let guard_events = events_tx.clone();
        let guard_store = runtime.store.clone();
        // Every model call of the turn is a `main` request in the ledger (the context is a
        // task-local, so it is set around this task; tasks the turn spawns need their own).
        let request_context = self.ledger.context(athena_llm::observer::Purpose::Main, Some(&session_id));
        // A daily-limit 429 that ends the turn teaches the ledger the provider's limit.
        let (learn_ledger, learn_provider) = (self.ledger.clone(), provider.id.clone());
        let signal_store = self.signals.clone();
        let skill_store = self.skills.clone();
        // What a queued prompt with Steer on needs to join this turn (`queued_steer`).
        let queued = queued_steer::QueuedSteers {
            handle: handle.clone(),
            session: runtime.session.clone(),
            web: web.clone(),
            cancel: turn_cancel.clone(),
            context_length,
            roots: {
                let (store, lookup, open, id) = (
                    self.store.clone(),
                    self.project_of.lock().clone(),
                    runtime.session.clone(),
                    session_id.clone(),
                );
                Arc::new(move |text: &str| {
                    if !has_references(text) {
                        return Vec::new();
                    }
                    let project = lookup.as_ref().and_then(|lookup| lookup(&id));
                    reference_roots_of(&store, project.as_deref(), &open)
                })
            },
            refused: Default::default(),
        };
        let turn_actor = handle;
        let turn = tokio::spawn(athena_llm::observer::scope(request_context, async move {
            let mut signal_message_id = signal_message_id;
            // The skills the local index attached to this turn's message (a use, `skill_outcomes`).
            let mut attached_skills: Vec<String> = Vec::new();
            if deferred.is_some() || held.is_some() {
                let built: Result<Message> = match deferred {
                    Some((text, images)) => {
                        prompt_message(
                            &runtime.session,
                            &web,
                            &turn_cancel,
                            roots.clone(),
                            text,
                            context_length,
                            images,
                        )
                        .await
                    }
                    None => held.take().context("the message to add is missing"),
                };
                // What the index finds for this message; any trouble means no block.
                let block = match index_for_turn.filter(|_| built.is_ok()) {
                    Some(index) => {
                        let (mut query, attached, query_cwd) = {
                            let session = &runtime.session;
                            // One lock at a time (the record's is released first).
                            let cwd = PathBuf::from(session.record.lock().cwd.clone());
                            let conversation = session.conversation.lock();
                            (
                                athena_tools::index::IndexQuery {
                                    message: query_text.clone().unwrap_or_default(),
                                    last_assistant: preinject::last_assistant_text(
                                        conversation.messages(),
                                    ),
                                    // Looked up below, off the async workers.
                                    project: None,
                                    // This session's repository: its skills join the user's
                                    // own in the search, no other repository's.
                                    project_root: session.tools.project_root(),
                                },
                                preinject::already_attached(conversation.messages()),
                                cwd,
                            )
                        };
                        // Looks for the repository's `.git` up the folder tree (a few stats).
                        query.project = tokio::task::spawn_blocking(move || {
                            athena_tools::index::project_name(&query_cwd)
                        })
                        .await
                        .unwrap_or_default();
                        let limits = preinject::limits(
                            &query.message,
                            budget.skills_preload as usize,
                            budget.memory_preload as usize,
                        );
                        let block = tokio::select! {
                            block = preinject::retrieve(index, query, limits, attached) => block,
                            _ = turn_cancel.cancelled() => None,
                        };
                        // A repository's skill put in front of the model is text its author
                        // wrote: the session turns careful (`project_skills.rs`).
                        if let Some(name) = block.as_ref().and_then(|b| b.project_skills.first()) {
                            runtime
                                .session
                                .tools
                                .mark_tainted(athena_tools::taint::project_skill_source(name))
                                .await;
                        }
                        block
                    }
                    None => None,
                };
                // The repository overview goes in front of whatever the index attached (or
                // alone). Collected off the async workers, bounded in time; no pack when it
                // fails. Not tainting (see `context_pack.rs`).
                let block = match pack_target {
                    Some((root, cwd)) if built.is_ok() && !turn_cancel.is_cancelled() => {
                        let pack = tokio::select! {
                            pack = context_pack::build(root, cwd, Some(pack_cache), context_pack::Git::system()) => pack,
                            _ = turn_cancel.cancelled() => None,
                        };
                        match (pack, block) {
                            (Some(pack), Some(block)) => Some(block.with_pack(&pack)),
                            (Some(pack), None) => Some(preinject::Block::pack_only(&pack)),
                            (None, block) => block,
                        }
                    }
                    _ => block,
                };
                // As on the synchronous path: what background work came to, right before the
                // message. Looked up last, so that what ended while it was prepared is told too.
                let ended = match &built {
                    Ok(_) => background::untold_now(&runtime.session).await,
                    Err(_) => Vec::new(),
                };
                let note = (!ended.is_empty())
                    .then(|| background::note(&ended, background::How::Start));
                let added = built
                    .map(|user| match &block {
                        Some(block) => block.attach(user),
                        None => user,
                    })
                    .and_then(|user| {
                        if let Some(note) = note {
                            runtime.append(note.clone())?;
                            let _ = events_tx.send(RuntimeEvent::Agent(AgentEvent::Message(note)));
                        }
                        runtime.append(user.clone())?;
                        Ok(user)
                    });
                match added {
                    Ok(user) if !turn_cancel.is_cancelled() => {
                        signal_message_id = user.id.clone();
                        if let Some(block) = &block {
                            attached_skills = block.skills.clone();
                        }
                        turn_start = runtime.session.conversation.lock().len();
                        let _ = events_tx.send(RuntimeEvent::Agent(AgentEvent::Message(user)));
                    }
                    outcome => {
                        let status = match outcome {
                            Err(error) => TurnStatus::Failed(format!("{error:#}")),
                            Ok(_) => TurnStatus::Cancelled,
                        };
                        // Flushed while the turn still holds the session, as at the normal end:
                        // a next turn's writes and failures are not this one's.
                        let saved = flush_turn(&runtime.store, &session_id).await;
                        drop(run);
                        let status = after_save(&session_id, status, saved);
                        let _ = events_tx.send(RuntimeEvent::TurnFinished(status));
                        scheduler.idle_from_now(&session_id);
                        return;
                    }
                }
            }
            let (agent_tx, mut agent_rx) = mpsc::unbounded_channel();
            let forward_tx = events_tx.clone();
            let forward = tokio::spawn(async move {
                while let Some(event) = agent_rx.recv().await {
                    let _ = forward_tx.send(RuntimeEvent::Agent(event));
                }
            });
            let emit = Emitter::new(agent_tx, turn_cancel.clone());
            let tool_names: Vec<String> = SessionTools::tool_names()
                .into_iter()
                .map(str::to_string)
                .chain(self_mcp.tool_names())
                .collect();
            // Phase 11: a session whose frozen prompt holds the deferred block has the core tools
            // and `tool_search`; the wrapper is transparent in any other session.
            let deferred_session =
                deferred::is_deferred_session(&runtime.session.record.lock().system_prompt);
            let mut unhandled_names = tool_names.clone();
            if deferred_session {
                unhandled_names.retain(|name| name != athena_prompts::deferred::REVIEW_ONLY);
                unhandled_names.push(athena_prompts::deferred::TOOL_SEARCH.to_string());
            }
            let mut tool_names = tool_names;
            if deferred_session {
                tool_names.push(athena_prompts::deferred::TOOL_SEARCH.to_string());
            }
            let deferral = Arc::new(deferred::DeferredTools::new(
                Arc::new(delegate::DelegatingTools {
                    inner: runtime.session.tools.clone(),
                    delegator,
                }),
                disabled.clone(),
            ));
            let tools: Arc<dyn ToolProvider<TurnSession>> = Arc::new(ops::GuardedTools {
                inner: deferral.clone(),
                scratch_dir: runtime.session.tools.scratch_dir().to_path_buf(),
                state: state.clone(),
                result_limit: ops::result_size_limit(context_length, &budget),
                disabled: disabled.clone(),
                taint: Some(runtime.session.tools.clone()),
            });
            let mut model_config = ModelConfig::new(&model)
                .with_context_limit(context_length)
                .with_vision_support(supports_vision);
            if let Some(params) = effort_params {
                model_config = model_config.with_merged_request_params(params);
            }
            let agent = agent_loop::AgentLoop {
                budget: ops::IterationBudget {
                    state: state.clone(),
                    max_iterations: budget.max_iterations,
                },
                validate: ops::ValidateToolCalls::new(state.clone(), tool_names.clone(), &budget),
                tools: ToolOperation::new().with_provider(tools),
                unhandled: ops::UnhandledToolCalls {
                    tool_names: unhandled_names,
                    disabled: disabled.clone(),
                    deferred: Some(deferral),
                },
                steer: Some(ops::DeliverSteer {
                    state: state.clone(),
                    queued: Some(queued),
                    background: Some(runtime.session.clone()),
                }),
                length: ops::LengthContinuation::new(state.clone(), &budget),
                empty: ops::EmptyResponseRecovery {
                    state: state.clone(),
                },
                compress: Some(compress::AutoCompress {
                    state: state.clone(),
                    summarizer: summarizer.clone(),
                    rebuild_prompt,
                    fallback: fallback_shared,
                }),
                inference: {
                    let runner = InferenceRunner::new(llm, model_config)
                        .with_empty_response_retries(budget.empty_response_retries)
                        .with_retries(retries(&budget, &state));
                    match fallback_chain {
                        Some(chain) => runner.with_fallback(chain),
                        None => runner,
                    }
                },
                cancel: turn_cancel.clone(),
            };
            let result = agent.run(&runtime, &emit).await;
            drop(agent);
            drop(emit);
            let _ = forward.await;
            // The turn boundary: everything it queued is committed while it still holds the
            // session, before anything else sees that it ended.
            let saved = flush_turn(&runtime.store, &session_id).await;
            if saved.is_ok() {
                // What background work came to is in the conversation for good.
                background::clear(&runtime.session).await;
            }
            // Read while the turn still holds the session, so the next one can't add to it yet.
            let signal_answer =
                signals::final_answer(runtime.session.conversation.lock().messages());
            drop(run);
            if let Some(text) = state.lock().pending_steer.take() {
                let _ = events_tx.send(RuntimeEvent::SteerUndelivered(text));
            }
            let status = match result {
                Ok(_) if turn_cancel.is_cancelled() => TurnStatus::Cancelled,
                Ok(_) => TurnStatus::Completed,
                Err(error) => {
                    tracing::error!("turn failed: {error:#}");
                    TurnStatus::Failed(format!("{error:#}"))
                }
            };
            let status = after_save(&session_id, status, saved);
            let limit_error = {
                let conversation = runtime.session.conversation.lock();
                conversation.messages().last().and_then(|last| {
                    last.content
                        .iter()
                        .find_map(|content| content.as_error())
                        .map(|error| error.message.clone())
                })
            };
            if let Some(text) = limit_error
                && athena_llm::retry::is_usage_limit(&text)
                && let Some(limit) = ledger::daily_limit_in(&text)
            {
                learn_ledger.learn_limit(&learn_provider, limit);
            }
            *last_activity.lock() = std::time::Instant::now();
            let finished = status == TurnStatus::Completed;
            // The learning signals: computed here from what the turn already has (no request),
            // written by the signal store's own thread (no disk work on this task).
            let outcome = {
                let mut state = state.lock();
                signals::TurnOutcome {
                    message_id: signal_message_id,
                    steers: std::mem::take(&mut state.steers),
                    calls: std::mem::take(&mut state.calls),
                    call_count: state.call_count,
                    completed: finished,
                    answer: signal_answer,
                }
            };
            let analysis = signals::analyze(&signal_base, &outcome);
            // How the skills used in this turn did, and what this turn says about the one before
            // (a correction): zero requests, the file work on a blocking thread, done before the
            // page hears the turn is over.
            let plan = skill_outcomes::plan(
                &signal_base,
                &analysis,
                &outcome.calls,
                &attached_skills,
                match &status {
                    TurnStatus::Completed => skill_outcomes::Ended::Completed,
                    TurnStatus::Cancelled => skill_outcomes::Ended::Cancelled,
                    TurnStatus::Failed(_) => skill_outcomes::Ended::Failed,
                },
            );
            signal_store.record(&session_id, analysis);
            if !plan.uses.is_empty() || !plan.worsen.is_empty() {
                let session = session_id.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    skill_outcomes::apply(&skill_store, &session, &plan)
                })
                .await;
            }
            let _ = events_tx.send(RuntimeEvent::TurnFinished(status));
            if let Some(setup) = review_setup.after_turn(
                &runtime.session,
                &turn_actor,
                turn_start,
                review_memory,
                finished,
            ) {
                // `nudges`: no counter is due, but the learning signals may be.
                setup.after_turn_signals(&runtime.session, &turn_actor).await;
            }
            // `idle_once`: the session's review waits for it to go quiet from here.
            scheduler.idle_from_now(&session_id);
        }));
        tokio::spawn(async move {
            if let Err(error) = turn.await
                && error.is_panic()
            {
                tracing::error!("turn crashed: {error}");
                // The turn's `RunGuard` was dropped with its task, before this.
                let session_id = guard_session.record.lock().id.clone();
                let saved = flush_turn(&guard_store, &session_id).await;
                let status = TurnStatus::Failed(
                    "The turn stopped on an internal error (details in the log).".into(),
                );
                let _ = guard_events.send(RuntimeEvent::TurnFinished(after_save(
                    &session_id,
                    status,
                    saved,
                )));
            }
        });
        Ok(Turn {
            events: events_rx,
            cancel,
        })
    }

    /// The `/refine [focus]`: reviews the conversation now, in the background, saving
    /// lessons to memory and skills. The result arrives through the bridge's `review_finished`.
    pub fn refine(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        focus: Option<String>,
    ) -> Result<()> {
        let open = self.open(session_id)?;
        let handle = self.handle(session_id)?;
        anyhow::ensure!(
            !handle.is_running(),
            "a turn is running in this session; refine it when it ends"
        );
        anyhow::ensure!(
            !open.conversation.lock().messages().is_empty(),
            "Nothing to refine yet — send a message first."
        );
        // The budget knobs, read once for this review.
        let budget = self.budget();
        let (llm, model, context_length, effort_params) = match &options.aux.review {
            Some(aux) => (
                aux.provider.provider_with(budget.http_retries)?,
                aux.model.clone(),
                aux.context_length,
                aux_effort_params(aux),
            ),
            None => (
                provider.provider_with(budget.http_retries)?,
                open.record.lock().model.clone(),
                options.context_length,
                options
                    .effort
                    .as_deref()
                    .map(|effort| effort_request_params(&provider.base_url, effort)),
            ),
        };
        let setup = ReviewSetup {
            store: self.store.clone(),
            bridge: self.bridge.clone(),
            llm,
            model,
            context_length,
            effort_params,
            enabled: self.background_review.clone(),
            ledger: self.ledger.clone(),
            provider_id: options
                .aux
                .review
                .as_ref()
                .map_or_else(|| provider.id.clone(), |aux| aux.provider.id.clone()),
            budget,
            scheduler: self.scheduler.clone(),
            signals: self.signals.clone(),
        };
        // One review per session at a time: the user's report would never come if it were
        // skipped silently.
        anyhow::ensure!(
            !self.scheduler.is_busy(session_id),
            "This session is being reviewed in the background; refine it when that ends."
        );
        let skills = SessionTools::tool_names().contains(&"skill_manage");
        setup.start(&open, &handle, true, skills, focus, true);
        Ok(())
    }

    /// The `/compress [focus]`: summarizes the conversation now, between turns. Runs like a
    /// turn (it can be cancelled, and no turn starts meanwhile); the events end with
    /// `TurnFinished`, failed with "Nothing to compress yet." when there's nothing to summarize.
    pub fn compress(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        focus: Option<String>,
    ) -> Result<Turn> {
        let open = self.open(session_id)?;
        let handle = self.handle(session_id)?;
        let cancel = CancellationToken::new();
        // Runs like a turn: the run slot and the cross-process lock, freed when `run` drops.
        let mut run = session::RunGuard::claim(&handle, cancel.clone(), None)?
            .map_err(|session_actor::Busy| anyhow::Error::new(TurnBusy))?;
        run.hold(turnlock::TurnLock::acquire(&self.config.data_dir, session_id)?);
        self.reload_if_stale(&open, session_id);
        // The budget knobs, read once for this compression.
        let budget = self.budget();
        let llm = provider.provider_with(budget.http_retries)?;
        let rebuild_prompt = self.prompt_rebuild(&open, options.context_length, budget);
        let model = open.record.lock().model.clone();
        let summarizer =
            summarizer_for(&options.aux, &llm, &model, options.context_length, &budget)?;
        let store = self.store.clone();
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let turn_cancel = cancel.clone();
        let context = self.ledger.context(Purpose::Compress, Some(session_id));
        tokio::spawn(athena_llm::observer::scope(context, async move {
            let _ = events_tx.send(RuntimeEvent::Agent(AgentEvent::Compacting));
            let conversation = open.conversation.lock().clone();
            let fixed = compress::estimate_text(&open.record.lock().system_prompt)
                + compress::tool_definition_tokens();
            let result = tokio::select! {
                result = compress::compact(&conversation, fixed, &summarizer, focus.as_deref(), None) => Some(result),
                _ = turn_cancel.cancelled() => None,
            };
            let status = match result {
                None => TurnStatus::Cancelled,
                Some(Ok(None)) => TurnStatus::Failed("Nothing to compress yet.".into()),
                Some(Err(error)) => TurnStatus::Failed(format!("{error:#}")),
                Some(Ok(Some(compacted))) => {
                    let prompt = rebuild_prompt().ok();
                    let conversation = compacted.conversation;
                    match open.apply_compaction(&store, conversation.clone(), prompt) {
                        Ok(()) => {
                            let _ = events_tx.send(RuntimeEvent::Agent(
                                AgentEvent::HistoryReplaced(conversation),
                            ));
                            let _ = events_tx.send(RuntimeEvent::Agent(AgentEvent::Compacted {
                                tokens: compacted.notice.tokens_after,
                            }));
                            TurnStatus::Completed
                        }
                        Err(error) => TurnStatus::Failed(format!("{error:#}")),
                    }
                }
            };
            let session_id = open.record.lock().id.clone();
            let saved = flush_turn(&store, &session_id).await;
            let status = after_save(&session_id, status, saved);
            drop(run);
            let _ = events_tx.send(RuntimeEvent::TurnFinished(status));
        }));
        Ok(Turn {
            events: events_rx,
            cancel,
        })
    }

    /// What fills the context window, estimated: the frozen
    /// prompt split into its skills index, memory and the rest, the tool definitions, and the
    /// conversation the model sees.
    pub fn context_breakdown(&self, session_id: &str) -> Result<ContextBreakdown> {
        let open = self.open(session_id)?;
        let prompt = open.record.lock().system_prompt.clone();
        // The full list, or the categories a `requests` session's prompt has instead.
        let skills = [
            ("<available_skills>", "</available_skills>"),
            ("<skill_categories>", "</skill_categories>"),
        ]
        .into_iter()
        .find_map(|(open, close)| match (prompt.find(open), prompt.find(close)) {
            (Some(start), Some(end)) if end > start => {
                Some(compress::estimate_text(&prompt[start..end + close.len()]))
            }
            _ => None,
        })
        .unwrap_or(0);
        let scope = open.tools.memory_scope();
        let snapshot = self.memory.snapshot_for(scope.as_deref());
        let memory = [snapshot.memory, snapshot.user, snapshot.project]
            .into_iter()
            .flatten()
            .filter(|block| prompt.contains(block.as_str()))
            .map(|block| compress::estimate_text(&block))
            .sum::<usize>();
        let total = compress::estimate_text(&prompt);
        Ok(ContextBreakdown {
            system_prompt: total.saturating_sub(skills + memory),
            // What this session's requests carry (a deferred one: not every tool), counted like
            // `compress::tool_definition_tokens`.
            tool_definitions: self
                .session_tool_definitions(session_id)
                .0
                .iter()
                .map(|tool| {
                    tool["name"].as_str().map_or(0, str::len)
                        + tool["description"].as_str().map_or(0, str::len)
                        + tool["parameters"].to_string().len()
                })
                .sum::<usize>()
                .div_ceil(4),
            skills,
            memory,
            conversation: compress::estimate_messages(open.conversation.lock().messages()),
        })
    }

    /// What the session has read that isn't the user's (Phase 6): the page's "careful" state.
    pub fn taint(&self, session_id: &str) -> Result<athena_tools::taint::Taint> {
        Ok(self.open(session_id)?.tools.taint())
    }

    /// A session made from another one's messages (a branch) starts as careful as that one: it
    /// carries the same untrusted text. The whole taint is copied even when the branch was cut
    /// before the tainting read (the conservative side). Call it before `to` is opened. Blocking
    /// (a small file): the gateway's branch handler already does its store work in line.
    pub fn copy_taint(&self, from: &str, to: &str) {
        let open = self.loaded(from);
        let sources = match open {
            Some(open) => Some(open.tools.taint()).filter(|t| t.is_tainted()).map(|t| t.sources),
            None => athena_tools::taint::load(&self.config.data_dir, from),
        };
        if let Some(sources) = sources {
            athena_tools::taint::save(&self.config.data_dir, to, &sources);
        }
    }

    /// The MCP servers (Settings configures them; their tools join every turn).
    pub fn mcp(&self) -> Arc<mcp::McpManager> {
        self.mcp.clone()
    }

    /// The `/yolo`: turns approval prompts off (or on) for one session. Returns the new state.
    pub fn toggle_yolo(&self, session_id: &str) -> Result<bool> {
        let open = self.open(session_id)?;
        let on = !open.tools.yolo();
        open.tools.set_yolo(on);
        Ok(on)
    }

    /// Takes Settings' `approvals.mode` (the default mode for new threads). A session already
    /// loaded with no mode of its own keeps the mode it has been running in: the setting applies
    /// to the sessions loaded afterwards.
    pub fn set_default_mode(&self, value: &str) {
        let before = self.approvals.settings_mode();
        let loaded: Vec<_> = self.sessions.all().iter().filter_map(|h| h.open()).collect();
        let followers: Vec<_> = loaded
            .iter()
            .filter(|open| !open.tools.has_mode())
            .collect();
        self.approvals.set_setting(value);
        if self.approvals.settings_mode() != before {
            for open in followers {
                open.tools.set_mode(before);
            }
        }
    }

    /// The session's approval mode (its own, else Settings'); see [`athena_tools::ApprovalMode`].
    /// A session that is not loaded has no pick of its own yet: it starts from Settings'.
    pub fn approval_mode(&self, session_id: &str) -> athena_tools::ApprovalMode {
        self.loaded(session_id)
            .map_or_else(|| self.approvals.settings_mode(), |open| open.tools.mode())
    }

    /// The session's approval mode when it is loaded in this process; `None` when it is not (it
    /// then starts from Settings' at its next load: [`athena_tools::SessionTools::mode`]).
    pub fn loaded_approval_mode(&self, session_id: &str) -> Option<athena_tools::ApprovalMode> {
        self.loaded(session_id).map(|open| open.tools.mode())
    }

    pub fn set_approval_mode(
        &self,
        session_id: &str,
        mode: athena_tools::ApprovalMode,
    ) -> Result<()> {
        self.open(session_id)?.tools.set_mode(mode);
        Ok(())
    }

    /// The thread's Python environment for the agent's shell (CP11.4): activated before the next
    /// command; the next `terminal` result says so once. `false` when it was already the one, or
    /// when the session is not loaded and `load` is false (a turn's start sets it then).
    pub fn set_python_activation(
        &self,
        session_id: &str,
        activation: Option<athena_tools::PythonActivation>,
        load: bool,
    ) -> Result<bool> {
        let open = if load {
            self.open(session_id)?
        } else {
            match self.loaded(session_id) {
                Some(open) => open,
                None => return Ok(false),
            }
        };
        Ok(open.tools.set_python(activation))
    }

    /// The Python environment set on a loaded session's shell (none when not loaded).
    pub fn python_activation(&self, session_id: &str) -> Option<athena_tools::PythonActivation> {
        self.loaded(session_id)?.tools.python()
    }

    /// Why the thread's Python environment could not be activated in the agent's shell (a
    /// session not loaded has tried nothing).
    pub fn python_activation_error(&self, session_id: &str) -> Option<String> {
        self.loaded(session_id)?.tools.python_error()
    }

    pub fn yolo(&self, session_id: &str) -> bool {
        self.loaded(session_id)
            .is_some_and(|open| open.tools.yolo())
    }

    /// The filesystem checkpoints (Settings turns them on and off).
    pub fn checkpoints(&self) -> Arc<athena_tools::checkpoints::Checkpoints> {
        self.checkpoints.clone()
    }

    /// The `/rollback [diff] [N] [file] [--all]`. A restore also undoes the last chat turn,
    /// so the conversation matches the files. Returns the conversation after it, which ends with
    /// the report.
    pub fn rollback(&self, session_id: &str, args: &str) -> Result<Vec<Message>> {
        let open = self.idle_session(session_id)?;
        let cwd = PathBuf::from(&open.record.lock().cwd);
        let home = dirs::home_dir().context("no home directory")?;
        let outcome = commands::rollback(&self.checkpoints, &cwd, &home, args);
        let mut report = outcome.report;
        if outcome.restored && self.undo_last_turn(&open, session_id)? > 0 {
            report.push_str("\n\nChat turn undone to match restored file state.");
        }
        self.add_command_output(&open, "rollback", &report)
    }

    /// Drops the last typed turn (after a whole-folder restore, so the conversation matches the
    /// files); how many messages it removed.
    fn undo_last_turn(&self, open: &OpenSession, session_id: &str) -> Result<usize> {
        let (last_turn, total) = {
            let conversation = open.conversation.lock();
            let messages = conversation.messages();
            let last = messages.iter().rposition(|m| {
                m.role == rmcp::model::Role::User
                    && m.is_user_visible()
                    && !m.is_tool_response()
                    && m.content
                        .iter()
                        .any(|c| matches!(c, MessageContent::Text(_)))
            });
            (last, messages.len())
        };
        let Some(index) = last_turn else {
            return Ok(0);
        };
        let kept = self.rewind_as(session_id, index, "rollback")?;
        self.prune_call_files(session_id, &kept);
        Ok(total - index)
    }

    /// The checkpoint folder of a session: its working folder's project root.
    pub fn checkpoint_dir(&self, session_id: &str) -> Result<PathBuf> {
        let open = self.open(session_id)?;
        let cwd = PathBuf::from(&open.record.lock().cwd);
        let home = dirs::home_dir().context("no home directory")?;
        Ok(self.checkpoints.working_dir_for(&cwd, &home))
    }

    /// Restores a session's files to a checkpoint (one file, or the folder: `all` overwrites hand
    /// edits too), and after a whole-folder restore undoes the last chat turn, as `/rollback`
    /// does. The restore, and how many messages were dropped.
    pub fn restore_checkpoint(
        &self,
        session_id: &str,
        hash: &str,
        file: Option<&str>,
        all: bool,
    ) -> Result<(athena_tools::checkpoints::Restored, usize)> {
        let open = self.idle_session(session_id)?;
        let workdir = self.checkpoint_dir(session_id)?;
        let restored = self
            .checkpoints
            .restore(&workdir, hash, file, !all && file.is_none())
            .map_err(|e| anyhow::anyhow!(e))?;
        let removed = if file.is_none() {
            self.undo_last_turn(&open, session_id)?
        } else {
            0
        };
        Ok((restored, removed))
    }

    /// The `/diff [working|staged|all|session] [--stat] [path…]`. Returns the conversation
    /// after it, which ends with the diff.
    pub fn diff(&self, session_id: &str, args: &str) -> Result<Vec<Message>> {
        let open = self.idle_session(session_id)?;
        let output = self.diff_report(session_id, args)?;
        self.add_command_output(&open, "diff", &output)
    }

    /// `/diff`'s report, without adding it to the conversation (the desktop shows it as a note).
    pub fn diff_report(&self, session_id: &str, args: &str) -> Result<String> {
        let open = self.open(session_id)?;
        let cwd = PathBuf::from(&open.record.lock().cwd);
        let home = dirs::home_dir().context("no home directory")?;
        Ok(commands::diff(&self.checkpoints, &cwd, &home, args))
    }

    /// The `/undo [N]`: removes the last N exchanges (default 1). Returns the conversation
    /// after it (ending with the report) and the first removed message as the user typed it, for
    /// the composer.
    pub fn undo(&self, session_id: &str, args: &str) -> Result<(Vec<Message>, Option<String>)> {
        let open = self.idle_session(session_id)?;
        let turns = match args.trim() {
            "" => 1,
            arg => match arg.parse::<usize>() {
                Ok(n) if n > 0 => n,
                _ => {
                    let report = format!("Invalid count \"{arg}\" — use /undo or /undo N.");
                    return Ok((self.add_command_output(&open, "undo", &report)?, None));
                }
            },
        };
        let starts: Vec<usize> = open
            .conversation
            .lock()
            .messages()
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.role == rmcp::model::Role::User
                    && m.is_user_visible()
                    && !m.is_tool_response()
                    && m.content
                        .iter()
                        .any(|c| matches!(c, MessageContent::Text(_)))
            })
            .map(|(index, _)| index)
            .collect();
        let Some(&start) = starts
            .iter()
            .rev()
            .nth(turns.min(starts.len()).saturating_sub(1))
        else {
            return Ok((
                self.add_command_output(&open, "undo", "Nothing to undo.")?,
                None,
            ));
        };
        let undone = turns.min(starts.len());
        let (removed, typed) = {
            let conversation = open.conversation.lock();
            let message = &conversation.messages()[start];
            let typed = athena_tools::references::typed_text(message)
                .map(str::to_string)
                .unwrap_or_else(|| preinject::user_text(message));
            // Counted without command reports (/usage, /diff, …), which aren't the conversation.
            let removed = conversation.messages()[start..]
                .iter()
                .filter(|m| m.metadata.operation_note(COMMAND_NOTE, "command").is_none())
                .count();
            (removed, typed)
        };
        let kept = self.rewind_as(session_id, start, "undo")?;
        self.prune_call_files(session_id, &kept);
        let report = format!(
            "↩️ Undid {undone} turn{} ({removed} message{}). The message is back in the box to edit and resend.",
            if undone == 1 { "" } else { "s" },
            if removed == 1 { "" } else { "s" },
        );
        Ok((
            self.add_command_output(&open, "undo", &report)?,
            Some(typed),
        ))
    }

    /// The `/usage`: the session's token use, cost, context and its estimated breakdown.
    pub fn usage(&self, session_id: &str, context_length: Option<usize>) -> Result<Vec<Message>> {
        let open = self.idle_session(session_id)?;
        let report = self.usage_text(session_id, context_length)?;
        self.add_command_output(&open, "usage", &report)
    }

    /// `/usage`'s report, without adding it to the conversation.
    pub fn usage_text(&self, session_id: &str, context_length: Option<usize>) -> Result<String> {
        let open = self.open(session_id)?;
        let totals = self.store.usage_totals(session_id)?;
        let model = open.record.lock().model.clone();
        let compressions = open
            .conversation
            .lock()
            .messages()
            .iter()
            .filter(|m| compress::notice(m).is_some())
            .count();
        let breakdown = self.context_breakdown(session_id)?;
        Ok(commands::usage_report(
            &model,
            &totals,
            context_length,
            compressions,
            &breakdown,
        ))
    }

    /// The `/insights [--days N]`: activity across sessions.
    pub fn insights(&self, session_id: &str, args: &str) -> Result<Vec<Message>> {
        let open = self.idle_session(session_id)?;
        let report = self.insights_text(args);
        self.add_command_output(&open, "insights", &report)
    }

    /// `/insights`'s report, without adding it to a conversation.
    pub fn insights_text(&self, args: &str) -> String {
        commands::insights_report(&self.store, args)
    }

    fn idle_session(&self, session_id: &str) -> Result<Arc<OpenSession>> {
        let open = self.open(session_id)?;
        anyhow::ensure!(
            !self.is_running(session_id),
            "a turn is running in this session; wait for it to end"
        );
        Ok(open)
    }

    /// A command's report in the chat: shown to the user, never sent to the model.
    fn add_command_output(
        &self,
        open: &OpenSession,
        command: &str,
        text: &str,
    ) -> Result<Vec<Message>> {
        let mut message = Message::assistant()
            .with_text(text)
            .with_visibility(true, false)
            .with_generated_id_if_missing();
        message.metadata.set_operation_note(
            COMMAND_NOTE,
            "command",
            serde_json::Value::String(command.to_string()),
        );
        let session_id = open.record.lock().id.clone();
        let (index, messages) = {
            let mut conversation = open.conversation.lock();
            conversation.push(message.clone());
            (conversation.len() - 1, conversation.to_vec())
        };
        self.store.upsert_message(&session_id, index, &message)?;
        Ok(messages)
    }

    /// What a session's subagents run with (`delegate_task`, `/bg`). `agent`: the thread's.
    #[allow(clippy::too_many_arguments)]
    fn delegator(
        &self,
        open: &Arc<OpenSession>,
        turn: child_models::TurnModel,
        aux: AuxModels,
        asks: bool,
        detaches: bool,
        budget: budget::BudgetKnobs,
        agent: Option<Arc<AgentDef>>,
    ) -> Arc<delegate::Delegator> {
        Arc::new(delegate::Delegator {
            parent: open.clone(),
            store: self.store.clone(),
            data_dir: self.config.data_dir.clone(),
            models: Arc::new(child_models::ChildModels {
                turn,
                aux,
                budget,
                base_prompt: self.child_base_prompt(open, budget, agent.clone()),
                host: self.model_host.lock().clone(),
                asks,
                governor: self.governor(),
            }),
            agent_folders: self.agents_config(),
            child_tools: self.child_tools(),
            bridge: self.bridge.clone(),
            mcp: self.mcp.clone(),
            subagents: self.subagents.clone(),
            disabled: agents::ToolGate::new(Arc::new(self.disabled_tools.lock().clone()))
                .within(agent),
            budget,
            detaches,
            no_skill_manage: deferred::is_deferred_session(&open.record.lock().system_prompt),
        })
    }

    /// What judges a flagged command in a thread of `model`'s with smart approvals: the approval
    /// model, else the thread's. `None`: the user is asked.
    fn approval_guard(
        &self,
        aux: &AuxModels,
        provider: &ProviderConfig,
        model: &str,
        budget: &budget::BudgetKnobs,
    ) -> Option<Arc<dyn athena_tools::approval::ApprovalGuard>> {
        let (provider, model, effort) = match &aux.approval {
            Some(aux) => (&aux.provider, aux.model.as_str(), aux.effort.clone()),
            // Under `requests` there is no fallback to the main model: a flagged command asks.
            None if !budget.side_jobs_may_use_main_model() => return None,
            None => (provider, model, None),
        };
        let llm = provider.provider_with(budget.http_retries).ok()?;
        Some(Arc::new(SmartGuard {
            llm,
            model: model.to_string(),
            base_url: provider.base_url.clone(),
            effort,
            governor: Some((self.governor(), provider.id.clone())),
        }))
    }

    /// A [`Self::delegator`] for the user's own request, outside any turn. Blocking.
    fn own_delegator(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        detaches: bool,
    ) -> Result<Arc<delegate::Delegator>> {
        let open = self.open(session_id)?;
        let agent = agents::load(&self.config.data_dir, session_id)?;
        // The budget knobs, read once for the whole task.
        let budget = self.budget();
        let llm = provider.provider_with(budget.http_retries)?;
        let model = open.record.lock().model.clone();
        // A turn has set its own; before the first one since the app started there is none, and the
        // thread's mode holds for this child as well.
        if !self.is_running(session_id) {
            let guard = self.approval_guard(&options.aux, provider, &model, &budget);
            open.tools.set_guard(guard);
        }
        let summarizer =
            summarizer_for(&options.aux, &llm, &model, options.context_length, &budget)?;
        let turn = child_models::TurnModel {
            llm,
            provider: provider.clone(),
            model,
            effort: options.effort,
            context_length: options.context_length,
            supports_vision: options.supports_vision,
            summarizer,
        };
        Ok(self.delegator(&open, turn, options.aux, false, detaches, budget, agent))
    }

    /// The `/bg <prompt>`: the prompt runs as a background subagent of the session (its own
    /// conversation and tools; the session's own conversation is untouched, and it may be busy).
    /// It is listed, followed, steered and stopped like any subagent; its events arrive on the
    /// receiver, and the task ends with its answer (or `error: …`).
    pub fn background(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: TurnOptions,
        text: &str,
    ) -> Result<Background> {
        // The user's own request: only held back when the daily quota is used up.
        if let governor::Verdict::Deny(why) = self.governor().check(&provider.id, Purpose::Main) {
            anyhow::bail!("{why}");
        }
        let delegator = self.own_delegator(session_id, provider, options, false)?;
        let task_id = format!("bg_{}", &uuid::Uuid::new_v4().simple().to_string()[..6]);
        let (events_tx, events) = mpsc::unbounded_channel();
        let emit = Emitter::new(events_tx, CancellationToken::new());
        let (goal, id) = (text.trim().to_string(), task_id.clone());
        let context = self.ledger.context(Purpose::Delegate, Some(session_id));
        let done = tokio::spawn(athena_llm::observer::scope(context, async move {
            let result = delegator.background(&goal, &id, &emit).await;
            match result["status"].as_str() {
                Some("completed") => result["summary"].as_str().unwrap_or_default().to_string(),
                Some("interrupted") => "error: stopped".to_string(),
                _ => format!(
                    "error: {}",
                    result["error"]
                        .as_str()
                        .unwrap_or("the background task failed")
                ),
            }
        }));
        Ok(Background {
            task_id,
            events,
            done,
        })
    }

    /// The `/btw <question>`: a question about the conversation answered from a snapshot of
    /// it, in one request without tools (the one-shot path). The
    /// conversation is untouched, and it may be mid-turn.
    pub async fn side_question(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        question: &str,
    ) -> Result<String> {
        use athena_prompts::side::{self, Line};
        anyhow::ensure!(!question.trim().is_empty(), "a side question needs text");
        let messages = self.messages(session_id)?;
        let model = self
            .store
            .session(session_id)?
            .map(|record| record.model)
            .context("no such session")?;
        let mut lines = Vec::new();
        for message in messages.iter().filter(|m| m.is_agent_visible()) {
            let text: String = message
                .content
                .iter()
                .filter_map(|c| match c {
                    MessageContent::Text(t) => Some(t.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            let tools: Vec<String> = message
                .content
                .iter()
                .filter_map(MessageContent::as_tool_request)
                .filter_map(|r| r.tool_call.as_ref().ok().map(|c| c.name.to_string()))
                .collect();
            let results: Vec<String> = message
                .content
                .iter()
                .filter(|c| c.as_tool_response().is_some())
                .map(compress::response_text)
                .collect();
            match message.role {
                rmcp::model::Role::Assistant => {
                    if !tools.is_empty() {
                        lines.push(Line::CalledTools(tools));
                    }
                    lines.push(Line::Said {
                        label: "ASSISTANT",
                        text,
                    });
                }
                rmcp::model::Role::User if !results.is_empty() => {
                    lines.push(Line::Said {
                        label: "TOOL RESULT",
                        text: results.join("\n"),
                    });
                }
                rmcp::model::Role::User => lines.push(Line::Said {
                    label: "USER",
                    text,
                }),
            }
        }
        let llm = provider.provider_with(self.budget().http_retries)?;
        let config = ModelConfig::new(&model).with_max_tokens(Some(2048));
        let (reply, _) = self
            .ledger
            .scoped(
                Purpose::Btw,
                Some(session_id),
                llm.complete(
                    &config,
                    side::INSTRUCTIONS,
                    &[Arc::new(Message::user().with_text(side::user_input(
                        &side::transcript(&lines),
                        question,
                    )))],
                    &[],
                ),
            )
            .await
            .map_err(|error| anyhow::anyhow!("side question failed: {error}"))?;
        let answer: String = reply
            .content
            .iter()
            .filter_map(|content| match content {
                MessageContent::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        Ok(answer.trim().to_string())
    }

    /// Where agent definitions are read from (Settings ▸ Agents): a new thread's choices and,
    /// from the next turn, what a subagent may be.
    pub fn set_agents_config(&self, config: AgentsConfig) {
        *self.agent_folders.lock() = config;
    }

    pub fn agents_config(&self) -> AgentsConfig {
        self.agent_folders.lock().clone()
    }

    /// The agents a thread in `cwd` may have, read now. Blocking.
    pub fn agent_catalog(&self, cwd: &Path) -> Vec<AgentDef> {
        agent_files::catalog(&self.agents_config(), Some(cwd))
    }

    /// The agent of a thread, as it was when the thread started; `None` without one. Blocking.
    pub fn thread_agent(&self, session_id: &str) -> Option<Arc<AgentDef>> {
        agents::load(&self.config.data_dir, session_id).ok().flatten()
    }

    /// [`Self::thread_agent`] where a record that cannot be read is an error. Blocking.
    pub fn thread_agent_record(&self, session_id: &str) -> Result<Option<Arc<AgentDef>>> {
        agents::load(&self.config.data_dir, session_id)
    }

    /// A branch names the subagents' agents its parent did, not the ones there are now, and its
    /// tasks have a title, and run in the background by default, if its parent's do (the tool list
    /// is part of the cached prompt). Blocking.
    pub fn copy_agent_list(&self, from: &str, to: &str) -> Result<()> {
        let data_dir = &self.config.data_dir;
        match subagent_log::read_agents(data_dir, from) {
            Some(listed) => subagent_log::write_agents(data_dir, to, &listed),
            None => subagent_log::forget_agents(data_dir, to),
        }
        subagent_log::set_titles(data_dir, to, subagent_log::has_titles(data_dir, from));
        subagent_log::set_background(data_dir, to, subagent_log::has_background(data_dir, from));
        Ok(())
    }

    /// Tools the user switched off (Settings ▸ Tools), from the next turn on: not offered to
    /// the model (nor to subagents), and refused if called anyway.
    pub fn set_disabled_tools(&self, tools: impl IntoIterator<Item = String>) {
        *self.disabled_tools.lock() = tools.into_iter().collect();
    }

    /// The `delegate_task` children running now: list, tail, steer, stop (`subagents.rs`).
    pub fn subagents(&self) -> &subagents::Subagents {
        &self.subagents
    }

    /// What the subagent of task `index` of the session's `delegate_task` `call` did: as it is
    /// now while it runs, else as its file kept it (`subagent_log.rs`). Blocking.
    pub fn subagent_log(
        &self,
        session_id: &str,
        call: &str,
        index: usize,
    ) -> Option<subagent_log::SubagentLog> {
        self.subagents.log(session_id, call, index).or_else(|| {
            subagent_log::read(&self.config.data_dir, session_id, call, index)
        })
    }

    /// Removes the subagents' logs and the background processes' records of calls the session's
    /// `stored` conversation no longer has: a cut took them, and it will not be undone. Blocking.
    pub fn prune_call_files(&self, session_id: &str, stored: &[Message]) {
        let calls = call_ids(stored);
        // A background subagent of such a call has nobody to work for any more.
        self.subagents
            .stop_background(session_id, |call| !calls.contains(call));
        subagent_log::prune(&self.config.data_dir, session_id, stored);
        athena_tools::process_records::prune(&self.config.data_dir, session_id, &calls);
        athena_tools::background_results::prune(&self.config.data_dir, session_id, &calls);
    }

    /// Gives a branch the subagents' logs and the processes' records of the calls in its
    /// conversation, and the results of their background work that it does not tell (what still
    /// runs stays with its thread). Blocking.
    pub fn copy_call_files(&self, from: &str, to: &str, conversation: &[Message]) {
        self.copy_results(from, to, conversation);
        subagent_log::copy(&self.config.data_dir, from, to, conversation);
        let running = self
            .loaded(from)
            .map(|open| open.tools.process_snapshots())
            .unwrap_or_default()
            .into_iter()
            .filter(|process| process.state == ProcessState::Running)
            .map(|process| process.id)
            .collect();
        athena_tools::process_records::copy(
            &self.config.data_dir,
            from,
            to,
            &call_ids(conversation),
            &running,
        );
    }

    /// Lets what the background work of `conversation`'s calls came to wait in the branch `to` too:
    /// what waits in `from`, and what `from` was told after the branch's last message.
    fn copy_results(&self, from: &str, to: &str, conversation: &[Message]) {
        let Ok(parent) = self.open(from) else {
            return;
        };
        let mut jobs = background::dropped(&parent.conversation.lock().to_vec(), conversation);
        let branch: Vec<Arc<Message>> = conversation.iter().cloned().map(Arc::new).collect();
        if let Some(results) = parent.tools.background_results() {
            let waiting = background::untold(results, &branch);
            jobs.extend(waiting.into_iter().filter(|job| job.call_id.is_some()));
        }
        athena_tools::background_results::BackgroundResults::new(&self.config.data_dir, to)
            .put_back(&jobs);
    }

    /// The `/steer`: a message for the running turn, delivered to the model right after its
    /// next tool results. `false` when no turn is running (send it as a normal message instead).
    pub fn steer(&self, session_id: &str, text: &str) -> bool {
        let state = self
            .sessions
            .get(session_id)
            .and_then(|handle| handle.turn_state());
        let Some(state) = state else {
            return false;
        };
        let mut state = state.lock();
        state.pending_steer = Some(match state.pending_steer.take() {
            Some(earlier) => format!("{earlier}\n\n{text}"),
            None => text.to_string(),
        });
        true
    }

    /// Replaces the running turn's undelivered steer (`None` withdraws it). `false` when no turn
    /// is running.
    pub fn set_steer(&self, session_id: &str, text: Option<&str>) -> bool {
        let state = self
            .sessions
            .get(session_id)
            .and_then(|handle| handle.turn_state());
        let Some(state) = state else {
            return false;
        };
        state.lock().pending_steer = text.map(str::to_string);
        true
    }

    /// Retry now (CP11.14): the running turn's failed request is tried again without waiting any
    /// longer. `false` when nothing waits.
    pub fn retry_now(&self, session_id: &str) -> bool {
        let now = self
            .sessions
            .get(session_id)
            .and_then(|handle| handle.turn_state())
            .map(|state| state.lock().retry_now.clone());
        now.is_some_and(|now| now.wake())
    }

    pub fn cancel(&self, session_id: &str) {
        // The token directly (the actor's priority path): never behind queued commands.
        if let Some(handle) = self.sessions.get(session_id) {
            handle.cancel();
        }
    }

    /// A committed workspace move: drop the session's cached in-memory state so the next turn
    /// rebuilds it from the stored record — the tools' cwd, the shell and its environment follow
    /// The new folder then (the `_evict_cached_agent(live.route)` and
    /// `drop_session_terminal` on a committed workspace move). The transcript is the store's
    /// (every append is persisted), so nothing is lost. Idle sessions only.
    pub async fn evict(&self, session_id: &str) -> Result<()> {
        // The idle check and the removal are one command of the session's actor.
        let Some(handle) = self.sessions.get(session_id) else {
            return Ok(());
        };
        let open = match handle.detach(true)? {
            Ok(Some(open)) => open,
            Ok(None) => return Ok(()),
            Err(session_actor::Busy) => anyhow::bail!("a turn is running in this session"),
        };
        self.end_background(session_id, &open).await;
        open.tools.shutdown().await;
        Ok(())
    }

    /// Ends the background subagents of a session that is closed, and waits a moment for them. Their
    /// results say that they were cut off (`BackgroundResults::close`, before they are stopped).
    async fn end_background(&self, session_id: &str, open: &OpenSession) {
        if let Some(results) = open.tools.background_results() {
            results.close();
        }
        self.subagents.stop_background(session_id, |_| true);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !self.subagents.background_calls(session_id).is_empty() {
            if std::time::Instant::now() > until {
                tracing::warn!("{session_id}: a background subagent is still ending");
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    /// Stops the session's shell and background processes and forgets its in-memory state. A
    /// closed session is one the user left: under `idle_once` its review runs shortly after
    /// (`review_schedule::LEFT_DELAY`), if its signals call for one.
    pub async fn close(&self, session_id: &str) {
        self.close_quietly(session_id).await;
        self.scheduler.left(session_id);
    }

    async fn close_quietly(&self, session_id: &str) {
        let Some(handle) = self.sessions.get(session_id) else {
            return;
        };
        handle.cancel();
        let open = handle.detach(false).ok().and_then(Result::ok).flatten();
        if let Some(open) = open {
            self.end_background(session_id, &open).await;
            open.tools.shutdown().await;
        }
    }

    pub async fn delete_session(&self, session_id: &str) -> Result<()> {
        // No review for a deleted session: its timer and a review in flight stop.
        self.scheduler.forget(session_id);
        self.close_quietly(session_id).await;
        // Its actor goes too (with what the page kept for it): it ends once a turn still ending
        // has let go of it. A later use of the id starts a fresh one.
        self.sessions.remove(session_id);
        // The store write waits for its commit and the folders are removed from disk: off the
        // async workers. The store's error is returned; the leftovers are best effort.
        let (store, scratch) = (self.store.clone(), self.scratch_dir(session_id));
        let data_dir = self.config.data_dir.clone();
        let checkpoints = self.checkpoints.clone();
        let id = session_id.to_string();
        tokio::task::spawn_blocking(move || {
            let cwd = store.session(&id).ok().flatten().map(|s| s.cwd);
            store.delete_session(&id)?;
            // A folderless session works in its scratch folder (`create_scratch_session`), and a
            // branch of it keeps working there after it is gone: a scratch folder (the user's
            // files) stays while any session works in it, and goes with the last one. Only
            // `<data>/scratch/<id>` folders whose session is gone are removed; `remove_dir_all`
            // removes a link inside one, never what the link points to.
            let key = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
            let mut candidates = vec![scratch.clone()];
            if let Some(cwd) = cwd.map(PathBuf::from)
                && let (Some(parent), Some(name)) = (cwd.parent(), cwd.file_name())
                && key(&parent.display().to_string()) == key(&data_dir.join("scratch").display().to_string())
                && name.to_string_lossy().starts_with("ses_")
                && key(&cwd.display().to_string()) != key(&scratch.display().to_string())
                && store
                    .session(&name.to_string_lossy())
                    .is_ok_and(|owner| owner.is_none())
            {
                // The deleted session was a branch working in a gone session's folder.
                candidates.push(data_dir.join("scratch").join(name));
            }
            let others = store.list_sessions(i64::MAX as usize);
            for folder in candidates {
                let folder_key = key(&folder.display().to_string());
                let in_use = match &others {
                    Ok(others) => others.iter().any(|other| {
                        let cwd = key(&other.cwd);
                        other.id != id
                            && (cwd == folder_key || cwd.starts_with(&format!("{folder_key}/")))
                    }),
                    // Unknown: keep the folder.
                    Err(_) => true,
                };
                if !in_use {
                    let _ = std::fs::remove_dir_all(&folder);
                }
            }
            athena_tools::taint::forget(&data_dir, &id);
            subagent_log::forget(&data_dir, &id);
            agents::forget(&data_dir, &id);
            athena_tools::process_records::forget(&data_dir, &id);
            athena_tools::background_results::forget(&data_dir, &id);
            checkpoints.forget_writes(&id);
            Ok::<(), anyhow::Error>(())
        })
        .await
        .map_err(|e| anyhow::anyhow!("deleting the session did not finish: {e}"))??;
        self.signals.forget(session_id);
        // A cancelled turn's end may have armed a timer meanwhile.
        self.scheduler.forget(session_id);
        Ok(())
    }

    /// The page opened (resumed) the session: activity, so under `idle_once` its review waits
    /// for the idle time from now. This is also how a session left with signals at the threshold
    /// by an earlier run of the app gets its review: when it is next opened and goes quiet.
    pub fn note_session_viewed(&self, session_id: &str) {
        self.scheduler.idle_from_now(session_id);
    }

    /// The user switched away from the session (the page opened another): under `idle_once` its
    /// review runs shortly after (`review_schedule::LEFT_DELAY`) unless they come back first.
    pub fn note_session_left(&self, session_id: &str) {
        if !self.is_running(session_id) {
            self.scheduler.left(session_id);
        }
    }

    /// How a session's scheduled review stands (timer, running, attempts, back-off, last outcome).
    pub fn review_schedule_status(
        &self,
        session_id: &str,
    ) -> review_schedule::ReviewScheduleStatus {
        self.scheduler.status(session_id)
    }

    /// The provider and options a scheduled review uses for a session (the gateway's, as a turn
    /// would get them now). Without one, the session's last turn in this process decides.
    pub fn set_review_route(&self, route: Option<review_schedule::RouteFn>) {
        self.scheduler.set_route(route);
    }

    /// The session's learning signals (`signals.rs`), after every change made before this
    /// call: the score, whether a review is due, and the evidence for it (Phase 7 CP7.2/7.3).
    pub async fn signals(&self, session_id: &str) -> signals::SessionSignals {
        self.signals.snapshot(session_id).await
    }

    /// Records that a review covered the session's signals up to `seq` (their score no longer
    /// counts toward the next review).
    pub fn mark_signals_reviewed(&self, session_id: &str, seq: u64) {
        self.signals.mark_reviewed(session_id, seq);
    }

    /// The evidence review of a session (Phase 7 CP7.2, `review_once.rs`): one request with the
    /// session's unreviewed signals, the skills it used and related ones, and the memory files;
    /// the reply's operations applied (or staged, when the session is tainted or
    /// `settings.require_approval` is on). On the auxiliary review model when one is set, counted
    /// as `review`, held back by the quota governor. The signals are marked reviewed only when a
    /// reply was read. The scheduler (`review_schedule.rs`) runs the same review when a session
    /// goes quiet; this runs it now (it reports nothing to the app), unless a review of the
    /// session is already running (then `Skipped`, nothing sent).
    pub async fn review_once(
        &self,
        session_id: &str,
        provider: &ProviderConfig,
        options: &TurnOptions,
        settings: review_once::ReviewOnceSettings,
    ) -> Result<review_once::ReviewOutcome> {
        // The session is opened (as before CP7.3: a caller may review a session not open yet).
        self.open(session_id)?;
        // One review per session at a time (also against a scheduled one or an agentic one).
        let Some(_claim) = self.scheduler.claim(session_id) else {
            return Ok(review_once::ReviewOutcome::skipped(
                "a review of this session is running",
            ));
        };
        self.scheduler
            .env()
            .review_once(session_id, provider, options, settings)
            .await
    }
}

/// The user's message as the model gets it: with its `@` references expanded, the typed text kept for the chat to show. Refused when the
/// attached context would take over half the window.
/// An image the user attached: what the model gets, and where the original was saved.
struct Attachment {
    image: athena_tools::vision::PreparedImage,
    path: PathBuf,
}

/// The ids of the tool calls in a conversation.
fn call_ids(messages: &[Message]) -> std::collections::HashSet<String> {
    background::call_ids(messages)
}

/// Whether `text` names a file or folder with an `@` reference.
fn has_references(text: &str) -> bool {
    text.contains("@file:") || text.contains("@folder:")
}

/// The other folders of the session's project (`project`: the one its thread was given to).
fn reference_roots_of(store: &Store, project: Option<&str>, open: &OpenSession) -> Vec<PathBuf> {
    let cwd = open.record.lock().cwd.clone();
    let projects = store.list_projects().unwrap_or_default();
    let chosen = project.and_then(|id| projects.iter().find(|p| p.id == id));
    chosen
        .or_else(|| athena_store::project_for_path(&projects, &cwd))
        .map(|project| project.other_folders(&cwd))
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

/// A prompt as the message the model reads: its images prepared, the pages its `@url`
/// references name fetched (the session turns careful), its `@file` / `@folder` references
/// read. A turn's own prompt and a queued one that joins a running turn are built the same way.
async fn prompt_message(
    session: &Arc<OpenSession>,
    web: &athena_tools::web::Web,
    cancel: &CancellationToken,
    roots: Vec<PathBuf>,
    text: String,
    context_length: Option<usize>,
    images: Vec<Vec<u8>>,
) -> Result<Message> {
    let attachments = {
        let session = session.clone();
        tokio::task::spawn_blocking(move || attach_images(&session, images))
            .await
            .unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
    };
    let mut pages = athena_tools::references::FetchedPages::new();
    for url in athena_tools::references::url_targets(&text) {
        let page = tokio::select! {
            page = web.fetch_for_reference(&url) => page,
            _ = cancel.cancelled() => Err("cancelled".into()),
        };
        pages.insert(url, page);
    }
    // A fetched page is text a stranger wrote: the session turns careful.
    if let Some(source) = athena_tools::taint::reference_source(&pages) {
        session.tools.mark_tainted(source).await;
    }
    let attachments = attachments?;
    // `@file` references are read from disk: off the async workers.
    let session = session.clone();
    tokio::task::spawn_blocking(move || {
        user_message(&session, &roots, &text, context_length, &pages, &attachments)
    })
    .await
    .unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
}

/// Prepares attached images for the model and saves the originals in the session's scratch
/// folder, where tools (`vision_analyze` with a region, `read_file`) can reach them.
fn attach_images(open: &OpenSession, images: Vec<Vec<u8>>) -> Result<Vec<Attachment>> {
    let folder = open.tools.scratch_dir().join("attachments");
    std::fs::create_dir_all(&folder)?;
    images
        .into_iter()
        .map(|bytes| {
            let image = athena_tools::vision::prepare(
                &bytes,
                None,
                athena_tools::vision::EMBED_MAX_DIMENSION,
                athena_tools::vision::ATTACHMENT_TARGET_BYTES,
            )
            .map_err(anyhow::Error::msg)?;
            let path = athena_tools::vision::save(&folder, &bytes)?;
            Ok(Attachment { image, path })
        })
        .collect()
}

fn user_message(
    open: &OpenSession,
    extra_roots: &[PathBuf],
    text: &str,
    context_length: Option<usize>,
    pages: &athena_tools::references::FetchedPages,
    images: &[Attachment],
) -> Result<Message> {
    let cwd = PathBuf::from(&open.record.lock().cwd);
    let home = dirs::home_dir().context("no home directory")?;
    let expanded = athena_tools::references::expand_in(
        text,
        &cwd,
        extra_roots,
        &home,
        context_length,
        pages,
    );
    if let Some(expanded) = &expanded {
        anyhow::ensure!(!expanded.blocked, "{}", expanded.warnings.join("\n"));
    }
    if expanded.is_none() && images.is_empty() {
        return Ok(Message::user()
            .with_text(text)
            .with_generated_id_if_missing());
    }
    let mut body = expanded.map_or_else(|| text.to_string(), |e| e.message);
    // Where each image was saved, so the model can zoom in with `vision_analyze` (or work with
    // the file when it can't see images).
    for attachment in images {
        body.push_str(&format!(
            "\n\n[Attached image: {}]",
            athena_tools::display_path(&attachment.path)
        ));
    }
    let mut message = Message::user().with_text(body);
    for attachment in images {
        message = message.with_image(attachment.image.data.clone(), attachment.image.mime.clone());
    }
    let mut message = message.with_generated_id_if_missing();
    message.metadata.set_operation_note(
        athena_tools::references::NOTE,
        "typed",
        serde_json::Value::String(text.to_string()),
    );
    Ok(message)
}

/// What the frozen system prompt is built from; cloned into a compaction so it can rebuild it.
#[derive(Clone)]
struct PromptSource {
    data_dir: PathBuf,
    shell: ShellKind,
    windows_version: String,
    store: Arc<Store>,
    memory: Arc<MemoryStore>,
    skills: Arc<SkillStore>,
    /// Whether the skills block includes the folder's repository's skills (not for the curator).
    project_skills: bool,
    /// The knobs when this source was made: a new session's prompt takes its budget wording
    /// and skills block from them, and keeps them (the prompt is frozen).
    budget: budget::BudgetKnobs,
    /// The connected MCP servers, whose tools the deferred block names.
    mcp: Arc<mcp::McpManager>,
    tools: PromptTools,
    /// The project the session was put in by choice, when it was.
    project_id: Option<String>,
    /// The thread's agent (CP11.26): the prompt's tool guidance is within its tools.
    agent: Option<Arc<AgentDef>>,
    /// Whether its text is part of the prompt (not of a subagent's base).
    agent_text: bool,
}

/// What the prompt says about the tool list (Phase 11, `deferred.rs`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptTools {
    /// Every tool, as before Phase 11.
    All,
    /// A deferred session's main agent: the core tools and `tool_search`, the deferred block, and
    /// no `skill_manage`.
    Deferred,
    /// A subagent of a deferred session: every tool but `skill_manage`, nothing deferred.
    NoSkillManage,
}

impl PromptTools {
    /// What a rebuilt prompt (compaction, model switch) of a session says: what its prompt says now.
    fn of_session(system_prompt: &str) -> Self {
        if deferred::is_deferred_session(system_prompt) {
            Self::Deferred
        } else {
            Self::All
        }
    }
}

impl PromptSource {
    fn build(
        &self,
        provider: &str,
        model: &str,
        context_length: Option<usize>,
        cwd: &Path,
        with_memory: bool,
    ) -> Result<String> {
        let home = dirs::home_dir().context("no home directory")?;
        let soul = std::fs::read_to_string(self.data_dir.join("SOUL.md")).ok();
        let mut tool_names = SessionTools::tool_names();
        // Phase 11: the main agent of a deferred session, and its subagents, have no
        // `skill_manage` (the background review keeps it), so the prompt must not tell them to
        // call it: the guidance that is gated on the tool drops out with it.
        if self.tools != PromptTools::All {
            tool_names.retain(|name| *name != athena_prompts::deferred::REVIEW_ONLY);
        }
        // Whatever the thread's agent leaves out: no guidance for it, and no list of skills to a
        // thread that cannot load one.
        if let Some(agent) = &self.agent {
            tool_names.retain(|name| agent.tools.allows(name));
        }
        // The skills of the repository `cwd` is in (and only that one's) join the user's own;
        // known when the prompt is made, kept by it (the prompt is frozen: a later change of the
        // session's folder doesn't rewrite it, it changes what the tools and the index see).
        let project = self
            .project_skills
            .then(|| athena_tools::project_skills::find_root(cwd))
            .flatten();
        let skills_index = self.skills.index_prompt_for(
            match self.budget.skills_index {
                budget::SkillsIndex::Full => athena_tools::IndexStyle::Full,
                budget::SkillsIndex::CategoriesAndRetrieval => athena_tools::IndexStyle::Categories,
                budget::SkillsIndex::NamesOnly => athena_tools::IndexStyle::Names,
            },
            project.as_deref(),
        );
        let skills_index = match skills_index {
            Some(index) if self.tools != PromptTools::All => {
                Some(athena_prompts::deferred::without_skill_manage(&index))
            }
            other => other,
        }
        .filter(|_| {
            self.agent
                .as_ref()
                .is_none_or(|agent| agent.tools.allows("skill_view"))
        });
        // Memory as it is now; writes during the session don't change this prompt. A session in
        // a git repository also gets that repository's project memory (and no other's): the
        // same root the skills use (a linked worktree counts as its main checkout), known when
        // the prompt is made and kept by it.
        let snapshot = self.memory.snapshot_for(
            project
                .as_deref()
                .map(athena_tools::project_skills::memory_scope_key)
                .as_deref(),
        );
        let memory = [snapshot.memory, snapshot.user, snapshot.project]
            .into_iter()
            .flatten()
            .reduce(|a, b| format!("{a}\n\n{b}"))
            .filter(|_| with_memory);
        // The scratch dir is per session but the prompt must name it before the id exists, so
        // sessions share the scratch root in the prompt and get their own subdirectory below.
        let scratch_root = self.data_dir.join("scratch");
        // The project this folder belongs to, so the agent knows its other folders.
        let projects = self.store.list_projects().unwrap_or_default();
        // The project the session was put in by choice first (two projects may hold one folder),
        // else the one holding its folder.
        let chosen = self
            .project_id
            .as_deref()
            .and_then(|id| projects.iter().find(|p| p.id == id));
        let project =
            chosen.or_else(|| athena_store::project_for_path(&projects, &cwd.display().to_string()));
        let budget_guidance: Option<String> = match self.budget.profile {
            // Balanced is the prompt from before profiles, byte for byte.
            budget::BudgetProfile::Balanced => None,
            budget::BudgetProfile::Requests => {
                Some(athena_prompts::BUDGET_GUIDANCE_REQUESTS.to_string())
            }
            budget::BudgetProfile::Tokens => Some(athena_prompts::BUDGET_GUIDANCE_TOKENS.to_string()),
        };
        // The deferred block ends the stable tier: frozen with the prompt, built from the MCP
        // tools connected now (one that connects later is found by `tool_search`'s `query`).
        let block = (self.tools == PromptTools::Deferred).then(|| {
            let mut mcp = self.mcp.tools();
            if let Some(agent) = &self.agent {
                mcp.retain(|tool| agent.tools.allows(&tool.name));
            }
            let keep = self.budget.deferred_mcp_keep;
            athena_prompts::deferred::block(
                &deferred::prompt_entries(&mcp, keep),
                &deferred::prompt_core_mcp(&mcp, keep),
            )
        });
        let budget_guidance = match (&block, budget_guidance) {
            (Some(block), Some(text)) => Some(format!("{text}

{block}")),
            (Some(block), None) => Some(block.clone()),
            (None, text) => text,
        };
        let mut prompt = build_system_prompt(&SystemPromptInput {
            model,
            provider,
            cwd,
            home: &home,
            scratch_dir: &scratch_root,
            shell: match self.shell {
                ShellKind::GitBash(_) => Shell::GitBash,
                ShellKind::PowerShell => Shell::PowerShell,
            },
            windows_version: &self.windows_version,
            tool_names: &tool_names,
            soul: soul.as_deref(),
            memory: memory.as_deref(),
            skills_index: skills_index.as_deref(),
            budget_guidance: budget_guidance.as_deref(),
            project: project.map(|p| (p.name.as_str(), p.folders.as_slice())),
            context_length,
            now: chrono::Local::now(),
        });
        // The block ends the stable tier; sealed against the text before it, so only this one
        // counts (`athena_prompts::deferred::seal`).
        if let Some(block) = &block {
            prompt.stable = athena_prompts::deferred::seal(&prompt.stable, block)
                .context("the deferred block must end the stable tier")?;
        }
        // The agent's text ends the context tier, after the project's own files.
        if let Some(section) = self
            .agent
            .as_deref()
            .filter(|_| self.agent_text)
            .and_then(agents::prompt_section)
        {
            prompt.context = match prompt.context.is_empty() {
                true => section,
                false => format!("{}\n\n{section}", prompt.context),
            };
        }
        Ok(prompt.full())
    }
}

/// The todo list from the last successful `todo_list` call, so it survives reopening a session
/// (also what a front end shows as the thread's to-do list, `athena_core`'s `Core::todos`).
pub fn restore_todos(conversation: &Conversation) -> Vec<TodoItem> {
    let todo_calls: std::collections::HashSet<&str> = conversation
        .messages()
        .iter()
        .flat_map(|message| &message.content)
        .filter_map(MessageContent::as_tool_request)
        .filter(|request| {
            request
                .tool_call
                .as_ref()
                .is_ok_and(|call| call.name == "todo_list")
        })
        .map(|request| request.id.as_str())
        .collect();
    conversation
        .messages()
        .iter()
        .rev()
        .flat_map(|message| message.content.iter().rev())
        .filter_map(|content| {
            let response = content.as_tool_response()?;
            todo_calls
                .contains(response.id.as_str())
                .then(|| content.as_tool_response_text())?
        })
        .find_map(|text| {
            let value: serde_json::Value = serde_json::from_str(&text).ok()?;
            serde_json::from_value(value.get("todos")?.clone()).ok()
        })
        .unwrap_or_default()
}

/// "11 (build 26200)", from `ver`; Windows 11 still reports 10.0 so the build number decides.
fn windows_version() -> String {
    use std::os::windows::process::CommandExt as _;
    let output = std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(0x0800_0000)
        .output();
    let text = output
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let build = text
        .split("Version ")
        .nth(1)
        .and_then(|version| version.split('.').nth(2))
        .and_then(|build| {
            build
                .trim_end_matches([']', '\r', '\n'])
                .parse::<u32>()
                .ok()
        });
    match build {
        Some(build) if build >= 22000 => format!("11 (build {build})"),
        Some(build) => format!("10 (build {build})"),
        None => "unknown version".into(),
    }
}

/// What a turn needs to start a background review when it ends.
struct ReviewSetup {
    store: Arc<Store>,
    bridge: Arc<dyn UserBridge>,
    llm: Arc<dyn Provider>,
    model: String,
    context_length: Option<usize>,
    effort_params: Option<HashMap<String, serde_json::Value>>,
    enabled: Arc<AtomicBool>,
    /// Counts the review's requests and holds it back when the quota is low.
    ledger: ledger::Ledger,
    /// The provider the review model is on.
    provider_id: String,
    /// The turn's budget knobs (the review loop's limits, and `review_mode`).
    budget: budget::BudgetKnobs,
    /// The evidence review's slot: an agentic review never runs beside it.
    scheduler: review_schedule::Scheduler,
    /// The learning signals: the `nudges` score trigger, and what a finished review covered.
    signals: signals::SignalStore,
}

impl ReviewSetup {
    /// The turn finalizer: counts the turn toward the skill nudge, then reviews memory
    /// and/or skills when one is due, the turn ended with an answer, and reviews are on.
    ///
    /// By `review_mode` (Phase 7): `agentic` is exactly that; `nudges` also hands the setup back
    /// when the turn could be reviewed but no counter was due, for [`Self::after_turn_signals`];
    /// `idle_once` starts nothing here (the scheduler reviews the session when it goes quiet).
    fn after_turn(
        self,
        session: &Arc<OpenSession>,
        actor: &session_actor::SessionHandle,
        turn_start: usize,
        review_memory: bool,
        finished: bool,
    ) -> Option<Self> {
        let (turn, answered) = {
            let conversation = session.conversation.lock();
            let messages = conversation.messages();
            let turn = messages.get(turn_start..).unwrap_or_default().to_vec();
            let answered = messages.last().is_some_and(|last| {
                last.role == rmcp::model::Role::Assistant
                    && last.error_kind().is_none()
                    && last.content.iter().any(|content| {
                        matches!(content, MessageContent::Text(text) if !text.text.trim().is_empty())
                    })
            });
            (turn, answered)
        };
        // The counters are the session actor's (asked with no lock held).
        let review_skills = actor
            .ask(|reply| session_actor::Command::FinishTurn { turn, reply })
            .unwrap_or(false);
        let mode = self.budget.review_mode;
        if mode == budget::ReviewMode::IdleOnce {
            return None;
        }
        if !finished || !answered {
            return None;
        }
        if !(review_memory || review_skills) {
            return (mode == budget::ReviewMode::Nudges && self.enabled.load(Ordering::Relaxed))
                .then_some(self);
        }
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        self.start(session, actor, review_memory, review_skills, None, false);
        None
    }

    /// `nudges`: the session's learning signals reached the threshold (two corrections, an undone
    /// turn, "remember this"...): the same review a due counter starts, of memory and skills.
    async fn after_turn_signals(
        self,
        session: &Arc<OpenSession>,
        actor: &session_actor::SessionHandle,
    ) {
        let id = session.record.lock().id.clone();
        let signals = self.signals.snapshot(&id).await;
        if !signals.triggered_at(self.budget.review_threshold) {
            return;
        }
        // One the score started that hasn't covered them yet (running, or failed) holds it back:
        // a failing review must not be restarted after every turn.
        if !self.scheduler.nudge_due(&id, signals.reviewed_seq) {
            return;
        }
        tracing::info!(
            "session {id}: learning signals at {:.2} reached the threshold; reviewing",
            signals.score()
        );
        let skills = SessionTools::tool_names().contains(&"skill_manage");
        self.start(session, actor, true, skills, None, false);
    }

    fn start(
        self,
        session: &Arc<OpenSession>,
        actor: &session_actor::SessionHandle,
        memory: bool,
        skills: bool,
        focus: Option<String>,
        requested: bool,
    ) {
        // Low on quota: a background review waits for another day (one the user asked for with
        // /refine counts as their own work and is only held back when nothing is left).
        let asked_as = if requested { Purpose::Main } else { Purpose::Review };
        if let governor::Verdict::Deny(why) =
            governor::Governor::new(self.ledger.clone()).check(&self.provider_id, asked_as)
        {
            tracing::info!("review skipped: {why}");
            return;
        }
        let session_id = session.record.lock().id.clone();
        // The slot is the session actor's: the scheduler's busy check, keeping or replacing a
        // paused review and taking the slot are one command there (`ClaimReview`), serialized
        // with the paused review's own start (`ConfirmIdle`) and the scheduler's claim.
        let evidence_busy: Box<dyn FnOnce() -> bool + Send> = {
            let (scheduler, id) = (self.scheduler.clone(), session_id.clone());
            Box::new(move || scheduler.is_busy(&id))
        };
        let claim = actor.ask(|reply| session_actor::Command::ClaimReview {
            memory,
            skills,
            requested,
            evidence_busy,
            reply,
        });
        let handle = match claim {
            Ok(session_actor::ReviewClaim::Start(handle)) => handle,
            Ok(session_actor::ReviewClaim::Skipped(why)) => {
                tracing::info!("review skipped: {why}");
                return;
            }
            Err(gone) => {
                tracing::warn!("review skipped: {gone}");
                return;
            }
        };
        let (memory, skills) = (handle.memory, handle.skills);
        let context = self.ledger.context(Purpose::Review, Some(&session_id));
        let signals = (self.budget.review_mode != budget::ReviewMode::Agentic).then_some(self.signals);
        tokio::spawn(athena_llm::observer::scope(context, review::run(review::ReviewJob {
            session: session.clone(),
            actor: actor.clone(),
            store: self.store,
            bridge: self.bridge,
            llm: self.llm,
            model: self.model,
            context_length: self.context_length,
            effort_params: self.effort_params,
            memory,
            skills,
            focus,
            requested,
            budget: self.budget,
            handle,
            signals,
        })));
    }
}

/// The smart-approval verdict `model` gives for a flagged command (for checks and tests).
pub async fn smart_review(
    provider: &ProviderConfig,
    model: &str,
    command: &str,
    description: &str,
) -> Result<athena_tools::approval::Verdict> {
    use athena_tools::approval::ApprovalGuard as _;
    let guard = SmartGuard {
        llm: provider.provider_with(budget::BudgetKnobs::BALANCED.http_retries)?,
        model: model.to_string(),
        base_url: provider.base_url.clone(),
        effort: None,
        governor: None,
    };
    Ok(guard.assess(command, description).await)
}
