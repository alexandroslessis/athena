//! OpenCode 1's messages (`packages/schema/src/v1/session.ts`) made into Athena's: each is an
//! `info` (the `data` of a `message` row, a message file, or `info` in an export) and its `parts`.
//! The model gets what OpenCode would send it (`session/message-v2.ts`): synthetic text is for it
//! alone, ignored text for the reader alone, a failed reply (or one stopped while it was only
//! thinking) for the reader alone, and after a
//! compaction the summary in place of what came before.
//!
//! Ours.

use serde_json::Value;

use super::{Attached, Reply, Said, Thread, attached, push, string, summary, value_ms};

/// A message and its parts, each with its `id`.
pub(super) struct Message1 {
    pub id: String,
    pub info: Value,
    pub parts: Vec<Value>,
}

/// Where the latest compaction stands.
struct Compaction {
    /// The message that asked for it and the one that holds the summary.
    asked: usize,
    summary: usize,
    /// The first message the model still gets as it was.
    keep: usize,
}

fn has_compaction(message: &Message1) -> bool {
    message.info["role"] == "user" && message.parts.iter().any(|p| p["type"] == "compaction")
}

/// A reply that holds a compaction's summary.
fn is_summary(message: &Message1) -> bool {
    message.info["role"] == "assistant" && message.info["summary"] == true
}

/// The latest compaction that finished.
fn compaction(messages: &[Message1]) -> Option<Compaction> {
    messages
        .iter()
        .enumerate()
        .rev()
        .find_map(|(summary, reply)| {
            let done = is_summary(reply)
                && reply.info["error"].is_null()
                && !string(&reply.info["finish"]).is_empty();
            if !done {
                return None;
            }
            let parent = string(&reply.info["parentID"]);
            let asked = messages[..summary]
                .iter()
                .position(|m| m.id == parent && has_compaction(m))?;
            let tail = messages[asked]
                .parts
                .iter()
                .find_map(|p| p["tail_start_id"].as_str())
                .and_then(|tail| messages[..asked].iter().position(|m| m.id == tail));
            Some(Compaction {
                asked,
                summary,
                keep: tail.unwrap_or(asked),
            })
        })
}

/// Leaves out what was undone: the messages from `revert.messageID` on, or of that message the
/// parts from `revert.partID` on.
fn undone(messages: &mut Vec<Message1>, revert: &Value) {
    let from = string(&revert["messageID"]);
    let Some(at) = messages
        .iter()
        .position(|m| !from.is_empty() && m.id == from)
    else {
        return;
    };
    let part = revert["partID"].as_str().and_then(|part| {
        messages[at]
            .parts
            .iter()
            .position(|p| string(&p["id"]) == part)
    });
    match part {
        Some(part) if part > 0 => {
            messages[at].parts.truncate(part);
            messages.truncate(at + 1);
        }
        _ => messages.truncate(at),
    }
}

/// Adds `messages` (oldest first) to the thread; `revert` is the session's, `folder` where it ran.
pub(super) fn convert(
    mut messages: Vec<Message1>,
    revert: &Value,
    folder: Option<&str>,
    thread: &mut Thread,
) {
    undone(&mut messages, revert);
    let compacted = compaction(&messages);
    for (at, message) in messages.iter().enumerate() {
        let time = &message.info["time"];
        let created = value_ms(&time["created"]);
        thread.updated_ms = thread
            .updated_ms
            .max(created)
            .max(value_ms(&time["completed"]));
        let created = created / 1000;
        let before = compacted.as_ref().is_some_and(|c| at < c.keep);
        if let Some(c) = &compacted {
            if at == c.summary {
                let text: Vec<&str> = message
                    .parts
                    .iter()
                    .filter(|p| p["type"] == "text")
                    .map(|p| string(&p["text"]))
                    .collect();
                push(thread, summary(&text.join("\n"), created), false);
                continue;
            }
            if at == c.asked {
                continue;
            }
        }
        // Another compaction's question and summary: not part of the conversation.
        if is_summary(message) || has_compaction(message) {
            continue;
        }
        match string(&message.info["role"]) {
            "user" => {
                let said = user(&message.parts, folder, &mut thread.unreadable);
                push(thread, said.message(created), before);
            }
            "assistant" => {
                let provider = string(&message.info["providerID"]);
                let model = string(&message.info["modelID"]);
                if !model.is_empty() {
                    thread.model = Some(model.to_string());
                    thread.provider = Some(provider.to_string()).filter(|p| !p.is_empty());
                }
                let reply = assistant(&message.parts, created, folder, &mut thread.unreadable);
                // A reply that failed is not sent again; one the user stopped is, when it had
                // come to say or do something.
                let error = &message.info["error"];
                let began = |p: &Value| !matches!(string(&p["type"]), "step-start" | "reasoning");
                let sent = error.is_null()
                    || (error["name"] == "MessageAbortedError" && message.parts.iter().any(began));
                push(thread, reply.finish(sent), before);
            }
            _ => thread.unreadable += 1,
        }
    }
}

fn user(parts: &[Value], folder: Option<&str>, unreadable: &mut usize) -> Said {
    let mut said = Said::default();
    for part in parts {
        match string(&part["type"]) {
            "text" => {
                let text = string(&part["text"]).to_string();
                if part["synthetic"] != true {
                    said.shown.push(text.clone());
                }
                if part["ignored"] != true {
                    said.sent.push(text);
                }
            }
            "file" => said.attach(file(part, folder, true)),
            "subtask" => said.say(format!(
                "[Subtask for {}: {}]",
                string(&part["agent"]),
                string(&part["description"])
            )),
            // The agent's name is in the text; the others are OpenCode's bookkeeping.
            "agent" | "step-start" | "step-finish" | "snapshot" | "patch" | "retry"
            | "compaction" => {}
            _ => *unreadable += 1,
        }
    }
    said
}

fn file(part: &Value, folder: Option<&str>, images: bool) -> Attached {
    attached(
        string(&part["url"]),
        string(&part["filename"]),
        string(&part["mime"]),
        folder,
        images,
    )
}

fn assistant(parts: &[Value], created: i64, folder: Option<&str>, unreadable: &mut usize) -> Reply {
    let mut reply = Reply::new(created);
    for part in parts {
        match string(&part["type"]) {
            "step-start" => reply.step(),
            "text" => reply.text(string(&part["text"])),
            "reasoning" => reply.thinking(string(&part["text"])),
            "tool" => {
                let state = &part["state"];
                let name = string(&part["tool"]);
                if name.is_empty() {
                    *unreadable += 1;
                    continue;
                }
                reply.call(
                    string(&part["callID"]),
                    name,
                    &state["input"],
                    result(state, folder),
                );
            }
            "file" => {
                if let Attached::Line(line) = file(part, folder, false) {
                    reply.text(&line);
                }
            }
            "agent" | "subtask" | "step-finish" | "snapshot" | "patch" | "retry" | "compaction" => {
            }
            _ => *unreadable += 1,
        }
    }
    reply
}

/// A call's result as `(text, failed)`; `None` while it was waiting or running.
fn result(state: &Value, folder: Option<&str>) -> Option<(String, bool)> {
    match string(&state["status"]) {
        "completed" => {
            let mut text = vec![string(&state["output"]).to_string()];
            for file_part in state["attachments"].as_array().into_iter().flatten() {
                if let Attached::Line(line) = file(file_part, folder, false) {
                    text.push(line);
                }
            }
            Some((text.join("\n"), false))
        }
        "error" => match state["metadata"]["output"].as_str() {
            // Stopped part way: what it had printed.
            Some(output) if state["metadata"]["interrupted"] == true => {
                Some((output.to_string(), false))
            }
            _ => Some((string(&state["error"]).to_string(), true)),
        },
        _ => None,
    }
}
