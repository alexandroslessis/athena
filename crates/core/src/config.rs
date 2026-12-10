//! The config record as the Settings pages write it: `desktop-config.json` in the data
//! folder, read over the defaults for the keys this backend honours. Switched-off toolsets
//! and skills, the approval mode, the budget profile, the memory sizes, the sessions' auto-archive
//! and the rest of Settings are kept here, one dotted key at a time. The endpoints, the model and
//! the side jobs' models are `config.json`'s instead (`providers.rs`).
//!
//! Keys nobody reads are not in [`defaults`] (the `display.*` and `stt` keys of the retired web
//! page were dropped on 2026-12-10); a file that still holds them loads as before and keeps them
//! (the record is a JSON value: nothing refuses a key it does not know).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

/// The config defaults for the keys this backend honours: what [`ConfigRecord::merged`] lays the
/// stored record over.
pub fn defaults() -> Value {
    json!({
        "agent": {"reasoning_effort": ""},
        // The mode a thread starts in (`athena_tools::SessionTools::mode`): "smart" is Auto (a
        // reviewer model judges flagged commands, file edits go through), the default since
        // v0.5.2; "manual" is Accept edits (flagged commands ask), "off" YOLO. A value the user saved
        // in `desktop-config.json` wins.
        "approvals": {"mode": "smart"},
        // The providers a request moves to when the main one cannot serve it (daily quota used
        // up, server down, unknown model): `[{provider, model}, ...]`, in order, at most three
        // (`fallback.rs`). Empty: no fallback.
        "fallback_providers": [],
        // How the agent spends model requests and tokens (`athena_runtime::budget`): `requests`
        // (the default, also for a config without the key), `balanced` (how it worked before
        // profiles) or `tokens`. Per-knob overrides sit beside it (`budget.max_iterations`...).
        // `review_mode` "" is the profile's own background review (Phase 7: `idle_once` under
        // `requests`, `nudges` otherwise); a Settings select can pick another.
        "budget": {"profile": "requests", "review_mode": ""},
        // The skills curator (backend v2 Phase 8): `auto_apply` applies its merge and repair
        // proposals at once, through the same checks as an approval; off, they wait in Settings
        // ▸ Staging.
        "curator": {"auto_apply": false},
        // On by default: a coding harness keeps a way back from the agent's
        // edits, as Claude Code does. Settings ▸ General ▸ File checkpoints switches it.
        "checkpoints": {"enabled": true},
        // Settings ▸ Archived threads: hide sessions idle this many days (`archive.rs`); off by default.
        "sessions": {"auto_archive": false, "auto_archive_days": 3},
        // The built-in memory (MEMORY.md, USER.md), applied to new sessions.
        "memory": {
            "memory_enabled": true,
            "user_profile_enabled": true,
            "memory_char_limit": 2200,
            "user_char_limit": 1375,
            "project_char_limit": 1500,
            "write_approval": false,
        },
    })
}

/// Merges `changes` into `target`: objects key by key, anything else replaces what was there.
pub fn deep_merge(target: &mut Value, changes: &Value) {
    match (target.as_object_mut(), changes.as_object()) {
        (Some(target), Some(changes)) => {
            for (key, value) in changes {
                match target.get_mut(key) {
                    Some(existing) if existing.is_object() && value.is_object() => {
                        deep_merge(existing, value)
                    }
                    _ => {
                        target.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        _ => *target = changes.clone(),
    }
}

/// The config record: `desktop-config.json`, held in memory and written on every change.
pub struct ConfigRecord {
    data_dir: PathBuf,
    record: Mutex<Value>,
}

impl ConfigRecord {
    /// Reads the record from the data folder (empty when there is none).
    pub fn load(data_dir: &Path) -> Self {
        let record = std::fs::read(data_dir.join("desktop-config.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| json!({}));
        Self {
            data_dir: data_dir.to_path_buf(),
            record: Mutex::new(record),
        }
    }

    /// The stored record over the defaults (unless `with_defaults` is off). `None` when the
    /// record's lock is poisoned. (The default model is `config.json`'s, read with
    /// [`crate::providers::Settings`]; until 2026-12-10 it was copied in here as `model` for the
    /// retired web page, and nothing read it.)
    pub fn merged(&self, with_defaults: bool) -> Option<Value> {
        let stored = self.record.lock().ok()?.clone();
        let mut record = if with_defaults { defaults() } else { json!({}) };
        deep_merge(&mut record, &stored);
        Some(record)
    }

    /// Merges `changes` (a partial record) into the stored one and writes it. The model is
    /// `config.json`'s (the model picker changes it), so a `model` key is dropped; budget
    /// settings the runtime would refuse (an unknown profile, a 0 cap) are dropped, and a `budget`
    /// that isn't an object (it would replace the stored one whole) is too. `false` when the
    /// record's lock is poisoned.
    pub fn save(&self, changes: Value) -> bool {
        let changes = Self::allowed(changes);
        let Ok(mut record) = self.record.lock() else {
            return false;
        };
        deep_merge(&mut record, &changes);
        let _ = std::fs::write(
            self.data_dir.join("desktop-config.json"),
            record.to_string(),
        );
        true
    }

    /// [`Self::save`] that reports a failed write: the file is written first and the record in
    /// memory changes only when that worked, so a refused write changes nothing (the native
    /// settings screen shows the error instead of "Saved"). The editor agent's `config.set` keeps
    /// [`Self::save`]'s answer.
    pub fn try_save(&self, changes: Value) -> Result<(), String> {
        let changes = Self::allowed(changes);
        let mut record = self
            .record
            .lock()
            .map_err(|_| "The settings are unavailable (a lock was poisoned).".to_string())?;
        let mut next = record.clone();
        deep_merge(&mut next, &changes);
        let path = self.data_dir.join("desktop-config.json");
        std::fs::write(&path, next.to_string())
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        *record = next;
        Ok(())
    }

    /// [`Self::set_value`] that reports a failed write (see [`Self::try_save`]).
    pub fn try_set_value(&self, key: &str, value: Value) -> Result<(), String> {
        let changes = key
            .rsplit('.')
            .fold(value, |inner, part| json!({ part: inner }));
        self.try_save(changes)
    }

    /// `changes` without what [`Self::save`] never stores.
    fn allowed(mut changes: Value) -> Value {
        if let Some(changes) = changes.as_object_mut() {
            changes.remove("model");
        }
        if let Some(changes) = changes.as_object_mut() {
            match changes.get_mut("budget") {
                Some(Value::Object(budget)) => budget.retain(|key, value| {
                    athena_runtime::budget::check_config_value(key, value).is_ok()
                }),
                Some(_) => {
                    changes.remove("budget");
                }
                None => {}
            }
        }
        changes
    }

    /// One dotted key of the record (`approvals.mode`), as `config.set` writes it.
    pub fn set_value(&self, key: &str, value: Value) {
        let changes = key
            .rsplit('.')
            .fold(value, |inner, part| json!({ part: inner }));
        self.save(changes);
    }

    /// One dotted key of the record (`budget.profile`), defaults included; `null` when
    /// it isn't there.
    pub fn value(&self, key: &str) -> Value {
        let record = self.merged(true).unwrap_or_default();
        key.split('.')
            .try_fold(&record, |value, part| value.get(part))
            .cloned()
            .unwrap_or(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_config_merges_over_the_defaults_and_keeps_the_model_out() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"provider":"ollama","model":"qwen"}"#,
        )
        .unwrap();
        let record = ConfigRecord::load(dir.path());
        assert!(
            record.save(json!({"memory": {"write_approval": true}, "model": {"default": "x"}}))
        );
        let config = record.merged(true).unwrap();
        assert_eq!(config["memory"]["write_approval"], true);
        // Untouched defaults stay; the model is `config.json`'s and is neither stored nor shown.
        assert_eq!(config["memory"]["memory_char_limit"], 2200);
        assert!(config.get("model").is_none());
        assert_eq!(record.value("approvals.mode"), "smart", "Auto by default");
        // Without defaults: only what was saved.
        assert!(record.merged(false).unwrap().get("approvals").is_none());
        // It survives a restart.
        assert_eq!(
            ConfigRecord::load(dir.path()).value("memory.write_approval"),
            true
        );
    }

    /// Keys nobody reads any more (the retired web page's `display.*` and `stt`) are not
    /// defaults, and a file that still holds them, or keys this version never knew, loads and
    /// keeps them.
    #[test]
    fn old_and_unknown_keys_load_and_are_kept() {
        let dir = athena_testdir::tempdir().unwrap();
        assert!(defaults().get("display").is_none() && defaults().get("stt").is_none());
        std::fs::write(
            dir.path().join("desktop-config.json"),
            r#"{"display": {"show_reasoning": false}, "stt": {"enabled": true},
                "future": {"knob": 3}, "approvals": {"mode": "smart"}}"#,
        )
        .unwrap();
        let record = ConfigRecord::load(dir.path());
        assert_eq!(record.value("approvals.mode"), "smart");
        record.set_value("checkpoints.enabled", json!(false));
        let again = ConfigRecord::load(dir.path());
        assert_eq!(again.value("future.knob"), 3);
        assert_eq!(again.value("display.show_reasoning"), false);
        assert_eq!(again.value("checkpoints.enabled"), false);
    }

    #[test]
    fn a_dotted_key_is_set_and_read_back() {
        let dir = athena_testdir::tempdir().unwrap();
        let record = ConfigRecord::load(dir.path());
        record.set_value("projects.active_id", json!("p1"));
        record.set_value("terminal.sandbox_grants", json!(["C:\\a"]));
        assert_eq!(record.value("projects.active_id"), "p1");
        assert_eq!(record.value("nothing.here"), Value::Null);
        // The other keys of the group are kept.
        record.set_value("memory.write_approval", json!(true));
        assert_eq!(record.value("memory.memory_char_limit"), 2200);
    }

    #[test]
    fn budget_values_the_runtime_would_refuse_are_dropped() {
        let dir = athena_testdir::tempdir().unwrap();
        let record = ConfigRecord::load(dir.path());
        assert_eq!(record.value("budget.profile"), "requests");
        record.save(json!({"budget": {"profile": "tokens", "max_iterations": 0}}));
        assert_eq!(record.value("budget.profile"), "tokens");
        assert_eq!(record.value("budget.max_iterations"), Value::Null);
        record.save(json!({"budget": {"profile": "fast"}}));
        assert_eq!(record.value("budget.profile"), "tokens");
        // Not an object: it would replace the stored one whole, so it is dropped.
        record.save(json!({"budget": "balanced"}));
        assert_eq!(record.value("budget.profile"), "tokens");
        assert_eq!(record.value("budget.review_mode"), "");
        record.save(json!({"budget": {"review_mode": "agentic"}}));
        assert_eq!(record.value("budget.review_mode"), "agentic");
        record.save(json!({"budget": {"review_mode": "never"}}));
        assert_eq!(record.value("budget.review_mode"), "agentic");
    }

    #[test]
    fn try_save_reports_a_failed_write_and_changes_nothing() {
        let dir = athena_testdir::tempdir().unwrap();
        let record = ConfigRecord::load(dir.path());
        record
            .try_set_value("checkpoints.enabled", json!(true))
            .unwrap();
        assert_eq!(record.value("checkpoints.enabled"), true);
        // The file's place is taken by a folder: the write fails.
        let file = dir.path().join("desktop-config.json");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let error = record
            .try_set_value("checkpoints.enabled", json!(false))
            .unwrap_err();
        assert!(error.contains("desktop-config.json"), "{error}");
        assert_eq!(
            record.value("checkpoints.enabled"),
            true,
            "the record did not change"
        );
        // `save` (the editor agent's `config.set`) keeps its answer.
        assert!(record.save(json!({"checkpoints": {"enabled": false}})));
        // Budget values the runtime would refuse are dropped by both.
        std::fs::remove_dir(&file).unwrap();
        record.try_save(json!({"budget": {"max_iterations": 0}})).unwrap();
        assert_eq!(record.value("budget.max_iterations"), Value::Null);
    }
}
