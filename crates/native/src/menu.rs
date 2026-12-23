//! Our right-click menus (CP8.6, findings 19 and 20): one small menu in the app's theme, GPUI
//! Kit's `PopupMenu` (so it looks, hovers and takes the keys as the sidebar's does: arrows, Enter,
//! Esc), shown at the pointer by a layer mounted above the window's content ([`init`], a Kit root
//! plugin). What it offers depends on what was clicked; with nothing to offer no menu opens and
//! the focus stays where it was (Kit's own `context_menu` takes the focus even for an empty one,
//! which is why the layer is ours).
//!
//! | Clicked | Items |
//! |---|---|
//! | anywhere, with text selected | Copy |
//! | a user's or the assistant's message | Copy (with a selection), Copy message (its markdown) |
//! | a body of the conversation (a card, thinking, a notice, a command's answer, the approval's command, diff, reason and details; CP11.10, [`copyable`]) | Copy (the selection, else the whole block), Copy all |
//! | the file view | Copy, Select all (the source), Copy path, Open in editor |
//! | a text field | Cut, Copy, Paste, Select all |
//! | the diff view, with lines selected | Copy |
//! | the Files tab's tree (CP10.11) | by what was clicked, see [`tree_items`] |
//! | a session tab (CP11.5) | Close, Close Others, Close to the Right, Close All, Pin or Unpin; see [`crate::tabs::bar::menu_items`] |
//!
//! The text fields and the file view's editor come with a menu of their own from GPUI Kit, a
//! native Windows menu (with "Go to Definition" and "Show Code Actions" in the editor, which we
//! do not have): it is switched off where a state is made (`.context_menu(false)`) and ours is
//! attached to the box around the field ([`FieldMenu`]).
//!
//! It closes on Esc, a press outside it, a turn of the wheel, the focus going elsewhere (a key
//! that opens the palette) and a thread switch ([`close`]).
//!
//! The menu opens on the press (on the release for a text field, which keeps its own pointer state
//! until then). The text to copy is taken when the menu opens: choosing an item is a press, which
//! drops a message's selection.
//!
//! t3code: `apps/web/src/components/ui/menu.tsx` (the look, through Kit's theme); its message
//! menu is the browser's.

use crate::design::kit_menu::{PopupMenu, PopupMenuItem};
use std::rc::Rc;

use gpui_kit::{
    App, ClipboardItem, Context, DismissEvent, ElementId, Entity,
    FocusHandle, Focusable as _, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollEvent, SharedString,
    Styled as _, Subscription, Window, anchored, canvas,
    assets::IconName,
    base::{ElementExt as _, Root, RootPlugin, input::InputBaseState, input::InputModeKind},
    component::{
        Icon,
        input::{Copy, Cut, Paste, SelectAll},
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};

use crate::dev::ProbeExt as _;
use crate::select;

/// What a chosen item does.
type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// A line of a menu.
#[derive(Clone)]
pub enum Item {
    Entry {
        label: SharedString,
        icon: IconName,
        enabled: bool,
        run: Run,
    },
    Separator,
}

impl Item {
    pub fn new(
        label: impl Into<SharedString>,
        icon: IconName,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Item::Entry {
            label: label.into(),
            icon,
            enabled: true,
            run: Rc::new(run),
        }
    }

    /// Shown greyed out unless `yes`.
    pub fn enabled(mut self, yes: bool) -> Self {
        if let Item::Entry { enabled, .. } = &mut self {
            *enabled = yes;
        }
        self
    }

    /// `Copy`, `Cut (off)`, `---` (tests and the gallery's labels).
    pub fn describe(&self) -> String {
        match self {
            Item::Separator => "---".to_string(),
            Item::Entry { label, enabled, .. } => {
                if *enabled {
                    label.to_string()
                } else {
                    format!("{label} (off)")
                }
            }
        }
    }
}

/// Copies `text`.
fn copy_of(label: &'static str, text: Option<String>) -> Item {
    let enabled = text.is_some();
    let text = text.unwrap_or_default();
    Item::new(label, IconName::Copy, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
    })
    .enabled(enabled)
}

/// The text selected anywhere in the window: in a tool's content ([`select`]) or in a message or
/// document (Kit's window selection).
pub fn selected_anywhere(window: &mut Window, cx: &mut App) -> Option<String> {
    select::selected_text(cx).or_else(|| {
        let text = gpui_kit::base::TextSelection::selected_text(window, cx)
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    })
}

/// Right-click with `selected` text: Copy, or nothing.
pub fn selection_items(selected: Option<String>) -> Vec<Item> {
    selected
        .into_iter()
        .map(|text| copy_of("Copy", Some(text)))
        .collect()
}

/// Right-click on a body of the conversation whose whole text is `whole`: Copy (the selected
/// text, else the whole block) and Copy all.
pub fn body_items(selected: Option<String>, whole: Option<String>) -> Vec<Item> {
    let whole = whole.filter(|w| !w.is_empty());
    let Some(copy) = selected.or_else(|| whole.clone()) else {
        return Vec::new();
    };
    vec![copy_of("Copy", Some(copy)), copy_of("Copy all", whole)]
}

/// `element` with that menu on a right press. `whole` gives the block's text and is asked on the
/// press, not per frame. The press stops here when the menu opens, so nothing around the block
/// answers it.
pub fn copyable<E: InteractiveElement>(
    element: E,
    whole: impl Fn(&App) -> Option<String> + 'static,
) -> E {
    // a11y: a right click, which only opens our menu (its entries copy what Ctrl+C copies too).
    element.on_mouse_down(MouseButton::Right, move |event, window, cx| {
        let selected = selected_anywhere(window, cx);
        let items = body_items(selected, whole(cx));
        at_press(items, event, window, cx);
    })
}

/// Right-click on a message whose markdown is `markdown`.
pub fn message_items(selected: Option<String>, whole: Option<ClipboardItem>) -> Vec<Item> {
    let mut items = selection_items(selected);
    if let Some(whole) = whole.filter(|w| w.text().is_some_and(|t| !t.is_empty())) {
        items.push(Item::new("Copy message", IconName::Copy, move |_, cx| {
            cx.write_to_clipboard(whole.clone())
        }));
    }
    items
}

/// What the file view can do with what it shows.
pub struct FileMenu {
    /// The selected text, in the source or the rendered file.
    pub selected: Option<String>,
    /// Selects the whole source; none where there is no source to select.
    pub select_all: Option<Run>,
    /// None for what has no path (a bundle, a skill that is gone).
    pub copy_path: Option<Run>,
    /// None for a file that may not be opened.
    pub open_in_editor: Option<Run>,
}

pub fn file_items(menu: FileMenu) -> Vec<Item> {
    let mut items = vec![copy_of("Copy", menu.selected)];
    if let Some(run) = menu.select_all {
        items.push(Item::new("Select all", IconName::TextCursor, move |w, cx| {
            run(w, cx)
        }));
    }
    if let Some(run) = menu.copy_path {
        items.push(Item::Separator);
        items.push(Item::new("Copy path", IconName::Link, move |w, cx| {
            run(w, cx)
        }));
    }
    if let Some(run) = menu.open_in_editor {
        items.push(Item::new(
            "Open in editor",
            IconName::ExternalLink,
            move |w, cx| run(w, cx),
        ));
    }
    items
}

/// What a choice of the Files tab's right-click menu asks the tree to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeAction {
    NewFile,
    NewFolder,
    Reveal,
    OpenDefault,
    OpenInEditor,
    CopyPath,
    CopyRelativePath,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Rename,
    Delete,
    Mention,
    CollapseAll,
}

/// What was right-clicked in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeTarget {
    /// The empty part of the list below the rows: the project's folder itself.
    Background,
    File,
    Folder,
    /// A file or folder git ignores (dimmed in the tree): build output, caches, dependencies.
    Ignored { folder: bool },
}

/// The Files tab's menu for one target. `run` does the chosen action on what was clicked.
pub struct TreeMenu {
    pub target: TreeTarget,
    /// Something was cut or copied in the tree (Paste is off without it).
    pub can_paste: bool,
    /// A folder is open (Collapse all is off without one).
    pub any_open: bool,
    /// The agent can be given it by an `@` reference (Mention is off when not: an entry of a
    /// folder that holds the agent's, CP11.15).
    pub can_mention: bool,
    pub run: Rc<dyn Fn(TreeAction, &mut Window, &mut App)>,
}

/// The items of the Files tab's menu, as Zed's project panel offers them where Athena has what
/// they need (Zed's: New File, New Folder, Reveal in File Explorer, Cut, Copy,
/// Paste, Copy Path, Copy Relative Path, Rename, Duplicate, Delete, Collapse All; not offered:
/// Open in Terminal, Find in Folder, Compare, the git items; ours: Open in editor, Mention in the message).
///
/// | Target | Items |
/// |---|---|
/// | the background (the project's folder) | New file, New folder, Reveal, Open in default app, Paste, Collapse all |
/// | a folder | New file, New folder, Reveal, Open in default app, Cut, Copy, Paste, Duplicate, Copy path, Copy relative path, Mention, Rename, Delete, Collapse all |
/// | a file | Open in editor, Reveal, Open in default app, Cut, Copy, Paste (into its folder), Duplicate, Copy path, Copy relative path, Mention, Rename, Delete |
/// | an ignored entry | Open in editor (a file), Reveal, Open in default app, Copy path, Copy relative path, Rename, Delete, and for a folder Collapse all |
///
/// An ignored entry is something the tool made, not something written: nothing is made in it,
/// cut, copied or mentioned from it (a `target` or `node_modules` in a message is not what the
/// user means; the `@` menu enters them only when the path is typed), but it can be looked at,
/// renamed and sent to the Recycle Bin (the usual reason to right-click one).
pub fn tree_items(menu: TreeMenu) -> Vec<Item> {
    let TreeMenu {
        target,
        can_paste,
        any_open,
        can_mention,
        run,
    } = menu;
    let item = |label: &'static str, icon: IconName, action: TreeAction| {
        let run = run.clone();
        Item::new(label, icon, move |window, cx| run(action, window, cx))
    };
    let (folder, ignored) = match target {
        TreeTarget::Background => (true, false),
        TreeTarget::File => (false, false),
        TreeTarget::Folder => (true, false),
        TreeTarget::Ignored { folder } => (folder, true),
    };
    let background = target == TreeTarget::Background;
    let mut groups: Vec<Vec<Item>> = Vec::new();
    if folder && !ignored {
        groups.push(vec![
            item("New file", IconName::FilePlus, TreeAction::NewFile),
            item("New folder", IconName::FolderPlus, TreeAction::NewFolder),
        ]);
    }
    let mut look = Vec::new();
    if !folder {
        look.push(item("Open in editor", IconName::ExternalLink, TreeAction::OpenInEditor));
    }
    look.push(item("Reveal in File Explorer", IconName::FolderOpen, TreeAction::Reveal));
    // Zed's place for it: straight after Reveal, for files, folders and the project's own folder.
    look.push(item("Open in default app", IconName::AppWindow, TreeAction::OpenDefault));
    groups.push(look);
    if !ignored {
        let mut clip = Vec::new();
        if !background {
            clip.push(item("Cut", IconName::Scissors, TreeAction::Cut));
            clip.push(item("Copy", IconName::Copy, TreeAction::Copy));
        }
        clip.push(item("Paste", IconName::ClipboardPaste, TreeAction::Paste).enabled(can_paste));
        if !background {
            clip.push(item("Duplicate", IconName::Files, TreeAction::Duplicate));
        }
        groups.push(clip);
    }
    if !background {
        groups.push(vec![
            item("Copy path", IconName::Link, TreeAction::CopyPath),
            item("Copy relative path", IconName::Link, TreeAction::CopyRelativePath),
        ]);
        if !ignored {
            groups.push(vec![
                item("Mention in the message", IconName::AtSign, TreeAction::Mention)
                    .enabled(can_mention),
            ]);
        }
        groups.push(vec![
            item("Rename", IconName::Pencil, TreeAction::Rename),
            item("Delete", IconName::Trash, TreeAction::Delete),
        ]);
    }
    if folder {
        groups.push(vec![
            item("Collapse all", IconName::ChevronsDownUp, TreeAction::CollapseAll)
                .enabled(any_open),
        ]);
    }
    let mut items = Vec::new();
    for group in groups {
        if !items.is_empty() {
            items.push(Item::Separator);
        }
        items.extend(group);
    }
    items
}

/// A text field's menu: `copyable` with a selection that may be copied, `editable` when the text
/// may change, `filled` when there is text to select.
pub fn field_items(copyable: bool, editable: bool, filled: bool, focus: FocusHandle) -> Vec<Item> {
    let dispatch = |label: &'static str, icon: IconName, action: Box<dyn gpui_kit::Action>| {
        let focus = focus.clone();
        Item::new(label, icon, move |window, cx| {
            focus.dispatch_action(action.as_ref(), window, cx)
        })
    };
    vec![
        dispatch("Cut", IconName::Scissors, Box::new(Cut)).enabled(copyable && editable),
        dispatch("Copy", IconName::Copy, Box::new(Copy)).enabled(copyable),
        dispatch("Paste", IconName::ClipboardPaste, Box::new(Paste)).enabled(editable),
        Item::Separator,
        dispatch("Select all", IconName::TextCursor, Box::new(SelectAll)).enabled(filled),
    ]
}

/// The open menu of a window.
struct Open {
    menu: Entity<PopupMenu>,
    at: Point<Pixels>,
    /// What had the focus when it opened.
    from: Option<FocusHandle>,
    /// Called when the menu is gone and the focus did not go back there.
    left: Option<Run>,
    _dismissed: Subscription,
    _blurred: Subscription,
}

impl MenuLayer {
    /// Takes the menu `menu` down (if it is the open one): the focus goes back where it was when
    /// it is still in the menu, and `left` runs when it did not go back there.
    fn close_menu(&mut self, menu: &Entity<PopupMenu>, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.as_ref().is_none_or(|o| o.menu != *menu) {
            return;
        }
        let Some(open) = self.open.take() else {
            return;
        };
        cx.notify();
        if let Some(from) = &open.from
            && open.menu.focus_handle(cx).contains_focused(window, cx)
        {
            window.focus(from, cx);
        }
        if let (Some(left), Some(from)) = (open.left, open.from) {
            window.defer(cx, move |window, cx| {
                if !from.is_focused(window) {
                    left(window, cx);
                }
            });
        }
    }
}

/// The layer that shows the menu, one per window (a Kit root plugin).
pub struct MenuLayer {
    open: Option<Open>,
}

impl RootPlugin for MenuLayer {
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        select::begin_frame(window, cx);
    }
}

impl Render for MenuLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A wheel turned anywhere takes the menu down: what it was opened on moves away.
        let wheel = self.open.as_ref().map(|open| {
            let (menu, layer) = (open.menu.clone(), cx.weak_entity());
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = layer.update(cx, |this, cx| this.close_menu(&menu, window, cx));
                        }
                    });
                },
            )
            .size_0()
        });
        div()
            .child(select::driver(self.open.is_some()))
            .children(wheel)
            .when_some(self.open.as_ref(), |d, open| {
                d.child(
                    deferred(
                        anchored()
                            .position(open.at)
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .id("context-menu")
                                    .occlude()
                                    .child(open.menu.clone())
                                    .probe()
                                    // A press on an item must not drop the selection it copies.
                                    .keep_text_selection(ElementId::from("context-menu-keep")),
                            ),
                    )
                    .with_priority(gpui_kit::base::POPUP_PRIORITY),
                )
            })
    }
}

/// Mounts the layer in every window made from now on, and the selection's Ctrl+C. Once per
/// application, before its windows (after `gpui_kit::init`).
pub fn init(cx: &mut App) {
    select::init(cx);
    Root::register_plugin::<MenuLayer>(cx, |_, _| MenuLayer { open: None });
}

fn layer(window: &Window, cx: &App) -> Option<Entity<MenuLayer>> {
    window.root::<Root>().flatten()?.read(cx).plugin::<MenuLayer>()
}

/// Whether a context menu of ours is up in `window`.
pub fn is_open(window: &Window, cx: &App) -> bool {
    layer(window, cx).is_some_and(|l| l.read(cx).open.is_some())
}

/// Takes down the context menu of `window`, if one is up (a thread switch).
pub fn close(window: &mut Window, cx: &mut App) {
    let Some(layer) = layer(window, cx) else {
        return;
    };
    let Some(menu) = layer.read(cx).open.as_ref().map(|o| o.menu.clone()) else {
        return;
    };
    layer.update(cx, |this, cx| this.close_menu(&menu, window, cx));
}

/// The open menu (whoever opened it can tell it is still theirs; tests).
pub fn open_menu(window: &Window, cx: &App) -> Option<Entity<PopupMenu>> {
    Some(layer(window, cx)?.read(cx).open.as_ref()?.menu.clone())
}

/// The menu of `items`; `back` gets the focus and the actions once it is gone. The layer's, and
/// the gallery's (which shows one in place).
pub fn build(
    items: Vec<Item>,
    back: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PopupMenu> {
    PopupMenu::build(window, cx, move |mut menu, _, _| {
        if let Some(back) = back {
            menu = menu.action_context(back);
        }
        for item in items {
            menu = match item {
                Item::Separator => menu.separator(),
                Item::Entry {
                    label,
                    icon,
                    enabled,
                    run,
                } => menu.item(
                    PopupMenuItem::new(label)
                        .icon(Icon::new(icon))
                        .disabled(!enabled)
                        .on_click(move |_, window, cx| run(window, cx)),
                ),
            };
        }
        menu
    })
}

/// Shows `items` at `at`. Nothing to offer (no entry) opens nothing and returns `false`.
pub fn show(items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> bool {
    show_with(items, at, None, window, cx)
}

fn show_with(
    items: Vec<Item>,
    at: Point<Pixels>,
    left: Option<Run>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !items.iter().any(|i| matches!(i, Item::Entry { .. })) {
        return false;
    }
    let Some(layer) = layer(window, cx) else {
        return false;
    };
    // A menu over a menu goes back to what the first one was opened from.
    let focused = window.focused(cx);
    let from = match &layer.read(cx).open {
        Some(open)
            if focused
                .as_ref()
                .is_some_and(|f| *f == open.menu.focus_handle(cx)) =>
        {
            open.from.clone()
        }
        _ => focused,
    };
    let menu = build(items, from.clone(), window, cx);
    menu.focus_handle(cx).focus(window, cx);
    layer.update(cx, |this, cx| {
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            |this: &mut MenuLayer, menu, _: &DismissEvent, window, cx| {
                this.close_menu(menu, window, cx)
            },
        );
        // Kit's menu stays up when the focus goes elsewhere without a press (a key that opens the
        // palette or switches the thread): ours goes.
        let blurred = {
            let menu = menu.clone();
            cx.on_focus_out(&menu.focus_handle(cx), window, move |this, _, window, cx| {
                this.close_menu(&menu, window, cx)
            })
        };
        this.open = Some(Open {
            menu: menu.clone(),
            at,
            from,
            left,
            _dismissed: dismissed,
            _blurred: blurred,
        });
        cx.notify();
    });
    true
}

/// A right press with `items`: shows them and keeps the press from what is around.
pub fn at_press(items: Vec<Item>, event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    if show(items, event.position, window, cx) {
        cx.stop_propagation();
        window.prevent_default();
    }
}

/// The outermost right-press handler of an area: Copy for whatever text is selected.
pub fn on_selection(event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    let items = selection_items(selected_anywhere(window, cx));
    at_press(items, event, window, cx);
}

/// Our menu for a text field whose own menu is switched off (`.context_menu(false)`), on the box
/// around the field. The press stops here, so that nothing around the field (a row's menu, the
/// window's Copy) answers it; the menu opens on the release.
pub trait FieldMenu: InteractiveElement + Sized {
    fn field_menu<M: InputModeKind>(self, state: &Entity<InputBaseState<M>>) -> Self {
        // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
        self.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Right, field_with(state, None))
    }

    /// [`Self::field_menu`] for a field that commits when it loses the focus (a rename): `left`
    /// runs when the menu is closed and the focus went elsewhere. The field's blur handler must
    /// ignore a blur while [`is_open`].
    fn field_menu_then<M: InputModeKind>(
        self,
        state: &Entity<InputBaseState<M>>,
        left: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        // a11y: a right click, which only opens our menu (its entries have buttons or keys of their own).
        self.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Right, field_with(state, Some(Rc::new(left))))
    }
}

impl<E: InteractiveElement> FieldMenu for E {}

fn field_with<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    left: Option<Run>,
) -> impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static + use<M> {
    let state = state.clone();
    move |event, window, cx| {
        state.update(cx, |state, cx| state.focus(window, cx));
        let (copyable, editable, filled, focus) = {
            let state = state.read(cx);
            let can = state.context_menu_capabilities();
            (
                can.is_copyable(),
                can.is_editable(),
                !state.value().is_empty(),
                state.focus_handle(cx),
            )
        };
        let items = field_items(copyable, editable, filled, focus);
        if show_with(items, event.position, left.clone(), window, cx) {
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
