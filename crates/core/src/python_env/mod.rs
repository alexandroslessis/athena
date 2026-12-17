//! The thread's Python environment (CP11.4), as Zed's Python toolchain selector has it: Zed's
//! behaviour rebuilt here (its `languages/src/python.rs` and `toolchain_selector` crates are GPL;
//! nothing of their code is copied), on Microsoft's locators copied into [`pet`] (MIT).
//!
//! - **Where**: a thread's *root* is the project folder it works in (its own folder when it is in
//!   no project); its *subproject* is the nearest folder with a `pyproject.toml` between the
//!   thread's folder and the root (Zed's manifest search), empty when that is the root.
//! - **Finding** ([`list`]): pet's search over the subproject and each folder above it up to the
//!   root, then Zed's order ([`sort`]) and names ([`toolchain_of`]).
//! - **The pick** is kept per root and subproject in `python-envs.json` ([`store`]), with the
//!   environments the user added (Zed's three scopes). Only what the user picked or added for
//!   this project is ever active; with neither, the first one found is shown as a suggestion and
//!   activated nowhere (a departure from Zed's `active_toolchain`, which activates it: the
//!   user's decision after CP11.4, [`api`]).
//! - **Activation** ([`activation_lines`]): Zed's scripts per shell. The agent's shell runs them
//!   (`athena_tools::shell_python`: its `terminal`, background processes, subagents), the
//!   terminal panel types them into each new terminal, and `run_script` gets the variables they
//!   set ([`activation_env`]).
//!
//! Discovery and resolving read files only; nothing in an environment runs until it is
//! activated (see the progress note of CP11.4, "What runs").

pub mod api;
pub mod pet;
pub mod store;

#[cfg(test)]
mod tests;

use std::cmp::{Ordering, Reverse};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use pet::{Environment, Kind, ManagerTool, Search};

/// An environment as the menu lists it (Zed's `Toolchain`): its name, its interpreter, and what
/// pet said about it (for activation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toolchain {
    pub name: String,
    /// The interpreter's path (Zed's `path`).
    pub path: String,
    pub environment: Environment,
}

impl Toolchain {
    /// One environment for the menu: the same name and interpreter (Zed compares those).
    pub fn same(&self, other: &Toolchain) -> bool {
        self.name == other.name && norm(&self.path) == norm(&other.path)
    }
}

/// Where an added environment is offered (Zed's `ToolchainScope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Subproject,
    Project,
    Global,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Subproject, Scope::Project, Scope::Global];

    /// Zed's labels.
    pub fn label(self) -> &'static str {
        match self {
            Scope::Subproject => "Subproject",
            Scope::Project => "Project",
            Scope::Global => "Global",
        }
    }

    /// Zed's descriptions.
    pub fn description(self) -> &'static str {
        match self {
            Scope::Subproject => "Available only in the subproject you're currently in.",
            Scope::Project => "Available in all locations in your current project.",
            Scope::Global => "Available in all of your projects on this machine.",
        }
    }
}

/// A thread's place: its root and subproject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub root: PathBuf,
    /// The subproject relative to the root, with `/` (empty: the root).
    pub subproject: String,
}

impl Place {
    /// The place of a thread working in `cwd`, whose project spans `folders` (none: no project).
    pub fn of(cwd: &Path, folders: &[PathBuf]) -> Self {
        let root = folders
            .iter()
            .filter(|folder| cwd.starts_with(folder) || norm_path(cwd).starts_with(norm_path(folder)))
            .max_by_key(|folder| folder.as_os_str().len())
            .cloned()
            .unwrap_or_else(|| cwd.to_path_buf());
        let subproject = cwd
            .ancestors()
            .take_while(|dir| dir.starts_with(&root))
            .find(|dir| dir.join("pyproject.toml").is_file())
            .and_then(|dir| dir.strip_prefix(&root).ok())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        Self { root, subproject }
    }

    /// The subproject's folder.
    pub fn subproject_dir(&self) -> PathBuf {
        if self.subproject.is_empty() {
            self.root.clone()
        } else {
            self.root.join(self.subproject.replace('/', "\\"))
        }
    }

    /// The folders searched: the subproject and each folder above it up to the root (Zed's
    /// `workspace_directories`).
    pub fn workspaces(&self) -> Vec<PathBuf> {
        let sub = self.subproject_dir();
        sub.ancestors()
            .take_while(|dir| dir.starts_with(&self.root))
            .map(Path::to_path_buf)
            .collect()
    }

    /// The menu's filter placeholder (Zed's, with "the project root" for its "worktree root").
    pub fn placeholder(&self) -> String {
        if self.subproject.is_empty() {
            "Select a virtual environment for the project root…".to_string()
        } else {
            format!("Select a virtual environment for `{}`…", self.subproject)
        }
    }

    /// The key of the root in the side file.
    pub fn root_key(&self) -> String {
        norm(&self.root.to_string_lossy())
    }
}

/// Whether the Python row shows for a thread whose root is `root`: Python files or a Python
/// project's files at its top, or a `.py` file anywhere in the project's listing.
pub fn is_python_project(root: &Path) -> bool {
    const MARKS: &[&str] = &[
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "Pipfile",
        "uv.lock",
        "poetry.lock",
        "environment.yml",
        ".python-version",
        ".venv",
    ];
    if MARKS.iter().any(|mark| root.join(mark).exists()) {
        return true;
    }
    let top = std::fs::read_dir(root).map(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            name.ends_with(".py") || (name.starts_with("requirements") && name.ends_with(".txt"))
        })
    });
    top.unwrap_or(false) || crate::paths::has_listed_extension(root, "py")
}

/// Zed's `ENV_PRIORITY_LIST`: the kinds in the order they are offered.
const ENV_PRIORITY_LIST: &[Kind] = &[
    Kind::UvWorkspace,
    Kind::Uv,
    Kind::Poetry,
    Kind::Pipenv,
    Kind::VirtualEnvWrapper,
    Kind::Venv,
    Kind::VirtualEnv,
    Kind::PyenvVirtualEnv,
    Kind::Pixi,
    Kind::Conda,
    Kind::Pyenv,
    Kind::GlobalPaths,
    Kind::Homebrew,
];

fn env_priority(kind: Option<Kind>) -> usize {
    match kind {
        Some(kind) => ENV_PRIORITY_LIST
            .iter()
            .position(|k| *k == kind)
            .unwrap_or(ENV_PRIORITY_LIST.len()),
        None => ENV_PRIORITY_LIST.len() + 1,
    }
}

/// Zed's kind labels.
pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Conda => "Conda",
        Kind::Pixi => "pixi",
        Kind::Homebrew => "Homebrew",
        Kind::Pyenv => "global (Pyenv)",
        Kind::GlobalPaths => "global",
        Kind::PyenvVirtualEnv => "Pyenv",
        Kind::Pipenv => "Pipenv",
        Kind::Poetry => "Poetry",
        Kind::Venv => "venv",
        Kind::VirtualEnv => "virtualenv",
        Kind::VirtualEnvWrapper => "virtualenvwrapper",
        Kind::Uv => "uv",
        Kind::UvWorkspace => "uv (Workspace)",
    }
}

fn is_global(kind: Kind) -> bool {
    matches!(kind, Kind::Homebrew | Kind::Pyenv | Kind::GlobalPaths)
}

/// The name of the environment a root's `.venv` *file* declares (virtualfish's convention, as
/// Zed reads it): its first line.
fn declared_venv(root: &Path) -> Option<String> {
    let path = root.join(".venv");
    if !path.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.lines().next().unwrap_or_default().trim().to_string())
}

/// The folder a virtual environment is in (Zed's `get_venv_parent_dir`).
fn venv_parent_dir(env: &Environment) -> Option<PathBuf> {
    if env.kind.is_some_and(is_global) {
        return None;
    }
    let venv = env
        .executable
        .as_deref()?
        .parent()?
        .parent()
        .filter(|dir| pet::venv::is_virtualenv_dir(dir))?;
    venv.parent().map(Path::to_path_buf)
}

/// How far an environment is from the thread (Zed's `SubprojectDistance`; `Reverse`: as Zed
/// orders it).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Distance {
    WithinSubproject(Reverse<usize>),
    WithinWorktree(Reverse<usize>),
    NotInWorktree,
}

fn distance(root: &Path, subproject: &str, project: Option<&Path>) -> Distance {
    let Some(rel) = project.and_then(|p| p.strip_prefix(root).ok()) else {
        return Distance::NotInWorktree;
    };
    if !subproject.is_empty()
        && let Ok(inner) = rel.strip_prefix(subproject.replace('/', "\\"))
    {
        return Distance::WithinSubproject(Reverse(inner.components().count()));
    }
    Distance::WithinWorktree(Reverse(rel.components().count()))
}

/// Zed's order: the root's `.venv` file's name first, then nearness to the subproject, the kind's
/// priority, the active conda environment (`CONDA_PREFIX`), and the interpreter's path.
pub fn sort(envs: &mut [Environment], place: &Place, search: &Search) {
    let declared = declared_venv(&place.root);
    let conda_prefix = search.var("CONDA_PREFIX");
    envs.sort_by(|lhs, rhs| {
        let venv_ordering = declared.as_ref().map_or(Ordering::Equal, |venv| {
            match (&lhs.name, &rhs.name) {
                (Some(l), Some(r)) => (r == venv).cmp(&(l == venv)),
                (Some(l), None) if l == venv => Ordering::Less,
                (None, Some(r)) if r == venv => Ordering::Greater,
                _ => Ordering::Equal,
            }
        });
        let project_ordering = || {
            let l = lhs.project.clone().or_else(|| venv_parent_dir(lhs));
            let r = rhs.project.clone().or_else(|| venv_parent_dir(rhs));
            distance(&place.root, &place.subproject, l.as_deref())
                .cmp(&distance(&place.root, &place.subproject, r.as_deref()))
        };
        let priority_ordering = || env_priority(lhs.kind).cmp(&env_priority(rhs.kind));
        let conda_ordering = || {
            if lhs.kind != Some(Kind::Conda) {
                return Ordering::Equal;
            }
            let Some(prefix) = &conda_prefix else {
                return Ordering::Equal;
            };
            let matches = |exe: &Option<PathBuf>| {
                exe.as_ref().is_some_and(|e| norm_path(e).starts_with(norm_path(Path::new(prefix))))
            };
            match (matches(&lhs.executable), matches(&rhs.executable)) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => Ordering::Equal,
            }
        };
        let exe_ordering = || lhs.executable.cmp(&rhs.executable);
        venv_ordering
            .then_with(project_ordering)
            .then_with(priority_ordering)
            .then_with(conda_ordering)
            .then_with(exe_ordering)
    });
}

/// Zed's `venv_to_toolchain`: `Python <version> (<name>; <kind>)`; none without an interpreter.
pub fn toolchain_of(environment: Environment) -> Option<Toolchain> {
    let mut name = String::from("Python");
    if let Some(version) = &environment.version {
        name.push(' ');
        name.push_str(version);
    }
    let name_and_kind = match (&environment.name, environment.kind) {
        (Some(n), Some(kind)) => Some(format!("({n}; {})", kind_label(kind))),
        (Some(n), None) => Some(format!("({n})")),
        (None, Some(kind)) => Some(format!("({})", kind_label(kind))),
        (None, None) => None,
    };
    if let Some(nk) = name_and_kind {
        name.push(' ');
        name.push_str(&nk);
    }
    let path = environment.executable.as_ref()?.to_str()?.to_string();
    Some(Toolchain {
        name,
        path,
        environment,
    })
}

/// The environments found for `place`, in Zed's order, without repeats (Zed's `dedup`: the
/// same name and interpreter one after another).
pub fn list(place: &Place, search: &Search) -> Vec<Toolchain> {
    let mut found = pet::find(&place.workspaces(), search);
    // pet reports one environment once (its reporter keys by interpreter); the searches here
    // overlap (a project's `.venv` by uv and by the folder search), so the first report wins.
    let mut seen = std::collections::HashSet::new();
    found.retain(|env| {
        env.executable
            .as_ref()
            .is_none_or(|exe| seen.insert(norm(&exe.to_string_lossy())))
    });
    sort(&mut found, place, search);
    let mut toolchains: Vec<Toolchain> = found.into_iter().filter_map(toolchain_of).collect();
    toolchains.dedup_by(|a, b| a.same(b));
    toolchains
}

/// What a user picked to add ("Add Virtual Environment"): an interpreter or an environment
/// folder, resolved without running it.
pub fn resolve(path: &Path, search: &Search) -> Result<Toolchain, String> {
    let environment = pet::resolve(path, search)
        .ok_or_else(|| format!("No Python environment was found at {}.", path.display()))?;
    toolchain_of(environment)
        .ok_or_else(|| format!("{} has no Python interpreter.", path.display()))
}

/// The scope an added environment at `path` is suggested with (Zed's): the subproject when it is
/// inside a subproject, the project when inside the root, else global.
pub fn suggested_scope(place: &Place, path: &Path) -> Scope {
    let path = norm_path(path);
    if !place.subproject.is_empty() && path.starts_with(norm_path(&place.subproject_dir())) {
        Scope::Subproject
    } else if path.starts_with(norm_path(&place.root)) {
        Scope::Project
    } else {
        Scope::Global
    }
}

/// The shells an environment is activated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
    Bash,
}

impl Shell {
    /// The shell a terminal runs, by its program's name (`pwsh.exe`, `powershell.exe`, `cmd.exe`).
    pub fn of_program(name: &str) -> Option<Shell> {
        let name = name.to_lowercase();
        if name.starts_with("pwsh") || name.starts_with("powershell") {
            Some(Shell::PowerShell)
        } else if name.starts_with("cmd") {
            Some(Shell::Cmd)
        } else if name.starts_with("bash") {
            Some(Shell::Bash)
        } else {
            None
        }
    }

    /// Zed's `try_quote`: `None` when the text cannot be passed safely.
    fn quote(self, text: &str) -> Option<String> {
        if text.chars().any(|c| c.is_control()) {
            return None;
        }
        match self {
            // PowerShell ends a single-quoted string at any of its four single quotes (', ‘, ’,
            // ‚, ‛): each is doubled, or a name like `a’; calc; ’` would run its middle.
            Shell::PowerShell => {
                let mut quoted = String::with_capacity(text.len() + 2);
                quoted.push('\'');
                for c in text.chars() {
                    if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
                        quoted.push(c);
                    }
                    quoted.push(c);
                }
                quoted.push('\'');
                Some(quoted)
            }
            Shell::Bash => Some(format!("'{}'", text.replace('\'', r"'\''"))),
            // cmd has no escape for these inside quotes.
            Shell::Cmd if text.contains(['"', '%', '!']) => None,
            Shell::Cmd => Some(format!("\"{text}\"")),
        }
    }

    /// Zed's `activate_keyword`.
    fn activate_keyword(self) -> &'static str {
        match self {
            Shell::PowerShell => ". ",
            Shell::Cmd => "",
            Shell::Bash => "source ",
        }
    }
}

/// Zed's `activation_script` for `shell`: the lines that activate the environment, none when it
/// cannot be (a conda environment without a manager or a name that cannot be quoted, a venv
/// without the shell's script).
///
/// Two departures from Zed, both for shells started without the user's profile (the agent's,
/// `-NoProfile` and `--norc`): the conda manager is called by its full path, and before
/// `activate` conda's shell hook is loaded (`conda shell.powershell hook`, `shell.bash hook`;
/// Zed relies on `conda init` having put it in the profile; it does that only for micromamba).
/// The manager is named by its file's stem (`conda.exe` is `conda`; Zed's file-name match never
/// matches on Windows and falls back to `conda`).
pub fn activation_lines(toolchain: &Toolchain, shell: Shell) -> Vec<String> {
    let env = &toolchain.environment;
    let mut lines = Vec::new();
    match env.kind {
        Some(Kind::Conda) => {
            let Some(manager) = &env.manager else {
                return lines;
            };
            let Some(name) = env.name.as_deref() else {
                return lines;
            };
            let Some(quoted_name) = shell.quote(name) else {
                return lines;
            };
            let stem = manager
                .executable
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .filter(|s| matches!(s.as_str(), "conda" | "mamba" | "micromamba"))
                .unwrap_or_else(|| "conda".into());
            let exe = manager.executable.display().to_string();
            match shell {
                Shell::PowerShell => {
                    let Some(quoted) = shell.quote(&exe) else {
                        return lines;
                    };
                    if stem == "conda" {
                        lines.push(format!(
                            "(& {quoted} 'shell.powershell' 'hook') | Out-String | Invoke-Expression"
                        ));
                    } else {
                        lines.push(format!(
                            "(& {quoted} shell hook --shell powershell) | Out-String | Invoke-Expression"
                        ));
                    }
                    lines.push(format!("{stem} activate {quoted_name}"));
                }
                Shell::Bash => {
                    let Some(quoted) = shell.quote(&exe.replace('\\', "/")) else {
                        return lines;
                    };
                    if stem == "conda" {
                        lines.push(format!("eval \"$({quoted} shell.bash hook)\""));
                    } else {
                        lines.push(format!("eval \"$({quoted} shell hook --shell bash)\""));
                    }
                    lines.push(format!("{stem} activate {quoted_name}"));
                }
                Shell::Cmd => {
                    // cmd's `conda activate` is `condabin\conda.bat` (what `conda init cmd.exe`
                    // puts on the PATH); by its path when the install has it.
                    let bat = env
                        .manager
                        .as_ref()
                        .and_then(|m| m.executable.parent()?.parent().map(|i| i.join("condabin").join("conda.bat")))
                        .filter(|bat| bat.is_file());
                    let program = match bat.and_then(|bat| shell.quote(&bat.display().to_string())) {
                        Some(bat) => format!("call {bat}"),
                        None => stem.clone(),
                    };
                    lines.push(format!("{program} activate {quoted_name}"));
                }
            }
        }
        Some(Kind::Venv | Kind::VirtualEnv | Kind::Uv | Kind::UvWorkspace | Kind::Poetry) => {
            let Some(prefix) = &env.prefix else {
                return lines;
            };
            let script = match shell {
                Shell::PowerShell => "activate.ps1",
                Shell::Cmd => "activate.bat",
                Shell::Bash => "activate",
            };
            let path = prefix.join("Scripts").join(script);
            if !path.is_file() {
                return lines;
            }
            let text = match shell {
                Shell::Bash => path.display().to_string().replace('\\', "/"),
                _ => path.display().to_string(),
            };
            if let Some(quoted) = shell.quote(&text) {
                lines.push(format!("{}{quoted}", shell.activate_keyword()));
            }
        }
        _ => {}
    }
    lines
}

/// What the agent's shell runs for `toolchain`; `None` when it cannot be activated in any.
pub fn agent_activation(toolchain: &Toolchain) -> Option<athena_tools::PythonActivation> {
    let bash = activation_lines(toolchain, Shell::Bash);
    let powershell = activation_lines(toolchain, Shell::PowerShell);
    // `run_script`'s python runs the interpreter even when no shell line can activate it.
    let interpreter = Some(PathBuf::from(&toolchain.path)).filter(|p| !p.as_os_str().is_empty());
    if bash.is_empty() && powershell.is_empty() && interpreter.is_none() {
        return None;
    }
    let (path, vars) = activation_env(toolchain);
    Some(athena_tools::PythonActivation {
        name: toolchain.name.clone(),
        bash,
        powershell,
        path,
        vars,
        interpreter,
    })
}

/// What activating `toolchain` does to the environment, without running anything of it: the
/// folders put in front of `PATH` and the variables set, as its `activate` scripts do on Windows
/// (a venv's `Scripts\activate.ps1`: `VIRTUAL_ENV`, `Scripts` first; conda's `activate`:
/// `CONDA_PREFIX`, `CONDA_DEFAULT_ENV` and its six folders first; conda's per-package
/// `activate.d` scripts are not run). For `run_script`, whose scripts start as files with no
/// activation step.
pub fn activation_env(toolchain: &Toolchain) -> (Vec<PathBuf>, Vec<(String, String)>) {
    let env = &toolchain.environment;
    let Some(prefix) = env.prefix.clone() else {
        return (Vec::new(), Vec::new());
    };
    let text = prefix.display().to_string();
    match env.kind {
        Some(Kind::Conda) => {
            let path = vec![
                prefix.clone(),
                prefix.join(r"Library\mingw-w64\bin"),
                prefix.join(r"Library\usr\bin"),
                prefix.join(r"Library\bin"),
                prefix.join("Scripts"),
                prefix.join("bin"),
            ];
            let mut vars = vec![("CONDA_PREFIX".to_string(), text)];
            if let Some(name) = &env.name {
                vars.push(("CONDA_DEFAULT_ENV".to_string(), name.clone()));
            }
            (path, vars)
        }
        Some(Kind::Venv | Kind::VirtualEnv | Kind::Uv | Kind::UvWorkspace | Kind::Poetry) => {
            (vec![prefix.join("Scripts")], vec![("VIRTUAL_ENV".to_string(), text)])
        }
        _ => (Vec::new(), Vec::new()),
    }
}

/// A path as one key: backslashes, no trailing separator, lower case (Windows' paths are not
/// case sensitive).
pub(crate) fn norm(path: &str) -> String {
    pet::norm_case(path).to_string_lossy().to_lowercase()
}

fn norm_path(path: &Path) -> PathBuf {
    PathBuf::from(norm(&path.to_string_lossy()))
}
