//! The Python environment calls of [`Core`] (CP11.4): the details card's row and menu, the add
//! flow, and the activation in the agent's shell. Blocking (files, the
//! search, the store): call them off the async workers and off the UI thread.
//!
//! **Active only with the user's consent** (the user, after CP11.4): an environment is active at
//! a place when the user picked it there, else when the user added one for this project or
//! subproject (the first such, Zed's default rule without its found part). An environment Athena
//! found is only *suggested*: the row shows it as not active and nothing from it runs until the
//! user picks it. A Global one the user added is offered everywhere but is active only where it
//! is picked (Zed's default skips Global ones too: "available in all your projects" is not a
//! choice for this one). Nothing is written to `python-envs.json` but the user's own picks and
//! additions.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use super::store::Added;
use super::{Place, Scope, Search, Toolchain};
use crate::Core;

/// What the details card's Python row shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PythonRow {
    /// The thread's root looks like a Python project (or an environment is chosen for it).
    pub visible: bool,
    /// The active environment: picked, or added for this project (none: "No virtual
    /// environment", or the suggestion).
    pub active: Option<Toolchain>,
    /// With nothing active, the first environment found, shown as a suggestion (not active,
    /// nothing of it runs until it is picked).
    pub suggested: Option<Toolchain>,
    /// Why the agent's shell could not activate it, when it tried and failed.
    pub warning: Option<String>,
}

/// What the menu lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PythonMenu {
    /// The filter's placeholder.
    pub placeholder: String,
    pub root: String,
    /// The subproject relative to the root (empty: the root).
    pub subproject: String,
    /// The ones the user added, offered here, with their scope (listed first).
    pub added: Vec<(Toolchain, Scope)>,
    /// The ones found, in Zed's order.
    pub found: Vec<Toolchain>,
    pub active: Option<Toolchain>,
    /// With nothing active, the first found one (see [`PythonRow::suggested`]).
    pub suggested: Option<Toolchain>,
}

/// A path the user gave to add, resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonResolved {
    pub toolchain: Toolchain,
    /// The scope suggested for it (Zed's rule).
    pub scope: Scope,
    /// Whether the thread is in a subproject (else the Subproject scope is not offered).
    pub in_subproject: bool,
}

impl Core {
    /// What the Python search reads from now on (`None`: this process's variables and the
    /// machine's folders). Tests give a scratch home so the user's real installs are never read.
    pub fn set_python_search(&self, search: Option<Search>) {
        *self.python_search.lock().unwrap_or_else(|e| e.into_inner()) = search;
    }

    fn python_search(&self) -> Search {
        self.python_search
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(Search::from_process)
    }

    /// The thread's place; `None` for a scratch thread or a folder that is gone.
    fn python_place(&self, session: &str) -> Result<Option<Place>> {
        let record = self
            .runtime
            .store()
            .session(session)?
            .context("This thread is not in the store.")?;
        if self.is_scratch_session(session, &record.cwd) || !Path::new(&record.cwd).is_dir() {
            return Ok(None);
        }
        Ok(Some(self.place_of(session, &record.cwd)))
    }

    fn place_of(&self, session: &str, cwd: &str) -> Place {
        let projects = self.projects();
        let chosen = self
            .project_data
            .members()
            .remove(session)
            .and_then(|id| projects.iter().find(|p| p.id == id).cloned());
        let project = chosen.or_else(|| athena_store::project_for_path(&projects, cwd).cloned());
        // The store keeps folders with `/`; the search and the shells want Windows' own.
        let windows = |path: &str| PathBuf::from(path.replace('/', "\\"));
        let folders: Vec<PathBuf> = project
            .map(|p| p.folders.iter().map(|f| windows(f)).collect())
            .unwrap_or_default();
        Place::of(&windows(cwd), &folders)
    }

    /// The active environment at `place`: the user's pick, else the first one the user added
    /// for this project or subproject (not a Global one). Never a found one; nothing is searched
    /// or written.
    fn python_active(&self, place: &Place) -> Option<Toolchain> {
        self.python_envs.picked(place).or_else(|| {
            self.python_envs
                .added_at(place)
                .into_iter()
                .find(|added| added.scope != Scope::Global)
                .map(|added| added.toolchain)
        })
    }

    /// The details card's Python row for `session` (with nothing active the search runs, for the
    /// suggestion; it reads files only).
    pub fn python_row(&self, session: &str) -> Result<PythonRow> {
        let Some(place) = self.python_place(session)? else {
            return Ok(PythonRow::default());
        };
        let active = self.python_active(&place);
        // In a subproject (a `pyproject.toml` above the thread) it is one.
        if active.is_none() && place.subproject.is_empty() && !super::is_python_project(&place.root) {
            return Ok(PythonRow::default());
        }
        let suggested = match active {
            Some(_) => None,
            None => super::list(&place, &self.python_search()).into_iter().next(),
        };
        self.apply_python_to(session, active.as_ref());
        Ok(PythonRow {
            visible: true,
            active,
            suggested,
            warning: self.runtime.python_activation_error(session),
        })
    }

    /// The menu's lists for `session`.
    pub fn python_menu(&self, session: &str) -> Result<PythonMenu> {
        let place = self
            .python_place(session)?
            .context("This thread has no project folder.")?;
        let found = super::list(&place, &self.python_search());
        let added: Vec<(Toolchain, Scope)> = self
            .python_envs
            .added_at(&place)
            .into_iter()
            .map(|Added { toolchain, scope, .. }| (toolchain, scope))
            .collect();
        let active = self.python_active(&place);
        let suggested = match active {
            Some(_) => None,
            None => found.first().cloned(),
        };
        Ok(PythonMenu {
            placeholder: place.placeholder(),
            root: place.root.display().to_string(),
            subproject: place.subproject.clone(),
            added,
            found,
            active,
            suggested,
        })
    }

    /// The user's pick of `toolchain` for the thread's place (`None`: the pick is forgotten);
    /// the agent's shell activates the active one before its next command. Picking the
    /// suggested one is a pick like any other.
    pub fn python_choose(&self, session: &str, toolchain: Option<&Toolchain>) -> Result<()> {
        let place = self
            .python_place(session)?
            .context("This thread has no project folder.")?;
        self.python_envs.pick(&place, toolchain);
        self.apply_python_to(session, self.python_active(&place).as_ref());
        Ok(())
    }

    /// Resolves what the user picked to add: an interpreter or an environment folder (relative:
    /// to the thread's root). Nothing in it is run.
    pub fn python_resolve(&self, session: &str, path: &str) -> Result<PythonResolved, String> {
        let place = self
            .python_place(session)
            .map_err(|e| format!("{e:#}"))?
            .ok_or("This thread has no project folder.")?;
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            return Err("Give the path of a Python interpreter or an environment folder.".into());
        }
        let path = match Path::new(path) {
            p if p.is_absolute() => p.to_path_buf(),
            p => place.root.join(p),
        };
        let toolchain = super::resolve(&path, &self.python_search())?;
        let scope = super::suggested_scope(&place, &path);
        Ok(PythonResolved {
            toolchain,
            scope,
            in_subproject: !place.subproject.is_empty(),
        })
    }

    /// Adds a resolved environment under `name` with `scope` (Zed's add flow; it is not picked,
    /// but a Project or Subproject one is active where nothing is picked).
    pub fn python_add(
        &self,
        session: &str,
        mut toolchain: Toolchain,
        name: &str,
        scope: Scope,
    ) -> Result<Toolchain> {
        let place = self
            .python_place(session)?
            .context("This thread has no project folder.")?;
        let name = name.trim();
        anyhow::ensure!(!name.is_empty(), "The environment needs a name.");
        anyhow::ensure!(
            scope != Scope::Subproject || !place.subproject.is_empty(),
            "This thread is not in a subproject."
        );
        toolchain.name = name.to_string();
        let added = self.python_envs.add(&place, toolchain, scope).toolchain;
        self.apply_python_to(session, self.python_active(&place).as_ref());
        Ok(added)
    }

    /// Removes an added environment (the trash button), and its pick here if it was picked; the
    /// next added one for this project becomes active, else none (a found one is only
    /// suggested again).
    pub fn python_remove(&self, session: &str, toolchain: &Toolchain, scope: Scope) -> Result<bool> {
        let place = self
            .python_place(session)?
            .context("This thread has no project folder.")?;
        let removed = self.python_envs.remove(&place, toolchain, scope);
        if removed {
            self.apply_python_to(session, self.python_active(&place).as_ref());
        }
        Ok(removed)
    }

    /// At a turn's start: the thread's active environment in the agent's shell (nothing is
    /// searched here).
    pub(crate) fn apply_python(&self, record: &athena_store::SessionRecord) {
        if self.is_scratch_session(&record.id, &record.cwd) {
            return;
        }
        let place = self.place_of(&record.id, &record.cwd);
        let active = self.python_active(&place);
        let activation = active.as_ref().and_then(super::agent_activation);
        if let Err(error) = self.runtime.set_python_activation(&record.id, activation, true) {
            tracing::debug!("the Python environment was not set on {}: {error:#}", record.id);
        }
    }

    /// The environment a subagent of `session` gets in `folder` (decided 2026-12-17): the thread's
    /// at the thread's own place, else only one the user picked for that folder. An environment
    /// that was merely added for the other project is not taken along. Blocking.
    pub(crate) fn python_of_subagent(
        &self,
        session: &str,
        folder: &Path,
    ) -> Option<athena_tools::PythonActivation> {
        let record = self.runtime.store().session(session).ok().flatten()?;
        let thread = self.place_of(session, &record.cwd);
        let cwd = folder.to_string_lossy().replace('\\', "/");
        let windows = |path: &str| PathBuf::from(path.replace('/', "\\"));
        // The place a thread of its own would have there, unless the folder is in the thread's
        // own root and in no project deeper than it.
        let mut folders: Vec<PathBuf> = athena_store::project_for_path(&self.projects(), &cwd)
            .map(|p| p.folders.iter().map(|f| windows(f)).collect())
            .unwrap_or_default();
        folders.push(thread.root.clone());
        let place = Place::of(&windows(&cwd), &folders);
        let toolchain = if place == thread {
            self.python_active(&thread)
        } else {
            self.python_envs.picked(&place)
        };
        toolchain.as_ref().and_then(super::agent_activation)
    }

    /// The choice in a session's shell when it is loaded (else its next turn's start sets it:
    /// the row is read when a thread opens, which must not load the session).
    fn apply_python_to(&self, session: &str, toolchain: Option<&Toolchain>) {
        let activation = toolchain.and_then(super::agent_activation);
        if let Err(error) = self.runtime.set_python_activation(session, activation, false) {
            tracing::debug!("the Python environment was not set on {session}: {error:#}");
        }
    }
}
