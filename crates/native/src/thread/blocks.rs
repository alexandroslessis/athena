//! Long blocks and their line wrap (CP12.12): code and command or tool output of more than
//! [`FOLD_LINES`] lines is folded behind "Show all 214 lines" (a finished output scrolls with the
//! conversation, not inside its card), and a switch beside Copy wraps the long lines of a block or
//! cuts them, for code and for output separately ([`BlockPrefs`], kept in `native-ui.json`).
//!
//! [`Rows`] draws a finished output: it is as tall as all its lines, so that nothing scrolls inside
//! the conversation's own scroll, and builds only the rows on screen, so that "Show all" of ten
//! thousand lines costs a screenful per frame. A running command's output is still the
//! `uniform_list` that follows its end (`cards::output_block`).
//!
//! t3code: `apps/web/src/components/chat/MarkdownCodeBlock.tsx` (the wrap and copy buttons of a
//! code block's header).

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Font, Global, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Style, Window,
    assets::IconName, point, px, relative,
};

use super::ansi;
use crate::design::button::{self, Button, Variant, icon_button};

/// A block with more lines than this is folded to this many.
pub const FOLD_LINES: usize = 20;

/// Whether a block of `lines` lines is folded until the reader asks for all of it.
pub fn folds(lines: usize) -> bool {
    lines > FOLD_LINES
}

/// Whether long lines are wrapped, as the reader last chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockPrefs {
    /// The code blocks of messages.
    pub wrap_code: bool,
    /// The output of commands and tools.
    pub wrap_output: bool,
}

impl Default for BlockPrefs {
    fn default() -> Self {
        Self {
            wrap_code: true,
            wrap_output: false,
        }
    }
}

impl Global for BlockPrefs {}

pub fn prefs(cx: &App) -> BlockPrefs {
    cx.try_global::<BlockPrefs>().copied().unwrap_or_default()
}

/// Changes the choice; every window is drawn again, and what measured a height for the old one
/// hears of it (`observe_global`).
pub fn set_prefs(cx: &mut App, prefs: BlockPrefs) {
    cx.set_global(prefs);
    cx.refresh_windows();
}

/// The wrap switch of a block, beside its Copy: pressed while long lines wrap. `output` says which
/// of the two choices it is.
pub fn wrap_button(id: impl Into<ElementId>, output: bool, cx: &App) -> Button {
    let now = prefs(cx);
    let on = if output {
        now.wrap_output
    } else {
        now.wrap_code
    };
    icon_button(id, IconName::TextWrap, "Wrap long lines")
        .variant(Variant::GhostMuted)
        .size(button::Size::Micro)
        .selected(on)
        .on_click(move |_, _, cx| {
            let mut next = prefs(cx);
            if output {
                next.wrap_output = !on;
            } else {
                next.wrap_code = !on;
            }
            set_prefs(cx, next);
        })
}

/// What the button of a folded block of `lines` lines says.
pub fn fold_label(lines: usize, unfolded: bool) -> String {
    if unfolded {
        "Show less".to_string()
    } else {
        format!("Show all {lines} lines")
    }
}

/// Whether markdown `source` has a fenced code block long enough to be folded (one still being
/// written counts its lines so far; a block indented by four spaces is never folded).
pub fn has_long_code(source: &str) -> bool {
    // The open fence: its character, how many of them, and the lines since.
    let mut open: Option<(char, usize, usize)> = None;
    for line in source.lines() {
        // In a list or a quote too.
        let line = line.trim_start_matches([' ', '\t', '>']);
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |mark| line.chars().take_while(|c| *c == mark).count());
        match &mut open {
            None => {
                // A run of backticks followed by another backtick is inline code.
                if let Some(mark) = mark
                    && run >= 3
                    && !(mark == '`' && line[run..].contains('`'))
                {
                    open = Some((mark, run, 0));
                }
            }
            Some((with, least, lines)) => {
                if mark == Some(*with) && run >= *least && line[run..].trim().is_empty() {
                    open = None;
                    continue;
                }
                *lines += 1;
                if folds(*lines) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether a code block of a message with a folded one is cut too: Kit gives all blocks of a
/// message one height, so a shorter block whose long lines wrap can reach it, and must offer to
/// be shown whole. How wide the block is, is not known here: a line is counted as wrapped from
/// [`NARROW`] letters on, so a block may offer it that was not cut, but none is cut unsaid.
pub fn may_be_cut(code: &str, wraps: bool) -> bool {
    let rows = |line: &str| {
        let wide = |c: char| match c {
            '\t' => 4,
            c if c.is_ascii() => 1,
            _ => 2,
        };
        line.chars().map(wide).sum::<usize>().div_ceil(NARROW).max(1)
    };
    match wraps {
        true => folds(code.lines().map(rows).sum()),
        false => folds(code.lines().count()),
    }
}

/// The letters a line of code holds at least in the narrowest thread.
const NARROW: usize = 40;

/// The tops of a block's wrapped rows, kept from frame to frame: every line is shaped to know
/// them, which ten thousand lines must not cost each time the conversation scrolls.
#[derive(Clone)]
struct Measured {
    lines: Arc<Vec<ansi::Line>>,
    range: Range<usize>,
    wrap: Pixels,
    size: Pixels,
    line_h: Pixels,
    font: Font,
    tops: Rc<Vec<Pixels>>,
}

type RowFn = Box<dyn Fn(usize, Pixels, &mut Window, &mut App) -> AnyElement>;

/// The lines `range` of a block, each `line_h` tall (or a multiple of it, wrapped), built only
/// where they are on screen. See the module's header.
pub struct Rows {
    range: Range<usize>,
    line_h: Pixels,
    /// The digits of the widest line number (0: no gutter), and the room after them.
    digits: usize,
    gap: Pixels,
    /// The block's lines, when they wrap.
    wrapped: Option<Arc<Vec<ansi::Line>>>,
    row: RowFn,
    /// The tops of wrapped rows, and the end of the last.
    tops: Rc<RefCell<Option<Measured>>>,
    gutter: Pixels,
    drawn: Vec<AnyElement>,
}

impl Rows {
    /// `row(ix, gutter, ..)` builds line `ix` with a gutter `gutter` wide for its number.
    pub fn new(
        range: Range<usize>,
        line_h: f32,
        digits: usize,
        gap: f32,
        row: impl Fn(usize, Pixels, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            range,
            line_h: px(line_h),
            digits,
            gap: px(gap),
            wrapped: None,
            row: Box::new(row),
            tops: Rc::default(),
            gutter: px(0.),
            drawn: Vec::new(),
        }
    }

    /// Long lines wrap: `lines` is the whole block, of which `range` is shown.
    pub fn wrapped(mut self, lines: Arc<Vec<ansi::Line>>) -> Self {
        self.wrapped = Some(lines);
        self
    }

    /// Where row `n` (counted from the first one shown) begins.
    fn top(&self, n: usize) -> Pixels {
        match &self.wrapped {
            Some(_) => self
                .tops
                .borrow()
                .as_ref()
                .and_then(|measured| measured.tops.get(n).copied())
                .unwrap_or_default(),
            None => self.line_h * n as f32,
        }
    }
}

impl IntoElement for Rows {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Rows {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("rows".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let text = window.text_style();
        let size = text.font_size.to_pixels(window.rem_size());
        if self.digits > 0 {
            let texts = window.text_system();
            let digit = texts
                .ch_advance(texts.resolve_font(&text.font()), size)
                .unwrap_or(size * 0.6);
            self.gutter = (digit * self.digits as f32).ceil();
        }
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let count = self.range.len();
        let Some(lines) = self.wrapped.clone() else {
            style.size.height = (self.line_h * count as f32).into();
            return (window.request_layout(style, [], cx), ());
        };
        if let Some(id) = id {
            self.tops = window.with_element_state(id, |kept: Option<Rc<RefCell<_>>>, _| {
                let kept = kept.unwrap_or_default();
                (kept.clone(), kept)
            });
        }
        let (range, line_h, tops) = (self.range.clone(), self.line_h, self.tops.clone());
        let before = if self.digits > 0 {
            self.gutter + self.gap
        } else {
            px(0.)
        };
        let run = text.to_run(0);
        let id = window.request_measured_layout(style, move |known, room, window, _| {
            let width = known.width.or(match room.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let Some(width) = width else {
                return gpui_kit::size(px(0.), line_h * range.len() as f32);
            };
            let wrap = (width - before).max(px(16.));
            if let Some(had) = tops.borrow().as_ref()
                && Arc::ptr_eq(&had.lines, &lines)
                && had.range == range
                && (had.wrap, had.size, had.line_h) == (wrap, size, line_h)
                && had.font == run.font
            {
                return gpui_kit::size(width, had.tops.last().copied().unwrap_or_default());
            }
            let mut ends = Vec::with_capacity(range.len() + 1);
            let mut at = px(0.);
            ends.push(at);
            for line in &lines[range.clone()] {
                let run = gpui_kit::TextRun {
                    len: line.text.len(),
                    ..run.clone()
                };
                let shaped = window
                    .text_system()
                    .shape_text(
                        SharedString::from(line.text.clone()),
                        size,
                        &[run],
                        Some(wrap),
                        None,
                    )
                    .unwrap_or_default();
                let rows: usize = shaped.iter().map(|l| l.wrap_boundaries().len() + 1).sum();
                at += line_h * rows.max(1) as f32;
                ends.push(at);
            }
            *tops.borrow_mut() = Some(Measured {
                lines: lines.clone(),
                range: range.clone(),
                wrap,
                size,
                line_h,
                font: run.font.clone(),
                tops: Rc::new(ends),
            });
            gpui_kit::size(width, at)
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
        let mask = window.content_mask().bounds;
        let count = self.range.len();
        // The first row whose end is below the top of what is seen.
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = (low + high) / 2;
            if bounds.top() + self.top(middle + 1) > mask.top() {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        self.drawn.clear();
        for n in low..count {
            let (top, end) = (self.top(n), self.top(n + 1));
            if bounds.top() + top >= mask.bottom() {
                break;
            }
            let mut row = (self.row)(self.range.start + n, self.gutter, window, cx);
            let room = gpui_kit::size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(end - top),
            );
            row.layout_as_root(room, window, cx);
            row.prepaint_at(point(bounds.left(), bounds.top() + top), window, cx);
            self.drawn.push(row);
        }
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
        for row in &mut self.drawn {
            row.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_folds_only_when_it_is_longer_than_the_fold() {
        assert!(!folds(FOLD_LINES));
        assert!(folds(FOLD_LINES + 1));
        assert_eq!(fold_label(214, false), "Show all 214 lines");
        assert_eq!(fold_label(214, true), "Show less");
    }

    #[test]
    fn a_short_block_whose_lines_wrap_past_the_fold_may_be_cut() {
        let lines = |n: usize, long: usize| format!("{}\n", "x".repeat(long)).repeat(n);
        assert!(!may_be_cut(&lines(FOLD_LINES, 30), true));
        assert!(may_be_cut(&lines(15, 90), true));
        assert!(!may_be_cut(&lines(15, 90), false), "one row each, unwrapped");
        assert!(may_be_cut(&lines(FOLD_LINES + 1, 1), false));
    }

    #[test]
    fn only_a_long_fenced_block_is_folded_in_a_message() {
        let body = |n: usize| "x\n".repeat(n);
        assert!(!has_long_code(&body(100)), "prose");
        assert!(!has_long_code(&format!("```rust\n{}```\n{}", body(FOLD_LINES), body(50))));
        assert!(has_long_code(&format!("a\n```rust\n{}```", body(FOLD_LINES + 1))));
        // Still being written, in a list, in a quote, with tildes.
        assert!(has_long_code(&format!("```\n{}", body(FOLD_LINES + 1))));
        assert!(has_long_code(&format!("- a\n\n  ~~~\n{}  ~~~", body(FOLD_LINES + 1))));
        let quoted = format!("> ```\n{}> ```", "> x\n".repeat(FOLD_LINES + 1));
        assert!(has_long_code(&quoted));
        // Inline code of three backticks opens nothing.
        assert!(!has_long_code(&format!("```a```\n{}", body(50))));
    }
}
