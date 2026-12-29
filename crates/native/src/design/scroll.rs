//! Scroll areas that keep the mouse wheel to themselves.
//!
//! In the GPUI this app pins, a scrolling element (`overflow_y_scroll`, a `uniform_list`, a
//! `list`) moves by every wheel event whose position is inside it and never stops the event:
//! every scroll area under the pointer moves at once. That was the report of v0.5.1: the wheel
//! over the command palette also scrolled the conversation behind it, and the wheel over a select's
//! option list in Settings (the model list of Models ▸ Context window) scrolled the list and the
//! settings page together. Two rules keep the wheel where the pointer is, everywhere:
//!
//! - **An overlay hides what is behind it.** A modal's backdrop, the palette, the finder, a
//!   dialog and every popover is `.occlude()`: GPUI's hit test then stops at it, so nothing behind
//!   it is under the pointer, for the wheel as for clicks and hover. (The composer's model and
//!   mode menus did this from the start; that is why they never leaked.) A small control that floats
//!   over a list and should let the wheel through to it uses `.block_mouse_except_scroll()`.
//! - **A scroll area inside another one is a [`ScrollAreaExt::scroll_area`]** (or, for a
//!   `uniform_list`, `.on_scroll(scroll::keep_list_wheel(..))`): it scrolls first (GPUI calls
//!   the innermost element's listeners first) and then stops the event, so the area around it does
//!   not move. Only when it has something to scroll: an area whose content fits passes the wheel on,
//!   so a short list never makes the page around it stick. That is what GPUI Kit's own text fields
//!   do (`gpui-base` `input/base/state.rs`, `on_scroll_wheel`).
//!
//! The decision is in a pure function ([`keeps_wheel`]); the tests below scroll real elements in a
//! headless window.

use gpui_kit::{
    AnyElement, App, Bounds, Corners, ElementId, Hsla, IntoElement as _, Pixels, Point,
    ScrollEvent, ScrollHandle, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window,
    canvas, fill, linear_color_stop, linear_gradient, point, px, size,
};

/// Whether an area whose largest scroll offset is `max_offset` takes a wheel event from the areas
/// around it: it does when its content is taller than it. Only the height counts: every area
/// here scrolls vertically, and GPUI measures `max_offset.x` even for an area that cannot scroll
/// sideways, so a line wider than the area (a long unbroken path) would otherwise make an area
/// whose rows fit hold the wheel, and the page around it stick.
pub fn keeps_wheel(max_offset: Point<Pixels>) -> bool {
    max_offset.y > px(0.)
}

/// A wheel listener for the element that tracks `handle`: put it on that element with
/// `.on_scroll(..)`. It runs after the element scrolled itself and keeps the event from the
/// areas around it when the element has anything to scroll.
pub fn keep_wheel(
    handle: &ScrollHandle,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static + use<> {
    let handle = handle.clone();
    move |_, _, cx| {
        if keeps_wheel(handle.max_offset()) {
            cx.stop_propagation();
        }
    }
}

/// [`keep_wheel`] for a `uniform_list`'s handle.
pub fn keep_list_wheel(
    handle: &UniformListScrollHandle,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static + use<> {
    let base = handle.0.borrow().base_handle.clone();
    keep_wheel(&base)
}

/// A scroll handle kept with the element `id` for as long as it is drawn in consecutive frames,
/// for a scroll area drawn by a function that has no state of its own to keep one in. Call it
/// while the window draws (a view's `render`).
pub fn kept_handle(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone()
}

/// Brings the row that the keyboard moved to into view: child `at` of the `children` in the list
/// that follows `handle`. The first and the last bring the list's own padding with them (GPUI
/// scrolls just far enough to show the child, which left the padding cut off).
pub fn reveal(handle: &ScrollHandle, at: usize, children: usize) {
    if at == 0 {
        handle.set_offset(gpui_kit::Point::default());
    } else if at + 1 == children {
        handle.scroll_to_bottom();
    } else {
        handle.scroll_to_item(at);
    }
}

/// How tall the fade at an edge of a list is.
const FADE_H: f32 = 24.;

/// The offset that brings a row (`top` to `bottom` in the list's content, unscrolled) into the
/// view (`view_top` to `view_bottom`) with the edges' fades clear of it: as little from `offset`
/// as that takes, and never past either end of the list (`max`), where nothing fades.
fn offset_clear(
    offset: Pixels,
    max: Pixels,
    (top, bottom): (Pixels, Pixels),
    (view_top, view_bottom): (Pixels, Pixels),
) -> Pixels {
    // Less than the fade in a view too low to hold the row and two of them.
    let spare = (view_bottom - view_top - (bottom - top)).max(px(0.));
    let clear = px(FADE_H).min(spare / 2.);
    let moved = if top + offset < view_top + clear {
        view_top + clear - top
    } else if bottom + offset > view_bottom - clear {
        view_bottom - clear - bottom
    } else {
        offset
    };
    moved.clamp(-max, px(0.))
}

/// Brings child `at` of the list that follows `scroll` into view and clear of the fades
/// ([`edges`]), which covered a row brought just to the edge. Put it after the list, in the frame
/// the row is asked for: it reads the list's layout once that is made (so it works on a list's
/// first frame too) and draws again when it moved the list.
pub fn keep_clear(scroll: &ScrollHandle, at: usize) -> AnyElement {
    let scroll = scroll.clone();
    canvas(
        move |_, window, _| {
            let Some(row) = scroll.bounds_for_item(at) else {
                return;
            };
            let (view, offset) = (scroll.bounds(), scroll.offset());
            let y = offset_clear(
                offset.y,
                scroll.max_offset().y,
                (row.top(), row.bottom()),
                (view.top(), view.bottom()),
            );
            if y != offset.y {
                scroll.set_offset(point(offset.x, y));
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// Whether a list scrolled to `offset` (zero at the top, negative below) of at most `max` goes on
/// above and below what it shows.
pub fn beyond(offset: Pixels, max: Pixels) -> (bool, bool) {
    (offset < px(-0.5), max + offset > px(0.5))
}

/// Fades the top or bottom edge of the list that follows `scroll` where the list goes on past it:
/// a row cut in half reads as "more below", not as a mistake. Put it after the list, in a
/// `.relative()` box of the list's size. `ground` is what the list stands on, `corner` the radius of
/// the box's corners. Decided as it is painted, when the list has been laid out: the first frame is
/// right too.
pub fn edges(scroll: &ScrollHandle, ground: Hsla, corner: Pixels) -> AnyElement {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (above, below) = beyond(scroll.offset().y, scroll.max_offset().y);
            let edge = size(bounds.size.width, px(FADE_H).min(bounds.size.height));
            let mut fade = |top, from, to, corners: Corners<Pixels>| {
                let shade =
                    linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
                let area = Bounds::new(point(bounds.left(), top), edge);
                window.paint_quad(fill(area, shade).corner_radii(corners));
            };
            let (none, clear) = (px(0.), ground.opacity(0.));
            if above {
                let corners = Corners {
                    top_left: corner,
                    top_right: corner,
                    bottom_left: none,
                    bottom_right: none,
                };
                fade(bounds.top(), ground, clear, corners);
            }
            if below {
                let corners = Corners {
                    top_left: none,
                    top_right: none,
                    bottom_left: corner,
                    bottom_right: corner,
                };
                fade(bounds.bottom() - edge.height, clear, ground, corners);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Scroll areas that keep the wheel (see the module's header).
pub trait ScrollAreaExt: StatefulInteractiveElement + Styled + Sized {
    /// Scrolls vertically, follows `handle` and keeps the wheel from the areas around it whenever
    /// it has something to scroll.
    fn scroll_area(self, handle: &ScrollHandle) -> Self {
        self.overflow_y_scroll()
            .track_scroll(handle)
            .on_scroll(keep_wheel(handle))
    }
}

impl<E: StatefulInteractiveElement + Styled + Sized> ScrollAreaExt for E {}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Context, HeadlessAppContext, InteractiveElement as _,
        IntoElement, ParentElement as _, Render, ScrollDelta, div, point,
        prelude::FluentBuilder as _, size,
    };

    use gpui_kit::InputEvent as _;

    use super::*;
    use crate::testing::{draw, headless_app, open_window};

    #[test]
    fn only_an_area_with_something_to_scroll_keeps_the_wheel() {
        assert!(!keeps_wheel(point(px(0.), px(0.))));
        assert!(keeps_wheel(point(px(0.), px(1.))));
        assert!(
            !keeps_wheel(point(px(4.), px(0.))),
            "too wide but not too tall: the area cannot use the wheel"
        );
    }

    /// A 400 px page that scrolls, holding a 100 px list that scrolls (rows `rows` of 20 px),
    /// and, when `overlay`, a popover over the page's top that holds the list instead.
    struct Nested {
        page: ScrollHandle,
        list: ScrollHandle,
        rows: usize,
        overlay: bool,
        contained: bool,
    }

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = (0..self.rows).map(|i| div().h(px(20.)).child(format!("row {i}")));
            let list = div().id("list").h(px(100.)).flex_shrink_0().children(rows);
            let list = if self.contained {
                list.scroll_area(&self.list)
            } else {
                list.overflow_y_scroll().track_scroll(&self.list)
            };
            let list = div().w(px(200.)).flex_shrink_0().child(list);
            let (in_page, in_overlay) = if self.overlay {
                (None, Some(list))
            } else {
                (Some(list), None)
            };
            let filler =
                (0..60).map(|i| div().h(px(20.)).flex_shrink_0().child(format!("line {i}")));
            let page = div()
                .id("page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.page)
                .flex()
                .flex_col()
                .children(in_page)
                .children(filler);
            div()
                .size_full()
                .relative()
                .child(page)
                .when_some(in_overlay, |d, list| {
                    d.child(
                        div()
                            .id("overlay")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .child(list),
                    )
                })
        }
    }

    fn open(
        cx: &mut HeadlessAppContext,
        rows: usize,
        overlay: bool,
        contained: bool,
    ) -> (AnyWindowHandle, ScrollHandle, ScrollHandle) {
        let (page, list) = (ScrollHandle::new(), ScrollHandle::new());
        let (p, l) = (page.clone(), list.clone());
        let window = open_window(cx, size(px(400.), px(400.)), move |_, cx| {
            cx.new(|_| Nested {
                page: p,
                list: l,
                rows,
                overlay,
                contained,
            })
        });
        let any: AnyWindowHandle = window.into();
        draw(cx, any);
        (any, page, list)
    }

    /// A turn of the wheel down at `at`.
    fn wheel(cx: &mut HeadlessAppContext, window: AnyWindowHandle, at: Point<Pixels>) {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_event(
                ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-40.))),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        draw(cx, window);
    }

    const OVER_LIST: Point<Pixels> = point(px(50.), px(50.));
    const OVER_PAGE: Point<Pixels> = point(px(300.), px(300.));

    #[test]
    fn without_the_rule_the_wheel_moves_both_areas() {
        // What the bug was: the list and the page under it moved together.
        let mut cx = headless_app();
        let (window, page, list) = open(&mut cx, 20, false, false);
        wheel(&mut cx, window, OVER_LIST);
        assert!(list.offset().y < px(0.) && page.offset().y < px(0.));
    }

    #[test]
    fn a_nested_list_that_scrolls_keeps_the_wheel() {
        let mut cx = headless_app();
        let (window, page, list) = open(&mut cx, 20, false, true);
        wheel(&mut cx, window, OVER_LIST);
        assert_eq!(list.offset().y, px(-40.), "the list moves");
        assert_eq!(page.offset().y, px(0.), "the page does not");
        // Over the page, the page moves.
        wheel(&mut cx, window, OVER_PAGE);
        assert!(page.offset().y < px(0.));
        assert_eq!(list.offset().y, px(-40.));
    }

    #[test]
    fn a_nested_list_whose_rows_fit_passes_the_wheel_to_the_page() {
        let mut cx = headless_app();
        let (window, page, list) = open(&mut cx, 3, false, true);
        wheel(&mut cx, window, OVER_LIST);
        assert_eq!(list.offset().y, px(0.));
        assert!(
            page.offset().y < px(0.),
            "a short list does not make the page stick"
        );
    }

    #[test]
    fn nothing_behind_an_overlay_moves() {
        let mut cx = headless_app();
        // Over the overlay's list and over its empty backdrop alike.
        let (window, page, list) = open(&mut cx, 20, true, true);
        wheel(&mut cx, window, OVER_LIST);
        assert_eq!(list.offset().y, px(-40.));
        wheel(&mut cx, window, OVER_PAGE);
        assert_eq!(page.offset().y, px(0.), "the page under the overlay stays");
    }

    #[test]
    fn a_row_brought_into_view_stands_clear_of_the_fades() {
        // A view from 0 to 100 over 300 of content (at most 200 down); rows of 30.
        let y = |offset: f32, top: f32| {
            offset_clear(
                px(offset),
                px(200.),
                (px(top), px(top + 30.)),
                (px(0.), px(100.)),
            )
        };
        assert_eq!(y(0., 30.), px(0.), "already clear: the list stays");
        assert_eq!(y(0., 120.), px(-74.), "below: up to the fade, not to the edge");
        assert_eq!(y(-150., 120.), px(-96.), "above: down past the fade");
        assert_eq!(y(0., 270.), px(-200.), "the last row: the end, where nothing fades");
        assert_eq!(y(-100., 0.), px(0.), "the first row: the top");
        // A view hardly taller than the row shares what room there is.
        let low = offset_clear(px(0.), px(200.), (px(60.), px(90.)), (px(0.), px(40.)));
        assert_eq!(low, px(-55.));
    }

    #[test]
    fn an_edge_fades_only_where_the_list_goes_on() {
        assert_eq!(beyond(px(0.), px(0.)), (false, false), "it fits");
        assert_eq!(beyond(px(0.), px(80.)), (false, true));
        assert_eq!(beyond(px(-40.), px(80.)), (true, true));
        assert_eq!(beyond(px(-80.), px(80.)), (true, false));
    }
}
