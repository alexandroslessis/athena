// Copyright (c) Microsoft Corporation.
// Licensed under the MIT License.
//
// Copied from microsoft/python-environment-tools at ecd5ad65, `crates/pet-uv/src/lib.rs`,
// trimmed to Windows. Left out: the managed installs of `uv python install` (they are global
// Python installs, which this app does not list), the locator trait and its configuration.

//! uv's environments: a venv whose `pyvenv.cfg` has a `uv = ...` line is uv's; it is a uv
//! **workspace** environment when the `pyproject.toml` beside it declares `[tool.uv.workspace]`.
//! A project folder's own `.venv` is found from its `pyproject.toml`, and a workspace member also
//! reports its workspace's environment.

use std::path::Path;

use glob::{MatchOptions, Pattern};
use serde::Deserialize;

use super::pyvenv_cfg::PyVenvCfg;
use super::{Environment, Kind, find_executable};

/// What uv writes to `pyvenv.cfg`.
struct UvVenv {
    python_version: String,
    prompt: Option<String>,
}

impl UvVenv {
    fn maybe_from_file(file: &Path) -> Option<Self> {
        let contents = std::fs::read_to_string(file).ok()?;
        let mut uv_version = None;
        let mut python_version = None;
        let mut prompt = None;
        for line in contents.lines() {
            if let Some(value) = line.trim_start().strip_prefix("uv = ") {
                uv_version = Some(value.trim_end().to_string());
            }
            if let Some(value) = line.trim_start().strip_prefix("version_info = ") {
                python_version = Some(value.trim_end().to_string());
            }
            if let Some(value) = line.trim_start().strip_prefix("prompt = ") {
                prompt = Some(value.trim_end().to_string());
            }
            if uv_version.is_some() && python_version.is_some() && prompt.is_some() {
                break;
            }
        }
        // The `uv` line marks the venv as uv's; `prompt` is optional (`uv venv` writes it only
        // with `--prompt`).
        uv_version?;
        Some(Self {
            python_version: python_version?,
            prompt,
        })
    }
}

/// pet-uv's `try_from` (without the managed installs).
pub fn try_from(executable: &Path, prefix: Option<&Path>) -> Option<Environment> {
    let cfg = executable
        .parent()
        .and_then(PyVenvCfg::find)
        .or_else(|| prefix.and_then(PyVenvCfg::find))?;
    let uv_venv = UvVenv::maybe_from_file(&cfg.file_path)?;
    let prefix = prefix
        .map(Path::to_path_buf)
        .or_else(|| executable.parent().and_then(|p| p.parent().map(Path::to_path_buf)));
    let pyproject = prefix
        .as_ref()
        .and_then(|prefix| prefix.parent())
        .and_then(parse_pyproject_toml_in);
    let kind = if pyproject
        .and_then(|pyproject| pyproject.tool)
        .and_then(|tool| tool.uv)
        .and_then(|uv| uv.workspace)
        .is_some()
    {
        Kind::UvWorkspace
    } else {
        Kind::Uv
    };
    Some(Environment {
        kind: Some(kind),
        name: uv_venv.prompt,
        executable: Some(executable.to_path_buf()),
        version: Some(uv_venv.python_version),
        prefix,
        ..Environment::default()
    })
}

/// pet-uv's `find_workspace_for_project`: the workspace `project_path` is a member of (the first
/// one found upwards, itself included), as an environment.
fn find_workspace_for_project(project_path: &Path) -> Option<Environment> {
    for candidate in project_path.ancestors() {
        let pyproject = parse_pyproject_toml_in(candidate);
        let Some(workspace) = pyproject
            .as_ref()
            .and_then(|pp| pp.tool.as_ref())
            .and_then(|tool| tool.uv.as_ref())
            .and_then(|uv| uv.workspace.as_ref())
        else {
            continue;
        };
        // The first workspace found upwards is the one: not a member of it, not of any.
        if !is_workspace_member(candidate, project_path, workspace) {
            return None;
        }
        return build_workspace_env(candidate);
    }
    None
}

/// The environment of a workspace root, when its `.venv` is uv's.
fn build_workspace_env(workspace_root: &Path) -> Option<Environment> {
    let prefix = workspace_root.join(".venv");
    let uv_venv = UvVenv::maybe_from_file(&prefix.join("pyvenv.cfg"))?;
    Some(Environment {
        kind: Some(Kind::UvWorkspace),
        name: uv_venv.prompt,
        executable: find_executable(&prefix),
        version: Some(uv_venv.python_version),
        prefix: Some(prefix),
        ..Environment::default()
    })
}

/// pet-uv's `list_envs_in_directory`: a project folder's own uv environment, and its workspace's.
pub fn list_envs_in_directory(path: &Path) -> Vec<Environment> {
    let mut envs = Vec::new();
    let Some(pyproject) = parse_pyproject_toml_in(path) else {
        return envs;
    };
    let prefix = path.join(".venv");
    let executable = find_executable(&prefix);
    let uv_venv = UvVenv::maybe_from_file(&prefix.join("pyvenv.cfg"));
    if pyproject
        .tool
        .and_then(|tool| tool.uv)
        .and_then(|uv| uv.workspace)
        .is_some()
    {
        if let Some(uv_venv) = uv_venv {
            envs.push(Environment {
                kind: Some(Kind::UvWorkspace),
                name: uv_venv.prompt,
                executable,
                version: Some(uv_venv.python_version),
                prefix: Some(prefix),
                ..Environment::default()
            });
        }
    // The workspace wins over the project when it is the same venv.
    } else if pyproject.project.is_some() {
        if let Some(uv_venv) = uv_venv {
            envs.push(Environment {
                kind: Some(Kind::Uv),
                name: uv_venv.prompt,
                executable,
                version: Some(uv_venv.python_version),
                prefix: Some(prefix),
                ..Environment::default()
            });
        }
        envs.extend(find_workspace_for_project(path));
    }
    envs
}

fn parse_pyproject_toml_in(path: &Path) -> Option<PyProjectToml> {
    let contents = std::fs::read_to_string(path.join("pyproject.toml")).ok()?;
    toml::from_str(&contents).ok()
}

/// Whether `project_path` is a member of the workspace at `workspace_root` by its `members` and
/// `exclude` globs (no `members`: every folder under the root is one).
fn is_workspace_member(workspace_root: &Path, project_path: &Path, workspace: &UvWorkspace) -> bool {
    let Ok(relative) = project_path.strip_prefix(workspace_root) else {
        return false;
    };
    if relative.as_os_str().is_empty() {
        return true;
    }
    let relative = relative.to_string_lossy().replace('\\', "/");
    let options = MatchOptions {
        require_literal_separator: true,
        ..MatchOptions::new()
    };
    let matches = |pattern: &String| {
        Pattern::new(pattern).is_ok_and(|p| p.matches_with(&relative, options))
    };
    if workspace.exclude.iter().any(matches) {
        return false;
    }
    workspace.members.is_empty() || workspace.members.iter().any(matches)
}

#[derive(Deserialize, Debug)]
struct PyProjectToml {
    project: Option<Project>,
    tool: Option<Tool>,
}

#[derive(Deserialize, Debug)]
struct Project {
    #[allow(dead_code)]
    name: Option<String>,
}

#[derive(Deserialize, Debug)]
struct Tool {
    uv: Option<ToolUv>,
}

#[derive(Deserialize, Debug)]
struct ToolUv {
    workspace: Option<UvWorkspace>,
}

#[derive(Deserialize, Debug, Default)]
struct UvWorkspace {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // pet-uv's own tests of the `pyvenv.cfg` reading and the member globs, brought over.

    fn cfg(contents: &str) -> Option<UvVenv> {
        let dir = athena_testdir::tempdir().unwrap();
        let file = dir.path().join("pyvenv.cfg");
        std::fs::write(&file, contents).unwrap();
        UvVenv::maybe_from_file(&file)
    }

    #[test]
    fn a_uv_pyvenv_cfg_needs_the_uv_line_and_the_version_but_not_the_prompt() {
        let full = cfg("home = C:\\py\nuv = 0.1.0\nversion_info = 3.11.0\nprompt = test-env").unwrap();
        assert_eq!(full.python_version, "3.11.0");
        assert_eq!(full.prompt.as_deref(), Some("test-env"));
        assert!(cfg("version_info = 3.11.0\nprompt = test-env").is_none());
        assert!(cfg("uv = 0.1.0\nprompt = test-env").is_none());
        assert!(cfg("uv = 0.1.0\nversion_info = 3.11.0").unwrap().prompt.is_none());
    }

    #[test]
    fn members_and_excludes_follow_the_globs() {
        let root = Path::new(r"C:\ws");
        let ws = UvWorkspace {
            members: vec!["packages/*".into()],
            exclude: vec!["packages/legacy".into()],
        };
        assert!(is_workspace_member(root, root, &ws));
        assert!(is_workspace_member(root, &root.join("packages").join("a"), &ws));
        assert!(!is_workspace_member(root, &root.join("packages").join("legacy"), &ws));
        assert!(!is_workspace_member(root, &root.join("packages").join("a").join("b"), &ws));
        assert!(!is_workspace_member(root, &root.join("tools"), &ws));
        assert!(!is_workspace_member(root, Path::new(r"C:\other"), &ws));
        let all = UvWorkspace::default();
        assert!(is_workspace_member(root, &root.join("anything"), &all));
    }
}
