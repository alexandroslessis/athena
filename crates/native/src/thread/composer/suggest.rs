//! The `@` and `/` menus of the composer: the drawer above the card that lists files, folders and
//! commands as the user types, how the keys move in it (arrows, Enter, Tab, Escape), and what a
//! pick does to the input (a mention or a skill becomes an atomic chip, a command is completed, a
//! folder is walked into). What the menus list comes from [`ComposerModel`] (the core's completion and
//! catalog, asked off the UI thread); where in the text the user is typing is
//! [`mention::trigger`].
//!
//! The drawer is t3code's: a panel above the card with the entries as rows (an icon, the name,
//! what it is in muted text), the highlighted one filled. A bare `/` lists "Commands", then
//! "Skills" (the ones used recently first); typed, it is one list, best match first, a skill
//! with a badge (CP12.9). At most 288 px
//! tall and scrolling, "No matching files or folders" / "No matching command" when nothing
//! fits. t3code anchors it to the composer (not to the caret), over the card's width; so do we.
//! Picking a file or folder with Enter or a click makes a chip (the text under it is the
//! reference the runtime reads, `@file:src/a.rs`); Tab on a folder walks into it (`@src/`), so
//! its own entries follow; `@file:` and the other prefixes are typed on. A `/` that starts any
//! word opens the menu (CP11.11): at the message's start with everything, further in with the
//! skills only, since a command means the whole message; there the drawer goes when no skill
//! fits, because a `/` in a sentence is often just that. A skill picked is a chip. A command with
//! no arguments runs on Enter; with arguments, Enter and Tab complete it. Every pick closes the
//! drawer; what may follow is said in muted text after the name ([`ComposerView::ghost_hint`]).
//!
//! In a sent message's editor (CP11.17) the drawer is over that card, or under it when the card
//! stands near the window's top ([`menu_place`]).
//!
//! t3code: `components/chat/ComposerCommandMenu.tsx` and `ComposerCommandMenuLayer.tsx` (the
//! drawer, its rows, the empty texts), `composer-logic.ts` (`detectComposerTrigger`),
//! `useComposerMenuState.ts` (the highlight, Enter, Tab and Escape). Reference screenshots:
//! none of the menu is in `docs/native-ui/reference/t3code/` (see the README there for the
//! crops made for CP5.2); the card is `app-thread-dark.png`.

use crate::design::tokens::TextWeight as _;
use crate::design::menu;
use std::ops::Range;

use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    component::{Sizable as _, Size as KitSize, input::InlineToken},
    deferred, div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::editor::{MenuPlace, menu_place};
use super::mention::{
    self, Chip, ChipKind, CommandOrigin, CommandSpec, MentionKind, Suggestion, Trigger,
};
use super::view::ComposerView;
use crate::design::{
    Badge, badge,
    icons::icon,
    tokens::{Palette, text},
};
use crate::dev::ProbeExt as _;

/// The drawer's tallest (`max-h-72`).
pub const MAX_HEIGHT: f32 = 288.;
/// An entry's height, and a heading's.
pub const ROW_HEIGHT: f32 = 32.;
pub const HEADING_HEIGHT: f32 = 24.;
/// The sides of the card the drawer leaves free (`--chat-composer-drawer-inset`).
pub const INSET: f32 = 12.;

/// A key the menu takes while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    /// Enter: pick (a command without arguments runs).
    Enter,
    /// Tab: complete (a folder is walked into).
    Tab,
    Escape,
}

/// One row of the drawer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Mention(Suggestion),
    Command(CommandSpec),
}

impl ComposerView {
    /// The byte ranges of the chips in the input.
    pub(super) fn token_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.input
            .read(cx)
            .tokens()
            .iter()
            .map(|span| span.range())
            .collect()
    }

    /// Reads where the caret is and asks what that calls for: the `@` entries of the word before
    /// it, the commands, or nothing.
    pub(super) fn sync_trigger(&mut self, cx: &mut Context<Self>) {
        // A subagent takes text: `/` and `@` are letters there.
        if self.of_child {
            return;
        }
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let tokens = self.token_ranges(cx);
        let next = mention::trigger(&text, cursor, &tokens);
        if next == self.trigger {
            return;
        }
        let changed_word = match (&self.trigger, &next) {
            (Some(Trigger::Mention { word: a, .. }), Some(Trigger::Mention { word: b, .. })) => {
                a != b
            }
            (Some(Trigger::Command { query: a, .. }), Some(Trigger::Command { query: b, .. })) => {
                a != b
            }
            _ => true,
        };
        if changed_word {
            self.highlight = 0;
            self.highlighted_command = None;
            crate::design::scroll::reveal(&self.list_scroll, 0, 0);
        }
        let opens = !matches!(self.trigger, Some(Trigger::Command { .. }));
        if self
            .dismissed
            .is_some_and(|d| Some(d) != next.as_ref().map(Trigger::key))
        {
            self.dismissed = None;
        }
        match &next {
            Some(Trigger::Mention { word, .. }) => {
                let word = word.clone();
                self.model.update(cx, |m, cx| m.request_mentions(&word, cx));
            }
            Some(Trigger::Command { .. }) => {
                self.model.update(cx, |m, cx| {
                    m.clear_mentions(cx);
                    // As the menu opens the list is read again (CP11.12).
                    if opens {
                        m.refresh_commands(cx);
                    } else {
                        m.load_commands(cx);
                    }
                });
            }
            None => self.model.update(cx, |m, cx| m.clear_mentions(cx)),
        }
        self.trigger = next;
        // The first row is the highlighted one: its command keeps the highlight when the list read
        // again puts another before it (Enter picks what was seen). Not before the first read: only
        // the built-in commands are there then, and the best match is still to come.
        if changed_word
            && matches!(self.trigger, Some(Trigger::Command { .. }))
            && !self.model.read(cx).commands_loading()
        {
            let entries = self.entries(cx);
            self.highlight_row(0, &entries);
        }
        cx.notify();
    }

    /// The menu the caret asks for, unless Escape put it away.
    pub fn suggest_trigger(&self) -> Option<&Trigger> {
        let trigger = self.trigger.as_ref()?;
        if self.dismissed == Some(trigger.key()) {
            return None;
        }
        Some(trigger)
    }

    /// The rows the drawer lists now.
    pub fn entries(&self, cx: &App) -> Vec<Entry> {
        match self.suggest_trigger() {
            Some(Trigger::Mention { .. }) => self
                .model
                .read(cx)
                .mentions()
                .map(|m| m.items.iter().cloned().map(Entry::Mention).collect())
                .unwrap_or_default(),
            Some(Trigger::Command { query, leading, .. }) => {
                let mut all = self.model.read(cx).commands();
                if !leading {
                    all.retain(|c| c.origin == CommandOrigin::Skill);
                }
                mention::filter_commands(&all, query)
                    .into_iter()
                    .cloned()
                    .map(Entry::Command)
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// The highlighted row's index: the row of the command that had the highlight (the first one,
    /// or the one the keys or the pointer chose), which may have moved when the list was read again.
    pub fn highlighted(&self, cx: &App) -> usize {
        let entries = self.entries(cx);
        self.highlighted_command
            .as_deref()
            .and_then(|name| {
                entries
                    .iter()
                    .position(|e| matches!(e, Entry::Command(c) if c.name == name))
            })
            .unwrap_or_else(|| self.highlight.min(entries.len().saturating_sub(1)))
    }

    /// Moves the highlight to row `ix` of `entries`.
    fn highlight_row(&mut self, ix: usize, entries: &[Entry]) {
        self.highlight = ix;
        self.highlighted_command = match entries.get(ix) {
            Some(Entry::Command(command)) => Some(command.name.clone()),
            _ => None,
        };
    }

    /// Whether the drawer shows (rows, a loading line or an empty line; in the middle of a
    /// message rows only).
    pub fn suggest_open(&self, cx: &App) -> bool {
        match self.suggest_trigger() {
            Some(Trigger::Command { leading: false, .. }) => !self.entries(cx).is_empty(),
            Some(_) => true,
            None => false,
        }
    }

    /// Whether the `/` menu shows its two parts: while nothing is typed after the `/` (typed, it
    /// is one list, the best match first).
    fn parted(&self) -> bool {
        matches!(self.suggest_trigger(), Some(Trigger::Command { query, .. }) if query.is_empty())
    }

    /// What may follow the command the input holds, while nothing does (`[what to plan]`).
    pub fn ghost_hint(&self, cx: &App) -> Option<String> {
        let input = self.input.read(cx);
        // Most drafts are no command: nothing is looked up for them.
        if self.of_child || !input.value().starts_with('/') {
            return None;
        }
        mention::pending_hint(&input.value(), &self.model.read(cx).commands())
    }

    /// A key while the menu is open: true when the menu took it (the input must not see it).
    pub fn suggest_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.suggest_open(cx) {
            return false;
        }
        let entries = self.entries(cx);
        match key {
            Key::Escape => {
                if let Some(trigger) = self.trigger.as_ref() {
                    self.dismissed = Some(trigger.key());
                }
                cx.notify();
                true
            }
            // A drawer without rows takes no keys but Escape.
            _ if entries.is_empty() => false,
            Key::Up | Key::Down => {
                let at = self.highlighted(cx);
                let last = entries.len() - 1;
                let to = match key {
                    Key::Up => at.checked_sub(1).unwrap_or(last),
                    _ if at == last => 0,
                    _ => at + 1,
                };
                self.highlight_row(to, &entries);
                // The list's children are the rows and the headings between them.
                let headings = |upto: usize| match self.parted() {
                    true => (0..upto).filter(|&at| heading_at(&entries, at).is_some()).count(),
                    false => 0,
                };
                let child = if to == 0 { 0 } else { to + headings(to + 1) };
                crate::design::scroll::reveal(
                    &self.list_scroll,
                    child,
                    entries.len() + headings(entries.len()),
                );
                cx.notify();
                true
            }
            Key::Enter | Key::Tab => {
                let at = self.highlighted(cx);
                self.accept(at, key == Key::Tab, window, cx);
                true
            }
        }
    }

    /// Picks row `ix` (`tab`: Tab was pressed, which walks into a folder and only completes a
    /// command).
    pub fn accept(&mut self, ix: usize, tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let Some(entry) = entries.get(ix).cloned() else {
            return;
        };
        match (entry, self.suggest_trigger().cloned()) {
            (Entry::Mention(item), Some(Trigger::Mention { range, .. })) => {
                self.accept_mention(&item, range, tab, window, cx)
            }
            (Entry::Command(spec), Some(Trigger::Command { range, .. })) => {
                if spec.origin == CommandOrigin::Skill {
                    self.insert_chip(&Chip::skill(&spec.name), range, window, cx);
                } else {
                    self.accept_command(&spec, range, tab, window, cx)
                }
            }
            _ => {}
        }
        self.focus_input(window, cx);
    }

    fn accept_mention(
        &mut self,
        item: &Suggestion,
        range: Range<usize>,
        tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A prefix is typed on; Tab on a folder walks into it.
        let typed = match (item.kind, tab) {
            (MentionKind::Prefix, _) => Some(item.text.clone()),
            (MentionKind::Folder, true) => item.drill_text(),
            _ => None,
        };
        if let Some(text) = typed {
            self.replace_range(range, &text, window, cx);
            return;
        }
        if let Some(chip) = item.chip() {
            self.insert_chip(&chip, range, window, cx);
        }
    }

    /// Puts `chip` in place of `range`, with a space after it and the caret after that.
    fn insert_chip(
        &mut self,
        chip: &Chip,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replaced = self.input.update(cx, |input, cx| {
            input
                .replace_range_with_token(range.clone(), token_of(chip), window, cx)
                .is_ok()
        });
        if !replaced {
            // The input would not hold a chip here (an IME composition, say): the text is the
            // same reference.
            self.replace_range(range, &chip.text, window, cx);
        }
        // A space after it, so the next word starts apart (t3code does the same).
        self.step_past_space(window, cx);
        self.edited(cx);
    }

    /// The caret goes past the white space that follows it; without any, a space is put there.
    fn step_past_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let at = input.cursor();
            let next = input.value().get(at..).and_then(|rest| rest.chars().next());
            match next.filter(|c| c.is_whitespace()) {
                // A line's end stays where it is.
                Some('\n' | '\r') => {}
                Some(space) => {
                    let after = at + space.len_utf8();
                    input.set_selected_range(after..after, cx);
                }
                None => input.insert(" ", window, cx),
            }
        });
    }

    fn accept_command(
        &mut self,
        spec: &CommandSpec,
        range: Range<usize>,
        tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // No arguments to type: Enter runs it.
        if !tab && !spec.takes_arguments() {
            self.set_text(&format!("/{}", spec.name), window, cx);
            self.submit(false, window, cx);
            return;
        }
        self.replace_range(range, &format!("/{}", spec.name), window, cx);
        // Past the name, the caret asks for no menu any more.
        self.step_past_space(window, cx);
        self.edited(cx);
    }

    /// Replaces a byte range of the input with plain text, the caret after it.
    fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| {
            input.set_selected_range(range, cx);
            input.replace(text.to_string(), window, cx);
        });
        self.edited(cx);
    }

    // --- drawing --------------------------------------------------------------------------------

    /// The drawer above the card (`None` while no menu is called for).
    pub(super) fn suggest_drawer(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.suggest_open(cx) {
            return None;
        }
        let entries = self.entries(cx);
        let highlighted = self.highlighted(cx);
        // Never taller than what is above the card: the window less the card and its margins. A
        // sent message's editor may stand anywhere in the thread.
        let height = window.viewport_size().height.as_f32();
        let editor = self.model.read(cx).sent_message().is_some();
        let place = if editor {
            menu_place(self.card.get(), height)
        } else {
            MenuPlace::Above((height - 220.).max(96.))
        };
        let (MenuPlace::Above(room) | MenuPlace::Below(room)) = place;
        let max_height = MAX_HEIGHT.min(room);
        let body: AnyElement = match self.suggest_trigger() {
            Some(trigger) if entries.is_empty() => self.empty_line(trigger, palette, cx),
            _ => self.entry_list(&entries, highlighted, max_height, palette, cx),
        };
        let drawer = div()
            .id("composer-suggest")
            .occlude()
            .absolute()
            .map(|d| match place {
                MenuPlace::Above(_) => d.bottom(relative(1.)).mb(px(6.)),
                MenuPlace::Below(_) => d.top(relative(1.)).mt(px(6.)),
            })
            .left(px(INSET))
            .right(px(INSET))
            .flex()
            .flex_col()
            .rounded(menu::LIST.radius)
            .border_1()
            // t3code's popovers are `dropdown-glass` (the panel tokens).
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .overflow_hidden()
            .child(body)
            .probe();
        // Over the rows beside it, which are drawn after it, and past the list's edges.
        Some(if editor {
            deferred(drawer).into_any_element()
        } else {
            drawer.into_any_element()
        })
    }

    fn entry_list(
        &self,
        entries: &[Entry],
        highlighted: usize,
        max_height: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // With nothing typed the list is in two parts, each under its name.
        let parted = self.parted();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, entry) in entries.iter().enumerate() {
            let (pick, hover) = (cx.entity(), cx.entity());
            let active = ix == highlighted;
            let (glyph, label, description, badge) = entry_parts(entry);
            if let Some(heading) = parted.then(|| heading_at(entries, ix)).flatten() {
                rows.push(
                    div()
                        .id(("suggest-heading", ix))
                        .named(gpui_kit::Role::Label, heading)
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .h(px(HEADING_HEIGHT))
                        .px(px(10.))
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(heading)
                        .probe_text(heading)
                        .into_any_element(),
                );
            }
            let badge = badge.filter(|_| !parted);
            let row = div()
                .id(("suggest-item", ix))
                .named(gpui_kit::Role::ListBoxOption, label.clone())
                .aria_selected(active)
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .h(px(ROW_HEIGHT))
                .px(px(10.))
                .rounded(menu::LIST.row_radius())
                .cursor_pointer()
                .when(active, |d| d.bg(palette.accent.hsla()))
                .on_hover(move |hovered, _, cx| {
                    if *hovered {
                        hover.update(cx, |this, cx| {
                            if this.highlighted(cx) != ix {
                                let entries = this.entries(cx);
                                this.highlight_row(ix, &entries);
                                cx.notify();
                            }
                        });
                    }
                })
                .on_click(move |_, window, cx| {
                    pick.update(cx, |this, cx| this.accept(ix, false, window, cx))
                })
                .child(
                    div().flex_shrink_0().child(
                        icon(glyph)
                            .with_size(KitSize::Size(px(14.)))
                            .text_color(palette.muted_foreground.hsla()),
                    ),
                )
                .child(
                    div()
                        .id(("suggest-label", ix))
                        .min_w_0()
                        .max_w(relative(0.45))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(text::XS.size())
                        .weight_medium()
                        .child(label.clone())
                        .probe_text(label),
                )
                .child(
                    div()
                        .id(("suggest-description", ix))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(text::XS.size())
                        .text_color(palette.secondary_label.hsla())
                        .child(description)
                        .probe(),
                )
                .when_some(badge, |d, badge| {
                    d.child(
                        Badge::new(("suggest-badge", ix), badge)
                            .variant(badge::Variant::Secondary)
                            .size(badge::Size::Sm),
                    )
                })
                .probe();
            rows.push(row.into_any_element());
        }
        let list = div()
            .id("suggest-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(menu::LIST.inset)
            .max_h(px(max_height))
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .children(rows)
            .probe();
        // A row the edge cuts fades there, as t3code's menu does.
        let ground = palette.panel_surface.over(palette.background).hsla();
        div()
            .relative()
            .child(list)
            .child(crate::design::scroll::edges(&self.list_scroll, ground, menu::LIST.radius))
            .into_any_element()
    }

    fn empty_line(
        &self,
        trigger: &Trigger,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.read(cx);
        let words: &str = match trigger {
            Trigger::Mention { .. } => match model.mentions() {
                Some(m) if m.loading => "Searching workspace files...",
                Some(m) if m.error.is_some() => "Could not search the files.",
                _ => "No matching files or folders",
            },
            _ if model.commands_loading() || model.commands_refreshing() => {
                "Reading the commands..."
            }
            _ => "No matching command",
        };
        div()
            .id("suggest-empty")
            .px(px(20.))
            .py(px(14.))
            .text_size(text::XS.size())
            .text_color(palette.secondary_label.hsla())
            .child(words)
            .probe()
            .into_any_element()
    }

    /// The hint of [`Self::ghost_hint`] as muted text where the input's text ends. The place is
    /// the input's own, measured as it was last painted ([`ComposerView::measure_end`]): until it
    /// has been, for the text it holds now, nothing is drawn (a frame).
    pub(super) fn ghost_line(&self, palette: &Palette, cx: &App) -> Option<AnyElement> {
        let hint = self.ghost_hint(cx)?;
        let end = self.text_end.get()?;
        if end.len != self.input.read(cx).value().len() {
            return None;
        }
        Some(
            div()
                .id("composer-hint")
                .absolute()
                .top(end.at.y)
                .left(end.at.x)
                .right_0()
                .h(end.line_height)
                .truncate()
                .text_size(text::COMPOSER.size())
                .line_height(end.line_height)
                .text_color(palette.placeholder.hsla())
                .child(hint.clone())
                .probe_text(hint)
                .into_any_element(),
        )
    }
}

/// The heading that stands before row `ix` of the `/` menu in its parts.
fn heading_at(entries: &[Entry], ix: usize) -> Option<&'static str> {
    let part = |entry: &Entry| match entry {
        Entry::Command(c) if c.origin == CommandOrigin::Skill => Some("Skills"),
        Entry::Command(_) => Some("Commands"),
        Entry::Mention(_) => None,
    };
    let here = part(entries.get(ix)?)?;
    (ix == 0 || part(&entries[ix - 1]) != Some(here)).then_some(here)
}

/// What a row shows: its icon, name, what it is, and a badge.
fn entry_parts(entry: &Entry) -> (IconName, String, String, Option<&'static str>) {
    match entry {
        Entry::Mention(item) => {
            // Each kind of reference has its own sign (flaw 17).
            let glyph = match (item.kind, item.text.as_str()) {
                (MentionKind::File, _) | (_, "@file:") => IconName::File,
                (MentionKind::Folder, _) | (_, "@folder:") => IconName::Folder,
                (_, "@diff") => IconName::FileDiff,
                (_, "@staged") => IconName::ListChecks,
                (_, "@url:") => IconName::Globe,
                (_, "@git:") => IconName::GitCommitHorizontal,
                _ => IconName::Command,
            };
            (glyph, item.label.clone(), item.description.clone(), None)
        }
        Entry::Command(spec) => {
            let glyph = command_icon(&spec.name, spec.origin);
            (
                glyph,
                // What to write after it is said once it is picked (the ghost hint).
                format!("/{}", spec.name),
                spec.description.clone(),
                spec.origin.badge(),
            )
        }
    }
}

/// A command's glyph: its own for the app's and the reports' (one chart for all of them said
/// nothing, and `IconName::Command` is the Mac's key; CP12.14, look 1).
fn command_icon(name: &str, origin: CommandOrigin) -> IconName {
    match (origin, name) {
        (CommandOrigin::Skill, _) => IconName::Wrench,
        (_, "compact") => IconName::Shrink,
        (_, "model") => IconName::Cpu,
        (_, "new") => IconName::SquarePen,
        (_, "settings") => IconName::Settings,
        (_, "status") => IconName::Info,
        (_, "context") => IconName::CircleGauge,
        (_, "usage") => IconName::Coins,
        (_, "insights") => IconName::ChartColumn,
        (_, "diff") => IconName::FileDiff,
        (_, "tools") => IconName::Terminal,
        (_, "memory") => IconName::Brain,
        (_, "refine") => IconName::Sparkles,
        (CommandOrigin::Report, _) => IconName::ChartColumn,
        _ => IconName::Terminal,
    }
}

/// The input's token for a chip.
pub fn token_of(chip: &Chip) -> InlineToken {
    InlineToken::new(chip.id(), chip.text.clone()).with_label(chip.label.clone())
}

/// The glyph of a chip.
pub fn chip_icon(kind: ChipKind) -> IconName {
    match kind {
        ChipKind::File => IconName::File,
        ChipKind::Folder => IconName::Folder,
        ChipKind::Skill => IconName::Wrench,
        ChipKind::Other => IconName::GitBranch,
    }
}
