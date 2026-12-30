//! The new-thread screen's folder and branch (CP12.10): a row under the message box, and the
//! details card the title bar's button opens there.
//!
//! The row has the **folder** on the left, which opens the list of projects (picking one moves the
//! new thread there, with what was typed), and the **branch** on the right, which opens the branch
//! list ([`super::branch_menu`]) on the project's primary folder, where the thread's first message
//! will run. The mode stays in the message box. A checkout is refused while a thread runs in that
//! folder, as on a thread's own branch row. "No project" and a project without a folder have no
//! branch and no card. The folder's git state is read when the screen opens, when the window comes
//! to the front, when the project's folder is changed and after a switch; git never runs on the
//! interface's thread. Send is held while a switch runs ([`NewThreadEvent::CheckingOut`]).
//!
//! The card ([`DraftCard`]) has what a folder without a thread can offer: "Open in", the branch and
//! the changes (not clickable: the diff tab is a thread's). Its rows are the thread card's
//! ([`super::details`]). It is shown only when asked for, over the screen.
//!
//! t3code: `apps/web/src/components/BranchToolbar.tsx` (the row under the composer of a draft),
//! `chat/ThreadDetailsCard.tsx` (the card of a draft). Reference: `new-thread-composer-row.png`.
//! Gallery stories: `new-thread`.

use std::rc::Rc;

use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Subscription,
    Window,
    assets::IconName,
    component::{
        Disableable as _, Sizable as _, Size as KitSize,
        button::{Button as KitButton, ButtonCustomVariant, ButtonVariants as _},
        popover::Popover,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::branch_menu::{BranchMenu, BranchMenuEvent, Place};
use super::details::{
    self, WIDTH, changes_line, checkout_advice, open_in_row, row_frame, row_icon, section,
};
use super::header_data::{DraftPlace, GitState, GitSummary};
use super::selector::{self, SplitIds};
use crate::design::tooltip::TipExt as _;
use crate::design::{
    Palette, Panel,
    a11y::AccessibleExt as _,
    kit_menu::{DropdownMenu as _, PopupMenuItem},
    toast::{self, ToastSpec},
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::model::AppModel;
use crate::settings::editor::{Editor, default_choice, unavailable};
use crate::sidebar::data::{NO_PROJECT, NO_PROJECT_LABEL, ProjectKind};
use crate::theme::DesignTheme as _;

/// The height of the row under the message box. It is kept while git is read, so nothing moves.
pub const ROW_HEIGHT: f32 = 34.;
/// The widest the folder's and the branch's names get before they are cut.
const NAME_MAX: f32 = 240.;

const CARD_BRANCH: SplitIds = SplitIds {
    split: "draft-branch-split",
    chevron: "draft-branch-chevron",
    hairline: "draft-branch-hairline",
    group: "draft-branch-group",
};

/// What the screen tells the workspace.
#[derive(Clone, Debug)]
pub enum NewThreadEvent {
    /// Start the new thread in this project instead.
    Pick(String),
    /// A branch is being checked out (`true`), or that has ended.
    CheckingOut(bool),
    Notice(ToastSpec),
}

/// Where the branch list was opened from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Row,
    Card,
}

/// The new-thread screen's folder and branch.
pub struct NewThreadRow {
    app: Entity<AppModel>,
    project: String,
    /// The folder and its git state; `None` while it is read the first time.
    place: Option<DraftPlace>,
    branch_menu: Option<(At, Entity<BranchMenu>)>,
    branch_subscription: Option<Subscription>,
    /// A checkout is running: the branch it goes to.
    switching: Option<String>,
    /// The card's "Choose editor" menu is open.
    editor_menu: bool,
    /// The row's list of projects is open.
    folder_menu: bool,
    /// The project's primary folder as the list last had it: a change of it is read again.
    listed_folder: Option<String>,
    /// The number of the last read asked for: an older answer is dropped.
    reads: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NewThreadEvent> for NewThreadRow {}

impl NewThreadRow {
    /// The row of the new thread in `project`.
    pub fn new(
        app: Entity<AppModel>,
        project: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            // The project's folders may be edited while its screen is open.
            cx.observe(&app, |this, _, cx| {
                let folder = this.folder_in_list(cx);
                if folder != this.listed_folder {
                    this.listed_folder = folder;
                    this.read(cx);
                }
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read(cx);
                }
            }),
        ];
        let mut row = Self {
            app,
            project,
            place: None,
            branch_menu: None,
            branch_subscription: None,
            switching: None,
            editor_menu: false,
            folder_menu: false,
            listed_folder: None,
            reads: 0,
            _subscriptions: subscriptions,
        };
        row.listed_folder = row.folder_in_list(cx);
        row.read(cx);
        row
    }

    fn folder_in_list(&self, cx: &App) -> Option<String> {
        let snapshot = self.app.read(cx).snapshot();
        snapshot.project(&self.project).and_then(|p| p.path.clone())
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    /// A checkout runs.
    pub fn switching(&self) -> bool {
        self.switching.is_some()
    }

    /// The folder and git state, as last read.
    pub fn place(&self) -> Option<&DraftPlace> {
        self.place.as_ref()
    }

    pub fn branch_menu(&self) -> Option<(At, &Entity<BranchMenu>)> {
        self.branch_menu.as_ref().map(|(at, menu)| (*at, menu))
    }

    /// One of the lists is open (it may reach past the card).
    pub fn has_menu(&self) -> bool {
        self.branch_menu.is_some() || self.editor_menu || self.folder_menu
    }

    /// Reads the folder and its git state in the background.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        let project = self.project.clone();
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let place = cx
                .background_spawn(async move { backend.draft_place(&project) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.reads == read {
                    this.place = Some(place);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn git(&self) -> Option<&GitSummary> {
        match &self.place.as_ref()?.git {
            GitState::Repo(git) => Some(git),
            _ => None,
        }
    }

    fn branch_label(&self) -> Option<String> {
        let git = self.git()?;
        Some(match &self.switching {
            Some(name) => format!("Switching to {name}…"),
            None => git.branch_label(),
        })
    }

    /// Opens or closes the branch list at `at`. Closing from the other place leaves it.
    pub fn set_branch_menu(
        &mut self,
        at: At,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self
            .branch_menu
            .as_ref()
            .is_some_and(|(open_at, _)| *open_at == at);
        if !open {
            if here {
                self.branch_menu = None;
                cx.notify();
            }
            return;
        }
        if here || self.switching.is_some() {
            return;
        }
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        let now = self.app.read(cx).now_ms();
        let place = Place::Project(self.project.clone());
        let menu = cx.new(|cx| BranchMenu::new(backend, place, now, window, cx));
        self.branch_subscription =
            Some(cx.subscribe(&menu, |this, _, event: &BranchMenuEvent, cx| {
                this.branch_picked(event.clone(), cx);
            }));
        self.branch_menu = Some((at, menu));
        cx.notify();
    }

    fn branch_picked(&mut self, event: BranchMenuEvent, cx: &mut Context<Self>) {
        self.branch_menu = None;
        cx.notify();
        let name = match &event {
            BranchMenuEvent::Switch { name, .. } | BranchMenuEvent::Create { name, .. } => {
                name.clone()
            }
            BranchMenuEvent::Dismiss => return,
        };
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        if self.switching.is_some() {
            return;
        }
        self.switching = Some(name);
        cx.emit(NewThreadEvent::CheckingOut(true));
        let created = matches!(event, BranchMenuEvent::Create { .. });
        let project = self.project.clone();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    let made = match event {
                        BranchMenuEvent::Switch { name, remote } => {
                            backend.switch_project_branch(&project, &name, remote)
                        }
                        BranchMenuEvent::Create { name, base } => {
                            backend.create_project_branch(&project, &name, base.as_deref())
                        }
                        BranchMenuEvent::Dismiss => Ok(()),
                    };
                    (made, backend.draft_place(&project))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (made, place) = made;
                this.switching = None;
                // A read started before the checkout ended says what was, not what is.
                this.reads += 1;
                this.place = Some(place);
                if let Err(why) = made {
                    let title = if created {
                        "Could not create the branch"
                    } else {
                        "Could not switch branches"
                    };
                    cx.emit(NewThreadEvent::Notice(
                        ToastSpec::new(toast::Kind::Error, title).description(refusal(&why)),
                    ));
                }
                // Last: a row left for another screen is dropped on it.
                cx.emit(NewThreadEvent::CheckingOut(false));
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the folder in `editor`, else the default one (the card's "Open in", `Ctrl+O`).
    pub fn open_with(&mut self, editor: Option<Editor>, cx: &mut Context<Self>) {
        let Some(backend) = self.app.read(cx).backend() else {
            return;
        };
        let project = self.project.clone();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { backend.open_draft_folder(&project, editor) })
                .await;
            let _ = this.update(cx, |_, cx| {
                if let Err(why) = made {
                    cx.emit(NewThreadEvent::Notice(
                        ToastSpec::new(toast::Kind::Error, "Could not open the folder")
                            .description(why),
                    ));
                }
            });
        })
        .detach();
    }

    /// The projects the folder button lists, in the sidebar's order, "No project" last: id and
    /// name.
    pub fn projects(&self, cx: &App) -> Vec<(String, String)> {
        let snapshot = self.app.read(cx).snapshot();
        let mut list: Vec<(String, String)> = snapshot
            .projects
            .iter()
            .filter(|p| p.kind != ProjectKind::None)
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        list.push((NO_PROJECT.to_string(), NO_PROJECT_LABEL.to_string()));
        list
    }

    fn chip(
        &self,
        id: &'static str,
        icon: IconName,
        label: String,
        palette: &Palette,
        cx: &App,
    ) -> KitButton {
        let tint = ButtonCustomVariant::new(cx)
            .foreground(palette.muted_foreground.hsla())
            .hover(palette.accent.hsla());
        KitButton::new(id)
            .custom(tint)
            .with_size(KitSize::Small)
            .icon(icon)
            .label(label)
            .dropdown_caret(true)
    }

    fn folder_button(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let projects = self.projects(cx);
        let here = self.project.clone();
        let name = projects
            .iter()
            .find(|(id, _)| *id == here)
            .map_or(NO_PROJECT_LABEL.to_string(), |(_, name)| name.clone());
        let icon = folder_icon(&here);
        let this = cx.entity();
        let toggled = cx.entity();
        let button = self
            .chip("new-thread-folder-button", icon, name.clone(), palette, cx)
            .accessibility_label(format!("Folder: {name}"))
            .max_w(px(NAME_MAX))
            // Not while this folder is being checked out.
            .disabled(self.switching.is_some())
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let menu = menu
                    .check_side(gpui_kit::component::Side::Right)
                    .min_w(px(200.))
                    .max_h(px(320.))
                    .scrollable(true);
                projects.iter().fold(menu, |menu, (id, name)| {
                    let (this, id) = (this.clone(), id.clone());
                    menu.item(
                        PopupMenuItem::new(name.clone())
                            .icon(gpui_kit::component::Icon::new(folder_icon(&id)))
                            .checked(id == here)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                this.update(cx, |this, cx| {
                                    if this.project != id {
                                        cx.emit(NewThreadEvent::Pick(id));
                                    }
                                });
                            }),
                    )
                })
            })
            .on_open_change(move |open, _, cx| {
                let open = *open;
                toggled.update(cx, |this, cx| {
                    this.folder_menu = open;
                    cx.notify();
                });
            });
        let folder = self.place.as_ref().and_then(|p| p.folder.clone());
        div()
            .id("new-thread-folder")
            .flex()
            .min_w_0()
            .when_some(folder, |d, folder| {
                d.tip(move |window, cx| {
                    crate::design::tooltip::view(folder.clone().into(), None, window, cx)
                })
            })
            .child(button)
            .probe_text(name)
            .into_any_element()
    }

    fn branch_button(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = self.branch_label()?;
        let lit = self
            .branch_menu
            .as_ref()
            .is_some_and(|(at, _)| *at == At::Row);
        let content = self
            .branch_menu
            .as_ref()
            .filter(|_| lit)
            .map(|(_, menu)| menu.clone());
        let button = self
            .chip(
                "new-thread-branch-button",
                IconName::GitBranch,
                label.clone(),
                palette,
                cx,
            )
            .accessibility_label(format!("Branch {label}"))
            .max_w(px(NAME_MAX));
        let this = cx.entity();
        Some(
            div()
                .id("new-thread-branch")
                .flex()
                .min_w_0()
                .child(
                    Popover::new("new-thread-branch-popover")
                        .appearance(false)
                        .anchor(Anchor::TopRight)
                        .open(lit)
                        .on_open_change(move |open, window, cx| {
                            let open = *open;
                            this.update(cx, |this, cx| {
                                this.set_branch_menu(At::Row, open, window, cx)
                            });
                        })
                        .trigger(button)
                        .content(move |_, _, _| match &content {
                            Some(menu) => menu.clone().into_any_element(),
                            None => div().into_any_element(),
                        }),
                )
                .probe_text(label)
                .into_any_element(),
        )
    }

    /// The card's branch row: a split row that opens the list, as a thread's.
    fn card_branch_row(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = self.branch_label()?;
        let git = self.git()?;
        let tooltip = git.tooltip();
        let sync = git.sync_label().filter(|_| self.switching.is_none());
        let lit = self
            .branch_menu
            .as_ref()
            .is_some_and(|(at, _)| *at == At::Card);
        let content = self
            .branch_menu
            .as_ref()
            .filter(|_| lit)
            .map(|(_, menu)| menu.clone());
        let fill = details::hover_fill(cx);
        let part = row_frame("draft-branch", palette)
            .control(
                gpui_kit::Role::Button,
                format!("Branch {label}"),
                palette.ring.hsla(),
            )
            .flex_1()
            .rounded_r_none()
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .tip(move |window, cx| {
                crate::design::tooltip::view(tooltip.clone().into(), None, window, cx)
            })
            .child(row_icon(IconName::GitBranch, palette))
            .child(
                div()
                    .id("draft-branch-name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(label.clone())
                    .probe_text(label),
            )
            .when_some(sync, |row, sync| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .text_color(palette.muted_foreground.hsla())
                        .child(sync),
                )
            })
            .probe();
        let chevron = div().text_color(palette.muted_foreground.hsla()).child(
            gpui_kit::component::Icon::new(IconName::ChevronDown)
                .with_size(KitSize::Size(px(details::CHEVRON))),
        );
        let row = selector::split_row(
            CARD_BRANCH,
            lit,
            part,
            "Switch branch",
            chevron,
            palette,
            cx,
        );
        let this = cx.entity();
        Some(
            selector::popover(
                "draft-branch-popover",
                lit,
                row,
                content,
                move |open, window, cx| {
                    let open = *open;
                    this.update(cx, |this, cx| {
                        this.set_branch_menu(At::Card, open, window, cx)
                    });
                },
            )
            .into_any_element(),
        )
    }

    /// The details card of the new-thread screen; `None` when there is no folder to say
    /// anything about.
    fn card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = cx.design_theme().palette;
        let place = self.place.as_ref()?;
        place.folder.as_ref()?;
        if place.git == GitState::NoFolder {
            return None;
        }
        let (choice, missing, installed) = {
            let app = self.app.read(cx);
            let installed = app.editors().to_vec();
            (
                default_choice(app.editor(), &installed),
                unavailable(app.editor(), &installed),
                installed,
            )
        };
        let (open, menu) = (cx.entity(), cx.entity());
        let open_row = open_in_row(
            &choice,
            &installed,
            missing,
            self.editor_menu,
            &palette,
            Rc::new(move |editor, cx| open.update(cx, |this, cx| this.open_with(editor, cx))),
            Rc::new(move |is_open, cx| {
                menu.update(cx, |this, cx| {
                    this.editor_menu = is_open;
                    if is_open {
                        this.app.update(cx, |app, cx| app.refresh_editors(cx));
                    }
                    cx.notify();
                });
            }),
            cx,
        );
        let mut sections = vec![section("details-workspace", vec![open_row], &palette, true)];
        if let Some(changes) = self.git().map(GitSummary::changes_row) {
            let mut rows: Vec<AnyElement> =
                self.card_branch_row(&palette, cx).into_iter().collect();
            rows.push(changes_line(&changes, &palette, None, cx));
            sections.push(section("details-git", rows, &palette, false));
        }
        Some(
            Panel::card("thread-details")
                .w(px(WIDTH))
                .rounded(radius::XL2)
                .overflow_hidden()
                .children(sections)
                .into_any_element(),
        )
    }
}

/// What a toast says about a checkout git refused: what to do, and git's own words where there is
/// no sentence for them (a toast has no "Details" to put them under).
fn refusal(why: &str) -> String {
    match checkout_advice(why) {
        (says, Some(raw)) if says == details::GIT_REFUSED => raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("hint:"))
            .take(3)
            .collect::<Vec<_>>()
            .join("\n"),
        (says, _) => says,
    }
}

/// The sign of a project in the list and on the button ("No project" has one sign everywhere).
fn folder_icon(project: &str) -> IconName {
    if project == NO_PROJECT {
        IconName::MessageSquare
    } else {
        IconName::Folder
    }
}

impl Render for NewThreadRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        div()
            .id("new-thread-row")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .w_full()
            .h(px(ROW_HEIGHT))
            .pt(px(6.))
            .px(px(12.))
            .text_size(text::XS.size())
            .child(self.folder_button(&palette, cx))
            .children(self.branch_button(&palette, cx))
            .probe()
    }
}

/// The card's view over the row's state (the row and the card are drawn in two places).
pub struct DraftCard {
    row: Entity<NewThreadRow>,
    _subscription: Subscription,
}

impl DraftCard {
    pub fn new(row: Entity<NewThreadRow>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&row, |_, _, cx| cx.notify());
        Self {
            row,
            _subscription: subscription,
        }
    }
}

impl Render for DraftCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = self.row.update(cx, |row, cx| row.card(cx));
        card.unwrap_or_else(|| div().id("thread-details-empty").into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_checkout_says_what_to_do_or_what_git_said() {
        let known = "error: Your local changes would be overwritten by checkout";
        assert_eq!(refusal(known), "Commit or stash your changes, then switch again.");
        let ours = "The branch topic no longer exists.";
        assert_eq!(refusal(ours), ours);
        // No sentence for it, and no "Details" in a toast: git's words.
        let other = "fatal: unable to create file a: Permission denied\nhint: try again";
        assert_eq!(refusal(other), "fatal: unable to create file a: Permission denied");
    }
}
