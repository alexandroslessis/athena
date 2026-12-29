//! The agent's to-do list drawn as a checklist (CP12.12, flaw 42): the steps of a `todo_list`
//! call's card and of the thread details' "To-do list" pop-up, "3 of 7", and the step at work that
//! the running turn's line names. The list itself is the tool's (`athena_tools::TodoItem`).
//!
//! t3code: `apps/web/src/components/PlanSidebar.tsx` (a step's state as a mark before its text:
//! a check, a mark at work, an empty circle).

use athena_tools::{TodoItem, TodoStatus};
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    Styled as _, assets::IconName, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;

use super::cards::sized;
use crate::design::{Palette, a11y::AccessibleExt as _, tokens::text};
use crate::dev::ProbeExt as _;
use crate::select::Block;

/// The steps a call's result or arguments give; an entry that is not a step is left out.
pub fn steps_of(value: &Value) -> Vec<TodoItem> {
    value
        .get("todos")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|step| serde_json::from_value(step.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The steps that are done, and how many there are to do (a cancelled one is not).
pub fn progress(steps: &[TodoItem]) -> (usize, usize) {
    let of = |status| steps.iter().filter(|s| s.status == status).count();
    (
        of(TodoStatus::Completed),
        steps.len() - of(TodoStatus::Cancelled),
    )
}

/// "3 of 7".
pub fn count(steps: &[TodoItem]) -> String {
    let (done, all) = progress(steps);
    format!("{done} of {all}")
}

/// The step being worked on (the tool keeps one at a time; the first, if a list has more).
pub fn at_work(steps: &[TodoItem]) -> Option<&TodoItem> {
    steps.iter().find(|s| s.status == TodoStatus::InProgress)
}

/// What a step's state is called.
pub fn state_word(status: TodoStatus) -> &'static str {
    match status {
        TodoStatus::Pending => "To do",
        TodoStatus::InProgress => "In progress",
        TodoStatus::Completed => "Done",
        TodoStatus::Cancelled => "Cancelled",
    }
}

/// The steps as text ("[x] Read the parser"), indented under their parents: what Copy gives.
pub fn plain(steps: &[TodoItem]) -> String {
    steps
        .iter()
        .map(|step| {
            let mark = match step.status {
                TodoStatus::Pending => ' ',
                TodoStatus::InProgress => '>',
                TodoStatus::Completed => 'x',
                TodoStatus::Cancelled => '-',
            };
            let indent = "  ".repeat(depth(steps, step));
            format!("{indent}[{mark}] {}", step.content)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How many steps `step` is under.
pub fn depth(steps: &[TodoItem], step: &TodoItem) -> usize {
    let mut at = step;
    let mut depth = 0;
    // The parents are the model's to name: a ring of them must end.
    while depth < 3
        && let Some(parent) = at
            .parent
            .as_deref()
            .and_then(|id| steps.iter().find(|s| s.id == id))
    {
        depth += 1;
        at = parent;
    }
    depth
}

/// The mark of a state: a check, a filled circle, an empty one, a struck one.
pub fn mark(status: TodoStatus, palette: &Palette) -> AnyElement {
    let (icon, ink) = match status {
        TodoStatus::Completed => (IconName::CircleCheck, palette.success_foreground),
        TodoStatus::InProgress => (IconName::CircleDot, palette.primary),
        TodoStatus::Pending => (IconName::Circle, palette.muted_foreground),
        TodoStatus::Cancelled => (IconName::CircleSlash, palette.muted_foreground),
    };
    div()
        .flex_shrink_0()
        // In line with the first line of its text.
        .h(text::XS.line_height())
        .flex()
        .items_center()
        .text_color(ink.hsla())
        .child(sized(icon, 14.))
        .into_any_element()
}

/// Step `ix` of a card's checklist, its text selectable as the rest of the card is.
pub fn step_row(
    id: (&'static str, usize),
    ix: usize,
    steps: &[TodoItem],
    step: &TodoItem,
    block: &Block,
    palette: &Palette,
) -> AnyElement {
    let content = step.content.trim().to_string();
    let spoken: SharedString = format!("{}: {content}", state_word(step.status)).into();
    let quiet = step.status == TodoStatus::Cancelled;
    div()
        .id((id.0, (id.1 << 16) | ix))
        .named(Role::ListItem, spoken)
        .flex()
        .items_start()
        .gap(px(6.))
        .pl(px(depth(steps, step) as f32 * 16.))
        .child(mark(step.status, palette))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(quiet, |d| {
                    d.line_through()
                        .text_color(palette.muted_foreground.hsla())
                })
                .child(block.text("todo", content)),
        )
        .probe()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn steps() -> Vec<TodoItem> {
        steps_of(&json!({"todos": [
            {"id": "1", "content": "Read", "status": "completed"},
            {"id": "2", "content": "Fix", "status": "in_progress"},
            {"id": "3", "content": "Test it", "status": "pending", "parent": "2"},
            {"id": "4", "content": "Ask", "status": "cancelled"},
            {"id": "5", "status": "pending"},
        ]}))
    }

    #[test]
    fn the_count_is_of_the_steps_to_do() {
        let steps = steps();
        assert_eq!(steps.len(), 4, "a step without its text is left out");
        assert_eq!(count(&steps), "1 of 3");
        assert_eq!(at_work(&steps).map(|s| s.content.as_str()), Some("Fix"));
        assert_eq!(
            plain(&steps),
            "[x] Read\n[>] Fix\n  [ ] Test it\n[-] Ask"
        );
    }

    #[test]
    fn steps_under_each_other_end() {
        let ring = steps_of(&json!({"todos": [
            {"id": "a", "content": "A", "status": "pending", "parent": "b"},
            {"id": "b", "content": "B", "status": "pending", "parent": "a"},
        ]}));
        assert_eq!(depth(&ring, &ring[0]), 3);
        assert!(steps_of(&json!({"todos": "nonsense"})).is_empty());
    }
}
