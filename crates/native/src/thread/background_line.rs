//! The row that says the agent was told of a background job's end (CP11.25): "Background task
//! finished: `cargo build`", one line with the job's icon on the conversation's edge. A click goes
//! to where the job is ([`JobCard::show`]): the command's card, or the subagent in the right panel
//! (CP12.1). What it came to is there, and what the agent makes of it is in its reply. The sentence
//! itself is the core's, for the exports too (`athena_core::transcript::background_line`).
//!
//! t3code: `apps/web/src/components/chat/WorkLog.tsx` (a one-line row of the timeline: icon, muted
//! words, the rest truncated), as the "Skill loaded" line is. That the row leads to a card is ours.

use athena_core::transcript::background_words;
use athena_tools::background_results::{FinishedJob, JobEnd, JobKind};
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels,
    Role, StatefulInteractiveElement as _, Styled as _, assets::IconName,
    component::ActiveTheme as _, div, font, prelude::FluentBuilder as _, px,
};

use super::cards::sized;
use super::edge::{self, ICON_BOX, ICON_GAP};
use super::model::{JobCard, ThreadModel};
use crate::design::{a11y::AccessibleExt as _, tokens::text};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// How far down a command in the smaller code font goes to stand on the baseline of the words
/// before it: GPUI centres each text in the line by its own height, and aligns boxes, not text.
fn onto_baseline(cx: &App) -> Pixels {
    let (theme, fonts) = (cx.theme(), cx.text_system());
    let baseline = |family: &gpui_kit::SharedString, size| {
        let id = fonts.resolve_font(&font(family.clone()));
        fonts.baseline_offset(id, size, text::SM.line_height())
    };
    baseline(&theme.font_family, text::SM.size())
        - baseline(&theme.mono_font_family, text::XS.size())
}

/// The row `row_key` for `job`.
pub fn background_line(
    model: &Entity<ThreadModel>,
    row_key: u64,
    job: &FinishedJob,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row_key as usize;
    let muted = palette.muted_foreground.hsla();
    let failed = job.end == JobEnd::Failed;
    let words = background_words(job.end);
    let mono = cx.theme().mono_font_family.clone();
    let process = job.kind == JobKind::Process;
    let (jump, copy) = (model.clone(), model.clone());
    let head = div()
        .id(("job-line", key))
        .flex()
        .items_center()
        .min_h(px(24.))
        .map(edge::bleed)
        .rounded(px(6.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .text_color(muted)
        // A command that a script started has no card to go to.
        .when_some(JobCard::of(job), |d, card| {
            let place = if process { "thread" } else { "right panel" };
            d.control(
                Role::Button,
                format!("{words}: {}. Show it in the {place}", job.name),
                palette.ring.hsla(),
            )
            .cursor_pointer()
            .hover(|s| s.bg(palette.accent.hsla()))
            .on_click(move |_, window, cx| card.show(&jump, window, cx))
        })
        .child(
            div()
                .id(("job-icon", key))
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_color(match failed {
                    true => palette.destructive_foreground.hsla(),
                    false => palette.icon_muted.hsla(),
                })
                .child(sized(
                    match process {
                        true => IconName::SquareTerminal,
                        false => IconName::Bot,
                    },
                    16.,
                ))
                .probe(),
        )
        .child(
            div()
                .id(("job-words", key))
                .flex_shrink_0()
                .mr(px(6.))
                .child(format!("{words}:"))
                .probe(),
        )
        .child(
            div()
                .id(("job-name", key))
                .min_w_0()
                .truncate()
                .text_color(palette.secondary_label.hsla())
                .when(process, |d| {
                    d.relative()
                        .top(onto_baseline(cx))
                        .font_family(mono)
                        .text_size(text::XS.size())
                })
                .child(job.name.clone())
                .probe_text(job.name.clone()),
        )
        .probe();
    crate::menu::copyable(head, move |cx| copy.read(cx).copy_text(row_key, cx)).into_any_element()
}
