// Copyright (c) Microsoft Corporation.
// Licensed under the MIT License.
//
// Copied from microsoft/python-environment-tools at ecd5ad65, `crates/pet-core/src/pyvenv_cfg.rs`:
// `lazy_static` became `LazyLock`, a version that does not parse is skipped instead of panicking.

//! A virtual environment's `pyvenv.cfg`: its Python version and `prompt` (the name Zed shows).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^version\s*=\s*(\d+\.\d+\.\d+)$").expect("a fixed pattern parses")
});
static VERSION_INFO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^version_info\s*=\s*(\d+\.\d+\.\d+.*)$").expect("a fixed pattern parses")
});

const PYVENV_CONFIG_FILE: &str = "pyvenv.cfg";

#[derive(Debug)]
pub struct PyVenvCfg {
    pub version: Option<String>,
    pub prompt: Option<String>,
    pub file_path: PathBuf,
}

impl PyVenvCfg {
    /// The `pyvenv.cfg` of the environment folder `path`, or of the `Scripts` / `bin` folder
    /// `path` is.
    pub fn find(path: &Path) -> Option<Self> {
        find(path).and_then(|file| parse(&file))
    }
}

fn find(path: &Path) -> Option<PathBuf> {
    // env
    // |__ pyvenv.cfg  <--- check if this file exists
    // |__ bin or Scripts
    //     |__ python  <--- interpreterPath
    let cfg = path.join(PYVENV_CONFIG_FILE);
    if cfg.exists() {
        return Some(cfg);
    }
    if path.ends_with("Scripts") || path.ends_with("bin") {
        let cfg = path.parent()?.join(PYVENV_CONFIG_FILE);
        if cfg.exists() {
            return Some(cfg);
        }
    }
    None
}

fn parse(file: &Path) -> Option<PyVenvCfg> {
    let contents = std::fs::read_to_string(file).ok()?;
    let mut version: Option<String> = None;
    let mut prompt: Option<String> = None;
    for line in contents.lines() {
        if version.is_none() {
            if let Some(found) = parse_version(line, &VERSION) {
                version = Some(found);
                continue;
            }
            if let Some(found) = parse_version(line, &VERSION_INFO) {
                version = Some(found);
                continue;
            }
        }
        if prompt.is_none()
            && let Some(found) = parse_prompt(line)
        {
            prompt = Some(found);
        }
        if version.is_some() && prompt.is_some() {
            break;
        }
    }
    // Even without a version the file says this is a virtual environment.
    Some(PyVenvCfg {
        version,
        prompt,
        file_path: file.to_path_buf(),
    })
}

fn parse_version(line: &str, regex: &Regex) -> Option<String> {
    let version = regex.captures(line)?.get(1)?.as_str();
    let mut parts = version.split('.');
    // Major and minor must be numbers (pet panics on anything else).
    parts.next()?.parse::<u64>().ok()?;
    parts.next()?.parse::<u64>().ok()?;
    Some(version.to_string())
}

fn parse_prompt(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("prompt") {
        return None;
    }
    let eq = trimmed.find('=')?;
    let mut name = trimmed[eq + 1..].trim().to_string();
    // Leading or trailing quotes, double then single, go.
    for quote in ['"', '\''] {
        if name.starts_with(quote) {
            name = name.trim_start_matches(quote).to_string();
        }
        if name.ends_with(quote) {
            name = name.trim_end_matches(quote).to_string();
        }
    }
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    // pet's own tests of the parser, brought over.

    #[test]
    fn a_standard_version_and_a_version_info_parse() {
        assert_eq!(parse_version("version = 3.11.4", &VERSION).as_deref(), Some("3.11.4"));
        assert_eq!(
            parse_version("version_info = 3.12.0.final.0", &VERSION_INFO).as_deref(),
            Some("3.12.0.final.0")
        );
        assert_eq!(parse_version("version = 3.11", &VERSION), None);
    }

    #[test]
    fn a_prompt_loses_its_quotes() {
        assert_eq!(parse_prompt("prompt = 'my-env'").as_deref(), Some("my-env"));
        assert_eq!(parse_prompt("prompt = \"my env\"").as_deref(), Some("my env"));
        assert_eq!(parse_prompt("prompt = ").as_deref(), None);
        assert_eq!(parse_prompt("home = C:\\Python312"), None);
    }

    #[test]
    fn the_file_is_found_from_the_environment_or_its_scripts_folder() {
        let dir = athena_testdir::tempdir().unwrap();
        let env = dir.path().join(".venv");
        std::fs::create_dir_all(env.join("Scripts")).unwrap();
        std::fs::write(env.join("pyvenv.cfg"), "version = 3.10.0\nprompt = test-env\n").unwrap();
        for path in [env.clone(), env.join("Scripts")] {
            let cfg = PyVenvCfg::find(&path).unwrap();
            assert_eq!(cfg.version.as_deref(), Some("3.10.0"));
            assert_eq!(cfg.prompt.as_deref(), Some("test-env"));
        }
        assert!(PyVenvCfg::find(dir.path()).is_none());
    }
}
