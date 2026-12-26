//! The skills the conversation shows: the chips of a sent or queued message (CP11.11), and the
//! "Skill loaded: name" line under a message whose text came with skills or above the agent's work
//! log when `skill_view` read one (CP11.12, [`loaded_line`]). A chip is the `/name` the message
//! loaded a skill for, drawn as the composer draws it; each chip and name is a button that opens the
//! skill's text in the right panel ([`super::OpenSkillInPanel`]).
//!
//! The message is markdown, and GPUI Kit's view draws an object inside a line only for a node of
//! the parsed text. So the text that is *drawn* has each such name as a link with an address of
//! our own ([`Drawn`]), which [`plugin`] turns into the chip. The text that is copied, folded,
//! retried, searched and edited stays the typed one; find's places in it are moved to the drawn
//! one by [`Drawn::place`]. A name in code (`` `/name` ``) or in a link stays what it is.
//!
//! t3code: `apps/web/src/components/ContextChip.tsx` (a context named in the text is its icon and
//! name in the accent ink, medium weight, no fill, in the composer and in the sent message). The
//! "Skill loaded" line is this app's own: t3code shows no such line.

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    base::text::{InlineElement, InlineRenderContext},
    component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast::Node},
    component::{Sizable as _, Size as KitSize},
    div, px,
};

use super::OpenSkillInPanel;
use super::composer::mention::{Chip, Typed, skill_spans};
use super::composer::strip::chip_body;
use super::edge::{ICON_BOX, ICON_GAP};
use crate::design::a11y::AccessibleExt as _;
use crate::design::icons::icon;
use crate::design::tokens::{radius, text};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// The address of the links that are chips. No link a click opens has it
/// (`markdown::link_action`).
const ADDRESS: &str = "athena-skill:";

/// A message as it is given to the markdown view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub source: SharedString,
    /// The chips' places in the typed text, in order.
    chips: Vec<Range<usize>>,
}

impl Drawn {
    pub fn new(typed: &Typed) -> Self {
        let mut spans = skill_spans(&typed.text, &typed.skills);
        if !spans.is_empty() {
            let prose = prose(&typed.text);
            spans.retain(|(span, _)| {
                prose
                    .iter()
                    .any(|p| p.start <= span.start && span.end <= p.end)
            });
        }
        let mut source = String::with_capacity(typed.text.len() + spans.len() * 20);
        let mut copied = 0;
        for (span, _) in &spans {
            source.push_str(&typed.text[copied..span.start]);
            source.push('[');
            source.push_str(&typed.text[span.clone()]);
            source.push_str(TAIL);
            copied = span.end;
        }
        source.push_str(&typed.text[copied..]);
        Self {
            source: source.into(),
            chips: spans.into_iter().map(|(span, _)| span).collect(),
        }
    }

    /// Where the typed text's `range` is in [`Self::source`].
    pub fn place(&self, range: Range<usize>) -> Range<usize> {
        let before = |at: usize| self.chips.iter().filter(|c| c.end <= at).count();
        // A chip's name starts one byte in, after the bracket.
        let (first, last) = (before(range.start), before(range.end.saturating_sub(1)));
        let shift = |chips: usize, at: usize| {
            let inside = self.chips.get(chips).is_some_and(|c| c.start <= at);
            at + chips * (1 + TAIL.len()) + usize::from(inside)
        };
        let end = shift(last, range.end.saturating_sub(1)) + 1;
        shift(first, range.start)..end
    }
}

const TAIL: &str = "](athena-skill:)";

/// The ranges of `text` that are plain prose: the parsed text nodes outside links.
fn prose(text: &str) -> Vec<Range<usize>> {
    // The options of Kit's own parse (`MarkdownExtensions::parse_options`), mathematics apart: a
    // `$` in a message is prose to both (Kit has no plugin for it here).
    let Ok(root) = markdown::to_mdast(text, &markdown::ParseOptions::gfm()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    collect(&root, &mut found);
    found
}

fn collect(node: &Node, found: &mut Vec<Range<usize>>) {
    match node {
        Node::Text(text) => {
            if let Some(at) = &text.position {
                found.push(at.start.offset..at.end.offset);
            }
        }
        Node::Link(_) | Node::LinkReference(_) => {}
        _ => {
            for child in node.children().into_iter().flatten() {
                collect(child, found);
            }
        }
    }
}

/// Turns the links of [`Drawn`] into chips.
pub struct SkillChips;

const NODE: &str = "skill-chip";

impl MarkdownPlugin for SkillChips {
    fn name(&self) -> &str {
        NODE
    }

    fn parse(&self, node: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Link(link) = node else {
            return None;
        };
        let [Node::Text(text)] = link.children.as_slice() else {
            return None;
        };
        let name = text.value.strip_prefix('/')?;
        if link.url != ADDRESS || name.is_empty() {
            return None;
        }
        Some(
            MarkdownNode::new(NODE, SharedString::from(name.to_string()))
                // What a selection copies and find reads: the name as it was typed.
                .text(text.value.clone())
                .markdown(text.value.clone())
                .accessibility_label(format!("Skill {name}")),
        )
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        node.as_text().to_string()
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let name = node.data::<SharedString>()?.clone();
        let at = node.source_range().map_or(0, |r| r.start);
        // The box is a line tall and its text sits in it as a line's text does, so a line with a
        // chip is no taller than one without.
        let (size, line) = (context.font_size(), context.line_height());
        let text = window.text_system();
        let font = text.resolve_font(&context.text_style().font());
        let (ascent, descent) = (text.ascent(font, size), text.descent(font, size).abs());
        let baseline = (line + ascent - descent) / 2.;
        Some(InlineElement::new(sent_chip(name, at, line, cx)).with_baseline(baseline))
    }
}

/// What a loaded line says before the names.
fn loaded_title(count: usize) -> &'static str {
    if count == 1 {
        "Skill loaded:"
    } else {
        "Skills loaded:"
    }
}

/// A loaded line as text: what copy gives.
pub fn loaded_text(names: &[SharedString]) -> String {
    let joined = names
        .iter()
        .map(|n| n.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
    format!("{} {joined}", loaded_title(names.len()))
}

/// The id number of name `i` of the loaded line of row `key` (ids are unique across the lines).
pub fn loaded_id(key: u64, i: usize) -> usize {
    key as usize * 1000 + i
}

/// The compact line "Skill loaded: name" (CP11.12): the skills whose text just came into the
/// conversation, the skill icon on the conversation's edge and each name a button that opens it.
/// Long lists wrap under the title. A quiet line, in the muted colour, lit while the pointer is
/// on it (CP12.8).
pub fn loaded_line(key: u64, names: &[SharedString], cx: &App) -> Stateful<Div> {
    let palette = cx.design_theme().palette;
    let row = key;
    let key = key as usize;
    let ink = palette.info_foreground.hsla();
    let muted = palette.muted_foreground.hsla();
    let lit = palette.foreground.hsla();
    let line = text::SM.line_height();
    let title = loaded_title(names.len());
    let last = names.len().saturating_sub(1);
    let names = names.iter().enumerate().map(|(i, name)| {
        let open = name.clone();
        let button = div()
            .id(("loaded-skill", loaded_id(row, i)))
            .control(
                Role::Button,
                format!("Open the skill {name}"),
                palette.ring.hsla(),
            )
            .cursor_pointer()
            // As a sent message's chip: the fill is the name's own, and a comma stands clear of it.
            .px(px(1.))
            .rounded(radius::SM)
            .group_hover("loaded", move |s| s.text_color(ink))
            .focus_visible(move |s| s.text_color(ink))
            .hover(move |s| s.bg(ink.opacity(0.12)))
            .on_click(move |_, window, cx| {
                window.dispatch_action(
                    Box::new(OpenSkillInPanel {
                        name: open.to_string(),
                    }),
                    cx,
                );
            })
            .child(name.clone())
            .probe_text(name.to_string());
        div()
            .id(("loaded-name", loaded_id(row, i)))
            .flex()
            .min_w_0()
            .child(button)
            .children((i < last).then_some(","))
            .probe()
    });
    div()
        .id(("loaded", key))
        .group("loaded")
        .flex()
        .gap(px(ICON_GAP))
        .text_size(text::SM.size())
        .line_height(line)
        .text_color(muted)
        .hover(move |s| s.text_color(lit))
        .child(
            div()
                .id(("loaded-icon", key))
                .flex()
                .flex_shrink_0()
                .items_center()
                .w(px(ICON_BOX))
                .h(line)
                .child(icon(IconName::Wrench).with_size(KitSize::Size(px(14.))))
                .probe(),
        )
        .child(
            div()
                .id(("loaded-names", key))
                .flex()
                .flex_wrap()
                .min_w_0()
                .gap_x(px(6.))
                .child(
                    div()
                        .id(("loaded-title", key))
                        .child(title)
                        .probe_text(title),
                )
                .children(names)
                .probe(),
        )
}

/// The chip of skill `name` in a message, which opens it.
fn sent_chip(name: SharedString, at: usize, line: gpui_kit::Pixels, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let ink = palette.info_foreground.hsla();
    let chip = Chip::skill(&name);
    div()
        .id(("sent-skill", at))
        .control(
            gpui_kit::Role::Button,
            format!("Open the skill {name}"),
            palette.ring.hsla(),
        )
        .cursor_pointer()
        .rounded(radius::SM)
        .hover(move |s| s.bg(ink.opacity(0.12)))
        .on_click(move |_, window, cx| {
            // The chip's own click: not also one on what holds the message (a queued one
            // unfolds).
            cx.stop_propagation();
            window.dispatch_action(
                Box::new(OpenSkillInPanel {
                    name: name.to_string(),
                }),
                cx,
            );
        })
        .child(chip_body(chip.kind, chip.label.into(), line, ink).px(px(1.)))
        .probe()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(text: &str, skills: &[&str]) -> Drawn {
        let skills: Vec<String> = skills.iter().map(|s| s.to_string()).collect();
        Drawn::new(&Typed::new(text, &skills))
    }

    #[test]
    fn only_a_loaded_name_in_prose_is_drawn_as_a_chip() {
        assert_eq!(
            drawn("use /demo and /other", &["demo"]).source,
            "use [/demo](athena-skill:) and /other"
        );
        assert_eq!(
            drawn("- **/demo**\n- /lint.", &["demo", "lint"]).source,
            "- **/demo**\n- [/lint](athena-skill:)."
        );
        for same in [
            "`/demo`",
            "```\n/demo\n```",
            "[see /demo](https://example.com)",
            "a/demo",
            "nothing",
        ] {
            assert_eq!(drawn(same, &["demo"]).source, same);
        }
        assert_eq!(drawn("use /demo", &[]).source, "use /demo");
        // The parser's places are bytes, as ours are.
        assert_eq!(
            drawn("\u{e9}\u{1f600} **\u{fc}** /demo\r\n\u{e9} /demo", &["demo"]).source,
            "\u{e9}\u{1f600} **\u{fc}** [/demo](athena-skill:)\r\n\u{e9} [/demo](athena-skill:)"
        );
    }

    #[test]
    fn a_place_in_the_typed_text_is_found_in_the_drawn_one() {
        let text = "a /demo b /lint c";
        let drawn = drawn(text, &["demo", "lint"]);
        for part in ["a", "/demo", "demo", "em", "b", "/lint", "nt", "c"] {
            let at = text.find(part).unwrap();
            let place = drawn.place(at..at + part.len());
            assert_eq!(&drawn.source[place], part, "{part}");
        }
        // Across a chip: from the first letter to the last.
        let place = drawn.place(0..text.len());
        assert_eq!(&drawn.source[place], &drawn.source[..]);
        let at = text.find("/demo b").unwrap();
        assert_eq!(
            &drawn.source[drawn.place(at..at + 7)],
            "/demo](athena-skill:) b"
        );
    }
}
