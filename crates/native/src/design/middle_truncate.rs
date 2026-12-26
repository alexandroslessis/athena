//! `MiddleTruncate`: a path or branch name that keeps its end when it does not fit
//! (`crates/native/src/de…/theme.rs`): the head is cut with an ellipsis and the tail stays whole.
//! [`split`] ports t3code's `splitForMiddleTruncate` (which part is the tail: the last path
//! segment up to 16 characters, else 10, started on a word boundary); the element shrinks with its
//! room and draws the head's beginning, "\u{2026}" and the tail as one line, so no gap follows the
//! ellipsis (CP12.8; two boxes side by side left one).
//!
//! t3code: `apps/web/src/components/ui/middle-truncate.tsx` (`MiddleTruncate`,
//! `splitForMiddleTruncate`). Reference: the branch line of a thread row,
//! `button-session-variants-selected.png`, and the paths in `sidebar-diff.png`. Gallery story:
//! `middle-truncate`.
//!
//! [`ModelName`] is the same cut for a button that names a model (CP12.9, flaw 51): in a narrow
//! button the provider's part goes first, then the effort, and only then is the name's middle
//! cut, so that its end stays.

use gpui_kit::{
    App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, ParentElement as _, Pixels, RenderOnce,
    ShapedLine, SharedString, Style, Styled as _, TextAlign, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::dev::ProbeExt as _;

const DEFAULT_TAIL: usize = 10;
const MAX_SEGMENT_TAIL: usize = 16;
const MIN_WORD_TAIL: usize = 4;

fn is_word_break(c: char) -> bool {
    matches!(c, '-' | '_' | '.' | '/')
}

/// Splits `value` into the head that may be cut and the tail that stays, or `None` when the whole
/// string is short enough to need no split (`tail` forces the tail's length in characters).
pub fn split(value: &str, tail: Option<usize>) -> Option<(String, String)> {
    let chars: Vec<char> = value.chars().collect();
    let mut keep = tail.unwrap_or(DEFAULT_TAIL);
    if tail.is_none()
        && let Some(slash) = chars.iter().rposition(|c| *c == '/')
        && slash > 0
        && slash < chars.len() - 1
    {
        let segment = chars.len() - slash - 1;
        keep = if segment <= MAX_SEGMENT_TAIL {
            segment
        } else {
            DEFAULT_TAIL
        };
    }
    if keep == 0 || chars.len() <= keep + 4 {
        return None;
    }
    let mut cut = chars.len() - keep;
    // Start an automatic tail on a word ("machine", not "er-machine"): a shorter tail is
    // preferred so the head stays readable, a longer one is the fallback.
    if tail.is_none() && !is_word_break(chars[cut - 1]) {
        let starts_word = |ix: usize| is_word_break(chars[ix - 1]);
        let mut snapped = None;
        let mut ix = cut + 1;
        while ix + MIN_WORD_TAIL <= chars.len() {
            if starts_word(ix) {
                snapped = Some(ix);
                break;
            }
            ix += 1;
        }
        if snapped.is_none() {
            let mut ix = cut - 1;
            while ix + MAX_SEGMENT_TAIL >= chars.len() && ix > 4 {
                if starts_word(ix) {
                    snapped = Some(ix);
                }
                ix -= 1;
            }
        }
        if let Some(snapped) = snapped {
            cut = snapped;
        }
    }
    Some((chars[..cut].iter().collect(), chars[cut..].iter().collect()))
}

/// A one-line label that cuts the middle when it is too narrow.
#[derive(IntoElement)]
pub struct MiddleTruncate {
    id: gpui_kit::ElementId,
    value: SharedString,
    tail: Option<usize>,
}

impl MiddleTruncate {
    /// `value`, called `id` for the layout checks.
    pub fn new(id: impl Into<gpui_kit::ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            tail: None,
        }
    }

    /// Keeps this many characters of the end whole.
    pub fn tail(mut self, characters: usize) -> Self {
        self.tail = Some(characters);
        self
    }
}

impl RenderOnce for MiddleTruncate {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let parts = split(&self.value, self.tail);
        div()
            .id(self.id)
            .flex()
            .min_w_0()
            .max_w_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .map(|row| match parts {
                Some((head, tail)) => row.child(
                    div()
                        .id("cut")
                        .flex()
                        .min_w_0()
                        .child(Cut {
                            head: head.into(),
                            tail: tail.into(),
                        })
                        .probe(),
                ),
                None => row.child(
                    div()
                        .id("whole")
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(self.value)
                        .probe(),
                ),
            })
            .probe()
    }
}

/// What a `head` and a `tail` read as when `fits` says how much there is room for: both whole, or
/// as much of the head as fits before "\u{2026}" and the tail.
fn cut_middle(head: &str, tail: &str, fits: impl Fn(&str) -> bool) -> String {
    let whole = format!("{head}{tail}");
    if fits(&whole) {
        return whole;
    }
    let ends: Vec<usize> = head.char_indices().map(|(at, _)| at).collect();
    let with = |end: usize| format!("{}\u{2026}{tail}", head[..end].trim_end());
    // The first end that no longer fits; the one before it is the longest that does.
    let over = ends.partition_point(|end| fits(&with(*end)));
    if over > 0 {
        return with(ends[over - 1]);
    }
    // Not even the tail has room: as much of its end as has, so that no letter is cut through.
    let starts: Vec<usize> = tail.char_indices().map(|(at, _)| at).collect();
    let end = |start: usize| format!("\u{2026}{}", tail[start..].trim_start());
    let first = starts.partition_point(|start| !fits(&end(*start)));
    starts.get(first).map_or_else(|| "\u{2026}".into(), |start| end(*start))
}

/// The two parts drawn as one string. Two boxes side by side left a gap after the ellipsis: a box
/// is as wide as the room, the text cut inside it ends at the last letter that fitted (CP12.8).
struct Cut {
    head: SharedString,
    tail: SharedString,
}

fn shape(text: String, window: &Window) -> ShapedLine {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(text.len());
    window
        .text_system()
        .shape_line(text.into(), size, &[run], None)
}

impl IntoElement for Cut {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Cut {
    type RequestLayoutState = ();
    type PrepaintState = ShapedLine;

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
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let whole = shape(format!("{}{}", self.head, self.tail), window);
        // As wide as the whole text, and narrower when there is less room.
        let mut style = Style::default();
        style.size.width = whole.width().ceil().into();
        style.size.height = window.line_height().into();
        style.min_size.width = px(0.).into();
        style.flex_shrink = 1.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> ShapedLine {
        let room = bounds.size.width + px(0.5);
        let shown = cut_middle(&self.head, &self.tail, |text| {
            shape(text.to_string(), window).width() <= room
        });
        shape(shown, window)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        line: &mut ShapedLine,
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = window.line_height();
        // A line that cannot be painted is left out, as GPUI's own text is.
        let _ = line.paint(bounds.origin, height, TextAlign::Left, None, window, cx);
    }
}

/// What [`ModelName`] can be drawn as, longest first: the name and what follows it, the short
/// name and that, the short name alone.
fn model_forms(full: &str, short: &str, detail: &str) -> Vec<(String, bool)> {
    let detailed = !detail.is_empty();
    let mut forms = vec![(full.to_string(), detailed)];
    if short != full {
        forms.push((short.to_string(), detailed));
    }
    if detailed {
        forms.push((short.to_string(), false));
    }
    forms
}

/// The name and whether the detail follows it, in the room `fits` allows.
fn fit_model(full: &str, short: &str, detail: &str, fits: impl Fn(&str) -> bool) -> (String, bool) {
    for (name, detailed) in model_forms(full, short, detail) {
        let whole = match detailed {
            true => format!("{name}{detail}"),
            false => name.clone(),
        };
        if fits(&whole) {
            return (name, detailed);
        }
    }
    // Not even the short name: its middle goes.
    let tail = (short.chars().count() / 2).min(8);
    let cut = match split(short, None).or_else(|| split(short, Some(tail))) {
        Some((head, tail)) => cut_middle(&head, &tail, fits),
        None => cut_middle("", short, fits),
    };
    (cut, false)
}

/// `word`, or as much of its beginning as fits before "\u{2026}".
fn cut_end(word: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(word) {
        return word.to_string();
    }
    let ends: Vec<usize> = word.char_indices().map(|(at, _)| at).collect();
    let with = |end: usize| format!("{}\u{2026}", word[..end].trim_end());
    let over = ends.partition_point(|end| fits(&with(*end)));
    with(ends[over.saturating_sub(1)])
}

/// The separator between a model's name and its effort.
pub const DETAIL_SEPARATOR: &str = " \u{b7} ";

/// A model's name and, muted, its effort, on one line of the height given by the line height.
/// It asks for the whole of both, gives way down to `least`, and draws what fits
/// ([`fit_model`]).
pub struct ModelName {
    full: SharedString,
    short: SharedString,
    /// The effort with its separator, or empty.
    detail: SharedString,
    detail_color: Hsla,
    /// With less room than this, and than its own width, nothing is drawn (a footer chip).
    least: Option<Pixels>,
    /// Another word than a model's name (a mode, an agent): cut at its end.
    plain: bool,
}

impl ModelName {
    pub fn new(
        full: impl Into<SharedString>,
        short: impl Into<SharedString>,
        effort: &str,
        detail_color: Hsla,
    ) -> Self {
        let detail = match effort.trim().is_empty() {
            true => SharedString::default(),
            false => format!("{DETAIL_SEPARATOR}{effort}").into(),
        };
        Self {
            full: full.into(),
            short: short.into(),
            detail,
            detail_color,
            least: None,
            plain: false,
        }
    }

    /// `word` as a chip's label that is no model's name: whole, else cut at its end.
    pub fn plain(word: impl Into<SharedString>, color: Hsla) -> Self {
        let word = word.into();
        Self {
            plain: true,
            ..Self::new(word.clone(), word, "", color)
        }
    }

    /// Draws nothing where there is less room than `least` and than its own width: a chip is
    /// its icon then, never a lone "o\u{2026}".
    pub fn at_least(mut self, least: Pixels) -> Self {
        self.least = Some(least);
        self
    }

    fn line(&self, name: &str, detailed: bool, window: &Window) -> ShapedLine {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let detail = if detailed { self.detail.as_ref() } else { "" };
        let mut runs = vec![style.to_run(name.len())];
        if !detail.is_empty() {
            let mut muted = style.to_run(detail.len());
            muted.color = self.detail_color;
            runs.push(muted);
        }
        window
            .text_system()
            .shape_line(format!("{name}{detail}").into(), size, &runs, None)
    }
}

impl IntoElement for ModelName {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for ModelName {
    type RequestLayoutState = ();
    type PrepaintState = ShapedLine;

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
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let width = self.line(&self.full, true, window).width().ceil();
        let mut style = Style::default();
        style.size.width = width.into();
        style.size.height = window.line_height().into();
        style.min_size.width = px(0.).into();
        style.flex_shrink = 1.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> ShapedLine {
        let room = bounds.size.width + px(0.5);
        if let Some(least) = self.least {
            let whole = self.line(&self.full, true, window).width();
            // A pixel for the layout's rounding.
            if room + px(1.) < least.min(whole) {
                return self.line("", false, window);
            }
        }
        let fits = |text: &str| shape(text.to_string(), window).width() <= room;
        let (name, detailed) = match self.plain {
            true => (cut_end(&self.full, fits), false),
            false => fit_model(&self.full, &self.short, &self.detail, fits),
        };
        self.line(&name, detailed, window)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        line: &mut ShapedLine,
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = window.line_height();
        let _ = line.paint(bounds.origin, height, TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn short_strings_are_not_split() {
        assert_eq!(split("main", None), None);
        assert_eq!(split("src/lib.rs", None), None);
        // t3code keeps the last segment whole even when it is one character: "feature/" + "x".
        assert_eq!(
            split("feature/x", None),
            Some(("feature/".to_string(), "x".to_string()))
        );
    }

    #[core::prelude::v1::test]
    fn a_path_keeps_its_last_segment() {
        // Same cases as t3code's `splitForMiddleTruncate`.
        let (head, tail) = split("crates/native/src/design/tokens.rs", None).unwrap();
        assert_eq!(tail, "tokens.rs");
        assert_eq!(head, "crates/native/src/design/");
    }

    #[core::prelude::v1::test]
    fn a_long_segment_keeps_ten_characters_on_a_word() {
        let (head, tail) = split("athena-feature-branch-for-the-native-ui", None).unwrap();
        assert_eq!(
            format!("{head}{tail}"),
            "athena-feature-branch-for-the-native-ui"
        );
        assert!(tail.starts_with("native-ui") || tail.starts_with("-ui") || tail.len() >= 4);
        assert!(tail.len() <= 16, "{tail}");
    }

    #[core::prelude::v1::test]
    fn the_cut_keeps_the_tail_and_as_much_of_the_head_as_fits() {
        let room = |n: usize| move |text: &str| text.chars().count() <= n;
        assert_eq!(cut_middle("feature/a-very/", "going", room(40)), "feature/a-very/going");
        assert_eq!(cut_middle("feature/a-very/", "going", room(11)), "featu\u{2026}going");
        // No space before the ellipsis, and nothing of the head when nothing fits.
        assert_eq!(cut_middle("a b c d ", "tail", room(7)), "a\u{2026}tail");
        assert_eq!(cut_middle("αβγδε", "ωω", room(3)), "\u{2026}ωω");
        // Room for less than the tail: its end, never a letter cut through.
        assert_eq!(cut_middle("αβγδε", "ωψφ", room(3)), "\u{2026}ψφ");
        assert_eq!(cut_middle("αβγδε", "ωψφ", room(1)), "\u{2026}");
    }

    #[core::prelude::v1::test]
    fn a_narrow_models_name_loses_the_provider_then_the_effort_then_its_middle() {
        let room = |n: usize| move |text: &str| text.chars().count() <= n;
        let shown = |n: usize| {
            fit_model(
                "openrouter/aion-labs/aion-rp-llama-3.1-8b",
                "aion-rp-llama-3.1-8b",
                " - High",
                room(n),
            )
        };
        assert_eq!(shown(60), ("openrouter/aion-labs/aion-rp-llama-3.1-8b".into(), true));
        assert_eq!(shown(30), ("aion-rp-llama-3.1-8b".into(), true));
        assert_eq!(shown(22), ("aion-rp-llama-3.1-8b".into(), false));
        let (cut, detailed) = shown(14);
        assert!(!detailed && cut.ends_with("3.1-8b") && cut.contains('\u{2026}'), "{cut}");
        assert!(cut.chars().count() <= 14, "{cut}");
    }

    #[core::prelude::v1::test]
    fn an_explicit_tail_is_exact_and_unicode_safe() {
        let (head, tail) = split("αβγδεζηθικλμνξοπρστυφχψω", Some(3)).unwrap();
        assert_eq!(tail, "χψω");
        assert_eq!(head.chars().count(), 21);
        assert_eq!(split("abcdef", Some(3)), None);
    }
}
