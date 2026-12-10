//! The endpoints (providers), the default model and the side jobs' models, as `config.json` in the
//! data folder holds them (Settings ▸ Providers and Settings ▸ Models write it); keys from Windows
//! Credential Manager or an environment variable.
//!
//! Read leniently: a value a hand edit got wrong (a daily limit or a context window that is not a
//! sensible whole number) counts as unset instead of failing the whole file, which would lose
//! every endpoint. Keys this version does not know are ignored when read, and kept when the app
//! writes the file (the writers edit the JSON in place).
//!
//! A model's context window is decided in this order (`Core::known_context`): the model's own
//! setting (`model_settings`), the endpoint's (`context_length`), what the endpoint lists (or the
//! bundled catalog fills in), else the runtime's default.

use std::collections::BTreeMap;
use std::path::Path;

use athena_runtime::ProviderConfig;
use serde::Deserialize;

const KEYRING_SERVICE: &str = "athena";

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderSettings {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    // Settings ▸ Providers (`endpoints.rs`).
    /// The model the endpoint starts with when made the default.
    #[serde(default)]
    pub default_model: Option<String>,
    /// The endpoint's models when it doesn't list them (`discover_models` off).
    #[serde(default)]
    pub models: Vec<String>,
    /// Ask the endpoint's `/models` for its models (else `models` is the list).
    #[serde(default = "discover_by_default")]
    pub discover_models: bool,
    /// The context window for every model of the endpoint (Settings ▸ Providers ▸ Edit ▸ Context
    /// window): it wins over what the endpoint lists. A model's own window
    /// ([`Self::model_settings`]) wins over it. Read leniently like the daily limit: a value
    /// outside [`MIN_CONTEXT_WINDOW`]..=[`MAX_CONTEXT_WINDOW`] counts as unset.
    #[serde(default, deserialize_with = "window_or_none")]
    pub context_length: Option<usize>,
    /// What the user set for one model of the endpoint, by model id (`config.json`:
    /// `"model_settings": {"qwen3:32b": {"context_length": 40960}}`; Settings ▸ Models ▸ Context
    /// window). Read leniently: an entry that is not an object, or a window out of bounds, is
    /// skipped with a warning; the rest of the file still loads. Written by
    /// [`crate::endpoints::set_model_context`], which keeps the keys it does not know.
    #[serde(default, deserialize_with = "model_settings_lenient")]
    pub model_settings: BTreeMap<String, ModelSettings>,
    /// How many requests per day the provider allows (Settings ▸ Providers); the request ledger
    /// and its governor use it. `None` = not set (a limit the provider's 429 states is learned).
    /// Read leniently: a hand-edited value that isn't a positive whole number counts as unset,
    /// rather than failing the whole file (which would lose every provider).
    #[serde(default, deserialize_with = "positive_u32_or_none")]
    pub daily_request_limit: Option<u32>,
}

fn discover_by_default() -> bool {
    true
}

/// The smallest context window the user may set, in tokens: below this no system prompt and
/// tool list fits, so a smaller number is a typo (a window typed in thousands).
pub const MIN_CONTEXT_WINDOW: usize = 1_024;
/// The largest, in tokens: ten times the largest window a model offers today; anything above is a
/// typo, and would let a conversation grow until the provider refuses it.
pub const MAX_CONTEXT_WINDOW: usize = 10_000_000;

/// `tokens` when it is a context window the user may set.
pub fn valid_window(tokens: u64) -> Option<usize> {
    usize::try_from(tokens)
        .ok()
        .filter(|n| (MIN_CONTEXT_WINDOW..=MAX_CONTEXT_WINDOW).contains(n))
}

/// What the user set for one model of an endpoint (`model_settings` in `config.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelSettings {
    /// The model's context window, in tokens: it wins over the endpoint's own setting, what the
    /// endpoint lists and the bundled catalog. `None`: as before (Auto).
    pub context_length: Option<usize>,
}

/// A window read from a hand-editable file: a whole number within bounds, else `None` (logged
/// when something was there).
fn window_from(value: &serde_json::Value, what: &str) -> Option<usize> {
    if value.is_null() {
        return None;
    }
    let window = value.as_u64().and_then(valid_window);
    if window.is_none() {
        warn_once(format!(
            "config.json: {what} {value} is not a whole number from {MIN_CONTEXT_WINDOW} to \
             {MAX_CONTEXT_WINDOW}; it is ignored"
        ));
    }
    window
}

/// Logs `message` the first time this process meets it: the file is read again for every turn
/// and every refresh of the context meter, and one bad hand edit must not fill the log.
fn warn_once(message: String) {
    static SAID: std::sync::Mutex<Option<std::collections::HashSet<String>>> =
        std::sync::Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(|p| p.into_inner());
    if said.get_or_insert_with(Default::default).insert(message.clone()) {
        tracing::warn!("{message}");
    }
}

fn window_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<usize>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(window_from(&value, "an endpoint's context_length"))
}

fn model_settings_lenient<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, ModelSettings>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(read_model_settings(&value))
}

/// `model_settings` as the file holds it, keeping what can be used. `context_window` is read as
/// a synonym of `context_length` (the name people reach for when editing by hand); when both are
/// there, `context_length` wins.
fn read_model_settings(value: &serde_json::Value) -> BTreeMap<String, ModelSettings> {
    let Some(models) = value.as_object() else {
        if !value.is_null() {
            warn_once("config.json: model_settings is not an object; it is ignored".into());
        }
        return BTreeMap::new();
    };
    let mut read = BTreeMap::new();
    for (model, entry) in models {
        let Some(entry) = entry.as_object() else {
            warn_once(format!(
                "config.json: model_settings.{model} is not an object; it is ignored"
            ));
            continue;
        };
        let raw = entry
            .get("context_length")
            .filter(|v| !v.is_null())
            .or_else(|| entry.get("context_window"))
            .cloned()
            .unwrap_or_default();
        let settings = ModelSettings {
            context_length: window_from(&raw, &format!("the context window of {model}")),
        };
        if settings != ModelSettings::default() {
            read.insert(model.clone(), settings);
        }
    }
    read
}

fn positive_u32_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0))
}

/// A model on a particular provider (a side job's model, `aux_models`).
#[derive(Debug, Clone, Deserialize)]
pub struct ModelChoice {
    pub provider: String,
    pub model: String,
    /// The job's own reasoning effort (Settings ▸ Models ▸ Side jobs).
    #[serde(default)]
    pub effort: Option<String>,
}

/// The side-job models (Settings ▸ Models ▸ Side jobs, `aux_models.rs`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AuxModels {
    #[serde(default)]
    pub compression: Option<ModelChoice>,
    #[serde(default)]
    pub review: Option<ModelChoice>,
    #[serde(default)]
    pub approval: Option<ModelChoice>,
    #[serde(default)]
    pub titles: Option<ModelChoice>,
    /// The curator's model (`curator`; backend v2 Phase 8 reads it for the
    /// per-cluster curator, `maintenance::curator_model`). No Settings row: it follows the review
    /// model, then the main one.
    #[serde(default)]
    pub curator: Option<ModelChoice>,
}

impl AuxModels {
    /// A job's choice by its `config.json` key.
    pub fn get(&self, key: &str) -> Option<&ModelChoice> {
        match key {
            "compression" => self.compression.as_ref(),
            "review" => self.review.as_ref(),
            "approval" => self.approval.as_ref(),
            "titles" => self.titles.as_ref(),
            "curator" => self.curator.as_ref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub providers: Vec<ProviderSettings>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub aux_models: AuxModels,
}

impl Settings {
    /// `config.json`, or no endpoints when there is none. One that does not parse (a hand edit's
    /// typo) also reads as none, and says so in the log; the writers refuse to save over it
    /// (`config_file.rs`).
    pub fn load(data_dir: &Path) -> Self {
        let Ok(bytes) = std::fs::read(data_dir.join("config.json")) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            if !bytes.iter().all(u8::is_ascii_whitespace) {
                warn_once(format!(
                    "config.json could not be read ({e}); no endpoints are configured until it is fixed"
                ));
            }
            Self::default()
        })
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderSettings> {
        self.providers.iter().find(|p| p.id == id)
    }

    /// The provider new turns use: the chosen one, else the first.
    pub fn active(&self) -> Option<&ProviderSettings> {
        self.provider
            .as_deref()
            .and_then(|id| self.provider(id))
            .or(self.providers.first())
    }
}

/// Makes `model` on `provider` the default for new sessions, keeping the rest of `config.json`
/// as it is.
pub fn save_default(data_dir: &Path, provider: &str, model: &str) -> anyhow::Result<()> {
    let _guard = crate::config_file::lock();
    let mut config = crate::config_file::read(data_dir).map_err(anyhow::Error::msg)?;
    let object = &mut config;
    // The endpoint that stops being the default keeps its model (else it lists none, and its
    // edit form opens without one).
    let previous = object
        .get("provider")
        .and_then(|p| p.as_str())
        .map(str::to_string);
    let previous_model = object
        .get("model")
        .and_then(|m| m.as_str())
        .map(str::to_string);
    if let (Some(previous), Some(previous_model)) = (previous, previous_model)
        && previous != provider
        && !previous_model.is_empty()
        && let Some(entries) = object.get_mut("providers").and_then(|p| p.as_array_mut())
        && let Some(entry) = entries.iter_mut().find(|e| e["id"] == previous.as_str())
        && entry["default_model"].as_str().is_none_or(str::is_empty)
    {
        entry["default_model"] = previous_model.into();
    }
    object.insert("provider".into(), provider.into());
    object.insert("model".into(), model.into());
    crate::config_file::write(data_dir, &config).map_err(anyhow::Error::msg)?;
    Ok(())
}

impl ProviderSettings {
    /// The context window the user set for `model` itself (Settings ▸ Models ▸ Context window).
    pub fn model_window(&self, model: &str) -> Option<usize> {
        self.model_settings.get(model)?.context_length
    }

    /// The context window the user set that applies to `model`: its own, else the endpoint's.
    /// `None`: the endpoint (or the catalog, or the runtime's default) decides.
    pub fn window_setting(&self, model: &str) -> Option<usize> {
        self.model_window(model).or(self.context_length)
    }

    pub fn is_local(&self) -> bool {
        let rest = self
            .base_url
            .split_once("://")
            .map_or(self.base_url.as_str(), |(_, rest)| rest);
        let host = rest.split('/').next().unwrap_or_default();
        let host = host.split(':').next().unwrap_or_default();
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
    }

    pub fn api_key(&self) -> Option<String> {
        keyring::Entry::new(KEYRING_SERVICE, &self.id)
            .ok()
            .and_then(|entry| entry.get_password().ok())
            .or_else(|| {
                self.api_key_env
                    .as_deref()
                    .and_then(|name| std::env::var(name).ok())
                    .filter(|v| !v.is_empty())
            })
    }

    /// Callable: a key, or a server on this machine that needs none.
    pub fn ready(&self) -> bool {
        self.is_local() || self.api_key().is_some()
    }

    /// The model ids the picker offers: the endpoint's own list (asked when `discover_models`),
    /// else the configured ones; both when it lists some and others are configured.
    pub async fn model_ids(&self) -> Vec<String> {
        let listed = if self.discover_models && self.ready() {
            self.runtime().list_models().await.unwrap_or_default()
        } else {
            Vec::new()
        };
        self.with_configured(listed.into_iter().map(|m| m.id).collect())
    }

    /// `ids` (what the endpoint listed) and the configured ones it did not.
    pub(crate) fn with_configured(&self, mut ids: Vec<String>) -> Vec<String> {
        for model in self.models.iter().chain(self.default_model.as_ref()) {
            if !model.is_empty() && !ids.contains(model) {
                ids.push(model.clone());
            }
        }
        ids
    }

    pub fn runtime(&self) -> ProviderConfig {
        ProviderConfig {
            id: self.id.clone(),
            base_url: self.base_url.clone(),
            api_key: self.api_key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(entry: serde_json::Value) -> ProviderSettings {
        let mut entry = entry;
        entry["id"] = json!("p");
        entry["name"] = json!("P");
        entry["base_url"] = json!("http://localhost:1/v1");
        let settings: Settings = serde_json::from_value(json!({ "providers": [entry] })).unwrap();
        settings.providers.into_iter().next().unwrap()
    }

    #[test]
    fn no_window_set_leaves_it_to_the_endpoint() {
        let p = one(json!({}));
        assert!(p.model_settings.is_empty());
        assert_eq!(p.window_setting("m"), None);
    }

    #[test]
    fn a_model_s_own_window_wins_over_the_endpoint_s() {
        let p = one(json!({
            "context_length": 32_768,
            "model_settings": {"big": {"context_length": 200_000}, "other": {}},
        }));
        assert_eq!(p.window_setting("big"), Some(200_000));
        // Another model (or one whose entry sets nothing) gets the endpoint's.
        assert_eq!(p.window_setting("small"), Some(32_768));
        assert_eq!(p.window_setting("other"), Some(32_768));
        assert_eq!(p.model_window("small"), None);
        // Model ids are matched exactly.
        assert_eq!(p.window_setting("BIG"), Some(32_768));
    }

    #[test]
    fn context_window_is_read_as_a_synonym() {
        let p = one(json!({"model_settings": {
            "a": {"context_window": 65_536},
            "b": {"context_window": 65_536, "context_length": 4_096},
        }}));
        assert_eq!(p.model_window("a"), Some(65_536));
        assert_eq!(p.model_window("b"), Some(4_096));
    }

    #[test]
    fn a_hand_edited_bad_window_is_ignored_and_the_file_still_loads() {
        for bad in [
            json!("big"),
            json!(-5),
            json!(0),
            json!(1_023),
            json!(10_000_001),
            json!(1.5),
            json!(true),
        ] {
            let p = one(json!({
                "context_length": bad.clone(),
                "model_settings": {"m": {"context_length": bad.clone()}, "n": {"context_length": 8_192}},
            }));
            assert_eq!(p.context_length, None, "{bad}");
            assert_eq!(p.model_window("m"), None, "{bad}");
            // The good entry beside it is kept.
            assert_eq!(p.model_window("n"), Some(8_192), "{bad}");
        }
        // The bounds themselves are allowed.
        let p = one(json!({"model_settings": {
            "lo": {"context_length": MIN_CONTEXT_WINDOW},
            "hi": {"context_length": MAX_CONTEXT_WINDOW},
        }}));
        assert_eq!(p.model_window("lo"), Some(MIN_CONTEXT_WINDOW));
        assert_eq!(p.model_window("hi"), Some(MAX_CONTEXT_WINDOW));
        // Not objects at all: ignored, the endpoint stays.
        for bad in [json!([1, 2]), json!("x"), json!({"m": 8_192})] {
            let p = one(json!({ "model_settings": bad }));
            assert!(p.model_settings.is_empty());
        }
    }

    #[test]
    fn unknown_keys_are_tolerated() {
        let settings: Settings = serde_json::from_value(json!({
            "providers": [{"id": "p", "name": "P", "base_url": "http://x", "api_mode": "x",
                           "something_new": {"a": 1}}],
            "window": {"w": 1},
            "provider": "p",
            "model": "m",
        }))
        .unwrap();
        assert_eq!(settings.providers.len(), 1);
    }
}
