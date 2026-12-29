//! [`SettingsApi`] over fake data in memory, for the gallery, the snapshots and the tests: it
//! validates with the same `schema::check` the core's implementation does, applies each change
//! to its [`Data`] so a re-read shows it, and records every operation ([`FixtureSettings::ops`]).
//! The API keys in it are obviously fake (`sk-fixture-...`) and, like the real thing, are never
//! handed back: a form can only see the mask.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use athena_core::aux_models::{AuxList, TaskRow};
use athena_core::endpoints::{Current, EndpointInfo};
use athena_core::usage::UsageReport;
use athena_core::maintenance::CuratorStatus;
use athena_core::toolsets;
use serde_json::{Value, json};

use super::api::{
    ArchivedRow, ContextRow, Data, Done, EndpointForm, FallbackRow, Folder, Found, Listed, Op,
    Outcome, Progress, Scan, SettingsApi, SourceInfo, Tested, UpdateCheck, UpdateProgress,
    UpdateRelease, VisionRow,
};
use super::athena::data::{
    AgentsPage, EntryRef, Learned, Overview, SkillDetail, SkillsData, Staged};
use super::athena::fixture::FixtureAthena;
use super::schema;

/// The mask the real core makes of a key (`athena_tools::redact::mask`), for a fake one.
fn mask(key: &str) -> String {
    athena_tools::redact::mask(key)
}

/// Fake settings.
pub struct FixtureSettings {
    data: Mutex<Data>,
    ops: Mutex<Vec<Op>>,
    tests: Mutex<Vec<(String, String, bool)>>,
    failure: Mutex<Option<String>>,
    opened: Mutex<usize>,
    folders: Mutex<Vec<Folder>>,
    reads: Mutex<usize>,
    /// The memory, skills, staged writes and review results (CP7.2).
    athena: Mutex<FixtureAthena>,
    /// Test results by base URL; a URL without one is reached with three models.
    unreachable: Mutex<Vec<String>>,
    /// What the update calls answer (CP10.6) and which were made, as `check`, `download`, `install`.
    update: Mutex<FixtureUpdate>,
    /// The fake app Import threads reads (CP11.19).
    import: Mutex<FixtureImport>,
}

/// The other apps [`FixtureSettings`] pretends to find, with obviously made-up threads.
pub struct FixtureImport {
    /// What the usual places hold, for whichever source is asked.
    pub usual: Vec<PathBuf>,
    pub scan: Result<Scan, String>,
    /// Ids whose import fails.
    pub fail: Vec<String>,
    /// The calls made: `usual <source>`, `scan <source> <path>`, `import <source> <ids>`.
    pub calls: Vec<String>,
}

impl FixtureImport {
    /// Five threads: two new ones, one imported before, one archived, one of a subagent, and one
    /// empty thread left out.
    pub fn sample_scan() -> Scan {
        let listed = |id: &str, title: &str, at_ms: i64, messages: usize, folder: Option<&str>| {
            Listed {
                found: Found {
                    id: id.into(),
                    title: title.into(),
                    created_ms: at_ms,
                    updated_ms: at_ms,
                    messages,
                    folder: folder.map(str::to_string),
                    archived: false,
                    subagent: false,
                },
                imported: None,
            }
        };
        let mut threads = vec![
            listed(
                "t1",
                "Fix the parser's handling of empty input",
                1_794_000_000_000,
                42,
                Some(r"C:\work\parser"),
            ),
            listed("t2", "Draft the release notes", 1_793_000_000_000, 8, None),
            listed(
                "t3",
                "Why is the build slow on Windows?",
                1_792_000_000_000,
                1,
                Some(r"C:\Users\me\projects\a-rather-long-folder-name\and-another-one\site"),
            ),
            listed("t4", "Old experiment", 1_760_000_000_000, 3, None),
            listed("t5", "Count the TODO comments", 1_759_000_000_000, 4, Some(r"C:\work\parser")),
        ];
        threads[2].imported = Some("ses_before".into());
        threads[3].found.archived = true;
        threads[4].found.subagent = true;
        Scan {
            threads,
            empty: 1,
            missing: Vec::new(),
        }
    }
}

impl Default for FixtureImport {
    fn default() -> Self {
        Self {
            usual: vec![PathBuf::from(r"C:\fixture\other-app\state.db")],
            scan: Ok(Self::sample_scan()),
            fail: Vec::new(),
            calls: Vec::new(),
        }
    }
}

/// The fake GitHub: the answers [`FixtureSettings`] gives the update calls.
pub struct FixtureUpdate {
    pub check: Result<UpdateCheck, String>,
    pub download: Result<std::path::PathBuf, String>,
    pub install: Result<(), String>,
    pub calls: Vec<String>,
}

impl FixtureUpdate {
    /// A release newer than the running app, with notes.
    pub fn sample_release() -> UpdateRelease {
        let asset = |name: &str| athena_core::update::Asset {
            name: name.into(),
            url: format!("https://github.com/alexandroslessis/athena/releases/download/v0.9.0/{name}"),
            size: Some(34_000_000),
        };
        UpdateRelease {
            version: "0.9.0".into(),
            notes: "## What's new\n\n- The update button.\n- Faster thread details.\n\n## Fixed\n\n- A long approval no longer pushes the buttons off screen.".into(),
            page: "https://github.com/alexandroslessis/athena/releases/tag/v0.9.0".into(),
            installer: asset("Athena_0.9.0_x64-setup.exe"),
            checksum: asset("Athena_0.9.0_x64-setup.exe.sha256"),
        }
    }
}

impl Default for FixtureUpdate {
    fn default() -> Self {
        Self {
            check: Ok(UpdateCheck::Newer(Self::sample_release())),
            download: Ok(std::path::PathBuf::from(r"C:\fixture\updates\Athena_0.9.0_x64-setup.exe")),
            install: Ok(()),
            calls: Vec::new(),
        }
    }
}

impl FixtureSettings {
    /// Two endpoints (one with a stored fake key), a main model, the four side jobs, one
    /// fallback, ten toolsets, the curator, two allowlisted commands and two archived threads.
    pub fn sample() -> Self {
        let endpoint = |id: &str, name: &str, url: &str, model: &str, key: Option<&str>| EndpointInfo {
            id: id.into(),
            name: name.into(),
            base_url: url.into(),
            model: model.into(),
            models: vec![model.into()],
            discover_models: true,
            context_length: None,
            daily_request_limit: None,
            has_api_key: key.is_some(),
            api_key_preview: key.map(mask),
            is_current: id == "local",
            from_environment: false,
        };
        let task = |slot: &'static str, label: Option<(&'static str, &'static str)>| TaskRow {
            slot,
            provider: "auto".into(),
            model: String::new(),
            base_url: String::new(),
            effort: None,
            local_endpoint: false,
            label,
        };
        let mut config = athena_core::config::defaults();
        athena_core::config::deep_merge(
            &mut config,
            &json!({"fallback_providers": [{"provider": "fixture", "model": "fixture-large"}]}),
        );
        let data = Data {
            config,
            current: Current {
                provider: "local".into(),
                model: "qwen3-coder".into(),
                base_url: "http://localhost:11434/v1".into(),
            },
            names: Default::default(),
            endpoints: vec![
                endpoint("local", "Local Ollama", "http://localhost:11434/v1", "qwen3-coder", None),
                endpoint(
                    "fixture",
                    "Fixture Cloud",
                    "https://api.fixture.example/v1",
                    "fixture-model",
                    Some("sk-fixture-0000000000000000"),
                ),
            ],
            aux: AuxList {
                main_provider: Some("local".into()),
                main_model: Some("qwen3-coder".into()),
                tasks: vec![
                    task("compression", None),
                    task("approval", None),
                    task("title_generation", None),
                    task(
                        "background_review",
                        Some((
                            "Background review",
                            "Reviews finished turns for memories and skills worth saving",
                        )),
                    ),
                ],
            },
            fallbacks: vec![FallbackRow {
                provider: "fixture".into(),
                model: "fixture-large".into(),
                warning: None,
            }],
            vision: vec![VisionRow {
                provider: "local".into(),
                model: "qwen3-coder".into(),
                set: None,
                listed: Some(false),
            }],
            // The default model on Auto (its endpoint lists 32k), and one with its own window.
            context: vec![
                ContextRow {
                    provider: "local".into(),
                    model: "qwen3-coder".into(),
                    set: None,
                    auto: Some(32_768),
                },
                ContextRow {
                    provider: "fixture".into(),
                    model: "fixture-large".into(),
                    set: Some(200_000),
                    auto: Some(1_000_000),
                },
            ],
            toolsets: toolsets::list(&[]),
            curator: CuratorStatus {
                paused: false,
                interval_hours: 168,
                last_run_at: Some("2026-11-20T09:30:00Z".into()),
                min_idle_hours: 2,
                stale_after_days: 30,
                archive_after_days: 90,
            },
            allowlist: vec!["git status".into(), "cargo test".into()],
            archived: vec![
                ArchivedRow {
                    id: "a1".into(),
                    title: "Old spike: websocket reconnect".into(),
                    project: "athena".into(),
                    updated_ms: 1_762_000_000_000,
                    messages: 18,
                },
                ArchivedRow {
                    id: "a2".into(),
                    title: "Untitled thread".into(),
                    project: "scratch".into(),
                    updated_ms: 1_761_000_000_000,
                    messages: 4,
                },
            ],
            data_dir: r"C:\Users\fixture\AppData\Roaming\athena".into(),
        };
        Self {
            data: Mutex::new(data),
            ops: Mutex::default(),
            tests: Mutex::default(),
            failure: Mutex::default(),
            opened: Mutex::default(),
            folders: Mutex::default(),
            reads: Mutex::default(),
            unreachable: Mutex::default(),
            update: Mutex::default(),
            import: Mutex::default(),
            athena: Mutex::new(FixtureAthena::sample()),
        }
    }

    /// No endpoint and no default: what a new install reads (the welcome page).
    pub fn without_endpoints(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.endpoints.clear();
        data.current = Current::default();
    }

    /// Every change that reached it, in order.
    pub fn ops(&self) -> Vec<Op> {
        self.ops.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The tests of an endpoint: `(id, base URL, a key was typed)`.
    pub fn tests(&self) -> Vec<(String, String, bool)> {
        self.tests.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The fake GitHub's answers, to set before an update call and read after (CP10.6).
    pub fn github(&self) -> std::sync::MutexGuard<'_, FixtureUpdate> {
        self.update.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The fake app Import threads reads, to set before a step and read after (CP11.19).
    pub fn import(&self) -> std::sync::MutexGuard<'_, FixtureImport> {
        self.import.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How many times everything was read.
    pub fn reads(&self) -> usize {
        *self.reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The folders opened, in order.
    pub fn folders(&self) -> Vec<Folder> {
        self.folders.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// How many times a folder was opened.
    pub fn folder_opened(&self) -> usize {
        *self.opened.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The next change fails with this text (and changes nothing); `None` clears it.
    pub fn fail_next(&self, message: Option<&str>) {
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = message.map(str::to_string);
    }

    /// The data as it stands.
    pub fn data(&self) -> Data {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes the data directly (a test sets the scene).
    pub fn update(&self, f: impl FnOnce(&mut Data)) {
        f(&mut self.data.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// The CP7.2 pages' data as it stands.
    pub fn athena(&self) -> FixtureAthena {
        self.athena.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes the CP7.2 data directly (a test sets the scene).
    pub fn update_reference(&self, f: impl FnOnce(&mut FixtureAthena)) {
        f(&mut self.athena.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// Makes testing this base URL fail.
    pub fn make_unreachable(&self, url: &str) {
        self.unreachable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.trim_end_matches('/').to_string());
    }

    fn set_dotted(config: &mut Value, key: &str, value: Value) {
        let changes = key.rsplit('.').fold(value, |inner, part| json!({ part: inner }));
        athena_core::config::deep_merge(config, &changes);
    }
}

impl SettingsApi for FixtureSettings {
    fn read(&self) -> Result<Data, String> {
        *self.reads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(self.data())
    }

    fn apply(&self, op: &Op) -> Result<Done, String> {
        self.ops.lock().unwrap_or_else(|e| e.into_inner()).push(op.clone());
        if let Some(message) = self.failure.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(message);
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        match op {
            Op::Config { key, value } => {
                let stored = schema::check(key, value)?;
                Self::set_dotted(&mut data.config, key, stored);
            }
            Op::DefaultModel { provider, model } => {
                if !data.endpoints.iter().any(|e| e.id == *provider) {
                    return Err(format!("There is no endpoint {provider}."));
                }
                data.current.provider = provider.clone();
                data.current.model = model.clone();
                for e in &mut data.endpoints {
                    e.is_current = e.id == *provider;
                }
                data.aux.main_provider = Some(provider.clone());
                data.aux.main_model = Some(model.clone());
                return Ok(Done::say("New threads use it."));
            }
            Op::SaveEndpoint(form) => save_endpoint(&mut data, form)?,
            Op::EndpointLimit { id, limit } => {
                let e = data
                    .endpoints
                    .iter_mut()
                    .find(|e| e.id == *id)
                    .ok_or_else(|| format!("There is no endpoint {id}."))?;
                e.daily_request_limit = *limit;
            }
            Op::DeleteEndpoint(id) => {
                let before = data.endpoints.len();
                data.endpoints.retain(|e| e.id != *id);
                if data.endpoints.len() == before {
                    return Err(format!("No endpoint {id}."));
                }
                let was_default = data.current.provider == *id;
                let first = data.endpoints.first().map(|e| (e.id.clone(), e.model.clone()));
                if let (true, Some((first_id, first_model))) = (was_default, first) {
                    data.endpoints[0].is_current = true;
                    data.current.provider = first_id;
                    data.current.model = first_model;
                }
            }
            Op::ActivateEndpoint(id) => {
                let e = data
                    .endpoints
                    .iter()
                    .find(|e| e.id == *id)
                    .ok_or_else(|| format!("No endpoint {id}."))?
                    .clone();
                data.current.provider = e.id.clone();
                data.current.model = e.model.clone();
                for other in &mut data.endpoints {
                    other.is_current = other.id == *id;
                }
                return Ok(Done::say(format!("New threads use {}.", e.model)));
            }
            Op::AssignAux {
                task,
                provider,
                model,
                effort,
            } => {
                if provider != "auto"
                    && !provider.is_empty()
                    && !data.endpoints.iter().any(|e| e.id == *provider)
                {
                    return Err(format!("Unknown provider {provider}"));
                }
                if provider != "auto" && !provider.is_empty() && model.trim().is_empty() {
                    return Err("Choose a model for this task".into());
                }
                let row = data
                    .aux
                    .tasks
                    .iter_mut()
                    .find(|t| t.slot == task)
                    .ok_or_else(|| format!("unknown auxiliary task: {task}"))?;
                row.provider = if provider.is_empty() { "auto".into() } else { provider.clone() };
                row.model = model.clone();
                row.effort = effort.clone();
            }
            Op::SubagentModel(pick) => {
                let pick = pick.clone().unwrap_or_default();
                for (key, value) in [
                    ("subagents.provider", pick.provider),
                    ("subagents.model", pick.model),
                    ("subagents.effort", pick.effort.unwrap_or_default()),
                ] {
                    Self::set_dotted(&mut data.config, key, value.into());
                }
            }
            Op::ResetAux => {
                for t in &mut data.aux.tasks {
                    t.provider = "auto".into();
                    t.model = String::new();
                    t.effort = None;
                }
            }
            Op::Fallbacks(chain) => {
                for (provider, model) in chain {
                    if !data.endpoints.iter().any(|e| e.id == *provider) {
                        return Err(format!(
                            "fallback entry: provider \"{provider}\" is not configured; dropped"
                        ));
                    }
                    if model.trim().is_empty() {
                        return Err("fallback entry needs a provider and a model; dropped".into());
                    }
                }
                data.fallbacks = chain
                    .iter()
                    .map(|(provider, model)| FallbackRow {
                        provider: provider.clone(),
                        model: model.clone(),
                        warning: None,
                    })
                    .collect();
            }
            Op::ModelVision {
                provider,
                model,
                vision,
            } => {
                let at = data
                    .vision
                    .iter()
                    .position(|v| v.provider == *provider && v.model == *model);
                let default = data.current.provider == *provider && data.current.model == *model;
                match at {
                    Some(at) if vision.is_none() && !default => {
                        data.vision.remove(at);
                    }
                    Some(at) => data.vision[at].set = *vision,
                    None if vision.is_some() => data.vision.push(VisionRow {
                        provider: provider.clone(),
                        model: model.clone(),
                        set: *vision,
                        listed: None,
                    }),
                    None => {}
                }
                return Ok(Done::say("Used from the next message."));
            }
            Op::ModelContext {
                provider,
                model,
                tokens,
            } => {
                // The core's bounds and text (`endpoints::set_model_context`).
                let set = match tokens.filter(|n| *n > 0) {
                    None => None,
                    Some(n) => Some(
                        athena_core::providers::valid_window(n)
                            .ok_or_else(athena_core::endpoints::window_refused_text)?,
                    ),
                };
                let at = data
                    .context
                    .iter()
                    .position(|c| c.provider == *provider && c.model == *model);
                let default = data.current.provider == *provider && data.current.model == *model;
                match at {
                    Some(at) if set.is_none() && !default => {
                        data.context.remove(at);
                    }
                    Some(at) => data.context[at].set = set,
                    None if set.is_some() => data.context.push(ContextRow {
                        provider: provider.clone(),
                        model: model.clone(),
                        set,
                        auto: None,
                    }),
                    None => {}
                }
                return Ok(Done::say("Used from the next message."));
            }
            Op::Toolset { name, enabled } => {
                let toolset = data
                    .toolsets
                    .iter_mut()
                    .find(|t| t.name == name)
                    .ok_or_else(|| format!("There is no toolset {name}."))?;
                toolset.enabled = *enabled;
                return Ok(Done::say("Applies from the next turn."));
            }
            Op::CuratorPaused(paused) => data.curator.paused = *paused,
            Op::RunCurator => {}
            Op::Unarchive(id) | Op::DeleteArchived(id) => {
                let before = data.archived.len();
                data.archived.retain(|a| a.id != *id);
                if data.archived.len() == before {
                    return Err("That thread no longer exists.".into());
                }
            }
            Op::ForgetAllowed(key) => data.allowlist.retain(|k| k != key),
            Op::ExportAll(folder) => {
                return Ok(Done::say(format!("Saved 3 threads to {}.", folder.display())));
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
            | Op::StagedAdapt { .. } => {
                return self.athena.lock().unwrap_or_else(|e| e.into_inner()).apply(op);
            }
        }
        Ok(Done::default())
    }

    fn test_endpoint(
        &self,
        id: &str,
        base_url: &str,
        api_key: Option<&str>,
    ) -> Result<Tested, String> {
        self.tests.lock().unwrap_or_else(|e| e.into_inner()).push((
            id.to_string(),
            base_url.to_string(),
            api_key.is_some_and(|k| !k.trim().is_empty()),
        ));
        let url = base_url.trim().trim_end_matches('/').to_string();
        if url.is_empty() {
            return Err("Enter the endpoint's base URL.".into());
        }
        if self
            .unreachable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&url)
        {
            return Ok(Tested {
                ok: false,
                message: "Could not reach it: connection refused".into(),
                url,
                models: 0,
            });
        }
        Ok(Tested {
            ok: true,
            message: format!("Reached {url}: 3 models."),
            url,
            models: 3,
        })
    }

    fn open_folder(&self, which: Folder) -> Result<(), String> {
        self.folders.lock().unwrap_or_else(|e| e.into_inner()).push(which);
        *self.opened.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn memory(&self) -> Result<Overview, String> {
        Ok(self.athena().memory)
    }

    fn memory_note(&self, at: &EntryRef) -> Result<String, String> {
        Ok(format!(
            "# Note\n\nThe long form of: {}\n\n- written by the fixture",
            at.text
        ))
    }

    fn skills(&self) -> Result<SkillsData, String> {
        Ok(self.athena().skills)
    }

    fn agents(&self) -> Result<AgentsPage, String> {
        let agents = self.athena().agents;
        Ok(match agents.on {
            true => agents,
            false => AgentsPage::default(),
        })
    }

    fn skill(&self, name: &str) -> Result<SkillDetail, String> {
        self.athena().detail(name)
    }

    fn skill_file(&self, name: &str, relative: &str) -> Result<String, String> {
        self.athena()
            .files
            .get(&format!("{name}/{relative}"))
            .cloned()
            .ok_or_else(|| format!("'{relative}' could not be read."))
    }

    fn staged(&self) -> Result<Vec<Staged>, String> {
        Ok(self.athena().staged)
    }

    fn learned(&self) -> Result<Learned, String> {
        Ok(self.athena().learned)
    }

    fn usage(&self) -> Result<UsageReport, String> {
        Ok(super::usage::sample())
    }

    fn check_update(&self) -> Result<UpdateCheck, String> {
        let mut update = self.update.lock().unwrap_or_else(|e| e.into_inner());
        update.calls.push("check".into());
        update.check.clone()
    }

    fn download_update(&self, _release: &UpdateRelease, progress: &UpdateProgress) -> Result<std::path::PathBuf, String> {
        let mut update = self.update.lock().unwrap_or_else(|e| e.into_inner());
        update.calls.push("download".into());
        progress.set(34_000_000, Some(34_000_000));
        update.download.clone()
    }

    fn install_update(&self, _installer: &std::path::Path) -> Result<(), String> {
        let mut update = self.update.lock().unwrap_or_else(|e| e.into_inner());
        update.calls.push("install".into());
        update.install.clone()
    }

    fn import_sources(&self) -> Vec<SourceInfo> {
        athena_core::import::sources()
    }

    fn import_usual(&self, source: &str) -> Result<Vec<PathBuf>, String> {
        let mut import = self.import();
        import.calls.push(format!("usual {source}"));
        Ok(import.usual.clone())
    }

    fn import_scan(&self, source: &str, picked: &Path) -> Result<Scan, String> {
        let mut import = self.import();
        import.calls.push(format!("scan {source} {}", picked.display()));
        import.scan.clone()
    }

    fn import_threads(
        &self,
        source: &str,
        _picked: &Path,
        ids: &[String],
        cancel: &AtomicBool,
        progress: &dyn Fn(Progress),
    ) -> Result<Outcome, String> {
        let mut import = self.import();
        import.calls.push(format!("import {source} {}", ids.join(",")));
        let mut outcome = Outcome::default();
        for (done, id) in ids.iter().enumerate() {
            progress(Progress {
                done,
                total: ids.len(),
            });
            if cancel.load(Ordering::SeqCst) {
                outcome.cancelled = true;
                break;
            }
            if import.fail.contains(id) {
                outcome
                    .failed
                    .push((id.clone(), "it has no messages".to_string()));
            } else {
                outcome.imported.push(format!("ses_{id}"));
            }
        }
        Ok(outcome)
    }
}

/// `endpoints::save`'s rules, on the fixture's list.
fn save_endpoint(data: &mut Data, form: &EndpointForm) -> Result<(), String> {
    let (name, url) = (form.name.trim(), form.base_url.trim());
    if name.is_empty() || url.is_empty() {
        return Err("An endpoint needs a name and a base URL.".into());
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("The base URL starts with http:// or https://.".into());
    }
    // The core refuses a window out of bounds before writing anything.
    let context_length = match form.context_length.filter(|n| *n > 0) {
        None => None,
        Some(n) => Some(
            athena_core::providers::valid_window(n)
                .ok_or_else(athena_core::endpoints::window_refused_text)?,
        ),
    };
    let key = form
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let existing = data
        .endpoints
        .iter()
        .position(|e| e.id == form.id && !form.id.is_empty());
    let id = match existing {
        Some(at) => data.endpoints[at].id.clone(),
        None => {
            let slug: String = name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-")
        }
    };
    let mut entry = match existing {
        Some(at) => data.endpoints[at].clone(),
        None => EndpointInfo {
            id: id.clone(),
            name: String::new(),
            base_url: String::new(),
            model: String::new(),
            models: Vec::new(),
            discover_models: true,
            context_length: None,
            daily_request_limit: None,
            has_api_key: false,
            api_key_preview: None,
            is_current: false,
            from_environment: false,
        },
    };
    entry.name = name.to_string();
    entry.base_url = url.trim_end_matches('/').to_string();
    entry.model = form.model.trim().to_string();
    entry.discover_models = form.discover_models;
    entry.context_length = context_length;
    entry.daily_request_limit = form.daily_limit.filter(|n| *n > 0);
    if let Some(key) = key {
        entry.has_api_key = true;
        entry.api_key_preview = Some(mask(key));
    }
    match existing {
        Some(at) => data.endpoints[at] = entry,
        None => data.endpoints.push(entry),
    }
    if form.make_default {
        let model = data.endpoints.iter().find(|e| e.id == id).map(|e| e.model.clone()).unwrap_or_default();
        data.current.provider = id.clone();
        data.current.model = model;
        for e in &mut data.endpoints {
            e.is_current = e.id == id;
        }
    }
    Ok(())
}
