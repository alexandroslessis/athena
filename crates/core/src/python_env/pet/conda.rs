// Copyright (c) Microsoft Corporation. All rights reserved.
// Licensed under the MIT License.
//
// Copied from microsoft/python-environment-tools at ecd5ad65, `crates/pet-conda/src/` (`lib.rs`,
// `env_variables.rs`, `environment_locations.rs`, `environments.rs`, `manager.rs`, `package.rs`,
// `conda_rc.rs`, `utils.rs`), trimmed to Windows, in one module. Left out: running `conda info`
// for environments the files do not name (`find_and_report_missing_envs`), telemetry, the
// caches, the architecture. The YAML of `.condarc` is read with `serde_yaml` (pet: `yaml-rust2`);
// `lazy_static` became `LazyLock`. Every fixed machine-wide folder is looked in only when the
// [`Search`] allows it.

//! Conda environments: a folder with a `conda-meta` folder. Found from `CONDA_PREFIX` and the
//! other conda variables, `conda` (and `mamba` / `micromamba`) on the `PATH`, the usual install
//! folders (`~/miniconda3`, `~/anaconda3`, `~/miniforge3`...), `~/.conda/environments.txt` and
//! the `envs_dirs` of every `.condarc`. Each environment's name, Python version and manager are
//! read from its files (`conda-meta/history`, the package records); nothing is run.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use super::{Environment, Kind, Manager, ManagerTool, Search, find_executable, norm_case};

// --- utils.rs ----------------------------------------------------------------------------------

/// A conda install folder (the base environment): `conda-meta` and `condabin` or `envs`, and not
/// itself inside another install's `envs`.
pub fn is_conda_install(path: &Path) -> bool {
    let looks = |p: &Path| (p.join("condabin").exists() || p.join("envs").exists()) && p.join("conda-meta").exists();
    if !looks(path) {
        return false;
    }
    // https://github.com/microsoft/vscode-python/issues/24247: a plain environment can have a
    // `condabin` or `envs` folder too; one whose grandparent is an install is not an install.
    !path.parent().and_then(Path::parent).is_some_and(looks)
}

/// A conda environment (an install's base environment is one too), and not a pixi one.
pub fn is_conda_env(path: &Path) -> bool {
    path.join("conda-meta").is_dir() && !path.join("conda-meta").join("pixi").is_file()
}

// --- env_variables.rs --------------------------------------------------------------------------

/// The variables pet-conda reads.
#[derive(Debug, Clone)]
struct EnvVariables {
    home: Option<PathBuf>,
    path_dirs: Vec<PathBuf>,
    userprofile: Option<String>,
    allusersprofile: Option<String>,
    programdata: Option<String>,
    homedrive: Option<String>,
    localappdata: Option<String>,
    systemdrive: String,
    conda_root: Option<String>,
    conda_dir: Option<String>,
    conda: Option<String>,
    conda_prefix: Option<String>,
    conda_envs_path: Option<String>,
    condarc: Option<String>,
    mambarc: Option<String>,
    anaconda_project_envs_path: Option<String>,
    project_dir: Option<String>,
    xdg_config_home: Option<String>,
    machine: bool,
}

impl EnvVariables {
    fn from(search: &Search) -> Self {
        Self {
            home: search.home(),
            path_dirs: search.path_dirs(),
            userprofile: search.var("USERPROFILE"),
            allusersprofile: search.var("ALLUSERSPROFILE"),
            programdata: search.var("PROGRAMDATA"),
            homedrive: search.var("HOMEDRIVE"),
            localappdata: search.var("LOCALAPPDATA"),
            systemdrive: search
                .var("SYSTEMDRIVE")
                .map(|d| d.trim_end_matches(':').to_string())
                .unwrap_or_else(|| "C".into()),
            conda_root: search.var("CONDA_ROOT"),
            conda_dir: search.var("CONDA_DIR"),
            conda: search.var("CONDA"),
            conda_prefix: search.var("CONDA_PREFIX"),
            conda_envs_path: search.var("CONDA_ENVS_PATH"),
            condarc: search.var("CONDARC"),
            mambarc: search.var("MAMBARC"),
            anaconda_project_envs_path: search.var("ANACONDA_PROJECT_ENVS_PATH"),
            project_dir: search.var("PROJECT_DIR"),
            xdg_config_home: search.var("XDG_CONFIG_HOME"),
            machine: search.machine(),
        }
    }
}

// --- lib.rs ------------------------------------------------------------------------------------

/// The conda locator of one search.
pub struct Conda {
    vars: EnvVariables,
    search: Search,
}

impl Conda {
    pub fn new(search: &Search) -> Self {
        Self {
            vars: EnvVariables::from(search),
            search: search.clone(),
        }
    }

    /// pet-conda's `find`: every environment the files name, with its manager.
    pub fn find(&self) -> Vec<Environment> {
        get_conda_environment_paths(&self.vars, &self.search)
            .iter()
            .filter_map(|path| self.environment_at(path))
            .collect()
    }

    /// pet-conda's `try_from`: the interpreter `executable` (its prefix when known) is a conda
    /// environment's.
    pub fn try_from(&self, executable: &Path, prefix: Option<&Path>) -> Option<Environment> {
        let prefix = match prefix {
            Some(prefix) => prefix.to_path_buf(),
            None => {
                let parent = executable.parent()?;
                if is_conda_env(parent) {
                    // A base environment on Windows: the interpreter is in the prefix itself.
                    parent.to_path_buf()
                } else if (parent.ends_with("bin") || parent.ends_with("Scripts"))
                    && parent.parent().is_some_and(is_conda_env)
                {
                    parent.parent()?.to_path_buf()
                } else {
                    return None;
                }
            }
        };
        if !is_conda_env(&prefix) {
            return None;
        }
        self.environment_at(&prefix)
    }

    fn environment_at(&self, path: &Path) -> Option<Environment> {
        let env = get_conda_environment_info(path, None)?;
        let manager = env
            .conda_dir
            .as_deref()
            .and_then(CondaManager::from)
            .map(|m| Manager {
                tool: m.tool,
                executable: m.executable,
            });
        Some(Environment {
            kind: Some(Kind::Conda),
            name: env.name,
            executable: env.executable,
            version: env.version,
            prefix: Some(env.prefix),
            manager,
            ..Environment::default()
        })
    }
}

// --- environments.rs ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CondaEnvironment {
    prefix: PathBuf,
    executable: Option<PathBuf>,
    version: Option<String>,
    conda_dir: Option<PathBuf>,
    name: Option<String>,
}

fn get_conda_environment_info(env_path: &Path, manager_dir: Option<PathBuf>) -> Option<CondaEnvironment> {
    if !is_conda_env(env_path) {
        return None;
    }
    let history = std::fs::read_to_string(env_path.join("conda-meta").join("history")).ok();
    let creation_line = history.as_deref().and_then(get_conda_creation_line);
    let conda_install_folder =
        get_conda_installation_used_to_create_conda_env_from_creation_line(env_path, creation_line.as_deref())
            .or(manager_dir)
            .filter(|dir| dir.exists());
    let executable = find_executable(env_path);
    let version = executable
        .as_ref()
        .and_then(|_| package_version(env_path, Package::Python, history.as_deref()));
    let name = get_conda_env_name(env_path, &conda_install_folder, creation_line.as_deref());
    Some(CondaEnvironment {
        prefix: env_path.into(),
        executable,
        version,
        conda_dir: conda_install_folder,
        name,
    })
}

/// The conda install that made the environment: the one it is under (`<install>\envs\<name>`),
/// else the one its `history`'s creation line ran, else itself when it is an install.
fn get_conda_installation_used_to_create_conda_env(env_path: &Path) -> Option<PathBuf> {
    let history = std::fs::read_to_string(env_path.join("conda-meta").join("history")).ok();
    let creation_line = history.as_deref().and_then(get_conda_creation_line);
    get_conda_installation_used_to_create_conda_env_from_creation_line(env_path, creation_line.as_deref())
}

fn get_conda_installation_used_to_create_conda_env_from_creation_line(
    env_path: &Path,
    creation_line: Option<&str>,
) -> Option<PathBuf> {
    if let Some(parent) = env_path.ancestors().nth(2)
        && is_conda_install(parent)
    {
        return Some(parent.to_path_buf());
    }
    if let Some(conda_dir) = creation_line.and_then(get_conda_dir_from_cmd) {
        if is_conda_install(&conda_dir) {
            return Some(conda_dir);
        }
        if let Some(parent) = conda_dir.parent()
            && is_conda_install(parent)
        {
            return Some(parent.into());
        }
    }
    is_conda_install(env_path).then(|| env_path.to_path_buf())
}

fn get_conda_creation_line(history: &str) -> Option<String> {
    history
        .lines()
        .map(str::trim)
        .find(|line| {
            let line = line.to_lowercase();
            line.starts_with("# cmd:") && line.contains(" create -")
        })
        .map(str::to_string)
}

/// The environment's name: `base` for an install, its folder's name under its install, else the
/// `-n` / `--name` it was made with when that is its folder's name; else none (it is activated by
/// path, never by a guessed name: pet's issue 329).
fn get_conda_env_name(prefix: &Path, conda_dir: &Option<PathBuf>, creation_line: Option<&str>) -> Option<String> {
    let mut name = if is_conda_install(prefix) {
        Some("base".to_string())
    } else {
        prefix.file_name().map(|name| name.to_string_lossy().to_string())
    };
    if let Some(conda_dir) = conda_dir
        && !prefix.starts_with(conda_dir)
    {
        name = get_conda_env_name_from_creation_line(prefix, creation_line);
    }
    name
}

fn get_conda_env_name_from_creation_line(prefix: &Path, creation_line: Option<&str>) -> Option<String> {
    let name = prefix.file_name()?.to_str()?.to_string();
    let line = creation_line?;
    (line.contains(&format!("-n {name}")) || line.contains(&format!("--name {name}"))).then_some(name)
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn get_conda_executable_from_cmd(cmd_line: &str) -> Option<PathBuf> {
    let start = find_ascii_case_insensitive(cmd_line, "# cmd:")? + "# cmd:".len();
    let end = find_ascii_case_insensitive(cmd_line, " create -")?;
    let executable = cmd_line.get(start..end)?.trim();
    (!executable.is_empty()).then(|| PathBuf::from(executable))
}

fn get_conda_dir_from_cmd(cmd_line: &str) -> Option<PathBuf> {
    // # cmd: <conda install directory>\Scripts\conda-script.py create -n sample
    // # cmd: C:\Users\x\miniconda3\lib\site-packages\conda\__main__.py create --yes --prefix .conda
    let conda_exe = get_conda_executable_from_cmd(cmd_line)?;
    let bin = conda_exe.parent()?;
    let folder = bin.file_name()?.to_string_lossy().to_lowercase();
    if folder == "bin" || folder == "scripts" || folder == "condabin" {
        return Some(norm_case(bin.parent()?));
    }
    let mut dir = bin.to_path_buf();
    let text = |p: &Path| p.to_string_lossy().to_string();
    if text(&dir).contains("site-packages") && text(&dir).contains("lib") {
        while text(&dir).contains("lib") && !text(&dir).ends_with("lib") {
            if !dir.pop() {
                break;
            }
        }
        if dir.ends_with("lib") {
            dir.pop();
        }
    }
    Some(norm_case(&dir))
}

// --- environment_locations.rs ------------------------------------------------------------------

fn get_conda_environment_paths(vars: &EnvVariables, search: &Search) -> Vec<PathBuf> {
    let mut env_paths: Vec<PathBuf> = [
        get_conda_envs_from_environment_txt(vars),
        get_conda_environment_paths_from_conda_rc(vars, search),
        get_conda_environment_paths_from_known_paths(vars, search),
        get_known_conda_install_locations(vars, search),
    ]
    .concat()
    .iter()
    .map(norm_case)
    .collect();
    env_paths.sort();
    env_paths.dedup();
    let mut result: Vec<PathBuf> = env_paths
        .iter()
        .filter(|f| f.exists())
        .flat_map(|path| get_environments(path, search))
        .collect();
    result.sort();
    result.dedup();
    result
}

fn get_conda_environment_paths_from_conda_rc(vars: &EnvVariables, search: &Search) -> Vec<PathBuf> {
    let mut env_dirs = vec![];
    for rc_file_dir in get_conda_rc_search_paths(vars, search) {
        if !rc_file_dir.exists() {
            continue;
        }
        if let Some(conda_rc) = Condarc::from_path(&rc_file_dir, search) {
            env_dirs.extend(conda_rc.env_dirs.into_iter().filter(|f| f.exists()));
        }
        if rc_file_dir.is_dir() {
            env_dirs.push(rc_file_dir);
        } else if let Some(dir) = rc_file_dir.parent() {
            env_dirs.push(dir.to_path_buf());
        }
    }
    env_dirs
}

fn get_conda_environment_paths_from_known_paths(vars: &EnvVariables, search: &Search) -> Vec<PathBuf> {
    let mut env_paths: Vec<PathBuf> = vec![];
    if let Some(home) = &vars.home {
        let mut known: Vec<PathBuf> = [
            ".conda/envs",
            "AppData/Local/conda/envs",
            "AppData/Local/conda/conda/envs",
            "envs",
            "my-envs",
        ]
        .into_iter()
        .map(|p| home.join(p))
        .collect();
        if vars.machine {
            known.push(PathBuf::from("C:/Anaconda/envs"));
        }
        for list in [&vars.conda_envs_path, &vars.anaconda_project_envs_path].into_iter().flatten() {
            known.extend(std::env::split_paths(list).map(|p| search.expand(p)));
        }
        if let Some(project_dir) = &vars.project_dir {
            known.push(search.expand(PathBuf::from(project_dir)));
        }
        for path in known {
            if let Ok(entries) = std::fs::read_dir(path) {
                env_paths.extend(entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()));
            }
        }
    }
    // pet adds its "known global search locations" (the `PATH`'s folders).
    env_paths.extend(vars.path_dirs.iter().cloned());
    env_paths.sort();
    env_paths.dedup();
    env_paths.into_iter().filter(|f| f.exists()).collect()
}

/// The environments of a folder: an install's base and its `envs`, an environment (and its
/// install's, when it is under one), or a folder of environments.
fn get_environments(conda_dir: &Path, search: &Search) -> Vec<PathBuf> {
    let mut envs: Vec<PathBuf> = vec![];
    let children = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| is_conda_env(p)).collect())
            .unwrap_or_default()
    };
    if is_conda_install(conda_dir) {
        envs.push(conda_dir.to_path_buf());
        envs.extend(children(&conda_dir.join("envs")));
        if let Some(conda_rc) = Condarc::from_path(conda_dir, search) {
            envs.extend(conda_rc.env_dirs);
        }
    } else if is_conda_env(conda_dir) {
        envs.push(conda_dir.to_path_buf());
        // An environment under an install's `envs`: the install's base too (pet issue 236).
        if let Some(parent) = conda_dir.parent()
            && parent.file_name().is_some_and(|n| n == "envs")
            && let Some(grandparent) = parent.parent()
            && is_conda_install(grandparent)
            && !envs.contains(&grandparent.to_path_buf())
        {
            envs.extend(get_environments(grandparent, search));
        }
    } else if conda_dir.join("envs").exists() {
        envs.extend(children(&conda_dir.join("envs")));
    } else {
        envs.extend(children(conda_dir));
    }
    envs.sort();
    envs.dedup();
    envs
}

fn get_conda_envs_from_environment_txt(vars: &EnvVariables) -> Vec<PathBuf> {
    let Some(home) = &vars.home else {
        return Vec::new();
    };
    std::fs::read_to_string(home.join(".conda").join("environments.txt"))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(norm_case)
                .filter(|line| line.exists())
                .collect()
        })
        .unwrap_or_default()
}

fn get_known_conda_install_locations(vars: &EnvVariables, search: &Search) -> Vec<PathBuf> {
    let conda_from_path = find_conda_binary(vars);
    let drive = &vars.systemdrive;
    let mut known_paths = vec![];
    let installs = ["anaconda3", "miniconda3", "miniforge3", "micromamba"];
    for root in [&vars.programdata, &vars.allusersprofile, &vars.userprofile].into_iter().flatten() {
        known_paths.extend(installs.iter().map(|i| Path::new(root).join(i)));
    }
    if vars.machine
        && let Some(home_drive) = &vars.homedrive
    {
        let home_drive = if home_drive.ends_with(':') { format!("{home_drive}\\") } else { home_drive.clone() };
        for i in ["anaconda3", "miniconda", "miniforge3", "micromamba"] {
            known_paths.push(Path::new(&home_drive).join(i));
        }
    }
    for value in [&vars.conda_root, &vars.conda_prefix, &vars.conda_dir, &vars.conda].into_iter().flatten() {
        known_paths.push(search.expand(PathBuf::from(value)));
    }
    let app_data = vars.localappdata.clone().map(PathBuf::from);
    if let Some(home) = vars.home.clone() {
        let mut prefixes = vec![home.clone(), home.join(".conda"), home.join(".local")];
        prefixes.extend(app_data.clone());
        if vars.machine {
            prefixes.extend([
                PathBuf::from("C:\\ProgramData"),
                PathBuf::from(format!("{drive}:\\ProgramData")),
                PathBuf::from("C:\\"),
                PathBuf::from(format!("{drive}:\\")),
            ]);
        }
        for prefix in prefixes {
            for i in ["anaconda", "anaconda3", "miniconda", "miniconda3", "miniforge3", "micromamba"] {
                known_paths.push(prefix.join(i));
            }
        }
        if vars.machine {
            known_paths.push(PathBuf::from("C:\\ProgramData\\conda\\conda"));
            known_paths.push(PathBuf::from(format!("{drive}:\\ProgramData\\conda\\conda")));
        }
        known_paths.push(home.join(".conda"));
        known_paths.push(home.join(".local"));
        if let Some(app_data) = &app_data {
            known_paths.push(app_data.join("conda").join("conda"));
        }
        known_paths.push(home.join("AppData").join("Local").join("conda").join("conda"));
    }
    known_paths.extend(get_conda_dir_from_exe(&conda_from_path));
    known_paths.extend(get_conda_dir_from_exe(&find_mamba_binary(vars)));
    let mut known_paths: Vec<PathBuf> = known_paths.into_iter().filter(|p| p.exists()).map(norm_case).collect();
    known_paths.sort();
    known_paths.dedup();
    known_paths
}

/// The install a `conda` / `mamba` program belongs to (it is in the install or its `Scripts`).
fn get_conda_dir_from_exe(conda_executable: &Option<PathBuf>) -> Option<PathBuf> {
    let exe = conda_executable.as_ref()?;
    let dir = if exe.is_file() { exe.parent()?.to_path_buf() } else { exe.clone() };
    if is_conda_env(&dir) {
        return Some(dir);
    }
    dir.parent().filter(|p| is_conda_env(p)).map(Path::to_path_buf)
}

// --- manager.rs --------------------------------------------------------------------------------

const CONDA_NAMES: &[&str] = &["conda.exe", "conda.bat"];
const MAMBA_NAMES: &[&str] = &["mamba.exe", "mamba.bat", "micromamba.exe", "micromamba.bat"];

fn in_bin(path: &Path, names: &[&str]) -> Option<PathBuf> {
    ["Scripts", "bin"]
        .iter()
        .flat_map(|bin| names.iter().map(move |name| path.join(bin).join(name)))
        .find(|exe| exe.exists())
}

fn on_path(vars: &EnvVariables, names: &[&str]) -> Option<PathBuf> {
    vars.path_dirs
        .iter()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|exe| exe.is_file() || exe.is_symlink())
}

/// `conda` on the `PATH`.
fn find_conda_binary(vars: &EnvVariables) -> Option<PathBuf> {
    on_path(vars, CONDA_NAMES)
}

/// `mamba` or `micromamba` on the `PATH`.
fn find_mamba_binary(vars: &EnvVariables) -> Option<PathBuf> {
    on_path(vars, MAMBA_NAMES)
}

#[derive(Debug, Clone)]
struct CondaManager {
    executable: PathBuf,
    tool: ManagerTool,
}

impl CondaManager {
    /// The manager of the environment at `path` (pet-conda's `CondaManager::from`).
    fn from(path: &Path) -> Option<CondaManager> {
        if !is_conda_env(path) {
            return None;
        }
        if let Some(parent) = path.ancestors().nth(2)
            && is_conda_install(parent)
            && let Some(manager) = get_conda_manager(parent).or_else(|| get_mamba_manager(parent))
        {
            return Some(manager);
        }
        if let Some(install) = get_conda_installation_used_to_create_conda_env(path) {
            return get_conda_manager(&install).or_else(|| get_mamba_manager(&install));
        }
        // An environment in `.conda\envs` is never an install.
        if path.parent().is_some_and(|p| p.ends_with(".conda/envs") || p.ends_with(".conda\\envs")) {
            return None;
        }
        get_conda_manager(path).or_else(|| get_mamba_manager(path))
    }
}

fn get_conda_manager(path: &Path) -> Option<CondaManager> {
    let executable = in_bin(path, CONDA_NAMES)?;
    // pet requires the install's `conda` package record (its version).
    package_version(path, Package::Conda, None)?;
    Some(CondaManager {
        executable,
        tool: ManagerTool::Conda,
    })
}

fn get_mamba_manager(path: &Path) -> Option<CondaManager> {
    Some(CondaManager {
        executable: in_bin(path, MAMBA_NAMES)?,
        tool: ManagerTool::Mamba,
    })
}

// --- package.rs --------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Package {
    Conda,
    Python,
}

impl Package {
    fn name(self) -> &'static str {
        match self {
            Package::Conda => "conda",
            Package::Python => "python",
        }
    }
}

// python-3.12.2-hdf0ec26_0_cpython.json, conda-23.1.0-py310hca03da5_0.json
static PYTHON_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^python-([\d+\.*]*)-.*.json$").expect("a fixed pattern parses"));
static CONDA_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^conda-([\d+\.*]*)-.*.json$").expect("a fixed pattern parses"));
// +defaults::python-3.10.9-hc0d8a6c_1, +conda-forge/osx-arm64::python-3.12.2-hdf0ec26_0_cpython
static PYTHON_VERSION_IN_HISTORY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r".*python-([\d+\.*]*)-(.*)").expect("a fixed pattern parses"));
static CONDA_VERSION_IN_HISTORY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r".*conda-([\d+\.*]*)-(.*)").expect("a fixed pattern parses"));

#[derive(Deserialize)]
struct PackageRecord {
    version: Option<String>,
}

/// A package's version in the environment: the last install of it in `history`, read from its
/// record, else the first record of it in `conda-meta`.
fn package_version(path: &Path, package: Package, history: Option<&str>) -> Option<String> {
    let history = match history {
        Some(history) => Some(history.to_string()),
        None => std::fs::read_to_string(path.join("conda-meta").join("history")).ok(),
    };
    history
        .and_then(|history| version_from_history(path, package, &history))
        .or_else(|| version_from_records(path, package))
}

fn version_from_history(path: &Path, package: Package, history: &str) -> Option<String> {
    let entry = format!(":{}-", package.name());
    // The last `+` entry is the installed one (an upgrade removes the old one with `-`).
    let line = history.lines().rfind(|line| line.starts_with('+') && line.contains(&entry))?;
    let regex = match package {
        Package::Conda => &CONDA_VERSION_IN_HISTORY,
        Package::Python => &PYTHON_VERSION_IN_HISTORY,
    };
    let captures = regex.captures(line)?;
    let file = format!("{}-{}-{}.json", package.name(), captures.get(1)?.as_str(), captures.get(2)?.as_str());
    let record: PackageRecord =
        serde_json::from_str(&std::fs::read_to_string(path.join("conda-meta").join(file)).ok()?).ok()?;
    record.version
}

fn version_from_records(path: &Path, package: Package) -> Option<String> {
    let regex = match package {
        Package::Conda => &CONDA_VERSION,
        Package::Python => &PYTHON_VERSION,
    };
    let prefix = format!("{}-", package.name());
    std::fs::read_dir(path.join("conda-meta")).ok()?.filter_map(Result::ok).find_map(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(&prefix) || !name.ends_with(".json") {
            return None;
        }
        regex.captures(&name)?.get(1).map(|v| v.as_str().to_string())
    })
}

// --- conda_rc.rs -------------------------------------------------------------------------------

struct Condarc {
    env_dirs: Vec<PathBuf>,
}

impl Condarc {
    fn from_path(path: &Path, search: &Search) -> Option<Condarc> {
        get_conda_conda_rc_from_path(path, search)
    }
}

/// Where conda reads `.condarc` from (conda's `SEARCH_PATH`, Windows' part).
fn get_conda_rc_search_paths(vars: &EnvVariables, search: &Search) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = vec![];
    if vars.machine {
        let drive = &vars.systemdrive;
        for root in ["C:".to_string(), format!("{drive}:")] {
            for dir in ["conda", "miniconda", "miniconda3"] {
                for file in [".condarc", "condarc", "condarc.d"] {
                    paths.push(PathBuf::from(format!("{root}\\ProgramData\\{dir}\\{file}")));
                }
            }
            paths.push(PathBuf::from(format!("{root}\\ProgramData\\conda\\.mambarc")));
        }
    }
    let mut under = |dir: PathBuf, files: &[&str]| paths.extend(files.iter().map(|f| dir.join(f)));
    if let Some(root) = &vars.conda_root {
        under(search.expand(PathBuf::from(root)), &[".condarc", "condarc", ".condarc.d", ".mambarc"]);
    }
    if let Some(xdg) = &vars.xdg_config_home {
        under(PathBuf::from(xdg), &[".condarc", "condarc", ".condarc.d", ".mambarc"]);
    }
    if let Some(home) = &vars.home {
        under(home.join(".config").join("conda"), &[".condarc", "condarc", "condarc.d"]);
        under(home.join(".conda"), &[".condarc", "condarc", "condarc.d"]);
        under(home.clone(), &[".condarc", "condarc", "condarc.d", ".mambarc"]);
    }
    if let Some(prefix) = &vars.conda_prefix {
        under(search.expand(PathBuf::from(prefix)), &[".condarc", "condarc", ".condarc.d", ".mamabarc"]);
    }
    if let Some(dir) = &vars.conda_dir {
        under(search.expand(PathBuf::from(dir)), &[".condarc", "condarc", ".condarc.d"]);
    }
    for file in [&vars.condarc, &vars.mambarc].into_iter().flatten() {
        paths.push(search.expand(PathBuf::from(file)));
    }
    paths.sort();
    paths.dedup();
    paths
}

const POSSIBLE_CONDA_RC_FILES: &[&str] = &[".condarc", "condarc", ".condarc.d"];
const SUPPORTED_EXTENSIONS: &[&str] = &["yaml", "yml"];

fn get_conda_conda_rc_from_path(conda_rc: &Path, search: &Search) -> Option<Condarc> {
    let mut env_dirs = vec![];
    let mut any = false;
    if conda_rc.is_file() {
        env_dirs.extend(parse_conda_rc(conda_rc, search));
        any = true;
    } else if conda_rc.is_dir()
        && let Ok(reader) = std::fs::read_dir(conda_rc)
    {
        for path in reader.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if POSSIBLE_CONDA_RC_FILES.contains(&name.as_str())
                || SUPPORTED_EXTENSIONS.contains(&extension.as_str())
                || name.contains("condarc")
            {
                env_dirs.extend(parse_conda_rc(&path, search));
                any = true;
            }
        }
    }
    any.then_some(Condarc { env_dirs })
}

/// The `envs_dirs` and `envs_path` of one `.condarc`.
fn parse_conda_rc(conda_rc: &Path, search: &Search) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(conda_rc) else {
        return Vec::new();
    };
    let Ok(doc) = serde_yaml::from_str::<serde_yaml::Value>(&text) else {
        return Vec::new();
    };
    ["envs_dirs", "envs_path"]
        .iter()
        .filter_map(|key| doc.get(key).and_then(|v| v.as_sequence()))
        .flatten()
        .filter_map(|item| item.as_str())
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| search.expand(PathBuf::from(item)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // pet-conda's own tests that hold on Windows, brought over.

    #[test]
    fn the_install_folder_is_read_from_the_creation_line() {
        let line = "# cmd: C:\\Users\\donja\\miniconda3\\lib\\site-packages\\conda\\__main__.py create --yes --prefix .conda python=3.9";
        assert_eq!(get_conda_dir_from_cmd(line).unwrap(), PathBuf::from("C:\\Users\\donja\\miniconda3"));
        let line = "# cmd: C:\\Users\\donja\\miniconda3\\Scripts\\conda-script.py create -n samlpe1";
        assert_eq!(get_conda_dir_from_cmd(line).unwrap(), PathBuf::from("C:\\Users\\donja\\miniconda3"));
        let line = "# CMD: C:\\Users\\İpek\\miniconda3\\Scripts\\conda CREATE -n sample";
        assert_eq!(
            get_conda_executable_from_cmd(line),
            Some(PathBuf::from("C:\\Users\\İpek\\miniconda3\\Scripts\\conda"))
        );
    }

    #[test]
    fn an_external_environment_is_named_only_when_made_with_that_name() {
        let other = Some(PathBuf::from("C:\\some\\other\\conda"));
        let env = Path::new("C:\\elsewhere\\myenv");
        let by_name = "# cmd: C:\\c\\Scripts\\conda create -n myenv python=3.12";
        let by_path = "# cmd: C:\\c\\Scripts\\conda create --yes --prefix .conda python=3.12";
        let renamed = "# cmd: C:\\c\\Scripts\\conda create -n original_name python=3.12";
        assert_eq!(get_conda_env_name(env, &other, Some(by_name)).as_deref(), Some("myenv"));
        assert_eq!(get_conda_env_name(env, &other, Some(by_path)), None);
        assert_eq!(get_conda_env_name(env, &other, Some(renamed)), None);
        assert_eq!(get_conda_env_name(env, &other, None), None);
        // Under its install: the folder's name.
        let install = PathBuf::from("C:\\miniconda3");
        let under = install.join("envs").join("myenv");
        assert_eq!(get_conda_env_name(&under, &Some(install), None).as_deref(), Some("myenv"));
    }

    #[test]
    fn the_python_version_is_the_last_install_in_history() {
        let dir = athena_testdir::tempdir().unwrap();
        let meta = dir.path().join("conda-meta");
        std::fs::create_dir_all(&meta).unwrap();
        std::fs::write(meta.join("python-3.9.21-h789abc_0.json"), r#"{"version": "3.9.21"}"#).unwrap();
        let history = "+defaults::python-3.9.18-h123456_0\n-defaults::python-3.9.18-h123456_0\n+defaults::python-3.9.21-h789abc_0\n";
        assert_eq!(package_version(dir.path(), Package::Python, Some(history)).as_deref(), Some("3.9.21"));
        // No history: the record's file name.
        assert_eq!(package_version(dir.path(), Package::Python, None).as_deref(), Some("3.9.21"));
    }

    #[test]
    fn a_condarc_names_its_envs_dirs() {
        let dir = athena_testdir::tempdir().unwrap();
        let rc = dir.path().join(".condarc");
        std::fs::write(&rc, "envs_dirs:\n  - ~/my-envs\n  - D:\\conda-envs\nenvs_path: []\n").unwrap();
        let search = Search::isolated(dir.path(), &[]);
        assert_eq!(
            parse_conda_rc(&rc, &search),
            vec![dir.path().join("my-envs"), PathBuf::from("D:\\conda-envs")]
        );
    }
}
