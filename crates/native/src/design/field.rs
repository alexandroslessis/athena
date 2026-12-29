//! The box a text field stands in (settings, the project dialog): 32 px high, a 1 px border and
//! the canvas behind it. GPUI Kit's `Input`, put in with `appearance(false)`, keeps 10 px of its
//! own at each side, so the box adds none: every field's text starts 11 px in from its edge
//! (flaw 53; settings had 21 px, the dialog 11).
//!
//! t3code: `components/ui/input.tsx` (`Input`: the border and the inset).

use gpui_kit::{
    Div, ElementId, Hsla, InteractiveElement as _, Stateful, Styled as _, div, px,
};

use super::tokens::{Palette, radius};

/// The box named `id`, its border in `border`; the caller puts the input in.
pub fn field_box(id: impl Into<ElementId>, border: Hsla, palette: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(32.))
        .rounded(radius::LG)
        .border_1()
        .border_color(border)
        .bg(palette.background.hsla())
}
