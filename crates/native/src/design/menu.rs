//! The shape every menu shares: drop-downs, right-click menus, the settings' select lists, the
//! command palette, the file finder and the composer's menus. One rule, here, so they agree:
//!
//! - **Concentric corners.** A menu's rows sit inside it at an inset (its padding), and a row's
//!   radius is the menu's radius minus that inset ([`concentric`]), so a lit row's corners follow
//!   the menu's own instead of bulging against them (an 8 px row in an 8 px menu at 4 px of inset
//!   did). Zed does this (`crates/ui`: `ContextMenu` is `elevation_2`, `rounded_lg` 8 px; its
//!   `ListItem`s are `inset` by `DynamicSpacing::Base04`, 4 px, and `rounded_sm`, 4 px), and so
//!   does t3code's menu (`components/ui/menu.tsx`: the popup `rounded-lg`, 8 px, its list `p-1`,
//!   4 px, the items `rounded-sm`, `--radius - 4px` = 4 px). The menus' hairline border is not
//!   counted in the inset, as neither of them counts it.
//! - **Row heights** are t3code's: a menu item is `min-h-8 sm:min-h-7`, 28 px on a desktop
//!   ([`SMALL`]); the palette's and the composer's lists keep their 32 px rows ([`LIST`]). Zed's
//!   rows are a little shorter (a `ListItem` is as tall as its line, about 24 px); the documented
//!   t3code size wins (AGENTS.md: the layout follows t3code). A row grows with the interface's text
//!   size, so a larger text step never cuts its line ([`Shape::row`]).
//! - **One gap, one place** (CP12.10): [`ICON_GAP`] between the sign and the words; the shortcut
//!   at the row's right edge; every row of a [`SMALL`] menu, a label too, is one row high.
//!
//! [`SMALL`]: drop-downs, right-click menus (GPUI Kit's menu, copied as
//! [`super::kit_menu`] so its rows can follow this), the settings' select lists. [`LIST`]: the
//! large searchable lists (command palette, file finder, composer `@`/`/` menu, model picker).
//!
//! t3code: `apps/web/src/components/ui/menu.tsx`, `ui/select.tsx`, `ui/combobox.tsx` (the popup,
//! its `p-1` list and the `rounded-sm min-h-7` items), `index.css` (`--radius-sm`).

use gpui_kit::{Pixels, Styled, px};

use super::tokens::{radius, text};

/// The gap between a row's sign and its words, in every menu and list (t3code's `gap-2`). A
/// row's shortcut stands at its right edge, one gap or more from the words (CP12.10, flaw 22:
/// GPUI Kit's 4 px had the signs almost touching).
pub const ICON_GAP: Pixels = px(8.);

/// The smallest row radius a menu gives (a menu whose inset is as large as its radius).
pub const MIN_ROW_RADIUS: Pixels = px(2.);

/// The radius of a shape inset by `inset` inside one with radius `outer`: `outer - inset`, at
/// least [`MIN_ROW_RADIUS`].
pub fn concentric(outer: Pixels, inset: Pixels) -> Pixels {
    let inner = outer.as_f32() - inset.as_f32();
    if inner < MIN_ROW_RADIUS.as_f32() {
        MIN_ROW_RADIUS
    } else {
        px(inner)
    }
}

/// A kind of menu: its corner radius, the inset of its rows and their height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The menu's own corner radius.
    pub radius: Pixels,
    /// The padding between the menu's edge and its rows.
    pub inset: Pixels,
    /// A row's height at the default text size.
    pub row: Pixels,
}

impl Shape {
    /// A row's corner radius: concentric with the menu's.
    pub fn row_radius(self) -> Pixels {
        concentric(self.radius, self.inset)
    }

    /// A row's height at the interface's text size: [`Shape::row`], or the text's line and 4 px
    /// above and below it when that is taller (larger text sizes).
    pub fn row(self) -> Pixels {
        let fits = text::SM.line_height() + px(8.);
        if fits > self.row { fits } else { self.row }
    }
}

/// Drop-downs, right-click menus and select lists: t3code's `rounded-lg` popup, `p-1`, 28 px
/// `rounded-sm` items.
pub const SMALL: Shape = Shape {
    radius: radius::LG,
    inset: px(4.),
    row: px(28.),
};

/// The palette, the finder and the composer's menus: 12 px glass panels with 32 px rows.
pub const LIST: Shape = Shape {
    radius: radius::XL,
    inset: px(4.),
    row: px(32.),
};

/// The height of a [`SMALL`] menu's row at the current text size.
pub fn row_height() -> Pixels {
    SMALL.row()
}

/// A menu's frame and its rows, styled by their [`Shape`].
pub trait MenuStyle: Styled + Sized {
    /// The menu's box: its radius and the inset of its rows.
    fn menu_box(self, shape: Shape) -> Self {
        self.rounded(shape.radius).p(shape.inset)
    }

    /// One row: its height (at least; it grows with the text size) and concentric radius.
    fn menu_row(self, shape: Shape) -> Self {
        self.h(shape.row()).rounded(shape.row_radius())
    }
}

impl<T: Styled + Sized> MenuStyle for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_concentric_with_their_menu() {
        assert_eq!(SMALL.row_radius(), px(4.));
        assert_eq!(LIST.row_radius(), px(8.));
        assert_eq!(concentric(px(12.), px(6.)), px(6.));
        // An inset as large as the radius: still a little rounded, never negative.
        assert_eq!(concentric(px(4.), px(4.)), MIN_ROW_RADIUS);
        assert_eq!(concentric(px(4.), px(8.)), MIN_ROW_RADIUS);
    }

    #[test]
    fn rows_are_t3codes_heights_and_grow_with_the_text() {
        assert_eq!(SMALL.row(), px(28.));
        assert_eq!(LIST.row(), px(32.));
    }
}
