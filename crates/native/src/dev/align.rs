//! The alignment check over an element dump (CP12.14): left edges, row heights and gaps that
//! differ by 1 to 4 px from their neighbours'. Such a difference is almost never meant: a bigger
//! one reads as an indent or another kind of row, a smaller one is rounding. It lists, it does not
//! judge: a person decides which are flaws (`gallery/renders.rs` runs it over every screen and
//! story). No t3code source: a developer tool.
//!
//! **Neighbours** are elements under the same named element: the one below (overlapping
//! sideways) and the one to the right (overlapping up and down). Compared are:
//!
//! - **left**: an element and the one below it. Not when their centres or their right edges line
//!   up: then the lefts differ because the widths do.
//! - **content**: the same for the leftmost thing drawn *inside* each, when their own lefts agree
//!   (a strip of chips over a text field: the boxes line up and what is in them does not).
//! - **height**: two rows of one kind (names that differ in their numbers only), or two boxed
//!   things side by side (a fill, a border or a role: a field and its button, not an icon and its
//!   label).
//! - **centre**: two things side by side whose middles do not line up.
//! - **gap**: the room between three in a column, or in a row.
//!
//! Only what the dump holds is seen: probed elements and Kit's controls, not the glyphs in them.

use std::collections::BTreeMap;

use super::{Dump, Entry};

/// A difference up to here is rounding (a device pixel at 200%).
const SAME: f32 = 0.5;
/// A difference above this is taken as meant.
const MEANT: f32 = 4.;
/// Things further apart than this are not rows of one list, and their gaps say nothing.
const FAR: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Left,
    Content,
    Height,
    Centre,
    Gap,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Left => "left",
            Kind::Content => "content",
            Kind::Height => "height",
            Kind::Centre => "centre",
            Kind::Gap => "gap",
        }
    }
}

/// One difference, between two neighbours.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: Kind,
    /// The two elements' paths (for a gap: the outer two of the three).
    pub a: String,
    pub b: String,
    /// The two values that differ: two x positions, two heights, two middles or two gaps.
    pub values: (f32, f32),
}

impl Finding {
    /// The paths with their numbers out: the same finding in the next row of a list, or the next
    /// state of a story, reads the same.
    pub fn key(&self) -> (Kind, String, String) {
        (self.kind, unnumbered(&self.a), unnumbered(&self.b))
    }

    pub fn line(&self) -> String {
        format!(
            "{} {:.1}px: {} | {} ({} vs {})",
            self.kind.name(),
            (self.values.0 - self.values.1).abs(),
            self.a,
            self.b,
            round(self.values.0),
            round(self.values.1),
        )
    }
}

fn round(v: f32) -> f32 {
    (v * 10.).round() / 10.
}

fn unnumbered(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_digit() {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    fn of(entry: &Entry) -> Self {
        let b = entry.bounds;
        Self {
            x: b.origin.x.as_f32(),
            y: b.origin.y.as_f32(),
            w: b.size.width.as_f32(),
            h: b.size.height.as_f32(),
        }
    }
    fn right(&self) -> f32 {
        self.x + self.w
    }
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
    fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    fn beside(&self, other: &Area) -> bool {
        self.y < other.bottom() - SAME && other.y < self.bottom() - SAME
    }
    fn under(&self, other: &Area) -> bool {
        self.x < other.right() - SAME && other.x < self.right() - SAME
    }
}

/// Off by 1 to 4 px.
fn off(a: f32, b: f32) -> bool {
    let d = (a - b).abs();
    d > SAME && d <= MEANT + SAME / 2.
}

struct Node {
    name: String,
    last: String,
    area: Area,
    /// It is drawn as a box, or is a control.
    boxed: bool,
    /// The leftmost edge of what the dump holds inside it.
    content: Option<f32>,
}

/// Every difference in the frame `dump`.
pub fn findings(dump: &Dump) -> Vec<Finding> {
    let shown: Vec<&Entry> = dump
        .entries
        .iter()
        .filter(|e| {
            let a = Area::of(e);
            e.visible && a.w > 0. && a.h > 0.
        })
        .collect();
    // Each element under the nearest named element that holds it.
    let mut groups: BTreeMap<Vec<String>, Vec<Node>> = BTreeMap::new();
    for entry in &shown {
        let parent = shown
            .iter()
            .filter(|p| p.path.len() < entry.path.len() && entry.path.starts_with(&p.path))
            .map(|p| &p.path)
            .max_by_key(|p| p.len())
            .cloned()
            .unwrap_or_default();
        let area = Area::of(entry);
        let content = shown
            .iter()
            .filter(|c| c.path.len() > entry.path.len() && c.path.starts_with(&entry.path))
            .map(|c| Area::of(c).x)
            .filter(|x| *x >= area.x - SAME)
            .fold(None, |min: Option<f32>, x| Some(min.map_or(x, |m| m.min(x))));
        groups.entry(parent).or_default().push(Node {
            name: entry.name(),
            last: entry.path.last().cloned().unwrap_or_default(),
            area,
            boxed: entry.background.is_some() || entry.border.is_some() || entry.role.is_some(),
            content,
        });
    }
    let mut found = Vec::new();
    for nodes in groups.values() {
        column(nodes, &mut found);
        row(nodes, &mut found);
    }
    found
}

/// The nearest node below `ix` that overlaps it sideways.
fn below(nodes: &[Node], ix: usize) -> Option<usize> {
    let a = nodes[ix].area;
    (0..nodes.len())
        .filter(|&j| {
            let b = nodes[j].area;
            j != ix && b.y >= a.bottom() - SAME && a.under(&b)
        })
        .min_by(|&i, &j| {
            let (p, q) = (nodes[i].area, nodes[j].area);
            p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x))
        })
}

/// The nearest node right of `ix` that overlaps it up and down.
fn right_of(nodes: &[Node], ix: usize) -> Option<usize> {
    let a = nodes[ix].area;
    (0..nodes.len())
        .filter(|&j| {
            let b = nodes[j].area;
            j != ix && b.x >= a.right() - SAME && a.beside(&b)
        })
        .min_by(|&i, &j| {
            let (p, q) = (nodes[i].area, nodes[j].area);
            p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y))
        })
}

fn column(nodes: &[Node], found: &mut Vec<Finding>) {
    for i in 0..nodes.len() {
        let Some(j) = below(nodes, i) else { continue };
        let (a, b) = (&nodes[i], &nodes[j]);
        let (p, q) = (a.area, b.area);
        let mut push = |kind, values| {
            found.push(Finding {
                kind,
                a: a.name.clone(),
                b: b.name.clone(),
                values,
            })
        };
        let by_width = (p.centre().0 - q.centre().0).abs() <= SAME
            || (p.right() - q.right()).abs() <= SAME;
        if off(p.x, q.x) && !by_width {
            push(Kind::Left, (p.x, q.x));
        }
        if (p.x - q.x).abs() <= SAME
            && let (Some(c), Some(d)) = (a.content, b.content)
            && off(c, d)
        {
            push(Kind::Content, (c, d));
        }
        let near = q.y - p.bottom() <= FAR;
        let alike = unnumbered(&a.last) == unnumbered(&b.last);
        if near && alike && off(p.h, q.h) {
            push(Kind::Height, (p.h, q.h));
        }
        if let Some(k) = below(nodes, j) {
            let c = &nodes[k];
            let (first, second) = (q.y - p.bottom(), c.area.y - q.bottom());
            if first <= FAR && second <= FAR && off(first, second) {
                found.push(Finding {
                    kind: Kind::Gap,
                    a: a.name.clone(),
                    b: c.name.clone(),
                    values: (first, second),
                });
            }
        }
    }
}

fn row(nodes: &[Node], found: &mut Vec<Finding>) {
    for i in 0..nodes.len() {
        let Some(j) = right_of(nodes, i) else {
            continue;
        };
        let (a, b) = (&nodes[i], &nodes[j]);
        let (p, q) = (a.area, b.area);
        if q.x - p.right() > FAR {
            continue;
        }
        let mut push = |kind, values| {
            found.push(Finding {
                kind,
                a: a.name.clone(),
                b: b.name.clone(),
                values,
            })
        };
        if a.boxed && b.boxed && off(p.h, q.h) {
            push(Kind::Height, (p.h, q.h));
        }
        if off(p.centre().1, q.centre().1) {
            push(Kind::Centre, (p.centre().1, q.centre().1));
        }
        if let Some(k) = right_of(nodes, j) {
            let c = &nodes[k];
            let (first, second) = (q.x - p.right(), c.area.x - q.right());
            if first <= FAR && second <= FAR && off(first, second) {
                found.push(Finding {
                    kind: Kind::Gap,
                    a: a.name.clone(),
                    b: c.name.clone(),
                    values: (first, second),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::*;

    fn entry(path: &str, (x, y, w, h): (f32, f32, f32, f32)) -> Entry {
        Entry {
            path: path.split('/').map(str::to_string).collect(),
            bounds: Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            visible: true,
            background: None,
            text_color: None,
            border: None,
            text_width: None,
            text: None,
            hovered: false,
            focused: None,
            disabled: false,
            label: None,
            role: None,
        }
    }

    fn found(entries: Vec<Entry>) -> Vec<String> {
        findings(&Dump {
            entries,
            viewport: size(px(800.), px(600.)),
            mouse: point(px(0.), px(0.)),
        })
        .iter()
        .map(Finding::line)
        .collect()
    }

    #[core::prelude::v1::test]
    fn a_left_edge_a_few_pixels_off_is_listed() {
        let lines = found(vec![
            entry("box", (0., 0., 400., 200.)),
            entry("box/title", (12., 0., 200., 20.)),
            entry("box/card", (15., 40., 300., 90.)),
        ]);
        assert_eq!(lines, ["left 3.0px: box/title | box/card (12 vs 15)"]);
    }

    #[core::prelude::v1::test]
    fn a_left_edge_that_is_meant_is_not() {
        // The same line; an indent; centred; right-aligned; half a pixel.
        for (x, w) in [(12., 100.), (28., 100.), (15., 194.), (15., 197.), (12.5, 100.)] {
            let lines = found(vec![
                entry("a", (12., 0., 200., 20.)),
                entry("b", (x, 40., w, 60.)),
            ]);
            assert!(lines.is_empty(), "x={x} w={w}: {lines:?}");
        }
    }

    #[core::prelude::v1::test]
    fn contents_that_do_not_line_up_are_listed() {
        let lines = found(vec![
            entry("strip", (10., 0., 300., 30.)),
            entry("strip/chip", (14., 0., 80., 30.)),
            entry("field", (10., 30., 300., 40.)),
            entry("field/text", (17., 30., 200., 40.)),
        ]);
        assert_eq!(lines, ["content 3.0px: strip | field (14 vs 17)"]);
    }

    #[core::prelude::v1::test]
    fn rows_and_gaps_that_differ_are_listed() {
        let lines = found(vec![
            entry("row-1", (0., 0., 200., 28.)),
            entry("row-2", (0., 32., 200., 30.)),
            entry("row-3", (0., 68., 200., 30.)),
        ]);
        assert_eq!(
            lines,
            [
                "height 2.0px: row-1 | row-2 (28 vs 30)",
                "gap 2.0px: row-1 | row-3 (4 vs 6)",
            ]
        );
    }

    #[core::prelude::v1::test]
    fn things_side_by_side_are_compared_by_height_and_middle() {
        let boxed = |mut e: Entry| {
            e.role = Some("button".into());
            e
        };
        let lines = found(vec![
            boxed(entry("field", (0., 0., 100., 32.))),
            boxed(entry("button", (108., 1., 60., 28.))),
        ]);
        assert_eq!(
            lines,
            [
                "height 4.0px: field | button (32 vs 28)",
                "centre 1.0px: field | button (16 vs 15)",
            ]
        );
    }

    #[core::prelude::v1::test]
    fn the_next_row_of_a_list_reads_as_the_same_finding() {
        let finding = |a: &str, b: &str| Finding {
            kind: Kind::Left,
            a: a.into(),
            b: b.into(),
            values: (8., 10.),
        };
        assert_eq!(
            finding("list/row:12", "list/row:13").key(),
            finding("list/row:3", "list/row:4").key()
        );
    }
}
