//! Accessibility for our own clickable elements (CP8.1). GPUI Kit's controls (`Button`, `Switch`,
//! `Input`) already have a role, a name, a Tab stop and a keyboard action; a `div` with a click
//! handler has none of them: it is missing from the accessibility tree (a node needs an id and a
//! role) and the keyboard cannot reach it. Every such `div` says which of two it is:
//!
//! - [`AccessibleExt::control`]: a control the keyboard reaches by itself: role, name, a Tab stop
//!   and the focus ring (the `ring` token, drawn inside the element so nothing moves and no
//!   clipping parent cuts it off). GPUI clicks a focused element on Enter and Space.
//! - [`AccessibleExt::named`]: an entry whose keys something else handles (a menu under a text
//!   field, a list moved through with the arrow keys): role and name, no Tab stop. In a list the
//!   chosen entry should also say `aria_active_descendant`, so a screen reader follows the keys
//!   (the container of such a list is a `control`).
//!
//! The name is what a screen reader says: the row's title, not its id. Never put a secret, a whole
//! file or a whole command in it. `testing::tests` and `crate::a11y_tests` fail on a clickable
//! element without a role and on a control without a name.
//!
//! GPUI builds the tree with AccessKit, which Windows reads through UI Automation. It needs no
//! switch of ours: it is built when assistive technology (or `scripts/native/a11y-check.ps1`)
//! asks the window for it. t3code: the `aria-label`s and `focus-visible:ring-ring` of
//! `components/ui/*`.

use gpui_kit::{
    App, BoxShadow, FocusHandle, Hsla, Role, SharedString, StatefulInteractiveElement, Styled as _,
    Window, point, px,
};

/// The width of the focus ring (t3code's `ring-2`).
pub const RING_WIDTH: f32 = 2.;

/// The focus ring: an inset shadow in `color`.
pub fn ring(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(RING_WIDTH),
        inset: true,
    }]
}

/// Roles, names and keyboard focus for an element with an id.
pub trait AccessibleExt: StatefulInteractiveElement + Sized {
    /// An entry reached by other keys: its role and name.
    fn named(self, role: Role, name: impl Into<SharedString>) -> Self {
        self.role(role).aria_label(name.into())
    }

    /// A control: role, name, a Tab stop and the focus ring. Enter and Space click it.
    fn control(self, role: Role, name: impl Into<SharedString>, ring_color: Hsla) -> Self {
        self.named(role, name)
            .tab_index(0)
            .focus_visible(move |style| style.shadow(ring(ring_color)))
    }
}

impl<E: StatefulInteractiveElement> AccessibleExt for E {}

/// The keyboard of a modal question: while it is open the focus is inside it (Tab and Shift+Tab
/// go round its buttons: wrap its box with `focus_trap(.., &modal.handle)`), and when it closes
/// the focus goes back to its owner (the list or screen that asked: the control that was pressed
/// may be gone with what was deleted). The only focus traps of the app besides the palette and
/// the finder; the terminal and the text editors keep Tab and are left with F6.
pub struct Modal {
    /// The trap's container.
    pub handle: FocusHandle,
    open: bool,
}

impl Modal {
    pub fn new(cx: &mut App) -> Self {
        Self {
            handle: cx.focus_handle(),
            open: false,
        }
    }

    /// Call from `render`, with whether the question is shown and where the keyboard goes after.
    pub fn sync(&mut self, open: bool, owner: &FocusHandle, window: &mut Window, cx: &mut App) {
        if open && !self.handle.contains_focused(window, cx) {
            window.focus(&self.handle, cx);
        } else if !open && self.open {
            // Not when something else took the keyboard meanwhile.
            if window.focused(cx).is_none() || self.handle.contains_focused(window, cx) {
                window.focus(owner, cx);
            }
        }
        self.open = open;
    }
}
