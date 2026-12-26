//! A sent message as an editor, in place in the thread (CP11.17): the composer's input, menus,
//! chips and attachments in a card where the message's bubble was. The card has no footer: the
//! model, the effort and the mode are the ones chosen under the thread.
//!
//! The border is the focus colour while the keyboard is in the card and dashed when it is not:
//! the edit stays open then. At the top right are an X (cancel) and a Return button. Escape closes
//! what is open over the input, then takes back the question, then cancels; Enter sends,
//! Shift+Enter is a new line.
//!
//! When sending would leave something as it is (files that cannot be put back, commands that ran),
//! the card asks first ([`question_lines`]); nothing has been changed by then.
//!
//! t3code: none. The behaviour is Zed's (its agent panel's editor of a sent message); no code of it
//! is here. The bubble's padding and corners are the message's (`thread/view.rs`).

use athena_core::{EditEffects, WhyStays};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Focusable as _, InteractiveElement as _, IntoElement as _,
    KeyContext, MouseButton, ParentElement as _, Pixels, SharedString, Styled as _, TextRun,
    IndentAdjustment, LineFragment, Window, actions, canvas, component::ActiveTheme as _, div, font, prelude::FluentBuilder as _,
    px,
};

use super::model::some_names;
use super::view::ComposerView;
use crate::design::{
    Button,
    button::{self, Variant},
    tokens::{Palette, radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

actions!(
    athena_composer,
    [
        /// Closes a sent message's editor and leaves the message as it was.
        CancelEdit
    ]
);

/// The key context of the card: Escape on one of its buttons.
pub const CONTEXT: &str = "AthenaMessageEditor";
/// What the empty input says.
pub const PLACEHOLDER: &str = "Edit the message. @ files, / commands";
/// The tooltip of the Return button.
pub const SEND_TIP: &str = "Editing will restart the thread from this point.";
/// Lines the input grows to before it scrolls.
pub const MAX_ROWS: usize = 16;
/// The narrowest editor: its two buttons and a few words.
const EDIT_MIN_W: f32 = 200.;
/// The card's edges and padding around a line of text, with one for the caret after it.
const EDIT_SIDES: f32 = 26.;
/// The narrowest one with a question under it (its sentences and buttons).
const ASKING_MIN_W: f32 = 440.;
/// The room a menu over the card needs above it; with less it opens under the card.
const MENU_ROOM: f32 = 200.;

/// Where the suggestion menu goes: over the card or under it, and how tall it may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MenuPlace {
    Above(f32),
    Below(f32),
}

/// The place for a menu of a card drawn at `card` in a window `height` tall.
pub(super) fn menu_place(card: Option<Bounds<Pixels>>, height: f32) -> MenuPlace {
    const EDGE: f32 = 24.;
    let Some(card) = card else {
        return MenuPlace::Above(MENU_ROOM);
    };
    let above = card.top().as_f32() - EDGE;
    let below = height - card.bottom().as_f32() - EDGE;
    if above >= MENU_ROOM || above >= below {
        MenuPlace::Above(above.max(96.))
    } else {
        MenuPlace::Below(below.max(96.))
    }
}

/// What the question says: a line for each kind of thing that stays as it is, and at the end the
/// files that do go back.
pub fn question_lines(effects: &EditEffects) -> Vec<String> {
    let mut lines = Vec::new();
    if !effects.staying.is_empty() {
        lines.push(
            "The files the agent changed after this message stay as they are now:".to_string(),
        );
        for (why, says) in [
            (WhyStays::ChangedSince, "changed by something else since"),
            (WhyStays::CheckpointsOff, "no checkpoint, they were off"),
            (
                WhyStays::LeftOut,
                "not in the checkpoints (ignored or too large)",
            ),
            (WhyStays::NotKnown, "what was in it before is not known"),
            (WhyStays::WithTheOthers, "not put back without the others"),
        ] {
            let files: Vec<String> = effects
                .staying
                .iter()
                .filter(|file| file.why == why)
                .map(|file| file.path.clone())
                .collect();
            if !files.is_empty() {
                lines.push(format!("\u{2022} {}: {says}", some_names(&files)));
            }
        }
    }
    if effects.unknown_files {
        lines.push("A subagent may have changed other files. They stay too.".to_string());
    }
    let mut undone = Vec::new();
    if !effects.commands.is_empty() {
        undone.push(format!("commands: {}", some_names(&effects.commands)));
    }
    if !effects.processes.is_empty() {
        undone.push(format!(
            "background processes: {}",
            some_names(&effects.processes)
        ));
    }
    match effects.memory {
        0 => {}
        1 => undone.push("1 change to memory".to_string()),
        n => undone.push(format!("{n} changes to memory")),
    }
    if !effects.skills.is_empty() {
        undone.push(format!("skills: {}", some_names(&effects.skills)));
    }
    if !effects.mcp.is_empty() {
        undone.push(format!("MCP tools: {}", some_names(&effects.mcp)));
    }
    match effects.subagents {
        0 => {}
        1 => undone.push("what 1 subagent did".to_string()),
        n => undone.push(format!("what {n} subagents did")),
    }
    if !undone.is_empty() {
        lines.push("Not undone:".to_string());
        lines.extend(undone.into_iter().map(|line| format!("\u{2022} {line}")));
    }
    if !effects.put_back.is_empty() {
        lines.push(format!(
            "Put back as before this message: {}",
            some_names(&effects.put_back)
        ));
    }
    lines
}

impl ComposerView {
    /// The editor opens with the caret at the end, and without the menu of a `/name` or an `@file`
    /// the message ends with.
    pub(super) fn begin_editor(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let end = input.value().len();
            input.set_selected_range(end..end, cx);
        });
        self.sync_trigger(cx);
        self.dismissed = self.trigger.as_ref().map(|trigger| trigger.key());
    }

    /// Escape in the editor: takes back the question, else cancels the edit. `false`: this is no
    /// editor.
    pub(super) fn escape_edit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.model.read(cx).sent_message().is_none() {
            return false;
        }
        if !self.model.update(cx, |m, cx| m.drop_question(cx)) {
            self.cancel_edit(cx);
        }
        true
    }

    /// The X: the message stays as it was sent.
    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.close_editor(cx));
    }

    /// A click on the dimmed rows: cancels an edit in which nothing was changed. One with changes
    /// stays and gets the keyboard back, as a stray click must not throw it away.
    pub fn leave_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        if self.model.read(cx).edit_touched(&typed) {
            self.focus_input(window, cx);
        } else {
            self.cancel_edit(cx);
        }
    }

    /// "Send anyway".
    fn send_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        // As `submit` does: the input holds what is sent.
        if typed.text != self.text(cx) {
            self.set_typed(&typed, window, cx);
        }
        self.model.update(cx, |m, cx| m.send_anyway(typed, cx));
    }

    pub(super) fn editor_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        // The input alone too: in its first frame it is in no tree yet.
        let focused = self.focus.contains_focused(window, cx)
            || self.input.focus_handle(cx).is_focused(window);
        self.keyboard = window.focused(cx).filter(|_| focused);
        let (sending, busy, empty) = {
            let model = self.model.read(cx);
            (
                model.sending(),
                model.preparing() > 0,
                model.attachments().is_empty(),
            )
        };
        let sendable =
            !busy && !sending && (!empty || super::data::sendable(&self.input.read(cx).value()));
        let strip = self.attachment_strip(&palette, cx);
        let copy = self.copy_line(&palette, cx);
        let drawer = self.suggest_drawer(&palette, window, cx);
        let question = self.question_box(&palette, cx);
        // The message's own size: the text stays where it was.
        let input = self.input_box(
            "message-edit-input",
            "Edit message",
            text::CHAT,
            &palette,
            cx,
        );
        // As wide as the bubble it replaces, and wider as its text grows, as a bubble would; a
        // question or a copy under it needs its own room.
        let asking = question.is_some();
        let least = match asking || copy.is_some() {
            true => ASKING_MIN_W,
            false => EDIT_MIN_W,
        };
        let width = self.edit_width(least, window, cx);
        // In the bubble's own padding the text stays where it was: the input keeps 10 px at its
        // sides and 8 above and below of its own, and wraps 10 px short of its box. That box
        // reaches past the card by as much, except when it scrolls (its bar would be outside).
        let scrolls = self.edit_rows(width, window, cx) >= MAX_ROWS;
        let card = self.card.clone();
        let mut keys = KeyContext::default();
        keys.add(CONTEXT);
        div()
            .id("message-edit")
            .key_context(keys)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CancelEdit, _, cx| {
                this.escape_edit(cx);
            }))
            // a11y: a click beside the text puts the caret back in the input, which has a name.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_input(window, cx);
                    // Else the press would go on and focus the card.
                    window.prevent_default();
                }),
            )
            .relative()
            .map(|d| match width {
                Some(width) => d.w(width).max_w_full(),
                None => d.w_full(),
            })
            .min_w_0()
            .px(px(1.))
            .pt(px(3.))
            .pb(px(6.))
            .rounded(radius::XL2)
            .border_1()
            .map(|d| match focused {
                true => d.border_color(palette.ring.hsla()),
                // Text's grey: a divider's is hardly seen when it is dashed.
                false => d
                    .border_dashed()
                    .border_color(palette.muted_foreground.hsla()),
            })
            .bg(palette.message_surface.hsla())
            .text_color(palette.message_foreground.hsla())
            .text_size(text::CHAT.size())
            .line_height(text::CHAT.line_height())
            .child(
                canvas(move |bounds, _, _| card.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .size_full()
                    .top_0()
                    .left_0(),
            )
            // The files at the message's corner, where its thumbnails were.
            .children(strip.map(|strip| div().pl(px(10.)).pr(px(6.)).pt(px(8.)).child(strip)))
            .child(
                div()
                    .id("message-edit-text")
                    .when(!scrolls, |d| d.mr(px(-10.)))
                    .child(input),
            )
            // A question has the two answers to it instead.
            .when(!asking, |d| {
                d.child(div().flex().justify_end().px(px(6.)).child(
                    div()
                        .id("message-edit-actions")
                        .flex()
                        .gap(px(6.))
                        .child(
                            Button::new("message-edit-cancel", "Cancel")
                                .variant(Variant::GhostMuted)
                                .size(button::Size::Xs)
                                .disabled(sending)
                                .tooltip("Cancel (Esc)")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_edit(cx))),
                        )
                        .child(
                            Button::new("message-edit-send", "Send")
                                .size(button::Size::Xs)
                                .disabled(!sendable)
                                .tooltip(SEND_TIP)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit(false, window, cx)
                                })),
                        )
                        .probe(),
                ))
            })
            .children(
                [copy, question]
                    .into_iter()
                    .flatten()
                    .map(|part| div().px(px(10.)).pb(px(5.)).child(part)),
            )
            .children(drawer)
            .probe()
            .into_any_element()
    }

    /// The editor's width: the bubble's, or its longest line's when that has grown past it (the
    /// row holds it to a bubble's own limit). `None` before a bubble was measured.
    fn edit_width(&self, least: f32, window: &Window, cx: &App) -> Option<Pixels> {
        let bubble = self.bubble_width?;
        let family = cx.theme().font_family.clone();
        let longest = self
            .input
            .read(cx)
            .value()
            .to_string();
        // Only its longest lines by their letters are measured: a pasted file has thousands.
        let mut lines: Vec<&str> = longest.split('\n').collect();
        lines.sort_unstable_by_key(|line| std::cmp::Reverse(line.len()));
        let longest = lines
            .into_iter()
            .take(8)
            .map(|line| {
                let line = SharedString::from(line.to_string());
                let run = TextRun {
                    len: line.len(),
                    font: font(family.clone()),
                    color: gpui_kit::black(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(line, text::CHAT.size(), &[run], None)
                    .width()
            })
            .fold(px(0.), Pixels::max);
        // The bubble's padding on both sides, and one more for the caret after the last letter.
        Some(bubble.max(longest.ceil() + px(EDIT_SIDES)).max(px(least)))
    }

    /// How many rows the text takes in an editor `width` wide, counted up to [`MAX_ROWS`].
    fn edit_rows(&self, width: Option<Pixels>, window: &Window, cx: &App) -> usize {
        let value = self.input.read(cx).value();
        // Before a bubble was measured: the lines alone.
        let Some(width) = width else {
            return value.lines().count().min(MAX_ROWS);
        };
        // The row holds it to a bubble's most, whatever its longest line asks for.
        let most = px(super::super::view::LANE * 0.8);
        let drawn = self.card.get().map_or(most, |card| card.size.width.min(most));
        let room = width.min(drawn) - px(EDIT_SIDES);
        let face = font(cx.theme().font_family.clone());
        let mut wrapper = window.text_system().line_wrapper(face, text::CHAT.size());
        let mut rows = 0;
        for line in value.split('\n') {
            let line = [LineFragment::text(line)];
            let wraps = wrapper.wrap_line(&line, room, IndentAdjustment::NoIndent);
            rows += 1 + wraps.take(MAX_ROWS).count();
            if rows >= MAX_ROWS {
                break;
            }
        }
        rows.min(MAX_ROWS)
    }

    /// The question before a send that leaves something as it is.
    fn question_box(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lines = question_lines(self.model.read(cx).question()?);
        Some(
            div()
                .id("message-edit-ask")
                .flex()
                .flex_col()
                .gap(px(8.))
                .mt(px(12.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_color(palette.border.hsla())
                .bg(palette.popover.hsla())
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(
                    div()
                        .id("message-edit-ask-text")
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .children(lines.into_iter().map(|line| div().min_w_0().child(line)))
                        .probe(),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("message-edit-anyway", "Send anyway")
                                .variant(Variant::DestructiveOutline)
                                .size(button::Size::Xs)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.send_anyway(window, cx)),
                                ),
                        )
                        .child(
                            Button::new("message-edit-keep", "Keep editing")
                                .variant(Variant::Outline)
                                .size(button::Size::Xs)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.model.update(cx, |m, cx| m.drop_question(cx));
                                    this.focus_input(window, cx);
                                })),
                        ),
                )
                .probe()
                .into_any_element(),
        )
    }

    /// Whether the keyboard is where it was in the editor when that was last drawn, also when it
    /// is no longer on the screen: the thread view then gives the keyboard to the message box.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.keyboard.is_some() && self.keyboard == window.focused(cx)
    }
}

#[cfg(test)]
mod tests {
    use athena_core::StayingFile;
    use gpui_kit::{point, size};

    use super::*;

    #[test]
    fn the_menu_goes_where_there_is_room() {
        let card = |top: f32| {
            Some(Bounds::new(
                point(px(100.), px(top)),
                size(px(500.), px(60.)),
            ))
        };
        assert_eq!(menu_place(card(500.), 800.), MenuPlace::Above(476.));
        assert_eq!(menu_place(card(60.), 800.), MenuPlace::Below(656.));
        // A window too low for either: the larger side.
        assert_eq!(menu_place(card(150.), 260.), MenuPlace::Above(126.));
        assert_eq!(menu_place(None, 800.), MenuPlace::Above(MENU_ROOM));
    }

    #[test]
    fn the_question_names_what_stays_and_why() {
        let staying = |path: &str, why| StayingFile {
            path: path.into(),
            why,
        };
        let effects = EditEffects {
            staying: vec![
                staying("a.txt", WhyStays::ChangedSince),
                staying("b.txt", WhyStays::WithTheOthers),
                staying("c.txt", WhyStays::WithTheOthers),
            ],
            commands: vec!["cargo test".into()],
            memory: 2,
            skills: vec!["deploy".into()],
            mcp: vec!["github: create_issue".into()],
            ..Default::default()
        };
        assert_eq!(
            question_lines(&effects),
            [
                "The files the agent changed after this message stay as they are now:",
                "\u{2022} a.txt: changed by something else since",
                "\u{2022} b.txt, c.txt: not put back without the others",
                "Not undone:",
                "\u{2022} commands: cargo test",
                "\u{2022} 2 changes to memory",
                "\u{2022} skills: deploy",
                "\u{2022} MCP tools: github: create_issue",
            ]
        );
        let effects = EditEffects {
            put_back: vec!["a.txt".into()],
            processes: vec!["npm run dev".into()],
            subagents: 1,
            unknown_files: true,
            ..Default::default()
        };
        assert_eq!(
            question_lines(&effects),
            [
                "A subagent may have changed other files. They stay too.",
                "Not undone:",
                "\u{2022} background processes: npm run dev",
                "\u{2022} what 1 subagent did",
                "Put back as before this message: a.txt",
            ]
        );
    }
}
