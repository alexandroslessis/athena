//! `config.json` (the endpoints, the default model, the side jobs' models, the models' context
//! windows) as its writers edit it: read as a JSON object so the keys this version does not know
//! are kept, changed, and written back whole.
//!
//! Three things every writer gets from here, and the reason for each:
//! - one lock for the read-change-write ([`lock`]): Settings ▸ Providers, Settings ▸ Models (the
//!   default model, the side jobs, a model's context window) and the composer's model picker each
//!   write the file from their own thread; without it, two at once would each write back what
//!   they read and one change would be lost.
//! - a write that is never half done ([`write`]): a sibling file renamed over the old one, so a
//!   crash or a full disk leaves the old file, never a cut one that would load as no endpoints.
//! - a file that does not parse is not written over ([`read`] fails): the user guide tells people
//!   they may edit the file by hand, and a typo must not cost them every endpoint the next time
//!   the app saves a setting.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{Map, Value};

static WRITERS: Mutex<()> = Mutex::new(());

/// Held from reading the file to writing it back. Not re-entrant: a writer that calls another
/// writer drops it first.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    WRITERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

/// The file as a JSON object to edit: empty when there is no file yet; an error when it is there
/// but is not a JSON object (nothing is written over it then).
pub(crate) fn read(data_dir: &Path) -> Result<Map<String, Value>, String> {
    let path = path(data_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    // An empty file (one being made by hand) counts as none.
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(format!(
            "{} is not a JSON object; fix it by hand (nothing was saved).",
            path.display()
        )),
        Err(e) => Err(format!(
            "{} could not be read ({e}); fix it by hand (nothing was saved).",
            path.display()
        )),
    }
}

/// Writes the file whole, through a sibling renamed over it.
pub(crate) fn write(data_dir: &Path, config: &Map<String, Value>) -> Result<(), String> {
    let path = path(data_dir);
    let bytes = serde_json::to_vec_pretty(config).map_err(|e| e.to_string())?;
    let temp = path.with_file_name(format!(".config.json.tmp-{}", std::process::id()));
    let written = std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("Could not save {}: {e}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_missing_or_empty_file_is_an_empty_object() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(read(dir.path()).unwrap().is_empty());
        std::fs::write(path(dir.path()), "  \n").unwrap();
        assert!(read(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn a_file_that_does_not_parse_is_refused_and_left_alone() {
        let dir = athena_testdir::tempdir().unwrap();
        for broken in [r#"{"providers": [ "#, "[1, 2]"] {
            std::fs::write(path(dir.path()), broken).unwrap();
            let why = read(dir.path()).unwrap_err();
            assert!(
                why.contains("config.json") && why.contains("nothing was saved"),
                "{why}"
            );
            assert_eq!(std::fs::read_to_string(path(dir.path())).unwrap(), broken);
        }
    }

    #[test]
    fn a_write_replaces_the_file_whole_and_leaves_no_sibling() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(path(dir.path()), r#"{"old": 1}"#).unwrap();
        let mut config = read(dir.path()).unwrap();
        config.insert("new".into(), json!(2));
        write(dir.path(), &config).unwrap();
        assert_eq!(
            serde_json::to_value(read(dir.path()).unwrap()).unwrap(),
            json!({"old": 1, "new": 2})
        );
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["config.json"]);
    }
}
