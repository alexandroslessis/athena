//! What one subagent does, drawn for the right panel (CP12.1; a card in the conversation before
//! that, CP11.21): its task, folded in a bubble like a message of the user's, what it runs on, then
//! its own timeline: its text, its thinking and the thread's own tool cards ([`entry_view`]), with
//! what it answered as the last row. It follows its end until the reader scrolls up in it. The
//! user's messages to it are bubbles like the task's, under "Steer"; one on its way is the last,
//! faint, until the subagent reads it. Under the timeline: a failed request being tried again
//! ([`retry_line`]), then its composer (`composer/child.rs`, CP12.2) or, for one that cannot be
//! written to, the [`bar`] that says how it ended. A subagent nothing was kept of (a thread from
//! before the logs) shows what the call's result names: its tools and its answer.
//!
//! Nothing is read or parsed here: the rows are the subagent's own ([`ChildRun`]), made when it
//! opens.
//!
//! t3code: `apps/web/src/components/chat/SideThreadPane.tsx` (the task folded in a right-aligned
//! user bubble, then the thread's own timeline), `MessagesTimeline.tsx` (a steering message: the
//! label with its arrow, muted, over the bubble's right end), `ProviderSubagentBar.tsx` and
//! `ReadOnlyComposerBar.tsx` (the bar: `min-h-12 gap-3 rounded-2xl py-2` on the composer's surface,
//! the icon, the model in medium weight and the effort muted, under them the state in `text-xs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{
    AnyElement, App, ClipboardItem, ElementId, Entity, HighlightStyle,
    InteractiveElement as _, IntoElement as _, ParentElement as _, ScrollEvent, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    component::{ActiveTheme as _, text::TextView},
    div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::cards::{at_bottom, entry_view, sized};
use super::composer::child::{PAD, runs_on};
use super::composer::view::surface;
use super::delegations::ChildId;
use super::markdown;
use super::model::{Body, SUBAGENT_ROW, ThreadModel};
use super::subagent::{ChildKind, ChildRow, ChildRun, Known};
use super::subagent_row::{Look, elapsed, tools_used};
use super::tools::{self, Status, Subtask};
use super::view::{Thought, body_view, thought_view};
use crate::design::{
    Palette,
    a11y::AccessibleExt as _,
    button::{self, Button, Variant},
    scroll,
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::select::Block;
use crate::theme::DesignTheme as _;

/// Over a message the subagent has not read yet.
const ON_ITS_WAY: &str = "Steer \u{b7} read at its next step";
/// Over what was being written to a subagent when it ended.
const UNSENT: &str = "Not sent: the subagent ended";

/// The subagent whose timeline is drawn.
struct Timeline<'a> {
    model: &'a Entity<ThreadModel>,
    id: ChildId,
    task: &'a Subtask,
    run: &'a ChildRun,
}

impl<'a> Timeline<'a> {
    fn of(model: &'a Entity<ThreadModel>, id: ChildId, cx: &'a App) -> Option<Self> {
        let child = model.read(cx).subagents().get(id)?;
        Some(Self {
            model,
            id,
            task: &child.task,
            run: &child.run,
        })
    }

    /// A click that asks the model something about this subagent.
    fn act(
        &self,
        f: impl Fn(&mut ThreadModel, ChildId, &mut gpui_kit::Context<ThreadModel>) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let (model, id) = (self.model.clone(), self.id);
        move |cx| model.update(cx, |m, cx| f(m, id, cx))
    }

    fn running(&self) -> bool {
        self.task.status == Status::Running
    }

    /// Its own selectable text (the tool cards in it have theirs).
    fn block(&self, cx: &App) -> Block {
        let read = self.model.read(cx);
        let hold = self.act(|m, id, cx| m.hold_timeline(id, cx));
        Block::new(format!("subagent:{}:{}:{}", read.session(), self.id.call, self.id.task))
            .home(read.selection_home())
            .on_begin(move |_, cx| hold(cx))
            .build(cx)
    }
}

/// The timeline of the subagent `id`, as tall as its place; nothing when there is no such one.
pub fn timeline(model: &Entity<ThreadModel>, id: ChildId, cx: &App) -> AnyElement {
    let Some(card) = Timeline::of(model, id, cx) else {
        return div().into_any_element();
    };
    let palette = cx.design_theme().palette;
    let block = card.block(cx);
    let run = card.run;
    if !run.away.load(Ordering::Relaxed) && !block.is_selected() {
        run.scroll.scroll_to_bottom();
    }
    let whole = model.clone();
    let area = div()
        .id("subagent-area")
        .size_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(PAD))
        .py(px(PAD))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .overflow_y_scroll()
        .track_scroll(&run.scroll)
        .on_scroll(area_wheel(&run.scroll, run.away.clone()))
        .children(task_bubble(&card, &block, &palette))
        .children(meta(&card, &palette))
        // The rows keep their heights: the area scrolls.
        .children(
            rows(&card, &block, &palette, cx)
                .into_iter()
                .map(|row| div().flex_shrink_0().min_w_0().child(row)),
        )
        .probe();
    crate::menu::copyable(area, move |cx| whole.read(cx).subtask_text(id)).into_any_element()
}

/// What it was asked to do: folded, its first line; unfolded, all of it with its context.
fn task_bubble(card: &Timeline, block: &Block, palette: &Palette) -> Option<AnyElement> {
    let (goal, context) = (card.task.goal.trim(), card.task.context.trim());
    if goal.is_empty() && context.is_empty() {
        return None;
    }
    let open = card.run.task_open;
    let first = tools::first_line(if goal.is_empty() { context } else { goal });
    let label: SharedString = if open { "Task".into() } else { first.clone().into() };
    let toggle = card.act(|m, id, cx| m.toggle_task(id, cx));
    let ink = palette.message_foreground.hsla();
    let head = div()
        .id("subagent-task-head")
        .control(gpui_kit::Role::Button, format!("Task: {first}"), palette.ring.hsla())
        .aria_expanded(open)
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .rounded(radius::SM)
        .cursor_pointer()
        .on_click(move |_, _, cx| toggle(cx))
        .child(div().flex_shrink_0().opacity(0.7).child(sized(IconName::Bot, 14.)))
        .child(
            div()
                .id("subagent-task-label")
                .flex_1()
                .min_w_0()
                .truncate()
                .when(open, |d| d.opacity(0.7).text_size(text::XS.size()))
                .child(label.clone())
                .probe_text(label),
        )
        .child(div().flex_shrink_0().opacity(0.7).child(sized(
            if open { IconName::ChevronUp } else { IconName::ChevronDown },
            14.,
        )))
        .probe();
    let part = |key: &'static str, text: &str| {
        div().min_w_0().child(block.text(key, tools::capped(text)))
    };
    Some(
        div()
            .flex()
            .flex_shrink_0()
            .justify_end()
            .child(
                div()
                    .id("subagent-task")
                    .max_w(relative(0.85))
                    // Selectable text is as wide as its place and asks for no width of its own.
                    .when(open, |d| d.w(relative(0.85)))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(16.))
                    .bg(palette.message_surface.hsla())
                    .text_color(ink)
                    .child(head)
                    .when(open && !goal.is_empty(), |d| d.child(part("goal", goal)))
                    .when(open && !context.is_empty(), |d| {
                        d.child(
                            div().opacity(0.7).text_size(text::XS.size()).child("Context"),
                        )
                        .child(part("context", context))
                    })
                    .probe(),
            )
            .into_any_element(),
    )
}

/// "3 tools · In background". Its model and effort are at the bottom of the panel.
fn meta(card: &Timeline, palette: &Palette) -> Option<AnyElement> {
    let task = card.task;
    let parts = [
        tools_used(task),
        task.background.then(|| "In background".to_string()),
    ];
    let line = parts.into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    (!line.is_empty()).then(|| {
        div()
            .id("subagent-meta")
            .flex_shrink_0()
            .min_w_0()
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(palette.muted_foreground.hsla())
            .child(line.clone())
            .probe_text(line)
            .into_any_element()
    })
}

/// The area keeps the wheel (`scroll::keep_wheel`) and notes whether the reader left its end (it
/// runs after the area scrolled itself): it follows the subagent again once they are back.
fn area_wheel(
    handle: &ScrollHandle,
    away: Arc<AtomicBool>,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static + use<> {
    let keep = scroll::keep_wheel(handle);
    let handle = handle.clone();
    move |event, window, cx| {
        let end = at_bottom(handle.offset().y, handle.max_offset().y);
        away.store(!end, Ordering::Relaxed);
        keep(event, window, cx);
    }
}

fn rows(card: &Timeline, block: &Block, palette: &Palette, cx: &App) -> Vec<AnyElement> {
    let (task, run) = (card.task, card.run);
    let muted = palette.muted_foreground.hsla();
    let quiet = |line: AnyElement| {
        div()
            .text_size(text::XS.size())
            .text_color(muted)
            .child(line)
            .into_any_element()
    };
    let mut rows = Vec::new();
    let (earlier, lost) = run.earlier();
    if earlier > 0 {
        let show = card.act(|m, id, cx| m.show_earlier(id, cx));
        rows.push(
            Button::new(
                "subagent-earlier",
                match earlier {
                    1 => "Show 1 earlier step".to_string(),
                    n => format!("Show {n} earlier steps"),
                },
            )
            .variant(Variant::GhostMuted)
            .size(button::Size::Micro)
            .on_click(move |_, _, cx| show(cx))
            .into_any_element(),
        );
    } else if lost > 0 {
        rows.push(quiet(
            format!("{lost} earlier steps were not kept").into_any_element(),
        ));
    }
    rows.extend(run.rows.iter().map(|row| step_view(card, row, block, palette, cx)));
    // Nothing yet, or nothing kept.
    if run.log.steps.is_empty() {
        if run.known() == Known::Reading {
            rows.push(quiet("Reading what it did...".into_any_element()));
        } else if card.running() {
            rows.push(quiet("Starting...".into_any_element()));
        } else {
            rows.extend(task.tools.iter().enumerate().map(|(j, tool)| {
                quiet(tool_line(block, j, tool, palette, cx))
            }));
        }
    }
    rows.extend(run.sent.iter().enumerate().map(|(i, sent)| {
        let (id, text_id) = (("subagent-sent", i).into(), ("subagent-sent-text", i).into());
        steer(id, ON_ITS_WAY.into(), text_id, sent, true, palette, cx)
    }));
    if let Some(word) = run.last_word(task) {
        let failed = task.status == Status::Failed && !task.stopped;
        rows.push(
            div()
                .id("subagent-summary")
                .min_w_0()
                .text_color(match failed {
                    true => palette.destructive.hsla(),
                    false => palette.foreground.hsla(),
                })
                .child(match run.answer() {
                    Some(state) => {
                        let id = ("subagent-answer", card.id.task);
                        body_view(&Body::Live(state.clone()), None, id, cx).into_any_element()
                    }
                    // An error, as it came.
                    None => block.text("summary", word.to_string()).into_any_element(),
                })
                .probe()
                .into_any_element(),
        );
    }
    rows
}

/// A tool the call's result names: one piece of text (the name coloured), so that a selection
/// copies the line as it reads.
fn tool_line(
    block: &Block,
    j: usize,
    tool: &tools::SubTool,
    palette: &Palette,
    cx: &App,
) -> AnyElement {
    let name = HighlightStyle {
        color: Some(match tool.failed {
            true => palette.destructive.hsla(),
            false => palette.secondary_label.hsla(),
        }),
        ..Default::default()
    };
    let line = format!("{}  {}", tool.name, tool.preview);
    div()
        .min_w_0()
        .font_family(cx.theme().mono_font_family.clone())
        .child(
            block
                .text(format!("tool:{j}"), line)
                .highlights(vec![(0..tool.name.len(), name)]),
        )
        .into_any_element()
}

/// A message of the user's to the subagent: a bubble at the right, under what it is; faint while
/// it has not been read.
fn steer(
    id: ElementId,
    label: SharedString,
    text_id: ElementId,
    said: &SharedString,
    unread: bool,
    palette: &Palette,
    cx: &App,
) -> AnyElement {
    div()
        .id(id)
        .when(unread, |d| d.opacity(0.6))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.))
        .min_w_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(sized(IconName::CornerUpRight, 12.))
                .child(label.clone()),
        )
        .child(
            div()
                .max_w(relative(0.85))
                .min_w_0()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(16.))
                .bg(palette.message_surface.hsla())
                .text_color(palette.message_foreground.hsla())
                .child(markdown::user_message(TextView::markdown(text_id, said.clone()), cx)),
        )
        .probe_text(label)
        .into_any_element()
}

fn step_view(
    card: &Timeline,
    row: &ChildRow,
    block: &Block,
    palette: &Palette,
    cx: &App,
) -> AnyElement {
    let key = row.key;
    match &row.kind {
        ChildKind::Text { state, .. } => div()
            .id(("step-text", key as usize))
            .min_w_0()
            .text_color(palette.foreground.hsla())
            .child(body_view(
                &Body::Live(state.clone()),
                None,
                ("step-markdown", key as usize),
                cx,
            ))
            .probe()
            .into_any_element(),
        ChildKind::Thinking {
            state, ms, open, ..
        } => {
            let body = state.clone().map(Body::Live);
            let whole = body.clone();
            thought_view(
                Thought {
                    key,
                    body: body.as_ref(),
                    held: None,
                    duration_ms: *ms,
                    open: *open,
                    live: card.run.thinking(row.number),
                },
                card.act(move |m, id, cx| m.toggle_thought(id, key, cx)),
                move |cx| whole.as_ref().map(|body| body.text(cx).to_string()),
                cx,
            )
        }
        ChildKind::Tool(entry) => entry_view(card.model, SUBAGENT_ROW, entry, cx),
        ChildKind::Said(said) => steer(
            ("step-said", key as usize).into(),
            "Steer".into(),
            ("step-said-text", key as usize).into(),
            said,
            false,
            palette,
            cx,
        ),
        ChildKind::Note(note) => div()
            .id(("step-note", key as usize))
            .min_w_0()
            .text_size(text::XS.size())
            .text_color(palette.muted_foreground.hsla())
            .child(block.text(format!("note:{key}"), note.clone()))
            .probe()
            .into_any_element(),
    }
}

/// A failed request of the subagent that is being tried again: under the timeline while it is.
pub fn retry_line(model: &Entity<ThreadModel>, id: ChildId, cx: &App) -> Option<AnyElement> {
    let read = model.read(cx);
    let task = &read.subagents().get(id)?.task;
    let retry = task.retry.as_ref().filter(|_| task.status == Status::Running)?;
    let line = super::retry::subtask_line(retry, read.now_ms());
    let palette = cx.design_theme().palette;
    Some(
        div()
            .id("subagent-retry")
            .flex_shrink_0()
            .min_w_0()
            .px(px(PAD))
            .pb(px(8.))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(palette.warning_foreground.hsla())
            .child(line.clone())
            .probe_text(line)
            .into_any_element(),
    )
}

/// How a subagent that takes no message stands: "Completed in 27s".
fn standing(task: &Subtask, now_ms: i64) -> String {
    let (word, before) = match Look::of(task, false) {
        // It has yet to begin: there is nothing to write to.
        Look::Running | Look::Waiting => return "Starting\u{2026}".to_string(),
        Look::Done => ("Completed", "in"),
        Look::Failed => ("Failed", "after"),
        Look::Stopped => ("Stopped", "after"),
    };
    match elapsed(task, now_ms) {
        Some(time) => format!("{word} {before} {time}"),
        None => word.to_string(),
    }
}

/// In the composer's place, for a subagent that cannot be written to (until CP12.3 one that has
/// ended): its model and effort, and how it ended. Over it `unsent`, what was being written to it
/// when it ended, which is not thrown away: `on_discard` takes it off.
pub fn bar(
    model: &Entity<ThreadModel>,
    id: ChildId,
    unsent: Option<String>,
    on_discard: impl Fn(&mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let read = model.read(cx);
    let task = &read.subagents().get(id)?.task;
    let theme = cx.design_theme();
    let (palette, dark) = (&theme.palette, theme.appearance.is_dark());
    let muted = palette.muted_foreground.hsla();
    let status: SharedString = standing(task, read.now_ms()).into();
    let known = !task.model.is_empty();
    let state = div()
        .id("subagent-bar-status")
        .min_w_0()
        .truncate()
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(muted)
        .child(status.clone())
        .probe_text(status);
    Some(
        div()
            .id("subagent-bar-area")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(PAD))
            .pb(px(PAD))
            .children(unsent.map(|text| unsent_line(text, on_discard, palette)))
            .child(
                surface("subagent-bar", palette, dark).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(48.))
                        .px(px(16.))
                        .py(px(8.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(palette.icon_muted.hsla())
                                .child(sized(IconName::Bot, 16.)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .when(known, |d| {
                                    d.child(runs_on(&task.model, &task.effort, palette))
                                })
                                .child(state),
                        ),
                )
                .probe(),
            )
            .probe()
            .into_any_element(),
    )
}

/// The first lines of a message that was not sent, with Copy.
fn unsent_line(
    text: String,
    on_discard: impl Fn(&mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let copied = text.clone();
    div()
        .id("subagent-unsent")
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .child(
                    div()
                        .id("subagent-unsent-why")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.warning_foreground.hsla())
                        .child(UNSENT)
                        .probe_text(UNSENT),
                )
                .child(
                    button::icon_button("subagent-unsent-copy", IconName::Copy, "Copy message")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
                        }),
                )
                .child(
                    button::icon_button("subagent-unsent-close", IconName::Close, "Discard message")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .on_click(move |_, _, cx| on_discard(cx)),
                ),
        )
        .child(
            div()
                .id("subagent-unsent-text")
                .min_w_0()
                .line_clamp(3)
                .text_ellipsis()
                .text_color(palette.foreground.hsla())
                .child(text.clone())
                .probe_text(text),
        )
        .probe()
        .into_any_element()
}
