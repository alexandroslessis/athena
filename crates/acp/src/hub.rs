//! Which socket each session's events go to, and the page's JSON for the core's events. Every
//! event the page sees goes out here: the gateway's own (`emit`) and the core's (`CoreEvent`s,
//! translated by the [`Listener`] impl into the frames: `message.delta`, `tool.start`, the
//! canonical prompt events `approval.request` / `clarify.request` and their `*.settled`, ...). The
//! questions themselves (waiting for an answer, `approval.respond` / `clarify.respond`) are the
//! core's (`athena_core::questions`).

use std::collections::HashMap;
use std::sync::Mutex;

use athena_core::{Ask, Asker, CoreEvent, Listener, OpenQuestion, RetryEvent};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// Where a connection's outgoing frames go.
pub type Outbox = mpsc::UnboundedSender<String>;

/// The approval choices, in its order.
pub use athena_core::APPROVAL_CHOICES;

#[derive(Default)]
pub struct Hub {
    /// Session id → the socket that last created, resumed or prompted it.
    subscribers: Mutex<HashMap<String, Outbox>>,
}

impl Hub {
    pub fn subscribe(&self, session_id: &str, outbox: &Outbox) {
        if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.insert(session_id.to_string(), outbox.clone());
        }
    }

    /// The sessions a page is following.
    pub fn followed(&self) -> Vec<String> {
        self.subscribers
            .lock()
            .map(|subscribers| {
                subscribers
                    .iter()
                    .filter(|(_, outbox)| !outbox.is_closed())
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn outbox(&self, session_id: &str) -> Option<Outbox> {
        let subscribers = self.subscribers.lock().ok()?;
        subscribers
            .get(session_id)
            .filter(|outbox| !outbox.is_closed())
            .cloned()
    }

    /// Sends a session event to the socket following that session. `false` when none is.
    pub fn emit(&self, session_id: &str, event: &str, payload: Value) -> bool {
        // The wire log (`RUST_LOG=athena_acp::wire=debug`): every event but the streamed
        // text, with the turn state the page acts on.
        if !matches!(event, "message.delta" | "reasoning.delta") {
            tracing::debug!(
                target: "athena_acp::wire",
                "→ {event} {session_id} running={} status={}",
                payload["running"],
                payload["status"],
            );
        }
        let Some(outbox) = self.outbox(session_id) else {
            return false;
        };
        let frame = json!({
            "jsonrpc": "2.0",
            "method": "event",
            // The profile the page treats as this backend's (what an unnamed one means anyway);
            // some updates, like the approval mode, apply only from an event that names it.
            "params": {"type": event, "session_id": session_id, "profile": "default", "payload": payload},
        });
        outbox.send(frame.to_string()).is_ok()
    }
}

/// A question as the page's card payload (`approval.request` / `clarify.request`, and
/// `session.resume`'s `prompts`).
pub fn question_payload(prompt_id: &str, ask: &Ask, asker: Option<&Asker>) -> Value {
    let mut payload = match ask {
        Ask::Approval {
            command,
            description,
            choices,
        } => json!({
            "command": command,
            "description": description,
            "choices": choices,
        }),
        Ask::Clarify {
            question,
            choices,
            multi_select,
        } => json!({
            "question": question,
            "choices": choices,
            "multi_select": multi_select,
        }),
        // Not asked in an editor (see `deliver`).
        Ask::Models { .. } => json!({}),
    };
    payload["prompt_id"] = Value::String(prompt_id.to_string());
    payload["kind"] = Value::String(ask.kind().as_str().to_string());
    // A subagent's question, by name (the thread's own agent has none).
    if let Some(asker) = asker {
        payload["asker"] = json!({
            "subagent_id": asker.id,
            "who": asker.who(),
            "label": asker.label(),
        });
    }
    // The page answers a card only while its generation is the session's.
    payload["execution_generation"] = json!(crate::gateway::EXECUTION_GENERATION);
    payload
}

/// A session's open questions as the page's card payloads.
pub fn open_payloads(open: &[OpenQuestion]) -> Vec<Value> {
    open.iter()
        .map(|q| question_payload(&q.prompt_id, &q.ask, q.asker.as_ref()))
        .collect()
}

impl Listener for Hub {
    /// The core's events and the end of a turn are the gateway's own
    /// frames (`session.usage`, `message.complete`), built from more than the event; background
    /// processes and the review's result have no page event (they are logged).
    fn deliver(&self, event: &CoreEvent) -> bool {
        let id = event.session_id();
        match event {
            CoreEvent::TextDelta { text, .. } => {
                self.emit(id, "message.delta", json!({"text": text}))
            }
            CoreEvent::ReasoningDelta { text, .. } => {
                self.emit(id, "reasoning.delta", json!({"text": text}))
            }
            CoreEvent::ToolStarted {
                tool_id,
                name,
                args,
                ..
            } => self.emit(
                id,
                "tool.start",
                json!({"tool_id": tool_id, "name": name, "args": args}),
            ),
            // The running row shows the message beside its timer, and the clicked-open row
            // renders it as its output while the call works (patches/0017). The payload is the
            // contract's ToolProgressPayload.
            CoreEvent::ToolProgress {
                tool_id,
                name,
                progress,
                message,
                ..
            } => self.emit(
                id,
                "tool.progress",
                json!({
                    "tool_id": tool_id,
                    "name": name,
                    "progress": progress,
                    "total": Value::Null,
                    "percent": Value::Null,
                    "message": message,
                }),
            ),
            CoreEvent::ToolCompleted {
                tool_id,
                name,
                text,
                ..
            } => {
                // The tools return JSON; the card reads `result` as the value.
                let result = serde_json::from_str::<Value>(text)
                    .unwrap_or_else(|_| Value::String(text.clone()));
                self.emit(
                    id,
                    "tool.complete",
                    json!({
                        "tool_id": tool_id,
                        "name": name,
                        "result": result,
                        "result_text": text,
                    }),
                )
            }
            // The page keeps `fallback` ones as a system line; `compacting` / `compacted` drive
            // its "summarizing" indicator.
            CoreEvent::Status { kind, text, .. } => {
                self.emit(id, "status.update", json!({"kind": kind, "text": text}))
            }
            // A failed request that is tried again (CP11.14): an editor has no row that counts
            // down, so the wait is a line; that the try began needs none.
            CoreEvent::Retry {
                retry:
                    RetryEvent::Waiting {
                        error,
                        attempt,
                        of,
                        wait,
                        ..
                    },
                ..
            } => {
                let text = athena_core::request_retry::wait_line(error, *attempt, *of, *wait);
                self.emit(id, "status.update", json!({"kind": "retry", "text": text}))
            }
            CoreEvent::TitleChanged { title, .. } => self.emit(
                id,
                "session.title",
                json!({"session_id": id, "title": title}),
            ),
            CoreEvent::ApprovalRequested {
                prompt_id,
                command,
                description,
                choices,
                asker,
                ..
            } => {
                let ask = Ask::Approval {
                    command: command.clone(),
                    description: description.clone(),
                    choices: choices.clone(),
                };
                let payload = question_payload(prompt_id, &ask, asker.as_ref());
                self.emit(id, "approval.request", payload)
            }
            CoreEvent::ClarifyRequested {
                prompt_id,
                question,
                choices,
                multi_select,
                asker,
                ..
            } => {
                let ask = Ask::Clarify {
                    question: question.clone(),
                    choices: choices.clone(),
                    multi_select: *multi_select,
                };
                let payload = question_payload(prompt_id, &ask, asker.as_ref());
                self.emit(id, "clarify.request", payload)
            }
            CoreEvent::Settled {
                prompt_id, kind, ..
            } => self.emit(
                id,
                &format!("{}.settled", kind.as_str()),
                json!({"prompt_id": prompt_id, "kind": kind.as_str()}),
            ),
            // The page turns a queued prompt's card into the user's bubble on the admission it
            // names (patches/0001), before `session.info` retires the card.
            CoreEvent::TurnStarted { admission_id, .. } => self.emit(
                id,
                "message.start",
                json!({"turn_id": admission_id, "admission_id": admission_id}),
            ),
            // A subagent's activity: the page's live subagent rows (the runtime builds
            // the payload).
            CoreEvent::Subagent { kind, payload, .. } => self.emit(id, kind, payload.clone()),
            // Never asked here: the gateway's turns do not say they can (`TurnOptions::
            // asks_child_models`), so subagents start on the agent's choice or the default.
            CoreEvent::ModelsRequested { .. } => false,
            // The gateway's own frames (`session.usage`, `message.complete`, `session.info`),
            // built from more than the event by its turn hooks (`gateway/turn.rs`).
            CoreEvent::Usage { .. }
            | CoreEvent::Retry { .. }
            | CoreEvent::TurnEnded { .. }
            | CoreEvent::QueueChanged { .. }
            | CoreEvent::QueuedFailed { .. }
            | CoreEvent::Idle { .. }
            | CoreEvent::ProcessChanged { .. }
            // What the agent was told of its background processes; its reply says what matters.
            | CoreEvent::BackgroundDelivered { .. }
            // Nothing of a turn runs on after it here: subagents are waited for.
            | CoreEvent::BackgroundRest { .. }
            | CoreEvent::ReviewFinished { .. }
            | CoreEvent::CuratorStarted
            | CoreEvent::CuratorFinished { .. }
            // The editor shows the tool call that read a skill; it has no row of its own for this.
            | CoreEvent::SteerDelivered { .. }
            | CoreEvent::SkillsLoaded { .. }
            // The editor's card is one call: it follows the child by the `subagent.*` events above.
            | CoreEvent::SubagentSteps { .. }
            // The editor that sent the prompt asked for the cut.
            | CoreEvent::ThreadCut { .. } => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(rx: &mut mpsc::UnboundedReceiver<String>) -> Vec<Value> {
        let mut out = Vec::new();
        while let Ok(frame) = rx.try_recv() {
            out.push(serde_json::from_str(&frame).unwrap());
        }
        out
    }

    /// CP11.14: the wait before a failed request is tried again is one status line; the try itself
    /// and its end say nothing.
    #[test]
    fn a_retrys_wait_is_a_status_line() {
        let hub = Hub::default();
        let (outbox, mut page) = mpsc::unbounded_channel();
        hub.subscribe("s1", &outbox);
        let send = |retry| {
            hub.deliver(&CoreEvent::Retry {
                session_id: "s1".into(),
                retry,
            })
        };
        assert!(send(RetryEvent::Waiting {
            error: "Server error (503 Service Unavailable): busy".into(),
            attempt: 1,
            of: 4,
            wait: std::time::Duration::from_secs(5),
            dropped_thinking: false,
        }));
        assert!(!send(RetryEvent::Trying { attempt: 1, of: 4 }));
        assert!(!send(RetryEvent::Over));
        let frames = frames(&mut page);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["params"]["type"], "status.update");
        assert_eq!(
            frames[0]["params"]["payload"]["text"],
            "Server error (503 Service Unavailable): busy. Trying again in 5 seconds (attempt 1 of 4)."
        );
    }

    /// The card goes out, in the payload's field order, and only to
    /// the socket following its session.
    #[test]
    fn an_approval_is_the_canonical_card_on_the_following_socket() {
        let hub = Hub::default();
        let (outbox, mut page) = mpsc::unbounded_channel();
        hub.subscribe("s1", &outbox);
        let request = CoreEvent::ApprovalRequested {
            session_id: "s1".into(),
            prompt_id: "p1".into(),
            command: "rm -rf build".into(),
            description: "recursive delete".into(),
            choices: APPROVAL_CHOICES.to_vec(),
            asker: None,
        };
        assert!(hub.deliver(&request));
        let frame = &frames(&mut page)[0];
        assert_eq!(frame["params"]["type"], "approval.request");
        assert_eq!(frame["params"]["session_id"], "s1");
        let payload = &frame["params"]["payload"];
        let keys: Vec<&str> = payload
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "command",
                "description",
                "choices",
                "prompt_id",
                "kind",
                "execution_generation"
            ]
        );
        assert_eq!(payload["kind"], "approval");
        assert!(hub.deliver(&CoreEvent::Settled {
            session_id: "s1".into(),
            prompt_id: "p1".into(),
            kind: athena_core::QuestionKind::Approval,
        }));
        assert_eq!(frames(&mut page)[0]["params"]["type"], "approval.settled");
        // Nobody follows s2: not shown, so the core denies it.
        let elsewhere = CoreEvent::ClarifyRequested {
            session_id: "s2".into(),
            prompt_id: "p2".into(),
            question: "Which?".into(),
            choices: vec![],
            multi_select: false,
            asker: None,
        };
        assert!(!hub.deliver(&elsewhere));
    }

    /// CP11.22: a subagent's question goes to its thread's socket and says whose it is.
    #[test]
    fn a_subagents_question_names_it() {
        let hub = Hub::default();
        let (outbox, mut page) = mpsc::unbounded_channel();
        hub.subscribe("s1", &outbox);
        assert!(hub.deliver(&CoreEvent::ClarifyRequested {
            session_id: "s1".into(),
            prompt_id: "p1".into(),
            question: "Which?".into(),
            choices: vec![],
            multi_select: false,
            asker: Some(Asker {
                id: "sa-1".into(),
                call: Some("d1".into()),
                index: 1,
                of: 3,
                title: "Find the parser".into(),
                background: false,
            }),
        }));
        let payload = &frames(&mut page)[0]["params"]["payload"];
        assert_eq!(
            payload["asker"],
            json!({"subagent_id": "sa-1", "who": "Subagent 2", "label": "Subagent 2 \u{b7} Find the parser"})
        );
    }

    #[test]
    fn a_tool_result_in_json_is_read_as_its_value() {
        let hub = Hub::default();
        let (outbox, mut page) = mpsc::unbounded_channel();
        hub.subscribe("s1", &outbox);
        hub.deliver(&CoreEvent::ToolCompleted {
            session_id: "s1".into(),
            tool_id: "c1".into(),
            name: "terminal".into(),
            text: r#"{"exit_code": 0}"#.into(),
            is_error: false,
        });
        let payload = &frames(&mut page)[0]["params"]["payload"];
        assert_eq!(payload["result"]["exit_code"], 0);
        assert_eq!(payload["result_text"], r#"{"exit_code": 0}"#);
    }
}
