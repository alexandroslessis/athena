//! The right-click menus and the selection in tool content (CP8.6). `context-menus`: the menu as
//! each target gets it (`crate::menu`): selected text, a message with a selection, the file view
//! and a text field with nothing selected (their greyed entries).
//! `tool-selection`: a selection across a card's command and its output, and into a diff-like
//! second line (`crate::select`). t3code's two themes.
//!
//! The menus are drawn in place (the app shows them in its menu layer, at the pointer).

use crate::design::kit_menu::PopupMenu;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, component::ActiveTheme as _, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    menu::{self, FileMenu, Item},
    select::{self, Block, Part, Pos},
    theme::DesignTheme as _,
    thread::ansi,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const MENU_STATES: [State; 4] = [
    at_rest("selection"),
    at_rest("message"),
    at_rest("file"),
    at_rest("field"),
];

pub const CONTEXT_MENUS: Story = Story {
    name: "context-menus",
    title: "Right-click menus",
    size: (220., 190.),
    themes: Themes::T3,
    states: &MENU_STATES,
    render: menu_cell,
};

fn items(name: &str, cx: &mut App) -> Vec<Item> {
    let nothing: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(|_, _| {});
    match name {
        "selection" => menu::selection_items(Some("text".into())),
        "message" => menu::message_items(
            Some("text".into()),
            Some(gpui_kit::ClipboardItem::new_string("**text**".into())),
        ),
        "file" => menu::file_items(FileMenu {
            selected: None,
            select_all: Some(nothing.clone()),
            copy_path: Some(nothing.clone()),
            open_in_editor: Some(nothing),
        }),
        _ => menu::field_items(false, true, true, cx.focus_handle()),
    }
}

struct Held(Entity<PopupMenu>);

fn menu_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let held = window.use_keyed_state(name, cx, move |window, cx| {
        let items = items(name, cx);
        Held(menu::build(items, None, window, cx))
    });
    let menu = held.read(cx).0.clone();
    div()
        .id("menu-cell")
        .flex()
        .flex_col()
        .items_start()
        .p(px(12.))
        .child(menu)
        .probe()
        .into_any_element()
}

const TREE_MENU_STATES: [State; 4] = [
    at_rest("file"),
    at_rest("folder"),
    at_rest("ignored"),
    at_rest("background"),
];

/// The Files tab's right-click menu for each kind of target (CP10.11), drawn in place; Paste is on
/// in the folder's (something was copied), off elsewhere; a folder is open (Collapse all is on).
pub const TREE_MENUS: Story = Story {
    name: "tree-menus",
    title: "Files tab right-click menus",
    size: (256., 640.),
    themes: Themes::T3,
    states: &TREE_MENU_STATES,
    render: tree_menu_cell,
};

fn tree_menu_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state.name;
    let held = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("tree-menu-{name}").into()),
        cx,
        move |window, cx| {
            let target = match name {
                "file" => menu::TreeTarget::File,
                "folder" => menu::TreeTarget::Folder,
                "ignored" => menu::TreeTarget::Ignored { folder: true },
                _ => menu::TreeTarget::Background,
            };
            let items = menu::tree_items(menu::TreeMenu {
                target,
                can_paste: name == "folder",
                // A folder is open in each, so Collapse all is on where it shows.
                any_open: true,
                can_mention: true,
                run: Rc::new(|_, _, _| {}),
            });
            Held(menu::build(items, None, window, cx))
        },
    );
    let menu = held.read(cx).0.clone();
    div()
        .id("tree-menu-cell")
        .flex()
        .flex_col()
        .items_start()
        .p(px(12.))
        .child(menu)
        .probe()
        .into_any_element()
}

const SELECTION_STATES: [State; 1] = [at_rest("across-lines")];

pub const TOOL_SELECTION: Story = Story {
    name: "tool-selection",
    title: "Selection in tool content",
    size: (360., 160.),
    themes: Themes::T3,
    states: &SELECTION_STATES,
    render: selection_cell,
};

const BLOCK: &str = "story-selection";
const COMMAND: &str = "cargo test -p halo";
const OUTPUT: &str = "running 3 tests\ntest parse ... \x1b[32mok\x1b[0m\ntest write ... \x1b[31mFAILED\x1b[0m\ntest read ... \x1b[32mok\x1b[0m";

fn selection_cell(_: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let lines = window.use_keyed_state("selection-lines", cx, |window, cx| {
        let lines = Arc::new(ansi::parse(OUTPUT));
        select::set(
            BLOCK,
            vec![Part::Text(COMMAND.into()), Part::Lines(lines.clone())],
            Pos::new(0, 0, 6),
            Pos::new(1, 2, 10),
            window,
            cx,
        );
        lines
    });
    let lines = lines.read(cx).clone();
    let palette = cx.design_theme().palette;
    let mono = cx.theme().mono_font_family.clone();
    let block = Block::new(BLOCK).build(cx);
    let command = block.text("part-0", COMMAND);
    let (part, shown, _) = block.lines("part-1", lines);
    div()
        .id("selection-cell")
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(12.))
        .font_family(mono)
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(palette.foreground.hsla())
        .child(command)
        .child(
            div()
                .flex()
                .flex_col()
                .text_color(palette.muted_foreground.hsla())
                .children((0..shown.len()).map(|ix| {
                    div()
                        .h(px(18.))
                        .truncate()
                        .child(block.row(part, ix, shown[ix].text.clone().into()))
                })),
        )
        .probe()
        .into_any_element()
}
