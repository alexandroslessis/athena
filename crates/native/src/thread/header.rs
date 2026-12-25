//! The thread header: what the title bar shows while a thread is open. t3code's header is a
//! breadcrumb in the topbar, next to the panel toggles and the caption buttons (`app-thread-dark.png`:
//! the project's monogram and name, a slash, the thread's title), not a row of the thread area, so
//! this is the title bar's middle ([`crate::titlebar::TitleBar::header`]), and the panel toggles
//! it already has are the toggles (they live in the workspace: they work the right panel there,
//! and show their shortcuts in their tooltips, from [`crate::keymap`]). Since CP10.9 the
//! workspace also puts **Settings and Usage** at the right of the bar, before a thin divider and the
//! toggles, with a thread open or not (so Settings stays reachable on the welcome page and the empty
//! window); the frame subtracts their width from the room it tells this header, so the title is cut
//! before any button is touched.
//!
//! What it shows, left to right:
//! - **The project** (monogram and name, muted; hovered it takes the full colour and a ground; its
//!   tooltip says a click starts a new thread in it, as in t3code, and gives the thread's folder)
//!   and a slash.
//! - **The thread's title**, one button with a chevron that shows while it is hovered, has the
//!   keyboard or its menu is open (its room is always kept, so nothing shifts). A click (or Enter or
//!   Space) opens **the thread's actions menu** under it (rename, pin, branch from the latest reply,
//!   export as Markdown or HTML, copy the id, archive); a right click anywhere on the header opens
//!   the same menu. Entries that cannot be used now are disabled ([`menu_entries`]). A double click
//!   (or the menu's "Rename thread") turns the title into a field; Enter or leaving the field
//!   commits, Escape cancels, an empty title is refused with a warning and an unchanged one does
//!   nothing (t3code's `resolveRenameCommit`). A commit is the sidebar's rename: [`Op::Rename`]
//!   through the app model, so the two cannot disagree. The first click of a double click opens the
//!   menu and the second closes it and renames (t3code's `handleTitleDoubleClick`); a single click
//!   on the title while its menu is open only closes it.
//! - **The git branch and status** of the thread's folder: the branch (or "detached HEAD"), ahead
//!   and behind arrows, `+N -M` for the uncommitted lines, a tooltip with the counts. Nothing for
//!   a folder that is not a repository; "folder missing" for one that is gone. Since CP8.2 this
//!   chip shows only while the thread details card ([`super::details`], which has the branch, the
//!   changes against the trunk, Push and the context meter) is not on screen: the frame says so
//!   ([`ThreadHeader::set_git_chip`]).
//! - **The model in use**, read only (the picker is Phase 5).
//!
//! The data ([`HeaderInfo`]) is read by the thread model in the background when the thread opens,
//! when a turn ends and when the window comes back to the front (at most every two seconds): never
//! from `render`, never per frame. The chips leave (the model first, then git) when the window leaves the header
//! no room ([`Chips`]); the title keeps at least 40 px and shows an ellipsis when it must.
//!
//! The actions go through the same seam as everything else: rename, pin and archive are [`Op`]s
//! of the [`AppModel`] (the backend's queue, optimistic list), branch is the turn footer's own
//! operation (`ThreadModel::branch_latest`: `Core::branch` through the latest reply), export is
//! `athena_core::export` over the stored messages (`Backend::export`), written to the file a
//! save dialog picks.
//!
//! t3code: `apps/web/src/components/chat/ChatHeader.tsx` (the breadcrumb, `resolveRenameCommit`,
//! the rename field, the title button with its hover chevron, its menu at the button's lower left
//! corner and its double click, the project button), `hooks/useThreadActionMenu.ts`,
//! `components/GitActionsControl.tsx` (the branch and change counts). References:
//! `app-thread-dark.png` (the breadcrumb), `app-thread-options.png` (the menu),
//! `sidebar-thread-details.png` (branch and "Changes +N -M"), `button-sidebar_toggle-hover.png`
//! (the toggles). Gallery story: `thread-header`.
//!
//! Not copied: the title button has a ground while hovered (t3code's has none); the git state is a
//! chip in the bar while the details card is hidden (t3code has only the card);
//! the parent-thread crumb and the guest-share indicator (we have neither); the menu lacks
//! "Find in thread", "Settle", "Snooze", "Regenerate title", "Mark unread", "Project settings" and
//! "Delete" (the sidebar's confirmed flow is the way to delete).

use crate::design::kit_menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use crate::menu::FieldMenu as _;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use crate::design::tooltip::TipExt as _;
use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, ClipboardItem, Context, Entity, EntityId,
    EventEmitter, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window,
    assets::IconName,
    base::ElementExt as _,
    component::{
        Icon, Sizable as _, Size as KitSize,
        input::{Input, InputEvent, InputState},
    },
    div, point,
    prelude::FluentBuilder as _,
    px,
};

use super::header_data::{
    Chips, Exported, GIT_CHIP_MAX, GitState, HeaderInfo, MODEL_CHIP_MIN, MenuAction, MenuEntry,
    MenuState, RenameOutcome, menu_entries, rename_outcome, title_min_width,
};
use super::model::{ThreadEvent, ThreadModel};
use crate::{
    design::{
        MiddleTruncate, Palette, ToastSpec, toast,
        tokens::{radius, text},
    },
    dev::ProbeExt as _,
    model::AppModel,
    sidebar::{color::ProjectColor, data::Op, project_tile},
    theme::DesignTheme as _,
};

/// The widest the project crumb gets.
const PROJECT_MAX: f32 = 180.;
/// Below this much room the project crumb is its monogram alone (its tooltip still names the project):
/// the name's tail never shrinks, so a long name would push past the buttons at the right of the bar.
/// It was never reached before CP10.9, whose Settings and Usage buttons took 69 px more.
const PROJECT_NAME_ROOM: f32 = 110.;
/// The widest the git and model chips get.
const CHIP_MAX: f32 = 160.;
/// The title field's width while renaming.
const FIELD_WIDTH: f32 = 260.;
/// The room around the project's and the title's own text for the hover ground. The same is taken
/// back as a negative margin, so neither moves for it.
const CRUMB_PAD: f32 = 4.;
/// The chevron beside the title.
const CHEVRON: f32 = 14.;

gpui_kit::actions!(
    athena_thread_header,
    [
        /// Escape in the title field: keep the old title.
        CancelRename
    ]
);

/// The key context of the header (active while the focus is inside it: the title field).
pub const CONTEXT: &str = "ThreadHeader";

/// Registers the header's key binding.
pub fn bind(cx: &mut App) {
    cx.bind_keys([gpui_kit::KeyBinding::new(
        "escape",
        CancelRename,
        Some(CONTEXT),
    )]);
}

/// What the header tells the frame around it.
#[derive(Clone, Debug, PartialEq)]
pub enum HeaderEvent {
    /// A notice to show as a toast.
    Notice(ToastSpec),
    /// The title field closed: the frame takes the keyboard focus back.
    RenameEnded,
}

impl EventEmitter<HeaderEvent> for ThreadHeader {}

/// Where an export is saved: the user's save dialog, or (tests) a fixed answer.
#[derive(Clone)]
enum SavePicker {
    Dialog,
    Fixed(Option<PathBuf>),
}

struct Rename {
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// The open thread's header.
pub struct ThreadHeader {
    app: Entity<AppModel>,
    thread: Entity<ThreadModel>,
    rename: Option<Rename>,
    /// The width the header may use, set by the frame each frame ([`Chips::for_room`]).
    room: f32,
    /// The user's project colours (the sidebar's), set by the frame.
    colors: BTreeMap<String, String>,
    /// Whether the git chip shows: not while the details card, which has the branch, is on screen
    /// (set by the frame).
    git_chip: bool,
    picker: SavePicker,
    /// The title button's Tab stop.
    title_focus: FocusHandle,
    /// Where the title button was last drawn: its menu opens under it.
    title_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The menu the title opened last (it may be gone since).
    title_menu: Option<EntityId>,
    /// The title's menu was up when the press on the title began: that press closes it, so its
    /// click must not open it again.
    title_pressed_open: bool,
    _subscriptions: Vec<Subscription>,
}

impl ThreadHeader {
    /// The header of the thread `thread` is the model of, over the app model (title, project,
    /// pin).
    pub fn new(
        app: Entity<AppModel>,
        thread: Entity<ThreadModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&app, |_, _, cx| cx.notify()),
            cx.observe(&thread, |_, _, cx| cx.notify()),
            cx.subscribe_in(&thread, window, Self::on_thread_event),
            // The window coming forward: the folder may have changed while it was away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.thread
                        .update(cx, |thread, cx| thread.refresh_header_if_stale(cx));
                }
            }),
        ];
        Self {
            app,
            thread,
            rename: None,
            room: f32::INFINITY,
            colors: BTreeMap::new(),
            git_chip: true,
            picker: SavePicker::Dialog,
            title_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            title_bounds: Rc::default(),
            title_menu: None,
            title_pressed_open: false,
            _subscriptions: subscriptions,
        }
    }

    /// Saves exports to `path` (or nowhere: the dialog was cancelled) without asking (tests).
    pub fn set_save_path(&mut self, path: Option<PathBuf>) {
        self.picker = SavePicker::Fixed(path);
    }

    /// The thread model the header reads.
    pub fn thread(&self) -> &Entity<ThreadModel> {
        &self.thread
    }

    /// Tells the header how much width it has (the frame, every frame; no redraw is asked for:
    /// this is called while drawing).
    pub fn set_room(&mut self, room: f32) {
        self.room = room;
    }

    /// The width the frame said the header may use.
    pub fn room(&self) -> f32 {
        self.room
    }

    /// The user's project colours, as the sidebar keeps them (the frame, every frame; copied
    /// only when they differ).
    pub fn set_colors(&mut self, colors: &BTreeMap<String, String>) {
        if &self.colors != colors {
            self.colors = colors.clone();
        }
    }

    /// Tells the header whether to show the git chip (the frame, every frame).
    pub fn set_git_chip(&mut self, shown: bool) {
        self.git_chip = shown;
    }

    /// Whether the title field is open.
    pub fn renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// The title field's state while renaming (tests type into it).
    pub fn rename_input(&self) -> Option<&Entity<InputState>> {
        self.rename.as_ref().map(|r| &r.input)
    }

    // --- what the thread is ------------------------------------------------------------------

    fn session(&self, cx: &App) -> String {
        self.thread.read(cx).session().to_string()
    }

    /// `(title as shown, project id, project name, pinned)` of the open thread.
    fn crumbs(&self, cx: &App) -> Option<Crumbs> {
        let session = self.session(cx);
        let app = self.app.read(cx);
        let snapshot = app.snapshot();
        let thread = snapshot.thread(&session)?;
        let project = snapshot.project(&thread.project);
        Some(Crumbs {
            title: thread.display_title().to_string(),
            project: thread.project.clone(),
            project_name: project.map_or_else(String::new, |p| p.name.clone()),
            icon: project.and_then(|p| p.icon.clone()),
            pinned: thread.pinned,
        })
    }

    /// What decides which menu entries are on.
    pub fn menu_state(&self, cx: &App) -> MenuState {
        let thread = self.thread.read(cx);
        MenuState {
            archived: thread.header().is_some_and(|h| h.archived),
            pinned: self.crumbs(cx).is_some_and(|c| c.pinned),
            renaming: self.rename.is_some(),
            can_branch: thread.can_branch(),
            can_export: thread.has_messages() && !thread.exporting(),
        }
    }

    // --- renaming ----------------------------------------------------------------------------

    /// Turns the title into a field holding it.
    pub fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.is_some() {
            return;
        }
        let Some(crumbs) = self.crumbs(cx) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).context_menu(false));
        input.update(cx, |input, cx| input.set_value(crumbs.title, window, cx));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_rename(window, cx),
                // As the sidebar's (Zed's project panel): a click elsewhere keeps the title; the
                // window losing the focus leaves the field open.
                InputEvent::Blur if window.is_window_active() && !crate::menu::is_open(window, cx) => {
                    this.commit_rename(window, cx)
                }
                _ => {}
            },
        );
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.rename = Some(Rename {
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Enter or leaving the field: renames the thread unless the title is empty (a warning) or
    /// unchanged.
    pub fn commit_rename(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let typed = rename.input.read(cx).value().to_string();
        if let Some(crumbs) = self.crumbs(cx) {
            match rename_outcome(&typed, &crumbs.title) {
                RenameOutcome::Commit(title) => {
                    let id = self.session(cx);
                    // The sidebar's rename: optimistic in the list, then the core's.
                    self.app
                        .update(cx, |app, cx| app.apply(Op::Rename { id, title }, cx));
                }
                RenameOutcome::RejectEmpty => cx.emit(HeaderEvent::Notice(ToastSpec::new(
                    toast::Kind::Warning,
                    "Thread title cannot be empty",
                ))),
                RenameOutcome::Noop => {}
            }
        }
        cx.emit(HeaderEvent::RenameEnded);
        cx.notify();
    }

    /// Escape in the field: the old title stays.
    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            cx.emit(HeaderEvent::RenameEnded);
            cx.notify();
        }
    }

    // --- the actions menu --------------------------------------------------------------------

    /// Does a menu entry (an entry that is off does nothing, whoever asks).
    pub fn run(&mut self, action: MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let allowed = menu_entries(&self.menu_state(cx))
            .iter()
            .any(|e| e.action() == Some(action) && e.enabled());
        if !allowed {
            return;
        }
        let id = self.session(cx);
        match action {
            MenuAction::Rename => self.start_rename(window, cx),
            MenuAction::TogglePin => {
                let pinned = self.crumbs(cx).is_some_and(|c| c.pinned);
                self.app.update(cx, |app, cx| {
                    app.apply(
                        Op::Pin {
                            id,
                            pinned: !pinned,
                        },
                        cx,
                    )
                });
            }
            MenuAction::Branch => self
                .thread
                .update(cx, |thread, cx| thread.branch_latest(cx)),
            MenuAction::Export(format) => self
                .thread
                .update(cx, |thread, cx| thread.export(format, cx)),
            MenuAction::CopyId => cx.write_to_clipboard(ClipboardItem::new_string(id)),
            MenuAction::Archive => {
                // The app model closes the thread; this header goes with it.
                self.app
                    .update(cx, |app, cx| app.apply(Op::Archive { id }, cx));
            }
        }
    }

    /// Whether the menu the title opened is still up.
    fn title_menu_open(&self, window: &Window, cx: &App) -> bool {
        self.title_menu.is_some_and(|id| {
            crate::menu::open_menu(window, cx).is_some_and(|menu| menu.entity_id() == id)
        })
    }

    /// Opens the thread's actions under the title.
    fn open_title_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.menu_state(cx);
        let header = cx.entity();
        let items = menu_entries(&state)
            .into_iter()
            .map(|entry| match entry {
                MenuEntry::Separator => crate::menu::Item::Separator,
                MenuEntry::Item {
                    action,
                    label,
                    enabled,
                } => {
                    let header = header.clone();
                    crate::menu::Item::new(
                        label,
                        icon_of(action, state.pinned),
                        move |window, cx| header.update(cx, |h, cx| h.run(action, window, cx)),
                    )
                    .enabled(enabled)
                }
            })
            .collect();
        let button = self.title_bounds.get();
        let at = point(button.left(), button.bottom() + px(4.));
        if crate::menu::show(items, at, window, cx)
            && let Some(menu) = crate::menu::open_menu(window, cx)
        {
            self.title_menu = Some(menu.entity_id());
            // The chevron goes dark with the menu, however it closed.
            cx.observe_release(&menu, |_, _, cx| cx.notify()).detach();
        }
        cx.notify();
    }

    /// A click on the title (or Enter, Space): the menu; the second of a double click renames.
    fn title_clicked(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press dragged off the title leaves its mark behind: a key is not that press's click.
        let pointer = matches!(event, ClickEvent::Mouse(_));
        let was_open = std::mem::take(&mut self.title_pressed_open) && pointer;
        if event.click_count() >= 2 {
            crate::menu::close(window, cx);
            self.start_rename(window, cx);
        } else if !was_open {
            self.open_title_menu(window, cx);
        }
    }

    fn on_thread_event(
        &mut self,
        _: &Entity<ThreadModel>,
        event: &ThreadEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ThreadEvent::ExportReady(file) => self.save_export(file.clone(), cx),
            ThreadEvent::ExportFailed(why) => cx.emit(HeaderEvent::Notice(
                ToastSpec::new(toast::Kind::Error, "Could not export the thread")
                    .description(why.clone()),
            )),
            _ => {}
        }
    }

    /// Asks where to save the export and writes it there (off the UI thread).
    fn save_export(&mut self, file: Exported, cx: &mut Context<Self>) {
        match self.picker.clone() {
            SavePicker::Fixed(path) => self.write_export(file, path, cx),
            SavePicker::Dialog => {
                let folder = dirs::document_dir()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(|| PathBuf::from("."));
                let picked = cx.prompt_for_new_path(&folder, Some(&file.file_name));
                cx.spawn(async move |this, cx| {
                    let _ = match picked.await {
                        Ok(Ok(path)) => {
                            this.update(cx, |this, cx| this.write_export(file, path, cx))
                        }
                        // The dialog could not open (or went away): say so, write nothing.
                        Ok(Err(error)) => this.update(cx, |_, cx| {
                            cx.emit(HeaderEvent::Notice(
                                ToastSpec::new(
                                    toast::Kind::Error,
                                    "Could not open the save dialog",
                                )
                                .description(format!("{error:#}")),
                            ))
                        }),
                        Err(_) => Ok(()),
                    };
                })
                .detach();
            }
        }
    }

    /// Writes `file` to `path` in the background; `None`: the dialog was cancelled.
    pub fn write_export(&mut self, file: Exported, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(path) = path else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let written = cx
                .background_spawn(async move { write_whole(&target, file.content.as_bytes()) })
                .await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(HeaderEvent::Notice(match written {
                    Ok(()) => ToastSpec::new(toast::Kind::Success, "Thread exported")
                        .description(path.display().to_string()),
                    Err(error) => ToastSpec::new(toast::Kind::Error, "Could not save the file")
                        .description(format!("{}: {error}", path.display())),
                }));
            });
        })
        .detach();
    }
}

/// Writes `bytes` to `path` whole or not at all: into a hidden file beside it, then renamed over
/// it (an existing file the save dialog agreed to replace is only replaced once the new one is
/// complete; a failed write leaves it as it was and removes the partial file).
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".to_string());
    let partial = path.with_file_name(format!(".{name}.athena-partial"));
    let written = std::fs::write(&partial, bytes).and_then(|()| std::fs::rename(&partial, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// The open thread as the breadcrumb names it.
struct Crumbs {
    title: String,
    project: String,
    project_name: String,
    /// The project's icon (CP8.3); `None`: the monogram.
    icon: Option<crate::sidebar::data::ProjectIcon>,
    pinned: bool,
}

/// The menu's icon for an entry.
fn icon_of(action: MenuAction, pinned: bool) -> IconName {
    match action {
        MenuAction::Rename => IconName::Pencil,
        MenuAction::TogglePin if pinned => IconName::PinOff,
        MenuAction::TogglePin => IconName::Pin,
        MenuAction::Branch => IconName::GitBranch,
        MenuAction::Export(_) => IconName::Download,
        MenuAction::CopyId => IconName::Copy,
        MenuAction::Archive => IconName::Archive,
    }
}

/// Fills a popup menu with the thread's actions, as the state is when it opens.
fn build_menu(
    header: &Entity<ThreadHeader>,
    menu: PopupMenu,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let state = header.read(cx).menu_state(cx);
    menu_entries(&state)
        .into_iter()
        .fold(menu, |menu, entry| match entry {
            MenuEntry::Separator => menu.separator(),
            MenuEntry::Item {
                action,
                label,
                enabled,
            } => {
                let header = header.clone();
                menu.item(
                    PopupMenuItem::new(label)
                        .icon(Icon::new(icon_of(action, state.pinned)))
                        .disabled(!enabled)
                        .on_click(move |_, window, cx| {
                            header.update(cx, |h, cx| h.run(action, window, cx));
                        }),
                )
            }
        })
}

/// A small tooltip on a stateful element.
fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView {
    let text: SharedString = text.into();
    move |window, cx| crate::design::tooltip::view(text.clone(), None, window, cx)
}

/// A chip of the bar: a muted, borderless label with an optional icon, `CONTROL - 4` high.
fn chip(id: &'static str, palette: &Palette) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(4.))
        .flex_shrink_0()
        .h(px(20.))
        .px(px(6.))
        .rounded(radius::MD)
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(palette.muted_foreground.hsla())
}

impl ThreadHeader {
    fn project_color(&self, crumbs: &Crumbs) -> ProjectColor {
        self.colors
            .get(&crumbs.project)
            .and_then(|name| ProjectColor::from_name(name))
            .unwrap_or_else(|| ProjectColor::for_name(&crumbs.project_name))
    }

    fn git_chip(&self, info: &HeaderInfo, palette: &Palette) -> Option<AnyElement> {
        match &info.git {
            // Not a repository (or no `git`): nothing to say.
            GitState::NoRepo => None,
            // Git is still being read (CP10.8): the chip comes with it.
            GitState::Pending => None,
            GitState::NoFolder => Some(
                chip("header-git", palette)
                    .text_color(palette.warning_foreground.hsla())
                    .tip(tip(format!("Folder not found: {}", info.cwd)))
                    .child(Icon::new(IconName::TriangleAlert).with_size(KitSize::Size(px(12.))))
                    .child(div().id("label").child("folder missing").probe())
                    .probe()
                    .into_any_element(),
            ),
            GitState::Repo(git) => {
                let detached = git.detached || git.branch.is_none();
                let ink = if detached {
                    palette.warning_foreground
                } else {
                    palette.muted_foreground
                };
                let mut row =
                    chip("header-git", palette)
                        .text_color(ink.hsla())
                        // Shrinks down to its icon, arrows and counts (the branch name is
                        // the part that truncates), never below.
                        .flex_shrink_1()
                        .max_w(px(GIT_CHIP_MAX))
                        .tip(tip(git.tooltip()))
                        .child(div().flex_shrink_0().child(
                            Icon::new(IconName::GitBranch).with_size(KitSize::Size(px(12.))),
                        ))
                        .child(
                            div()
                                .id("branch")
                                .flex()
                                .min_w_0()
                                .max_w(px(CHIP_MAX))
                                .child(MiddleTruncate::new("name", git.branch_label()))
                                .probe(),
                        );
                if let Some(sync) = git.sync_label() {
                    row = row.child(div().id("sync").flex_shrink_0().child(sync).probe());
                }
                if let Some((added, removed)) = git.change_counts() {
                    row = row.child(
                        div()
                            .id("changes")
                            .flex()
                            .flex_shrink_0()
                            .gap(px(4.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                div()
                                    .id("added")
                                    .text_color(palette.success_foreground.hsla())
                                    .child(added)
                                    .probe(),
                            )
                            .child(
                                div()
                                    .id("removed")
                                    .text_color(palette.error_foreground.hsla())
                                    .child(removed)
                                    .probe(),
                            )
                            .probe(),
                    );
                }
                Some(row.probe().into_any_element())
            }
        }
    }

    fn model_chip(&self, info: &HeaderInfo, palette: &Palette) -> Option<AnyElement> {
        let model = info.model_label()?;
        Some(
            chip("header-model", palette)
                .flex_shrink_1()
                .min_w(px(MODEL_CHIP_MIN))
                .max_w(px(CHIP_MAX))
                .tip(tip(info.model_tooltip()))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::Bot).with_size(KitSize::Size(px(12.)))),
                )
                .child(
                    div()
                        .id("model-name")
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(model.to_string())
                        .probe(),
                )
                .probe()
                .into_any_element(),
        )
    }
}

impl Render for ThreadHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let appearance = cx.design_theme().appearance;
        let Some(crumbs) = self.crumbs(cx) else {
            return div().id("thread-header").into_any_element();
        };
        let this = cx.entity();
        let chips = Chips::for_room(self.room);
        let info = self.thread.read(cx).header().cloned();
        let folder = info.as_ref().map(|i| i.cwd.clone()).unwrap_or_default();

        // The title is lit and shows its chevron while its menu is up, and for the keyboard.
        let menu_open = self.title_menu_open(window, cx);
        let keyboard = window.last_input_was_keyboard() && self.title_focus.is_focused(window);

        // The project crumb: monogram and name; a click starts a thread in the project.
        let project = {
            let color = self.project_color(&crumbs);
            let project_id = crumbs.project.clone();
            let name = if crumbs.project_name.is_empty() {
                "No project".to_string()
            } else {
                crumbs.project_name.clone()
            };
            let hint = match folder.as_str() {
                "" => format!("New thread in {name}"),
                folder => format!("New thread in {name} · {folder}"),
            };
            let app = self.app.clone();
            div()
                .id("header-project")
                .control(gpui_kit::Role::Button, hint.clone(), palette.ring.hsla())
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .h(px(24.))
                .max_w(px(PROJECT_MAX + 2. * CRUMB_PAD))
                .px(px(CRUMB_PAD))
                .mx(px(-CRUMB_PAD))
                .rounded(radius::SM)
                .cursor_pointer()
                .text_color(palette.muted_foreground.hsla())
                .hover(move |s| {
                    s.bg(palette.accent.hsla())
                        .text_color(palette.foreground.hsla())
                })
                .tip(tip(hint))
                .on_click(move |_, _, cx| {
                    app.update(cx, |app, cx| app.new_thread(&project_id, cx));
                })
                .child(
                    project_tile("monogram", &name, crumbs.icon.as_ref(), color, appearance)
                        .probe(),
                )
                .when(self.room >= PROJECT_NAME_ROOM, |d| {
                    d.child(
                        div()
                            .id("project-name")
                            .flex()
                            .min_w_0()
                            .child(MiddleTruncate::new("name", name))
                            .probe(),
                    )
                })
                .probe()
        };

        let separator = div()
            .id("header-sep")
            .flex_shrink_0()
            .text_color(palette.muted_foreground.hsla())
            .child("/")
            .probe();

        // The title: a button with a chevron (the actions menu), or the field while renaming.
        let title: AnyElement = match &self.rename {
            Some(rename) => div()
                .id("header-title-field")
                .field_menu_then(&rename.input, {
                    let header = this.clone();
                    move |window, cx| header.update(cx, |h, cx| h.commit_rename(window, cx))
                })
                .flex_1()
                .min_w(px(120.))
                .max_w(px(FIELD_WIDTH))
                .h(px(28.))
                // Kit's field is taller than the box: centred, or its text sits lower than the
                // text beside it (as in the sidebar's rename).
                .flex()
                .items_center()
                .rounded(radius::SM)
                .border_1()
                .border_color(palette.ring.hsla())
                // Zed's rename field: inset, on the editor's background.
                .bg(palette.background.hsla())
                .overflow_hidden()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.foreground.hsla())
                .child(
                    div()
                        .id("header-title-input")
                        .flex_1()
                        .min_w_0()
                        .child(
                            Input::new(&rename.input)
                                .aria_label("Thread title")
                                .appearance(false),
                        )
                        .probe(),
                )
                .probe()
                .into_any_element(),
            None => div()
                .id("header-title-wrap")
                .flex()
                .items_center()
                .flex_1()
                // The title keeps a fair share before the project crumb gives up its width
                // ([`title_min_width`]: CP4.3 review, a long title was cut to a bare "...").
                .min_w(px(title_min_width(
                    &crumbs.title,
                    self.room - chips.reserved(),
                )))
                .child(
                    div()
                        .id("header-title")
                        .control(
                            gpui_kit::Role::Button,
                            format!("Thread title: {}", crumbs.title),
                            palette.ring.hsla(),
                        )
                        // Probed before the focus is tracked, so the dump sees the focus.
                        .probe()
                        .track_focus(&self.title_focus)
                        .group("header-title")
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .h(px(24.))
                        .px(px(CRUMB_PAD))
                        .ml(px(-CRUMB_PAD))
                        .rounded(radius::SM)
                        .cursor_pointer()
                        .hover(move |s| s.bg(palette.accent.hsla()))
                        .when(menu_open, |d| d.bg(palette.accent.hsla()))
                        .tip(tip(crumbs.title.clone()))
                        .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                            this.title_pressed_open = this.title_menu_open(window, cx);
                        }))
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.title_clicked(event, window, cx);
                        }))
                        .on_prepaint({
                            let bounds = self.title_bounds.clone();
                            move |drawn, _, _| bounds.set(drawn)
                        })
                        .child(
                            div()
                                .id("header-title-text")
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.foreground.hsla())
                                .child(crumbs.title.clone())
                                .probe_text(crumbs.title.clone()),
                        )
                        .child(
                            div()
                                .id("header-title-chevron")
                                .flex_shrink_0()
                                .size(px(CHEVRON))
                                .text_color(palette.muted_foreground.hsla())
                                .opacity(0.)
                                .group_hover("header-title", |s| s.opacity(1.))
                                .when(menu_open || keyboard, |d| d.opacity(1.))
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .with_size(KitSize::Size(px(CHEVRON))),
                                )
                                .probe(),
                        ),
                )
                .probe()
                .into_any_element(),
        };

        let context_header = this;
        let content = div()
            .id("thread-header-row")
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &CancelRename, _, cx| this.cancel_rename(cx)))
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .h_full()
            .pl(px(12.))
            .pr(px(8.))
            .child(project)
            .child(separator)
            .child(title)
            .when_some(
                (chips.git && self.git_chip)
                    .then(|| info.as_ref().and_then(|i| self.git_chip(i, &palette)))
                    .flatten(),
                |row, chip| row.child(chip),
            )
            .when_some(
                chips
                    .model
                    .then(|| info.as_ref().and_then(|i| self.model_chip(i, &palette)))
                    .flatten(),
                |row, chip| row.child(chip),
            )
            // A right click anywhere on the header opens the same menu as the title.
            .context_menu(move |menu, _, cx| build_menu(&context_header, menu, cx));
        div()
            .id("thread-header")
            .flex()
            .items_center()
            .min_w_0()
            .h_full()
            .child(content)
            .probe()
            .into_any_element()
    }
}
