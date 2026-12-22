//! The conversation's one left edge (CP11.10). Every row's first glyph or icon starts where the
//! reply's text starts, the content lane's left edge; a boxed surface (the footer's changed files,
//! a command's answer) sits with its border there. A head with a hover fill or a focus ring keeps
//! its content on the edge and lets the fill reach out past it ([`bleed`]) instead of pushing the
//! content in. A head with an icon is an [`ICON_BOX`] px box, [`ICON_GAP`] px, then its label, and
//! what a row holds under its head starts under that label, at [`NEST`]: the details of a card, and
//! behind a thin rule under the icon ([`rail`]) a reasoning's text and a delegated task's lines.
//! Later rows use these rather than paddings of their own.
//!
//! t3code: `apps/web/src/components/chat/WorkLog.tsx` lays a row as a 16 px icon centred in a 24 px
//! box, with the details `ms-7` in. Athena keeps the icon's size and the label-under-label indent
//! and puts the icon itself on the edge (the user's request, Phase 11).

use gpui_kit::{Hsla, Styled, px};

/// How far a head's hover fill (or focus ring) reaches past the edge, on both sides. It stays
/// inside the timeline row's own padding (`view::ROW_PAD`).
pub const BLEED: f32 = 6.;
/// The box of a head's icon (icons are 14 or 16 px).
pub const ICON_BOX: f32 = 16.;
/// Between a head's icon box and its label.
pub const ICON_GAP: f32 = 8.;
/// Where what is under a head starts: under the head's label.
pub const NEST: f32 = ICON_BOX + ICON_GAP;
/// Where the thin rule of [`rail`] stands: under the middle of a 14 px icon on the edge.
const RAIL_AT: f32 = 6.;

/// `head`, with its content on the edge and its fill and ring reaching [`BLEED`] px past it.
pub fn bleed<E: Styled>(head: E) -> E {
    head.mx(px(-BLEED)).px(px(BLEED))
}

/// `body` under a head: a rule of `color` under the head's icon, the content at [`NEST`].
pub fn rail<E: Styled>(body: E, color: Hsla) -> E {
    body.ml(px(RAIL_AT))
        .pl(px(NEST - RAIL_AT - 1.))
        .border_l_1()
        .border_color(color)
}
