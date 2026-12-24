//! Settings ▸ Agents (CP11.26): agent definitions from other folders, and the choice of a
//! thread's agent. The files are read by `athena_tools::agent_files`; the runtime puts one on a
//! thread (`athena_runtime::agents`). The config record keeps the switch (`agents.use_folders`,
//! off by default), the folders the user added (`agents.folders`), the home and added ones
//! switched off (`agents.folders_off`) and the project folders switched on
//! (`agents.project_folders`): a project's agents come with its repository, so each of its folders
//! is off until the user switches it on.
//!
//! Everything here reads files: call it off the async workers.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use athena_tools::agent_files::{self, AgentDef, AgentsConfig, FolderKind, Mode};
use athena_tools::skill_folders::{self, folder_key};
use serde_json::{Value, json};

use crate::Core;
use crate::providers::Settings;
use crate::skills::folder_label;
use crate::subagent_models::{callable, configured, parse_name};

const USE_KEY: &str = "agents.use_folders";
const FOLDERS_KEY: &str = "agents.folders";
const OFF_KEY: &str = "agents.folders_off";
const PROJECTS_KEY: &str = "agents.project_folders";
/// Threads whose folders are looked at for project agents (the newest).
const THREADS_LOOKED: usize = 2_000;

/// An agent a new thread can have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentChoice {
    pub name: String,
    pub description: String,
    /// It comes with the project.
    pub project: bool,
    /// The configured model its file asks for.
    pub model: Option<(String, String)>,
    /// What its file asks for, when that is not set up here.
    pub model_missing: Option<String>,
}

/// One folder of Settings ▸ Agents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFolderRow {
    pub path: PathBuf,
    /// As the screen names it (`~\.claude\agents`).
    pub label: String,
    /// The folder the user added (it can be removed, not only switched off).
    pub added: bool,
    /// A project's, off until switched on.
    pub project: bool,
    pub on: bool,
    /// The folder is there.
    pub found: bool,
    /// The agents in it.
    pub agents: usize,
    /// How many of those an agent of the same name comes before.
    pub hidden: usize,
    /// The files left out, each with why.
    pub left_out: Vec<(String, String)>,
}

/// One agent of the folders that are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub name: String,
    pub description: String,
    /// Its folder's label.
    pub folder: String,
    pub mode: Mode,
    /// The model its file asks for, and whether it is set up here.
    pub model: Option<(String, bool)>,
    /// Which of the built-in tools it has, in words; `None`: all of them.
    pub tools: Option<String>,
    pub unknown_tools: Vec<String>,
    /// Front matter that is not used.
    pub ignored: Vec<String>,
}

/// What Settings ▸ Agents shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsPage {
    pub on: bool,
    /// The folders, the projects' first. Empty while off.
    pub folders: Vec<AgentFolderRow>,
    /// The agents of the folders that are on. Empty while off.
    pub agents: Vec<AgentRow>,
}

impl Core {
    /// The model an agent file's `model` means here: `provider/model` of a provider that can be
    /// called and has it, else a model id one of those has (written down for it, or listed by its
    /// endpoint however long the list), the default provider's first.
    pub(crate) fn agent_model(
        &self,
        settings: &Settings,
        wanted: &str,
    ) -> Option<(String, String)> {
        let named = parse_name(settings, wanted).filter(|(id, model)| {
            settings
                .provider(id)
                .is_some_and(|p| callable(p) && self.has_model(settings, p, model))
        });
        if named.is_some() {
            return named;
        }
        let default = settings.active().map(|p| p.id.as_str());
        let mut providers: Vec<_> = settings.providers.iter().filter(|p| callable(p)).collect();
        providers.sort_by_key(|p| Some(p.id.as_str()) != default);
        providers
            .into_iter()
            .find(|p| {
                configured(settings, p).iter().any(|m| m == wanted)
                    || self
                        .listed_models(&p.id, &p.base_url)
                        .iter()
                        .any(|m| m == wanted)
            })
            .map(|p| (p.id.clone(), wanted.to_string()))
    }

    /// Where the home folder's agent folders are looked for (`agent_files::user_home`); the front
    /// ends set it before [`Core::start`].
    pub fn set_agents_home(&self, home: Option<PathBuf>) {
        *self.agents_home.lock().unwrap() = home;
        self.apply_agent_config();
    }

    fn agents_home(&self) -> Option<PathBuf> {
        self.agents_home.lock().unwrap().clone()
    }

    fn agent_strings(&self, key: &str) -> Vec<String> {
        self.config()
            .value(key)
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn agents_config_now(&self) -> AgentsConfig {
        let keys = |key: &str| -> BTreeSet<String> {
            self.agent_strings(key)
                .iter()
                .map(|path| folder_key(Path::new(path)))
                .collect()
        };
        AgentsConfig {
            enabled: self.config().value(USE_KEY) == true,
            home: self.agents_home(),
            added: self
                .agent_strings(FOLDERS_KEY)
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            off: keys(OFF_KEY),
            project_on: keys(PROJECTS_KEY),
        }
    }

    /// Puts the stored switches and folders on the runtime (at startup and after a change).
    pub(crate) fn apply_agent_config(&self) {
        self.runtime.set_agents_config(self.agents_config_now());
    }

    /// The folders of the projects the app knows: the ones it was given and the ones its threads
    /// work in (not the scratch folders of threads of no folder).
    fn project_folders_known(&self) -> Vec<PathBuf> {
        let scratch = folder_key(&self.data_dir().join("scratch"));
        let mut folders: Vec<String> = self
            .projects()
            .iter()
            .flat_map(|project| project.folders.clone())
            .collect();
        folders.extend(
            self.runtime
                .store()
                .list_sessions(THREADS_LOOKED)
                .unwrap_or_default()
                .into_iter()
                .map(|session| session.cwd),
        );
        let mut seen = HashSet::new();
        folders
            .into_iter()
            .filter(|folder| !folder.trim().is_empty())
            .map(PathBuf::from)
            .filter(|folder| {
                let key = folder_key(folder);
                !key.starts_with(&format!("{scratch}/")) && seen.insert(key)
            })
            .collect()
    }

    /// What Settings ▸ Agents shows. Blocking: it reads the folders.
    pub fn agents_page(&self) -> AgentsPage {
        let config = self.agents_config_now();
        if !config.enabled {
            return AgentsPage::default();
        }
        let home = config.home.clone();
        // The projects' folders, each once, then the added and the home ones.
        let mut listed: BTreeMap<String, agent_files::AgentFolder> = BTreeMap::new();
        let mut projects = Vec::new();
        for folder in self.project_folders_known() {
            for found in agent_files::folders(&config, Some(&folder)) {
                if found.kind == FolderKind::Project {
                    let key = folder_key(&found.path);
                    if listed.insert(key.clone(), found).is_none() {
                        projects.push(key);
                    }
                }
            }
        }
        let mut all: Vec<agent_files::AgentFolder> = projects
            .into_iter()
            .filter_map(|key| listed.remove(&key))
            .collect();
        all.extend(agent_files::folders(&config, None));

        let settings = Settings::load(self.data_dir());
        let builtin = athena_tools::SessionTools::tool_names();

        let mut taken: HashSet<String> = HashSet::new();
        let mut page = AgentsPage {
            on: true,
            ..AgentsPage::default()
        };
        for folder in all {
            let found = folder.path.is_dir();
            let read = agent_files::inspect(&folder.path, folder.kind == FolderKind::Project);
            let label = folder_label(&folder.path, home.as_deref());
            let project = folder.kind == FolderKind::Project;
            let mut hidden = 0;
            if folder.on {
                for agent in &read.agents {
                    // Each project's names stand on their own; an added folder's and the home
                    // folder's shadow each other.
                    if !project && !taken.insert(agent.name.clone()) {
                        hidden += 1;
                        continue;
                    }
                    let model = agent.model.as_ref().map(|wanted| {
                        let here = self.agent_model(&settings, wanted);
                        (wanted.clone(), here.is_some())
                    });
                    page.agents.push(AgentRow {
                        name: agent.name.clone(),
                        description: agent.description.clone(),
                        folder: label.clone(),
                        mode: agent.mode,
                        model,
                        tools: agent.tools.summary(&builtin),
                        unknown_tools: agent.unknown_tools.clone(),
                        ignored: agent.ignored.clone(),
                    });
                }
            }
            page.folders.push(AgentFolderRow {
                added: folder.kind == FolderKind::Added,
                project,
                on: folder.on,
                found,
                agents: read.agents.len(),
                hidden,
                left_out: read.left_out.into_iter().map(|l| (l.file, l.why)).collect(),
                label,
                path: folder.path,
            });
        }
        page
    }

    fn save_agent_setting(&self, key: &str, value: Value) -> Result<(), String> {
        self.config().try_set_value(key, value)?;
        self.apply_agent_config();
        Ok(())
    }

    /// "Use agents from other folders".
    pub fn set_use_agent_folders(&self, on: bool) -> Result<(), String> {
        self.save_agent_setting(USE_KEY, json!(on))
    }

    /// Adds a folder of the user's choice.
    pub fn add_agent_folder(&self, path: &Path) -> Result<(), String> {
        let home = self.agents_home();
        if let Some(why) = skill_folders::refuse_folder(path, self.data_dir(), home.as_deref()) {
            return Err(why.replace("skills", "agents").replace("skill", "agent"));
        }
        let config = self.agents_config_now();
        let key = folder_key(path);
        if agent_files::folders(&config, None)
            .iter()
            .any(|f| folder_key(&f.path) == key)
        {
            return Err("That folder is already in the list.".into());
        }
        let mut list = self.agent_strings(FOLDERS_KEY);
        list.push(path.display().to_string());
        self.save_agent_setting(FOLDERS_KEY, json!(list))
    }

    /// Takes an added folder off the list (nothing on disk changes).
    pub fn remove_agent_folder(&self, path: &Path) -> Result<(), String> {
        let key = folder_key(path);
        let mut list = self.agent_strings(FOLDERS_KEY);
        let before = list.len();
        list.retain(|p| folder_key(Path::new(p)) != key);
        if list.len() == before {
            return Err("That folder is not in the list.".into());
        }
        self.save_agent_setting(FOLDERS_KEY, json!(list))
    }

    /// Switches a folder on or off. `project`: it is a project's (off until switched on).
    pub fn set_agent_folder_enabled(
        &self,
        path: &Path,
        project: bool,
        on: bool,
    ) -> Result<(), String> {
        let (key, stored) = match project {
            true => (folder_key(path), PROJECTS_KEY),
            false => (folder_key(path), OFF_KEY),
        };
        let mut list = self.agent_strings(stored);
        list.retain(|p| folder_key(Path::new(p)) != key);
        // Project folders are listed while on, the others while off.
        if on == project {
            list.push(path.display().to_string());
        }
        self.save_agent_setting(stored, json!(list))
    }

    /// The agents a new thread in `cwd` (`None`: of no folder) can have, read now.
    pub fn agent_choices(&self, cwd: Option<&Path>) -> Vec<AgentChoice> {
        let config = self.agents_config_now();
        let agents: Vec<AgentDef> = agent_files::catalog(&config, cwd)
            .into_iter()
            .filter(|agent| agent.mode.thread())
            .collect();
        if agents.is_empty() {
            return Vec::new();
        }
        let settings = Settings::load(self.data_dir());
        agents
            .into_iter()
            .map(|agent| {
                let model = agent
                    .model
                    .as_deref()
                    .and_then(|wanted| self.agent_model(&settings, wanted));
                AgentChoice {
                    model_missing: agent.model.clone().filter(|_| model.is_none()),
                    model,
                    project: agent.project,
                    description: agent.description,
                    name: agent.name,
                }
            })
            .collect()
    }

    /// The agent `name` as a new thread in `cwd` would have it.
    pub(crate) fn agent_named(&self, name: &str, cwd: Option<&Path>) -> anyhow::Result<AgentDef> {
        agent_files::catalog(&self.agents_config_now(), cwd)
            .into_iter()
            .find(|agent| agent.mode.thread() && agent.name == name)
            .ok_or_else(|| {
                anyhow::anyhow!("The agent \"{name}\" is not there any more. Choose another.")
            })
    }

    /// The agent of an open thread, for the details card: its name, description and file.
    pub fn thread_agent(&self, session: &str) -> Option<(String, String, PathBuf)> {
        let agent = self.runtime.thread_agent(session)?;
        Some((
            agent.name.clone(),
            agent.description.clone(),
            agent.path.clone(),
        ))
    }
}

#[cfg(test)]
mod tests;
