//! Find in the thread (`Ctrl+F`, CP10.7): a bar at the timeline's top right corner with the
//! query, "3 of 17", a case toggle, previous and next, and close. `Enter` and `F3` go to the next
//! match, `Shift+Enter` and `Shift+F3` to the previous one, `Esc` closes the bar and leaves the
//! thread where it was read.
//!
//! **The search is the core's** (`athena_core::find`, through [`crate::model::Backend`]): over the
//! whole conversation, loaded or not, typed messages and replies only (no reasoning, no tool
//! calls or their output), a match never crossing from one message into the next, white space
//! within a message read as one space. It runs on the background executor, one at a time: a
//! keystroke meanwhile asks again when it ends, and an answer to an older query is dropped
//! ([`FindState`], the model's `run_find`). Going to a match not loaded yet loads it with the
//! message navigator's jump (CP10.4, `ThreadModel::jump_to_message`).
//!
//! **The matches are highlighted in the message text.** GPUI Kit's markdown view takes
//! highlights over the text it renders (`TextViewState::set_range_highlights`, ranges of its
//! rendered text, converted from the Markdown source with `RenderedText::range_for_source`) and
//! scrolls a range into view (`reveal_range`). Each drawn message's own text is searched again
//! with the core's matcher (`athena_core::find::matches`, the same rules), so the highlights are
//! those of the text on the screen; the current match is the one whose place in its message
//! ([`athena_core::find::Hit::occurrence`]) the core's answer names. A highlight never changes
//! layout (Kit paints it behind the glyphs).
//!
//! **The bar covers nothing.** While it is open the conversation starts [`BAND`] lower, below it,
//! wherever the thread is read, and goes back up when it closes. (Until CP12.6 the bar floated over
//! the messages: only the first row and the current match were kept from under it.)
//!
//! t3code has no find in a thread; the bar has the look of the panel's file finder
//! (`panel/finder.rs`: the search icon, a bare input, the glass panel's surface and edge) in the
//! place and order of VS Code's and Zed's find widgets (count, case, previous, next, close).
//! t3code: none.

use std::collections::HashMap;

use athena_core::find::{Found, Hit};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Sizable as _, Size as KitSize,
        input::{Input, InputEvent, InputState},
    },
    div, px,
};

use super::model::ThreadModel;
use crate::design::a11y::AccessibleExt as _;
use crate::design::{
    button::{self, Variant, icon_button},
    icons::icon,
    menu,
    tokens::text,
};
use crate::dev::ProbeExt as _;
use crate::menu::FieldMenu as _;
use crate::theme::DesignTheme as _;

gpui_kit::actions!(
    thread_find,
    [
        /// `Enter`, `F3`: the next match.
        FindNext,
        /// `Shift+Enter`, `Shift+F3`: the previous match.
        FindPrevious,
        /// `Esc` in the bar: close it.
        CloseFind,
    ]
);

/// The key context of the find bar (its `Esc`).
pub const CONTEXT: &str = "ThreadFind";
/// The key context of the thread view (its `F3` and `Shift+F3`, wherever the focus is in it).
pub const THREAD_CONTEXT: &str = "Thread";
/// The bar's width and height.
pub const WIDTH: f32 = 400.;
pub const HEIGHT: f32 = 40.;
/// Its distance from the timeline's top and right edges.
pub const INSET: f32 = 12.;
/// The band at the timeline's top that is the bar's while it is open, with a little air under it.
pub const BAND: f32 = INSET + HEIGHT + 8.;

/// Binds the find keys: `Esc` in the bar, `F3` and `Shift+F3` anywhere in the thread view.
/// (`Enter` and `Shift+Enter` are the input's own: it says which with its `PressEnter` event.)
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseFind, Some(CONTEXT)),
        KeyBinding::new("f3", FindNext, Some(THREAD_CONTEXT)),
        KeyBinding::new("shift-f3", FindPrevious, Some(THREAD_CONTEXT)),
    ]);
}

/// One drawn message's highlights as last set: the find state they were made for and the text
/// they index (Kit's snapshot of its rendered text; a new parse is a new snapshot).
pub(super) struct Painted {
    pub(super) stamp: (u64, Option<usize>),
    pub(super) text: gpui_kit::base::text::RenderedText,
    /// The highlights Kit took (tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) shown: usize,
}

/// The find bar's state, kept by the thread's model (one per open thread).
#[derive(Default)]
pub struct FindState {
    pub(super) open: bool,
    pub(super) query: String,
    pub(super) case_sensitive: bool,
    /// The core's answer for [`Self::answered`].
    pub(super) found: Found,
    /// The query and case `found` answers (`None` before the first answer).
    pub(super) answered: Option<(String, bool)>,
    /// The match the view is on, in `found.hits`.
    pub(super) current: Option<usize>,
    /// The view went to `current` (else the next `Enter` goes there before moving on).
    pub(super) landed: bool,
    /// A search runs on the background executor.
    pub(super) searching: bool,
    /// The query changed while it ran: it runs again when it ends.
    pub(super) dirty: bool,
    /// The next answer keeps the place (a turn ended: the same query, more text).
    pub(super) keep_place: bool,
    /// Why the last search failed.
    pub(super) error: Option<String>,
    /// Bumped on every change of the query or the case: the highlights are made again.
    pub(super) generation: u64,
    /// The current match's message is being loaded (a jump): it is gone to when it is in.
    pub(super) pending: bool,
    /// The row (key) the current match is in, once gone to.
    pub(super) target: Option<u64>,
    /// The current match is scrolled into view when its row is next drawn.
    pub(super) reveal: bool,
    /// The bar opened and the conversation has not been laid out below it yet.
    pub(super) placing: bool,
    /// Each drawn message's highlights, by row key.
    pub(super) painted: HashMap<u64, Painted>,
    /// Searches started (tests).
    pub(super) searches: usize,
    /// The message asked for from outside (the palette's "In threads", CP12.13), by its turn's
    /// typed message and its place among the replies: gone to when the search has answered and
    /// the thread is loaded.
    pub(super) wanted: Option<(Option<usize>, Option<usize>)>,
}

impl FindState {
    /// Whether the bar is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the conversation is still to be laid out below the bar that opened.
    pub fn placing(&self) -> bool {
        self.open && self.placing
    }

    /// The query typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Whether case counts.
    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// The matches of the last answer, in reading order.
    pub fn hits(&self) -> &[Hit] {
        &self.found.hits
    }

    /// The match the view is on.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The current match.
    pub fn current_hit(&self) -> Option<&Hit> {
        self.current.and_then(|i| self.found.hits.get(i))
    }

    /// Whether a search is running or waiting to run (the tests settle on it).
    pub fn busy(&self) -> bool {
        self.searching || self.dirty
    }

    /// Searches started so far (tests).
    pub fn searches(&self) -> usize {
        self.searches
    }

    /// Whether the text should show highlights: the bar is open with something typed.
    pub(super) fn active(&self) -> bool {
        self.open && !self.query.trim().is_empty()
    }

    /// Whether the last answer is for what is typed now.
    fn answered_now(&self) -> bool {
        self.answered
            .as_ref()
            .is_some_and(|(query, case)| *query == self.query && *case == self.case_sensitive)
    }

    /// What the bar says about the matches: nothing before a query, "Searching..." until the
    /// answer to it, "No results", "3 of 17" (`10,000+` when the list was cut), "17 matches"
    /// before one is chosen.
    pub fn count_label(&self) -> String {
        if self.query.trim().is_empty() {
            return String::new();
        }
        if !self.answered_now() {
            return "Searching...".to_string();
        }
        if self.error.is_some() {
            return "Could not search".to_string();
        }
        let n = self.found.hits.len();
        if n == 0 {
            return "No results".to_string();
        }
        let total = format!(
            "{}{}",
            crate::panel::finder::group_digits(n),
            if self.found.truncated { "+" } else { "" }
        );
        match self.current {
            Some(i) => format!("{} of {total}", crate::panel::finder::group_digits(i + 1)),
            None if n == 1 => "1 match".to_string(),
            None => format!("{total} matches"),
        }
    }
}

/// What the bar tells the thread view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindBarEvent {
    /// `Esc` or the close button: the bar closed (the thread view takes the focus back).
    Closed,
}

/// The bar: an input over the thread model's [`FindState`].
pub struct FindBar {
    model: Entity<ThreadModel>,
    input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FindBarEvent> for FindBar {}

impl Focusable for FindBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl FindBar {
    /// The bar over `model`'s find state, its input holding the query typed last.
    pub fn new(model: Entity<ThreadModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = model.read(cx).find_state().query().to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Find in thread")
        });
        input.update(cx, |input, cx| input.set_value(&query, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &input,
                window,
                |this, input, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        let query = input.read(cx).value().to_string();
                        this.model.update(cx, |m, cx| {
                            let case = m.find_state().case_sensitive();
                            m.set_find_query(&query, case, cx);
                        });
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        let forward = !*shift;
                        this.model.update(cx, |m, cx| m.find_step(forward, cx));
                    }
                    _ => {}
                },
            ),
            cx.observe(&model, |_, _, cx| cx.notify()),
        ];
        Self {
            model,
            input,
            _subscriptions: subscriptions,
        }
    }

    /// Puts the model's query in the input when it holds another.
    pub fn sync_query(&self, window: &mut Window, cx: &mut App) {
        let query = self.model.read(cx).find_state().query().to_string();
        self.input.update(cx, |input, cx| {
            if input.value().as_ref() != query {
                input.set_value(&query, window, cx);
            }
        });
    }

    /// Puts the keyboard in the input with the query selected, so typing replaces it.
    pub fn focus_input(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// The input's text (tests).
    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn toggle_case(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        self.model.update(cx, |m, cx| {
            let case = !m.find_state().case_sensitive();
            m.set_find_query(&query, case, cx);
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.close_find(cx));
        cx.emit(FindBarEvent::Closed);
    }
}

impl Render for FindBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let state = self.model.read(cx).find_state();
        let label = state.count_label();
        let none = state.hits().is_empty();
        let case = state.case_sensitive();
        let this = cx.entity();
        let step = |forward: bool, this: Entity<Self>| {
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                this.update(cx, |bar, cx| {
                    bar.model.update(cx, |m, cx| m.find_step(forward, cx))
                });
            }
        };
        let (case_bar, close_bar) = (this.clone(), this.clone());
        div()
            .id("find-bar")
            .key_context(CONTEXT)
            .named(gpui_kit::Role::Search, "Find in thread")
            .on_action(cx.listener(|this, _: &CloseFind, _, cx| this.close(cx)))
            .flex()
            .items_center()
            .gap(px(4.))
            .w(px(WIDTH))
            .max_w_full()
            .h(px(HEIGHT))
            .pl(px(12.))
            .pr(px(6.))
            .rounded(menu::LIST.radius)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .shadow_md()
            .child(
                icon(IconName::Search)
                    .with_size(KitSize::Size(px(14.)))
                    .text_color(palette.muted_foreground.hsla()),
            )
            .child(
                div()
                    .id("find-input")
                    .flex_1()
                    .min_w_0()
                    .ml(px(4.))
                    .field_menu(&self.input)
                    .child(
                        Input::new(&self.input)
                            .aria_label("Find in thread")
                            .appearance(false)
                            .small(),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("find-count")
                    .flex_shrink_0()
                    .px(px(4.))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.muted_foreground.hsla())
                    .named(gpui_kit::Role::Status, label.clone())
                    .child(SharedString::from(label))
                    .probe(),
            )
            .child(
                icon_button("find-case", IconName::CaseSensitive, "Match case")
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .selected(case)
                    .on_click(move |_, _, cx| {
                        case_bar.update(cx, |bar, cx| bar.toggle_case(cx));
                    }),
            )
            .child(
                icon_button(
                    "find-previous",
                    IconName::ChevronUp,
                    "Previous match (Shift+Enter)",
                )
                .variant(Variant::Ghost)
                .size(button::Size::Xs)
                .disabled(none)
                .on_click(step(false, this.clone())),
            )
            .child(
                icon_button("find-next", IconName::ChevronDown, "Next match (Enter)")
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .disabled(none)
                    .on_click(step(true, this.clone())),
            )
            .child(
                icon_button("find-close", IconName::Close, "Close (Esc)")
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| {
                        close_bar.update(cx, |bar, cx| bar.close(cx));
                    }),
            )
            .probe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::transcript::Speaker;

    fn hit() -> Hit {
        Hit {
            speaker: Speaker::User,
            turn_row: Some(1),
            reply: None,
            occurrence: 0,
            range: 0..1,
            line: "a".into(),
            line_range: 0..1,
        }
    }

    #[core::prelude::v1::test]
    fn the_count_says_where_the_search_is() {
        let mut state = FindState::default();
        assert_eq!(state.count_label(), "");
        state.query = "parser".into();
        assert_eq!(state.count_label(), "Searching...");
        state.answered = Some(("parser".into(), false));
        assert_eq!(state.count_label(), "No results");
        state.found.hits = vec![hit(); 17];
        assert_eq!(state.count_label(), "17 matches");
        state.current = Some(2);
        assert_eq!(state.count_label(), "3 of 17");
        state.found.hits = vec![hit(); 10_000];
        state.found.truncated = true;
        assert_eq!(state.count_label(), "3 of 10,000+");
        // An answer to an older query, or to the other case, is not what is typed now.
        state.case_sensitive = true;
        assert_eq!(state.count_label(), "Searching...");
    }
}
