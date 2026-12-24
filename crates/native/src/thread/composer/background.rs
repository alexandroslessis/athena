//! The strip above the composer of the thread's running background commands (CP11.24): one line,
//! "2 running in background", and opened, a row for each with its command, its time, Stop and a
//! jump to its card. Nothing while none runs. A command that ended is on its card, not here.
//!
//! It is its own view: it is drawn again when the list changes, not on every word of a streamed
//! reply, and counts its seconds only while it is open.
//!
//! t3code: `apps/web/src/components/chat/ThreadActivityBanners.tsx` (the banner over the composer
//! that counts the background work) and `BackgroundWorkDetails.tsx` (the list it opens: each
//! item's name, elapsed time and Stop).

use std::sync::Arc;
use std::time::Duration;

use athena_core::delegation::ProcessSnapshot;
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

/// The opened list is at most this tall, then it scrolls.
const LIST_H: f32 = 160.;

pub struct BackgroundStrip {
    thread: Entity<ThreadModel>,
    open: bool,
    /// What the strip was last drawn for: each running command and whether it is being stopped.
    shown: Vec<(String, bool)>,
    /// Draws the times again each second, while the list is open.
    ticker: Option<Task<()>>,
    scroll: ScrollHandle,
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
        let now: Vec<(String, bool)> = thread
            .running_processes()
            .map(|p| (p.id.clone(), thread.is_stopping(&p.id)))
            .collect();
        if now == self.shown {
            return;
        }
        // The next command to run starts with the strip closed.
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
        process: &Arc<ProcessSnapshot>,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let mono = cx.theme().mono_font_family.clone();
        let stopping = self.thread.read(cx).is_stopping(&process.id);
        let elapsed = duration_label(now_ms.saturating_sub(process.started_ms).max(0) as u64);
        // The first line stands for a command of several.
        let command = process
            .command
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        let (jump, stop) = (self.thread.clone(), self.thread.clone());
        let (jump_id, stop_id) = (process.id.clone(), process.id.clone());
        // A command a script started has no card to go to.
        let has_card = process.call_id.is_some();
        div()
            .id(("background-row", ix))
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .child(
                div()
                    .id(("background-command", ix))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_family(mono)
                    .text_color(palette.foreground.hsla())
                    .child(command)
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
                .on_click(move |_, _, cx| stop.update(cx, |m, cx| m.stop_process(&stop_id, cx))),
            )
            .when(has_card, |d| {
                d.child(
                    button::icon_button(
                        ("background-show", ix),
                        IconName::ArrowUp,
                        "Show in thread",
                    )
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Micro)
                    .on_click(move |_, _, cx| {
                        jump.update(cx, |m, cx| m.show_process(&jump_id, cx))
                    }),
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
            let running: Vec<Arc<ProcessSnapshot>> = thread.running_processes().cloned().collect();
            (running, thread.now_ms())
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
                .map(|(ix, process)| self.row(ix, process, now_ms, cx))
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
