//! A running turn's progress as [`CoreEvent`]s: the reply and reasoning as they stream, each tool
//! call's start, progress and result, the skills whose text came into the conversation (with the
//! user's message or a `skill_view`, [`crate::loaded`]), what background work came to, and the
//! status lines (compression, the quota notice, the runtime's own notices such as a fallback or a
//! taint warning).

use std::collections::HashMap;
use std::sync::Arc;

use athena_agent::events::AgentEvent;
use athena_llm::conversation::message::MessageContent;
use rmcp::model::Role;
use serde_json::Value;

use crate::events::CoreEvent;
use crate::loaded::{self, LoadedBy, LoadedSkill};
use athena_runtime::queued_steer;
use crate::transcript::{self, tool_result_is_error, tool_result_text, without_think_tags};

/// The compaction status lines (`COMPACTION_STATUS`, `COMPACTION_DONE_STATUS`). Plain words,
/// no emoji or check mark (CP10.4): the app draws its own icon beside a `compacting` or
/// `compacted` line, and the ACP agent shows the words as they are.
pub const COMPACTING_TEXT: &str =
    "Compacting context — summarizing earlier conversation so I can continue...";
pub const COMPACTED_TEXT: &str = "Context compaction complete — continuing turn...";
/// The status lines of a compaction the user asked for (`/compact`): no turn continues after it.
pub const COMPACTING_ASKED_TEXT: &str =
    "Compacting context — summarizing the conversation so far...";

/// The last status line of a compaction the user asked for, with the size it left.
pub fn compacted_asked_text(tokens: usize) -> String {
    format!("Context compacted — the conversation is now about {tokens} tokens.")
}

/// One turn's stream: what it has said so far and which tool each call id is.
pub struct TurnStream {
    session_id: String,
    text: String,
    /// Tool call id → tool name, for the completion events.
    tools: HashMap<String, String>,
    /// `skill_view` call id → its arguments, to name the skill when its result comes.
    views: HashMap<String, Value>,
    /// The stream of a `/compact`, not of a turn: its status lines say no turn continues.
    asked_compaction: bool,
}

impl TurnStream {
    pub fn new(session_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            text: String::new(),
            tools: HashMap::new(),
            views: HashMap::new(),
            asked_compaction: false,
        }
    }

    /// The stream of a compaction the user asked for (`Core::compact_session`).
    pub fn for_compaction(session_id: &str) -> Self {
        Self {
            asked_compaction: true,
            ..Self::new(session_id)
        }
    }

    /// The reply's text so far (the end of the turn carries all of it).
    pub fn text(&self) -> &str {
        &self.text
    }

    fn status(&self, kind: &str, text: String) -> CoreEvent {
        CoreEvent::Status {
            session_id: self.session_id.clone(),
            kind: kind.to_string(),
            text,
        }
    }

    /// The runtime's notice that the provider's daily request quota is nearly used up.
    pub fn notice(&self, text: String) -> CoreEvent {
        self.status("quota", text)
    }

    /// An agent event as the stream's events. Usage, subagent activity and the history being
    /// replaced are not stream events: empty for those.
    pub fn agent_event(&mut self, event: AgentEvent) -> Vec<CoreEvent> {
        match event {
            AgentEvent::Message(message) => self.message(&message),
            // A status line for the conversation (a fallback, a taint warning).
            AgentEvent::Status { kind, text } => vec![self.status(kind, text)],
            AgentEvent::Retry(retry) => vec![CoreEvent::Retry {
                session_id: self.session_id.clone(),
                retry,
            }],
            AgentEvent::ToolProgress {
                tool_call_id,
                name,
                progress,
                message,
            } => vec![CoreEvent::ToolProgress {
                session_id: self.session_id.clone(),
                tool_id: tool_call_id,
                name,
                progress,
                message,
            }],
            // Compression before a model call can take minutes on a local model: without a line
            // the turn looks hung.
            AgentEvent::Compacting if self.asked_compaction => {
                vec![self.status("compacting", COMPACTING_ASKED_TEXT.into())]
            }
            AgentEvent::Compacting => vec![self.status("compacting", COMPACTING_TEXT.into())],
            AgentEvent::Compacted { tokens } if self.asked_compaction => {
                vec![self.status("compacted", compacted_asked_text(tokens))]
            }
            AgentEvent::Compacted { .. } => vec![self.status("compacted", COMPACTED_TEXT.into())],
            AgentEvent::CompactionFailed(error) => {
                let text = match error {
                    Some(error) => format!(
                        "Context compression failed ({error}); continuing with the full conversation."
                    ),
                    None => "Context compression couldn't shorten the conversation; continuing."
                        .to_string(),
                };
                vec![self.status("compacted", text)]
            }
            _ => Vec::new(),
        }
    }

    fn message(&mut self, message: &athena_llm::conversation::message::Message) -> Vec<CoreEvent> {
        let id = self.session_id.clone();
        // Not the user's words, and not theirs to see as a message.
        if let Some(jobs) = athena_runtime::background::jobs(message) {
            return vec![CoreEvent::BackgroundDelivered {
                session_id: id,
                jobs: Arc::new(jobs),
                starts_turn: athena_agent::operation::starts_turn(message),
            }];
        }
        let session_id = || id.clone();
        let mut events = Vec::new();
        // The user's message as it joins the conversation: what it attaches and names.
        if message.role == Role::User && message.is_user_visible() {
            if let Some(admission) = message
                .metadata
                .operation_note(queued_steer::STEER_NOTE, queued_steer::STEER_ADMISSION)
                .and_then(|value| value.as_str())
            {
                let typed = transcript::shown_prompt(message, None);
                events.push(CoreEvent::SteerDelivered {
                    session_id: session_id(),
                    admission_id: admission.to_string(),
                    text: typed.text,
                    skills: typed.skills,
                    message_id: message.id.clone(),
                });
            }
            let skills = loaded::in_prompt(message);
            if !skills.is_empty() {
                events.push(CoreEvent::SkillsLoaded {
                    session_id: session_id(),
                    skills,
                });
            }
        }
        for content in &message.content {
            match (&message.role, content) {
                (Role::Assistant, MessageContent::Text(t)) if !t.text.is_empty() => {
                    let text = without_think_tags(&t.text);
                    if !text.is_empty() {
                        self.text.push_str(&text);
                        events.push(CoreEvent::TextDelta {
                            session_id: session_id(),
                            text: text.into_owned(),
                        });
                    }
                }
                (Role::Assistant, MessageContent::Thinking(t)) if !t.thinking.is_empty() => {
                    events.push(CoreEvent::ReasoningDelta {
                        session_id: session_id(),
                        text: t.thinking.clone(),
                    });
                }
                (Role::Assistant, MessageContent::ToolRequest(request)) => {
                    let (name, args) = match &request.tool_call {
                        Ok(call) => (
                            call.name.to_string(),
                            call.arguments
                                .clone()
                                .map(Value::Object)
                                .unwrap_or_default(),
                        ),
                        Err(_) => ("invalid tool call".to_string(), Value::Null),
                    };
                    self.tools.insert(request.id.clone(), name.clone());
                    if name == "skill_view" {
                        self.views.insert(request.id.clone(), args.clone());
                    }
                    events.push(CoreEvent::ToolStarted {
                        session_id: session_id(),
                        tool_id: request.id.clone(),
                        name,
                        args,
                    });
                }
                (_, MessageContent::ToolResponse(response)) => {
                    let text = tool_result_text(content);
                    let is_error = tool_result_is_error(content);
                    let viewed = self
                        .views
                        .remove(&response.id)
                        .and_then(|args| loaded::viewed(&args, &text, is_error));
                    events.push(CoreEvent::ToolCompleted {
                        session_id: session_id(),
                        tool_id: response.id.clone(),
                        name: self.tools.get(&response.id).cloned().unwrap_or_default(),
                        text,
                        is_error,
                    });
                    if let Some(name) = viewed {
                        events.push(CoreEvent::SkillsLoaded {
                            session_id: session_id(),
                            skills: vec![LoadedSkill {
                                name,
                                by: LoadedBy::Agent,
                            }],
                        });
                    }
                }
                _ => {}
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_llm::conversation::message::Message;

    #[test]
    fn a_reply_streams_its_text_and_tool_calls_name_their_results() {
        let mut stream = TurnStream::new("s1");
        let events = stream.agent_event(AgentEvent::Message(
            Message::assistant()
                .with_text("<think>")
                .with_text("Hello")
                .with_tool_request(
                    "c1",
                    Ok(rmcp::model::CallToolRequestParams::new("terminal")),
                ),
        ));
        assert!(matches!(
            events.as_slice(),
            [
                CoreEvent::TextDelta { text, .. },
                CoreEvent::ToolStarted { name, .. }
            ] if text == "Hello" && name == "terminal"
        ));
        let done = stream.agent_event(AgentEvent::Message(Message::user().with_tool_response(
            "c1",
            Ok(rmcp::model::CallToolResult::success(vec![
                rmcp::model::ContentBlock::text("ok"),
            ])),
        )));
        assert!(matches!(
            done.as_slice(),
            [CoreEvent::ToolCompleted { name, text, is_error: false, .. }]
                if name == "terminal" && text == "ok"
        ));
        assert_eq!(stream.text(), "Hello");
        // A result the tool flagged, and a call that failed in the harness, are errors.
        stream.agent_event(AgentEvent::Message(
            Message::assistant()
                .with_tool_request("c2", Ok(rmcp::model::CallToolRequestParams::new("read_file")))
                .with_tool_request("c3", Ok(rmcp::model::CallToolRequestParams::new("nope"))),
        ));
        let failed = stream.agent_event(AgentEvent::Message(
            Message::user()
                .with_tool_response(
                    "c2",
                    Ok(rmcp::model::CallToolResult::error(vec![
                        rmcp::model::ContentBlock::text(r#"{"success":false,"error":"x"}"#),
                    ])),
                )
                .with_tool_response(
                    "c3",
                    Err(rmcp::model::ErrorData::invalid_params("no such tool", None)),
                ),
        ));
        assert!(matches!(
            failed.as_slice(),
            [
                CoreEvent::ToolCompleted { is_error: true, .. },
                CoreEvent::ToolCompleted { is_error: true, text, .. },
            ] if text == "no such tool"
        ));
    }

    /// CP11.12: the skills a message attaches and names, and the ones `skill_view` reads, are
    /// told as they enter the conversation.
    #[test]
    fn skills_entering_the_conversation_are_events() {
        let loaded = |events: &[CoreEvent]| -> Vec<(String, LoadedBy)> {
            events
                .iter()
                .filter_map(|e| match e {
                    CoreEvent::SkillsLoaded { session_id, skills } => {
                        assert_eq!(session_id, "s1");
                        Some(skills.clone())
                    }
                    _ => None,
                })
                .flatten()
                .map(|s| (s.name, s.by))
                .collect()
        };
        let text_block = |text: &str| rmcp::model::ContentBlock::text(text);
        let mut stream = TurnStream::new("s1");
        let mut prompt = Message::user().with_text("tidy up");
        prompt.metadata.set_operation_note(
            athena_store::PREINJECT_NOTE,
            "skills",
            serde_json::json!(["a", "b"]),
        );
        let events = stream.agent_event(AgentEvent::Message(prompt.clone()));
        assert_eq!(
            loaded(&events),
            [
                ("a".into(), LoadedBy::Automatically),
                ("b".into(), LoadedBy::Automatically)
            ]
        );
        // The same message as the model alone sees it (a steer's note, a handoff) says nothing.
        let hidden = prompt.clone().with_visibility(false, true);
        assert!(loaded(&stream.agent_event(AgentEvent::Message(hidden))).is_empty());
        // `skill_view`: its result, not its call, and only when it gave the skill's text.
        let call = |id: &str, name: &str| {
            let args = serde_json::json!({"name": name})
                .as_object()
                .cloned()
                .unwrap();
            Message::assistant().with_tool_request(
                id,
                Ok(rmcp::model::CallToolRequestParams::new("skill_view").with_arguments(args)),
            )
        };
        let events = stream.agent_event(AgentEvent::Message(call("v1", "deploy")));
        assert!(loaded(&events).is_empty());
        let body = r##"{"success":true,"name":"deploy","content":"# deploy"}"##;
        let events = stream.agent_event(AgentEvent::Message(Message::user().with_tool_response(
            "v1",
            Ok(rmcp::model::CallToolResult::success(vec![text_block(body)])),
        )));
        assert!(
            matches!(events[0], CoreEvent::ToolCompleted { .. }),
            "{events:?}"
        );
        assert_eq!(loaded(&events), [("deploy".into(), LoadedBy::Agent)]);
        stream.agent_event(AgentEvent::Message(call("v2", "gone")));
        let events = stream.agent_event(AgentEvent::Message(Message::user().with_tool_response(
            "v2",
            Ok(rmcp::model::CallToolResult::error(vec![text_block(
                r#"{"success":false,"error":"not found"}"#,
            )])),
        )));
        assert!(loaded(&events).is_empty());
    }

    #[test]
    fn compression_shows_as_status_lines() {
        let mut stream = TurnStream::new("s1");
        let lines: Vec<CoreEvent> = [
            AgentEvent::Compacting,
            AgentEvent::Compacted { tokens: 1 },
            AgentEvent::CompactionFailed(None),
        ]
        .into_iter()
        .flat_map(|e| stream.agent_event(e))
        .collect();
        let kinds: Vec<&str> = lines
            .iter()
            .map(|e| match e {
                CoreEvent::Status { kind, .. } => kind.as_str(),
                _ => "?",
            })
            .collect();
        assert_eq!(kinds, ["compacting", "compacted", "compacted"]);
        // Plain words: the app draws its icon, the editor agent shows the words (CP10.4).
        for line in &lines {
            if let CoreEvent::Status { text, .. } = line {
                assert!(!text.contains(['\u{1F5DC}', '\u{2713}']), "{text}");
                assert!(text.starts_with(char::is_alphabetic), "{text}");
            }
        }
    }

    #[test]
    fn an_asked_compaction_says_no_turn_continues_and_the_size_it_left() {
        let mut stream = TurnStream::for_compaction("s1");
        let texts: Vec<String> = [
            AgentEvent::Compacting,
            AgentEvent::Compacted { tokens: 1234 },
        ]
        .into_iter()
        .flat_map(|e| stream.agent_event(e))
        .map(|e| match e {
            CoreEvent::Status { text, .. } => text,
            _ => String::new(),
        })
        .collect();
        assert_eq!(texts[0], COMPACTING_ASKED_TEXT);
        assert!(texts[1].contains("about 1234 tokens"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("continuing")), "{texts:?}");
    }
}
