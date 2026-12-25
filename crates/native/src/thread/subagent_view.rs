//! A `delegate_task` call, drawn: a card for each of its subagents (CP11.21), laid out as any tool
//! call's: the line (the ring while it runs, the goal, the model; on the right its state, how many
//! tools it used and its time), and under it, open, the subagent's own timeline in one bounded area
//! that scrolls: its text, its thinking and the thread's own tool cards ([`entry_view`]),
//! with what it answered as the last row. While it runs the card is open by itself, follows its
//! end until the reader wheels up inside it, and has **Message** and **Stop** under it; when the
//! subagent ends the card closes, unless the user opened it. A subagent nothing was kept of (a
//! thread from before the logs) shows what the call's result names: its tools and its answer.
//! One that waits for the user says **Waiting for you** under its line, open or not, and has no
//! ring; a click on that goes to its question in the composer's drawer (CP11.22).
//!
//! Nothing is read or parsed here: the rows are the card's own ([`ChildRun`]), made when it opens.
//!
//! t3code: `apps/web/src/components/chat/BackgroundWorkDetails.tsx` (a task of its "Background
//! work" dialog: the title, `text-xs` state on the right, `space-y-2`, the live output in a
//! bounded panel below; its "Open subagent" goes to a thread of its own, here the timeline opens in
//! place). The line is `WorkLog.tsx`'s row, as in `cards.rs`. A child's question is answered above the
//! composer, as in `ChildThreadApprovals.tsx`; the way there from the card is ours.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{
    AnyElement, App, ElementId, Entity, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        input::{Escape, Input},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::cards::{at_bottom, entry_view, id2, sized};
use super::data::duration_label;
use super::edge::{self, ICON_BOX, ICON_GAP, NEST};
use super::model::{Body, ThreadModel};
use super::subagent::{ChildKind, ChildRow, ChildRun, Known};
use super::tools::{self, Status, Subtask};
use super::view::{Thought, body_view, thought_view};
use super::work::ToolEntry;
use crate::design::{
    Palette,
    a11y::AccessibleExt as _,
    button::{self, Button, Variant},
    motion, scroll,
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::menu::FieldMenu as _;
use crate::select::Block;
use crate::theme::DesignTheme as _;

/// The tallest a running subagent's timeline gets before it scrolls: several run at once.
const LIVE_H: f32 = 240.;
/// The same of one that has ended (an opened group's list of calls).
const DONE_H: f32 = 368.;
/// A goal longer than this may be cut by the head's line: it is whole in the card too.
const GOAL_FITS: usize = 60;

/// Which card: the call it belongs to, and the task's place in it.
struct Card<'a> {
    model: &'a Entity<ThreadModel>,
    row_key: u64,
    entry: u64,
    /// The call's id, as the core names it.
    call: &'a str,
    i: usize,
    task: &'a Subtask,
    run: &'a ChildRun,
}

impl Card<'_> {
    fn id(&self, name: &'static str) -> ElementId {
        id2(name, self.entry as usize, self.i)
    }

    /// A click that asks the model something about this card.
    fn act(
        &self,
        f: impl Fn(&mut ThreadModel, u64, u64, usize, &mut gpui_kit::Context<ThreadModel>) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let (model, row_key, entry, i) = (self.model.clone(), self.row_key, self.entry, self.i);
        move |cx| model.update(cx, |m, cx| f(m, row_key, entry, i, cx))
    }

    fn running(&self) -> bool {
        self.task.status == Status::Running
    }

    /// Whether its subagent waits for the user.
    fn asks(&self, cx: &App) -> bool {
        let model = self.model.read(cx);
        model.asks_of(self.call, self.i).is_some()
    }

    /// The card's own selectable text (the tool cards in it have theirs).
    fn block(&self, cx: &App) -> Block {
        let read = self.model.read(cx);
        let id = format!("subagent:{}:{}:{}", read.session(), self.entry, self.i);
        let hold = self.act(|m, _, entry, i, cx| m.card_selected(entry, i, cx));
        Block::new(id)
            .home(read.selection_home())
            .on_begin(move |_, cx| hold(cx))
            .build(cx)
    }
}

/// The cards of the call `e`'s subagents.
pub(super) fn delegation(
    model: &Entity<ThreadModel>,
    row_key: u64,
    e: &ToolEntry,
    tasks: &[Subtask],
    cx: &App,
) -> AnyElement {
    let runs = tasks.iter().zip(&e.runs).enumerate();
    div()
        .id(("tasks", e.key as usize))
        .flex()
        .flex_col()
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .children(runs.map(|(i, (task, run))| {
            let card = Card {
                model,
                row_key,
                entry: e.key,
                call: &e.call_id,
                i,
                task,
                run,
            };
            card_view(&card, cx)
        }))
        .probe()
        .into_any_element()
}

/// "Failed", "Stopped"; one that runs has the ring, one that is done says nothing, as any call.
fn state_word(task: &Subtask) -> Option<&'static str> {
    (task.status == Status::Failed).then_some(if task.stopped { "Stopped" } else { "Failed" })
}

/// "3 tools · 12s".
fn facts(task: &Subtask, now_ms: i64) -> String {
    let tools = match task.count {
        0 => None,
        1 => Some("1 tool".to_string()),
        n => Some(format!("{n} tools")),
    };
    let ms = match task.status {
        Status::Running => task
            .started_ms
            .map(|started| now_ms.saturating_sub(started).max(0) as u64),
        _ => task.duration_s.map(|s| (s * 1000.) as u64),
    };
    [tools, ms.map(duration_label)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The whole right side: "Failed · 3 tools · 12s".
pub(super) fn told(task: &Subtask, now_ms: i64) -> String {
    let facts = facts(task, now_ms);
    match state_word(task) {
        Some(word) if facts.is_empty() => word.to_string(),
        Some(word) => format!("{word} \u{b7} {facts}"),
        None => facts,
    }
}

fn card_view(card: &Card, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let task = card.task;
    let now_ms = card.model.read(cx).now_ms();
    let shown = card.run.shown(task);
    let failed = task.status == Status::Failed && !task.stopped;
    let muted = palette.muted_foreground.hsla();
    let first = task.goal.lines().map(str::trim).find(|l| !l.is_empty());
    let goal: SharedString = first.unwrap_or("A subagent").to_string().into();
    let word = state_word(task);
    let asks = card.running() && card.asks(cx);
    let spoken = match (card.running(), word) {
        (true, _) if asks => "waiting for you",
        (true, _) => "running",
        (_, Some(word)) => word,
        _ => "done",
    };
    // Closed, its line is followed by why it failed; open, that is the card's last row.
    let why = task.why().filter(|_| !shown).map(tools::first_line);
    let spoken = match &why {
        Some(why) => format!("{spoken}: {why}"),
        None => spoken.to_string(),
    };
    let facts = facts(task, now_ms);
    let toggle = card.act(|m, row, entry, i, cx| m.toggle_subtask(row, entry, i, cx));
    let head = div()
        .id(card.id("subtask-head"))
        .control(
            gpui_kit::Role::Button,
            format!("Subagent: {goal}, {spoken}"),
            palette.ring.hsla(),
        )
        .aria_expanded(shown)
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(24.))
        .map(edge::bleed)
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(palette.accent.hsla()))
        .on_click(move |_, _, cx| toggle(cx))
        .child(
            div()
                .id(card.id("subtask-icon"))
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP - 6.))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_color(match failed {
                    true => palette.destructive.hsla(),
                    false if asks => palette.warning_foreground.hsla(),
                    false => palette.icon_muted.hsla(),
                })
                .child(match card.running() && !asks {
                    true => motion::spinner(card.id("subtask-ring"), 16.).into_any_element(),
                    false => sized(IconName::Bot, 16.).into_any_element(),
                })
                .probe(),
        )
        .child(
            div()
                .id(card.id("subtask-title"))
                .min_w_0()
                .truncate()
                .text_color(palette.secondary_label.hsla())
                .child(goal.clone())
                .probe_text(goal.clone()),
        )
        .when(!task.model.is_empty(), |d| {
            d.child(
                div()
                    .id(card.id("subtask-model"))
                    // A long goal gives way to it, up to a point.
                    .flex_shrink_0()
                    .max_w(px(140.))
                    .truncate()
                    .text_size(text::XS.size())
                    .text_color(muted)
                    .child(task.model.clone())
                    .probe_text(task.model.clone()),
            )
        })
        // On its own, so that a long model's name does not cut it (CP11.23).
        .when(!task.effort.is_empty(), |d| {
            let effort = crate::thread::composer::data::effort_label(&task.effort);
            d.child(
                div()
                    .id(card.id("subtask-effort"))
                    .flex_shrink_0()
                    .text_size(text::XS.size())
                    .text_color(muted)
                    .child(format!("\u{b7} {effort}"))
                    .probe_text(effort),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .id(card.id("subtask-facts"))
                .flex()
                .flex_shrink_0()
                .gap(px(4.))
                .text_size(text::XS.size())
                .text_color(muted)
                .when_some(word, |d, word| {
                    d.child(
                        div()
                            .when(failed, |d| d.text_color(palette.destructive.hsla()))
                            .child(word),
                    )
                    .when(!facts.is_empty(), |d| d.child("\u{b7}"))
                })
                .child(facts)
                .probe_text(told(task, now_ms)),
        )
        .child(
            div()
                .w(px(16.))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_color(palette.icon_muted.hsla())
                .child(sized(
                    match shown {
                        true => IconName::ChevronDown,
                        false => IconName::ChevronRight,
                    },
                    12.,
                )),
        )
        .probe();
    div()
        .id(card.id("subtask"))
        .flex()
        .flex_col()
        .child(head)
        .when(asks, |d| d.child(waiting_line(card, &goal, &palette)))
        // Its failed request waits or is tried again (CP11.14): under its line, open or not.
        .when_some(task.retry.as_ref(), |d, retry| {
            d.child(
                div()
                    .id(card.id("subtask-retry"))
                    .ml(px(NEST))
                    .min_w_0()
                    .text_size(text::XS.size())
                    .text_color(palette.warning_foreground.hsla())
                    .child(super::retry::subtask_line(retry, now_ms))
                    .probe(),
            )
        })
        .when_some(why, |d, why| {
            d.child(
                div()
                    .id(card.id("subtask-why"))
                    .ml(px(NEST))
                    .min_w_0()
                    .truncate()
                    .text_size(text::XS.size())
                    .text_color(palette.destructive.hsla())
                    .child(why.clone())
                    .probe_text(why),
            )
        })
        .when(shown, |d| d.child(body(card, &palette, cx)))
        .probe()
        .into_any_element()
}

/// "Waiting for you": the way to the subagent's question in the composer's drawer.
fn waiting_line(card: &Card, goal: &str, palette: &Palette) -> AnyElement {
    let show = card.act(|m, _, entry, i, cx| m.show_ask(entry, i, cx));
    div()
        .ml(px(NEST))
        .flex()
        .child(
            div()
                .id(card.id("subtask-asks"))
                .control(
                    gpui_kit::Role::Button,
                    format!("Waiting for you: {goal}. Go to its question"),
                    palette.ring.hsla(),
                )
                .flex()
                .items_center()
                .gap(px(4.))
                .min_h(px(24.))
                .rounded(radius::SM)
                .cursor_pointer()
                .text_size(text::XS.size())
                .text_color(palette.warning_foreground.hsla())
                .hover(|s| s.underline())
                .on_click(move |_, _, cx| show(cx))
                .child("Waiting for you")
                .child(sized(IconName::ArrowDown, 12.))
                .probe(),
        )
        .into_any_element()
}

/// Under the head: the timeline, then what the user can do with a running subagent.
fn body(card: &Card, palette: &Palette, cx: &App) -> AnyElement {
    let block = card.block(cx);
    let run = card.run;
    if !run.away.load(Ordering::Relaxed) && !block.is_selected() {
        run.scroll.scroll_to_bottom();
    }
    let area = div()
        .id(card.id("subtask-area"))
        .flex()
        .flex_col()
        .gap(px(4.))
        .max_h(px(if card.running() { LIVE_H } else { DONE_H }))
        // A scroll area clips: it is as wide as its heads' hover fills reach.
        .map(edge::bleed)
        .overflow_y_scroll()
        .track_scroll(&run.scroll)
        .on_scroll(area_wheel(&run.scroll, run.away.clone()))
        // The rows keep their heights: the area scrolls.
        .children(rows(card, &block, palette, cx).into_iter().map(|row| {
            div().flex_shrink_0().min_w_0().child(row)
        }))
        .probe();
    let (whole, row_key, entry, i) = (card.model.clone(), card.row_key, card.entry, card.i);
    let area = div()
        .id(card.id("subtask-body"))
        .map(|d| edge::rail(d, palette.border.hsla()))
        .mt(px(2.))
        .mb(px(6.))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(crate::menu::copyable(area, move |cx| {
            whole.read(cx).subtask_text(row_key, entry, i)
        }))
        .children(run.sent.iter().map(|sent| {
            div()
                .min_w_0()
                .truncate()
                .text_size(text::XS.size())
                .text_color(palette.muted_foreground.hsla())
                .child(format!("On its way: {sent}"))
        }))
        .children(actions(card, palette));
    area.probe().into_any_element()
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

fn rows(card: &Card, block: &Block, palette: &Palette, cx: &App) -> Vec<AnyElement> {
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
    let goal = task.goal.trim();
    if goal.chars().count() > GOAL_FITS || goal.contains('\n') {
        rows.push(
            div()
                .id(card.id("subtask-goal"))
                .text_color(muted)
                .child(block.text("goal", tools::capped(goal)))
                .probe()
                .into_any_element(),
        );
    }
    let (earlier, lost) = run.earlier();
    if earlier > 0 {
        let show = card.act(|m, row, entry, i, cx| m.show_earlier(row, entry, i, cx));
        rows.push(
            Button::new(
                card.id("subtask-earlier"),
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
                .id(card.id("subtask-summary"))
                .min_w_0()
                .text_color(match failed {
                    true => palette.destructive.hsla(),
                    false => palette.foreground.hsla(),
                })
                .child(match run.answer() {
                    Some(state) => {
                        let id = ("subtask-answer", card.entry as usize);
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
    card: &Card,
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
                card.act(move |m, row, entry, i, cx| m.toggle_thought(row, entry, i, key, cx)),
                move |cx| whole.as_ref().map(|body| body.text(cx).to_string()),
                cx,
            )
        }
        ChildKind::Tool(entry) => entry_view(card.model, card.row_key, entry, cx),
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

/// Message and Stop, or the field a message is written in.
fn actions(card: &Card, palette: &Palette) -> Option<AnyElement> {
    let (run, running) = (card.run, card.running());
    if !running && run.message.is_none() {
        return None;
    }
    let small = |button: Button| button.variant(Variant::Outline).size(button::Size::Xs);
    let (model, row_key, entry, i) = (card.model.clone(), card.row_key, card.entry, card.i);
    let ask = match &run.message {
        None => small(Button::new(card.id("subtask-message"), "Message"))
            .on_click({
                let model = model.clone();
                move |_, window, cx| {
                    model.update(cx, |m, cx| m.open_message(row_key, entry, i, window, cx))
                }
            })
            .into_any_element(),
        Some(field) => {
            let close = Arc::new(card.act(|m, row, entry, i, cx| m.close_message(row, entry, i, cx)));
            let escaped = close.clone();
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id(card.id("subtask-field"))
                        .flex_1()
                        .min_w_0()
                        .px(px(8.))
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
                    small(Button::new(card.id("subtask-send"), "Send"))
                        .disabled(!running)
                        .on_click({
                            let model = model.clone();
                            move |_, window, cx| {
                                model.update(cx, |m, cx| {
                                    m.send_message(row_key, entry, i, window, cx)
                                })
                            }
                        }),
                )
                .child(
                    button::icon_button(
                        card.id("subtask-message-close"),
                        IconName::Close,
                        "Close (Esc)",
                    )
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| close(cx)),
                )
                .into_any_element()
        }
    };
    let stop = card.act(|m, _, entry, i, cx| m.stop_subagent(entry, i, cx));
    let stop_label = if run.stopping { "Stopping..." } else { "Stop" };
    let row = div()
        .id(card.id("subtask-actions"))
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(ask)
        .when(running, |d| {
            d.child(
                small(Button::new(card.id("subtask-stop"), stop_label))
                    .disabled(run.stopping)
                    .on_click(move |_, _, cx| stop(cx)),
            )
        })
        .probe();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(row)
            .when(run.not_taken, |d| {
                d.child(
                    div()
                        .id(card.id("subtask-not-taken"))
                        .text_size(text::XS.size())
                        .text_color(palette.destructive.hsla())
                        .child("Not sent: the subagent has ended.")
                        .probe(),
                )
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_right_of_the_line_says_how_it_went() {
        let mut task = Subtask::new("go");
        assert_eq!((state_word(&task), facts(&task, 9_000).as_str()), (None, ""));
        task.started_ms = Some(1_000);
        task.count = 1;
        assert_eq!(facts(&task, 13_400), "1 tool \u{b7} 12s");
        task.count = 3;
        task.end("completed");
        task.duration_s = Some(72.);
        assert_eq!(facts(&task, 99_000), "3 tools \u{b7} 1m 12s");
        assert_eq!(state_word(&task), None);
        task.end("interrupted");
        assert_eq!(state_word(&task), Some("Stopped"));
        task.end("failed");
        assert_eq!(told(&task, 0), "Failed \u{b7} 3 tools \u{b7} 1m 12s");
    }
}
