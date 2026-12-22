//! The skills a message names with `/name` anywhere in it (the composer's skill chips): where a
//! name stands in the text ([`named_in`]), the message that carries what the user wrote with every
//! named skill loaded under it ([`SkillStore::mention_message`]), and what such a message was
//! typed as ([`describe_mentions`]).
//!
//! Why not one `invocation_message` per skill: that one holds one name and one instruction, so a
//! message with two skills, or with its skill in the middle of a sentence, could not be read back
//! as it was typed. Here the user's text is kept byte for byte between two rule lines, before the
//! skills, so retry, copy, edit and a reopened thread all show the same thing. A message that is
//! one leading `/name instruction` still goes as `invocation_message` (or a bundle's): stored
//! threads and the reviews that read them know that form.
//!
//! Nothing here looks for skills by itself: the caller passes the names (the chips'), and a
//! `/name` whose name it did not pass stays text. A pasted path or command loads nothing.
//!
//! t3code: none.

use std::ops::Range;

use crate::skills::SkillStore;

const PREFIX: &str = "[IMPORTANT: The user has invoked skills by name in the message below, indicating they want you to follow their instructions. The full content of each skill is loaded after the message.]\nSkills: ";
const LOADED: &str = "\nLoaded: ";
const MESSAGE: &str = "\n\nThe user's message:\n";

/// Whether a `/name` may start after `before` (the character left of the slash).
pub fn starts_word(before: Option<char>) -> bool {
    before.is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''))
}

/// Whether `rest`, what follows a name, leaves it whole: no letter, digit, `-`, `_` or slash
/// right after it, and no `.`/`:` that goes on with one (`/demo.rs`). A sentence may end after
/// it (`/demo.`).
pub fn ends_word(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some('.' | ':') => !chars.next().is_some_and(char::is_alphanumeric),
        Some(c) => !(c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '\\')),
    }
}

/// Where `text` names one of `names` as `/name`, a word of its own: the ranges (slash included)
/// in order, each with its name. The longest name wins (`/deploy-all` over `/deploy`).
pub fn named_in(text: &str, names: &[String]) -> Vec<(Range<usize>, String)> {
    let mut names: Vec<&String> = names.iter().filter(|n| !n.is_empty()).collect();
    if names.is_empty() {
        return Vec::new();
    }
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut found: Vec<(Range<usize>, String)> = Vec::new();
    for (at, _) in text.match_indices('/') {
        if found.last().is_some_and(|(range, _)| at < range.end)
            || !starts_word(text[..at].chars().next_back())
        {
            continue;
        }
        let rest = &text[at + 1..];
        let name = names
            .iter()
            .find(|n| rest.strip_prefix(n.as_str()).is_some_and(ends_word));
        if let Some(name) = name {
            found.push((at..at + 1 + name.len(), name.to_string()));
        }
    }
    found
}

/// The rule line around the user's text: one the text does not hold itself.
fn rule_for(text: &str) -> String {
    let mut rule = "-----".to_string();
    while text.contains(&rule) {
        rule.push('-');
    }
    rule
}

impl SkillStore {
    /// `text` with the skills and bundles of `names` it names loaded: the prompt to send. `text`
    /// itself when it names none of them. An error names the one that cannot be loaded (deleted,
    /// switched off, or refused by the checks of its folder): sending without it would quietly
    /// drop what the user asked for.
    ///
    /// Names are matched exactly against the catalog, never as a path.
    pub fn mention_message(&self, text: &str, names: &[String]) -> Result<String, String> {
        let mut wanted: Vec<String> = Vec::new();
        for (_, name) in named_in(text, names) {
            if !wanted.contains(&name) {
                wanted.push(name);
            }
        }
        let gone = |name: &str| {
            format!(
                "The skill /{name} could not be loaded: it was removed, switched off or refused."
            )
        };
        // The whole message is one command: the form a typed `/name instruction` always had.
        if let [name] = wanted.as_slice()
            && let Some(rest) = text
                .strip_prefix('/')
                .and_then(|t| t.strip_prefix(name.as_str()))
            && format!("/{name} {}", rest.trim()).trim_end() == text
        {
            let bundle = self.bundles().iter().any(|b| b.slug == *name);
            let message = if bundle {
                self.bundle_message(name, rest)
            } else if self.catalog().iter().any(|s| s.name == *name) {
                self.invocation_message(name, rest)
            } else {
                None
            };
            return message.ok_or_else(|| gone(name));
        }
        if wanted.is_empty() {
            return Ok(text.to_string());
        }
        let (catalog, bundles) = (self.catalog(), self.bundles());
        let mut loaded: Vec<String> = Vec::new();
        let mut blocks: Vec<String> = Vec::new();
        for name in &wanted {
            if let Some(bundle) = bundles.iter().find(|b| b.slug == *name) {
                if !bundle.instruction.is_empty() {
                    blocks.push(format!(
                        "[Instruction of the \"{}\" skill bundle: {}]",
                        bundle.name, bundle.instruction
                    ));
                }
                let mut any = false;
                for member in &bundle.skills {
                    let Some(skill) = catalog.iter().find(|s| s.name == *member) else {
                        continue;
                    };
                    any = true;
                    if loaded.contains(&skill.name) {
                        continue;
                    }
                    let note = format!("[Loaded as part of the \"{}\" skill bundle.]", bundle.name);
                    let block = self
                        .skill_block(skill, &note, "")
                        .ok_or_else(|| gone(member))?;
                    loaded.push(skill.name.clone());
                    blocks.push(block);
                }
                if !any {
                    return Err(gone(name));
                }
                continue;
            }
            if loaded.contains(name) {
                continue;
            }
            let note = format!("[The \"{name}\" skill, which the message names as /{name}.]");
            let block = catalog
                .iter()
                .find(|s| s.name == *name)
                .and_then(|skill| self.skill_block(skill, &note, ""))
                .ok_or_else(|| gone(name))?;
            loaded.push(name.clone());
            blocks.push(block);
        }
        let quoted = |names: &[String]| {
            let quoted: Vec<String> = names
                .iter()
                .map(|n| serde_json::Value::from(n.as_str()).to_string())
                .collect();
            quoted.join(", ")
        };
        let rule = rule_for(text);
        Ok(format!(
            "{PREFIX}{}{LOADED}{}{MESSAGE}{rule}\n{text}\n{rule}\n\n{}",
            quoted(&wanted),
            quoted(&loaded),
            blocks.join("\n\n")
        ))
    }
}

/// The header's lists (the names in the message, the skills loaded for them: a bundle's members
/// under its name) and what follows the header.
fn header(text: &str) -> Option<(Vec<String>, Vec<String>, &str)> {
    let (names, rest) = text.strip_prefix(PREFIX)?.split_once(LOADED)?;
    let (loaded, rest) = rest.split_once(MESSAGE)?;
    let list = |names: &str| serde_json::from_str(&format!("[{names}]")).ok();
    Some((list(names)?, list(loaded)?, rest))
}

/// `(what the user typed, the skills and bundles it names)` when `text` is a
/// [`SkillStore::mention_message`] with a header of its own; `None` for any other message.
pub fn describe_mentions(text: &str) -> Option<(String, Vec<String>)> {
    let (names, _, rest) = header(text)?;
    let (rule, rest) = rest.split_once('\n')?;
    let end = rest.find(&format!("\n{rule}\n"))?;
    Some((rest[..end].to_string(), names))
}

/// The skills such a message loaded (a bundle's members, not its name); empty for any other.
pub fn loaded_skills(text: &str) -> Vec<String> {
    header(text)
        .map(|(_, loaded, _)| loaded)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::describe_bundle_invocation;
    use crate::skills::{SkillsConfig, describe_invocation};

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn found(text: &str, of: &[&str]) -> Vec<String> {
        named_in(text, &names(of))
            .into_iter()
            .map(|(range, name)| {
                assert_eq!(text[range], format!("/{name}"));
                name
            })
            .collect()
    }

    fn store() -> (athena_testdir::TestDir, SkillStore) {
        let dir = athena_testdir::tempdir().unwrap();
        let store = SkillStore::new(dir.path().join("skills"), SkillsConfig::default());
        for name in ["alpha", "beta"] {
            let content = format!(
                "---\nname: {name}\ndescription: Skill {name}.\n---\n\n# {name}\n\nDo {name}.\n"
            );
            let created = store.manage_tool(
                &json!({"operations": [{"action": "create", "name": name, "content": content}]}),
            );
            assert_eq!(created["success"], true, "{created}");
        }
        store
            .save_bundle("both", "", &names(&["alpha", "beta"]), "Check first.", None)
            .unwrap();
        (dir, store)
    }

    #[test]
    fn a_name_is_found_only_as_a_word_of_its_own() {
        for text in [
            "/demo",
            "use /demo now",
            "a\n/demo",
            "end with /demo.",
            "(/demo)",
            "/demo: go",
            "\"/demo\"",
        ] {
            assert_eq!(found(text, &["demo"]), ["demo"], "{text}");
        }
        for text in [
            "a/demo",
            "/demo/x",
            "/demos",
            "/demo-two",
            "/demo.rs",
            "https://demo",
            "http://a/demo",
            "x,/demo",
            "//demo",
            "demo",
            "",
        ] {
            assert!(found(text, &["demo"]).is_empty(), "{text}");
        }
        assert_eq!(
            found("/demo-two /demo", &["demo", "demo-two"]),
            ["demo-two", "demo"]
        );
        assert!(found("/demo", &[]).is_empty());
        assert_eq!(found("é /demo ü", &["demo"]), ["demo"]);
    }

    #[test]
    fn two_skills_are_loaded_once_each_and_the_text_reads_back_as_typed() {
        let (_dir, store) = store();
        let text = "first /beta, then /alpha\n\n-----\nand /beta again ";
        let message = store
            .mention_message(text, &names(&["alpha", "beta"]))
            .unwrap();
        assert_eq!(message.matches("Do alpha.").count(), 1);
        assert_eq!(message.matches("Do beta.").count(), 1);
        assert_eq!(
            describe_mentions(&message),
            Some((text.to_string(), names(&["beta", "alpha"])))
        );
        assert_eq!(describe_invocation(&message), None);
        assert_eq!(describe_bundle_invocation(&message), None);
        assert_eq!(store.usage("alpha"), (1, 1));
    }

    #[test]
    fn one_leading_command_keeps_the_form_it_always_had() {
        let (_dir, store) = store();
        let one = store
            .mention_message("/alpha do it", &names(&["alpha"]))
            .unwrap();
        assert_eq!(
            describe_invocation(&one),
            Some(("alpha".into(), "do it".into()))
        );
        let bundle = store
            .mention_message("/both go", &names(&["both"]))
            .unwrap();
        assert_eq!(
            describe_bundle_invocation(&bundle),
            Some(("both".into(), "go".into()))
        );
        // White space the old form would lose: the new one keeps it.
        let spaced = store
            .mention_message("/alpha\ndo it", &names(&["alpha"]))
            .unwrap();
        assert_eq!(
            describe_mentions(&spaced),
            Some(("/alpha\ndo it".into(), names(&["alpha"])))
        );
    }

    #[test]
    fn a_bundle_in_the_middle_loads_its_members_and_no_skill_twice() {
        let (_dir, store) = store();
        let text = "with /alpha and /both";
        let message = store
            .mention_message(text, &names(&["alpha", "both"]))
            .unwrap();
        assert_eq!(message.matches("Do alpha.").count(), 1);
        assert_eq!(message.matches("Do beta.").count(), 1);
        assert!(message.contains("Check first."));
        assert_eq!(
            describe_mentions(&message),
            Some((text.into(), names(&["alpha", "both"])))
        );
        assert_eq!(loaded_skills(&message), ["alpha", "beta"]);
        assert!(loaded_skills("plain").is_empty());
    }

    #[test]
    fn only_the_names_given_are_loaded_and_a_missing_one_is_an_error() {
        let (_dir, store) = store();
        let text = "pasted /alpha here";
        assert_eq!(store.mention_message(text, &[]).unwrap(), text);
        assert_eq!(
            store.mention_message(text, &names(&["beta"])).unwrap(),
            text
        );
        let gone = store
            .mention_message("use /gone", &names(&["gone"]))
            .unwrap_err();
        assert!(gone.contains("/gone"), "{gone}");
        // A path is no name, though the agent's own lookup takes one.
        assert!(
            store
                .mention_message("/uncategorized/alpha", &names(&["uncategorized/alpha"]))
                .is_err()
        );
    }
}
