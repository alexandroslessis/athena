//! The thread view: the open thread's timeline in the main area. A virtual list (GPUI Kit's
//! `MessageScroller`, GPUI's `list` with tail following) of rows in t3code's content lane
//! (46rem wide, centred): user messages on the message surface at the right, replies as markdown,
//! reasoning collapsed under "Thought for 2.8s", tool calls as cards folded into work groups and a
//! footer per turn (`cards.rs`, CP4.2), notices. It stays pinned to the newest row while a turn streams unless the user scrolled
//! up; then t3code's "Scroll to end" button brings it back. Coming near the top loads an older page.
//!
//! Hovering a message shows its time and a copy button (the message as markdown); a code block's
//! header copies the code. Text selects inside a message and inside code (Kit's selection; across
//! messages is not built: the copy buttons cover it, docs/native-ui/README.md, *Risks*).
//!
//! The view reads its [`ThreadModel`] and asks it to do things (load older, toggle a reasoning
//! row); it never calls the core. Under the timeline sits the composer ([`super::composer`],
//! Phase 5), when the workspace gives it one.
//!
//! CP8.4 (the trial's findings): the list is our own [`Timeline`] (`scroller.rs`: why); a user's
//! message longer than ten lines folds with "Show more" / "Show less" (`folding_text` and
//! `fold_toggle`, which the composer's queued prompts use too, v0.5.3; copy still copies all of
//! it; selection works on the lines shown; find in the thread opens a folded message holding the
//! match, CP10.7); each user message
//! has Retry among its hover actions (asks first when later turns would go too); the message
//! navigator sits at the left (`navigator.rs`); "Scroll to end" is an opaque pill with a pointer.
//!
//! CP10.4: a context compaction is a divider row ("Context compacted: 231k to 40k tokens", the
//! time) read from the store's marker, so it stays; its live status lines carry the fold icon
//! ([`COMPACTION_ICON`]) instead of the emoji the core's words used to have.
//!
//! CP11.10: every row starts on the lane's left edge ([`super::edge`]); a notice about untrusted
//! content is a short line with the whole behind "Details"; every body (thinking, notices, errors, a
//! command's answer, the cards) can be selected and has a right-click menu with Copy and Copy all.
//!
//! CP10.7: find in the thread. `Ctrl+F` opens the find bar ([`super::find`]) over the timeline's
//! top, its right edge on the text column's; each message row drawn while it is open gets its
//! matches highlighted (`ThreadModel::paint_find`, [`find_colors`]).
//!
//! t3code: `apps/web/src/components/ChatView.tsx` and `chat/ChatCanvas.tsx` (the main area),
//! `chat/MessagesTimeline.tsx` (the rows, older history), `chat/TimelineOverlays.tsx`
//! (`ScrollToEndButton`, its `glass` variant in `ui/button.tsx`), `chat/TimelineMinimap.tsx` (the
//! navigator), `chat/TimelineUserMessageRow.tsx` (`CollapsibleUserMessageBody`: the fold and its
//! button; `RevertUserMessageButton`: an action of the message; the time before the actions),
//! `chat/TimelineUserMessageRow.tsx` (`bg-message`, `rounded-2xl`, `p-3`, `max-w-[80%]`; the
//! attachment grid `max-w-[210px] grid-cols-2 gap-2`, `aspect-[4/3] rounded-lg border`; actions
//! under the bubble on hover), `chat/TimelineAssistantRows.tsx` (the reply and its hover footer),
//! `chat/TimelineWorkEntryRow.tsx` (the reasoning row), `index.css` (`--chat-content-max-width:
//! 46rem`). References: `app-thread-dark.png` (the thread), `app-hover_reply_closeup-dark.png`
//! (the reply's hover footer: copy, time), `app-codeblock_closeup-dark.png` (code).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::design::a11y::AccessibleExt as _;
use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    MouseDownEvent,
    MouseButton,
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, ImageSource,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseMoveEvent, ObjectFit,
    ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, Task, Window, assets::IconName,
    canvas, component::ActiveTheme as _, component::Sizable as _, component::Size as KitSize,
    component::text::{TextView, TextViewState}, div, img, linear_color_stop, linear_gradient,
    prelude::FluentBuilder as _, px, relative,
};

use super::cards;
use super::composer::attach::format_size;
use super::composer::{ComposerModel, ComposerView, ComposerViewEvent, Target};
use super::data::{FileChip, reasoning_label};
use super::edge::{self, ICON_BOX, ICON_GAP};
use super::find::{self, FindBar, FindBarEvent};
use super::markdown;
use super::model::editing::UnsentEdit;
use super::model::{
    Body, FOLD_LINES, ReplyActions, Row, RowKind, ThreadModel, ThreadPhase, Thumb, folds,
};
use super::navigator as nav;
use super::now::ThreadNow;
use super::scroller::Timeline;
use super::skill_chip;
use super::turn_actions;
use crate::design::{
    Button, Confirm, EmptyState,
    button::{self, Variant, icon_button},
    details::details_toggle,
    empty_state::sentence,
    icons::icon,
    motion,
    tokens::{Palette, text},
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;
use athena_core::words::{plural, word};

/// What a thread's page says while its history is still being read.
pub const LOADING: &str = "Loading the thread\u{2026}";
/// t3code's `--chat-content-max-width` (46rem).
pub const LANE: f32 = 736.;
/// The space left and right of a row of the timeline (and so of the lane when the area is narrow).
pub const ROW_PAD: f32 = 16.;
/// The space above the first row of the timeline.
pub const TOP_INSET: f32 = 20.;
/// How far up from the timeline's foot the text fades while "Scroll to end" is over it.
const JUMP_FADE: f32 = 64.;
/// An older page loads when the list's top row is this close to the first loaded row.
pub const LOAD_MARGIN: usize = 8;
/// The space between two rows.
pub(super) const ROW_GAP: f32 = 12.;

/// The timeline's list in a view of its own (CP8.10): while something moves it is reused from the
/// last frame (`motion::embed`) and the rings and dots of its rows are painted by the thread
/// view's layer over it (`motion::painter`), so a tick of the animation clock does not lay out
/// and paint the rows again. It is drawn afresh when the thread's model or the list changes (it
/// observes both), when the window is refreshed (hover, focus) and at least every `motion::STALE`.
pub struct TimelinePane {
    model: Entity<ThreadModel>,
    /// The text column's place (`ThreadView::set_lane_shift`).
    shift: f32,
    /// The editor of the sent message being edited: drawn in the place of its row.
    editor: Option<Entity<ComposerView>>,
    /// The width each user message's bubble was last drawn with, by row: its editor takes it.
    widths: BubbleWidths,
    /// What the thread is doing now, drawn under the newest row (CP12.4).
    now: Entity<ThreadNow>,
    _subscriptions: Vec<Subscription>,
}

impl TimelinePane {
    fn new(model: Entity<ThreadModel>, now: Entity<ThreadNow>, cx: &mut Context<Self>) -> Self {
        let scroller = model.read(cx).scroller().clone();
        let id = cx.entity_id();
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&scroller, |_, _, cx| cx.notify()),
            cx.on_release(move |_, cx| motion::drop_layer(id, cx)),
        ];
        Self {
            model,
            shift: 0.,
            editor: None,
            widths: BubbleWidths::default(),
            now,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for TimelinePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.model.update(cx, |model, _| model.place_card()) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        // The rows record where their rings and dots go as they are laid out.
        motion::layer(window, cx);
        let model = self.model.read(cx);
        let scroller = model.scroller().clone();
        let rows = self.model.clone();
        let shift = self.shift;
        let editor = self.editor.clone();
        let widths = self.widths.clone();
        let now = self.now.clone();
        // With no row to stand under (the only turn was undone) the lines stand alone at the top.
        let alone = {
            let model = self.model.read(cx);
            model.rows().is_empty()
                && matches!(model.phase(), ThreadPhase::Ready)
                && super::now::shows(model)
        }
        .then(|| {
            div()
                .id("now-alone")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_y_scroll()
                .pt(px(TOP_INSET))
                .px(px(ROW_PAD))
                .child(now_lane(&now, shift))
        });
        let list = Timeline::new("timeline-list", scroller, move |ix, window, cx| {
            render_row(&rows, ix, shift, editor.as_ref(), &widths, &now, window, cx)
        })
        .rows(ROW_PAD, crate::design::tokens::scale::space(ROW_GAP))
        .insets(TOP_INSET, 24.);
        div().relative().size_full().child(list).children(alone)
    }
}

/// The open thread's view.
pub struct ThreadView {
    model: Entity<ThreadModel>,
    focus: FocusHandle,
    composer: Option<Entity<ComposerView>>,
    /// The timeline's list (CP8.10: a view of its own, reused while things move).
    pane: Entity<TimelinePane>,
    /// The lines under the newest row (CP12.4).
    now: Entity<ThreadNow>,
    /// The timeline's area in the window (read as it is laid out): the navigator's room and the
    /// pointer's place on its strip.
    area: Bounds<Pixels>,
    /// The navigator's mark under the pointer or chosen with the keys.
    nav_active: Option<usize>,
    /// The navigator strip's Tab stop.
    nav_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    /// Redraws once a second while a work group counts its seconds; there is none otherwise.
    ticker: Option<Task<()>>,
    /// How far the text column (and the composer) sits left of the centre, to make room for the
    /// details card while the sidebar is hidden (CP8.10, the workspace's `details::lane_shift`).
    lane_shift: f32,
    /// The find bar (`Ctrl+F`, CP10.7), made the first time it opens and kept (its query stays).
    find_bar: Option<Entity<FindBar>>,
    /// The editor of the sent message being edited (CP11.17), for as long as the model has one.
    editor: Option<MessageEditor>,
}

/// The view that edits a sent message, made for one [`super::model::editing::Editing`] (its `id`).
struct MessageEditor {
    id: u64,
    view: Entity<ComposerView>,
    _subscriptions: [Subscription; 2],
}

impl Focusable for ThreadView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ThreadView {
    /// The view of `model`, with `composer` under the timeline.
    pub fn new(
        model: Entity<ThreadModel>,
        composer: Option<Entity<ComposerView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scroller = model.read(cx).scroller().clone();
        let subscriptions = vec![
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.tick(cx);
                this.sync_editor(window, cx);
                cx.notify();
            }),
            // The list notifies on every scroll: redraw (the jump button) and load older rows
            // when the top comes near.
            cx.observe(&scroller, |this, _, cx| {
                this.maybe_load_older(cx);
                cx.notify();
            }),
            // A theme can change the fonts and their sizes: the heights the list measured for
            // rows out of view are stale then (it re-measures on a width change by itself).
            cx.observe_global::<crate::theme::Active>(|this, cx| {
                let scroller = this.model.read(cx).scroller().clone();
                scroller.update(cx, |list, cx| list.remeasure(cx));
            }),
        ];
        let focus = cx.focus_handle();
        model.update(cx, |model, _| model.set_selection_home(focus.clone()));
        let now = {
            let model = model.clone();
            let asks = composer.as_ref().map(|view| view.read(cx).model().clone());
            gpui_kit::AppContext::new(cx, |cx| ThreadNow::new(model, asks, cx))
        };
        let pane = {
            let (model, now) = (model.clone(), now.clone());
            gpui_kit::AppContext::new(cx, |cx| TimelinePane::new(model, now, cx))
        };
        // A composer that sat under another thread's moved column starts centred, as this view
        // does (the workspace moves both again if the card needs it).
        if let Some(composer) = &composer {
            composer.update(cx, |c, cx| c.set_lane_shift(0., cx));
        }
        let mut view = Self {
            model,
            focus,
            composer,
            pane,
            now,
            area: Bounds::default(),
            nav_active: None,
            nav_focus: cx.focus_handle().tab_stop(true),
            _subscriptions: subscriptions,
            ticker: None,
            lane_shift: 0.,
            find_bar: None,
            editor: None,
        }
        .ticking_from_the_start(cx);
        view.sync_editor(window, cx);
        view
    }

    /// Makes the editor of the message the model says is edited, or drops it when the edit is over.
    /// It is kept, with what was written in it, while its new turn has yet to store its prompt: the
    /// model may give the edit back.
    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let (editing, drawn) = (model.editing().cloned(), model.editing_ix().is_some());
        if let Some(editor) = &self.editor {
            // It leaves the screen with the keyboard in it: the message box has it next.
            if !drawn && editor.view.read(cx).has_focus(window, cx) {
                match &self.composer {
                    Some(composer) => composer.read(cx).input().clone().update(cx, |input, cx| {
                        input.focus(window, cx);
                    }),
                    None => window.focus(&self.focus, cx),
                }
            }
        }
        if editing.as_ref().map(|e| e.id) == self.editor.as_ref().map(|e| e.id) {
            return;
        }
        let model = self.model.read(cx);
        let edited = model.editing_ix().and_then(|ix| model.rows().get(ix));
        let width = edited.and_then(|row| self.pane.read(cx).widths.borrow().get(&row.key).copied());
        self.editor = editing.map(|editing| {
            let (thread, backend) = (self.model.clone(), self.model.read(cx).backend());
            let key = editing.sent.session.clone();
            let model = gpui_kit::AppContext::new(cx, |cx| {
                ComposerModel::new(Target::Edit(editing.sent), backend, Some(thread), cx)
            });
            let view = gpui_kit::AppContext::new(cx, |cx| {
                let mut view = ComposerView::new(model, key, Some(editing.typed), window, cx);
                view.set_bubble_width(width);
                view
            });
            let subscriptions = [
                // Its row grows and shrinks with it.
                cx.observe(&view, |this, _, cx| {
                    this.model.update(cx, |m, cx| m.remeasure_edited(cx));
                }),
                // Its toasts go the way of the message box's. Its text is no draft.
                cx.subscribe(&view, |this, _, event: &ComposerViewEvent, cx| {
                    if let (
                        ComposerViewEvent::Notice(_) | ComposerViewEvent::Discarded { .. },
                        Some(composer),
                    ) = (event, &this.composer)
                    {
                        composer.update(cx, |_, cx| cx.emit(event.clone()));
                    }
                }),
            ];
            MessageEditor {
                id: editing.id,
                view,
                _subscriptions: subscriptions,
            }
        });
        let view = self.editor.as_ref().map(|editor| editor.view.clone());
        self.pane.update(cx, |pane, cx| {
            pane.editor = view;
            cx.notify();
        });
    }

    /// The lines under the newest row: what still runs or waits.
    pub fn now(&self) -> &Entity<ThreadNow> {
        &self.now
    }

    /// The editor of the sent message being edited (tests).
    pub fn editor(&self) -> Option<&Entity<ComposerView>> {
        self.editor.as_ref().map(|editor| &editor.view)
    }

    /// The editor on the screen, while it can still take something: files dropped on the thread
    /// go to it, and it is kept when the thread is left.
    pub fn open_editor(&self, cx: &App) -> Option<&Entity<ComposerView>> {
        let editor = self.editor()?;
        let open = self.model.read(cx).editing_ix().is_some()
            && !editor.read(cx).model().read(cx).sending();
        open.then_some(editor)
    }

    /// The edit to go on with when the thread is opened again: its text and chips, if they were
    /// changed ([`ThreadModel::go_on_editing`]).
    pub fn unsent_edit(&self, cx: &App) -> Option<UnsentEdit> {
        let model = self.model.read(cx);
        let Some(editor) = self.open_editor(cx) else {
            return model.unsent_edit().cloned();
        };
        let sent = model.editing()?.sent.clone();
        let typed = editor.read(cx).typed(cx);
        (typed.text != sent.text).then_some(UnsentEdit { sent, typed })
    }

    /// `Ctrl+F`: opens the find bar over the timeline (or, open already, selects its query) and
    /// puts the keyboard in it.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = match &self.find_bar {
            Some(bar) => bar.clone(),
            None => {
                let model = self.model.clone();
                let bar =
                    gpui_kit::AppContext::new(cx, |cx| FindBar::new(model, window, cx));
                let subscription =
                    cx.subscribe_in(&bar, window, |this, _, event: &FindBarEvent, window, cx| {
                        match event {
                            // The keyboard comes back to the thread, which stays where it is.
                            FindBarEvent::Closed => {
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }
                        }
                    });
                self._subscriptions.push(subscription);
                self.find_bar = Some(bar.clone());
                bar
            }
        };
        self.model.update(cx, |m, cx| m.open_find(cx));
        bar.update(cx, |bar, cx| {
            // The query may have been set from outside (the palette's "In threads").
            bar.sync_query(window, cx);
            bar.focus_input(window, cx);
        });
        cx.notify();
    }

    /// The find bar, when it has been opened (tests).
    pub fn find_bar(&self) -> Option<&Entity<FindBar>> {
        self.find_bar.as_ref()
    }

    /// `F3` / `Shift+F3`: the next or previous match; with the bar closed, `F3` opens it.
    fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.read(cx).find_state().is_open() {
            self.open_find(window, cx);
            return;
        }
        self.model.update(cx, |m, cx| m.find_step(forward, cx));
    }

    fn ticking_from_the_start(mut self, cx: &mut Context<Self>) -> Self {
        self.tick(cx);
        self
    }

    /// Starts the once-a-second redraw when a clock on screen counts; it ends itself with the
    /// counting, so an idle thread has no timer.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() || !self.model.read(cx).counting() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let more = this.update(cx, |this, cx| {
                    cx.notify();
                    // The clock ("Working 12s") is in a row: the timeline draws again.
                    this.pane.update(cx, |_, cx| cx.notify());
                    let counting = this.model.read(cx).counting();
                    if !counting {
                        this.ticker = None;
                    }
                    counting
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Whether the once-a-second redraw runs (tests).
    pub fn ticking(&self) -> bool {
        self.ticker.is_some()
    }

    /// The navigator's mark highlighted now (tests).
    pub fn nav_active(&self) -> Option<usize> {
        self.nav_active
    }

    /// The navigator strip's focus (tests).
    pub fn nav_focus_handle(&self) -> FocusHandle {
        self.nav_focus.clone()
    }

    /// Moves the text column and the composer `shift` px left of the centre (0: centred), for
    /// the details card (CP8.10). The workspace sets it as it lays the frame out.
    pub fn set_lane_shift(&mut self, shift: f32, cx: &mut Context<Self>) {
        let shift = shift.max(0.);
        if (self.lane_shift - shift).abs() < 0.01 {
            return;
        }
        self.lane_shift = shift;
        if let Some(composer) = &self.composer {
            composer.update(cx, |c, cx| c.set_lane_shift(shift, cx));
        }
        self.pane.update(cx, |pane, cx| {
            pane.shift = shift;
            cx.notify();
        });
        cx.notify();
    }

    /// The timeline's view (its layer is keyed by it).
    pub fn timeline_pane_id(&self) -> gpui_kit::EntityId {
        self.pane.entity_id()
    }

    /// How far the text column sits left of the centre.
    pub fn lane_shift(&self) -> f32 {
        self.lane_shift
    }

    /// The thread's model.
    pub fn model(&self) -> &Entity<ThreadModel> {
        &self.model
    }

    /// The composer under the timeline.
    pub fn composer(&self) -> Option<&Entity<ComposerView>> {
        self.composer.as_ref()
    }

    /// Asks for an older page when the top of the list is near the first loaded row.
    pub fn maybe_load_older(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let top = model.scroller().read(cx).logical_scroll_top().item_ix;
        if top < LOAD_MARGIN && model.has_older() && !model.loading_older() {
            self.model.update(cx, |model, cx| model.load_older(cx));
        }
    }

    /// t3code's `ScrollToEndButton` (`TimelineOverlays.tsx`): an `xs` glass pill with a chevron
    /// floating over the rows. GPUI has no backdrop blur, so the ground is opaque: the `card`
    /// colour (a step above the page in both themes; the page's own `background` was darker than
    /// the thread in dark), with the `input` edge (`border` was invisible on it in dark, CP8.4
    /// review) and a small shadow; under the pointer the edge darkens (findings 14: it was
    /// see-through; 35: the text under it took the pointer, so the cursor was a caret: the pill
    /// keeps the pointer from what is under it, but not the wheel, and asks for the hand).
    fn scroll_to_end_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let model = self.model.clone();
        let hover_border = palette.muted_foreground.hsla().opacity(0.6);
        let surface = palette.background.hsla();
        // The text under it fades out, so the pill lies on no line that reads (CP12.8).
        let fade = div()
            .id("jump-fade")
            .absolute()
            .left_0()
            // Clear of the scrollbar.
            .right(px(16.))
            .bottom_0()
            .h(px(JUMP_FADE))
            .bg(linear_gradient(
                180.,
                linear_color_stop(surface.opacity(0.), 0.),
                linear_color_stop(surface, 0.75),
            ))
            .probe();
        let pill = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.))
            .flex()
            .justify_center()
            // Centred over the text column, wherever it sits (CP8.10).
            .pr(px(2. * self.lane_shift))
            .child(
                div()
                    .id("jump-to-latest")
                    .control(Role::Button, "Scroll to end", palette.ring.hsla())
                    // Hides the text under it from the pointer, but not from the wheel: turning it over
                    // the pill scrolls the thread (`design::scroll`).
                    .block_mouse_except_scroll()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(button::Size::Xs.height().as_f32()))
                    .px(px(10.))
                    .rounded_full()
                    .border_1()
                    .border_color(palette.input.hsla())
                    .bg(palette.card.hsla())
                    .shadow_sm()
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.foreground.hsla())
                    .hover(move |s| s.border_color(hover_border))
                    .child(
                        icon(IconName::ChevronDown)
                            .with_size(KitSize::Size(px(14.)))
                            .text_color(palette.muted_foreground.hsla()),
                    )
                    .child("Scroll to end")
                    .on_click(move |_, _, cx| {
                        model.update(cx, |m, cx| m.scroll_to_end(cx));
                    })
                    .probe(),
            );
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(JUMP_FADE))
            .child(fade)
            .child(pill)
            .into_any_element()
    }

    /// The find bar in its band at the timeline's top ([`find::BAND`]), its right edge on the text
    /// column's (so it never covers the details card beside the column), while it is open.
    fn find_overlay(&self, cx: &App) -> Option<AnyElement> {
        let bar = self.find_bar.clone()?;
        if !self.model.read(cx).find_state().is_open() {
            return None;
        }
        let width = self.area.size.width.as_f32();
        let right = if width > 0. {
            let room = (width - 2. * self.lane_shift).max(0.);
            let lane = LANE.min((room - 2. * ROW_PAD).max(0.));
            (width - (room + lane) / 2.).max(find::INSET)
        } else {
            find::INSET
        };
        Some(
            div()
                .id("find-overlay")
                .absolute()
                .top(px(find::INSET))
                .right(px(right))
                .left(px(find::INSET))
                .flex()
                .justify_end()
                // The pointer reaches the rows beside the bar, not under it.
                .child(div().id("find-bar-box").occlude().child(bar).probe())
                .into_any_element(),
        )
    }

    /// The message navigator at the left of the timeline ([`nav`]), when it has two marks or more
    /// and room left of the text column.
    fn navigator(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let area = self.area;
        let model = self.model.read(cx);
        // Every message, loaded or not (CP10.4).
        let users = model.marks();
        let count = users.len();
        let shift = self.lane_shift;
        if !nav::shows_shifted(count, area.size.width.as_f32(), shift) {
            self.nav_active = None;
            return None;
        }
        let rows: Vec<Option<usize>> = users.iter().map(|m| m.ix()).collect();
        let visible = model.scroller().read(cx).visible_range();
        let current = visible
            .as_ref()
            .and_then(|v| nav::current_index(v, &rows));
        let focused = self.nav_focus.is_focused(window);
        // Focused from the keyboard with nothing chosen: the message being read (a click
        // focuses it too, and leaves nothing chosen).
        if focused && window.last_input_was_keyboard() && self.nav_active.is_none() {
            self.nav_active = current.or(Some(0));
        }
        let active = self.nav_active.filter(|a| *a < count);
        let palette = cx.design_theme().palette;
        let height = nav::strip_height(count, area.size.height.as_f32());
        let top = ((area.size.height.as_f32() - height) / 2.).max(0.);
        let hit =
            nav::HIT_WIDTH.min(nav::gutter_shifted(area.size.width.as_f32(), shift) - nav::LEFT);
        // The strip reaches 4 px past its end marks so they are easy to point at.
        const REACH: f32 = 4.;
        let strip_top = area.origin.y.as_f32() + top;
        let named = active
            .or(current)
            .and_then(|i| model.mark_card(&users[i], cx))
            .map(|(title, _)| title)
            .unwrap_or_else(|| "User message".to_string());
        // Always beside the marks, like t3code's, over the text column if need be (the user's
        // decision, 2026-12-02), kept inside the area (`nav::card_width`, `nav::card_centre`).
        let card_width = nav::card_width(area.size.width.as_f32());
        let card = active.and_then(|i| {
            let (title, reply) = model.mark_card(&users[i], cx)?;
            let centre =
                nav::card_centre(top + nav::mark_top(i, count, height), area.size.height.as_f32());
            Some((centre, card_width, title, reply))
        });
        let marks = (0..count).map(|i| {
            let distance = active.map(|a| a.abs_diff(i));
            let scale = nav::mark_scale(distance, active.is_none() && current == Some(i));
            let in_view = visible
                .as_ref()
                .is_some_and(|v| nav::turn_visible(i, &rows, v));
            let color = if distance == Some(0) {
                palette.muted_foreground.hsla().opacity(0.6)
            } else if in_view {
                palette.foreground.hsla().opacity(0.55)
            } else {
                palette.muted_foreground.hsla().opacity(0.25)
            };
            div()
                .id(("nav-mark", i))
                .absolute()
                .left_0()
                .top(px(REACH + nav::mark_top(i, count, height) - nav::MARK_HEIGHT / 2.))
                .w(px(nav::MARK_WIDTH * scale))
                .h(px(nav::MARK_HEIGHT))
                .rounded_full()
                .bg(color)
                .probe()
        });
        let this = cx.weak_entity();
        let (on_move, on_hover, on_key, on_click) =
            (this.clone(), this.clone(), this.clone(), this.clone());
        let click_keys = users;
        let key_keys = click_keys.clone();
        let strip = div()
            .id("navigator")
            .track_focus(&self.nav_focus)
            .named(Role::Button, format!("Jump to message: {named}"))
            .absolute()
            .left(px(nav::LEFT))
            .top(px(top - REACH))
            .w(px(hit))
            .h(px(height + 2. * REACH))
            .cursor_pointer()
            .when(focused && window.last_input_was_keyboard(), |d| {
                d.shadow(crate::design::a11y::ring(palette.ring.hsla()))
                    .rounded(px(4.))
            })
            .children(marks)
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                let y = event.position.y.as_f32() - strip_top;
                let _ = on_move.update(cx, |view, cx| {
                    let at = nav::index_at(count, height, y);
                    if view.nav_active != at {
                        view.nav_active = at;
                        cx.notify();
                    }
                });
            })
            .on_hover(move |hovered, window, cx| {
                if !*hovered {
                    let _ = on_hover.update(cx, |view, cx| {
                        // The pointer left: the card goes, unless the keys chose the mark.
                        if !(view.nav_focus.is_focused(window) && window.last_input_was_keyboard())
                        {
                            view.nav_active = None;
                            cx.notify();
                        }
                    });
                }
            })
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let _ = on_key.update(cx, |view, cx| {
                    let now = view.nav_active.or(current).unwrap_or(0);
                    let next = match event.keystroke.key.as_str() {
                        "up" => now.saturating_sub(1),
                        "down" => (now + 1).min(count - 1),
                        "home" => 0,
                        "end" => count - 1,
                        "enter" | "space" => {
                            if let Some(mark) = key_keys.get(now) {
                                view.model.update(cx, |m, cx| m.jump_to(mark, cx));
                            }
                            now
                        }
                        _ => return,
                    };
                    view.nav_active = Some(next);
                    cx.stop_propagation();
                    cx.notify();
                });
            })
            // a11y: named above; Enter and Space click the focused strip.
            .on_click(move |_, window, cx| {
                let _ = on_click.update(cx, |view, cx| {
                    let chosen = view.nav_active.or(current);
                    if let Some(mark) = chosen.and_then(|i| click_keys.get(i)) {
                        view.model.update(cx, |m, cx| m.jump_to(mark, cx));
                    }
                    if !window.last_input_was_keyboard() {
                        view.nav_active = None;
                    }
                    cx.notify();
                });
            })
            .probe();
        let card = card.map(|(centre, width, title, reply)| {
            // Centred on its mark (moved in at the area's ends): a line of no height there, the
            // card on its middle. No `occlude` and no handlers: clicks and the wheel reach the
            // text under it.
            div()
                .absolute()
                .left(px(nav::LEFT + nav::CARD_LEFT))
                .top(px(centre))
                .h(px(0.))
                .flex()
                .items_center()
                .child(
                    div()
                        .id("nav-card")
                        .w(px(width))
                        .p(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(palette.border.hsla())
                        .bg(palette.popover.hsla())
                        .shadow_xl()
                        .text_size(text::SM.size())
                        .line_height(text::SM.line_height())
                        .child(
                            div()
                                .id("nav-card-title")
                                .weight_medium()
                                .text_color(palette.popover_foreground.hsla())
                                .truncate()
                                .child(title)
                                .probe(),
                        )
                        .when_some(reply, |d, reply| {
                            d.child(
                                div()
                                    .id("nav-card-reply")
                                    .mt(px(4.))
                                    .text_color(palette.muted_foreground.hsla())
                                    .line_clamp(3)
                                    .text_ellipsis()
                                    .child(reply)
                                    .probe(),
                            )
                        })
                        .probe(),
                )
        });
        Some(
            div()
                .id("navigator-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .child(strip)
                .children(card)
                .into_any_element(),
        )
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let model = self.model.read(cx);
        let phase = model.phase().clone();
        let scroller = model.scroller().clone();
        let scrolled_up = scroller.read(cx).is_scrolled_up();
        let finding = model.find_state().is_open();
        // The frame keeps the last page while a thread's history is read (CP12.8): a view that is
        // still reading has been waited for, and says so.
        let reading = phase == ThreadPhase::Loading && model.rows().is_empty();

        let timeline = match phase {
            ThreadPhase::Failed(why) => {
                let model = self.model.clone();
                EmptyState::new("thread-failed", "Could not open this thread")
                    .icon(IconName::CircleAlert)
                    .description(sentence(&why))
                    .child(
                        Button::new("thread-retry", "Try again")
                            .variant(Variant::Outline)
                            .size(button::Size::Sm)
                            .on_click(move |_, _, cx| model.update(cx, |m, cx| m.reload_failed(cx))),
                    )
                    .into_any_element()
            }
            ThreadPhase::Loading | ThreadPhase::Ready => {
                let pane = self.pane.clone();
                let pane_id = pane.entity_id();
                let list = motion::embed(
                    pane,
                    gpui_kit::StyleRefinement::default().size_full(),
                    window,
                    cx,
                );
                let this = cx.weak_entity();
                let navigator = self.navigator(window, cx);
                let placing = self.model.read(cx).find_state().placing().then(|| self.model.downgrade());
                div()
                    .id("timeline")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    // The find bar has a band of its own: the conversation is below it.
                    .when(finding, |d| d.pt(px(find::BAND)))
                    // Where the timeline is: the navigator's room is decided from it.
                    .child(
                        canvas(
                            move |bounds, _, cx| {
                                let _ = this.update(cx, |view, cx| {
                                    if view.area != bounds {
                                        view.area = bounds;
                                        cx.notify();
                                    }
                                });
                                // After this frame, when the list has its place below the bar.
                                if let Some(model) = placing {
                                    cx.defer(move |cx| {
                                        let _ = model.update(cx, |m, cx| m.find_placed(cx));
                                    });
                                }
                            },
                            |_, _, _, _| {},
                        )
                        // From the very top, over the find bar's band too: the navigator is
                        // placed from there, and an absolute child without a place starts after
                        // the padding.
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .child(list)
                    // The rows' rings and dots, over the rows and under the navigator, the
                    // scroll button and the composer (CP8.10).
                    .child(motion::painter(pane_id))
                    .when(reading, |d| d.child(reading_line(&palette)))
                    .children(navigator)
                    .when(scrolled_up, |d| d.child(self.scroll_to_end_button(cx)))
                    .when_some(self.find_overlay(cx), |d, bar| d.child(bar))
                    .probe()
                    .into_any_element()
            }
        };

        div()
            .id("thread")
            .key_context(find::THREAD_CONTEXT)
            .track_focus(&self.focus)
            // `Ctrl+F` with the focus anywhere in the thread (the workspace answers it elsewhere).
            .on_action(cx.listener(|this, _: &crate::keymap::FindInThread, window, cx| {
                this.open_find(window, cx)
            }))
            // The same key in a text field (the message box, the find bar's own input): GPUI
            // Kit's fields send it on as their search action, which ours do not handle.
            .on_action(
                cx.listener(|this, _: &gpui_kit::component::input::Search, window, cx| {
                    this.open_find(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &find::FindNext, window, cx| {
                this.find_step(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &find::FindPrevious, window, cx| {
                this.find_step(false, window, cx)
            }))
            // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
            .on_mouse_down(MouseButton::Right, crate::menu::on_selection)
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(palette.background.hsla())
            .text_color(palette.foreground.hsla())
            // t3code's chat text: `text-sm` (14 px), at the conversation's size (v0.5.1).
            .text_size(text::CHAT.size())
            .line_height(text::CHAT.line_height())
            .child(timeline)
            .when_some(self.composer.clone(), |d, composer| d.child(composer))
            .probe()
    }
}

/// In the middle of a thread's page while its history is still being read.
pub(crate) fn reading_line(palette: &Palette) -> impl IntoElement + use<> {
    div()
        .id("thread-loading")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .text_color(palette.muted_foreground.hsla())
        .child(motion::spinner("thread-loading-ring", 14.))
        .child(
            div()
                .id("thread-loading-text")
                .named(Role::Status, LOADING)
                .child(LOADING)
                .probe_text(LOADING),
        )
        .probe()
}

/// The find highlights' fills: every match, and the current one (the warning accent, as an
/// editor's find marks matches in amber; the text stays readable over both in either theme).
pub fn find_colors(cx: &App) -> (gpui_kit::Hsla, gpui_kit::Hsla) {
    let warning = cx.design_theme().palette.warning.hsla();
    (warning.opacity(0.25), warning.opacity(0.6))
}

/// The time a message was written, as t3code's hover shows it (`6:25 PM`, local time).
pub fn time_label(at_ms: i64) -> String {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_millis_opt(at_ms)
        .single()
        .map(|t| t.format("%-I:%M %p").to_string())
        .unwrap_or_default()
}

/// [`time_label`] for a line that stays in the history (a compaction's divider): the time alone
/// on the day of `now_ms`, with the date before it on another day (`Dec 14, 6:25 PM`), since the
/// divider is read days later without a hover.
pub fn day_time_label(at_ms: i64, now_ms: i64) -> String {
    use chrono::TimeZone as _;
    let local = |ms| chrono::Local.timestamp_millis_opt(ms).single();
    match (local(at_ms), local(now_ms)) {
        (Some(at), Some(now)) if at.date_naive() != now.date_naive() => {
            at.format("%b %-d, %-I:%M %p").to_string()
        }
        _ => time_label(at_ms),
    }
}

type BubbleWidths = Rc<RefCell<HashMap<u64, Pixels>>>;

/// One row, in the content lane. The row is read in place (a card's output and diff are not
/// copied per frame). The lane is centred in the row, or `shift` px left of the centre (CP8.10).
fn render_row(
    model: &Entity<ThreadModel>,
    ix: usize,
    shift: f32,
    editor: Option<&Entity<ComposerView>>,
    widths: &BubbleWidths,
    now: &Entity<ThreadNow>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // The row's parsed markdown, made the first time it is drawn and kept (see `Row::held`). A
    // closed reasoning row draws none of it: it is not parsed until it is opened.
    let draws_text = model.read(cx).rows().get(ix).is_some_and(|row| {
        !matches!(row.kind, RowKind::Reasoning { open: false, .. })
    });
    let held = if draws_text {
        model.update(cx, |m, cx| m.held(ix, cx))
    } else {
        None
    };
    // Find in the thread (CP10.7): the row's matches highlighted in its text, when the bar is
    // open (a no-op otherwise, and when nothing changed since the last frame).
    if model.read(cx).find_state().is_open() {
        let (soft, strong) = find_colors(cx);
        model.update(cx, |m, cx| m.paint_find(ix, soft, strong, cx));
    }
    // Shows the row's hover actions while one of them has the keyboard (t3code's
    // `focus-within:opacity-100`): kept per row while it is drawn.
    let key_now = model.read(cx).rows().get(ix).map(|r| r.key as usize);
    let actions_focus = key_now.map(|key| {
        window
            .use_keyed_state(("actions-focus", key), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone()
    });
    let actions_shown = actions_focus
        .as_ref()
        .is_some_and(|h| h.contains_focused(window, cx) && window.last_input_was_keyboard());
    // Who draws a reply's actions, and the hover state the reply and its footer share (CP12.8).
    let turn = model.read(cx).rows().get(ix).and_then(|row| match row.kind {
        RowKind::Assistant { .. } => Some(model.read(cx).reply_actions(ix)),
        RowKind::Footer(_) => Some(ReplyActions::Footer(row.key)),
        _ => None,
    });
    let turn_hover = match turn {
        Some(ReplyActions::Footer(footer)) => {
            Some(turn_actions::hover_state(footer, window, cx))
        }
        _ => None,
    };
    let cx: &App = cx;
    let Some(row) = model.read(cx).rows().get(ix) else {
        return div().into_any_element();
    };
    let key = row.key as usize;
    let actions = Actions {
        focus: actions_focus,
        shown: actions_shown,
    };
    // The sign that the reply is still being produced, under the newest row (finding 36).
    let producing = model.read(cx).activity_row() == Some(row.key);
    let retrying = (model.read(cx).retry_row() == Some(row.key))
        .then(|| model.read(cx).request_retry())
        .flatten();
    // Under the newest row: what still runs or waits (CP12.4). Outside the row, so it is not
    // dimmed with it while an earlier message is edited.
    let under = (ix + 1 == model.read(cx).rows().len() && super::now::shows(model.read(cx)))
        .then(|| now.clone());
    // The message being edited is its editor; what sending it would delete is dimmed.
    let edited = editor.zip(model.read(cx).editing_ix());
    let editor = edited.filter(|(_, at)| *at == ix).map(|(view, _)| view);
    let dimmed_by = edited.filter(|(_, at)| *at < ix).map(|(view, _)| view);
    let content = match &row.kind {
        RowKind::User { .. } if editor.is_some() => {
            // The editor has its bubble's width; a message never drawn as one, a bubble's most.
            let measured = editor.is_some_and(|e| e.read(cx).bubble_width().is_some());
            div()
                .id(("user-edit", key))
                .flex()
                .justify_end()
                .child(
                    div()
                        .map(|d| match measured {
                            true => d.max_w(relative(0.8)),
                            false => d.w(relative(0.8)),
                        })
                        .min_w_0()
                        .children(editor.cloned()),
                )
                .probe()
                .into_any_element()
        }
        RowKind::User {
            text,
            images,
            files,
            expanded,
            ..
        } => user_row(model, row, text, images, files, *expanded, held, actions, widths, cx),
        RowKind::Assistant { body } => {
            assistant_row(model, row, body, held, actions, turn, turn_hover, cx)
        }
        RowKind::Reasoning {
            body,
            duration_ms,
            open,
            live,
        } => {
            let (key, toggle, whole) = (row.key, model.clone(), model.clone());
            let thought = Thought {
                key,
                body: Some(body),
                held,
                duration_ms: *duration_ms,
                open: *open,
                live: *live,
            };
            thought_view(
                thought,
                move |cx| toggle.update(cx, |m, cx| m.toggle_reasoning(key, cx)),
                move |cx| whole.read(cx).copy_text(key, cx),
                cx,
            )
        }
        RowKind::Work(group) => cards::work_row(model, row, group, cx),
        RowKind::Footer(footer) => {
            let hover = turn_hover.unwrap_or_else(|| unreachable!("made for every footer"));
            let shown = turn_actions::Shown {
                shown: actions.shown || hover.read(cx).any(),
                focus: actions.focus,
            };
            cards::footer_row(model, row, footer, shown, &hover, cx)
        }
        RowKind::Notice {
            error,
            text,
            compaction,
        } => notice_row(model, row, *error, *compaction, text, cx),
        RowKind::Failure { failure, open } => {
            super::failure::row(model, row.key, failure, *open, cx)
        }
        RowKind::Taint {
            short,
            full,
            count,
            open,
        } => taint_row(model, row, short, full.as_ref(), *count, *open, cx),
        RowKind::Compaction {
            tokens_before,
            tokens_after,
        } => {
            let now_ms = model.read(cx).now_ms();
            compaction_row(row, *tokens_before, *tokens_after, now_ms, cx)
        }
        RowKind::Command { command, text } => command_row(model, row, command, text, cx),
        RowKind::Background(job) => {
            super::background_line::background_line(model, row.key, job, cx)
        }
        RowKind::Skills { names } => {
            let line = skill_chip::loaded_line(row.key, names, cx);
            let (whole, row_key) = (model.clone(), row.key);
            crate::menu::copyable(line, move |cx| whole.read(cx).copy_text(row_key, cx))
                .probe()
                .into_any_element()
        }
    };
    let row = div()
        .id(("row", key))
        .w_full()
        .flex()
        .justify_center()
        // Centred in a row narrowed on the right by twice the shift: `shift` px left of the
        // centre, still at its full width (the workspace moves it only where it fits).
        .pr(px(2. * shift))
        .child(
            div()
                .id(("lane", key))
                .w_full()
                .max_w(px(LANE))
                .min_w_0()
                .child(content)
                // A failed request that is tried again, in the dots' place (CP11.14).
                .when_some(retrying, |d, retry| {
                    d.child(super::retry::retry_row(model, row.key, retry, cx))
                })
                .when(producing, |d| {
                    let color = cx.design_theme().palette.muted_foreground.hsla();
                    // The step the agent is at, where no "Working for" header names it (CP12.12).
                    let step = {
                        let read = model.read(cx);
                        read.step_at_work()
                            .filter(|_| read.step_in_header().is_none())
                            .map(|step| SharedString::from(step.to_string()))
                    };
                    d.child(
                        div()
                            .id("activity")
                            .flex()
                            .pt(px(8.))
                            // The first dot on the edge (CP11.10).
                            .child(
                                div()
                                    .id("activity-dots-box")
                                    .ml(px(-motion::DOTS_PAD))
                                    .child(motion::dots("activity-dots", color))
                                    .probe(),
                            )
                            .when_some(step, |d, step| {
                                d.items_center().child(
                                    div()
                                        .id("activity-step")
                                        .ml(px(8.))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(text::XS.size())
                                        .line_height(text::XS.line_height())
                                        .text_color(color)
                                        .child(step.clone())
                                        .probe_text(step),
                                )
                            })
                            .probe(),
                    )
                })
                .probe(),
        )
        .when_some(dimmed_by, |d, editor| {
            let editor = editor.clone();
            let ground = cx.design_theme().palette.background;
            d.relative().child(
                // a11y: a click beside the editor, whose X and Escape have a name and a key.
                div()
                    .id(("dimmed", key))
                    .absolute()
                    // The space between two rows too.
                    .inset_0()
                    .bg(ground.with_alpha(204).hsla())
                    // The wheel still scrolls the thread.
                    .block_mouse_except_scroll()
                    .on_click(move |_, window, cx| {
                        editor.update(cx, |editor, cx| editor.leave_edit(window, cx));
                    })
                    .probe(),
            )
        })
        .probe()
        .into_any_element();
    let Some(under) = under else {
        return row;
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .child(row)
        .child(now_lane(&under, shift).pt(px(crate::design::tokens::scale::space(ROW_GAP))))
        .into_any_element()
}

/// What still runs or waits, in the lane like the rows above it.
fn now_lane(now: &Entity<ThreadNow>, shift: f32) -> gpui_kit::Div {
    div().flex().w_full().justify_center().pr(px(2. * shift)).child(
        div()
            .id("now-lane")
            .w_full()
            .max_w(px(LANE))
            .min_w_0()
            .child(now.clone())
            .probe(),
    )
}

/// The markdown of a message body: its streamed state, else its held state (a stored message,
/// parsed once), else a stateless view of the text.
pub(super) fn body_view(
    body: &Body,
    held: Option<&Entity<TextViewState>>,
    id: (&'static str, usize),
    cx: &App,
) -> TextView {
    let view = match (body, held) {
        (Body::Live(state), _) | (Body::Text(_), Some(state)) => TextView::new(state),
        (Body::Text(text), None) => TextView::markdown(id, text.clone()),
    };
    markdown::message(view, cx)
}

/// What a row's hover actions need to show for the keyboard too.
struct Actions {
    /// Tracked on the actions' box: it contains the focus when one of its buttons has it.
    focus: Option<FocusHandle>,
    /// One of them has the keyboard: shown without the pointer.
    shown: bool,
}

/// The time and the copy button under a message (and, under a user's message, Retry), shown
/// while the pointer is over it or one of them has the keyboard.
fn message_actions(
    model: &Entity<ThreadModel>,
    row: &Row,
    group: &'static str,
    align_end: bool,
    actions: Actions,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row.key;
    let copy_from = model.clone();
    let retry = matches!(row.kind, RowKind::User { .. });
    let can_retry = retry && model.read(cx).can_retry_prompt(key);
    let retry_model = model.clone();
    let edit = model.read(cx).edit_offer(key).map(|offer| {
        let model = model.clone();
        let tip = offer.err().unwrap_or("Edit message");
        icon_button(("edit-prompt", key as usize), IconName::Pencil, tip)
            .variant(Variant::GhostMuted)
            .size(button::Size::Xs)
            .disabled(offer.is_err())
            .on_click(move |_, _, cx| model.update(cx, |m, cx| m.begin_edit(key, cx)))
    });
    div()
        .id(("actions", key as usize))
        .when_some(actions.focus, |d, focus| d.track_focus(&focus))
        .flex()
        .items_center()
        .gap(px(8.))
        .when(align_end, |d| d.justify_end().pr(px(4.)))
        // Under a reply they start at the edge: the first button's glyph, not its box (CP11.10).
        .when(!align_end, |d| d.ml(px(-button::Size::Xs.inset(true))))
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(palette.muted_foreground.hsla())
        .opacity(if actions.shown { 1. } else { 0. })
        .group_hover(group, |s| s.opacity(1.))
        // t3code's user row: the time, then the actions (`RevertUserMessageButton`, copy).
        .when(retry, |d| d.children(row.at_ms.map(time_label)))
        .when(retry, |d| {
            // Not offered while a turn runs or a retry is on its way (CP8.4, finding 37).
            d.when(can_retry, |d| {
                d.child(
                    icon_button(("retry-prompt", key as usize), IconName::RotateCcw, "Retry")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .on_click(move |_, _, cx| {
                            retry_model.update(cx, |m, cx| m.retry_prompt(key, cx));
                        }),
                )
            })
        })
        .children(edit)
        .child(
            icon_button(
                ("copy-message", key as usize),
                IconName::Copy,
                "Copy message",
            )
            .variant(Variant::GhostMuted)
            .size(button::Size::Xs)
            .on_click(move |_, _, cx| {
                if let Some(item) = copy_from.read(cx).copy_item(key, cx) {
                    cx.write_to_clipboard(item);
                }
            }),
        )
        .when(!retry, |d| d.children(row.at_ms.map(time_label)))
        .probe()
        .into_any_element()
}

/// "Retry from here drops N later turns": the confirmation under a user's message whose Retry
/// would also drop the turns after it, or turns that changed files (CP8.4). The Tauri page asks
/// the same before an edit that cuts later turns.
fn retry_confirmation(model: &Entity<ThreadModel>, key: u64, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let (later, files) = {
        let model = model.read(cx);
        (model.later_prompts(key), model.changed_files_after(key))
    };
    let (confirm, cancel) = (model.clone(), model.clone());
    let mut says = Vec::new();
    if later > 0 {
        says.push(format!(
            "Retry from here also deletes the {} after this message.",
            match later {
                1 => "turn".to_string(),
                n => plural(n, "turn", "turns"),
            }
        ));
    }
    if files > 0 {
        says.push(format!(
            "The {} the agent changed {} as {} now: Retry does not undo {}.",
            match files {
                1 => "file".to_string(),
                n => plural(n, "file", "files"),
            },
            word(files, "stays", "stay"),
            word(files, "it is", "they are"),
            word(files, "it", "them"),
        ));
    }
    let question = Confirm::new("retry-ask", "Retry from here?", "Retry anyway")
        .lines(says)
        .detail_id(("retry-ask-text", key as usize))
        .cancel_id(("retry-cancel", key as usize))
        .accept_id(("retry-anyway", key as usize))
        // The later turns are gone for good.
        .destructive(true)
        .on_cancel(move |_, cx| cancel.update(cx, |m, cx| m.cancel_retry(cx)))
        .on_accept(move |_, cx| confirm.update(cx, |m, cx| m.confirm_retry(cx)));
    div()
        .id(("retry-ask", key as usize))
        .max_w(relative(0.8))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .border_1()
        .border_color(palette.border.hsla())
        .bg(palette.popover.hsla())
        .child(question)
        .probe()
        .into_any_element()
}

/// The files that went with a user message, each a chip with its name and size (the images are
/// thumbnails). `alone`: nothing was typed, so nothing follows them.
fn sent_files(key: usize, files: &[FileChip], alone: bool, palette: &Palette) -> AnyElement {
    div()
        .id(("files", key))
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .min_w_0()
        .when(!alone, |d| d.mb(px(8.)))
        .children(files.iter().enumerate().map(|(i, file)| {
            let size: SharedString = match file.size {
                Some(bytes) => format_size(bytes as usize).into(),
                None => "removed".into(),
            };
            let name: SharedString = file.name.clone().into();
            let tip = name.clone();
            div()
                .id(("sent-file", i))
                .named(
                    gpui_kit::Role::Label,
                    format!("Attached file {name}, {size}"),
                )
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .max_w(px(280.))
                .h(px(28.))
                .px(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border.fade(204).hsla())
                .bg(palette.background.with_alpha(178).hsla())
                .text_color(palette.foreground.hsla())
                .tip(move |window, cx| {
                    crate::design::tooltip::view(tip.clone(), None, window, cx)
                })
                .child(
                    div().flex_shrink_0().child(
                        icon(IconName::FileText)
                            .with_size(KitSize::Size(px(14.)))
                            .text_color(palette.muted_foreground.hsla()),
                    ),
                )
                .child(
                    div()
                        .id(("sent-file-name", i))
                        .min_w_0()
                        // Cut in the middle, so that the kind of file stays and no gap follows.
                        .child(crate::design::MiddleTruncate::new("name", name.clone()))
                        .probe_text(name),
                )
                .child(
                    div()
                        .id(("sent-file-size", i))
                        .flex_shrink_0()
                        .text_color(palette.muted_foreground.hsla())
                        .child(size.clone())
                        .probe_text(size),
                )
                .probe()
        }))
        .probe()
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn user_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    text: &SharedString,
    images: &[Thumb],
    files: &[FileChip],
    expanded: bool,
    held: Option<Entity<TextViewState>>,
    actions: Actions,
    widths: &BubbleWidths,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row.key as usize;
    let measured = (widths.clone(), row.key);
    let long = folds(text);
    let folded = long && !expanded;
    let asked = model.read(cx).retry_asked() == Some(row.key);
    let toggle = model.clone();
    let thumbs = (!images.is_empty()).then(|| {
        div()
            .id(("thumbs", key))
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .mb(px(8.))
            .max_w(px(210.))
            .children(images.iter().enumerate().map(|(i, thumb)| {
                div()
                    .id(("thumb", i))
                    .w(px(101.))
                    .h(px(76.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(palette.border.fade(204).hsla())
                    .bg(palette.background.with_alpha(178).hsla())
                    .child(
                        img(ImageSource::Image(thumb.image.clone()))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .tip({
                        let name = thumb.name.clone();
                        move |window, cx| {
                            crate::design::tooltip::view(name.clone(), None, window, cx)
                        }
                    })
                    .probe()
            }))
            .probe()
    });
    let chips = (!files.is_empty()).then(|| sent_files(key, files, text.is_empty(), &palette));
    div()
        .id(("user", key))
        .group("user-row")
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.))
        .child(
            div()
                .id(("user-bubble", key))
                // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
                .on_mouse_down(MouseButton::Right, message_menu(model, row.key))
                .max_w(relative(0.8))
                .min_w_0()
                .relative()
                .p(px(12.))
                .rounded(px(16.))
                .bg(palette.message_surface.hsla())
                .text_color(palette.message_foreground.hsla())
                .child(
                    canvas(
                        move |bounds, _, _| {
                            measured.0.borrow_mut().insert(measured.1, bounds.size.width);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .when_some(thumbs, |d, thumbs| d.child(thumbs))
                .when_some(chips, |d, chips| d.child(chips))
                .when(!text.is_empty(), |d| {
                    let view = match &held {
                        Some(state) => TextView::new(state),
                        None => TextView::markdown(("user-text", key), text.clone()),
                    };
                    let view = markdown::user_message(view, cx);
                    let view = markdown::folding(view, text, model, row.key, cx);
                    let surface = palette.message_surface.hsla();
                    d.child(folding_text(("user-text-box", key), view, folded, surface))
                })
                .when(long, |d| {
                    d.child(fold_toggle(
                        ("fold-row", key),
                        ("fold", key),
                        expanded,
                        move |_, _, cx| {
                            toggle.update(cx, |m, cx| m.toggle_fold(key as u64, cx));
                        },
                    ))
                })
                .probe(),
        )
        .when(asked, |d| d.child(retry_confirmation(model, row.key, cx)))
        .child(message_actions(model, row, "user-row", true, actions, cx))
        .probe()
        .into_any_element()
}

/// A user message's text in its bubble: whole, or `folded` to its first [`FOLD_LINES`] lines,
/// fading into the bubble (`surface`) at the bottom (t3code's `max-h-44` with a 1.75rem fade
/// mask). Whether a message folds is [`folds`]: the timeline's user rows and the composer's
/// queued prompts both draw through here, so a prompt folds the same before and after it is sent.
pub(crate) fn folding_text(
    id: impl Into<gpui_kit::ElementId>,
    view: TextView,
    folded: bool,
    surface: gpui_kit::Hsla,
) -> impl IntoElement {
    div()
        .id(id)
        .relative()
        .child(if folded {
            view.max_lines(FOLD_LINES)
        } else {
            view
        })
        .when(folded, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(28.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(surface.opacity(0.), 0.),
                        linear_color_stop(surface, 1.),
                    )),
            )
        })
        .probe()
}

/// The "Show more" / "Show less" button under a long message ([`folding_text`]), at the right of
/// its own row `row_id`.
pub(crate) fn fold_toggle(
    row_id: impl Into<gpui_kit::ElementId>,
    button_id: impl Into<gpui_kit::ElementId>,
    expanded: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(row_id)
        .mt(px(6.))
        .flex()
        .justify_end()
        .child(
            Button::new(button_id, if expanded { "Show less" } else { "Show more" })
                .variant(Variant::GhostMuted)
                .size(button::Size::Xs)
                .on_click(on_click),
        )
        .probe()
}

/// A reply. Its turn's last one has its actions in the turn's footer row (`turn_actions`), shown
/// while the pointer is here too; one between tool calls has none.
#[allow(clippy::too_many_arguments)]
fn assistant_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    body: &Body,
    held: Option<Entity<TextViewState>>,
    actions: Actions,
    turn: Option<ReplyActions>,
    turn_hover: Option<Entity<turn_actions::TurnHover>>,
    cx: &App,
) -> AnyElement {
    let key = row.key as usize;
    let own = (turn == Some(ReplyActions::Own))
        .then(|| message_actions(model, row, "assistant-row", false, actions, cx));
    div()
        .id(("assistant", key))
        .group("assistant-row")
        .when_some(turn_hover, |d, hover| {
            d.on_hover(turn_actions::watch(&hover, turn_actions::Part::Reply))
        })
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .id(("assistant-body", key))
                // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
                .on_mouse_down(MouseButton::Right, message_menu(model, row.key))
                .min_w_0()
                .child(markdown::folding(
                    body_view(body, held.as_ref(), ("message", key), cx),
                    &body.text(cx),
                    model,
                    row.key,
                    cx,
                ))
                .probe(),
        )
        .children(own)
        .probe()
        .into_any_element()
}

/// Right-click on a message: Copy for a selection, and Copy message (its markdown).
fn message_menu(
    model: &Entity<ThreadModel>,
    key: u64,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
    let model = model.clone();
    move |event, window, cx| {
        let whole = model.read(cx).copy_item(key, cx);
        let selected = crate::menu::selected_anywhere(window, cx);
        let items = crate::menu::message_items(selected, whole);
        crate::menu::at_press(items, event, window, cx);
    }
}

/// What the model thought, as a row: the thread's own, or one in a subagent's timeline.
pub(super) struct Thought<'a> {
    /// No other row's (element ids).
    pub key: u64,
    /// Drawn when it is open.
    pub body: Option<&'a Body>,
    pub held: Option<Entity<TextViewState>>,
    pub duration_ms: Option<u64>,
    pub open: bool,
    pub live: bool,
}

/// `toggle` opens and closes it; `whole` is its text, for Copy all.
pub(super) fn thought_view(
    thought: Thought,
    toggle: impl Fn(&mut App) + 'static,
    whole: impl Fn(&App) -> Option<String> + 'static,
    cx: &App,
) -> AnyElement {
    let Thought {
        key,
        body,
        held,
        duration_ms,
        open,
        live,
    } = thought;
    let palette = cx.design_theme().palette;
    let muted = palette.muted_foreground.hsla();
    // While the model thinks, the row wears the shine's base, so the brain and the chevron match
    // the label the shine sweeps (the base can be dimmer than muted text, where a theme's muted
    // text is too close to its text for the band to show: `motion::shine_colors`).
    let (shine_base, shine) = motion::shine_colors(&palette);
    let ink = if live { shine_base.hsla() } else { muted };
    div()
        .id(("reasoning", key as usize))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .id(("reasoning-toggle", key as usize))
                .control(
                    gpui_kit::Role::Button,
                    reasoning_label(live, duration_ms),
                    palette.ring.hsla(),
                )
                .aria_expanded(open)
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(text::SM.size())
                .line_height(text::SM.line_height())
                .text_color(ink)
                .hover(|s| s.text_color(palette.foreground.hsla()))
                .on_click(move |_, _, cx| toggle(cx))
                .child(
                    div()
                        .id(("reasoning-icon", key as usize))
                        .w(px(ICON_BOX))
                        .mr(px(ICON_GAP - 6.))
                        .flex_shrink_0()
                        .child(icon(IconName::Brain).with_size(KitSize::Size(px(14.))))
                        .probe(),
                )
                .child(if live {
                    // t3code's shine sweeps the label while the model thinks.
                    motion::shimmer(
                        ("reasoning-shine", key as usize),
                        reasoning_label(live, duration_ms),
                        shine_base.hsla(),
                        shine.hsla(),
                    )
                    .into_any_element()
                } else {
                    reasoning_label(live, duration_ms).into_any_element()
                })
                .child(
                    icon(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .with_size(KitSize::Size(px(14.))),
                )
                .probe(),
        )
        .when_some(body.filter(|_| open), |d, body| {
            d.child(
                crate::menu::copyable(
                    div()
                        .id(("reasoning-body", key as usize))
                        .map(|d| edge::rail(d, palette.border.hsla()))
                        .text_color(muted)
                        .child(
                            div()
                                .id(("reasoning-content", key as usize))
                                .child(
                                    body_view(body, held.as_ref(), ("reasoning-text", key as usize), cx)
                                        .text_color(muted),
                                )
                                .probe(),
                        ),
                    whole,
                )
                .probe(),
            )
        })
        .probe()
        .into_any_element()
}

/// What a `/command` answered, as t3code shows a command's output (`CommandOutputPanel.tsx`): a
/// quiet card with the command above its text, in the mono font so a table stays a table.
fn command_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    command: &SharedString,
    text_: &SharedString,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let dark = cx.design_theme().appearance.is_dark();
    let mono = cx.theme().mono_font_family.clone();
    let key = row.key as usize;
    let block = cards::card_block(model, "command", row.key, cx);
    let whole = model.clone();
    let row_key = row.key;
    let card = div()
        .id(("command-note", key))
        .flex()
        .flex_col()
        .gap(px(6.))
        .w_full()
        .min_w_0()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(12.))
        .border_1()
        // The dark theme's `border` and `muted` are already translucent (white 8% and 3%):
        // taken whole there, or the card is not seen on black.
        .border_color(
            if dark {
                palette.border
            } else {
                palette.border.fade(128)
            }
            .hsla(),
        )
        .bg(if dark {
            palette.muted
        } else {
            palette.muted.fade(32)
        }
        .hsla())
        .child(
            div()
                .id(("command-name", key))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(icon(IconName::Terminal).with_size(KitSize::Size(px(12.))))
                .child(
                    div()
                        .font_family(mono.clone())
                        .child(block.code("command", &command)),
                )
                .probe(),
        )
        .child(
            div()
                .id(("command-text", key))
                .min_w_0()
                .font_family(mono)
                .text_size(text::XS.size())
                .line_height(px(18.))
                .text_color(palette.foreground.hsla())
                .child(block.text("text", text_.clone()))
                .probe(),
        );
    crate::menu::copyable(card, move |cx| whole.read(cx).copy_text(row_key, cx))
        .probe()
        .into_any_element()
}

/// A line about the turn. A failure has the alert icon; a compaction's status line (CP10.4) the
/// fold icon ([`COMPACTION_ICON`]): the core's words carry no emoji.
fn notice_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    error: bool,
    compaction: bool,
    text_: &SharedString,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let color = if error {
        palette.destructive_foreground
    } else {
        palette.muted_foreground
    };
    let glyph = if error {
        Some(IconName::CircleAlert)
    } else if compaction {
        Some(COMPACTION_ICON)
    } else {
        None
    };
    let block = cards::card_block(model, "notice", row.key, cx);
    let whole = model.clone();
    let row_key = row.key;
    let line = div()
        .id(("notice", row.key as usize))
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .text_color(color.hsla())
        .when_some(glyph, |d, glyph| {
            d.child(
                div()
                    .id(("notice-icon", row.key as usize))
                    .w(px(ICON_BOX))
                    .mr(px(ICON_GAP - 6.))
                    .flex_shrink_0()
                    .pt(px(3.))
                    .child(
                        icon(glyph)
                            .with_size(KitSize::Size(px(14.)))
                            .text_color(color.hsla()),
                    )
                    .probe(),
            )
        })
        .child(
            div()
                .id(("notice-text", row.key as usize))
                .flex_1()
                .min_w_0()
                .child(block.text("text", text_.clone()))
                .probe(),
        );
    crate::menu::copyable(line, move |cx| whole.read(cx).copy_text(row_key, cx))
        .probe()
        .into_any_element()
}

/// Yolo ran something after untrusted content (CP11.10): the short line, "×N" for the repeats of
/// one turn, and "Details" for the whole with every source.
fn taint_row(
    model: &Entity<ThreadModel>,
    row: &Row,
    short: &SharedString,
    full: Option<&SharedString>,
    count: u32,
    open: bool,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row.key as usize;
    let block = cards::card_block(model, "notice", row.key, cx);
    let (toggle, whole) = (model.clone(), model.clone());
    let row_key = row.key;
    let head = div()
        .id(("taint-head", key))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(8.))
        .child(
            div()
                .id(("taint-text", key))
                .min_w_0()
                .child(block.text("text", short.clone()))
                .probe(),
        )
        .when(count > 1, |d| {
            d.child(
                div()
                    .id(("taint-count", key))
                    .flex_shrink_0()
                    .child(format!("\u{00D7}{count}"))
                    .probe(),
            )
        })
        .when(full.is_some(), |d| {
            d.child(
                details_toggle(("taint-details", key), open, &palette)
                    .on_click(move |_, _, cx| {
                        toggle.update(cx, |m, cx| m.toggle_notice(row_key, cx));
                    })
                    .probe(),
            )
        })
        .probe();
    let note = div()
        .id(("taint", key))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .text_color(palette.muted_foreground.hsla())
        .child(head)
        .when_some(full.filter(|_| open), |d, full| {
            d.child(
                div()
                    .id(("taint-body", key))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .child(block.text("details", full.clone()))
                    .probe(),
            )
        });
    crate::menu::copyable(note, move |cx| whole.read(cx).copy_text(row_key, cx))
        .probe()
        .into_any_element()
}

/// The icon of a compaction, live and in the history (Lucide `fold-vertical`: the conversation
/// folded to a summary).
pub const COMPACTION_ICON: IconName = IconName::FoldVertical;

/// Where a context compaction happened (CP10.4): a thin rule across the lane with the fold icon,
/// "Context compacted: 231k to 40k tokens" and the time in the middle, in the muted colour. It
/// comes from the marker the compaction stored, so it stays when the thread is read again.
/// t3code: none (t3code shows no compaction; the rule is the timeline's own divider style, a
/// `border` line).
fn compaction_row(
    row: &Row,
    tokens_before: usize,
    tokens_after: usize,
    now_ms: i64,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let key = row.key as usize;
    let muted = palette.muted_foreground.hsla();
    let label = super::data::compaction_label(tokens_before, tokens_after);
    let time = row
        .at_ms
        .map(|at| day_time_label(at, now_ms))
        .filter(|t| !t.is_empty());
    let rule = || div().flex_1().h(px(1.)).bg(palette.border.hsla());
    div()
        .id(("compaction", key))
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(4.))
        .named(Role::Label, label.clone())
        .child(rule())
        .child(
            div()
                .id(("compaction-label", key))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(muted)
                .child(
                    icon(COMPACTION_ICON)
                        .with_size(KitSize::Size(px(12.)))
                        .text_color(muted),
                )
                .child(label)
                .when_some(time, |d, time| {
                    d.child(div().child(format!("\u{00B7} {time}")))
                })
                .probe(),
        )
        .child(rule())
        .probe()
        .into_any_element()
}
