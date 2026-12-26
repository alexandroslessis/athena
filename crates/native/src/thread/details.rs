//! The thread details card: the small glass box at the top right of the thread (CP8.2, the user's
//! trial finding 4; CP8.2.5 made it as t3code has it). What t3code's card has that this app can do:
//!
//! - **Open in <editor>**: the thread's folder in the editor Settings ▸ General chose, or, with
//!   Automatic (or a chosen editor that is not found right now: the tooltip says so), the first one
//!   found on this machine (`athena_core::editors`: Zed, VS Code, Cursor, Windsurf, Sublime Text,
//!   JetBrains IDEs, Visual Studio..., else File Explorer); the button names it and shows its logo.
//!   Its chevron ("Choose editor") opens a menu of the editors found and File Explorer, each with
//!   its logo and, for the default, `Ctrl+O`, which opens the folder in it from anywhere
//!   (`editor.openFavorite`). A choice in the menu opens the folder in that editor this once; the
//!   default is the one in Settings. Opening the menu looks for the editors again.
//!   **Logos (CP11.2, decision Q8):** t3code's own editor logos (`Icons.tsx`, `JetBrainsIcons.tsx`;
//!   [`crate::design::icons::EDITOR_ICONS`]), in their own colours, those of one colour (Zed,
//!   Cursor) in the theme's. [`editor_logo`] chooses for the button and the menu row alike; an
//!   editor t3code has no logo for keeps the code glyph.
//! - **Two stages (CP10.8):** the card draws from the thread model's header in two steps: the
//!   record (folder, "Open in" and the editors) is there at once and git follows
//!   ([`GitState::Pending`] until it arrives). The folder's last git state of this run is shown
//!   meanwhile, dimmed ([`REFRESHING_OPACITY`]) once the read has taken longer than
//!   [`super::model::GIT_DIM_AFTER`] (the quick read after every turn and refocus would otherwise
//!   blink the rows), and Push waits for the new one from the start.
//! - **The branch** (name, commits ahead and behind; CP11.3: a split row like "Open in" that
//!   opens the branch list, [`super::branch_menu`], from either part), **Push** and **Changes** ("Uncommitted",
//!   +N -M, the working tree's lines against `HEAD`), which opens the diff tab; hovering it shows
//!   the lines by kind of file ([`super::details_tip`]). Push (`athena_core::git_review::push_upstream`) runs only
//!   for a branch that has an upstream and commits ahead of it (else the row is disabled and says
//!   why: up to date, no upstream, no branch), pushes that branch alone to that upstream (never
//!   forced, no tags, never publishing a new branch), and asks for a second click within
//!   [`CONFIRM_WINDOW`] first: a push publishes, a mis-click must cost nothing. t3code has "Commit"
//!   there, with a menu of commit and pull-request actions; this app has no commit action, so the row
//!   stays Push and has no chevron: a row without a menu is one rounded rectangle with one hover
//!   level. While a turn runs in the thread the branch row says so and opens nothing; a checkout
//!   git refuses shows its message under the row. The data is the header's
//!   ([`HeaderInfo`], read in the background by the thread model when the thread opens, when a
//!   turn ends and when the window comes to the front): this view reads it, never git.
//! - **The Python environment** (CP11.4, Zed's toolchain selector), under the branch (under "Open
//!   in" outside a repository), shown when the thread's root looks like a Python project
//!   (`athena_core::python_env::is_python_project`): the active environment's name (one the user
//!   picked, or added for this project); with none, the first one found in muted text as
//!   "… · suggested" (not active: nothing of it runs until it is picked), or "No virtual
//!   environment". The row says the name and version ([`short_python_name`]); the rest of the
//!   name and the interpreter's path are in its tooltip. A split row that opens
//!   [`super::python_menu`]. A pick applies to the agent's
//!   shell before its next command (also during a turn: it does not touch the files). When the agent's shell could not activate it, a warning line under
//!   the row gives the shell's message.
//! - **Agent** (CP11.26), when the thread has one: "Agent: name", with what it does and the file it
//!   came from on hover. It is fixed with the first message, so nothing opens from it.
//! - **Context**, a bar and `27k / 200k`: the last model request's prompt against the model's
//!   window, from the composer model's controls. It moved here from the composer's footer.
//!   (Not the turn footer's "243k sent in total": that adds every request of the turn, see
//!   [`super::work::Usage`] and the native Phase 8 note.) A prompt above the window is shown as
//!   it is, with a full warning bar and "over the window" in its name and tooltip (CP10.1).
//! - **Requests**, under it: how many model requests the thread has made (`100`), from the
//!   same controls, so it refreshes with the meter (CP10.1). No maximum and no bar.
//! - **Subagents** (CP12.4), after the agent's row once the thread has had one: how many run, a row
//!   for each that runs or waits (name, how it stands, its time) and the ended ones behind "Previous
//!   subagents"; a click opens it in the right panel, the head's button the Subagents tab. t3code:
//!   `chat/ThreadRelationshipsControl.tsx`. No Stop here: the panel and the line under the
//!   conversation have it.
//! - **Skills** (CP11.12), at the bottom once the thread's model has any: the count; opened, each
//!   skill with how it came in ("automatically", "by you", "by the agent"), a button that opens
//!   its text in the right panel. The list is the thread model's ([`ThreadModel::skills`]); one a
//!   compaction summarized away is not in it. t3code has no such row.
//!
//! **Hover shapes** (t3code's `threadDetailsPanelStyles.ts`): a row is one rounded rectangle; with
//! two parts (the "Open in" label and its chevron) the whole rectangle takes a soft fill when the
//! pointer is anywhere on it ([`hover_fill`]: white at 8% in a dark theme, black at 3.5% in a light
//! one) and the part under the pointer a second, so it reads lighter still. The chevron part stays
//! lit while its menu is open.
//!
//! Not here: t3code's "Add project script" (this app has no project scripts), servers,
//! automations, relationships and pull requests.
//!
//! Where it sits is the workspace's: an overlay over the top right of the thread area, shown when
//! there is room for it beside the text column ([`fits_beside_lane`]: it never covers the text; it
//! goes by itself when the area is too narrow and comes back by itself when it is wide enough
//! again) unless the user hid it with the toggle in the title bar (`native-ui.json`'s `details`).
//! With the sidebar hidden the text column (and the composer under it) moves left to make room
//! for the card ([`fits`], [`lane_shift`], CP8.10), so the card shows from a 1088 px thread area
//! instead of 1344.
//!
//! t3code: `apps/web/src/components/chat/ThreadDetailsCard.tsx` (the glass card, 280 px wide, 12 px
//! from the corner), `ThreadDetailsPanel.tsx` (the sections and their order),
//! `threadDetailsPanelStyles.ts` (32 px rows, 13 px medium text, the hover fills, the split row),
//! `ThreadDetailsUsage.tsx` (the context row), `GitActionsControl.tsx` (the Push and Changes
//! rows and the Changes tooltip), `OpenInPicker.tsx` (the split button, "Choose editor", the menu
//! with its shortcut). References: `thread-details-card-dark.jpg`,
//! `app-thread-details_open-maximized-dark.jpg`, `details-*`. Gallery story: `thread-details`.

use crate::design::tokens::TextWeight as _;
use crate::design::kit_menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _, Size as KitSize,
        button::{Button as KitButton, ButtonCustomVariant, ButtonRounded, ButtonVariants as _},
    },
    div, hsla,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::branch_menu::{BranchMenu, BranchMenuEvent};
use super::python_menu::{PythonMenuEvent, PythonPicker};
use athena_core::python_env::api::PythonRow;
use super::composer::data::{context_label, format_tokens};
use super::header_data::{ThreadAgent, ChangesRow, GitState, GitSummary, HeaderInfo, PushState};
use super::delegations::ChildId;
use super::subagent_row::{Look, elapsed};
use super::{OpenSkillInPanel, OpenSubagent};
use super::model::ThreadModel;
use super::selector::{self, SplitIds};
use crate::design::a11y::AccessibleExt as _;
use crate::design::icons::{self, EditorLogo};
use crate::design::scroll::ScrollAreaExt as _;
use crate::design::{
    MiddleTruncate, Palette, Panel, ToastSpec, button::{self, Variant}, toast,
    tokens::{radius, text},
};
use crate::design::details::details_toggle;
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::model::AppModel;
use crate::settings::editor::{Editor, EditorChoice, EditorIcon, default_choice, unavailable};
use crate::theme::DesignTheme as _;
use athena_core::loaded::ThreadSkill;

/// The card's width (`THREAD_DETAILS_CARD_WIDTH`).
pub const WIDTH: f32 = 280.;
/// Its distance from the thread area's top and right edges (`THREAD_DETAILS_CARD_GAP`).
pub const GAP: f32 = 12.;
/// A row's height (`h-8`).
pub(crate) const ROW: f32 = 32.;
/// A row's text: `text-[13px]` (between the scale's 12 and 14).
const ROW_TEXT: f32 = 13.;

fn row_text() -> gpui_kit::Pixels {
    px((ROW_TEXT * crate::design::tokens::scale::factor(crate::design::tokens::scale::Kind::Ui)).round())
}
/// The chevron's glyph (`THREAD_DETAILS_PANEL_CHEVRON_CLASS`: `size-4`).
const CHEVRON: f32 = 16.;
/// The most of the opened "Skills" list before it scrolls.
const SKILLS_H: f32 = 240.;
/// The most of the subagents' list before it scrolls (t3code's `max-h-[13.5rem]`).
const SUBAGENTS_H: f32 = 216.;
/// The parts of the "Open in" row (t3code: `group/details-split`).
const OPEN_SPLIT: SplitIds = SplitIds {
    split: "details-open-split",
    chevron: "details-open-chevron",
    hairline: "details-open-hairline",
    group: "details-split",
};
/// The same parts of the branch row.
const BRANCH_SPLIT: SplitIds = SplitIds {
    split: "details-branch-split",
    chevron: "details-branch-chevron",
    hairline: "details-branch-hairline",
    group: "details-branch-group",
};
/// The same parts of the Python row.
const PYTHON_SPLIT: SplitIds = SplitIds {
    split: "details-python-split",
    chevron: "details-python-chevron",
    hairline: "details-python-hairline",
    group: "details-python-group",
};
/// What the Python row says with nothing chosen.
pub const NO_PYTHON: &str = "No virtual environment";
/// The Python row's tooltip (Zed's status bar button's).
pub const PYTHON_TIP: &str = "Select Virtual Environment";
/// What the row says after a found environment nothing is picked over (it is not active).
pub const PYTHON_SUGGESTED: &str = " \u{b7} suggested";
const PYTHON_SUGGESTED_TIP: &str = "Not active: pick it to use it in the agent's shell";
/// The warning under the Python row; what the shell said is under its "Details".
pub const PYTHON_NOT_ACTIVE: &str =
    "The agent's shell could not activate this environment. Pick it again, or another one.";

/// What to do about a checkout git refused, and git's own words to show with it. A sentence of
/// Athena's own ("The branch x no longer exists.") is shown as it is.
pub fn checkout_advice(why: &str) -> (String, Option<String>) {
    let why = why.trim();
    let lower = why.to_lowercase();
    if !why.contains('\n') && !lower.starts_with("error:") && !lower.starts_with("fatal:") {
        return (why.to_string(), None);
    }
    let has = |words: &str| lower.contains(words);
    let says = if has("would be overwritten") || has("commit your changes or stash") {
        "Commit or stash your changes, then switch again."
    } else if has("already checked out") || has("used by worktree") {
        "That branch is open in another worktree. Pick another branch."
    } else if has("already exists") {
        "A branch with that name already exists. Choose another name."
    } else if has("index.lock") {
        "Another git command is running here. Wait for it to end, then try again."
    } else if has("resolve your current index") || has("unmerged") {
        "Finish or abort the merge, then switch again."
    } else {
        "Git did not switch branches. Fix what it says under Details, then try again."
    };
    (says.to_string(), Some(why.to_string()))
}

/// A sentence about an error and, under its "Details", the error as it came.
fn advised(
    id: &'static str,
    says: impl IntoElement,
    raw: Option<String>,
    open: bool,
    palette: &Palette,
    toggle: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let raw = raw.filter(|raw| !raw.trim().is_empty());
    div()
        .id((id, 0usize))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(2.))
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .child(says)
        .when_some(raw, |d, raw| {
            d.child(
                details_toggle((id, 1usize), open, palette)
                    .on_click(toggle)
                    .probe(),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .id((id, 2usize))
                        .w_full()
                        .min_w_0()
                        .max_h(px(ERROR_HEIGHT))
                        .overflow_y_scroll()
                        .text_color(palette.muted_foreground.hsla())
                        .child(SharedString::from(raw))
                        // It has lines: not `probe_text`, which shapes one.
                        .probe(),
                )
            })
        })
        .into_any_element()
}

/// The name and the version of a found environment's name (`Python 3.12.7 (athena; uv)` is
/// `Python 3.12.7`), which is what fits the row; a name the user gave is whole.
pub fn short_python_name(name: &str) -> &str {
    match name.split_once(" (") {
        Some((head, _)) if head.starts_with("Python") && name.ends_with(')') => head,
        _ => name,
    }
}
/// The most a refused checkout's message takes before it scrolls.
const ERROR_HEIGHT: f32 = 120.;
/// How faint the git rows are while their state is read again (CP10.8).
pub const REFRESHING_OPACITY: f32 = 0.5;
/// How long a first click on Push waits for the second one that confirms it.
pub const CONFIRM_WINDOW: std::time::Duration = std::time::Duration::from_secs(5);

/// The room left on each side of the text column in a thread area `area_width` wide: the column is
/// centred and at most [`super::view::LANE`] wide, with [`super::view::ROW_PAD`] of space each side
/// of it when the area is narrower than that.
pub fn room_beside_lane(area_width: f32) -> f32 {
    let lane = super::view::LANE.min((area_width - 2. * super::view::ROW_PAD).max(0.));
    ((area_width - lane) / 2.).max(0.)
}

/// Whether a thread area `area_width` wide has room for the card beside the text column: the card,
/// its margin from the area's edge ([`GAP`]) and the same margin between it and the column. The
/// card is shown only then, so it never overlaps the text; the answer is read from the area's
/// width every frame, so it goes and comes back as the panes are resized.
pub fn fits_beside_lane(area_width: f32) -> bool {
    room_beside_lane(area_width) >= RESERVED
}

/// What the card takes from the right of the thread area: the card, its margin from the area's
/// edge and the same margin from the text column.
pub const RESERVED: f32 = WIDTH + 2. * GAP;

/// With the sidebar hidden the text column moves left to make room for the card (the user,
/// CP8.10: "move chat to the left when the left panel is hidden"): it keeps its full width and,
/// on its left, the message navigator's gutter (`navigator::GUTTER`, 48 px), so neither the text
/// nor the navigator is given up for the card. Whether a thread area `area_width` wide has room
/// for that: 48 + 736 + 304 = 1088 px (1344 with the column centred).
pub fn fits_left_of_card(area_width: f32) -> bool {
    area_width >= super::navigator::GUTTER + super::view::LANE + RESERVED
}

/// Whether the card is shown in a thread area `area_width` wide: beside the centred column, or,
/// with the sidebar hidden, beside the column moved left ([`fits_left_of_card`]).
pub fn fits(area_width: f32, sidebar_hidden: bool) -> bool {
    fits_beside_lane(area_width) || sidebar_hidden && fits_left_of_card(area_width)
}

/// How far left of the centre the text column moves so the card fits beside it (0 when the
/// centred column leaves room): the least that clears the card, so the column glides as the
/// window narrows instead of jumping to the left edge. The column's right edge is then
/// [`GAP`] left of the card.
pub fn lane_shift(area_width: f32) -> f32 {
    (RESERVED - room_beside_lane(area_width)).max(0.)
}

/// The fill a hovered part of a row takes (t3code: `dark:hover:bg-white/[0.08]`,
/// `hover:bg-black/[0.035]`). Two of them stack on a hovered part of a two-part row.
pub fn hover_fill(cx: &App) -> Hsla {
    if cx.design_theme().appearance.is_dark() {
        hsla(0., 0., 1., 0.08)
    } else {
        hsla(0., 0., 0., 0.035)
    }
}

/// What the details card tells the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailsEvent {
    /// A notice to show as a toast.
    Notice(ToastSpec),
    /// "Changes" was clicked: the right panel opens on the diff.
    OpenDiff,
    /// "Show subagents": the right panel opens on their list.
    ListSubagents,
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
    /// The editor menu is open: its chevron stays lit.
    menu_open: bool,
    /// The branch list, while it is open.
    branch_menu: Option<Entity<BranchMenu>>,
    branch_subscription: Option<Subscription>,
    /// A checkout is running: the branch it goes to.
    switching: Option<String>,
    /// Why the last checkout did not happen, and whether git's own words about it are shown.
    branch_error: Option<String>,
    branch_why_open: bool,
    /// The same for the warning under the Python row.
    python_why_open: bool,
    /// The Python row (`None` until read: hidden).
    python: Option<PythonRow>,
    /// The Python environment list, while it is open.
    python_menu: Option<Entity<PythonPicker>>,
    python_subscription: Option<Subscription>,
    /// A turn was running at the last look (its end reads the Python row again: the agent's
    /// shell may have failed to activate the environment).
    was_live: bool,
    /// The "Skills" row is opened, and its list's scroll.
    skills_open: bool,
    skills_scroll: ScrollHandle,
    /// The ended subagents are shown too, and the scroll of the subagents' list.
    previous_open: bool,
    subagents_scroll: ScrollHandle,
    /// Draws the running subagents' times again each second; none while none runs.
    ticker: Option<Task<()>>,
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
        let mut subscriptions: Vec<Subscription> = vec![
            cx.observe(&app, |_, _, cx| cx.notify()),
            cx.observe(&thread, |this: &mut Self, thread, cx| {
                // A turn that starts takes the list away.
                let live = thread.read(cx).is_live();
                if live {
                    this.branch_menu = None;
                }
                if this.was_live && !live {
                    this.refresh_python(cx);
                }
                this.was_live = live;
                this.tick(cx);
                cx.notify();
            }),
        ];
        if let Some(composer) = &composer {
            subscriptions.push(cx.observe(composer, |_, _, cx| cx.notify()));
        }
        let mut card = Self {
            app,
            thread,
            pushing: false,
            armed: None,
            clicks: 0,
            menu_open: false,
            branch_menu: None,
            branch_subscription: None,
            switching: None,
            branch_error: None,
            branch_why_open: false,
            python_why_open: false,
            python: None,
            python_menu: None,
            python_subscription: None,
            was_live: false,
            skills_open: false,
            skills_scroll: ScrollHandle::new(),
            previous_open: false,
            subagents_scroll: ScrollHandle::new(),
            ticker: None,
            _subscriptions: subscriptions,
        };
        card.tick(cx);
        card.refresh_python(cx);
        card
    }

    /// Starts the once-a-second redraw while a subagent runs; it ends itself with the last one.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() || self.thread.read(cx).subagents_activity().is_none() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let more = this.update(cx, |this, cx| {
                    cx.notify();
                    let running = this.thread.read(cx).subagents_activity().is_some();
                    if !running {
                        this.ticker = None;
                    }
                    running
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// The Python row, as last read.
    pub fn python(&self) -> Option<&PythonRow> {
        self.python.as_ref()
    }

    /// The Python environment list, while it is open.
    pub fn python_menu(&self) -> Option<&Entity<PythonPicker>> {
        self.python_menu.as_ref()
    }

    /// Reads the Python row in the background (the search runs the first time, to pick the
    /// default).
    pub fn refresh_python(&mut self, cx: &mut Context<Self>) {
        let Some((backend, session)) = self.backend(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let row = cx
                .background_spawn(async move { backend.python_row(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // A thread whose row cannot be read shows none.
                this.python = Some(row.unwrap_or_default());
                cx.notify();
            });
        })
        .detach();
    }

    /// One of the card's menus or lists is open (it may reach past the card).
    pub fn has_menu(&self) -> bool {
        self.menu_open || self.branch_menu.is_some() || self.python_menu.is_some()
    }

    /// Opens or closes the Python environment list.
    pub fn set_python_menu(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open {
            self.python_menu = None;
            cx.notify();
            return;
        }
        if self.python_menu.is_some() {
            return;
        }
        let Some((backend, session)) = self.backend(cx) else {
            return;
        };
        let menu = cx.new(|cx| PythonPicker::new(backend, session, window, cx));
        self.python_subscription =
            Some(cx.subscribe(&menu, |this, _, event: &PythonMenuEvent, cx| {
                this.python_picked(event.clone(), cx);
            }));
        self.python_menu = Some(menu);
        cx.notify();
    }

    /// A choice in the list: kept and handed to the agent's shell in the background, the row
    /// shows it at once.
    fn python_picked(&mut self, event: PythonMenuEvent, cx: &mut Context<Self>) {
        self.python_menu = None;
        let PythonMenuEvent::Chose(toolchain) = event;
        if let Some(row) = &mut self.python {
            row.active = Some(toolchain.clone());
            row.suggested = None;
            row.warning = None;
        }
        cx.notify();
        let Some((backend, session)) = self.backend(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { backend.python_choose(&session, Some(&toolchain)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = made {
                    cx.emit(DetailsEvent::Notice(
                        ToastSpec::new(toast::Kind::Error, "Could not choose the environment")
                            .description(why),
                    ));
                }
                this.refresh_python(cx);
            });
        })
        .detach();
    }

    /// The branch list, while it is open.
    pub fn branch_menu(&self) -> Option<&Entity<BranchMenu>> {
        self.branch_menu.as_ref()
    }

    /// The branch a running checkout goes to.
    pub fn switching(&self) -> Option<&str> {
        self.switching.as_deref()
    }

    /// Why the last checkout did not happen.
    pub fn branch_error(&self) -> Option<&str> {
        self.branch_error.as_deref()
    }

    /// Shows `why` as a refused checkout's message (the gallery).
    pub fn show_branch_error(&mut self, why: &str, cx: &mut Context<Self>) {
        self.branch_error = Some(why.to_string());
        self.branch_why_open = false;
        cx.notify();
    }

    /// Opens or closes the branch list. It does not open while a turn runs in the thread or a
    /// checkout is under way.
    pub fn set_branch_menu(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open {
            self.branch_menu = None;
            cx.notify();
            return;
        }
        if self.branch_menu.is_some() || self.switching.is_some() || self.thread.read(cx).is_live() {
            return;
        }
        let Some((backend, session)) = self.backend(cx) else {
            return;
        };
        self.branch_error = None;
        let now = self.app.read(cx).now_ms();
        let menu = cx.new(|cx| BranchMenu::new(backend, session, now, window, cx));
        self.branch_subscription =
            Some(cx.subscribe(&menu, |this, _, event: &BranchMenuEvent, cx| {
                this.branch_picked(event.clone(), cx);
            }));
        self.branch_menu = Some(menu);
        cx.notify();
    }

    /// What the list asked: a checkout or a new branch, run in the background; the row says so
    /// meanwhile and shows git's message if it refuses.
    fn branch_picked(&mut self, event: BranchMenuEvent, cx: &mut Context<Self>) {
        self.branch_menu = None;
        cx.notify();
        if event == BranchMenuEvent::Dismiss
            || self.switching.is_some()
            || self.thread.read(cx).is_live()
        {
            return;
        }
        let Some((backend, session)) = self.backend(cx) else {
            return;
        };
        self.switching = Some(match &event {
            BranchMenuEvent::Switch { name, .. } | BranchMenuEvent::Create { name, .. } => {
                name.clone()
            }
            BranchMenuEvent::Dismiss => return,
        });
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    match event {
                        BranchMenuEvent::Switch { name, remote } => {
                            backend.switch_branch(&session, &name, remote)
                        }
                        BranchMenuEvent::Create { name, base } => {
                            backend.create_branch(&session, &name, base.as_deref())
                        }
                        BranchMenuEvent::Dismiss => Ok(()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.switching = None;
                match made {
                    Ok(()) => this.thread.update(cx, |thread, cx| thread.checkout_changed(cx)),
                    Err(why) => {
                        this.branch_error = Some(why);
                        this.branch_why_open = false;
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
        // The commit count of a state that is being read again may be old: not pushed from.
        !self.thread.read(cx).git_refreshing()
            && matches!(
                self.thread.read(cx).header().map(|h| &h.git),
                Some(GitState::Repo(git)) if matches!(git.push_state(), PushState::Ready { .. })
            )
    }

    fn backend(&self, cx: &App) -> Option<(std::sync::Arc<dyn crate::model::Backend>, String)> {
        let backend = self.app.read(cx).backend()?;
        Some((backend, self.thread.read(cx).session().to_string()))
    }
}

/// One entry of the editor menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub choice: EditorChoice,
    /// The default one shows the shortcut of "open in the default editor".
    pub default: bool,
}

/// What the "Open in" button says for the editor it opens: `Open in Zed`.
pub fn open_label(choice: &EditorChoice) -> String {
    format!("Open in {}", choice.name)
}

/// The entries of the editor menu: the editors found on this machine (a custom or missing one the
/// user chose in Settings first), then File Explorer; the default one is marked.
pub fn menu_entries(installed: &[EditorChoice], default: &EditorChoice) -> Vec<MenuEntry> {
    let mut choices: Vec<EditorChoice> = installed.to_vec();
    let explorer = EditorChoice::file_explorer();
    if !choices.iter().any(|c| c.editor == default.editor) && default.editor != explorer.editor {
        choices.insert(0, default.clone());
    }
    choices.retain(|c| c.editor != explorer.editor);
    choices.push(explorer);
    choices
        .into_iter()
        .map(|choice| MenuEntry {
            default: choice.editor == default.editor,
            choice,
        })
        .collect()
}

/// The logo of an editor, the one choice behind the button and the menu row; `None` for an
/// editor without one (drawn with [`glyph`]). Zed's and Cursor's are one colour, tinted as
/// t3code does (its `currentColor`; Cursor's `#26251E` and `#EDECEC`); the others have their own.
pub fn editor_logo(icon: EditorIcon, palette: &Palette, dark: bool) -> Option<EditorLogo> {
    let own = |path| Some(EditorLogo { path, tint: None });
    match icon {
        EditorIcon::Zed => Some(EditorLogo {
            path: "icons/editor-zed.svg",
            tint: Some(palette.foreground.hsla()),
        }),
        EditorIcon::Cursor => Some(EditorLogo {
            path: "icons/editor-cursor.svg",
            tint: Some(gpui_kit::rgb(if dark { 0xEDECEC } else { 0x26251E }).into()),
        }),
        EditorIcon::VsCode => own("icons/editor-vscode.svg"),
        EditorIcon::VsCodeInsiders => own("icons/editor-vscode-insiders.svg"),
        EditorIcon::VsCodium => own("icons/editor-vscodium.svg"),
        EditorIcon::Idea => own("icons/editor-idea.svg"),
        EditorIcon::PyCharm => own("icons/editor-pycharm.svg"),
        EditorIcon::WebStorm => own("icons/editor-webstorm.svg"),
        EditorIcon::Rider => own("icons/editor-rider.svg"),
        EditorIcon::CLion => own("icons/editor-clion.svg"),
        EditorIcon::GoLand => own("icons/editor-goland.svg"),
        EditorIcon::RustRover => own("icons/editor-rustrover.svg"),
        EditorIcon::PhpStorm => own("icons/editor-phpstorm.svg"),
        EditorIcon::FileExplorer => own("icons/editor-file-explorer.svg"),
        EditorIcon::Code | EditorIcon::Generic => None,
    }
}

/// The glyph of an editor without a logo: a code glyph for one found on this machine, the
/// "external" arrow for a custom command.
fn glyph(icon: EditorIcon) -> IconName {
    match icon {
        EditorIcon::Generic => IconName::ExternalLink,
        _ => IconName::Code,
    }
}

/// The open button's logo, or the glyph of an editor without one.
fn button_logo(icon: EditorIcon, palette: &Palette, dark: bool) -> AnyElement {
    match editor_logo(icon, palette, dark) {
        Some(logo) => icons::editor_logo(logo, 16.),
        None => row_icon(glyph(icon), palette),
    }
}

/// The context row's fill, 0 to 1 (drawn at least 6 px wide once it is above 0).
pub fn context_ratio(used: usize, max: usize) -> f32 {
    if max == 0 {
        0.
    } else {
        (used as f32 / max as f32).clamp(0., 1.)
    }
}

/// The context row's tooltip: what the numbers are (the last request's prompt against the
/// model's window, not a sum of the turn's requests), in a few words (v0.5.1).
pub fn context_tooltip(used: usize, max: usize) -> String {
    format!("Context: {} (last request)", context_label(used, max))
}

/// The requests row's words: "100 requests", "1 request".
pub fn requests_label(requests: u64) -> String {
    format!("{requests} {}", if requests == 1 { "request" } else { "requests" })
}

/// What the requests row counts, in a few words: the thread's model requests so far, the
/// subagents' and the background review's included (they are recorded under the thread), not a
/// compaction's summary or a title. No maximum: the bar above is the limit that matters.
pub fn requests_tooltip(requests: u64) -> String {
    format!(
        "{}, this thread so far, including its subagents' and the background review's",
        requests_label(requests)
    )
}

// --- drawing ---------------------------------------------------------------------------------

/// A subagent, as its row in the card shows it.
struct SubagentRow {
    id: ChildId,
    call: String,
    name: SharedString,
    look: Look,
    /// What stands at its end: how it stands when the dot alone does not say, and its time.
    facts: String,
}

impl ThreadDetails {
    /// The "Subagents" section (CP12.4): how many run, the way to their tab, a row for each that
    /// runs and, behind "Previous subagents", for each that has ended. A click opens the subagent
    /// in the right panel. Nothing for a thread that has had none. t3code:
    /// `chat/ThreadRelationshipsControl.tsx` ("Lineage · N running", "Previous agents").
    fn subagent_rows(&self, palette: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let now_ms = thread.now_ms();
        let (running, ended): (Vec<SubagentRow>, Vec<SubagentRow>) = thread
            .subagents()
            .newest()
            .map(|(id, call, child)| {
                let look = Look::of(&child.task, thread.child_asks(id));
                let word = match look {
                    Look::Running | Look::Done => None,
                    look => Some(look.word().to_string()),
                };
                let time = elapsed(&child.task, now_ms);
                let parts: Vec<String> = [word, time].into_iter().flatten().collect();
                SubagentRow {
                    id,
                    call: call.call.clone(),
                    name: child.task.name().to_string().into(),
                    look,
                    facts: parts.join(" \u{b7} "),
                }
            })
            .partition(|row| row.look.active());
        if running.is_empty() && ended.is_empty() {
            return Vec::new();
        }
        let muted = palette.muted_foreground.hsla();
        let title = match running.len() {
            0 => "Subagents".to_string(),
            n => format!("Subagents \u{b7} {n} running"),
        };
        let head = div()
            .id("details-subagents")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .pl(px(10.))
            .pr(px(6.))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(muted)
            .child(
                div()
                    .id("details-subagents-title")
                    .flex_1()
                    .min_w_0()
                    .child(title.clone())
                    .probe_text(title),
            )
            .child(
                button::icon_button(
                    "details-subagents-panel",
                    IconName::PanelRight,
                    "Show subagents",
                )
                .variant(Variant::GhostMuted)
                .size(button::Size::Micro)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DetailsEvent::ListSubagents))),
            )
            .probe()
            .into_any_element();
        let fill = hover_fill(cx);
        let mut list: Vec<AnyElement> = running
            .iter()
            .enumerate()
            .map(|(ix, row)| subagent_row(ix, row, fill, palette))
            .collect();
        if !ended.is_empty() {
            let open = self.previous_open;
            let count = ended.len().to_string();
            let this = cx.entity();
            list.push(
                row_frame("details-previous", palette)
                    .flex_shrink_0()
                    .control(
                        gpui_kit::Role::Button,
                        format!("Previous subagents: {count}"),
                        palette.ring.hsla(),
                    )
                    .aria_expanded(open)
                    .cursor_pointer()
                    .text_color(muted)
                    .hover(move |s| s.bg(fill))
                    .on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.previous_open = !this.previous_open;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .id("details-previous-label")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child("Previous subagents")
                            .probe_text("Previous subagents"),
                    )
                    .child(div().flex_shrink_0().child(count.clone()))
                    .child(
                        div().flex_shrink_0().child(
                            Icon::new(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .with_size(KitSize::Size(px(14.))),
                        ),
                    )
                    .probe()
                    .into_any_element(),
            );
            if open {
                let from = running.len();
                list.extend(
                    ended
                        .iter()
                        .enumerate()
                        .map(|(ix, row)| subagent_row(from + ix, row, fill, palette)),
                );
            }
        }
        let list = div()
            .id("details-subagents-list")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(SUBAGENTS_H))
            .scroll_area(&self.subagents_scroll)
            .children(list)
            .probe()
            .into_any_element();
        vec![head, list]
    }
}

/// One subagent: the robot with the dot of how it stands, its name, what stands at its end.
fn subagent_row(ix: usize, row: &SubagentRow, fill: Hsla, palette: &Palette) -> AnyElement {
    let open = OpenSubagent {
        call: row.call.clone(),
        index: row.id.task,
        delegation: Some(row.id.call),
    };
    let (name, facts) = (row.name.clone(), SharedString::from(row.facts.clone()));
    let color = match row.look {
        Look::Waiting => palette.warning_foreground.hsla(),
        Look::Failed => palette.destructive_foreground.hsla(),
        _ => palette.muted_foreground.hsla(),
    };
    let icon = div()
        .relative()
        .flex_shrink_0()
        .text_color(palette.muted_foreground.hsla())
        .child(Icon::new(IconName::Bot).with_size(KitSize::Size(px(16.))))
        .child(
            // Cut out of the glyph by a ring of the card's own colour.
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-2.))
                .p(px(1.))
                .rounded_full()
                .bg(palette.panel_surface.over(palette.background).hsla())
                .child(div().size(px(6.)).rounded_full().bg(row.look.dot(palette))),
        );
    div()
        .id(("details-subagent", ix))
        .control(
            gpui_kit::Role::Button,
            format!("Open the subagent {name}, {}", row.look.word()),
            palette.ring.hsla(),
        )
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(10.))
        .h(px(ROW))
        .w_full()
        .min_w_0()
        .px(px(10.))
        .rounded(radius::LG)
        .cursor_pointer()
        .hover(move |s| s.bg(fill))
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(open.clone()), cx))
        .child(icon)
        .child(
            div()
                .id(("details-subagent-name", ix))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(row_text())
                .line_height(text::SM.line_height())
                .weight_medium()
                .text_color(palette.foreground.hsla().opacity(0.8))
                .child(name.clone())
                .probe_text(name),
        )
        .child(
            div()
                .id(("details-subagent-facts", ix))
                .flex_shrink_0()
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(color)
                .child(facts.clone())
                .probe_text(facts),
        )
        .probe()
        .into_any_element()
}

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

/// The "Agent" row (CP11.26): the agent the thread was started with; what it does and its file
/// on hover.
fn agent_row(agent: &ThreadAgent, palette: &Palette) -> AnyElement {
    let label = format!("Agent: {}", agent.name);
    let hover = format!("{}\n{}", agent.description, agent.file);
    row_frame("details-agent-row", palette)
        .named(gpui_kit::Role::Label, label.clone())
        .tip(tip(hover))
        .child(row_icon(IconName::Users, palette))
        .child(
            div()
                .id("details-agent-name")
                .flex_1()
                .min_w_0()
                .truncate()
                .child(label.clone())
                .probe_text(label),
        )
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
        .text_size(row_text())
        .line_height(text::SM.line_height())
        .weight_medium()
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
    /// The "Open in" row: one rounded rectangle of two parts, the button (the editor's logo and
    /// "Open in Zed") and the chevron ("Choose editor") that opens the menu of editors.
    fn open_row(
        &self,
        choice: &EditorChoice,
        installed: &[EditorChoice],
        missing: Option<String>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let open_this = this.clone();
        let menu_this = this.clone();
        let change_this = this.clone();
        let label = open_label(choice);
        let fill = hover_fill(cx);
        let lit = self.menu_open;
        let entries = menu_entries(installed, choice);
        let dark = cx.design_theme().appearance.is_dark();
        let tint = ButtonCustomVariant::new(cx).foreground(palette.muted_foreground.hsla());
        let label_part = row_frame("details-open", palette)
            .control(gpui_kit::Role::Button, label.clone(), palette.ring.hsla())
            .flex_1()
            .rounded_r_none()
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .tip(tip(match &missing {
                Some(missing) => format!("{label} ({missing} was not found)"),
                None => label.clone(),
            }))
            .on_click(move |_, _, cx| {
                open_this.update(cx, |this, cx| this.open_with(None, cx));
            })
            .child(button_logo(choice.icon, palette, dark))
            .child(
                div()
                    .id("details-open-label")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(label.clone())
                    .probe_text(label),
            )
            .probe();
        // Kit draws an icon button's glyph at 3/4 of the button's size: a 16 px chevron (t3code's
        // `size-4`) is a button of 21.3 px, then stretched to fill the 32 px chevron part.
        let chevron = KitButton::new("details-open-menu")
            .custom(tint)
            .with_size(KitSize::Size(px(CHEVRON / 0.75)))
            .w(px(ROW))
            .h(px(ROW))
            .rounded(ButtonRounded::Size(radius::LG))
            .icon(IconName::ChevronDown)
            .accessibility_label("Choose editor")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                editor_menu(menu, &entries, &menu_this, cx)
            })
            .on_open_change(move |open, _, cx| {
                let open = *open;
                change_this.update(cx, |this, cx| {
                    this.menu_open = open;
                    // Looked for again as the menu opens: an editor installed meanwhile is in
                    // the menu from its next opening (Kit builds an open menu once).
                    if open {
                        this.app.update(cx, |app, cx| app.refresh_editors(cx));
                    }
                    cx.notify();
                });
            });
        selector::split_row(
            OPEN_SPLIT,
            lit,
            label_part,
            "Choose editor",
            chevron,
            palette,
            cx,
        )
    }

    /// The branch row (CP11.3): a split row whose two parts open the branch list
    /// ([`super::branch_menu`]). While a turn runs in the thread it says so and opens nothing
    /// (the agent's files would change under it).
    fn branch_row(
        &self,
        git: &GitSummary,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detached = git.detached || git.branch.is_none();
        let ink = if detached {
            palette.warning_foreground
        } else {
            palette.foreground.with_alpha(204)
        };
        let blocked = self.thread.read(cx).is_live();
        let label = match &self.switching {
            Some(name) => format!("Switching to {name}…"),
            None => git.branch_label(),
        };
        let name = if blocked {
            format!("Branch {label} (not available: a turn is running)")
        } else {
            format!("Branch {label}")
        };
        let tooltip = if blocked {
            "A turn is running in this thread: switch branches after it ends.".to_string()
        } else {
            git.tooltip()
        };
        let lit = self.branch_menu.is_some();
        let fill = hover_fill(cx);
        let mut part = row_frame("details-branch", palette)
            .flex_1()
            .text_color(ink.hsla())
            .tip(tip(tooltip));
        part = if blocked {
            part.named(gpui_kit::Role::Button, name)
        } else {
            part.control(gpui_kit::Role::Button, name, palette.ring.hsla())
                .rounded_r_none()
                .cursor_pointer()
                .hover(move |s| s.bg(fill))
        };
        let part = part
            .child(row_icon(IconName::GitBranch, palette))
            .child(
                div()
                    .id("details-branch-name")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(MiddleTruncate::new("name", label))
                    .probe(),
            )
            .when_some(git.sync_label().filter(|_| self.switching.is_none()), |row, sync| {
                row.child(
                    div()
                        .id("details-sync")
                        .flex_shrink_0()
                        .text_color(palette.muted_foreground.hsla())
                        .child(sync)
                        .probe(),
                )
            })
            .when(blocked, |row| {
                row.child(
                    div()
                        .id("details-branch-note")
                        .flex_shrink_0()
                        .font_weight(FontWeight::NORMAL)
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child("turn running")
                        .probe_text("turn running"),
                )
            })
            .probe();
        let chevron = div()
            .text_color(palette.muted_foreground.hsla())
            .when(blocked, |d| d.opacity(0.5))
            .child(Icon::new(IconName::ChevronDown).with_size(KitSize::Size(px(CHEVRON))));
        if blocked {
            return div()
                .id("details-branch-split")
                .flex()
                .items_center()
                .w_full()
                .h(px(ROW))
                .child(part)
                .child(
                    div()
                        .id("details-branch-chevron")
                        .flex()
                        .flex_shrink_0()
                        .justify_center()
                        .w(px(ROW))
                        .child(chevron)
                        .probe(),
                )
                .probe()
                .into_any_element();
        }
        let row = selector::split_row(
            BRANCH_SPLIT,
            lit,
            part,
            "Switch branch",
            chevron,
            palette,
            cx,
        );
        let this = cx.entity();
        selector::popover(
            "details-branch-popover",
            lit,
            row,
            self.branch_menu.clone(),
            move |open, window, cx| {
                let open = *open;
                this.update(cx, |this, cx| this.set_branch_menu(open, window, cx));
            },
        )
        .into_any_element()
    }

    /// Why the last checkout did not happen, under the branch row, until dismissed or the list is
    /// opened again: what to do in a sentence, git's own words under "Details" (CP12.8).
    fn branch_error_row(
        &self,
        why: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let toggled = cx.entity();
        let (says, raw) = checkout_advice(why);
        let open = self.branch_why_open;
        let words = div()
            .id("details-branch-error-text")
            .min_w_0()
            .text_color(palette.error_foreground.hsla())
            .child(says)
            .probe();
        let words = advised(
            "details-branch-error",
            words,
            raw,
            open,
            palette,
            move |_, _, cx| {
                toggled.update(cx, |this, cx| {
                    this.branch_why_open = !this.branch_why_open;
                    cx.notify();
                });
            },
        );
        div()
            .id("details-branch-error")
            .flex()
            .items_start()
            .gap(px(6.))
            .px(px(10.))
            .py(px(4.))
            .child(words)
            .child(
                crate::design::Button::icon_only("details-branch-error-close", IconName::Close)
                    .variant(crate::design::button::Variant::GhostMuted)
                    .size(crate::design::button::Size::Xs)
                    .tooltip("Dismiss")
                    .on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.branch_error = None;
                            cx.notify();
                        });
                    }),
            )
            .probe()
            .into_any_element()
    }

    /// The Python row (and its warning), when the thread's root is a Python project.
    fn python_rows(&self, palette: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(row) = self.python.clone().filter(|row| row.visible) else {
            return Vec::new();
        };
        let (label, spoken) = match (&row.active, &row.suggested) {
            (Some(active), _) => (
                short_python_name(&active.name).to_string(),
                active.name.clone(),
            ),
            (None, Some(suggested)) => (
                format!("{}{PYTHON_SUGGESTED}", short_python_name(&suggested.name)),
                format!("Suggested: {}", suggested.name),
            ),
            (None, None) => (NO_PYTHON.to_string(), NO_PYTHON.to_string()),
        };
        let lit = self.python_menu.is_some();
        let fill = hover_fill(cx);
        let part = row_frame("details-python", palette)
            .control(
                gpui_kit::Role::Button,
                format!("Python environment {spoken}"),
                palette.ring.hsla(),
            )
            .flex_1()
            .rounded_r_none()
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .when(row.active.is_none(), |d| {
                d.text_color(palette.muted_foreground.hsla())
            })
            .tip(tip(match (&row.active, &row.suggested) {
                (Some(active), _) => {
                    format!("{PYTHON_TIP}\n{}\n{}", active.name, active.path)
                }
                (None, Some(suggested)) => format!(
                    "{PYTHON_SUGGESTED_TIP}\n{}\n{}",
                    suggested.name, suggested.path
                ),
                (None, None) => PYTHON_TIP.to_string(),
            }))
            .child(icons::python_logo(16., palette.muted_foreground.hsla()))
            .child(
                // Name and version first, the rest in the tooltip (CP12.8); a longer name of the
                // user's is cut at its end.
                div()
                    .id("details-python-name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(label.clone()))
                    .probe_text(label),
            )
            .probe();
        let chevron = div()
            .text_color(palette.muted_foreground.hsla())
            .child(Icon::new(IconName::ChevronDown).with_size(KitSize::Size(px(CHEVRON))));
        let split = selector::split_row(PYTHON_SPLIT, lit, part, PYTHON_TIP, chevron, palette, cx);
        let this = cx.entity();
        let mut rows = vec![
            selector::popover(
                "details-python-popover",
                lit,
                split,
                self.python_menu.clone(),
                move |open, window, cx| {
                    let open = *open;
                    this.update(cx, |this, cx| this.set_python_menu(open, window, cx));
                },
            )
            .into_any_element(),
        ];
        if let Some(why) = row.warning {
            let this = cx.entity();
            let says = div()
                .id("details-python-warning-text")
                .min_w_0()
                .text_color(palette.warning_foreground.hsla())
                .child(PYTHON_NOT_ACTIVE)
                .probe();
            let words = advised(
                "details-python-warning",
                says,
                Some(why),
                self.python_why_open,
                palette,
                move |_, _, cx| {
                    this.update(cx, |this, cx| {
                        this.python_why_open = !this.python_why_open;
                        cx.notify();
                    });
                },
            );
            rows.push(
                div()
                    .id("details-python-warning")
                    .flex()
                    .px(px(10.))
                    .py(px(4.))
                    .child(words)
                    .probe()
                    .into_any_element(),
            );
        }
        rows
    }

    /// The branch, then the Python environment, then Push, then Changes.
    fn git_rows(
        &self,
        git: &GitSummary,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = vec![self.branch_row(git, palette, cx)];
        if let Some(why) = self.branch_error.clone() {
            rows.push(self.branch_error_row(&why, palette, cx));
        }
        rows.extend(self.python_rows(palette, cx));

        let state = git.push_state();
        let ready = matches!(state, PushState::Ready { .. });
        // Drawn unavailable while the rows are dimmed; in the short grace before that a click is
        // ignored by `push` (`can_push`), so a quick refresh does not blink the row.
        let dimmed = self.thread.read(cx).git_dimmed();
        let can_push = ready && !self.pushing && !dimmed;
        let armed = self.armed.is_some() && can_push;
        let push_label = if self.pushing {
            "Pushing...".to_string()
        } else if armed {
            "Click again to push".to_string()
        } else {
            "Push".to_string()
        };
        let note = state.note();
        let hover = hover_fill(cx);
        let this = cx.entity();
        let mut push = row_frame("details-push", palette).tip(tip(state.tooltip()));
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
            // In a dimmed section the section's opacity already says so: not twice (a quarter
            // opacity was hardly legible).
            .when(!dimmed, |row| row.opacity(0.5))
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
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(note.clone())
                        .probe_text(note),
                )
            })
            .probe()
            .into_any_element();

        let changes = git.changes_row();
        rows.push(push);
        rows.push(self.changes_row(&changes, palette, cx));
        rows
    }

    fn changes_row(&self, row: &ChangesRow, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let hover = hover_fill(cx);
        let (added, removed) = row.counts();
        let mono = cx.theme().mono_font_family.clone();
        let tip_row = row.clone();
        row_frame("details-changes", palette)
            .control(
                gpui_kit::Role::Button,
                match row.uncounted.note() {
                    Some(note) => format!("Changes, {}: {added} {removed}. {note}", ChangesRow::LABEL.to_lowercase()),
                    None => format!("Changes, {}: {added} {removed}", ChangesRow::LABEL.to_lowercase()),
                },
                palette.ring.hsla(),
            )
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tip(move |window, cx| super::details_tip::view(tip_row.clone(), window, cx))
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
                    // One line: with large counts beside it the second word does not fit, and
                    // goes to a line that is not drawn rather than being cut (CP12.8).
                    .flex_wrap()
                    .h(text::SM.line_height())
                    .overflow_hidden()
                    .child(div().flex_shrink_0().child("Changes"))
                    .child(
                        div()
                            .id("details-changes-base")
                            .flex_shrink_0()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(palette.muted_foreground.hsla())
                            .child(ChangesRow::LABEL)
                            .probe(),
                    )
                    .probe(),
            )
            .child(
                div()
                    .id("details-counts")
                    .flex()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .pl(px(8.))
                    .font_family(mono)
                    .text_size(text::XS.size())
                    .child(
                        div()
                            .id("details-added")
                            .text_color(if row.added > 0 {
                                palette.success_foreground.hsla()
                            } else {
                                palette.muted_foreground.hsla()
                            })
                            .child(added)
                            .probe(),
                    )
                    .child(
                        div()
                            .id("details-removed")
                            .text_color(if row.removed > 0 {
                                palette.error_foreground.hsla()
                            } else {
                                palette.muted_foreground.hsla()
                            })
                            .child(removed)
                            .probe(),
                    )
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    /// The "Skills" row (CP11.12): how many skills the thread's model has; opened, each with how
    /// it came in, a button that opens its text.
    fn skills_rows(
        &self,
        skills: &[ThreadSkill],
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let count = skills.len();
        let open = self.skills_open;
        let this = cx.entity();
        let fill = hover_fill(cx);
        let muted = palette.muted_foreground.hsla();
        let head = row_frame("details-skills", palette)
            .flex_shrink_0()
            .control(
                gpui_kit::Role::Button,
                format!("Skills: {count} loaded"),
                palette.ring.hsla(),
            )
            .aria_expanded(open)
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .on_click(move |_, _, cx| {
                this.update(cx, |this, cx| {
                    this.skills_open = !this.skills_open;
                    cx.notify();
                });
            })
            .child(row_icon(IconName::Wrench, palette))
            .child(
                div()
                    .id("details-skills-label")
                    .flex_1()
                    .min_w_0()
                    .child("Skills")
                    .probe_text("Skills"),
            )
            .child(
                div()
                    .id("details-skills-count")
                    .flex_shrink_0()
                    .text_color(muted)
                    .child(count.to_string())
                    .probe_text(count.to_string()),
            )
            .child(
                div().flex_shrink_0().text_color(muted).child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .with_size(KitSize::Size(px(14.))),
                ),
            )
            .probe()
            .into_any_element();
        let mut rows = vec![head];
        if open {
            rows.push(self.skills_list(skills, palette, fill));
        }
        rows
    }

    fn skills_list(&self, skills: &[ThreadSkill], palette: &Palette, fill: Hsla) -> AnyElement {
        let entries = skills.iter().enumerate().map(|(i, skill)| {
            let ways = skill
                .by
                .iter()
                .map(|by| by.words())
                .collect::<Vec<_>>()
                .join(", ");
            let name = SharedString::from(skill.name.clone());
            let open = skill.name.clone();
            div()
                .id(("details-skill", i))
                .control(
                    gpui_kit::Role::Button,
                    format!("Open the skill {name}, loaded {ways}"),
                    palette.ring.hsla(),
                )
                .flex()
                .flex_col()
                .flex_shrink_0()
                .min_w_0()
                .py(px(4.))
                // Under the row's label: its inset, its icon and the gap.
                .pl(px(36.))
                .pr(px(10.))
                .rounded(radius::LG)
                .cursor_pointer()
                .hover(move |s| s.bg(fill))
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(OpenSkillInPanel { name: open.clone() }), cx);
                })
                .child(
                    div()
                        .id(("details-skill-name", i))
                        .min_w_0()
                        .truncate()
                        .text_size(row_text())
                        .line_height(text::SM.line_height())
                        .weight_medium()
                        .text_color(palette.foreground.hsla().opacity(0.8))
                        .child(name.clone())
                        .probe_text(name),
                )
                .child(
                    div()
                        .id(("details-skill-ways", i))
                        .min_w_0()
                        .truncate()
                        .text_size(text::XS.size())
                        .line_height(text::XS.line_height())
                        .text_color(palette.muted_foreground.hsla())
                        .child(ways.clone())
                        .probe_text(ways),
                )
                .probe()
        });
        div()
            .id("details-skills-list")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(SKILLS_H))
            .scroll_area(&self.skills_scroll)
            .children(entries)
            .probe()
            .into_any_element()
    }

    /// The requests row: a label and the count; no bar, there is no limit to show.
    fn requests_row(&self, requests: u64, palette: &Palette) -> AnyElement {
        let number = format!("{requests}");
        div()
            .id("details-requests")
            .named(gpui_kit::Role::Label, requests_label(requests))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .h(px(ROW))
            .px(px(16.))
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(palette.muted_foreground.hsla())
            .tip(tip(requests_tooltip(requests)))
            .child(div().id("requests-title").flex_shrink_0().child("Requests").probe())
            .child(
                div()
                    .id("requests-number")
                    .flex_shrink_0()
                    .weight_medium()
                    .text_color(palette.foreground.hsla())
                    .child(number.clone())
                    .probe_text(number),
            )
            .probe()
            .into_any_element()
    }

    /// The context row: a label, a bar and `27k / 200k`.
    fn context_row(&self, used: usize, max: usize, palette: &Palette, cx: &App) -> AnyElement {
        let ratio = context_ratio(used, max);
        let hot = ratio >= 0.9;
        // t3code's `UsageRow`: the fill `bg-foreground/80` (warning when nearly full), the track
        // `bg-muted-foreground/30`, `/20` in a dark theme, 3 px tall, the fill at least 6 px.
        let fill = if hot {
            palette.warning.hsla()
        } else {
            palette.foreground.hsla().opacity(0.8)
        };
        let track = palette.muted_foreground.hsla().opacity(
            if cx.design_theme().appearance.is_dark() {
                0.2
            } else {
                0.3
            },
        );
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
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .text_color(palette.muted_foreground.hsla())
            .tip(tip(tooltip))
            .child(div().id("context-title").flex_shrink_0().child("Context").probe())
            .child(
                div()
                    .id("context-bar")
                    .flex_1()
                    .min_w(px(24.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(track)
                    .child(
                        div()
                            .id("context-fill")
                            .h_full()
                            .w(relative(ratio))
                            .when(ratio > 0., |d| d.min_w(px(6.)))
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
                    .weight_medium()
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

/// The editor menu: a row per entry (logo and name; the default one also shows the key of
/// `Ctrl+O`, which GPUI Kit draws from the binding of the action the row names), the width of the
/// rows of the card. They are Kit menu items, so each has a name for a screen reader and the
/// menu has its arrows, Enter and Escape.
fn editor_menu(
    menu: PopupMenu,
    entries: &[MenuEntry],
    card: &Entity<ThreadDetails>,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let palette = cx.design_theme().palette;
    let dark = cx.design_theme().appearance.is_dark();
    entries.iter().fold(menu.min_w(px(WIDTH - 12.)), |menu, entry| {
        let (card, editor) = (card.clone(), entry.choice.editor.clone());
        let item = PopupMenuItem::new(entry.choice.name.clone());
        let item = match editor_logo(entry.choice.icon, &palette, dark) {
            Some(logo) => item.picture(logo),
            None => item.icon(
                Icon::new(glyph(entry.choice.icon))
                    .text_color(palette.muted_foreground.hsla()),
            ),
        };
        let item = item
            .on_click(move |_, _, cx| {
                let editor = editor.clone();
                card.update(cx, |card, cx| card.open_with(Some(editor), cx));
            });
        menu.item(if entry.default {
            item.action(Box::new(crate::keymap::OpenInEditor))
        } else {
            item
        })
    })
}

impl Render for ThreadDetails {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let info: Option<HeaderInfo> = self.thread.read(cx).header().cloned();
        let (choice, missing, installed) = {
            let app = self.app.read(cx);
            let installed = app.editors().to_vec();
            (
                default_choice(app.editor(), &installed),
                unavailable(app.editor(), &installed),
                installed,
            )
        };
        let (context, requests) = self
            .app
            .read(cx)
            .composer()
            .map(|composer| {
                let controls = composer.read(cx).controls();
                (controls.context, controls.requests)
            })
            .unwrap_or_default();

        let mut sections: Vec<AnyElement> = Vec::new();
        if let Some(info) = &info {
            let folder_here = !info.cwd.trim().is_empty() && info.git != GitState::NoFolder;
            if folder_here {
                let mut rows = vec![self.open_row(&choice, &installed, missing, &palette, cx)];
                // Outside a repository the Python row goes under "Open in".
                if !matches!(info.git, GitState::Repo(_)) {
                    rows.extend(self.python_rows(&palette, cx));
                }
                sections.push(section("details-workspace", rows, &palette, sections.is_empty()));
            }
            if let GitState::Repo(git) = &info.git {
                // The last state read for this folder, while the new one is read: dimmed once
                // the read takes longer than `GIT_DIM_AFTER` (a quick one does not flicker), and
                // Push waits from the start (its commit count may be old).
                let refreshing = self.thread.read(cx).git_dimmed();
                let rows = self.git_rows(git, &palette, cx);
                let first = sections.is_empty();
                let id = if refreshing { "details-git-refreshing" } else { "details-git" };
                let rows = section(id, rows, &palette, first);
                sections.push(if refreshing {
                    div().opacity(REFRESHING_OPACITY).child(rows).into_any_element()
                } else {
                    rows
                });
            }
        }
        if let Some(agent) = info.as_ref().and_then(|info| info.agent.clone()) {
            let first = sections.is_empty();
            let row = agent_row(&agent, &palette);
            sections.push(section("details-agent", vec![row], &palette, first));
        }
        // Between the agent's row and the context, as t3code has its "Lineage".
        let subagents = self.subagent_rows(&palette, cx);
        if !subagents.is_empty() {
            let first = sections.is_empty();
            sections.push(
                div()
                    .id("details-subagents-section")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .p(px(6.))
                    .when(!first, |d| d.border_t_1().border_color(palette.border.hsla()))
                    .children(subagents)
                    .probe()
                    .into_any_element(),
            );
        }
        if context.is_some() || requests.is_some() {
            let first = sections.is_empty();
            sections.push(
                div()
                    .id("details-usage")
                    .when(!first, |d| d.border_t_1().border_color(palette.border.hsla()))
                    .py(px(6.))
                    .when_some(context, |d, (used, max)| {
                        d.child(self.context_row(used, max, &palette, cx))
                    })
                    .when_some(requests, |d, n| d.child(self.requests_row(n, &palette)))
                    .probe()
                    .into_any_element(),
            );
        }
        let skills = self.thread.read(cx).skills().to_vec();
        if !skills.is_empty() {
            let first = sections.is_empty();
            let rows = self.skills_rows(&skills, &palette, cx);
            // In a low window this section gives way, and its list scrolls in what is left.
            sections.push(
                div()
                    .id("details-skills-section")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .p(px(6.))
                    .when(!first, |d| d.border_t_1().border_color(palette.border.hsla()))
                    .children(rows)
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
