//! Selecting text in what a tool call shows (CP8.6, finding 16): the command, its output, a diff,
//! the other result bodies and the approval panel's command.
//!
//! GPUI Kit's window selection (what messages use) is anchored on the elements it painted: it is
//! dropped as soon as an endpoint's element leaves the window, which a virtual list does on every
//! scroll. This selection is anchored on the *text* instead: a position is (part, line, byte) of a
//! [`Block`], a block being the text of one card body (or one running card's preview, or one
//! approval). Rows register what they painted each frame; the mouse is mapped to a position through
//! those rows, and copying reads the block's own lines, so lines that are not on screen are copied
//! too.
//!
//! - **Live output.** A block with a selection (or a drag) shows the lines it had when the drag
//!   started, until the selection goes: the 4 KB tail a running command sends moves under a
//!   selection otherwise, and soon drops the selected lines. The card says so.
//! - **What a selection cannot span:** two blocks (so two cards, a card and a message, a card and
//!   its closed preview), and a card's head (it is the open/close button).
//! - **Cut lines.** An output row that ends in an ellipsis copies the whole line when the
//!   selection reaches the ellipsis.
//! - **One selection at a time**, shared with Kit's: a left press anywhere drops this one (Kit's
//!   layer drops its own), unless it extends it with Shift or a context menu is open.
//! - **Gone text is not copied** (CP8.6 review): a frame that does not build the selection's block
//!   drops it (the card was closed with a key, the command ended and its preview went, a retry
//!   removed the card, the approval was answered, the thread was left, or the card is beyond the
//!   timeline's 2048 px overdraw).
//!
//! Ctrl+C: Kit's root copies its own selection and passes the action on when it has none; the
//! global handler here ([`init`]) then copies this one.
//!
//! The mouse: a press on a row starts the selection and goes no further (so no click reaches what
//! is around it, and Kit's selection does not start); the driver ([`driver`], mounted by the
//! context-menu layer above the window's content) follows the drag and the release.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, Element, ElementId, FocusHandle, Global, GlobalElementId,
    HighlightStyle, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollStrategy,
    SharedString, Style, Styled as _, StyledText, TextLayout, TextRun, UniformListScrollHandle, Window, WindowId, canvas,
    component::ActiveTheme as _, fill, point, px, relative,
};

use crate::thread::ansi;
use crate::thread::links::Link;

/// How often a drag held above or below a list scrolls it by a line.
const SCROLL_EVERY: Duration = Duration::from_millis(60);
/// How far a selection that goes on past a row's end is drawn beyond its text.
const PAST_END: f32 = 4.;

/// A run of a block's lines.
#[derive(Clone)]
pub enum Part {
    /// One piece of text (it may wrap, and may hold newlines).
    Text(SharedString),
    /// The same of a path or a command, with the [`JOINER`]s of [`unbroken`] in it.
    Code(SharedString),
    /// A command's or a tool's output, one line per row.
    Lines(Arc<Vec<ansi::Line>>),
}

impl Part {
    fn len(&self) -> usize {
        match self {
            Part::Text(_) | Part::Code(_) => 1,
            Part::Lines(lines) => lines.len(),
        }
    }

    fn line(&self, ix: usize) -> &str {
        match self {
            Part::Text(text) | Part::Code(text) => text,
            Part::Lines(lines) => lines.get(ix).map_or("", |l| l.text.as_str()),
        }
    }

    /// Whether the two hold the same text.
    fn same(&self, other: &Part) -> bool {
        match (self, other) {
            (Part::Text(a), Part::Text(b)) | (Part::Code(a), Part::Code(b)) => a == b,
            (Part::Lines(a), Part::Lines(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

/// A place in a block: which part, which of its lines, which byte of that line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub part: usize,
    pub line: usize,
    pub byte: usize,
}

impl Pos {
    pub fn new(part: usize, line: usize, byte: usize) -> Self {
        Self { part, line, byte }
    }
}

/// Holds two characters together: no line break between them, and no width of its own.
const JOINER: char = '\u{2060}';
/// A place where a line may break, of no width either. As many bytes as [`JOINER`], so a place in
/// the text means the same with either.
const BREAK: char = '\u{200b}';
/// The punctuation a line could break after.
const AFTER: &str = "/\\:-|?!})]=&;,%.<>\"'";

/// `text` as a card draws it: a path or a command goes to the next line whole where it fits there,
/// instead of breaking after a slash or a colon (CP12.8). [`JOINER`]s are put after the
/// punctuation a line could break at; what is copied has none ([`original`]). Drawn by
/// [`CodeText`], which lets one that is longer than a line break after its slashes.
pub fn unbroken(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if AFTER.contains(c) && chars.peek().is_some_and(|next| !next.is_whitespace()) {
            out.push(JOINER);
        }
    }
    out
}

/// Where `range` of `text` is in [`unbroken`]`(text)`.
pub fn unbroken_range(text: &str, range: Range<usize>) -> Range<usize> {
    let at = |end: usize| {
        let put_in = text
            .char_indices()
            .take_while(|(at, _)| *at < end)
            .filter(|(at, c)| {
                let next = text[at + c.len_utf8()..].chars().next();
                AFTER.contains(*c) && next.is_some_and(|next| !next.is_whitespace())
            })
            .count();
        end + put_in * JOINER.len_utf8()
    };
    at(range.start)..at(range.end)
}

/// The part `range` of a text [`unbroken`] made, as it was before: only the joiners put in are
/// left out, not one the text had itself.
fn original(text: &str, range: Range<usize>) -> String {
    let mut after = false;
    let mut out = String::with_capacity(range.len());
    for (at, c) in text.char_indices() {
        let put_in = after && c == JOINER;
        after = !put_in && AFTER.contains(c);
        if !put_in && range.contains(&at) {
            out.push(c);
        }
    }
    out
}

/// A joined `text` for lines that hold less than its longest words: a word `wide` says is wider
/// than a line may break after its slashes, and after any punctuation in a piece that is still
/// too wide. `None` when every word fits.
fn loosened(text: &str, wide: impl Fn(&str) -> bool) -> Option<String> {
    let mut out: Option<String> = None;
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        if !bare.contains(JOINER) || !wide(bare) {
            if let Some(out) = &mut out {
                out.push_str(word);
            }
            continue;
        }
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let out = out.get_or_insert_with(|| text[..start].to_string());
        // Its pieces: each ends after a slash (the last of several: not inside "https://").
        let mut piece = 0;
        let chars: Vec<(usize, char)> = word.char_indices().collect();
        let mut add = |piece: &str| match wide(piece.trim_end()) {
            true => out.extend(piece.chars().map(|c| if c == JOINER { BREAK } else { c })),
            false => out.push_str(piece),
        };
        let slash = |c: Option<&(usize, char)>| c.is_some_and(|(_, c)| matches!(c, '/' | '\\'));
        for (n, (at, c)) in chars.iter().enumerate() {
            if *c == JOINER && n > 0 && slash(chars.get(n - 1)) && !slash(chars.get(n + 1)) {
                add(&word[piece..*at]);
                add(&BREAK.to_string());
                piece = at + c.len_utf8();
            }
        }
        add(&word[piece..]);
    }
    out
}

/// The text between two places of `parts`, lines joined by newlines.
fn text_between(parts: &[(SharedString, Part)], a: Pos, b: Pos) -> String {
    let (from, to) = (a.min(b), a.max(b));
    let mut out = String::new();
    let mut first = true;
    for (p, (_, part)) in parts.iter().enumerate().take(to.part + 1).skip(from.part) {
        let start = if p == from.part { from.line } else { 0 };
        let end = if p == to.part {
            to.line + 1
        } else {
            part.len()
        };
        for l in start..end.min(part.len()) {
            let line = part.line(l);
            let s = if (p, l) == (from.part, from.line) {
                floor(line, from.byte)
            } else {
                0
            };
            let e = if (p, l) == (to.part, to.line) {
                floor(line, to.byte)
            } else {
                line.len()
            };
            if !first {
                out.push('\n');
            }
            first = false;
            match part {
                Part::Code(_) => out.push_str(&original(line, s.min(e)..e)),
                _ => out.push_str(&line[s.min(e)..e]),
            }
        }
    }
    out
}

/// `byte` moved down to a character boundary of `text`.
fn floor(text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len());
    while !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// The word (or run of spaces, or single other character) at `byte`.
pub fn word_at(text: &str, byte: usize) -> Range<usize> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };
    let mut at = floor(text, byte);
    if at >= text.len() {
        at = text.char_indices().next_back().map_or(0, |(i, _)| i);
    }
    let Some(here) = text[at..].chars().next() else {
        return 0..0;
    };
    let kind = class(here);
    if kind == Class::Other {
        return at..at + here.len_utf8();
    }
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| class(*c) == kind)
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|(_, c)| class(*c) != kind)
        .map_or(text.len(), |(i, _)| at + i);
    start..end
}

/// The selection there is.
struct Selected {
    block: SharedString,
    window: WindowId,
    /// The block's text when the drag started: what is shown and copied while this lasts.
    parts: Vec<(SharedString, Part)>,
    anchor: Pos,
    head: Pos,
    /// The word or line a double or triple click selected: a drag extends from its far end.
    unit: Option<(Pos, Pos)>,
    dragging: bool,
    scroll: Option<Scroller>,
    /// Made by [`set`] before its block was drawn: not dropped for missing the frame before.
    fresh: bool,
}

impl Selected {
    fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Moves the dragged end to `at`; `true` when something changed.
    fn extend(&mut self, at: Pos) -> bool {
        let (anchor, head) = match self.unit {
            Some((start, end)) if at < start => (end, at),
            Some((start, end)) => (start, at.max(end)),
            None => (self.anchor, at),
        };
        let changed = (anchor, head) != (self.anchor, self.head);
        (self.anchor, self.head) = (anchor, head);
        changed
    }

    fn text(&self) -> String {
        text_between(&self.parts, self.anchor, self.head)
    }
}

/// What a drag scrolls when it is held beyond the edge of a part's rows: which part they are.
#[derive(Clone)]
struct Scroller {
    part: usize,
    handle: Scrolls,
}

#[derive(Clone)]
enum Scrolls {
    /// The rows' own virtual list.
    List(UniformListScrollHandle),
    /// What the rows are in: the conversation (CP12.12, [`Block::scrolls_with`]).
    Around(ScrollBy),
}

/// Scrolls something by a distance (down when it is positive).
pub type ScrollBy = Rc<dyn Fn(Pixels, &mut App)>;

/// One row as it was painted this frame.
struct Painted {
    block: SharedString,
    window: WindowId,
    part: usize,
    line: usize,
    layout: TextLayout,
    text: SharedString,
    /// The row, as wide as the box it sits in.
    row: Bounds<Pixels>,
    /// What of the window the row could be seen in (a list's or the timeline's clip).
    clip: Bounds<Pixels>,
}

#[derive(Default)]
struct State {
    selected: Option<Selected>,
    rows: Vec<Painted>,
    /// A timer is scrolling a list under a held drag.
    scrolling: bool,
    /// The blocks built since the selection's window began its last frame.
    built: std::collections::HashSet<SharedString>,
    /// The address the mouse went down on, opened if it comes up on it again (CP12.12).
    pressed_link: Option<(WindowId, String)>,
}

#[derive(Clone, Default)]
struct Store(Rc<RefCell<State>>);

impl Global for Store {}

fn store(cx: &App) -> Option<Store> {
    cx.try_global::<Store>().cloned()
}

fn store_or_new(cx: &mut App) -> Store {
    if let Some(store) = store(cx) {
        return store;
    }
    let new = Store::default();
    cx.set_global(new.clone());
    new
}

/// Registers the Ctrl+C handler of this selection. Once per application.
pub fn init(cx: &mut App) {
    store_or_new(cx);
    cx.on_action(|_: &gpui_kit::component::input::Copy, cx| {
        if let Some(text) = selected_text(cx) {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        } else {
            cx.propagate();
        }
    });
}

/// The text selected in a tool's content, if any.
pub fn selected_text(cx: &App) -> Option<String> {
    let store = store(cx)?;
    let state = store.0.borrow();
    let selected = state.selected.as_ref().filter(|s| !s.is_empty())?;
    Some(selected.text()).filter(|t| !t.is_empty())
}

/// Drops the selection.
pub fn clear(cx: &mut App) {
    if let Some(store) = store(cx) {
        store.0.borrow_mut().selected = None;
    }
}

/// Selects from `from` to `to` in the block `id` over `parts`, as a finished drag would: the
/// gallery's and the snapshots' way to show a selection.
pub fn set(id: &str, parts: Vec<Part>, from: Pos, to: Pos, window: &Window, cx: &mut App) {
    let parts = parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| (SharedString::from(format!("part-{i}")), p))
        .collect::<Vec<_>>();
    store_or_new(cx).0.borrow_mut().selected = Some(Selected {
        block: SharedString::from(id.to_string()),
        window: window.window_handle().window_id(),
        parts,
        anchor: from,
        head: to,
        unit: None,
        dragging: false,
        scroll: None,
        fresh: true,
    });
}

/// Forgets the rows of `window` painted in the frame before (the layer calls it as a frame
/// starts), and drops a selection of this window whose block that frame did not build: its card
/// was closed or removed (a retry), its thread left, its approval answered, or it is far off
/// screen (the timeline builds rows within its overdraw, 2048 px). Ctrl+C and the menu would
/// otherwise copy text nobody sees.
pub fn begin_frame(window: &Window, cx: &mut App) {
    if let Some(store) = store(cx) {
        let id = window.window_handle().window_id();
        let state = &mut *store.0.borrow_mut();
        state.rows.retain(|r| r.window != id);
        let gone = match state.selected.as_mut() {
            Some(s) if s.window == id && s.fresh => {
                s.fresh = false;
                false
            }
            Some(s) if s.window == id => !s.dragging && !state.built.contains(&s.block),
            _ => false,
        };
        if gone {
            state.selected = None;
        }
        if state.selected.as_ref().is_none_or(|s| s.window == id) {
            state.built.clear();
        }
    }
}

type OnBegin = Rc<dyn Fn(&mut Window, &mut App)>;

struct Inner {
    id: SharedString,
    /// The parts in reading order, as built this frame.
    parts: RefCell<Vec<(SharedString, Part)>>,
    /// The parts held by a selection of this block, as it was when the frame was built.
    held: Option<Vec<(SharedString, Part)>>,
    scroll: RefCell<Option<Scroller>>,
    home: Option<FocusHandle>,
    on_begin: Option<OnBegin>,
}

/// The selectable text of one thing on screen, built anew each frame: every piece is added in
/// reading order and drawn by a [`Line`].
#[derive(Clone)]
pub struct Block(Rc<Inner>);

/// What [`Block::new`] is made with.
pub struct BlockBuilder {
    id: SharedString,
    home: Option<FocusHandle>,
    on_begin: Option<OnBegin>,
}

impl BlockBuilder {
    /// The focus a selection here takes, so that a text field does not keep Ctrl+C: a handle that
    /// stays on screen when the block scrolls away.
    pub fn home(mut self, home: Option<FocusHandle>) -> Self {
        self.home = home;
        self
    }

    /// Called when a selection starts here.
    pub fn on_begin(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_begin = Some(Rc::new(f));
        self
    }

    pub fn build(self, cx: &App) -> Block {
        let held = store(cx).and_then(|store| {
            let mut state = store.0.borrow_mut();
            state.built.insert(self.id.clone());
            let selected = state.selected.as_ref()?;
            (selected.block == self.id).then(|| selected.parts.clone())
        });
        Block(Rc::new(Inner {
            id: self.id,
            // A held block keeps the places of its parts: a piece that came since (a delegated
            // task's new tool line) goes after them, so a place means the same text in both.
            parts: RefCell::new(held.clone().unwrap_or_default()),
            held,
            scroll: RefCell::new(None),
            home: self.home,
            on_begin: self.on_begin,
        }))
    }
}

impl Block {
    /// A block named `id`: unique in the window and the same from frame to frame.
    pub fn new(id: impl Into<SharedString>) -> BlockBuilder {
        BlockBuilder {
            id: id.into(),
            home: None,
            on_begin: None,
        }
    }

    /// Adds the part `key`; returns its place and what to show (the held text while selected).
    fn add(&self, key: SharedString, part: Part) -> (usize, Part) {
        if let Some(held) = &self.0.held
            && let Some(ix) = held.iter().position(|(k, _)| *k == key)
        {
            return (ix, held[ix].1.clone());
        }
        let mut parts = self.0.parts.borrow_mut();
        parts.push((key, part.clone()));
        (parts.len() - 1, part)
    }

    /// One piece of text, as an element.
    pub fn text(&self, key: impl Into<SharedString>, text: impl Into<SharedString>) -> Line {
        let (part, shown) = self.add(key.into(), Part::Text(text.into()));
        let text = match shown {
            Part::Text(text) | Part::Code(text) => text,
            Part::Lines(_) => SharedString::default(),
        };
        Line::new(self.clone(), part, 0, text)
    }

    /// One piece of text that is a path or a command, or holds some: they are not broken where
    /// they fit on a line ([`unbroken`]). Ranges for [`Line::highlights`] are of the joined text.
    pub fn code(&self, key: impl Into<SharedString>, text: &str) -> Line {
        let (part, shown) = self.add(key.into(), Part::Code(unbroken(text).into()));
        let text = match shown {
            Part::Text(text) | Part::Code(text) => text,
            Part::Lines(_) => SharedString::default(),
        };
        let mut line = Line::new(self.clone(), part, 0, text.clone());
        line.styled = Styled::Code(CodeText::joined(text));
        line
    }

    /// Output lines: returns their part and the lines to show, and whether those are held back
    /// from newer ones. Each row is drawn with [`Block::row`].
    pub fn lines(
        &self,
        key: impl Into<SharedString>,
        lines: Arc<Vec<ansi::Line>>,
    ) -> (usize, Arc<Vec<ansi::Line>>, bool) {
        let (part, shown) = self.add(key.into(), Part::Lines(lines.clone()));
        let incoming = Part::Lines(lines.clone());
        let held = !shown.same(&incoming);
        let shown = match shown {
            Part::Lines(shown) => shown,
            Part::Text(_) | Part::Code(_) => lines,
        };
        (part, shown, held)
    }

    /// Row `line` of the lines part `part`.
    pub fn row(&self, part: usize, line: usize, text: SharedString) -> Line {
        Line::new(self.clone(), part, line, text)
    }

    /// The virtual list that shows the lines part `part`: a drag held beyond its edge scrolls it.
    pub fn scrolls(&self, part: usize, handle: UniformListScrollHandle) {
        *self.0.scroll.borrow_mut() = Some(Scroller {
            part,
            handle: Scrolls::List(handle),
        });
    }

    /// The lines part `part` has no list of its own: a drag held beyond the edge of what its rows
    /// are in scrolls that, a line at a time.
    pub fn scrolls_with(&self, part: usize, by: ScrollBy) {
        *self.0.scroll.borrow_mut() = Some(Scroller {
            part,
            handle: Scrolls::Around(by),
        });
    }

    /// Whether a drag or a selection is in this block.
    pub fn is_selected(&self) -> bool {
        self.0.held.is_some()
    }
}

/// One selectable row: the text of one line of a block, drawn as wide as its box.
pub struct Line {
    block: Block,
    part: usize,
    line: usize,
    text: SharedString,
    styled: Styled,
    /// Addresses in the text that a click opens (CP12.12).
    links: Vec<Link>,
}

enum Styled {
    Plain(StyledText),
    Code(CodeText),
}

/// A path or a command ([`unbroken`]) as an element. A word that fits on a line is on one; one
/// wider than a line breaks after its slashes, not inside a name. How wide a line is, is known
/// only when the element is measured, so the text is made then.
pub struct CodeText {
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    /// The width the text was last measured for.
    measured: Rc<Cell<Option<Pixels>>>,
    /// What is drawn, once its place is known.
    drawn: Option<(SharedString, TextLayout, AnyElement)>,
}

impl CodeText {
    pub fn new(text: &str) -> Self {
        Self::joined(unbroken(text).into())
    }

    fn joined(text: SharedString) -> Self {
        Self {
            text,
            highlights: Vec::new(),
            measured: Rc::default(),
            drawn: None,
        }
    }

    /// The text for lines `width` wide, in the font of `run`.
    fn fitted(
        text: &SharedString,
        width: Pixels,
        size: Pixels,
        run: &TextRun,
        window: &Window,
    ) -> SharedString {
        let wide = |word: &str| {
            // Most words are far from the edge either way: only the others are shaped.
            let em = size * word.chars().filter(|c| *c != JOINER && *c != BREAK).count() as f32;
            if em <= width {
                return false;
            }
            if em * 0.2 > width {
                return true;
            }
            let run = TextRun { len: word.len(), ..run.clone() };
            let word = SharedString::from(word.to_string());
            window.text_system().shape_line(word, size, &[run], None).width() > width
        };
        loosened(text, wide).map_or_else(|| text.clone(), SharedString::from)
    }
}

impl IntoElement for CodeText {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for CodeText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let line = window.line_height();
        let (text, measured) = (self.text.clone(), self.measured.clone());
        let run = style.to_run(text.len());
        let id = window.request_measured_layout(Style::default(), move |known, room, window, _| {
            let width = known.width.or(match room.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            measured.set(width);
            let shown = match width {
                Some(width) => Self::fitted(&text, width, size, &run, window),
                None => text.clone(),
            };
            let lines = window
                .text_system()
                .shape_text(shown, size, std::slice::from_ref(&run), width, None)
                .unwrap_or_default();
            lines.iter().fold(gpui_kit::Size::default(), |all, one| {
                let one = one.size(line);
                gpui_kit::size(all.width.max(one.width).ceil(), all.height + one.height)
            })
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The place is rounded to whole pixels: the lines are those that were measured.
        let width = match self.measured.get() {
            Some(width) if (width - bounds.size.width).abs() < px(1.) => width,
            _ => bounds.size.width,
        };
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let shown = Self::fitted(&self.text, width, size, &style.to_run(self.text.len()), window);
        let mut styled = StyledText::new(shown.clone());
        if !self.highlights.is_empty() {
            styled = styled.with_highlights(std::mem::take(&mut self.highlights));
        }
        let layout = styled.layout().clone();
        let mut element = styled.into_any_element();
        let room = gpui_kit::size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        element.layout_as_root(room, window, cx);
        element.prepaint_at(bounds.origin, window, cx);
        self.drawn = Some((shown, layout, element));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((_, _, element)) = &mut self.drawn {
            element.paint(window, cx);
        }
    }
}

impl Line {
    fn new(block: Block, part: usize, line: usize, text: SharedString) -> Self {
        Self {
            block,
            part,
            line,
            styled: Styled::Plain(StyledText::new(text.clone())),
            text,
            links: Vec::new(),
        }
    }

    /// The addresses of the text ([`crate::thread::links::find`]): a click on one opens it in the
    /// browser. A drag from one selects, as anywhere on the line.
    pub fn links(mut self, links: Vec<Link>) -> Self {
        self.links = links;
        self
    }

    /// Colours and styles over ranges of the text.
    pub fn highlights(mut self, highlights: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        // A held row can have other text than the one the ranges were made for.
        let fits = highlights.iter().all(|(r, _)| {
            r.end <= self.text.len()
                && self.text.is_char_boundary(r.start)
                && self.text.is_char_boundary(r.end)
        });
        if fits {
            self.styled = match self.styled {
                Styled::Plain(styled) => Styled::Plain(styled.with_highlights(highlights)),
                Styled::Code(code) => Styled::Code(CodeText { highlights, ..code }),
            };
        }
        self
    }
}

/// How many bytes of `source` are on screen when it was cut to an ellipsis, and whether it was.
fn shown_len(layout: &TextLayout, source: &str) -> (usize, usize, bool) {
    let shown = layout.text();
    if shown == source {
        return (source.len(), source.len(), false);
    }
    let prefix = shown
        .char_indices()
        .zip(source.chars())
        .find(|((_, a), b)| a != b)
        .map_or_else(|| shown.len().min(source.len()), |((i, _), _)| i);
    (floor(source, prefix), shown.len(), true)
}

/// The byte of a row's text nearest `at` (the caret before the character under the pointer's
/// left half, after it on the right half). Past a cut line's ellipsis it is the end of the line.
fn byte_at(row: &Painted, at: Point<Pixels>) -> usize {
    let bounds = row.layout.bounds();
    let y = at.y.min(bounds.bottom() - px(0.5)).max(bounds.top());
    let at = point(at.x, y);
    let (visible, shown, cut) = shown_len(&row.layout, &row.text);
    let mut ix = match row.layout.index_for_position(at) {
        Ok(ix) => ix,
        Err(ix) => ix,
    };
    if at.x < bounds.left() {
        // The start of the pointer's row.
        ix = match row.layout.index_for_position(point(bounds.left(), at.y)) {
            Ok(ix) => ix,
            Err(ix) => ix,
        };
    }
    if cut && (ix >= visible || ix >= shown) {
        return row.text.len();
    }
    let ix = floor(&row.text, ix);
    let Some(next) = row.text[ix..].chars().next().map(|c| ix + c.len_utf8()) else {
        return ix;
    };
    match (
        row.layout.position_for_index(ix),
        row.layout.position_for_index(next.min(shown)),
    ) {
        (Some(a), Some(b)) if a.y == b.y && at.x > (a.x + b.x) / 2. && at.x >= bounds.left() => next,
        _ => ix,
    }
}

/// The place in `block` the pointer at `at` means, from the rows on screen.
fn place(rows: &[Painted], block: &str, window: WindowId, at: Point<Pixels>) -> Option<Pos> {
    let mut seen: Vec<&Painted> = rows
        .iter()
        .filter(|r| {
            r.window == window
                && r.block == block
                && r.row.top() < r.clip.bottom()
                && r.row.bottom() > r.clip.top()
        })
        .collect();
    seen.sort_by_key(|r| (r.part, r.line));
    let row = seen.iter().find(|r| at.y < r.row.bottom().min(r.clip.bottom()));
    Some(match row {
        Some(r) if at.y < r.row.top().max(r.clip.top()) => Pos::new(r.part, r.line, 0),
        Some(r) => Pos::new(r.part, r.line, byte_at(r, at)),
        None => {
            let r = seen.last()?;
            Pos::new(r.part, r.line, r.text.len())
        }
    })
}

/// Which way a drag at `at` asks the block's list to scroll: -1 up, 1 down.
fn beyond(rows: &[Painted], s: &Selected, at: Point<Pixels>) -> Option<(i32, usize)> {
    let part = s.scroll.as_ref()?.part;
    let lines: Vec<&Painted> = rows
        .iter()
        .filter(|r| r.window == s.window && r.block == s.block && r.part == part)
        .collect();
    let clip = lines.first()?.clip;
    let whole = |r: &&&Painted| r.row.top() >= r.clip.top() && r.row.bottom() <= r.clip.bottom();
    if at.y < clip.top() {
        let first = lines.iter().filter(whole).map(|r| r.line).min()?;
        (first > 0).then(|| (-1, first - 1))
    } else if at.y > clip.bottom() {
        let last = lines.iter().filter(whole).map(|r| r.line).max()?;
        let total = s.parts.get(part).map_or(0, |(_, p)| p.len());
        (last + 1 < total).then(|| (1, last + 1))
    } else {
        None
    }
}

/// Follows a drag to `at`; `true` when the selection changed.
fn drag_to(store: &Store, window: WindowId, at: Point<Pixels>) -> bool {
    let state = &mut *store.0.borrow_mut();
    let Some(s) = state
        .selected
        .as_mut()
        .filter(|s| s.dragging && s.window == window)
    else {
        return false;
    };
    match place(&state.rows, &s.block, window, at) {
        // A piece that came after the selection began is not in its text.
        Some(pos) if pos.part < s.parts.len() => s.extend(pos),
        _ => false,
    }
}

/// One step of scrolling under a held drag; `false` when there is nothing more to scroll to.
fn scroll_step(store: &Store, window: WindowId, at: Point<Pixels>, cx: &mut App) -> bool {
    let state = store.0.borrow();
    let Some(s) = state
        .selected
        .as_ref()
        .filter(|s| s.dragging && s.window == window)
    else {
        return false;
    };
    let Some((way, line)) = beyond(&state.rows, s, at) else {
        return false;
    };
    let Some(scroll) = s.scroll.clone() else {
        return false;
    };
    let height = state
        .rows
        .iter()
        .find(|r| r.window == window && r.block == s.block && r.part == scroll.part)
        .map_or(px(0.), |r| r.layout.line_height());
    drop(state);
    match scroll.handle {
        Scrolls::List(handle) => handle.scroll_to_item(
            line,
            if way < 0 {
                ScrollStrategy::Top
            } else {
                ScrollStrategy::Bottom
            },
        ),
        Scrolls::Around(by) => by(height * way as f32, cx),
    }
    true
}

fn keep_scrolling(store: Store, window: &mut Window, cx: &mut App) {
    {
        let mut state = store.0.borrow_mut();
        if state.scrolling {
            return;
        }
        let id = window.window_handle().window_id();
        let at = window.mouse_position();
        let wanted = state
            .selected
            .as_ref()
            .filter(|s| s.dragging && s.window == id)
            .is_some_and(|s| beyond(&state.rows, s, at).is_some());
        if !wanted {
            return;
        }
        state.scrolling = true;
    }
    window
        .spawn(cx, async move |cx| {
            loop {
                cx.background_executor().timer(SCROLL_EVERY).await;
                let more = cx.update(|window, cx| {
                    let id = window.window_handle().window_id();
                    let more = scroll_step(&store, id, window.mouse_position(), cx);
                    if more {
                        window.refresh();
                    }
                    more
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
            store.0.borrow_mut().scrolling = false;
        })
        .detach();
}

/// The window listeners of the selection: the press that drops it, the drag and the release. The
/// element takes no room; mount it above the window's content, once per window.
/// `menu_open` tells whether a context menu is up (a press on it keeps the selection).
pub fn driver(menu_open: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let Some(store) = store(cx) else {
                return;
            };
            let id = window.window_handle().window_id();
            // Rows that moved under a held pointer (a wheel, new output, a list scrolled by the
            // drag) change what the pointer means.
            if drag_to(&store, id, window.mouse_position()) {
                window.refresh();
            }
            let down = store.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                // Before any row takes the press: an address pressed earlier is no click now.
                down.0.borrow_mut().pressed_link = None;
                if menu_open {
                    return;
                }
                if event.modifiers.shift && event.click_count == 1 {
                    return;
                }
                let had = {
                    let mut state = down.0.borrow_mut();
                    let had = state.selected.as_ref().is_some_and(|s| s.window == id);
                    if had {
                        state.selected = None;
                    }
                    had
                };
                if had {
                    window.refresh();
                }
            });
            let moved = store.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                if event.pressed_button != Some(MouseButton::Left) {
                    finish(&moved, window);
                    return;
                }
                if drag_to(&moved, id, event.position) {
                    window.refresh();
                }
                keep_scrolling(moved.clone(), window, cx);
            });
            let up = store;
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                if phase.bubble() && event.button == MouseButton::Left {
                    // The address it came up on has seen it (in the capture phase).
                    up.0.borrow_mut().pressed_link = None;
                    finish(&up, window);
                }
            });
        },
    )
    .size_0()
}

/// Ends a drag; a press that selected nothing leaves no selection.
fn finish(store: &Store, window: &mut Window) {
    let changed = {
        let mut state = store.0.borrow_mut();
        let id = window.window_handle().window_id();
        match state.selected.as_mut() {
            Some(s) if s.dragging && s.window == id => {
                s.dragging = false;
                if s.is_empty() {
                    state.selected = None;
                }
                true
            }
            _ => false,
        }
    };
    if changed {
        window.refresh();
    }
}

/// A left press on a row: starts a selection, or extends the block's one with Shift.
fn press(
    store: &Store,
    block: &Block,
    part: usize,
    line: usize,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    {
        let state = &mut *store.0.borrow_mut();
        let Some(row) = state.rows.iter().find(|r| {
            r.window == id && r.block == block.0.id && r.part == part && r.line == line
        }) else {
            return;
        };
        let at = Pos::new(part, line, byte_at(row, event.position));
        let extends = event.modifiers.shift
            && event.click_count == 1
            && state
                .selected
                .as_ref()
                .is_some_and(|s| s.block == block.0.id && s.window == id);
        if extends {
            if let Some(s) = state.selected.as_mut().filter(|s| at.part < s.parts.len()) {
                s.dragging = true;
                s.unit = None;
                s.head = at;
            }
        } else {
            let unit = match event.click_count {
                1 => None,
                n => {
                    let range = if n == 2 {
                        let raw = match row.layout.index_for_position(event.position) {
                            Ok(i) | Err(i) => i,
                        };
                        word_at(&row.text, raw)
                    } else {
                        0..row.text.len()
                    };
                    Some((
                        Pos::new(part, line, range.start),
                        Pos::new(part, line, range.end),
                    ))
                }
            };
            let (anchor, head) = unit.unwrap_or((at, at));
            state.selected = Some(Selected {
                block: block.0.id.clone(),
                window: id,
                parts: block.0.parts.borrow().clone(),
                anchor,
                head,
                unit,
                dragging: true,
                scroll: block.0.scroll.borrow().clone(),
                fresh: false,
            });
        }
    }
    if let Some(home) = &block.0.home {
        window.focus(home, cx);
    }
    if let Some(begin) = &block.0.on_begin {
        begin(window, cx);
    }
    window.refresh();
}

/// The quads of the selected bytes `range` of `layout`, one per wrapped row.
fn quads(layout: &TextLayout, range: Range<usize>, past: bool) -> Vec<Bounds<Pixels>> {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return Vec::new();
    };
    let height = layout.line_height();
    let bounds = layout.bounds();
    let extra = if past { px(PAST_END) } else { px(0.) };
    let quad = |x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels| {
        Bounds::from_corners(point(x0, y0), point(x1, y1))
    };
    if start.y == end.y {
        if end.x + extra <= start.x {
            return Vec::new();
        }
        return vec![quad(start.x, start.y, end.x + extra, start.y + height)];
    }
    let mut out = vec![quad(start.x, start.y, bounds.right(), start.y + height)];
    if end.y > start.y + height {
        out.push(quad(bounds.left(), start.y + height, bounds.right(), end.y));
    }
    out.push(quad(bounds.left(), end.y, end.x + extra, end.y + height));
    out
}

impl IntoElement for Line {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Line {
    type RequestLayoutState = LayoutId;
    /// The line, and the places of its addresses on screen.
    type PrepaintState = (Hitbox, Vec<(Hitbox, usize)>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let (text, ()) = match &mut self.styled {
            Styled::Plain(styled) => styled.request_layout(id, inspector, window, cx),
            Styled::Code(code) => code.request_layout(id, inspector, window, cx),
        };
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.flex_direction = gpui_kit::FlexDirection::Column;
        (window.request_layout(style, [text], cx), text)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let inner = window.layout_bounds(*text);
        match &mut self.styled {
            Styled::Plain(styled) => styled.prepaint(id, inspector, inner, &mut (), window, cx),
            Styled::Code(code) => {
                code.prepaint(id, inspector, inner, &mut (), window, cx);
                // The same places as in the block's text, whose breaks it may have.
                if let Some((shown, ..)) = &code.drawn {
                    self.text = shown.clone();
                }
            }
        }
        let line = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let mut places = Vec::new();
        if !self.links.is_empty()
            && let Styled::Plain(styled) = &self.styled
        {
            let layout = styled.layout();
            let (visible, _, cut) = shown_len(layout, &self.text);
            for (ix, link) in self.links.iter().enumerate() {
                // A line cut short must not offer an address whose host the reader cannot see.
                if link.range.end > self.text.len() || (cut && link.authority_end >= visible) {
                    continue;
                }
                let end = if cut {
                    link.range.end.min(visible)
                } else {
                    link.range.end
                };
                for quad in quads(layout, link.range.start..end, false) {
                    places.push((window.insert_hitbox(quad, HitboxBehavior::Normal), ix));
                }
            }
        }
        (line, places)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (hitbox, places) = prepaint;
        let store = store_or_new(cx);
        let layout = match &self.styled {
            Styled::Plain(styled) => styled.layout().clone(),
            Styled::Code(code) => match &code.drawn {
                Some((_, layout, _)) => layout.clone(),
                None => return,
            },
        };
        let window_id = window.window_handle().window_id();
        let clip = window.content_mask().bounds;
        store.0.borrow_mut().rows.push(Painted {
            block: self.block.0.id.clone(),
            window: window_id,
            part: self.part,
            line: self.line,
            layout: layout.clone(),
            text: self.text.clone(),
            row: bounds,
            clip,
        });
        let marked = {
            let state = store.0.borrow();
            state
                .selected
                .as_ref()
                .filter(|s| s.block == self.block.0.id && s.window == window_id && !s.is_empty())
                .and_then(|s| {
                    let (from, to) = (s.anchor.min(s.head), s.anchor.max(s.head));
                    let here = (self.part, self.line);
                    if here < (from.part, from.line) || here > (to.part, to.line) {
                        return None;
                    }
                    let start = if here == (from.part, from.line) {
                        from.byte
                    } else {
                        0
                    };
                    let past = here < (to.part, to.line);
                    let end = if past { self.text.len() } else { to.byte };
                    Some((start, end, past))
                })
        };
        if let Some((start, end, past)) = marked {
            let (visible, shown, cut) = shown_len(&layout, &self.text);
            // On a cut line the ellipsis stands for everything after what is shown.
            let on_screen = |b: usize| {
                if cut && b > visible {
                    shown
                } else {
                    floor(&self.text, b)
                }
            };
            let color: Hsla = cx.theme().selection;
            for quad in quads(&layout, on_screen(start)..on_screen(end), past) {
                window.paint_quad(fill(quad, color));
            }
        }
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        let mut pressable = Vec::new();
        for (place, ix) in places.drain(..) {
            window.set_cursor_style(CursorStyle::PointingHand, &place);
            let url = self.links[ix].url.clone();
            pressable.push((place.clone(), url.clone()));
            let id = window_id;
            let released = store.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if !phase.capture() || event.button != MouseButton::Left || !place.is_hovered(window)
                {
                    return;
                }
                let open = {
                    let mut state = released.0.borrow_mut();
                    let same = state.pressed_link.as_ref() == Some(&(id, url.clone()));
                    // A drag that selected text is not a click, nor is the second of two.
                    let selected = state.selected.as_ref().is_some_and(|s| !s.is_empty());
                    if same {
                        state.pressed_link = None;
                    }
                    same && !selected && event.click_count == 1
                };
                if open {
                    cx.open_url(&url);
                }
            });
        }
        let (block, part, line, hitbox) = (self.block.clone(), self.part, self.line, hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                press(&store, &block, part, line, event, window, cx);
                let link = pressable.iter().find(|(place, _)| place.is_hovered(window));
                store.0.borrow_mut().pressed_link = link.map(|(_, url)| (window_id, url.clone()));
                // No click for what is around the text, and no selection of Kit's from here.
                cx.stop_propagation();
                window.prevent_default();
            }
        });
        match &mut self.styled {
            Styled::Plain(styled) => {
                let at = styled.layout().bounds();
                styled.paint(id, inspector, at, &mut (), &mut (), window, cx)
            }
            Styled::Code(code) => {
                code.paint(id, inspector, bounds, &mut (), &mut (), window, cx)
            }
        }
    }
}

/// Where the caret before byte `byte` of the painted row whose whole text is `text` is (tests
/// aim their drags with it).
#[cfg(test)]
pub(crate) fn point_of(text: &str, byte: usize, cx: &App) -> Option<Point<Pixels>> {
    let store = store(cx)?;
    let state = store.0.borrow();
    // A path wider than its line is drawn with breaks where it has joiners.
    let joined = |row: &Painted| row.text.replace(BREAK, "\u{2060}");
    let row = state.rows.iter().rev().find(|r| r.text == text || joined(r) == text)?;
    let at = row.layout.position_for_index(byte)?;
    Some(point(at.x, at.y + row.layout.line_height() / 2.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_of_a_text_is_found_again_in_the_unbroken_one() {
        let text = "In `C:\\Users\\\u{e9}t\u{e9}` a/b c";
        let whole = unbroken(text);
        for part in ["C:\\Users\\\u{e9}t\u{e9}", "a/b", "In", "c"] {
            let at = text.find(part).unwrap();
            let found = &whole[unbroken_range(text, at..at + part.len())];
            assert_eq!(found, unbroken(part).as_str(), "{part}");
        }
    }

    fn lines(texts: &[&str]) -> Part {
        Part::Lines(Arc::new(ansi::parse(&texts.join("\n"))))
    }

    fn parts() -> Vec<(SharedString, Part)> {
        vec![
            ("command".into(), Part::Text("cargo test".into())),
            ("output".into(), lines(&["running 2 tests", "ok one", "ok two"])),
        ]
    }

    #[test]
    fn a_path_or_a_command_has_no_place_to_break_and_is_copied_as_it_is() {
        let command = r"rg -n / C:\Users\me/tmp --max-depth=2";
        let drawn = unbroken(command);
        // Only after punctuation inside a word, so a line still breaks at its spaces.
        assert!(drawn.contains("C:\u{2060}\\\u{2060}Users"), "{drawn:?}");
        assert!(drawn.contains(" / "), "{drawn:?}");
        assert_eq!(drawn.replace('\u{2060}', ""), command);
        let parts = vec![("command".into(), Part::Code(drawn.clone().into()))];
        let whole = text_between(&parts, Pos::new(0, 0, 0), Pos::new(0, 0, drawn.len()));
        assert_eq!(whole, command);
        // A part of it that begins at a joiner.
        let from = drawn.find("Users").unwrap() - JOINER.len_utf8();
        let some = text_between(&parts, Pos::new(0, 0, from), Pos::new(0, 0, drawn.len()));
        assert_eq!(some, r"Users\me/tmp --max-depth=2");
    }

    #[test]
    fn a_joiner_the_text_had_itself_is_copied() {
        for text in ["a/\u{2060}b\u{2060}c", "\u{2060}x", "a/\u{2060}/b"] {
            let drawn = unbroken(text);
            assert_eq!(original(&drawn, 0..drawn.len()), text, "{text:?}");
        }
        // Output has none put in: all of it is copied.
        let out = vec![("output".into(), lines(&["a/\u{2060}b"]))];
        assert_eq!(text_between(&out, Pos::new(0, 0, 0), Pos::new(0, 0, 99)), "a/\u{2060}b");
    }

    #[test]
    fn a_word_wider_than_a_line_breaks_after_its_slashes() {
        let bare = |s: &str| s.chars().filter(|c| *c != JOINER && *c != BREAK).count();
        let shown = |text: &str, room: usize| {
            let joined = unbroken(text);
            let shown = loosened(&joined, |w| bare(w) > room);
            // Every place in the text means the same in both.
            assert!(shown.as_ref().is_none_or(|s| s.len() == joined.len()), "{text}");
            shown.map(|s| s.replace(JOINER, "").replace(BREAK, "|"))
        };
        assert_eq!(shown("cat src/main.rs", 11), None, "it fits on the next line");
        assert_eq!(
            shown("cat src/main.rs deep/nested/main.rs -n", 11).as_deref(),
            Some("cat src/main.rs deep/|nested/|main.rs -n")
        );
        assert_eq!(shown("https://a.example/b", 12).as_deref(), Some("https://|a.example/|b"));
        // A name still too wide breaks after its own punctuation.
        assert_eq!(shown("a/one-two.three", 9).as_deref(), Some("a/|one-|two.|three"));
    }

    #[test]
    fn the_text_between_two_places_spans_parts_and_lines_either_way() {
        let parts = parts();
        let from = Pos::new(0, 0, 6);
        let to = Pos::new(1, 1, 2);
        assert_eq!(text_between(&parts, from, to), "test\nrunning 2 tests\nok");
        assert_eq!(text_between(&parts, to, from), "test\nrunning 2 tests\nok");
        assert_eq!(
            text_between(&parts, Pos::new(1, 2, 3), Pos::new(1, 2, 6)),
            "two"
        );
        assert_eq!(text_between(&parts, from, from), "");
    }

    #[test]
    fn a_place_inside_a_character_is_moved_to_its_start() {
        let parts = vec![("t".into(), Part::Text("a\u{e9}b".into()))];
        assert_eq!(
            text_between(&parts, Pos::new(0, 0, 2), Pos::new(0, 0, 4)),
            "\u{e9}b"
        );
    }

    #[test]
    fn a_double_click_takes_a_word_a_run_of_spaces_or_one_sign() {
        let text = "let a_1 =  b;";
        assert_eq!(&text[word_at(text, 5)], "a_1");
        assert_eq!(&text[word_at(text, 8)], "=");
        assert_eq!(&text[word_at(text, 9)], "  ");
        assert_eq!(&text[word_at(text, 12)], ";");
        assert_eq!(&text[word_at(text, 99)], ";");
        assert_eq!(word_at("", 3), 0..0);
    }

    /// A piece that came while a selection held its block (a delegated task's new tool line) goes
    /// after the held ones: the places of the selection still mean the same text.
    #[gpui_kit::test]
    fn a_held_block_keeps_the_places_of_its_parts(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let store = store_or_new(cx);
            store.0.borrow_mut().selected = Some(Selected {
                block: "b".into(),
                window: WindowId::default(),
                parts: vec![
                    ("a".into(), Part::Text("first".into())),
                    ("c".into(), Part::Text("third".into())),
                ],
                anchor: Pos::new(0, 0, 0),
                head: Pos::new(1, 0, 5),
                unit: None,
                dragging: false,
                scroll: None,
                fresh: false,
            });
            let block = Block::new("b").build(cx);
            let place = |key: &str, text: &str| block.add(key.into(), Part::Text(text.into())).0;
            assert_eq!(place("a", "first, changed"), 0);
            assert_eq!(place("new", "second"), 2);
            assert_eq!(place("c", "third"), 1);
            // Another block is built as it comes.
            let other = Block::new("o").build(cx);
            assert_eq!(other.add("x".into(), Part::Text("x".into())).0, 0);
            assert_eq!(other.add("y".into(), Part::Text("y".into())).0, 1);
        });
    }

    #[test]
    fn a_drag_from_a_double_click_keeps_the_word_whichever_way_it_goes() {
        let mut s = Selected {
            block: "b".into(),
            window: WindowId::default(),
            parts: parts(),
            anchor: Pos::new(1, 0, 8),
            head: Pos::new(1, 0, 9),
            unit: Some((Pos::new(1, 0, 8), Pos::new(1, 0, 9))),
            dragging: true,
            scroll: None,
            fresh: false,
        };
        s.extend(Pos::new(1, 0, 0));
        assert_eq!(s.text(), "running 2");
        s.extend(Pos::new(1, 1, 2));
        assert_eq!(s.text(), "2 tests\nok");
    }
}
