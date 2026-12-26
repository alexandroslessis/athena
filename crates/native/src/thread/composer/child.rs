//! The composer of a subagent, under its timeline in the right panel (CP12.2): the thread's own
//! card (the growing input, the round Send, the red Stop when there is nothing to send) with text
//! only. No attachments, no `/` or `@` menu and no permissions: `/` and `@` are letters here. Its
//! model and effort are written beside the button, not to be changed. The model behind it is
//! [`super::model`]'s, for a [`Target::Subagent`](super::Target::Subagent).
//!
//! What the subagent asks the user is drawn above the card by the same panel as above the thread's
//! composer ([`super::panel`]), without the line that names who asks. The two composers know
//! nothing of each other: each takes the keyboard only from itself, so what is typed to a subagent
//! never lands in the thread's, or in an answer there.
//!
//! **After the subagent's end** it stays, with what is written in it (CP12.3): a message makes the
//! subagent go on, so there is Send alone, off until something is written. Why the core did not take
//! a message is said over the card.
//!
//! While something waits the input says that a message declines it. The words go on in a second line
//! where the panel is narrow, which Kit's placeholder cannot: they are drawn over the empty input.
//!
//! t3code: `apps/web/src/components/chat/SideThreadPane.tsx` (the pane's bottom: the whole composer),
//! `ChatComposer.tsx` ("Send a message to decline and redirect the agent"), `ComposerModelEffort.tsx`
//! and `ComposerControl.tsx` (the model in medium weight, the effort muted; the thread's chip is
//! written the same way, with its sign). Reference: `subagents-*.png`. Gallery stories:
//! `panel-subagent`, `panel-subagents-narrow`.

use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    AnyElement, App, Context, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window,
    assets::IconName, component::Size as KitSize, div, prelude::FluentBuilder as _, px,
};

use super::data::{effort_label, sendable, short_model};
use super::view::{ComposerView, Primary, TEXT_EDGE, surface};
use crate::design::{
    Palette,
    middle_truncate::{DETAIL_SEPARATOR, ModelName},
    tokens::text,
    tooltip::{self, TipExt as _},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;
use crate::thread::tools::Status;

/// What the empty input says.
pub const PLACEHOLDER: &str = "Message the subagent";
/// What it says while a request of the subagent waits.
pub const REDIRECT_HINT: &str = "Send a message to decline and redirect";
/// The space around the card: the timeline's own, so that they are as wide.
pub const PAD: f32 = 12.;
/// The most of the window's height that a command or a question takes in the pane.
const COMMAND_SHARE: f32 = 0.18;
const QUESTION_SHARE: f32 = 0.4;

/// "kimi-k2.5 · High", the effort muted: what a subagent runs on, written as the thread's model
/// chip writes it (t3code's `text-foreground/80`), without the sign of a button. `title` is the
/// endpoint's readable name for the model where it is known, else `model`, its id.
pub(crate) fn runs_on(title: &str, model: &str, effort: &str, palette: &Palette) -> AnyElement {
    let effort = effort_label(effort);
    let effort = effort.trim();
    let whole: SharedString = match effort.is_empty() {
        true => title.to_string().into(),
        false => format!("{title}{DETAIL_SEPARATOR}{effort}").into(),
    };
    let said: SharedString = match title == model {
        true => whole.clone(),
        false => format!("{whole} ({model})").into(),
    };
    div()
        .id("subagent-runs-on")
        .flex()
        .items_center()
        .min_w_0()
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .weight_medium()
        .text_color(palette.foreground.hsla().opacity(0.8))
        .child(ModelName::new(
            title.to_string(),
            short_model(title).to_string(),
            effort,
            palette.muted_foreground.hsla(),
        ))
        .tip(move |window, cx| tooltip::view(said.clone(), None, window, cx))
        .probe_text(whole)
        .into_any_element()
}

impl ComposerView {
    /// Whether the keyboard is in it: in its input, on its round button, or in what waits above it.
    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
            || self.answer_input.read(cx).focus_handle(cx).is_focused(window)
            || self.button_focus.is_focused(window)
            || self.ask_focus.contains_focused(window, cx)
    }

    /// How tall a part of what waits may be: `most`, and in the pane no more than its share of the
    /// window.
    pub(super) fn tallest(&self, most: f32, share: f32) -> f32 {
        match self.of_child {
            true => most.min(self.window_height * share),
            false => most,
        }
    }

    pub(super) fn tallest_command(&self) -> f32 {
        self.tallest(super::panel::COMMAND_MAX, COMMAND_SHARE)
    }

    pub(super) fn tallest_question(&self) -> f32 {
        self.tallest(super::panel::BODY_MAX, QUESTION_SHARE)
    }

    pub(super) fn child_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.window_height = f32::from(window.viewport_size().height);
        let theme = cx.design_theme();
        let (palette, dark) = (theme.palette, theme.appearance.is_dark());
        let model = self.model.read(cx);
        let (sending, asks) = (model.sending(), model.current_ask().is_some());
        let refused = model.refused().cloned();
        let (runs_on, stopping, running) = model
            .subagent()
            .zip(model.asked_in())
            .and_then(|(subagent, thread)| {
                let child = thread.read(cx).subagents().get(subagent.id)?;
                let title = model.title_of(&child.task.model, cx);
                let line = runs_on(&title, &child.task.model, &child.task.effort, &palette);
                Some((line, child.run.stopping, child.task.status == Status::Running))
            })
            .unwrap_or_else(|| (div().into_any_element(), false, false));
        let written = self.input.read(cx).value();
        let (empty, has_text) = (written.is_empty(), sendable(&written));
        let ask_panel = self.ask_panel(&palette, dark, cx);
        let button = match (stopping, has_text) {
            (true, _) => (Primary::Stopping, "Stopping\u{2026}", true),
            (false, false) if !running => {
                (Primary::Send(IconName::ArrowUp), "Write a message to go on", true)
            }
            (false, true) if !running => (
                Primary::Send(IconName::ArrowUp),
                "Send message (Enter). The subagent goes on with it.",
                sending,
            ),
            (false, false) => (Primary::Stop, "Stop subagent", false),
            (false, true) if asks => (
                Primary::Send(IconName::ArrowUp),
                "Decline and send this instead (Enter)",
                sending,
            ),
            (false, true) => (
                Primary::Send(IconName::ArrowUp),
                "Send message (Enter). The subagent reads it at its next step.",
                sending,
            ),
        };
        let (does, tip, off) = button;
        // Its Stop was clicked, and it has ended: what is typed now is the next message.
        if !running && !has_text && self.button_focus.is_focused(window) {
            cx.defer_in(window, |this, window, cx| this.focus_input(window, cx));
        }
        let button = self.round_button("subagent-composer", does, tip, off, &palette, cx);
        let input = self.input_box(
            "subagent-input",
            "Message to the subagent",
            text::COMPOSER,
            &palette,
            cx,
        );
        let hint = self.input_hint;
        div()
            .id("subagent-composer-area")
            .flex()
            .flex_col()
            // In a low window what waits scrolls, and the card stays.
            .min_h_0()
            .w_full()
            .px(px(PAD))
            .pb(px(PAD))
            .children(ask_panel)
            .children(refused.map(|why| {
                div()
                    .id("subagent-refused")
                    .flex_shrink_0()
                    .min_w_0()
                    .pb(px(8.))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.destructive_foreground.hsla())
                    // A path stands on a line of its own.
                    .children(why.lines().map(|line| div().child(line.to_string())))
                    .probe_text(why.replace('\n', " "))
            }))
            .child(
                surface("subagent-composer", &palette, dark)
                    .flex_shrink_0()
                    .child(
                        div()
                            .relative()
                            .mx(px(TEXT_EDGE) - KitSize::Medium.input_px())
                            .mt(px(16.))
                            .mb(px(8.))
                            .text_color(palette.foreground.hsla())
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .id("subagent-input-hint")
                                        .absolute()
                                        // Where the input has its text: inside Kit's own padding.
                                        .top(KitSize::Medium.input_py())
                                        .left(KitSize::Medium.input_px())
                                        .right(KitSize::Medium.input_px())
                                        .text_size(text::COMPOSER.size())
                                        .line_height(text::COMPOSER.line_height())
                                        .text_color(palette.placeholder.hsla())
                                        .child(hint)
                                        .probe_text(hint),
                                )
                            })
                            // Over the hint, so that a click there is the input's.
                            .child(input),
                    )
                    .child(
                        div()
                            .id("subagent-composer-footer")
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.))
                            // The model's name under the text's start.
                            .pl(px(TEXT_EDGE))
                            .pr(px(12.))
                            .pb(px(12.))
                            .min_w_0()
                            .child(runs_on)
                            .child(div().flex_shrink_0().child(button))
                            .probe(),
                    )
                    .probe(),
            )
            .probe()
            .into_any_element()
    }
}
