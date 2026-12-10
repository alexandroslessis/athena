//! What the user says about a model where its endpoint doesn't say (or says it wrong): whether
//! it takes images (Settings ▸ Models ▸ Image input, CP8.7). Kept in `model-overrides.json` in
//! the data folder, beside the shared store (its schema is frozen); read through
//! [`crate::Core::sends_images`]. (A model's context window is not here: it is `config.json`'s
//! `model_settings`, beside the endpoint's own window, `providers.rs`.)
//!
//! Backend, ours: a vision flag per model, not one for the active model only.
//!
//! `{"vision": {"<provider id>": {"<model id>": true}}}`; keys this version doesn't know are
//! kept as they are. A file that can't be read counts as empty and is not overwritten.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::Core;

/// The side file's name.
pub const FILE: &str = "model-overrides.json";

/// One writer at a time: a change reads the file, edits it and replaces it.
static WRITING: Mutex<()> = Mutex::new(());

/// A model the user decided about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionOverride {
    pub provider: String,
    pub model: String,
    /// Images are sent to it (`true`) or never (`false`).
    pub vision: bool,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// The file's object; empty when there is no file, an error when it is there but unreadable.
fn read(data_dir: &Path) -> Result<Map<String, Value>, String> {
    let path = path(data_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(format!("Can't read {}: {error}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} isn't valid: {error}", path.display()))
}

/// What the user decided about `provider`'s `model`, if anything.
pub fn vision(data_dir: &Path, provider: &str, model: &str) -> Option<bool> {
    read(data_dir)
        .ok()?
        .get("vision")?
        .get(provider)?
        .get(model)?
        .as_bool()
}

/// Every decision, by provider then model.
pub fn all(data_dir: &Path) -> Vec<VisionOverride> {
    let Ok(file) = read(data_dir) else {
        return Vec::new();
    };
    let mut out: Vec<VisionOverride> = file
        .get("vision")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(provider, models)| {
            models
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(move |(model, vision)| {
                    Some(VisionOverride {
                        provider: provider.clone(),
                        model: model.clone(),
                        vision: vision.as_bool()?,
                    })
                })
        })
        .collect();
    out.sort_by(|a, b| (&a.provider, &a.model).cmp(&(&b.provider, &b.model)));
    out
}

/// Sets (or with `None` takes back) the decision for a model.
pub fn set_vision(
    data_dir: &Path,
    provider: &str,
    model: &str,
    vision: Option<bool>,
) -> Result<(), String> {
    if provider.is_empty() || model.is_empty() {
        return Err("A provider and a model are needed.".into());
    }
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = read(data_dir)?;
    let table = file
        .entry("vision")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or("\"vision\" in the model overrides isn't an object.")?;
    match vision {
        Some(vision) => {
            table
                .entry(provider)
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .ok_or("A provider's model overrides aren't an object.")?
                .insert(model.to_string(), vision.into());
        }
        None => {
            if let Some(models) = table.get_mut(provider).and_then(Value::as_object_mut) {
                models.remove(model);
                if models.is_empty() {
                    table.remove(provider);
                }
            }
        }
    }
    let target = path(data_dir);
    let temp = target.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(&temp, bytes)
        .and_then(|()| std::fs::rename(&temp, &target))
        .map_err(|e| format!("Can't write {}: {e}", target.display()))
}

impl Core {
    /// What the user decided about a model's image input. Blocking.
    pub fn vision_override(&self, provider: &str, model: &str) -> Option<bool> {
        vision(&self.data_dir, provider, model)
    }

    /// Every model the user decided about. Blocking.
    pub fn vision_overrides(&self) -> Vec<VisionOverride> {
        all(&self.data_dir)
    }

    /// Sets or (with `None`) takes back the decision; the next turn goes by it. Blocking.
    pub fn set_vision_override(
        &self,
        provider: &str,
        model: &str,
        vision: Option<bool>,
    ) -> Result<(), String> {
        set_vision(&self.data_dir, provider, model, vision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_are_kept_taken_back_and_other_keys_stay() {
        let dir = athena_testdir::tempdir().unwrap();
        let data = dir.path();
        assert_eq!(vision(data, "ollama", "llava:7b"), None);
        std::fs::write(data.join(FILE), r#"{"later": 1}"#).unwrap();
        set_vision(data, "ollama", "llava:7b", Some(true)).unwrap();
        set_vision(data, "lms", "org/model", Some(false)).unwrap();
        assert_eq!(vision(data, "ollama", "llava:7b"), Some(true));
        assert_eq!(vision(data, "lms", "org/model"), Some(false));
        assert_eq!(vision(data, "lms", "llava:7b"), None, "per provider");
        assert_eq!(all(data).len(), 2);
        assert_eq!(all(data)[0].provider, "lms");
        set_vision(data, "ollama", "llava:7b", None).unwrap();
        assert_eq!(vision(data, "ollama", "llava:7b"), None);
        assert_eq!(all(data).len(), 1);
        let text = std::fs::read_to_string(data.join(FILE)).unwrap();
        assert!(text.contains("later"), "{text}");
        assert!(!text.contains("ollama"), "{text}");
    }

    #[test]
    fn a_broken_file_is_not_overwritten() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ nope").unwrap();
        assert_eq!(vision(dir.path(), "p", "m"), None);
        assert!(set_vision(dir.path(), "p", "m", Some(true)).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            "{ nope"
        );
    }
}
