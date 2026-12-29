//! The design layer: the tokens every view takes its colours, gaps, radii and sizes from
//! ([`tokens`]) and the components built on them, which views use instead of building controls
//! from bare `div`s: [`Button`] and its icon form, [`ListRow`] and [`ThreadRow`], [`SectionHeader`],
//! [`Panel`], [`Badge`], [`Kbd`], [`Tooltip`], [`Toast`], [`EmptyState`], [`MiddleTruncate`],
//! the one question before something is done ([`confirm`]), a text field's box ([`field`]) and
//! the "Details" toggle ([`details`]);
//! [`scroll`] keeps the mouse wheel in the scroll area under the pointer; [`menu`] is the shape
//! every menu and list shares (row height, concentric corners) and [`kit_menu`] GPUI Kit's menu,
//! copied so its rows take that shape.
//! Each wraps GPUI Kit's component where Kit has one that fits (the button's activation, focus and
//! accessibility are Kit's `Button`; icons are Kit's `Icon` over the Lucide set), takes every colour
//! from the active palette (`cx.design_theme().palette`, [`crate::theme::DesignTheme`]) and is a
//! story in the gallery with all its states. Each module's header names the t3code source it
//! copies and the reference screenshot it was checked against.

pub mod a11y;
pub mod badge;
pub mod button;
pub mod confirm;
pub mod details;
pub mod empty_state;
pub mod field;
pub mod icons;
pub mod kbd;
pub mod kit_menu;
pub mod list_row;
pub mod menu;
pub mod middle_truncate;
pub mod motion;
pub mod panel;
pub mod resize;
pub mod scroll;
pub mod section_header;
pub mod toast;
pub mod tokens;
pub mod tooltip;
pub mod when;

pub use badge::Badge;
pub use button::{Button, IconButton};
pub use confirm::Confirm;
pub use empty_state::EmptyState;
pub use icons::AppAssets;
pub use kbd::{Kbd, KbdGroup};
pub use list_row::{ListRow, ThreadRow};
pub use middle_truncate::MiddleTruncate;
pub use panel::Panel;
pub use section_header::SectionHeader;
pub use toast::{Toast, ToastSpec, Toasts};
pub use tokens::{Appearance, Color, Palette};
pub use tooltip::Tooltip;
