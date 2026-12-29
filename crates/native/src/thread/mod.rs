//! The thread view (Phase 4, CP4.1 "Timeline and markdown"): the open thread's conversation in
//! the main area. [`ThreadModel`] holds the rows, the history pages and the streaming turn;
//! [`ThreadView`] draws them as a virtual list; [`markdown`] is GPUI Kit's markdown view with our
//! extensions (code block header, GitHub alerts, sideways tables, file links); [`data`] has the
//! parts with no GPUI in them; [`recording`] is a real turn kept as a test fixture.
//!
//! t3code: `apps/web/src/components/ChatView.tsx`, `chat/ChatCanvas.tsx`, `ChatMarkdown.tsx`,
//! `chat/MessagesTimeline.tsx`. References: `app-thread-dark.png`,
//! `app-codeblock_closeup-dark.png`, `app-hover_reply_closeup-dark.png`. The header
//! ([`header`], CP4.3: title, project, git, model, the actions menu) is the title bar's middle.
//! CP8.4: the virtual list of our own ([`scroller`]: rows measured once parsed, the reading
//! position kept across width changes), the message navigator ([`navigator`]), long prompts
//! folded and Retry on each prompt ([`view`], [`model`]). CP10.7: find in the thread ([`find`]:
//! `Ctrl+F`, the core's search over the whole conversation, the matches highlighted). CP11.10: every
//! row starts on one left edge ([`edge`]). CP11.14: a failed request that is tried again shows
//! under the newest row ([`retry`]). CP11.21, CP12.1: the subagents of the thread ([`delegations`],
//! [`subagent`]), a line each ([`subagent_row`]), and one's timeline in the right panel
//! ([`subagent_view`]). CP11.25: where the agent is told that
//! background work ended there is a line ([`background_line`]).

use gpui_kit::Action;
use serde::Deserialize;

pub mod ansi;
pub mod background_line;
pub mod blocks;
pub mod branch_menu;
pub mod python_menu;
pub mod cards;
pub mod change_kinds;
pub mod composer;
pub mod data;
pub mod delegations;
pub mod details;
pub mod details_tip;
pub mod diff;
pub mod edge;
pub mod failure;
pub mod find;
pub mod head;
pub mod header;
pub mod header_data;
pub mod item_menu;
pub mod links;
pub mod selector;
#[cfg(test)]
mod header_tests;
pub mod markdown;
pub mod model;
pub mod navigator;
pub mod new_thread;
pub mod now;
mod now_details;
pub mod recording;
pub mod retry;
pub mod scroller;
pub mod skill_chip;
pub mod subagent;
pub mod subagent_row;
pub mod subagent_view;
#[cfg(test)]
mod tests;
pub mod todo;
pub mod tools;
pub mod turn_actions;
pub mod view;
pub mod work;

pub use composer::{ComposerModel, ComposerView, ComposerViewEvent};
pub use details::{DetailsEvent, ThreadDetails};
pub use header::{HeaderEvent, ThreadHeader};
pub use model::{ThreadEvent, ThreadModel, remember_git};
pub use view::ThreadView;

/// Open a file in the right panel, at a line: what a file link in a message asks for. The right
/// panel's file view is Phase 6; until then the workspace opens the panel and says which file.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = thread, no_json)]
pub struct OpenFileInPanel {
    pub path: String,
    pub line: Option<u32>,
}

/// Open the diff tab, on one file when `path` is given (an edit card's "open diff", a changed
/// file of a turn's footer). The right panel's diff is Phase 6; until then the workspace opens the
/// panel and says which file.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = thread, no_json)]
pub struct OpenDiffTab {
    pub path: Option<String>,
}

/// Show a subagent in the right panel (CP12.1): a click on its line, in the list of what runs, in
/// the thread details card or on the line that says it has ended. It is subagent `index` of the call `call`; `delegation`
/// says which call of that id ([`delegations::ChildId`]), when it is known.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = thread, no_json)]
pub struct OpenSubagent {
    pub call: String,
    pub index: usize,
    pub delegation: Option<u64>,
}

/// Show a skill's text in the right panel: a click on its chip, in the composer or in a message. A
/// skill is named, never a file: the core says which file that is ([`crate::model::Backend`]'s
/// `skill_document`).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = thread, no_json)]
pub struct OpenSkillInPanel {
    pub name: String,
}

/// Open an Athena screen (a memory or skill write card, a toast): `screen` is `memory`, `user`,
/// `skill` (`target`: the skill's name), `skills`, `staging` or `learned` (the review results).
/// The workspace opens the settings on that page.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = thread, no_json)]
pub struct OpenScreen {
    pub screen: String,
    pub target: String,
}

impl OpenFileInPanel {
    /// `path:line`, or the path alone.
    pub fn label(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.path),
            None => self.path.clone(),
        }
    }
}
