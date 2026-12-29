//! The panel that lets the user choose what subagents run on, before any of them starts (Phase 11,
//! CP11.23): one row for each subagent of a `delegate_task` call with its goal, a model menu (the
//! composer's own picker, every configured provider) and an effort menu. The rows come filled in
//! with the agent's choice, else the default, so Start (Enter) accepts them; Don't start (Esc)
//! tells the agent that the user declined.
//!
//! It is one of the composer's drawers ([`super::panel`]): the same place, header, key guard and
//! queue as an approval or a question. The state (what each row runs on, the row the user is at)
//! is in [`super::ask::Nav`], which also reads the keys; this module draws it and drives the two
//! menus. The row the user is at (the last one changed, clicked, or reached with the arrows) is
//! lit when there are several: "Use for all" gives its model and effort to the others.
//!
//! The menus open over the panel, drawn last and kept inside the window: the panel's list scrolls
//! and would cut them.
//!
//! t3code: none for the panel (its subagents run on the thread's model). The drawer is
//! `components/chat/ComposerBanner.tsx`'s and the menus are `ProviderModelPicker.tsx`'s, as cited
//! in [`super::panel`] and [`super::view`].

use crate::design::tokens::TextWeight as _;
use athena_core::{ModelPick, ModelTask};
use gpui_kit::{
    Anchor, AnyElement, ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, MouseDownEvent, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, anchored,
    assets::IconName,
    canvas,
    component::{Sizable as _, Size as KitSize},
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};

use super::ask::{Answer, Cell, Request, one_line, visible};
use super::data::{EFFORTS, effort_label, short_model};
use super::panel::BODY_MAX;
use super::view::{ComposerView, Menu};
use crate::design::a11y::{AccessibleExt as _, ring};
use crate::design::{
    Button,
    button::{Size, Variant},
    icons::icon,
    menu,
    tokens::{Palette, radius, text},
};
use crate::design::middle_truncate::ModelName;
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;

/// The widest a row's model button gets; a longer name is cut.
const MODEL_MAX: f32 = 260.;
/// The least room for a goal beside the two menus: with less, they go under it.
const GOAL_MIN: f32 = 200.;
/// Between a row's button and its menu above it.
pub(super) const MENU_GAP: f32 = 4.;
/// Between a menu and the window's edge.
pub(super) const MENU_MARGIN: f32 = 8.;
/// The room at the sides of a menu button's text.
const CELL_PAD: f32 = 8.;
/// The width of a row's number.
const NUMBER: f32 = 8.;
/// The effort menu's width.
const EFFORT_WIDTH: f32 = 180.;
/// The most of a goal its row holds (the row shows one line, its tooltip the rest).
const GOAL_CHARS: usize = 400;
/// An agent's name in a row: its characters, and the most room it takes.
const AGENT_CHARS: usize = 40;
const AGENT_MAX: f32 = 120.;
/// The effort menu's first row: no effort is sent, the provider's own default.
pub const NO_EFFORT: &str = "Model default";

/// The menu of `cell` in `row`.
pub(super) fn menu_of(row: usize, cell: Cell) -> Menu {
    match cell {
        Cell::Model => Menu::ChildModel(row),
        Cell::Effort => Menu::ChildEffort(row),
    }
}

/// The effort menu's row of a pick: 0 for the model's default, then [`EFFORTS`].
pub(super) fn effort_row(pick: Option<&ModelPick>) -> usize {
    pick.and_then(|pick| pick.effort.as_deref())
        .and_then(|effort| EFFORTS.iter().position(|(id, _)| *id == effort))
        .map_or(0, |at| at + 1)
}

/// The effort of a row of the menu (`None`: the model's default).
fn effort_of(row: usize) -> Option<&'static str> {
    row.checked_sub(1)
        .and_then(|at| EFFORTS.get(at))
        .map(|(id, _)| *id)
}

impl ComposerView {
    /// A key while one of the panel's menus is open. `None`: none is open, the key is the panel's.
    /// The model menu's keys are its search box's, so whatever reaches the panel is not for it.
    pub(super) fn child_menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let row = match self.menu? {
            Menu::ChildModel(_) => return Some(false),
            Menu::ChildEffort(row) => row,
            Menu::Model | Menu::Mode | Menu::Agent | Menu::Context => return None,
        };
        let rows = EFFORTS.len() + 1;
        match key {
            "up" => self.nav.effort_at = (self.nav.effort_at + rows - 1) % rows,
            "down" | "tab" => self.nav.effort_at = (self.nav.effort_at + 1) % rows,
            "enter" | "space" => {
                self.pick_child_effort(row, effort_of(self.nav.effort_at), window, cx)
            }
            "escape" => self.close_menu(window, cx),
            _ => return Some(false),
        }
        cx.notify();
        Some(true)
    }

    /// The user changed what a subagent runs on: the queue holds it from now on, so the panel is as
    /// they left it when they come back from another thread or another request.
    pub(super) fn keep_picks(&self, cx: &mut Context<Self>) {
        if let Some(id) = &self.ask_for {
            self.model
                .update(cx, |m, cx| m.keep_picks(id, &self.nav.picks, cx));
        }
    }

    /// Opens a menu of the panel's (the stories).
    pub fn open_child_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        // The request must be the one on screen first (a new one closes the last one's menu).
        self.sync_ask(window, cx);
        self.toggle_menu(menu, window, cx);
    }

    fn pick_child_effort(
        &mut self,
        row: usize,
        effort: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav.set_effort(row, effort);
        self.keep_picks(cx);
        self.close_menu(window, cx);
    }

    /// Whether a click drawn for `prompt_id` counts: the request is on screen and its answer is
    /// not already on its way.
    fn models_take(&self, prompt_id: &str, cx: &Context<Self>) -> bool {
        self.takes(prompt_id, cx) && !self.model.read(cx).is_responding(prompt_id)
    }

    pub(super) fn models_body(
        &self,
        tasks: &[ModelTask],
        request: &Request,
        count: usize,
        responding: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let several = tasks.len() > 1;
        let rows: Vec<AnyElement> = tasks
            .iter()
            .enumerate()
            .map(|(row, task)| {
                // Until the panel's state is this request's, what it was filled in with.
                let pick = match self.nav.picks.get(row) {
                    Some(pick) if self.ask_for.as_deref() == Some(&request.prompt_id) => pick,
                    _ => &task.pick,
                }
                .clone();
                self.child_row(
                    row,
                    task,
                    &pick,
                    several,
                    request,
                    responding,
                    palette,
                    cx,
                )
            })
            .collect();

        let title = if several {
            format!("Start {} subagents", tasks.len())
        } else {
            "Start a subagent".to_string()
        };
        let at = self.nav.row + 1;
        let differ = self.nav.picks_differ();
        let all = several.then(|| {
            let (view, id) = (cx.entity(), request.prompt_id.clone());
            Button::new("models-all", "Use for all")
                .size(Size::Sm)
                .variant(Variant::Outline)
                .hint("A")
                .disabled(responding || !differ)
                .tooltip(format!(
                    "Use subagent {at}'s model and effort for all"
                ))
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        if this.models_take(&id, cx) {
                            this.nav.use_for_all();
                            this.keep_picks(cx);
                            cx.notify();
                        }
                    })
                })
        });
        let (no_view, no_id) = (cx.entity(), request.prompt_id.clone());
        let (yes_view, yes_id) = (cx.entity(), request.prompt_id.clone());
        let actions = div()
            .id("models-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .pt(px(8.))
            .pb(px(8.))
            .children(all)
            // The two stay together at the right, also when a narrow card puts them on a line of
            // their own.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_shrink_0()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        Button::new("models-decline", "Don't start")
                            .size(Size::Sm)
                            .disabled(responding)
                            .variant(Variant::GhostMuted)
                            .hint("Esc")
                            .tooltip("Start none of them")
                            .on_click(move |_, window, cx| {
                                no_view.update(cx, |this, cx| {
                                    if this.takes(&no_id, cx) {
                                        this.answer_request(
                                            &no_id,
                                            Answer::Models(None),
                                            window,
                                            cx,
                                        )
                                    }
                                })
                            }),
                    )
                    .child(
                        Button::new("models-start", "Start")
                            .size(Size::Sm)
                            .disabled(responding)
                            .variant(Variant::Default)
                            .hint("\u{21b5}")
                            .tooltip("Start with these models")
                            .on_click(move |_, window, cx| {
                                yes_view.update(cx, |this, cx| {
                                    if this.takes(&yes_id, cx) {
                                        let picks = this.nav.picks.clone();
                                        this.answer_request(
                                            &yes_id,
                                            Answer::Models(Some(picks)),
                                            window,
                                            cx,
                                        )
                                    }
                                })
                            }),
                    ),
            )
            .probe();

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(self.header(
                "models-header",
                IconName::Bot,
                palette.muted_foreground.hsla(),
                &title,
                count,
                palette,
            ))
            .child(
                div()
                    .id("models-list")
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .max_h(px(BODY_MAX))
                    .overflow_y_scroll()
                    .track_scroll(&self.models_scroll)
                    .px(px(8.))
                    .pt(px(6.))
                    .children(rows)
                    .probe(),
            )
            .child(actions)
            .into_any_element()
    }

    /// One subagent: its number, its agent's name when it has one (CP11.26) and its goal, its
    /// model and its effort.
    #[allow(clippy::too_many_arguments)]
    fn child_row(
        &self,
        row: usize,
        task: &ModelTask,
        pick: &ModelPick,
        several: bool,
        request: &Request,
        responding: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent = task.agent.as_deref();
        // What it is called; the tip has all of what it is asked.
        let name = athena_tools::title_or_goal(&task.title, &task.goal);
        let name = visible(&one_line(name, GOAL_CHARS)).0;
        let goal = visible(&one_line(&task.goal, GOAL_CHARS)).0;
        let effort = pick.effort.as_deref();
        let effort_text = effort.map_or_else(|| NO_EFFORT.to_string(), effort_label);
        let provider = self
            .model
            .read(cx)
            .provider_name(&pick.provider)
            .unwrap_or_else(|| pick.provider.clone());
        let title = self.model.read(cx).model_title(&pick.provider, &pick.model);
        let said = match title == pick.model {
            true => title.clone(),
            false => format!("{title} ({})", pick.model),
        };
        let model_tip = format!("Model of subagent {}: {said}, {provider}", row + 1);
        let effort_tip = format!("Effort of subagent {}: {effort_text}", row + 1);
        let model = self.cell_button(
            (row, Cell::Model),
            title,
            model_tip,
            request,
            responding,
            palette,
            cx,
        );
        let effort = self.cell_button(
            (row, Cell::Effort),
            effort_text,
            effort_tip,
            request,
            responding,
            palette,
            cx,
        );
        let (view, id) = (cx.entity(), request.prompt_id.clone());
        let tip: SharedString = goal.into();
        div()
            .id(ElementId::Name(format!("models-row-{row}").into()))
            .flex()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .min_w_0()
            .px(px(8.))
            .py(px(3.))
            .rounded(radius::MD)
            .when(several && self.nav.row == row, |d| {
                d.bg(palette.accent.hsla())
            })
            // a11y: only lights the row, for the pointer; the arrow keys do it, and its two menus
            // are the controls.
            .on_click(move |_, _, cx| {
                view.update(cx, |this, cx| {
                    if this.models_take(&id, cx) {
                        this.nav.row = row;
                        cx.notify();
                    }
                })
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .flex_basis(px(GOAL_MIN))
                    .min_w_0()
                    .h(px(28.))
                    .when(!several, |d| d.pr(px(8. + CELL_PAD)))
                    .text_size(text::SM.size())
                    .when(several, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .min_w(px(NUMBER))
                                .text_color(palette.muted_foreground.hsla())
                                .child(format!("{}", row + 1)),
                        )
                    })
                    .when_some(agent, |d, agent| {
                        let agent: SharedString = visible(&one_line(agent, AGENT_CHARS)).0.into();
                        d.child(
                            div()
                                .id(ElementId::Name(format!("models-agent-{row}").into()))
                                .flex_shrink_0()
                                .max_w(px(AGENT_MAX))
                                .truncate()
                                .text_color(palette.muted_foreground.hsla())
                                .child(agent.clone())
                                .probe_text(agent),
                        )
                    })
                    .child(
                        div()
                            .id(ElementId::Name(format!("models-goal-{row}").into()))
                            .min_w_0()
                            .truncate()
                            .tip(move |window, cx| {
                                crate::design::tooltip::view(tip.clone(), None, window, cx)
                            })
                            .child(SharedString::from(name))
                            .probe(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    // On a line of its own the model's name starts where the goal does.
                    .ml(px(if several {
                        NUMBER + 8. - CELL_PAD
                    } else {
                        -CELL_PAD
                    }))
                    // The effort's button ends where "Start" does; the narrow card needs that room.
                    .mr(px(-CELL_PAD / 2.))
                    .child(model)
                    .child(effort),
            )
            .probe()
            .into_any_element()
    }

    /// The button of one of a row's two menus, and the menu while it is open.
    #[allow(clippy::too_many_arguments)]
    fn cell_button(
        &self,
        (row, cell): (usize, Cell),
        label: String,
        tip: String,
        request: &Request,
        responding: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kind = match cell {
            Cell::Model => "model",
            Cell::Effort => "effort",
        };
        let menu = menu_of(row, cell);
        let open = self.menu == Some(menu);
        let at = self.nav.row == row && self.nav.cell == Some(cell);
        let (view, id) = (cx.entity(), request.prompt_id.clone());
        let focus = ring(palette.ring.hsla());
        let shown: SharedString = tip.clone().into();
        let panel = open.then(|| match cell {
            Cell::Model => self.model_panel(None, palette, cx),
            Cell::Effort => self.effort_panel(row, palette, cx),
        });
        div()
            .relative()
            .flex()
            .min_w_0()
            .when(cell == Cell::Effort, |d| d.flex_shrink_0())
            .when(cell == Cell::Model, |d| {
                d.child(self.measure_row(row, open, cx))
            })
            .child(
                div()
                    .id(ElementId::Name(format!("models-{kind}-{row}").into()))
                    .control(gpui_kit::Role::Button, tip, palette.ring.hsla())
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(28.))
                    .px(px(CELL_PAD))
                    .min_w_0()
                    .when(cell == Cell::Model, |d| d.max_w(px(MODEL_MAX)))
                    .rounded(radius::MD)
                    .text_size(text::SM.size())
                    .text_color(palette.muted_foreground.hsla())
                    .when(!responding, |d| {
                        d.cursor_pointer().hover(|s| {
                            s.bg(palette.accent.hsla())
                                .text_color(palette.foreground.hsla())
                        })
                    })
                    .when(open, |d| {
                        d.bg(palette.accent.hsla())
                            .text_color(palette.foreground.hsla())
                    })
                    .when(at && !open, |d| d.shadow(focus))
                    .tip(move |window, cx| {
                        crate::design::tooltip::view(shown.clone(), None, window, cx)
                    })
                    .on_click(move |event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        view.update(cx, |this, cx| {
                            if this.models_take(&id, cx) {
                                this.nav.row = row;
                                this.nav.cell = None;
                                this.chip_clicked(menu, event, window, cx);
                                // The press put the keyboard on the button: Enter there would
                                // open the menu again instead of starting.
                                if this.menu != Some(menu) {
                                    window.focus(&this.ask_focus, cx);
                                }
                                cx.notify();
                            }
                        })
                    })
                    // A model's name loses its provider's part first (flaw 51).
                    .child(match cell {
                        Cell::Model => div()
                            .flex()
                            .min_w_0()
                            .weight_medium()
                            .child(ModelName::new(
                                label.clone(),
                                short_model(&label).to_string(),
                                "",
                                palette.muted_foreground.hsla(),
                            ))
                            .into_any_element(),
                        Cell::Effort => div()
                            .min_w_0()
                            .truncate()
                            .weight_medium()
                            .child(SharedString::from(label))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(icon(IconName::ChevronDown).with_size(KitSize::Size(px(14.)))),
                    )
                    .probe(),
            )
            .children(panel.map(|panel| {
                div().absolute().top(px(-MENU_GAP)).right_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::BottomRight)
                            .snap_to_window_with_margin(px(MENU_MARGIN))
                            .child(panel),
                    )
                    .with_priority(gpui_kit::base::POPUP_PRIORITY),
                )
            }))
            .into_any_element()
    }

    /// Notes where a row's buttons start; an open menu is drawn again when that moved.
    fn measure_row(&self, row: usize, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let (tops, view) = (self.models_tops.clone(), cx.weak_entity());
        canvas(
            move |bounds, _, cx| {
                let top = bounds.origin.y;
                if tops.borrow_mut().insert(row, top) != Some(top) && open {
                    let view = view.clone();
                    // After this frame: a view cannot ask to be drawn again while it is.
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .top_0()
        .left_0()
        .into_any_element()
    }

    fn effort_panel(&self, row: usize, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let picked = effort_row(self.nav.picks.get(row));
        let labels = std::iter::once(("default", NO_EFFORT)).chain(EFFORTS);
        let options = labels.enumerate().map(|(at, (id, label))| {
            let view = cx.entity();
            let selected = at == picked;
            div()
                .id(ElementId::Name(format!("effort-{id}").into()))
                .control(
                    gpui_kit::Role::MenuItem,
                    format!("Effort {label}"),
                    palette.ring.hsla(),
                )
                .aria_selected(selected)
                .flex()
                .items_center()
                .justify_between()
                .h(px(28.))
                .px(px(12.))
                .rounded(menu::LIST.row_radius())
                .cursor_pointer()
                .text_size(text::SM.size())
                .weight_medium()
                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(at == self.nav.effort_at, |d| d.bg(palette.accent.hsla()))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.nav.effort_at != at {
                        this.nav.effort_at = at;
                        cx.notify();
                    }
                }))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| {
                        this.pick_child_effort(row, effort_of(at), window, cx)
                    })
                })
                .child(label)
                .when(selected, |d| {
                    d.child(icon(IconName::Check).with_size(KitSize::Size(px(14.))))
                })
                .probe()
        });
        let options: Vec<_> = options.collect();
        let out = cx.entity();
        div()
            .id("effort-panel")
            .on_mouse_down_out(move |down: &MouseDownEvent, window, cx| {
                out.update(cx, |this, cx| this.close_by_outside_click(down, window, cx))
            })
            .occlude()
            .flex()
            .flex_col()
            .w(px(EFFORT_WIDTH))
            .p(menu::LIST.inset)
            .rounded(menu::LIST.radius)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .children(options)
            .probe()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effort_menu_has_the_default_first_and_every_effort_of_the_runtime() {
        let of = |effort: Option<&str>| {
            effort_row(Some(&ModelPick {
                effort: effort.map(str::to_string),
                ..ModelPick::default()
            }))
        };
        assert_eq!(of(None), 0);
        assert_eq!(effort_of(0), None);
        for effort in athena_tools::model_choice::EFFORTS {
            assert_eq!(effort_of(of(Some(effort))), Some(effort));
        }
    }
}
