//! The thin border a user drags to resize something: the frame's sidebar and right panel
//! (`workspace.rs`).
//!
//! A handle is an invisible band (`BAND` px, absolutely placed by its owner over the border) with a
//! resize cursor, no hover highlight (CP8.2, finding 22: the cursor says it drags) and GPUI's
//! `on_drag` carrying the owner's payload; the owner's `on_drag_move` (on an element whose bounds it
//! needs) sets *one* size, within its limits, so dragging a border past its limit can never move
//! another one (docs/PITFALLS.md, "Resize handles of our own"). A double click puts the size back
//! to its default. There is no keyboard resize (GAPS.md, 3.12).

use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, Div, ElementId, InteractiveElement as _,
    IntoElement, Render, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
};

/// How wide the invisible band that grabs a border is.
pub const BAND: f32 = 6.;

/// GPUI wants a view to show while dragging; the border itself is the feedback.
pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}

/// A handle that drags `payload` left and right. `reset` runs on a double click. The owner places
/// it (`absolute` is set) and sizes it.
pub fn handle<T: 'static>(
    id: impl Into<ElementId>,
    payload: T,
    reset: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    // a11y: a border dragged with the pointer; no keyboard resize (GAPS.md, 3.12).
    div()
        .id(id)
        .absolute()
        .cursor_col_resize()
        .on_drag(payload, |_, _, _, cx| cx.new(|_| NoGhost))
        .on_click(move |event: &ClickEvent, window, cx| {
            if event.click_count() == 2 {
                reset(window, cx);
            }
        })
}
