//! What subagents may run on (CP11.23): Settings ▸ General ▸ "Choose models before subagents start"
//! and "Subagent model", and the configured models behind the names `delegate_task` takes. The
//! runtime asks through [`SubagentModels`] (`athena_runtime::child_models::ModelHost`).
//!
//! - **A name is `provider/model`**, by the provider's id. A model's own id may hold `/`, and so may
//!   a provider's, so the longest configured id that fits is the provider.
//! - **Never another provider.** A thread whose provider was removed moves to the default one
//!   ([`Core::provider_for`]); a subagent does not: what was asked for is used, with its own key, or
//!   the call is refused.
//! - **What is unknown** is told apart from what was not asked yet: a model is refused when the
//!   provider's list is fixed or its endpoint listed its models, and it is in neither. One of an
//!   endpoint that does not answer is let through; the endpoint says so itself.

use std::path::Path;
use std::sync::Weak;

use athena_runtime::child_models::{FoundModel, ModelHost};
use athena_tools::PythonActivation;
use athena_tools::model_choice::{ModelPick, effort_id};
use serde_json::json;

use crate::Core;
use crate::providers::{ProviderSettings, Settings};

/// The config record's key of "Choose models before subagents start".
pub const CHOOSE_KEY: &str = "subagents.choose_models";
/// A provider whose endpoint lists more than this is named by its configured models only.
const WHOLE_LIST: usize = 20;

/// The runtime's way to the settings; it does not keep the core alive.
pub(crate) struct SubagentModels(pub(crate) Weak<Core>);

impl ModelHost for SubagentModels {
    fn choose_first(&self) -> bool {
        self.0
            .upgrade()
            .is_some_and(|core| core.config().value(CHOOSE_KEY) != false)
    }

    fn default_pick(&self) -> Option<ModelPick> {
        self.0.upgrade()?.subagent_model()
    }

    fn names(&self) -> Vec<String> {
        self.0
            .upgrade()
            .map(|core| core.subagent_model_names())
            .unwrap_or_default()
    }

    fn parse(&self, name: &str) -> Option<(String, String)> {
        let core = self.0.upgrade()?;
        parse_name(&Settings::load(core.data_dir()), name)
    }

    fn named(&self, name: &str) -> Option<(String, String)> {
        let core = self.0.upgrade()?;
        let settings = Settings::load(core.data_dir());
        core.agent_model(&settings, name)
    }

    fn find(&self, provider: &str, model: &str) -> Result<FoundModel, String> {
        let core = self.0.upgrade().ok_or("Athena is closing.")?;
        let settings = Settings::load(core.data_dir());
        let entry = settings
            .provider(provider)
            .ok_or_else(|| format!("There is no provider \"{provider}\" in Settings."))?;
        if !callable(entry) {
            return Err(format!("The provider \"{provider}\" has no API key."));
        }
        core.ensure_model_facts(provider, model);
        if !core.has_model(&settings, entry, model) {
            return Err(format!("{provider} has no model \"{model}\"."));
        }
        Ok(FoundModel {
            context_length: core.known_context(provider, model),
            supports_vision: core.sends_images(provider, model),
            provider: entry.runtime(),
        })
    }

    fn python(&self, session: &str, folder: &Path) -> Option<PythonActivation> {
        self.0.upgrade()?.python_of_subagent(session, folder)
    }
}

/// Whether requests can go to `provider`: it has a key, or is a server on this machine or the
/// user's own network, which needs none.
pub(crate) fn callable(provider: &ProviderSettings) -> bool {
    athena_llm::discovery::is_local_network(&provider.base_url) || provider.ready()
}

/// The models the user wrote down for `provider`: its default, its list, and the app's default
/// model when it is this provider's.
pub(crate) fn configured(settings: &Settings, provider: &ProviderSettings) -> Vec<String> {
    let active = settings
        .active()
        .filter(|active| active.id == provider.id)
        .and(settings.model.as_ref());
    let mut models: Vec<String> = Vec::new();
    for model in active
        .into_iter()
        .chain(&provider.default_model)
        .chain(&provider.models)
    {
        if !model.is_empty() && !models.contains(model) {
            models.push(model.clone());
        }
    }
    models
}

pub(crate) fn parse_name(settings: &Settings, name: &str) -> Option<(String, String)> {
    settings
        .providers
        .iter()
        .filter_map(|provider| {
            let model = name.strip_prefix(provider.id.as_str())?.strip_prefix('/')?;
            (!model.is_empty()).then(|| (provider.id.clone(), model.to_string()))
        })
        .max_by_key(|(provider, _)| provider.len())
}

impl Core {
    /// Settings' "Subagent model"; `None`: the same as the thread.
    pub fn subagent_model(&self) -> Option<ModelPick> {
        let stored = self.config().value("subagents");
        let text = |key: &str| {
            stored[key]
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        Some(ModelPick {
            provider: text("provider")?.to_string(),
            model: text("model")?.to_string(),
            effort: text("effort").and_then(effort_id).map(str::to_string),
        })
    }

    /// Sets it (`None`: the same as the thread). `false` when it could not be saved.
    pub fn set_subagent_model(&self, pick: Option<&ModelPick>) -> bool {
        let none = ModelPick::default();
        let pick = pick.unwrap_or(&none);
        self.config().save(json!({"subagents": {
            "provider": pick.provider,
            "model": pick.model,
            "effort": pick.effort.as_deref().unwrap_or_default(),
        }}))
    }

    /// Whether `provider` has `model`, as far as is known: written down for it, listed by its
    /// endpoint, or not to be told because the endpoint has listed nothing yet.
    pub(crate) fn has_model(
        &self,
        settings: &Settings,
        provider: &ProviderSettings,
        model: &str,
    ) -> bool {
        if configured(settings, provider).iter().any(|m| m == model) {
            return true;
        }
        let listed = self.listed_models(&provider.id, &provider.base_url);
        crate::fallback::model_possible(provider, model)
            && (listed.is_empty() || listed.iter().any(|m| m == model))
    }

    /// The models a `delegate_task` call may name: of every provider that can be called the ones
    /// written down, and the ones its endpoint listed so far when they are few. No endpoint is
    /// asked. Blocking (the keys).
    pub fn subagent_model_names(&self) -> Vec<String> {
        let settings = Settings::load(self.data_dir());
        let mut names = Vec::new();
        for provider in settings.providers.iter().filter(|p| callable(p)) {
            let mut models = configured(&settings, provider);
            let listed = self.listed_models(&provider.id, &provider.base_url);
            if listed.len() <= WHOLE_LIST {
                for model in listed {
                    if !models.contains(&model) {
                        models.push(model);
                    }
                }
            }
            names.extend(
                models
                    .iter()
                    .map(|model| format!("{}/{model}", provider.id)),
            );
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(json: serde_json::Value) -> Settings {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn a_name_is_the_longest_provider_id_that_fits_and_the_rest() {
        let provider =
            |id: &str| json!({"id": id, "name": id, "base_url": "http://localhost:1/v1"});
        let settings = settings(json!({"providers": [
            provider("router"), provider("router/eu"), provider("local"),
        ]}));
        let parsed = |name| parse_name(&settings, name);
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(
            parsed("router/qwen/qwen3:free"),
            pair("router", "qwen/qwen3:free")
        );
        assert_eq!(parsed("router/eu/m"), pair("router/eu", "m"));
        assert_eq!(parsed("local/m"), pair("local", "m"));
        for unknown in ["local", "local/", "localm", "other/m", "m", ""] {
            assert_eq!(parsed(unknown), None, "{unknown}");
        }
    }
}
