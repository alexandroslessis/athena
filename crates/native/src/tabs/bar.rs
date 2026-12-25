//! The tab bar over the thread (CP11.5): Zed's pane tab bar. Back and forward at the left, the
//! tabs in the middle (scrolling sideways when they do not fit), `+` at the right (a new thread in
//! the current project). A tab is a thread: the status the sidebar shows (working, waiting for
//! you or for its subagents, failed, finished and unseen) as its icon, its title (in italics while it is the preview
//! tab), and a close button on the active tab and under the pointer; a pinned tab has a pin
//! instead. A click shows the thread, a double click keeps a preview tab, a middle click closes,
//! a right click opens the menu ([`menu_items`]), and a drag onto another tab moves it there.
//!
//! The bar draws what it is given ([`BarSpec`]) and says what was done through one callback
//! ([`BarAction`]); the workspace does it. So the gallery's story draws it with no workspace.
//!
//! Sizes from Zed's `ui` crate (`tab.rs`, `tab_bar.rs`: a 32 px bar, a 12 px slot before the
//! title and a 14 px one after it, the active tab open to the content below with a border on
//! each side, the others with the bar's bottom line), read, not copied (GPL); colours from our
//! tokens: the bar and the tabs behind on the sidebar's surface, the active tab on the thread's.
//!
//! t3code: none (t3code has no tabs).

use crate::design::tokens::TextWeight as _;
use gpui_kit::component::ActiveTheme as _;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, assets::IconName,
    component::Icon, component::Sizable as _, component::Size as KitSize, div,
    prelude::FluentBuilder as _, px,
};

use crate::{
    design::{
        a11y::AccessibleExt as _,
        button::{self, Variant, icon_button},
        list_row::Status,
        tokens::{Color, Palette, radius, text},
    },
    dev::ProbeExt as _,
    menu::Item,
    sidebar::data::RowStatus,
    theme::DesignTheme as _,
};

/// The bar's height (Zed's `Tab::container_height`, `Base32`).
pub const HEIGHT: f32 = 32.;
/// The widest a tab gets: a long title is cut with an ellipsis (Zed's tabs are file names; a
/// thread's title can be a sentence).
pub const MAX_WIDTH: f32 = 220.;
/// The narrowest: the icon, a few letters and the close button.
pub const MIN_WIDTH: f32 = 72.;

/// One tab as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct TabSpec {
    /// The thread's id.
    pub id: String,
    pub title: SharedString,
    pub status: Option<RowStatus>,
    pub active: bool,
    pub preview: bool,
    pub pinned: bool,
}

/// What the bar draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarSpec {
    pub tabs: Vec<TabSpec>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// What the user did on the bar.
#[derive(Clone, Debug, PartialEq)]
pub enum BarAction {
    /// A click: show the tab's thread.
    Activate(String),
    /// A double click: keep the preview tab.
    Keep(String),
    /// The close button (closes a pinned tab too: the menu's Close).
    Close(String),
    /// A middle click: closes, unless the tab is pinned.
    CloseUnpinned(String),
    /// A right press, where.
    Menu(String, Point<Pixels>),
    /// The tab was dropped at this place.
    Move(String, usize),
    /// The menu's Close Others, Close to the Right, Close All.
    CloseOthers(String),
    CloseRight(String),
    CloseAll,
    /// The menu's Pin (`true`) or Unpin.
    Pin(String, bool),
    Back,
    Forward,
    /// `+`: a new thread in the current project.
    New,
}

/// What the bar calls.
pub type Act = Rc<dyn Fn(BarAction, &mut Window, &mut App)>;

/// The payload of a dragged tab.
#[derive(Clone)]
pub struct DraggedTab {
    pub id: String,
    pub title: SharedString,
}

/// What follows the pointer while a tab is dragged.
struct TabGhost {
    title: SharedString,
}

impl Render for TabGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        div()
            .id("tab-ghost")
            // Drawn outside the window's `Root`, which names the app's font for all the rest.
            .font_family(cx.theme().font_family.clone())
            .max_w(px(MAX_WIDTH))
            .px(px(10.))
            .py(px(6.))
            .rounded(radius::LG)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .text_size(text::SM.size())
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.title.clone())
    }
}

/// The sidebar's status as the design layer draws it (the sidebar's own mapping: an unseen finish
/// is t3code's "Done").
pub fn status(status: RowStatus) -> Status {
    match status {
        RowStatus::Approval => Status::Approval,
        RowStatus::Input => Status::Input,
        RowStatus::Working => Status::Working,
        RowStatus::Waiting => Status::Waiting,
        RowStatus::Failed => Status::Failed,
        RowStatus::Unread => Status::Done,
    }
}

/// The tab's accessible name: its title, and what it waits for.
fn tab_name(tab: &TabSpec) -> String {
    let mut name = tab.title.to_string();
    if let Some(s) = tab.status {
        name.push_str(", ");
        name.push_str(status(s).label());
    }
    if tab.pinned {
        name.push_str(", pinned");
    }
    if tab.preview {
        name.push_str(", preview");
    }
    name
}

/// The bar. `act` is `None` in the gallery (nothing to do); `scroll` keeps the tabs' sideways
/// offset across frames and lets the workspace bring the active tab into view.
pub fn bar(spec: &BarSpec, act: Option<Act>, scroll: &ScrollHandle, cx: &App) -> AnyElement {
    let palette = cx.design_theme().palette;
    let act: Act = act.unwrap_or_else(|| Rc::new(|_, _, _| {}));
    let surface = palette.sidebar.hsla();
    let border = palette.border.hsla();
    let nav = {
        let (back, forward) = (act.clone(), act.clone());
        div()
            .id("tab-bar-nav")
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(2.))
            .h_full()
            .px(px(4.))
            .border_b_1()
            .border_r_1()
            .border_color(border)
            .child(
                icon_button("tab-back", IconName::ArrowLeft, "Go back")
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .disabled(!spec.can_go_back)
                    .on_click(move |_, window, cx| back(BarAction::Back, window, cx)),
            )
            .child(
                icon_button("tab-forward", IconName::ArrowRight, "Go forward")
                    .variant(Variant::Ghost)
                    .size(button::Size::Xs)
                    .disabled(!spec.can_go_forward)
                    .on_click(move |_, window, cx| forward(BarAction::Forward, window, cx)),
            )
            .probe()
    };
    let end = {
        let new = act.clone();
        div()
            .id("tab-bar-actions")
            .flex()
            .items_center()
            .flex_shrink_0()
            .h_full()
            .px(px(4.))
            .border_b_1()
            .border_l_1()
            .border_color(border)
            .child(
                icon_button(
                    "tab-new",
                    IconName::Plus,
                    crate::keymap::tooltip("chat.new", "New thread"),
                )
                .variant(Variant::Ghost)
                .size(button::Size::Xs)
                .on_click(move |_, window, cx| new(BarAction::New, window, cx)),
            )
            .probe()
    };
    let count = spec.tabs.len();
    let filler = {
        let drop = act.clone();
        let primary = palette.primary;
        div()
            .id("tab-bar-end")
            .flex_1()
            .min_w(px(EDGE_FADE))
            .h_full()
            .border_b_1()
            .border_color(border)
            .drag_over::<DraggedTab>(move |s, _, _, _| s.bg(primary.with_alpha(26).hsla()))
            .on_drop(move |dragged: &DraggedTab, window, cx| {
                drop(BarAction::Move(dragged.id.clone(), count), window, cx)
            })
            .probe()
    };
    div()
        .id("tab-bar")
        .named(Role::TabList, "Open threads")
        .flex()
        .flex_shrink_0()
        .w_full()
        .h(px(HEIGHT))
        .bg(surface)
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .child(nav)
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(
                    div()
                        .id("tab-scroll")
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_x_scroll()
                        .track_scroll(scroll)
                        .children(
                            spec.tabs
                                .iter()
                                .enumerate()
                                .map(|(ix, tab)| tab_element(tab, ix, &act, &palette)),
                        )
                        .child(filler)
                        .probe(),
                )
                // A tab cut at an edge fades out there instead of stopping mid-letter. The right
                // one is always drawn: without overflow it lies on the empty end of the bar.
                .when(scroll.offset().x < px(-0.5), |d| {
                    d.child(edge_fade(palette.sidebar, false))
                })
                .child(edge_fade(palette.sidebar, true)),
        )
        .child(end)
        .probe()
        .into_any_element()
}

/// The width of the fade where the tabs go on past an edge of the bar.
const EDGE_FADE: f32 = 24.;

/// The bar's surface fading in over its right (or left) edge, above the bar's line.
fn edge_fade(surface: Color, right: bool) -> Div {
    let (clear, full) = (surface.with_alpha(0).hsla(), surface.hsla());
    let (from, to) = if right { (clear, full) } else { (full, clear) };
    div()
        .absolute()
        .top_0()
        .bottom(px(1.))
        .w(px(EDGE_FADE))
        .map(|d| if right { d.right_0() } else { d.left_0() })
        .bg(gpui_kit::linear_gradient(
            90.,
            gpui_kit::linear_color_stop(from, 0.),
            gpui_kit::linear_color_stop(to, 1.),
        ))
}

fn tab_element(tab: &TabSpec, ix: usize, act: &Act, palette: &Palette) -> AnyElement {
    let id = tab.id.clone();
    let group: SharedString = format!("tab-group-{id}").into();
    let border = palette.border.hsla();
    let primary = palette.primary;
    let text_color = if tab.active {
        palette.foreground
    } else {
        palette.muted_foreground
    };
    let hover_bg = palette.sidebar_row_hover.over(palette.sidebar).hsla();
    let icon = tab.status.map(|s| {
        let s = status(s);
        div()
            .id(SharedString::from(format!("tab-status-{id}")))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(12.))
            .child(
                Icon::new(s.icon())
                    .with_size(KitSize::Size(px(12.)))
                    .text_color(s.color(palette).hsla()),
            )
            .probe()
    });
    let end: AnyElement = if tab.pinned {
        div()
            .id(SharedString::from(format!("tab-pin-{id}")))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(14.))
            .child(
                Icon::new(IconName::Pin)
                    .with_size(KitSize::Size(px(12.)))
                    .text_color(palette.muted_foreground.hsla()),
            )
            .probe()
            .into_any_element()
    } else {
        let close = act.clone();
        let close_id = id.clone();
        let accent = palette.accent.hsla();
        div()
            .id(SharedString::from(format!("tab-close-{id}")))
            .named(Role::Button, "Close tab")
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(14.))
            .rounded(radius::SM)
            .cursor_pointer()
            // Zed: the close button shows on the active tab and on the tab under the pointer.
            .when(!tab.active, |d| {
                d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
            })
            .hover(move |s| s.bg(accent))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                close(BarAction::Close(close_id.clone()), window, cx)
            })
            .child(
                Icon::new(IconName::Close)
                    .with_size(KitSize::Size(px(10.)))
                    .text_color(text_color.hsla()),
            )
            .probe()
            .into_any_element()
    };
    let (click, middle, menu, drop) = (act.clone(), act.clone(), act.clone(), act.clone());
    let (click_id, middle_id, menu_id) = (id.clone(), id.clone(), id.clone());
    div()
        .id(SharedString::from(format!("tab-{id}")))
        .group(group)
        .control(Role::Tab, tab_name(tab), palette.ring.hsla())
        .aria_selected(tab.active)
        .relative()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(6.))
        .h_full()
        .min_w(px(MIN_WIDTH))
        .max_w(px(MAX_WIDTH))
        .pl(px(10.))
        .pr(px(6.))
        .border_r_1()
        .border_color(border)
        .cursor_pointer()
        .text_color(text_color.hsla())
        .map(|d| {
            if tab.active {
                // Open to the thread below: its background, no bottom line.
                d.bg(palette.background.hsla())
            } else {
                d.border_b_1().hover(move |s| s.bg(hover_bg))
            }
        })
        .drag_over::<DraggedTab>(move |s, _, _, _| s.bg(primary.with_alpha(26).hsla()))
        .on_click(move |event: &ClickEvent, window, cx| {
            let action = if event.click_count() >= 2 {
                BarAction::Keep(click_id.clone())
            } else {
                BarAction::Activate(click_id.clone())
            };
            click(action, window, cx)
        })
        .on_mouse_up(MouseButton::Middle, move |_, window, cx| {
            middle(BarAction::CloseUnpinned(middle_id.clone()), window, cx)
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            menu(BarAction::Menu(menu_id.clone(), event.position), window, cx)
        })
        .on_drag(
            DraggedTab {
                id: id.clone(),
                title: tab.title.clone(),
            },
            |drag, _, _, cx| {
                cx.new(|_| TabGhost {
                    title: drag.title.clone(),
                })
            },
        )
        .on_drop(move |dragged: &DraggedTab, window, cx| {
            drop(BarAction::Move(dragged.id.clone(), ix), window, cx)
        })
        .children(icon)
        .child(
            div()
                .id(SharedString::from(format!("tab-title-{id}")))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(tab.active, |d| d.weight_medium())
                .when(tab.preview, |d| d.italic())
                .child(tab.title.clone())
                .probe_text(tab.title.to_string()),
        )
        .child(end)
        .probe()
        .into_any_element()
}

/// What the menu of the tab at `index` offers (Zed's tab menu, the commands this app has): Close,
/// Close Others, Close to the Right, Close All, then Pin or Unpin. "Close many" leaves the pinned
/// tabs, so each is greyed out when it would close nothing.
pub fn menu_items(tabs: &[TabSpec], index: usize, act: Act) -> Vec<Item> {
    let Some(tab) = tabs.get(index) else {
        return Vec::new();
    };
    let id = tab.id.clone();
    let item = |label: &'static str, icon: IconName, action: BarAction| {
        let act = act.clone();
        Item::new(label, icon, move |window, cx| {
            act(action.clone(), window, cx)
        })
    };
    let others = tabs.iter().any(|t| !t.pinned && t.id != id);
    let right = tabs[index + 1..].iter().any(|t| !t.pinned);
    let any = tabs.iter().any(|t| !t.pinned);
    vec![
        item("Close", IconName::Close, BarAction::Close(id.clone())),
        item(
            "Close Others",
            IconName::Close,
            BarAction::CloseOthers(id.clone()),
        )
        .enabled(others),
        item(
            "Close to the Right",
            IconName::ArrowRight,
            BarAction::CloseRight(id.clone()),
        )
        .enabled(right),
        item("Close All", IconName::Close, BarAction::CloseAll).enabled(any),
        Item::Separator,
        if tab.pinned {
            item("Unpin", IconName::PinOff, BarAction::Pin(id, false))
        } else {
            item("Pin", IconName::Pin, BarAction::Pin(id, true))
        },
    ]
}
