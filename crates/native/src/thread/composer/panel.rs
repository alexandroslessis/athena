//! The panel above the composer's card when the agent waits for the user (Phase 5, CP5.3): an
//! approval of a flagged command or file edit, or one of the agent's questions. It sits on the
//! card like t3code's composer banners (a drawer 12 px narrower than the card, tucked under its
//! rounded top), takes the keyboard when it appears (unless the user is typing), and closes the
//! moment the core says the request is settled.
//!
//! **Approval**: the command in a mono block (or, for an edit by `write_file` / `patch`, the file's
//! path and the diff of the call that is running, from the thread's timeline, drawn by the tool
//! cards' own diff view), why the runtime flagged it, and the choices the core offers: Allow once
//! (Enter, 1), Allow for this session (2), Always allow (3), Deny (Esc, 4); Manual and Plan modes
//! offer only once and deny. Several waiting requests queue: "1 of 2". The panel's keys are the
//! Tauri page's (Enter allows once, Escape denies) and t3code's (digits pick the n-th choice),
//! with Up/Down to move over the buttons.
//!
//! **Question**: the agent's question, its choices as rows with a radio (a checkbox when several
//! may be picked) and the digit that picks them, and a field for a free answer (the core adds
//! "Other": free text is always allowed; with no choices it is the only way). Enter in the field
//! sends the text; Skip (Escape) answers nothing, which the agent is told. The core says nothing
//! about a secret question, so no answer is masked (see the progress note).
//!
//! **A subagent's request** (CP11.22) is the thread's own with a line under the title that names the
//! subagent: "Subagent 2 · its goal wants to run this". An answer is given to the request on screen
//! and to no other: a click, a key or an Enter in the field answers only the request it was drawn
//! with, not one that took its place in the last half second (another subagent's, as one is
//! answered or stopped; or the same one's next, asked as soon as its last was answered).
//!
//! **The models of subagents about to start** (CP11.23): [`super::models`].
//!
//! While a request waits the composer's input stays usable: a message typed and sent is queued
//! behind the waiting turn as always.
//!
//! **In the right panel** (CP12.2, [`super::child`]) a subagent's requests are drawn by this same
//! panel, above its own composer, for as long as they wait above the thread's: the same prompt ids,
//! so an answer in either place is the answer, and closes both. There a message declines them
//! instead of waiting (t3code's "decline and redirect"); the line that names the subagent is left
//! out, and the buttons do without their keys' names, which its narrowest has no room for (the keys
//! work, and the tooltips have them).
//!
//! t3code: `components/chat/ComposerBanner.tsx` (the attached drawer, its warning tint:
//! `--chat-composer-attached-outline` at `warning` 28%, tint 8%), `ComposerPendingApprovalActions.tsx`
//! (the buttons), `TimelinePendingApprovalRow.tsx` (the command in `font-mono text-xs leading-5`,
//! the reason below it in muted text, "Waiting for approval"), `ComposerPendingUserInputPanel.tsx`
//! (the question, the rows with a radio or checkbox and a `Kbd` digit at the right). Reference
//! screenshots: `composer-model-picker-permission.png` and `app-thread-dark.png` for the card the
//! drawer sits on (t3code has no capture of a pending approval or question; see
//! `docs/native-ui/reference/t3code/README.md`).

use athena_core::words::word;
use crate::design::tokens::TextWeight as _;
use crate::menu::FieldMenu as _;
use gpui_kit::{
    HighlightStyle,
    AnyElement, Context, ElementId, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _, Size as KitSize,
        input::{Escape, Textarea},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::ask::{
    Ask, Answer, Approval, Choice, Nav, Question, Reaction, Request, Subject, non_ascii, visible,
};
use super::view::ComposerView;
use crate::design::a11y::AccessibleExt as _;
use crate::design::details::details_toggle;
use crate::design::{
    Button, MiddleTruncate,
    button::{Size, Variant},
    icons::icon,
    tokens::{Color, Palette, radius, text},
};
use crate::dev::ProbeExt as _;
use crate::thread::cards::diff_lines_asked;
use crate::thread::diff::{Diff, Kind, Line};
use crate::thread::model::PendingEdit;

/// How far the drawer is inset from the card's sides (`--chat-composer-drawer-inset`).
pub const INSET: f32 = 12.;
/// How far the drawer's bottom is tucked under the card (`1rem + 1px`).
pub const OVERLAP: f32 = 16.;
/// The command block's tallest (`max-h-40`).
pub const COMMAND_MAX: f32 = 160.;
/// The tallest the approval's open details grow before they scroll.
pub const DETAILS_MAX: f32 = 96.;
/// The mini diff shows this many lines.
pub const DIFF_LINES: usize = 8;
/// The most the whole drawer takes (`max-h-[min(24rem,40dvh)]`): a question with a long text
/// scrolls inside it.
pub const BODY_MAX: f32 = 384.;
/// What a subagent's question keeps of its text and choices in a low pane, before the whole card
/// scrolls.
const LEAST_QUESTION: f32 = 64.;
/// What the answer field says when there are choices, and when there are none (t3code's words).
pub const FIELD_HINT: &str = "Or type your own answer";
pub const FIELD_ONLY: &str = "Type your answer";
/// The first in the right panel, which is too narrow for all of it.
pub const FIELD_HINT_SHORT: &str = "Or type your own answer";
/// What the composer's input says while the agent waits: a message sent now is queued.
pub const ASKED_HINT: &str = "Answer above, or type a message to queue";
/// How long after a request appears its keys answer nothing (review, CP5.3): a key that was on
/// its way when the panel appeared (the user typing a `2`, pressing Enter) is not an answer.
pub const KEY_GUARD: std::time::Duration = std::time::Duration::from_millis(500);
/// What an edit approval says when the call's diff is not in the timeline (the thread was opened
/// after the call started): the request carries only the path.
pub const NO_DIFF: &str = "The diff of this change is not available here; only the path is known.";
/// Opens the lines of a change that is shown in part.
pub const OPEN_WHOLE: &str = "Open whole change";

/// Where Athena does not hold all of a change and shows all it has.
pub const LEFT_OUT: &str = "Part of this change is left out: it is too long to keep whole";
/// The most lines "Open whole change" adds at once: each is drawn with every frame.
pub const CHANGE_STEP: usize = 300;
/// The tallest an opened change gets before it scrolls, and its share of the window's height.
const CHANGE_MAX: f32 = 384.;
const CHANGE_SHARE: f32 = 0.4;

/// What stands under a change of `total` lines of which `shown` are drawn (flaw 48: one line).
/// `cut`: Athena does not hold all of it (a subagent's log leaves the middle of a long text out),
/// so how long it is is not known. None when all of it is drawn.
pub fn shown_of(shown: usize, total: usize, cut: bool) -> Option<String> {
    let lines = |n: usize| word(n, "line", "lines");
    match (cut, shown < total) {
        (true, true) => Some(format!("Showing the first {shown} {}", lines(shown))),
        (true, false) => Some(LEFT_OUT.into()),
        (false, true) => Some(format!("Showing {shown} of {total} {}", lines(total))),
        (false, false) => None,
    }
}

/// `words` without the backticks around code, and where that code is in what is left.
pub fn inline_code(words: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let mut shown = String::new();
    let mut code = Vec::new();
    let mut rest = words;
    while let Some(open) = rest.find('`') {
        let ticks = rest[open..].len() - rest[open..].trim_start_matches('`').len();
        let after = &rest[open + ticks..];
        let fence = &rest[open..open + ticks];
        match after.find(fence) {
            Some(close) if close > 0 => {
                shown.push_str(&rest[..open]);
                let start = shown.len();
                shown.push_str(&after[..close]);
                code.push(start..shown.len());
                rest = &after[close + ticks..];
            }
            // A backtick with no partner is only a character.
            _ => {
                shown.push_str(&rest[..open + ticks]);
                rest = after;
            }
        }
    }
    shown.push_str(rest);
    (shown, code)
}

/// The drawer's fill for an approval: the card's surface, tinted (t3code: warning at 8% over it).
fn approval_fill(palette: &Palette) -> Color {
    let surface = palette.surface_raised.over(palette.background);
    palette.warning.with_alpha(20).over(surface)
}

impl ComposerView {
    /// The drawer for the request the thread waits on, if there is one.
    pub(super) fn ask_panel(
        &self,
        palette: &Palette,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.awaits_diff.set(false);
        let (request, count, responding, edit) = {
            let model = self.model.read(cx);
            let request = model.current_ask()?.clone();
            let edit = match &request.ask {
                Ask::Approval(a) => match a.subject() {
                    Subject::Edit { tool, path } => {
                        let edit = model.pending_edit(&tool, &path, request.asker.as_ref(), cx);
                        self.awaits_diff.set(edit.is_none() && request.asker.is_some());
                        edit
                    }
                    Subject::Command(_) => None,
                },
                Ask::Clarify(_) | Ask::Models(_) => None,
            };
            (
                request.clone(),
                model.ask_count(),
                model.is_responding(&request.prompt_id),
                edit,
            )
        };
        let body = match &request.ask {
            Ask::Approval(a) => self.approval_body(a, &request, count, responding, edit, palette, cx),
            Ask::Clarify(q) => self.question_body(q, &request, count, responding, palette, cx),
            Ask::Models(tasks) => self.models_body(tasks, &request, count, responding, palette, cx),
        };
        let warn = matches!(request.ask, Ask::Approval(_));
        let id = match request.ask {
            Ask::Approval(_) => "approval-panel",
            Ask::Clarify(_) => "question-panel",
            Ask::Models(_) => "models-panel",
        };
        let view = cx.entity();
        // The card's surface, tinted for an approval.
        let surface = palette.surface_raised.over(palette.background);
        let (fill, edge) = if warn {
            (
                approval_fill(palette).hsla(),
                palette.warning.hsla().opacity(0.28),
            )
        } else {
            (
                surface.hsla(),
                palette
                    .foreground
                    .hsla()
                    .opacity(if dark { 0.05 } else { 0.08 }),
            )
        };
        let focus = self.ask_focus.clone();
        Some(
            div()
                .id("ask-panel")
                .w_full()
                .when(self.of_child, |d| d.flex().flex_col().min_h_0())
                .px(px(INSET))
                // Its bottom edge goes under the card, whose rounded top corners show it.
                .mb(px(-OVERLAP))
                .child(
                    div()
                        .id(id)
                        .key_context("AskPanel")
                        .track_focus(&focus)
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            let key = &event.keystroke;
                            if key.modifiers.control || key.modifiers.alt || key.modifiers.platform
                            {
                                return;
                            }
                            let name = key.key.clone();
                            // A held key (auto-repeat) never answers: an Enter held on one request
                            // must not allow the next one that appears under it (Tauri's
                            // `approval-keys.ts` rule). Arrows may repeat.
                            if event.is_held
                                && !matches!(
                                    name.as_str(),
                                    "up" | "down" | "left" | "right" | "tab"
                                )
                            {
                                cx.stop_propagation();
                                return;
                            }
                            let taken = view.update(cx, |this, cx| this.ask_key(&name, window, cx));
                            if taken {
                                cx.stop_propagation();
                            }
                        })
                        .flex()
                        .flex_col()
                        .w_full()
                        // In a low window it scrolls; the pane's card and its header stay.
                        .when(self.of_child, |d| d.min_h_0().overflow_y_scroll())
                        .pb(px(OVERLAP))
                        .rounded_t(radius::XL2)
                        .border_1()
                        .border_b_0()
                        .border_color(edge)
                        .bg(fill)
                        .text_color(palette.foreground.hsla())
                        .child(body)
                        .probe(),
                )
                .probe()
                .into_any_element(),
        )
    }

    pub(super) fn header(
        &self,
        id: &'static str,
        glyph: IconName,
        glyph_color: gpui_kit::Hsla,
        title: &str,
        count: usize,
        palette: &Palette,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(10.))
            .min_w_0()
            .child(
                div()
                    .flex_shrink_0()
                    .child(icon(glyph).with_size(KitSize::Size(px(16.))).text_color(glyph_color)),
            )
            .child(
                div()
                    .id("ask-title")
                    .min_w_0()
                    .text_size(text::SM.size())
                    .line_height(text::SM.line_height())
                    .weight_medium()
                    .child(SharedString::from(title.to_string()))
                    .probe(),
            )
            .child(div().flex_1())
            .when(count > 1, |row| {
                row.child(
                    div()
                        .id("ask-count")
                        .flex_shrink_0()
                        .text_size(text::XS.size())
                        .weight_medium()
                        // The foreground at 80%: muted text on the warning tint read too faint.
                        .text_color(palette.foreground.hsla().opacity(0.8))
                        .child(format!("1 of {count}"))
                        .probe(),
                )
            })
            .probe()
            .into_any_element()
    }

    /// Whose request it is, when a subagent asks: "Subagent 2 · its goal wants to run this".
    fn asker_line(&self, request: &Request, palette: &Palette) -> Option<AnyElement> {
        // In the subagent's own pane that is said already.
        let asker = request.asker.as_ref().filter(|_| !self.of_child)?;
        let (who, title, wants) = (asker.who(), asker.short_title(), request.wants());
        let whole = format!("{} {wants}", asker.label());
        Some(
            div()
                .id("ask-asker")
                .named(gpui_kit::Role::Label, whole)
                .flex()
                .items_center()
                .gap(px(4.))
                .mx(px(16.))
                .mt(px(4.))
                .min_w_0()
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.foreground.hsla().opacity(0.8))
                .child(
                    div().flex_shrink_0().child(
                        icon(IconName::Bot)
                            .with_size(KitSize::Size(px(14.)))
                            .text_color(palette.icon_muted.hsla()),
                    ),
                )
                .child(div().flex_shrink_0().weight_medium().child(who))
                .when(!title.is_empty(), |row| {
                    row.child(div().flex_shrink_0().child("\u{b7}"))
                        .child(div().min_w_0().truncate().child(title))
                })
                .child(div().flex_shrink_0().child(wants))
                .probe()
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn approval_body(
        &self,
        approval: &Approval,
        request: &Request,
        count: usize,
        responding: bool,
        edit: Option<PendingEdit>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mono = cx.theme().mono_font_family.clone();
        let fill = approval_fill(palette).hsla();
        let subject = approval.subject();
        let title = match &subject {
            Subject::Command(_) => "Command approval",
            Subject::Edit { .. } => "File change approval",
        };
        // What runs, exactly: hidden and control characters escaped, a note when there were any
        // or when a letter is not ASCII (a lookalike).
        let shown_text = match &subject {
            Subject::Command(command) => command.as_str(),
            Subject::Edit { path, .. } => path.as_str(),
        };
        let (_, escaped) = visible(shown_text);
        // The command, the diff and the reason can be selected and copied (CP8.6); Ctrl+C is the
        // panel's while a selection is here.
        // The same request may be on screen twice, each with a selection of its own.
        let place = if self.of_child { "ask-in-pane" } else { "ask" };
        let block = crate::select::Block::new(format!("{place}:{}", request.prompt_id))
            .home(Some(self.ask_focus.clone()))
            .build(cx);
        let warning = match (escaped, non_ascii(shown_text)) {
            (true, _) => Some("Holds hidden or control characters, shown as \\x.. and \\u{..} escapes"),
            (false, true) => Some("Holds characters outside ASCII: check for lookalike letters"),
            _ => None,
        };
        // Each part has its own menu (CP11.10): Copy and Copy all of that part.
        let detail: AnyElement = match &subject {
            Subject::Command(command) => {
                let words = visible(command).0;
                let shown = words.clone();
                crate::menu::copyable(
                    div()
                        .id("approval-command")
                        .mx(px(16.))
                        .mt(px(8.))
                        .max_h(px(self.tallest_command()))
                        .overflow_y_scroll()
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(radius::MD)
                        .bg(palette.code_background.hsla())
                        .text_color(palette.code_foreground.hsla())
                        .font_family(mono.clone())
                        .text_size(text::XS.size())
                        .line_height(px(20.))
                        .child(block.code("command", &shown)),
                    move |_| Some(words.clone()),
                )
                .probe()
                .into_any_element()
            }
            Subject::Edit { tool, path } => {
                let cut = edit.as_ref().is_some_and(|edit| edit.cut);
                let diff = edit.as_ref().and_then(|edit| match &edit.card.detail {
                    crate::thread::tools::Detail::Edit { diff, from_args, .. } => {
                        Some((diff.clone(), *from_args))
                    }
                    _ => None,
                });
                let shown_path = visible(path).0;
                let whole_path = shown_path.clone();
                div()
                    .id("approval-edit")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mx(px(16.))
                    .mt(px(8.))
                    // The path is cut in the middle, so it cannot be selected: its menu copies it whole.
                    .child(crate::menu::copyable(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .text_size(text::XS.size())
                            .text_color(palette.muted_foreground.hsla())
                            .child(
                                div().flex_shrink_0().child(
                                    icon(IconName::FilePen)
                                        .with_size(KitSize::Size(px(14.)))
                                        .text_color(palette.icon_muted.hsla()),
                                ),
                            )
                            .child(div().flex_shrink_0().child(match tool.as_str() {
                                "patch" => "Edit",
                                _ => "Write",
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .text_color(palette.foreground.hsla())
                                    .child(MiddleTruncate::new("approval-path", shown_path)),
                            ),
                        move |_| Some(whole_path.clone()),
                    ))
                    .when(diff.is_none(), |col| {
                        col.child(
                            div()
                                .id("approval-no-diff")
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(NO_DIFF)
                                .probe(),
                        )
                    })
                    .when_some(diff, |col, (diff, from_args)| {
                        let whole = diff.clone();
                        let opened = self.nav.change_lines > 0;
                        // A hunk's header is not a line of the change.
                        let of_the_file = |line: &&Line| line.kind != Kind::Hunk;
                        let total = diff.lines.iter().filter(of_the_file).count();
                        let drawn = diff.lines.len().min(self.nav.change_lines.max(DIFF_LINES));
                        let more = drawn < diff.lines.len();
                        let part = Diff {
                            lines: diff.lines[..drawn].to_vec(),
                            ..Diff::default()
                        };
                        let shown = part.lines.iter().filter(of_the_file).count();
                        let count = shown_of(shown, total, cut).or_else(|| {
                            from_args.then(|| "The lines around the change are not shown.".into())
                        });
                        let toggle = (diff.lines.len() > DIFF_LINES).then(|| {
                            let label = match (opened, more, cut) {
                                (true, false, _) => "Show less",
                                (false, _, false) => OPEN_WHOLE,
                                _ => "Show more",
                            };
                            let view = cx.entity();
                            Button::new("approval-diff-whole", label)
                                .variant(Variant::GhostMuted)
                                .size(Size::Xs)
                                .on_click(move |_, _, cx| {
                                    view.update(cx, |this, cx| {
                                        match opened && !more {
                                            true => {
                                                this.nav.change_lines = 0;
                                                // Folded, it shows its beginning again.
                                                crate::design::scroll::reveal(
                                                    &this.change_scroll,
                                                    0,
                                                    0,
                                                );
                                            }
                                            false => this.nav.change_lines += CHANGE_STEP,
                                        }
                                        cx.notify();
                                    })
                                })
                        });
                        let tallest = match opened {
                            true => CHANGE_MAX
                                .min(self.window_height * CHANGE_SHARE)
                                .max(self.tallest_command()),
                            false => self.tallest_command(),
                        };
                        col.child(
                            // The border is the outer box's: a line that scrolls would be drawn
                            // over one of its own.
                            div()
                                .relative()
                                .rounded(radius::MD)
                                .border_1()
                                .border_color(palette.border.hsla())
                                .child(
                            crate::menu::copyable(
                                div()
                                    .id("approval-diff")
                                    .rounded(radius::MD - px(1.))
                                    .max_h(px(tallest - 2.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.change_scroll)
                                    .text_size(text::XS.size())
                                    .child(diff_lines_asked(
                                        "approval-diff-lines".into(),
                                        &block,
                                        &part,
                                        palette,
                                        &mono,
                                    )),
                                move |_| Some(whole.plain()),
                            )
                            .probe(),
                                )
                                // Where it goes on past the box, it fades.
                                .child(crate::design::scroll::edges(
                                    &self.change_scroll,
                                    fill,
                                    radius::MD - px(1.),
                                )),
                        )
                        .when(count.is_some() || toggle.is_some(), |col| {
                            col.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_x(px(8.))
                                    .text_size(text::XS.size())
                                    .line_height(text::XS.line_height())
                                    .text_color(palette.muted_foreground.hsla())
                                    .when_some(count, |row, words| {
                                        row.child(
                                            div()
                                                .id("approval-diff-count")
                                                .min_w_0()
                                                // Allowing what is not all known is warned of.
                                                .when(cut, |d| {
                                                    d.text_color(
                                                        palette.warning_foreground.hsla(),
                                                    )
                                                })
                                                .child(words.clone())
                                                .probe_text(words),
                                        )
                                    })
                                    .when_some(toggle, |row, toggle| {
                                        row.child(div().ml_auto().child(toggle))
                                    }),
                            )
                        })
                    })
                    .probe()
                    .into_any_element()
            }
        };
        // What the user reads (CP10.5): what the agent says the command does, why it was stopped,
        // both short, and the rest behind "Details" (`athena_tools::approval_text`).
        let explanation = approval.explanation();
        let line = |id: &'static str, label: &'static str, key: &'static str, top: f32, words: &str| {
            let (shown, code) = inline_code(&visible(words).0);
            let marked = code.into_iter().map(|range| {
                let style = HighlightStyle {
                    background_color: Some(palette.code_background.hsla()),
                    color: Some(palette.code_foreground.hsla()),
                    ..HighlightStyle::default()
                };
                (crate::select::unbroken_range(&shown, range), style)
            });
            let marked: Vec<_> = marked.collect();
            let whole = shown.clone();
            let row = div()
                .id(id)
                .mx(px(16.))
                .mt(px(top))
                .flex()
                .items_start()
                .gap(px(4.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(div().flex_shrink_0().child(label))
                .child(div().min_w_0().child(block.code(key, &shown).highlights(marked)));
            crate::menu::copyable(row, move |_| Some(whole.clone())).probe()
        };
        let note = explanation
            .note
            .as_deref()
            .map(|words| line("approval-note", "Agent says:", "note", 6., words));
        // 6 px under whatever is above, as the reason always was; 2 px under a note.
        let reason_top = if note.is_some() { 2. } else { 6. };
        let reason = line("approval-reason", "Flagged:", "reason", reason_top, &explanation.reason);
        let details = explanation.details.as_deref().map(|words| {
            let open = self.nav.details_open;
            let view = cx.entity();
            let toggle = details_toggle("approval-details-toggle", open, palette)
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        this.nav.details_open = !this.nav.details_open;
                        cx.notify();
                    })
                })
                .probe();
            let body = open.then(|| {
                let shown = visible(words).0;
                let whole = shown.clone();
                let details = div()
                    .id("approval-details")
                    .mx(px(16.))
                    .mt(px(2.))
                    .max_h(px(DETAILS_MAX))
                    .overflow_y_scroll()
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.muted_foreground.hsla())
                    .child(block.code("details", &shown));
                crate::menu::copyable(details, move |_| Some(whole.clone())).probe()
            });
            div()
                .flex()
                .flex_col()
                .child(div().mx(px(16.)).mt(px(2.)).flex().child(toggle))
                .children(body)
        });
        let warning = warning.map(|words| {
            div()
                .id("approval-warning")
                .mx(px(16.))
                .mt(px(4.))
                .flex()
                .items_start()
                .gap(px(4.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.warning_foreground.hsla())
                .child(
                    div().flex_shrink_0().pt(px(2.)).child(
                        icon(IconName::OctagonAlert)
                            .with_size(KitSize::Size(px(12.)))
                            .text_color(palette.warning_foreground.hsla()),
                    ),
                )
                .child(div().min_w_0().child(words))
                .probe()
        });

        // The buttons: Deny at the left, the rest as the core offers them, the primary last.
        let prompt = request.prompt_id.clone();
        let highlighted = self.nav.highlight.and_then(|i| approval.choices.get(i)).copied();
        let button = |choice: Choice, cx: &mut Context<Self>| -> AnyElement {
            let view = cx.entity();
            let id = prompt.clone();
            let (variant, hint): (Variant, String) = match choice {
                Choice::Once => (Variant::Default, "\u{21b5}".into()),
                Choice::Deny => (Variant::GhostMuted, "Esc".into()),
                Choice::Session => (Variant::Outline, "2".into()),
                Choice::Always => (Variant::Outline, "3".into()),
            };
            let number = approval
                .choices
                .iter()
                .position(|c| *c == choice)
                .map_or(0, |i| i + 1);
            Button::new(ElementId::Name(format!("approval-{}", choice.id()).into()), choice.label())
                .variant(variant)
                .size(Size::Sm)
                .when(!self.of_child, |button| button.hint(hint))
                .selected(highlighted == Some(choice) && choice != Choice::Once)
                .disabled(responding)
                .tooltip(format!("{}  ({number})", choice.hint()))
                .on_click(move |_, window, cx| {
                    let (view, id) = (view.clone(), id.clone());
                    view.update(cx, |this, cx| this.pick_approval(&id, choice, window, cx))
                })
                .into_any_element()
        };
        // Two pairs that never split: Deny with "for this session", "Always" with the primary.
        // A narrow card puts the second pair under the first, both right-aligned, so the primary
        // stays the bottom-right button (review, CP5.3: one ragged wrap of four read out of order).
        let pair = |id: &'static str, of: [Choice; 2], cx: &mut Context<Self>| -> Option<AnyElement> {
            let buttons: Vec<AnyElement> = of
                .into_iter()
                .filter(|c| approval.choices.contains(c))
                .map(|c| button(c, cx))
                .collect();
            (!buttons.is_empty()).then(|| {
                div()
                    .id(id)
                    .flex()
                    .flex_shrink_0()
                    // A card narrower than a pair (the panel at its narrowest) puts its buttons
                    // one under the other; unwrapped, "Deny" went out over the card's edge.
                    .max_w_full()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap(px(6.))
                    .children(buttons)
                    .into_any_element()
            })
        };
        let actions: AnyElement = if self.nav.confirm_always {
            self.confirm_always_row(approval, &request.prompt_id, responding, palette, cx)
        } else {
            let first = pair("approval-pair-deny", [Choice::Deny, Choice::Session], cx);
            let second = pair("approval-pair-allow", [Choice::Always, Choice::Once], cx);
            div()
                .id("approval-actions")
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(6.))
                // They end where what is above them does; the pane has less to give (at its
                // narrowest, "Always allow" fits beside "Allow once" with 8 px).
                .px(px(if self.of_child { 8. } else { 16. }))
                .pt(px(10.))
                .pb(px(8.))
                .children(first)
                .children(second)
                .probe()
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(self.header(
                "approval-header",
                IconName::ShieldAlert,
                palette.warning_foreground.hsla(),
                title,
                count,
                palette,
            ))
            .children(self.asker_line(request, palette))
            .child(detail)
            .children(warning)
            .children(note)
            .child(reason)
            .children(details)
            .child(actions)
            .into_any_element()
    }

    /// "Always allow" asks before it persists (the Tauri page's confirm dialog, its words): the
    /// runtime adds the flagged kind of command (the reason, not this one command line) to the
    /// permanent allowlist, for every thread from now on.
    fn confirm_always_row(
        &self,
        approval: &Approval,
        prompt_id: &str,
        responding: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (back_view, yes_view) = (cx.entity(), cx.entity());
        let (back_id, yes_id) = (prompt_id.to_string(), prompt_id.to_string());
        div()
            .id("approval-confirm")
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(10.))
            .pb(px(8.))
            .child(
                div()
                    .id("approval-confirm-text")
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.foreground.hsla())
                    .child(SharedString::from(always_words(&approval.reason)))
                    .probe(),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        Button::new("approval-confirm-cancel", "Cancel")
                            .variant(Variant::GhostMuted)
                            .size(Size::Sm)
                            .hint("Esc")
                            .disabled(responding)
                            .on_click(move |_, _, cx| {
                                let _ = &back_id;
                                back_view.update(cx, |this, cx| {
                                    this.nav.confirm_always = false;
                                    cx.notify();
                                })
                            }),
                    )
                    .child(
                        // Settings ▸ Sandbox takes it back: not red.
                        Button::new("approval-confirm-always", "Always allow")
                            .variant(Variant::Default)
                            .size(Size::Sm)
                            .hint("\u{21b5}")
                            .disabled(responding)
                            .on_click(move |_, window, cx| {
                                let id = yes_id.clone();
                                yes_view.update(cx, |this, cx| {
                                    if this.takes(&id, cx) {
                                        this.answer_request(
                                            &id,
                                            Answer::Approval(Choice::Always),
                                            window,
                                            cx,
                                        )
                                    }
                                })
                            }),
                    ),
            )
            .probe()
            .into_any_element()
    }

    /// Takes an approval's choice as a click on its button would (the stories).
    pub fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_ask(window, cx);
        if let Some(id) = self.ask_for.clone() {
            self.pick_approval(&id, choice, window, cx);
        }
    }

    /// Opens an approval's details as a click on "Details" would (the stories).
    pub fn open_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_ask(window, cx);
        self.nav.details_open = true;
        cx.notify();
    }

    /// Opens a long change as a click on "Open whole change" would (the stories).
    pub fn open_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_ask(window, cx);
        self.nav.change_lines = CHANGE_STEP;
        cx.notify();
    }

    /// A click on one of an approval's buttons: "Always allow" asks first.
    fn pick_approval(
        &mut self,
        prompt_id: &str,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.takes(prompt_id, cx) {
            return;
        }
        match self.nav.pick(choice) {
            Reaction::Answer(answer) => self.answer_request(prompt_id, answer, window, cx),
            _ => cx.notify(),
        }
    }

    fn question_body(
        &self,
        question: &Question,
        request: &Request,
        count: usize,
        responding: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = question.choices.len();
        let rows: Vec<AnyElement> = question
            .choices
            .iter()
            .enumerate()
            .map(|(ix, label)| {
                let view = cx.entity();
                let picked = self.nav.picked.contains(&ix);
                let highlighted = self.nav.highlight == Some(ix);
                let multi = question.multi_select;
                let text_value = label.clone();
                let id = request.prompt_id.clone();
                let mark = if multi {
                    checkbox(picked, palette)
                } else {
                    radio(picked, palette)
                };
                div()
                    .id(ElementId::Name(format!("ask-choice-{ix}").into()))
                    .named(
                        if multi { gpui_kit::Role::CheckBox } else { gpui_kit::Role::RadioButton },
                        label.clone(),
                    )
                    .aria_toggled(picked.into())
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .flex_shrink_0()
                    .mx(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(radius::MD)
                    .when(!responding, |d| d.cursor_pointer())
                    .text_color(if picked || highlighted {
                        palette.foreground.hsla()
                    } else {
                        palette.foreground.hsla().opacity(0.7)
                    })
                    .when(highlighted, |d| d.bg(palette.muted.hsla().opacity(0.3)))
                    .when(!responding, |d| {
                        d.hover(|s| s.bg(palette.muted.hsla().opacity(0.3)))
                    })
                    .on_click(move |_, window, cx| {
                        if responding {
                            return;
                        }
                        let (view, id, text_value) = (view.clone(), id.clone(), text_value.clone());
                        view.update(cx, |this, cx| {
                            this.pick_choice(&id, ix, &text_value, window, cx)
                        })
                    })
                    .child(div().flex().h(px(20.)).items_center().flex_shrink_0().child(mark))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .weight_medium()
                            .child(SharedString::from(label.clone())),
                    )
                    .when(ix < 9, |d| {
                        d.child(
                            div()
                                .flex()
                                .h(px(20.))
                                .items_center()
                                .flex_shrink_0()
                                .child(crate::design::Kbd::new((ix + 1).to_string())),
                        )
                    })
                    .probe()
                    .into_any_element()
            })
            .collect();

        let view = cx.entity();
        let id = request.prompt_id.clone();
        let multi = question.multi_select;
        let picked_any = !self.nav.picked.is_empty();
        let sendable_now = !responding
            && (picked_any || !self.answer_input.read(cx).value().trim().is_empty());
        let (skip_view, send_view, skip_id, send_id) =
            (view.clone(), view, id.clone(), id.clone());
        let answer = div()
            .id("ask-field")
            .flex_shrink_0()
            .mx(px(16.))
            .mt(px(4.))
            // The input has a padding of its own.
            .rounded(radius::MD)
            .border_1()
            .border_color(if self.nav.highlight == Some(choices) {
                palette.ring.hsla()
            } else {
                palette.input.hsla()
            })
            .text_size(text::SM.size())
            .text_color(palette.foreground.hsla())
            // Escape in the field hands the keyboard back to the panel (a second one skips).
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                window.focus(&this.ask_focus, cx);
                cx.stop_propagation();
            }))
            .field_menu(&self.answer_input)
            .child(Textarea::new(&self.answer_input)
                .aria_label("Your answer")
                .appearance(false)
                .bordered(false))
            .probe();
        let actions = div()
            .id("ask-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .px(px(16.))
            .pt(px(10.))
            .pb(px(8.))
            .child(
                Button::new("ask-skip", "Skip")
                    .variant(Variant::GhostMuted)
                    .size(Size::Sm)
                    .hint("Esc")
                    .disabled(responding)
                    .tooltip("Skip the question")
                    .on_click(move |_, window, cx| {
                        let (view, id) = (skip_view.clone(), skip_id.clone());
                        view.update(cx, |this, cx| {
                            if this.takes(&id, cx) {
                                this.answer_request(&id, Answer::Text(String::new()), window, cx)
                            }
                        })
                    }),
            )
            .child(
                Button::new("ask-send", "Send")
                    .variant(Variant::Default)
                    .size(Size::Sm)
                    .hint("\u{21b5}")
                    .disabled(!sendable_now)
                    .tooltip(if multi {
                        "Send answer"
                    } else {
                        "Send answer"
                    })
                    .on_click(move |_, window, cx| {
                        let (view, id) = (send_view.clone(), send_id.clone());
                        view.update(cx, |this, cx| this.send_field(&id, window, cx))
                    }),
            )
            .probe();

        div()
            .flex()
            .flex_col()
            .w_full()
            // In a low pane the question and its choices scroll: the field and Send stay in
            // sight (CP12.14).
            .when(self.of_child, |d| d.min_h_0())
            .child(self.header(
                "question-header",
                IconName::MessageCircleQuestionMark,
                palette.muted_foreground.hsla(),
                "Question",
                count,
                palette,
            ))
            .children(self.asker_line(request, palette))
            .child(
                div()
                    .id("ask-body")
                    .flex()
                    .flex_col()
                    .when(self.of_child, |d| d.min_h(px(LEAST_QUESTION)))
                    .max_h(px(self.tallest_question()))
                    .overflow_y_scroll()
                    // Its children: the question and a row for each choice
                    // (`Self::ask_key` keeps the highlighted one in sight).
                    .track_scroll(&self.question_scroll)
                    .child(
                        div()
                            .id("ask-question")
                            .flex_shrink_0()
                            .mx(px(16.))
                            .mt(px(6.))
                            .mb(px(4.))
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .text_color(palette.foreground.hsla().opacity(0.85))
                            .child(SharedString::from(question.text.clone()))
                            .probe(),
                    )
                    .children(rows)
                    .probe(),
            )
            // Not in what scrolls: the field is whole at every height.
            .child(answer)
            .child(actions)
            .into_any_element()
    }

    // --- keys and clicks ----------------------------------------------------------------------

    /// Whether the request on screen appeared less than [`KEY_GUARD`] ago.
    fn fresh(&self, cx: &Context<Self>) -> bool {
        self.ask_shown_at.is_some_and(|at| {
            cx.background_executor().now().saturating_duration_since(at) < KEY_GUARD
        })
    }

    /// Whether a click (or Enter in the field) drawn for `prompt_id` is an answer to it: it is the
    /// request on screen, and did not just take another one's place under the pointer (the second
    /// click of a double click would answer another subagent's request).
    pub(super) fn takes(&self, prompt_id: &str, cx: &Context<Self>) -> bool {
        self.ask_for.as_deref() == Some(prompt_id) && !(self.ask_replaced && self.fresh(cx))
    }

    /// A key pressed with the panel focused. True when it was the panel's.
    pub(super) fn ask_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(request) = self.model.read(cx).current_ask().cloned() else {
            return false;
        };
        // The highlight and the picks are of the request on screen; another is not drawn yet.
        if self.ask_for.as_ref() != Some(&request.prompt_id) {
            self.sync_ask(window, cx);
        }
        if self.model.read(cx).is_responding(&request.prompt_id) {
            // A key while the answer is on its way is the panel's too, and does nothing.
            return matches!(key, "enter" | "escape");
        }
        if let Some(taken) = self.child_menu_key(key, window, cx) {
            return taken;
        }
        let typed = self.answer_input.read(cx).value().to_string();
        // A key pressed in the first moments of a request was meant for something else (the user
        // was typing when it appeared): it is the panel's, and answers nothing.
        // Who goes on typing (an answer whose subagent was stopped under it) starts the wait anew.
        if self.fresh(cx) {
            self.ask_shown_at = Some(cx.background_executor().now());
            return matches!(key, "enter" | "escape" | "space")
                || super::ask::digit_index(key).is_some();
        }
        let reaction = self.nav.key(&request.ask, key, &typed);
        match reaction {
            Reaction::Ignored => false,
            Reaction::Moved => {
                if matches!(request.ask, Ask::Models(_)) {
                    self.keep_picks(cx);
                    self.models_scroll.scroll_to_item(self.nav.row);
                }
                if let (Ask::Clarify(q), Some(row)) = (&request.ask, self.nav.highlight) {
                    self.question_scroll.scroll_to_item((1 + row).min(q.choices.len()));
                }
                cx.notify();
                true
            }
            Reaction::FocusField => {
                self.answer_input
                    .update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
                true
            }
            Reaction::Open(row, cell) => {
                self.toggle_menu(super::models::menu_of(row, cell), window, cx);
                true
            }
            Reaction::Answer(answer) => {
                self.answer_request(&request.prompt_id, answer, window, cx);
                true
            }
        }
    }

    /// Puts `text` in the question's free-text field (the stories and the tests).
    pub fn set_answer_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The request must be the one on screen first (a new one clears the field).
        self.sync_ask(window, cx);
        self.answer_input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    /// Escape in the composer's own input while a request waits and nothing is typed: the same as
    /// Escape in the panel (deny, or skip the question). True when it was taken.
    pub(super) fn escape_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let idle = self.text(cx).trim().is_empty() && self.menu.is_none();
        idle && self.model.read(cx).current_ask().is_some() && self.ask_key("escape", window, cx)
    }

    /// Answers a request (a click, a key): the model sends it once; the panel closes when the
    /// core has taken it.
    pub(super) fn answer_request(
        &mut self,
        prompt_id: &str,
        answer: Answer,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_answered = Some(prompt_id.to_string());
        self.model
            .update(cx, |m, cx| m.answer(prompt_id, answer, cx));
    }

    /// A click on a choice row: a single-select answers with it, a multi-select toggles it.
    fn pick_choice(
        &mut self,
        prompt_id: &str,
        ix: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.takes(prompt_id, cx) {
            return;
        }
        let multi = matches!(
            self.model.read(cx).current_ask().map(|r| &r.ask),
            Some(Ask::Clarify(q)) if q.multi_select
        );
        self.nav.highlight = Some(ix);
        if multi {
            if let Some(at) = self.nav.picked.iter().position(|p| *p == ix) {
                self.nav.picked.remove(at);
            } else {
                self.nav.picked.push(ix);
            }
            cx.notify();
        } else {
            self.answer_request(prompt_id, Answer::Text(text.to_string()), window, cx);
        }
    }

    /// The Send button, or Enter in the answer field: the typed text, else the picked choices.
    pub(super) fn send_field(&mut self, prompt_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes(prompt_id, cx) {
            return;
        }
        let Some(Ask::Clarify(question)) = self.model.read(cx).current_ask().map(|r| r.ask.clone())
        else {
            return;
        };
        let typed = self.answer_input.read(cx).value().to_string();
        let picked = self.nav.picked_texts(&question);
        let answer = super::ask::clarify_answer(&typed, &picked);
        if answer.is_empty() {
            return;
        }
        self.answer_request(prompt_id, Answer::Text(answer), window, cx);
    }

    /// A new request is on screen (or the last one closed): the keyboard state starts over and,
    /// unless the user is typing a message, the panel takes the keyboard.
    pub(super) fn sync_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.model.read(cx).current_ask().cloned();
        let id = current.as_ref().map(|r| r.prompt_id.clone());
        if id == self.ask_for {
            return;
        }
        let had_one = self.ask_for.is_some();
        let now = cx.background_executor().now();
        // The user was writing an answer and its request went away unanswered (its subagent was
        // stopped): what they type next is not the next request's answer.
        let cut_off = had_one
            && self.ask_for != self.ask_answered
            && !self.answer_input.read(cx).value().trim().is_empty();
        // Also when the panel was gone for a moment between the two.
        self.ask_replaced = had_one
            || self
                .ask_closed_at
                .is_some_and(|at| now.saturating_duration_since(at) < KEY_GUARD);
        self.ask_closed_at = (had_one && id.is_none()).then_some(now);
        self.ask_shown_at = id.as_ref().map(|_| now);
        self.ask_for = id;
        self.nav = current.as_ref().map(|r| Nav::start(&r.ask)).unwrap_or_default();
        crate::design::scroll::reveal(&self.question_scroll, 0, 0);
        crate::design::scroll::reveal(&self.change_scroll, 0, 0);
        // A menu of the panel before goes with it; its search box may have the keyboard.
        if self.menu.is_some_and(super::view::Menu::of_child) {
            self.close_menu(window, cx);
        }
        self.answer_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        // What the input and the field say.
        let field = match current.as_ref().map(|r| &r.ask) {
            Some(Ask::Clarify(q)) if q.choices.is_empty() => FIELD_ONLY,
            _ if self.of_child => FIELD_HINT_SHORT,
            _ => FIELD_HINT,
        };
        let input_hint = match (self.of_child, current.is_some()) {
            (false, true) => ASKED_HINT,
            (false, false) => super::view::PLACEHOLDER,
            (true, true) => super::child::REDIRECT_HINT,
            (true, false) => super::child::PLACEHOLDER,
        };
        self.answer_input
            .update(cx, |input, cx| input.set_placeholder(field, window, cx));
        self.input_hint = input_hint;
        match current {
            Some(request) => {
                // Not while the user types a message: a click or Tab gets there. Nor from
                // anywhere but the composer (the sidebar's search, the palette, a dialog): the
                // keyboard is taken only from the composer's own empty input, from the panel of
                // the request before, or when nothing has it.
                let typing = !self.text(cx).trim().is_empty() || self.menu.is_some();
                let input_has_it = self.input.read(cx).focus_handle(cx).is_focused(window);
                let ours = input_has_it
                    || self.ask_focus.contains_focused(window, cx)
                    || self.answer_input.read(cx).focus_handle(cx).is_focused(window)
                    // The thread's composer is where the keyboard is when nothing else has it.
                    || (!self.of_child && window.focused(cx).is_none());
                if !typing && ours {
                    match &request.ask {
                        Ask::Clarify(q) if q.choices.is_empty() && !cut_off => self
                            .answer_input
                            .update(cx, |input, cx| input.focus(window, cx)),
                        _ => window.focus(&self.ask_focus, cx),
                    }
                }
            }
            None => {
                // The panel that had the keyboard is gone: the input has it back.
                if had_one && self.ask_focus.contains_focused(window, cx) {
                    self.focus_input(window, cx);
                }
            }
        }
        cx.notify();
    }
}

/// What the "Always allow" confirmation says (the Tauri page's `alwaysDescription`, our store's
/// place: the runtime keeps the allowlist in the data folder; Settings lists it, Phase 7).
pub fn always_words(reason: &str) -> String {
    format!(
        "Always allow commands flagged \"{}\"? This adds the pattern to your permanent \
         allowlist: Athena won't ask again for commands like this, in this thread or any \
         other, until you remove it.",
        super::ask::one_line(&visible(&Approval::reason_line(reason)).0, 120)
    )
}

/// A radio mark (t3code's `OptionRadio`): a ring, filled with a dot when picked.
fn radio(checked: bool, palette: &Palette) -> AnyElement {
    div()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(palette.foreground.hsla().opacity(0.55))
        .when(checked, |d| {
            d.bg(palette.primary.hsla()).child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(palette.primary_foreground.hsla()),
            )
        })
        .into_any_element()
}

/// A checkbox mark: a rounded square, filled with a check when picked (also the rows of
/// Settings ▸ Import threads).
pub(crate) fn checkbox(checked: bool, palette: &Palette) -> AnyElement {
    checkbox_mark(checked.then_some(IconName::Check), palette)
}

/// A checkbox over others of which only some are picked: filled, with a dash.
pub(crate) fn checkbox_mixed(palette: &Palette) -> AnyElement {
    checkbox_mark(Some(IconName::Minus), palette)
}

fn checkbox_mark(mark: Option<IconName>, palette: &Palette) -> AnyElement {
    div()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .border_1()
        .border_color(palette.foreground.hsla().opacity(0.55))
        .when_some(mark, |d, mark| {
            d.bg(palette.primary.hsla()).child(
                icon(mark)
                    .with_size(KitSize::Size(px(12.)))
                    .text_color(palette.primary_foreground.hsla()),
            )
        })
        .into_any_element()
}
