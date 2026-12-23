//! Adapt (the Staging page): one side request that fits a waiting change to a text that has
//! changed since it was staged.
//!
//! The user presses it on a change in real conflict; most changed texts need no model
//! (`athena_tools::staging::rebase`). The model gets the change as it was staged, why it waits and
//! the current text ([`message`]), and answers with a JSON object ([`parse`]). What it may change
//! and what its answer becomes is `athena_tools::staging::adapt`: a **new staged item** in the
//! place of the old one, with a fresh diff, the same source and the same reason. Nothing here
//! applies anything.
//!
//! - One request, and one more when the answer can't be read or does not pass the checks (the
//!   model is told why). Both count as `adapt` in the ledger; the governor holds them back below
//!   5% of the day's quota, with its reason, since the user is there to read it.
//! - "Already in the file" is noted on the item, which stays for the user to discard.
//! - Whatever goes wrong (no quota, a failed request, an unusable answer, a text that moved on
//!   meanwhile) is one sentence for the user, and the waiting change stays as it was.
//! - A text with something like a secret in it is not sent, and nothing longer than
//!   [`JOB_TOKENS`] (less in a small window): a cut text would come back as a shorter file.

use std::sync::Arc;

use athena_llm::base::Provider;
use athena_llm::conversation::message::Message;
use athena_llm::model::ModelConfig;
use athena_llm::observer::Purpose;
use athena_tools::staging::adapt::{self, Change, Material, Now, Unusable};
use athena_tools::staging::rebase::Fit;
use athena_tools::staging::{StagedItem, display_line};
use serde_json::Value;

use crate::curator::learn_limit;
use crate::review_once::contract::{MAX_WHY, extract};
use crate::review_once::packet::{cut_to_tokens, estimate_tokens};
use crate::review_once::{MAX_REPAIR_REASON, REPAIR_QUOTE_TOKENS, REQUEST_TIMEOUT, reply_text};
use crate::{CuratorModel, Runtime, effort_request_params, governor};

/// The most the message may take, in (estimated) tokens, before the model's window decides.
const JOB_TOKENS: usize = 24_000;

/// What Adapt did.
#[derive(Debug, Clone, PartialEq)]
pub enum AdaptOutcome {
    /// The new item, in the place of the one that was asked about.
    New(StagedItem),
    /// The current text says it already: noted on the item, which still waits.
    Already,
}

/// A readable answer.
#[derive(Debug, Clone, PartialEq)]
enum Reply {
    Change(Vec<Change>),
    Already,
    Cannot(String),
}

/// Reads an answer. `Err`: malformed (the one repair request is worth it).
fn parse(text: &str) -> Result<Reply, String> {
    let value = extract(text)?;
    let object = value.as_object().ok_or("the reply is not an object")?;
    let known = |keys: &[&str], object: &serde_json::Map<String, Value>| {
        match object.keys().find(|k| !keys.contains(&k.as_str())) {
            Some(k) => Err(format!("unknown field '{}'", k.chars().take(40).collect::<String>())),
            None => Ok(()),
        }
    };
    known(&["action", "changes", "why"], object)?;
    let string = |object: &serde_json::Map<String, Value>, key: &str| match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("'{key}' must be a string")),
    };
    let why: String = string(object, "why")?
        .unwrap_or_default()
        .chars()
        .take(MAX_WHY)
        .collect();
    let items = match object.get("changes") {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(items)) => items.as_slice(),
        Some(_) => return Err("'changes' must be a list".into()),
    };
    match string(object, "action")?.as_deref() {
        Some("change") => {}
        Some("already" | "cannot") if !items.is_empty() => {
            return Err("'changes' must be empty unless the action is \"change\"".into());
        }
        Some("already") => return Ok(Reply::Already),
        Some("cannot") => return Ok(Reply::Cannot(why)),
        Some(other) => {
            let other: String = other.chars().take(20).collect();
            return Err(format!("unknown action '{other}'"));
        }
        None => return Err("'action' is missing".into()),
    }
    let changes = items
        .iter()
        .map(|item| {
            let item = item.as_object().ok_or("each change must be an object")?;
            known(&["file", "entry", "old", "new", "content"], item)?;
            let entry = match item.get("entry") {
                None | Some(Value::Null) => None,
                Some(n) => Some(
                    n.as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or("'entry' must be a number")?,
                ),
            };
            Ok(Change {
                file: string(item, "file")?,
                entry,
                old: string(item, "old")?,
                new: string(item, "new")?,
                content: string(item, "content")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Reply::Change(changes))
}

/// The request's text, within `budget_tokens`. `Err`: why it can't be asked.
fn message(material: &Material, budget_tokens: usize) -> Result<String, String> {
    let mut parts: Vec<(String, &str)> = Vec::new();
    let mut text = String::from("# The change as it was proposed\n\n");
    if !material.reason.trim().is_empty() {
        text.push_str(&format!("It waits because: {}\n\n", display_line(&material.reason)));
    }
    parts.push(("proposed-change".into(), &material.diff));
    let mut notes = String::new();
    match &material.now {
        Now::Skill { files, removals } => {
            for file in files {
                match &file.text {
                    Some(now) => parts.push((format!("current-file path=\"{}\"", file.path), now)),
                    None => notes.push_str(&format!("The file {} does not exist.\n", file.path)),
                }
            }
            for removal in removals {
                notes.push_str(&format!("The change also {removal}: that goes with it as it is.\n"));
            }
        }
        Now::Memory { changes, entries } => {
            notes.push_str("The changes whose entry is no longer there:\n");
            for (i, change) in changes.iter().enumerate() {
                notes.push_str(&format!("{}. It {change}.\n", i + 1));
            }
            notes.push_str("\nThe entries as they are now, by number:\n");
            for (i, entry) in entries.iter().enumerate() {
                notes.push_str(&format!("{}. {}\n", i + 1, Value::from(entry.as_str())));
            }
        }
    }
    for (i, (tag, body)) in parts.iter().enumerate() {
        let name = tag.split(' ').next().unwrap_or_default();
        if body.contains(&format!("</{name}")) {
            return Err("The text holds a marker of the request itself, so it can't be sent.".into());
        }
        if i == 1 {
            text.push_str("# The text as it is now\n\n");
        }
        text.push_str(&format!("<{tag}>\n{}\n</{name}>\n\n", body.trim_end_matches('\n')));
    }
    text.push_str(&notes);
    text.push_str("\nAnswer with the JSON object.\n");
    let size = estimate_tokens(&text);
    if size > budget_tokens {
        return Err(format!(
            "The text is too long for this (about {size} tokens; {budget_tokens} fit). Make the change by hand, or discard it."
        ));
    }
    Ok(text)
}

/// What a message may take in a model whose window is `context_length`: the answer, the repair
/// request and the instructions need room too.
fn budget(context_length: Option<usize>) -> usize {
    let fixed = estimate_tokens(&athena_prompts::adapt::adapt_prompt())
        + estimate_tokens(&athena_prompts::adapt::adapt_repair(&"x".repeat(MAX_REPAIR_REASON)))
        + REPAIR_QUOTE_TOKENS;
    match context_length {
        Some(window) if window > 0 => JOB_TOKENS.min(window.saturating_sub(fixed) / 2),
        _ => JOB_TOKENS,
    }
}

async fn send(
    llm: &Arc<dyn Provider>,
    config: &ModelConfig,
    messages: &[Arc<Message>],
) -> Result<String, String> {
    let system = athena_prompts::adapt::adapt_prompt();
    match tokio::time::timeout(REQUEST_TIMEOUT, llm.complete(config, &system, messages, &[])).await {
        Ok(Ok((reply, _usage))) => Ok(reply_text(&reply)),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err(format!(
            "no answer within {} minutes",
            REQUEST_TIMEOUT.as_secs() / 60
        )),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(format!("It did not finish: {e}.")))
}

impl Runtime {
    /// Has `model` fit the waiting change `id` to the text as it is now (the module doc). `Err` is
    /// a sentence for the user; the change then waits as it did.
    pub async fn adapt_staged(&self, id: &str, model: &CuratorModel) -> Result<AdaptOutcome, String> {
        let (staging, memory, skills) = (self.staging(), self.memory.clone(), self.skills.clone());
        let (item, material) = {
            let (staging, memory, skills) = (staging.clone(), memory.clone(), skills.clone());
            let id = id.to_string();
            blocking(move || {
                let item = staging
                    .get(&id)
                    .ok_or("This change no longer waits. It may already have been applied or discarded.")?;
                match staging.refresh(&item, &memory, &skills).fit {
                    fit if adapt::wanted(&fit) => {}
                    Fit::Conflict { why, .. } => return Err(why),
                    _ => return Err("This change needs no adapting. Read its diff again.".into()),
                }
                let material = adapt::material(&item, &memory, &skills)?;
                Ok((item, Arc::new(material)))
            })
            .await?
        };
        let provider_id = model.provider.id.clone();
        if let governor::Verdict::Deny(why) = self.governor().check(&provider_id, Purpose::Adapt) {
            return Err(why);
        }
        let text = message(&material, budget(model.options.context_length))?;
        let llm = model
            .provider
            .provider_with(self.budget().http_retries)
            .map_err(|e| format!("{e:#}"))?;
        let mut config =
            ModelConfig::new(&model.model).with_context_limit(model.options.context_length);
        if let Some(effort) = model.options.effort.as_deref() {
            config = config
                .with_merged_request_params(effort_request_params(&model.provider.base_url, effort));
        }
        let mut messages = vec![Arc::new(Message::user().with_text(text))];
        let mut repaired = false;
        loop {
            let sent = self
                .ledger
                .scoped(Purpose::Adapt, None, send(&llm, &config, &messages))
                .await;
            let answer = sent.map_err(|error| {
                learn_limit(&self.ledger, &provider_id, &error);
                format!("The request failed: {error}")
            })?;
            let why = match parse(&answer) {
                Ok(Reply::Cannot(why)) => {
                    let why = display_line(why.trim());
                    return Err(if why.is_empty() {
                        "The model could not fit this change to the current text.".into()
                    } else {
                        format!("The model could not fit this change to the current text: {why}")
                    });
                }
                Ok(Reply::Already) => {
                    return blocking(move || {
                        staging.mark_already(&item, &material)?;
                        Ok(AdaptOutcome::Already)
                    })
                    .await;
                }
                Ok(Reply::Change(changes)) => {
                    let (staging, memory, skills) =
                        (staging.clone(), memory.clone(), skills.clone());
                    let (item, material) = (item.clone(), material.clone());
                    // The outer error is the user's, the inner one the model's.
                    let made = blocking(move || {
                        match adapt::check(&item, &material, &changes, &memory, &skills) {
                            Ok(adapted) => staging.replace(&item, adapted).map(Ok),
                            Err(Unusable::Answer(why)) => Ok(Err(why)),
                            Err(Unusable::MovedOn(why)) => Err(why),
                        }
                    })
                    .await?;
                    match made {
                        Ok(new) => return Ok(AdaptOutcome::New(new)),
                        Err(why) => why,
                    }
                }
                Err(why) => why,
            };
            if repaired {
                tracing::warn!("adapt: answer unusable after the repair request ({why}); giving up");
                return Err(
                    "The model gave no usable answer. Try again, or make the change by hand.".into(),
                );
            }
            repaired = true;
            tracing::info!("adapt: answer unusable ({why}); one repair request");
            let shown = cut_to_tokens(&answer, REPAIR_QUOTE_TOKENS);
            messages.push(Arc::new(Message::assistant().with_text(
                if shown.trim().is_empty() {
                    "(empty reply)".to_string()
                } else {
                    shown.to_string()
                },
            )));
            let why: String = why.chars().take(MAX_REPAIR_REASON).collect();
            messages.push(Arc::new(
                Message::user().with_text(athena_prompts::adapt::adapt_repair(&why)),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_three_answers_read_and_anything_else_says_why() {
        let read = |value: Value| parse(&value.to_string());
        let change = read(json!({"action": "change", "why": "w", "changes": [
            {"file": "a/SKILL.md", "old": "x", "new": ""}, {"entry": 2, "content": "y"}]}));
        let Ok(Reply::Change(changes)) = change else { panic!("{change:?}") };
        assert_eq!(changes[0].new.as_deref(), Some(""), "deleting text is a change");
        assert_eq!((changes[1].entry, changes[1].content.as_deref()), (Some(2), Some("y")));
        assert_eq!(read(json!({"action": "already", "changes": [], "why": ""})), Ok(Reply::Already));
        assert_eq!(read(json!({"action": "cannot", "why": "gone"})), Ok(Reply::Cannot("gone".into())));
        // A fence or a sentence around it is forgiven.
        assert_eq!(parse("Here:\n```json\n{\"action\": \"already\"}\n```"), Ok(Reply::Already));
        for (bad, says) in [
            (json!({"action": "apply"}), "unknown action"),
            (json!({"changes": []}), "'action' is missing"),
            (json!({"action": "change", "changes": "x"}), "must be a list"),
            (json!({"action": "change", "changes": ["x"]}), "must be an object"),
            (json!({"action": "change", "changes": [{"path": "x"}]}), "unknown field"),
            (json!({"action": "change", "changes": [{"entry": -1}]}), "must be a number"),
            (json!({"action": "already", "changes": [{"entry": 1}]}), "must be empty"),
            (json!({"action": "change", "apply": true}), "unknown field"),
        ] {
            let why = read(bad.clone()).unwrap_err();
            assert!(why.contains(says), "{bad}: {why}");
        }
        assert!(parse("I would rather not.").is_err());
    }

    #[test]
    fn a_small_window_leaves_room_for_the_answer() {
        assert_eq!(budget(None), JOB_TOKENS);
        assert_eq!(budget(Some(1_000_000)), JOB_TOKENS);
        assert!(budget(Some(8_192)) < 4_096);
        assert_eq!(budget(Some(100)), 0);
    }
}
