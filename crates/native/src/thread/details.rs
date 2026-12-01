//! The thread details card: the small glass box at the top right of the thread (CP8.2, the user's
//! trial finding 4). What t3code's card has that this app can do:
//!
//! - **Open in** an editor: the thread's folder in the editor Settings ▸ General chose (Zed, VS
//!   Code, the system's file manager), with a menu arrow to open it in another one this once.
//! - **The branch** (name, commits ahead and behind), **Push** and **Changes vs origin/main
//!   +N -M**, which opens the diff tab. Push (`hermes_core::git_review::push_upstream`) runs only
//!   for a branch that has an upstream and commits ahead of it (else the row is disabled and says
//!   why: up to date, no upstream, no branch), pushes that branch alone to that upstream (never
//!   forced, no tags, never publishing a new branch), and asks for a second click within
//!   [`CONFIRM_WINDOW`] first: a push publishes, a mis-click must cost nothing. Unlike t3code the
//!   row has no menu (its menu holds commit and pull-request actions this card does not have). The data is the header's ([`HeaderInfo`], read in the
//!   background by the thread model when the thread opens, when a turn ends and when the window
//!   comes to the front): this view reads it, never git.
//! - **Context**, a bar and `27k / 200k`: the last model request's prompt against the model's
//!   window, from the composer model's controls. It moved here from the composer's footer.
//!   (Not the turn footer's "243k in": that adds every request of the turn, see
//!   [`super::work::Usage`] and `progress/phase-8.md`.)
//!
//! Not here: t3code's "Add project script" (this app has no project scripts), servers,
//! automations, relationships and pull requests, and the branch picker (the branch row is read
//! only).
//!
//! Where it sits is the workspace's: an overlay over the top right of the thread area, shown by
//! default when the area is wide enough to keep the message lane clear of it, otherwise when the
//! user asks ([`fits_beside_lane`], the toggle in the title bar, `native-ui.json`'s `details`).
//!
//! t3code: `apps/web/src/components/chat/ThreadDetailsCard.tsx` (the glass card, 280 px wide, 12 px
//! from the corner), `ThreadDetailsPanel.tsx` (the sections and their order),
//! `threadDetailsPanelStyles.ts` (32 px rows, 13 px medium text, hover fill, the split row),
//! `ThreadDetailsUsage.tsx` (the context row), `GitActionsControl.tsx` (the Push and Changes
//! rows), `OpenInPicker.tsx`. References: `thread-details-card-dark.jpg` and
//! `app-thread-details_open-maximized-dark.jpg`. Gallery story: `thread-details`.

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _, Size as KitSize,
        button::{Button as KitButton, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::composer::data::{context_label, format_tokens};
use super::header_data::{ChangesRow, GitState, GitSummary, HeaderInfo, PushState};
use super::model::ThreadModel;
use crate::design::a11y::AccessibleExt as _;
use crate::design::{
    MiddleTruncate, Palette, Panel, ToastSpec, toast,
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::model::AppModel;
use crate::settings::editor::Editor;
use crate::theme::DesignTheme as _;

/// The card's width (`THREAD_DETAILS_CARD_WIDTH`).
pub const WIDTH: f32 = 280.;
/// Its distance from the thread area's top and right edges (`THREAD_DETAILS_CARD_GAP`).
pub const GAP: f32 = 12.;
/// A row's height (`h-8`).
const ROW: f32 = 32.;
/// How long a first click on Push waits for the second one that confirms it.
pub const CONFIRM_WINDOW: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether a thread area `area_width` wide has room for the card beside the message lane, which
/// is centred and at most [`super::view::LANE`] wide: the card (and its gap) on both sides, so the
/// lane does not move. Narrower areas show the card only when the user asks, over the lane.
pub fn fits_beside_lane(area_width: f32) -> bool {
    area_width >= super::view::LANE + 2. * (WIDTH + GAP)
}

/// What the details card tells the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailsEvent {
    /// A notice to show as a toast.
    Notice(ToastSpec),
    /// "Changes" was clicked: the right panel opens on the diff.
    OpenDiff,
}

impl EventEmitter<DetailsEvent> for ThreadDetails {}

/// The open thread's details card.
pub struct ThreadDetails {
    app: Entity<AppModel>,
    thread: Entity<ThreadModel>,
    /// A push is running: the row waits.
    pushing: bool,
    /// Push was clicked once (the number of that click): the next click within
    /// [`CONFIRM_WINDOW`] pushes.
    armed: Option<u64>,
    clicks: u64,
    _subscriptions: Vec<Subscription>,
}

impl ThreadDetails {
    /// The card of the thread `thread` is the model of; `composer` is where the context meter is
    /// read (the thread's composer model).
    pub fn new(
        app: Entity<AppModel>,
        thread: Entity<ThreadModel>,
        composer: Option<Entity<crate::thread::ComposerModel>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = vec![
            cx.observe(&app, |_, _, cx| cx.notify()),
            cx.observe(&thread, |_, _, cx| cx.notify()),
        ];
        if let Some(composer) = &composer {
            subscriptions.push(cx.observe(composer, |_, _, cx| cx.notify()));
        }
        Self {
            app,
            thread,
            pushing: false,
            armed: None,
            clicks: 0,
            _subscriptions: subscriptions,
        }
    }

    /// Whether a push is running.
    pub fn pushing(&self) -> bool {
        self.pushing
    }

    /// Opens the thread's folder in `editor` (else the user's choice), in the background, and says
    /// what opened it, or why not.
    pub fn open_with(&mut self, editor: Option<Editor>, cx: &mut Context<Self>) {
        let (backend, session) = match self.backend(cx) {
            Some(pair) => pair,
            None => return,
        };
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { backend.open_folder(&session, editor) })
                .await;
            let _ = this.update(cx, |_, cx| {
                if let Err(why) = made {
                    cx.emit(DetailsEvent::Notice(
                        ToastSpec::new(toast::Kind::Error, "Could not open the folder")
                            .description(why),
                    ));
                }
            });
        })
        .detach();
    }

    /// Whether Push waits for the confirming click.
    pub fn push_armed(&self) -> bool {
        self.armed.is_some()
    }

    /// The Push row was clicked: the first click arms it (the row asks "Click again to push" for
    /// [`CONFIRM_WINDOW`]), the second pushes the branch in the background (git talks to the
    /// network); a toast says how it went and the git state is read again.
    pub fn push(&mut self, cx: &mut Context<Self>) {
        if self.pushing || !self.can_push(cx) {
            return;
        }
        if self.armed.take().is_none() {
            self.clicks += 1;
            let click = self.clicks;
            self.armed = Some(click);
            cx.notify();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CONFIRM_WINDOW).await;
                let _ = this.update(cx, |this, cx| {
                    if this.armed == Some(click) {
                        this.armed = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        let (backend, session) = match self.backend(cx) {
            Some(pair) => pair,
            None => return,
        };
        self.pushing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { backend.git_push(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pushing = false;
                let spec = match made {
                    Ok(done) => ToastSpec::new(toast::Kind::Success, done),
                    Err(why) => ToastSpec::new(toast::Kind::Error, "Could not push the branch")
                        .description(why),
                };
                cx.emit(DetailsEvent::Notice(spec));
                // The commits ahead count changed.
                this.thread.update(cx, |thread, cx| thread.refresh_header(cx));
                cx.notify();
            });
        })
        .detach();
    }

    /// The row opens the diff tab.
    pub fn open_diff(&mut self, cx: &mut Context<Self>) {
        cx.emit(DetailsEvent::OpenDiff);
    }

    /// Whether the push row can be used: a branch with an upstream and commits ahead of it
    /// ([`GitSummary::push_state`]).
    pub fn can_push(&self, cx: &App) -> bool {
        matches!(
            self.thread.read(cx).header().map(|h| &h.git),
            Some(GitState::Repo(git)) if matches!(git.push_state(), PushState::Ready { .. })
        )
    }

    fn backend(&self, cx: &App) -> Option<(std::sync::Arc<dyn crate::model::Backend>, String)> {
        let backend = self.app.read(cx).backend()?;
        Some((backend, self.thread.read(cx).session().to_string()))
    }
}

/// What the "Open in" row says for the editor the user chose.
pub fn open_label(editor: &Editor) -> String {
    match editor {
        Editor::Zed => "Open in Zed".to_string(),
        Editor::VsCode => "Open in VS Code".to_string(),
        Editor::System => "Open in Explorer".to_string(),
        Editor::Auto | Editor::Custom(_) => "Open in editor".to_string(),
    }
}

/// The editors the row's menu offers for a one-time choice: `(label, editor)`.
pub const OPEN_CHOICES: [(&str, Editor); 3] = [
    ("Zed", Editor::Zed),
    ("VS Code", Editor::VsCode),
    ("File Explorer", Editor::System),
];

/// The context row's fill, 0 to 1 (a sliver is always visible once something is known).
pub fn context_ratio(used: usize, max: usize) -> f32 {
    if max == 0 {
        0.
    } else {
        (used as f32 / max as f32).clamp(0., 1.)
    }
}

/// The context row's tooltip: what the numbers are, and what they are not.
pub fn context_tooltip(used: usize, max: usize) -> String {
    format!(
        "{}. The size of the last request's prompt against the model's window: what the next request starts from, not a sum of the turn's requests.",
        context_label(used, max)
    )
}

// --- drawing ---------------------------------------------------------------------------------

/// A section's rows, with the card's inset.
fn section(id: &'static str, rows: Vec<AnyElement>, palette: &Palette, first: bool) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .p(px(6.))
        .when(!first, |d| d.border_t_1().border_color(palette.border.hsla()))
        .children(rows)
        .probe()
        .into_any_element()
}

/// A row's frame: 32 px, 10 px of inside, an icon and what the row says, hover fill.
fn row_frame(id: &'static str, palette: &Palette) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(ROW))
        .w_full()
        .min_w_0()
        .px(px(10.))
        .rounded(radius::LG)
        .text_size(text::SM.size)
        .line_height(text::SM.line_height)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.foreground.hsla().opacity(0.8))
}

fn row_icon(icon: IconName, palette: &Palette) -> AnyElement {
    div()
        .flex_shrink_0()
        .text_color(palette.muted_foreground.hsla())
        .child(Icon::new(icon).with_size(KitSize::Size(px(16.))))
        .into_any_element()
}

impl ThreadDetails {
    /// The "Open in" row: the label and a menu arrow, as one split control.
    fn open_row(&self, editor: &Editor, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let menu_this = this.clone();
        let label = open_label(editor);
        let hover = palette.accent.hsla();
        div()
            .id("details-open-split")
            .flex()
            .items_center()
            .w_full()
            .rounded(radius::LG)
            .child(
                row_frame("details-open", palette)
                    .control(gpui_kit::Role::Button, label.clone(), palette.ring.hsla())
                    .flex_1()
                    .rounded_r_none()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.open_with(None, cx));
                    })
                    .child(row_icon(IconName::ExternalLink, palette))
                    .child(
                        div()
                            .id("details-open-label")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(label.clone())
                            .probe_text(label),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("details-open-menu-slot")
                    .flex_shrink_0()
                    .child(
                        KitButton::new("details-open-menu")
                            .ghost()
                            .small()
                            .icon(IconName::ChevronDown)
                            .accessibility_label("Open in another editor")
                            .dropdown_menu(move |menu, _, _| {
                                OPEN_CHOICES.iter().fold(menu, |menu, (name, editor)| {
                                    let (this, editor) = (menu_this.clone(), editor.clone());
                                    menu.item(PopupMenuItem::new(format!("Open in {name}")).on_click(
                                        move |_, _, cx| {
                                            let editor = editor.clone();
                                            this.update(cx, |this, cx| {
                                                this.open_with(Some(editor), cx)
                                            });
                                        },
                                    ))
                                })
                            }),
                    )
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    /// The branch, then Push, then Changes.
    fn git_rows(
        &self,
        git: &GitSummary,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let detached = git.detached || git.branch.is_none();
        let ink = if detached {
            palette.warning_foreground
        } else {
            palette.foreground.with_alpha(204)
        };
        let branch = row_frame("details-branch", palette)
            .named(gpui_kit::Role::Label, format!("Branch {}", git.branch_label()))
            .text_color(ink.hsla())
            .tooltip(tip(git.tooltip()))
            .child(row_icon(IconName::GitBranch, palette))
            .child(
                div()
                    .id("details-branch-name")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(MiddleTruncate::new("name", git.branch_label()))
                    .probe(),
            )
            .when_some(git.sync_label(), |row, sync| {
                row.child(
                    div()
                        .id("details-sync")
                        .flex_shrink_0()
                        .text_color(palette.muted_foreground.hsla())
                        .child(sync)
                        .probe(),
                )
            })
            .probe()
            .into_any_element();

        let state = git.push_state();
        let ready = matches!(state, PushState::Ready { .. });
        let can_push = ready && !self.pushing;
        let armed = self.armed.is_some() && can_push;
        let push_label = if self.pushing {
            "Pushing...".to_string()
        } else if armed {
            "Click again to push".to_string()
        } else {
            "Push".to_string()
        };
        let note = state.note();
        let hover = palette.accent.hsla();
        let this = cx.entity();
        let mut push = row_frame("details-push", palette).tooltip(tip(state.tooltip()));
        push = if can_push {
            let name = match (&state, armed) {
                (PushState::Ready { upstream, .. }, true) => {
                    format!("Confirm: push {note} to {upstream}")
                }
                (PushState::Ready { upstream, .. }, false) => format!("Push {note} to {upstream}"),
                _ => push_label.clone(),
            };
            push.control(gpui_kit::Role::Button, name, palette.ring.hsla())
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(armed, |row| row.bg(hover))
                .on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| this.push(cx));
                })
        } else {
            push.named(
                gpui_kit::Role::Button,
                format!("{push_label} (not available: {note})"),
            )
            .opacity(0.5)
        };
        let push = push
            .child(row_icon(IconName::CloudUpload, palette))
            .child(
                div()
                    .id("details-push-label")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(push_label.clone())
                    .probe_text(push_label),
            )
            .when(!self.pushing && !armed, |row| {
                row.child(
                    div()
                        .id("details-push-note")
                        .flex_shrink_0()
                        .font_weight(FontWeight::NORMAL)
                        .text_size(text::XS.size)
                        .text_color(palette.muted_foreground.hsla())
                        .child(note.clone())
                        .probe_text(note),
                )
            })
            .probe()
            .into_any_element();

        let changes = git.changes_row();
        vec![branch, push, self.changes_row(&changes, palette, cx)]
    }

    fn changes_row(&self, row: &ChangesRow, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let hover = palette.accent.hsla();
        let (added, removed) = row.counts();
        row_frame("details-changes", palette)
            .control(
                gpui_kit::Role::Button,
                format!("Changes against {}: {added} {removed}", row.against),
                palette.ring.hsla(),
            )
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(tip(row.tooltip()))
            .on_click(move |_, _, cx| {
                this.update(cx, |this, cx| this.open_diff(cx));
            })
            .child(row_icon(IconName::FileDiff, palette))
            .child(
                div()
                    .id("details-changes-title")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(px(6.))
                    .child(div().flex_shrink_0().child("Changes"))
                    .child(
                        div()
                            .id("details-changes-base")
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::NORMAL)
                            .text_size(text::XS.size)
                            .text_color(palette.muted_foreground.hsla())
                            .child(format!("vs {}", row.against))
                            .probe(),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("details-counts")
                    .flex()
                    .flex_shrink_0()
                    .gap(px(6.))
                    .text_size(text::XS.size)
                    .child(
                        div()
                            .id("details-added")
                            .text_color(palette.success_foreground.hsla())
                            .child(added)
                            .probe(),
                    )
                    .child(
                        div()
                            .id("details-removed")
                            .text_color(palette.error_foreground.hsla())
                            .child(removed)
                            .probe(),
                    )
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    /// The context row: a label, a bar and `27k / 200k`.
    fn context_row(&self, used: usize, max: usize, palette: &Palette) -> AnyElement {
        let ratio = context_ratio(used, max);
        let hot = ratio >= 0.9;
        let fill = if hot {
            palette.warning.hsla()
        } else {
            palette.muted_foreground.hsla()
        };
        let numbers = format!("{} / {}", format_tokens(used), format_tokens(max));
        let tooltip = context_tooltip(used, max);
        div()
            .id("details-context")
            .named(gpui_kit::Role::Label, context_label(used, max))
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(ROW))
            .px(px(16.))
            .text_size(text::XS.size)
            .line_height(text::XS.line_height)
            .text_color(palette.muted_foreground.hsla())
            .tooltip(tip(tooltip))
            .child(div().id("context-title").flex_shrink_0().child("Context").probe())
            .child(
                div()
                    .id("context-bar")
                    .flex_1()
                    .min_w(px(24.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(palette.muted_foreground.hsla().opacity(0.25))
                    .child(
                        div()
                            .id("context-fill")
                            .h_full()
                            .w(relative(ratio.max(0.02)))
                            .rounded_full()
                            .bg(fill)
                            .probe(),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("context-numbers")
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if hot {
                        palette.warning_foreground.hsla()
                    } else {
                        palette.foreground.hsla()
                    })
                    .child(numbers.clone())
                    .probe_text(numbers),
            )
            .probe()
            .into_any_element()
    }
}

/// A small tooltip on a stateful element.
fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView {
    let text: SharedString = text.into();
    move |window, cx| crate::design::tooltip::view(text.clone(), None, window, cx)
}

impl Render for ThreadDetails {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let info: Option<HeaderInfo> = self.thread.read(cx).header().cloned();
        let editor = self.app.read(cx).editor().clone();
        let context = self
            .app
            .read(cx)
            .composer()
            .and_then(|composer| composer.read(cx).controls().context);

        let mut sections: Vec<AnyElement> = Vec::new();
        if let Some(info) = &info {
            let folder_here = !info.cwd.trim().is_empty() && info.git != GitState::NoFolder;
            if folder_here {
                sections.push(section(
                    "details-workspace",
                    vec![self.open_row(&editor, &palette, cx)],
                    &palette,
                    sections.is_empty(),
                ));
            }
            if let GitState::Repo(git) = &info.git {
                let rows = self.git_rows(git, &palette, cx);
                sections.push(section("details-git", rows, &palette, sections.is_empty()));
            }
        }
        if let Some((used, max)) = context {
            let first = sections.is_empty();
            sections.push(
                div()
                    .id("details-usage")
                    .when(!first, |d| d.border_t_1().border_color(palette.border.hsla()))
                    .py(px(6.))
                    .child(self.context_row(used, max, &palette))
                    .probe()
                    .into_any_element(),
            );
        }
        if sections.is_empty() {
            // Nothing to say (no folder, no context yet): no empty box.
            return div().id("thread-details-empty").into_any_element();
        }
        Panel::card("thread-details")
            .w(px(WIDTH))
            .rounded(radius::XL2)
            .overflow_hidden()
            .children(sections)
            .into_any_element()
    }
}
