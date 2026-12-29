//! The actions under a turn's reply (CP12.8): copy, retry, branch and the time, as icons that
//! show while the pointer is over the reply or over them, or while one of them has the keyboard.
//! They are drawn in the turn's footer row, under its changed files, and keep their place while
//! hidden, so nothing moves. Only a turn's last reply has them (a reply between tool calls is
//! copied from its right-click menu). A turn that failed or was stopped keeps a "Retry" button in
//! sight while it is the newest one. The time's tooltip has the turn's usage.
//!
//! The reply and the footer are two rows of the timeline, so which of them the pointer is over is
//! kept in one state for both ([`TurnHover`]), with a third part for the gap between them.
//!
//! t3code: `apps/web/src/components/chat/TimelineAssistantRows.tsx` (`AssistantMessageMeta`: the
//! copy and fork buttons and the time under a turn's last reply, hidden until hover or focus).

use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window, assets::IconName, div, prelude::FluentBuilder as _, px,
};

use super::data::duration_label;
use super::model::{Row, ThreadModel};
use super::view::time_label;
use super::work::Footer;
use crate::design::{
    Button,
    button::{self, Variant, icon_button},
    tokens::text,
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// Where the pointer is over a turn's end.
#[derive(Default)]
pub struct TurnHover {
    reply: bool,
    footer: bool,
    between: bool,
}

impl TurnHover {
    pub fn any(&self) -> bool {
        self.reply || self.footer || self.between
    }
}

/// The parts of a turn's end the pointer can be over.
#[derive(Clone, Copy)]
pub enum Part {
    Reply,
    Footer,
    /// The space between the two rows.
    Between,
}

/// The hover state of the turn whose footer is row `footer`, kept while one of its rows is drawn.
pub fn hover_state(footer: u64, window: &mut Window, cx: &mut App) -> Entity<TurnHover> {
    window.use_keyed_state(("turn-hover", footer as usize), cx, |_, _| {
        TurnHover::default()
    })
}

/// The `on_hover` handler of `part`.
pub fn watch(hover: &Entity<TurnHover>, part: Part) -> impl Fn(&bool, &mut Window, &mut App) + use<> {
    let hover = hover.clone();
    move |over: &bool, _, cx| {
        let over = *over;
        hover.update(cx, |hover, cx| {
            let held = match part {
                Part::Reply => &mut hover.reply,
                Part::Footer => &mut hover.footer,
                Part::Between => &mut hover.between,
            };
            if *held != over {
                *held = over;
                cx.notify();
            }
        });
    }
}

/// What the footer's row is drawn with.
pub struct Shown {
    /// Tracked on the row: it contains the focus when one of its buttons has it.
    pub focus: Option<FocusHandle>,
    /// The hidden actions are shown (the pointer or the keyboard is on the turn's end).
    pub shown: bool,
}

/// The row of actions of the footer `row`.
pub fn row(
    model: &Entity<ThreadModel>,
    row: &Row,
    footer: &Footer,
    shown: Shown,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row.key;
    let read = model.read(cx);
    let answer = read.answer_of(key);
    let at_ms = answer
        .and_then(|answer| read.index_of(answer))
        .and_then(|ix| read.rows()[ix].at_ms)
        .or(row.at_ms);
    // A turn that failed or was stopped keeps Retry in sight while nothing came after it.
    // Where the error above offers Retry itself, it is not said twice.
    let kept = footer.broken
        && !footer.woken
        && read.newest_footer() == Some(key)
        && !read.is_live()
        && !read.failure_offers_retry(key);
    let disabled = footer.busy || footer.user_row.is_none() || !read.can_retry(key);
    // Under a reply the first button's glyph is on the edge, its box outside it (CP11.10).
    let first_inset = button::Size::Xs.inset(!kept);
    let retry_model = model.clone();
    let retry = (!footer.woken).then(|| {
        let press = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            retry_model.update(cx, |m, cx| m.retry(key, cx))
        };
        if kept {
            Button::new(("retry", key as usize), "Retry")
                .icon(IconName::RotateCcw)
                .variant(Variant::GhostMuted)
                .size(button::Size::Xs)
                .disabled(disabled)
                .on_click(press)
        } else {
            icon_button(("retry", key as usize), IconName::RotateCcw, "Retry")
                .variant(Variant::GhostMuted)
                .size(button::Size::Xs)
                .disabled(disabled)
                .on_click(press)
        }
    });
    let (retry_in_sight, retry_hidden) = match kept {
        true => (retry, None),
        false => (None, retry),
    };
    let copy = answer.map(|answer| {
        let model = model.clone();
        icon_button(
            ("copy-message", answer as usize),
            IconName::Copy,
            "Copy message",
        )
        .variant(Variant::GhostMuted)
        .size(button::Size::Xs)
        .on_click(move |_, _, cx| {
            if let Some(item) = model.read(cx).copy_item(answer, cx) {
                cx.write_to_clipboard(item);
            }
        })
    });
    let branch_model = model.clone();
    // A broken turn without a reply has nothing to branch at.
    let branch = (!(footer.broken && footer.last_row.is_none())).then(|| {
        icon_button(
            ("branch", key as usize),
            IconName::GitBranch,
            "Branch from here",
        )
        .variant(Variant::GhostMuted)
        .size(button::Size::Xs)
        .disabled(footer.busy || footer.last_row.is_none())
        .on_click(move |_, _, cx| branch_model.update(cx, |m, cx| m.branch(key, cx)))
    });
    let time = at_ms.map(|at_ms| {
        let label = SharedString::from(time_label(at_ms));
        let tip = usage_lines(footer);
        div()
            .id(("footer-time", key as usize))
            .whitespace_nowrap()
            .when_some(tip, |d, tip| {
                d.tip(move |window, cx| {
                    crate::design::tooltip::view(tip.clone(), None, window, cx)
                })
            })
            .child(label.clone())
            .probe_text(label)
    });
    div()
        .id(("footer-actions", key as usize))
        .when_some(shown.focus, |d, focus| d.track_focus(&focus))
        .flex()
        .items_center()
        .gap(px(8.))
        .ml(px(-first_inset))
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(palette.muted_foreground.hsla())
        .children(retry_in_sight)
        .child(
            div()
                .id(("footer-hidden", key as usize))
                .flex()
                .items_center()
                .gap(px(8.))
                .opacity(if shown.shown { 1. } else { 0. })
                .children(copy)
                .children(retry_hidden)
                .children(branch)
                .children(time)
                .probe(),
        )
        .probe()
        .into_any_element()
}

/// The turn's usage and duration, and what the usage counts: the time's tooltip. A stored turn
/// has neither (the store keeps no usage), so no tooltip.
pub fn usage_lines(footer: &Footer) -> Option<SharedString> {
    let first = [
        footer.usage.map(|u| u.label()),
        footer.elapsed_ms.map(duration_label),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{b7} ");
    let mut lines = Vec::new();
    if !first.is_empty() {
        lines.push(first);
    }
    lines.extend(footer.usage.map(|u| u.tooltip()));
    (!lines.is_empty()).then(|| lines.join("\n").into())
}
