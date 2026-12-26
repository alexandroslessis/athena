//! The list "Details" opens under the background line (CP12.4, [`super::now`]): the subagents, a
//! row each that opens it in the right panel, then the commands, each with its live output
//! (`ProcessSnapshot::tail`) and a jump to its card in the conversation. Each has its own Stop. A
//! thin line with a rounded branch ties them to the line above.
//!
//! t3code: `apps/web/src/components/chat/BackgroundWorkDetails.tsx` (the list, at most 384 px; the
//! branch rows; "Subagents" over them only when there are commands too; a subagent's title, what it
//! asks or its state; a command's output under its command) and `ShellCommandBlock.tsx` (the
//! command after a `$` over its output).

use gpui_kit::{
    AnyElement, Bounds, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    assets::IconName, canvas, component::ActiveTheme as _, div, fill, linear_color_stop,
    linear_gradient, point, prelude::FluentBuilder as _, px, size,
};

use super::OpenSubagent;
use super::cards::{line_h, output_block};
use super::data::duration_label;
use super::edge::{BLEED, ICON_BOX, NEST};
use super::now::{Agent, Command, ThreadNow, agents, commands, link};
use crate::design::{
    a11y::AccessibleExt as _,
    button::{self, Variant},
    scroll::ScrollAreaExt as _,
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::select::Block;
use crate::theme::DesignTheme as _;

/// The list is at most this tall, then it scrolls (t3code's `max-h-96`).
const LIST_H: f32 = 384.;
/// A command's own text is at most this many lines, then it scrolls (t3code's `line-clamp-4`).
const COMMAND_LINES: f32 = 4.;
/// Where the thin line stands: under the middle of the line's icon.
const SPINE_AT: f32 = ICON_BOX / 2.;
/// The fade over an edge the list goes on past.
const FADE_H: f32 = 24.;
/// Where the branch to a row ends: a little before the row's words.
const BRANCH_W: f32 = 12.;

/// From a command's Stop to the list's right edge: the card's margin, border and padding. A
/// subagent's row ends there too, so the times and the Stops of all stand under each other.
const END_INSET: f32 = 2. + 1. + CARD_PAD;
/// A command card's padding at the left and right.
const CARD_PAD: f32 = 12.;
/// Between a time and its Stop.
const STOP_GAP: f32 = 10.;

/// Whether a list scrolled to `offset` (zero at the top, negative below) of at most `max` goes on
/// above and below what it shows.
fn beyond(offset: Pixels, max: Pixels) -> (bool, bool) {
    (offset < px(-0.5), max + offset > px(0.5))
}

/// A row of the list on its branch. `head` is how tall its first line is, which the branch leads
/// to; the thin line goes on past every row but the `last`.
fn branch(head: f32, last: bool, row: AnyElement, cx: &gpui_kit::App) -> AnyElement {
    let palette = cx.design_theme().palette;
    // Opaque, so the line and the branch do not darken where they meet.
    let ink = palette.muted_foreground.with_alpha(115).over(palette.background).hsla();
    div()
        .relative()
        .flex_shrink_0()
        .min_w_0()
        .pl(px(NEST))
        .py(px(2.))
        .when(!last, |d| {
            d.child(
                // A fill and not a border: a border of an element with no width is drawn thinner.
                div()
                    .absolute()
                    .left(px(SPINE_AT))
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(ink),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(SPINE_AT))
                .top_0()
                .h(px(2. + head / 2.))
                .w(px(BRANCH_W))
                .rounded_bl(px(6.))
                .border_l_1()
                .border_b_1()
                .border_color(ink),
        )
        .child(row)
        .into_any_element()
}

impl ThreadNow {
    pub(super) fn details(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let (commands, agents) = (commands(thread), agents(thread));
        let palette = cx.design_theme().palette;
        let mut rows: Vec<AnyElement> = Vec::new();
        if !agents.is_empty() && !commands.is_empty() {
            rows.push(
                div()
                    .id("now-subagents-head")
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .min_h(px(20.))
                    .pl(px(NEST))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted_foreground.hsla())
                    .child("Subagents")
                    .probe_text("Subagents")
                    .into_any_element(),
            );
        }
        for (ix, agent) in agents.iter().enumerate() {
            let last = ix + 1 == agents.len() && commands.is_empty();
            let row = self.agent_row(ix, agent, cx);
            rows.push(branch(line_h() + 6., last, row, cx));
        }
        for (ix, command) in commands.iter().enumerate() {
            let last = ix + 1 == commands.len();
            let block = self.command_block(ix, command, cx);
            rows.push(branch(line_h() + 12., last, block, cx));
        }
        let list = div()
            .id("now-list")
            .flex()
            .flex_col()
            .min_w_0()
            .max_h(px(LIST_H))
            .scroll_area(&self.scroll)
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .children(rows)
            .probe();
        div()
            .relative()
            .min_w_0()
            .child(list)
            .child(self.edges(palette.background.hsla()))
            .into_any_element()
    }

    /// Fades the list's top or bottom edge where it goes on past it. Decided as it is painted,
    /// when the list has been laid out: the first frame is right too.
    fn edges(&self, page: Hsla) -> AnyElement {
        let scroll = self.scroll.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (above, below) = beyond(scroll.offset().y, scroll.max_offset().y);
                let edge = size(bounds.size.width, px(FADE_H));
                let mut fade = |top, from, to| {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.left(), top), edge),
                        linear_gradient(
                            180.,
                            linear_color_stop(from, 0.),
                            linear_color_stop(to, 1.),
                        ),
                    ));
                };
                if above {
                    fade(bounds.top(), page, page.opacity(0.));
                }
                if below {
                    fade(bounds.bottom() - px(FADE_H), page.opacity(0.), page);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// A subagent: its title and task (a click opens it in the panel), its state or what it asks,
    /// its time and Stop.
    fn agent_row(&self, ix: usize, agent: &Agent, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let muted = palette.muted_foreground.hsla();
        let thread = self.thread.read(cx);
        let stopping = thread.is_stopping(&agent.id);
        let elapsed = duration_label(thread.now_ms().saturating_sub(agent.started_ms).max(0) as u64);
        let open = OpenSubagent {
            call: agent.call.clone(),
            index: agent.index,
            delegation: agent.delegation,
        };
        let name = SharedString::from(agent.name.clone());
        let (state, state_color) = match agent.asks {
            Some(wants) => (wants.open_words(), palette.info_foreground.hsla()),
            None => ("Running", muted),
        };
        let stop = (self.thread.clone(), agent.id.clone());
        let group = SharedString::from(format!("now-agent-{ix}"));
        let opens = div()
            .id(("now-agent-open", ix))
            .control(
                Role::Button,
                format!("Open the subagent {name}: {state}"),
                palette.ring.hsla(),
            )
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .rounded(radius::MD)
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                window.dispatch_action(Box::new(open.clone()), cx);
            })
            .child(
                div()
                    .id(("now-agent-title", ix))
                    .min_w_0()
                    .truncate()
                    .text_color(palette.foreground.hsla().opacity(0.8))
                    .group_hover(group.clone(), |s| s.text_color(palette.foreground.hsla()))
                    .child(name.clone())
                    .probe_text(name),
            )
            .child(
                div()
                    .id(("now-agent-task", ix))
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .truncate()
                    .text_color(muted)
                    .children(agent.task.clone())
                    .probe(),
            )
            .child(
                div()
                    .id(("now-agent-state", ix))
                    .flex_shrink_0()
                    .text_color(state_color)
                    .child(state)
                    .probe_text(state),
            )
            .child(
                div()
                    .id(("now-agent-time", ix))
                    .flex_shrink_0()
                    .text_color(muted)
                    .child(elapsed.clone())
                    .probe_text(elapsed),
            )
            .probe();
        div()
            .id(("now-agent", ix))
            .group(group)
            .flex()
            .items_center()
            .gap(px(STOP_GAP))
            .min_w_0()
            .min_h(px(line_h() + 6.))
            // The fill reaches left of the words only: the list clips at its right edge.
            .ml(px(-BLEED))
            .pl(px(BLEED))
            .pr(px(END_INSET))
            .rounded(radius::MD)
            .hover(|s| s.bg(palette.accent.hsla()))
            .child(opens)
            .child(link(
                ("now-agent-stop", ix),
                if stopping { "Stopping..." } else { "Stop" },
                !stopping,
                cx,
                move |_, _, cx| stop.0.update(cx, |m, cx| m.stop_child(&stop.1, cx)),
            ))
            .probe()
            .into_any_element()
    }

    /// A command after a `$` with the way to its card, its time and Stop, over its live output.
    fn command_block(&self, ix: usize, command: &Command, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let dark = cx.design_theme().appearance.is_dark();
        let mono = cx.theme().mono_font_family.clone();
        let muted = palette.muted_foreground.hsla();
        let thread = self.thread.read(cx);
        let stopping = thread.is_stopping(&command.id);
        let elapsed =
            duration_label(thread.now_ms().saturating_sub(command.started_ms).max(0) as u64);
        let (session, home) = (thread.session().to_string(), thread.selection_home());
        let tail = self.outputs.get(&command.id);
        let stop = (self.thread.clone(), command.id.clone());
        let jump = self.thread.clone();
        let command_text = SharedString::from(command.command.trim().to_string());
        let head = div()
            .id(("now-command-head", ix))
            .flex()
            .items_start()
            .gap(px(8.))
            .min_w_0()
            .px(px(CARD_PAD))
            .py(px(6.))
            // GPUI's overflow mask is square: the fill is round itself, inside the card's border.
            .rounded_t(radius::LG - px(1.))
            .when(tail.is_none(), |d| d.rounded_b(radius::LG - px(1.)))
            .bg(palette.foreground.hsla().opacity(0.04))
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(mono.clone())
                    .text_color(muted)
                    .child("$"),
            )
            .child(
                div()
                    .id(("now-command", ix))
                    .flex_1()
                    .min_w_0()
                    .max_h(px(COMMAND_LINES * text::XS.line_height().as_f32()))
                    .when_some(tail, |d, tail| d.scroll_area(&tail.command_scroll))
                    .font_family(mono.clone())
                    .text_color(palette.foreground.hsla().opacity(0.85))
                    .child(crate::select::CodeText::new(&command_text))
                    // The dev probe shows one line.
                    .probe_text(command.name.clone()),
            )
            // Before the time: a command without a card has its time and Stop at the same place.
            .when_some(command.card.clone(), |d, card| {
                d.child(
                    // As tall as a line of text, not to make the head taller.
                    div().flex_shrink_0().h(px(16.)).flex().items_center().child(
                        button::icon_button(
                            ("now-command-show", ix),
                            IconName::ArrowUp,
                            "Show in thread",
                        )
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Micro)
                        .on_click(move |_, window, cx| card.show(&jump, window, cx)),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap(px(STOP_GAP))
                    .child(
                        div()
                            .id(("now-command-time", ix))
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(elapsed.clone())
                            .probe_text(elapsed),
                    )
                    .child(link(
                        ("now-command-stop", ix),
                        if stopping { "Stopping..." } else { "Stop" },
                        !stopping,
                        cx,
                        move |_, _, cx| stop.0.update(cx, |m, cx| m.stop_process(&stop.1, cx)),
                    )),
            )
            .probe();
        let output = tail.map(|tail| {
            let started = self.thread.clone();
            // The same from frame to frame, whatever row it stands under: a selection stays.
            let block = Block::new(format!("now-{}:{session}", command.id))
                .home(home)
                .on_begin(move |_, cx| started.update(cx, |m, cx| m.hold_still(cx)))
                .build(cx);
            div()
                .id(("now-output", ix))
                .min_w_0()
                .px(px(CARD_PAD))
                .py(px(6.))
                .border_t_1()
                .border_color(palette.border.hsla())
                .child(output_block(
                    ("now-output-lines", ix),
                    &block,
                    &tail.output,
                    &tail.scroll,
                    Some(&tail.pinned),
                    &palette,
                    dark,
                    &mono,
                ))
                .probe()
        });
        div()
            .id(("now-command-block", ix))
            .flex()
            .flex_col()
            .min_w_0()
            .mr(px(2.))
            .rounded(radius::LG)
            .border_1()
            .border_color(palette.border.hsla())
            .bg(palette.muted.hsla().opacity(0.5))
            .overflow_hidden()
            .child(head)
            .children(output)
            .probe()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn an_edge_fades_only_where_the_list_goes_on() {
        assert_eq!(beyond(px(0.), px(0.)), (false, false), "it fits");
        assert_eq!(beyond(px(0.), px(80.)), (false, true));
        assert_eq!(beyond(px(-40.), px(80.)), (true, true));
        assert_eq!(beyond(px(-80.), px(80.)), (true, false));
    }
}
