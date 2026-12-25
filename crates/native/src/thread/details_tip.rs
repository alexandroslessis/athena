//! The tooltip of the details card's "Changes" row (CP8.2.5): a small bubble that says what the row
//! counts ("Uncommitted") and, under it, a table of the lines by kind of file: Code, Tests, Mocks,
//! Generated, Docs (the kinds that have changes, [`super::change_kinds`]) and a Total, additions
//! green and deletions red.
//!
//! t3code shows these as two tooltips at once (one on the "Uncommitted" text, one under the row);
//! GPUI shows one tooltip per pointer position, so this is one view holding both bubbles, the
//! label above the table. Without changed lines (or without sorted files) only the label shows.
//!
//! t3code: `apps/web/src/components/pullRequest/ChangeBreakdownGrid.tsx` (the grid: label, `+n`,
//! `-n` in three columns, a rule, then Total; mono numbers, 16 px between columns) and
//! `GitActionsControl.tsx` (the two tooltips). Reference: `details-changes-hover.png`. Gallery
//! story: `thread-details` (states `changes-tip`, `changes-tip-small`, `changes-tip-large`).

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window,
    component::ActiveTheme as _,
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::change_kinds::Kind;
use super::cards::count_ink;
use super::header_data::{ChangesRow, thousands};
use crate::design::{
    Palette,
    tokens::{radius, text},
    tooltip::Tooltip,
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// The gap between the label bubble and the table.
const GAP: f32 = 4.;

/// `+6,145` or `-0`.
fn signed(sign: char, n: u64) -> String {
    format!("{sign}{}", thousands(n))
}

/// One column of the table: its cells, then the rule, then the total's cell. The space between
/// columns is each cell's right padding, so the rule (the column's full width) runs unbroken
/// across the table, as t3code's `col-span-3` rule does.
fn column(
    id: &'static str,
    cells: Vec<AnyElement>,
    total: AnyElement,
    palette: &Palette,
    right: bool,
    last: bool,
) -> AnyElement {
    let cell = move |content: AnyElement| {
        div()
            .when(!last, |d| d.pr(px(16.)))
            .child(content)
            .into_any_element()
    };
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(GAP))
        .items_start()
        .when(right, |d| d.items_end())
        .children(cells.into_iter().map(cell))
        .child(
            div()
                .h(px(1.))
                .w_full()
                .my(px(GAP / 2.))
                .bg(palette.border.hsla()),
        )
        .child(cell(total))
        .into_any_element()
}

/// The table: a row per kind with changes, a rule, the total.
pub fn table(row: &ChangesRow, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let mono: SharedString = cx.theme().mono_font_family.clone();
    let rows = row.kinds.rows();
    let cell = |id: String, text: String, color: gpui_kit::Hsla, numeric: bool| {
        let d = div()
            .id(gpui_kit::ElementId::Name(id.into()))
            .text_color(color);
        let d = if numeric {
            d.font_family(mono.clone())
        } else {
            d
        };
        d.child(text.clone()).probe_text(text).into_any_element()
    };
    let label_color = palette.popover_foreground.hsla();
    let added = palette.success_foreground.hsla();
    let removed = palette.error_foreground.hsla();
    let mut kinds = Vec::new();
    let mut ups = Vec::new();
    let mut downs = Vec::new();
    for (kind, a, r) in &rows {
        let name = kind_id(*kind);
        kinds.push(cell(format!("kind-{name}"), kind.label().to_string(), label_color, false));
        let (up, down) = (
            count_ink(*a, added, &palette),
            count_ink(*r, removed, &palette),
        );
        ups.push(cell(format!("added-{name}"), signed('+', *a), up, true));
        downs.push(cell(format!("removed-{name}"), signed('-', *r), down, true));
    }
    let total = (
        cell("kind-total".into(), "Total".into(), label_color, false),
        cell(
            "added-total".into(),
            signed('+', row.added),
            count_ink(row.added, added, &palette),
            true,
        ),
        cell(
            "removed-total".into(),
            signed('-', row.removed),
            count_ink(row.removed, removed, &palette),
            true,
        ),
    );
    div()
        .id("changes-table")
        .flex()
        .px(px(10.))
        .py(px(6.))
        .rounded(radius::MD)
        .border_1()
        .border_color(palette.border.hsla())
        .bg(palette.popover.over(palette.background).hsla())
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .child(column("kinds-column", kinds, total.0, &palette, false, false))
        .child(column("added-column", ups, total.1, &palette, true, false))
        .child(column("removed-column", downs, total.2, &palette, true, true))
        .probe()
        .into_any_element()
}

fn kind_id(kind: Kind) -> &'static str {
    match kind {
        Kind::Code => "code",
        Kind::Tests => "tests",
        Kind::Mocks => "mocks",
        Kind::Generated => "generated",
        Kind::Docs => "docs",
    }
}

/// The tooltip as one element: the label, then the table when there is one.
pub fn bubble(row: &ChangesRow, cx: &App) -> AnyElement {
    div()
        .id("changes-tip")
        .flex()
        .flex_col()
        .items_start()
        .gap(px(GAP))
        .child(Tooltip::new(ChangesRow::LABEL))
        .when(row.has_table(), |d| d.child(table(row, cx)))
        // What the numbers leave out (CP12.6): a new file too large to read counts no lines.
        .when_some(row.uncounted.note(), |d, note| {
            d.child(div().id("changes-uncounted").child(Tooltip::new(note)).probe())
        })
        .probe()
        .into_any_element()
}

/// The entity GPUI keeps while the tooltip shows.
struct ChangesTip(ChangesRow);

impl Render for ChangesTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        bubble(&self.0, cx)
    }
}

/// What `.tooltip(..)` takes for the Changes row.
pub fn view(row: ChangesRow, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| ChangesTip(row)).into()
}
