//! The work log's rows, drawn: a run of tool calls ([`work_row`]: the call's card when there is
//! one, else a header "Worked for 1m 12s 8 steps" that opens the list), one card per call
//! ([`entry_view`]: command, file edit, read, search, web, delegate, memory and skill write,
//! generic), and the turn's footer ([`footer_row`]: changed files as a tree, then `turn_actions`).
//!
//! Costs: a card draws what its model holds. Output is parsed when it arrives (`tools::Output`),
//! never here; only the lines of an output that are on screen are built, whatever its length (a
//! running command's `uniform_list`, a finished one's [`Rows`]); a diff shows its first 60 lines; an
//! opened group draws its last 150 calls. Nothing here reads the core: clicks call the thread
//! model, and "open the diff" / "open the screen" are actions the workspace answers.
//!
//! **Long output** (CP12.12): a finished output of more than [`blocks::FOLD_LINES`] lines is
//! folded ("Show all 214 lines"; a command's to its end) and, unfolded, scrolls with the
//! conversation. A switch beside Copy wraps long lines ([`blocks`]); the addresses a command
//! printed can be clicked ([`links`]).
//!
//! **Live output** (CP10.3): a running command's card (`terminal`, `run_script`) opens by itself on
//! its output, the last [`LIVE_LINES`] lines and then a scroll inside; the list follows the end
//! until the user wheels up in it (`ToolEntry::pinned`), and the card closes to the usual one when
//! the call ends unless the user opened it (`ToolEntry::shown_open`). The user can close it while
//! it runs.
//!
//! **Background commands** (CP11.24): the card of a command started in the background goes on
//! after its call, with a spinner, "Running in background" and its time, and ends on its exit code,
//! "Stopped" or "Ended when Athena closed". It stays one line until it is clicked (v0.5.16); open,
//! it has the live output and Stop. A folded group keeps it on screen as it does a running call.
//!
//! **Selecting** (CP8.6): what an opened card shows can be selected and copied (`crate::select`:
//! one block per card body; the heads are the open/close buttons and are not selectable). While a
//! selection is in a running output the lines it was made in are held, and the card says so. A
//! right-click on a body offers Copy (the selection, else all of it) and Copy all
//! ([`crate::menu::copyable`], CP11.10).
//!
//! t3code: `apps/web/src/components/chat/WorkLog.tsx` (the row: a 24 px line, a 16 px icon in a
//! 24 px box, `text-sm` in `--secondary-label`, a 12 px chevron, `ms-7` details; here the icon's
//! box is 16 px and what is under a row is nested by [`super::edge::NEST`], CP11.10),
//! `TimelineWorkGroupRows.tsx` (the group header), `TimelineWorkEntryRow.tsx`, `CommandBlock.tsx`
//! (`$ command`), `CommandOutputPanel.tsx` (the output, ANSI colours),
//! `ChangedFilesTree.tsx` + `DiffStatLabel.tsx` (the footer's card, `+N -M`). References:
//! `app-thread-dark.png` (the thread's tool rows), `sidebar-diff-content.png` (the diff's colours),
//! `app-terminal-open.png` (output colours). The cards and the footer were not in a screenshot:
//! they follow the source (docs/native-ui/reference/t3code/README.md).

use athena_core::words::plural;
use crate::design::tokens::TextWeight as _;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, ElementId, Entity, FontStyle, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, ScrollEvent, ScrollHandle,
    ScrollStrategy, Window,
    SharedString,
    StatefulInteractiveElement as _, Styled as _, UnderlineStyle,
    UniformListScrollHandle,
    assets::IconName,
    component::{ActiveTheme as _, Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::ansi;
use super::blocks::{self, Rows};
use super::data::duration_label;
use super::diff::{Diff, Kind as DiffKind, compact_count};
use super::edge::{self, ICON_BOX, ICON_GAP, NEST};
use super::links;
use super::model::{Row, SUBAGENT_ROW, ThreadModel};
use super::tools::{
    Detail, LIVE_LINES, Node, Output, Screen, Status, ToolCard, ToolKind, command_text,
    shown_folder,
};
use super::work::{Footer, ToolEntry, WorkGroup};
use super::{OpenDiffTab, OpenScreen, skill_chip, subagent_row, turn_actions};
use crate::design::{
    Palette,
    button::{self, Button, Variant},
    icons::icon,
    motion,
    scroll::{self, ScrollAreaExt as _},
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::select::Block;
use crate::theme::DesignTheme as _;

/// One line of output: 18 px at the default text size; it grows with the interface's text size
/// (CP8.9 review: a fixed 18 px row cut the 17 px text of the 140 % step).
pub fn line_h() -> f32 {
    text::XS.line_height().as_f32() + 2.
}
/// A diff shows its first lines; the rest is "N more lines".
pub const MAX_DIFF: usize = 60;
/// An opened group draws its last calls only.
pub const MAX_ENTRIES: usize = 150;
/// A folded group shows at most this many of its running calls under its header.
const PREVIEW_CALLS: usize = 3;
/// A subtitle this short keeps its room; the title gives way first.
const SHORT_SUBTITLE: usize = 24;
/// The tallest a call's own text gets before it scrolls.
const CALL_H: f32 = 240.;
/// The footer's tree draws this many rows.
pub const MAX_TREE: usize = 250;

/// t3code's diff colours: `--diff-addition-foreground` (emerald 700 / 400) and
/// `--diff-deletion-foreground` (red 700 / 400), the palette's `success_foreground` and
/// `destructive_foreground` (the same Tailwind v4 colours, and the other themes' own).
pub fn diff_colors(palette: &Palette) -> (Hsla, Hsla) {
    (
        palette.success_foreground.hsla(),
        palette.destructive_foreground.hsla(),
    )
}

fn tool_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Command => IconName::SquareTerminal,
        ToolKind::Edit => IconName::FilePen,
        ToolKind::Read => IconName::FileText,
        ToolKind::Search => IconName::Search,
        ToolKind::Web => IconName::Globe,
        ToolKind::Delegate => IconName::Bot,
        ToolKind::Memory => IconName::Brain,
        ToolKind::Skill => IconName::BookOpen,
        ToolKind::Todo => IconName::ListChecks,
        ToolKind::Generic => IconName::Wrench,
    }
}

pub(super) fn sized(name: IconName, size: f32) -> gpui_kit::component::Icon {
    icon(name).with_size(KitSize::Size(px(size)))
}

/// An id from two numbers (the dump names it `name:<a << 16 | b>`).
pub(super) fn id2(name: &'static str, a: usize, b: usize) -> ElementId {
    ElementId::NamedInteger(name.into(), ((a as u64) << 16) | b as u64)
}

/// The calls an opened group draws: the last [`MAX_ENTRIES`], and before them the ones whose
/// background command still runs or that sent subagents to the background (the line under the
/// conversation leads to them, CP11.24).
fn drawn_calls<'a>(calls: &[&'a ToolEntry]) -> Vec<&'a ToolEntry> {
    let from = calls.len().saturating_sub(MAX_ENTRIES);
    calls
        .iter()
        .enumerate()
        .filter(|(ix, e)| *ix >= from || e.card.process_running() || e.card.sent_to_background())
        .map(|(_, e)| *e)
        .collect()
}

/// Which child of the opened group's list the call `entry` is (a line about the calls that are
/// not drawn comes first when there are any).
pub(super) fn list_child(group: &WorkGroup, entry: u64) -> Option<usize> {
    let calls: Vec<&ToolEntry> = group.calls().collect();
    let drawn = drawn_calls(&calls);
    let at = drawn.iter().position(|e| e.key == entry)?;
    Some(at + usize::from(drawn.len() < calls.len()))
}

// --- a run of calls ---------------------------------------------------------------------------

/// A group row: the "Skill loaded" line of the skills its `skill_view`s read (CP11.12), then its
/// other calls: the card itself for one, else the header and, opened, the list of calls.
pub fn work_row(model: &Entity<ThreadModel>, row: &Row, group: &WorkGroup, cx: &App) -> AnyElement {
    let key = row.key;
    let loaded: Vec<SharedString> = group
        .loaded_skills()
        .into_iter()
        .map(|name| name.to_string().into())
        .collect();
    let calls: Vec<&ToolEntry> = group.calls().collect();
    if loaded.is_empty() {
        return calls_view(model, row, group, &calls, cx);
    }
    let line = skill_chip::loaded_line(key, &loaded, cx).probe();
    div()
        .id(("work-skills", key as usize))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(line)
        .when(!calls.is_empty(), |d| {
            d.child(calls_view(model, row, group, &calls, cx))
        })
        .probe()
        .into_any_element()
}

fn calls_view(
    model: &Entity<ThreadModel>,
    row: &Row,
    group: &WorkGroup,
    calls: &[&ToolEntry],
    cx: &App,
) -> AnyElement {
    let key = row.key;
    if let [only] = calls {
        return div()
            .id(("work", key as usize))
            .child(entry_view(model, key, only, cx))
            .probe()
            .into_any_element();
    }
    let palette = cx.design_theme().palette;
    let now = model.read(cx).now_ms();
    let summary = group.summary(now);
    // The step the agent is at, in the newest "Working for" line (CP12.12).
    let step: Option<SharedString> = {
        let read = model.read(cx);
        (read.step_in_header() == Some(key))
            .then(|| read.step_at_work().map(|step| step.to_string().into()))
            .flatten()
    };
    let toggle = model.clone();
    let drawn = if group.open { drawn_calls(calls) } else { Vec::new() };
    let skipped = calls.len() - drawn.len();
    // t3code's turn fold (`MessagesTimeline.tsx`, `TurnFoldTimelineRow`; `WorkingTimelineRow`
    // while it runs): no icon, the label in muted text that turns foreground on hover, a 14 px
    // chevron right after it, `px-1` (here the label is on the edge and the hover fill reaches out,
    // CP11.10), and a hairline (`border-b border-border/60`, `pt-1 pb-2`) between the fold and
    // what follows. Reference: `app-thread-dark.png` ("Worked for 2.8s >").
    let muted = palette.muted_foreground.hsla();
    let hover_ink = palette.foreground.hsla();
    let header = div()
        .id(("work-head", key as usize))
        .control(gpui_kit::Role::Button, summary.label.clone(), palette.ring.hsla())
        .aria_expanded(group.open)
        .flex()
        .items_center()
        .gap(px(4.))
        .min_h(px(24.))
        .map(edge::bleed)
        .rounded(px(6.))
        .cursor_pointer()
        .text_color(muted)
        .hover(move |s| s.text_color(hover_ink))
        .on_click(move |_, _, cx| toggle.update(cx, |m, cx| m.toggle_group(key, cx)))
        .child(
            div()
                .id(("work-label", key as usize))
                // The step gives way to it, not it to the step.
                .map(|d| match step.is_some() {
                    true => d.flex_shrink_0(),
                    false => d.min_w_0().truncate(),
                })
                .child(summary.label.clone())
                .probe_text(summary.label.clone()),
        )
        .child(
            div()
                .id(("work-steps", key as usize))
                .flex_shrink_0()
                .child(format!("\u{b7} {}", summary.steps))
                .probe(),
        )
        .when_some(step, |d, step| {
            d.child(
                div()
                    .id(("work-step", key as usize))
                    .min_w_0()
                    .truncate()
                    .child(format!("\u{b7} {step}"))
                    .probe_text(format!("\u{b7} {step}")),
            )
        })
        .when(summary.failed, |d| {
            // In words: a lone red × did not say what failed (CP12.14, look 1).
            d.child(
                div()
                    .id(("work-failed", key as usize))
                    .flex_shrink_0()
                    .text_color(palette.destructive_foreground.hsla())
                    .child("\u{b7} a step failed")
                    .probe_text("\u{b7} a step failed"),
            )
        })
        .child(sized(
            if group.open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            },
            14.,
        ))
        .probe();
    let header = div()
        .pt(px(4.))
        .pb(px(8.))
        .mb(px(4.))
        .border_b_1()
        .border_color(palette.border.hsla().opacity(0.6))
        .child(header);
    div()
        .id(("work", key as usize))
        .flex()
        .flex_col()
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .child(header)
        // t3code keeps the running call on screen under a folded run: its line (with the ring)
        // and the end of its output.
        .when(!group.open, |d| {
            let running: Vec<&ToolEntry> = calls
                .iter()
                .copied()
                .rev()
                .filter(|e| e.card.status == Status::Running || e.card.process_running())
                .take(PREVIEW_CALLS)
                .collect();
            d.children(
                running
                    .into_iter()
                    .rev()
                    .map(|e| entry_view(model, key, e, cx)),
            )
        })
        .when(group.open, |d| {
            d.child(
                div()
                    .id(("work-list", key as usize))
                    .flex()
                    .flex_col()
                    .max_h(px(288. + 80.))
                    // A scroll area clips: it is as wide as its heads' hover fills reach.
                    .map(edge::bleed)
                    // Inside the scrolling timeline: the wheel over a long list moves the list alone.
                    .scroll_area(&group.scroll)
                    .when(skipped > 0, |d| {
                        d.child(
                            div()
                                .py(px(2.))
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(format!("{skipped} earlier steps not shown")),
                        )
                    })
                    .children(drawn.into_iter().map(|e| entry_view(model, key, e, cx)))
                    .probe(),
            )
        })
        .probe()
        .into_any_element()
}

// --- one card ---------------------------------------------------------------------------------

/// The colour of a count of lines: `ink`, or grey for none, everywhere the same (CP12.7: the
/// header's `-0` was red while the details card's was grey).
pub(crate) fn count_ink(count: u64, ink: Hsla, palette: &Palette) -> Hsla {
    if count == 0 {
        palette.muted_foreground.hsla()
    } else {
        ink
    }
}

/// t3code's `DiffStatLabel`, `layout="inline"` (`gap-1`, the text size of its line).
fn stat(additions: u32, deletions: u32, palette: &Palette, mono: &SharedString) -> AnyElement {
    let (add, del) = diff_colors(palette);
    let add = count_ink(additions.into(), add, palette);
    let del = count_ink(deletions.into(), del, palette);
    div()
        .flex()
        .gap(px(4.))
        .flex_shrink_0()
        .font_family(mono.clone())
        .text_size(text::XS.size())
        .child(
            div()
                .text_color(add)
                .child(format!("+{}", compact_count(additions))),
        )
        .child(
            div()
                .text_color(del)
                .child(format!("-{}", compact_count(deletions))),
        )
        .into_any_element()
}

/// `DiffStatLabel`'s default `aligned` layout in the tree: two right-aligned 4ch columns,
/// `gap-2`, `text-3xs`, so the counts line up down the tree.
fn stat_aligned(
    additions: u32,
    deletions: u32,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let (add, del) = diff_colors(palette);
    let add = count_ink(additions.into(), add, palette);
    let del = count_ink(deletions.into(), del, palette);
    let col = |s: String, color: Hsla| {
        div()
            .w(px(26.))
            .flex()
            .justify_end()
            .text_color(color)
            .child(s)
    };
    div()
        .flex()
        .gap(px(8.))
        .flex_shrink_0()
        .font_family(mono.clone())
        .text_size(text::XXS3.size())
        .line_height(text::XXS3.line_height())
        .child(col(format!("+{}", compact_count(additions)), add))
        .child(col(format!("-{}", compact_count(deletions)), del))
        .into_any_element()
}

/// One call as a card: its line, and its details when opened. A `delegate_task` call is a line for
/// each of its subagents ([`subagent_row::delegation`]).
pub fn entry_view(
    model: &Entity<ThreadModel>,
    row_key: u64,
    e: &ToolEntry,
    cx: &App,
) -> AnyElement {
    let card = &e.card;
    if matches!(card.detail, Detail::Delegate(_))
        && let Some(call) = model.read(cx).subagents().of_entry(e.key)
    {
        return subagent_row::delegation(model, call, cx);
    }
    let palette = cx.design_theme().palette;
    let dark = cx.design_theme().appearance.is_dark();
    let key = e.key as usize;
    let running = card.status == Status::Running || card.process_running();
    let failed = card.status == Status::Failed;
    let now = model.read(cx).now_ms();
    let expandable = card.expandable();
    // Open by the user, or a running command (not a background one) on its live output.
    let open = e.shown_open() && expandable;
    let toggle = model.clone();
    let entry_key = e.key;
    let mono = cx.theme().mono_font_family.clone();
    let secondary = palette.secondary_label.hsla();
    let muted = palette.muted_foreground.hsla();

    let icon_color = if failed {
        palette.destructive_foreground.hsla()
    } else {
        palette.icon_muted.hsla()
    };
    // An open card says what was done: the command itself is in the card (CP12.8).
    let open_title = card.open_title().filter(|_| open);
    // Its language is in that title then.
    let subtitle = match &open_title {
        Some(_) if card.name == "run_script" && !failed => "",
        _ => card.subtitle.as_str(),
    };
    // "Wait for proc_…" is no command line.
    let title: AnyElement = if let Some(said) = &open_title {
        div()
            .id(("entry-said", key))
            .min_w_0()
            .truncate()
            .text_color(secondary)
            .child(said.clone())
            .probe_text(said.clone())
            .into_any_element()
    } else if card.kind == ToolKind::Command && card.name != "process_manage" {
        div()
            .flex()
            .min_w_0()
            .font_family(mono.clone())
            .text_size(text::XS.size())
            .text_color(secondary)
            .when(card.shell(), |d| {
                d.child(div().flex_shrink_0().mr(px(6.)).text_color(muted).child("$"))
            })
            // The text itself truncates (a truncated box around the row cut it mid-letter,
            // without an ellipsis).
            .child(div().min_w_0().truncate().child(card.title.clone()))
            .into_any_element()
    } else {
        div()
            .min_w_0()
            .truncate()
            .text_color(secondary)
            .child(card.title.clone())
            .into_any_element()
    };
    let head = div()
        .id(("entry-head", key))
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(24.))
        .map(edge::bleed)
        .rounded(px(6.))
        .when(expandable, |d| {
            d.cursor_pointer()
                .control(gpui_kit::Role::Button, card.title.clone(), palette.ring.hsla())
                .aria_expanded(open)
                .hover(|s| s.bg(palette.accent.hsla()))
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |m, cx| m.toggle_entry(row_key, entry_key, cx))
                })
        })
        .child(
            div()
                .id(("entry-icon", key))
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP - 6.))
                // A long line must not squeeze the icon's column (the icons of a list stay
                // under each other).
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_color(icon_color)
                .child(if running {
                    motion::spinner(("entry-ring", key), 16.).into_any_element()
                } else {
                    sized(tool_icon(card.kind), 16.).into_any_element()
                })
                .probe(),
        )
        .map(|d| {
            let named = div()
                .id(("entry-title", key))
                .min_w_0()
                .max_w_full()
                .flex_shrink_1()
                .child(title)
                .probe();
            let said = (!subtitle.is_empty()).then(|| {
                let short = subtitle.chars().count() <= SHORT_SUBTITLE;
                div()
                    .id(("entry-subtitle", key))
                    .min_w_0()
                    .max_w_full()
                    .when(short, |d| d.flex_shrink_0())
                    .when(!short, |d| d.flex_shrink_1())
                    .truncate()
                    .text_size(text::XS.size())
                    .text_color(if failed {
                        palette.destructive_foreground.hsla()
                    } else {
                        muted
                    })
                    .child(subtitle.to_string())
                    .probe()
            });
            match said {
                // Why it failed goes under its name where the two do not fit side by side:
                // both cut left neither readable (CP12.8).
                Some(said) if failed => d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(6.))
                        .child(named)
                        .child(said),
                ),
                said => d.child(named).children(said).child(div().flex_1()),
            }
        })
        .when_some(card.process_label(), |d, label| {
            d.child(
                div()
                    .id(("process-state", key))
                    .flex_shrink_0()
                    .text_size(text::XS.size())
                    .text_color(muted)
                    .child(label)
                    .probe(),
            )
        })
        .when_some(card.shown_exit().filter(|c| *c != 0), |d, code| {
            d.child(
                div()
                    .id(("exit-code", key))
                    .flex_shrink_0()
                    .font_family(mono.clone())
                    .text_size(text::XS.size())
                    .text_color(palette.destructive_foreground.hsla())
                    .child(format!("exit {code}"))
                    .probe(),
            )
        })
        .when_some(card.shown_duration(now), |d, ms| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(text::XS.size())
                    .text_color(muted)
                    .child(duration_label(ms)),
            )
        })
        .when_some(edit_counts(card), |d, (a, del)| d.child(stat(a, del, &palette, &mono)))
        .when(failed && card.subtitle.is_empty(), |d| {
            d.child(
                div()
                    .text_color(palette.destructive_foreground.hsla())
                    .child(sized(IconName::Close, 12.)),
            )
        })
        .when(expandable, |d| {
            d.child(
                div()
                    .w(px(16.))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .text_color(palette.icon_muted.hsla())
                    .child(sized(
                        if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        12.,
                    )),
            )
        })
        .probe();

    div()
        .id(("entry", key))
        .flex()
        .flex_col()
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .child(head)
        .when(open, |d| d.child(body(model, row_key, e, &palette, dark, cx)))
        .probe()
        .into_any_element()
}

/// The selectable text of a card (`kind`: its body, or its running preview), or of a row of
/// the thread (`kind`: what it is, `entry`: the row's key).
pub(super) fn card_block(model: &Entity<ThreadModel>, kind: &str, entry: u64, cx: &App) -> Block {
    let read = model.read(cx);
    let started = model.clone();
    Block::new(format!("{kind}:{}:{entry}", read.session()))
        .home(read.selection_home())
        .on_begin(move |_, cx| started.update(cx, |m, cx| m.selection_started(entry, cx)))
        .build(cx)
}

/// A call's text in full, wrapped, in a box that scrolls when it is very tall (finding 12).
fn call_box(
    id: (&'static str, usize),
    text: &str,
    block: &Block,
    scroll: &ScrollHandle,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    surface(id, palette)
        .font_family(mono.clone())
        .child(
            div()
                .id((id.0, id.1 + (1 << 32)))
                .min_w_0()
                .max_h(px(CALL_H))
                .scroll_area(scroll)
                .child(block.code("call", &super::tools::capped(text))),
        )
        .probe()
        .into_any_element()
}

fn edit_counts(card: &ToolCard) -> Option<(u32, u32)> {
    match &card.detail {
        Detail::Edit {
            additions,
            deletions,
            ..
        } if card.status != Status::Failed && (*additions > 0 || *deletions > 0) => {
            Some((*additions, *deletions))
        }
        _ => None,
    }
}

/// t3code's `CommandBlock` copy button (`icon-xs`, ghost).
/// The text is built on the click, not per frame (the output is shared, not copied).
fn copy_button(
    id: (&'static str, usize),
    command: &str,
    output: &Output,
    shell: bool,
) -> AnyElement {
    let (command, output) = (command.to_string(), output.clone());
    button::icon_button(id, IconName::Copy, "Copy command and output")
        .variant(Variant::GhostMuted)
        .size(button::Size::Micro)
        .on_click(move |_, _, cx| {
            let text = command_text(&command, &output, shell);
            cx.write_to_clipboard(ClipboardItem::new_string(text))
        })
        .into_any_element()
}

/// The row over a long text's lines: the wrap switch and a Copy of all of it.
fn output_tools(key: usize, output: &Output, cx: &App) -> AnyElement {
    let output = output.clone();
    div()
        .id(("output-tools", key))
        .flex()
        .justify_end()
        .gap(px(2.))
        .child(blocks::wrap_button(("wrap-output", key), true, cx))
        .child(
            button::icon_button(("copy-text", key), IconName::Copy, "Copy output")
                .variant(Variant::GhostMuted)
                .size(button::Size::Micro)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(output.plain()))
                }),
        )
        .probe()
        .into_any_element()
}

/// The surface details sit on: t3code's command block (`rounded-lg border border-border
/// bg-muted/50`).
fn surface(id: (&'static str, usize), palette: &Palette) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w_0()
        .p(px(8.))
        .rounded(radius::LG)
        .border_1()
        .border_color(palette.border.hsla())
        .bg(palette.muted.hsla().opacity(0.5))
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(palette.foreground.hsla().opacity(0.85))
}

/// What an opened card shows, indented under its label.
fn body(
    model: &Entity<ThreadModel>,
    row_key: u64,
    e: &ToolEntry,
    palette: &Palette,
    dark: bool,
    cx: &App,
) -> AnyElement {
    let block = card_block(model, "card", e.key, cx);
    let (whole, entry) = (model.clone(), e.key);
    // A command's folder is named only when it is not the thread's.
    let folder = match &e.card.detail {
        Detail::Command { cwd: Some(cwd), .. } => shown_folder(
            cwd,
            model.read(cx).header().map(|header| header.cwd.as_str()),
        ),
        _ => None,
    };
    let body = div()
        .id(("entry-body", e.key as usize))
        .ml(px(NEST))
        .mt(px(2.))
        .mb(px(6.))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        // What the head's line could not hold.
        .when_some(e.card.call.clone(), |d, call| {
            let mono = cx.theme().mono_font_family.clone();
            d.child(call_box(("call", e.key as usize), &call, &block, &e.call_scroll, palette, &mono))
        })
        .child(body_inner(model, row_key, e, &block, folder.as_deref(), palette, dark, cx))
        .when(e.card.process_running(), |d| d.child(process_actions(model, e, cx)));
    // Copy and Copy all of the whole card (CP11.10); the text is built on the press.
    crate::menu::copyable(body, move |cx| whole.read(cx).entry_text(row_key, entry))
        .probe()
        .into_any_element()
}

/// Stop, under a background command that runs.
fn process_actions(model: &Entity<ThreadModel>, e: &ToolEntry, cx: &App) -> AnyElement {
    let Some(id) = e.card.process.as_ref().map(|p| p.id.clone()) else {
        return div().into_any_element();
    };
    let key = e.key as usize;
    let stopping = model.read(cx).is_stopping(&id);
    let model = model.clone();
    let label = if stopping { "Stopping..." } else { "Stop" };
    div()
        .id(("process-actions", key))
        .flex()
        .child(
            Button::new(("process-stop", key), label)
                .variant(Variant::Outline)
                .size(button::Size::Xs)
                .disabled(stopping)
                .on_click(move |_, _, cx| model.update(cx, |m, cx| m.stop_process(&id, cx))),
        )
        .probe()
        .into_any_element()
}

fn body_inner(
    model: &Entity<ThreadModel>,
    row_key: u64,
    e: &ToolEntry,
    block: &Block,
    folder: Option<&str>,
    palette: &Palette,
    dark: bool,
    cx: &App,
) -> AnyElement {
    let card = &e.card;
    let key = e.key as usize;
    let muted = palette.muted_foreground.hsla();
    let mono = cx.theme().mono_font_family.clone();
    let running = card.status == Status::Running || card.process_running();
    let wrapper = div().min_w_0();
    // A finished output of many lines is folded: a command's to its end, the others' to their
    // beginning.
    let fold = |tail: bool| {
        let (model, entry) = (model.clone(), e.key);
        let around = model.clone();
        Fold {
            unfolded: e.unfolded,
            tail,
            scroll: Rc::new(move |by, cx: &mut App| scroll_around(&around, row_key, by, cx)),
            toggle: Rc::new(move |cx: &mut App| {
                model.update(cx, |m, cx| m.toggle_output_fold(row_key, entry, cx))
            }),
        }
    };
    match &card.detail {
        Detail::Command {
            command, output, ..
        } => wrapper
            .child(
                surface(("command", key), palette)
                    .font_family(mono.clone())
                    // A `process_manage` call whose command is not known yet has none.
                    .when(!command.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(6.))
                                .when(card.shell(), |d| {
                                    d.child(div().text_color(muted).child("$"))
                                })
                                .child(
                                    div()
                                        .id(("command-text", key))
                                        .min_w_0()
                                        .flex_1()
                                        .child(block.code("command", command))
                                        .probe(),
                                )
                                // Centred on the command's first line, which they are taller
                                // than (CP12.14, look 1).
                                .child(
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(6.))
                                        .h(text::XS.line_height())
                                        .when(!running, |d| {
                                            d.child(blocks::wrap_button(
                                                ("wrap-output", key),
                                                true,
                                                cx,
                                            ))
                                        })
                                        .child(copy_button(
                                            ("copy-output", key),
                                            command,
                                            output,
                                            card.shell(),
                                        )),
                                ),
                        )
                    })
                    .when_some(folder, |d, folder| {
                        d.child(
                            div()
                                .id(("command-folder", key))
                                .flex()
                                .items_start()
                                .gap(px(6.))
                                .font_family(cx.theme().font_family.clone())
                                .text_color(muted)
                                .child(div().flex_shrink_0().child("Folder"))
                                .child(
                                    div()
                                        .min_w_0()
                                        .font_family(mono.clone())
                                        .child(block.code("cwd", folder)),
                                )
                                .probe(),
                        )
                    })
                    .child(match running {
                        true => output_block(
                            ("output", key),
                            block,
                            output,
                            &e.scroll,
                            Some(&e.pinned),
                            true,
                            palette,
                            dark,
                            &mono,
                        ),
                        false => finished_output(
                            ("output", key),
                            block,
                            output,
                            fold(true),
                            true,
                            palette,
                            dark,
                            &mono,
                            cx,
                        ),
                    })
                    .when_some(card.shown_note(), |d, note| {
                        d.child(
                            div()
                                .font_family(cx.theme().font_family.clone())
                                .text_color(muted)
                                .child(block.text("note", note)),
                        )
                    })
                    .probe(),
            )
            .into_any_element(),
        // The call is shown above; an empty surface under it would say nothing.
        Detail::Text(output) if output.is_empty() && card.call.is_some() => {
            wrapper.into_any_element()
        }
        Detail::Edit {
            path,
            diff,
            from_args,
            ..
        } => {
            let open = OpenDiffTab {
                path: Some(path.clone()),
            };
            wrapper
                .child(
                    surface(("diff", key), palette)
                        .p(px(0.))
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(8.))
                                .py(px(4.))
                                .child(
                                    div()
                                        .id(("diff-path", key))
                                        .min_w_0()
                                        .flex_1()
                                        .font_family(mono.clone())
                                        .child(block.code("path", path))
                                        .probe(),
                                )
                                .child(
                                    Button::new(("open-diff", key), "Open diff")
                                        .icon(IconName::FileDiff)
                                        .variant(Variant::GhostMuted)
                                        .size(button::Size::Xs)
                                        .on_click(move |_, window, cx| {
                                            window.dispatch_action(Box::new(open.clone()), cx)
                                        }),
                                ),
                        )
                        .child(diff_view(key, block, diff, *from_args, palette, &mono))
                        .probe(),
                )
                .into_any_element()
        }
        Detail::Text(output) => wrapper
            .child(
                surface(("text", key), palette)
                    .font_family(mono.clone())
                    .when(!output.is_empty(), |d| d.child(output_tools(key, output, cx)))
                    .child(finished_output(
                        ("output", key),
                        block,
                        output,
                        fold(false),
                        false,
                        palette,
                        dark,
                        &mono,
                        cx,
                    ))
                    .probe(),
            )
            .into_any_element(),
        Detail::Write { message, link } => {
            let (screen, target) = match link {
                Screen::Memory(target) => (
                    if target == "user" { "user" } else { "memory" },
                    target.clone(),
                ),
                Screen::Skill(name) => ("skill", name.clone()),
                Screen::Staging => ("staging", String::new()),
            };
            let action = OpenScreen {
                screen: screen.to_string(),
                target,
            };
            wrapper
                .child(
                    div()
                        .id(("write", key))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(text::XS.size())
                                .text_color(muted)
                                .child(block.text("message", message.clone())),
                        )
                        .child(
                            Button::new(("open-screen", key), link.label())
                                .icon(IconName::ExternalLink)
                                .variant(Variant::GhostMuted)
                                .size(button::Size::Micro)
                                .on_click(move |_, window, cx| {
                                    window.dispatch_action(Box::new(action.clone()), cx)
                                }),
                        )
                        .probe(),
                )
                .into_any_element()
        }
        Detail::Generic { args, result } => {
            wrapper
                .child(
                    surface(("generic", key), palette)
                        .font_family(mono.clone())
                        .when(!args.is_empty(), |d| {
                            d.child(
                                div()
                                    .id(("args", key))
                                    .min_w_0()
                                    .max_h(px(CALL_H))
                                    .scroll_area(&e.args_scroll)
                                    .child(block.code("args", &super::tools::capped(args)))
                                    .probe(),
                            )
                        })
                        .when(!result.is_empty(), |d| d.child(output_tools(key, result, cx)))
                        .child(finished_output(
                            ("output", key),
                            block,
                            result,
                            fold(false),
                            false,
                            palette,
                            dark,
                            &mono,
                            cx,
                        ))
                        .probe(),
                )
                .into_any_element()
        }
        Detail::Todo { steps } => wrapper
            .child(
                surface(("todo", key), palette)
                    .children(steps.iter().enumerate().map(|(ix, step)| {
                        super::todo::step_row(("todo-step", key), ix, steps, step, block, palette)
                    }))
                    .probe(),
            )
            .into_any_element(),
        // Its subagents have lines of their own (`subagent_row.rs`).
        Detail::None | Detail::Delegate(_) => wrapper.into_any_element(),
    }
}

// --- output -----------------------------------------------------------------------------------

/// One line as styled text: the line's runs are highlights over its text. Row `ix` of part
/// `part` of `block`.
fn line_view(
    // The line's number and how wide the longest one of its file is.
    number: Option<(u32, Pixels)>,
    line: &ansi::Line,
    palette: &Palette,
    dark: bool,
    block: &Block,
    part: usize,
    ix: usize,
    // Its addresses can be clicked (a command's output).
    linked: bool,
    // Long lines wrap: the row is as tall as its lines, as [`Rows`] measured them.
    wraps: bool,
) -> AnyElement {
    let base = palette.muted_foreground.hsla();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = line
        .spans
        .iter()
        .map(|span| {
            let mut style = HighlightStyle::default();
            if let Some(color) = span.style.fg {
                style.color = Some(ansi::resolve(color, dark).hsla());
            }
            if span.style.bold {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if span.style.italic {
                style.font_style = Some(FontStyle::Italic);
            }
            if span.style.dim {
                style.fade_out = Some(0.4);
            }
            if span.style.underline {
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: false,
                });
            }
            (span.range.clone(), style)
        })
        .collect();
    let found = match linked {
        true => links::find(&line.text),
        false => Vec::new(),
    };
    if !found.is_empty() {
        highlights = with_links(highlights, &found, palette.primary.hsla());
    }
    // One line each: a line wider than the card ends in an ellipsis instead of being cut
    // mid-letter at the edge (CP8.5 review), unless the reader has long lines wrap.
    let text = block
        .row(part, ix, SharedString::from(line.text.clone()))
        .highlights(highlights)
        .links(found);
    let row = match wraps {
        true => div().line_height(px(line_h())),
        false => div().h(px(line_h())),
    }
    .min_w_0()
    .text_color(base);
    match number {
        // Its number in a gutter, outside the text a selection takes.
        Some((number, gutter)) => row
            .relative()
            .pl(gutter + px(12.))
            .child(
                div()
                    .id(("line-number", ix))
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(gutter)
                    .flex()
                    .justify_end()
                    .text_color(base.opacity(0.7))
                    .child(number.to_string())
                    .probe(),
            )
            // Not a flex item: one is measured without its width first, and a long line then
            // had no ellipsis.
            .child(div().when(!wraps, |d| d.truncate()).child(text))
            .into_any_element(),
        None => row.when(!wraps, |d| d.truncate()).child(text).into_any_element(),
    }
}

/// `spans` with the addresses `found` drawn as links, over whatever the program's colours were.
fn with_links(
    spans: Vec<(Range<usize>, HighlightStyle)>,
    found: &[links::Link],
    color: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (range, style) in spans {
        let mut from = range.start;
        for link in found {
            if link.range.end <= from || link.range.start >= range.end {
                continue;
            }
            if link.range.start > from {
                out.push((from..link.range.start, style));
            }
            from = link.range.end;
        }
        if from < range.end {
            out.push((from..range.end, style));
        }
    }
    out.extend(found.iter().map(|link| {
        let style = HighlightStyle {
            color: Some(color),
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: false,
            }),
            ..Default::default()
        };
        (link.range.clone(), style)
    }));
    out.sort_by_key(|(range, _)| range.start);
    out
}

/// How many digits the widest line number of `output` has (0: it has no numbers).
fn number_digits(numbers: Option<&Arc<Vec<Option<u32>>>>) -> usize {
    numbers
        .and_then(|numbers| numbers.iter().flatten().max())
        .map_or(0, |n| n.to_string().len())
}

/// How a finished output is folded when it is long, and what its button does.
struct Fold {
    unfolded: bool,
    /// Folded to its end (a command's output), else to its beginning.
    tail: bool,
    toggle: Rc<dyn Fn(&mut App)>,
    /// Scrolls what the card is in, for a drag held beyond its edge.
    scroll: crate::select::ScrollBy,
}

/// Scrolls what the row `row_key` is in by `by`: the conversation, or a subagent's timeline.
fn scroll_around(model: &Entity<ThreadModel>, row_key: u64, by: Pixels, cx: &mut App) {
    if row_key != SUBAGENT_ROW {
        let scroller = model.read(cx).scroller().clone();
        scroller.update(cx, |list, cx| list.scroll_by(by, cx));
    } else if let Some(handle) = model.read(cx).nested_scroll() {
        let (at, most) = (handle.offset(), handle.max_offset().y);
        handle.set_offset(gpui_kit::point(at.x, (at.y - by).max(-most).min(px(0.))));
    }
}

/// The lines of a finished `output`: all of them, or [`blocks::FOLD_LINES`] of them until the
/// reader asks for the rest ([`Rows`]: it scrolls with the conversation).
fn finished_output(
    id: (&'static str, usize),
    block: &Block,
    output: &Output,
    fold: Fold,
    linked: bool,
    palette: &Palette,
    dark: bool,
    mono: &SharedString,
    cx: &App,
) -> AnyElement {
    let muted = palette.muted_foreground.hsla();
    let Some(lines) = output.lines().cloned() else {
        // Not parsed yet (it parses as the card opens): the text alone, clipped.
        return div().h(px(line_h())).text_color(muted).child("...").into_any_element();
    };
    let (part, lines, _) = block.lines("output", lines);
    if lines.is_empty() {
        return div().text_color(muted).child("No output.").into_any_element();
    }
    let n = lines.len();
    block.scrolls_with(part, fold.scroll.clone());
    let long = blocks::folds(n);
    let range = match long && !fold.unfolded {
        true if fold.tail => n - blocks::FOLD_LINES..n,
        true => 0..blocks::FOLD_LINES,
        false => 0..n,
    };
    let numbers = output.numbers().cloned();
    let digits = number_digits(numbers.as_ref());
    let wraps = blocks::prefs(cx).wrap_output;
    let palette = *palette;
    let row_block = block.clone();
    let rows_lines = lines.clone();
    let height = line_h();
    let mut rows = Rows::new(range, height, digits, 12., move |ix, gutter, _, _| {
        let number = numbers
            .as_ref()
            .and_then(|numbers| numbers.get(ix).copied().flatten())
            .map(|n| (n, gutter));
        line_view(
            number,
            &rows_lines[ix],
            &palette,
            dark,
            &row_block,
            part,
            ix,
            linked,
            wraps,
        )
    });
    if wraps {
        rows = rows.wrapped(lines);
    }
    let list = div()
        .id(id)
        .font_family(mono.clone())
        .child(rows)
        .probe();
    if !long {
        return list.into_any_element();
    }
    let toggle = fold.toggle.clone();
    let button = div()
        .id(("fold", id.1))
        .flex()
        .child(
            Button::new(("fold-button", id.1), blocks::fold_label(n, fold.unfolded))
                .variant(Variant::GhostMuted)
                .size(button::Size::Micro)
                .on_click(move |_, _, cx| toggle(cx)),
        )
        .probe();
    let both = div().flex().flex_col().gap(px(2.));
    // The button stands where the lines that are not shown would be.
    match fold.tail {
        true => both.child(button).child(list),
        false => both.child(list).child(button),
    }
    .into_any_element()
}

/// The lines of a running command's `output` in a virtual list [`LIVE_LINES`] tall: the list stays
/// at its end while `pinned` is set; a wheel up inside it clears that, coming back to the bottom
/// sets it again.
pub(super) fn output_block(
    id: (&'static str, usize),
    block: &Block,
    output: &Output,
    scroll: &UniformListScrollHandle,
    follow: Option<&Arc<AtomicBool>>,
    linked: bool,
    palette: &Palette,
    dark: bool,
    mono: &SharedString,
) -> AnyElement {
    let Some(lines) = output.lines().cloned() else {
        // A running command that has printed nothing yet.
        if follow.is_some() && output.is_empty() {
            return div()
                .text_color(palette.muted_foreground.hsla())
                .child("Waiting for output...")
                .into_any_element();
        }
        // Not parsed yet (it parses as the card opens): the text alone, clipped.
        return div()
            .h(px(line_h()))
            .text_color(palette.muted_foreground.hsla())
            .child("...")
            .into_any_element();
    };
    let (part, lines, held) = block.lines("output", lines);
    if lines.is_empty() {
        return div()
            .text_color(palette.muted_foreground.hsla())
            .child("Waiting for output...")
            .into_any_element();
    }
    let n = lines.len();
    // Under a selection, or after the reader wheeled up, the list stays where they have it.
    if let Some(pinned) = follow
        && pinned.load(Ordering::Relaxed)
        && !block.is_selected()
    {
        scroll.scroll_to_item(n - 1, ScrollStrategy::Bottom);
    }
    block.scrolls(part, scroll.clone());
    let palette = *palette;
    let numbers = output.numbers().cloned();
    // The gutter is as wide as the longest number.
    let widest = numbers
        .as_ref()
        .and_then(|numbers| numbers.iter().flatten().max())
        .map_or(0, |n| n.to_string().len());
    let rows: Arc<Vec<ansi::Line>> = lines;
    let row_block = block.clone();
    div()
        .child(
            uniform_list(id, n, move |range, window, _| {
                let style = window.text_style();
                let size = style.font_size.to_pixels(window.rem_size());
                let texts = window.text_system();
                let digit = texts
                    .ch_advance(texts.resolve_font(&style.font()), size)
                    .unwrap_or(size * 0.6);
                let gutter = (digit * widest as f32).ceil();
                range
                    .map(|ix| {
                        let number = numbers
                            .as_ref()
                            .and_then(|numbers| numbers.get(ix).copied().flatten())
                            .map(|n| (n, gutter));
                        line_view(
                            number, &rows[ix], &palette, dark, &row_block, part, ix, linked, false,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(scroll)
            .on_scroll(follow_wheel(scroll, follow.cloned()))
            .h(px(n.min(LIVE_LINES) as f32 * line_h()))
            .font_family(mono.clone())
            .probe(),
        )
        .when(held && follow.is_some(), |d| {
            d.child(
                div()
                    .id(("output-held", id.1))
                    .text_color(palette.muted_foreground.hsla())
                    .child("New output is waiting: it shows when the selection is gone.")
                    .probe(),
            )
        })
        .into_any_element()
}

/// The wheel listener of an output list: the list keeps the wheel (`scroll::keep_list_wheel`) and,
/// for a running command's, `pinned` says whether the list is at its end after the wheel moved it
/// (it runs after the list scrolled itself). Scrolled up, the output stops following; back at the
/// bottom, it follows again.
fn follow_wheel(
    scroll: &UniformListScrollHandle,
    pinned: Option<Arc<AtomicBool>>,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static + use<> {
    let keep = scroll::keep_list_wheel(scroll);
    let base = scroll.0.borrow().base_handle.clone();
    move |event, window, cx| {
        if let Some(pinned) = &pinned {
            pinned.store(at_bottom(base.offset().y, base.max_offset().y), Ordering::Relaxed);
        }
        keep(event, window, cx);
    }
}

/// Whether a list scrolled to `offset` (zero at the top, negative below) of at most `max` is at
/// its end, or has nothing to scroll.
pub(super) fn at_bottom(offset: Pixels, max: Pixels) -> bool {
    max <= px(0.) || -offset >= max - px(2.)
}

// --- diff -------------------------------------------------------------------------------------

fn diff_view(
    key: usize,
    block: &Block,
    diff: &Diff,
    from_args: bool,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    // Long lines wrap inside the card, as t3code's opened tool body does (`whitespace-pre-wrap
    // break-words`); they ran to the card's edge and were cut there (CP8.5 review).
    let id = ("diff-lines", key).into();
    draw_diff(id, diff, MAX_DIFF, from_args, true, Some(block), palette, mono)
}

/// The lines of a diff (`max` at most, then "N more lines"), as a card shows them.
pub fn diff_lines(
    id: ElementId,
    diff: &Diff,
    max: usize,
    from_args: bool,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    draw_diff(id, diff, max, from_args, false, None, palette, mono)
}

/// The lines of a change that waits for approval, all of `diff`: they can be selected, as part
/// of `block`, long ones wrap so that nothing is cut at the side, and no notes stand under them
/// (the panel says how much is shown).
pub fn diff_lines_asked(
    id: ElementId,
    block: &Block,
    diff: &Diff,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    draw_diff(id, diff, usize::MAX, false, true, Some(block), palette, mono)
}

/// A whole diff with its long lines wrapped (a staged write the user approves: nothing is cut,
/// neither at the end nor at the side).
pub fn diff_lines_wrapped(
    id: ElementId,
    diff: &Diff,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    draw_diff(id, diff, usize::MAX, false, true, None, palette, mono)
}

fn draw_diff(
    id: ElementId,
    diff: &Diff,
    max: usize,
    from_args: bool,
    wrap: bool,
    block: Option<&Block>,
    palette: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let (add, del) = diff_colors(palette);
    let muted = palette.muted_foreground.hsla();
    let shown = diff.lines.len().min(max);
    div()
        .id(id)
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(palette.border.hsla())
        .font_family(mono.clone())
        .children(diff.lines.iter().take(max).enumerate().map(|(i, line)| {
            let (marker, color, tint) = match line.kind {
                DiffKind::Add => ("+", Some(add), Some(add.opacity(0.12))),
                DiffKind::Del => ("-", Some(del), Some(del.opacity(0.12))),
                DiffKind::Context => (" ", None, None),
                DiffKind::Hunk => ("", Some(muted), None),
            };
            let number = match line.kind {
                DiffKind::Del => line.old_no,
                _ => line.new_no,
            };
            div()
                .flex()
                .when(!wrap, |d| d.h(px(line_h())))
                .when(wrap, |d| d.min_h(px(line_h())).w_full())
                .when_some(tint, |d, tint| d.bg(tint))
                .text_color(color.unwrap_or(palette.foreground.hsla().opacity(0.8)))
                .child(
                    div()
                        .w(px(40.))
                        .flex_shrink_0()
                        .pr(px(8.))
                        .flex()
                        .justify_end()
                        .text_color(muted)
                        .child(number.map(|n| n.to_string()).unwrap_or_default()),
                )
                .child(div().w(px(12.)).flex_shrink_0().child(marker))
                .child(
                    div()
                        .min_w_0()
                        .when(!wrap, |d| d.truncate())
                        .when(wrap, |d| d.flex_1().pr(px(8.)))
                        .child(match block {
                            Some(block) => block
                                .text(format!("diff:{i}"), line.text.clone())
                                .into_any_element(),
                            None => line.text.clone().into_any_element(),
                        }),
                )
        }))
        .when(diff.lines.len() > shown, |d| {
            d.child(
                div()
                    .px(px(8.))
                    .py(px(2.))
                    .text_color(muted)
                    .child(format!("{} more lines", diff.lines.len() - shown)),
            )
        })
        .when(from_args, |d| {
            d.child(
                div()
                    .px(px(8.))
                    .py(px(2.))
                    .text_color(muted)
                    .child("The lines around the change are not shown."),
            )
        })
        .probe()
        .into_any_element()
}

// --- the turn's footer ------------------------------------------------------------------------

/// The end of a turn: its changed files and the reply's actions ([`turn_actions`]).
pub fn footer_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    footer: &Footer,
    shown: turn_actions::Shown,
    hover: &Entity<turn_actions::TurnHover>,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let dark = cx.design_theme().appearance.is_dark();
    let key = row.key;
    let muted = palette.muted_foreground.hsla();
    let mono = cx.theme().mono_font_family.clone();
    let files = &footer.files;
    let (additions, deletions) = files
        .iter()
        .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions));
    let rows = super::tools::tree_rows(&footer.tree, &footer.closed);
    let hidden = rows.len().saturating_sub(MAX_TREE);
    let toggle_all = model.clone();
    let open_all = OpenDiffTab { path: None };
    let has_dirs = footer.has_dirs();

    let card = (!files.is_empty()).then(|| {
        div()
            .id(("changed-files", key as usize))
            .flex()
            .flex_col()
            .rounded(radius::LG)
            // `bg-secondary dark:bg-input/20`.
            .bg(if dark {
                palette.input.hsla().opacity(0.2)
            } else {
                palette.secondary.hsla()
            })
            .child(
                div()
                    .id(("changed-head", key as usize))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .text_size(text::XS.size())
                            .weight_medium()
                            .text_color(palette.foreground.hsla())
                            .child(plural(files.len(), "changed file", "changed files"))
                            .when(additions > 0 || deletions > 0, |d| {
                                d.child(stat(additions, deletions, &palette, &mono))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .when(footer.has_dirs(), |d| {
                                d.child(
                                    button::icon_button(
                                        ("collapse-all", key as usize),
                                        if footer.all_closed() {
                                            IconName::ChevronsUpDown
                                        } else {
                                            IconName::ChevronsDownUp
                                        },
                                        if footer.all_closed() {
                                            "Expand all folders"
                                        } else {
                                            "Collapse all folders"
                                        },
                                    )
                                    .variant(Variant::GhostMuted)
                                    .size(button::Size::Micro)
                                    .on_click(
                                        move |_, _, cx| {
                                            toggle_all
                                                .update(cx, |m, cx| m.toggle_all_dirs(key, cx))
                                        },
                                    ),
                                )
                            })
                            .child(
                                Button::new(("open-diff-all", key as usize), "Open diff")
                                    .icon(IconName::FileDiff)
                                    .variant(Variant::GhostMuted)
                                    .size(button::Size::Xs)
                                    .on_click(move |_, window, cx| {
                                        window.dispatch_action(Box::new(open_all.clone()), cx)
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .id(("changed-tree", key as usize))
                    .flex()
                    .flex_col()
                    .p(px(8.))
                    .children(
                        rows.iter()
                            .take(MAX_TREE)
                            .enumerate()
                            .map(|(i, r)| tree_row(model, key, i, r, &palette, has_dirs, &mono)),
                    )
                    .when(hidden > 0, |d| {
                        d.child(
                            div()
                                .px(px(8.))
                                .text_size(text::XS.size())
                                .text_color(muted)
                                .child(format!("{hidden} more rows")),
                        )
                    })
                    .probe(),
            )
            .probe()
    });

    // The row's gap above belongs to the turn's end: the pointer keeps the actions on the way
    // from the reply to them.
    let gap = crate::design::tokens::scale::space(super::view::ROW_GAP);
    div()
        .id(("footer", key as usize))
        .relative()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .on_hover(turn_actions::watch(hover, turn_actions::Part::Footer))
        .child(
            div()
                .id(("footer-above", key as usize))
                .absolute()
                .top(px(-gap))
                .left_0()
                .w_full()
                .h(px(gap))
                .on_hover(turn_actions::watch(hover, turn_actions::Part::Between))
                .probe(),
        )
        .when_some(card, |d, card| d.child(card))
        .child(turn_actions::row(model, row, footer, shown, cx))
        .probe()
        .into_any_element()
}

fn tree_row(
    model: &Entity<ThreadModel>,
    key: u64,
    i: usize,
    row: &super::tools::TreeRow,
    palette: &Palette,
    has_dirs: bool,
    mono: &SharedString,
) -> AnyElement {
    let left = 8. + row.depth as f32 * 14.;
    let muted = palette.muted_foreground.hsla();
    let accent = palette.accent.hsla().opacity(0.6);
    let base = div()
        .id(id2("tree-row", key as usize, i))
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(28.))
        .pl(px(left))
        .pr(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(accent))
        .font_family(mono.clone());
    match &row.node {
        Node::Dir {
            name,
            path,
            additions,
            deletions,
            ..
        } => {
            let toggle = model.clone();
            let path = path.clone();
            base.control(gpui_kit::Role::TreeItem, format!("Folder {name}"), palette.ring.hsla())
                .aria_expanded(row.open)
                .on_click(move |_, _, cx| toggle.update(cx, |m, cx| m.toggle_dir(key, &path, cx)))
                .child(div().text_color(muted).child(sized(
                    if row.open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    14.,
                )))
                .child(div().text_color(muted).child(sized(
                    if row.open {
                        IconName::FolderOpen
                    } else {
                        IconName::FolderClosed
                    },
                    14.,
                )))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(text::XXS2.size())
                        .text_color(muted)
                        .child(name.clone()),
                )
                .child(div().flex_1())
                .when(*additions > 0 || *deletions > 0, |d| {
                    d.child(stat_aligned(*additions, *deletions, palette, mono))
                })
                .probe()
                .into_any_element()
        }
        Node::File {
            name,
            path,
            additions,
            deletions,
        } => {
            let action = OpenDiffTab {
                path: Some(path.clone()),
            };
            base.control(gpui_kit::Role::TreeItem, path.clone(), palette.ring.hsla())
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(action.clone()), cx))
                // t3code's spacer under the folders' chevrons, only in a tree with folders.
                .when(has_dirs || row.depth > 0, |d| d.child(div().w(px(14.)).flex_shrink_0()))
                .child(div().text_color(muted).child(sized(IconName::File, 14.)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(text::XS.size())
                        .text_color(palette.foreground.hsla().opacity(0.85))
                        .child(name.clone()),
                )
                .child(div().flex_1())
                .when(*additions > 0 || *deletions > 0, |d| {
                    d.child(stat_aligned(*additions, *deletions, palette, mono))
                })
                .probe()
                .into_any_element()
        }
    }
}
