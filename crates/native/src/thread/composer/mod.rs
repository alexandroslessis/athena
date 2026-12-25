//! The composer (Phase 5, CP5.1 "Input and sending"): where the user writes to the open thread or
//! starts a new one. [`ComposerModel`] holds what the footer shows and does the sends, the queue
//! and the picks through the [`crate::model::Backend`]; [`ComposerView`] is the card (the input,
//! the footer, the queue above it); [`data`] has the parts with no GPUI in them (the modes, the
//! efforts, the model list and its filter, the queue, the drafts kept in `native-ui.json`).
//!
//! The same model and view are the editor of a sent message, in place in the thread
//! ([`editor`], CP11.17).
//!
//! And they are the composer of a subagent that runs, in the right panel ([`child`], CP12.2).
//!
//! t3code: `apps/web/src/components/chat/ChatComposer.tsx` and `Composer*`; references and the
//! parts left out are named in [`view`]'s header. Later checkpoints add `@` mentions, the `/`
//! menu and attachments (CP5.2) and the approval and question panels (CP5.3).

pub mod ask;
pub mod attach;
pub mod background;
pub mod child;
pub mod data;
pub mod drop;
pub mod editor;
pub mod mention;
pub mod model;
pub mod models;
pub mod panel;
#[cfg(test)]
mod real_tests;
pub mod strip;
pub mod suggest;
#[cfg(test)]
mod tests;
pub mod view;
#[cfg(test)]
mod wiring_tests;

pub use model::{Choices, ComposerEvent, ComposerModel, Subagent, Target};
pub use view::{ComposerView, ComposerViewEvent, Menu};
