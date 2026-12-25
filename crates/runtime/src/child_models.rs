//! Which model, provider and effort each subagent runs on (CP11.23).
//!
//! **The order:** what the user picked in the panel, else the task's `model` and `effort`, else
//! Settings' "Subagent model", else the thread's own. Every step but the last names a provider the
//! user configured; what a name means (its address, its key, its window) is the core's to say
//! ([`ModelHost`]) and is read when the subagents start, by the provider's own id. A provider that
//! is not there any more is an error the agent reads, never another provider in its place: a key
//! must not reach an address it was not given for.
//!
//! **The thread's own model** is what the turn runs on, taken from the turn and not looked up
//! again: it needs no host, and the children share the turn's client.
//!
//! **What the tool's description lists** ([`ChildModels::listed`]) is written down when the thread
//! first needs it and stays for the thread's life: the tool list is part of the cached prompt.
//!
//! Everything here blocks (files, the credential store, sometimes an endpoint asked for its
//! models): `delegate.rs` calls it off the async workers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use athena_llm::base::Provider;
use athena_llm::observer::Purpose;
use athena_tools::model_choice::{EFFORTS, ModelPick, effort_id, wire_effort};
use athena_tools::PythonActivation;
use serde_json::Value;

use crate::delegate::BasePrompt;
use crate::governor::{Governor, Verdict};
use crate::session::OpenSession;
use crate::{AuxModels, ProviderConfig, budget, compress};

/// Where `delegate_task`'s description says which models there are, before its last sentence.
const POINTER: &str = "Details: skill_view";
/// How many models the description names, and a refusal.
const LISTED: usize = 40;

/// A configured model, ready to be asked.
#[derive(Debug, Clone)]
pub struct FoundModel {
    pub provider: ProviderConfig,
    pub context_length: Option<usize>,
    pub supports_vision: bool,
}

/// What the runtime asks the app about subagents' models: Settings and the configured providers.
/// The calls block.
pub trait ModelHost: Send + Sync {
    /// "Choose models before subagents start".
    fn choose_first(&self) -> bool;
    /// "Subagent model"; `None`: the same as the thread.
    fn default_pick(&self) -> Option<ModelPick>;
    /// The configured models by name (`provider/model`), without asking an endpoint.
    fn names(&self) -> Vec<String>;
    /// The provider and the model a name (`provider/model`) means.
    fn parse(&self, name: &str) -> Option<(String, String)>;
    /// The configured model an agent file's `model` means (CP11.26): a name, else a model id some
    /// configured provider has.
    fn named(&self, name: &str) -> Option<(String, String)> {
        self.parse(name)
    }
    /// The model as configured now, with its provider's key; why not, when it cannot be used.
    fn find(&self, provider: &str, model: &str) -> Result<FoundModel, String>;
    /// The Python environment a subagent of `session` gets in `folder`: the thread's where the
    /// thread works, else only one picked for that folder.
    fn python(&self, session: &str, folder: &Path) -> Option<PythonActivation>;
}

/// The model the thread's turn runs on.
pub struct TurnModel {
    pub llm: Arc<dyn Provider>,
    pub provider: ProviderConfig,
    pub model: String,
    /// As a request carries it.
    pub effort: Option<String>,
    pub context_length: Option<usize>,
    pub supports_vision: bool,
    pub summarizer: compress::Summarizer,
}

/// Everything one subagent's requests need.
#[derive(Clone)]
pub struct ChildModel {
    pub pick: ModelPick,
    pub llm: Arc<dyn Provider>,
    pub context_length: Option<usize>,
    pub supports_vision: bool,
    pub effort_params: Option<HashMap<String, Value>>,
    /// Who writes its compaction summaries: the side job's model, else its own.
    pub summarizer: compress::Summarizer,
    /// The thread's prompt without memory, written for this model.
    pub base_prompt: Arc<str>,
}

/// How the subagents of a turn get their models.
pub struct ChildModels {
    pub turn: TurnModel,
    pub aux: AuxModels,
    pub budget: budget::BudgetKnobs,
    pub base_prompt: BasePrompt,
    pub host: Option<Arc<dyn ModelHost>>,
    /// The turn's front end shows the panel (`TurnOptions::asks_child_models`).
    pub asks: bool,
    pub governor: Governor,
}

impl ChildModels {
    /// The thread's own model.
    pub fn own(&self) -> ModelPick {
        let effort = self.turn.effort.as_deref();
        ModelPick {
            provider: self.turn.provider.id.clone(),
            model: self.turn.model.clone(),
            effort: effort.map(|e| effort_id(e).unwrap_or(e).to_string()),
        }
    }

    /// What a task that names nothing runs on, and what to tell the user when Settings' model
    /// cannot be used.
    pub fn default_pick(&self) -> (ModelPick, Option<String>) {
        let own = self.own();
        let Some(host) = &self.host else {
            return (own, None);
        };
        match host.default_pick() {
            None => (own, None),
            Some(pick) if pick.same_model(&own) => (pick, None),
            Some(pick) => match host.find(&pick.provider, &pick.model) {
                Ok(_) => (pick, None),
                Err(why) => (
                    own,
                    Some(format!(
                        "The subagent model in Settings cannot be used: {why} The thread's model is used instead."
                    )),
                ),
            },
        }
    }

    /// Whether the user is asked before subagents start.
    pub fn choose_first(&self) -> bool {
        self.asks && self.host.as_ref().is_some_and(|host| host.choose_first())
    }

    /// Task `index`'s model: what it names over `default`. An unknown name is refused with the
    /// list, for the agent to correct its call.
    pub fn of_task(
        &self,
        index: usize,
        task: &Value,
        default: &ModelPick,
    ) -> Result<ModelPick, String> {
        let text = |key: &str| match task.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.trim()).filter(|t| !t.is_empty())),
            Some(_) => Err(format!("Task {index}: `{key}` must be a string.")),
        };
        let own = self.own();
        let mut pick = match text("model")? {
            None => default.clone(),
            Some(name) if name == default.name() => default.clone(),
            Some(name) if name == own.name() => own,
            Some(name) => {
                let named = self.host.as_ref().and_then(|host| {
                    let (provider, model) = host.parse(name)?;
                    Some(host.find(&provider, &model).map(|_| ModelPick {
                        provider,
                        model,
                        effort: None,
                    }))
                });
                match named {
                    Some(Ok(pick)) => pick,
                    Some(Err(why)) => {
                        return Err(format!("Task {index}: {why} {}", self.choices()));
                    }
                    None => {
                        return Err(format!(
                            "Task {index}: there is no model \"{name}\". {}",
                            self.choices()
                        ));
                    }
                }
            }
        };
        if let Some(effort) = text("effort")? {
            let known = effort_id(effort).ok_or_else(|| {
                format!(
                    "Task {index}: there is no effort \"{effort}\". Use one of: {}.",
                    EFFORTS.join(", ")
                )
            })?;
            pick.effort = Some(known.to_string());
        }
        Ok(pick)
    }

    /// The model an agent's file asks for, when it is set up here and can be used.
    pub fn named(&self, name: &str) -> Option<ModelPick> {
        let own = self.own();
        if name == own.name() || name == own.model {
            return Some(own);
        }
        let host = self.host.as_ref()?;
        let (provider, model) = host.named(name)?;
        let pick = ModelPick {
            provider,
            model,
            effort: None,
        };
        if pick.same_model(&own) {
            return Some(own);
        }
        host.find(&pick.provider, &pick.model).ok().map(|_| pick)
    }

    /// The sentence that tells the agent what it can name.
    fn choices(&self) -> String {
        let mut names = vec![self.own().name()];
        for name in self.host.iter().flat_map(|host| host.names()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        format!(
            "Use one of: {}; or leave `model` out.",
            shown_names(&names)
        )
    }

    /// What `pick` needs to run, as its provider is configured now. An error when it cannot be
    /// used, or its provider's daily requests are used up.
    pub fn resolve(&self, pick: &ModelPick) -> Result<ChildModel, String> {
        self.resolve_as(pick, None)
    }

    /// [`Self::resolve`] for a child that goes on with the `prompt` it was sent (CP12.3).
    pub fn resolve_with(&self, pick: &ModelPick, prompt: &str) -> Result<ChildModel, String> {
        self.resolve_as(pick, Some(prompt))
    }

    fn resolve_as(&self, pick: &ModelPick, prompt: Option<&str>) -> Result<ChildModel, String> {
        let own = pick.same_model(&self.own());
        let found = if own {
            None
        } else {
            let host = self.host.as_ref().ok_or("There are no other models here.")?;
            Some(host.find(&pick.provider, &pick.model)?)
        };
        if let Verdict::Deny(why) = self.governor.check(&pick.provider, Purpose::Delegate) {
            return Err(why);
        }
        let turn = &self.turn;
        let (llm, provider, context_length, supports_vision, summarizer) = match found {
            None => (
                turn.llm.clone(),
                turn.provider.clone(),
                turn.context_length,
                turn.supports_vision,
                turn.summarizer.clone(),
            ),
            Some(found) => {
                let llm = found
                    .provider
                    .provider_with(self.budget.http_retries)
                    .map_err(|e| format!("{e:#}"))?;
                let summarizer = crate::summarizer_for(
                    &self.aux,
                    &llm,
                    &pick.model,
                    found.context_length,
                    &self.budget,
                )
                .map_err(|e| format!("{e:#}"))?;
                (
                    llm,
                    found.provider,
                    found.context_length,
                    found.supports_vision,
                    summarizer,
                )
            }
        };
        let base_prompt = match prompt {
            Some(prompt) => prompt.to_string(),
            None => (self.base_prompt)(&provider.id, &pick.model, context_length)
                .map_err(|e| format!("{e:#}"))?,
        };
        Ok(ChildModel {
            effort_params: pick
                .effort
                .as_deref()
                .map(|e| crate::effort_request_params(&provider.base_url, wire_effort(e))),
            pick: pick.clone(),
            llm,
            context_length,
            supports_vision,
            summarizer,
            base_prompt: base_prompt.into(),
        })
    }

    /// [`Self::resolve`] for every task; the same pick is looked up once. The error says which
    /// task it is about, and what else there is.
    pub fn resolve_all(&self, picks: &[ModelPick]) -> Result<Vec<ChildModel>, String> {
        let mut known: Vec<ChildModel> = Vec::new();
        picks
            .iter()
            .enumerate()
            .map(|(index, pick)| {
                if let Some(same) = known.iter().find(|child| child.pick == *pick) {
                    return Ok(same.clone());
                }
                let child = self.resolve(pick).map_err(|why| {
                    // The thread's own provider has no requests to spare: another task for it is
                    // no way out, and naming a dearer provider is not the agent's to try.
                    let own = &self.turn.provider.id;
                    let spent = pick.provider == *own
                        && matches!(
                            self.governor.check(own, Purpose::Delegate),
                            Verdict::Deny(_)
                        );
                    let instead = if spent {
                        "Do the work yourself instead of delegating it.".to_string()
                    } else {
                        self.choices()
                    };
                    format!(
                        "No subagent was started. Task {index} cannot run on {}: {why} {instead}",
                        pick.name(),
                    )
                })?;
                known.push(child.clone());
                Ok(child)
            })
            .collect()
    }

    /// A child's failed request says its provider's daily requests are used up: the ledger learns
    /// the limit, as it does from a turn's.
    pub fn learn_limit(&self, provider: &str, error: &str) {
        self.governor.learn_limit(provider, error);
    }
}

/// `names`, comma-separated, the first [`LISTED`] of them.
fn shown_names(names: &[String]) -> String {
    let shown = names[..names.len().min(LISTED)].join(", ");
    match names.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// The names `delegate_task`'s description gives in this thread: the ones written down, else the
/// configured ones now, written down when `keep` (a request is about to carry them). Blocking.
pub fn listed(
    host: Option<&Arc<dyn ModelHost>>,
    data_dir: &Path,
    open: &OpenSession,
    keep: bool,
) -> String {
    if let Some(known) = open.child_models.get() {
        return known.clone();
    }
    let Some(host) = host else {
        return String::new();
    };
    let session = open.record.lock().id.clone();
    let make = || {
        crate::subagent_log::read_models(data_dir, &session)
            .unwrap_or_else(|| shown_names(&host.names()))
    };
    if !keep {
        return make();
    }
    open.child_models
        .get_or_init(|| {
            let names = make();
            crate::subagent_log::write_models(data_dir, &session, &names);
            names
        })
        .clone()
}

/// `delegate_task`'s description with the models a task may name.
pub fn describe(description: &str, names: &str) -> String {
    if names.is_empty() {
        return description.to_string();
    }
    let list = format!("Models: {names}. ");
    match description.rfind(POINTER) {
        Some(at) => format!("{}{list}{}", &description[..at], &description[at..]),
        None => format!("{description} {}", list.trim_end()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_names_the_models_before_its_pointer() {
        let said = describe("Spawn. Details: skill_view athena-tools-guide", "a/b, c/d");
        assert_eq!(
            said,
            "Spawn. Models: a/b, c/d. Details: skill_view athena-tools-guide"
        );
        assert_eq!(describe("Spawn.", ""), "Spawn.");
        assert_eq!(describe("Spawn.", "a/b"), "Spawn. Models: a/b.");
    }

    #[test]
    fn a_long_list_says_how_many_it_leaves_out() {
        let names: Vec<String> = (0..LISTED + 3).map(|n| format!("p/m{n}")).collect();
        let shown = shown_names(&names);
        assert!(shown.ends_with("p/m39 and 3 more"), "{shown}");
        assert_eq!(shown_names(&names[..2]), "p/m0, p/m1");
    }

    #[test]
    fn the_real_description_keeps_its_pointer_last() {
        let schema = athena_prompts::tools::tool_schema("delegate_task").unwrap();
        let said = describe(&schema.description, "a/b");
        assert!(said.contains("Models: a/b. Details: skill_view athena-tools-guide"));
    }
}
