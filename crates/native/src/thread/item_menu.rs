//! The list a details card's row opens when it stands for several things (v0.5.16): the thread's
//! skills, its subagents and the agent's to-do list (CP12.12: its steps open nothing, they wrap
//! and are marked by their state, [`super::todo`]). The row is a split row like the branch's and the Python environment's
//! ([`super::selector`]); this is the box under it, in their look: rows of an icon, a name and a
//! smaller line, the pointer or the arrow keys lighting one, a click or `Enter` opening it in the
//! right panel, `Escape` or a press outside closing the list.
//!
//! **A new row of the card with things under it uses this** (user, 2026-12-26): a kind in
//! [`Items`] with its [`Item`]s, never a part that unfolds inside the card. A list that searches,
//! edits or adds has a menu of its own (`branch_menu.rs`, `python_menu.rs`).
//!
//! The list reads the thread model on each draw, so it follows what arrives while it is open. The
//! lit row is kept by what it opens, not by its place: a subagent that starts does not put another
//! one under `Enter`.
//!
//! t3code: none for the box (the look of the composer's menus, [`crate::design::menu`]); what the
//! subagents' rows say follows `chat/ThreadRelationshipsControl.tsx`.

use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    Action, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use athena_tools::TodoStatus;

use super::model::ThreadModel;
use super::subagent_row::{Look, elapsed};
use super::{OpenSkillInPanel, OpenSubagent, selector, todo};
use crate::design::{
    Button, Palette,
    a11y::AccessibleExt as _,
    button, icons, menu,
    scroll::ScrollAreaExt as _,
    tokens::text,
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// The list's box: a little wider than the card, as the branch list is.
pub const WIDTH: f32 = 320.;
/// The most its rows take before they scroll (the branch list's).
const LIST_HEIGHT: f32 = 320.;
/// The key context of the list.
pub const CONTEXT: &str = "ItemMenu";

gpui_kit::actions!(item_menu, [NextItem, PreviousItem, OpenItem]);

/// The list's keys.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", NextItem, Some(CONTEXT)),
        KeyBinding::new("up", PreviousItem, Some(CONTEXT)),
        KeyBinding::new("enter", OpenItem, Some(CONTEXT)),
    ]);
}

/// What a list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Items {
    /// The skills the thread's model has ([`ThreadModel::skills`]).
    Skills,
    /// The thread's subagents: those that run or wait, then the ended ones, newest first.
    Subagents,
    /// The steps of the agent's to-do list ([`ThreadModel::todos`]), in its order.
    Todos,
}

/// What a row opens in the right panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Skill(String),
    Subagent(OpenSubagent),
    /// A step of the to-do list, by its id: nothing to open.
    Step(String),
}

/// One row.
#[derive(Clone, Debug)]
pub struct Item {
    pub opens: Opens,
    pub name: SharedString,
    /// The smaller line: how a skill came in; how a subagent stands and its time.
    pub meta: SharedString,
    /// How a subagent stands.
    look: Option<Look>,
    /// A step's state, and how many steps it is under.
    step: Option<(TodoStatus, usize)>,
}

impl Item {
    /// Whether it is a subagent that runs or waits.
    pub fn active(&self) -> bool {
        self.look.is_some_and(Look::active)
    }

    /// Whether it is a subagent that waits for the user.
    pub fn waits(&self) -> bool {
        self.look == Some(Look::Waiting)
    }

    /// What a screen reader says of the row.
    fn spoken(&self) -> String {
        if let Some((status, _)) = self.step {
            return format!("{}: {}", todo::state_word(status), self.name);
        }
        match self.look {
            None => format!("Open the skill {}, loaded {}", self.name, self.meta),
            Some(look) => format!("Open the subagent {}, {}", self.name, look.word()),
        }
    }
}

impl Items {
    /// The rows, as the thread is now.
    pub fn of(self, thread: &ThreadModel) -> Vec<Item> {
        match self {
            Items::Skills => thread
                .skills()
                .iter()
                .map(|skill| {
                    let ways: Vec<_> = skill.by.iter().map(|by| by.words()).collect();
                    Item {
                        opens: Opens::Skill(skill.name.clone()),
                        name: skill.name.clone().into(),
                        meta: ways
                            .join(", ")
                            .replace("by you, by the agent", "by you and the agent")
                            .into(),
                        look: None,
                        step: None,
                    }
                })
                .collect(),
            Items::Subagents => {
                let now_ms = thread.now_ms();
                let mut items: Vec<Item> = thread
                    .subagents()
                    .newest()
                    .map(|(id, call, child)| {
                        let look = Look::of(&child.task, thread.child_asks(id));
                        let meta = match elapsed(&child.task, now_ms) {
                            Some(time) => format!("{} \u{b7} {time}", look.word()),
                            None => look.word().to_string(),
                        };
                        Item {
                            opens: Opens::Subagent(OpenSubagent {
                                call: call.call.clone(),
                                index: id.task,
                                delegation: Some(id.call),
                            }),
                            name: child.task.name().to_string().into(),
                            meta: meta.into(),
                            look: Some(look),
                            step: None,
                        }
                    })
                    .collect();
                // Stable: each part stays newest first.
                items.sort_by_key(|item| !item.active());
                items
            }
            Items::Todos => {
                let steps = thread.todos();
                steps
                    .iter()
                    .map(|step| Item {
                        opens: Opens::Step(step.id.clone()),
                        name: step.content.trim().to_string().into(),
                        meta: SharedString::default(),
                        look: None,
                        step: Some((step.status, todo::depth(steps, step))),
                    })
                    .collect()
            }
        }
    }

    /// The ids of the box, its list, and a row and its two lines.
    fn ids(self) -> [&'static str; 5] {
        match self {
            Items::Skills => [
                "details-skills-menu",
                "details-skills-list",
                "details-skill",
                "details-skill-name",
                "details-skill-meta",
            ],
            Items::Subagents => [
                "details-subagents-menu",
                "details-subagents-list",
                "details-subagent",
                "details-subagent-name",
                "details-subagent-meta",
            ],
            Items::Todos => [
                "details-todos-menu",
                "details-todos-list",
                "details-todo",
                "details-todo-name",
                "details-todo-meta",
            ],
        }
    }
}

/// What the card does for the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemMenuEvent {
    /// A row was opened: the list closes.
    Opened,
    /// "Show in right panel": the panel's own list of the subagents.
    ListSubagents,
}

impl EventEmitter<ItemMenuEvent> for ItemMenu {}

/// The open list.
pub struct ItemMenu {
    thread: Entity<ThreadModel>,
    items: Items,
    /// What the lit row opens; the first row until the pointer or a key chose one.
    lit: Option<Opens>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// The list took the keyboard (once, at the first frame).
    focused: bool,
}

impl ItemMenu {
    pub fn new(thread: Entity<ThreadModel>, items: Items, cx: &mut Context<Self>) -> Self {
        Self {
            thread,
            items,
            lit: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            focused: false,
        }
    }

    pub fn items(&self) -> Items {
        self.items
    }

    /// The row that is lit among `rows`.
    fn lit_row(&self, rows: &[Item]) -> usize {
        rows.iter()
            .position(|row| Some(&row.opens) == self.lit.as_ref())
            .unwrap_or(0)
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.items.of(self.thread.read(cx));
        if rows.is_empty() {
            return;
        }
        let count = rows.len() as isize;
        let at = (self.lit_row(&rows) as isize + by).rem_euclid(count) as usize;
        self.lit = Some(rows[at].opens.clone());
        // The heading over the ended subagents is a child of the list too.
        self.scroll.scroll_to_item(at + usize::from(heads(&rows, at)));
        cx.notify();
    }

    /// `Enter`: the lit row, unless the keyboard is on a control of the list, which takes the key.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            cx.propagate();
            return;
        }
        let rows = self.items.of(self.thread.read(cx));
        if let Some(row) = rows.get(self.lit_row(&rows)) {
            self.open(&row.opens, window, cx);
        }
    }

    fn open(&mut self, opens: &Opens, window: &mut Window, cx: &mut Context<Self>) {
        let action: Box<dyn Action> = match opens {
            Opens::Skill(name) => Box::new(OpenSkillInPanel { name: name.clone() }),
            Opens::Subagent(open) => Box::new(open.clone()),
            Opens::Step(_) => return,
        };
        window.dispatch_action(action, cx);
        cx.emit(ItemMenuEvent::Opened);
    }

    /// A step of the to-do list: its mark and its words, whole.
    fn step_row(&self, ix: usize, item: &Item, status: TodoStatus, depth: usize, palette: &Palette) -> AnyElement {
        let [_, _, id, name_id, _] = self.items.ids();
        let quiet = status == TodoStatus::Cancelled;
        div()
            .id((id, ix))
            .named(gpui_kit::Role::ListItem, item.spoken())
            .flex()
            .flex_shrink_0()
            .items_start()
            .gap(px(8.))
            .w_full()
            .min_w_0()
            .px(px(8.))
            .pl(px(8. + 16. * depth as f32))
            .py(px(3.))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .child(todo::mark(status, palette))
            .child(
                div()
                    .id((name_id, ix))
                    .flex_1()
                    .min_w_0()
                    .when(status == TodoStatus::InProgress, |d| d.weight_medium())
                    .when(quiet, |d| {
                        d.line_through()
                            .text_color(palette.muted_foreground.hsla())
                    })
                    .child(item.name.clone())
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    fn row(&self, ix: usize, item: &Item, lit: bool, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if let Some((status, depth)) = item.step {
            return self.step_row(ix, item, status, depth, palette);
        }
        let [_, _, id, name_id, meta_id] = self.items.ids();
        let muted = palette.muted_foreground.hsla();
        let fill = palette.accent.hsla();
        let meta_ink = match item.look {
            Some(Look::Waiting) => palette.warning_foreground.hsla(),
            Some(Look::Failed) => palette.destructive_foreground.hsla(),
            _ => muted,
        };
        let ground = if lit {
            palette.accent.over(palette.panel_surface.over(palette.background))
        } else {
            palette.panel_surface.over(palette.background)
        };
        let glyph = match item.look {
            None => icons::icon(IconName::BookOpen)
                .with_size(KitSize::Size(px(14.)))
                .into_any_element(),
            Some(look) => robot(look.dot(palette), ground.hsla()),
        };
        let (over, open) = (item.opens.clone(), item.opens.clone());
        div()
            .id((id, ix))
            .control(gpui_kit::Role::Button, item.spoken(), palette.ring.hsla())
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_w_0()
            .px(px(8.))
            .py(px(4.))
            .rounded(menu::LIST.row_radius())
            .cursor_pointer()
            .when(lit, move |d| d.bg(fill))
            .on_hover(cx.listener(move |this, over_row: &bool, _, cx| {
                if *over_row {
                    this.lit = Some(over.clone());
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.open(&open, window, cx)))
            .child(div().flex_shrink_0().text_color(muted).child(glyph))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id((name_id, ix))
                            .min_w_0()
                            .truncate()
                            .weight_medium()
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .child(item.name.clone())
                            .probe_text(item.name.clone()),
                    )
                    .child(
                        div()
                            .id((meta_id, ix))
                            .min_w_0()
                            .truncate()
                            .text_size(text::XS.size())
                            .line_height(text::XS.line_height())
                            .text_color(meta_ink)
                            .child(item.meta.clone())
                            .probe_text(item.meta.clone()),
                    ),
            )
            .probe()
            .into_any_element()
    }
}

/// Whether the heading "Previous subagents" stands somewhere before row `ix`'s end: there is one
/// when some run and some have ended, over the first ended one.
fn heads(rows: &[Item], ix: usize) -> bool {
    rows.first().is_some_and(Item::active) && rows[ix].look.is_some() && !rows[ix].active()
}

/// The robot with the dot of how the subagent stands, cut out of the glyph by a ring of `ground`.
fn robot(dot: Hsla, ground: Hsla) -> AnyElement {
    div()
        .relative()
        .child(icons::icon(IconName::Bot).with_size(KitSize::Size(px(16.))))
        .child(
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-2.))
                .p(px(1.))
                .rounded_full()
                .bg(ground)
                .child(div().size(px(6.)).rounded_full().bg(dot)),
        )
        .into_any_element()
}

impl Render for ItemMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            self.focus.focus(window, cx);
        }
        let palette = cx.design_theme().palette;
        let items = self.items.of(self.thread.read(cx));
        let lit = self.lit_row(&items);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, item) in items.iter().enumerate() {
            if heads(&items, ix) && items[ix - 1].active() {
                rows.push(
                    div()
                        .id("details-previous")
                        .flex_shrink_0()
                        .px(px(8.))
                        .pt(px(8.))
                        .pb(px(4.))
                        .text_size(text::XS.size())
                        .line_height(text::XS.line_height())
                        .text_color(palette.muted_foreground.hsla())
                        .child("Previous subagents")
                        .probe_text("Previous subagents")
                        .into_any_element(),
                );
            }
            rows.push(self.row(ix, item, ix == lit, &palette, cx));
        }
        let [id, list, ..] = self.items.ids();
        // The panel has a list of the subagents, and none of the skills.
        let footer = (self.items == Items::Subagents).then(|| {
            div()
                .flex()
                .justify_end()
                .px(px(8.))
                .py(px(6.))
                .border_t_1()
                .border_color(palette.border.hsla())
                .child(
                    Button::new("details-subagents-panel", "Show in right panel")
                        .variant(button::Variant::Outline)
                        .size(button::Size::Xs)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ItemMenuEvent::ListSubagents))),
                )
        });
        selector::panel(id, WIDTH, &palette)
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &NextItem, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousItem, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &OpenItem, window, cx| this.enter(window, cx)))
            .child(
                selector::list_inset(div().id(list))
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .scroll_area(&self.scroll)
                    .children(rows)
                    .probe(),
            )
            .children(footer)
            .probe()
    }
}
