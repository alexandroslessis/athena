//! What the settings screens ask of the core, as one trait ([`SettingsApi`]) with two
//! implementations: [`super::backend::CoreSettings`] over `athena_core::Core` and
//! [`super::fixture::FixtureSettings`] (fake data that records every operation). The views never
//! call the core: they read one [`Data`] snapshot and send [`Op`]s through the app model's backend
//! ([`crate::model::Backend::settings`]).
//!
//! CP7.2's pages (memory, skills, staged writes, review results) have their own reads below,
//! each made when its page is shown: a skills walk or a git log is not part of every
//! [`SettingsApi::read`].
//!
//! Every method blocks (the config record, `config.json`, the store, a network probe): the views
//! call them from GPUI's background executor (ground rule 5), never from a handler or `render`.
//!
//! Validation is the core's, applied before anything is written (`schema::check` for the config
//! record's keys, which asks `athena_runtime::budget` for the budget's, and `athena_core::
//! endpoints` / `aux_models` / `fallback` for theirs), so a refused value comes back as the core's
//! own text and changes nothing. Nothing here knows the page's JSON: the config record is read as
//! a `serde_json::Value` by dotted key because that is the core's own shape
//! (`athena_core::config::ConfigRecord`).
//!
//! Ours: the typed operations live in `athena_core`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use athena_core::aux_models::AuxList;
use athena_core::endpoints::{Current, EndpointInfo};
pub use athena_core::import::{Found, Listed, Outcome, Progress, Scan, SourceInfo};
use athena_core::maintenance::CuratorStatus;
use athena_core::toolsets::Toolset;
use athena_core::usage::UsageReport;
use serde_json::Value;

use super::athena::data::{
    AgentsPage, EntryRef, Learned, Overview, Queue, Read, SkillDetail, SkillsData, Staged,
};

pub use crate::model::update::UpdateProgress;
pub use athena_core::update::{Check as UpdateCheck, Release as UpdateRelease};

/// Everything the settings pages show, read at once.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    /// The config record over the defaults (`ConfigRecord::merged(true)`).
    pub config: Value,
    /// The default provider and model.
    pub current: Current,
    pub endpoints: Vec<EndpointInfo>,
    /// Names by endpoint id, removed endpoints' last known ones included (`EndpointNames`).
    pub names: BTreeMap<String, String>,
    /// The main model and the side jobs' routes.
    pub aux: AuxList,
    /// The fallback chain as stored, each entry with why it is unusable (if it is).
    pub fallbacks: Vec<FallbackRow>,
    /// Image input: the default model, then every other model the user decided about.
    pub vision: Vec<VisionRow>,
    /// Context window: the default model, then every other model with a window of its own.
    pub context: Vec<ContextRow>,
    pub toolsets: Vec<Toolset>,
    pub curator: CuratorStatus,
    /// The permanent allowlist: the command patterns the user chose "always allow" for.
    pub allowlist: Vec<String>,
    pub archived: Vec<ArchivedRow>,
    /// The data folder, as text.
    pub data_dir: String,
}

impl Data {
    /// One dotted key of the config record (`budget.profile`); `Null` when it is not there.
    pub fn get(&self, key: &str) -> &Value {
        key.split('.')
            .try_fold(&self.config, |value, part| value.get(part))
            .unwrap_or(&Value::Null)
    }

    /// What to call the endpoint `id` where a person reads it: its current name, a removed
    /// one's last known, else the id.
    pub fn endpoint_name(&self, id: &str) -> String {
        self.endpoints
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.name.clone())
            .or_else(|| self.names.get(id).cloned())
            .unwrap_or_else(|| id.to_string())
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or_default().to_string()
    }

    /// A whole number, as the text a field shows (empty when unset).
    pub fn number(&self, key: &str) -> String {
        match self.get(key) {
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    }
}

/// One entry of the fallback chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackRow {
    pub provider: String,
    pub model: String,
    /// Why the core drops it ("the provider is not configured"), if it does.
    pub warning: Option<String>,
}

/// An archived thread, for the list in Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedRow {
    pub id: String,
    pub title: String,
    pub project: String,
    /// Last activity, milliseconds since the epoch.
    pub updated_ms: i64,
    pub messages: usize,
}

/// An endpoint to add or edit (what the form holds; the core trims and refuses what is wrong).
/// Its `Debug` never prints the key (an `Op` may end up in a log line or a test's panic).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EndpointForm {
    /// The endpoint to edit; empty adds one.
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub discover_models: bool,
    pub context_length: Option<u64>,
    pub daily_limit: Option<u32>,
    /// Replaces the stored key; `None` or blank keeps it. Never logged, never shown again.
    pub api_key: Option<String>,
    pub make_default: bool,
}

impl std::fmt::Debug for EndpointForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EndpointForm")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("base_url", &super::redact::hide_url_credentials(&self.base_url))
            .field("model", &self.model)
            .field("discover_models", &self.discover_models)
            .field("context_length", &self.context_length)
            .field("daily_limit", &self.daily_limit)
            .field("api_key", &self.api_key.as_ref().map(|_| "<typed, not shown>"))
            .field("make_default", &self.make_default)
            .finish()
    }
}

/// What testing an endpoint found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tested {
    pub ok: bool,
    /// One line for the form.
    pub message: String,
    /// The URL that answered (with `/v1` added when that is what worked).
    pub url: String,
    pub models: usize,
}

/// A model's image input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionRow {
    pub provider: String,
    pub model: String,
    /// What the user decided; `None`: as the endpoint says.
    pub set: Option<bool>,
    /// What the endpoint (or the bundled catalog) says, once it was asked.
    pub listed: Option<bool>,
}

/// A model's context window (Settings ▸ Models ▸ Context window).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextRow {
    pub provider: String,
    pub model: String,
    /// The window the user set for this model; `None`: Auto.
    pub set: Option<usize>,
    /// What Auto gives: the endpoint's own setting, else what it listed so far (`None`: it has
    /// not said, and the runtime assumes its default).
    pub auto: Option<usize>,
}

/// What a change did, for the line under the row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Something to tell ("Saved 3 threads."); empty when "Saved" says it all.
    pub message: String,
    /// The folder an archived skill has in the archive ([`Op::SkillUnarchive`]).
    pub archived_as: Option<String>,
}

impl Done {
    pub fn say(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            archived_as: None,
        }
    }
}

/// One change to the settings, as the views make them.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// One key of the config record (checked by `schema::check`, then `apply_settings`).
    Config { key: String, value: Value },
    /// The model new sessions use.
    DefaultModel { provider: String, model: String },
    SaveEndpoint(EndpointForm),
    /// Only the endpoint's daily request limit (Budget); `None` clears it.
    EndpointLimit { id: String, limit: Option<u32> },
    DeleteEndpoint(String),
    ActivateEndpoint(String),
    /// A side job's model; `provider` "auto" follows the main model. `task` is the slot name.
    AssignAux {
        task: String,
        provider: String,
        model: String,
        effort: Option<String>,
    },
    ResetAux,
    /// What a subagent runs on when the agent names nothing (CP11.23); `None`: the same as its
    /// thread. The effort is `None` for the model's default.
    SubagentModel(Option<athena_core::ModelPick>),
    /// The whole fallback chain, in order.
    Fallbacks(Vec<(String, String)>),
    /// Whether pictures go to a model: the user's word over the endpoint's; `None` takes it
    /// back.
    ModelVision {
        provider: String,
        model: String,
        vision: Option<bool>,
    },
    /// A model's own context window, in tokens; `None` takes it back (Auto). Checked by the core
    /// (`athena_core::endpoints::set_model_context`).
    ModelContext {
        provider: String,
        model: String,
        tokens: Option<u64>,
    },
    Toolset {
        name: String,
        enabled: bool,
    },
    CuratorPaused(bool),
    RunCurator,
    Unarchive(String),
    DeleteArchived(String),
    /// Takes a command pattern off the permanent allowlist.
    ForgetAllowed(String),
    /// Every thread as Markdown files in this folder.
    ExportAll(PathBuf),
    /// The user's rewrite of a memory entry (scanned and bounded like the agent's write).
    MemoryRewrite { at: EntryRef, text: String },
    /// The user's removal of a memory entry (erased).
    MemoryDelete(EntryRef),
    SkillEnabled { name: String, enabled: bool },
    /// A skill folder of the user's choice joins the list (`athena_core::skills::add_folder`).
    SkillFolderAdd(PathBuf),
    /// An added skill folder leaves the list; nothing on disk changes.
    SkillFolderRemove(PathBuf),
    /// A well-known skill folder switched on or off.
    SkillFolderEnabled { path: PathBuf, on: bool },
    /// "Use agents from other folders" (CP11.26, `athena_core::Core::set_use_agent_folders`).
    UseAgentFolders(bool),
    /// An agent folder of the user's choice joins the list.
    AgentFolderAdd(PathBuf),
    /// An added agent folder leaves the list; nothing on disk changes.
    AgentFolderRemove(PathBuf),
    /// A home or project agent folder switched on or off.
    AgentFolderEnabled {
        path: PathBuf,
        project: bool,
        on: bool,
    },
    SkillPinned { name: String, pinned: bool },
    SkillArchive(String),
    SkillRestore(String),
    /// "Undo" of [`Op::SkillArchive`] (CP12.13): the skill comes back from the folder it was put
    /// in ([`Done::archived_as`]).
    SkillUnarchive { name: String, folder: String },
    SkillCreate {
        name: String,
        category: String,
        content: String,
    },
    /// A new SKILL.md for a skill; `seen` is the text the editor opened with (refused if the
    /// file is no longer that).
    SkillEdit {
        name: String,
        seen: String,
        content: String,
    },
    /// Applies a waiting write; `seen_diff` is what the user looked at (refused if it changed).
    StagedApply {
        queue: Queue,
        id: String,
        seen_diff: String,
    },
    StagedDiscard { queue: Queue, id: String },
    /// Applies the changes of one skill, in order, each with the diff the user looked at; stops
    /// at the first that does not go in and says what was applied.
    StagedApplyAll(Vec<Read>),
    StagedDiscardAll(Vec<(Queue, String)>),
    /// Has a model fit a waiting write in conflict to the current text: a new waiting write takes
    /// its place. One model request (two at the worst), so it can take a while.
    StagedAdapt { queue: Queue, id: String },
}

/// A folder of the app the screens can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Data,
    Themes,
}

/// The core's settings operations, as the views need them. Blocking.
pub trait SettingsApi: Send + Sync + 'static {
    /// Reads everything the pages show.
    fn read(&self) -> Result<Data, String>;
    /// Makes one change; `Err` is the text to show under the control (nothing changed).
    fn apply(&self, op: &Op) -> Result<Done, String>;
    /// Asks the endpoint's `/models` (with `api_key` typed, else the stored one of `id`).
    fn test_endpoint(
        &self,
        id: &str,
        base_url: &str,
        api_key: Option<&str>,
    ) -> Result<Tested, String>;
    /// Opens a folder of the app in Explorer.
    fn open_folder(&self, which: Folder) -> Result<(), String>;
    /// Everything the agent remembers, by tier.
    fn memory(&self) -> Result<Overview, String>;
    /// The long-form note of a project or archive entry.
    fn memory_note(&self, at: &EntryRef) -> Result<String, String>;
    /// The installed and the archived skills.
    fn skills(&self) -> Result<SkillsData, String>;
    /// The agent folders and their agents (CP11.26). Reads the files.
    fn agents(&self) -> Result<AgentsPage, String>;
    /// One skill's text, files and curator record.
    fn skill(&self, name: &str) -> Result<SkillDetail, String>;
    /// One supporting file of a skill.
    fn skill_file(&self, name: &str, relative: &str) -> Result<String, String>;
    /// The writes waiting for the user, oldest first.
    fn staged(&self) -> Result<Vec<Staged>, String>;
    /// The learned skills, the memory's size and the skills history.
    fn learned(&self) -> Result<Learned, String>;
    /// The usage page: the last 30 days of model calls and the request ledger (CP7.3).
    fn usage(&self) -> Result<UsageReport, String>;
    /// Asks GitHub for the latest release and compares it with the running version (CP10.6).
    /// Only on the user's "Check for updates".
    fn check_update(&self) -> Result<UpdateCheck, String>;
    /// Downloads the release's installer into the data folder's `updates/` and checks its hash;
    /// `progress` is told how much has arrived. A failure leaves nothing behind.
    fn download_update(&self, release: &UpdateRelease, progress: &UpdateProgress) -> Result<PathBuf, String>;
    /// Starts a downloaded installer (after the user said yes twice); the caller then closes the app.
    fn install_update(&self, installer: &std::path::Path) -> Result<(), String>;
    /// The apps threads can be imported from (CP11.19). A fixed list: it does not block.
    fn import_sources(&self) -> Vec<SourceInfo>;
    /// The databases found in the usual places of the source `source`.
    fn import_usual(&self, source: &str) -> Result<Vec<PathBuf>, String>;
    /// The threads in `picked`, a database, file or folder of the source `source`.
    fn import_scan(&self, source: &str, picked: &Path) -> Result<Scan, String>;
    /// Copies the threads `ids` of `picked` into No project; `progress` is told how many are
    /// done, and `cancel` stops it between two.
    fn import_threads(
        &self,
        source: &str,
        picked: &Path,
        ids: &[String],
        cancel: &AtomicBool,
        progress: &dyn Fn(Progress),
    ) -> Result<Outcome, String>;
}
