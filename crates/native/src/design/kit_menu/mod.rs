//! GPUI Kit's menu (its `PopupMenu`, the drop-down and the right-click triggers), copied so that
//! its rows follow the app's menu shape ([`crate::design::menu`]): Kit draws every row 26 px high
//! with its theme's control radius (8 px) inside a 4 px inset of an 8 px popover, so the
//! highlighted row's corners were not concentric with the menu's, and neither is settable through
//! Kit's API (the height and radius are read inside `PopupMenu::render`). Everything else is Kit's:
//! the keys (bound by Kit's own `init` in the `PopupMenu` key context, which these menus use too),
//! submenus, the accessibility roles and the dismiss and focus rules.
//!
//! Source: `gpui-component` 0.10.0 (the crate GPUI Kit 0.10.0 re-exports as `component`),
//! `src/menu/{popup_menu,menu_item,dropdown_menu,context_menu}.rs`, Apache-2.0, © Longbridge
//! (`licenses/Apache-2.0.txt`; `vendor/SOURCES.md`, `THIRD_PARTY_NOTICES.md`). Changes: the row
//! height and radius (`popup_menu.rs`, `render_item` and `RenderOptions`), Kit's tests left out,
//! Kit's key binding `init` left out (Kit's applies), the two methods only Kit's own
//! application menu bar and inputs called left out, and the right-click trigger no longer keeps a
//! focused text field's selection while its menu is open (Kit's private window state; our text
//! fields have menus of their own, `crate::menu::FieldMenu`); and (CP11.2) an item can draw an
//! editor's logo where its icon goes (`PopupMenuItem::picture`: Kit's `Icon` is a one-colour SVG
//! mask and several logos have their own colours), in the thread details' menu.
//! CP12.10: the gap between a row's sign and its words is `design::menu::ICON_GAP` (Kit's is 4 px),
//! and a label row is one row high.

mod context_menu;
mod dropdown_menu;
mod menu_item;
mod popup_menu;

pub use context_menu::{ContextMenu, ContextMenuExt, ContextMenuState};
pub use dropdown_menu::DropdownMenu;
pub use popup_menu::{PopupMenu, PopupMenuItem};
