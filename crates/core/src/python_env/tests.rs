//! The Python environment search, order, names, choice and activation lines (CP11.4), on fake
//! environments in test folders: `pyvenv.cfg` files, empty `python.exe`s, `conda-meta` records.
//! The search is isolated ([`Search::isolated`]: a scratch home, the test's own variables, no
//! machine-wide folder), so the user's real conda and uv installs are never read; nothing runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use athena_runtime::{ProviderConfig, RuntimeConfig};

use super::*;
use crate::Core;
use crate::sessions::NewSession;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A venv at `prefix`: `pyvenv.cfg` (uv's when `uv`), an interpreter and the activation scripts.
fn venv(prefix: &Path, version: &str, prompt: Option<&str>, uv: bool) {
    let mut cfg = String::from("home = C:\\Python\n");
    if uv {
        cfg.push_str(&format!("uv = 0.5.0\nversion_info = {version}\n"));
    } else {
        cfg.push_str(&format!("version = {version}\n"));
    }
    if let Some(prompt) = prompt {
        cfg.push_str(&format!("prompt = {prompt}\n"));
    }
    write(&prefix.join("pyvenv.cfg"), &cfg);
    for file in ["python.exe", "activate", "activate.ps1", "activate.bat"] {
        write(&prefix.join("Scripts").join(file), "");
    }
}

/// A conda install at `install` (base, Python `version`) with a manager.
fn conda_install(install: &Path, version: &str) {
    write(&install.join("condabin").join("conda.bat"), "");
    write(&install.join("Scripts").join("conda.exe"), "");
    write(&install.join("python.exe"), "");
    conda_meta(install, version, None);
    write(
        &install.join("conda-meta").join("conda-24.1.0-py312_0.json"),
        r#"{"version": "24.1.0"}"#,
    );
}

/// `conda-meta` of an environment at `prefix`: the history and Python's record.
fn conda_meta(prefix: &Path, version: &str, creation: Option<&str>) {
    let mut history = String::new();
    if let Some(line) = creation {
        history.push_str(&format!("==> 2024-01-01 <==\n# cmd: {line}\n"));
    }
    history.push_str(&format!("+defaults::python-{version}-h1234_0\n"));
    write(&prefix.join("conda-meta").join("history"), &history);
    write(
        &prefix.join("conda-meta").join(format!("python-{version}-h1234_0.json")),
        &format!(r#"{{"version": "{version}"}}"#),
    );
}

fn conda_env(prefix: &Path, version: &str, creation: Option<&str>) {
    write(&prefix.join("python.exe"), "");
    conda_meta(prefix, version, creation);
}

fn names(list: &[Toolchain]) -> Vec<&str> {
    list.iter().map(|t| t.name.as_str()).collect()
}

/// A home with no environment in it, and the project folder.
struct Folders {
    home: PathBuf,
    root: PathBuf,
    _dir: athena_testdir::TestDir,
}

fn folders() -> Folders {
    let dir = athena_testdir::tempdir().unwrap();
    let home = dir.path().join("home");
    let root = dir.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    Folders {
        home,
        root,
        _dir: dir,
    }
}

#[test]
fn a_uv_project_lists_its_venv_named_as_zed_names_it() {
    let f = folders();
    write(&f.root.join("pyproject.toml"), "[project]\nname = \"proj\"\n");
    venv(&f.root.join(".venv"), "3.12.1", Some("proj"), true);
    let place = Place::of(&f.root, &[f.root.clone()]);
    assert_eq!(place.subproject, "");
    assert_eq!(place.placeholder(), "Select a virtual environment for the project root…");
    let list = list(&place, &Search::isolated(&f.home, &[]));
    assert_eq!(names(&list), ["Python 3.12.1 (proj; uv)"]);
    assert_eq!(list[0].path, f.root.join(".venv").join("Scripts").join("python.exe").display().to_string());
    assert_eq!(list[0].environment.kind, Some(Kind::Uv));
}

#[test]
fn a_uv_workspace_member_finds_the_workspace_environment_once() {
    let f = folders();
    write(
        &f.root.join("pyproject.toml"),
        "[project]\nname = \"ws\"\n[tool.uv.workspace]\nmembers = [\"packages/*\"]\n",
    );
    venv(&f.root.join(".venv"), "3.12.1", Some("ws"), true);
    let member = f.root.join("packages").join("a");
    write(&member.join("pyproject.toml"), "[project]\nname = \"a\"\n");
    write(&member.join("a.py"), "");
    let place = Place::of(&member, &[f.root.clone()]);
    assert_eq!(place.subproject, "packages/a");
    assert_eq!(place.placeholder(), "Select a virtual environment for `packages/a`…");
    assert_eq!(place.workspaces(), [member.clone(), f.root.join("packages"), f.root.clone()]);
    let list = list(&place, &Search::isolated(&f.home, &[]));
    assert_eq!(names(&list), ["Python 3.12.1 (ws; uv (Workspace))"]);
}

#[test]
fn venvs_come_before_virtualenvs_and_conda_and_nearer_ones_first() {
    let f = folders();
    // A plain venv at the root (no prompt: named by its kind), an old virtualenv without
    // pyvenv.cfg, a conda install in the home with one environment.
    venv(&f.root.join("venv"), "3.11.4", None, false);
    let old = f.root.join("old");
    write(&old.join("Scripts").join("python.exe"), "");
    write(&old.join("Scripts").join("activate.bat"), "");
    let install = f.home.join("miniconda3");
    conda_install(&install, "3.12.2");
    conda_env(&install.join("envs").join("ds"), "3.10.4", None);
    let place = Place::of(&f.root, &[f.root.clone()]);
    let list = list(&place, &Search::isolated(&f.home, &[]));
    assert_eq!(
        names(&list),
        [
            "Python 3.11.4 (venv)",
            "Python (virtualenv)",
            // The same distance and kind: by the interpreter's path (`envs\ds\python.exe`
            // before `python.exe`), as Zed orders them.
            "Python 3.10.4 (ds; Conda)",
            "Python 3.12.2 (base; Conda)",
        ]
    );
    let ds = &list[2].environment;
    assert_eq!(ds.manager.as_ref().unwrap().executable, install.join("Scripts").join("conda.exe"));
}

#[test]
fn conda_environments_come_from_environments_txt_and_conda_prefix_goes_first() {
    let f = folders();
    let install = f.home.join("miniconda3");
    conda_install(&install, "3.12.2");
    // An environment outside the install, made with `-n ml` (named), and one made by path (not
    // named: Zed then never activates it).
    let elsewhere = f.home.join("elsewhere");
    let create = format!("{} create -n ml python=3.11", install.join("Scripts").join("conda-script.py").display());
    conda_env(&elsewhere.join("ml"), "3.11.9", Some(&create));
    let by_path = format!("{} create --prefix C:\\x\\byp python=3.9", install.join("Scripts").join("conda-script.py").display());
    conda_env(&elsewhere.join("byp"), "3.9.1", Some(&by_path));
    write(
        &f.home.join(".conda").join("environments.txt"),
        &format!("{}\n{}\n", elsewhere.join("ml").display(), elsewhere.join("byp").display()),
    );
    let place = Place::of(&f.root, &[f.root.clone()]);
    let plain = list(&place, &Search::isolated(&f.home, &[]));
    assert_eq!(
        names(&plain),
        ["Python 3.9.1 (Conda)", "Python 3.11.9 (ml; Conda)", "Python 3.12.2 (base; Conda)"]
    );
    let prefix = elsewhere.join("ml").display().to_string();
    let active = list(&place, &Search::isolated(&f.home, &[("CONDA_PREFIX", &prefix)]));
    assert_eq!(active[0].name, "Python 3.11.9 (ml; Conda)");
}

#[test]
fn the_roots_venv_file_names_the_environment_that_goes_first() {
    let f = folders();
    venv(&f.root.join("venv"), "3.11.4", Some("local"), false);
    let install = f.home.join("miniconda3");
    conda_install(&install, "3.12.2");
    conda_env(&install.join("envs").join("ds"), "3.10.4", None);
    write(&f.root.join(".venv"), "ds\n");
    let place = Place::of(&f.root, &[f.root.clone()]);
    let list = list(&place, &Search::isolated(&f.home, &[]));
    assert_eq!(list[0].name, "Python 3.10.4 (ds; Conda)");
    assert_eq!(list[1].name, "Python 3.11.4 (local; venv)");
}

#[test]
fn the_search_never_leaves_the_scratch_home() {
    // An isolated search with nothing in its home and no machine folders finds nothing, even
    // on a machine with conda installed.
    let f = folders();
    let place = Place::of(&f.root, &[f.root.clone()]);
    assert!(list(&place, &Search::isolated(&f.home, &[])).is_empty());
}

#[test]
fn activation_lines_follow_zed_per_shell() {
    let f = folders();
    venv(&f.root.join(".venv"), "3.12.1", Some("proj"), true);
    write(&f.root.join("pyproject.toml"), "[project]\nname = \"proj\"\n");
    let place = Place::of(&f.root, &[f.root.clone()]);
    let uv = list(&place, &Search::isolated(&f.home, &[])).remove(0);
    let scripts = f.root.join(".venv").join("Scripts");
    assert_eq!(
        activation_lines(&uv, Shell::PowerShell),
        [format!(". '{}'", scripts.join("activate.ps1").display())]
    );
    assert_eq!(
        activation_lines(&uv, Shell::Cmd),
        [format!("\"{}\"", scripts.join("activate.bat").display())]
    );
    assert_eq!(
        activation_lines(&uv, Shell::Bash),
        [format!("source '{}'", scripts.join("activate").display().to_string().replace('\\', "/"))]
    );

    let install = f.home.join("miniconda3");
    conda_install(&install, "3.12.2");
    conda_env(&install.join("envs").join("it's"), "3.10.4", None);
    let found = list(&Place::of(&f.home, &[]), &Search::isolated(&f.home, &[]));
    let conda = found.iter().find(|t| t.name.contains("(it's; Conda)")).unwrap();
    let exe = install.join("Scripts").join("conda.exe").display().to_string();
    assert_eq!(
        activation_lines(conda, Shell::PowerShell),
        [
            format!("(& '{exe}' 'shell.powershell' 'hook') | Out-String | Invoke-Expression"),
            "conda activate 'it''s'".to_string(),
        ]
    );
    assert_eq!(
        activation_lines(conda, Shell::Cmd),
        [format!("call \"{}\" activate \"it's\"", install.join("condabin").join("conda.bat").display())]
    );
    // A conda environment without a name, or without a manager, is never activated (Zed: never
    // `activate base` instead).
    let mut nameless = conda.clone();
    nameless.environment.name = None;
    assert!(activation_lines(&nameless, Shell::PowerShell).is_empty());
    let mut unmanaged = conda.clone();
    unmanaged.environment.manager = None;
    assert!(activation_lines(&unmanaged, Shell::PowerShell).is_empty());
    // A name cmd cannot quote.
    let mut odd = conda.clone();
    odd.environment.name = Some("100%".into());
    assert!(activation_lines(&odd, Shell::Cmd).is_empty());
    // PowerShell's other single quotes are doubled too (each ends a '...' string there), and `$`
    // and backticks stay literal inside single quotes.
    let mut curly = conda.clone();
    curly.environment.name = Some("a\u{2019}; calc; \u{2018}$x`".into());
    assert_eq!(
        activation_lines(&curly, Shell::PowerShell)[1],
        "conda activate 'a\u{2019}\u{2019}; calc; \u{2018}\u{2018}$x`'"
    );
    assert_eq!(activation_lines(&curly, Shell::Bash)[1], "conda activate 'a\u{2019}; calc; \u{2018}$x`'");
    let mut control = conda.clone();
    control.environment.name = Some("a\nb".into());
    assert!(activation_lines(&control, Shell::PowerShell).is_empty());
}

#[test]
fn resolving_reads_files_only_and_suggests_zeds_scope() {
    let f = folders();
    let member = f.root.join("svc");
    write(&member.join("pyproject.toml"), "[project]\nname = \"svc\"\n");
    venv(&member.join(".venv"), "3.12.1", None, false);
    venv(&f.root.join("tools-env"), "3.11.0", None, false);
    let outside = f.home.join("global-env");
    venv(&outside, "3.10.0", None, false);
    let search = Search::isolated(&f.home, &[]);
    let place = Place::of(&member, &[f.root.clone()]);

    let by_folder = resolve(&member.join(".venv"), &search).unwrap();
    assert_eq!(by_folder.name, "Python 3.12.1 (venv)");
    let by_exe = resolve(&member.join(".venv").join("Scripts").join("python.exe"), &search).unwrap();
    assert_eq!(by_exe.path, by_folder.path);
    assert_eq!(suggested_scope(&place, &member.join(".venv")), Scope::Subproject);
    assert_eq!(suggested_scope(&place, &f.root.join("tools-env")), Scope::Project);
    assert_eq!(suggested_scope(&place, &outside), Scope::Global);
    // An interpreter no locator knows: no kind, no version (pet would run it to ask).
    let bare = f.home.join("py").join("python.exe");
    write(&bare, "");
    assert_eq!(resolve(&bare, &search).unwrap().name, "Python");
    assert!(resolve(&f.home.join("nothing"), &search).is_err());
}

#[test]
fn the_row_shows_only_for_python_projects() {
    let f = folders();
    write(&f.root.join("src").join("deep").join("tool.py"), "");
    // Not tracked by git here: the walk finds it.
    assert!(is_python_project(&f.root));
    let other = f.home.join("rust");
    write(&other.join("Cargo.toml"), "");
    assert!(!is_python_project(&other));
    write(&other.join("requirements-dev.txt"), "");
    assert!(is_python_project(&other));
}

// --- The Core: the choice kept, the added ones by scope. ---

struct Fixture {
    core: Arc<Core>,
    folders: Folders,
    // Last: the runtime holds files in it until it drops.
    _data: athena_testdir::TestDir,
}

fn fixture() -> Fixture {
    let data = athena_testdir::tempdir().unwrap();
    let config = RuntimeConfig {
        data_dir: data.path().to_path_buf(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = Core::new(config, tokio::runtime::Handle::current()).unwrap();
    let folders = folders();
    core.set_python_search(Some(Search::isolated(&folders.home, &[])));
    Fixture {
        core,
        folders,
        _data: data,
    }
}

fn session_in(f: &Fixture, cwd: &Path) -> String {
    let (record, _) = f
        .core
        .create_session(NewSession {
            provider: ProviderConfig {
                id: "mock".into(),
                base_url: "http://127.0.0.1:1/v1".into(),
                api_key: None,
            },
            model: "mock".into(),
            cwd: cwd.to_path_buf(),
            title: None,
            seeded: Vec::new(),
            parent: None,
        })
        .unwrap();
    record.id
}

/// The user's decision after CP11.4: a found environment is only suggested. In a repository with a
/// `.venv`, nothing is active, nothing is written, the panel's terminals get no lines and a
/// turn's start hands the agent's shell nothing, until the user picks it.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_activated_without_a_pick_in_a_project_with_a_venv() {
    let f = fixture();
    let root = f.folders.root.clone();
    write(&root.join("pyproject.toml"), "[project]\nname = \"proj\"\n");
    venv(&root.join(".venv"), "3.12.1", Some("proj"), true);
    let session = session_in(&f, &root);
    let row = f.core.python_row(&session).unwrap();
    assert!(row.visible);
    assert_eq!(row.active, None);
    assert_eq!(row.suggested.as_ref().unwrap().name, "Python 3.12.1 (proj; uv)");
    let menu = f.core.python_menu(&session).unwrap();
    assert_eq!(menu.active, None);
    assert_eq!(menu.suggested.as_ref().unwrap().name, "Python 3.12.1 (proj; uv)");
    assert!(f.core.python_terminal_lines(&session, "pwsh.exe").is_empty());
    assert!(!f.core.data_dir().join("python-envs.json").exists(), "a suggestion is not written");
    // A turn's start (it loads the session) sets nothing on the agent's shell.
    let record = f.core.runtime().store().session(&session).unwrap().unwrap();
    f.core.apply_python(&record);
    assert!(f.core.runtime().python_activation(&session).is_none());

    // Picking the suggested row is a pick: active, kept, in the shell and the terminals.
    f.core.python_choose(&session, Some(&menu.found[0])).unwrap();
    let row = f.core.python_row(&session).unwrap();
    assert_eq!(row.active.as_ref().unwrap().name, "Python 3.12.1 (proj; uv)");
    assert_eq!(row.suggested, None);
    assert_eq!(f.core.runtime().python_activation(&session).unwrap().name, "Python 3.12.1 (proj; uv)");
    assert_eq!(f.core.python_terminal_lines(&session, "pwsh.exe").len(), 1);
    let again = super::store::PythonEnvs::load(f.core.data_dir());
    assert_eq!(again.picked(&Place::of(&root, &[])).unwrap().name, "Python 3.12.1 (proj; uv)");
    // Forgetting the pick: suggested again, and the shell drops it.
    f.core.python_choose(&session, None).unwrap();
    assert_eq!(f.core.python_row(&session).unwrap().active, None);
    assert!(f.core.runtime().python_activation(&session).is_none());
}

/// The first CP11.4 build wrote the default it chose itself under `chosen`: not read as a pick.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_the_first_build_chose_by_itself_is_not_a_pick() {
    let f = fixture();
    let root = f.folders.root.clone();
    venv(&root.join(".venv"), "3.12.1", None, false);
    let toolchain = super::list(&Place::of(&root, &[]), &Search::isolated(&f.folders.home, &[]))
        .into_iter()
        .next()
        .unwrap();
    let key = format!("{}|", Place::of(&root, &[]).root_key());
    let old = serde_json::json!({ "chosen": { key: toolchain }, "added": [] });
    std::fs::write(f.core.data_dir().join("python-envs.json"), old.to_string()).unwrap();
    let envs = super::store::PythonEnvs::load(f.core.data_dir());
    assert!(envs.picked(&Place::of(&root, &[])).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pick_is_kept_per_subproject_when_a_better_one_appears_later() {
    let f = fixture();
    let root = f.folders.root.clone();
    venv(&root.join("venv"), "3.11.4", None, false);
    write(&root.join("main.py"), "");
    f.core
        .create_project("proj", vec![root.display().to_string()], None)
        .unwrap();
    let session = session_in(&f, &root);
    let menu = f.core.python_menu(&session).unwrap();
    assert_eq!(menu.suggested.as_ref().unwrap().name, "Python 3.11.4 (venv)");
    f.core.python_choose(&session, Some(&menu.found[0])).unwrap();
    // A uv environment would sort first now; the pick stays.
    write(&root.join("pyproject.toml"), "[project]\nname = \"proj\"\n");
    venv(&root.join(".venv"), "3.12.1", Some("proj"), true);
    let menu = f.core.python_menu(&session).unwrap();
    assert_eq!(menu.found[0].name, "Python 3.12.1 (proj; uv)");
    assert_eq!(menu.active.unwrap().name, "Python 3.11.4 (venv)");
    // A subproject has its own pick: none there yet, only a suggestion.
    let sub = root.join("svc");
    write(&sub.join("pyproject.toml"), "[project]\nname = \"svc\"\n");
    let in_sub = session_in(&f, &sub);
    let row = f.core.python_row(&in_sub).unwrap();
    assert!(row.visible);
    assert_eq!(row.active, None);
    assert_eq!(row.suggested.unwrap().name, "Python 3.12.1 (proj; uv)");
    // Another pick replaces the first.
    f.core.python_choose(&session, Some(&menu.found[0])).unwrap();
    assert_eq!(f.core.python_row(&session).unwrap().active.unwrap().name, "Python 3.12.1 (proj; uv)");
}

#[tokio::test(flavor = "multi_thread")]
async fn added_environments_are_offered_by_scope_and_removed_with_their_pick() {
    let f = fixture();
    let root = f.folders.root.clone();
    let sub = root.join("svc");
    write(&sub.join("pyproject.toml"), "[project]\nname = \"svc\"\n");
    let other = root.join("lib");
    write(&other.join("pyproject.toml"), "[project]\nname = \"lib\"\n");
    let outside = f.folders.home.join("envs").join("shared");
    venv(&outside, "3.10.0", None, false);
    venv(&root.join("tools-env"), "3.11.0", None, false);
    venv(&sub.join("own"), "3.12.0", None, false);
    let project = f
        .core
        .create_project("proj", vec![root.display().to_string()], None)
        .unwrap();
    let in_sub = session_in(&f, &sub);
    let in_other = session_in(&f, &other);
    let _ = project;

    let shared = f.core.python_resolve(&in_sub, &outside.display().to_string()).unwrap();
    assert_eq!(shared.scope, Scope::Global);
    let tools = f.core.python_resolve(&in_sub, "tools-env").unwrap();
    assert_eq!(tools.scope, Scope::Project);
    let own = f.core.python_resolve(&in_sub, &sub.join("own").display().to_string()).unwrap();
    assert_eq!(own.scope, Scope::Subproject);
    assert!(own.in_subproject);

    // A Global one the user added is offered everywhere but active nowhere until picked.
    let shared = f.core.python_add(&in_sub, shared.toolchain, "Shared", Scope::Global).unwrap();
    assert_eq!(f.core.python_menu(&in_sub).unwrap().active, None);
    f.core.python_add(&in_sub, tools.toolchain, "Tools", Scope::Project).unwrap();
    let own = f.core.python_add(&in_sub, own.toolchain, "Svc own", Scope::Subproject).unwrap();
    assert!(f.core.python_add(&in_sub, own.clone(), " ", Scope::Global).is_err());

    let menu = f.core.python_menu(&in_sub).unwrap();
    let added: Vec<(&str, Scope)> = menu.added.iter().map(|(t, s)| (t.name.as_str(), *s)).collect();
    assert_eq!(added, [("Shared", Scope::Global), ("Tools", Scope::Project), ("Svc own", Scope::Subproject)]);
    // Added by the user for this project: active with no pick (not the global one), and in the
    // loaded shell at once.
    assert_eq!(menu.active.as_ref().unwrap().name, "Tools");
    assert_eq!(menu.suggested, None);
    let elsewhere = f.core.python_menu(&in_other).unwrap();
    let names: Vec<&str> = elsewhere.added.iter().map(|(t, _)| t.name.as_str()).collect();
    assert_eq!(names, ["Shared", "Tools"]);

    f.core.python_choose(&in_sub, Some(&own)).unwrap();
    assert!(f.core.python_remove(&in_sub, &own, Scope::Subproject).unwrap());
    // The pick went with it; the one added for the project is active again.
    assert_eq!(f.core.python_row(&in_sub).unwrap().active.unwrap().name, "Tools");
    // A picked Global one is active where picked; removed, nothing found is activated instead.
    f.core.python_choose(&in_other, Some(&shared)).unwrap();
    let tools = f.core.python_menu(&in_other).unwrap().added[1].0.clone();
    assert!(f.core.python_remove(&in_other, &tools, Scope::Project).unwrap());
    assert_eq!(f.core.python_row(&in_other).unwrap().active.unwrap().name, "Shared");
    assert!(f.core.python_remove(&in_other, &shared, Scope::Global).unwrap());
    let row = f.core.python_row(&in_other).unwrap();
    assert_eq!(row.active, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_gets_the_picked_environments_lines_for_its_shell() {
    let f = fixture();
    let root = f.folders.root.clone();
    venv(&root.join(".venv"), "3.12.1", None, false);
    let session = session_in(&f, &root);
    let row = f.core.python_row(&session).unwrap();
    assert!(row.visible);
    // Suggested only: no lines.
    assert!(f.core.python_terminal_lines(&session, "pwsh.exe").is_empty());
    f.core.python_choose(&session, row.suggested.as_ref()).unwrap();
    let lines = f.core.python_terminal_lines(&session, "pwsh.exe");
    assert_eq!(lines, [format!(". '{}'", root.join(".venv").join("Scripts").join("activate.ps1").display())]);
    assert!(f.core.python_terminal_lines(&session, "cmd.exe")[0].ends_with("activate.bat\""));
    assert!(f.core.python_terminal_lines(&session, "nu.exe").is_empty());
    f.core.python_choose(&session, None).unwrap();
    assert!(f.core.python_terminal_lines(&session, "pwsh.exe").is_empty());
}

#[test]
fn run_scripts_get_what_activation_sets() {
    let f = folders();
    let venv_dir = f.root.join(".venv");
    venv(&venv_dir, "3.12.1", None, false);
    let toolchain = super::resolve(&venv_dir, &Search::isolated(&f.home, &[])).unwrap();
    let (path, vars) = super::activation_env(&toolchain);
    assert_eq!(path, [venv_dir.join("Scripts")]);
    assert_eq!(vars, [("VIRTUAL_ENV".to_string(), venv_dir.display().to_string())]);
    // `run_script`'s python runs the environment's own interpreter.
    let activation = super::agent_activation(&toolchain).unwrap();
    assert_eq!(activation.interpreter, Some(PathBuf::from(&toolchain.path)));
}
