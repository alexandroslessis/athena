//! Which subagent asks the user something (CP11.22). A subagent's flagged commands, file edits and
//! questions reach the user in its thread's own drawer; this is the name they carry there, and
//! what finds the subagent's card in the thread (its call and its place in it).

use crate::approval_text;

/// The longest goal a label shows, in characters.
const GOAL_CHARS: usize = 80;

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
    /// What it was asked to do: the model's words.
    pub goal: String,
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

    /// The goal on one short line, with nothing in it that a screen would hide or act on (it stands
    /// beside a command the user is asked to allow).
    pub fn short_goal(&self) -> String {
        crate::script::visible(&approval_text::clip(&self.goal, GOAL_CHARS).0)
    }

    /// "Subagent 2 · Find the parser".
    pub fn label(&self) -> String {
        match self.short_goal() {
            goal if goal.is_empty() => self.who(),
            goal => format!("{} \u{b7} {goal}", self.who()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asker(index: usize, of: usize, goal: &str) -> Asker {
        Asker {
            id: "sa".into(),
            call: Some("d1".into()),
            index,
            of,
            goal: goal.into(),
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
        let long = asker(0, 1, &"word ".repeat(100)).short_goal();
        assert!(long.chars().count() <= GOAL_CHARS, "{long}");
        assert!(long.ends_with('\u{2026}'));
    }
}
