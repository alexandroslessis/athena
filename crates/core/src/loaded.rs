//! The skills whose text entered a conversation, and how each came in (CP11.12): attached to a
//! message by the local index (its `<context>` block), named by the user (`/name`, a bundle, a
//! message naming several, also inside `/plan`, `/init`, `/learn`, `/review` and a steer), or read
//! by the agent (`skill_view`).
//!
//! All of it is read from the messages themselves, so a reopened thread says the same and nothing
//! new is stored (ground rule 4). A compaction takes text out of what the model sees: a skill none
//! of whose loads are still there is not listed ([`in_context`]).

use std::collections::HashMap;

use athena_llm::conversation::message::{Message, MessageContent};
use rmcp::model::Role;
use serde_json::Value;

use crate::transcript::{tool_result_is_error, tool_result_text, without_think_tags};

/// How a skill's text came into a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadedBy {
    /// The local index attached it to a message.
    Automatically,
    /// The user's message named it.
    User,
    /// The agent read it with `skill_view`.
    Agent,
}

impl LoadedBy {
    /// How the thread details say it.
    pub fn words(self) -> &'static str {
        match self {
            LoadedBy::Automatically => "automatically",
            LoadedBy::User => "by you",
            LoadedBy::Agent => "by the agent",
        }
    }
}

/// One skill's text entering the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSkill {
    pub name: String,
    pub by: LoadedBy,
}

/// A skill of a thread, with every way it came in (each once, in the order it first did).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSkill {
    pub name: String,
    pub by: Vec<LoadedBy>,
}

/// Puts `loaded` into a thread's list: one entry per skill, in the order each first came in.
pub fn add(list: &mut Vec<ThreadSkill>, loaded: &LoadedSkill) {
    match list.iter_mut().find(|skill| skill.name == loaded.name) {
        Some(skill) => {
            if !skill.by.contains(&loaded.by) {
                skill.by.push(loaded.by);
            }
        }
        None => list.push(ThreadSkill {
            name: loaded.name.clone(),
            by: vec![loaded.by],
        }),
    }
}

/// The skills a user's message brought in: the ones attached to it, then the ones its text loads.
/// Empty for another message.
pub fn in_prompt(message: &Message) -> Vec<LoadedSkill> {
    if message.role != Role::User {
        return Vec::new();
    }
    let mut found: Vec<LoadedSkill> = Vec::new();
    let attached = message
        .metadata
        .operation_note(athena_store::PREINJECT_NOTE, "skills")
        .and_then(Value::as_array);
    for name in attached.into_iter().flatten().filter_map(Value::as_str) {
        found.push(LoadedSkill {
            name: name.to_string(),
            by: LoadedBy::Automatically,
        });
    }
    let typed = match athena_tools::references::typed_text(message) {
        Some(typed) => typed.to_string(),
        None => {
            let mut text = String::new();
            for content in &message.content {
                if let MessageContent::Text(t) = content {
                    text.push_str(&without_think_tags(&t.text));
                }
            }
            athena_runtime::preinject::strip(message, text)
        }
    };
    for name in named(&typed) {
        found.push(LoadedSkill {
            name,
            by: LoadedBy::User,
        });
    }
    found
}

/// The skills the text of a user message loads: a message naming several, a bundle or one
/// `/name`, possibly inside a coding command's prompt or a steer's markers.
fn named(text: &str) -> Vec<String> {
    let text = steered(text).unwrap_or(text);
    if let Some((_, argument)) = crate::commands::command_argument(text) {
        return loaded_by_text(&argument);
    }
    loaded_by_text(text)
}

fn loaded_by_text(text: &str) -> Vec<String> {
    let mentioned = athena_tools::skill_mentions::loaded_skills(text);
    if !mentioned.is_empty() {
        return mentioned;
    }
    if let Some(members) = athena_tools::bundle_loaded(text) {
        return members;
    }
    athena_tools::skills::describe_invocation(text)
        .map(|(name, _)| vec![name])
        .unwrap_or_default()
}

/// What a steer's note to the model wraps (`ops::DeliverSteer`).
fn steered(text: &str) -> Option<&str> {
    use athena_prompts::text::{STEER_MARKER_CLOSE, STEER_MARKER_OPEN};
    text.strip_prefix(STEER_MARKER_OPEN.trim_end())?
        .strip_prefix('\n')?
        .strip_suffix(STEER_MARKER_CLOSE)?
        .strip_suffix('\n')
}

/// The skill a `skill_view` call read, when its result puts the skill's text in front of the
/// model: not a supporting file, not a failure, not a note that stands in for text which is there
/// already (an identical repeat) or gone (a compaction's stub).
pub fn viewed(args: &Value, result: &str, is_error: bool) -> Option<String> {
    let string = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if is_error || string(args, "file_path").is_some() {
        return None;
    }
    let result = result.trim_start();
    // Too long for the context: saved to a file, its start kept (the name is not in it). The call
    // may have named the skill by its place (`writing/alpha`): the folder is the skill's name.
    if result.starts_with("<persisted-output>") {
        let name = string(args, "name")?;
        let name = name.trim_end_matches("/SKILL.md");
        return Some(name.rsplit('/').next().unwrap_or(name).to_string());
    }
    // The result is JSON; a note may follow it.
    let json: Value = serde_json::Deserializer::from_str(result)
        .into_iter::<Value>()
        .next()?
        .ok()?;
    if !json.is_object()
        || json.get("success") == Some(&Value::Bool(false))
        || json.get("file").is_some()
    {
        return None;
    }
    string(&json, "name").or_else(|| string(args, "name"))
}

/// The skills whose text the model still has in `messages`, in the order each first came in.
pub fn in_context(messages: &[Message]) -> Vec<ThreadSkill> {
    // `skill_view` call id → its arguments (a result is read with its call, wherever that is).
    let mut views: HashMap<&str, Value> = HashMap::new();
    let mut found = Vec::new();
    for message in messages {
        let seen = message.is_agent_visible();
        if seen {
            for loaded in in_prompt(message) {
                add(&mut found, &loaded);
            }
        }
        for content in &message.content {
            match content {
                MessageContent::ToolRequest(request) => {
                    if let Ok(call) = &request.tool_call
                        && call.name == "skill_view"
                    {
                        let args = call.arguments.clone().map(Value::Object);
                        views.insert(&request.id, args.unwrap_or_default());
                    }
                }
                MessageContent::ToolResponse(response) if seen => {
                    if let Some(args) = views.get(response.id.as_str())
                        && let Some(name) = viewed(
                            args,
                            &tool_result_text(content),
                            tool_result_is_error(content),
                        )
                    {
                        add(
                            &mut found,
                            &LoadedSkill {
                                name,
                                by: LoadedBy::Agent,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use athena_tools::skills::{SkillStore, SkillsConfig};
    use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
    use serde_json::json;

    use super::*;

    fn store() -> (athena_testdir::TestDir, SkillStore) {
        let dir = athena_testdir::tempdir().unwrap();
        let store = SkillStore::new(dir.path().join("skills"), SkillsConfig::default());
        for name in ["alpha", "beta"] {
            let content = format!(
                "---\nname: {name}\ndescription: Skill {name}.\n---\n\n# {name}\n\nDo {name}.\n"
            );
            let folder = store.root().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("SKILL.md"), content).unwrap();
        }
        (dir, store)
    }

    fn attached(text: &str, skills: &[&str]) -> Message {
        let block = athena_runtime::preinject::Block {
            text: "<context>\nthe skills\n</context>".into(),
            skills: skills.iter().map(|s| s.to_string()).collect(),
            memory: vec![],
            project_skills: vec![],
        };
        let mut message = Message::user().with_text(format!("{}\n\n{text}", block.text));
        block.note(&mut message);
        message
    }

    fn ways(list: &[LoadedSkill]) -> Vec<(&str, LoadedBy)> {
        list.iter().map(|s| (s.name.as_str(), s.by)).collect()
    }

    fn of(text: &str) -> Vec<(String, LoadedBy)> {
        in_prompt(&Message::user().with_text(text))
            .into_iter()
            .map(|s| (s.name, s.by))
            .collect()
    }

    fn by_you(names: &[&str]) -> Vec<(String, LoadedBy)> {
        names
            .iter()
            .map(|n| (n.to_string(), LoadedBy::User))
            .collect()
    }

    #[test]
    fn what_a_prompt_brought_is_read_from_the_message() {
        let (_dir, store) = store();
        store
            .save_bundle("both", "", &["alpha".into(), "beta".into()], "", None)
            .unwrap();
        let one = store.invocation_message("alpha", "go").unwrap();
        let several = store
            .mention_message("use /beta then /alpha", &["beta".into(), "alpha".into()])
            .unwrap();
        let bundle = store.bundle_message("both", "go").unwrap();
        assert_eq!(of(&one), by_you(&["alpha"]));
        assert_eq!(of(&several), by_you(&["beta", "alpha"]));
        // A bundle's members, not its name.
        assert_eq!(of(&bundle), by_you(&["alpha", "beta"]));
        // Inside a command's prompt, /review's instructions and a steer's note.
        assert_eq!(
            of(&athena_prompts::coding::plan_message(&several)),
            by_you(&["beta", "alpha"])
        );
        assert_eq!(
            of(&athena_prompts::review::learn_message(&one)),
            by_you(&["alpha"])
        );
        assert_eq!(
            of(&format!("/review {several}")),
            by_you(&["beta", "alpha"])
        );
        let steer = format!(
            "{}\n{several}\n{}",
            athena_prompts::text::STEER_MARKER_OPEN.trim_end(),
            athena_prompts::text::STEER_MARKER_CLOSE
        );
        assert_eq!(of(&steer), by_you(&["beta", "alpha"]));
        // A plain message, a name that is only mentioned, a reply.
        assert!(of("run /alpha").is_empty());
        assert!(of("/plan the release").is_empty());
        assert!(in_prompt(&Message::assistant().with_text(&one)).is_empty());
        // What the index attached comes first, and the block is not read as typed text.
        let message = attached("tidy up", &["gamma"]);
        assert_eq!(
            ways(&in_prompt(&message)),
            [("gamma", LoadedBy::Automatically)]
        );
        let message = attached(&one, &["gamma"]);
        assert_eq!(
            ways(&in_prompt(&message)),
            [
                ("gamma", LoadedBy::Automatically),
                ("alpha", LoadedBy::User)
            ]
        );
    }

    #[test]
    fn a_view_counts_when_the_skills_own_text_is_the_result() {
        let args = json!({"name": "writing/alpha"});
        let ok = json!({"success": true, "name": "alpha", "content": "# alpha"}).to_string();
        assert_eq!(viewed(&args, &ok, false).as_deref(), Some("alpha"));
        // A note after the result, and a result too long for the context.
        let noted = format!("{ok}\n\n[athena note: something]");
        assert_eq!(viewed(&args, &noted, false).as_deref(), Some("alpha"));
        assert_eq!(
            viewed(&args, "<persisted-output>\n...", false).as_deref(),
            Some("alpha"),
            "the skill's name, not the place the call gave"
        );
        // A supporting file, a failure, a stand-in note, a stub, garbage.
        let file = json!({"success": true, "name": "alpha", "file": "a.md", "content": "x"});
        assert_eq!(
            viewed(&json!({"name": "alpha", "file_path": "a.md"}), &ok, false),
            None
        );
        assert_eq!(viewed(&args, &file.to_string(), false), None);
        assert_eq!(viewed(&args, &ok, true), None);
        let failed = json!({"success": false, "error": "not found"}).to_string();
        assert_eq!(viewed(&args, &failed, false), None);
        for stub in [
            "[athena note: this result is byte-identical to an earlier one]",
            "[skill_view] name=alpha (9000 chars)",
            "[skill_view output demoted at compaction — 9000 chars preserved in session history.]",
            "Error",
        ] {
            assert_eq!(viewed(&args, stub, false), None, "{stub}");
        }
    }

    fn call(id: &str, name: &str) -> Message {
        let args = json!({"name": name}).as_object().cloned().unwrap();
        Message::assistant().with_tool_request(
            id,
            Ok(CallToolRequestParams::new("skill_view").with_arguments(args)),
        )
    }

    fn result(id: &str, text: &str) -> Message {
        let content = vec![ContentBlock::text(text)];
        Message::user().with_tool_response(id, Ok(CallToolResult::success(content)))
    }

    #[test]
    fn what_the_model_no_longer_sees_is_not_listed() {
        let (_dir, store) = store();
        let one = store.invocation_message("alpha", "go").unwrap();
        let body = |name: &str| json!({"success": true, "name": name, "content": "x"}).to_string();
        let messages = vec![
            Message::user().with_text(&one),
            call("c1", "beta"),
            result("c1", &body("beta")),
            attached("and tidy up", &["alpha", "gamma"]),
        ];
        let names = |messages: &[Message]| -> Vec<(String, Vec<LoadedBy>)> {
            in_context(messages)
                .into_iter()
                .map(|s| (s.name, s.by))
                .collect()
        };
        use LoadedBy::{Agent, Automatically, User};
        assert_eq!(
            names(&messages),
            [
                ("alpha".to_string(), vec![User, Automatically]),
                ("beta".to_string(), vec![Agent]),
                ("gamma".to_string(), vec![Automatically]),
            ]
        );
        // A compaction: the old turns are hidden from the model, the result left as a stub.
        let mut compacted = messages;
        for message in &mut compacted[..3] {
            message.metadata = message.metadata.clone().with_agent_invisible();
        }
        compacted.push(result("c1", "[skill_view] name=beta (900 chars)"));
        assert_eq!(
            names(&compacted),
            [
                ("alpha".to_string(), vec![Automatically]),
                ("gamma".to_string(), vec![Automatically]),
            ]
        );
    }
}
