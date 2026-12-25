//! What one subagent does, drawn for the right panel (CP12.1; a card in the conversation before
//! that, CP11.21): its task, folded in a bubble like a message of the user's, what it runs on, then
//! its own timeline: its text, its thinking and the thread's own tool cards ([`entry_view`]), with
//! what it answered as the last row. It follows its end until the reader scrolls up in it. Under the
//! timeline ([`foot`]): "Waiting for you", which leads to its question in the composer's drawer
//! (CP11.22), a failed request being tried again, the messages on their way to it, and Message. A
//! subagent nothing was kept of (a thread from before the logs) shows what the call's result names:
//! its tools and its answer.
//!
//! Nothing is read or parsed here: the rows are the subagent's own ([`ChildRun`]), made when it
//! opens.
//!
//! t3code: `apps/web/src/components/chat/SideThreadPane.tsx` (the task folded in a right-aligned
//! user bubble, then the thread's own timeline). A child's question is answered above the composer,
//! as in `ChildThreadApprovals.tsx`; the way there is ours.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{
    AnyElement, App, Entity, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        input::{Escape, Input},
    },
    div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::cards::{at_bottom, entry_view, sized};
use super::composer::data::effort_label;
use super::delegations::ChildId;
use super::edge::{ICON_BOX, ICON_GAP};
use super::model::{Body, SUBAGENT_ROW, ThreadModel};
use super::subagent::{ChildKind, ChildRow, ChildRun, Known};
use super::subagent_row::tools_used;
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
use crate::menu::FieldMenu as _;
use crate::select::Block;
use crate::theme::DesignTheme as _;

/// The space left and right of the timeline, and of what is under it.
const PAD: f32 = 12.;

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

/// "test-model · High · 3 tools · In background".
fn meta(card: &Timeline, palette: &Palette) -> Option<AnyElement> {
    let task = card.task;
    let known = |text: &str| (!text.is_empty()).then(|| text.to_string());
    let parts = [
        known(&task.model),
        known(&task.effort).map(|effort| effort_label(&effort).to_string()),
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
        // The user's own words to it.
        ChildKind::Said(said) => div()
            .id(("step-said", key as usize))
            .flex()
            .gap(px(ICON_GAP))
            .min_w_0()
            .child(
                div()
                    .w(px(ICON_BOX))
                    .pt(px(3.))
                    .flex_shrink_0()
                    .text_color(palette.icon_muted.hsla())
                    .child(sized(IconName::MessageSquare, 14.)),
            )
            .child(
                div()
                    .min_w_0()
                    .text_color(palette.foreground.hsla())
                    .child(block.text(format!("said:{key}"), said.clone())),
            )
            .probe()
            .into_any_element(),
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

/// Under the timeline: what waits for the user or on its way to the subagent, and Message or the
/// field it is written in. Nothing for one that has ended.
pub fn foot(model: &Entity<ThreadModel>, id: ChildId, cx: &App) -> Option<AnyElement> {
    let card = &Timeline::of(model, id, cx)?;
    let palette = &cx.design_theme().palette;
    let (run, running) = (card.run, card.running());
    if !running && run.message.is_none() {
        return None;
    }
    let read = model.read(cx);
    let asks = read.child_asks(id);
    let retry = card.task.retry.as_ref().map(|r| super::retry::subtask_line(r, read.now_ms()));
    Some(
        div()
            .id("subagent-foot")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(6.))
            .px(px(PAD))
            .py(px(8.))
            .border_t_1()
            .border_color(palette.border.hsla().opacity(0.6))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .when(asks, |d| d.child(waiting_line(card, palette)))
            .when_some(retry, |d, retry| {
                d.child(
                    div()
                        .id("subagent-retry")
                        .min_w_0()
                        .text_color(palette.warning_foreground.hsla())
                        .child(retry.clone())
                        .probe_text(retry),
                )
            })
            .children(run.sent.iter().enumerate().map(|(i, sent)| {
                div()
                    .id(("subagent-sent", i))
                    .min_w_0()
                    .truncate()
                    .text_color(palette.muted_foreground.hsla())
                    .child(format!("On its way: {sent}"))
                    .probe()
            }))
            .child(message(card, palette))
            .when(run.not_taken, |d| {
                d.child(
                    div()
                        .id("subagent-not-taken")
                        .text_color(palette.destructive.hsla())
                        .child("Not sent: the subagent has ended.")
                        .probe(),
                )
            })
            .probe()
            .into_any_element(),
    )
}

/// "Waiting for you": the way to the subagent's question in the composer's drawer.
fn waiting_line(card: &Timeline, palette: &Palette) -> AnyElement {
    let show = card.act(|m, id, cx| m.show_ask(id, cx));
    div()
        .flex()
        .child(
            div()
                .id("subagent-asks")
                .control(
                    gpui_kit::Role::Button,
                    "Waiting for you. Go to its question",
                    palette.ring.hsla(),
                )
                .flex()
                .items_center()
                .gap(px(4.))
                .min_h(px(24.))
                .rounded(radius::SM)
                .cursor_pointer()
                .text_color(palette.warning_foreground.hsla())
                .hover(|s| s.underline())
                .on_click(move |_, _, cx| show(cx))
                .child("Waiting for you")
                .child(sized(IconName::ArrowRight, 12.))
                .probe(),
        )
        .into_any_element()
}

/// Message, or the field a message is written in.
fn message(card: &Timeline, palette: &Palette) -> AnyElement {
    let running = card.running();
    let small = |button: Button| button.variant(Variant::Outline).size(button::Size::Xs);
    let (model, id) = (card.model.clone(), card.id);
    match &card.run.message {
        None => div()
            .flex()
            .child(small(Button::new("subagent-message", "Message")).on_click(
                move |_, window, cx| model.update(cx, |m, cx| m.open_message(id, window, cx)),
            ))
            .into_any_element(),
        Some(field) => {
            let close = Arc::new(card.act(|m, id, cx| m.close_message(id, cx)));
            let escaped = close.clone();
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id("subagent-field")
                        .flex_1()
                        .min_w_0()
                        .rounded(radius::MD)
                        .border_1()
                        .border_color(palette.input.hsla())
                        .text_color(palette.foreground.hsla())
                        .capture_action(move |_: &Escape, _, cx| {
                            escaped(cx);
                            cx.stop_propagation();
                        })
                        .field_menu(&field.input)
                        .child(
                            Input::new(&field.input)
                                .aria_label("Message to the subagent")
                                .appearance(false)
                                .small(),
                        )
                        .probe(),
                )
                .child(
                    small(Button::new("subagent-send", "Send"))
                        .disabled(!running)
                        .on_click(move |_, window, cx| {
                            model.update(cx, |m, cx| m.send_message(id, window, cx))
                        }),
                )
                .child(
                    button::icon_button(
                        "subagent-message-close",
                        IconName::Close,
                        "Close (Esc)",
                    )
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| close(cx)),
                )
                .into_any_element()
        }
    }
}
