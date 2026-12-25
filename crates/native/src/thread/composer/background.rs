//! The strip above the composer of the thread's running background work (CP11.24): one line, "2
//! running in background", and opened, a row for each command and each background subagent
//! (CP11.25) with its command or title, its time, Stop and a jump to where it is shown: a command's
//! card, or the subagent in the right panel (CP12.1). Nothing while none runs. What ended is there,
//! not here.
//!
//! It is its own view: it is drawn again when the list changes, not on every word of a streamed
//! reply, and counts its seconds only while it is open.
//!
//! t3code: `apps/web/src/components/chat/ThreadActivityBanners.tsx` (the banner over the composer
//! that counts the background work) and `BackgroundWorkDetails.tsx` (the list it opens: each
//! item's name, elapsed time and Stop).

use std::time::Duration;

use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Task, Window,
    assets::IconName,
    component::{ActiveTheme as _, Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::design::{
    a11y::AccessibleExt as _,
    button::{self, Button, Variant},
    icons::icon,
    scroll::ScrollAreaExt as _,
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;
use crate::thread::ThreadModel;
use crate::thread::data::duration_label;
use crate::thread::model::JobCard;

/// The opened list is at most this tall, then it scrolls.
const LIST_H: f32 = 160.;

pub struct BackgroundStrip {
    thread: Entity<ThreadModel>,
    open: bool,
    /// What the strip was last drawn for: each running job and whether it is being stopped.
    shown: Vec<(String, bool)>,
    /// Draws the times again each second, while the list is open.
    ticker: Option<Task<()>>,
    scroll: ScrollHandle,
}

/// A running background job, as its row shows it.
struct Job {
    id: String,
    /// The first line of the command or the title.
    name: String,
    started_ms: i64,
    subagent: bool,
    /// None for a command a script started: it has no card to go to.
    card: Option<JobCard>,
}

/// The thread's running background jobs, oldest first.
fn jobs(thread: &ThreadModel) -> Vec<Job> {
    // The first line stands for a command or a title of several.
    let commands = thread.running_processes().map(|process| Job {
        id: process.id.clone(),
        name: process.command.lines().next().unwrap_or_default().to_string(),
        started_ms: process.started_ms,
        subagent: false,
        card: process
            .call_id
            .as_ref()
            .map(|_| JobCard::Process(process.id.clone())),
    });
    let subagents = thread.background_children().iter().map(|child| Job {
        id: child.subagent_id.clone(),
        name: athena_tools::background_results::job_name(&child.title),
        started_ms: child.started_ms,
        subagent: true,
        card: Some(JobCard::Subagent {
            call: child.call.clone(),
            index: child.index,
        }),
    });
    let mut jobs: Vec<Job> = commands.chain(subagents).collect();
    jobs.sort_by_key(|job| job.started_ms);
    jobs
}

impl BackgroundStrip {
    pub fn new(thread: Entity<ThreadModel>, cx: &mut Context<Self>) -> Self {
        cx.observe(&thread, |this, _, cx| this.follow(cx)).detach();
        let mut strip = Self {
            thread,
            open: false,
            shown: Vec::new(),
            ticker: None,
            scroll: ScrollHandle::new(),
        };
        strip.follow(cx);
        strip
    }

    /// Draws again only when what the strip shows changed.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let commands = thread.running_processes().map(|p| &p.id);
        let subagents = thread.background_children().iter().map(|c| &c.subagent_id);
        let now: Vec<(String, bool)> = commands
            .chain(subagents)
            .map(|id| (id.clone(), thread.is_stopping(id)))
            .collect();
        if now == self.shown {
            return;
        }
        // The next job to run starts with the strip closed.
        if now.is_empty() {
            self.open = false;
            self.ticker = None;
        }
        self.shown = now;
        cx.notify();
    }

    /// Opens or closes the list.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        self.ticker = self.open.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    fn row(
        &self,
        ix: usize,
        job: &Job,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let stopping = self.thread.read(cx).is_stopping(&job.id);
        let elapsed = duration_label(now_ms.saturating_sub(job.started_ms).max(0) as u64);
        let (jump, stop) = (self.thread.clone(), self.thread.clone());
        let (stop_id, subagent) = (job.id.clone(), job.subagent);
        div()
            .id(("background-row", ix))
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .child(
                icon(match subagent {
                    true => IconName::Bot,
                    false => IconName::SquareTerminal,
                })
                .with_size(KitSize::Size(px(14.)))
                .flex_shrink_0()
                .text_color(palette.icon_muted.hsla()),
            )
            .child(
                div()
                    .id(("background-command", ix))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(!subagent, |d| d.font_family(mono))
                    .text_color(palette.foreground.hsla())
                    .child(job.name.clone())
                    .probe(),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(palette.muted_foreground.hsla())
                    .child(elapsed),
            )
            .child(
                Button::new(
                    ("background-stop", ix),
                    if stopping { "Stopping..." } else { "Stop" },
                )
                .variant(Variant::Outline)
                .size(button::Size::Xs)
                .disabled(stopping)
                .on_click(move |_, _, cx| {
                    stop.update(cx, |m, cx| match subagent {
                        true => m.stop_child(&stop_id, cx),
                        false => m.stop_process(&stop_id, cx),
                    })
                }),
            )
            .when_some(job.card.clone(), |d, card| {
                d.child(
                    button::icon_button(
                        ("background-show", ix),
                        IconName::ArrowUp,
                        if subagent { "Show in the right panel" } else { "Show in thread" },
                    )
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Micro)
                    .on_click(move |_, window, cx| card.show(&jump, window, cx)),
                )
            })
            .probe()
            .into_any_element()
    }
}

impl Render for BackgroundStrip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (running, now_ms) = {
            let thread = self.thread.read(cx);
            (jobs(thread), thread.now_ms())
        };
        if running.is_empty() {
            return div().into_any_element();
        }
        let palette = cx.design_theme().palette;
        let label = format!("{} running in background", running.len());
        let open = self.open;
        let head = div()
            .id("background-head")
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(24.))
            .rounded(radius::LG)
            .cursor_pointer()
            .control(gpui_kit::Role::Button, label.clone(), palette.ring.hsla())
            .aria_expanded(open)
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
            .text_color(palette.muted_foreground.hsla())
            .hover(|s| s.text_color(palette.foreground.hsla()))
            .child(
                icon(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .with_size(KitSize::Size(px(12.))),
            )
            .child(label)
            .probe();
        let rows: Vec<AnyElement> = if open {
            running
                .iter()
                .enumerate()
                .map(|(ix, job)| self.row(ix, job, now_ms, cx))
                .collect()
        } else {
            Vec::new()
        };
        div()
            .id("background-strip")
            .flex()
            .flex_col()
            .gap(px(4.))
            .mb(px(8.))
            .px(px(12.))
            .py(px(6.))
            .rounded(radius::XL2)
            .border_1()
            .border_color(palette.border.hsla())
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .child(head)
            .when(open, |d| {
                d.child(
                    div()
                        .id("background-list")
                        .flex()
                        .flex_col()
                        .max_h(px(LIST_H))
                        .scroll_area(&self.scroll)
                        .children(rows)
                        .probe(),
                )
            })
            .probe()
            .into_any_element()
    }
}
