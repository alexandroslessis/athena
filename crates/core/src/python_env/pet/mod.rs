// Copyright (c) Microsoft Corporation.
// Licensed under the MIT License.
//
// Adapted from microsoft/python-environment-tools at ecd5ad65: `crates/pet/src/find.rs`
// (the workspace search), `crates/pet/src/locators.rs` (the locators' order),
// `crates/pet/src/resolve.rs`, `crates/pet-core/src/python_environment.rs` and
// `crates/pet-core/src/os_environment.rs`. See vendor/SOURCES.md.

//! The Python environment search of the Python row (CP11.4): Microsoft's python-environment-tools
//! ("pet", MIT), the locators Zed runs, copied and trimmed to Windows and to the kinds this app
//! lists (uv, uv workspace, venv, virtualenv, conda). pet is not on crates.io and is not a
//! dependency (AGENTS.md rule 1).
//!
//! | Module | From pet |
//! |---|---|
//! | [`pyvenv_cfg`] | `pet-core/src/pyvenv_cfg.rs` |
//! | [`uv`] | `pet-uv/src/lib.rs` (managed `uv python install`s left out: they are global installs) |
//! | [`venv`] | `pet-venv/src/lib.rs` and `pet-virtualenv/src/lib.rs` |
//! | [`conda`] | `pet-conda/src/*.rs` (no `conda info` run, no telemetry, no cache) |
//!
//! **Nothing found here is run.** pet falls back to starting an interpreter it cannot identify
//! from its files (`ResolvedPythonEnv::from`); this copy never does: every fact comes from files
//! (`pyvenv.cfg`, `conda-meta`, `pyproject.toml`), and an interpreter none of the locators
//! knows is reported with no kind and no version. Starting a program found inside a project folder
//! would run code from that folder just because the details card was opened.
//!
//! **What is searched** is given by a [`Search`]: the environment variables and the home folder,
//! and whether the machine-wide folders (`C:\ProgramData`, `C:\`) are looked in. The app reads its
//! own process's; a test gives a scratch home and its own variables, so it never reads the user's
//! real installs.

pub mod conda;
pub mod pyvenv_cfg;
pub mod uv;
pub mod venv;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The kinds of environment Zed knows, in Zed's priority order (its `ENV_PRIORITY_LIST`, then the
/// rest). This app finds only uv, uv workspace, venv, virtualenv and conda; the others are kept so
/// the order and the labels stay Zed's when they are added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    UvWorkspace,
    Uv,
    Poetry,
    Pipenv,
    VirtualEnvWrapper,
    Venv,
    VirtualEnv,
    PyenvVirtualEnv,
    Pixi,
    Conda,
    Pyenv,
    GlobalPaths,
    Homebrew,
}

/// The tool that manages a conda environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManagerTool {
    Conda,
    Mamba,
}

/// A conda environment's manager: the program that activates it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manager {
    pub tool: ManagerTool,
    pub executable: PathBuf,
}

/// One environment, as pet reports it (its `PythonEnvironment`, without what this app never
/// reads: the architecture, the symlinks, the display name of the Windows registry).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub kind: Option<Kind>,
    /// The environment's own name: a venv's `prompt`, a conda environment's name.
    pub name: Option<String>,
    pub executable: Option<PathBuf>,
    pub version: Option<String>,
    pub prefix: Option<PathBuf>,
    pub manager: Option<Manager>,
    /// The project the environment belongs to, when the locator knows it.
    pub project: Option<PathBuf>,
    /// Why the environment cannot be used (a venv without its interpreter).
    pub error: Option<String>,
}

/// What the search may read: the environment variables, the home folder, and whether the
/// machine-wide folders are looked in (pet's `Environment`).
#[derive(Clone, Debug)]
pub struct Search {
    /// By upper-case name (Windows' variables are not case sensitive).
    vars: HashMap<String, String>,
    home: Option<PathBuf>,
    machine: bool,
}

impl Search {
    /// This process's variables and home, and the machine-wide folders: what the app searches.
    pub fn from_process() -> Self {
        let vars = std::env::vars()
            .map(|(key, value)| (key.to_uppercase(), value))
            .collect::<HashMap<_, _>>();
        let home = vars
            .get("USERPROFILE")
            .map(PathBuf::from)
            .or_else(dirs::home_dir);
        Self {
            vars,
            home,
            machine: true,
        }
    }

    /// Only `home` and `vars`, and no machine-wide folder (tests: scratch folders only).
    pub fn isolated(home: &Path, vars: &[(&str, &str)]) -> Self {
        Self {
            vars: vars
                .iter()
                .map(|(key, value)| (key.to_uppercase(), value.to_string()))
                .collect(),
            home: Some(home.to_path_buf()),
            machine: false,
        }
    }

    /// A variable's value, when it is set and not empty.
    pub fn var(&self, key: &str) -> Option<String> {
        self.vars
            .get(&key.to_uppercase())
            .filter(|value| !value.trim().is_empty())
            .cloned()
    }

    pub fn home(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    /// Whether `C:\ProgramData`, `C:\` and the like are looked in.
    pub fn machine(&self) -> bool {
        self.machine
    }

    /// The folders of `PATH`.
    pub fn path_dirs(&self) -> Vec<PathBuf> {
        self.var("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default()
    }

    /// pet's `expand_path`: a leading `~` and conda's `${USERNAME}` / `${HOME}`, from this search's
    /// variables (never the process's, so a test sees only its own).
    pub fn expand(&self, path: PathBuf) -> PathBuf {
        if path.starts_with("~")
            && let Some(home) = self.home()
            && let Ok(rest) = path.strip_prefix("~")
        {
            return home.join(rest);
        }
        let text = path.to_string_lossy();
        if text.contains("${USERNAME}") || text.contains("${HOME}") {
            let user = self.var("USERNAME").or_else(|| self.var("USER")).unwrap_or_default();
            let home = self
                .var("HOME")
                .or_else(|| self.home().map(|h| h.display().to_string()))
                .unwrap_or_default();
            return PathBuf::from(text.replace("${USERNAME}", &user).replace("${HOME}", &home));
        }
        path
    }
}

/// pet's `norm_case`, trimmed: forward slashes become backslashes and a trailing separator goes,
/// so one folder is one key. (pet also asks Windows for the folder's own casing; the paths here
/// come from the disk or from the user's own files, and comparisons go through this.)
pub fn norm_case(path: impl AsRef<Path>) -> PathBuf {
    let text = path.as_ref().to_string_lossy().replace('/', "\\");
    let trimmed = text.trim_end_matches('\\');
    // `C:\` keeps its separator.
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return PathBuf::from(format!("{trimmed}\\"));
    }
    PathBuf::from(if trimmed.is_empty() { text.as_str() } else { trimmed })
}

/// pet's `find_executable` (Windows): the interpreter of an environment folder.
pub fn find_executable(env_path: &Path) -> Option<PathBuf> {
    [
        env_path.join("Scripts").join("python.exe"),
        env_path.join("Scripts").join("python3.exe"),
        env_path.join("bin").join("python.exe"),
        env_path.join("bin").join("python3.exe"),
        env_path.join("python.exe"),
        env_path.join("python3.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// pet's `should_search_for_environments_in_path`: folders never looked in for environments.
pub fn should_search_for_environments_in_path(path: &Path) -> bool {
    const IGNORED: &[&str] = &[
        "node_modules",
        ".cargo",
        ".devcontainer",
        ".github",
        ".git",
        ".tox",
        ".nox",
        ".hypothesis",
        ".ipynb_checkpoints",
        ".eggs",
        ".coverage",
        ".cache",
        ".pyre",
        ".ptype",
        ".pytest_cache",
        ".vscode",
        "__pycache__",
        "__pypackages__",
        ".mypy_cache",
        "cython_debug",
        "env.bak",
        "venv.bak",
        "Scripts",
        "bin",
    ];
    !IGNORED.iter().any(|folder| path.ends_with(folder))
}

/// The interpreter found at `executable` (its environment folder `prefix` when known), as the
/// first locator that knows it says: conda, uv, venv, then virtualenv (pet's order, trimmed: "the
/// order of these matter", each a superset of the next).
pub fn identify(
    executable: &Path,
    prefix: Option<&Path>,
    conda: &conda::Conda,
) -> Option<Environment> {
    conda
        .try_from(executable, prefix)
        .or_else(|| uv::try_from(executable, prefix))
        .or_else(|| venv::try_venv(executable, prefix))
        .or_else(|| venv::try_virtualenv(executable, prefix))
}

/// pet's `find_and_report_envs` for Zed's `list`: the global conda search, then, in each of
/// `workspaces` (the subproject and its parents up to the project's root), uv's projects and the
/// workspace search. Reported in the order found; [`super::sort`] orders them.
pub fn find(workspaces: &[PathBuf], search: &Search) -> Vec<Environment> {
    let conda = conda::Conda::new(search);
    let mut found = conda.find();
    for workspace in workspaces {
        found.extend(uv::list_envs_in_directory(workspace));
    }
    for workspace in workspaces {
        find_in_workspace_folder(workspace, &conda, &mut found);
    }
    found
}

/// pet's `find_python_environments_in_workspace_folder_recursive`: the folder itself and its
/// usual environment folders first, then each folder directly inside it (one level, as pet).
fn find_in_workspace_folder(folder: &Path, conda: &conda::Conda, found: &mut Vec<Environment>) {
    let first = [
        folder.to_path_buf(),
        folder.join(".venv"),
        folder.join(".conda"),
        folder.join(".virtualenv"),
        folder.join("venv"),
    ];
    for path in &first {
        if let Some(executable) = find_executable(path) {
            found.extend(identify(&executable, None, conda));
        }
    }
    // An environment folder is not looked into.
    if venv::is_virtualenv_dir(folder) || conda::is_conda_env(folder) {
        return;
    }
    let Ok(reader) = std::fs::read_dir(folder) else {
        return;
    };
    for path in reader
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| should_search_for_environments_in_path(path))
        .filter(|path| !first.contains(path))
    {
        if let Some(executable) = find_executable(&path) {
            found.extend(identify(&executable, None, conda));
        }
    }
}

/// pet's `resolve_environment`, without starting the interpreter: `path` is an interpreter or an
/// environment folder; the locators say what it is. One they do not know is reported with no
/// kind (and no version: pet would run it to ask).
pub fn resolve(path: &Path, search: &Search) -> Option<Environment> {
    let (executable, prefix) = if path.is_dir() {
        (find_executable(path)?, Some(path.to_path_buf()))
    } else if path.is_file() {
        (path.to_path_buf(), None)
    } else {
        return None;
    };
    let conda = conda::Conda::new(search);
    identify(&executable, prefix.as_deref(), &conda).or_else(|| {
        Some(Environment {
            executable: Some(executable.clone()),
            prefix: executable
                .parent()
                .map(|bin| {
                    if bin.ends_with("Scripts") || bin.ends_with("bin") {
                        bin.parent().unwrap_or(bin)
                    } else {
                        bin
                    }
                })
                .map(Path::to_path_buf),
            ..Environment::default()
        })
    })
}
