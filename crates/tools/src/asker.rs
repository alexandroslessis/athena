//! Which subagent asks the user something (CP11.22). A subagent's flagged commands, file edits and
//! questions reach the user in its thread's own drawer; this is the name they carry there, and
//! what finds the subagent's card in the thread (its call and its place in it).

use serde_json::Value;

use crate::approval_text;

/// The longest title a label shows, in characters.
const TITLE_CHARS: usize = 80;

/// The title a `delegate_task` task gives its subagent (`title`, CP12.1), on one line; empty when it
/// gives none.
pub fn given_title(task: &Value) -> String {
    let title = task.get("title").and_then(Value::as_str).unwrap_or_default();
    approval_text::clip(title, TITLE_CHARS).0
}

/// What a subagent is called: its title, else what it is asked to do.
pub fn title_or_goal<'a>(title: &'a str, goal: &'a str) -> &'a str {
    match title.trim() {
        "" => goal,
        title => title,
    }
}

/// A subagent with a question for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asker {
    /// The subagent's own id (`sa-0-1a2b3c4d`).
    pub id: String,
    /// The `delegate_task` call it works for; none for a background run, which has no card.
    pub call: Option<String>,
    /// Its place in the call's tasks, from 0.
    pub index: usize,
    /// How many tasks the call has.
    pub of: usize,
    /// What it is called ([`title_or_goal`]): the model's words.
    pub title: String,
    /// It runs in the background (CP11.25): its question outlives the turn that started it, and
    /// that turn does not wait for the answer.
    pub background: bool,
}

impl Asker {
    /// "Subagent 2", as its card's place in the thread counts; "Subagent" when it is the only one.
    pub fn who(&self) -> String {
        match self.of {
            0 | 1 => "Subagent".to_string(),
            _ => format!("Subagent {}", self.index + 1),
        }
    }

    /// The title on one short line, with nothing in it that a screen would hide or act on (it stands
    /// beside a command the user is asked to allow).
    pub fn short_title(&self) -> String {
        crate::script::visible(&approval_text::clip(&self.title, TITLE_CHARS).0)
    }

    /// "Subagent 2 · Find the parser".
    pub fn label(&self) -> String {
        match self.short_title() {
            title if title.is_empty() => self.who(),
            title => format!("{} \u{b7} {title}", self.who()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asker(index: usize, of: usize, title: &str) -> Asker {
        Asker {
            id: "sa".into(),
            call: Some("d1".into()),
            index,
            of,
            title: title.into(),
            background: false,
        }
    }

    #[test]
    fn a_label_is_one_short_line_that_hides_nothing() {
        assert_eq!(asker(1, 3, "Find\n  the parser").label(), "Subagent 2 \u{b7} Find the parser");
        assert_eq!(asker(0, 1, "Find it").label(), "Subagent \u{b7} Find it");
        assert_eq!(asker(2, 3, " ").label(), "Subagent 3");
        let hidden = asker(0, 1, "safe \u{202e}gpj\u{ad}.exe").label();
        assert_eq!(hidden, "Subagent \u{b7} safe gpj\\u{00ad}.exe");
        let long = asker(0, 1, &"word ".repeat(100)).short_title();
        assert!(long.chars().count() <= TITLE_CHARS, "{long}");
        assert!(long.ends_with('\u{2026}'));
    }

    #[test]
    fn a_title_is_one_line_and_the_goal_stands_in_for_none() {
        let given = |title: Value| given_title(&serde_json::json!({"goal": "g", "title": title}));
        assert_eq!(given("  Parser\n tests ".into()), "Parser tests");
        assert_eq!(given(Value::Null), "");
        assert_eq!(given(5.into()), "");
        assert!(given("word ".repeat(100).into()).chars().count() <= TITLE_CHARS);
        assert_eq!(title_or_goal("Parser tests", "Find them"), "Parser tests");
        assert_eq!(title_or_goal(" ", "Find them"), "Find them");
    }
}
