//! The right panel's **Subagents** tab (CP12.1): the open thread's subagents as a list, newest
//! first, and in its place, after a click, one of them: a header with the way back, its state and
//! Stop, and its timeline at the panel's full height (`crate::thread::subagent_view`). Which of the
//! two a thread showed is remembered while the app runs ([`SubagentsPanel::set_thread`]).
//!
//! **Its composer** (CP12.2, `crate::thread::composer::child`) is under the timeline of a subagent
//! that takes messages, one view for the one on screen: one that runs, and since CP12.3 one that has
//! ended and can go on, so its end and its next start change neither the text nor where the keyboard
//! is. Any other has a bar there that says why not; while that is not known, neither. What is written
//! and not sent is kept for each subagent, by the core's id of it, for as long as the app runs, and
//! handed to the next view. When a composer that has the keyboard goes, the keyboard stays in the
//! panel: words meant for the subagent do not land in the thread's message.
//!
//! Everything shown is the thread model's ([`crate::thread::delegations`]), the same the
//! conversation's lines are drawn from. The tab says which subagent is on screen
//! (`ThreadModel::open_subagent`), as only that one has its timeline parsed, and says "none" when it
//! is hidden.
//!
//! **What is drawn when.** The subagent on screen does something about ten times a second while it
//! writes: that draws the timeline, a view of its own, and not the header, the list or the
//! conversation ([`ThreadEvent::SubagentSteps`]). While something moves the timeline is reused from
//! the last frame like the conversation's (`design::motion`). The times count once a second, only
//! while the tab is on screen and one runs.
//!
//! t3code: `apps/web/src/components/chat/ThreadSubagentsPanel.tsx` (the list: `p-1.5`; a row
//! `rounded-md py-1.5 pl-2 pr-1.5 gap-2.5`, a 24 px round icon with an 8 px dot, the title in
//! `text-sm` medium with the state and time in `text-2xs` on its right, under it the model, a
//! preview and how long ago; Stop over the row's right end while the pointer is on it; the counts in
//! `border-t px-2.5 py-1.5 text-2xs` at the bottom) and `SideThreadPane.tsx` (the header: `h-9
//! border-b pl-2 pr-1.5 gap-1.5`, the arrow back, the icon, the title in `text-xs` medium, the state
//! and time, Stop). References: `subagents-*.png`. Gallery stories: `panel-subagents-*`.

use athena_core::words::plural;
use crate::design::tokens::TextWeight as _;
use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, Subscription, Task,
    Window,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::design::{
    EmptyState, Palette,
    a11y::AccessibleExt as _,
    button::{self, Variant, icon_button},
    icons::icon,
    motion,
    scroll::ScrollAreaExt as _,
    toast::ToastSpec,
    tokens::{radius, text},
    tooltip::{self, TipExt as _},
};
use crate::dev::ProbeExt as _;
use crate::sidebar::data::relative_time;
use crate::theme::DesignTheme as _;
use crate::thread::composer::{ComposerEvent, Subagent, Target};
use crate::thread::delegations::{Child, ChildId, Delegation};
use crate::thread::subagent_row::{Look, dot, elapsed};
use crate::thread::tools::{self, Status};
use crate::thread::{
    ComposerModel, ComposerView, ComposerViewEvent, OpenSubagent, ThreadEvent, ThreadModel,
    subagent_view,
};

/// The hover group of a row of the list.
const ROW: &str = "subagent-row";

/// The timeline of the subagent on screen, a view of its own (see the module's header).
struct TimelinePane {
    shown: Option<(Entity<ThreadModel>, ChildId)>,
}

impl Render for TimelinePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its rings are painted over it by the panel.
        motion::layer(window, cx);
        match &self.shown {
            Some((thread, id)) => subagent_view::timeline(thread, *id, cx),
            None => div().into_any_element(),
        }
    }
}

/// The composer of the subagent on screen.
struct ChildComposer {
    child: ChildId,
    view: Entity<ComposerView>,
    _events: Subscription,
}

/// A toast of a subagent's composer.
pub struct SubagentsNotice(pub ToastSpec);

impl EventEmitter<SubagentsNotice> for SubagentsPanel {}

pub struct SubagentsPanel {
    thread: Option<Entity<ThreadModel>>,
    /// The subagent shown in place of the list. It may not be known yet: the thread's list is still
    /// being read.
    shown: Option<OpenSubagent>,
    /// The one each thread that was left showed, by session.
    left: HashMap<String, OpenSubagent>,
    visible: bool,
    timeline: Entity<TimelinePane>,
    composer: Option<ChildComposer>,
    /// What was written to a subagent and not sent, by session and the core's id of it.
    drafts: HashMap<String, String>,
    /// Has the keyboard when the composer that had it is gone.
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The keyboard on the Stop of each row that has one: a row shows it for the pointer and for
    /// the keyboard.
    stops: HashMap<ChildId, FocusHandle>,
    ticker: Option<Task<()>>,
    subscription: Option<Subscription>,
    _released: Subscription,
}

impl SubagentsPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let timeline = cx.new(|_| TimelinePane { shown: None });
        let pane = timeline.entity_id();
        Self {
            thread: None,
            shown: None,
            left: HashMap::new(),
            visible: false,
            timeline,
            composer: None,
            drafts: HashMap::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            stops: HashMap::new(),
            ticker: None,
            subscription: None,
            _released: cx.on_release(move |_, cx| motion::drop_layer(pane, cx)),
        }
    }

    /// The thread whose subagents are shown. It opens on what it showed when it was left.
    pub fn set_thread(&mut self, thread: Option<Entity<ThreadModel>>, cx: &mut Context<Self>) {
        if let Some(left) = &self.thread {
            left.update(cx, |t, cx| t.open_subagent(None, cx));
            let session = left.read(cx).session().to_string();
            match self.shown.take() {
                Some(shown) => self.left.insert(session, shown),
                None => self.left.remove(&session),
            };
        }
        self.shown = thread.as_ref().and_then(|t| self.left.remove(t.read(cx).session()));
        // The model of the thread is a new one, whose calls have other numbers.
        if let Some(shown) = &mut self.shown {
            shown.delegation = None;
        }
        self.subscription = thread.as_ref().map(|thread| {
            cx.subscribe(thread, |this, _, event: &ThreadEvent, cx| match event {
                ThreadEvent::Subagents => this.sync(cx),
                ThreadEvent::SubagentSteps => this.timeline.update(cx, |_, cx| cx.notify()),
                _ => {}
            })
        });
        self.thread = thread;
        self.composer = None;
        self.scroll = ScrollHandle::new();
        self.sync(cx);
    }

    /// Shows a subagent in place of the list.
    pub fn open(&mut self, subagent: &OpenSubagent, cx: &mut Context<Self>) {
        self.shown = Some(subagent.clone());
        self.sync(cx);
    }

    /// Back to the list.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        self.sync(cx);
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            self.sync(cx);
        }
    }

    /// The subagent on screen in place of the list, when the thread has it.
    pub fn child(&self, cx: &App) -> Option<ChildId> {
        let shown = self.shown.as_ref()?;
        let subagents = self.thread.as_ref()?.read(cx).subagents();
        let known = shown.delegation.map(|call| ChildId { call, task: shown.index });
        known
            .filter(|id| subagents.get(*id).is_some())
            .or_else(|| subagents.find(&shown.call, shown.index, None))
    }

    /// Brings the thread and the timeline in line with what is shown.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let child = self.child(cx);
        if let Some(thread) = self.thread.clone() {
            match (&mut self.shown, child) {
                (Some(shown), Some(id)) => {
                    // From here on it is this one, whatever comes with the same id.
                    shown.delegation = Some(id.call);
                    if let Some(call) = thread.read(cx).subagents().call(id.call) {
                        shown.call.clone_from(&call.call);
                    }
                }
                // Its turn was cut.
                (Some(_), None) if thread.read(cx).subagents().listed => self.shown = None,
                _ => {}
            }
            let on_screen = child.filter(|_| self.visible);
            thread.update(cx, |t, cx| t.open_subagent(on_screen, cx));
            self.timeline.update(cx, |pane, cx| {
                pane.shown = on_screen.map(|id| (thread, id));
                cx.notify();
            });
        } else {
            self.timeline.update(cx, |pane, _| pane.shown = None);
        }
        self.tick(cx);
        cx.notify();
    }

    /// Counts the seconds while one runs and the tab is on screen.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.counting(cx) {
            self.ticker = None;
        } else if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    fn counting(&self, cx: &App) -> bool {
        let running = |thread: &Entity<ThreadModel>| {
            let mut all = thread.read(cx).subagents().newest();
            all.any(|(_, _, child)| child.task.status == Status::Running)
        };
        self.visible && self.thread.as_ref().is_some_and(running)
    }

    /// Whether the once-a-second redraw runs (tests).
    pub fn ticking(&self) -> bool {
        self.ticker.is_some()
    }

    /// Whether each running row shows its Stop without the pointer, the newest first (tests).
    #[cfg(test)]
    pub fn stops_shown(&self, window: &Window) -> Vec<bool> {
        let mut stops: Vec<_> = self.stops.iter().collect();
        stops.sort_by_key(|(id, _)| (std::cmp::Reverse(id.call), id.task));
        stops.into_iter().map(|(_, focus)| self.keyboard_on(focus, window)).collect()
    }

    /// Whether the keyboard, and not a click, is on `focus`.
    fn keyboard_on(&self, focus: &FocusHandle, window: &Window) -> bool {
        window.last_input_was_keyboard() && focus.is_focused(window)
    }

    /// Calls `f` each time the timeline is to be drawn again (tests).
    #[cfg(test)]
    pub fn on_timeline(&self, f: impl Fn() + 'static, cx: &mut App) {
        cx.observe(&self.timeline, move |_, _| f()).detach();
    }

    /// Whether the keyboard is in the panel and in nothing in it (tests).
    #[cfg(test)]
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    // --- the composer -------------------------------------------------------------------------

    /// The composer on screen.
    pub fn composer(&self) -> Option<&Entity<ComposerView>> {
        self.composer.as_ref().map(|composer| &composer.view)
    }

    /// Something written to subagent `id` and not sent (the gallery).
    pub fn keep_draft(&mut self, id: ChildId, text: &str, cx: &mut Context<Self>) {
        let key = self.thread.as_ref().and_then(|thread| draft_key(thread, id, cx));
        if let Some(key) = key {
            self.drafts.insert(key, text.to_string());
            self.composer = None;
            cx.notify();
        }
    }

    /// The core did not take `text` for subagent `id` (the gallery).
    pub fn show_refusal(
        &mut self,
        id: ChildId,
        text: &str,
        why: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_composer(Some(id), window, cx);
        if let Some(view) = self.composer() {
            let model = view.read(cx).model().clone();
            model.update(cx, |model, _| model.refuse(text, why.to_string().into()));
        }
    }

    /// Makes the composer of the subagent on screen, `shown`, if it takes messages, and drops the
    /// one of another.
    fn sync_composer(
        &mut self,
        shown: Option<ChildId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = self.thread.clone();
        let current = self.composer.as_ref().map(|composer| composer.child);
        let wanted = shown.zip(thread).filter(|(id, thread)| {
            // While its log is read again it is as it was.
            let known = thread.read(cx).takes_messages(*id);
            known.unwrap_or(current == Some(*id))
        });
        if current == wanted.as_ref().map(|(id, _)| *id) {
            return;
        }
        let left = self.composer.take();
        if left.is_some_and(|left| left.view.read(cx).holds_focus(window, cx)) {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let Some((id, thread)) = wanted else {
            return;
        };
        let Some(key) = draft_key(&thread, id, cx) else {
            return;
        };
        let (session, backend) = (thread.read(cx).session().to_string(), thread.read(cx).backend());
        let target = Target::Subagent(Subagent { session, id });
        let model = cx.new(|cx| ComposerModel::new(target, backend, Some(thread), cx));
        let draft = self.drafts.get(&key).map(|text| text.as_str().into());
        // As long as the model lives, which a message on its way keeps: the view may be gone when
        // the core takes the message.
        let kept = key.clone();
        cx.subscribe_in(&model, window, move |this, model, event: &ComposerEvent, window, cx| {
            if let ComposerEvent::Sent { text } = event {
                this.message_taken(&kept, text, model, window, cx);
            }
        })
        .detach();
        let view = cx.new(|cx| ComposerView::new(model, key, draft, window, cx));
        let events = cx.subscribe(&view, |this, _, event: &ComposerViewEvent, cx| match event {
            ComposerViewEvent::Draft { key, draft } => {
                match draft.text.trim().is_empty() {
                    true => this.drafts.remove(key),
                    false => this.drafts.insert(key.clone(), draft.text.clone()),
                };
            }
            ComposerViewEvent::Notice(spec) => cx.emit(SubagentsNotice(spec.clone())),
            // It has no commands.
            // A subagent's message box has no queue.
            ComposerViewEvent::App(_) | ComposerViewEvent::Discarded { .. } => {}
        });
        self.composer = Some(ChildComposer { child: id, view, _events: events });
    }

    /// The subagent of `key` has `text`, sent from `model`: it is a draft no more, neither here nor
    /// in a composer made for that subagent since.
    fn message_taken(
        &mut self,
        key: &str,
        text: &str,
        model: &Entity<ComposerModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drafts.get(key).is_some_and(|draft| draft == text) {
            self.drafts.remove(key);
            cx.notify();
        }
        // (The view it was sent from clears its own.)
        let newer = self.composer().filter(|view| {
            let view = view.read(cx);
            view.key() == key && view.model() != model && view.text(cx) == text
        });
        if let Some(view) = newer.cloned() {
            view.update(cx, |view, cx| view.set_text("", window, cx));
        }
    }

    /// Under the timeline: the composer, or how a subagent that takes no message stands.
    fn bottom(
        &self,
        thread: &Entity<ThreadModel>,
        id: ChildId,
        cx: &App,
    ) -> Option<AnyElement> {
        if let Some(view) = self.composer() {
            return Some(view.clone().into_any_element());
        }
        thread.read(cx).takes_messages(id)?;
        subagent_view::bar(thread, id, cx)
    }

    /// Where the keyboard is when a composer that had it is gone. Not around the pane: a click in
    /// it would take the keyboard from the message box.
    fn keyboard_place(&self) -> impl IntoElement + use<> {
        div().absolute().size_0().track_focus(&self.focus)
    }

    // --- the list -----------------------------------------------------------------------------

    fn list(
        &mut self,
        thread: &Entity<ThreadModel>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let read = thread.read(cx);
        let stoppable: Vec<ChildId> = read
            .subagents()
            .newest()
            .filter(|(_, _, child)| can_stop(child))
            .map(|(id, ..)| id)
            .collect();
        self.stops.retain(|id, _| stoppable.contains(id));
        for id in stoppable {
            let handle = || cx.focus_handle().tab_index(0).tab_stop(true);
            self.stops.entry(id).or_insert_with(handle);
        }
        let now_ms = read.now_ms();
        let mut looks = Vec::new();
        let rows: Vec<AnyElement> = read
            .subagents()
            .newest()
            .enumerate()
            .map(|(ix, (id, call, child))| {
                let look = Look::of(&child.task, read.child_asks(id));
                looks.push(look);
                let stop = self.stops.get(&id).map(|focus| RowStop {
                    focus,
                    shown: child.run.stopping || self.keyboard_on(focus, window),
                });
                row(thread, ix, id, call, child, look, stop, now_ms, &palette)
            })
            .collect();
        if rows.is_empty() {
            return match read.subagents().listed {
                false => loading(&palette),
                true => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(EmptyState::new("subagents-empty", "No subagents yet").icon(IconName::Bot))
                    .into_any_element(),
            };
        }
        let counts = counts(&looks);
        div()
            .id("subagents-list")
            .size_full()
            .flex()
            .flex_col()
            .child(self.keyboard_place())
            .child(
                div()
                    .id("subagents-rows")
                    .flex_1()
                    .min_h_0()
                    .p(px(6.))
                    .scroll_area(&self.scroll)
                    .children(rows)
                    .probe(),
            )
            .child(
                div()
                    .id("subagents-counts")
                    .flex_shrink_0()
                    .px(px(10.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(palette.border.hsla().opacity(0.6))
                    .text_size(text::XXS2.size())
                    .line_height(text::XXS2.line_height())
                    .text_color(palette.muted_foreground.hsla())
                    // On two lines when the panel is too narrow for all of it.
                    .child(counts.clone())
                    .probe_text(counts),
            )
            .probe()
            .into_any_element()
    }

    // --- one subagent -------------------------------------------------------------------------

    fn detail(
        &self,
        thread: &Entity<ThreadModel>,
        id: ChildId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let header = self.header(thread, id, &palette, cx);
        let retry = subagent_view::retry_line(thread, id, cx);
        let bottom = self.bottom(thread, id, cx);
        let pane = self.timeline.clone();
        let layer = pane.entity_id();
        let timeline =
            motion::embed(pane, StyleRefinement::default().size_full(), window, cx);
        div()
            .id("subagent-detail")
            .size_full()
            .flex()
            .flex_col()
            .children(header)
            .child(self.keyboard_place())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(timeline)
                    .child(motion::painter(layer)),
            )
            .children(retry)
            .children(bottom)
            .probe()
            .into_any_element()
    }

    fn header(
        &self,
        thread: &Entity<ThreadModel>,
        id: ChildId,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let read = thread.read(cx);
        let child = read.subagents().get(id)?;
        let look = Look::of(&child.task, read.child_asks(id));
        let name: SharedString = child.task.name().to_string().into();
        let time = elapsed(&child.task, read.now_ms());
        let told = match &time {
            Some(time) => format!("{} \u{b7} {time}", look.word()),
            None => look.word().to_string(),
        };
        let word = match look {
            Look::Running => palette.info_foreground.hsla(),
            Look::Waiting => palette.warning_foreground.hsla(),
            Look::Failed => palette.destructive_foreground.hsla(),
            Look::Done | Look::Stopped => palette.muted_foreground.hsla(),
        };
        let stop = can_stop(child).then(|| {
            let id_of = "subagent-stop".into();
            stop_button(id_of, thread, id, child.run.stopping, None, palette)
        });
        Some(
            div()
                .id("subagent-header")
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .h(px(36.))
                .pl(px(8.))
                .pr(px(6.))
                .border_b_1()
                .border_color(palette.border.hsla().opacity(0.6))
                .child(
                    icon_button("subagent-back", IconName::ArrowLeft, "Back to subagents")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                )
                .child(avatar("subagent-avatar".into(), look, 20., palette))
                .child(
                    div()
                        .id("subagent-title")
                        .flex_1()
                        // Enough of the name to tell which subagent this is: the time gives way.
                        .min_w(px(80.))
                        .truncate()
                        .text_size(text::XS.size())
                        .line_height(text::XS.line_height())
                        .weight_medium()
                        .text_color(palette.foreground.hsla())
                        .tip({
                            let name = name.clone();
                            move |window, cx| tooltip::view(name.clone(), None, window, cx)
                        })
                        .child(name.clone())
                        .probe_text(name),
                )
                .child(
                    div()
                        .id("subagent-state")
                        // In a narrow panel the time wraps out of sight and the word stays.
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .h(text::XXS2.line_height())
                        .overflow_hidden()
                        .gap_x(px(4.))
                        .text_size(text::XXS2.size())
                        .line_height(text::XXS2.line_height())
                        .whitespace_nowrap()
                        .text_color(palette.muted_foreground.hsla())
                        .child(div().text_color(word).child(look.word()))
                        .when_some(time, |d, time| {
                            d.child(div().flex().gap(px(4.)).child("\u{b7}").child(time))
                        })
                        .probe_text(told),
                )
                // The state keeps its place when Stop goes.
                .child(match stop {
                    Some(stop) => stop,
                    None => div().w(px(2.)).flex_shrink_0().into_any_element(),
                })
                .probe()
                .into_any_element(),
        )
    }
}

impl Render for SubagentsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(thread) = self.thread.clone() else {
            return div().into_any_element();
        };
        let shown = self.child(cx);
        self.sync_composer(shown, window, cx);
        match (shown, &self.shown) {
            (Some(id), _) => self.detail(&thread, id, window, cx),
            (None, Some(_)) => loading(&cx.design_theme().palette),
            (None, None) => self.list(&thread, window, cx),
        }
    }
}

/// What the draft of subagent `id` is kept by.
fn draft_key(thread: &Entity<ThreadModel>, id: ChildId, cx: &App) -> Option<String> {
    let thread = thread.read(cx);
    Some(format!("{}/{}", thread.session(), thread.child_name(id)?))
}

fn loading(palette: &Palette) -> AnyElement {
    div()
        .id("subagents-loading")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(text::XS.size())
        .text_color(palette.muted_foreground.hsla())
        .child("Loading\u{2026}")
        .probe()
        .into_any_element()
}

/// "1 working · 2 done · 1 failed · 4 subagents".
fn counts(looks: &[Look]) -> String {
    let count = |wanted: &[Look]| looks.iter().filter(|look| wanted.contains(look)).count();
    let kinds = [
        (count(&[Look::Running]), "working"),
        (count(&[Look::Waiting]), "waiting for you"),
        (count(&[Look::Done]), "done"),
        (count(&[Look::Failed]), "failed"),
        (count(&[Look::Stopped]), "stopped"),
    ];
    let mut parts: Vec<String> = kinds
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}"))
        .collect();
    parts.push(plural(looks.len(), "subagent", "subagents"));
    parts.join(" \u{b7} ")
}

/// The robot in a circle of `size` px, with the dot that says how the subagent stands.
fn avatar(id: ElementId, look: Look, size: f32, palette: &Palette) -> AnyElement {
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .size(px(size))
        // Beside the dot, not around it: a border is drawn over what is inside it.
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded_full()
                .border_1()
                .border_color(palette.border.hsla().opacity(0.7))
                .bg(palette.muted.hsla())
                .text_color(palette.muted_foreground.hsla())
                .child(icon(IconName::Bot).with_size(KitSize::Size(px(size - 10.)))),
        )
        .child(
            // The dot, cut out of the circle by a ring of the panel's own colour.
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                .p(px(2.))
                .rounded_full()
                .bg(palette.panel_surface.over(palette.background).hsla())
                .child(dot(look, 8., palette)),
        )
        .probe()
        .into_any_element()
}

/// Whether Stop does something: the core knows the subagent and it runs.
fn can_stop(child: &Child) -> bool {
    child.task.status == Status::Running && child.task.id.is_some()
}

/// Stop on a row of the list.
struct RowStop<'a> {
    focus: &'a FocusHandle,
    /// Without the pointer on the row: it is being stopped, or the keyboard is on it.
    shown: bool,
}

/// Stop: the composer's filled square, in the error colour; the ring while the subagent is being
/// stopped. `focus`: its keyboard focus, when something else looks at it too.
fn stop_button(
    id: ElementId,
    thread: &Entity<ThreadModel>,
    child: ChildId,
    stopping: bool,
    focus: Option<&FocusHandle>,
    palette: &Palette,
) -> AnyElement {
    let label = if stopping { "Stopping\u{2026}" } else { "Stop subagent" };
    let thread = thread.clone();
    let hover = palette.accent.hsla();
    div()
        .id(id)
        .control(gpui_kit::Role::Button, label, palette.ring.hsla())
        .when_some(focus, |d, focus| d.track_focus(focus))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(radius::MD)
        .tip(move |window, cx| tooltip::view(label.into(), None, window, cx))
        .map(|d| match stopping {
            true => d
                .text_color(palette.muted_foreground.hsla())
                .child(motion::spinner("subagent-stopping", 14.)),
            false => d
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, _, cx| {
                    // Not a click on the row it is in.
                    cx.stop_propagation();
                    thread.update(cx, |t, cx| t.stop_subagent(child, cx));
                })
                // t3code's mark, as the composer's Stop has it.
                .child(div().size(px(8.)).rounded(px(1.5)).bg(palette.error.hsla())),
        })
        .probe()
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn row(
    thread: &Entity<ThreadModel>,
    ix: usize,
    id: ChildId,
    call: &Delegation,
    child: &Child,
    look: Look,
    stop: Option<RowStop>,
    now_ms: i64,
    palette: &Palette,
) -> AnyElement {
    let task = &child.task;
    let muted = palette.muted_foreground.hsla();
    let name: SharedString = task.name().to_string().into();
    let failed = look == Look::Failed;
    let preview = match look {
        Look::Failed => task.why().map(tools::first_line),
        Look::Done | Look::Stopped => child.run.preview(task),
        Look::Running | Look::Waiting => None,
    };
    // t3code: a word only for what needs one, then the time.
    let word = (look != Look::Done).then_some((look.word(), match look {
        Look::Running => palette.info_foreground.hsla(),
        Look::Waiting => palette.warning_foreground.hsla(),
        Look::Failed => palette.destructive_foreground.hsla(),
        Look::Done | Look::Stopped => muted,
    }));
    let time = elapsed(task, now_ms);
    let trailing = [word.map(|(word, _)| word.to_string()), time.clone()];
    let trailing = trailing.into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    // When it ended; one that runs says how long it has.
    let took_ms = task.duration_s.map_or(0, |s| (s * 1000.) as i64);
    let ago = (!look.active() && call.at_ms > 0)
        .then(|| relative_time(now_ms, call.at_ms.saturating_add(took_ms)));
    let spoken = match &preview {
        Some(preview) if failed => format!("failed: {preview}"),
        _ => look.word().to_lowercase(),
    };
    let model: SharedString = task.model.clone().into();
    let open = OpenSubagent {
        call: call.call.clone(),
        index: id.task,
        delegation: Some(id.call),
    };
    let group = SharedString::from(format!("{ROW}-{ix}"));
    let (stoppable, stop_shown) = (stop.is_some(), stop.as_ref().is_some_and(|s| s.shown));
    let stopping = child.run.stopping;
    let small = |d: gpui_kit::Div| {
        d.text_size(text::XXS2.size())
            .line_height(text::XXS2.line_height())
            .text_color(muted)
    };
    div()
        .id((ROW, ix))
        .group(group.clone())
        .control(
            gpui_kit::Role::Button,
            format!("Subagent: {name}, {spoken}"),
            palette.ring.hsla(),
        )
        .relative()
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(6.))
        .pl(px(8.))
        .pr(px(6.))
        .rounded(radius::MD)
        .cursor_pointer()
        .hover(|s| s.bg(palette.accent.hsla().opacity(0.6)))
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(open.clone()), cx))
        .child(avatar(("subagent-row-avatar", ix).into(), look, 24., palette))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id(("subagent-row-title", ix))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(text::SM.size())
                                .line_height(text::SM.line_height())
                                .weight_medium()
                                .text_color(palette.foreground.hsla())
                                .child(name.clone())
                                .probe_text(name),
                        )
                        .child(
                            small(div())
                                .id(("subagent-row-state", ix))
                                .flex()
                                .flex_shrink_0()
                                .gap(px(4.))
                                // Stop takes its place under the pointer.
                                .when(stop_shown, |d| d.opacity(0.))
                                .when(stoppable, |d| {
                                    d.group_hover(group.clone(), |s| s.opacity(0.))
                                })
                                .when_some(word, |d, (word, color)| {
                                    d.child(div().text_color(color).child(word))
                                        .when(time.is_some(), |d| d.child("\u{b7}"))
                                })
                                .children(time)
                                .probe_text(trailing),
                        ),
                )
                .child(
                    small(div())
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        // As tall before the model is known.
                        .min_h(text::XXS2.line_height())
                        .when(!model.is_empty(), |d| {
                            d.child(
                                div()
                                    .id(("subagent-row-model", ix))
                                    .flex_shrink_0()
                                    .max_w(px(120.))
                                    .truncate()
                                    .child(model.clone())
                                    .probe_text(model.clone()),
                            )
                        })
                        .child(match preview {
                            Some(preview) => div()
                                .id(("subagent-row-preview", ix))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .when(failed, |d| {
                                    d.text_color(palette.destructive_foreground.hsla())
                                })
                                .child(match model.is_empty() {
                                    true => preview.clone(),
                                    false => format!("\u{b7} {preview}"),
                                })
                                .probe_text(preview)
                                .into_any_element(),
                            None => div().flex_1().into_any_element(),
                        })
                        .when_some(ago, |d, ago| {
                            d.child(
                                div()
                                    .id(("subagent-row-ago", ix))
                                    .flex_shrink_0()
                                    .child(ago.clone())
                                    .probe_text(ago),
                            )
                        }),
                ),
        )
        .when_some(stop, |d, RowStop { focus, shown }| {
            let stop = ("subagent-row-stop", ix).into();
            d.child(
                div()
                    .absolute()
                    .top(px(4.))
                    .right(px(6.))
                    .opacity(if shown { 1. } else { 0. })
                    .group_hover(group, |s| s.opacity(1.))
                    .child(stop_button(stop, thread, id, stopping, Some(focus), palette)),
            )
        })
        .probe()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_counts_name_only_what_there_is() {
        assert_eq!(counts(&[Look::Done]), "1 done \u{b7} 1 subagent");
        assert_eq!(
            counts(&[Look::Done, Look::Running, Look::Waiting, Look::Done, Look::Stopped]),
            "1 working \u{b7} 1 waiting for you \u{b7} 2 done \u{b7} 1 stopped \u{b7} 5 subagents"
        );
    }
}
