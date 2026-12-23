//! A source's messages made into a history a provider accepts ([`settle`]): every tool call has
//! its result right after it (a placeholder where the source recorded none: a turn that was
//! stopped, a row that could not be read), a result without its call is dropped, call ids are
//! unique among the calls that wait together, tool names are ones an API takes, and no message is
//! empty. Results are in messages of their own (the request's format puts a message's text before
//! the results it holds). The stored thread is then valid as it is, not only after
//! `fix_conversation` has removed what it cannot pair at send time. Message ids are unique too: a
//! later change to a message finds it by its id.
//!
//! A result is seen by whoever sees its call (`userVisible` / `agentVisible`), whatever the source
//! says of it: the model never gets a call without its result, or the other way round. A message
//! the model does not see never comes between a call it does see and its result.
//!
//! Ours.

use std::collections::{HashSet, VecDeque};

use athena_llm::conversation::message::{Message, MessageContent};
use rmcp::model::{CallToolResult, ContentBlock, Role};

/// What the result of a call says when the source has none.
pub const NO_RESULT: &str = "No result was recorded for this call (imported thread).";
/// The longest tool name an API takes.
const NAME_CHARS: usize = 64;

/// Who sees a message: the user, the model.
type Audience = (bool, bool);

fn audience(message: &Message) -> Audience {
    (message.is_user_visible(), message.is_agent_visible())
}

/// A call that waits for its result.
struct Open {
    /// The id the source gave it (results name this one).
    original: String,
    /// The id it has now.
    id: String,
    /// Who sees the call, and so its result.
    seen: Audience,
}

/// The calls that wait.
#[derive(Default)]
struct Waiting {
    calls: VecDeque<Open>,
    /// The created time of the message that made them.
    created: i64,
    /// A result has come since they were made: what comes next from the model is past them.
    answered: bool,
}

impl Waiting {
    /// Placeholders for the calls still waiting that a message seen by `seen` would come before
    /// the results of, for someone who sees them.
    fn placeholders(&mut self, seen: Audience) -> Vec<(Audience, MessageContent)> {
        let (closed, open) = std::mem::take(&mut self.calls)
            .into_iter()
            .partition(|call| seen.1 || !call.seen.1);
        self.calls = open;
        let closed: VecDeque<Open> = closed;
        closed
            .into_iter()
            .map(|call| {
                let result = CallToolResult::error(vec![ContentBlock::text(NO_RESULT)]);
                (
                    call.seen,
                    MessageContent::tool_response(call.id, Ok(result)),
                )
            })
            .collect()
    }

    /// Stores the placeholders as messages of their own.
    fn close(&mut self, seen: Audience, out: &mut Vec<Message>) {
        let answers = self.placeholders(seen);
        push_answers(answers, self.created, out);
    }
}

/// Stores results, one message for each audience.
fn push_answers(answers: Vec<(Audience, MessageContent)>, created: i64, out: &mut Vec<Message>) {
    let mut messages: Vec<(Audience, Message)> = Vec::new();
    for (seen, answer) in answers {
        let at = messages.iter().position(|(s, _)| *s == seen);
        let at = at.unwrap_or_else(|| {
            let mut message = Message::user().with_visibility(seen.0, seen.1);
            message.created = created;
            messages.push((seen, message));
            messages.len() - 1
        });
        messages[at].1.content.push(answer);
    }
    out.extend(messages.into_iter().map(|(_, message)| message));
}

/// `messages` as a valid history (see the module). Every message has an id of its own.
pub fn settle(messages: Vec<Message>) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::with_capacity(messages.len());
    let mut waiting = Waiting::default();
    for mut message in messages {
        // Questions of the source's screen: nothing here can answer them.
        message.content.retain(|c| {
            !matches!(
                c,
                MessageContent::ToolConfirmationRequest(_) | MessageContent::ActionRequired(_)
            )
        });
        match message.role {
            Role::Assistant => assistant(message, &mut waiting, &mut out),
            Role::User => user(message, &mut waiting, &mut out),
        }
    }
    waiting.close((true, true), &mut out);
    out.retain(|m| {
        !m.content.is_empty()
            && !m
                .content
                .iter()
                .all(|c| matches!(c, MessageContent::Text(t) if t.text.is_empty()))
    });
    let mut ids = HashSet::new();
    out.into_iter()
        .map(|mut message| {
            let fresh = |id: &String| !id.is_empty() && ids.insert(id.clone());
            if !message.id.as_ref().is_some_and(fresh) {
                message.id = None;
            }
            message.with_generated_id_if_missing()
        })
        .collect()
}

fn assistant(mut message: Message, waiting: &mut Waiting, out: &mut Vec<Message>) {
    // The model speaks again after results came: what is still waiting will not.
    let seen = audience(&message);
    if waiting.answered {
        waiting.close(seen, out);
    }
    let (results, content): (Vec<_>, Vec<_>) = std::mem::take(&mut message.content)
        .into_iter()
        .partition(|c| matches!(c, MessageContent::ToolResponse(_)));
    message.content = content;
    let mut taken: HashSet<String> = waiting.calls.iter().map(|c| c.id.clone()).collect();
    let mut calls = Vec::new();
    for part in &mut message.content {
        let MessageContent::ToolRequest(request) = part else {
            continue;
        };
        if let Ok(call) = &mut request.tool_call {
            call.name = tool_name(&call.name).into();
        }
        let original = request.id.clone();
        if original.is_empty() || taken.contains(&original) {
            let base = if original.is_empty() {
                "call"
            } else {
                original.as_str()
            };
            // Counted from the ids there are, so that many of the same do not start over.
            request.id = ((taken.len() + 1).max(2)..)
                .map(|n| format!("{base}_{n}"))
                .find(|id| !taken.contains(id))
                .unwrap_or_default();
        }
        taken.insert(request.id.clone());
        calls.push(Open {
            original,
            id: request.id.clone(),
            seen,
        });
    }
    let created = message.created;
    if !message.content.is_empty() {
        out.push(message);
    }
    if !calls.is_empty() {
        waiting.created = created;
        waiting.answered = false;
        waiting.calls.extend(calls);
    }
    // Some sources keep a call and its result in one message.
    if !results.is_empty() {
        let mut answers = Message::user().with_visibility(seen.0, seen.1);
        answers.created = created;
        answers.content = results;
        user(answers, waiting, out);
    }
}

fn user(mut message: Message, waiting: &mut Waiting, out: &mut Vec<Message>) {
    let mut answers = Vec::new();
    let mut rest = Vec::new();
    for part in std::mem::take(&mut message.content) {
        match part {
            // A user message makes no calls.
            MessageContent::ToolRequest(_) => {}
            MessageContent::ToolResponse(mut response) => {
                let at = waiting.calls.iter().position(|c| c.original == response.id);
                // A result without its call is dropped.
                if let Some(call) = at.and_then(|at| waiting.calls.remove(at)) {
                    response.id = call.id;
                    waiting.answered = true;
                    answers.push((call.seen, MessageContent::ToolResponse(response)));
                }
            }
            other => rest.push(other),
        }
    }
    let created = if answers.is_empty() {
        waiting.created
    } else {
        message.created
    };
    if !rest.is_empty() {
        // The user went on: the calls left are answered first.
        answers.extend(waiting.placeholders(audience(&message)));
    }
    // Results first, in messages of their own (see the module).
    push_answers(answers, created, out);
    if !rest.is_empty() {
        message.content = rest;
        out.push(message);
    }
}

/// A name an API takes: letters, digits, `_` and `-`, at most [`NAME_CHARS`].
fn tool_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .take(NAME_CHARS)
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || c == '_' || c == '-' => c,
            _ => '_',
        })
        .collect();
    if clean.is_empty() {
        "tool".to_string()
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::CallToolRequestParams;

    fn call(message: Message, id: &str, name: &str) -> Message {
        message.with_tool_request(id, Ok(CallToolRequestParams::new(name.to_string())))
    }

    fn result(id: &str) -> Message {
        Message::user().with_tool_response(
            id,
            Ok(CallToolResult::success(vec![ContentBlock::text("ok")])),
        )
    }

    /// `(role, the ids it calls, the ids it answers, its text)` of each message.
    fn shape(messages: &[Message]) -> Vec<(Role, Vec<String>, Vec<String>, String)> {
        messages
            .iter()
            .map(|m| {
                let mut calls = Vec::new();
                let mut answers = Vec::new();
                for c in &m.content {
                    match c {
                        MessageContent::ToolRequest(r) => calls.push(r.id.clone()),
                        MessageContent::ToolResponse(r) => answers.push(r.id.clone()),
                        _ => {}
                    }
                }
                (m.role.clone(), calls, answers, m.as_concat_text())
            })
            .collect()
    }

    /// Each call is answered by the next messages before anything else happens, and there is no
    /// answer without a call: what every provider asks.
    pub(crate) fn assert_valid(messages: &[Message]) {
        let mut open: Vec<String> = Vec::new();
        for m in messages.iter().filter(|m| m.is_agent_visible()) {
            let results = m
                .content
                .iter()
                .filter(|c| matches!(c, MessageContent::ToolResponse(_)))
                .count();
            assert!(
                results == 0 || results == m.content.len(),
                "results beside something else in one message"
            );
            for c in &m.content {
                match c {
                    MessageContent::ToolResponse(r) => {
                        let at = open.iter().position(|id| *id == r.id);
                        open.remove(at.unwrap_or_else(|| panic!("orphan result {}", r.id)));
                    }
                    MessageContent::ToolRequest(r) => open.push(r.id.clone()),
                    _ => assert!(
                        m.role == Role::Assistant || open.is_empty(),
                        "text before the results of {open:?}"
                    ),
                }
            }
        }
        assert!(open.is_empty(), "calls without a result: {open:?}");
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_call_without_a_result_gets_one_and_a_result_without_a_call_goes() {
        let messages = settle(vec![
            Message::user().with_text("go"),
            call(
                call(Message::assistant(), "a", "read_file"),
                "b",
                "terminal",
            ),
            result("a"),
            result("nobody"),
            Message::user().with_text("and now?"),
            call(Message::assistant().with_text("running"), "c", "terminal"),
        ]);
        assert_valid(&messages);
        let shape = shape(&messages);
        assert_eq!(shape[2].2, ids(&["a"]));
        // b has its placeholder before the user's next words.
        assert_eq!(shape[3].2, ids(&["b"]));
        assert_eq!(shape[4].3, "and now?");
        // The last call, stopped before it ran.
        assert_eq!(shape.last().unwrap().2, ids(&["c"]));
        assert_eq!(shape.len(), 7);
        assert!(format!("{:?}", messages.last().unwrap()).contains(NO_RESULT));
        assert!(messages.iter().all(|m| m.id.is_some()));
    }

    #[test]
    fn words_in_a_message_of_results_go_after_them() {
        let mut mixed = result("a").with_text("stop, look at this");
        mixed.id = Some("kept".to_string());
        let messages = settle(vec![
            call(call(Message::assistant(), "a", "x"), "b", "y"),
            mixed,
        ]);
        assert_valid(&messages);
        let shape = shape(&messages);
        // The result there was, the placeholder, then the words.
        assert_eq!(shape.len(), 3);
        assert_eq!(shape[1].2, ids(&["a", "b"]));
        assert_eq!(shape[2].3, "stop, look at this");
        assert_eq!(messages[2].id.as_deref(), Some("kept"));
        assert_ne!(messages[1].id, messages[2].id);
    }

    #[test]
    fn calls_over_several_messages_are_answered_after_them() {
        let messages = settle(vec![
            call(Message::assistant(), "a", "x"),
            call(Message::assistant(), "b", "y"),
            result("a"),
            result("b"),
            Message::assistant().with_text("done"),
        ]);
        assert_valid(&messages);
        assert_eq!(messages.len(), 5);
        assert!(!format!("{messages:?}").contains(NO_RESULT));
        // A call the model went on without: answered before it speaks again.
        let messages = settle(vec![
            call(call(Message::assistant(), "a", "x"), "b", "y"),
            result("b"),
            Message::assistant().with_text("done"),
            Message::user().with_text("thanks"),
        ]);
        assert_valid(&messages);
        assert_eq!(shape(&messages)[2].2, ids(&["a"]));
    }

    #[test]
    fn ids_repeated_together_are_told_apart_and_reused_ones_are_fine() {
        let messages = settle(vec![
            call(call(Message::assistant(), "call_0", "x"), "call_0", "y"),
            result("call_0"),
            result("call_0"),
            call(Message::assistant(), "call_0", "x"),
            result("call_0"),
            call(Message::assistant(), "", "a b.c"),
        ]);
        assert_valid(&messages);
        let shape = shape(&messages);
        assert_eq!(shape[0].1, ids(&["call_0", "call_0_2"]));
        assert_eq!(shape[1].2, ids(&["call_0"]));
        assert_eq!(shape[2].2, ids(&["call_0_2"]));
        assert_eq!(shape[3].1, ids(&["call_0"]));
        assert_eq!(shape[5].1, ids(&["call_2"]));
        let MessageContent::ToolRequest(request) = &messages[5].content[0] else {
            panic!("a call");
        };
        assert_eq!(request.tool_call.as_ref().unwrap().name, "a_b_c");
    }

    #[test]
    fn a_call_and_its_result_in_one_message_are_parted() {
        let both = call(Message::assistant(), "a", "x").with_tool_response(
            "a",
            Ok(CallToolResult::success(vec![ContentBlock::text("ok")])),
        );
        let messages = settle(vec![both, Message::user().with_text("next")]);
        assert_valid(&messages);
        assert_eq!(shape(&messages)[1].0, Role::User);
        assert_eq!(shape(&messages)[1].2, ids(&["a"]));
    }

    /// A source can say that the model does not see a result whose call it sees.
    #[test]
    fn a_result_is_seen_by_whoever_sees_its_call() {
        let messages = settle(vec![
            call(Message::assistant(), "a", "x").with_visibility(true, false),
            call(Message::assistant(), "b", "y"),
            result("a"),
            result("b").with_visibility(true, false),
            call(Message::assistant(), "c", "x").with_visibility(true, false),
            call(Message::assistant(), "d", "y"),
            Message::user().with_text("next"),
        ]);
        assert_valid(&messages);
        let seen: Vec<(Vec<String>, bool)> = messages
            .iter()
            .zip(shape(&messages))
            .filter(|(_, shape)| !shape.2.is_empty())
            .map(|(m, shape)| (shape.2, m.is_agent_visible()))
            .collect();
        assert_eq!(
            seen,
            [
                (ids(&["a"]), false),
                (ids(&["b"]), true),
                (ids(&["c"]), false),
                (ids(&["d"]), true)
            ]
        );
    }

    #[test]
    fn message_ids_are_made_unique() {
        let said = |id: &str| Message::user().with_text("hi").with_id(id);
        let messages = settle(vec![said("m"), said("m"), said(""), said("n")]);
        let ids: HashSet<&str> = messages.iter().filter_map(|m| m.id.as_deref()).collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.contains("m") && ids.contains("n") && !ids.contains(""));
    }

    /// What the model does not see never splits what it does see.
    #[test]
    fn a_hidden_message_between_a_call_and_its_result_leaves_them_together() {
        let notice = Message::user()
            .with_text("shown only")
            .with_visibility(true, false);
        let messages = settle(vec![
            call(Message::assistant(), "a", "x"),
            notice,
            result("a"),
            Message::assistant().with_text(""),
        ]);
        assert_valid(&messages);
        assert!(!format!("{messages:?}").contains(NO_RESULT));
        assert_eq!(messages.len(), 3);
    }
}
