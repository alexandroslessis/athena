//! Drawing the settings screen: the section list (or the icon rail), the page of groups and rows,
//! and the question card. Sizes follow t3code's settings: a 240 px section list (a 56 px rail
//! below 720 px), a page at most 896 px wide with 24 px around it and 32 px between groups, a group
//! a 12 px card with a 1 px border and rows of 16 px side and 12 px vertical padding divided by a
//! hairline, the title 14 px medium over a 12 px muted description at the left, the control at the
//! right (under the text when the row is narrower than 512 px).
//!
//! t3code: `components/settings/SettingsSidebarNav.tsx`, `settingsLayout.tsx` (`SettingsRow`,
//! `SettingsSection`), `SettingsGroup.tsx`, `ui/switch.tsx`, `ui/select.tsx`.

use crate::design::tokens::TextWeight as _;
use crate::design::menu::{self, MenuStyle as _};
use crate::menu::FieldMenu as _;
use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _, Size as KitSize,
        input::{IndentInline, Input, OutdentInline, Textarea},
        switch::Switch,
        text::{TextView, TextViewState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::spec::{
    Block, ButtonSpec, Chart, Control, FieldKind, FieldSpec, GroupSpec, Look, Opt, Press, RowSpec, RowState, Table,
    Tone,
};
use super::{
    CloseSettings, COMPACT_BELOW, FieldState, FocusSearch, Group, Load, NAV_WIDTH, NavNext,
    NavPrevious, PAGE_MAX, RAIL_WIDTH, Section, SearchNext, SearchPrevious, SettingsView,
};
use crate::design::{
    Badge, Button, Confirm, EmptyState, KbdGroup, MiddleTruncate,
    badge::Variant as BadgeVariant,
    button::{self, Variant, icon_button},
    field::field_box,
    scroll::{self, ScrollAreaExt as _},
    tokens::{Color, Palette, control, radius, scale, text},
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// A row is laid out in two columns from this width of the page up (`@min-[32rem]`).
pub const ROW_TWO_COLUMNS: f32 = 512.;
/// The page's side and vertical padding.
pub const PAGE_PAD: f32 = 24.;

fn id(text: String) -> SharedString {
    SharedString::from(text)
}

/// The narrowest a figure of the Usage page gets at the default text size, and the space between.
const STAT_CELL: f32 = 112.;
const STAT_GAP: f32 = 24.;

/// The line of a row's small words (description, note, status): one for the three, at every text
/// size.
fn small_line() -> gpui_kit::Pixels {
    let factor = crate::design::tokens::scale::factor(crate::design::tokens::scale::Kind::Ui);
    px((18. * factor).round())
}

/// From the settings' top edge to the end of the page's header (its title and the close button).
pub(crate) fn header_height() -> f32 {
    PAGE_PAD + text::XL.line_height().as_f32().max(control::SM.as_f32())
}

/// The room of the word after a number field ("requests / day" is the longest).
const UNIT_WIDTH: f32 = 88.;

/// How many figures stand side by side: the most that fit and leave no hole in the last row.
fn stat_columns(page_width: f32, figures: usize) -> u16 {
    let factor = scale::factor(scale::Kind::Ui);
    // The page's padding and the card row's.
    let room = (page_width - 2. * PAGE_PAD).min(PAGE_MAX) - 32.;
    (1..=figures.max(1))
        .rev()
        .filter(|n| figures % n == 0)
        .find(|n| *n as f32 * (STAT_CELL * factor + STAT_GAP) - STAT_GAP <= room)
        .unwrap_or(1) as u16
}

/// What a row or a group's explanation says about its last change.
fn status_of(state: Option<&RowState>, palette: &Palette) -> Option<(String, Color)> {
    Some(match state? {
        RowState::Saving => ("Saving…".to_string(), palette.muted_foreground),
        RowState::Working(what) => (what.to_string(), palette.muted_foreground),
        RowState::Saved(message) if message.is_empty() => {
            ("Saved".to_string(), palette.success_foreground)
        }
        RowState::Saved(message) => (message.clone(), palette.success_foreground),
        RowState::Failed(why) => (why.clone(), palette.error_foreground),
    })
}

/// What a screen reader calls a row's text field: the name the field was given, else the row's
/// title, or (an editor that fills a row of its own has none) "Text editor".
fn field_name(row: &RowSpec, spec: &FieldSpec) -> String {
    if let Some(name) = &spec.name {
        name.clone()
    } else if row.title.is_empty() {
        "Text editor".to_string()
    } else {
        row.title.clone()
    }
}

fn look(look: Look) -> Variant {
    match look {
        Look::Primary => Variant::Default,
        Look::Outline => Variant::Outline,
        Look::Ghost => Variant::GhostMuted,
    }
}

impl SettingsView {
    /// The width of the page inside the screen.
    fn page_width(&self) -> f32 {
        let nav = if self.width < COMPACT_BELOW { RAIL_WIDTH } else { NAV_WIDTH };
        (self.width - nav).max(0.)
    }

    fn stacked(&self) -> bool {
        self.page_width() - 2. * PAGE_PAD - 32. < ROW_TWO_COLUMNS
    }

    // --- the section list ---------------------------------------------------------------------

    fn nav_item(&self, section: Section, rail: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let active = self.section == section && self.hits.is_empty();
        let hover = palette.sidebar_row_hover.hsla();
        div()
            .id(id(format!("nav:{}", section.slug())))
            .named(gpui_kit::Role::Tab, section.label())
            .aria_selected(active)
            .when(active, |d| d.aria_active_descendant())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            // A list taller than the window scrolls; its rows are never squeezed.
            .flex_shrink_0()
            .px(px(8.))
            .rounded(radius::LG)
            .cursor_pointer()
            .text_size(text::SM.size())
            .weight_medium()
            .text_color(if active { palette.sidebar_foreground } else { palette.sidebar_muted_foreground }.hsla())
            .when(active, |d| d.bg(palette.sidebar_row_active.hsla()))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| this.show(section, cx)))
            .child(
                Icon::new(section.icon())
                    .with_size(KitSize::Size(px(16.)))
                    .text_color(palette.icon_muted.hsla()),
            )
            .when(!rail, |d| d.child(div().truncate().child(section.label())))
            .when(rail, |d| d.justify_center())
            .probe()
            .into_any_element()
    }

    fn nav(&mut self, rail: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let searching = !self.hits.is_empty() || !self.query.read(cx).value().is_empty();
        let mut list: Vec<AnyElement> = Vec::new();
        // The row of the list to keep in view.
        let mut current = 0;
        if searching {
            current = self.hit;
            if self.hits.is_empty() {
                list.push(
                    div()
                        .id("nav-nothing")
                        .py(px(24.))
                        .text_center()
                        .text_size(text::XS.size())
                        .text_color(palette.sidebar_muted_foreground.hsla())
                        .child("No settings found")
                        .probe()
                        .into_any_element(),
                );
            }
            for (at, hit) in self.hits.clone().into_iter().enumerate() {
                let selected = at == self.hit;
                let hover = palette.sidebar_row_hover.hsla();
                list.push(
                    div()
                        .id(id(format!("hit:{at}")))
                        .named(
                            gpui_kit::Role::ListBoxOption,
                            format!("{}, {}", hit.title, hit.section.label()),
                        )
                        .aria_selected(selected)
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .px(px(8.))
                        .py(px(6.))
                        .min_h(px(40.))
                        .rounded(radius::LG)
                        .cursor_pointer()
                        .when(selected, |d| d.bg(palette.sidebar_row_active.hsla()))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener({
                            let hit = hit.clone();
                            move |this, _, _, cx| this.pick_hit(&hit, cx)
                        }))
                        .child(
                            div()
                                .truncate()
                                .text_size(text::SM.size())
                                .weight_medium()
                                .text_color(palette.sidebar_foreground.hsla())
                                .child(hit.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(text::XXS3.size())
                                .text_color(palette.sidebar_muted_foreground.hsla())
                                .child(hit.section.label()),
                        )
                        .probe()
                        .into_any_element(),
                );
            }
        } else {
            for group in Group::ALL {
                let heading = div()
                    .id(id(format!("nav-heading:{}", group.label())))
                    .flex_shrink_0();
                if !rail {
                    list.push(
                        heading
                            .px(px(8.))
                            .when(group != Group::ALL[0], |d| d.pt(px(10.)))
                            .pb(px(2.))
                            .text_size(text::XS.size())
                            .weight_medium()
                            .text_color(palette.sidebar_muted_foreground.hsla())
                            .child(group.label())
                            .probe()
                            .into_any_element(),
                    );
                } else if group != Group::ALL[0] {
                    // On the rail a line stands for the heading.
                    list.push(
                        heading
                            .h(px(1.))
                            .mx(px(8.))
                            .my(px(4.))
                            .bg(palette.sidebar_border.hsla())
                            .probe()
                            .into_any_element(),
                    );
                }
                for section in Section::ALL.iter().copied().filter(|s| s.group() == group) {
                    if section == self.section {
                        // Where it stands among the list's children, headings counted.
                        current = list.len();
                    }
                    list.push(self.nav_item(section, rail, cx));
                }
            }
        }
        // The open section, or the chosen result, is brought into view clear of the fades.
        let reveal = std::mem::take(&mut self.nav_reveal)
            .then(|| scroll::keep_clear(&self.nav_scroll, current));
        div()
            .id("settings-nav")
            .probe()
            .control(gpui_kit::Role::TabList, "Settings sections", palette.ring.hsla())
            .key_context("SettingsNav")
            .track_focus(&self.nav_focus)
            .on_action(cx.listener(|this, _: &NavNext, _, cx| this.step_section(1, cx)))
            .on_action(cx.listener(|this, _: &NavPrevious, _, cx| this.step_section(-1, cx)))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(if rail { RAIL_WIDTH } else { NAV_WIDTH }))
            .h_full()
            .p(px(8.))
            .gap(px(8.))
            .bg(palette.sidebar.hsla())
            .border_r_1()
            .border_color(palette.sidebar_border.hsla())
            .rounded_l(px(self.corner))
            .child(if rail {
                icon_button("nav-search", IconName::Search, "Search settings")
                    .variant(Variant::GhostMuted)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.nav_open = true;
                        this.nav_reveal = true;
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div()
                    .id("settings-search")
                    .key_context("SettingsSearch")
                    .on_action(cx.listener(|this, _: &SearchNext, _, cx| this.move_hit(1, cx)))
                    .on_action(cx.listener(|this, _: &SearchPrevious, _, cx| this.move_hit(-1, cx)))
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .pl(px(8.))
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(palette.sidebar_border.hsla())
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(KitSize::Size(px(16.)))
                            .text_color(palette.icon_muted.hsla()),
                    )
                    .child(div().flex_1().min_w_0().field_menu(&self.query).child(Input::new(&self.query).aria_label("Search settings").appearance(false)))
                    .probe()
                    .into_any_element()
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("settings-sections")
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.nav_scroll)
                            .children(list)
                            .probe(),
                    )
                    .children(reveal)
                    // Where more sections lie above or below, the edge fades (flaw 61).
                    .child(scroll::edges(&self.nav_scroll, palette.sidebar.hsla(), px(0.))),
            )
            .into_any_element()
    }

    // --- controls -----------------------------------------------------------------------------

    fn button(&self, row: &str, spec: &ButtonSpec, cx: &mut Context<Self>) -> AnyElement {
        let (row, button) = (row.to_string(), spec.id.clone());
        Button::new(id(format!("btn:{row}.{button}")), spec.label.clone())
            .variant(look(spec.look))
            .size(button::Size::Sm)
            .disabled(spec.disabled)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.press(&row, Press::Button(button.clone()), window, cx)
            }))
            .into_any_element()
    }

    fn select_trigger(&self, row: &RowSpec, options: &[Opt], value: &str, placeholder: &str, stacked: bool, cx: &mut Context<Self>) -> AnyElement {
        let open = self.open_select.as_deref() == Some(row.id.as_str());
        let label = options
            .iter()
            .find(|o| o.value == value)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| if placeholder.is_empty() { "Choose".into() } else { placeholder.to_string() });
        let key = row.id.clone();
        div()
            .id(id(format!("select:{}", row.id)))
            .flex_shrink_0()
            // As wide as its choice (CP11.9; a column of buttons lines up on the right, the
            // control's side). Stacked under its label it keeps the column's width.
            .max_w(px(if stacked { 10_000. } else { 340. }))
            .when(stacked, |d| d.w_full())
            .child(
                Button::new(id(format!("trigger:{}", row.id)), label)
                    .icon(IconName::ChevronsUpDown)
                    .variant(Variant::Outline)
                    .size(button::Size::Sm)
                    .selected(open)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.listed_memory = this.model_memory.clone();
                        this.open_select = if this.open_select.as_deref() == Some(key.as_str()) {
                            None
                        } else {
                            Some(key.clone())
                        };
                        cx.notify();
                    })),
            )
            .probe()
            .into_any_element()
    }

    fn options_list(&self, row: &RowSpec, options: &[Opt], value: &str, palette: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hover = palette.accent.hsla();
        let ring = palette.ring.hsla();
        // A list inside the scrolling page: the wheel over it moves the list alone (`design::scroll`).
        let scroll = scroll::kept_handle(id(format!("options-scroll:{}", row.id)), window, cx);
        let list = div()
            .id(id(format!("options:{}", row.id)))
            .flex()
            .flex_col()
            .menu_box(menu::SMALL)
            .rounded(menu::SMALL.radius - px(1.))
            .max_h(px(238.))
            .scroll_area(&scroll)
            .text_color(palette.popover_foreground.hsla())
            .children(options.iter().enumerate().flat_map(|(at, option)| {
                let (key, pick) = (row.id.clone(), option.value.clone());
                let selected = option.value == value;
                // A list of models has headings between its parts (CP12.9).
                let before = at
                    .checked_sub(1)
                    .and_then(|at| options[at].model.as_ref())
                    .map(|m| m.heading.as_str());
                let heading = option
                    .model
                    .as_ref()
                    .filter(|m| Some(m.heading.as_str()) != before)
                    .map(|m| {
                        let heading = SharedString::from(m.heading.clone());
                        div()
                            .id(id(format!("heading:{}:{at}", row.id)))
                            .named(gpui_kit::Role::Label, heading.clone())
                            .flex()
                            .items_center()
                            .h(px(28.))
                            .flex_shrink_0()
                            .px(px(8.))
                            .text_size(text::XS.size())
                            .text_color(palette.muted_foreground.hsla())
                            .child(div().truncate().child(heading.clone()))
                            .probe_text(heading)
                            .into_any_element()
                    });
                let shown = option
                    .model
                    .as_ref()
                    .map_or_else(|| option.label.clone(), |m| m.title.clone());
                let tip = option
                    .model
                    .as_ref()
                    .and_then(|m| m.tip.clone())
                    .map(SharedString::from);
                let group: SharedString = format!("option:{}:{at}", row.id).into();
                let star = option.model.as_ref().map(|m| {
                    let (provider, model) = (m.provider.clone(), m.model.clone());
                    let starred = self.model_memory.is_favourite(&provider, &model);
                    let view = cx.entity();
                    let button = Button::icon_only(
                        id(format!("star:{}:{at}", row.id)),
                        if starred {
                            IconName::StarFill
                        } else {
                            IconName::Star
                        },
                    )
                    .tooltip(if starred {
                        "Remove from favourites"
                    } else {
                        "Add to favourites"
                    })
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        view.update(cx, |this, cx| {
                            this.toggle_favourite(&provider, &model, cx)
                        });
                    });
                    let button = match starred {
                        true => button.tint(palette.warning_foreground),
                        false => button,
                    };
                    // A star not given yet shows under the pointer.
                    div()
                        .flex_shrink_0()
                        .when(!starred, |d| {
                            d.invisible().group_hover(group.clone(), |s| s.visible())
                        })
                        .child(button)
                });
                let row_element = div()
                    .id(id(format!("option:{}:{at}", row.id)))
                    .control(gpui_kit::Role::MenuItem, option.label.clone(), ring)
                    .aria_selected(selected)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .menu_row(menu::SMALL)
                    .px(px(8.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(text::SM.size())
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.press(&key, Press::Pick(pick.clone()), window, cx)
                    }))
                    .child(div().w(px(16.)).child(if selected {
                        Icon::new(IconName::Check).with_size(KitSize::Size(px(14.))).into_any_element()
                    } else {
                        div().into_any_element()
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .weight_medium()
                            // A name that does not fit keeps its end (flaw 51).
                            .child(MiddleTruncate::new("name", shown)),
                    )
                    .group(group)
                    .when_some(tip, |d, tip| {
                        d.tip(move |window, cx| {
                            crate::design::tooltip::view(tip.clone(), None, window, cx)
                        })
                    })
                    .children(option.model.as_ref().and_then(|m| m.beside.clone()).map(|provider| {
                        div()
                            .flex_shrink_0()
                            .max_w(px(160.))
                            .truncate()
                            .text_size(text::XS.size())
                            .text_color(palette.muted_foreground.hsla())
                            .child(provider)
                    }))
                    .children(star)
                    .probe()
                    .into_any_element();
                heading.into_iter().chain([row_element])
            }))
            .probe();
        div()
            .relative()
            .mt(px(8.))
            // The border is this box's: a row that scrolls would be drawn over the list's own.
            .rounded(menu::SMALL.radius)
            .border_1()
            .border_color(palette.border.hsla())
            .bg(palette.popover.hsla())
            .child(list)
            .child(scroll::edges(
                &scroll,
                palette.popover.hsla(),
                menu::SMALL.radius - px(1.),
            ))
            .into_any_element()
    }

    fn control(&mut self, row: &RowSpec, stacked: bool, palette: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = row.id.clone();
        Some(match &row.control {
            Control::None => return None,
            Control::Toggle(on) => Switch::new(id(format!("switch:{}", row.id)))
                .checked(*on)
                .accessibility_label(row.title.clone())
                .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                    this.press(&key, Press::Toggle(*checked), window, cx)
                }))
                .into_any_element(),
            Control::Choice { options, value } => {
                let selected = value.clone();
                div()
                    .id(id(format!("choice:{}", row.id)))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(palette.border.hsla())
                    .children(options.iter().map(|option| {
                        let (key, pick) = (key.clone(), option.value.clone());
                        // The parts not chosen are muted, so the chosen one stands out by its
                        // text as well as its fill (flaw 33).
                        let part = if option.value == selected {
                            Variant::Ghost
                        } else {
                            Variant::GhostMuted
                        };
                        Button::new(id(format!("choice:{}:{}", row.id, option.value)), option.label.clone())
                            .variant(part)
                            .size(button::Size::Xs)
                            .selected(option.value == selected)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.press(&key, Press::Pick(pick.clone()), window, cx)
                            }))
                    }))
                    .probe()
                    .into_any_element()
            }
            Control::Select { options, value, placeholder } => {
                self.select_trigger(row, options, value, placeholder, stacked, cx)
            }
            Control::Field(spec) => {
                let state = self.field(&row.id, spec, window, cx);
                let dirty = self.is_dirty(&row.id, cx);
                let failed = matches!(self.rows.get(&row.id), Some(RowState::Failed(_)));
                if spec.kind == FieldKind::Multiline {
                    let lines = match &state {
                        FieldState::Lines(lines) => Some(lines.clone()),
                        FieldState::Line(_) => None,
                    };
                    return Some(
                        div()
                            .id(id(format!("field:{}", row.id)))
                            .w_full()
                            .child(
                                div()
                                    .id(id(format!("input:{}", row.id)))
                                    .w_full()
                                    .min_w_0()
                                    .rounded(radius::LG)
                                    .border_1()
                                    .border_color(if failed {
                                        palette.error.hsla()
                                    } else {
                                        palette.input.hsla()
                                    })
                                    .bg(palette.background.hsla())
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(text::XS.size())
                                    // A text editor: Tab indents by two spaces (SKILL.md's YAML),
                                    // Shift+Tab goes back to the control before, F6 to the next.
                                    .when_some(lines.clone(), |d, lines| {
                                        let editor = lines.clone();
                                        d.capture_action(move |_: &IndentInline, window, cx| {
                                            editor.update(cx, |e, cx| e.insert("  ", window, cx));
                                            cx.stop_propagation();
                                        })
                                        .capture_action(|_: &OutdentInline, window, cx| {
                                            window.focus_prev(cx);
                                            cx.stop_propagation();
                                        })
                                        .field_menu(&lines)
                                        .child(
                                            Textarea::new(&lines)
                                                .aria_label(field_name(row, spec))
                                                .appearance(false),
                                        )
                                    })
                                    .probe(),
                            )
                            .probe()
                            .into_any_element(),
                    );
                }
                let FieldState::Line(state) = state else {
                    return None;
                };
                let wide = !matches!(spec.kind, FieldKind::Number);
                let border = if failed {
                    palette.error.hsla()
                } else if dirty {
                    palette.ring.hsla()
                } else {
                    palette.input.hsla()
                };
                div()
                    .id(id(format!("field:{}", row.id)))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(stacked, |d| d.w_full())
                    .child(
                        field_box(id(format!("input:{}", row.id)), border, palette)
                            .flex_shrink_0()
                            .when(stacked, |d| d.flex_1().min_w_0())
                            .when(!stacked, |d| d.w(px(if wide { 300. } else { 140. })))
                            .child(
                                div()
                                    .id(id(format!("text-input:{}", row.id)))
                                    .flex_1()
                                    .min_w_0()
                                    .field_menu(&state)
                                    .child(Input::new(&state).aria_label(field_name(row, spec)).appearance(false))
                                    .probe(),
                            )
                            .probe(),
                    )
                    .when_some(spec.unit.clone(), |d, unit| {
                        // One width for every unit word, so that fields of a group start at one
                        // place (CP12.14, look 1).
                        let numbers = spec.kind == FieldKind::Number && !stacked;
                        let width = UNIT_WIDTH
                            * crate::design::tokens::scale::factor(
                                crate::design::tokens::scale::Kind::Ui,
                            );
                        d.child(
                            div()
                                .when(numbers, |d| d.w(px(width)).flex_shrink_0())
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(unit),
                        )
                    })
                    .when(spec.kind == FieldKind::Path, |d| {
                        let key = key.clone();
                        d.child(
                            Button::new(id(format!("browse:{}", row.id)), "Browse…")
                                .variant(Variant::Outline)
                                .size(button::Size::Sm)
                                .on_click(cx.listener(move |this, _, _, cx| this.browse(&key, cx))),
                        )
                    })
                    .probe()
                    .into_any_element()
            }
            Control::Buttons(buttons) => div()
                .id(id(format!("buttons:{}", row.id)))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .children(buttons.iter().map(|b| self.button(&row.id, b, cx)))
                .probe()
                .into_any_element(),
            Control::Text { text: value, mono } => {
                let family = cx.theme().mono_font_family.clone();
                let shown = div()
                    .id(id(format!("value:{}", row.id)))
                    .min_w_0()
                    .max_w(px(if stacked { 10_000. } else { 360. }))
                    .text_size(text::XS.size())
                    .text_color(palette.muted_foreground.hsla())
                    .when(*mono, |d| d.font_family(family));
                if *mono {
                    // A path keeps its end and loses its middle.
                    shown
                        .overflow_hidden()
                        .child(MiddleTruncate::new(id(format!("path:{}", row.id)), value.clone()).tail(16))
                        .probe()
                        .into_any_element()
                } else {
                    shown.child(value.clone()).probe_text(value.clone()).into_any_element()
                }
            }
            Control::SwitchAndButtons { on, buttons } => {
                let switch = Switch::new(id(format!("switch:{}", row.id)))
                    .checked(*on)
                    .accessibility_label(row.title.clone())
                    .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                        this.press(&key, Press::Toggle(*checked), window, cx)
                    }));
                div()
                    .id(id(format!("buttons:{}", row.id)))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .children(buttons.iter().map(|b| self.button(&row.id, b, cx)))
                    .child(switch)
                    .probe()
                    .into_any_element()
            }
            Control::Keys(chord) => div()
                .id(id(format!("keys:{}", row.id)))
                .child(KbdGroup::new(chord))
                .probe()
                .into_any_element(),
            Control::Stepper { value, min, max, unit } => {
                // Minus, the value, plus: a number the user nudges a pixel at a time (Zed's font
                // size settings do the same with a number field and its arrows).
                let step = |name: &'static str, icon: IconName, enabled: bool, cx: &mut Context<Self>| {
                    let key = key.clone();
                    let label = format!("{} {}", if name == "down" { "Smaller" } else { "Larger" }, row.title.to_lowercase());
                    icon_button(id(format!("step-{name}:{}", row.id)), icon, label)
                        .variant(Variant::Outline)
                        .size(button::Size::Sm)
                        .disabled(!enabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.press(&key, Press::Button(name.to_string()), window, cx)
                        }))
                };
                let shown = format!("{value} {unit}");
                div()
                    .id(id(format!("stepper:{}", row.id)))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(step("down", IconName::Minus, value > min, cx))
                    .child(
                        div()
                            .id(id(format!("step-value:{}", row.id)))
                            .min_w(px(48.))
                            .flex()
                            .justify_center()
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .child(shown.clone())
                            .probe_text(shown),
                    )
                    .child(step("up", IconName::Plus, value < max, cx))
                    .probe()
                    .into_any_element()
            }
        })
    }

    // --- blocks -------------------------------------------------------------------------------

    /// The text view of a markdown block, made once and given the new text when it changes.
    fn markdown_state(&mut self, key: &str, text: &str, cx: &mut Context<Self>) -> Entity<TextViewState> {
        if let Some((shown, state)) = self.markdown.get(key)
            && shown == text
        {
            return state.clone();
        }
        let state = cx.new(|cx| TextViewState::markdown(text, cx).selectable(true));
        self.markdown
            .insert(key.to_string(), (text.to_string(), state.clone()));
        state
    }

    fn block(&mut self, key: &str, block: &Block, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mono = cx.theme().mono_font_family.clone();
        let frame = div()
            .id(id(key.to_string()))
            .w_full()
            .min_w_0()
            .mt(px(8.));
        match block {
            Block::Text { text: value, mono: is_mono } => frame
                .text_size(text::XS.size())
                .line_height(px(18.))
                .when(*is_mono, |d| {
                    d.font_family(mono)
                        .p(px(8.))
                        .rounded(radius::MD)
                        .border_1()
                        .border_color(palette.border.fade(153).hsla())
                })
                .child(value.clone())
                .probe()
                .into_any_element(),
            Block::Markdown(source) => {
                let state = self.markdown_state(key, source, cx);
                frame
                    .overflow_hidden()
                    .text_size(text::SM.size())
                    .child(crate::thread::markdown::document(TextView::new(&state), cx))
                    .probe()
                    .into_any_element()
            }
            Block::Diff(diff) => frame
                .text_size(text::XS.size())
                .rounded(radius::MD)
                .border_1()
                .border_color(palette.border.fade(153).hsla())
                .overflow_hidden()
                .child(crate::thread::cards::diff_lines_wrapped(
                    id(format!("diff:{key}")).into(),
                    diff,
                    palette,
                    &mono,
                ))
                .probe()
                .into_any_element(),
            Block::Meter { used, limit } => {
                let part = if *limit == 0 {
                    0.
                } else {
                    (*used as f32 / *limit as f32).min(1.)
                };
                let color = if part >= 0.9 { palette.warning } else { palette.primary };
                frame
                    .h(px(4.))
                    .rounded_full()
                    // `muted` all but vanishes on a light card; the border tone reads as a track.
                    .bg(palette.border.hsla())
                    .overflow_hidden()
                    .child(
                        div()
                            .id(id(format!("fill:{key}")))
                            .h_full()
                            .w(gpui_kit::relative(part))
                            .bg(color.hsla())
                            .probe(),
                    )
                    .probe()
                    .into_any_element()
            }
            Block::Headline { value, caption } => frame
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .id(id(format!("figure:{key}")))
                        .text_size(text::XL4.size())
                        .line_height(text::XL4.line_height())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value.clone())
                        .probe_text(value.clone()),
                )
                .child(
                    div()
                        .id(id(format!("caption:{key}")))
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(caption.clone())
                        .probe(),
                )
                .probe()
                .into_any_element(),
            Block::Stats(stats) => frame
                .grid()
                .grid_cols(stat_columns(self.page_width(), stats.len()))
                .gap_x(px(STAT_GAP))
                .gap_y(px(16.))
                .py(px(4.))
                .children(stats.iter().enumerate().map(|(at, stat)| {
                    div()
                        .id(id(format!("stat:{key}:{at}")))
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(stat.label.clone()),
                        )
                        .child(
                            div()
                                .id(id(format!("value:{key}:{at}")))
                                .text_size(text::BASE.size())
                                .line_height(text::BASE.line_height())
                                .weight_medium()
                                .child(stat.value.clone())
                                .probe_text(stat.value.clone()),
                        )
                        .probe()
                }))
                .probe()
                .into_any_element(),
            Block::Table(table) => frame
                .child(self.table(table, palette))
                .probe()
                .into_any_element(),
            Block::Chart(chart) => frame
                .child(self.chart(chart, palette))
                .probe()
                .into_any_element(),
            Block::Note(note) => frame
                .text_size(text::XS.size())
                .line_height(px(18.))
                .text_color(palette.muted_foreground.hsla())
                .child(note.clone())
                .probe()
                .into_any_element(),
            Block::Message(lines) => frame
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .py(px(24.))
                .text_center()
                .text_color(palette.muted_foreground.hsla())
                .children(lines.iter().map(|line| div().max_w_full().child(line.clone())))
                .probe()
                .into_any_element(),
        }
    }

    /// A [`Table`]: the heading row, then a hairline above each row.
    /// The daily bars (CP12.13): a column a day, its bar anchored to the baseline with a gap to
    /// the next, the top of the scale named above, the first and last day below. The whole
    /// column answers the pointer, with the day's figures.
    fn chart(&self, chart: &Chart, palette: &Palette) -> AnyElement {
        const HEIGHT: f32 = 96.;
        let name = &chart.id;
        let caption = |element: &str, text: String| {
            div()
                .id(id(format!("{element}:{name}")))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(text.clone())
                .probe_text(text)
        };
        let bars = chart.bars.iter().enumerate().map(|(at, bar)| {
            let tip: gpui_kit::SharedString = bar.tip.clone().into();
            let (height, color) = if bar.unknown {
                (4., palette.muted_foreground.with_alpha(128))
            } else if bar.height == 0 {
                (0., palette.primary)
            } else {
                // A day with calls is seen however small beside the largest.
                ((f32::from(bar.height) * HEIGHT / 1000.).max(2.), palette.primary)
            };
            div()
                .id(id(format!("day:{name}:{at}")))
                .named(gpui_kit::Role::Label, bar.tip.clone())
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_end()
                .justify_center()
                .hover(|s| s.bg(palette.accent.hsla()))
                .tip(move |window, cx| crate::design::tooltip::view(tip.clone(), None, window, cx))
                .when(height > 0., |column| {
                    column.child(
                        div()
                            .id(id(format!("bar:{name}:{at}")))
                            .w_full()
                            .max_w(px(24.))
                            .h(px(height))
                            .rounded_t(px(3.))
                            .bg(color.hsla())
                            .probe(),
                    )
                })
                .probe()
        });
        div()
            .id(id(format!("chart:{name}")))
            .named(gpui_kit::Role::Group, chart.name.clone())
            .flex()
            .flex_col()
            .w_full()
            .gap(px(4.))
            .py(px(4.))
            .child(caption("chart-top", chart.top.clone()))
            .child(
                div()
                    .id(id(format!("plot:{name}")))
                    .flex()
                    .gap(px(2.))
                    .h(px(HEIGHT))
                    .border_b_1()
                    .border_color(palette.border.hsla())
                    .children(bars)
                    .probe(),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(caption("chart-first", chart.ends[0].clone()))
                    .child(caption("chart-last", chart.ends[1].clone())),
            )
            .probe()
            .into_any_element()
    }

    fn table(&self, table: &Table, palette: &Palette) -> AnyElement {
        const GAP: f32 = 12.;
        let name = &table.id;
        let right = |element: String, width: u16| {
            div()
                .id(id(element))
                .flex()
                .flex_col()
                .items_end()
                .flex_shrink_0()
                .w(px(f32::from(width)))
        };
        let head = div()
            .id(id(format!("thead:{name}")))
            .flex()
            .gap(px(GAP))
            .pb(px(6.))
            .text_size(text::XS.size())
            .text_color(palette.muted_foreground.hsla())
            .child(div().flex_1().min_w_0().child(table.name.clone()))
            .children(table.columns.iter().enumerate().map(|(column, (label, width))| {
                right(format!("th:{name}:{column}"), *width)
                    .child(label.clone())
                    .probe()
            }))
            .probe();
        let rows = table.rows.iter().enumerate().map(|(at, row)| {
            let bar = row.share.filter(|(part, whole)| *part > 0 && *whole > 0);
            div()
                .id(id(format!("tr:{name}:{at}")))
                .flex()
                .items_start()
                .gap(px(GAP))
                .py(px(8.))
                .border_t_1()
                .border_color(palette.border.fade(128).hsla())
                .child(
                    div()
                        .id(id(format!("name:{name}:{at}")))
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(div().w_full().child(row.name.clone()))
                        .when_some(bar, |d, (part, whole)| {
                            let part = (part as f64 / whole as f64).min(1.) as f32;
                            d.child(
                                div().w_full().max_w(px(192.)).h(px(2.)).child(
                                    div()
                                        .id(id(format!("share:{name}:{at}")))
                                        .h_full()
                                        // A trace for the smallest share, never a fixed stub: 1% and 5% are
                        // told apart (flaw 60).
                        .min_w(px(1.))
                                        .w(gpui_kit::relative(part))
                                        .rounded_full()
                                        .bg(palette.primary.hsla())
                                        .probe(),
                                ),
                            )
                        })
                        .probe(),
                )
                .children(row.cells.iter().zip(&table.columns).enumerate().map(
                    |(column, (cell, (_, width)))| {
                        right(format!("td:{name}:{at}:{column}"), *width)
                            .child(
                                div()
                                    .id(id(format!("cell:{name}:{at}:{column}")))
                                    .child(cell.text.clone())
                                    .probe_text(cell.text.clone()),
                            )
                            .when_some(cell.note.clone(), |d, note| {
                                d.child(
                                    div()
                                        .id(id(format!("cellnote:{name}:{at}:{column}")))
                                        .text_size(text::XXS2.size())
                                        .line_height(text::XXS2.line_height())
                                        .text_color(palette.muted_foreground.hsla())
                                        .child(note.clone())
                                        .probe_text(note),
                                )
                            })
                            .probe()
                    },
                ))
                .probe()
        });
        div()
            .id(id(format!("table:{name}")))
            .flex()
            .flex_col()
            .w_full()
            .child(head)
            .children(rows)
            .when(table.rows.is_empty(), |d| {
                d.child(
                    div()
                        .id(id(format!("table-empty:{name}")))
                        .py(px(24.))
                        .border_t_1()
                        .border_color(palette.border.fade(128).hsla())
                        .text_center()
                        .text_color(palette.muted_foreground.hsla())
                        .child(table.empty.clone())
                        .probe(),
                )
            })
            .probe()
            .into_any_element()
    }

    // --- rows and groups ----------------------------------------------------------------------

    pub(crate) fn row(&mut self, spec: &RowSpec, nested: bool, first: bool, stacked: bool, palette: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = self.rows.get(&spec.id).cloned();
        let targeted = self.target.as_deref() == Some(spec.id.as_str());
        let dirty = self.is_dirty(&spec.id, cx);
        // A multi-line editor takes the row's width.
        let stacked_control = stacked
            || matches!(&spec.control, Control::Field(f) if f.kind == FieldKind::Multiline);
        let control = self.control(spec, stacked_control, palette, window, cx);
        let blocks: Vec<AnyElement> = spec
            .blocks
            .iter()
            .enumerate()
            .map(|(at, block)| self.block(&format!("block:{}:{at}", spec.id), block, palette, cx))
            .collect();
        let open_options = match (&spec.control, self.open_select.as_deref() == Some(spec.id.as_str())) {
            (Control::Select { options, value, .. }, true) => Some(self.options_list(spec, options, value, palette, window, cx)),
            _ => None,
        };
        let status = status_of(state.as_ref(), palette)
            .or_else(|| dirty.then(|| ("Unsaved. Enter saves, Esc undoes.".to_string(), palette.muted_foreground)));
        let children: Vec<AnyElement> = spec
            .children
            .iter()
            .enumerate()
            .map(|(at, child)| self.row(child, true, at == 0, stacked, palette, window, cx))
            .collect();
        let rid = spec.id.clone();
        // An Athena or Usage page's row of buttons or blocks only (an editor, a table): no empty
        // title line above it.
        let bare = self.section.reads_own_data()
            && spec.title.is_empty()
            && spec.badges.is_empty()
            && spec.description.is_empty()
            && spec.note.is_none()
            && status.is_none();
        div()
            .id(id(format!("row:{}", spec.id)))
            .flex()
            .flex_col()
            .px(px(16.))
            .py(px(crate::design::tokens::scale::space(12.)))
            .when(!first || nested, |d| d.border_t_1().border_color(palette.border.fade(128).hsla()))
            .when(nested, |d| d.bg(palette.muted.fade(51).hsla()))
            .when(targeted, |d| d.border_1().border_color(palette.ring.hsla()))
            .child(
                div()
                    .id(id(format!("main:{}", spec.id)))
                    .flex()
                    .gap(px(if stacked_control { 12. } else { 32. }))
                    .when(stacked_control, |d| d.flex_col())
                    .when(!stacked_control, |d| d.items_center())
                    .when(!bare, |d| d.child(
                        div()
                            .id(id(format!("text:{}", spec.id)))
                            .flex()
                            .flex_col()
                            .when(!stacked_control, |d| d.flex_1())
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.))
                                    .min_h(px(20.))
                                    .when(!spec.title.is_empty(), |d| {
                                        let title = div()
                                            .id(id(format!("label:{}", spec.id)))
                                            .min_w_0()
                                            .text_size(text::SM.size())
                                            .line_height(text::SM.line_height())
                                            .child(spec.title.clone());
                                        // A memory of several lines is its own title, whole: said
                                        // once (flaw 59).
                                        d.child(match spec.wraps {
                                            true => title.w_full().probe(),
                                            false => title.truncate().weight_medium().probe_text(spec.title.clone()),
                                        })
                                    })
                                    .children(spec.badges.iter().enumerate().map(|(at, (label, tone))| {
                                        Badge::new(id(format!("badge:{}:{at}", spec.id)), label.clone()).variant(match tone {
                                            Tone::Neutral => BadgeVariant::Secondary,
                                            Tone::Good => BadgeVariant::Success,
                                            Tone::Warn => BadgeVariant::Warning,
                                        })
                                    })),
                            )
                            .when(!spec.description.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id(id(format!("desc:{}", spec.id)))
                                        .max_w(px(672.))
                                        .text_size(text::XS.size())
                                        .line_height(small_line())
                                        .text_color(palette.muted_foreground.hsla())
                                        .child(spec.description.clone())
                                        .when_some(spec.description_tip.clone(), |d, tip| {
                                            d.tip(move |window, cx| {
                                                crate::design::tooltip::view(tip.clone().into(), None, window, cx)
                                            })
                                        })
                                        .probe_text(spec.description.clone()),
                                )
                            })
                            .when_some(spec.note.clone(), |d, note| {
                                d.child(
                                    div()
                                        .id(id(format!("note:{}", spec.id)))
                                        .max_w(px(672.))
                                        .text_size(text::XS.size())
                                        .line_height(small_line())
                                        .text_color(palette.muted_foreground.hsla())
                                        .child(note)
                                        .when_some(spec.note_tip.clone(), |d, tip| {
                                            d.tip(move |window, cx| {
                                                crate::design::tooltip::view(tip.clone().into(), None, window, cx)
                                            })
                                        })
                                        .probe(),
                                )
                            })
                            .when_some(status, |d, (message, color)| {
                                d.child(
                                    div()
                                        .id(id(format!("status:{}", spec.id)))
                                        .max_w(px(672.))
                                        .text_size(text::XS.size())
                                        .line_height(small_line())
                                        .text_color(color.hsla())
                                        .child(message)
                                        .probe(),
                                )
                            })
                            .probe(),
                    ))
                    .when_some(control, |d, control| {
                        d.child(
                            div()
                                .id(id(format!("control:{rid}")))
                                .flex()
                                .items_center()
                                .when(!stacked_control, |d| d.flex_shrink_0().justify_end())
                                .when(stacked_control, |d| d.w_full())
                                .child(control)
                                .probe(),
                        )
                    })
                    .probe(),
            )
            .when_some(open_options, |d, list| d.child(list))
            .children(blocks)
            // The rows under this one (a form, a skill's changes) stand as far from its own lines
            // as the card's edge does: they touched them (flaw 23).
            .when(!spec.children.is_empty() && !bare, |d| {
                d.child(div().h(px(crate::design::tokens::scale::space(12.))).flex_shrink_0())
            })
            .children(children)
            .probe()
            .into_any_element()
    }

    fn group(&mut self, spec: &GroupSpec, stacked: bool, palette: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // A group without a title continues the one above.
        let rows: Vec<AnyElement> = spec
            .rows
            .iter()
            .enumerate()
            .map(|(at, row)| self.row(row, false, at == 0, stacked, palette, window, cx))
            .collect();
        let action = spec.action.as_ref().map(|a| {
            let target = format!("group:{}", spec.id);
            self.button(&target, a, cx)
        });
        // The heading, the explanation and the card stand on the page title's left edge.
        let heading = (!spec.title.is_empty() || action.is_some()).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .min_h(px(28.))
                .child(
                    div()
                        .id(id(format!("title:{}", spec.id)))
                        .min_w_0()
                        .text_size(text::BASE.size())
                        .line_height(text::BASE.line_height())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(spec.title.clone())
                        .probe(),
                )
                .children(action)
        });
        // What the group is about is a line of text, not a row without a control (flaw 58).
        let about = spec.about.as_ref().map(|about| {
            let status = status_of(self.rows.get(&about.id), palette);
            div()
                .id(id(format!("about:{}", about.id)))
                .flex()
                .flex_col()
                .gap(px(4.))
                .max_w(px(672.))
                .text_size(text::XS.size())
                .line_height(px(18.))
                .text_color(palette.muted_foreground.hsla())
                .child(about.text.clone())
                .when_some(status, |d, (message, color)| {
                    d.child(
                        div()
                            .id(id(format!("status:{}", about.id)))
                            .text_color(color.hsla())
                            .child(message)
                            .probe(),
                    )
                })
                .probe()
        });
        // A group that only explains has no card.
        let card = !rows.is_empty() || spec.empty.is_some();
        let head = (heading.is_some() || about.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(heading)
                .children(about)
        });
        div()
            .id(id(format!("group:{}", spec.id)))
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(head)
            .when(card, |d| d.child(
                div()
                    .id(id(format!("card:{}", spec.id)))
                    .flex()
                    .flex_col()
                    .rounded(radius::XL)
                    .border_1()
                    .border_color(palette.border.fade(153).hsla())
                    .bg(palette.card.fade(102).hsla())
                    .overflow_hidden()
                    .when(rows.is_empty(), |d| {
                        d.child(
                            div()
                                .id(id(format!("empty:{}", spec.id)))
                                .px(px(16.))
                                .py(px(16.))
                                .text_size(text::SM.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(spec.empty.clone().unwrap_or_else(|| "Nothing here.".into()))
                                .probe(),
                        )
                    })
                    .children(rows)
                    .probe(),
            ))
            .probe()
            .into_any_element()
    }

    fn confirm_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let confirm = self.confirm.as_ref()?;
        let (cancel, accept, scrim) = (cx.entity(), cx.entity(), cx.entity());
        let question = Confirm::new("confirm", confirm.title.clone(), confirm.accept.clone())
            .line(confirm.detail.clone())
            .destructive(confirm.danger)
            .on_cancel(move |_, cx| cancel.update(cx, |this, cx| this.cancel_confirm(cx)))
            .on_accept(move |_, cx| accept.update(cx, |this, cx| this.accept_confirm(cx)));
        let layer = crate::design::confirm::dialog(
            question,
            palette.background.with_alpha(163).hsla(),
            &self.modal.handle,
            move |_, cx| scrim.update(cx, |this, cx| this.cancel_confirm(cx)),
            cx,
        );
        Some(layer.rounded(px(self.corner)).probe().into_any_element())
    }

    /// The close button at the panel's top right (t3code's `AppRouteModalClose`), beside the
    /// page's title, above the part that scrolls.
    fn close_button(&self, cx: &mut Context<Self>) -> AnyElement {
        // Level with the page title (t3code puts the button in the page's header row), at every
        // text size: the title's line is centred on the button's (CP8.9 review; it sat 12 px
        // above at 100 % and 17 px at 140 %).
        let top = PAGE_PAD + ((text::XL.line_height().as_f32() - control::SM.as_f32()) / 2.).max(0.);
        div()
            .id("settings-close-slot")
            .absolute()
            .top(px(top))
            .right(px(12.))
            .child(
                icon_button("settings-close", IconName::Close, "Close (Esc)")
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Sm)
                    .on_click(cx.listener(|this, _, _, cx| this.request_close(cx))),
            )
            .into_any_element()
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let stacked = self.stacked();
        let pad = ((self.page_width() - PAGE_MAX) / 2.).max(PAGE_PAD);
        if matches!(self.section, Section::Models | Section::General) {
            self.load_models(cx);
        }
        let section = self.section;
        // The pages that read their own data, until it is there (or when it failed).
        let athena_waiting = section.reads_own_data().then(|| {
            let h = &self.athena;
            let state = match section {
                Section::Memory => h.memory.as_ref().map(|r| r.as_ref().err().cloned()),
                Section::Skills if h.open_skill.is_some() => Some(None),
                Section::Skills => h.skills.as_ref().map(|r| r.as_ref().err().cloned()),
                Section::Staging => h.staged.as_ref().map(|r| r.as_ref().err().cloned()),
                Section::Agents => h.agents.as_ref().map(|r| r.as_ref().err().cloned()),
                Section::Usage => self.usage.waiting(),
                _ => h.learned.as_ref().map(|r| r.as_ref().err().cloned()),
            };
            state
        });
        let mut body: Vec<AnyElement> = Vec::new();
        let mut scroll_to = None;
        let ready = !matches!(athena_waiting, Some(None));
        {
            let load = match &athena_waiting {
                Some(None) => Load::Loading,
                Some(Some(Some(why))) => Load::Failed(why.clone()),
                Some(Some(None)) => Load::Ready,
                None => self.load.clone(),
            };
            // The Usage page says both in muted text in the middle (t3code's usage page).
            let usage = section == Section::Usage;
            match load {
                Load::Loading => body.push(
                    div()
                        .id("loading")
                        .when(usage, |d| d.w_full().py(px(48.)).text_center())
                        .text_size(text::SM.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(if section.reads_own_data() { "Loading…" } else { "Loading the settings…" })
                        .probe()
                        .into_any_element(),
                ),
                Load::Failed(why) if usage => body.push(
                    div()
                        .id("load-failed")
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .w_full()
                        .py(px(48.))
                        .text_center()
                        .text_color(palette.muted_foreground.hsla())
                        .child("Usage could not be read.")
                        .child(div().max_w_full().child(why))
                        .child(
                            Button::new("usage-retry", "Try again")
                                .variant(Variant::Outline)
                                .size(button::Size::Sm)
                                .on_click(cx.listener(|this, _, _, cx| this.load_usage(cx))),
                        )
                        .probe()
                        .into_any_element(),
                ),
                Load::Failed(why) => body.push(
                    EmptyState::new("load-failed", if section.reads_own_data() { "This page could not be read" } else { "The settings could not be read" })
                        .icon(IconName::CircleAlert)
                        .description(why)
                        .child(
                            Button::new("page-retry", "Try again")
                                .variant(Variant::Outline)
                                .size(button::Size::Sm)
                                .on_click(cx.listener(|this, _, _, cx| this.retry_page(cx))),
                        )
                        .into_any_element(),
                ),
                Load::Ready => {
                    let groups = self.groups(section, cx);
                    if let Some(target) = self.target.clone() {
                        scroll_to = groups.iter().position(|g| {
                            g.about.as_ref().is_some_and(|a| a.id == target)
                                || g.all_rows().iter().any(|r| r.id == target)
                        });
                    }
                    for group in &groups {
                        body.push(self.group(group, stacked, &palette, window, cx));
                    }
                }
            }
        }
        if self.pin_end {
            self.scroll.scroll_to_bottom();
        }
        // A link's scroll waits until the page's data is there.
        if ready && self.scroll_to.take().is_some() {
            match scroll_to {
                Some(at) => self.scroll.scroll_to_item(at),
                None => self.scroll.set_offset(gpui_kit::Point::default()),
            }
        }
        // Above the part that scrolls (flaw 54): the title stays, and nothing passes under the
        // close button.
        let header = div()
            .id("page-header")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .min_h(control::SM)
            .mt(px(PAGE_PAD))
            .mb(px(8.))
            .px(px(pad))
            // Room for the close button, which stands at the panel's top right.
            .pr(px(pad.max(48.)))
            .child(
                div()
                    .id("page-title")
                    .text_size(text::XL.size())
                    .line_height(text::XL.line_height())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(section.label())
                    .probe(),
            )
            .when(section == Section::Usage, |d| {
                d.child(div().flex_1()).child(
                    icon_button("usage-refresh", IconName::RefreshCw, "Refresh")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Sm)
                        .on_click(cx.listener(|this, _, _, cx| this.load_usage(cx))),
                )
            })
            .probe();
        let scroller = div()
            .id("settings-page")
            .flex()
            .flex_col()
            .gap(px(32.))
            .flex_1()
            .min_h_0()
            .pt(px(PAGE_PAD))
            .pb(px(PAGE_PAD))
            .px(px(pad))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(body)
            .probe();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(scroller)
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_pending(window, cx);
        let palette = cx.design_theme().palette;
        if self.welcome {
            let page = self.welcome_page(window, cx);
            self.modal
            .sync(self.confirm.is_some(), &self.focus, window, cx);
            let confirm = self.confirm_card(&palette, cx);
            return div()
                .id("settings")
                .key_context("Settings")
                .track_focus(&self.focus)
                .on_action(
                    cx.listener(|this, _: &CloseSettings, window, cx| this.escape(window, cx)),
                )
                .relative()
                .size_full()
                .overflow_hidden()
                .bg(palette.background.hsla())
                .text_color(palette.foreground.hsla())
                .text_size(text::SM.size())
                .line_height(text::SM.line_height())
                .child(page)
                .children(confirm)
                .probe()
                .into_any_element();
        }
        let compact = self.width < COMPACT_BELOW;
        // Narrow, the opened navigation lies over the page. It comes after the page in the tree:
        // GPUI paints children in order, so before it the page would paint over the pane. A spacer
        // holds the rail's place meanwhile, so the page does not move.
        let mut overlay = None;
        let nav = if compact && !self.nav_open {
            self.nav(true, cx)
        } else if compact {
            overlay = Some(
                div()
                    .id("nav-overlay")
                    .absolute()
                    .left_0()
                    .top_0()
                    .h_full()
                    .occlude()
                    .child(self.nav(false, cx))
                    .probe(),
            );
            div().w(px(RAIL_WIDTH)).flex_shrink_0().into_any_element()
        } else {
            self.nav(false, cx)
        };
        let page = self.page(window, cx);
        self.modal.sync(
            self.confirm.is_some() || self.import.is_some(),
            &self.focus,
            window,
            cx,
        );
        let import = self.import_card(cx);
        let confirm = self.confirm_card(&palette, cx);
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let query = this.query.clone();
                query.update(cx, |q, cx| q.focus(window, cx));
            }))
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .rounded(px(self.corner))
            .bg(palette.background.hsla())
            .text_color(palette.foreground.hsla())
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .child(nav)
            .child(page)
            .children(overlay)
            .child(self.close_button(cx))
            .children(import)
            .children(confirm)
            .probe()
            .into_any_element()
    }
}

#[allow(dead_code)]
fn unused(_: &App) {}
