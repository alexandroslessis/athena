//! A `delegate_task` call in the conversation: one line for each of its subagents (CP12.1), with
//! the robot, what it is called, "Waiting for you" or the start of its answer, how many tools it
//! used and its time, and at the end how it stands: the ring while it runs, a tick, or "Failed" or
//! "Stopped" with their mark. A click opens the subagent in the right panel
//! (`crate::panel::subagents`), which has all the rest: its model, its timeline, Stop. The line is
//! as tall whatever the subagent does, so the conversation does not move with it.
//!
//! What a line says of the state is shared with the panel ([`Look`], [`facts`]).
//!
//! t3code: `apps/web/src/components/chat/V2LifecycleRow.tsx` (a 16 px icon, the title in medium
//! weight, the attention or the preview in `text-xs`, truncated; on the right the time, then a
//! 14 px tick, a cross, a stop sign or the ring). The icon's place is the conversation's own
//! ([`super::edge`]).

use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    AnyElement, App, Entity, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    assets::IconName, div, prelude::FluentBuilder as _, px, relative,
};

use super::OpenSubagent;
use super::cards::{id2, sized};
use super::data::duration_label;
use super::delegations::{Child, ChildId, Delegation};
use super::edge::{self, ICON_BOX, ICON_GAP};
use super::model::ThreadModel;
use super::tools::{self, Status, Subtask};
use crate::design::{Palette, a11y::AccessibleExt as _, motion, tokens::text};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// How a subagent stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Running,
    /// It waits for the user.
    Waiting,
    Done,
    Failed,
    Stopped,
}

impl Look {
    pub fn of(task: &Subtask, asks: bool) -> Self {
        match task.status {
            Status::Running if asks => Look::Waiting,
            Status::Running => Look::Running,
            Status::Done => Look::Done,
            Status::Failed if task.stopped => Look::Stopped,
            Status::Failed => Look::Failed,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Look::Running => "Running",
            Look::Waiting => "Waiting for you",
            Look::Done => "Done",
            Look::Failed => "Failed",
            Look::Stopped => "Stopped",
        }
    }

    /// The colour of its dot.
    pub fn dot(self, palette: &Palette) -> Hsla {
        match self {
            Look::Running => palette.info_foreground.hsla(),
            Look::Waiting => palette.warning_foreground.hsla(),
            Look::Done => palette.success_foreground.hsla(),
            Look::Failed => palette.destructive_foreground.hsla(),
            Look::Stopped => palette.muted_foreground.hsla(),
        }
    }

    pub fn active(self) -> bool {
        matches!(self, Look::Running | Look::Waiting)
    }
}

/// "3 tools", nothing for none.
pub fn tools_used(task: &Subtask) -> Option<String> {
    match task.count {
        0 => None,
        1 => Some("1 tool".to_string()),
        n => Some(format!("{n} tools")),
    }
}

/// How long it has run, or took.
pub fn elapsed(task: &Subtask, now_ms: i64) -> Option<String> {
    let ms = match task.status {
        Status::Running => now_ms.saturating_sub(task.started_ms?).max(0) as u64,
        _ => (task.duration_s? * 1000.) as u64,
    };
    Some(duration_label(ms))
}

/// "3 tools · 12s".
fn facts(task: &Subtask, now_ms: i64) -> String {
    let parts = [tools_used(task), elapsed(task, now_ms)];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

/// The words between the title and the facts, and their colour.
fn preview(child: &Child, look: Look, now_ms: i64, palette: &Palette) -> Option<(String, Hsla)> {
    let task = &child.task;
    let warning = palette.warning_foreground.hsla();
    Some(match look {
        Look::Waiting => (look.word().to_string(), warning),
        // Its failed request waits or is tried again (CP11.14).
        Look::Running => (super::retry::subtask_line(task.retry.as_ref()?, now_ms), warning),
        Look::Failed => (tools::first_line(task.why()?), palette.destructive_foreground.hsla()),
        Look::Done | Look::Stopped => {
            (child.run.preview(task)?, palette.muted_foreground.hsla())
        }
    })
}

/// The lines of the call's subagents.
pub(super) fn delegation(model: &Entity<ThreadModel>, call: &Delegation, cx: &App) -> AnyElement {
    let key = call.entry.unwrap_or_default();
    div()
        .id(("tasks", key as usize))
        .flex()
        .flex_col()
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .children(call.children.iter().enumerate().map(|(task, child)| {
            line(model, call, ChildId { call: call.id, task }, child, cx)
        }))
        .probe()
        .into_any_element()
}

fn line(
    model: &Entity<ThreadModel>,
    call: &Delegation,
    id: ChildId,
    child: &Child,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let read = model.read(cx);
    let task = &child.task;
    let look = Look::of(task, read.child_asks(id));
    let muted = palette.muted_foreground.hsla();
    let name: SharedString = task.name().to_string().into();
    let named = |name: &'static str| id2(name, call.entry.unwrap_or_default() as usize, id.task);
    let preview = preview(child, look, read.now_ms(), &palette);
    let facts = facts(task, read.now_ms());
    let ended = matches!(look, Look::Failed | Look::Stopped).then_some(look.word());
    let spoken = match &preview {
        Some((words, _)) if look != Look::Waiting => {
            format!("{}: {words}", look.word().to_lowercase())
        }
        _ => look.word().to_lowercase(),
    };
    let open = OpenSubagent {
        call: call.call.clone(),
        index: id.task,
        delegation: Some(id.call),
    };
    let whole = model.clone();
    let told = match ended {
        Some(word) if facts.is_empty() => word.to_string(),
        Some(word) => format!("{word} \u{b7} {facts}"),
        None => facts.clone(),
    };
    let mark = |icon: IconName, color: Hsla| {
        div().text_color(color).child(sized(icon, 14.)).into_any_element()
    };
    let line = div()
        .id(named("subtask"))
        .control(
            gpui_kit::Role::Button,
            format!("Subagent: {name}, {spoken}. Show it in the right panel"),
            palette.ring.hsla(),
        )
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(24.))
        .map(edge::bleed)
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(palette.accent.hsla()))
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(open.clone()), cx))
        .child(
            div()
                .id(named("subtask-icon"))
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP - 6.))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_color(palette.icon_muted.hsla())
                .child(sized(IconName::Bot, 16.))
                .probe(),
        )
        .child(
            div()
                .id(named("subtask-title"))
                .min_w_0()
                // A long title leaves room for what follows it.
                .when(preview.is_some(), |d| d.max_w(relative(0.6)))
                .truncate()
                .weight_medium()
                .text_color(palette.foreground.hsla())
                .child(name.clone())
                .probe_text(name),
        )
        .child(match preview {
            Some((words, color)) => div()
                .id(named("subtask-preview"))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(text::XS.size())
                .text_color(color)
                .child(words.clone())
                .probe_text(words)
                .into_any_element(),
            None => div().flex_1().into_any_element(),
        })
        .child(
            div()
                .id(named("subtask-facts"))
                .flex()
                .flex_shrink_0()
                .gap(px(4.))
                .text_size(text::XS.size())
                .text_color(muted)
                .when_some(ended, |d, word| {
                    d.child(
                        div()
                            .when(look == Look::Failed, |d| {
                                d.text_color(palette.destructive_foreground.hsla())
                            })
                            .child(word),
                    )
                    .when(!facts.is_empty(), |d| d.child("\u{b7}"))
                })
                .child(facts)
                .probe_text(told),
        )
        .child(
            div()
                .id(named("subtask-state"))
                .w(px(16.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(match look {
                    Look::Running => div()
                        .text_color(palette.icon_muted.hsla())
                        .child(motion::spinner(named("subtask-ring"), 14.))
                        .into_any_element(),
                    // Nothing turns while it waits.
                    Look::Waiting => dot(look, 8., &palette),
                    Look::Done => mark(IconName::Check, palette.success_foreground.hsla()),
                    Look::Failed => mark(IconName::X, palette.destructive_foreground.hsla()),
                    Look::Stopped => mark(IconName::CircleStop, palette.icon_muted.hsla()),
                })
                .probe(),
        )
        .probe();
    crate::menu::copyable(line, move |cx| whole.read(cx).subtask_text(id)).into_any_element()
}

/// The dot that says how a subagent stands, `size` px wide.
pub fn dot(look: Look, size: f32, palette: &Palette) -> AnyElement {
    div()
        .flex_shrink_0()
        .size(px(size))
        .rounded_full()
        .bg(look.dot(palette))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_right_of_the_line_says_how_it_went() {
        let mut task = Subtask::new("go");
        assert_eq!(facts(&task, 9_000), "");
        assert_eq!((Look::of(&task, false), Look::of(&task, true)), (Look::Running, Look::Waiting));
        task.started_ms = Some(1_000);
        task.count = 1;
        assert_eq!(facts(&task, 13_400), "1 tool \u{b7} 12s");
        task.count = 3;
        task.end("completed");
        task.duration_s = Some(72.);
        assert_eq!(facts(&task, 99_000), "3 tools \u{b7} 1m 12s");
        // One that has ended waits for nobody.
        assert_eq!(Look::of(&task, true), Look::Done);
        task.end("interrupted");
        assert_eq!(Look::of(&task, false), Look::Stopped);
        task.end("failed");
        assert_eq!(Look::of(&task, false), Look::Failed);
    }
}
