//! [`SettingsApi`] over the real core: the one place the settings screens' operations become
//! `athena_core` calls. Every call blocks (the config record, `config.json`, the store, a network
//! probe) and runs on the app's background executor; the async ones (`endpoints::validate`,
//! `activate`, `delete`, the session delete) run on the core's own tokio handle with `block_on`,
//! which is allowed from a thread that is not a tokio worker (as `model/backend.rs` does).
//!
//! What each change does for prompt caching (ground rule 6) is the core's: `Core::apply_settings`
//! puts the config record on the runtime for the next turn; the prompt text and the skills block
//! a budget profile picks apply to sessions made after; a model or endpoint change applies from
//! the next session or the next turn's model pick. Nothing here rewrites a past message or a
//! session's frozen system prompt.
//!
//! API keys: `EndpointForm::api_key` goes to `endpoints::save`, which stores it in Windows
//! Credential Manager under the endpoint's id (or leaves it when `None`/blank); what the pages
//! read back is `EndpointInfo::api_key_preview` (the core's mask) and never the key. The key is
//! not logged and not put in an error message.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use athena_core::usage::UsageReport;
use athena_core::words::plural;
use athena_core::{
    Core, aux_models, endpoints, fallback, maintenance, providers, toolsets,
};
use serde_json::{Value, json};

use std::path::{Path, PathBuf};

use super::api::{
    ArchivedRow, ContextRow, Data, Done, EndpointForm, FallbackRow, Folder, Op, Outcome, Progress,
    Scan, SettingsApi, SourceInfo, Tested, UpdateCheck, UpdateProgress, UpdateRelease, VisionRow,
};
use super::athena::data::{
    AgentsPage, EntryRef, Learned, Overview, SkillDetail, SkillsData, Staged,
};
use super::schema;

/// The settings operations over a [`Core`].
pub struct CoreSettings {
    core: Arc<Core>,
}

impl CoreSettings {
    pub fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    pub(crate) fn core(&self) -> &Arc<Core> {
        &self.core
    }

    fn data_dir(&self) -> &std::path::Path {
        self.core.data_dir()
    }

    /// The config record's key written, then put on the runtime (and the auto-archive sweep a
    /// change may have switched on).
    fn set_config(&self, key: &str, value: &Value) -> Result<Done, String> {
        let stored = schema::check(key, value)?;
        // An empty reasoning effort is "the model's own": stored as an empty string, as the core
        // reads it; a cleared budget override is stored as null.
        // A write that fails says so and changes nothing (`try_set_value`), instead of "Saved".
        self.core.config().try_set_value(key, stored)?;
        self.core.apply_settings();
        if key.starts_with("sessions.") {
            self.core.sweep_archive();
        }
        if key == athena_core::wake::SETTING {
            self.core.waking_changed();
        }
        Ok(Done::default())
    }

    fn fallbacks(&self, config: &Value, settings: &providers::Settings) -> Vec<FallbackRow> {
        let raw = config.get("fallback_providers").cloned().unwrap_or_default();
        let list = raw.as_array().cloned().unwrap_or_default();
        let primary = settings
            .provider
            .as_deref()
            .zip(settings.model.as_deref());
        let (_, warnings) = fallback::validate(&raw, settings, primary);
        let names = endpoints::EndpointNames::load(self.data_dir());
        list.iter()
            .enumerate()
            .map(|(at, entry)| {
                let (provider, model) = match entry {
                    Value::Object(o) => (
                        o.get("provider").and_then(Value::as_str).unwrap_or_default(),
                        o.get("model").and_then(Value::as_str).unwrap_or_default(),
                    ),
                    Value::String(text) => text.split_once('/').unwrap_or_default(),
                    _ => ("", ""),
                };
                let prefix = format!("fallback entry {}", at + 1);
                let warning = warnings
                    .iter()
                    .find(|w| warned_entry(w) == Some(at))
                    .map(|w| w.trim_start_matches(&prefix).trim_start_matches([':', ' ']))
                    .map(|w| named(w, provider, &names));
                FallbackRow {
                    provider: provider.to_string(),
                    model: model.to_string(),
                    warning,
                }
            })
            .collect()
    }

    fn archived(&self) -> Vec<ArchivedRow> {
        self.core
            .sessions(athena_core::archive::Filter::Only)
            .into_iter()
            .map(|s| ArchivedRow {
                title: s
                    .record
                    .title
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Untitled thread".to_string()),
                project: std::path::Path::new(&s.record.cwd)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| s.record.cwd.clone()),
                updated_ms: s.record.updated_at,
                messages: s.message_count,
                id: s.record.id,
            })
            .collect()
    }

    /// The form turned into the core's input, from what is stored for an edit (so a field the
    /// form does not hold, the fixed model list, is kept).
    fn endpoint_input(&self, form: &EndpointForm) -> endpoints::EndpointInput {
        endpoints::EndpointInput {
            id: form.id.clone(),
            name: form.name.clone(),
            base_url: form.base_url.clone(),
            model: form.model.clone(),
            models: None,
            discover_models: form.discover_models,
            context_length: form.context_length,
            daily_request_limit: Some(form.daily_limit),
            api_key: form.api_key.clone(),
            make_default: form.make_default,
        }
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// `folder/name`, or `folder/stem (2).ext` and so on when that is taken: an export never
/// overwrites a file.
fn free_path(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..)
        .map(|n| {
            folder.join(if ext.is_empty() {
                format!("{stem} ({n})")
            } else {
                format!("{stem} ({n}).{ext}")
            })
        })
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// A fallback warning of the core's about the endpoint `id` (`fallback::validate`), with its name
/// instead. The endpoint is what such a line quotes first, or puts first in its brackets; only that
/// is changed (a model may be called the same).
fn named(warning: &str, id: &str, names: &endpoints::EndpointNames) -> String {
    let name = names.name(id);
    for (from, to) in [
        (format!("provider \"{id}\""), format!("provider \"{name}\"")),
        (format!("({id} / "), format!("({name} / ")),
    ] {
        if warning.contains(&from) {
            return warning.replacen(&from, &to, 1);
        }
    }
    warning.to_string()
}

/// The place in the chain (from 0) a warning of `fallback::validate` is about.
fn warned_entry(warning: &str) -> Option<usize> {
    let rest = warning.strip_prefix("fallback entry ")?;
    let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse::<usize>().ok()?.checked_sub(1)
}

impl SettingsApi for CoreSettings {
    fn read(&self) -> Result<Data, String> {
        let core = &self.core;
        let dir = self.data_dir();
        let config = core
            .config()
            .merged(true)
            .ok_or("The settings could not be read.")?;
        let settings = providers::Settings::load(dir);
        let list = endpoints::list(dir);
        let disabled = toolsets::disabled_toolsets(&core.config().value(toolsets::CONFIG_KEY));
        Ok(Data {
            vision: self.vision(&list.current),
            context: self.context(&list.current),
            fallbacks: self.fallbacks(&config, &settings),
            current: list.current,
            endpoints: list.endpoints,
            names: endpoints::EndpointNames::load(dir).all(),
            aux: aux_models::list(dir),
            toolsets: toolsets::list(&disabled),
            curator: maintenance::curator_status(&core.runtime().skills()),
            allowlist: core.runtime().approvals().always_allowed(),
            archived: self.archived(),
            data_dir: dir.display().to_string(),
            config,
        })
    }

    fn apply(&self, op: &Op) -> Result<Done, String> {
        let endpoint_op = matches!(
            op,
            Op::SaveEndpoint(_) | Op::EndpointLimit { .. } | Op::DeleteEndpoint(_) | Op::ActivateEndpoint(_)
        );
        // Only an endpoint op reads `config.json` first (what it held before the change).
        let before = endpoint_op.then(|| providers::Settings::load(self.data_dir()));
        let done = self.apply_op(op)?;
        // A changed endpoint may have a new daily limit, models or context window. The core is
        // told what was there before: it forgets only what the change makes untrue (a removed
        // endpoint's models) and asks an endpoint whose address or window changed again in the
        // background, keeping what it knew meanwhile. A daily limit forgets nothing: it says
        // nothing about a model's window (CP10.1).
        if let Some(before) = before {
            self.core.endpoints_changed(&before);
            self.core.apply_settings();
        }
        Ok(done)
    }

    fn test_endpoint(
        &self,
        id: &str,
        base_url: &str,
        api_key: Option<&str>,
    ) -> Result<Tested, String> {
        self.test(id, base_url, api_key)
    }

    fn open_folder(&self, which: Folder) -> Result<(), String> {
        self.open(which)
    }

    fn memory(&self) -> Result<Overview, String> {
        Ok(athena_core::memory::overview(&self.core.runtime().memory()))
    }

    fn memory_note(&self, at: &EntryRef) -> Result<String, String> {
        athena_core::memory::note(&self.core.runtime().memory(), at)
    }

    fn skills(&self) -> Result<SkillsData, String> {
        Ok(self.skills_data())
    }

    fn agents(&self) -> Result<AgentsPage, String> {
        Ok(self.core().agents_page())
    }

    fn skill(&self, name: &str) -> Result<SkillDetail, String> {
        athena_core::skills::detail(&self.core.runtime().skills(), name).map_err(text)
    }

    fn skill_file(&self, name: &str, relative: &str) -> Result<String, String> {
        athena_core::skills::file(&self.core.runtime().skills(), name, relative).map_err(text)
    }

    fn staged(&self) -> Result<Vec<Staged>, String> {
        Ok(self.waiting())
    }

    fn learned(&self) -> Result<Learned, String> {
        Ok(self.learned_data())
    }

    fn usage(&self) -> Result<UsageReport, String> {
        self.core.usage_report(crate::model::system_now_ms())
    }

    fn check_update(&self) -> Result<UpdateCheck, String> {
        let current = env!("CARGO_PKG_VERSION");
        self.core
            .handle()
            .block_on(athena_core::update::Updater::new().check(current))
            .map_err(text)
    }

    fn download_update(&self, release: &UpdateRelease, progress: &UpdateProgress) -> Result<PathBuf, String> {
        let done = self.core.handle().block_on(athena_core::update::Updater::new().download(
            release,
            self.data_dir(),
            &|done, total| progress.set(done, total),
        ));
        done.map(|d| d.path).map_err(text)
    }

    fn install_update(&self, installer: &Path) -> Result<(), String> {
        athena_core::update::install(installer, self.data_dir()).map_err(text)
    }

    fn import_sources(&self) -> Vec<SourceInfo> {
        athena_core::import::sources()
    }

    fn import_usual(&self, source: &str) -> Result<Vec<PathBuf>, String> {
        self.core.import_usual(source).map_err(text)
    }

    fn import_scan(&self, source: &str, picked: &Path) -> Result<Scan, String> {
        self.core.import_scan(source, picked).map_err(|e| format!("{e:#}"))
    }

    fn import_threads(
        &self,
        source: &str,
        picked: &Path,
        ids: &[String],
        cancel: &AtomicBool,
        progress: &dyn Fn(Progress),
    ) -> Result<Outcome, String> {
        self.core
            .import_threads(source, picked, ids, cancel, progress)
            .map_err(|e| format!("{e:#}"))
    }
}

impl CoreSettings {
    /// The default model's image input, then that of every other model the user decided about.
    /// What the endpoint says is what a listing has said so far: nothing is asked here.
    fn vision(&self, current: &endpoints::Current) -> Vec<VisionRow> {
        let core = &self.core;
        let mut models: Vec<(String, String)> = Vec::new();
        if !current.provider.is_empty() && !current.model.is_empty() {
            models.push((current.provider.clone(), current.model.clone()));
        }
        for decided in core.vision_overrides() {
            let model = (decided.provider, decided.model);
            if !models.contains(&model) {
                models.push(model);
            }
        }
        models
            .into_iter()
            .map(|(provider, model)| VisionRow {
                set: core.vision_override(&provider, &model),
                listed: core.listed_vision(&provider, &model),
                provider,
                model,
            })
            .collect()
    }

    /// The default model's context window, then that of every other model with one of its own.
    /// Auto is what the endpoint's setting or its listing says so far: nothing is asked here.
    fn context(&self, current: &endpoints::Current) -> Vec<ContextRow> {
        let core = &self.core;
        let mut models: Vec<(String, String)> = Vec::new();
        if !current.provider.is_empty() && !current.model.is_empty() {
            models.push((current.provider.clone(), current.model.clone()));
        }
        for set in core.model_windows() {
            let model = (set.provider, set.model);
            if !models.contains(&model) {
                models.push(model);
            }
        }
        models
            .into_iter()
            .map(|(provider, model)| ContextRow {
                set: core.model_window(&provider, &model),
                auto: core.auto_context(&provider, &model),
                provider,
                model,
            })
            .collect()
    }

    fn apply_op(&self, op: &Op) -> Result<Done, String> {
        let core = &self.core;
        let dir = self.data_dir();
        let handle = core.handle();
        match op {
            Op::Config { key, value } => self.set_config(key, value),
            Op::ModelContext {
                provider,
                model,
                tokens,
            } => {
                core.set_model_window(provider, model, *tokens)?;
                Ok(Done::say("Used from the next message."))
            }
            Op::ModelVision {
                provider,
                model,
                vision,
            } => {
                core.set_vision_override(provider, model, *vision)?;
                Ok(Done::say("Used from the next message."))
            }
            Op::DefaultModel { provider, model } => {
                if providers::Settings::load(dir).provider(provider).is_none() {
                    let name = endpoints::EndpointNames::load(dir).name(provider);
                    return Err(format!("There is no endpoint {name}."));
                }
                if model.trim().is_empty() {
                    return Err("Choose a model.".into());
                }
                providers::save_default(dir, provider, model.trim()).map_err(|e| format!("{e:#}"))?;
                Ok(Done::say("New threads use it."))
            }
            Op::SaveEndpoint(form) => {
                let id = endpoints::save(dir, &self.endpoint_input(form)).map_err(text)?;
                // Made the default without a model named: ask the server which it starts with
                // (the endpoint is saved either way; the welcome page does this).
                if form.make_default && form.model.trim().is_empty() {
                    self.core
                        .handle()
                        .block_on(endpoints::activate(dir, &id))
                        .map_err(text)?;
                }
                Ok(Done::default())
            }
            Op::EndpointLimit { id, limit } => {
                let list = endpoints::list(dir);
                let Some(found) = list.endpoints.iter().find(|e| e.id == *id) else {
                    return Err(format!("There is no endpoint {id}."));
                };
                // A save keeps what the form does not send (the key, the fixed model list).
                let input = endpoints::EndpointInput {
                    id: found.id.clone(),
                    name: found.name.clone(),
                    base_url: found.base_url.clone(),
                    model: found.model.clone(),
                    models: None,
                    discover_models: found.discover_models,
                    context_length: found.context_length.map(|n| n as u64),
                    daily_request_limit: Some(*limit),
                    api_key: None,
                    make_default: false,
                };
                endpoints::save(dir, &input).map_err(text)?;
                Ok(Done::default())
            }
            Op::DeleteEndpoint(id) => {
                handle.block_on(endpoints::delete(dir, id)).map_err(text)?;
                Ok(Done::default())
            }
            Op::ActivateEndpoint(id) => {
                let done = handle.block_on(endpoints::activate(dir, id)).map_err(text)?;
                Ok(Done::say(format!("New threads use {}.", done.model)))
            }
            Op::AssignAux {
                task,
                provider,
                model,
                effort,
            } => {
                let effort = match effort {
                    Some(level) => aux_models::EffortChange::Level(level.clone()),
                    None => aux_models::EffortChange::Clear,
                };
                aux_models::assign(
                    dir,
                    &aux_models::Assignment {
                        task: task.clone(),
                        provider: provider.clone(),
                        model: model.clone(),
                        effort,
                    },
                )
                .map_err(text)?;
                Ok(Done::default())
            }
            Op::ResetAux => {
                aux_models::assign(
                    dir,
                    &aux_models::Assignment {
                        task: "__reset__".into(),
                        provider: String::new(),
                        model: String::new(),
                        effort: aux_models::EffortChange::Keep,
                    },
                )
                .map_err(text)?;
                Ok(Done::default())
            }
            Op::SubagentModel(pick) => {
                if let Some(pick) = pick
                    && providers::Settings::load(dir)
                        .provider(&pick.provider)
                        .is_none()
                {
                    return Err(format!("There is no endpoint {}.", pick.provider));
                }
                if self.core.set_subagent_model(pick.as_ref()) {
                    Ok(Done::default())
                } else {
                    Err("The settings could not be saved.".to_string())
                }
            }
            Op::Fallbacks(chain) => {
                let value = Value::Array(
                    chain
                        .iter()
                        .map(|(provider, model)| json!({"provider": provider, "model": model}))
                        .collect(),
                );
                let settings = providers::Settings::load(dir);
                let primary = settings.provider.as_deref().zip(settings.model.as_deref());
                let (_, warnings) = fallback::validate(&value, &settings, primary);
                // The core drops an unusable entry at the turn; the screen refuses it up front.
                if let Some(first) = warnings.first() {
                    let names = endpoints::EndpointNames::load(dir);
                    let entry = warned_entry(first).and_then(|at| chain.get(at));
                    return Err(entry.map_or_else(
                        || first.clone(),
                        |(provider, _)| named(first, provider, &names),
                    ));
                }
                core.config().try_set_value("fallback_providers", value)?;
                // As the page's `config.set` does: the runtime reads the chain from its settings.
                core.apply_settings();
                Ok(Done::default())
            }
            Op::Toolset { name, enabled } => {
                let off = toolsets::disabled_toolsets(&core.config().value(toolsets::CONFIG_KEY));
                let next = toolsets::switch(&off, name, *enabled)
                    .ok_or_else(|| format!("There is no toolset {name}."))?;
                core.config().try_set_value(toolsets::CONFIG_KEY, json!(next))?;
                core.apply_settings();
                Ok(Done::say("Applies from the next turn."))
            }
            Op::CuratorPaused(paused) => {
                maintenance::set_curator_paused(&core.runtime().skills(), *paused);
                Ok(Done::default())
            }
            Op::RunCurator => {
                if core.run_curator() {
                    Ok(Done::default())
                } else {
                    Err("The curator is already running.".into())
                }
            }
            Op::Unarchive(id) => match core.set_archived(id, false).map_err(|e| format!("{e:#}"))? {
                true => Ok(Done::default()),
                false => Err("That thread no longer exists.".into()),
            },
            Op::DeleteArchived(id) => {
                let core = core.clone();
                handle
                    .block_on(core.delete_session(id))
                    .map_err(|e| format!("{e:#}"))?;
                Ok(Done::default())
            }
            Op::ForgetAllowed(key) => {
                core.runtime().approvals().forget(key);
                Ok(Done::default())
            }
            Op::ExportAll(folder) => {
                let store = core.runtime().store();
                std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                let mut written = 0;
                for summary in core.sessions(athena_core::archive::Filter::Include) {
                    let record = &summary.record;
                    let Ok(messages) = store.load_messages(&record.id) else {
                        continue;
                    };
                    let entries = athena_core::transcript::entries(&messages);
                    if entries.is_empty() {
                        continue;
                    }
                    let format = athena_core::export::Format::Markdown;
                    let Some(content) = athena_core::export::document(record, &entries, format, true)
                    else {
                        continue;
                    };
                    // Named by title: two threads with one title, or a file already in the
                    // folder, get "name (2).md" instead of being overwritten.
                    let path = free_path(folder, &athena_core::export::file_name(record, format));
                    std::fs::write(&path, content)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    written += 1;
                }
                let saved = plural(written, "thread", "threads");
                Ok(Done::say(format!("Saved {saved} to {}.", folder.display())))
            }
            Op::MemoryRewrite { .. }
            | Op::MemoryDelete(_)
            | Op::SkillEnabled { .. }
            | Op::SkillFolderAdd(_)
            | Op::SkillFolderRemove(_)
            | Op::SkillFolderEnabled { .. }
            | Op::UseAgentFolders(_)
            | Op::AgentFolderAdd(_)
            | Op::AgentFolderRemove(_)
            | Op::AgentFolderEnabled { .. }
            | Op::SkillPinned { .. }
            | Op::SkillArchive(_)
            | Op::SkillRestore(_)
            | Op::SkillUnarchive { .. }
            | Op::SkillCreate { .. }
            | Op::SkillEdit { .. }
            | Op::StagedApply { .. }
            | Op::StagedDiscard { .. }
            | Op::StagedApplyAll(_)
            | Op::StagedDiscardAll(_)
            | Op::StagedAdapt { .. } => self.apply_reference(op),
        }
    }

    fn test(&self, id: &str, base_url: &str, api_key: Option<&str>) -> Result<Tested, String> {
        let dir = self.data_dir();
        let found = self
            .core
            .handle()
            .block_on(endpoints::validate(dir, id, base_url, api_key))
            .map_err(text)?;
        Ok(match found {
            endpoints::Validation::Reached { url, models } => Tested {
                ok: true,
                message: format!("Reached {url}: {}.", plural(models.len(), "model", "models")),
                models: models.len(),
                url,
            },
            endpoints::Validation::Unreachable { error } => Tested {
                ok: false,
                // The core's error text; it holds no key (the request's headers are not in it).
                message: format!("Could not reach it: {error}"),
                url: base_url.to_string(),
                models: 0,
            },
        })
    }

    fn open(&self, which: Folder) -> Result<(), String> {
        let dir = match which {
            Folder::Data => self.data_dir().to_path_buf(),
            Folder::Themes => {
                let dir = crate::theme::folder::themes_dir(self.data_dir());
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                dir
            }
        };
        let open = athena_core::open_file::plan(&dir.display().to_string())?;
        athena_core::open_file::run(&open)
    }
}
