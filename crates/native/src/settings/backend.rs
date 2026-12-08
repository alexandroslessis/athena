//! [`SettingsApi`] over the real core: the one place the settings screens' operations become
//! `hermes_core` calls. Every call blocks (the config record, `config.json`, the store, a network
//! probe) and runs on the app's background executor; the async ones (`endpoints::validate`,
//! `activate`, `delete`, the session delete) run on the core's own tokio handle with `block_on`,
//! which is allowed from a thread that is not a tokio worker (as `model/backend.rs` does).
//!
//! What each change does for prompt caching (ground rule 8) is the core's: `Core::apply_settings`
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

use hermes_core::usage::UsageReport;
use hermes_core::{
    Core, aux_models, endpoints, fallback, hermes_import, maintenance, providers, toolsets,
};
use serde_json::{Value, json};

use super::api::{
    ArchivedRow, Data, Done, EndpointForm, FallbackRow, Folder, ImportScan, Op, SettingsApi,
    Tested, VisionRow,
};
use super::hermes::data::{EntryRef, Learned, Overview, SkillDetail, SkillsData, Staged};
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
                    .find(|w| w.starts_with(&prefix))
                    .map(|w| w.trim_start_matches(&prefix).trim_start_matches([':', ' ']).to_string());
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
            .sessions(hermes_core::archive::Filter::Only)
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
            api_mode: None,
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
            fallbacks: self.fallbacks(&config, &settings),
            current: list.current,
            endpoints: list.endpoints,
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
        let done = self.apply_op(op)?;
        // As the Tauri page's endpoint routes do (`gateway/rest.rs`): a changed endpoint may have
        // a new context window, models or daily limit.
        if matches!(
            op,
            Op::SaveEndpoint(_) | Op::EndpointLimit { .. } | Op::DeleteEndpoint(_) | Op::ActivateEndpoint(_)
        ) {
            self.core.forget_model_facts();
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

    fn scan_import(&self) -> Result<ImportScan, String> {
        self.scan()
    }

    fn open_folder(&self, which: Folder) -> Result<(), String> {
        self.open(which)
    }

    fn memory(&self) -> Result<Overview, String> {
        Ok(hermes_core::memory::overview(&self.core.runtime().memory()))
    }

    fn memory_note(&self, at: &EntryRef) -> Result<String, String> {
        hermes_core::memory::note(&self.core.runtime().memory(), at)
    }

    fn skills(&self) -> Result<SkillsData, String> {
        Ok(self.skills_data())
    }

    fn skill(&self, name: &str) -> Result<SkillDetail, String> {
        hermes_core::skills::detail(&self.core.runtime().skills(), name).map_err(text)
    }

    fn skill_file(&self, name: &str, relative: &str) -> Result<String, String> {
        hermes_core::skills::file(&self.core.runtime().skills(), name, relative).map_err(text)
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

    fn apply_op(&self, op: &Op) -> Result<Done, String> {
        let core = &self.core;
        let dir = self.data_dir();
        let handle = core.handle();
        match op {
            Op::Config { key, value } => self.set_config(key, value),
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
                    return Err(format!("There is no endpoint {provider}."));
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
                    api_mode: None,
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
                    return Err(first.clone());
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
            Op::ImportAll => {
                let settings = providers::Settings::load(dir);
                let (provider, model) = core
                    .import_route(&settings)
                    .map_err(|e| e.to_string())?;
                let target = hermes_import::Target {
                    runtime: core.runtime(),
                    provider,
                    model,
                    data_dir: dir,
                };
                let (imported, already, failed) = hermes_import::import_all(&target);
                let mut said = format!("Imported {imported} session(s); {already} were already here.");
                if !failed.is_empty() {
                    said.push_str(&format!(" {} could not be read: {}", failed.len(), failed.join("; ")));
                }
                Ok(Done::say(said))
            }
            Op::ExportAll(folder) => {
                let store = core.runtime().store();
                std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                let mut written = 0;
                for summary in core.sessions(hermes_core::archive::Filter::Include) {
                    let record = &summary.record;
                    let Ok(messages) = store.load_messages(&record.id) else {
                        continue;
                    };
                    let entries = hermes_core::transcript::entries(&messages);
                    if entries.is_empty() {
                        continue;
                    }
                    let format = hermes_core::export::Format::Markdown;
                    let Some(content) = hermes_core::export::document(record, &entries, format, true)
                    else {
                        continue;
                    };
                    // Named by title: two threads with one title, or a file already in the
                    // folder, get "name (2).md" instead of being overwritten.
                    let path = free_path(folder, &hermes_core::export::file_name(record, format));
                    std::fs::write(&path, content)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    written += 1;
                }
                Ok(Done::say(format!("Saved {written} thread(s) to {}.", folder.display())))
            }
            Op::MemoryRewrite { .. }
            | Op::MemoryDelete(_)
            | Op::SkillEnabled { .. }
            | Op::SkillPinned { .. }
            | Op::SkillArchive(_)
            | Op::SkillRestore(_)
            | Op::SkillCreate { .. }
            | Op::SkillEdit { .. }
            | Op::StagedApply { .. }
            | Op::StagedDiscard { .. } => self.apply_hermes(op),
        }
    }

    fn test(&self, id: &str, base_url: &str, api_key: Option<&str>) -> Result<Tested, String> {
        let dir = self.data_dir();
        let found = self
            .core
            .handle()
            .block_on(endpoints::validate(dir, id, base_url, api_key, None))
            .map_err(text)?;
        Ok(match found {
            endpoints::Validation::Reached { url, models } => Tested {
                ok: true,
                message: format!("Reached {url}: {} model(s).", models.len()),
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

    fn scan(&self) -> Result<ImportScan, String> {
        let dir = self.data_dir();
        let mut scan = ImportScan::default();
        let mut offset = 0;
        // Pages of the list, newest first; stop after a few pages (a dry run, not a census).
        for _ in 0..20 {
            let page = hermes_import::list(dir, None, offset);
            scan.unreadable = page.unreadable;
            for session in &page.sessions {
                scan.found += 1;
                if !session.already_imported {
                    scan.new += 1;
                    if scan.examples.len() < 5 {
                        scan.examples.push(if session.title.trim().is_empty() {
                            "Untitled session".to_string()
                        } else {
                            session.title.clone()
                        });
                    }
                }
            }
            match page.next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        Ok(scan)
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
        let open = hermes_core::open_file::plan(&dir.display().to_string())?;
        hermes_core::open_file::run(&open)
    }
}
