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
        // The mode a thread starts in (`athena_tools::SessionTools::mode`), in the composer's mode
        // ids: "manual", "accept_edits", "plan", "auto" (a reviewer model judges flagged commands,
        // file edits go through; the default since v0.5.2) or "yolo". A value the user saved in
        // `desktop-config.json` wins.
        "approvals": {"mode": "auto"},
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
        // Settings ▸ General ▸ Steer queued messages by default: a prompt queued behind a
        // running turn goes in at the agent's next step instead of after the turn (CP11.13).
        "queue": {"steer_by_default": false},
        // Settings ▸ General ▸ Wake the agent when background work finishes (`wake.rs`, CP11.25).
        "background": {"wake_agent": true},
        // Settings ▸ General (`subagent_models.rs`): the panel that asks which model and effort
        // each subagent runs on, and what they run on when nobody says ("": as the thread).
        "subagents": {"choose_models": true, "provider": "", "model": "", "effort": ""},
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
        // Settings ▸ Sandbox: "off" (commands run as the user) or "low" (`settings.rs` hands it to
        // `athena_tools`; an unset one always acted as off).
        "terminal": {"sandbox": "off"},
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

/// The record's format, kept in it as `config_version`. 2 (CP11.1): `approvals.mode` holds the
/// composer's mode ids.
const CONFIG_VERSION: u64 = 2;

/// Brings a record from before `config_version` 2 to it: `approvals.mode` meant "manual" = Accept
/// edits, "smart" = Auto, "off" = YOLO. The marker is what makes this run once, so a "manual"
/// saved since stays Manual. `true` when the record had no marker (and so was changed).
fn migrate(record: &mut Value) -> bool {
    let Some(object) = record.as_object_mut() else {
        return false;
    };
    if object
        .get("config_version")
        .and_then(Value::as_u64)
        .is_some_and(|version| version >= CONFIG_VERSION)
    {
        return false;
    }
    if let Some(mode) = object.get_mut("approvals").and_then(|a| a.get_mut("mode")) {
        let new = match mode.as_str() {
            Some("manual") => Some("accept_edits"),
            Some("smart") => Some("auto"),
            Some("off") => Some("yolo"),
            _ => None,
        };
        if let Some(new) = new {
            *mode = json!(new);
        }
    }
    object.insert("config_version".into(), json!(CONFIG_VERSION));
    true
}

/// Up to CP11.14 a failed request could be tried again 20 times, now 10: who had set more gets the
/// most there is, not the default that a refused value falls back to. On every start; the file
/// follows with the next save.
fn limit_retries(record: &mut Value) {
    const MOST: u64 = athena_runtime::budget::MAX_HTTP_RETRIES;
    let retries = record.pointer_mut("/budget/http_retries");
    if let Some(retries) = retries.filter(|n| n.as_u64().is_some_and(|n| n > MOST)) {
        *retries = json!(MOST);
    }
}

/// Writes `bytes` to a file of its own beside `path` and moves it over `path` (a reader sees the
/// old file or the new one, never a part). The file of its own is removed when the move fails.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// The config record: `desktop-config.json`, held in memory and written on every change.
pub struct ConfigRecord {
    data_dir: PathBuf,
    record: Mutex<Value>,
}

impl ConfigRecord {
    /// Reads the record from the data folder (empty when there is none). A file from before
    /// `config_version` 2 is rewritten to it here, once.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("desktop-config.json");
        let stored: Option<Value> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let on_disk = stored.is_some();
        let mut record = stored.unwrap_or_else(|| json!({}));
        // With no file there is nothing to write yet: the first save carries the marker. The
        // migrated file is written beside and moved over the old one, so the app and the editor
        // agent starting at the same moment never read half a file (and save `{}` over it later).
        if migrate(&mut record)
            && on_disk
            && let Err(error) = replace_file(&path, record.to_string().as_bytes())
        {
            tracing::warn!("saving the migrated settings failed: {error}");
        }
        limit_retries(&mut record);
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
        assert_eq!(record.value("approvals.mode"), "auto", "Auto by default");
        // Without defaults: only what was saved.
        assert!(record.merged(false).unwrap().get("approvals").is_none());
        // It survives a restart.
        assert_eq!(
            ConfigRecord::load(dir.path()).value("memory.write_approval"),
            true
        );
    }

    #[test]
    fn more_retries_than_the_most_are_read_as_the_most() {
        for (saved, read) in [(json!(3), json!(3)), (json!(10), json!(10)), (json!(15), json!(10))] {
            let dir = athena_testdir::tempdir().unwrap();
            std::fs::write(
                dir.path().join("desktop-config.json"),
                json!({"budget": {"http_retries": saved}, "config_version": 2}).to_string(),
            )
            .unwrap();
            let record = ConfigRecord::load(dir.path());
            assert_eq!(record.value("budget.http_retries"), read, "{saved}");
            let knobs = athena_runtime::budget::from_config(&record.value("budget"));
            assert_eq!(json!(knobs.http_retries), read);
        }
    }

    #[test]
    fn old_mode_words_are_migrated_once_and_a_new_manual_stays_manual() {
        for (old, new) in [("manual", "accept_edits"), ("smart", "auto"), ("off", "yolo"), ("plan", "plan")] {
            let dir = athena_testdir::tempdir().unwrap();
            let file = dir.path().join("desktop-config.json");
            std::fs::write(&file, json!({"approvals": {"mode": old}, "future": {"knob": 3}}).to_string()).unwrap();
            assert_eq!(ConfigRecord::load(dir.path()).value("approvals.mode"), new, "{old}");
            let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            assert_eq!(written["approvals"]["mode"], new, "rewritten in the file");
            assert_eq!(written["config_version"], 2);
            assert_eq!(written["future"]["knob"], 3, "unknown keys kept");
            // Nothing is left beside it.
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        // Picked after the migration, or in a data folder that never had the old words.
        let dir = athena_testdir::tempdir().unwrap();
        ConfigRecord::load(dir.path()).set_value("approvals.mode", json!("manual"));
        for _ in 0..2 {
            assert_eq!(ConfigRecord::load(dir.path()).value("approvals.mode"), "manual");
        }
    }

    #[test]
    fn a_file_with_no_mode_gets_the_marker_and_an_unreadable_one_is_left_alone() {
        let dir = athena_testdir::tempdir().unwrap();
        let file = dir.path().join("desktop-config.json");
        std::fs::write(&file, r#"{"checkpoints": {"enabled": false}}"#).unwrap();
        let record = ConfigRecord::load(dir.path());
        assert_eq!(record.value("approvals.mode"), "auto");
        let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(written, json!({"checkpoints": {"enabled": false}, "config_version": 2}));
        // A file that is no JSON (a hand edit gone wrong) is not rewritten by loading it.
        let broken = "{\"approvals\": {\"mode\": \"manual\"";
        std::fs::write(&file, broken).unwrap();
        assert_eq!(ConfigRecord::load(dir.path()).value("approvals.mode"), "auto");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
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
                "future": {"knob": 3}, "approvals": {"mode": "auto"}}"#,
        )
        .unwrap();
        let record = ConfigRecord::load(dir.path());
        assert_eq!(record.value("approvals.mode"), "auto");
        record.set_value("checkpoints.enabled", json!(false));
        let again = ConfigRecord::load(dir.path());
        assert_eq!(again.value("future.knob"), 3);
        assert_eq!(again.value("display.show_reasoning"), false);
        assert_eq!(again.value("checkpoints.enabled"), false);
    }

    /// The Sandbox page showed neither Off nor Low as chosen (flaw 25 of Phase 12).
    #[test]
    fn the_sandbox_is_off_until_it_is_picked() {
        let dir = athena_testdir::tempdir().unwrap();
        let record = ConfigRecord::load(dir.path());
        assert_eq!(record.value("terminal.sandbox"), "off");
        // A file that has other keys of the group gets it too, and a pick stays.
        record.set_value("terminal.sandbox_grants", json!(["C:\\a"]));
        assert_eq!(ConfigRecord::load(dir.path()).value("terminal.sandbox"), "off");
        record.set_value("terminal.sandbox", json!("low"));
        assert_eq!(ConfigRecord::load(dir.path()).value("terminal.sandbox"), "low");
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
