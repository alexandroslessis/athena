//! Drawing the sidebar: the header, the search row with its three buttons, the filter box, the
//! list (pinned threads, then each project as a folder header with its threads) and
//! the "are you sure" card. It has no bottom bar since CP10.9 (Settings and Usage are in the title
//! bar). Sizes are t3code's: a folder header is 32 px, a thread row 36 px with
//! its title lined up under the folder's name (36 px from the left), the status or the time at
//! the right, and on hover the row's actions (rename, archive, delete) over the right edge.
//!
//! t3code: `apps/web/src/components/sidebar/SidebarProjectFolderHeader.tsx` (the folder header:
//! `h-8 gap-2.5`, monogram, name, count and dot while closed, chevron, the new-thread button over
//! the count on hover; here the dot follows the name and, with a dot, the count and chevron keep
//! the buttons' width, because the gear beside the new-thread button reached over the dot (0.5.2)),
//! `sidebar/SidebarThreadRow.tsx` (the `folder` variant: `h-9 gap-2.5 px-2.5
//! ps-9`; title `text-sm`, `font-normal text-foreground/75` when the thread recedes
//! (`Sidebar.logic.ts` `shouldRecedeSidebarThread`), `font-medium` otherwise, end-truncated
//! (`truncate`); status or time `text-xs` in the right slot; the pin at the title's end; before
//! the slot a robot and the number of its subagents that run, CP12.4; the row is
//! `overflow-hidden rounded-md` with transparent action buttons: here the actions' backdrop is
//! rounded the same on its right side, because GPUI's overflow mask is square, CP10.9),
//! `sidebar/SidebarListMarkers.tsx`
//! (the "Pinned" boundary label), `Sidebar.tsx` (the search row, the footer), `ProjectFavicon.tsx`
//! (the monogram). References: `app-sidebar_closeup-dark.png` and `sidebar.png` (header, search
//! row with the filter, add-folder and new-thread buttons, the row rhythm, the status "Done"),
//! `button-session-variants-*.png` (rows and their hover), `buttons-sidebar-down.png` (the
//! footer), `app-sidebar_collapsed.png`. The grouped (folder) variant has no screenshot of its own
//! (t3code's screenshots show its flat card list): it follows the source above.
//!
//! Gallery stories: `sidebar`, `sidebar-more`, `empty-states`.

use crate::design::tokens::TextWeight as _;
use gpui_kit::component::ActiveTheme as _;
use crate::design::kit_menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use crate::menu::FieldMenu as _;
use crate::design::tooltip::TipExt as _;
use crate::design::a11y::AccessibleExt as _;
use gpui_kit::component::FocusTrapElement as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, assets::IconName, component::Icon,
    component::Sizable as _, component::Size as KitSize, component::input::Input,
    div,
    prelude::FluentBuilder as _, px,
};

use super::{
    color::ProjectColor,
    data::{
        FolderDot, Group, ProjectIcon, ProjectItem, ProjectKind, RowKey, RowStatus, Snapshot,
        ThreadItem, Tree, relative_time, status_of,
    },
    keys,
    view::{ConfirmKind, RenameTarget, Sidebar, SidebarEvent},
};
use crate::{
    design::{
        Button, Color, ListRow, Palette,
        button::{self, Variant, icon_button},
        list_row::{Status, row_fill},
        tokens::{Appearance, control, radius, text},
    },
    dev::ProbeExt as _,
    model::Selection,
    theme::DesignTheme as _,
    titlebar,
};

/// A folder header's height (`h-8`).
pub const FOLDER_HEIGHT: f32 = 32.;
/// A thread row's height (`h-9`).
pub const ROW_HEIGHT: f32 = 36.;
/// Where a thread's title starts inside a folder (`ps-9`).
pub const ROW_INSET: f32 = 36.;
/// The side padding of a row (`px-2.5`).
pub const ROW_PAD: f32 = 10.;
/// How far a folder header's button slot (the gear and the new-thread button) sits from the
/// header's right edge: clear of the chevron.
const SLOT_RIGHT: f32 = 24.;
/// The gap between a folder header's parts (`gap-2.5`).
const HEADER_GAP: f32 = 10.;
/// What a thread's title keeps when its row's marks would take it all (a few letters).
const TITLE_MIN: f32 = 48.;
/// A row's right-hand slot: its height, and a status icon's size.
const SLOT_HEIGHT: f32 = 24.;
const STATUS_ICON: f32 = 12.;
/// For a rename field's menu: the name is kept when the menu is left for somewhere else.
fn commit_rename(sidebar: gpui_kit::Entity<Sidebar>) -> impl Fn(&mut Window, &mut App) {
    move |window, cx| sidebar.update(cx, |s, cx| s.commit_rename(window, cx))
}

/// The left padding of Kit's (medium) input, which the rename field pulls back.
const RENAME_PAD: gpui_kit::Pixels = gpui_kit::px(10.);

/// What is dragged from a thread row.
#[derive(Clone)]
pub struct DragThread {
    pub id: String,
    pub title: SharedString,
}

/// What follows the pointer while a thread is dragged.
struct DragGhost {
    title: SharedString,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        div()
            .id("drag-ghost")
            // Drawn outside the window's `Root`, which names the app's font for all the rest.
            .font_family(cx.theme().font_family.clone())
            .max_w(px(220.))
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

fn dom_id(prefix: &str, id: &str) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

/// The least width of a folder header's right part (count and chevron) when the header shows a
/// dot: the button slot's reach from the content's right edge, less the gap before the part, so
/// whatever is left of the part ends where the slot begins. `user`: a project of the user's has
/// the gear besides the new-thread button.
fn slot_clearance(user: bool) -> f32 {
    let buttons = if user { 2. } else { 1. };
    let slot = buttons * control::XS.as_f32() + (buttons - 1.) * 2.;
    SLOT_RIGHT + slot - ROW_PAD - HEADER_GAP
}

/// "No project"'s one sign (CP12.7), wherever a project has its tile (the sidebar's header and
/// pinned rows, the title bar's crumb): a speech bubble in `ink`, never a monogram of its name.
pub fn no_project_sign(id: impl Into<gpui_kit::ElementId>, ink: gpui_kit::Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(16.))
        .child(
            Icon::new(IconName::MessageSquare)
                .with_size(KitSize::Size(px(14.)))
                .text_color(ink),
        )
}

/// The monogram tile of a project: its two letters on its colour.
pub fn monogram(name: &str, color: ProjectColor, appearance: Appearance) -> Stateful<Div> {
    monogram_with_id("monogram", name, color, appearance)
}

/// [`monogram`] with a name for the layout checks.
pub fn monogram_with_id(
    id: impl Into<gpui_kit::ElementId>,
    name: &str,
    color: ProjectColor,
    appearance: Appearance,
) -> Stateful<Div> {
    let letters = super::color::monogram(name);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(16.))
        .rounded(px(4.))
        .bg(color.tile(appearance).hsla())
        .text_color(color.ink(appearance).hsla())
        .text_size(px(8.))
        .font_weight(FontWeight::BOLD)
        .child(letters)
}

/// A project's tile wherever the monogram was (the sidebar's headers and pinned rows, the title
/// bar's crumb, the edit dialog): its picture, its glyph on its colour, or its monogram (CP8.3).
pub fn project_tile(
    id: impl Into<gpui_kit::ElementId>,
    name: &str,
    icon: Option<&ProjectIcon>,
    color: ProjectColor,
    appearance: Appearance,
) -> Stateful<Div> {
    project_tile_sized(id, name, icon, color, appearance, 16.)
}

/// [`project_tile`] at `side` pixels (the edit dialog's preview is larger).
pub fn project_tile_sized(
    id: impl Into<gpui_kit::ElementId>,
    name: &str,
    icon: Option<&ProjectIcon>,
    color: ProjectColor,
    appearance: Appearance,
    side: f32,
) -> Stateful<Div> {
    let glyph = match icon {
        Some(ProjectIcon::Glyph(name)) => crate::design::icons::project_glyph(name),
        _ => None,
    };
    use gpui_kit::StyledImage as _;
    match (icon, glyph) {
        (Some(ProjectIcon::Picture(path)), _) => div()
            .id(id)
            .flex_shrink_0()
            .size(px(side))
            .rounded(px(side / 4.))
            .overflow_hidden()
            .child(
                gpui_kit::img(path.clone())
                    .size(px(side))
                    .object_fit(gpui_kit::ObjectFit::Cover),
            ),
        (_, Some(glyph)) => div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(side))
            .rounded(px(side / 4.))
            .bg(color.tile(appearance).hsla())
            .child(
                Icon::new(glyph)
                    .with_size(KitSize::Size(px(side * 0.75)))
                    .text_color(color.ink(appearance).hsla()),
            ),
        _ => monogram_with_id(id, name, color, appearance)
            .size(px(side))
            .rounded(px(side / 4.))
            .text_size(px(side / 2.)),
    }
}

fn status_of_row(status: RowStatus) -> Status {
    match status {
        RowStatus::Approval => Status::Approval,
        RowStatus::Input => Status::Input,
        RowStatus::Working => Status::Working,
        RowStatus::Waiting => Status::Waiting,
        RowStatus::Failed => Status::Failed,
        // t3code shows a finished thread nobody looked at as "Done".
        RowStatus::Unread => Status::Done,
    }
}

/// A closed folder's dot, in the status words' colours: the bright ones hardly showed on the
/// light sidebar (CP12.7).
fn dot_color(dot: FolderDot, palette: &Palette) -> Color {
    match dot {
        FolderDot::Attention => palette.warning_foreground,
        FolderDot::Failed => palette.error_foreground,
        FolderDot::Unread => palette.success_foreground,
        FolderDot::Working => palette.info_foreground,
    }
}

/// The fill of a sidebar button under the pointer: the sidebar's ink at 12%, which shows on the
/// sidebar and on a hovered row in both themes (CP8.3, [28]: the `accent` fill did not).
pub fn button_hover(palette: &Palette) -> Color {
    palette.sidebar_foreground.with_alpha(0x1f)
}

/// Everything a row needs that is the same for the whole frame.
struct Paint {
    palette: Palette,
    appearance: Appearance,
    now_ms: i64,
    selected: Selection,
    /// The keyboard is in the sidebar and was last used: draw the cursor.
    cursor: Option<RowKey>,
}

/// What a folder header's right-click menu is about.
#[derive(Clone, Debug)]
pub struct FolderMenu {
    pub id: String,
    pub kind: ProjectKind,
    /// The project's colour now, ticked in the Color submenu.
    pub color: &'static str,
}

/// A folder header's menu: New thread for every group, Copy path for those with a folder; for a
/// project, Edit project… (an automatic one: Change icon…, which makes it the user's), Rename,
/// Color and Remove (CP11.8). Public for the gallery, which draws it in place.
pub fn folder_menu(
    mut menu: PopupMenu,
    sidebar: &gpui_kit::Entity<Sidebar>,
    of: &FolderMenu,
    window: &mut Window,
    cx: &mut gpui_kit::Context<PopupMenu>,
) -> PopupMenu {
    let user = of.kind == ProjectKind::User;
    let named = of.kind != ProjectKind::None;
    let on = |f: fn(&mut Sidebar, &str, &mut Window, &mut Context<Sidebar>)| {
        let (sidebar, id) = (sidebar.clone(), of.id.clone());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            sidebar.update(cx, |s, cx| f(s, &id, window, cx));
        }
    };
    menu = menu.item(
        PopupMenuItem::new("New thread")
            .icon(Icon::new(IconName::SquarePen))
            .on_click(on(|s, id, _, cx| s.new_thread(id, cx))),
    );
    if named {
        menu = menu.item(
            PopupMenuItem::new("Copy path")
                .icon(Icon::new(IconName::Copy))
                .on_click(on(|s, id, _, cx| s.copy_project_path(id, cx))),
        );
        menu = menu.item(
            PopupMenuItem::new(if user {
                "Edit project…"
            } else {
                "Change icon…"
            })
            .icon(Icon::new(IconName::Settings))
            .on_click(on(Sidebar::open_edit_project)),
        );
        menu = menu.item(
            PopupMenuItem::new("Rename project")
                .icon(Icon::new(IconName::Pencil))
                .on_click(on(Sidebar::start_rename_project)),
        );
        let (sidebar2, id2, current) = (sidebar.clone(), of.id.clone(), of.color);
        menu = menu.submenu_with_icon(
            Some(Icon::new(IconName::Palette)),
            "Color",
            window,
            cx,
            move |m, _, _| {
                ProjectColor::ALL.iter().fold(m, |m, color| {
                    let (sidebar, id, name) = (sidebar2.clone(), id2.clone(), color.name());
                    m.item(
                        PopupMenuItem::new(color.label())
                            .checked(name == current)
                            .on_click(move |_, _, cx| {
                                sidebar.update(cx, |s, cx| {
                                    s.set_project_color(&id, Some(name), cx)
                                });
                            }),
                    )
                })
            },
        );
        menu = menu.separator().item(
            PopupMenuItem::new("Remove project…")
                .icon(Icon::new(IconName::Trash))
                .on_click(on(|s, id, _, cx| s.request_remove_project(id, cx))),
        );
    }
    menu
}

impl Sidebar {
    fn color_of(&self, project: &ProjectItem) -> ProjectColor {
        self.prefs
            .colors
            .get(&project.id)
            .and_then(|name| ProjectColor::from_name(name))
            .unwrap_or_else(|| ProjectColor::for_name(&project.name))
    }

    fn renaming_thread(
        &self,
        id: &str,
    ) -> Option<&gpui_kit::Entity<gpui_kit::component::input::InputState>> {
        self.rename.as_ref().and_then(|r| match &r.target {
            RenameTarget::Thread(t) if t == id => Some(&r.input),
            _ => None,
        })
    }

    fn renaming_project(
        &self,
        id: &str,
    ) -> Option<&gpui_kit::Entity<gpui_kit::component::input::InputState>> {
        self.rename.as_ref().and_then(|r| match &r.target {
            RenameTarget::Project(p) if p == id => Some(&r.input),
            _ => None,
        })
    }

    /// The ring of the row the keyboard is on.
    fn cursor_ring(palette: &Palette) -> Div {
        div()
            .absolute()
            .inset_0()
            .rounded(radius::MD)
            .border_2()
            .border_color(palette.ring.hsla())
    }

    // --- rows ---------------------------------------------------------------------------------

    fn thread_row(
        &self,
        thread: &ThreadItem,
        project: Option<&ProjectItem>,
        in_folder: bool,
        paint: &Paint,
        snapshot: &Snapshot,
        marks: &crate::sidebar::data::Marks<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = &paint.palette;
        let id = thread.id.clone();
        let open = paint.selected == Selection::Thread(id.clone());
        let cursor = paint.cursor == Some(RowKey::Thread(id.clone()));
        let status = status_of(thread, marks);
        // t3code's `shouldRecedeSidebarThread`: a thread nobody needs to look at sits back
        // (`font-normal`, 75%): at rest and seen, working, or waiting for its subagents; the open one, a question, an unseen
        // finish and a failure stand out (`font-medium`, full colour).
        let at_work = matches!(status, Some(RowStatus::Working | RowStatus::Waiting));
        let recede = !open && (status.is_none() || at_work);
        let group = dom_id("row", &id);
        let hover = palette.sidebar_row_hover.over(palette.sidebar);
        let fill = row_fill(palette, open, false);
        let actions_bg = fill.map_or(hover, |f| f.over(palette.sidebar));
        let title_color = if recede {
            palette.sidebar_foreground.with_alpha(191)
        } else {
            palette.sidebar_foreground
        };
        let full = palette.sidebar_foreground;
        let sidebar = cx.entity();

        let title: AnyElement = match self.renaming_thread(&id) {
            Some(input) => div()
                .id(dom_id("rename", &id))
                .field_menu_then(input, commit_rename(sidebar.clone()))
                .flex_1()
                .min_w_0()
                // Zed's rename (`project_panel`): an inset field with a border, on the
                // editor's background; the text a few pixels in from where the name was.
                .ml(px(-4.))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(radius::SM)
                .border_1()
                .border_color(palette.ring.hsla())
                .bg(palette.background.hsla())
                .overflow_hidden()
                .child(
                    div().flex_1().min_w_0().ml(px(3.) - RENAME_PAD).child(
                        Input::new(input)
                            .aria_label("Thread title")
                            .appearance(false),
                    ),
                )
                .probe()
                .into_any_element(),
            None => div()
                .id(dom_id("title", &id))
                .flex_1()
                // A pin, a count and a status word never leave the title a lone "…".
                .min_w(px(TITLE_MIN))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(!recede, |d| d.weight_medium())
                .text_color(title_color.hsla())
                .group_hover(group.clone(), move |s| s.text_color(full.hsla()))
                .child(thread.display_title().to_string())
                .probe_text(thread.display_title().to_string())
                .into_any_element(),
        };

        let slot = match status {
            Some(status) => {
                let status = status_of_row(status);
                let color = status.color(palette).hsla();
                // Without room for the word beside the title, the word wraps onto a second
                // line, which is clipped: the icon alone stays (CP12.7).
                div()
                    .id(dom_id("status", &id))
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .justify_end()
                    .min_w_0()
                    .h(px(SLOT_HEIGHT))
                    .overflow_hidden()
                    .gap(px(4.))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(color)
                    .child(
                        div()
                            .id(dom_id("status-icon", &id))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .h(px(SLOT_HEIGHT))
                            .child(
                                Icon::new(status.icon())
                                    .with_size(KitSize::Size(px(STATUS_ICON)))
                                    .text_color(color),
                            )
                            .probe(),
                    )
                    .child(
                        div()
                            .id(dom_id("status-word", &id))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .h(px(SLOT_HEIGHT))
                            .weight_medium()
                            .child(status.label())
                            .probe_text(status.label()),
                    )
                    .probe()
                    .into_any_element()
            }
            None => {
                let time = relative_time(paint.now_ms, thread.updated_ms);
                div()
                    .id(dom_id("time", &id))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.sidebar_secondary_label.hsla())
                    .child(time.clone())
                    .probe_text(time)
                    .into_any_element()
            }
        };

        // How many of its subagents run (t3code: `SidebarThreadRow.tsx`, the robot and a number).
        let subagents = (thread.subagents > 0).then(|| {
            let count = thread.subagents.to_string();
            let words = match thread.subagents {
                1 => "1 subagent running".to_string(),
                n => format!("{n} subagents running"),
            };
            div()
                .id(dom_id("subagents", &id))
                .named(gpui_kit::Role::Label, words)
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(4.))
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.sidebar_secondary_label.hsla())
                // The buttons of a hovered row take its place.
                .opacity(if cursor { 0. } else { 1. })
                .group_hover(group.clone(), |s| s.opacity(0.))
                .child(
                    Icon::new(IconName::Bot)
                        .with_size(KitSize::Size(px(14.)))
                        .text_color(palette.sidebar_muted_foreground.hsla()),
                )
                .child(count.clone())
                .probe_text(count)
        });

        let actions = div()
            .id(dom_id("actions", &id))
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(10.))
            .pr(px(6.))
            // The row clips its children to a rectangle, not to its rounded corners (GPUI's mask
            // is square; CSS's overflow-hidden rounded-md is not), so this backdrop, drawn to the
            // row's right edge, would square off the row's right corners while the row is
            // hovered or has the cursor (CP10.9). Rounded the row's way, it cannot.
            .rounded_tr(radius::MD)
            .rounded_br(radius::MD)
            .bg(actions_bg.hsla())
            .opacity(if cursor { 1. } else { 0. })
            .group_hover(group.clone(), |s| s.opacity(1.))
            // t3code's buttons take the time's place in the flow, so the title ends in an
            // ellipsis before them; here they lie over the title, so its text fades out into the
            // backdrop over 16 px instead of being cut hard at the first button (CP10.9 review).
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-16.))
                    .w(px(16.))
                    .bg(gpui_kit::linear_gradient(
                        90.,
                        gpui_kit::linear_color_stop(actions_bg.with_alpha(0).hsla(), 0.),
                        gpui_kit::linear_color_stop(actions_bg.hsla(), 1.),
                    )),
            )
            .child(self.row_button("rename", IconName::Pencil, "Rename (F2)", {
                let id = id.clone();
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.start_rename_thread(&id, window, cx);
                })
            }))
            .child(self.row_button("archive", IconName::Archive, "Archive", {
                let id = id.clone();
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.archive(&id, cx);
                })
            }))
            .child(self.row_button("delete", IconName::Trash, "Delete (Del)", {
                let id = id.clone();
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.request_delete(&id, cx);
                })
            }))
            .probe();

        let dragged = DragThread {
            id: id.clone(),
            title: thread.display_title().to_string().into(),
        };
        let move_targets: Vec<(String, String)> = snapshot
            .projects
            .iter()
            .filter(|p| (p.path.is_some() || p.kind == ProjectKind::User) && p.id != thread.project)
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        let pinned = thread.pinned;
        let menu_sidebar = sidebar;
        let menu_id = id.clone();

        let row = div()
            .id("row")
            .named(gpui_kit::Role::TreeItem, thread.display_title().to_string())
            .aria_selected(open)
            .when(cursor, |d| d.aria_active_descendant())
            .group(group)
            .relative()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(10.))
            .h(px(crate::design::tokens::scale::space(ROW_HEIGHT)))
            .pl(px(if in_folder { ROW_INSET } else { ROW_PAD }))
            .pr(px(ROW_PAD))
            .rounded(radius::MD)
            .overflow_hidden()
            .cursor_pointer()
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .text_color(palette.sidebar_foreground.hsla())
            .when_some(fill, |d, f| d.bg(f.hsla()))
            .when(!open, |d| d.hover(move |s| s.bg(hover.hsla())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| {
                        this.focus(window, cx);
                        this.cursor = Some(RowKey::Thread(id.clone()));
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener({
                let id = id.clone();
                move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    if event.click_count() >= 2 && this.tabs {
                        // Tabs on (CP11.5): the double click keeps the thread's tab.
                        this.open_thread(&id, cx);
                        cx.emit(SidebarEvent::KeepThread(id.clone()));
                    } else if event.click_count() >= 2 {
                        this.start_rename_thread(&id, window, cx);
                    } else {
                        this.open_thread(&id, cx);
                    }
                }
            }))
            .on_drag(dragged, |drag, _, _, cx| {
                cx.new(|_| DragGhost {
                    title: drag.title.clone(),
                })
            })
            .when(!in_folder, |d| {
                d.children(project.map(|p| {
                    let sign = match p.kind {
                        ProjectKind::None => no_project_sign(
                            dom_id("monogram", &id),
                            palette.sidebar_muted_foreground.hsla(),
                        ),
                        _ => project_tile(
                            dom_id("monogram", &id),
                            &p.name,
                            p.icon.as_ref(),
                            self.color_of(p),
                            paint.appearance,
                        ),
                    };
                    sign.opacity(if open { 1. } else { 0.7 }).probe()
                }))
            })
            .child(title)
            .when(pinned, |d| {
                d.child(
                    div()
                        .id(dom_id("pin", &id))
                        .flex_shrink_0()
                        .child(
                            Icon::new(IconName::Pin)
                                .with_size(KitSize::Size(px(12.)))
                                .text_color(palette.sidebar_muted_foreground.hsla()),
                        )
                        .probe(),
                )
            })
            .children(subagents)
            .child(
                div()
                    .id(dom_id("slot", &id))
                    .flex()
                    .items_center()
                    .justify_end()
                    // A time keeps its width; a status gives way to the title, down to its icon.
                    .map(|d| match status {
                        Some(_) => d.flex_shrink(1.).min_w(px(STATUS_ICON)),
                        None => d.flex_shrink_0().min_w(px(32.)),
                    })
                    .h(px(SLOT_HEIGHT))
                    .opacity(if cursor { 0. } else { 1. })
                    .group_hover(dom_id("row", &id), |s| s.opacity(0.))
                    .child(slot)
                    .probe(),
            )
            .child(actions)
            .when(cursor, |d| d.child(Self::cursor_ring(palette)));

        let row = row.context_menu(move |menu, window, cx| {
            let act = |sidebar: &gpui_kit::Entity<Sidebar>,
                       f: fn(&mut Sidebar, &str, &mut Window, &mut Context<Sidebar>),
                       id: &str| {
                let (sidebar, id) = (sidebar.clone(), id.to_string());
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                    sidebar.update(cx, |s, cx| f(s, &id, window, cx));
                }
            };
            let mut menu = menu
                .item(
                    PopupMenuItem::new("Rename")
                        .icon(Icon::new(IconName::Pencil))
                        .on_click(act(&menu_sidebar, Sidebar::start_rename_thread, &menu_id)),
                )
                .item(
                    PopupMenuItem::new(if pinned { "Unpin" } else { "Pin" })
                        .icon(Icon::new(if pinned {
                            IconName::PinOff
                        } else {
                            IconName::Pin
                        }))
                        .on_click(act(
                            &menu_sidebar,
                            |s, id, _, cx| s.toggle_pin(id, cx),
                            &menu_id,
                        )),
                )
                .item(
                    PopupMenuItem::new("Archive")
                        .icon(Icon::new(IconName::Archive))
                        .on_click(act(
                            &menu_sidebar,
                            |s, id, _, cx| s.archive(id, cx),
                            &menu_id,
                        )),
                );
            if !move_targets.is_empty() {
                let (sidebar, id, targets) =
                    (menu_sidebar.clone(), menu_id.clone(), move_targets.clone());
                menu = menu.submenu_with_icon(
                    Some(Icon::new(IconName::FolderOpen)),
                    "Move to project",
                    window,
                    cx,
                    move |m, _, _| {
                        targets.iter().fold(m, |m, (project, name)| {
                            let (sidebar, id, project) =
                                (sidebar.clone(), id.clone(), project.clone());
                            m.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                                sidebar.update(cx, |s, cx| s.move_to_project(&id, &project, cx));
                            }))
                        })
                    },
                );
            }
            menu.separator()
                .item(
                    PopupMenuItem::new("Copy thread ID")
                        .icon(Icon::new(IconName::Copy))
                        .on_click(act(
                            &menu_sidebar,
                            |s, id, _, cx| s.copy_thread_id(id, cx),
                            &menu_id,
                        )),
                )
                .separator()
                .item(
                    PopupMenuItem::new("Delete…")
                        .icon(Icon::new(IconName::Trash))
                        .on_click(act(
                            &menu_sidebar,
                            |s, id, _, cx| s.request_delete(id, cx),
                            &menu_id,
                        )),
                )
        });
        // The named element is the outer one (a context menu wraps the row).
        div()
            .id(dom_id("thread", &id))
            .flex_shrink_0()
            .w_full()
            .child(row)
            .probe()
            .into_any_element()
    }

    /// One of a row's hover buttons (20 px, muted ghost).
    fn row_button(
        &self,
        id: &'static str,
        icon: IconName,
        tip: &'static str,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Button {
        icon_button(id, icon, tip)
            .pointer_only()
            .variant(Variant::GhostMuted)
            .size(button::Size::Micro)
            .hover_fill(self.button_hover)
            .on_click(on_click)
    }

    fn folder_header(
        &self,
        project: &ProjectItem,
        group: &Group,
        first: bool,
        paint: &Paint,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = &paint.palette;
        let id = project.id.clone();
        let cursor = paint.cursor == Some(RowKey::Folder(id.clone()));
        let hover = palette.sidebar_row_hover.hsla();
        let user = project.kind == ProjectKind::User;
        // An automatic project has the menu too (CP11.8): renaming it or changing its icon makes
        // it the user's.
        let named = project.kind != ProjectKind::None;
        let droppable = project.path.is_some() || user;
        let color = self.color_of(project);
        let group_name = dom_id("folder-group", &id);
        let name: AnyElement = match self.renaming_project(&id) {
            Some(input) => div()
                .id(dom_id("rename", &id))
                .field_menu_then(input, commit_rename(cx.entity()))
                .flex_1()
                .min_w_0()
                // Zed's rename (`project_panel`): an inset field with a border, on the
                // editor's background; the text a few pixels in from where the name was.
                .ml(px(-4.))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(radius::SM)
                .border_1()
                .border_color(palette.ring.hsla())
                .bg(palette.background.hsla())
                .overflow_hidden()
                .child(
                    div().flex_1().min_w_0().ml(px(3.) - RENAME_PAD).child(
                        Input::new(input)
                            .aria_label("Project name")
                            .appearance(false),
                    ),
                )
                .probe()
                .into_any_element(),
            None => div()
                .id(dom_id("name", &id))
                // Its own width, cut short when the row has no room: the dot follows the text.
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .weight_medium()
                .text_color(palette.sidebar_foreground.with_alpha(230).hsla())
                .child(project.name.clone())
                .probe_text(project.name.clone())
                .into_any_element(),
        };
        let count = (group.collapsed && group.total > 0).then(|| {
            div()
                .id(dom_id("count", &id))
                .flex_shrink_0()
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.sidebar_muted_foreground.hsla())
                .group_hover(group_name.clone(), |s| s.opacity(0.))
                .child(group.total.to_string())
                .probe()
        });
        let has_dot = group.dot.is_some();
        let dot = group.dot.map(|dot| {
            div()
                .id(dom_id("dot", &id))
                .flex_shrink_0()
                .size(px(6.))
                .rounded_full()
                .bg(dot_color(dot, palette).hsla())
                .probe()
        });
        let chevron = Icon::new(if group.collapsed {
            IconName::ChevronRight
        } else {
            IconName::ChevronDown
        })
        .with_size(KitSize::Size(px(12.)))
        .text_color(palette.sidebar_muted_foreground.hsla());
        let new_thread = div()
            .id(dom_id("new-thread-slot", &id))
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(SLOT_RIGHT))
            .flex()
            .items_center()
            .gap(px(2.))
            .opacity(if cursor { 1. } else { 0. })
            .group_hover(group_name.clone(), |s| s.opacity(1.))
            .when(user, |d| {
                let id = id.clone();
                d.child(
                    // A gear, as t3code's project settings button (`Sidebar.tsx`, "Project
                    // settings for …") and this row's menu entry: the pencil it had looked too
                    // much like the new-thread button beside it (CP8.10).
                    icon_button(
                        "edit-project",
                        IconName::Settings,
                        format!("Edit project {}", project.name),
                    )
                    .pointer_only()
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Xs)
                    .hover_fill(button_hover(palette))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_edit_project(&id, window, cx);
                    })),
                )
            })
            .child({
                let id = id.clone();
                icon_button(
                    "new-thread",
                    IconName::SquarePen,
                    format!("New thread in {}", project.name),
                )
                .pointer_only()
                .variant(Variant::GhostMuted)
                .size(button::Size::Xs)
                .hover_fill(button_hover(palette))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.new_thread(&id, cx);
                }))
            })
            .probe();
        let menu_of = FolderMenu {
            id: id.clone(),
            kind: project.kind,
            color: color.name(),
        };
        let sidebar = cx.entity();
        let tooltip = project.path.clone();

        let on_drop = {
            let pid = id.clone();
            cx.listener(move |this, drag: &DragThread, _, cx| {
                this.move_to_project(&drag.id, &pid, cx);
            })
        };
        let header = div()
            .id("header")
            .named(
                gpui_kit::Role::TreeItem,
                format!("Project {}", project.name),
            )
            .aria_expanded(!group.collapsed)
            .when(cursor, |d| d.aria_active_descendant())
            .group(group_name)
            .relative()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(HEADER_GAP))
            .h(px(crate::design::tokens::scale::space(FOLDER_HEIGHT)))
            .px(px(ROW_PAD))
            .rounded(radius::MD)
            // `text-sm` (the name inherited the sidebar's larger size before the review).
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when(droppable, |d| {
                let primary = palette.primary;
                d.drag_over::<DragThread>(move |s, _, _, _| s.bg(primary.with_alpha(26).hsla()))
                    .on_drop(on_drop)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| {
                        this.focus(window, cx);
                        this.cursor = Some(RowKey::Folder(id.clone()));
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener({
                let id = id.clone();
                move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    if event.click_count() >= 2 && named {
                        this.start_rename_project(&id, window, cx);
                    } else {
                        this.toggle_folder(&id, cx);
                    }
                }
            }))
            .when_some(tooltip, |d, path| {
                d.tip(move |window, cx| {
                    crate::design::tooltip::view(path.clone().into(), None, window, cx)
                })
            })
            .child(match project.kind {
                ProjectKind::None => no_project_sign(
                    dom_id("monogram", &id),
                    palette.sidebar_muted_foreground.hsla(),
                )
                .probe(),
                _ => project_tile(
                    dom_id("monogram", &id),
                    &project.name,
                    project.icon.as_ref(),
                    color,
                    paint.appearance,
                )
                .probe(),
            })
            .child(
                // The name and, right after its text, the closed folder's dot. The pair takes
                // the room left; with a dot, the part after it keeps at least the button slot's
                // width, so the dot (and a name cut short) never goes under the gear or the
                // new-thread button, shown or not.
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(name)
                    .children(dot),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(HEADER_GAP))
                    .when(has_dot, |d| d.min_w(px(slot_clearance(user))))
                    .children(count)
                    .child(
                        div()
                            .id(dom_id("chevron", &id))
                            .flex_shrink_0()
                            .child(chevron)
                            .probe(),
                    ),
            )
            .child(new_thread)
            .when(cursor, |d| d.child(Self::cursor_ring(palette)));

        let header = header.context_menu(move |menu, window, cx| {
            folder_menu(menu, &sidebar, &menu_of, window, cx)
        });
        div()
            .id(dom_id("folder", &id))
            .flex_shrink_0()
            .w_full()
            .when(!first, |d| d.mt(px(8.)))
            .child(header)
            .probe()
            .into_any_element()
    }

    fn more_row(
        &self,
        project: &str,
        hidden: usize,
        paint: &Paint,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = &paint.palette;
        let cursor = paint.cursor == Some(RowKey::More(project.to_string()));
        let hover = palette.sidebar_row_hover.hsla();
        let id = project.to_string();
        div()
            .id(dom_id("more", project))
            .named(
                gpui_kit::Role::TreeItem,
                format!("Show {hidden} more threads"),
            )
            .when(cursor, |d| d.aria_active_descendant())
            .relative()
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(px(28.))
            .pl(px(ROW_INSET))
            .pr(px(ROW_PAD))
            .rounded(radius::MD)
            .cursor_pointer()
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(palette.sidebar_muted_foreground.hsla())
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| this.show_more(&id, cx)))
            .child(format!("Show {hidden} more"))
            .when(cursor, |d| d.child(Self::cursor_ring(palette)))
            .probe()
            .into_any_element()
    }

    fn note_row(&self, id: SharedString, text: String, paint: &Paint) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(px(28.))
            .pl(px(ROW_INSET))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(paint.palette.sidebar_muted_foreground.hsla())
            .child(text.clone())
            .probe_text(text)
            .into_any_element()
    }

    fn pinned_label(&self, paint: &Paint) -> AnyElement {
        let palette = &paint.palette;
        div()
            .id("pinned-label")
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(8.))
            .h(px(24.))
            .px(px(ROW_PAD))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .weight_medium()
            .text_color(palette.sidebar_foreground.with_alpha(204).hsla())
            .child("Pinned")
            .child(
                div()
                    .h(px(1.))
                    .flex_1()
                    .bg(palette.sidebar_foreground.with_alpha(64).hsla()),
            )
            .probe()
            .into_any_element()
    }

    /// A thin line across the sidebar (CP8.10): under the search row, so the list's fade never
    /// lies over the first project, and between the pinned threads and the projects. The
    /// sidebar's border colour, as its right edge; t3code's `SidebarSeparator` (`mx-2`).
    fn divider(id: &'static str, palette: &Palette) -> Stateful<Div> {
        div()
            .id(id)
            .flex_shrink_0()
            .h(px(1.))
            .mx(px(8.))
            .bg(palette.sidebar_border.hsla())
    }

    // --- regions ------------------------------------------------------------------------------

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("sidebar-header")
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(8.))
            .h(px(titlebar::HEIGHT))
            .px(px(10.))
            .child(
                icon_button(
                    "toggle-sidebar",
                    IconName::PanelLeft,
                    "Toggle sidebar (Ctrl+B)",
                )
                .variant(Variant::Ghost)
                .size(button::Size::Sm)
                .hover_fill(self.button_hover)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::ToggleSidebar))),
            )
            .child(
                // The name alone: the app's icon is in the taskbar, not here (v0.5.1).
                div()
                    .id("brand")
                    .flex()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Athena"),
            )
            .child(
                div()
                    .id("sidebar-drag")
                    .flex_1()
                    .h_full()
                    .window_control_area(gpui_kit::WindowControlArea::Drag),
            )
            .probe()
            .into_any_element()
    }

    /// The fade over the top or the bottom edge of the list (12 px, the sidebar's colour). It
    /// stops short of the sides by the focus ring's width, so the ring the list shows when it has
    /// the keyboard is not painted over (the rows start 8 px in: nothing shows past the fade).
    fn fade(sidebar: Color, bottom: bool) -> Div {
        let (from, to) = (sidebar.with_alpha(0).hsla(), sidebar.hsla());
        let ring = crate::design::a11y::RING_WIDTH;
        div()
            .absolute()
            .left(px(ring))
            .right(px(ring))
            .h(px(12.))
            .map(|d| if bottom { d.bottom_0() } else { d.top_0() })
            .bg(if bottom {
                gpui_kit::linear_gradient(
                    180.,
                    gpui_kit::linear_color_stop(from, 0.),
                    gpui_kit::linear_color_stop(to, 1.),
                )
            } else {
                gpui_kit::linear_gradient(
                    180.,
                    gpui_kit::linear_color_stop(to, 0.),
                    gpui_kit::linear_color_stop(from, 1.),
                )
            })
    }

    fn search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let filter_open = self.filter.is_some();
        div()
            .id("sidebar-search")
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(4.))
            .px(px(8.))
            .pb(px(8.))
            .child(div().flex_1().min_w_0().child({
                let this = cx.entity();
                ListRow::new("search", "Search")
                    .icon(IconName::Search)
                    .on_click(move |_, cx| {
                        this.update(cx, |_, cx| cx.emit(SidebarEvent::OpenPalette));
                    })
            }))
            .child(
                icon_button("filter", IconName::ListFilter, "Filter threads (Ctrl+F)")
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Sm)
                    .hover_fill(self.button_hover)
                    .selected(filter_open)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_filter(window, cx))),
            )
            .child(
                icon_button("add-project", IconName::FolderPlus, "New project")
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Sm)
                    .hover_fill(self.button_hover)
                    .on_click(cx.listener(|this, _, window, cx| this.open_new_project(window, cx))),
            )
            .child(
                icon_button("new-thread", IconName::SquarePen, "New thread (Ctrl+N)")
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Sm)
                    .hover_fill(self.button_hover)
                    .on_click(cx.listener(|this, _, _, cx| this.new_thread_here(cx))),
            )
            .probe()
            .into_any_element()
    }

    fn filter_box(&self, paint: &Paint, cx: &mut Context<Self>) -> Option<AnyElement> {
        let filter = self.filter.as_ref()?;
        let palette = &paint.palette;
        Some(
            div()
                .id("filter-row")
                .flex_shrink_0()
                .px(px(8.))
                .pb(px(8.))
                .child(
                    div()
                        .id("filter-box")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(32.))
                        .px(px(10.))
                        .rounded(radius::LG)
                        .border_1()
                        .border_color(palette.sidebar_input.hsla())
                        .child(
                            Icon::new(IconName::Search)
                                .with_size(KitSize::Size(px(14.)))
                                .text_color(palette.sidebar_muted_foreground.hsla()),
                        )
                        .child(
                            div()
                                .id("filter-input")
                                .flex_1()
                                .min_w_0()
                                .field_menu(&filter.input)
                                .child(
                                    Input::new(&filter.input)
                                        .aria_label("Filter threads")
                                        .appearance(false),
                                )
                                .probe(),
                        )
                        .child(
                            icon_button("filter-clear", IconName::Close, "Clear filter (Esc)")
                                .variant(Variant::GhostMuted)
                                .size(button::Size::Micro)
                                .hover_fill(self.button_hover)
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.close_filter(window, cx)
                                    }),
                                ),
                        )
                        .probe(),
                )
                .probe()
                .into_any_element(),
        )
    }

    /// The question over the list: delete a thread, remove a project (or why it can't be yet).
    fn confirm_card(&self, paint: &Paint, cx: &mut Context<Self>) -> Option<AnyElement> {
        let confirm = self.confirm.as_ref()?;
        let palette = &paint.palette;
        let danger = matches!(confirm.kind, ConfirmKind::DeleteThread(_));
        // "Stop it first" only closes: one button.
        let asks = !matches!(confirm.kind, ConfirmKind::StopFirst(_));
        Some(
            div()
                .id("confirm-layer")
                // a11y: the backdrop; Escape and Cancel do the same.
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(12.))
                .bg(palette.sidebar.with_alpha(204).hsla())
                .occlude()
                // The key that asked (Delete, Enter) let go: Enter may answer now.
                .on_key_up(cx.listener(|this, _: &gpui_kit::KeyUpEvent, _, _| {
                    this.confirm_armed = true;
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.cancel_confirm(cx)),
                )
                .child(
                    div()
                        .id("confirm")
                        .named(gpui_kit::Role::AlertDialog, confirm.title.clone())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .w_full()
                        .p(px(16.))
                        .rounded(radius::XL)
                        .border_1()
                        .border_color(palette.panel_edge.hsla())
                        .bg(palette.panel_surface.over(palette.background).hsla())
                        .text_color(palette.popover_foreground.hsla())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .id("confirm-title")
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(confirm.title.clone())
                                .probe(),
                        )
                        .child(
                            div()
                                .id("confirm-detail")
                                .text_size(text::XS.size())
                                .line_height(text::XS.line_height())
                                .text_color(palette.muted_foreground.hsla())
                                .child(confirm.detail.clone())
                                .probe(),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .when(asks, |row| {
                                    row.child(
                                        Button::new("confirm-cancel", "Cancel")
                                            .variant(Variant::Outline)
                                            .size(button::Size::Sm)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cancel_confirm(cx)
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("confirm-accept", confirm.accept)
                                        .variant(if danger {
                                            Variant::Destructive
                                        } else {
                                            Variant::Default
                                        })
                                        .size(button::Size::Sm)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.accept_confirm(cx)),
                                        ),
                                ),
                        )
                        .probe()
                        .focus_trap("confirm", &self.modal.handle),
                )
                .probe()
                .into_any_element(),
        )
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.design_theme();
        let (palette, appearance) = (theme.palette, theme.appearance);
        self.button_hover = button_hover(&palette);
        let (snapshot, now_ms, selected, starting) = {
            let model = self.model.read(cx);
            (
                model.snapshot().clone(),
                model.now_ms(),
                model.selected().clone(),
                matches!(model.phase(), crate::model::Phase::Starting),
            )
        };
        let tree: Tree = self.tree(cx);
        // A question asked with the pointer takes Enter at once; one asked from the keyboard
        // after a key is let go (the confirm layer's key-up).
        if self.confirm.is_some() && !window.last_input_was_keyboard() {
            self.confirm_armed = true;
        }
        self.modal
            .sync(self.confirm.is_some(), &self.focus, window, cx);
        let keyboard = window.last_input_was_keyboard() && self.focus.contains_focused(window, cx);
        let paint = Paint {
            palette,
            appearance,
            now_ms,
            selected,
            cursor: if keyboard { self.cursor.clone() } else { None },
        };
        let filter_text = self.filter_text(cx);

        // The list's children, in the order of the keys (the arrow keys scroll to them).
        let mut children: Vec<AnyElement> = Vec::new();
        let mut row_ix = std::collections::HashMap::new();
        {
            let (unread, failed) = {
                let model = self.model.read(cx);
                (model.unread().clone(), model.failed().clone())
            };
            let marks = crate::sidebar::data::Marks {
                unread: Some(&unread),
                failed: Some(&failed),
            };
            if !tree.pinned.is_empty() {
                children.push(self.pinned_label(&paint));
                for id in &tree.pinned {
                    if let Some(thread) = snapshot.thread(id) {
                        row_ix.insert(RowKey::Thread(id.clone()), children.len());
                        let project = snapshot.project(&thread.project);
                        children.push(
                            self.thread_row(thread, project, false, &paint, &snapshot, &marks, cx),
                        );
                    }
                }
                // The pinned threads end with a line (CP8.10), shown only when folders follow.
                if !tree.groups.is_empty() {
                    children.push(
                        div()
                            .id("pinned-divider-row")
                            .flex_shrink_0()
                            .py(px(6.))
                            .child(Self::divider("pinned-divider", &palette).probe())
                            .probe()
                            .into_any_element(),
                    );
                }
            }
            let mut first = true;
            for group in tree.groups.iter() {
                let Some(project) = snapshot.project(&group.project) else {
                    continue;
                };
                row_ix.insert(RowKey::Folder(group.project.clone()), children.len());
                // The first header has no space above it: the list's padding or the pinned
                // threads' line is there.
                children.push(self.folder_header(project, group, first, &paint, cx));
                first = false;
                if group.collapsed {
                    continue;
                }
                if group.threads.is_empty() && filter_text.trim().is_empty() {
                    // The group counts its unpinned threads: one with none of those may
                    // still have threads, up in "Pinned".
                    let pinned = snapshot.threads.iter().any(|t| t.project == group.project);
                    let note = if pinned {
                        "All threads are pinned"
                    } else {
                        "No threads yet"
                    };
                    children.push(self.note_row(
                        dom_id("empty", &group.project),
                        note.to_string(),
                        &paint,
                    ));
                }
                for id in &group.threads {
                    if let Some(thread) = snapshot.thread(id) {
                        row_ix.insert(RowKey::Thread(id.clone()), children.len());
                        children.push(self.thread_row(
                            thread,
                            Some(project),
                            true,
                            &paint,
                            &snapshot,
                            &marks,
                            cx,
                        ));
                    }
                }
                if group.hidden > 0 {
                    row_ix.insert(RowKey::More(group.project.clone()), children.len());
                    children.push(self.more_row(&group.project, group.hidden, &paint, cx));
                }
            }
        }
        let empty_text = if starting {
            None
        } else if !filter_text.trim().is_empty() && tree.matches == 0 {
            Some(format!("No threads match “{}”", filter_text.trim()))
        } else if snapshot.is_empty() {
            Some("No threads yet. Add a project to start.".to_string())
        } else {
            None
        };
        if let Some(text) = empty_text {
            children.push(
                div()
                    .id("list-empty")
                    .px(px(ROW_PAD))
                    .py(px(12.))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.sidebar_muted_foreground.hsla())
                    .child(text)
                    .probe()
                    .into_any_element(),
            );
        }
        self.row_ix = row_ix;

        let filter_box = self.filter_box(&paint, cx);
        let confirm = self.confirm_card(&paint, cx);
        let header = self.header(cx);
        let search = self.search_row(cx);

        div()
            .id("sidebar")
            // Before `track_focus`, so the dump sees the focus (as for the other lists).
            .probe()
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .control(
                gpui_kit::Role::Tree,
                "Projects and threads",
                palette.ring.hsla(),
            )
            .on_action(
                cx.listener(|this, _: &keys::NextRow, window, cx| this.on_move(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &keys::PreviousRow, window, cx| {
                this.on_move(false, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &keys::FirstRow, window, cx| this.on_jump(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::LastRow, window, cx| this.on_jump(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::ActivateRow, window, cx| this.on_activate(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::ExpandRow, window, cx| {
                    this.on_fold(false, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &keys::CollapseRow, window, cx| {
                    this.on_fold(true, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &keys::RenameRow, window, cx| this.on_rename(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::DeleteRow, window, cx| this.on_delete(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::FocusFilter, window, cx| this.open_filter(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &keys::CancelSidebar, window, cx| this.on_cancel(window, cx)),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette.sidebar.hsla())
            .text_color(palette.sidebar_foreground.hsla())
            .border_r_1()
            .border_color(palette.sidebar_border.hsla())
            .child(header)
            .child(search)
            .children(filter_box)
            // The search area ends with a line and the list starts below it (CP8.10: the fade lay
            // over the first project).
            .child(Self::divider("search-divider", &palette).probe())
            .child(
                // t3code's `SidebarContent`: a scroll area whose edges fade (`scrollFade`,
                // 0.75rem) so a row cut by the end of the list fades out instead of being sliced
                // mid-glyph against the window's edge; the group's padding lets the last row scroll clear.
                div()
                    .id("threads-area")
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("threads")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .gap(px(2.))
                            .px(px(8.))
                            .pt(px(8.))
                            .pb(px(8.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(children)
                            .probe(),
                    )
                    // The top fade only once the list is scrolled: at the top nothing is cut
                    // there, and it lay over the first project (CP8.10).
                    .when(self.scroll.offset().y < px(0.), |d| {
                        d.child(Self::fade(palette.sidebar, false).id("fade-top").probe())
                    })
                    .child(Self::fade(palette.sidebar, true)),
            )
            .children(confirm)
    }
}
