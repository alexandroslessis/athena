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
//!   **Logos (CP10.8, decision Q3):** each editor is drawn with its own icon, the installed
//!   program's, read once per run by `athena_core::editor_icons` and cached as a PNG in the data
//!   folder (the model hands the file: [`crate::model::AppModel::editor_icon`]); drawn as a
//!   picture in its own colours (`img`), never as the one-colour mask. An editor whose icon cannot
//!   be read keeps the bundled logo (Zed, VS Code, VS Code Insiders, File Explorer) or the code
//!   glyph.
//! - **Two stages (CP10.8):** the card draws from the thread model's header in two steps: the
//!   record (folder, model, "Open in" and the editors) is there at once and git follows
//!   ([`GitState::Pending`] until it arrives). The folder's last git state of this run is shown
//!   meanwhile, dimmed ([`REFRESHING_OPACITY`]) once the read has taken longer than
//!   [`super::model::GIT_DIM_AFTER`] (the quick read after every turn and refocus would otherwise
//!   blink the rows), and Push waits for the new one from the start.
//! - **The branch** (name, commits ahead and behind), **Push** and **Changes** ("Uncommitted",
//!   +N -M, the working tree's lines against `HEAD`), which opens the diff tab; hovering it shows
//!   the lines by kind of file ([`super::details_tip`]). Push (`athena_core::git_review::push_upstream`) runs only
//!   for a branch that has an upstream and commits ahead of it (else the row is disabled and says
//!   why: up to date, no upstream, no branch), pushes that branch alone to that upstream (never
//!   forced, no tags, never publishing a new branch), and asks for a second click within
//!   [`CONFIRM_WINDOW`] first: a push publishes, a mis-click must cost nothing. t3code has "Commit"
//!   there, with a menu of commit and pull-request actions; this app has no commit action, so the row
//!   stays Push and has no chevron. The branch row has none either (no branch picker): a row
//!   without a menu is one rounded rectangle with one hover level. The data is the header's
//!   ([`HeaderInfo`], read in the background by the thread model when the thread opens, when a
//!   turn ends and when the window comes to the front): this view reads it, never git.
//! - **Context**, a bar and `27k / 200k`: the last model request's prompt against the model's
//!   window, from the composer model's controls. It moved here from the composer's footer.
//!   (Not the turn footer's "243k sent in total": that adds every request of the turn, see
//!   [`super::work::Usage`] and the native Phase 8 note.) A prompt above the window is shown as
//!   it is, with a full warning bar and "over the window" in its name and tooltip (CP10.1).
//! - **Requests**, under it: how many model requests the thread has made (`100`), from the
//!   same controls, so it refreshes with the meter (CP10.1). No maximum and no bar.
//!
//! **Hover shapes** (t3code's `threadDetailsPanelStyles.ts`): a row is one rounded rectangle; with
//! two parts (the "Open in" label and its chevron) the whole rectangle takes a soft fill when the
//! pointer is anywhere on it ([`hover_fill`]: white at 8% in a dark theme, black at 3.5% in a light
//! one) and the part under the pointer a second, so it reads lighter still. The chevron part stays
//! lit while its menu is open.
//!
//! Not here: t3code's "Add project script" (this app has no project scripts), servers,
//! automations, relationships and pull requests, and the branch picker.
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

use crate::design::kit_menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _, Size as KitSize,
        button::{Button as KitButton, ButtonCustomVariant, ButtonRounded, ButtonVariants as _},
    },
    div, hsla,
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
use crate::settings::editor::{Editor, EditorChoice, EditorIcon, default_choice, unavailable};
use crate::theme::DesignTheme as _;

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
/// The hover group of the "Open in" row (t3code: `group/details-split`).
const SPLIT_GROUP: &str = "details-split";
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
            menu_open: false,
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

/// VS Code's blue and File Explorer's folder yellow: the glyphs are single-colour masks, tinted.
const EDITOR_BLUE: Hsla = Hsla { h: 0.57, s: 0.9, l: 0.55, a: 1. };
const FOLDER_YELLOW: Hsla = Hsla { h: 0.12, s: 0.9, l: 0.6, a: 1. };
/// VS Code Insiders' green.
const INSIDERS_GREEN: Hsla = Hsla { h: 0.42, s: 0.7, l: 0.45, a: 1. };

/// One entry of the editor menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub choice: EditorChoice,
    /// The default one shows the shortcut of "open in the default editor".
    pub default: bool,
    /// The editor's own logo, a PNG file (CP10.8); `None`: the bundled logo or the code glyph.
    pub picture: Option<std::path::PathBuf>,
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
            picture: None,
            choice,
        })
        .collect()
}

/// A logo's glyph and tint; `None` for the editors drawn with a Lucide glyph instead.
fn logo(icon: EditorIcon, palette: &Palette) -> Option<(&'static str, Hsla)> {
    Some(match icon {
        EditorIcon::Zed => ("icons/editor-zed.svg", palette.foreground.hsla()),
        EditorIcon::VsCode => ("icons/editor-vscode.svg", EDITOR_BLUE),
        EditorIcon::VsCodeInsiders => ("icons/editor-vscode.svg", INSIDERS_GREEN),
        EditorIcon::FileExplorer => ("icons/editor-file-explorer.svg", FOLDER_YELLOW),
        EditorIcon::Code | EditorIcon::Generic => return None,
    })
}

/// The glyph of an editor without a logo here: a code glyph for one found on this machine, the
/// "external" arrow for a custom command.
fn glyph(icon: EditorIcon) -> IconName {
    match icon {
        EditorIcon::Generic => IconName::ExternalLink,
        _ => IconName::Code,
    }
}

/// The logo as a Kit icon, for a menu item (the item sizes it): the bundled glyph or the code
/// glyph; an editor's own logo (a picture) goes through [`PopupMenuItem::picture`] instead.
fn editor_menu_icon(icon: EditorIcon, palette: &Palette) -> Icon {
    match logo(icon, palette) {
        Some((path, color)) => Icon::empty().path(path).text_color(color),
        None => Icon::new(glyph(icon)).text_color(palette.muted_foreground.hsla()),
    }
}

/// A logo: the editor's own, a PNG drawn in its own colours (CP10.8), else the bundled one,
/// tinted (Zed's and the others' glyphs are single-colour masks), else the code glyph.
fn editor_icon(
    icon: EditorIcon,
    picture: Option<&std::path::Path>,
    palette: &Palette,
) -> AnyElement {
    if let Some(picture) = picture {
        return div()
            .id("details-editor-logo")
            .flex_shrink_0()
            .size(px(16.))
            .child(gpui_kit::img(picture.to_path_buf()).size(px(16.)))
            .probe()
            .into_any_element();
    }
    let Some((path, color)) = logo(icon, palette) else {
        return row_icon(glyph(icon), palette);
    };
    div()
        .flex_shrink_0()
        .text_color(color)
        .child(Icon::empty().path(path).with_size(KitSize::Size(px(16.))))
        .into_any_element()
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
        .text_size(row_text())
        .line_height(text::SM.line_height())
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
        let mut entries = menu_entries(installed, choice);
        for entry in &mut entries {
            entry.picture = self.app.read(cx).editor_icon(&entry.choice.editor).map(Into::into);
        }
        let picture = self.app.read(cx).editor_icon(&choice.editor).map(std::path::Path::to_path_buf);
        let tint = ButtonCustomVariant::new(cx).foreground(palette.muted_foreground.hsla());
        let label_part = row_frame("details-open", palette)
            .control(gpui_kit::Role::Button, label.clone(), palette.ring.hsla())
            .flex_1()
            .rounded_r_none()
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .tooltip(tip(match &missing {
                Some(missing) => format!("{label} ({missing} was not found)"),
                None => label.clone(),
            }))
            .on_click(move |_, _, cx| {
                open_this.update(cx, |this, cx| this.open_with(None, cx));
            })
            .child(editor_icon(choice.icon, picture.as_deref(), palette))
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
        // t3code's split hairline (`THREAD_DETAILS_PANEL_SPLIT_SEPARATOR_CLASS`): 1 x 16 px of the
        // border colour at 65% between the parts, shown only while the row is hovered or its menu
        // is open, so a resting row reads as a plain row.
        let hairline = palette.border.hsla().opacity(0.65);
        div()
            .id("details-open-split")
            .group(SPLIT_GROUP)
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .rounded(radius::LG)
            .hover(move |s| s.bg(fill))
            .when(lit, move |d| d.bg(fill))
            .child(label_part)
            .child(
                div()
                    .id("details-open-chevron")
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .w(px(ROW))
                    .h_full()
                    .rounded_r(radius::LG)
                    .hover(move |s| s.bg(fill))
                    .when(lit, move |d| d.bg(fill))
                    .tooltip(tip("Choose editor"))
                    .child(
                        div()
                            .id("details-open-hairline")
                            .absolute()
                            .left(px(-0.5))
                            .top(px((ROW - 16.) / 2.))
                            .w(px(1.))
                            .h(px(16.))
                            .when(lit, move |d| d.bg(hairline))
                            .group_hover(SPLIT_GROUP, move |s| s.bg(hairline))
                            .probe(),
                    )
                    .child(chevron)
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
            .hover({
                let fill = hover_fill(cx);
                move |s| s.bg(fill)
            })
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
        vec![branch, push, self.changes_row(&changes, palette, cx)]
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
                format!("Changes, {}: {added} {removed}", ChangesRow::LABEL.to_lowercase()),
                palette.ring.hsla(),
            )
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(move |window, cx| super::details_tip::view(tip_row.clone(), window, cx))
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
            .tooltip(tip(requests_tooltip(requests)))
            .child(div().id("requests-title").flex_shrink_0().child("Requests").probe())
            .child(
                div()
                    .id("requests-number")
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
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
            .tooltip(tip(tooltip))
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
    entries.iter().fold(menu.min_w(px(WIDTH - 12.)), |menu, entry| {
        let (card, editor) = (card.clone(), entry.choice.editor.clone());
        let item = PopupMenuItem::new(entry.choice.name.clone());
        let item = match &entry.picture {
            Some(picture) => item.picture(picture.clone()),
            None => item.icon(editor_menu_icon(entry.choice.icon, &palette)),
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
                sections.push(section(
                    "details-workspace",
                    vec![self.open_row(&choice, &installed, missing, &palette, cx)],
                    &palette,
                    sections.is_empty(),
                ));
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
