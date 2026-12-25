//! The "Details" toggle: a word with a chevron for what waits behind it (the approval's whole
//! reason, CP10.5; the whole of a notice about untrusted content, CP11.10). The foreground colour
//! and a medium weight, so it reads as a control and not as more muted text, and a hover fill like
//! the question's choices; its 4 px pad is pulled back, so the word lines up with the text above and
//! the fill reaches out past it.
//!
//! t3code: none (its approval drawer has no such control; `ui/button.tsx`'s ghost is the look).

use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    ElementId, InteractiveElement as _, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div, px,
};

use super::a11y::AccessibleExt as _;
use super::icons::icon;
use super::tokens::{Palette, radius, text};

/// The toggle, `open` or not. The caller adds the click (`.on_click`, which Enter and Space work
/// too) and names it (`.probe()`).
pub fn details_toggle(
    id: impl Into<ElementId>,
    open: bool,
    palette: &Palette,
) -> Stateful<gpui_kit::Div> {
    let hover_fill = palette.muted.hsla().opacity(0.3);
    div()
        .id(id)
        .control(gpui_kit::Role::Button, "Details", palette.ring.hsla())
        .aria_expanded(open)
        .flex()
        .items_center()
        .gap(px(2.))
        .ml(px(-4.))
        .px(px(4.))
        .rounded(radius::SM)
        .cursor_pointer()
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .weight_medium()
        .text_color(palette.foreground.hsla())
        .hover(move |s| s.bg(hover_fill))
        .child("Details")
        .child(
            icon(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .with_size(KitSize::Size(px(12.))),
        )
}
