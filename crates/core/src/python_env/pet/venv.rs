// Copyright (c) Microsoft Corporation.
// Licensed under the MIT License.
//
// Copied from microsoft/python-environment-tools at ecd5ad65, `crates/pet-venv/src/lib.rs` and
// `crates/pet-virtualenv/src/lib.rs`, trimmed to Windows. The version comes from `pyvenv.cfg`
// only (pet also reads the creating interpreter's headers, `from_creator_for_virtual_env`).

//! Plain virtual environments: a venv (a folder with `pyvenv.cfg`), and the more general
//! virtualenv (an interpreter beside an `activate` script). Zed lists both; uv's are claimed
//! first by [`super::uv`].

use std::path::{Path, PathBuf};

use super::pyvenv_cfg::PyVenvCfg;
use super::{Environment, Kind};

fn prefix_of(executable: &Path, prefix: Option<&Path>) -> Option<PathBuf> {
    prefix
        .map(Path::to_path_buf)
        .or_else(|| Some(executable.parent()?.parent()?.to_path_buf()))
}

/// pet's `is_venv`: a `pyvenv.cfg` beside the interpreter's folder or in the prefix.
fn is_venv(executable: &Path, prefix: Option<&Path>) -> bool {
    executable.parent().and_then(PyVenvCfg::find).is_some()
        || prefix.and_then(PyVenvCfg::find).is_some()
}

/// pet-venv's `try_from`.
pub fn try_venv(executable: &Path, prefix: Option<&Path>) -> Option<Environment> {
    if !is_venv(executable, prefix) {
        return None;
    }
    let prefix = prefix_of(executable, prefix);
    let cfg = executable
        .parent()
        .and_then(PyVenvCfg::find)
        .or_else(|| prefix.as_deref().and_then(PyVenvCfg::find));
    Some(Environment {
        kind: Some(Kind::Venv),
        name: cfg.as_ref().and_then(|cfg| cfg.prompt.clone()),
        version: cfg.and_then(|cfg| cfg.version),
        executable: Some(executable.to_path_buf()),
        prefix,
        ..Environment::default()
    })
}

/// pet-virtualenv's `is_virtualenv_dir`: an `activate` (or `activate.*`) script in the folder's
/// `Scripts` or `bin` folder (or in the folder, when it is one of those).
pub fn is_virtualenv_dir(path: &Path) -> bool {
    is_virtualenv_dir_in(path, "Scripts") || is_virtualenv_dir_in(path, "bin")
}

fn is_virtualenv_dir_in(path: &Path, bin: &str) -> bool {
    let mut path = path.to_path_buf();
    if !path.ends_with("bin") && !path.ends_with("Scripts") {
        path = path.join(bin);
    }
    if path.join("activate").exists() || path.join("activate.bat").exists() {
        return true;
    }
    std::fs::read_dir(&path).is_ok_and(|files| {
        files.filter_map(Result::ok).any(|file| {
            file.file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("activate."))
        })
    })
}

/// pet-virtualenv's `try_from`.
pub fn try_virtualenv(executable: &Path, prefix: Option<&Path>) -> Option<Environment> {
    let bin = executable.parent()?;
    if prefix.is_none() && !bin.ends_with("bin") && !bin.ends_with("Scripts") {
        return None;
    }
    if !is_virtualenv_dir(bin) {
        return None;
    }
    let version = prefix
        .and_then(PyVenvCfg::find)
        .and_then(|cfg| cfg.version);
    Some(Environment {
        kind: Some(Kind::VirtualEnv),
        executable: Some(executable.to_path_buf()),
        version,
        prefix: prefix.map(Path::to_path_buf),
        ..Environment::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_pyvenv_cfg_is_a_venv_named_by_its_prompt() {
        let dir = athena_testdir::tempdir().unwrap();
        let env = dir.path().join("env");
        std::fs::create_dir_all(env.join("Scripts")).unwrap();
        std::fs::write(env.join("Scripts").join("python.exe"), "").unwrap();
        std::fs::write(env.join("pyvenv.cfg"), "version = 3.10.0\nprompt = test-env\n").unwrap();
        let found = try_venv(&env.join("Scripts").join("python.exe"), None).unwrap();
        assert_eq!(found.kind, Some(Kind::Venv));
        assert_eq!(found.name.as_deref(), Some("test-env"));
        assert_eq!(found.version.as_deref(), Some("3.10.0"));
        assert_eq!(found.prefix.as_deref(), Some(env.as_path()));
    }

    #[test]
    fn an_activate_script_without_pyvenv_cfg_is_a_virtualenv() {
        let dir = athena_testdir::tempdir().unwrap();
        let scripts = dir.path().join("old").join("Scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("python.exe"), "").unwrap();
        assert!(try_venv(&scripts.join("python.exe"), None).is_none());
        assert!(try_virtualenv(&scripts.join("python.exe"), None).is_none());
        std::fs::write(scripts.join("activate.ps1"), "").unwrap();
        assert!(is_virtualenv_dir(&dir.path().join("old")));
        let found = try_virtualenv(&scripts.join("python.exe"), None).unwrap();
        assert_eq!(found.kind, Some(Kind::VirtualEnv));
    }
}
