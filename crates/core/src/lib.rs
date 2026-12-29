//! `athena_core`: the backend's application layer, one crate every front end calls. The app
//! (`crates/native`) and the editor agent (`crates/acp`, through its gateway layer in
//! `crates/acp/src/gateway/`) reach the runtime through a [`Core`]: typed Rust calls and one
//! event stream ([`CoreEvent`]), no JSON-RPC and no protocol field names.
//!
//! What it holds beside the runtime: the questions waiting for the user (the runtime's
//! `UserBridge`, `questions.rs`), the event bus (`events.rs`), and the side files the store's frozen
//! schema can't hold (`branches.json`, `session-workspaces.json`, `archived-sessions.json`).
//!
//! | module | what |
//! |---|---|
//! | `events.rs` | `CoreEvent`, the bus, `subscribe` / `listen` |
//! | `questions.rs` | approvals and clarify questions: `CoreBridge` (the runtime's `UserBridge`) |
//! | `sessions.rs` | list, create, rename, delete, archive, branch, move to a folder, stop |
//! | `stream.rs` | a running turn's agent events as `CoreEvent`s |
//! | `transcript.rs` | a stored conversation as the user sees it, its rows, a failed turn's error |
//! | `find.rs` | find in the thread (`Ctrl+F`): every message's shown text searched, matches in order |
//! | `projects.rs` | the sidebar's project tree |
//! | `branch.rs`, `archive.rs`, `workspace.rs` | the side files |
//! | `request_retry.rs` | a failed request that waits to be tried again: its state, Retry now |
//! | `turns.rs` | a prompt and its turn: submit, the queue, the turn's loop, titles |
//! | `delegation.rs` | a thread's subagents: list, follow, stop, message, and the log of what each did |
//! | `edit_prompt.rs` | a sent message sent again in other words: the files put back, what is not undone |
//! | `cuts.rs` | what a retry or an edited message deletes, set aside on disk until the new prompt is stored |
//! | `wake.rs` | a turn for an idle agent whose background work ended |
//! | `commands.rs` | the `/` menu: catalog, completion, running a command; what a message was |
//! | `attachments.rs` | images and files attached in the composer |
//! | `lock.rs` | "Athena is already open": one app per data folder |
//! | `config.rs` | the config record (`desktop-config.json`), read over the defaults by dotted key |
//! | `providers.rs`, `endpoints.rs` | the providers in `config.json`, their keys, custom endpoints (add, test, default, remove) |
//! | `aux_models.rs`, `fallback.rs` | the side jobs' models (and "use a local model"), the fallback chain |
//! | `subagent_models.rs` | what subagents run on: their settings, the configured models a task may name |
//! | `settings.rs` | Settings put on the runtime, the model picker and switching, a model's window, a session's provider, a turn's options |
//! | `usage.rs` | the status bar's usage, generation speed, the request ledger's numbers, activity |
//! | `toolsets.rs`, `skills.rs` | Settings ▸ Tools and Skills |
//! | `maintenance.rs` | the skills curator (run, schedule, pause), the built-in memory files, background actions |
//! | `staging.rs`, `learning.rs` | the writes waiting for review, the Star map |
//! | `import/` | Settings' Import threads: another app's conversations copied in, its files never written |
//! | `update.rs` | Settings, About: check GitHub for a newer release, download and verify its installer, start it |
//! | `git.rs` | running `git` quietly |
//!
//! Threads (README "Architecture"): `Core` holds the tokio runtime's `Handle`; a front end on
//! another executor (GPUI) starts work with [`Core::spawn`]. Methods that touch the store or files
//! are synchronous and blocking: call them from `spawn_blocking` (ground rule 5), as the gateway's
//! `blocking` does; the `async` ones do their own.

pub mod agents;
pub mod archive;
pub mod attachments;
pub mod aux_models;
#[cfg(test)]
mod background_tests;
pub mod branch;
pub mod commands;
pub mod config;
mod config_file;
#[cfg(test)]
mod context_tests;
mod cuts;
pub mod delegation;
pub mod edit_prompt;
pub mod editors;
pub mod endpoints;
pub mod events;
pub mod export;
pub mod fallback;
pub mod files;
pub mod file_ops;
pub mod find;
pub mod git;
pub mod git_review;
pub mod import;
pub mod learning;
pub mod loaded;
pub mod lock;
pub mod maintenance;
pub mod memory;
pub mod model_overrides;
pub mod open_file;
pub mod paths;
pub mod project_data;
pub mod project_path;
pub mod projects;
pub mod providers;
pub mod python_env;
pub mod questions;
pub mod request_retry;
pub mod sessions;
pub mod settings;
#[cfg(test)]
mod settings_tests;
pub mod skills;
pub mod staging;
#[cfg(test)]
mod staging_tests;
mod starts;
mod stopped;
pub mod stream;
pub mod subagent_models;
#[cfg(test)]
mod subagent_models_tests;
pub mod toolsets;
pub mod transcript;
pub mod turns;
pub mod update;
pub mod usage;
#[cfg(test)]
mod vision_tests;
pub mod wake;
pub mod words;
pub mod workspace;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use athena_runtime::{Runtime, RuntimeConfig};
use athena_tools::approval::ApprovalChoice;
use tokio::sync::mpsc;

pub use edit_prompt::{EditEffects, Edited, SentWith, StayingFile, WhyStays};
pub use events::{CoreEvent, EventBus, Listener, QuestionKind};
pub use lock::{AppLock, LockError};
pub use agents::{AgentChoice, AgentFolderRow, AgentRow, AgentsPage};
pub use athena_agent::retry::RetryEvent;
pub use athena_tools::agent_files::Mode as AgentMode;
pub use athena_tools::Asker;
pub use athena_tools::model_choice::{ModelPick, ModelTask};
pub use questions::{APPROVAL_CHOICES, Ask, OpenQuestion};
pub use sessions::{Branch, BranchError, BranchPoint, BranchRequest, NewSession, SessionSummary};
pub use turns::{
    Discarded, NoHooks, Outcome, RetryShown, SubmitError, SubmitTurn, Submitted, Truncate, TurnEnd, TurnHooks,
    TurnSettings, files_left,
};

/// The application layer over one data folder's runtime.
pub struct Core {
    runtime: Arc<Runtime>,
    handle: tokio::runtime::Handle,
    data_dir: PathBuf,
    events: Arc<EventBus>,
    questions: Arc<questions::Questions>,
    /// Background processes are watched and recorded, for the app (`questions::CoreBridge`).
    watching: Arc<std::sync::atomic::AtomicBool>,
    /// The config record, as Settings writes it (`config.rs`).
    config: Arc<config::ConfigRecord>,
    /// What the providers said about their models (windows, vision), asked once (`settings.rs`).
    models: settings::ModelCache,
    /// Each session's generation speed (`usage.rs`).
    generation: usage::Generation,
    /// Each session's last main-loop request's prompt size (`usage.rs`, how full the context is).
    context: usage::LastContext,
    /// Failed requests that are being tried again (`request_retry.rs`).
    retries: request_retry::Retries,
    /// The threads whose background work may start a turn (`wake.rs`).
    wakes: Arc<wake::Wakes>,
    /// Where the home folder's agent folders are looked for (`agents.rs`).
    agents_home: Mutex<Option<PathBuf>>,
    /// The threads in which a turn is being started (`starts.rs`).
    starts: Arc<starts::Starts>,
    /// Background actions followed by name: the curator's run (`maintenance.rs`).
    actions: Arc<maintenance::Actions>,
    /// Branch → the session it was branched from (`branch.rs`).
    branches: branch::Links,
    /// The turns the user stopped, which the store does not say.
    stopped: stopped::StoppedTurns,
    /// Each session's queue order as last seen, the discarded prompts kept at their places, so
    /// several can be put back in any order (`Core::discard_queued`, CP12.13).
    queue_order: Mutex<HashMap<String, Vec<String>>>,
    /// Session id → the git identity of its workspace (`workspace.rs`), kept beside the store.
    workspaces: Arc<workspace::Workspaces>,
    /// Archived sessions and the auto-archive sweep (`archive.rs`).
    archive: archive::Archive,
    /// The cuts whose new prompt is not known to be stored (`cuts.rs`).
    cuts: Arc<cuts::Cuts>,
    /// A branch request's idempotency key → the branch it made (a retried request gets it again).
    branch_keys: Mutex<HashMap<String, String>>,
    /// Projects' icons and folderless members (`projects.json`, `project_data.rs`).
    project_data: Arc<project_data::ProjectData>,
    /// Each thread's Python environment and the added ones (`python-envs.json`, CP11.4).
    python_envs: python_env::store::PythonEnvs,
    /// What the Python search reads (`None`: this process's variables and the machine's
    /// folders; a test gives its own, `python_env::api`).
    python_search: Mutex<Option<python_env::Search>>,
    /// What was imported from other apps (`imports.json`, `import/record.rs`).
    import_record: import::Imports,
    /// Where the import sources look first (a test gives its own).
    import_places: Mutex<import::Places>,
    /// One look at a source or import at a time: they share the folder of the copies.
    importing: Mutex<()>,
}

impl Core {
    /// Opens the data folder `config` names: the runtime (store, skills, tools; a first run seeds
    /// the bundled skills, so this takes a moment) with this core's bridge to the user, and the
    /// side files. Blocking: call it off the async workers.
    pub fn new(config: RuntimeConfig, handle: tokio::runtime::Handle) -> Result<Arc<Self>> {
        let events = Arc::new(EventBus::default());
        let questions = Arc::new(questions::Questions::new(events.clone()));
        let watching: Arc<std::sync::atomic::AtomicBool> = Arc::default();
        let wakes: Arc<wake::Wakes> = Arc::default();
        let bridge = Arc::new(questions::CoreBridge {
            questions: questions.clone(),
            events: events.clone(),
            watching: watching.clone(),
            wakes: wakes.clone(),
        });
        let data_dir = config.data_dir.clone();
        let runtime = Arc::new(Runtime::new(config, bridge)?);
        let project_data = Arc::new(project_data::ProjectData::new(&data_dir));
        // The prompt names the project a thread was put in by choice (CP10.2).
        let lookup_data = project_data.clone();
        runtime.set_project_lookup(Arc::new(move |session| {
            lookup_data.members().remove(session)
        }));
        let core = Arc::new(Self {
            runtime,
            handle,
            branches: branch::Links::load(&data_dir),
            stopped: stopped::StoppedTurns::new(&data_dir),
            workspaces: Arc::new(workspace::Workspaces::load(&data_dir)),
            archive: archive::Archive::load(&data_dir),
            cuts: Arc::new(cuts::Cuts::new(&data_dir)),
            config: Arc::new(config::ConfigRecord::load(&data_dir)),
            project_data,
            python_envs: python_env::store::PythonEnvs::load(&data_dir),
            python_search: Mutex::default(),
            import_record: import::Imports::new(&data_dir),
            import_places: Mutex::new(import::Places::of_this_user()),
            importing: Mutex::default(),
            actions: Arc::default(),
            models: Default::default(),
            generation: usage::Generation::load(&data_dir),
            retries: Default::default(),
            wakes,
            agents_home: Mutex::default(),
            starts: Default::default(),
            context: usage::LastContext::default(),
            data_dir,
            events,
            questions,
            watching,
            branch_keys: Mutex::default(),
            queue_order: Mutex::default(),
        });
        // Subagents run on the configured models (CP11.23).
        core.runtime
            .set_model_host(Arc::new(subagent_models::SubagentModels(Arc::downgrade(
                &core,
            ))));
        Ok(core)
    }

    /// Puts the stored Settings on the runtime, once, right after [`Core::new`]: every front end
    /// calls it before it serves anything (`Core::new` applies nothing). In order: the config
    /// record's keys (`apply_settings`: approvals, sandbox, ledger limits, budget, checkpoints,
    /// memory, switched-off tools), what a retry or an edited message had cut when the app closed
    /// (`finish_cuts`), the auto-archive sweep when it is on, the scheduled curator
    /// when `background` (the desktop app and the native UI; not the ACP agent, which may run
    /// beside the desktop app on the same folder), and the skills switched off in Settings ▸
    /// Skills. With `background` it also watches the threads' background processes (CP11.24:
    /// their output as it comes, and a record of each). It also deletes 0.5.5's editor-icon cache when it is still there
    /// (`editors::remove_icon_cache`; nothing when it is gone). Blocking (files and the store): call it off the async workers.
    pub fn start(&self, background: bool) {
        // Before any turn can start a process.
        self.watching
            .store(background, std::sync::atomic::Ordering::Relaxed);
        self.apply_settings();
        self.finish_cuts();
        self.sweep_archive();
        editors::remove_icon_cache(&self.data_dir);
        if background {
            self.schedule_curator();
            // The app's alone: the editor agent may start while the app reads a copy.
            import::remove_copies(&self.data_dir);
        }
        skills::apply_config(&self.runtime.skills(), &self.config);
        self.apply_agent_config();
    }

    /// The runtime underneath (sessions, turns, tools, the store).
    pub fn runtime(&self) -> &Arc<Runtime> {
        &self.runtime
    }

    /// The data folder (`%APPDATA%\athena`, or `ATHENA_HOME`).
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The editors installed on this machine ([`editors`]), looked for once per session; with
    /// `refresh`, looked for again. File checks and registry reads: blocks, call it off the
    /// interface thread.
    pub fn editors(&self, refresh: bool) -> Arc<Vec<editors::EditorApp>> {
        if refresh {
            editors::refresh()
        } else {
            editors::installed()
        }
    }

    /// The config record (`desktop-config.json`): Settings' keys, read and written one dotted
    /// key at a time.
    pub fn config(&self) -> &Arc<config::ConfigRecord> {
        &self.config
    }

    /// The background actions the page follows by name (the curator's run).
    pub fn actions(&self) -> &Arc<maintenance::Actions> {
        &self.actions
    }

    /// Runs the skills curator in the background (`CuratorStarted`, then `CuratorFinished`);
    /// `false` when a run is already going.
    pub fn run_curator(&self) -> bool {
        maintenance::run_curator(
            &self.handle,
            self.runtime.clone(),
            self.actions.clone(),
            self.events.clone(),
            self.data_dir.clone(),
        )
    }

    /// Starts the scheduled curator (checked every ten minutes; see `maintenance.rs`). The desktop
    /// app owns it; the ACP agent, which may run beside it on the same folder, does not.
    pub fn schedule_curator(&self) {
        maintenance::schedule_curator(
            &self.handle,
            self.runtime.clone(),
            self.actions.clone(),
            self.events.clone(),
            self.data_dir.clone(),
        );
    }

    /// The tokio runtime the core's work runs on.
    pub fn handle(&self) -> &tokio::runtime::Handle {
        &self.handle
    }

    /// Starts `work` on the core's tokio runtime (for a front end on another executor).
    pub fn spawn<F>(&self, work: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: std::future::Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle.spawn(work)
    }

    /// Every event from now on, on a channel.
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<CoreEvent> {
        self.events.subscribe()
    }

    /// Adds a listener called in order, in the publisher's thread, with every event.
    pub fn listen(&self, listener: Arc<dyn Listener>) {
        self.events.listen(listener);
    }

    /// Hands an event to the front ends; `true` when one showed it.
    pub fn publish(&self, event: CoreEvent) -> bool {
        self.events.publish(event)
    }

    /// The user's answer to an approval card. `false` when it is no longer open.
    pub fn answer_approval(&self, prompt_id: &str, choice: ApprovalChoice) -> bool {
        self.questions
            .answer(prompt_id, questions::choice_text(choice).to_string())
    }

    /// The user's answer to a clarify question: free text, or the picked choices joined with
    /// commas for a multi-select; empty skips it. `false` when it is no longer open.
    pub fn answer_clarify(&self, prompt_id: &str, answer: String) -> bool {
        self.questions.answer(prompt_id, answer)
    }

    /// The user's answer to the subagents' models: what each runs on, in order, or `None`: do not
    /// start them. `false` when it is no longer open.
    pub fn answer_models(&self, prompt_id: &str, picks: Option<Vec<ModelPick>>) -> bool {
        self.questions
            .answer(prompt_id, questions::models_text(picks.as_deref()))
    }

    /// An answer as the page sends it: the text, whatever kind of question the id names (an
    /// approval's `once` / `session` / `always`, anything else denies).
    pub fn answer(&self, prompt_id: &str, answer: String) -> bool {
        self.questions.answer(prompt_id, answer)
    }

    /// The user went to this question before the others of its session (a subagent's card was
    /// clicked): its time to be answered runs now, and theirs stands ([`questions`]).
    pub fn bring_question(&self, prompt_id: &str) {
        self.questions.bring(prompt_id);
    }

    /// The runtime's way to the user over this core's questions.
    #[cfg(test)]
    fn bridge_for_tests(&self) -> Arc<questions::CoreBridge> {
        Arc::new(questions::CoreBridge {
            questions: self.questions.clone(),
            events: self.events.clone(),
            watching: self.watching.clone(),
            wakes: self.wakes.clone(),
        })
    }

    /// A session's open questions, for a front end that (re)opens it.
    pub fn open_questions(&self, session_id: &str) -> Vec<OpenQuestion> {
        self.questions.open(session_id)
    }

    /// Whether the session waits for the user (an open question).
    pub fn is_waiting(&self, session_id: &str) -> bool {
        self.questions.is_waiting(session_id)
    }

    /// Drops a session's open questions without stopping its turn's runtime (their cards close;
    /// an approval is denied).
    pub fn drop_questions(&self, session_id: &str) {
        self.questions.cancel_session(session_id);
    }

    /// The branch links (`branches.json`).
    pub fn branches(&self) -> &branch::Links {
        &self.branches
    }

    /// The sessions' recorded git identities (`session-workspaces.json`).
    pub fn workspaces(&self) -> &workspace::Workspaces {
        &self.workspaces
    }

    /// The archived sessions (`archived-sessions.json`).
    pub fn archive(&self) -> &archive::Archive {
        &self.archive
    }
}
