//! The command palette: `Ctrl+K` opens it over actions, threads and projects, `Ctrl+Shift+P`
//! over the actions only. One input at the top, grouped results under it, a line of keys at the
//! bottom, Up and Down to move, Enter to run, Esc to close; the matching characters are drawn bold.
//! The entries are the workspace's (`Workspace::palette_items_with`).
//!
//! CP12.10: every action has a sign of its own and other words it is found by
//! ([`keymap::CommandDef`]), the palette does not list itself, "New thread in ..." is first, and
//! before anything is typed the recent threads stand right under it ([`arrange`]).
//!
//! CP12.13: **what was said** is searched too, under "In threads" after the other groups, each row
//! the line found with its thread's title; a pick opens the thread there. The palette asks
//! ([`PaletteEvent::Typed`]) [`SEARCH_PAUSE`] after the typing stops; the workspace searches off
//! the interface's thread and answers with [`Palette::set_found`], which drops an answer for what
//! is no longer typed. t3code's palette has no such search.
//!
//! Two parts. The **search** ([`near`], [`search`]) is plain functions: a query is split on
//! spaces and every word must be found inside the title (or its subtitle), as letters that belong
//! together: a run, a word with a letter or two left out, or the first letters of words. Scores
//! favour a match at the start, at word starts and in an unbroken run, and punish gaps. ([`fuzzy`]
//! takes letters however far apart: right for a path or a branch, whose lists use it, but in a
//! list of sentences "tog" found "Quick question about regex".) It is our own matcher rather than
//! a crate: nothing in `Cargo.lock` does this and the lists are a few hundred entries. The
//! **view** ([`Palette`]) is a GPUI entity that emits [`PaletteEvent`]s; the workspace decides
//! what running an item does.
//!
//! t3code: `apps/web/src/components/CommandPalette.tsx`, `CommandPalette.logic.ts`,
//! `CommandPaletteResults.tsx` (groups, the active row, the kbd hints, the line of keys at the
//! bottom), `shortcuts/commandPaletteCommands.ts`. Reference: `palette-actions.png`; gallery
//! story: `palette`. Not copied: the thread preview pane, the sub-pages ("New thread in..." with
//! a list of projects: the palette's own Projects group does that here).

use std::{ops::Range, time::Duration};

use athena_core::find::{MIN_QUERY_CHARS, ThreadMatch};

use crate::design::tokens::TextWeight as _;
use crate::design::{menu, scroll};
use crate::menu::FieldMenu as _;
use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText,
    Subscription, Task, Window, actions,
    assets::IconName,
    component::{
        Icon, Sizable as _, Size as KitSize,
        input::{Input, InputEvent, InputState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::design::{
    KbdGroup,
    tokens::text,
};
use crate::dev::ProbeExt as _;
use crate::keymap;
use crate::theme::DesignTheme as _;

actions!(
    command_palette,
    [SelectNext, SelectPrevious, Confirm, Dismiss]
);

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A command from [`keymap::COMMANDS`].
    Action,
    /// A thread.
    Thread,
    /// A project.
    Project,
    /// Something said in a thread ([`Palette::set_found`]).
    Said,
}

impl Kind {
    /// The group heading.
    pub fn heading(self) -> &'static str {
        match self {
            Kind::Action => "Actions",
            Kind::Thread => "Threads",
            Kind::Project => "Projects",
            Kind::Said => "In threads",
        }
    }

}

/// The sign of an entry: an action's own ([`keymap::CommandDef::icon`]), else its kind's.
pub fn icon_of(item: &Item) -> IconName {
    match item.kind {
        Kind::Action => keymap::find(&item.id).map_or(IconName::Command, |c| c.icon),
        Kind::Thread => IconName::MessageSquare,
        Kind::Project => IconName::Folder,
        Kind::Said => IconName::MessageCircle,
    }
}

/// One entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What it is.
    pub kind: Kind,
    /// Its id (a command id, a thread id, a project path).
    pub id: String,
    /// The title searched and shown.
    pub title: String,
    /// A note under or beside the title (a project name, a folder), searched too.
    pub subtitle: Option<String>,
    /// The shortcut label (`Ctrl+B`).
    pub shortcut: Option<String>,
}

/// The command that opens a new thread: first in the palette, named after where it opens it.
pub const NEW_THREAD: &str = "chat.new";

/// That command's own words, without where it opens the thread.
const NEW_THREAD_TITLE: &str = "New thread";

/// Commands that open the palette itself: not entries of it.
pub const OWN: [&str; 2] = ["commandPalette.toggle", "commandPalette.actions"];

/// How many threads are listed before anything is typed.
pub const RECENT: usize = 5;

/// How long the typing has to pause before what was said is searched.
pub const SEARCH_PAUSE: Duration = Duration::from_millis(200);
/// The most rows "In threads" has.
pub const SAID_LIMIT: usize = 20;

/// Which entries the palette covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Actions, threads and projects (`Ctrl+K`).
    All,
    /// Only actions (`Ctrl+Shift+P`).
    Actions,
}

/// The commands as entries: "New thread" first, without the two that open the palette.
pub fn action_items() -> Vec<Item> {
    let mut commands: Vec<_> = keymap::COMMANDS
        .iter()
        .filter(|c| !OWN.contains(&c.id))
        .collect();
    commands.sort_by_key(|c| c.id != NEW_THREAD);
    commands
        .into_iter()
        .map(|c| Item {
            kind: Kind::Action,
            id: c.id.to_string(),
            title: c.title.to_string(),
            subtitle: None,
            shortcut: keymap::shortcut_label(c),
        })
        .collect()
}

fn is_boundary(c: char) -> bool {
    matches!(c, ' ' | '-' | '_' | '/' | '\\' | '.' | ':')
}

/// Matches `word` as a subsequence of `text`, ignoring case; the score (higher is better) and the
/// matched character indexes. Tries every place the first letter occurs and keeps the best.
pub fn fuzzy(word: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let word: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    if word.is_empty() {
        return Some((0, Vec::new()));
    }
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut best: Option<(i32, Vec<usize>)> = None;
    for start in (0..lower.len()).filter(|i| lower[*i] == word[0]) {
        let mut positions = vec![start];
        let mut at = start + 1;
        for letter in &word[1..] {
            match lower[at.min(lower.len())..]
                .iter()
                .position(|c| c == letter)
            {
                Some(offset) => {
                    positions.push(at + offset);
                    at += offset + 1;
                }
                None => break,
            }
        }
        if positions.len() != word.len() {
            continue;
        }
        let mut score = 0;
        for (n, &p) in positions.iter().enumerate() {
            let boundary = p == 0 || is_boundary(chars[p - 1]);
            score += 10;
            if boundary {
                score += 12;
            }
            if p == 0 {
                score += 8;
            }
            if n > 0 {
                let gap = p - positions[n - 1] - 1;
                score += if gap == 0 { 14 } else { -(gap.min(8) as i32) };
            }
        }
        // Shorter texts win ties: "New thread" over "New thread in a project".
        score -= (chars.len() / 8) as i32;
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, positions));
        }
    }
    best
}

/// The most letters a word of the query may leave out in one place and still be that word.
const LEFT_OUT: usize = 2;

/// A way to match the first letters of a word, up to the text's character `at`.
struct Partial {
    at: usize,
    /// It began at the start of a word: only then may it go on at the start of another.
    anchored: bool,
    score: i32,
    positions: Vec<usize>,
}

/// Matches `word` in `text` like [`fuzzy`], but only by letters that belong together: each is the
/// next one, one after at most [`LEFT_OUT`] others of the same word ("tgl" in "Toggle"), or the
/// first of a later word when the match began at one ("ts" in "Toggle sidebar").
pub fn near(word: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let word: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let Some((first, rest)) = word.split_first() else {
        return Some((0, Vec::new()));
    };
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let starts = |p: usize| chars[p].is_alphanumeric() && (p == 0 || !chars[p - 1].is_alphanumeric());
    let place = |p: usize| 10 + if starts(p) { 12 } else { 0 } + if p == 0 { 8 } else { 0 };
    let mut found: Vec<Partial> = (0..lower.len())
        .filter(|p| lower[*p] == *first)
        .map(|p| Partial {
            at: p,
            anchored: starts(p),
            score: place(p),
            positions: vec![p],
        })
        .collect();
    for letter in rest {
        let mut next: Vec<Partial> = Vec::new();
        for p in (0..lower.len()).filter(|p| lower[*p] == *letter) {
            for anchored in [true, false] {
                let step = |from: &Partial| {
                    let gap = (p - from.at - 1) as i32;
                    from.score + place(p) + if gap == 0 { 14 } else { -gap.min(8) }
                };
                let mut best: Option<&Partial> = None;
                for from in found.iter().filter(|f| f.at < p && f.anchored == anchored) {
                    let between = &chars[from.at + 1..p];
                    let goes_on = between.is_empty()
                        || (anchored && starts(p))
                        || (between.len() <= LEFT_OUT
                            && chars[from.at].is_alphanumeric()
                            && between.iter().all(|c| c.is_alphanumeric()));
                    if goes_on && best.is_none_or(|b| step(from) > step(b)) {
                        best = Some(from);
                    }
                }
                if let Some(from) = best {
                    let mut positions = from.positions.clone();
                    positions.push(p);
                    next.push(Partial { at: p, anchored, score: step(from), positions });
                }
            }
        }
        if next.is_empty() {
            return None;
        }
        found = next;
    }
    // The first of equals; shorter texts win ties, as in `fuzzy`.
    let best = found.into_iter().reduce(|a, b| if b.score > a.score { b } else { a })?;
    Some((best.score - (chars.len() / 8) as i32, best.positions))
}

/// A match: which entry, how well, and which characters of its title matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Index into the searched list.
    pub index: usize,
    /// The score.
    pub score: i32,
    /// Indexes (in characters) of the title that matched, for highlighting.
    pub positions: Vec<usize>,
}

/// The entries of `items` matching `query`, best first. An empty query gives every entry in list
/// order. Each space-separated word must match the title or the subtitle; the groups keep their
/// order (actions, threads, projects) and results are sorted within a group.
pub fn search(items: &[Item], query: &str) -> Vec<Hit> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits = Vec::new();
    'items: for (index, item) in items.iter().enumerate() {
        let mut score = 0;
        let mut positions = Vec::new();
        for word in &words {
            if let Some((s, p)) = near(word, &item.title) {
                score += s;
                positions.extend(p);
            } else if let Some((s, _)) = item.subtitle.as_deref().and_then(|t| near(word, t)) {
                // Found in the note: counts, but less than a title match.
                score += s - 10;
            } else if item.kind == Kind::Action && found_by_alias(&item.id, word) {
                score += 1;
            } else {
                continue 'items;
            }
        }
        // "New thread in docs" stands above the threads: a project's name alone must not find it,
        // or Enter would open a new thread where the thread or project of that name was meant.
        if item.id == NEW_THREAD
            && !words.is_empty()
            && !words
                .iter()
                .any(|w| near(w, NEW_THREAD_TITLE).is_some() || found_by_alias(&item.id, w))
        {
            continue;
        }
        positions.sort_unstable();
        positions.dedup();
        hits.push(Hit {
            index,
            score,
            positions,
        });
    }
    if !words.is_empty() {
        hits.sort_by(|a, b| {
            items[a.index]
                .kind
                .cmp(&items[b.index].kind)
                .then(b.score.cmp(&a.score))
                .then(a.index.cmp(&b.index))
        });
    }
    hits
}

/// Whether one of the command's other words begins with `word` ("dar" finds "dark"). Only the
/// start of a word: matching across the list of words would find almost anything.
fn found_by_alias(id: &str, word: &str) -> bool {
    let word = word.to_lowercase();
    keymap::find(id).is_some_and(|c| c.words.split_whitespace().any(|w| w.starts_with(&word)))
}

/// The entries to list, in order, each with the heading of its group. With something typed, or
/// without any thread or project in the list: [`search`]'s hits under their kind's heading. Before
/// anything is typed: "New thread in ..." first, then the [`RECENT`] threads (newest first, as the
/// list has them), then the other actions and the projects (all of them would hide the threads
/// below the fold; the older threads are found by typing).
pub fn arrange(items: &[Item], query: &str) -> Vec<(Hit, &'static str)> {
    let heading = |kind: Kind| kind.heading();
    let hits = search(items, query);
    let of = |hit: &Hit| items[hit.index].kind;
    if !query.trim().is_empty() || !hits.iter().any(|h| of(h) == Kind::Thread) {
        return hits
            .into_iter()
            .map(|h| {
                let kind = of(&h);
                (h, heading(kind))
            })
            .collect();
    }
    let (actions, rest): (Vec<Hit>, Vec<Hit>) = hits.into_iter().partition(|h| of(h) == Kind::Action);
    let (threads, projects): (Vec<Hit>, Vec<Hit>) =
        rest.into_iter().partition(|h| of(h) == Kind::Thread);
    let mut actions = actions.into_iter();
    let first: Vec<Hit> = actions.by_ref().take(1).collect();
    let more = if first.is_empty() { "Actions" } else { "More actions" };
    first
        .into_iter()
        .map(|h| (h, "Actions"))
        .chain(threads.into_iter().take(RECENT).map(|h| (h, "Recent threads")))
        .chain(actions.map(|h| (h, more)))
        .chain(projects.into_iter().map(|h| (h, "Projects")))
        .collect()
}

/// What the palette tells the workspace.
#[derive(Clone, Debug)]
pub enum PaletteEvent {
    /// The user picked an entry.
    Run(Item),
    /// The palette should close (Esc, a click outside).
    Dismiss,
    /// The typing paused: search what was said for this.
    Typed(String),
    /// The user picked a line found in a thread.
    Open(ThreadMatch),
}

/// The palette view.
pub struct Palette {
    mode: Mode,
    all: Vec<Item>,
    /// What was found in the threads: the rows after `all`'s, and where each leads.
    said: Vec<Item>,
    found: Vec<ThreadMatch>,
    /// The wait for the typing to pause.
    pause: Option<Task<()>>,
    /// What was asked for last (a space typed after it asks nothing new).
    asked: Option<String>,
    /// A search was asked for and has not answered.
    searching: bool,
    hits: Vec<Hit>,
    /// The group heading of each hit ([`arrange`]).
    headings: Vec<&'static str>,
    selected: usize,
    /// The result list's: it follows the arrow keys.
    scroll: ScrollHandle,
    query: Entity<InputState>,
    focus: FocusHandle,
    _subscription: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query.read(cx).focus_handle(cx)
    }
}

/// The widest the palette gets.
pub const WIDTH: f32 = 560.;
/// The tallest the result list gets.
pub const LIST_HEIGHT: f32 = 340.;
/// A result row's height.
pub const ROW_HEIGHT: f32 = 32.;
/// The most results listed (best first; type more to narrow).
pub const MAX_RESULTS: usize = 200;

impl Palette {
    /// A palette over `items` (the commands first, then threads and projects), in `mode`.
    pub fn new(mode: Mode, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder(match mode {
                    Mode::All => "Search actions, threads and projects",
                    Mode::Actions => "Search actions",
                })
        });
        let subscription =
            cx.subscribe_in(
                &query,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.typed(cx),
                    InputEvent::PressEnter { .. } => this.enter(cx),
                    _ => {}
                },
            );
        let mut palette = Self {
            mode,
            all: Vec::new(),
            said: Vec::new(),
            found: Vec::new(),
            pause: None,
            asked: None,
            searching: false,
            hits: Vec::new(),
            headings: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            query,
            focus: cx.focus_handle(),
            _subscription: subscription,
        };
        palette.set_items(items, cx);
        palette
    }

    /// Replaces the entries (a thread list that changed).
    pub fn set_items(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        self.all = items
            .into_iter()
            .filter(|i| self.mode == Mode::All || i.kind == Kind::Action)
            .collect();
        self.refresh(cx);
    }

    /// Focuses the input.
    pub fn focus_input(&self, window: &mut Window, cx: &mut App) {
        self.query.update(cx, |q, cx| q.focus(window, cx));
    }

    /// The text typed so far.
    pub fn query(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    /// Sets the text (a test, or "Theme: " prefilled by a command).
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value(text, window, cx));
        self.typed(cx);
    }

    /// The text changed: the list at once, what was said after a pause.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx).trim().to_string();
        let asks = self.mode == Mode::All && query.chars().count() >= MIN_QUERY_CHARS;
        let asked = asks.then(|| query.clone());
        if asks && self.asked == asked {
            return self.refresh(cx);
        }
        self.asked = asked;
        // What was found for the text before stays until the new answer: the list does not jump.
        if !asks {
            self.said.clear();
            self.found.clear();
        }
        self.searching = asks;
        self.pause = asks.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SEARCH_PAUSE).await;
                let _ = this.update(cx, |_, cx| cx.emit(PaletteEvent::Typed(query)));
            })
        });
        self.refresh(cx);
    }

    /// What was said, found for `query`, each with its thread's title. Dropped when something
    /// else is typed by now.
    pub fn set_found(
        &mut self,
        query: &str,
        found: Vec<(ThreadMatch, String)>,
        cx: &mut Context<Self>,
    ) {
        if self.mode != Mode::All || self.query(cx).trim() != query {
            return;
        }
        self.searching = false;
        let selected = self.selected;
        // The row of a line found before is looked for among the new ones.
        let line = self
            .hits
            .get(selected)
            .and_then(|hit| hit.index.checked_sub(self.all.len()))
            .map(|said| self.found[said].clone());
        (self.found, self.said) = found
            .into_iter()
            .map(|(found, title)| {
                let item = Item {
                    kind: Kind::Said,
                    id: found.session_id.clone(),
                    title: found.line.clone(),
                    subtitle: Some(title),
                    shortcut: None,
                };
                (found, item)
            })
            .unzip();
        self.refresh(cx);
        // The rows above are as they were, so what the user chose there keeps its place.
        self.selected = match line {
            None => selected.min(self.hits.len().saturating_sub(1)),
            Some(line) => self
                .hits
                .iter()
                .position(|hit| {
                    let said = hit.index.checked_sub(self.all.len());
                    said.is_some_and(|said| {
                        let found = &self.found[said];
                        (&found.session_id, &found.line) == (&line.session_id, &line.line)
                    })
                })
                .unwrap_or(0),
        };
        self.reveal_selected();
    }

    fn reveal_selected(&self) {
        if let Some(last) = self.hits.len().checked_sub(1) {
            let children = self.child_of(last) + 1;
            scroll::reveal(&self.scroll, self.child_of(self.selected), children);
        }
    }

    fn item(&self, index: usize) -> &Item {
        match index.checked_sub(self.all.len()) {
            Some(said) => &self.said[said],
            None => &self.all[index],
        }
    }

    /// The entries shown, best first, with the one selected.
    pub fn results(&self) -> Vec<&Item> {
        self.hits.iter().map(|h| self.item(h.index)).collect()
    }

    /// The selected row.
    pub fn selected(&self) -> usize {
        self.selected
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let mut listed = arrange(&self.all, &query);
        // The list is not virtual: a few hundred rows are drawn at most (thousands of threads
        // would otherwise all be laid out on every keystroke).
        listed.truncate(MAX_RESULTS);
        // What was said comes last, outside that bound: it has its own.
        listed.extend(self.found.iter().enumerate().map(|(at, found)| {
            let chars = |upto: usize| found.line[..upto].chars().count();
            let hit = Hit {
                index: self.all.len() + at,
                score: 0,
                positions: (chars(found.line_range.start)..chars(found.line_range.end)).collect(),
            };
            (hit, Kind::Said.heading())
        }));
        (self.hits, self.headings) = listed.into_iter().unzip();
        self.selected = 0;
        scroll::reveal(&self.scroll, 0, 0);
        cx.notify();
    }

    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        let n = self.hits.len() as isize;
        self.selected = (self.selected as isize + by).rem_euclid(n) as usize;
        self.reveal_selected();
        cx.notify();
    }

    /// The place of the result `ix` among the list's children: the headings are children too. The
    /// first result's is its heading, so the list goes back to its very top.
    fn child_of(&self, ix: usize) -> usize {
        let headings = 1 + (1..=ix).filter(|at| self.headings[*at] != self.headings[*at - 1]).count();
        if ix == 0 { 0 } else { ix + headings }
    }

    /// Enter: the selected row, but not a line found for what was typed before (the rows stay
    /// until the new answer): the user has not chosen it.
    fn enter(&mut self, cx: &mut Context<Self>) {
        let said = |hit: &Hit| hit.index >= self.all.len();
        if self.searching && self.hits.get(self.selected).is_some_and(said) {
            return;
        }
        self.confirm(cx);
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(self.selected) else {
            return;
        };
        match hit.index.checked_sub(self.all.len()) {
            Some(said) => cx.emit(PaletteEvent::Open(self.found[said].clone())),
            None => cx.emit(PaletteEvent::Run(self.all[hit.index].clone())),
        }
    }

    fn row(&self, ix: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let item = self.item(hit.index);
        let selected = ix == self.selected;
        let said = item.kind == Kind::Said;
        // A line of a message is one run of text, so it ends in an ellipsis where it is cut.
        let title = match hit.index.checked_sub(self.all.len()) {
            Some(at) => {
                let found = &self.found[at];
                let bold = HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                };
                StyledText::new(found.line.clone())
                    .with_highlights([(found.line_range.clone(), bold)])
                    .into_any_element()
            }
            None => highlighted(&item.title, &hit.positions),
        };
        div()
            .id(("result", ix))
            .named(gpui_kit::Role::ListBoxOption, item.title.clone())
            .aria_selected(selected)
            .flex()
            .items_center()
            .gap(menu::ICON_GAP)
            // A list taller than its room scrolls; its rows are never squeezed (they were 20 px).
            .flex_shrink_0()
            .h(px(ROW_HEIGHT))
            .px(px(10.))
            .rounded(menu::LIST.row_radius())
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .when(selected, |d| d.bg(palette.accent.hsla()))
            .hover(move |s| s.bg(palette.accent.hsla()))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = ix;
                this.confirm(cx);
            }))
            .child(
                Icon::new(icon_of(item))
                    .with_size(KitSize::Size(px(16.)))
                    .text_color(palette.muted_foreground.hsla()),
            )
            .child(
                div()
                    .id("title")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(!said, |d| d.weight_medium())
                    .child(title)
                    .probe(),
            )
            .when_some(item.subtitle.clone(), |d, note| {
                d.child(
                    div()
                        .id("note")
                        .flex_shrink_0()
                        // A thread's title beside a line found in it leaves the line its room.
                        .when(said, |d| {
                            d.max_w(px(160.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                        })
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(note),
                )
            })
            .when_some(item.shortcut.clone(), |d, shortcut| {
                d.child(KbdGroup::new(&shortcut))
            })
            .probe()
            .into_any_element()
    }
}

/// The title as styled text: matched characters bold. One run of text, not a row of pieces, so a
/// title that does not fit its row ends in an ellipsis (it was cut in the middle of a letter).
pub(crate) fn highlighted(title: &str, positions: &[usize]) -> AnyElement {
    StyledText::new(SharedString::from(title.to_string()))
        .with_highlights(matched_ranges(title, positions))
        .into_any_element()
}

/// The byte ranges of the matched characters, neighbours joined.
fn matched_ranges(title: &str, positions: &[usize]) -> Vec<(Range<usize>, HighlightStyle)> {
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let mut ranges: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (ix, (at, c)) in title.char_indices().enumerate() {
        if !positions.contains(&ix) {
            continue;
        }
        let end = at + c.len_utf8();
        match ranges.last_mut() {
            Some((range, _)) if range.end == at => range.end = end,
            _ => ranges.push((at..end, bold)),
        }
    }
    ranges
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        // Group headings where the kind changes.
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last: Option<&str> = None;
        for (ix, hit) in self.hits.clone().iter().enumerate() {
            let heading = self.headings[ix];
            if last != Some(heading) {
                rows.push(
                    div()
                        .id(("heading", ix))
                        .flex_shrink_0()
                        .px(px(10.))
                        .pt(px(8.))
                        .pb(px(4.))
                        .text_size(text::XS.size())
                        .line_height(text::XS.line_height())
                        .weight_medium()
                        .text_color(palette.muted_foreground.hsla())
                        .child(heading)
                        .into_any_element(),
                );
                last = Some(heading);
            }
            rows.push(self.row(ix, hit, cx));
        }
        let empty = self.hits.is_empty();
        let _ = window;
        div()
            .id("palette")
            .key_context("CommandPalette")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.enter(cx)))
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(PaletteEvent::Dismiss)))
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .max_w_full()
            .rounded(menu::LIST.radius)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .overflow_hidden()
            .child(
                div()
                    .id("search")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(48.))
                    .px(px(14.))
                    .border_b_1()
                    .border_color(palette.border.hsla())
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(KitSize::Size(px(16.)))
                            .text_color(palette.muted_foreground.hsla()),
                    )
                    .child(
                        div().flex_1().field_menu(&self.query).child(
                            Input::new(&self.query)
                                .aria_label("Search commands, threads and projects")
                                .appearance(false),
                        ),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("results")
                    .flex()
                    .flex_col()
                    .p(menu::LIST.inset)
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .when(empty, |d| {
                        let says = if self.searching {
                            "Searching..."
                        } else {
                            "No matches"
                        };
                        d.child(
                            div()
                                .id("none")
                                .py(px(24.))
                                .text_center()
                                .text_size(text::SM.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(says)
                                .probe_text(says),
                        )
                    })
                    .children(rows)
                    .probe(),
            )
            .child(keys_line(&palette))
            .probe()
    }
}

/// The line at the bottom: what the keys do.
fn keys_line(palette: &crate::design::Palette) -> impl IntoElement + use<> {
    let part = |id: &'static str, keys: &[&str], word: &'static str| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .children(keys.iter().map(|k| KbdGroup::new(k)))
            .child(word)
            .probe()
    };
    div()
        .id("palette-keys")
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(palette.border.hsla())
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(palette.muted_foreground.hsla())
        .child(part("palette-key-move", &["↑", "↓"], "Navigate"))
        .child(part("palette-key-run", &["Enter"], "Select"))
        .child(part("palette-key-close", &["Esc"], "Close"))
        .probe()
}

/// Binds the palette's keys (in its own context, so they do not leak).
pub fn bind(cx: &mut App) {
    use gpui_kit::KeyBinding;
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some("CommandPalette")),
        KeyBinding::new("up", SelectPrevious, Some("CommandPalette")),
        KeyBinding::new("ctrl-n", SelectNext, Some("CommandPalette")),
        KeyBinding::new("ctrl-p", SelectPrevious, Some("CommandPalette")),
        KeyBinding::new("enter", Confirm, Some("CommandPalette")),
        KeyBinding::new("escape", Dismiss, Some("CommandPalette")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_characters_are_byte_ranges_with_neighbours_joined() {
        // Positions count characters; the ranges are in bytes ("é" is two).
        let ranges: Vec<_> = matched_ranges("héllo world", &[1, 2, 6])
            .into_iter()
            .map(|(range, _)| range)
            .collect();
        assert_eq!(ranges, vec![1..4, 7..8]);
    }

    fn item(kind: Kind, title: &str) -> Item {
        Item {
            kind,
            id: title.to_lowercase(),
            title: title.into(),
            subtitle: None,
            shortcut: None,
        }
    }

    #[core::prelude::v1::test]
    fn a_word_matches_as_a_case_insensitive_subsequence() {
        assert!(fuzzy("tgl", "Toggle sidebar").is_some());
        assert!(fuzzy("TOGGLE", "Toggle sidebar").is_some());
        assert!(fuzzy("xyz", "Toggle sidebar").is_none());
        // In order: "ba" is not in "ab".
        assert!(fuzzy("ba", "ab").is_none());
        assert_eq!(fuzzy("", "anything"), Some((0, vec![])));
    }

    #[core::prelude::v1::test]
    fn matched_positions_are_reported() {
        let (_, positions) = fuzzy("ts", "Toggle sidebar").unwrap();
        assert_eq!(positions, vec![0, 7], "the T and the s of sidebar");
    }

    /// Flaw 29 of Phase 12: "tog" found "Quick question about regex".
    #[core::prelude::v1::test]
    fn letters_far_apart_are_not_a_match() {
        for (word, text) in [
            ("tog", "Quick question about regex"),
            ("tog", "Port the parser"),
            ("se", "Close tab"),
            ("side", "Slide the window open"),
            ("ts", "Port the sidebar"),
            ("nt", "Open in a tab"),
        ] {
            let found = near(word, text);
            let whole = found.as_ref().map(|(_, at)| at.clone());
            let close = |at: &[usize]| at.windows(2).all(|w| w[1] - w[0] <= LEFT_OUT + 1);
            let initials = |at: &[usize]| {
                at.iter().all(|p| *p == 0 || !text.chars().nth(p - 1).unwrap().is_alphanumeric())
            };
            assert!(
                whole.as_deref().is_none_or(|at| close(at) || initials(at)),
                "{word} in {text}: {whole:?}"
            );
        }
        assert_eq!(near("tog", "Quick question about regex"), None);
        assert_eq!(near("tog", "Quit the old plugin"), None);
        assert_eq!(near("se", "Slow machine"), None);
        // What stays: a run anywhere, a word with letters left out, first letters.
        let at = |word: &str, text: &str| near(word, text).map(|(_, at)| at);
        assert_eq!(at("gex", "Quick question about regex"), Some(vec![23, 24, 25]));
        assert_eq!(at("tgl", "Toggle sidebar"), Some(vec![0, 3, 4]));
        assert_eq!(at("ts", "Toggle sidebar"), Some(vec![0, 7]));
        // The first "s" on the way is not the one: every way is tried.
        assert_eq!(at("nts", "New test, then sidebar"), Some(vec![0, 4, 15]));
        assert_eq!(near("", "anything"), Some((0, vec![])));
        assert_eq!(near("x", ""), None);
        // And the list says so.
        let items = vec![
            item(Kind::Action, "Toggle sidebar"),
            item(Kind::Thread, "Quick question about regex"),
        ];
        let hits = search(&items, "tog");
        assert_eq!(hits.iter().map(|h| h.index).collect::<Vec<_>>(), [0]);
    }

    #[core::prelude::v1::test]
    fn word_starts_and_runs_beat_scattered_letters() {
        let score = |q, t| near(q, t).unwrap().0;
        // "side" as a run at a word start beats the same letters spread out.
        assert!(score("side", "Toggle sidebar") > score("side", "Slide in the editor"));
        // A prefix beats a middle match.
        assert!(score("new", "New thread") > score("new", "Open a new thread"));
        // Shorter wins a tie.
        assert!(score("new", "New thread") > score("new", "New thread in another project"));
    }

    #[core::prelude::v1::test]
    fn every_word_of_the_query_must_match_in_any_order() {
        let items = vec![
            item(Kind::Action, "Toggle right panel"),
            item(Kind::Action, "Toggle sidebar"),
        ];
        let titles = |q: &str| -> Vec<String> {
            search(&items, q)
                .iter()
                .map(|h| items[h.index].title.clone())
                .collect()
        };
        assert_eq!(titles("panel toggle"), vec!["Toggle right panel"]);
        assert_eq!(titles("tog").len(), 2);
        assert!(titles("toggle zzz").is_empty());
    }

    #[core::prelude::v1::test]
    fn the_subtitle_is_searched_but_ranks_below_a_title_match() {
        let mut thread = item(Kind::Thread, "Fix the sidebar");
        thread.subtitle = Some("athena".into());
        let other = item(Kind::Thread, "Athena notes");
        let items = vec![thread, other];
        let hits = search(&items, "athena");
        assert_eq!(hits.len(), 2);
        assert_eq!(
            items[hits[0].index].title, "Athena notes",
            "the title match first"
        );
    }

    #[core::prelude::v1::test]
    fn results_keep_actions_then_threads_then_projects() {
        let items = vec![
            item(Kind::Project, "native"),
            item(Kind::Thread, "native ui"),
            item(Kind::Action, "Native settings"),
        ];
        let kinds: Vec<_> = search(&items, "native")
            .iter()
            .map(|h| items[h.index].kind)
            .collect();
        assert_eq!(kinds, vec![Kind::Action, Kind::Thread, Kind::Project]);
        // An empty query lists everything in list order.
        assert_eq!(search(&items, "").len(), 3);
        assert_eq!(search(&items, "  ").len(), 3);
    }

    #[core::prelude::v1::test]
    fn unicode_titles_match_by_character_and_highlight_the_right_ones() {
        // Greek, case-insensitive; positions count characters, not bytes.
        let (_, positions) = near("καλη", "Καλημέρα κόσμε").unwrap();
        assert_eq!(positions, vec![0, 1, 2, 3]);
        assert!(near("ΚΣΜ", "Καλημέρα κόσμε").is_some());
        assert!(fuzzy("ΚΣΜ", "Καλημέρα κόσμε").is_some());
        // Accents count: "ο" is not "ό" (no accent folding yet).
        assert!(fuzzy("κοσ", "Καλημέρα κόσμε").is_none());
        // Emoji and accents neither panic nor match by accident.
        assert!(fuzzy("x", "🚀 launch").is_none());
        assert!(fuzzy("🚀", "🚀 launch").is_some());
        assert!(fuzzy("e", "é").is_none());
    }

    #[core::prelude::v1::test]
    fn ten_thousand_entries_are_searched_quickly() {
        let items: Vec<Item> = (0..10_000)
            .map(|i| {
                item(
                    Kind::Thread,
                    &format!("Thread number {i} about the sidebar"),
                )
            })
            .collect();
        let started = std::time::Instant::now();
        let hits = search(&items, "side 99");
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|h| items[h.index].title.matches('9').count() >= 2)
        );
        // Generous (debug build, a busy machine); a quadratic slip would take seconds.
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[core::prelude::v1::test]
    fn the_command_list_has_every_command_with_its_shortcut() {
        let items = action_items();
        assert_eq!(items.len(), keymap::COMMANDS.len() - OWN.len());
        assert!(items.iter().all(|i| !OWN.contains(&i.id.as_str())));
        let sidebar = items.iter().find(|i| i.id == "sidebar.toggle").unwrap();
        assert_eq!(sidebar.shortcut.as_deref(), Some("Ctrl+B"));
    }

    /// Every action, in the palette's order (a new command once pushed "Toggle right panel" out of
    /// the first five rows, which the gallery story shows, and so out of its "tog" search).
    #[core::prelude::v1::test]
    fn the_actions_are_listed_in_their_order_and_tog_finds_both_panel_toggles() {
        let items = action_items();
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "New thread",
                "Toggle sidebar",
                "Toggle right panel",
                "Go to file",
                "Cycle theme",
                "Focus next region",
                "Focus previous region",
                "Open settings",
                "Show project files",
                "Show changes",
                "Toggle thread details",
                "Open in editor",
                "Increase text size",
                "Decrease text size",
                "Reset text size",
                "Find in thread",
                "Next tab",
                "Previous tab",
                "Close tab",
                "Reopen closed tab",
                "Show subagents",
                "Go to next thread that needs you",
            ]
        );
        let first_five: Vec<Item> = items.into_iter().take(5).collect();
        let found: Vec<&str> = search(&first_five, "tog")
            .iter()
            .map(|h| first_five[h.index].title.as_str())
            .collect();
        assert_eq!(found, ["Toggle sidebar", "Toggle right panel"]);
    }

    /// Flaw 21 of Phase 12: every action had the same sign.
    #[core::prelude::v1::test]
    fn every_action_has_a_sign_of_its_own() {
        let mut seen = Vec::new();
        for command in keymap::COMMANDS {
            let name = format!("{:?}", command.icon);
            assert!(!seen.contains(&name), "{} shares {name}", command.title);
            seen.push(name);
        }
    }

    /// Flaw 52: "dark" found nothing, though "Cycle theme" was there.
    #[core::prelude::v1::test]
    fn actions_are_found_by_other_words_from_their_start_only() {
        let items = action_items();
        let found = |q: &str| -> Vec<&str> {
            search(&items, q).iter().map(|h| items[h.index].title.as_str()).collect()
        };
        for q in ["dark", "Light", "theme", "dar"] {
            assert!(found(q).contains(&"Cycle theme"), "{q}");
        }
        assert!(found("preferences").contains(&"Open settings"));
        // A word in the middle of another word is not one of them.
        assert!(!found("ark").contains(&"Cycle theme"));
        // Threads and projects have no other words.
        let thread = [item(Kind::Thread, "Fix it")];
        assert!(search(&thread, "dark").is_empty());
    }

    #[core::prelude::v1::test]
    fn a_projects_name_alone_does_not_find_new_thread() {
        let mut items = action_items();
        items[0].title = "New thread in docs".into();
        items.push(item(Kind::Thread, "Update docs"));
        let first = |q: &str| items[search(&items, q)[0].index].title.as_str();
        assert_eq!(first("docs"), "Update docs");
        for q in ["new docs", "new thread", "chat"] {
            assert_eq!(first(q), "New thread in docs", "{q}");
        }
    }

    #[core::prelude::v1::test]
    fn before_typing_new_thread_is_first_and_the_recent_threads_follow() {
        let mut items = action_items();
        for n in 0..8 {
            items.push(item(Kind::Thread, &format!("Thread {n}")));
        }
        items.push(item(Kind::Project, "athena"));
        let listed = arrange(&items, "");
        let row = |ix: usize| (items[listed[ix].0.index].title.as_str(), listed[ix].1);
        assert_eq!(row(0), ("New thread", "Actions"));
        for n in 0..RECENT {
            assert_eq!(row(n + 1), (items[items.len() - 9 + n].title.as_str(), "Recent threads"));
        }
        assert_eq!(row(RECENT + 1), ("Toggle sidebar", "More actions"));
        assert_eq!(row(listed.len() - 1), ("athena", "Projects"));
        assert_eq!(listed.len(), items.len() - 3, "the older threads wait for a search");
        // A search goes over every thread, under the plain headings.
        let found = arrange(&items, "thread 7");
        assert!(found.iter().any(|(h, group)| items[h.index].title == "Thread 7" && *group == "Threads"));
        // The actions' palette has no threads: one group.
        let actions = action_items();
        assert!(arrange(&actions, "").iter().all(|(_, group)| *group == "Actions"));
    }
}
