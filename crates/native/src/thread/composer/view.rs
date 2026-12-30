//! The composer: the card under the timeline where the user writes. A multiline input that grows
//! to a maximum height and then scrolls (Enter sends, Shift+Enter is a new line, Ctrl+Enter steers
//! a running turn), a footer with the permission mode, how full the context is, the model and
//! effort, and the round send button (Stop while a turn runs and there is nothing to send), and,
//! above the card, the prompts queued behind a running turn, each with "Steer", "Send now",
//! "Edit" and "Remove". A queued prompt shows two lines at most, then an ellipsis (t3code's
//! `line-clamp-2`), and a click unfolds it; which ones are open is the model's, by queued id.
//! "Steer" is a switch (CP11.13, as in Zed's agent panel): on, the prompt goes in at the agent's
//! next step, off, it waits for the turn to end; "Send now" stops the turn and runs it at once.
//! The draft is kept per thread:
//! this view tells the workspace what was typed ([`ComposerViewEvent::Draft`]) and starts from
//! what was kept.
//!
//! The view reads its [`ComposerModel`] and asks it to do things; it never calls the core. A send
//! that fails leaves the text in the input and shows a toast; the input is cleared only when the
//! model says the send went through.
//!
//! t3code: `apps/web/src/components/chat/ChatComposer.tsx` (the card: `rounded-2xl`, body
//! `px-4 pt-4 pb-2`, the footer row), `ComposerSurface.tsx` (the surface and its outline),
//! `ComposerPrimaryActions.tsx` (the round `size-8` send, queue and stop buttons, tooltips),
//! `ComposerFooterControls.tsx` (the permissions; t3code shows a row of icon segments and the
//! shown mode's name below, this menu lists each mode with its name and what it asks, CP12.9),
//! `ComposerModelEffort.tsx` and `ModelPickerContent.tsx` (the
//! picker: a search box and the models on the left, "Reasoning effort" on the right; its
//! favourites on top and the star of a row, `ModelListRow.tsx`; t3code has them in a side rail,
//! here they are headings in one list),
//! `QueuedRunsControl.tsx` (the queued messages above the composer: first two of a long queue,
//! "Show all N queued", send now, edit, remove; the buttons under the message, at its right
//! edge), `ComposerPromptEditorTiptap.tsx` (`max-h-52`,
//! two lines at least), `DraftHeroHeadline.tsx` (the new-thread screen). References:
//! `app-thread-dark.png` and `app-empty-dark.png` (the card, the footer, the send button),
//! `composer-model-picker.png` (the picker) and `composer-model-picker-permission.png` (the
//! permissions menu).
//!
//! CP5.2 adds, around the same input: the `@` and `/` menus ([`super::suggest`]: the drawer above
//! the card, mentions as atomic chips in the text), the strip of attachments above the text
//! ([`super::strip`]; paste, drop and the paperclip all end in the model's `add_attachments`),
//! and the commands of the app (`/new`, `/model`, ...), which the view does itself or hands to the
//! frame as [`ComposerViewEvent::App`]. t3code: `ComposerCommandMenu.tsx`,
//! `ComposerAttachmentStrip.tsx`, `useComposerAttachmentIntake.ts` (paste and drop).
//!
//! **Skill chips** (CP11.11). A skill in the text is a chip like a file's: picked in the `/` menu,
//! or typed by hand and followed by a space. The chips are the input's tokens; what leaves the
//! view (the draft, a send, a copy) is [`Typed`]: the text and which skills are chips in it. A
//! `/name` that came in any other way (a paste from elsewhere, a mention by the agent) is text and
//! loads nothing; one copied here carries its chips on the clipboard beside the text. A click on a
//! chip opens the skill in the right panel ([`crate::thread::OpenSkillInPanel`]).
//!
//! **A sent message's editor** (CP11.17) is this view over a model whose target is that message: the
//! same input, menus, chips and strip in a card of its own ([`super::editor`]).
//!
//! Not copied: the speech button and the context row under the card (the checkout and the branch:
//! the branch is in the header and the thread details card, CP11.1), the stash menu. The context
//! meter is not here: it moved to the
//! thread details card, as in t3code (CP8.2, [`crate::thread::details`]).

use athena_core::words::plural;
use crate::design::tokens::TextWeight as _;
use crate::design::menu;
use crate::menu::FieldMenu as _;
use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use crate::design::a11y::AccessibleExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, ClipboardEntry, Context, ElementId,
    Entity, EntityInputHandler as _, EventEmitter, FocusHandle, Focusable, FontWeight,
    ImageFormat, InteractiveElement as _, IntoElement, MouseDownEvent, ParentElement as _, Pixels,
    Point, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window,
    assets::IconName,
    base,
    component::{
        Icon, Sizable as _, Size as KitSize,
        input::{
            Copy, Cut, Enter, Escape, IndentInline, Input, InputContent, InputEvent, InputState,
            MoveDown, OutdentInline,
            MoveUp, Paste, Textarea, TextareaState,
        },
    },
    canvas, div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::ask::Nav;
use super::data::{
    EFFORTS, FAVOURITES, MODELS_SHOWN, RECENT, Mode, ModelEntry, ModelMemory, context_label,
    Controls, effort_label, sendable, short_model, visible_queue,
};
use crate::thread::details::{context_ratio, context_tooltip};
use gpui_kit::component::progress::ProgressCircle;
use super::editor;
use super::mention::{self, AppCommand, Chip, Trigger, Typed};
use super::model::{Choices, ComposerEvent, ComposerModel};
use super::strip;
use super::suggest::{self, Key};
use crate::design::{
    Button,
    button::{Size, Variant, contrast, icon_button},
    icons::icon,
    toast::{Kind, ToastSpec},
    tokens::{Color, Palette, TextSize, radius, text},
};
use crate::design::middle_truncate::{DETAIL_SEPARATOR, ModelName};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::model::backend::AttachmentSource;
use crate::theme::DesignTheme as _;
use crate::thread::markdown;
use crate::thread::OpenSkillInPanel;
use crate::thread::skill_chip::Drawn;
use gpui_kit::component::text::{TextView, TextViewState};

/// The most rows the input shows before it scrolls (t3code's `max-h-52`, 208 px, at 14 px text
/// with a 1.625 line height).
pub const MAX_ROWS: usize = 9;
/// The lines of a queued prompt shown before a click (t3code's `line-clamp-2`).
const QUEUED_LINES: usize = 2;
/// Above queued prompts that no turn will take by itself (after a Stop).
const QUEUE_WAITS: &str = "Waiting: send a message, or press Send now.";
/// The fewest rows (`min-h-[calc(2lh + ...)]`).
pub const MIN_ROWS: usize = 2;
/// Where the attachments, the text, its hint and the paperclip's icon start, from the card's
/// edge (the footer's 12 px and the 6 px between a button's box and its icon; flaws 19 and 47).
pub const TEXT_EDGE: f32 = 18.;
/// The composer's widest (the timeline's content lane, `--chat-content-max-width`).
pub const LANE: f32 = crate::thread::view::LANE;
/// What the input says while it is empty: t3code's "Ask anything. @ files, $ skills, / commands"
/// without the `$` part (skills are commands here: `/name`).
pub const PLACEHOLDER: &str = "Ask anything. @ files, / commands";
/// The file dialog of the paperclip, behind a seam so a test answers without a window: it gives
/// the paths picked (`None`: cancelled).
pub type FilePicker = Rc<dyn Fn(&mut App) -> Task<Option<Vec<PathBuf>>>>;
/// What a chip has beside its label: its padding, its icon and the gap after that.
const CHIP_REST: f32 = 38.;
/// The room a model's short name keeps in the narrowest footer, before the mode's name: a longer
/// one is cut in the middle there and still says which model it is (flaw 51: "...odel" does not).
const MODEL_FLOOR: f32 = 112.;
/// The narrowest the agent's chip gets: its icon alone.
const AGENT_FLOOR: f32 = 32.;
/// The least room a footer chip's label is shown in (about four letters and the ellipsis);
/// with less, the chip is its icon.
pub const LABEL_MIN: f32 = 36.;
/// The permissions menu's width.
const MODES_WIDTH: f32 = 288.;
/// The share of the model's window from which the message box shows the context ring.
pub const RING_FROM: f32 = 0.7;
/// The context ring's panel.
const CONTEXT_WIDTH: f32 = 224.;
/// The model picker's size.
const PICKER_WIDTH: f32 = 560.;
const PICKER_HEIGHT: f32 = 340.;
/// The least a subagent's picker shrinks to: the search box and four models.
const PICKER_LEAST: f32 = 180.;
/// A subagent's picker, which has no efforts beside the models.
const CHILD_PICKER_WIDTH: f32 = 380.;
/// A model's row in the picker, and a heading between them.
const MODEL_ROW: f32 = 32.;
const MODEL_HEADING: f32 = 28.;
/// The effort column's width, and in a picker narrower than [`PICKER_NARROW`], where the models'
/// names need the room (flaw 51).
const EFFORTS_WIDTH: f32 = 180.;
const EFFORTS_NARROW: f32 = 128.;
const PICKER_NARROW: f32 = 460.;
/// The narrowest the thread's picker gets where the window has no room for [`PICKER_WIDTH`].
const PICKER_NARROWEST: f32 = 360.;
/// An id longer than this may not fit its row: the tooltip says it.
const TIP_FROM: usize = 40;
/// The rows left above the current model when the picker opens on it (CP11.9).
const MODEL_ROWS_ABOVE: usize = 3;
/// The models listed after a current one that is past the list's cut.
const MODELS_AFTER: usize = 50;

gpui_kit::actions!(
    athena_composer,
    [
        /// Escape in an open composer menu: close it.
        CloseMenu,
        /// Left or Up in the permissions menu: the row before.
        PrevMode,
        /// Right or Down in the permissions menu: the row after.
        NextMode,
        /// Up in the agent menu: the row before.
        PrevAgent,
        /// Down in the agent menu: the row after.
        NextAgent
    ]
);

/// The key context of an open menu (active while the focus is inside it).
pub const MENU_CONTEXT: &str = "ComposerMenu";
/// The added key context of the permissions menu: the arrows go along its rows.
const MODES_CONTEXT: &str = "ComposerModes";
/// The added key context of the agent menu: the arrows go along its rows.
const AGENTS_CONTEXT: &str = "ComposerAgents";
/// The agent menu's width, and the most its list takes before it scrolls.
const AGENT_WIDTH: f32 = 320.;
const AGENT_HEIGHT: f32 = 280.;

/// Registers the composer's key bindings.
pub fn bind(cx: &mut App) {
    use gpui_kit::KeyBinding;
    cx.bind_keys([
        KeyBinding::new("escape", CloseMenu, Some(MENU_CONTEXT)),
        KeyBinding::new("left", PrevMode, Some(MODES_CONTEXT)),
        KeyBinding::new("up", PrevMode, Some(MODES_CONTEXT)),
        KeyBinding::new("right", NextMode, Some(MODES_CONTEXT)),
        KeyBinding::new("down", NextMode, Some(MODES_CONTEXT)),
        KeyBinding::new("up", PrevAgent, Some(AGENTS_CONTEXT)),
        KeyBinding::new("down", NextAgent, Some(AGENTS_CONTEXT)),
        KeyBinding::new("escape", editor::CancelEdit, Some(editor::CONTEXT)),
    ]);
}

/// Which menu is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Model,
    Mode,
    /// The new thread's agent (CP11.26).
    Agent,
    /// The model menu, or the effort menu, of the subagent in this row of the panel (CP11.23).
    ChildModel(usize),
    ChildEffort(usize),
    /// The context ring's panel (CP12.13).
    Context,
}

impl Menu {
    /// It belongs to the panel above the card, not to the composer.
    pub fn of_child(self) -> bool {
        matches!(self, Menu::ChildModel(_) | Menu::ChildEffort(_))
    }

    /// It is a list of models with a search box.
    fn lists_models(self) -> bool {
        matches!(self, Menu::Model | Menu::ChildModel(_))
    }
}

/// What the composer tells the frame around it.
#[derive(Clone, Debug, PartialEq)]
pub enum ComposerViewEvent {
    /// The input's text changed: keep it as the draft of `key` (empty: forget it).
    Draft { key: String, draft: Typed },
    /// A notice to show as a toast.
    Notice(ToastSpec),
    /// An app command the user typed (`/new`, `/settings`): the frame's command id
    /// (`keymap::COMMANDS`).
    App(&'static str),
    /// A queued prompt was discarded ([`ComposerEvent::Discarded`]).
    Discarded {
        session: String,
        admission_id: String,
        text: String,
    },
}

/// The context's tokens, the model's window and the share taken, when the ring shows them.
fn ringed(controls: &Controls) -> Option<(usize, usize, f32)> {
    let (used, max) = controls.context?;
    let ratio = context_ratio(used, max);
    (ratio >= RING_FROM).then_some((used, max, ratio))
}

/// Where the input's text ends, relative to the input, as it was last painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TextEnd {
    /// The length of the text it was measured for.
    pub len: usize,
    pub at: Point<Pixels>,
    pub line_height: Pixels,
}

/// A paste on its way into the input.
struct Pasting {
    /// Where it goes in, and the skills that are chips in what is pasted.
    start: usize,
    skills: Vec<String>,
}

/// The composer of one thread (or of the new-thread screen).
pub struct ComposerView {
    pub(super) model: Entity<ComposerModel>,
    /// The draft's key (the thread's id, or `new:<project>`).
    key: String,
    pub(super) input: Entity<TextareaState>,
    search: Entity<InputState>,
    pub(super) focus: FocusHandle,
    pub(super) menu: Option<Menu>,
    /// The menu that closed itself on a mouse-down outside it, and where that press went down:
    /// the click that the same press makes on the menu's chip must not open it again.
    closed_by_outside: Option<(Menu, Point<Pixels>)>,
    /// One focus handle per row of the permissions menu (in [`Mode::ALL`]'s order), for the
    /// arrows.
    mode_focus: [FocusHandle; Mode::ALL.len()],
    /// "Compact now" in the context ring's panel.
    compact_focus: FocusHandle,
    /// One focus handle per row of the agent menu ("No agent" first), and its scroll.
    agent_focus: Vec<FocusHandle>,
    agent_scroll: ScrollHandle,
    /// The text the input held before a queued prompt was loaded into it to be edited.
    stash: Option<Typed>,
    /// What the caret asks a menu for now (`@` entries, the commands, the skills).
    pub(super) trigger: Option<Trigger>,
    /// The trigger Escape put away: the menu stays closed until the trigger changes.
    pub(super) dismissed: Option<(u8, usize)>,
    /// The highlighted row of the drawer, and the command on it (the list may be read again
    /// behind the open menu, CP11.12).
    pub(super) highlight: usize,
    pub(super) highlighted_command: Option<String>,
    pub(super) list_scroll: ScrollHandle,
    /// The model picker: the model (provider, id) the arrows or the pointer chose (`None`: the
    /// current one, or the first match of a search; not a row number, which would name another
    /// model once the list is read again behind an open picker), whether the list is still to be
    /// scrolled to it, and the list's scroll.
    model_highlight: Option<(String, String)>,
    model_reveal: bool,
    model_scroll: ScrollHandle,
    /// The favourites and recent picks as they were when the picker opened: a star or a pick moves
    /// no row while it is open (the second click of a double click would take another model).
    picker_memory: ModelMemory,
    /// The picker's height while nothing is searched, kept for the searches.
    picker_height_kept: Rc<Cell<Option<Pixels>>>,
    /// The model chip's top right corner and the window's width, at the last frame: the thread's
    /// picker is no wider than the window left of that, and no menu of the footer taller than what
    /// is above it.
    chip_corner: Rc<Cell<Option<(Point<Pixels>, Bounds<Pixels>)>>>,
    /// The scroll of the permissions menu, which a low window cuts.
    mode_scroll: ScrollHandle,
    /// The scroll of the panel's list of subagents (CP11.23).
    pub(super) models_scroll: ScrollHandle,
    /// The scroll of a change that waits for approval.
    pub(super) change_scroll: ScrollHandle,
    /// The question panel's body.
    pub(super) question_scroll: ScrollHandle,
    /// Where each of its rows' menu buttons starts in the window, as last drawn: how tall a menu
    /// above it can be.
    pub(super) models_tops: Rc<std::cell::RefCell<std::collections::HashMap<usize, Pixels>>>,
    /// A paste is on its way into the input: its references, and the skills copied as chips,
    /// become chips when its change lands (a paste that changes nothing leaves this set until the
    /// next edit, which then makes chips of the references in the text: harmless).
    pasting: Option<Pasting>,
    /// The length of the text at the last change, to tell a typed space from a longer edit.
    seen_len: usize,
    /// The words with a `/name` typed by hand while the catalog was still being read: such a name
    /// becomes a chip when the catalog has a skill of that name.
    typed_names: Vec<(Range<usize>, String)>,
    /// The parts of the text that were not typed here: pasted, or put in whole (a draft, a restored
    /// prompt). A name in them is no chip for a space typed after it.
    given: Vec<Range<usize>>,
    /// Where the text ends on screen (the ghost hint's place), set as the input is painted.
    pub(super) text_end: Rc<Cell<Option<TextEnd>>>,
    /// Where the keyboard is in the request the thread waits on (CP5.3, [`super::panel`]).
    pub(super) nav: Nav,
    /// The request `nav` belongs to.
    pub(super) ask_for: Option<String>,
    /// When it appeared (the executor's clock): its keys answer nothing for
    /// [`super::panel::KEY_GUARD`].
    pub(super) ask_shown_at: Option<std::time::Instant>,
    /// The request before it was on screen until then: a click meant for that one may still be on
    /// its way, so clicks wait for [`super::panel::KEY_GUARD`] too.
    pub(super) ask_replaced: bool,
    /// When the last one closed with none after it (the executor's clock).
    pub(super) ask_closed_at: Option<std::time::Instant>,
    /// The request the user answered last.
    pub(super) ask_answered: Option<String>,
    /// The panel shows a subagent's edit without its diff: what the subagent did arrives in
    /// batches, and the one with the edit may come after the request.
    pub(super) awaits_diff: Cell<bool>,
    /// The panel's focus: its keys work while it has it.
    pub(super) ask_focus: FocusHandle,
    /// A question's free-text answer.
    pub(super) answer_input: Entity<TextareaState>,
    /// What the input says while it is empty (it changes while the agent waits).
    pub(super) input_hint: &'static str,
    file_picker: FilePicker,
    /// How far the card sits left of the centre, under the text column moved for the details
    /// card (CP8.10, `ThreadView::set_lane_shift`).
    lane_shift: f32,
    /// What stands under the card: the new-thread screen's folder and branch (CP12.10).
    under: Option<gpui_kit::AnyView>,
    /// Where a sent message's editor was last drawn in the window: its menu goes where there is
    /// room.
    pub(super) card: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The width of the bubble a sent message's editor stands in for.
    pub(super) bubble_width: Option<Pixels>,
    /// What had the keyboard in that editor when it was last drawn.
    pub(super) keyboard: Option<FocusHandle>,
    /// It writes to a subagent ([`super::child`], CP12.2): text only, in the right panel.
    pub(super) of_child: bool,
    /// The keyboard on that one's round button, Send or Stop: a click puts it there.
    pub(super) button_focus: FocusHandle,
    /// When a message of the thread's was last sent (the executor's clock): for
    /// [`super::panel::KEY_GUARD`] a click on Stop, which stands where Send did, does nothing.
    sent_at: Option<std::time::Instant>,
    /// The window's height when it was last drawn: what waits takes a share of it.
    pub(super) window_height: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ComposerViewEvent> for ComposerView {}

impl Focusable for ComposerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ComposerView {
    /// The composer over `model`, starting with `draft` in the input.
    pub fn new(
        model: Entity<ComposerModel>,
        key: String,
        draft: Option<Typed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // In a sent message's editor the thread scrolls, not the input, up to a taller limit.
        let edits = model.read(cx).sent_message().is_some();
        let of_child = model.read(cx).subagent().is_some();
        let (least, most, hint) = if edits {
            (1, editor::MAX_ROWS, editor::PLACEHOLDER)
        } else if of_child {
            (MIN_ROWS, MAX_ROWS, super::child::PLACEHOLDER)
        } else {
            (MIN_ROWS, MAX_ROWS, PLACEHOLDER)
        };
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .context_menu(false)
                .auto_grow(least, most)
                .submit_on_enter(true)
                // A subagent's is drawn over the input: Kit's does not go on in a second line.
                // Drawn by the composer, over the empty input.
                .placeholder("")
        });
        let draft = draft.filter(|d| !d.text.is_empty());
        let seen_len = draft.as_ref().map_or(0, |d| d.text.len());
        if let Some(draft) = draft {
            // A draft is text and its skills' names; the references in it are chips again.
            input.update(cx, |input, cx| match of_child {
                true => input.set_value(draft.text, window, cx),
                false => input.set_value(content_of(&draft), window, cx),
            });
        }
        let search = cx.new(|cx| InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Search models..."));
        let answer_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .context_menu(false)
                .auto_grow(1, 4)
                .submit_on_enter(true)
                .placeholder(super::panel::FIELD_HINT)
        });
        let mut subscriptions = vec![
            // A request arriving or closing moves the keyboard (the panel takes it, or gives it back).
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.sync_ask(window, cx);
                this.sync_agent_menu(window, cx);
                this.sync_context_menu(window, cx);
                this.settle_typed_names(cx);
                cx.notify();
            }),
            cx.subscribe_in(&answer_input, window, Self::on_answer_event),
            cx.observe(&answer_input, |_, _, cx| cx.notify()),
            cx.subscribe_in(&model, window, Self::on_model_event),
            cx.subscribe_in(&input, window, Self::on_input_event),
            // The caret moving is no change of the text, but it moves the trigger.
            cx.observe(&input, |this, _, cx| this.sync_trigger(cx)),
            cx.subscribe_in(&search, window, Self::on_search_event),
        ];
        if let Some(thread) = model.read(cx).asked_in().cloned() {
            subscriptions.push(cx.observe(&thread, |this, _, cx| {
                if this.awaits_diff.get() {
                    cx.notify();
                }
            }));
        }
        let mut view = Self {
            model,
            key,
            input,
            search,
            focus: cx.focus_handle(),
            menu: None,
            closed_by_outside: None,
            mode_focus: std::array::from_fn(|_| cx.focus_handle().tab_index(0).tab_stop(true)),
            compact_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            agent_focus: Vec::new(),
            agent_scroll: ScrollHandle::new(),
            stash: None,
            trigger: None,
            dismissed: None,
            highlight: 0,
            highlighted_command: None,
            list_scroll: ScrollHandle::new(),
            model_highlight: None,
            model_reveal: false,
            model_scroll: ScrollHandle::new(),
            picker_memory: ModelMemory::default(),
            picker_height_kept: Rc::default(),
            chip_corner: Rc::default(),
            mode_scroll: ScrollHandle::new(),
            models_scroll: ScrollHandle::new(),
            question_scroll: ScrollHandle::new(),
            change_scroll: ScrollHandle::new(),
            models_tops: Rc::default(),
            pasting: None,
            seen_len,
            typed_names: Vec::new(),
            given: vec![0..seen_len],
            text_end: Rc::default(),
            nav: Nav::default(),
            ask_for: None,
            ask_shown_at: None,
            ask_replaced: false,
            ask_closed_at: None,
            ask_answered: None,
            awaits_diff: Cell::new(false),
            ask_focus: cx.focus_handle(),
            answer_input,
            input_hint: hint,
            file_picker: real_file_picker(),
            lane_shift: 0.,
            under: None,
            card: Rc::default(),
            bubble_width: None,
            keyboard: None,
            of_child,
            button_focus: cx.focus_handle(),
            sent_at: None,
            window_height: 0.,
            _subscriptions: subscriptions,
        };
        if of_child {
            // It has the keyboard when the user goes there, not because it came on screen.
            view.sync_ask(window, cx);
            return view;
        }
        view.focus_input(window, cx);
        if edits {
            view.begin_editor(window, cx);
        }
        view.want_commands(cx);
        view
    }

    /// The model.
    pub fn model(&self) -> &Entity<ComposerModel> {
        &self.model
    }

    /// Puts `view` under the card, as wide as it.
    pub fn set_under(&mut self, view: gpui_kit::AnyView, cx: &mut Context<Self>) {
        self.under = Some(view);
        cx.notify();
    }

    /// Moves the card `shift` px left of the centre, under the text column (CP8.10).
    pub fn set_lane_shift(&mut self, shift: f32, cx: &mut Context<Self>) {
        if (self.lane_shift - shift).abs() >= 0.01 {
            self.lane_shift = shift;
            cx.notify();
        }
    }

    /// The input's state.
    pub fn input(&self) -> &Entity<TextareaState> {
        &self.input
    }

    /// What the input says while it is empty.
    pub fn input_hint(&self) -> &str {
        self.input_hint
    }

    /// The model picker's search field.
    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The draft key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The open menu.
    pub fn open_menu(&self) -> Option<Menu> {
        self.menu
    }

    /// What the input holds.
    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The skill chips in the input, in order.
    fn skill_chips(&self, cx: &App) -> Vec<(Range<usize>, String)> {
        self.input
            .read(cx)
            .tokens()
            .iter()
            .filter_map(|span| {
                Chip::skill_of_id(span.token().id()).map(|name| (span.range(), name.to_string()))
            })
            .collect()
    }

    /// What the input holds, with its skill chips.
    pub fn typed(&self, cx: &App) -> Typed {
        mention::typed_with_chips(&self.text(cx), &self.skill_chips(cx))
    }

    /// Puts the cursor in the input.
    pub fn focus_input(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Replaces what the input holds (without telling anyone but the draft). No `/name` in `text`
    /// is a chip: see [`Self::set_typed`].
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_typed(&text.into(), window, cx);
    }

    /// [`Self::set_text`] with skill chips.
    pub fn set_typed(&mut self, typed: &Typed, window: &mut Window, cx: &mut Context<Self>) {
        let of_child = self.of_child;
        self.input.update(cx, |input, cx| match of_child {
            true => input.set_value(typed.text.clone(), window, cx),
            false => input.set_value(content_of(typed), window, cx),
        });
        self.seen_len = typed.text.len();
        self.typed_names.clear();
        self.given = vec![0..self.seen_len];
        // `set_value` is not a change the input announces: the draft follows it here.
        cx.emit(ComposerViewEvent::Draft {
            key: self.key.clone(),
            draft: typed.clone(),
        });
        self.want_commands(cx);
        cx.notify();
    }

    /// Puts `reference` (`@file:src/a.rs`) at the end of the draft as a chip, after a space unless
    /// the text is empty or ends in one, with a space after it, and the cursor at the end of the
    /// input (the Files tab's "Mention in the message").
    pub fn mention(&mut self, reference: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut typed = self.typed(cx);
        let text = &mut typed.text;
        if !text.is_empty() && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        text.push_str(reference);
        text.push(' ');
        self.set_typed(&typed, window, cx);
        self.caret_to_end(cx);
        self.focus_input(window, cx);
    }

    /// The input changed by a call, not a key: the draft and the menus follow.
    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        self.follow_edit(cx);
        let draft = self.typed(cx);
        cx.emit(ComposerViewEvent::Draft {
            key: self.key.clone(),
            draft,
        });
        self.want_commands(cx);
        self.sync_trigger(cx);
        cx.notify();
    }

    /// Notes the text's length after an edit, and where the parts not typed here are now.
    fn follow_edit(&mut self, cx: &App) {
        let (len, cursor) = {
            let input = self.input.read(cx);
            (input.value().len(), input.cursor())
        };
        let old = std::mem::replace(&mut self.seen_len, len);
        mention::shift_ranges(&mut self.given, old, len, cursor);
    }

    /// Reads the command catalog when the text is a command (a send asks it what the name is, the
    /// hint what may follow).
    fn want_commands(&mut self, cx: &mut Context<Self>) {
        if !self.of_child && self.input.read(cx).value().starts_with('/') {
            self.model.update(cx, |m, cx| m.load_commands(cx));
        }
    }

    /// Makes the references in the text chips again, and `skills` (their places and names) chips
    /// beside those that are.
    fn retokenise(&mut self, skills: Vec<(Range<usize>, String)>, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let mut chips = self.skill_chips(cx);
        for (range, name) in skills {
            if !chips.iter().any(|(taken, _)| overlap(taken, &range)) {
                chips.push((range, name));
            }
        }
        let content = content_with(
            &text,
            chips
                .into_iter()
                .map(|(range, name)| (range, Chip::skill(&name)))
                .chain(mention::reference_chips(&text)),
        );
        self.input.update(cx, |input, cx| {
            let _ = input.set_tokens(content, cx);
        });
    }

    /// What was pasted landed: its references and the skills copied as chips are chips.
    fn pasted(&mut self, pasting: Pasting, cx: &mut Context<Self>) {
        let (text, end) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let skills = text
            .get(pasting.start..end)
            .map(|pasted| {
                mention::skill_spans(pasted, &pasting.skills)
                    .into_iter()
                    .map(|(range, name)| {
                        (
                            pasting.start + range.start..pasting.start + range.end,
                            name,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        if pasting.start < end {
            self.given.push(pasting.start..end);
        }
        self.retokenise(skills, cx);
    }

    /// A space (or a new line) was typed into the text that was `before` bytes long: the word
    /// before it becomes a chip when it names a skill and was typed too.
    fn chip_typed_name(&mut self, before: usize, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let input = self.input.read(cx);
            if !input.selected_range().is_empty() {
                return;
            }
            (input.value().to_string(), input.cursor())
        };
        let Some(space) = text[..cursor]
            .chars()
            .next_back()
            .filter(|c| c.is_whitespace())
        else {
            return;
        };
        if text.len() != before + space.len_utf8() {
            return;
        }
        let end = cursor - space.len_utf8();
        let start = text[..end]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, c)| at + c.len_utf8());
        if text[start..end].contains('/') {
            self.model.update(cx, |m, cx| m.load_commands(cx));
            self.typed_names
                .push((start..end, text[start..end].to_string()));
            self.settle_typed_names(cx);
        }
    }

    /// Makes the names typed by hand chips, once the catalog can say whether they are skills'.
    fn settle_typed_names(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if self.typed_names.is_empty() || model.commands_loading() {
            return;
        }
        // A list being read again may lack a skill added since the last look: a name it does not
        // know waits for the new one. A name it knows does not wait: the message may be sent now.
        let refreshing = model.commands_refreshing();
        let names: Vec<String> = model
            .commands()
            .into_iter()
            .filter(|c| c.origin == mention::CommandOrigin::Skill)
            .map(|c| c.name)
            .collect();
        let text = self.text(cx);
        let mut found = Vec::new();
        for (range, word) in std::mem::take(&mut self.typed_names) {
            // Moved, changed or written on since it was typed: it is left alone.
            let whole = text
                .get(range.end..)
                .is_some_and(|rest| rest.starts_with(char::is_whitespace));
            if !whole || text.get(range.clone()) != Some(word.as_str()) {
                continue;
            }
            let spans = mention::skill_spans(&word, &names);
            if spans.is_empty() && refreshing {
                self.typed_names.push((range, word));
                continue;
            }
            found.extend(
                spans
                    .into_iter()
                    .map(|(at, name)| (range.start + at.start..range.start + at.end, name))
                    .filter(|(at, _)| !self.given.iter().any(|g| g.contains(&at.start))),
            );
        }
        if found.is_empty() {
            return;
        }
        self.retokenise(found, cx);
        self.edited(cx);
    }

    /// The selected text with its skill chips (`None`: nothing is selected, or no chip is).
    fn selected_chips(&self, cx: &App) -> Option<Typed> {
        let selected = self.input.read(cx).selected_range();
        let skills: Vec<String> = self
            .skill_chips(cx)
            .into_iter()
            .filter(|(range, _)| selected.start <= range.start && range.end <= selected.end)
            .map(|(_, name)| name)
            .collect();
        if skills.is_empty() {
            return None;
        }
        let text = self.text(cx).get(selected)?.to_string();
        Some(Typed::new(text, &skills))
    }

    /// Ctrl+C and Ctrl+X over skill chips: once the input has copied the text, the clipboard gets
    /// it with the chips beside it, so a paste into a composer brings them back.
    fn copy_chips(&mut self, cx: &mut Context<Self>) {
        if let Some(typed) = self.selected_chips(cx) {
            cx.defer(move |cx| cx.write_to_clipboard(mention::clipboard_item(&typed)));
        }
    }

    /// Measures where the text ends, painted after the input: a hint may stand there.
    fn measure_end(&self, cx: &mut Context<Self>) -> AnyElement {
        let (input, kept, view) = (self.input.clone(), self.text_end.clone(), cx.weak_entity());
        canvas(
            |_, _, _| (),
            move |bounds, _, _, cx| {
                let state = input.read(cx);
                let len = state.value().len();
                let end = state.range_to_bounds(&(len..len)).map(|end| TextEnd {
                    len,
                    at: end.origin - bounds.origin,
                    line_height: end.size.height,
                });
                if kept.replace(end) != end {
                    let view = view.clone();
                    // After this frame: a view cannot ask to be drawn again while it is.
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// Puts the caret at the end of the text and reads what it asks for (stories: a menu open
    /// over a draft).
    pub fn caret_to_end(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let end = input.value().len();
            input.set_selected_range(end..end, cx);
        });
        self.sync_trigger(cx);
    }

    /// Replaces the file dialog (a test's).
    pub fn set_file_picker(&mut self, picker: FilePicker) {
        self.file_picker = picker;
    }

    // --- attachments --------------------------------------------------------------------------

    /// Whether the thread runs a turn (what a drop onto it is told).
    pub fn turn_running(&self, cx: &gpui_kit::App) -> bool {
        self.model.read(cx).running()
    }

    /// The paperclip: asks for files, which are attached once chosen.
    pub fn pick_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let picked = (self.file_picker)(cx);
        cx.spawn(async move |this, cx| {
            if let Some(paths) = picked.await {
                let _ = this.update(cx, |this, cx| this.attach_paths(paths, cx));
            }
        })
        .detach();
    }

    /// Attaches files (dropped, picked or pasted from Explorer).
    pub fn attach_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let sources = paths.into_iter().map(AttachmentSource::Path).collect();
        self.model
            .update(cx, |m, cx| m.add_attachments(sources, cx));
    }

    /// What Ctrl+V finds on the clipboard: an image or files with no text are attached (the
    /// paste is taken); anything else is the input's own paste, and the references in it become
    /// chips when it lands. True when the paste was taken.
    pub fn paste_attachments(&mut self, cx: &mut Context<Self>) -> bool {
        if self.of_child {
            return false;
        }
        let start = self.input.read(cx).selected_range().start;
        let pasting = |skills| Some(Pasting { start, skills });
        let Some(item) = cx.read_from_clipboard() else {
            self.pasting = pasting(Vec::new());
            return false;
        };
        // A spreadsheet cell puts a picture beside its text: the text is what was meant.
        if item.text().is_some_and(|t| !t.trim().is_empty()) {
            self.pasting = pasting(mention::copied_skills(&item));
            return false;
        }
        let mut sources = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    let mime = match image.format {
                        ImageFormat::Jpeg => "image/jpeg",
                        ImageFormat::Gif => "image/gif",
                        ImageFormat::Webp => "image/webp",
                        ImageFormat::Bmp => "image/bmp",
                        ImageFormat::Tiff => "image/tiff",
                        _ => "image/png",
                    };
                    sources.push(AttachmentSource::Bytes {
                        data: std::sync::Arc::new(image.bytes.clone()),
                        name: super::attach::pasted_name(mime),
                    });
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    sources.extend(paths.paths().iter().cloned().map(AttachmentSource::Path))
                }
                ClipboardEntry::String(_) => {}
            }
        }
        if sources.is_empty() {
            self.pasting = pasting(Vec::new());
            return false;
        }
        self.model
            .update(cx, |m, cx| m.add_attachments(sources, cx));
        true
    }

    // --- events -------------------------------------------------------------------------------

    fn on_input_event(
        &mut self,
        input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let before = self.seen_len;
                self.follow_edit(cx);
                match self.pasting.take() {
                    Some(pasting) => self.pasted(pasting, cx),
                    None if self.of_child => {
                        let text = self.text(cx);
                        self.model.update(cx, |m, cx| m.child_text_changed(&text, cx));
                    }
                    None => self.chip_typed_name(before, cx),
                }
                self.edited(cx);
            }
            InputEvent::PressEnter { secondary, shift } => {
                // Shift+Enter is a new line (the input inserted it); an Enter that ends an IME
                // composition belongs to the IME, not to us.
                if *shift && !*secondary {
                    return;
                }
                let composing = input.update(cx, |input, cx| {
                    input.marked_text_range(window, cx).is_some()
                });
                if composing {
                    return;
                }
                self.submit(*secondary, window, cx);
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn on_search_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                // A new search highlights its first match; an emptied one the current model.
                self.model_highlight = None;
                self.model_reveal = true;
                cx.notify();
            }
            // Enter takes the highlighted model, as t3code's picker does.
            InputEvent::PressEnter { .. } => {
                let matches = self.matches(cx);
                if let Some((_, row)) = matches.get(self.highlighted_model(&matches, cx)).cloned() {
                    self.pick_model(&row.provider, &row.model, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_answer_event(
        &mut self,
        input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { secondary, shift } => {
                if *shift && !*secondary {
                    return;
                }
                let composing = input.update(cx, |input, cx| {
                    input.marked_text_range(window, cx).is_some()
                });
                if composing {
                    return;
                }
                // The one on screen; `send_field` takes no other.
                if let Some(id) = self.ask_for.clone() {
                    self.send_field(&id, window, cx);
                }
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn on_model_event(
        &mut self,
        _: &Entity<ComposerModel>,
        event: &ComposerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ComposerEvent::Sent { text } => {
                // Cleared unless the user already wrote something else meanwhile.
                if self.text(cx) == *text {
                    self.set_text("", window, cx);
                }
                self.restore_stash(window, cx);
                self.sent_at = Some(cx.background_executor().now());
                // Send was clicked, and Stop takes its place: what is typed next is the next message.
                if self.of_child && self.button_focus.is_focused(window) {
                    self.focus_input(window, cx);
                }
            }
            ComposerEvent::Failed { typed, why } => {
                if self.text(cx).is_empty() {
                    self.set_typed(typed, window, cx);
                }
                // In a subagent's pane the reason is over the message box.
                if self.of_child {
                    return;
                }
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Error, "Could not send the message")
                        .description(why.clone()),
                ));
            }
            ComposerEvent::Restore { typed, why } => {
                let mut restored = self.typed(cx);
                if restored.text.trim().is_empty() {
                    restored = typed.clone();
                } else {
                    restored.text = format!("{}\n\n{}", restored.text, typed.text);
                    restored.skills.extend(typed.skills.iter().cloned());
                }
                let restored = Typed::new(restored.text, &restored.skills);
                self.set_typed(&restored, window, cx);
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Warning, "A queued message could not start")
                        .description(format!("It is back in the composer. {why}")),
                ));
            }
            ComposerEvent::Edit { typed } => {
                if self.stash.is_none() {
                    self.stash = Some(self.typed(cx));
                }
                self.set_typed(typed, window, cx);
                self.focus_input(window, cx);
            }
            ComposerEvent::EditEnded => {
                // Sent as a replacement: `Sent` clears the input; cancelled: give back the draft.
                self.restore_stash(window, cx);
            }
            ComposerEvent::EditOvertaken { typed } => {
                let edit = self.typed(cx);
                if edit.text.trim().is_empty() || edit.text.trim() == typed.text.trim() {
                    self.restore_stash(window, cx);
                    return;
                }
                // The edit stays, as a message of its own, after the draft it had put aside.
                if let Some(stash) = self.stash.take().filter(|s| !s.text.trim().is_empty()) {
                    let mut skills = stash.skills.clone();
                    skills.extend(edit.skills.iter().cloned());
                    let both = Typed::new(format!("{}\n\n{}", stash.text, edit.text), &skills);
                    self.set_typed(&both, window, cx);
                }
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Info, "The message was sent before your edit").description(
                        "It went as it was. Your edit is in the message box: send it as a new \
                         message, or clear it.",
                    ),
                ));
            }
            ComposerEvent::Discarded {
                session,
                admission_id,
                text,
            } => cx.emit(ComposerViewEvent::Discarded {
                session: session.clone(),
                admission_id: admission_id.clone(),
                text: text.clone(),
            }),
            ComposerEvent::Problem { title, why } => {
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Error, title.clone()).description(why.clone()),
                ));
            }
            ComposerEvent::Notice { title, why } => {
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Info, title.clone()).description(why.clone()),
                ));
            }
            ComposerEvent::Answer { command, text } => {
                cx.emit(ComposerViewEvent::Notice(
                    ToastSpec::new(Kind::Info, command.clone()).description(text.clone()),
                ));
            }
            ComposerEvent::App(command) => match command.workspace_id() {
                Some(id) => cx.emit(ComposerViewEvent::App(id)),
                // The model picker is this composer's own.
                None if *command == AppCommand::Model => {
                    if self.menu != Some(Menu::Model) {
                        self.toggle_menu(Menu::Model, window, cx);
                    }
                }
                // `/compact` is run by the composer's model; it never comes here.
                None => {}
            },
            // The app model's.
            ComposerEvent::ModelsPicked { .. } => {}
            ComposerEvent::Created { .. } => {
                // The text moves to the new thread's first send: this draft is done.
                cx.emit(ComposerViewEvent::Draft {
                    key: self.key.clone(),
                    draft: Typed::default(),
                });
            }
        }
    }

    /// After a queued prompt's edit was sent or cancelled: the draft that was in the input comes back.
    fn restore_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(stash) = self.stash.take() {
            self.set_typed(&stash, window, cx);
        }
    }

    /// Enter (or Ctrl+Enter for `steer`) or the send button.
    pub fn submit(&mut self, steer: bool, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        // A chip was written right up against: the input holds what is sent, so that the send
        // finds its text again when it clears it.
        if typed.text != self.text(cx) {
            self.set_typed(&typed, window, cx);
        }
        self.model.update(cx, |m, cx| m.send(typed, steer, cx));
    }

    /// The stop button.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.stop(cx));
    }

    /// A click on the round button, Send or Stop.
    fn round_clicked(&mut self, stop: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A subagent's has the same two rules in its own places ([`super::child`]).
        if self.of_child {
            match stop {
                true => self.stop(cx),
                false => self.submit(false, window, cx),
            }
            return;
        }
        let now = cx.background_executor().now();
        if stop {
            // The second click of a double click on Send does not stop what the first started.
            let just_sent =
                |at| now.saturating_duration_since(at) < super::panel::KEY_GUARD;
            if !self.sent_at.is_some_and(just_sent) {
                self.stop(cx);
            }
        } else {
            self.sent_at = Some(now);
            self.submit(false, window, cx);
        }
        // The click took the keyboard: what is typed next is the next message.
        self.focus_input(window, cx);
    }

    // --- the menus ----------------------------------------------------------------------------

    /// A click on a menu's chip: opens the menu, or closes it when it is open. The open menu
    /// closes itself when the mouse goes down outside it (on the chip too, in the capture phase,
    /// before the chip sees the press): the click of that same press, recognised by where it went
    /// down, leaves the menu closed instead of opening it again.
    pub(super) fn chip_clicked(
        &mut self,
        menu: Menu,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let down = match event {
            ClickEvent::Mouse(click) => Some(click.down.position),
            _ => None,
        };
        let closed_by_this_press = self
            .closed_by_outside
            .take()
            .is_some_and(|(closed, at)| closed == menu && Some(at) == down);
        if closed_by_this_press {
            return;
        }
        self.toggle_menu(menu, window, cx);
    }

    /// Opens `menu`, or closes it when it is open.
    pub fn toggle_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu == Some(menu) {
            self.close_menu(window, cx);
            return;
        }
        self.menu = Some(menu);
        if let Some(trigger) = &self.trigger {
            self.dismissed = Some(trigger.key());
        }
        match menu {
            Menu::Model | Menu::ChildModel(_) => {
                self.model_highlight = None;
                self.model_reveal = true;
                self.picker_height_kept.set(None);
                self.model.update(cx, |m, cx| m.load_choices(cx));
                self.picker_memory = self.model.read(cx).model_memory(cx);
                self.search
                    .update(cx, |search, cx| search.set_value("", window, cx));
                self.search
                    .update(cx, |search, cx| search.focus(window, cx));
            }
            Menu::Mode => {
                let current = self.model.read(cx).controls().mode;
                let at = Mode::ALL.iter().position(|&m| m == current).unwrap_or(0);
                crate::design::scroll::reveal(&self.mode_scroll, at, Mode::ALL.len());
                window.focus(&self.focus, cx)
            }
            Menu::Agent => {
                // Another program may have written or removed an agent since.
                self.model.update(cx, |m, cx| m.refresh_agents(cx));
                let at = self.picked_agent_row(cx);
                self.agent_rows(self.model.read(cx).agents().len() + 1, cx);
                window.focus(&self.agent_focus[at], cx);
                self.agent_scroll.scroll_to_item(at);
            }
            Menu::Context => window.focus(&self.compact_focus, cx),
            // Its keys are the panel's ([`Self::ask_key`]).
            Menu::ChildEffort(row) => {
                self.nav.effort_at = super::models::effort_row(self.nav.picks.get(row));
                window.focus(&self.ask_focus, cx);
            }
        }
        cx.notify();
    }

    /// Closes the open menu and puts the cursor back in the input (or the keyboard back on the
    /// panel, for a menu of the panel's).
    pub fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            if menu.of_child() {
                window.focus(&self.ask_focus, cx);
            } else {
                self.focus_input(window, cx);
            }
            cx.notify();
        }
    }

    /// The picked agent's row in the agent menu (0: "No agent").
    fn picked_agent_row(&self, cx: &App) -> usize {
        let model = self.model.read(cx);
        model
            .agent()
            .and_then(|picked| model.agents().iter().position(|a| a.name == picked.name))
            .map_or(0, |at| at + 1)
    }

    /// Focus handles for `rows` rows of the agent menu.
    fn agent_rows(&mut self, rows: usize, cx: &mut Context<Self>) {
        while self.agent_focus.len() < rows {
            self.agent_focus
                .push(cx.focus_handle().tab_index(0).tab_stop(true));
        }
        self.agent_focus.truncate(rows);
    }

    /// The agents were read again with the menu open: without any left it closes, and the
    /// keyboard is never left on a row that is gone.
    fn sync_agent_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Agent) {
            return;
        }
        let agents = self.model.read(cx).agents().len();
        if agents == 0 {
            return self.close_menu(window, cx);
        }
        let on_gone_row = self
            .agent_focus
            .iter()
            .skip(agents + 1)
            .any(|handle| handle.is_focused(window));
        self.agent_rows(agents + 1, cx);
        if on_gone_row {
            window.focus(&self.agent_focus[agents], cx);
        }
    }

    /// The conversation shrank below the ring's share with its panel open (a turn compacted it):
    /// the panel closes with the ring, and the keyboard is not left on it.
    fn sync_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Context) || ringed(self.model.read(cx).controls()).is_some() {
            return;
        }
        if self.compact_focus.is_focused(window) {
            self.close_menu(window, cx);
        } else {
            self.menu = None;
        }
    }

    /// An arrow in the agent menu: the focus moves `by` rows from the focused one (from the
    /// picked agent's when none is), round the ends.
    fn step_agent(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.agent_focus.len() as isize;
        if rows == 0 {
            return;
        }
        let from = self
            .agent_focus
            .iter()
            .position(|handle| handle.is_focused(window))
            .unwrap_or_else(|| self.picked_agent_row(cx));
        let to = (from as isize + by).rem_euclid(rows) as usize;
        window.focus(&self.agent_focus[to], cx);
        self.agent_scroll.scroll_to_item(to);
        cx.notify();
    }

    /// Picks the new thread's agent (`None`: no agent) and closes the menu.
    pub fn pick_agent(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.pick_agent(name, cx));
        self.close_menu(window, cx);
    }

    /// An arrow in the permissions menu: the focus moves `by` rows from the focused one
    /// (from the thread's mode when none is), round the ends.
    fn step_mode(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.model.read(cx).controls().mode;
        let from = self
            .focused_mode(window)
            .unwrap_or_else(|| Mode::ALL.iter().position(|&m| m == current).unwrap_or(0));
        let to = (from as isize + by).rem_euclid(Mode::ALL.len() as isize) as usize;
        window.focus(&self.mode_focus[to], cx);
        crate::design::scroll::reveal(&self.mode_scroll, to, Mode::ALL.len());
        cx.notify();
    }

    /// The focused row of the permissions menu, as an index of [`Mode::ALL`].
    fn focused_mode(&self, window: &Window) -> Option<usize> {
        self.mode_focus
            .iter()
            .position(|handle| handle.is_focused(window))
    }

    pub(super) fn close_by_outside_click(
        &mut self,
        down: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A press on a right-click menu of ours (the model search field's) is not "outside".
        if crate::menu::is_open(window, cx) {
            return;
        }
        if let Some(menu) = self.menu.take() {
            self.closed_by_outside = Some((menu, down.position));
            // The search box that had the keyboard is gone with the menu.
            if menu.of_child() {
                window.focus(&self.ask_focus, cx);
            }
            cx.notify();
        }
    }

    /// The provider and model the open picker is about: the thread's, or a subagent's.
    fn picker_current(&self, cx: &App) -> (String, String) {
        if let Some(Menu::ChildModel(row)) = self.menu
            && let Some(pick) = self.nav.picks.get(row)
        {
            return (pick.provider.clone(), pick.model.clone());
        }
        let controls = self.model.read(cx).controls();
        (controls.provider.clone(), controls.model.clone())
    }

    /// The models matching the search, as the list shows them, each with the heading it stands
    /// under: favourites, recent picks, then the providers ([`ModelMemory::arrange`]).
    fn matches(&self, cx: &App) -> Vec<(String, ModelEntry)> {
        let model = self.model.read(cx);
        let Choices::Ready(choices) = model.choices() else {
            return Vec::new();
        };
        let (provider, id) = self.picker_current(cx);
        let query = self.search.read(cx).value().to_string();
        let found = choices.filter(&query);
        let arranged = self.picker_memory.arrange(&found);
        // The list is cut at `MODELS_SHOWN`, but never at or before the current model: the picker
        // opens on it, with the models after it a Down away.
        let current = arranged
            .iter()
            .position(|(_, e)| e.provider == provider && e.model == id);
        arranged
            .into_iter()
            .take(MODELS_SHOWN.max(current.map_or(0, |at| at + 1 + MODELS_AFTER)))
            .map(|(heading, entry)| (heading, entry.clone()))
            .collect()
    }

    /// The picker's highlighted row, which Enter takes: the one the arrows or the pointer chose,
    /// else the current model's while nothing is searched, else the first.
    fn highlighted_model(&self, matches: &[(String, ModelEntry)], cx: &App) -> usize {
        let row_of = |provider: &str, model: &str| {
            matches
                .iter()
                .position(|(_, e)| e.provider == provider && e.model == model)
        };
        if let Some((provider, model)) = &self.model_highlight
            && let Some(row) = row_of(provider, model)
        {
            return row;
        }
        if !self.search.read(cx).value().is_empty() {
            return 0;
        }
        let (provider, model) = self.picker_current(cx);
        row_of(&provider, &model).unwrap_or(0)
    }

    /// Up or Down in the model picker: the highlight moves round the list and stays in view.
    fn step_model(&mut self, by: isize, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        if matches.is_empty() {
            return;
        }
        let from = self.highlighted_model(&matches, cx) as isize;
        let to = (from + by).rem_euclid(matches.len() as isize) as usize;
        let entry = &matches[to].1;
        self.model_highlight = Some((entry.provider.clone(), entry.model.clone()));
        // The list's children are the rows and the headings between them.
        let child = to + headings_before(&matches, to + 1);
        let children = matches.len() + headings_before(&matches, matches.len());
        crate::design::scroll::reveal(&self.model_scroll, if to == 0 { 0 } else { child }, children);
        cx.notify();
    }

    /// Scrolls the picker's list to the highlighted row once there are rows: on opening to the
    /// current model, after typing to the top. The rows are one height, so the place is computed
    /// rather than read from a list that may not have been laid out yet.
    fn reveal_model(&mut self, cx: &App) {
        if !self.model_reveal || !self.menu.is_some_and(Menu::lists_models) {
            return;
        }
        // The list can be here before the thread's own model is: which row is the current one is
        // not known yet.
        if self.menu == Some(Menu::Model)
            && self.model_highlight.is_none()
            && self.search.read(cx).value().is_empty()
            && !self.model.read(cx).loaded()
        {
            return;
        }
        let matches = self.matches(cx);
        if matches.is_empty() {
            return;
        }
        let row = self.highlighted_model(&matches, cx);
        let first = row.saturating_sub(MODEL_ROWS_ABOVE);
        let above = first as f32 * MODEL_ROW + headings_before(&matches, first) as f32 * MODEL_HEADING;
        self.model_scroll
            .set_offset(gpui_kit::point(px(0.), px(-above)));
        self.model_reveal = false;
    }

    /// Picks a model; the picker stays open, so the effort can be chosen next (CP11.1: t3code
    /// lists the effort beside the models). The cursor stays in the search box.
    pub fn pick_model(
        &mut self,
        provider: &str,
        model: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A subagent's row has its effort in a menu of its own: this one is done.
        if let Some(Menu::ChildModel(row)) = self.menu {
            self.model
                .update(cx, |m, cx| m.used_model(provider, model, cx));
            self.nav.set_model(row, provider, model);
            self.keep_picks(cx);
            self.close_menu(window, cx);
            return;
        }
        self.model
            .update(cx, |m, cx| m.pick_model(provider, model, cx));
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
        cx.notify();
    }

    /// Picks an effort; the picker closes (the last choice made in it).
    pub fn pick_effort(&mut self, effort: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.model
            .update(cx, |m, cx| m.pick_effort(Some(effort), cx));
        self.close_menu(window, cx);
    }

    /// Picks a mode; the menu closes.
    pub fn pick_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.pick_mode(mode, cx));
        self.close_menu(window, cx);
    }
}

fn mode_icon(mode: Mode) -> IconName {
    match mode {
        Mode::Manual => IconName::Lock,
        Mode::Plan => IconName::ClipboardList,
        Mode::AcceptEdits => IconName::Pencil,
        Mode::Auto => IconName::ShieldCheck,
        Mode::Yolo => IconName::ShieldOff,
    }
}

/// The Stop button's ground, icon and hover: the theme's `error` (CP11.9), so that it is not the
/// send button's twin. The icon is white while white stands out enough on it (3:1, WCAG's bar for
/// an icon), else black (a theme's pale error colour).
pub fn stop_colors(palette: &Palette) -> (Color, Color, Color) {
    let ground = palette.error.over(palette.background);
    let white = Color::rgb(0xffffff);
    let ink = if contrast(white, ground) >= 3. {
        white
    } else {
        Color::rgb(0x000000)
    };
    // The send button's hover: the ground at 90% over the window's.
    let hover = ground.with_alpha(230).over(palette.background);
    (ground, ink, hover)
}

// --- drawing --------------------------------------------------------------------------------------

/// The composer's card, empty: the surface and its 1 px outline (`--chat-composer-outline`: white
/// at 5% in the dark, black at 8% in the light; the theme's foreground at those strengths, so
/// another theme's outline follows its text colour). On the dark canvas it is #1d1d1d around
/// #111111, t3code's #1a1a1a around #0e0e0e (`app-empty-dark.png`): the same step.
pub(crate) fn surface(id: &'static str, palette: &Palette, dark: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let outline = palette.foreground.hsla().opacity(if dark { 0.05 } else { 0.08 });
    div()
        .id(id)
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .rounded(radius::XL2)
        .border_1()
        // The outline is drawn by the first child, not by this border: GPUI paints an element's
        // border after its children, so it would run across the menus that open from the footer
        // over the card's top edge.
        .border_color(gpui_kit::transparent_black())
        .bg(palette.surface_raised.over(palette.background).hsla())
        .child(
            div()
                .absolute()
                .top(px(-1.))
                .left(px(-1.))
                .right(px(-1.))
                .bottom(px(-1.))
                .rounded(radius::XL2)
                .border_1()
                .border_color(outline),
        )
}

/// What the round button of a composer does.
pub(super) enum Primary {
    /// Sends, with this icon.
    Send(IconName),
    Stop,
    /// It was stopped and has yet to end.
    Stopping,
}

impl Render for ComposerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.model.read(cx).sent_message().is_some() {
            return self.editor_card(window, cx);
        }
        if self.of_child {
            return self.child_card(window, cx);
        }
        self.window_height = f32::from(window.viewport_size().height);
        let (palette, dark) = {
            let theme = cx.design_theme();
            (theme.palette, theme.appearance.is_dark())
        };
        let (controls, running, sending, editing, queue, show_all) = {
            let model = self.model.read(cx);
            (
                model.controls().clone(),
                model.running(),
                // Held, the button says the same as while sending: wait.
                model.sending() || model.held(),
                model.editing().map(str::to_string),
                model.queue().into_iter().cloned().collect::<Vec<_>>(),
                model.show_all_queued(),
            )
        };
        let (has_attachments, preparing) = {
            let model = self.model.read(cx);
            (!model.attachments().is_empty(), model.preparing() > 0)
        };
        // Attachments alone can be sent; not while one is still being read.
        let has_text = (sendable(&self.input.read(cx).value()) || has_attachments) && !preparing;
        let strip = self.attachment_strip(&palette, cx);
        self.reveal_model(cx);
        let copy = self.copy_line(&palette, cx);
        let drawer = self.suggest_drawer(&palette, window, cx);
        let ask_panel = self.ask_panel(&palette, dark, cx);
        // A pixel larger than the messages (v0.5.1).
        let input = self.input_box("composer-input", "Message", text::COMPOSER, &palette, cx);

        let primary =
            self.primary_button(running, has_text, sending, editing.is_some(), &palette, cx);

        let agent_chip = self.agent_menu(&palette, cx);
        // The menu hangs from the footer, not from its chip (from there it would leave a narrow
        // window).
        let agent_panel =
            (self.menu == Some(Menu::Agent)).then(|| self.agent_panel(&palette, cx));
        let footer = div()
            .id("composer-footer")
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(12.))
            .pb(px(12.))
            .min_w_0()
            .child(self.attach_button(&palette, cx))
            .child(self.mode_menu(&controls, &palette, window, cx))
            .children(agent_chip)
            .children(agent_panel)
            .child(div().flex_1().min_w(px(4.)))
            .children(self.context_ring(&controls, running, &palette, cx))
            .child(self.model_menu(&controls, &palette, window, cx))
            .child(div().ml(px(4.)).flex_shrink_0().child(primary))
            .probe();

        let card = surface("composer", &palette, dark)
            .child(
                div()
                    .id("composer-body")
                    .px(px(TEXT_EDGE) - KitSize::Medium.input_px())
                    .pt(px(16.))
                    .pb(px(8.))
                    .text_size(text::SM.size())
                    .text_color(palette.foreground.hsla())
                    // The attachments start where the text does (flaw 47), and the button that
                    // removes a file stands over Send.
                    .children(strip.map(|strip| {
                        div().pl(KitSize::Medium.input_px()).pr(px(10.)).child(strip)
                    }))
                    .child(input),
            )
            .children(copy)
            .child(footer)
            .children(drawer)
            .probe();

        div()
            .id("composer-area")
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .px(px(16.))
            // Under the text column, wherever it sits (CP8.10).
            .pr(px(16. + 2. * self.lane_shift))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(px(LANE))
                    .when(!queue.is_empty(), |d| {
                        d.child(self.queue_strip(
                            &queue,
                            show_all,
                            editing.as_deref(),
                            running,
                            &palette,
                            window,
                            cx,
                        ))
                    })
                    .children(ask_panel)
                    .child(card)
                    .children(self.under.clone())
            )
            .probe()
            .into_any_element()
    }
}

impl ComposerView {
    /// A sent message's editor takes the width of the bubble it replaces.
    pub(crate) fn set_bubble_width(&mut self, width: Option<Pixels>) {
        self.bubble_width = width;
    }

    /// The width that editor was given.
    pub(crate) fn bubble_width(&self) -> Option<Pixels> {
        self.bubble_width
    }

    /// The input with its keys: the menus' while one is open, a new line, a paste that attaches,
    /// chips on the clipboard, and Escape for whatever is open over it.
    pub(super) fn input_box(
        &self,
        id: &'static str,
        label: &'static str,
        size: TextSize,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ghost = self.ghost_line(palette, cx);
        // Only for a hint: every key moves the text's end, and each move asks for another frame.
        let measure = self.ghost_hint(cx).map(|_| self.measure_end(cx));
        div()
            .id(id)
            .relative()
            .w_full()
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.suggest_key(Key::Up, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.suggest_key(Key::Down, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, enter: &Enter, window, cx| {
                // Enter picks; Shift+Enter and Ctrl+Enter are the input's.
                if !enter.secondary && !enter.shift && this.suggest_key(Key::Enter, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // Tab accepts a suggestion; with none open it moves on, as in every other control (the
            // message box is not a focus trap).
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if !this.suggest_key(Key::Tab, window, cx) {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|_, _: &OutdentInline, window, cx| {
                window.focus_prev(cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.suggest_key(Key::Escape, window, cx)
                    || this.escape_ask(window, cx)
                    || this.escape_edit(cx)
                {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| {
                if this.paste_attachments(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Copy, _, cx| this.copy_chips(cx)))
            .capture_action(cx.listener(|this, _: &Cut, _, cx| this.copy_chips(cx)))
            .field_menu(&self.input)
            // The hint of an empty input, before it so that a click there is the input's. Kit's
            // placeholder cut it mid-word without an ellipsis (flaw 20). A subagent's wraps, and
            // its card draws it ([`super::child`]).
            .when(!self.of_child && self.input.read(cx).value().is_empty(), |d| {
                d.child(
                    div()
                        .id("input-hint")
                        .absolute()
                        // Where the input has its text: inside Kit's own padding.
                        .top(KitSize::Medium.input_py())
                        .left(KitSize::Medium.input_px())
                        .right(KitSize::Medium.input_px())
                        .truncate()
                        .text_size(size.size())
                        .line_height(size.line_height())
                        .text_color(palette.placeholder.hsla())
                        .child(self.input_hint)
                        .probe_text(self.input_hint),
                )
            })
            .child(
                Textarea::new(&self.input)
                    // Kit's own `text_sm` would hold it at 14 px, whatever the conversation's size.
                    .text_size(size.size())
                    .line_height(size.line_height())
                    .aria_label(label)
                    .token(strip::chip_element)
                    .on_token_click(|event, window, cx| {
                        if let Some(name) = Chip::skill_of_id(event.token().id()) {
                            let name = name.to_string();
                            window.dispatch_action(Box::new(OpenSkillInPanel { name }), cx);
                        }
                    })
                    .appearance(false)
                    .bordered(false),
            )
            // After the input, so that it reads the frame's own layout.
            .children(measure)
            .children(ghost)
            .probe()
            .into_any_element()
    }

    /// While a send copies files into the thread's folder: how far it is, and Stop.
    pub(super) fn copy_line(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let copying = self.model.read(cx).copying()?.clone();
        let total = copying.total.max(1);
        let done = copying.watch.0.done().min(total);
        let percent = done.saturating_mul(100) / total;
        let files = plural(copying.files, "file", "files");
        let stopping = copying.watch.0.is_cancelled();
        let says: SharedString = if stopping {
            "Stopping the copy\u{2026}".into()
        } else {
            format!(
                "Copying {files}: {percent}% of {}",
                super::attach::format_size(copying.total as usize)
            )
            .into()
        };
        let model = self.model.clone();
        Some(
            div()
                .id("composer-copy")
                .flex()
                .flex_col()
                .gap(px(4.))
                // From where the text starts to where Send ends.
                .pl(px(TEXT_EDGE))
                .pr(px(12.))
                .pb(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        // The button's words end with the bar.
                        .mr(px(-8.))
                        .child(
                            div()
                                .id("composer-copy-text")
                                .named(gpui_kit::Role::Status, says.clone())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(text::XS.size())
                                .line_height(text::XS.line_height())
                                .text_color(palette.muted_foreground.hsla())
                                .child(says.clone())
                                .probe_text(says),
                        )
                        .child(
                            Button::new("composer-copy-stop", "Stop copying")
                                .variant(Variant::GhostMuted)
                                .size(Size::Xs)
                                .disabled(stopping)
                                .on_click(move |_, _, cx| {
                                    model.update(cx, |m, cx| m.cancel_copy(cx))
                                }),
                        ),
                )
                .child(
                    div()
                        .id("composer-copy-bar")
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(palette.foreground.hsla().opacity(0.1))
                        .child(
                            div()
                                .id("composer-copy-done")
                                .h_full()
                                .w(relative(percent as f32 / 100.))
                                .bg(palette.message_action.hsla())
                                .probe(),
                        )
                        .probe(),
                )
                .probe()
                .into_any_element(),
        )
    }

    /// The paperclip at the left of the footer.
    fn attach_button(&self, _palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.entity();
        icon_button(
            "attach-button",
            IconName::Paperclip,
            "Attach files",
        )
        .variant(Variant::GhostMuted)
        .size(Size::Sm)
        .on_click(move |_, window, cx| view.update(cx, |this, cx| this.pick_files(window, cx)))
        .into_any_element()
    }

    /// The send, queue and stop button (t3code's round `size-8` button).
    fn primary_button(
        &self,
        running: bool,
        has_text: bool,
        sending: bool,
        editing: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Stop when a turn runs and there is nothing to send; else send (queue while running).
        if running && !has_text && !editing {
            return self.round_button("composer", Primary::Stop, "Stop generating", false, palette, cx);
        }
        let (glyph, tip) = if editing {
            (IconName::Check, "Update the queued message")
        } else if running {
            (
                IconName::ListPlus,
                "Queue message (Enter). Ctrl+Enter sends it into the running turn.",
            )
        } else {
            (IconName::ArrowUp, "Send message")
        };
        let off = !has_text || sending;
        self.round_button("composer", Primary::Send(glyph), tip, off, palette, cx)
    }

    /// The round button at the end of a composer's footer; its names start with `whose`.
    pub(super) fn round_button(
        &self,
        whose: &'static str,
        does: Primary,
        tip: &'static str,
        disabled: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stop = !matches!(does, Primary::Send(_));
        let does_what = if stop { "stop" } else { "send" };
        let id = ElementId::Name(format!("{whose}-{does_what}").into());
        let ground = ElementId::Name(format!("{whose}-{does_what}-ground").into());
        let mark = ElementId::Name(format!("{whose}-stop-mark").into());
        let (bg, fg, hover) = if disabled {
            (
                palette.foreground.hsla().opacity(0.12),
                palette.muted_foreground.hsla(),
                palette.foreground.hsla().opacity(0.12),
            )
        } else if stop {
            let (bg, fg, hover) = stop_colors(palette);
            (bg.hsla(), fg.hsla(), hover.hsla())
        } else {
            (
                palette.message_action.hsla(),
                palette.message_action_foreground.hsla(),
                palette.message_action_hover.hsla(),
            )
        };
        let view = cx.entity();
        let tip: SharedString = tip.into();
        let tip_view = tip.clone();
        // The button's ground is a strong colour (`primary`, or `error` for Stop): its ring is
        // drawn in the icon's.
        let ring = if stop {
            fg
        } else {
            palette.message_action_foreground.hsla()
        };
        // The ground is the box around the button, so that the layout checks can read its colour
        // (the Kit's button is not a probed element).
        div()
            .id(ground)
            .flex_shrink_0()
            .rounded_full()
            .bg(bg)
            .when(!disabled, |d| d.hover(move |s| s.bg(hover)))
            .child(
                base::Button::new(id)
                    .when(self.of_child, |button| button.track_focus(&self.button_focus))
                    .tab_stop(true)
                    // The keyboard's ring (`design::a11y`), inside the round button.
                    .focus_visible(move |s| s.shadow(crate::design::a11y::ring(ring)))
                    .disabled(disabled)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .w(px(32.))
                    .h(px(32.))
                    .rounded_full()
                    .text_color(fg)
                    .accessibility_label(tip)
                    .tip(move |window, cx| {
                        crate::design::tooltip::view(tip_view.clone(), None, window, cx)
                    })
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.round_clicked(stop, window, cx));
                    })
                    .child(match does {
                        Primary::Send(glyph) => Icon::new(glyph)
                            .with_size(KitSize::Size(px(16.)))
                            .text_color(fg)
                            .into_any_element(),
                        // t3code's (`ComposerPrimaryActions.tsx`): a filled 8 px square, rx 1.5.
                        Primary::Stopping => {
                            crate::design::motion::spinner(mark, 14.).into_any_element()
                        }
                        Primary::Stop => div()
                            .id(mark)
                            .size(px(8.))
                            .rounded(px(1.5))
                            .bg(fg)
                            .probe()
                            .into_any_element(),
                    }),
            )
            .probe()
            .into_any_element()
    }

    // --- the queue ----------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn queue_strip(
        &self,
        queue: &[super::data::QueuedItem],
        expanded: bool,
        editing: Option<&str>,
        running: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = Vec::new();
        for (ix, item) in visible_queue(queue, expanded).iter().enumerate() {
            let model = self.model.clone();
            let id = item.id.clone();
            let is_editing = editing == Some(item.id.as_str());
            let unfolded = self.model.read(cx).queued_expanded(&item.id);
            // The view's state is ours, so that it can say whether two lines cut it.
            let source = Drawn::new(&item.typed()).source;
            let state = window.use_keyed_state(
                ElementId::Name(format!("queued-body-{}", item.id).into()),
                cx,
                |_, cx| TextViewState::markdown(&source, cx).selectable(true),
            );
            let cut = state.read(cx).is_clamped() && !unfolded;
            let body = TextView::new(&state);
            let body = if unfolded {
                markdown::user_message(body, cx)
            } else {
                markdown::user_message_cut(body, QUEUED_LINES, cx)
            };
            let bubble = div()
                .id(ElementId::Name(format!("queued-text-{ix}").into()))
                .flex()
                .items_end()
                .gap(px(4.))
                .max_w(relative(0.8))
                .min_w_0()
                .px(px(12.))
                .py(px(8.))
                .rounded(radius::XL2)
                .border_1()
                .border_dashed()
                .border_color(palette.border.hsla())
                .bg(palette.message_surface.hsla())
                .text_color(palette.message_foreground.hsla())
                .text_size(text::CHAT.size())
                .line_height(text::CHAT.line_height())
                .child(
                    div()
                        .id(ElementId::Name(format!("queued-text-box-{ix}").into()))
                        .min_w_0()
                        .child(body)
                        .probe(),
                )
                .when(cut, |d| {
                    d.child(
                        div()
                            .id(ElementId::Name(format!("queued-more-{ix}").into()))
                            .flex_shrink_0()
                            .text_color(palette.muted_foreground.hsla())
                            .child("\u{2026}")
                            .probe_text("\u{2026}"),
                    )
                })
                // A click unfolds a cut prompt, and folds an open one.
                .when(cut || unfolded, |d| {
                    let (model, id) = (model.clone(), id.clone());
                    let name = if unfolded {
                        "Show two lines of the queued message"
                    } else {
                        "Show the whole queued message"
                    };
                    d.control(gpui_kit::Role::Button, name, palette.ring.hsla())
                        .cursor_pointer()
                        .on_click(move |event, _, cx| {
                            // A drag selects text: only a click folds or unfolds.
                            if let ClickEvent::Mouse(click) = event {
                                let moved = click.up.position - click.down.position;
                                if moved.x.abs() > px(4.) || moved.y.abs() > px(4.) {
                                    return;
                                }
                            }
                            model.update(cx, |m, cx| m.toggle_queued_fold(&id, cx))
                        })
                })
                .probe();
            let controls: AnyElement = if is_editing {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(text::XS.size())
                            .text_color(palette.foreground.hsla())
                            .child("Editing in the composer"),
                    )
                    .child(
                        Button::new(
                            ElementId::Name(format!("queued-cancel-{ix}").into()),
                            "Cancel",
                        )
                        .variant(Variant::Ghost)
                        .size(Size::Xs)
                        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.cancel_edit(cx))),
                    )
                    .into_any_element()
            } else {
                let (send_id, edit_id, remove_id) = (id.clone(), id.clone(), id.clone());
                let (m1, m2, m3) = (model.clone(), model.clone(), model.clone());
                let steer = item.can_steer.then(|| {
                    let (on, id) = (item.steer, id);
                    let mut about = "On: goes in at the agent's next step. Off: waits for the \
                                     turn to end."
                        .to_string();
                    if ix > 0 {
                        about.push_str(" Only the first queued message goes in early.");
                    }
                    Button::new(ElementId::Name(format!("queued-steer-{ix}").into()), "Steer")
                        .variant(if on {
                            Variant::Outline
                        } else {
                            Variant::GhostMuted
                        })
                        .selected(on)
                        .size(Size::Xs)
                        .tooltip(about)
                        .on_click(move |_, _, cx| {
                            model.update(cx, |m, cx| m.set_queued_steer(&id, !on, cx))
                        })
                });
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(steer)
                    .child(
                        Button::new(
                            ElementId::Name(format!("queued-send-{ix}").into()),
                            "Send now",
                        )
                        .icon(IconName::ArrowUp)
                        .variant(Variant::GhostMuted)
                        .size(Size::Xs)
                        .tooltip(if running {
                            "Stop the turn and send this now"
                        } else {
                            "Send this now"
                        })
                        .on_click(move |_, _, cx| {
                            m1.update(cx, |m, cx| m.send_queued_now(&send_id, cx))
                        }),
                    )
                    .child(
                        icon_button(
                            ElementId::Name(format!("queued-edit-{ix}").into()),
                            IconName::Pencil,
                            "Edit",
                        )
                        .variant(Variant::GhostMuted)
                        .size(Size::Xs)
                        .on_click(move |_, _, cx| {
                            m2.update(cx, |m, cx| m.begin_edit(&edit_id, cx))
                        }),
                    )
                    .child(
                        icon_button(
                            ElementId::Name(format!("queued-remove-{ix}").into()),
                            IconName::Close,
                            "Remove from queue",
                        )
                        .variant(Variant::GhostMuted)
                        .size(Size::Xs)
                        .on_click(move |_, _, cx| {
                            m3.update(cx, |m, cx| m.remove_queued(&remove_id, cx))
                        }),
                    )
                    .into_any_element()
            };
            rows.push(
                div()
                    .id(ElementId::Name(format!("queued-{ix}").into()))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(2.))
                    .w_full()
                    // Under the message, at its right edge: every row's buttons stand in one
                    // column, whatever the message's length (flaw 49).
                    .child(bubble)
                    .child(controls)
                    .probe(),
            );
        }
        let toggle = (queue.len() > super::data::QUEUE_VISIBLE_ROWS).then(|| {
            let model = self.model.clone();
            let label = if expanded {
                "Show fewer".to_string()
            } else {
                format!("Show all {} queued", queue.len())
            };
            div().flex().justify_end().child(
                Button::new("queue-toggle", label)
                    .icon(if expanded {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .variant(Variant::GhostMuted)
                    .size(Size::Xs)
                    .on_click(move |_, _, cx| {
                        model.update(cx, |m, cx| m.toggle_show_all_queued(cx))
                    }),
            )
        });
        div()
            .id("composer-queue")
            .flex()
            .flex_col()
            .items_end()
            .gap(px(8.))
            .pb(px(12.))
            // Nothing runs, so nothing will take these by itself (a Stop holds the queue).
            .when(!running, |d| {
                d.child(
                    div()
                        .id("queue-waits")
                        .named(gpui_kit::Role::Status, QUEUE_WAITS)
                        .text_size(text::XS.size())
                        .line_height(text::XS.line_height())
                        .text_color(palette.muted_foreground.hsla())
                        .child(QUEUE_WAITS)
                        .probe_text(QUEUE_WAITS),
                )
            })
            .children(rows)
            .children(toggle)
            .probe()
            .into_any_element()
    }

    // --- the mode menu ------------------------------------------------------------------------

    fn mode_menu(
        &self,
        controls: &super::data::Controls,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.menu == Some(Menu::Mode);
        let view = cx.entity();
        let chip = chip(
            "mode-chip",
            mode_icon(controls.mode),
            ChipLabel::Text(controls.mode.label().into()),
            open,
            format!(
                "Permissions: {}. {}",
                controls.mode.label(),
                controls.mode.description()
            ),
            palette,
            move |event, window, cx| {
                view.update(cx, |this, cx| {
                    this.chip_clicked(Menu::Mode, event, window, cx)
                })
            },
        );
        div()
            .id("mode-menu")
            .relative()
            .flex()
            // In a narrow footer the model chip gives way first (to its floor); only in a
            // footer narrower still does a long mode name, down to a few letters (the tooltip
            // has it whole). A short one stays: it says what may run without asking.
            .min_w(chip_floor(controls.mode.label(), CHIP_REST + LABEL_MIN, window))
            .flex_shrink(1.)
            .child(chip)
            .when(open, |d| {
                d.child(self.mode_panel(controls.mode, palette, cx))
            })
            .into_any_element()
    }

    /// The context ring (CP12.13): from [`RING_FROM`] of the model's window on, beside the model
    /// chip, its numbers in the tooltip; a click opens "Compact now".
    fn context_ring(
        &self,
        controls: &Controls,
        running: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (used, max, ratio) = ringed(controls)?;
        let open = self.menu == Some(Menu::Context);
        let color = if ratio >= 0.9 {
            palette.warning_foreground
        } else {
            palette.muted_foreground
        };
        let view = cx.entity();
        let tooltip = context_tooltip(used, max);
        let button = div()
            .id("context-ring")
            .control(gpui_kit::Role::Button, tooltip.clone(), palette.ring.hsla())
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(radius::MD)
            .cursor_pointer()
            .when(open, |d| d.bg(palette.accent.hsla()))
            .hover(|s| s.bg(palette.accent.hsla()))
            .tip(move |window, cx| {
                crate::design::tooltip::view(tooltip.clone().into(), None, window, cx)
            })
            .on_click(move |event, window, cx| {
                view.update(cx, |this, cx| {
                    this.chip_clicked(Menu::Context, event, window, cx)
                })
            })
            .child(
                ProgressCircle::new("context-ring-circle")
                    .value(ratio * 100.)
                    .color(color.hsla())
                    .size(px(16.)),
            )
            .probe();
        let panel = open.then(|| self.context_panel(used, max, running, palette, cx));
        Some(
            div()
                .id("context-menu")
                .relative()
                .flex()
                .flex_shrink_0()
                .child(button)
                .children(panel)
                .into_any_element(),
        )
    }

    fn context_panel(
        &self,
        used: usize,
        max: usize,
        running: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let out = cx.entity();
        let view = cx.entity();
        let numbers = context_label(used, max);
        let row = div()
            .id("compact-now")
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(6.))
            .rounded(menu::LIST.row_radius())
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .child(icon(IconName::FoldVertical).with_size(KitSize::Size(px(14.))));
        // A turn in flight is compacted by itself when it needs it, and `/compact` waits for it.
        let row = if running {
            row.named(gpui_kit::Role::Label, "Compact now, after this reply")
                .track_focus(&self.compact_focus)
                .text_color(palette.muted_foreground.hsla())
                .child("After this reply")
        } else {
            row.control(gpui_kit::Role::MenuItem, "Compact now", palette.ring.hsla())
                .track_focus(&self.compact_focus)
                .cursor_pointer()
                .hover(|s| s.bg(palette.accent.hsla()))
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.close_menu(window, cx);
                        this.model.update(cx, |m, cx| m.compact_now(cx));
                    })
                })
                .child("Compact now")
        };
        div()
            .id("context-panel")
            .key_context(MENU_CONTEXT)
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| this.close_menu(window, cx)))
            .on_mouse_down_out(move |down: &MouseDownEvent, window, cx| {
                out.update(cx, |this, cx| this.close_by_outside_click(down, window, cx))
            })
            .occlude()
            .absolute()
            .bottom(relative(1.))
            .right_0()
            .mb(px(8.))
            .w(px(CONTEXT_WIDTH))
            .flex()
            .flex_col()
            .p(menu::LIST.inset)
            .rounded(menu::LIST.radius)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .child(
                div()
                    .id("context-panel-numbers")
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.muted_foreground.hsla())
                    .child(numbers.clone())
                    .probe_text(numbers),
            )
            .child(row.probe())
            .probe()
            .into_any_element()
    }

    /// The permission modes, each with its sign, its name and what it asks (flaw 50: five signs
    /// in a row named only the chosen one).
    fn mode_panel(&self, current: Mode, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut handles = self.mode_focus.iter();
        let rows = Mode::ALL.map(|mode| {
            let focus = handles.next().expect("one handle per mode");
            let view = cx.entity();
            let selected = mode == current;
            div()
                .id(ElementId::Name(format!("mode-option-{}", mode.id()).into()))
                .control(
                    gpui_kit::Role::MenuItem,
                    format!("Mode: {}. {}", mode.label(), mode.description()),
                    palette.ring.hsla(),
                )
                .track_focus(focus)
                .aria_selected(selected)
                .flex()
                .flex_shrink_0()
                .items_start()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .cursor_pointer()
                .rounded(menu::LIST.row_radius())
                .hover(|s| s.bg(palette.accent.hsla()))
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| this.pick_mode(mode, window, cx))
                })
                .child(
                    // The sign on the name's line.
                    div()
                        .flex_shrink_0()
                        .h(text::SM.line_height())
                        .flex()
                        .items_center()
                        .child(
                            icon(mode_icon(mode))
                                .with_size(KitSize::Size(px(14.)))
                                .text_color(palette.muted_foreground.hsla()),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("mode-name")
                                .weight_medium()
                                .text_size(text::SM.size())
                                .line_height(text::SM.line_height())
                                .child(mode.label())
                                .probe_text(mode.label()),
                        )
                        .child(
                            div()
                                .id("mode-description")
                                .text_size(text::XS.size())
                                .line_height(text::XS.line_height())
                                .text_color(palette.muted_foreground.hsla())
                                .child(mode.description())
                                .probe(),
                        ),
                )
                .child(
                    // The chosen mode's check; its room is kept on every row.
                    div()
                        .flex_shrink_0()
                        .w(px(14.))
                        .h(text::SM.line_height())
                        .flex()
                        .items_center()
                        .when(selected, |d| {
                            d.child(icon(IconName::Check).with_size(KitSize::Size(px(14.))))
                        }),
                )
                .probe()
        });
        let out = cx.entity();
        let surface = palette.panel_surface.over(palette.background).hsla();
        div()
            .id("mode-panel")
            .key_context(format!("{MENU_CONTEXT} {MODES_CONTEXT}").as_str())
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| this.close_menu(window, cx)))
            .on_action(cx.listener(|this, _: &PrevMode, window, cx| this.step_mode(-1, window, cx)))
            .on_action(cx.listener(|this, _: &NextMode, window, cx| this.step_mode(1, window, cx)))
            .on_mouse_down_out(move |down: &MouseDownEvent, window, cx| {
                out.update(cx, |this, cx| this.close_by_outside_click(down, window, cx))
            })
            .occlude()
            .absolute()
            .bottom(relative(1.))
            .left_0()
            .mb(px(8.))
            .w(px(MODES_WIDTH))
            .max_h(self.room_above())
            .flex()
            .flex_col()
            .p(menu::LIST.inset)
            .rounded(menu::LIST.radius)
            .border_1()
            // t3code's popovers are `dropdown-glass` (the panel tokens), not `--border`.
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(text::XS.size())
                    .weight_medium()
                    .text_color(palette.muted_foreground.hsla())
                    .child("Permissions"),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(
                        div()
                            .id("mode-rows")
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.mode_scroll)
                            .children(rows)
                            .probe(),
                    )
                    .child(crate::design::scroll::edges(
                        &self.mode_scroll,
                        surface,
                        menu::LIST.row_radius(),
                    )),
            )
            .probe()
            .into_any_element()
    }

    // --- the agent menu -----------------------------------------------------------------------

    /// The new thread's agent chip (CP11.26): hidden in any other composer, and while there is
    /// no agent to pick.
    fn agent_menu(&mut self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        if model.agents().is_empty() {
            return None;
        }
        let (label, tip) = match model.agent() {
            Some(agent) => (
                agent.name.clone(),
                format!("Agent: {}. {}", agent.name, agent.description),
            ),
            None => (
                "No agent".to_string(),
                "Agent: none. The thread gets every tool that is switched on.".to_string(),
            ),
        };
        let open = self.menu == Some(Menu::Agent);
        let view = cx.entity();
        let chip = chip(
            "agent-chip",
            IconName::Users,
            ChipLabel::Text(label.into()),
            open,
            tip,
            palette,
            move |event, window, cx| {
                view.update(cx, |this, cx| {
                    this.chip_clicked(Menu::Agent, event, window, cx)
                })
            },
        );
        Some(
            div()
                .id("agent-menu")
                .flex()
                // Gives way after the model's effort and provider and before the mode, down to
                // its icon.
                .min_w(px(AGENT_FLOOR))
                .flex_shrink(64.)
                .child(chip)
                .into_any_element(),
        )
    }

    fn agent_panel(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let agents = model.agents().to_vec();
        let picked = self.picked_agent_row(cx);
        self.agent_rows(agents.len() + 1, cx);
        let rows = std::iter::once(None)
            .chain(agents.iter().map(Some))
            .enumerate()
            .map(|(at, agent)| {
                let view = cx.entity();
                let name = agent.map(|a| a.name.clone());
                let title = name.clone().unwrap_or_else(|| "No agent".into());
                let missing = agent.and_then(|a| a.model_missing.as_ref()).map(|model| {
                    format!("Its model {model} is not set up here.")
                });
                let selected = at == picked;
                div()
                    .id(ElementId::Name(format!("agent-option-{at}").into()))
                    .control(
                        gpui_kit::Role::MenuItem,
                        format!("Agent: {title}"),
                        palette.ring.hsla(),
                    )
                    .track_focus(&self.agent_focus[at])
                    .aria_selected(selected)
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(menu::LIST.row_radius())
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.accent.hsla()))
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.pick_agent(name.as_deref(), window, cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(text::SM.size())
                                            .weight_medium()
                                            .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                            .child(SharedString::from(title)),
                                    )
                                    .when(agent.is_some_and(|a| a.project), |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(text::XXS2.size())
                                                .text_color(palette.muted_foreground.hsla())
                                                .child("Project"),
                                        )
                                    }),
                            )
                            .when_some(agent, |d, agent| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(text::XS.size())
                                        .text_color(palette.muted_foreground.hsla())
                                        .child(SharedString::from(agent.description.clone())),
                                )
                            })
                            .when_some(missing, |d, missing| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(text::XS.size())
                                        .text_color(palette.warning_foreground.hsla())
                                        .child(SharedString::from(missing)),
                                )
                            }),
                    )
                    .when(selected, |d| {
                        d.child(icon(IconName::Check).with_size(KitSize::Size(px(14.))))
                    })
                    .probe()
            })
            .collect::<Vec<_>>();
        let out = cx.entity();
        div()
            .id("agent-panel")
            .key_context(format!("{MENU_CONTEXT} {AGENTS_CONTEXT}").as_str())
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| this.close_menu(window, cx)))
            .on_action(cx.listener(|this, _: &PrevAgent, window, cx| this.step_agent(-1, window, cx)))
            .on_action(cx.listener(|this, _: &NextAgent, window, cx| this.step_agent(1, window, cx)))
            .on_mouse_down_out(move |down: &MouseDownEvent, window, cx| {
                out.update(cx, |this, cx| this.close_by_outside_click(down, window, cx))
            })
            .occlude()
            .absolute()
            .bottom(relative(1.))
            .left(px(12.))
            .right(px(12.))
            .max_w(px(AGENT_WIDTH))
            .mb(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(4.))
            .rounded(menu::LIST.radius)
            .border_1()
            // t3code's popovers are `dropdown-glass` (the panel tokens), not `--border`.
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .text_size(text::XS.size())
                    .weight_medium()
                    .text_color(palette.muted_foreground.hsla())
                    .child("Agent"),
            )
            .child(
                div()
                    .id("agent-options")
                    .flex()
                    .flex_col()
                    .max_h(px(AGENT_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.agent_scroll)
                    .children(rows)
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    // --- the model menu -----------------------------------------------------------------------

    fn model_menu(
        &self,
        controls: &super::data::Controls,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.menu == Some(Menu::Model);
        let view = cx.entity();
        // The endpoint's readable name where it gives one; the id is in the tooltip then.
        let title = match controls.model.is_empty() {
            true => controls.model_label(),
            false => self
                .model
                .read(cx)
                .model_title(&controls.provider, &controls.model),
        };
        let effort = controls.effort_text();
        let effort = effort.trim().to_string();
        let mut said = title.clone();
        if !controls.model.is_empty() && title != controls.model {
            said = format!("{said} ({})", controls.model);
        }
        if !effort.is_empty() {
            said = format!("{said}, {effort}");
        }
        if !controls.provider_name.is_empty() {
            said = format!("{}, {said}", controls.provider_name);
        }
        // A new thread's agent chip needs its icon's room too.
        let most = match self.model.read(cx).agents().is_empty() {
            true => MODEL_FLOOR,
            false => CHIP_REST + LABEL_MIN,
        };
        let floor = chip_floor(short_model(&title), most, window);
        let chip = chip(
            "model-chip",
            IconName::Brain,
            ChipLabel::Model {
                short: short_model(&title).to_string(),
                full: title,
                effort,
            },
            open,
            format!("{said}: model and reasoning effort"),
            palette,
            move |event, window, cx| {
                view.update(cx, |this, cx| {
                    this.chip_clicked(Menu::Model, event, window, cx)
                })
            },
        );
        div()
            .id("model-menu")
            .relative()
            .flex()
            // It shrinks first (the long names are models'), down to its short name; then the
            // agent's and the mode's names give way (flaw 51).
            .min_w(floor)
            // Not a fraction for the others: factors that add up to less than 1 shrink too little.
            .flex_shrink(4096.)
            .child(chip)
            .child({
                let corner = self.chip_corner.clone();
                canvas(
                    move |bounds, window, _| {
                        // The clip is the main column's: what is drawn past it is not seen.
                        corner.set(Some((bounds.top_right(), window.content_mask().bounds)))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
            .when(open, |d| {
                d.child(self.model_panel(Some(controls), palette, cx))
            })
            .into_any_element()
    }

    /// How tall a menu of the footer may be: what is between its chip and the title bar.
    fn room_above(&self) -> Pixels {
        let taken = 8. + super::models::MENU_MARGIN + crate::titlebar::HEIGHT;
        self.chip_corner
            .get()
            .map_or(px(PICKER_HEIGHT), |(corner, _)| (corner.y - px(taken)).max(px(PICKER_LEAST)))
    }

    /// The picker's height; a subagent's is as tall as the room above its button (its goal and its
    /// button stay in sight), but for a window too short for a list.
    fn picker_height(&self) -> Pixels {
        let Some(Menu::ChildModel(row)) = self.menu else {
            return self.room_above().min(px(PICKER_HEIGHT));
        };
        let top = self.models_tops.borrow().get(&row).copied();
        top.map_or(px(PICKER_HEIGHT), |top| {
            (top - px(super::models::MENU_GAP + super::models::MENU_MARGIN))
                .clamp(px(PICKER_LEAST), px(PICKER_HEIGHT))
        })
    }

    /// The picker: the models with their search box and, for the thread's own (`controls`), the
    /// efforts beside them. Without `controls` it is a subagent's, placed by its panel.
    pub(super) fn model_panel(
        &self,
        controls: Option<&super::data::Controls>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let matches = self.matches(cx);
        let status = match self.model.read(cx).choices() {
            Choices::Idle | Choices::Loading => {
                Some("Asking the endpoints for their models...".to_string())
            }
            Choices::Failed(why) => Some(format!("Could not list the models: {why}")),
            Choices::Ready(_) if matches.is_empty() => Some("No model matches".to_string()),
            Choices::Ready(_) => None,
        };
        let listed = matches!(self.model.read(cx).choices(), Choices::Ready(_));
        let current = self.picker_current(cx);
        let highlight = self.highlighted_model(&matches, cx);
        let memory = self.model.read(cx).model_memory(cx);
        // The thread's picker ends where its chip does and is as wide as the room to the left of
        // it in the main column allows (a picker over the sidebar is clipped away). With less than
        // the narrowest picker there, it goes further right.
        let margin = px(super::models::MENU_MARGIN);
        let (width, over) = match (controls, self.chip_corner.get()) {
            (Some(_), Some((corner, column))) => {
                let least = px(PICKER_NARROWEST).min(column.size.width - margin - margin);
                let room = corner.x - column.left() - margin;
                let width = room.min(px(PICKER_WIDTH)).max(least);
                (width, (width - room).max(px(0.)))
            }
            (Some(_), None) => (px(PICKER_WIDTH), px(0.)),
            (None, _) => (px(CHILD_PICKER_WIDTH), px(0.)),
        };
        let narrow = width < px(PICKER_NARROW);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last: Option<String> = None;
        let titles: Vec<String> =
            matches.iter().map(|(_, entry)| entry.row_title().to_string()).collect();
        for (ix, (heading, entry)) in matches.into_iter().enumerate() {
            if last.as_ref() != Some(&heading) {
                rows.push(model_heading(rows.len(), &heading, palette));
                last = Some(heading.clone());
            }
            // Under "Favourites" and "Recent" a row says whose the model is; in a narrow picker
            // only where another endpoint has one of the same name.
            let kept = heading == FAVOURITES || heading == RECENT;
            let twin = titles.iter().filter(|title| *title == entry.row_title()).count() > 1;
            let provider = (kept && (twin || !narrow)).then(|| entry.provider_name.clone());
            rows.push(self.model_row(
                ix,
                entry,
                provider,
                &current,
                ix == highlight,
                &memory,
                palette,
                cx,
            ));
        }
        let picked = match controls {
            Some(controls) if !controls.effort.is_empty() => controls.effort.as_str(),
            _ => super::data::DEFAULT_EFFORT,
        };
        let efforts = controls.map(|_| EFFORTS.map(|(id, label)| {
            let view = cx.entity();
            let selected = id == picked;
            div()
                .id(ElementId::Name(format!("effort-{id}").into()))
                .control(gpui_kit::Role::MenuItem, format!("Effort {label}"), palette.ring.hsla())
                .aria_selected(selected)
                .flex()
                .items_center()
                .justify_between()
                .h(px(32.))
                .flex_shrink_0()
                .px(px(12.))
                .rounded(menu::LIST.row_radius())
                .cursor_pointer()
                .text_size(text::SM.size())
                .weight_medium()
                .text_color(palette.foreground.hsla())
                .hover(|s| s.bg(palette.accent.hsla()))
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| this.pick_effort(id, window, cx))
                })
                .child(label)
                .when(selected, |d| {
                    d.child(icon(IconName::Check).with_size(KitSize::Size(px(14.))))
                })
                .probe()
        }));
        let out = cx.entity();
        // While something is searched the panel keeps the height it had, so that the search box
        // does not move under the hands.
        let searching = !self.search.read(cx).value().is_empty();
        let kept = self.picker_height_kept.clone();
        let height = kept.get().filter(|_| searching);
        let surface = palette.panel_surface.over(palette.background).hsla();
        div()
            .id("model-panel")
            .key_context(MENU_CONTEXT)
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| this.close_menu(window, cx)))
            .on_mouse_down_out(move |down: &MouseDownEvent, window, cx| {
                out.update(cx, |this, cx| this.close_by_outside_click(down, window, cx))
            })
            .occlude()
            .when(controls.is_some(), |d| {
                d.absolute().bottom(relative(1.)).right(-over).mb(px(8.))
            })
            .flex()
            .w(width)
            // As tall as its rows, to a limit: a list of a few models leaves no empty half.
            .max_h(self.picker_height())
            .when_some(height, |d, height| d.h(height))
            .overflow_hidden()
            .rounded(menu::LIST.radius)
            .border_1()
            // t3code's popovers are `dropdown-glass` (the panel tokens), not `--border`.
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .when(!searching && listed, |d| {
                d.child(
                    canvas(
                        move |bounds, _, _| kept.set(Some(bounds.size.height + px(2.))),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .id("model-search")
                            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                                this.step_model(-1, cx);
                                cx.stop_propagation();
                            }))
                            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                                this.step_model(1, cx);
                                cx.stop_propagation();
                            }))
                            .field_menu(&self.search)
                            .px(px(8.))
                            .py(px(6.))
                            .border_b_1()
                            .border_color(palette.border.hsla())
                            .child(Input::new(&self.search)
                                    .aria_label("Search models")
                                    .appearance(false)
                                    .bordered(false))
                            .probe(),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_grow(1.)
                            .flex_shrink(1.)
                            .min_h_0()
                            .child(
                        div()
                            .id("model-list")
                            .flex()
                            .flex_col()
                            .flex_grow(1.)
                            .flex_shrink(1.)
                            .min_h_0()
                            .p(menu::LIST.inset)
                            .overflow_y_scroll()
                            .track_scroll(&self.model_scroll)
                            .children(rows)
                            .when_some(status, |d, status| {
                                d.child(
                                    div()
                                        .id("model-status")
                                        .px(px(12.))
                                        .py(px(8.))
                                        .text_size(text::XS.size())
                                        .text_color(palette.muted_foreground.hsla())
                                        .child(status)
                                        .probe(),
                                )
                            })
                            .probe(),
                            )
                            .child(crate::design::scroll::edges(
                                &self.model_scroll,
                                surface,
                                menu::LIST.radius,
                            )),
                    ),
            )
            .children(efforts.map(|efforts| {
                div()
                    .id("effort-list")
                    .flex()
                    .flex_col()
                    .w(px(if narrow { EFFORTS_NARROW } else { EFFORTS_WIDTH }))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .p(menu::LIST.inset)
                    .border_l_1()
                    .border_color(palette.border.hsla())
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .text_size(text::XS.size())
                            .text_color(palette.muted_foreground.hsla())
                            // The check below says which it is.
                            .child(match narrow {
                                true => "Effort".to_string(),
                                false => format!("Effort: {}", effort_label(picked)),
                            }),
                    )
                    .children(efforts)
                    .probe()
            }))
            .probe()
            .into_any_element()
    }
}

/// How many headings stand before row `end` of a list arranged by heading.
fn headings_before(rows: &[(String, ModelEntry)], end: usize) -> usize {
    let end = end.min(rows.len());
    (0..end)
        .filter(|&i| i == 0 || rows[i - 1].0 != rows[i].0)
        .count()
}

/// A heading over a part of the model list: "Favourites", "Recent" or a provider's name.
fn model_heading(at: usize, heading: &str, palette: &Palette) -> AnyElement {
    let heading = SharedString::from(heading.to_string());
    div()
        .id(ElementId::Name(format!("model-heading-{at}").into()))
        .named(gpui_kit::Role::Label, heading.clone())
        .flex()
        .items_center()
        .h(px(MODEL_HEADING))
        .flex_shrink_0()
        .px(px(12.))
        .text_size(text::XS.size())
        .text_color(palette.muted_foreground.hsla())
        .child(div().truncate().child(heading.clone()))
        .probe_text(heading)
        .into_any_element()
}

impl ComposerView {
    /// A model's row: its readable name (the id in the tooltip), a check on the one in use and
    /// its star.
    #[allow(clippy::too_many_arguments)]
    fn model_row(
        &self,
        ix: usize,
        entry: ModelEntry,
        beside: Option<String>,
        current: &(String, String),
        lit: bool,
        memory: &ModelMemory,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title: SharedString = entry.row_title().to_string().into();
        let ModelEntry {
            provider,
            provider_name,
            model,
            name,
        } = entry;
        let selected = (provider.clone(), model.clone()) == *current;
        let starred = memory.is_favourite(&provider, &model);
        let view = cx.entity();
        let (pick_provider, pick_model) = (provider.clone(), model.clone());
        let (star_provider, star_model) = (provider.clone(), model.clone());
        let hovered = (provider.clone(), model.clone());
        // The id is what a pick sends; said in full where the row may not show it.
        let tip: Option<SharedString> = (name.is_some() || title.as_ref() != model || model.chars().count() > TIP_FROM)
            .then(|| SharedString::from(model.clone()));
        let star_label = match starred {
            true => "Remove from favourites",
            false => "Add to favourites",
        };
        let star = (starred || lit).then(|| {
            let view = cx.entity();
            let button = Button::icon_only(
                ElementId::Name(format!("model-star-{ix}").into()),
                if starred {
                    IconName::StarFill
                } else {
                    IconName::Star
                },
            )
            .tooltip(star_label)
            .variant(Variant::GhostMuted)
            .size(Size::Xs)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                view.update(cx, |this, cx| {
                    this.model.update(cx, |m, cx| {
                        m.toggle_favourite(&star_provider, &star_model, cx)
                    });
                    // The click took the keyboard: the arrows, Enter and Esc stay the list's.
                    this.search.update(cx, |search, cx| search.focus(window, cx));
                    cx.notify();
                });
            });
            match starred {
                true => button.tint(palette.warning_foreground),
                false => button,
            }
        });
        div()
            .id(ElementId::Name(format!("model-option-{ix}").into()))
            .control(
                gpui_kit::Role::MenuItem,
                format!("{title}, {provider_name}"),
                palette.ring.hsla(),
            )
            .aria_selected(selected)
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(MODEL_ROW))
            .pl(px(12.))
            .pr(px(4.))
            .flex_shrink_0()
            .rounded(menu::LIST.row_radius())
            .cursor_pointer()
            .text_size(text::SM.size())
            .text_color(palette.foreground.hsla())
            // One lit row: the arrows' and the pointer's (a moved pointer's only, so a
            // list scrolled by the keys does not hand it to the row passing under).
            .when(lit, |d| d.bg(palette.accent.hsla()))
            .when_some(tip, |d, tip| {
                d.tip(move |window, cx| crate::design::tooltip::view(tip.clone(), None, window, cx))
            })
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.model_highlight.as_ref() != Some(&hovered) {
                    this.model_highlight = Some(hovered.clone());
                    cx.notify();
                }
            }))
            .on_click(move |_, window, cx| {
                view.update(cx, |this, cx| {
                    this.pick_model(&pick_provider, &pick_model, window, cx)
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .weight_medium()
                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                    // With little room the provider's part goes first, never the end (flaw 51).
                    .child(ModelName::new(
                        title.clone(),
                        short_model(&title).to_string(),
                        "",
                        palette.muted_foreground.hsla(),
                    )),
            )
            .children(beside.map(|provider| {
                let provider = SharedString::from(provider);
                div()
                    .id(ElementId::Name(format!("model-provider-{ix}").into()))
                    .flex_shrink_0()
                    .max_w(px(96.))
                    .truncate()
                    .text_size(text::XS.size())
                    .text_color(palette.muted_foreground.hsla())
                    .child(provider.clone())
                    .probe_text(provider)
            }))
            .when(selected, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .child(icon(IconName::Check).with_size(KitSize::Size(px(14.)))),
                )
            })
            // Its room is kept on every row, so that names are cut at one place.
            .child(div().flex_shrink_0().w(Size::Xs.height()).children(star))
            .probe()
            .into_any_element()
    }
}

/// The new-thread screen (`DraftHeroHeadline.tsx`): the headline, what `extras` adds under it (the
/// way out of the project) and the composer, centred together in the main area.
pub fn hero(
    palette: &Palette,
    headline: String,
    extras: Option<AnyElement>,
    composer: Option<Entity<ComposerView>>,
) -> AnyElement {
    div()
        .id("new-thread-screen")
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .size_full()
        .child(
            div()
                .id("new-thread-headline")
                .px(px(16.))
                .pb(px(8.))
                .text_size(text::XL2.size())
                .line_height(text::XL2.line_height())
                .text_color(palette.foreground.hsla())
                .child(headline)
                .probe(),
        )
        .children(extras)
        .child(div().h(px(8.)))
        .children(composer)
        .probe()
        .into_any_element()
}

/// The narrowest a footer chip of the label `short` gets: whole, or `most` for a longer one.
fn chip_floor(short: &str, most: f32, window: &Window) -> Pixels {
    let mut run = window.text_style().to_run(short.len());
    run.font.weight = FontWeight::MEDIUM;
    let size = text::SM.size();
    let line = window.text_system().shape_line(short.to_string().into(), size, &[run], None);
    (line.width() + px(CHIP_REST)).ceil().min(px(most))
}

/// What a footer chip says.
enum ChipLabel {
    /// Cut with an ellipsis at its end.
    Text(SharedString),
    /// A model and its effort ([`ModelName`]: the provider's part is cut first).
    Model {
        full: String,
        short: String,
        effort: String,
    },
}

/// A footer chip (t3code's `ComposerControl`, 28 px, `text-foreground/80` with a muted icon): an
/// icon and a label that is cut when the footer is narrow (a long model name must not push the
/// send button out of the card). With less than [`LABEL_MIN`] for the label, or than the whole of
/// a shorter one, the label goes and the chip is its icon (the tooltip names it), so a narrow
/// footer never shows a lone `o...`.
fn chip(
    id: &'static str,
    glyph: IconName,
    label: ChipLabel,
    selected: bool,
    tooltip: String,
    palette: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (fg, muted, hover_bg, hover_fg) = (
        palette.foreground.hsla().opacity(0.8),
        palette.muted_foreground.hsla(),
        palette.accent.hsla(),
        palette.foreground.hsla(),
    );
    let tip: SharedString = tooltip.into();
    let ring = palette.ring.hsla();
    // What the label says, whole, and what is drawn of it: the element gives its least width.
    let (said, drawn) = match label {
        ChipLabel::Text(text) => {
            let drawn = ModelName::plain(text.clone(), muted);
            (text, drawn)
        }
        ChipLabel::Model {
            full,
            short,
            effort,
        } => {
            let said: SharedString = match effort.is_empty() {
                true => full.clone().into(),
                false => format!("{full}{DETAIL_SEPARATOR}{effort}").into(),
            };
            (said, ModelName::new(full, short, &effort, muted))
        }
    };
    base::Button::new(id)
        .tab_stop(true)
        // The keyboard's ring, as every other control's (`design::a11y`).
        .focus_visible(move |s| s.shadow(crate::design::a11y::ring(ring)))
        .selected(selected)
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(28.))
        .px(px(8.))
        .min_w_0()
        .w_full()
        .overflow_hidden()
        .rounded(radius::MD)
        .text_size(text::SM.size())
        .weight_medium()
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .styles(move |s| s.selected(move |s| s.bg(hover_bg).text_color(hover_fg)))
        .accessibility_label(tip.clone())
        .tip(move |window, cx| crate::design::tooltip::view(tip.clone(), None, window, cx))
        .on_click(move |event, window, cx| on_click(event, window, cx))
        .child(
            div()
                .flex_shrink_0()
                .child(icon(glyph).with_size(KitSize::Size(px(16.))).text_color(muted)),
        )
        .child(
            div()
                .id("label")
                .flex()
                .flex_grow(1.)
                .min_w_0()
                .h(px(28.))
                .overflow_hidden()
                .line_height(px(28.))
                .whitespace_nowrap()
                .child(drawn.at_least(px(LABEL_MIN)))
                .probe_text(said),
        )
        .into_any_element()
}

/// The text with its references and skills as chips: what a draft or a restored prompt loads.
pub fn content_of(typed: &Typed) -> InputContent {
    content_with(&typed.text, mention::chips_of(typed))
}

/// `text` with `chips` as tokens; one that overlaps an earlier one is left out.
fn content_with(
    text: &str,
    chips: impl IntoIterator<Item = (Range<usize>, Chip)>,
) -> InputContent {
    let mut content = InputContent::new(text.to_string());
    for (range, chip) in chips {
        if let Ok(next) = content.clone().with_token(range, suggest::token_of(&chip)) {
            content = next;
        }
    }
    content
}

fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The paperclip's dialog: the system's file picker, several files.
fn real_file_picker() -> FilePicker {
    Rc::new(|cx: &mut App| {
        let asked = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |_| asked.await.ok().and_then(|r| r.ok()).flatten())
    })
}
