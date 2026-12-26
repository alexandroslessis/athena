//! The details card's selector row (CP11.3): a split row, the choice on the left and a chevron on
//! the right, one rounded rectangle with two hover levels and a hairline between the parts, and,
//! for a row whose choice comes from a searchable list, the popover it opens and that list's box.
//! "Open in" draws its row with [`split_row`] (its chevron has a menu of its own); the branch row
//! opens a [`popover`] from either part, and so do the Python, "Subagents" and "Skills" rows. Every
//! row of the card with things under it is made of these two (user, 2026-12-26); a plain list needs
//! no menu of its own, see [`super::item_menu`].
//!
//! t3code: `apps/web/src/components/chat/threadDetailsPanelStyles.ts` (the split row, its hover
//! fills and its 1 x 16 px separator), `ui/combobox.tsx` (a popover with a filter over a list).

use gpui_kit::{
    Anchor, AnyElement, App, Div, IntoElement, ParentElement as _, RenderOnce, Stateful,
    StyleRefinement, Styled as _, Window, div,
    component::{Selectable, popover::Popover},
    InteractiveElement as _,
    prelude::FluentBuilder as _,
    px,
};

use super::details::{ROW, hover_fill};
use crate::design::{Palette, menu, menu::MenuStyle as _, tokens::radius};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;

/// The ids of a split row and its parts (the label part is the caller's own element).
#[derive(Clone, Copy)]
pub struct SplitIds {
    pub split: &'static str,
    pub chevron: &'static str,
    pub hairline: &'static str,
    /// The hover group: the hairline shows while the pointer is anywhere on the row.
    pub group: &'static str,
}

/// The row's frame: `label` (which takes the room left, and hovers itself) and a 32 px chevron
/// part holding `chevron`. `lit` keeps the row filled while its menu is open. The chevron part is
/// returned apart from nothing: a tooltip for it goes in `chevron_tip`.
pub fn split_row(
    ids: SplitIds,
    lit: bool,
    label: impl IntoElement,
    chevron_tip: &'static str,
    chevron: impl IntoElement,
    palette: &Palette,
    cx: &App,
) -> AnyElement {
    let fill = hover_fill(cx);
    // t3code's split hairline: the border colour at 65%, shown only while the row is hovered or
    // its menu is open, so a resting row reads as a plain row.
    let hairline = palette.border.hsla().opacity(0.65);
    div()
        .id(ids.split)
        .group(ids.group)
        .flex()
        .items_center()
        .w_full()
        .h(px(ROW))
        .rounded(radius::LG)
        .hover(move |s| s.bg(fill))
        .when(lit, move |d| d.bg(fill))
        .child(label)
        .child(
            div()
                .id(ids.chevron)
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .w(px(ROW))
                .h_full()
                .rounded_r(radius::LG)
                .hover(move |s| s.bg(fill))
                .when(lit, move |d| d.bg(fill))
                .tip(move |window, cx| {
                    crate::design::tooltip::view(chevron_tip.into(), None, window, cx)
                })
                .child(
                    div()
                        .id(ids.hairline)
                        .absolute()
                        .left(px(-0.5))
                        .top(px((ROW - 16.) / 2.))
                        .w(px(1.))
                        .h(px(16.))
                        .when(lit, move |d| d.bg(hairline))
                        .group_hover(ids.group, move |s| s.bg(hairline))
                        .probe(),
                )
                .child(chevron)
                .probe(),
        )
        .probe()
        .into_any_element()
}

/// A whole row as a popover's trigger.
#[derive(IntoElement)]
struct RowTrigger(AnyElement);

impl Selectable for RowTrigger {
    fn selected(self, _: bool) -> Self {
        self
    }

    fn is_selected(&self) -> bool {
        false
    }
}

impl RenderOnce for RowTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

/// `row` opening `content` under its right edge. The caller holds whether it is open and hears
/// every change (a click on the row, `Enter` on it, `Escape`, a press outside).
pub fn popover<V: gpui_kit::Render>(
    id: &'static str,
    open: bool,
    row: AnyElement,
    content: Option<gpui_kit::Entity<V>>,
    on_open_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Popover {
    Popover::new(id)
        .appearance(false)
        .anchor(Anchor::TopRight)
        .open(open)
        .on_open_change(on_open_change)
        .trigger_style(StyleRefinement::default().w_full())
        .trigger(RowTrigger(row))
        .content(move |_, _, _| match &content {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        })
}

/// The box of a selector's list: the composer's menus' glass panel, `width` wide.
pub fn panel(id: &'static str, width: f32, palette: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .w(px(width))
        .occlude()
        .overflow_hidden()
        .rounded(menu::LIST.radius)
        .border_1()
        .border_color(palette.panel_edge.hsla())
        .bg(palette.panel_surface.over(palette.background).hsla())
        .text_color(palette.popover_foreground.hsla())
}

/// The rows' inset in a [`panel`]'s list.
pub fn list_inset(list: Stateful<Div>) -> Stateful<Div> {
    list.menu_box(menu::LIST)
}
