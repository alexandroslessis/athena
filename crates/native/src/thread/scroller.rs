//! The timeline's virtual list (CP8.4): GPUI's `list` with tail following, the rows' padding, a
//! scrollbar, and three things GPUI Kit's `MessageScroller` (which the timeline used until CP8.4)
//! does not let a caller do, which the scroll bugs of the trial needed (finding 33):
//!
//! - **A row is measured only once its text is parsed** ([`TimelineScroller::set_readiness`]).
//!   GPUI's list keeps the height it measured for a row that is not drawn. A message over 4 KB is
//!   parsed in the background, so its first layout is almost empty; the list kept that height for
//!   rows above the screen, and the reader's position jumped when the real height arrived. A row
//!   that is not ready stays provisional and is measured again on the next layout (GPUI's
//!   `set_item_measurement_readiness`, the way Zed's agent panel uses it).
//! - **A larger overdraw** ([`OVERDRAW`]): rows within that distance above and below the screen
//!   are measured. GPUI counts a row it never measured as 0 px high; a wheel scroll that went
//!   past the measured band (Kit's 400 px) skipped every unmeasured row at once (the "skips over
//!   turns" of the trial) and the scrollbar's thumb jumped.
//! - **The reading position survives a width change** ([`KeepAnchor`]): GPUI forgets every
//!   height when the list's width changes (a window resize, the sidebar or the right panel opening)
//!   and kept the top row's offset in pixels, so the text at the top moved inside its row. The
//!   offset is kept as a fraction of the row instead (GPUI's proportional anchor).
//!
//! The API is the one the thread model used on Kit's state (`append`, `prepend`, `splice`,
//! `remeasure_items`, `scroll_to_item`...), plus [`TimelineScroller::pause_following`] (a row
//! opened by the user stays where it is instead of the list snapping to the end) and
//! [`TimelineScroller::visible_range`] (the message navigator's "where am I").
//!
//! Written for this app over GPUI's public `ListState`; the row wrapper's padding rules follow GPUI
//! Kit's `message_scroller.rs` (the list's top and bottom inset ride on the first and the last row,
//! so the scroll extent covers them). t3code: `chat/MessagesTimeline.tsx` (LegendList with
//! `maintainScrollAtEnd`, `estimatedItemSize`), `chat/MessagesTimeline.logic.ts`
//! (`resolveTimelineIsAtEnd`).

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, Entity, FollowMode, GlobalElementId,
    InspectorElementId, InteractiveElement as _, IntoElement, LayoutId, ListAlignment, ListOffset,
    ListState, ParentElement as _, Pixels, RenderOnce, Role, StatefulInteractiveElement as _,
    Styled as _, Window, div, list, prelude::FluentBuilder as _, px,
};

/// How far above and below the screen rows are measured (Zed's agent panel uses 2048 px).
pub const OVERDRAW: f32 = 2048.;

/// The height a row of a thread's first page counts as until it is measured (about a short
/// message's). GPUI counts a row it never measured as 0 px, so in a long thread the scrollbar
/// knew only the rows near the screen: its thumb was large and stood in the middle wherever the
/// reader was (CP8.4 visual check, finding 6). With the estimate the thumb is about where the
/// reader is and about the right size, and settles as rows are measured.
pub const ROW_ESTIMATE: f32 = 96.;

/// The list's state: owned by the thread model, drawn by [`Timeline`].
pub struct TimelineScroller {
    list: ListState,
}

impl TimelineScroller {
    /// An empty list that follows its tail.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        let this = cx.weak_entity();
        // The list scrolls inside its own borrow: tell the view after it (the jump button, the
        // navigator and the older-page loading follow the scroll).
        list.set_scroll_handler(move |_, _, cx| {
            let this = this.clone();
            cx.defer(move |cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        });
        Self { list }
    }

    /// GPUI's list state (the element and the scrollbar draw it).
    pub fn list_state(&self) -> &ListState {
        &self.list
    }

    /// Whether row `ix`'s measured height may be kept (see the module docs). Asked after each
    /// layout of a row; a row that is not ready is laid out again on the next frame.
    pub fn set_readiness(&self, ready: impl Fn(usize, &App) -> bool + 'static) {
        self.list.set_item_measurement_readiness(ready);
    }

    /// How many rows the list knows.
    pub fn item_count(&self) -> usize {
        self.list.item_count()
    }

    /// Whether the reader scrolled away from the newest row.
    pub fn is_scrolled_up(&self) -> bool {
        self.list.max_offset_for_scrollbar().y > px(0.)
            && !self.list.is_following_tail()
            && !self.list.is_scrolled_to_end().unwrap_or(false)
    }

    /// Whether the list follows its newest row.
    pub fn is_following_tail(&self) -> bool {
        self.list.is_following_tail()
    }

    /// The row at the top of the viewport and how far into it the list is scrolled.
    pub fn logical_scroll_top(&self) -> ListOffset {
        self.list.logical_scroll_top()
    }

    /// The rows on screen in the last frame (`None` before the first layout).
    pub fn visible_range(&self) -> Option<Range<usize>> {
        let viewport = self.list.viewport_bounds();
        if viewport.size.height <= px(0.) {
            return None;
        }
        let top = self.list.logical_scroll_top().item_ix;
        let count = self.list.item_count();
        if top >= count {
            return None;
        }
        let mut end = top;
        while end < count && self.list.item_is_below_viewport(end) == Some(false) {
            end += 1;
        }
        Some(top..end.max(top + 1))
    }

    /// Back to `count` rows, following the newest.
    pub fn reset(&mut self, count: usize, cx: &mut Context<Self>) {
        self.list.reset_with_uniform_height(count, px(ROW_ESTIMATE));
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// `old` replaced by `count` new rows. Rows whose first or last place changed are measured
    /// again (their padding changes with it).
    pub fn splice(&mut self, old: Range<usize>, count: usize, cx: &mut Context<Self>) -> bool {
        if old.start > old.end || old.end > self.list.item_count() {
            return false;
        }
        let neighbour = old.start.checked_sub(1);
        let touches_start = old.start == 0;
        self.list.splice(old, count);
        let total = self.list.item_count();
        if let Some(last) = total.checked_sub(1) {
            self.list.remeasure_items(last..last + 1);
            if let Some(n) = neighbour.filter(|n| *n != last) {
                self.list.remeasure_items(n..n + 1);
            }
        }
        if touches_start {
            for ix in [0, count] {
                if ix < total {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
        }
        cx.notify();
        true
    }

    /// `count` rows after the last.
    pub fn append(&mut self, count: usize, cx: &mut Context<Self>) -> bool {
        let end = self.list.item_count();
        self.splice(end..end, count, cx)
    }

    /// `count` rows before the first; the rows in view stay where they are. Into an empty list (a
    /// thread's first page) every row starts at [`ROW_ESTIMATE`] until it is measured.
    pub fn prepend(&mut self, count: usize, cx: &mut Context<Self>) -> bool {
        if self.list.item_count() == 0 && count > 0 {
            let following = self.list.is_following_tail();
            self.list.reset_with_uniform_height(count, px(ROW_ESTIMATE));
            if following {
                self.list.set_follow_mode(FollowMode::Tail);
            }
            cx.notify();
            return true;
        }
        self.splice(0..0, count, cx)
    }

    /// Every row measured again, the top row keeping its place as a fraction of its height.
    pub fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.list.remeasure();
        cx.notify();
    }

    /// The rows of `range` measured again; the row at the top keeps its pixel offset.
    pub fn remeasure_items(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> bool {
        if range.start > range.end || range.end > self.list.item_count() {
            return false;
        }
        self.list.remeasure_items(range);
        cx.notify();
        true
    }

    /// Row `ix` at the top of the viewport (the list stops following).
    pub fn scroll_to_item(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        self.scroll_to_offset(
            ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            },
            cx,
        )
    }

    /// The list moved by `distance` (down when it is positive), as a wheel would.
    pub fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        self.list.scroll_by(distance);
        cx.notify();
    }

    /// Row `ix` brought into view, whole when it fits: one that is on screen whole stays where it
    /// is, one cut off at an edge is moved by what is cut, and another one's top is put at the
    /// viewport's. One taller than the viewport stays wherever a part of it shows.
    pub fn scroll_into_view(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let viewport = self.list.viewport_bounds();
        let on_screen = self.list.bounds_for_item(ix).filter(|row| {
            viewport.size.height > px(0.)
                && row.top() < viewport.bottom()
                && row.bottom() > viewport.top()
        });
        let Some(row) = on_screen else {
            return self.scroll_to_item(ix, cx);
        };
        // Less than a pixel is rounding.
        let (above, below) = (viewport.top() - row.top(), row.bottom() - viewport.bottom());
        if row.size.height > viewport.size.height || (above < px(1.) && below < px(1.)) {
            return true;
        }
        if above >= px(1.) {
            return self.scroll_to_item(ix, cx);
        }
        self.list.scroll_to_reveal_item(ix);
        cx.notify();
        true
    }

    /// The top of row `ix` below the viewport's top, in pixels, when it was laid out in the last
    /// frame and is not above the viewport (tests).
    #[cfg(test)]
    pub fn row_top(&self, ix: usize) -> Option<Pixels> {
        let viewport = self.list.viewport_bounds();
        self.list
            .bounds_for_item(ix)
            .map(|row| row.top() - viewport.top())
    }

    /// A position [`Self::logical_scroll_top`] gave, back to the pixel.
    pub fn scroll_to_offset(&mut self, offset: ListOffset, cx: &mut Context<Self>) -> bool {
        if offset.item_ix >= self.list.item_count() {
            return false;
        }
        self.list.scroll_to(offset);
        cx.notify();
        true
    }

    /// Back to the newest row, following it.
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
        cx.notify();
    }

    /// Stops following the tail where the list is now (it follows again once the reader is back
    /// at the bottom). A row the user opens or closes then stays under the pointer: following,
    /// the list would keep its bottom and move the row.
    pub fn pause_following(&mut self, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        cx.notify();
    }
}

/// Draws a [`TimelineScroller`]: `render` is called for each row on screen or in the overdraw.
#[derive(IntoElement)]
pub struct Timeline {
    id: ElementId,
    state: Entity<TimelineScroller>,
    render: Box<dyn FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static>,
    /// Left and right of every row.
    row_pad: Pixels,
    /// After every row.
    row_gap: Pixels,
    /// Before the first row and after the last.
    top: Pixels,
    bottom: Pixels,
}

impl Timeline {
    /// The list `id` over `state`.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        state: Entity<TimelineScroller>,
        mut render: impl FnMut(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            state,
            render: Box::new(move |ix, window, cx| render(ix, window, cx).into_any_element()),
            row_pad: px(0.),
            row_gap: px(0.),
            top: px(0.),
            bottom: px(0.),
        }
    }

    /// The space left and right of a row, and after it.
    pub fn rows(mut self, pad: f32, gap: f32) -> Self {
        self.row_pad = px(pad);
        self.row_gap = px(gap);
        self
    }

    /// The space before the first row and after the last.
    pub fn insets(mut self, top: f32, bottom: f32) -> Self {
        self.top = px(top);
        self.bottom = px(bottom);
        self
    }
}

impl RenderOnce for Timeline {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::component::scroll::ScrollableElement as _;
        let state = self.state.read(cx).list.clone();
        // Read outside the row closure: the list holds its state while it lays rows out.
        let count = state.item_count();
        let (pad, gap, top, bottom) = (self.row_pad, self.row_gap, self.top, self.bottom);
        let mut render = self.render;
        let rows = list(state.clone(), move |ix, window, cx| {
            // The list measures its scroll extent from its rows alone: its insets ride on the
            // first and the last row, or the end could never be reached.
            div()
                .w_full()
                .when(ix == 0, |d| d.pt(top))
                .when(ix + 1 == count, |d| d.pb(bottom))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .px(pad)
                        .pb(gap)
                        .child(render(ix, window, cx)),
                )
                .into_any_element()
        })
        .size_full()
        .min_h_0();
        div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .id((self.id, "viewport"))
                    // A transcript: new rows are announced as a log (shadcn's `role="log"`).
                    .role(Role::Log)
                    .size_full()
                    .min_h_0()
                    .min_w_0()
                    .child(KeepAnchor {
                        child: rows.into_any_element(),
                        list: state.clone(),
                    })
                    .vertical_scrollbar(&state),
            )
    }
}

/// Wraps the list: when its width changed since the last frame, the top row's offset is kept as
/// a fraction of the row (see the module docs) before the list lays itself out again.
struct KeepAnchor {
    child: AnyElement,
    list: ListState,
}

impl IntoElement for KeepAnchor {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for KeepAnchor {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let last = self.list.viewport_bounds();
        if last.size.width > px(0.) && last.size.width != bounds.size.width {
            self.list.remeasure();
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
