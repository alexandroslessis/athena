//! Settings ▸ Providers: the OpenAI-compatible endpoints this app talks to, added, tested,
//! edited, made the default and removed from the app. They are the providers in `config.json`;
//! keys are in Windows Credential Manager under the provider's id. Also the context window the
//! user sets for one model of an endpoint (Settings ▸ Models ▸ Context window,
//! [`set_model_context`]), kept in the endpoint's entry.
//!
//! Every write edits the file's JSON in place: keys this version does not know are kept.
//!
//! An endpoint's id is made once (from its first name, `-2` when taken) and stays the key in every
//! file, so it says nothing once the endpoint is renamed: a person is shown the endpoint's name
//! ([`EndpointNames`]). The names endpoints were last saved or removed under are kept beside
//! `config.json` (`endpoint-names.json`), for the pages that still hold a removed endpoint's id.
//!
//! Athena speaks the Chat Completions API only. (An `api_mode` input that refused the others was
//! the retired web page's; no front end sends one, and it was removed on 2026-12-10.)
//!
//! Typed inputs and outputs and [`EndpointError`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use athena_runtime::ProviderConfig;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::providers::{
    MAX_CONTEXT_WINDOW, MIN_CONTEXT_WINDOW, ProviderSettings, Settings, save_default, valid_window,
};

const KEYRING_SERVICE: &str = "athena";

/// Why an endpoint call failed. The gateway answers 400, 404 and 500 for these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointError {
    /// The request is wrong (a missing name, a bad URL, another API).
    Invalid(String),
    /// No endpoint with that id.
    NotFound(String),
    /// `config.json` or the key store could not be written.
    Failed(String),
}

impl EndpointError {
    pub fn message(&self) -> &str {
        match self {
            EndpointError::Invalid(m) | EndpointError::NotFound(m) | EndpointError::Failed(m) => m,
        }
    }
}

impl std::fmt::Display for EndpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for EndpointError {}

fn failed(message: impl Into<String>) -> EndpointError {
    EndpointError::Failed(message.into())
}

/// `config.json` as a JSON object, to edit without losing what this app doesn't know; refused
/// when the file is there but does not parse (a hand edit's typo is not written over). Call it
/// with [`crate::config_file::lock`] held until the write.
fn read_config(data_dir: &Path) -> Result<Map<String, Value>, EndpointError> {
    crate::config_file::read(data_dir).map_err(failed)
}

fn write_config(data_dir: &Path, config: &Map<String, Value>) -> Result<(), EndpointError> {
    crate::config_file::write(data_dir, config).map_err(failed)
}

fn stored_key(id: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, id)
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.is_empty())
}

fn store_key(id: &str, key: Option<&str>) -> Result<(), EndpointError> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, id)
        .map_err(|e| failed(format!("Credential Manager: {e}")))?;
    match key.filter(|k| !k.is_empty()) {
        Some(key) => entry
            .set_password(key)
            .map_err(|e| failed(format!("Could not save the API key: {e}"))),
        None => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(format!("Could not remove the API key: {e}"))),
        },
    }
}

/// One endpoint as Settings lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct EndpointInfo {
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// The model it starts with.
    pub model: String,
    pub models: Vec<String>,
    pub discover_models: bool,
    pub context_length: Option<usize>,
    pub daily_request_limit: Option<u32>,
    pub has_api_key: bool,
    /// The key with its middle masked, for the edit form.
    pub api_key_preview: Option<String>,
    /// It is the default for new sessions.
    pub is_current: bool,
    /// The key comes from an environment variable, not the credential store.
    pub from_environment: bool,
}

/// The default provider and model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Current {
    pub provider: String,
    pub model: String,
    pub base_url: String,
}

/// Every endpoint and which one is the default.
#[derive(Debug, Clone, PartialEq)]
pub struct EndpointList {
    pub current: Current,
    pub endpoints: Vec<EndpointInfo>,
}

fn endpoint(provider: &ProviderSettings, settings: &Settings) -> EndpointInfo {
    let key = provider.api_key();
    let current = settings.active().is_some_and(|p| p.id == provider.id);
    let model = provider
        .default_model
        .clone()
        .or_else(|| current.then(|| settings.model.clone()).flatten())
        .or_else(|| provider.models.first().cloned())
        .unwrap_or_default();
    EndpointInfo {
        id: provider.id.clone(),
        name: provider.name.clone(),
        base_url: provider.base_url.clone(),
        model,
        models: provider.models.clone(),
        discover_models: provider.discover_models,
        context_length: provider.context_length,
        daily_request_limit: provider.daily_request_limit,
        has_api_key: key.is_some(),
        api_key_preview: key.as_deref().map(athena_tools::redact::mask),
        is_current: current,
        from_environment: provider.api_key_env.is_some() && stored_key(&provider.id).is_none(),
    }
}

/// The endpoints and the default one.
pub fn list(data_dir: &Path) -> EndpointList {
    let settings = Settings::load(data_dir);
    let current = settings.active();
    EndpointList {
        current: Current {
            provider: current.map(|p| p.id.clone()).unwrap_or_default(),
            model: settings.model.clone().unwrap_or_default(),
            base_url: current.map(|p| p.base_url.clone()).unwrap_or_default(),
        },
        endpoints: settings
            .providers
            .iter()
            .map(|p| endpoint(p, &settings))
            .collect(),
    }
}

/// The names endpoints were last saved or removed under, by id, in the data folder.
const NAMES_FILE: &str = "endpoint-names.json";

/// What a person knows an endpoint by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct KnownEndpoint {
    name: String,
    /// The host of its URL, to tell two endpoints of one name apart.
    #[serde(default)]
    host: String,
}

/// The names to show endpoint ids by: the configured endpoints' as they are now, removed ones' as
/// last known, and the id itself for one this folder never knew.
#[derive(Debug, Clone, Default)]
pub struct EndpointNames {
    known: BTreeMap<String, KnownEndpoint>,
    configured: BTreeSet<String>,
}

impl EndpointNames {
    /// From `config.json` and `endpoint-names.json`. Blocking.
    pub fn load(data_dir: &Path) -> Self {
        let mut known = read_names(data_dir).unwrap_or_default();
        let mut configured = BTreeSet::new();
        for provider in Settings::load(data_dir).providers {
            configured.insert(provider.id.clone());
            known.insert(provider.id, known_as(&provider.name, &provider.base_url));
        }
        Self { known, configured }
    }

    /// What to call the endpoint `id`.
    pub fn name(&self, id: &str) -> String {
        self.known
            .get(id)
            .filter(|k| !k.name.trim().is_empty())
            .map_or_else(|| id.to_string(), |k| k.name.clone())
    }

    /// Every id that has a name here, with it.
    pub fn all(&self) -> BTreeMap<String, String> {
        self.known
            .keys()
            .map(|id| (id.clone(), self.name(id)))
            .collect()
    }

    /// What tells `id` from another endpoint of the same name, among the configured ones and
    /// `shown` (the other ids on the same page): its host, with its id when the hosts are the same
    /// too (one server, two keys). `None` when no other has the name.
    pub fn told_apart<'a>(
        &'a self,
        id: &str,
        shown: impl IntoIterator<Item = &'a str>,
    ) -> Option<String> {
        let name = self.name(id);
        let namesakes: Vec<&str> = shown
            .into_iter()
            .chain(self.configured.iter().map(String::as_str))
            .filter(|other| *other != id && self.name(other) == name)
            .collect();
        if namesakes.is_empty() {
            return None;
        }
        let host = |id: &str| self.known.get(id).map_or("", |k| k.host.as_str());
        let mine = host(id);
        Some(if mine.is_empty() {
            format!("id {id}")
        } else if namesakes.iter().any(|other| host(other) == mine) {
            format!("{mine}, id {id}")
        } else {
            mine.to_string()
        })
    }
}

fn known_as(name: &str, base_url: &str) -> KnownEndpoint {
    KnownEndpoint {
        name: name.to_string(),
        host: host_of(base_url),
    }
}

/// The host (and port) of a base URL, without any user name or key written into it.
fn host_of(base_url: &str) -> String {
    let rest = base_url
        .split_once("://")
        .map_or(base_url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
        .to_string()
}

/// `endpoint-names.json`; `None` when it is there but cannot be read (then it is not written over).
fn read_names(data_dir: &Path) -> Option<BTreeMap<String, KnownEndpoint>> {
    let bytes = match std::fs::read(data_dir.join(NAMES_FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(BTreeMap::new()),
        Err(e) => {
            tracing::warn!("reading {NAMES_FILE}: {e}");
            return None;
        }
    };
    serde_json::from_slice(&bytes)
        .map_err(|e| tracing::warn!("{NAMES_FILE} could not be read ({e}); it is left as it is"))
        .ok()
}

/// Notes what `id` is called now. A name that cannot be noted costs only that: the save or the
/// removal it goes with stands. Call it with [`crate::config_file::lock`] held.
fn remember(data_dir: &Path, id: &str, name: &str, base_url: &str) {
    let Some(mut names) = read_names(data_dir) else {
        return;
    };
    if id.is_empty() || name.trim().is_empty() {
        return;
    }
    let known = known_as(name, base_url);
    if names.get(id) == Some(&known) {
        return;
    }
    names.insert(id.to_string(), known);
    let written = serde_json::to_vec_pretty(&names)
        .map_err(anyhow::Error::from)
        .and_then(|bytes| crate::project_data::write_atomic(&data_dir.join(NAMES_FILE), &bytes));
    if let Err(e) = written {
        tracing::warn!("noting the endpoint's name: {e:#}");
    }
}

/// An id for a new endpoint, from its name: lowercase letters, digits and dashes, unique.
fn new_id(name: &str, taken: &[String]) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() {
        "endpoint".to_string()
    } else {
        slug
    };
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// What is said when a context window is out of bounds (the settings screen shows it under the
/// field).
pub fn window_refused_text() -> String {
    format!(
        "A context window is a whole number of tokens from {} to {}; leave it empty for Auto.",
        thousands(MIN_CONTEXT_WINDOW),
        thousands(MAX_CONTEXT_WINDOW)
    )
}

fn window_refused() -> EndpointError {
    EndpointError::Invalid(window_refused_text())
}

/// `131072` as `131,072`.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `tokens` as a window to store: `None`/0 is unset, anything else must be within bounds.
fn checked_window(tokens: Option<u64>) -> Result<Option<usize>, EndpointError> {
    match tokens.filter(|n| *n > 0) {
        None => Ok(None),
        Some(n) => valid_window(n).map(Some).ok_or_else(window_refused),
    }
}

/// An endpoint to add or edit. Text is taken as typed (trimmed here).
#[derive(Debug, Clone, Default)]
pub struct EndpointInput {
    /// The endpoint to edit; empty (or one that doesn't exist) adds a new one.
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    /// The fixed model list; `None` leaves the stored one.
    pub models: Option<Vec<String>>,
    pub discover_models: bool,
    /// The window for every model of the endpoint; 0 or `None` is unset, anything else must be
    /// within [`MIN_CONTEXT_WINDOW`]..=[`MAX_CONTEXT_WINDOW`].
    pub context_length: Option<u64>,
    /// `None`: the page did not send it, the stored limit stays (an older page must not wipe it).
    /// `Some(None)`: cleared. `Some(Some(n))`: set.
    pub daily_request_limit: Option<Option<u32>>,
    /// Replaces the stored key; `None` (or blank) keeps it.
    pub api_key: Option<String>,
    /// Make it, and its model, the default for new sessions.
    pub make_default: bool,
}

/// Adds an endpoint (no `id`) or edits one; returns its id.
pub fn save(data_dir: &Path, input: &EndpointInput) -> Result<String, EndpointError> {
    let context_length = checked_window(input.context_length)?;
    let (name, base_url, model) = (
        input.name.trim().to_string(),
        input.base_url.trim().to_string(),
        input.model.trim().to_string(),
    );
    if name.is_empty() || base_url.is_empty() {
        return Err(EndpointError::Invalid(
            "An endpoint needs a name and a base URL.".into(),
        ));
    }
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        return Err(EndpointError::Invalid(
            "The base URL starts with http:// or https://.".into(),
        ));
    }
    let guard = crate::config_file::lock();
    let mut config = read_config(data_dir)?;
    let mut providers: Vec<Value> = config
        .get("providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let taken: Vec<String> = providers
        .iter()
        .filter_map(|p| p["id"].as_str().map(str::to_string))
        .collect();
    let wanted_id = input.id.trim().to_string();
    let index = providers
        .iter()
        .position(|p| !wanted_id.is_empty() && p["id"] == wanted_id.as_str());
    let id = match index {
        Some(_) => wanted_id,
        None => new_id(&name, &taken),
    };
    let mut entry = index
        .map(|i| providers[i].clone())
        .unwrap_or_else(|| json!({}));
    entry["id"] = json!(id);
    entry["name"] = json!(name);
    entry["base_url"] = json!(base_url.trim_end_matches('/'));
    entry["discover_models"] = json!(input.discover_models);
    entry["default_model"] = if model.is_empty() {
        Value::Null
    } else {
        json!(model)
    };
    if let Some(models) = &input.models {
        entry["models"] = json!(models);
    }
    entry["context_length"] = context_length.map_or(Value::Null, |n| json!(n));
    // Only when the page sent it: an older page that has no such field must not wipe the limit.
    if let Some(limit) = input.daily_request_limit {
        entry["daily_request_limit"] = limit.filter(|n| *n > 0).map_or(Value::Null, |n| json!(n));
    }
    if let Some(key) = input.api_key.as_deref().filter(|k| !k.trim().is_empty()) {
        store_key(&id, Some(key.trim()))?;
    }
    match index {
        Some(i) => providers[i] = entry,
        None => providers.push(entry),
    }
    config.insert("providers".into(), json!(providers));
    write_config(data_dir, &config)?;
    remember(data_dir, &id, &name, base_url.trim_end_matches('/'));
    drop(guard);
    if input.make_default {
        let model = if model.is_empty() {
            Settings::load(data_dir)
                .provider(&id)
                .and_then(|p| p.models.first().cloned())
                .unwrap_or_default()
        } else {
            model
        };
        save_default(data_dir, &id, &model).map_err(|e| failed(format!("{e:#}")))?;
    }
    Ok(id)
}

/// Removes the endpoint and its stored key. The default moves to the first endpoint left.
pub async fn delete(data_dir: &Path, id: &str) -> Result<(), EndpointError> {
    let was_default = Settings::load(data_dir).provider.as_deref() == Some(id);
    {
        let _guard = crate::config_file::lock();
        let mut config = read_config(data_dir)?;
        let mut providers: Vec<Value> = config
            .get("providers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let Some(removed) = providers.iter().find(|p| p["id"] == id).cloned() else {
            return Err(EndpointError::NotFound(format!("No endpoint {id}.")));
        };
        providers.retain(|p| p["id"] != id);
        config.insert("providers".into(), json!(providers));
        write_config(data_dir, &config)?;
        let text = |key: &str| removed[key].as_str().unwrap_or_default();
        remember(data_dir, id, text("name"), text("base_url"));
    }
    let _ = store_key(id, None);
    // The default moves to the first endpoint left, with a model it serves.
    if was_default {
        let settings = Settings::load(data_dir);
        match settings.providers.first() {
            Some(next) => {
                let model = starting_model(next, &settings).await;
                let _ = save_default(data_dir, &next.id, &model);
            }
            None => {
                let _guard = crate::config_file::lock();
                if let Ok(mut config) = read_config(data_dir) {
                    config.insert("provider".into(), Value::Null);
                    config.insert("model".into(), Value::Null);
                    let _ = write_config(data_dir, &config);
                }
            }
        }
    }
    Ok(())
}

/// The model an endpoint starts with as the default: its saved one, else its first configured
/// one, else the current model when it's already the default, else the first it lists.
async fn starting_model(provider: &ProviderSettings, settings: &Settings) -> String {
    if let Some(model) = provider
        .default_model
        .clone()
        .or_else(|| provider.models.first().cloned())
    {
        return model;
    }
    if settings.provider.as_deref() == Some(provider.id.as_str())
        && let Some(model) = settings.model.clone().filter(|m| !m.is_empty())
    {
        return model;
    }
    provider
        .model_ids()
        .await
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// The endpoint and its model became the default for new sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activated {
    pub provider: String,
    pub model: String,
}

/// Makes the endpoint and its starting model the default for new sessions.
pub async fn activate(data_dir: &Path, id: &str) -> Result<Activated, EndpointError> {
    let settings = Settings::load(data_dir);
    let Some(provider) = settings.provider(id) else {
        return Err(EndpointError::NotFound(format!("No endpoint {id}.")));
    };
    let model = starting_model(provider, &settings).await;
    save_default(data_dir, id, &model).map_err(|e| failed(format!("{e:#}")))?;
    Ok(Activated {
        provider: id.to_string(),
        model,
    })
}

/// One model's own context window (Settings ▸ Models ▸ Context window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelWindow {
    pub provider: String,
    pub model: String,
    pub tokens: usize,
}

/// Every model's own context window, by endpoint then model (as `config.json` lists them).
pub fn model_windows(data_dir: &Path) -> Vec<ModelWindow> {
    Settings::load(data_dir)
        .providers
        .iter()
        .flat_map(|provider| {
            provider.model_settings.iter().filter_map(|(model, set)| {
                Some(ModelWindow {
                    provider: provider.id.clone(),
                    model: model.clone(),
                    tokens: set.context_length?,
                })
            })
        })
        .collect()
}

/// Sets the context window of `model` on endpoint `id` (`Some`), or takes it back (`None` or 0:
/// the endpoint's setting, what it lists, or the default decide again). Stored in the endpoint's
/// entry as `"model_settings": {"<model>": {"context_length": N}}`; other keys there are kept, and
/// an entry left empty is removed. A window out of bounds is refused, nothing is written.
pub fn set_model_context(
    data_dir: &Path,
    id: &str,
    model: &str,
    tokens: Option<u64>,
) -> Result<(), EndpointError> {
    let model = model.trim();
    if model.is_empty() {
        return Err(EndpointError::Invalid("Choose a model.".into()));
    }
    let window = checked_window(tokens)?;
    let _guard = crate::config_file::lock();
    let mut config = read_config(data_dir)?;
    let mut providers: Vec<Value> = config
        .get("providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(entry) = providers.iter_mut().find(|p| p["id"] == id) else {
        return Err(EndpointError::NotFound(format!(
            "There is no endpoint {id}."
        )));
    };
    let Some(entry) = entry.as_object_mut() else {
        return Err(failed(format!(
            "config.json: the endpoint {id} is not an object."
        )));
    };
    // A hand-edited `model_settings` that is not an object can't hold the window: it is
    // replaced (it was ignored when read anyway).
    if !entry.get("model_settings").is_some_and(Value::is_object) {
        entry.insert("model_settings".into(), json!({}));
    }
    let models = entry
        .get_mut("model_settings")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| failed("config.json: model_settings could not be written."))?;
    if !models.get(model).is_some_and(Value::is_object) {
        models.insert(model.to_string(), json!({}));
    }
    if let Some(own) = models.get_mut(model).and_then(Value::as_object_mut) {
        // The synonym a hand edit may have used goes: one key says it.
        own.remove("context_window");
        match window {
            Some(n) => {
                own.insert("context_length".into(), json!(n));
            }
            None => {
                own.remove("context_length");
            }
        }
        if own.is_empty() {
            models.remove(model);
        }
    }
    if models.is_empty() {
        entry.remove("model_settings");
    }
    config.insert("providers".into(), json!(providers));
    write_config(data_dir, &config)
}

/// What asking an endpoint for its models found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validation {
    /// It answered: the URL that worked (maybe with `/v1` added) and its models, sorted.
    Reached { url: String, models: Vec<String> },
    /// Neither the URL nor the URL with `/v1` answered; the last error.
    Unreachable { error: String },
}

/// Asks the endpoint's `/models` (with the key typed, else the stored one of endpoint `id`),
/// trying the URL with `/v1` added when the URL as given doesn't answer.
pub async fn validate(
    data_dir: &Path,
    id: &str,
    base_url: &str,
    api_key: Option<&str>,
) -> Result<Validation, EndpointError> {
    let base_url = base_url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty() {
        return Err(EndpointError::Invalid(
            "Enter the endpoint's base URL.".into(),
        ));
    }
    let api_key = api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
        .or_else(|| {
            Settings::load(data_dir)
                .provider(id)
                .and_then(|p| p.api_key())
        });
    let mut candidates = vec![base_url.clone()];
    if !base_url.ends_with("/v1") {
        candidates.push(format!("{base_url}/v1"));
    }
    let mut last_error = String::new();
    for url in candidates {
        let probe = ProviderConfig {
            id: "probe".into(),
            base_url: url.clone(),
            api_key: api_key.clone(),
        };
        match probe.list_models().await {
            Ok(models) => {
                let mut ids: Vec<String> = models.into_iter().map(|m| m.id).collect();
                ids.sort();
                return Ok(Validation::Reached { url, models: ids });
            }
            Err(e) => last_error = format!("{e:#}"),
        }
    }
    Ok(Validation::Unreachable { error: last_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, url: &str, model: &str) -> EndpointInput {
        EndpointInput {
            name: name.into(),
            base_url: url.into(),
            model: model.into(),
            discover_models: true,
            ..Default::default()
        }
    }

    #[test]
    fn the_daily_request_limit_is_saved_listed_cleared_and_not_wiped_by_an_older_page() {
        let dir = athena_testdir::tempdir().unwrap();
        let edit = |model: &str, limit: Option<Option<u32>>| {
            save(
                dir.path(),
                &EndpointInput {
                    id: "srv".into(),
                    daily_request_limit: limit,
                    ..input("Srv", "http://localhost:1/v1", model)
                },
            )
            .unwrap();
        };
        let limit = || {
            let settings = Settings::load(dir.path());
            settings.provider("srv").unwrap().daily_request_limit
        };
        edit("m", Some(Some(800)));
        assert_eq!(limit(), Some(800));
        assert_eq!(list(dir.path()).endpoints[0].daily_request_limit, Some(800));
        // A page that has no such field (it does not send the key) leaves the limit alone.
        edit("m2", None);
        assert_eq!(limit(), Some(800));
        // Cleared (the page's null, 0 and nonsense arrive here as `Some(None)`).
        edit("m", Some(None));
        assert_eq!(limit(), None);
        // A zero is not a limit either.
        edit("m", Some(Some(800)));
        edit("m", Some(Some(0)));
        assert_eq!(limit(), None);
    }

    #[tokio::test]
    async fn add_edit_default_and_delete_keep_the_rest_of_the_config() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"theme": "One Dark", "providers": [{"id": "ollama", "name": "Ollama", "base_url": "http://localhost:11434/v1"}], "provider": "ollama", "model": "qwen"}"#,
        )
        .unwrap();
        // A new endpoint with fixed models, made the default.
        let id = save(
            dir.path(),
            &EndpointInput {
                models: Some(vec!["m1".into(), "m2".into()]),
                discover_models: false,
                context_length: Some(32768),
                make_default: true,
                ..input("My Server", "http://localhost:8080/v1/", "m1")
            },
        )
        .unwrap();
        assert_eq!(id, "my-server");
        let settings = Settings::load(dir.path());
        assert_eq!(settings.provider.as_deref(), Some("my-server"));
        assert_eq!(settings.model.as_deref(), Some("m1"));
        let mine = settings.provider("my-server").unwrap();
        assert_eq!(mine.base_url, "http://localhost:8080/v1");
        assert_eq!(
            (mine.discover_models, mine.context_length),
            (false, Some(32768))
        );
        let config: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("config.json")).unwrap())
                .unwrap();
        assert_eq!(config["theme"], "One Dark");

        // Editing keeps the id; a window out of bounds is refused; the list shows both.
        save(
            dir.path(),
            &EndpointInput {
                id: "my-server".into(),
                ..input("Renamed", "http://localhost:8080/v1", "m2")
            },
        )
        .unwrap();
        assert_eq!(
            Settings::load(dir.path())
                .provider("my-server")
                .unwrap()
                .name,
            "Renamed"
        );
        let refused = save(
            dir.path(),
            &EndpointInput {
                context_length: Some(500),
                ..input("x", "http://x", "")
            },
        );
        assert!(matches!(refused, Err(EndpointError::Invalid(_))));
        let listed = list(dir.path());
        assert_eq!(listed.endpoints.len(), 2);
        assert_eq!(listed.current.provider, "my-server");

        // Making Ollama the default, then deleting the other endpoint.
        let done = activate(dir.path(), "ollama").await.unwrap();
        assert_eq!(done.provider, "ollama");
        delete(dir.path(), "my-server").await.unwrap();
        assert!(matches!(
            delete(dir.path(), "my-server").await,
            Err(EndpointError::NotFound(_))
        ));
        assert_eq!(Settings::load(dir.path()).providers.len(), 1);
    }

    #[test]
    fn a_bad_endpoint_is_refused_with_its_reason() {
        let dir = athena_testdir::tempdir().unwrap();
        for (name, url) in [("", "http://x"), ("x", ""), ("x", "ftp://x")] {
            assert!(matches!(
                save(dir.path(), &input(name, url, "")),
                Err(EndpointError::Invalid(_))
            ));
        }
        assert!(!dir.path().join("config.json").exists());
    }

    #[test]
    fn a_model_s_window_is_set_kept_by_an_endpoint_edit_and_cleared() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"providers": [{"id": "ollama", "name": "Ollama",
                 "base_url": "http://localhost:11434/v1", "future_key": 1,
                 "model_settings": {"qwen3:32b": {"notes": "mine"}}}],
                "provider": "ollama", "model": "qwen3:32b"}"#,
        )
        .unwrap();
        let window = |model: &str| {
            Settings::load(dir.path())
                .provider("ollama")
                .unwrap()
                .model_window(model)
        };
        set_model_context(dir.path(), "ollama", "qwen3:32b", Some(40_960)).unwrap();
        set_model_context(dir.path(), "ollama", "llama3.2", Some(8_192)).unwrap();
        assert_eq!(window("qwen3:32b"), Some(40_960));
        assert_eq!(
            model_windows(dir.path()),
            [
                ModelWindow {
                    provider: "ollama".into(),
                    model: "llama3.2".into(),
                    tokens: 8_192
                },
                ModelWindow {
                    provider: "ollama".into(),
                    model: "qwen3:32b".into(),
                    tokens: 40_960
                },
            ]
        );
        // Saving the endpoint's own form keeps the models' windows.
        save(
            dir.path(),
            &EndpointInput {
                id: "ollama".into(),
                ..input("Ollama", "http://localhost:11434/v1", "qwen3:32b")
            },
        )
        .unwrap();
        assert_eq!(window("qwen3:32b"), Some(40_960));
        // Out of bounds, or nowhere to put it: refused, nothing changes.
        for bad in [Some(1_000), Some(10_000_001)] {
            assert!(matches!(
                set_model_context(dir.path(), "ollama", "qwen3:32b", bad),
                Err(EndpointError::Invalid(_))
            ));
        }
        assert!(matches!(
            set_model_context(dir.path(), "gone", "m", Some(8_192)),
            Err(EndpointError::NotFound(_))
        ));
        assert_eq!(window("qwen3:32b"), Some(40_960));
        // Cleared: the key goes, what else the model's entry held stays; an empty entry goes.
        set_model_context(dir.path(), "ollama", "qwen3:32b", None).unwrap();
        set_model_context(dir.path(), "ollama", "llama3.2", Some(0)).unwrap();
        assert_eq!(window("qwen3:32b"), None);
        let config: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("config.json")).unwrap())
                .unwrap();
        let entry = &config["providers"][0];
        assert_eq!(
            entry["model_settings"],
            json!({"qwen3:32b": {"notes": "mine"}})
        );
        assert_eq!(entry["future_key"], 1);
        assert!(model_windows(dir.path()).is_empty());
    }

    /// Writers on several threads at once (the Models page, the composer's picker, Providers)
    /// each keep their change: the read-change-write is one at a time.
    #[test]
    fn writers_at_once_lose_nothing() {
        let dir = athena_testdir::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"providers": [{"id": "ollama", "name": "Ollama",
                 "base_url": "http://localhost:11434/v1"}]}"#,
        )
        .unwrap();
        std::thread::scope(|scope| {
            for n in 0..8u64 {
                let dir = dir.path();
                scope.spawn(move || {
                    for round in 0..5u64 {
                        set_model_context(dir, "ollama", &format!("m{n}"), Some(8_192 + round))
                            .unwrap();
                        save_default(dir, "ollama", &format!("m{n}")).unwrap();
                    }
                });
            }
        });
        let windows = model_windows(dir.path());
        assert_eq!(windows.len(), 8, "{windows:?}");
        assert!(windows.iter().all(|w| w.tokens == 8_196), "{windows:?}");
    }

    /// A `config.json` a hand edit broke is not written over: the change is refused with the
    /// reason, and the file stays as the user left it.
    #[test]
    fn a_broken_config_json_is_not_written_over() {
        let dir = athena_testdir::tempdir().unwrap();
        let broken = r#"{"providers": [{"id": "ollama", "name": "Ollama",, }]"#;
        std::fs::write(dir.path().join("config.json"), broken).unwrap();
        let refused = set_model_context(dir.path(), "ollama", "m", Some(8_192)).unwrap_err();
        assert!(refused.message().contains("nothing was saved"), "{refused:?}");
        assert!(save(dir.path(), &input("New", "http://localhost:1/v1", "m")).is_err());
        assert!(save_default(dir.path(), "ollama", "m").is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config.json")).unwrap(),
            broken
        );
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(thousands(1_024), "1,024");
        assert_eq!(thousands(131_072), "131,072");
        assert_eq!(thousands(10_000_000), "10,000,000");
        assert_eq!(thousands(512), "512");
    }

    #[test]
    fn new_ids_are_slugs_and_unique() {
        let taken = vec!["openrouter".to_string()];
        assert_eq!(new_id("OpenRouter", &taken), "openrouter-2");
        assert_eq!(new_id("LM Studio (local)", &taken), "lm-studio-local");
        assert_eq!(new_id("!!!", &taken), "endpoint");
    }

    #[test]
    fn a_host_is_told_without_what_is_typed_before_it() {
        for (url, host) in [
            ("https://openrouter.ai/api/v1", "openrouter.ai"),
            ("http://localhost:11434/v1", "localhost:11434"),
            (
                "https://user:sk-secret@host.example:8443/v1?x=1",
                "host.example:8443",
            ),
            ("host.example", "host.example"),
        ] {
            assert_eq!(host_of(url), host, "{url}");
        }
    }

    #[test]
    fn a_broken_names_file_is_left_as_it_is_and_names_nothing() {
        let dir = athena_testdir::tempdir().unwrap();
        let path = dir.path().join(NAMES_FILE);
        std::fs::write(&path, "{ not json").unwrap();
        remember(dir.path(), "athena-test-x", "X", "http://x.invalid/v1");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        let names = EndpointNames::load(dir.path());
        assert_eq!(names.name("athena-test-x"), "athena-test-x");
        // A readable one keeps what it held beside the new name.
        std::fs::write(&path, r#"{"athena-test-old": {"name": "Old"}}"#).unwrap();
        remember(dir.path(), "athena-test-x", "X", "http://x.invalid/v1");
        let names = EndpointNames::load(dir.path());
        assert_eq!(names.name("athena-test-old"), "Old");
        assert_eq!(names.name("athena-test-x"), "X");
    }
}
