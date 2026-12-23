//! OpenCode 2's messages (`packages/schema/src/session-message.ts`) made into Athena's: each has
//! an `id`, a `type` and, by type, its own fields; a reply's `content` lists its words, thinking
//! and tool calls with their results. After a compaction the model gets the summary in place of
//! what came before (`session/history.ts`), and of a reply that failed what came before the end of
//! its last call (`session/runner/to-llm-message.ts`).
//!
//! Ours.

use base64::Engine as _;
use serde_json::Value;

use super::{Attached, Reply, Said, Thread, attached, model_of, push, string, summary, value_ms};

/// A text file kept in a message is given to the model up to this many bytes.
const TEXT_BYTES: usize = 100_000;

/// The kinds of message there are.
pub(super) const KINDS: [&str; 11] = [
    "user",
    "assistant",
    "shell",
    "synthetic",
    "skill",
    "compaction",
    "system",
    "idle",
    "agent-switched",
    "model-switched",
    "location-switched",
];

/// A compaction whose summary stands for what came before it. One a provider made for its own
/// model has a window only that model can read: OpenCode goes back to the messages for another.
fn finished_compaction(message: &Value) -> bool {
    message["type"] == "compaction"
        && !matches!(string(&message["status"]), "running" | "failed")
        && !string(&message["summary"]).is_empty()
        && message["native"]["messages"].is_null()
        && message["providerContext"].is_null()
}

/// Adds `messages` (oldest first) to the thread; `revert` is the session's, `folder` where it ran.
pub(super) fn convert(
    mut messages: Vec<Value>,
    revert: &Value,
    folder: Option<&str>,
    thread: &mut Thread,
) {
    let undone = string(&revert["messageID"]);
    let from_there = |m: &Value| !undone.is_empty() && string(&m["id"]) == undone;
    if let Some(at) = messages.iter().position(from_there) {
        messages.truncate(at);
    }
    let compaction = messages.iter().rposition(finished_compaction);
    // The first message the model still gets as it was.
    let keep = compaction.map(|at| {
        let kept = string(&messages[at]["metadata"]["keepID"]);
        messages[..at]
            .iter()
            .position(|m| !kept.is_empty() && string(&m["id"]) == kept)
            .unwrap_or(at)
    });
    for (at, message) in messages.iter().enumerate() {
        let time = &message["time"];
        let created = value_ms(&time["created"]);
        thread.updated_ms = thread
            .updated_ms
            .max(created)
            .max(value_ms(&time["completed"]));
        let created = created / 1000;
        let before = keep.is_some_and(|keep| at < keep);
        match string(&message["type"]) {
            "user" => {
                let said = user(message, folder);
                push(thread, said.message(created), before);
            }
            "synthetic" => {
                let mut said = Said::default();
                said.sent.push(string(&message["text"]).to_string());
                push(thread, said.message(created), before);
            }
            "skill" => {
                let mut said = Said::default();
                said.shown
                    .push(format!("[Skill loaded: {}]", string(&message["name"])));
                said.sent.push(string(&message["text"]).to_string());
                push(thread, said.message(created), before);
            }
            "shell" => {
                let mut said = Said::default();
                // What one in the background printed reaches the model in a message of its own.
                if message["metadata"]["background"] == true {
                    said.shown.push(shell(message));
                } else {
                    said.say(shell(message));
                }
                push(thread, said.message(created), before);
            }
            "assistant" => {
                let (provider, model) = model_of(&message["model"]);
                if model.is_some() {
                    (thread.provider, thread.model) = (provider, model);
                }
                let parts = message["content"].as_array().map_or(&[][..], Vec::as_slice);
                let (sent, lost) = parts.split_at(sent_again(message, parts));
                for (parts, model) in [(sent, true), (lost, false)] {
                    let reply = assistant(parts, created, folder, &mut thread.unreadable);
                    push(thread, reply.finish(model), before);
                }
            }
            "compaction" => {
                if Some(at) == compaction {
                    let mut text = string(&message["summary"]).to_string();
                    // The words it kept, stored with it before it named the messages instead.
                    let recent = [&message["metadata"]["recent"], &message["recent"]]
                        .into_iter()
                        .map(string)
                        .find(|r| !r.is_empty());
                    if let Some(recent) = recent.filter(|_| keep == Some(at)) {
                        text = format!("{text}\n\nThe latest messages before it:\n{recent}");
                    }
                    push(thread, summary(&text, created), false);
                }
            }
            // The other app's instructions, and its bookkeeping.
            "system" | "idle" | "agent-switched" | "model-switched" | "location-switched" => {}
            _ => thread.unreadable += 1,
        }
    }
}

/// A command the user ran themself, with what it printed.
fn shell(message: &Value) -> String {
    let output = message["output"]["output"]
        .as_str()
        .or_else(|| message["output"].as_str())
        .unwrap_or_default()
        .trim_end();
    let command = string(&message["command"]);
    format!("Ran in the shell: `{command}`\n\n```\n{output}\n```")
}

fn user(message: &Value, folder: Option<&str>) -> Said {
    let mut said = Said::default();
    said.say(string(&message["text"]));
    for file in message["files"].as_array().into_iter().flatten() {
        let mime = string(&file["mime"]);
        let name = string(&file["name"]);
        let data = string(&file["data"]);
        // OpenCode 2 sends a text file's (or a folder listing's) content with the message.
        let text = (mime == "text/plain" || mime == "application/x-directory")
            .then(|| base64::engine::general_purpose::STANDARD.decode(data).ok())
            .flatten()
            .filter(|bytes| !bytes.is_empty() && bytes.len() <= TEXT_BYTES);
        match file["source"]["uri"].as_str() {
            // A file or folder of the computer: referred to when it is still there.
            Some(uri) if uri.starts_with("file:") => {
                said.attach(attached(uri, name, mime, folder, true));
            }
            _ if mime.starts_with("image/") && !data.is_empty() => {
                let address = format!("data:{mime};base64,{data}");
                said.attach(attached(&address, name, mime, folder, true));
            }
            // Its content goes with the message: the reader gets its name.
            _ if text.is_some() => said.shown.push(format!("[Attached file: {name}]")),
            _ => said.attach(attached("", name, mime, folder, true)),
        }
        if let Some(bytes) = text {
            said.sent.push(format!(
                "Content of {name}:\n{}",
                String::from_utf8_lossy(&bytes)
            ));
        }
    }
    for skill in message["skills"].as_array().into_iter().flatten() {
        said.shown
            .push(format!("[Skill loaded: {}]", string(&skill["name"])));
        said.sent.push(string(&skill["text"]).to_string());
    }
    said
}

/// How many of a reply's parts the model gets again: all, or of one that failed (not stopped by
/// the user) those up to the last call that ran.
fn sent_again(message: &Value, parts: &[Value]) -> usize {
    let error = &message["error"];
    if error.is_null() || error["type"] == "aborted" {
        return parts.len();
    }
    let ran = |part: &Value| {
        part["type"] == "tool"
            && part["executed"] != true
            && (!part["time"]["ran"].is_null() || part["state"]["status"] == "completed")
    };
    parts.iter().rposition(ran).map_or(0, |at| at + 1)
}

fn assistant(parts: &[Value], created: i64, folder: Option<&str>, unreadable: &mut usize) -> Reply {
    let mut reply = Reply::new(created);
    for part in parts {
        match string(&part["type"]) {
            "text" => reply.text(string(&part["text"])),
            "reasoning" => reply.thinking(string(&part["text"])),
            "tool" => {
                let state = &part["state"];
                let name = string(&part["name"]);
                if name.is_empty() {
                    *unreadable += 1;
                    continue;
                }
                reply.call(
                    string(&part["id"]),
                    name,
                    &state["input"],
                    result(state, folder),
                );
            }
            _ => *unreadable += 1,
        }
    }
    reply
}

/// A call's result as `(text, failed)`; `None` while it was being written or running.
fn result(state: &Value, folder: Option<&str>) -> Option<(String, bool)> {
    let failed = match string(&state["status"]) {
        "completed" => false,
        "error" => true,
        _ => return None,
    };
    let mut text = Vec::new();
    if let Some(error) = state["error"]["message"].as_str() {
        text.push(error.to_string());
    }
    for content in state["content"].as_array().into_iter().flatten() {
        match string(&content["type"]) {
            "text" => text.push(string(&content["text"]).to_string()),
            _ => {
                if let Attached::Line(line) = attached(
                    string(&content["uri"]),
                    string(&content["name"]),
                    string(&content["mime"]),
                    folder,
                    false,
                ) {
                    text.push(line);
                }
            }
        }
    }
    Some((text.join("\n"), failed))
}
