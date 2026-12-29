//! Reading a stored conversation the way the user sees it: the visible entries (what was typed,
//! the replies with their reasoning, each tool call with its result, the boundary a provider error
//! left), the rows a cut or a rewind names, the turn a finished prompt wrote, and the error a turn
//! ended on with the words that explain it. Typed; the ACP agent's transcript rows
//! (`crates/acp/src/transcript.rs`) are built from these.
//!
//! A context compaction leaves a marker in the chat (`athena_runtime::compress::notice`: a
//! user-only reply holding the summary and the sizes before and after). Its entry carries those
//! sizes ([`MessageEntry::compaction`]) so the app draws it as a divider that lasts (CP10.4); it
//! is derived from what compression already stores, no table of its own.
//!
//! What background work came to (CP11.25) is a message for the model alone; here it is an entry of its
//! own ([`BackgroundEntry`]).
//!
//! [`user_messages`] is the light index of what the user typed (stored row, first words, time):
//! the app's message navigator draws every mark from it, loaded or not (CP10.4).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use athena_agent::retry::CONTINUE_NUDGE;
use athena_llm::conversation::message::{Message, MessageContent, MessageErrorKind};
pub use athena_runtime::agent_loop::INTERRUPTED_CALL;
use athena_tools::background_results::{FinishedJob, JobEnd};
use rmcp::model::Role;
use serde_json::{Value, json};

use crate::loaded::LoadedSkill;

/// The error a turn ended on, as `(kind, text)` from its last message (`ops::ExitOnError`
/// yields a provider error as one): the turn is reported like the failed turn result.
pub fn message_error(messages: &[Message]) -> Option<(MessageErrorKind, String)> {
    let error = messages.last()?.content.iter().find_map(|c| c.as_error())?;
    Some((error.kind, error.message.clone()))
}

/// Which layer of the stack failed and the classifier's code, so
/// the error says what happened in plain words and offers the fitting next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorSurface {
    pub layer: &'static str,
    pub code: &'static str,
    pub retryable: bool,
}

/// The [`ErrorSurface`] of a provider error.
pub fn error_surface(kind: MessageErrorKind, text: &str) -> ErrorSurface {
    use MessageErrorKind as K;
    let (layer, code, retryable) = match kind {
        K::Authentication => ("auth", "auth", false),
        // A quota limit (usage/daily/monthly reached) reproduces on retry; a transient rate
        // limit clears on its own — the same classification `should_retry` uses.
        K::RateLimit => (
            "provider",
            "rate_limit",
            !athena_llm::retry::is_usage_limit(text),
        ),
        K::ServerError => ("provider", "server_error", true),
        K::Network => ("endpoint", "timeout", true),
        K::ContextLengthExceeded => ("provider", "context_overflow", false),
        K::CreditsExhausted => ("billing", "billing", false),
        K::Other => ("provider", "provider_error", true),
    };
    ErrorSurface {
        layer,
        code,
        retryable,
    }
}

/// The copy's `(title, hint)` for a failure code, else its layer.
fn turn_error_copy(code: &str) -> Option<(&'static str, &'static str)> {
    match code {
        "auth" => Some((
            "The model provider rejected the API key",
            "Fix the key in Settings ▸ Providers, then retry.",
        )),
        "billing" => Some((
            "The model provider reports no credit left",
            "Top up the account or switch provider, then retry.",
        )),
        "rate_limit" => Some((
            "The model provider is rate-limiting requests",
            "Wait a moment, then retry.",
        )),
        "server_error" => Some((
            "The model provider had an internal error",
            "Wait a moment, then retry.",
        )),
        "timeout" => Some((
            "The model provider did not answer in time",
            "Try again; if it keeps happening, switch provider.",
        )),
        "context_overflow" => Some((
            "The conversation is too long for this model",
            "Run /compact in the app, then retry.",
        )),
        _ => None,
    }
}

/// The account of a turn that produced no reply: title, what it
/// means for the user, the raw provider detail on its own line, and the next step.
pub fn turn_error_text(kind: MessageErrorKind, detail: &str, provider: &str) -> String {
    let surface = error_surface(kind, detail);
    let (title, hint) = turn_error_copy(surface.code)
        .or_else(|| turn_error_copy(surface.layer))
        .unwrap_or(("The request failed", "Retry, or switch provider."));
    // A quota limit reproduces on retry: the next step is the reset or another provider.
    let hint = if !surface.retryable && surface.code == "rate_limit" {
        "The limit resets on its own; switch provider to keep going."
    } else {
        hint
    };
    let identity = if provider.is_empty() {
        String::new()
    } else {
        format!(" ({provider})")
    };
    let mut detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    // By characters: a byte cut can land inside a multi-byte one (a provider error in Chinese,
    // say) and `String::truncate` panics there.
    if detail.chars().count() > 400 {
        detail = detail.chars().take(399).collect();
        detail.push('\u{2026}');
    }
    [format!("{title}{identity}. Your message was not answered.")]
        .into_iter()
        .chain((!detail.is_empty()).then(|| format!("Details: {detail}")))
        .chain(std::iter::once(hint.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Who wrote a visible message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
}

/// The provider error a turn ended on, kept on its boundary entry so a reopened session shows the
/// error again.
#[derive(Debug, Clone, PartialEq)]
pub struct FailedTurn {
    pub kind: MessageErrorKind,
    pub error: String,
}

/// One tool call and its result (`None` until the result is stored).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolEntry {
    pub name: String,
    /// The call's arguments; `{"error": ...}` for a call the model sent malformed.
    pub args: Value,
    pub call_id: String,
    pub result: Option<String>,
    /// The result is the tool's error ([`tool_result_is_error`]); false while there is none.
    pub is_error: bool,
    /// Seconds since the epoch.
    pub timestamp: f64,
}

/// A visible message: what the user typed (without the context the index attached, a loaded
/// skill shown as its command), or a reply with its reasoning, or a failed turn's boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageEntry {
    pub speaker: Speaker,
    pub text: String,
    pub reasoning: Option<String>,
    pub timestamp: f64,
    /// The stored row ([`row_id`]): what a restore, an edit or a branch names.
    pub row_id: usize,
    pub failed_turn: Option<FailedTurn>,
    /// The marker a context compaction left (its text is the summary): the sizes it went
    /// between. `None` for every other message.
    pub compaction: Option<Compaction>,
    /// The skills a user message brought in: attached to it, or loaded by its text
    /// ([`crate::loaded::in_prompt`]). Empty for a reply.
    pub skills: Vec<LoadedSkill>,
}

/// What a context compaction did, read from the marker it stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compaction {
    /// The request's estimated size before and after, in tokens.
    pub tokens_before: usize,
    pub tokens_after: usize,
}

/// One message the user typed, for the app's message navigator: its stored row ([`row_id`]),
/// its first words as shown (the context the runtime attached left out) and when it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMessage {
    pub row: usize,
    pub text: String,
    /// Milliseconds since the epoch.
    pub at_ms: i64,
    /// The thread was compacted after it: it can't be edited (`edit_prompt.rs`).
    pub compacted: bool,
}

/// How many characters of a message [`user_messages`] keeps: more than a navigator card shows.
pub const FIRST_WORDS: usize = 200;

/// The background work the agent was told of at this point (`athena_runtime::background`).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundEntry {
    /// In the order the jobs ended.
    pub jobs: Vec<FinishedJob>,
    /// It started a turn that nobody typed a message for.
    pub starts_turn: bool,
}

/// How a background job ended, as a thread says it.
pub fn background_words(end: JobEnd) -> &'static str {
    match end {
        JobEnd::Completed => "Background task finished",
        JobEnd::Failed => "Background task failed",
        JobEnd::Stopped => "Background task stopped",
        JobEnd::Closed => "Background task ended when Athena was closed",
    }
}

/// What a thread says of a background job the agent was told of.
pub fn background_line(job: &FinishedJob) -> String {
    format!("{}: {}", background_words(job.end), job.name)
}

/// One entry of the conversation as the user sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Tool(ToolEntry),
    Message(MessageEntry),
    Background(BackgroundEntry),
}

impl Entry {
    /// The stored row of a message entry (a tool call and background work have none of their own).
    pub fn row_id(&self) -> Option<usize> {
        match self {
            Entry::Message(message) => Some(message.row_id),
            Entry::Tool(_) | Entry::Background(_) => None,
        }
    }
}

/// The failed-turn notice a boundary shows.
const NOT_COMPLETED: &str = "This turn did not complete. Some actions may have already run; verify their effects before resending.";
const NOT_PROCESSED: &str =
    "Your request was not processed. Send it again if you still want me to carry it out.";

/// The stored messages as the user sees them: user and assistant text, each tool call with
/// its result filled in from the later message that carries it, and the background work the agent
/// was told of. What went in with a typed message is stored before it and listed after it, as part of the
/// turn that message started (which is also where a live turn shows it).
pub fn entries(messages: &[Message]) -> Vec<Entry> {
    let mut out = Vec::new();
    // Tool results arrive in a later message; they're filled into their call's entry.
    let mut calls: HashMap<String, usize> = HashMap::new();
    // The last reply with text: its entry and its stored message.
    let mut reply: Option<(usize, usize)> = None;
    // A compaction leaves the messages it takes from the model in place, and may put copies of some
    // further on: a job is listed once, where it was told.
    let mut told: HashSet<String> = HashSet::new();
    let mut before_prompt: Option<Entry> = None;
    for (index, message) in messages.iter().enumerate() {
        if let Some(mut jobs) = athena_runtime::background::jobs(message) {
            jobs.retain(|job| told.insert(job.id.clone()));
            if jobs.is_empty() {
                continue;
            }
            let entry = Entry::Background(BackgroundEntry {
                jobs,
                starts_turn: athena_agent::operation::starts_turn(message),
            });
            let prompt = messages.get(index + 1).is_some_and(is_typed);
            if prompt && athena_runtime::background::is_with_prompt(message) {
                before_prompt = Some(entry);
            } else {
                out.push(entry);
            }
            continue;
        }
        if !message.is_user_visible() {
            continue;
        }
        let timestamp = message.created as f64;
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut failed_turn = None;
        for content in &message.content {
            match content {
                MessageContent::Text(t) => text.push_str(&without_think_tags(&t.text)),
                MessageContent::Thinking(t) => reasoning.push_str(&t.thinking),
                MessageContent::ToolRequest(request) => {
                    let (name, args) = match &request.tool_call {
                        Ok(call) => (
                            call.name.to_string(),
                            call.arguments
                                .clone()
                                .map(Value::Object)
                                .unwrap_or_default(),
                        ),
                        Err(error) => ("invalid tool call".into(), json!({"error": error.message})),
                    };
                    calls.insert(request.id.clone(), out.len());
                    out.push(Entry::Tool(ToolEntry {
                        name,
                        args,
                        call_id: request.id.clone(),
                        result: None,
                        is_error: false,
                        timestamp,
                    }));
                }
                MessageContent::ToolResponse(response) => {
                    let result = tool_result_text(content);
                    if let Some(Entry::Tool(tool)) =
                        calls.get(&response.id).and_then(|&at| out.get_mut(at))
                    {
                        tool.result = Some(result);
                        tool.is_error = tool_result_is_error(content);
                    }
                }
                // A provider error the turn ended on: the boundary entry. It gets the short
                // failed-turn notice as its text; the account itself lives on the live turn.
                MessageContent::Error(error) if message.role == Role::Assistant => {
                    text.push_str(if turn_called_a_tool(&messages[..=index]) {
                        NOT_COMPLETED
                    } else {
                        NOT_PROCESSED
                    });
                    failed_turn = Some(FailedTurn {
                        kind: error.kind,
                        error: error.message.clone(),
                    });
                }
                _ => {}
            }
        }
        if text.trim().is_empty() && reasoning.is_empty() && failed_turn.is_none() {
            continue;
        }
        // The rest of a reply that a broken stream cut off is one with it, as it was while it
        // streamed (the words that asked for it are hidden). New thinking stands between two.
        if message.role == Role::Assistant && reasoning.is_empty() && failed_turn.is_none() {
            if let Some((at, stored)) = reply
                && stored + 2 == index
                && messages[index - 1].as_concat_text() == CONTINUE_NUDGE
                && let Some(Entry::Message(cut_off)) = out.get_mut(at)
            {
                cut_off.text.push_str(&text);
                cut_off.row_id = row_id(index);
                reply = Some((at, index));
                continue;
            }
        }
        let skills = crate::loaded::in_prompt(message);
        let speaker = match message.role {
            Role::User => {
                // The skills and memory the index attached are the model's, not the user's.
                text = athena_runtime::preinject::strip(message, text);
                // A loaded skill shows as the command that loaded it.
                if let Some(command) = crate::commands::typed_command(&text) {
                    text = command;
                }
                Speaker::User
            }
            Role::Assistant => Speaker::Assistant,
        };
        let compaction = athena_runtime::compress::notice(message).map(|notice| Compaction {
            tokens_before: notice.tokens_before,
            tokens_after: notice.tokens_after,
        });
        if message.role == Role::Assistant && failed_turn.is_none() && compaction.is_none() {
            reply = Some((out.len(), index));
        }
        out.push(Entry::Message(MessageEntry {
            speaker,
            text,
            reasoning: (!reasoning.is_empty()).then_some(reasoning),
            timestamp,
            row_id: row_id(index),
            failed_turn,
            compaction,
            skills,
        }));
        out.extend(before_prompt.take());
    }
    out
}

/// The thread's `delegate_task` calls, oldest first, each with its result: what the Subagents tab
/// lists, also those of pages the thread has not loaded (CP12.1).
pub fn delegations(messages: &[Message]) -> Vec<ToolEntry> {
    let mut calls: Vec<ToolEntry> = Vec::new();
    for message in messages.iter().filter(|m| m.is_user_visible()) {
        for content in &message.content {
            match content {
                MessageContent::ToolRequest(request) => {
                    if let Ok(call) = &request.tool_call
                        && call.name == "delegate_task"
                    {
                        calls.push(ToolEntry {
                            name: call.name.to_string(),
                            args: Value::Object(call.arguments.clone().unwrap_or_default()),
                            call_id: request.id.clone(),
                            result: None,
                            is_error: false,
                            timestamp: message.created as f64,
                        });
                    }
                }
                MessageContent::ToolResponse(response) => {
                    if let Some(call) = calls.iter_mut().rfind(|c| c.call_id == response.id) {
                        call.result = Some(tool_result_text(content));
                        call.is_error = tool_result_is_error(content);
                    }
                }
                _ => {}
            }
        }
    }
    calls
}

/// A stored prompt as the thread shows it ([`shown_prompt`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPrompt {
    pub text: String,
    /// The files that went with it, as they are in the session's folder now.
    pub files: Vec<crate::attachments::SentFile>,
    /// The skills and bundles loaded for it: the `/name`s of the text that are skill chips.
    pub skills: Vec<String>,
}

/// A stored user message as the thread shows it: what was typed (without the context the runtime
/// added: the skills and memory the index attached, what an `@` reference expanded to, the image
/// note), a command as the command (`/plan …`, `/init`, `/learn`, a skill), and the files that
/// went with it (their sizes read in `cwd`; blocking). The one reading of a prompt for the thread,
/// the message navigator, find in thread and the retry's check, so they cannot disagree: a command
/// with an `@file` in it was once shown one way and checked another, and every retry of it was
/// refused (CP11.7).
pub fn shown_prompt(message: &Message, cwd: Option<&Path>) -> ShownPrompt {
    let (text, files) = match athena_tools::references::typed_text(message) {
        Some(typed) => crate::attachments::sent_prompt(cwd, typed),
        None => {
            let mut text = String::new();
            for content in &message.content {
                if let MessageContent::Text(t) = content {
                    text.push_str(&without_think_tags(&t.text));
                }
            }
            (athena_runtime::preinject::strip(message, text), Vec::new())
        }
    };
    match crate::commands::typed_prompt(&text) {
        Some(typed) => ShownPrompt {
            text: typed.text,
            files,
            skills: typed.skills,
        },
        None => ShownPrompt {
            text,
            files,
            skills: Vec::new(),
        },
    }
}

/// The messages the user typed, oldest first, as the light index the app's message navigator
/// draws from ([`UserMessage`]). The text is what the thread shows ([`shown_prompt`]); the files
/// attached to a prompt (found in `cwd`) name it when it has no words of its own. Cut to
/// [`FIRST_WORDS`].
pub fn user_messages(messages: &[Message], cwd: Option<&Path>) -> Vec<UserMessage> {
    let compaction = crate::edit_prompt::last_compaction(messages);
    messages
        .iter()
        .enumerate()
        .filter(|(_, message)| is_typed(message))
        .map(|(index, message)| {
            let shown = shown_prompt(message, cwd);
            let mut text = shown.text;
            if text.trim().is_empty() && !shown.files.is_empty() {
                let names: Vec<String> = shown.files.into_iter().map(|file| file.name).collect();
                text = names.join(", ");
            }
            UserMessage {
                row: row_id(index),
                text: first_words(&text, FIRST_WORDS),
                at_ms: message.created.saturating_mul(1000),
                compacted: compaction.is_some_and(|at| at >= index),
            }
        })
        .collect()
}

/// `text` on one line (runs of white space as one space), at most `max` characters.
fn first_words(text: &str, max: usize) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= max {
            return out.chars().take(max).collect();
        }
    }
    out
}

/// Whether the turn that ends `messages` called a tool: a tool may have run before the provider
/// error ended it, which the failed-turn notice says. Only the turn counts: the messages after the
/// last typed one, not the whole conversation.
fn turn_called_a_tool(messages: &[Message]) -> bool {
    messages
        .iter()
        .rev()
        .take_while(|message| !is_typed(message))
        .any(|message| {
            message
                .content
                .iter()
                .any(|c| matches!(c, MessageContent::ToolRequest(_)))
        })
}

/// A tool result as text (its text parts joined by lines; an error's message).
pub fn tool_result_text(content: &MessageContent) -> String {
    match content {
        MessageContent::ToolResponse(response) => match &response.tool_result {
            Ok(result) => result
                .content
                .iter()
                .filter_map(|c| c.as_text().map(|t| t.text.to_string()))
                .collect::<Vec<_>>()
                .join("\n"),
            Err(error) => error.message.to_string(),
        },
        _ => String::new(),
    }
}

/// Whether a tool response is the tool's error: the call failed in the harness (`Err`), or the
/// tool flagged its result (`is_error`, which every tool of ours sets with `success: false`).
pub fn tool_result_is_error(content: &MessageContent) -> bool {
    match content {
        MessageContent::ToolResponse(response) => match &response.tool_result {
            Ok(result) => result.is_error == Some(true),
            Err(_) => true,
        },
        _ => false,
    }
}

/// A stored message's durable row id: its 1-based place in the session's list (the page takes
/// only positive ids).
pub fn row_id(index: usize) -> usize {
    index + 1
}

/// How many stored messages a cut before `row` keeps.
pub fn kept_before_row(row: usize) -> usize {
    row.saturating_sub(1)
}

/// A typed message: the user's text (tool results ride in user messages and don't count).
pub fn is_typed(message: &Message) -> bool {
    message.role == Role::User
        && message.is_user_visible()
        && message
            .content
            .iter()
            .any(|c| matches!(c, MessageContent::Text(t) if !t.text.trim().is_empty()))
}

/// The user's typed prompts, oldest first, as `(row id, text, has an image)`: the turns an editor's
/// `/undo` and `/retry` count (tool results ride in user messages and don't).
pub fn typed_prompts(messages: &[Message]) -> Vec<(usize, String, bool)> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, message)| is_typed(message))
        .map(|(index, message)| {
            let image = message
                .content
                .iter()
                .any(|c| matches!(c, MessageContent::Image(_)));
            (
                row_id(index),
                athena_runtime::preinject::user_text(message),
                image,
            )
        })
        .collect()
}

/// The rows a finished turn wrote (from index `start` on): all of them, its typed rows (the prompt
/// and steers) with their stored messages' ids, and its final reply, so a front end can address
/// them (restore, edit, retry) without reloading the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedTurn {
    pub row_ids: Vec<usize>,
    pub user_row_ids: Vec<usize>,
    /// The stored messages' ids of `user_row_ids`, in their order: what says a row still holds the
    /// message a window showed there (`turns::RetryShown`).
    pub user_message_ids: Vec<Option<String>>,
    pub final_assistant_row_id: Option<usize>,
}

/// Where a turn's rows start among the stored messages: at its prompt, the first typed message
/// after `last_before` (the id of the last message stored when the turn began). Not simply at
/// `first`, how many were stored then: a compaction during the turn adds rows above its prompt (the
/// handoff, stub copies, its notice) and drops older copies, so that place can come to hold an
/// earlier prompt, and a retry of this turn would name that one. `first` is where the search
/// starts when the message is gone or there was none.
pub fn turn_start(messages: &[Message], last_before: Option<&str>, first: usize) -> usize {
    let from = rows_after(messages, last_before, first);
    messages
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, m)| is_typed(m))
        .map_or(from, |(at, _)| at)
}

/// Where the messages after `last_before` start (else at `first`): the rows of a turn that no typed
/// message starts.
pub fn rows_after(messages: &[Message], last_before: Option<&str>, first: usize) -> usize {
    last_before
        .and_then(|id| messages.iter().position(|m| m.id.as_deref() == Some(id)))
        .map_or(first, |at| at + 1)
}

/// The [`PersistedTurn`] of the turn whose rows start at `start`.
pub fn persisted_turn(messages: &[Message], start: usize) -> PersistedTurn {
    let rows: Vec<(usize, &Message)> = messages.iter().enumerate().skip(start).collect();
    PersistedTurn {
        row_ids: rows.iter().map(|(i, _)| row_id(*i)).collect(),
        user_row_ids: rows
            .iter()
            .filter(|(_, m)| is_typed(m))
            .map(|(i, _)| row_id(*i))
            .collect(),
        user_message_ids: rows
            .iter()
            .filter(|(_, m)| is_typed(m))
            .map(|(_, m)| m.id.clone())
            .collect(),
        final_assistant_row_id: rows
            .iter()
            .rev()
            .find(|(_, m)| m.role == Role::Assistant && !m.as_concat_text().trim().is_empty())
            .map(|(i, _)| row_id(*i)),
    }
}

/// Where the `ordinal`-th message the user typed (0-based) sits among the stored messages; `None`
/// past the end. Tool results ride in user messages and don't count.
pub fn user_turn_index(messages: &[Message], ordinal: usize) -> Option<usize> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| is_typed(m))
        .nth(ordinal)
        .map(|(index, _)| index)
}

/// A reply's text without the bare `<think>` / `</think>` tags a reasoning model sometimes leaves
/// in it (its reasoning arrives separately).
pub fn without_think_tags(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains("think>") {
        std::borrow::Cow::Owned(text.replace("<think>", "").replace("</think>", ""))
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_llm::errors::ProviderError;
    use std::time::Duration;

    fn texts(entries: &[Entry]) -> Vec<(Speaker, String)> {
        entries
            .iter()
            .filter_map(|e| match e {
                Entry::Message(m) => Some((m.speaker, m.text.clone())),
                Entry::Tool(_) | Entry::Background(_) => None,
            })
            .collect()
    }

    /// The skills and memory the index attached to a user message are the model's: the
    /// conversation, the editor's typed prompts and the rewind box all show only what was typed.
    #[test]
    fn the_block_the_index_attached_is_not_shown() {
        let block = athena_runtime::preinject::Block {
            text: "<context>\n<relevant-skills>\nsecret steps\n</relevant-skills>\n</context>"
                .into(),
            skills: vec!["deploy".into()],
            memory: vec![],
            project_skills: vec![],
        };
        let mut user = Message::user().with_text(format!("{}\n\nship it", block.text));
        block.note(&mut user);
        let stored = vec![user.clone(), Message::assistant().with_text("done")];
        assert_eq!(
            texts(&entries(&stored)),
            [
                (Speaker::User, "ship it".to_string()),
                (Speaker::Assistant, "done".to_string())
            ]
        );
        assert_eq!(typed_prompts(&stored)[0].1, "ship it");
    }

    /// A reply that a broken stream cut in the middle of a word reads as it did while it streamed.
    #[test]
    fn a_reply_that_was_cut_off_and_continued_is_one() {
        let said = |text: &str| Message::assistant().with_text(text);
        let go_on = || {
            Message::user()
                .with_text(CONTINUE_NUDGE)
                .with_visibility(false, true)
        };
        let stored = vec![
            Message::user().with_text("the answer?"),
            said("The answer is fo"),
            go_on(),
            said("rty-t"),
            go_on(),
            said("wo."),
            Message::user().with_text("thanks"),
            said("Welcome."),
        ];
        let all = entries(&stored);
        let shown: Vec<(String, Option<usize>)> = texts(&all)
            .into_iter()
            .map(|(_, text)| text)
            .zip(all.iter().map(Entry::row_id))
            .collect();
        // Its row is the last part's: a branch through it keeps all of it.
        assert_eq!(
            shown,
            [
                ("the answer?".to_string(), Some(1)),
                ("The answer is forty-two.".to_string(), Some(6)),
                ("thanks".to_string(), Some(7)),
                ("Welcome.".to_string(), Some(8)),
            ]
        );

        // With new thinking, a prompt or an error between them they stay apart, as they streamed.
        let apart = [
            vec![go_on(), said("rty.").with_thinking("Where was I?", "")],
            vec![Message::user().with_text("in French"), said("rty.")],
            vec![go_on(), Message::from_provider_error(&ProviderError::stream_cut(None))],
        ];
        for rest in apart {
            let stored: Vec<Message> = stored[..2].iter().cloned().chain(rest).collect();
            assert_eq!(texts(&entries(&stored))[1].1, "The answer is fo");
        }
    }

    #[test]
    fn a_tool_call_gets_its_result_and_a_bad_call_its_error() {
        let call = Message::assistant().with_tool_request(
            "c1",
            Ok(rmcp::model::CallToolRequestParams::new("read_file")),
        );
        let result = Message::user().with_tool_response(
            "c1",
            Ok(rmcp::model::CallToolResult::success(vec![
                rmcp::model::ContentBlock::text("the file"),
            ])),
        );
        let stored = vec![Message::user().with_text("read it"), call, result];
        let all = entries(&stored);
        let Entry::Tool(tool) = &all[1] else {
            panic!("a tool entry: {all:?}")
        };
        assert_eq!(tool.name, "read_file");
        assert_eq!(tool.result.as_deref(), Some("the file"));
        assert!(!tool.is_error);
        assert_eq!(all[1].row_id(), None);
        assert_eq!(all[0].row_id(), Some(1));
    }

    /// CP12.1: only the delegations, in order, each with its own result.
    #[test]
    fn the_delegations_of_a_thread_are_listed_with_their_results() {
        let call = |id: &str, name: &'static str, goal: &str| {
            let mut call = rmcp::model::CallToolRequestParams::new(name);
            call.arguments = json!({"tasks": [{"goal": goal}]}).as_object().cloned();
            Message::assistant().with_tool_request(id, Ok(call))
        };
        let answer = |id: &str, text: &str| {
            let content = vec![rmcp::model::ContentBlock::text(text)];
            let result = rmcp::model::CallToolResult::error(content);
            Message::user().with_tool_response(id, Ok(result))
        };
        let stored = vec![
            Message::user().with_text("look"),
            call("d1", "delegate_task", "one"),
            call("t1", "terminal", "no"),
            answer("t1", "ran"),
            answer("d1", "refused"),
            call("d2", "delegate_task", "two").with_visibility(true, false),
            call("d3", "delegate_task", "hidden").with_visibility(false, true),
        ];
        let listed: Vec<_> = delegations(&stored)
            .into_iter()
            .map(|c| (c.call_id, c.args["tasks"][0]["goal"].clone(), c.result, c.is_error))
            .collect();
        assert_eq!(
            listed,
            [
                ("d1".to_string(), json!("one"), Some("refused".to_string()), true),
                ("d2".to_string(), json!("two"), None, false),
            ]
        );
    }

    #[test]
    fn a_failed_call_stays_failed_through_the_store() {
        let call = Message::assistant().with_tool_request(
            "c1",
            Ok(rmcp::model::CallToolRequestParams::new("read_file")),
        );
        let result = Message::user().with_tool_response(
            "c1",
            Ok(rmcp::model::CallToolResult::error(vec![
                rmcp::model::ContentBlock::text(r#"{"success":false,"error":"missing"}"#),
            ])),
        );
        // As the store keeps them: JSON and back.
        let stored: Vec<Message> = [Message::user().with_text("read it"), call, result]
            .iter()
            .map(|m| serde_json::from_str(&serde_json::to_string(m).unwrap()).unwrap())
            .collect();
        let Entry::Tool(tool) = &entries(&stored)[1] else {
            panic!("a tool entry")
        };
        assert!(tool.is_error);
    }

    #[test]
    fn the_error_a_turn_ended_on_is_reported_with_its_surface() {
        let stored = vec![
            Message::user().with_text("hello"),
            Message::assistant().with_text("partial answer"),
            Message::from_provider_error(&ProviderError::RateLimitExceeded {
                details:
                    "user daily request limit reached (800 of 800). Retry after 19919 seconds."
                        .into(),
                retry_delay: Some(Duration::from_secs(19919)),
            }),
        ];
        let (kind, text) = message_error(&stored).expect("the turn ended on an error");
        assert_eq!(kind, MessageErrorKind::RateLimit);
        assert!(text.contains("daily request limit reached"));
        let surface = error_surface(kind, &text);
        assert_eq!((surface.layer, surface.code), ("provider", "rate_limit"));
        // A quota limit reproduces on retry.
        assert!(!surface.retryable);
        // The boundary entry keeps the error for a reopened session.
        let Some(Entry::Message(last)) = entries(&stored).pop() else {
            panic!("a boundary")
        };
        assert_eq!(last.failed_turn.unwrap().kind, MessageErrorKind::RateLimit);
        assert!(last.text.starts_with("Your request was not processed"));
    }

    #[test]
    fn every_kind_names_its_layer_and_code() {
        assert!(error_surface(MessageErrorKind::RateLimit, "please try again in 1s").retryable);
        for (kind, layer, code, retryable) in [
            (MessageErrorKind::Authentication, "auth", "auth", false),
            (
                MessageErrorKind::ContextLengthExceeded,
                "provider",
                "context_overflow",
                false,
            ),
            (
                MessageErrorKind::CreditsExhausted,
                "billing",
                "billing",
                false,
            ),
            (
                MessageErrorKind::ServerError,
                "provider",
                "server_error",
                true,
            ),
            (MessageErrorKind::Network, "endpoint", "timeout", true),
            (MessageErrorKind::Other, "provider", "provider_error", true),
        ] {
            assert_eq!(
                error_surface(kind, "x"),
                ErrorSurface {
                    layer,
                    code,
                    retryable
                }
            );
        }
    }

    #[test]
    fn a_turn_that_completed_normally_has_no_error_to_report() {
        let stored = vec![
            Message::user().with_text("hello"),
            Message::assistant().with_text("the reply"),
        ];
        assert_eq!(message_error(&stored), None);
    }

    #[test]
    fn the_account_names_the_fix_and_carries_the_detail() {
        let account = turn_error_text(
            MessageErrorKind::RateLimit,
            "user daily request limit reached (800 of 800).",
            "error-mock",
        );
        assert!(account.starts_with("The model provider is rate-limiting requests (error-mock). Your message was not answered."), "{account}");
        assert!(account.contains("Details: user daily request limit reached"));
        // A quota limit reproduces on retry: the next step says so.
        assert!(account.contains("The limit resets on its own"), "{account}");

        // A transient rate limit's next step is the retry.
        let account = turn_error_text(MessageErrorKind::RateLimit, "please try again in 1s", "");
        assert!(account.contains("Wait a moment, then retry."), "{account}");
        assert!(
            !account.contains('('),
            "no identity without a provider: {account}"
        );
    }

    #[test]
    fn a_long_non_ascii_detail_is_cut_on_a_character_boundary() {
        // 450 three-byte characters: a byte cut at 399 would split one and panic.
        let detail = "\u{9519}".repeat(450);
        let account = turn_error_text(MessageErrorKind::Other, &detail, "p");
        let shown = account
            .lines()
            .find_map(|line| line.strip_prefix("Details: "))
            .expect("the detail is shown");
        assert_eq!(shown.chars().count(), 400);
        assert!(shown.ends_with('\u{2026}'));
    }

    #[test]
    fn row_ids_are_stored_positions_and_cut_where_restore_asks() {
        let stored = vec![
            Message::user().with_text("first"),
            Message::assistant().with_text("one"),
            Message::user().with_text("second"),
            Message::assistant().with_text("two"),
        ];
        // The page's ordinal for the second typed message lands on its row.
        assert_eq!(user_turn_index(&stored, 1).map(row_id), Some(3));
        assert_eq!(kept_before_row(3), 2);
        assert_eq!(user_turn_index(&stored, 2), None);
        // A turn's receipt names its rows: the prompt and the final reply.
        assert_eq!(
            persisted_turn(&stored, 2),
            PersistedTurn {
                row_ids: vec![3, 4],
                user_row_ids: vec![3],
                user_message_ids: vec![stored[2].id.clone()],
                final_assistant_row_id: Some(4),
            }
        );
    }

    /// A compaction inside a turn moves the rows: the turn's prompt is found by what was stored
    /// before it, not by its place then (which holds the earlier prompt here).
    #[test]
    fn a_turn_a_compaction_moved_names_its_own_prompt() {
        let say = |id: &str, text: &str, user: bool| {
            let mut message = if user {
                Message::user().with_text(text)
            } else {
                Message::assistant().with_text(text)
            };
            message.id = Some(id.to_string());
            message
        };
        let mut stored = vec![
            say("p1", "first", true),
            say("r1", "one", false),
            say("p2", "second", true),
            say("r2", "two", false),
        ];
        let (last, first) = (stored[3].id.clone(), stored.len());
        stored.push(say("p3", "third", true));
        stored.push(say("r3", "three", false));
        let plain = persisted_turn(&stored, turn_start(&stored, last.as_deref(), first));
        assert_eq!(plain.row_ids, [5, 6]);
        assert_eq!(plain.user_message_ids, [Some("p3".to_string())]);
        // Two rows for the model go in above the second prompt, and the notice above the third.
        for id in ["copy", "handoff"] {
            let hidden = say(id, "for the model", true).with_visibility(false, true);
            stored.insert(2, hidden);
        }
        stored.insert(6, say("notice", "a summary", false));
        assert_eq!(stored[first].id.as_deref(), Some("p2"));
        let moved = persisted_turn(&stored, turn_start(&stored, last.as_deref(), first));
        assert_eq!(moved.row_ids, [8, 9]);
        assert_eq!(moved.user_row_ids, [8]);
        assert_eq!(moved.user_message_ids, [Some("p3".to_string())]);
        assert_eq!(moved.final_assistant_row_id, Some(9));
        // The first turn of a thread has nothing before it.
        assert_eq!(turn_start(&stored[..1], None, 0), 0);
    }

    #[test]
    fn the_user_index_lists_typed_messages_with_their_rows_and_first_words() {
        let call = Message::assistant().with_tool_request(
            "c1",
            Ok(rmcp::model::CallToolRequestParams::new("read_file")),
        );
        let result = Message::user().with_tool_response(
            "c1",
            Ok(rmcp::model::CallToolResult::success(vec![
                rmcp::model::ContentBlock::text("the file"),
            ])),
        );
        let long = format!("second\n\n   and {}", "word ".repeat(100));
        let stored = vec![
            Message::user().with_text("first"),
            call,
            result,
            Message::assistant().with_text("done"),
            Message::user().with_text(long),
        ];
        let index = user_messages(&stored, None);
        let rows: Vec<usize> = index.iter().map(|m| m.row).collect();
        assert_eq!(rows, [1, 5], "the tool result is not a typed message");
        assert_eq!(index[0].text, "first");
        assert!(
            index[1].text.starts_with("second and word word"),
            "{index:?}"
        );
        assert_eq!(index[1].text.chars().count(), FIRST_WORDS);
        assert_eq!(index[0].at_ms, stored[0].created * 1000);
        // The rows are the ones the thread's history names.
        let shown: Vec<usize> = entries(&stored)
            .iter()
            .filter_map(|e| match e {
                Entry::Message(m) if m.speaker == Speaker::User => Some(m.row_id),
                _ => None,
            })
            .collect();
        assert_eq!(rows, shown);
    }

    #[test]
    fn think_tags_are_stripped() {
        assert_eq!(without_think_tags("<think>a</think>b"), "ab");
        assert_eq!(without_think_tags("plain"), "plain");
    }
}
