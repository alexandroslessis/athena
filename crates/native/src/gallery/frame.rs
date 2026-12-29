//! Stories of the app frame: the title bar, the command palette and the whole frame with fake
//! data. Same rules as `design.rs`: t3code's themes, the reference named in each module's header.

use gpui_kit::{
    AnyElement, App, AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, assets::IconName, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    design::button::{self, Variant, icon_button},
    dev::ProbeExt as _,
    palette::{self, Mode, Palette},
    titlebar::TitleBar,
    ui_state::UiState,
    workspace::Workspace,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const TITLE_STATES: [State; 5] = [
    at_rest("normal"),
    at_rest("maximised"),
    State {
        name: "hover-minimise",
        interaction: Interaction::Hover("minimize"),
    },
    State {
        name: "hover-close",
        interaction: Interaction::Hover("close"),
    },
    State {
        name: "pressed-close",
        interaction: Interaction::Press("close"),
    },
];

/// The title bar: its panel toggles and the three caption buttons (`app-empty-dark.png`, top
/// right; `button-sidebar_toggle-hover.png`).
pub static TITLE_BAR: Story = Story {
    name: "title-bar",
    title: "Title bar",
    size: (404., 64.),
    themes: Themes::T3,
    states: &TITLE_STATES,
    render: |state, _, _| {
        let toggles = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .pr(px(8.))
            .child(
                icon_button("right", IconName::PanelRight, "Toggle right panel")
                    .variant(Variant::Ghost)
                    .size(button::Size::Sm),
            );
        div()
            .w(px(380.))
            .child(
                TitleBar::new()
                    .title("structure  /  halo")
                    .right(toggles)
                    .maximized(state.name == "maximised"),
            )
            .into_any_element()
    },
};

const PALETTE_STATES: [State; 7] = [
    at_rest("empty"),
    at_rest("filtered"),
    at_rest("no-match"),
    // CP12.13: what was said, under "In threads", the word in the line in bold.
    at_rest("in-threads"),
    // CP12.10: a command found by another word; every action with its own sign.
    at_rest("other-word"),
    // CP12.13: the way to the next thread that needs you, found by another word.
    at_rest("needs-you"),
    at_rest("actions"),
];

/// The command palette over the fake data.
pub static PALETTE: Story = Story {
    name: "palette",
    title: "Command palette",
    size: (610., 480.),
    themes: Themes::T3,
    states: &PALETTE_STATES,
    render: |state, window, cx| palette_cell(state, window, cx),
};

/// The palette in one state: an empty query, a query with matches, one without, a query by another
/// word, and the actions alone.
fn palette_cell(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let query = match state.name {
        "filtered" => "tog",
        "no-match" => "zzzz",
        "in-threads" => "side",
        "other-word" => "dark",
        "needs-you" => "waiting",
        _ => "",
    };
    let state_name = state.name;
    let entity = cx.new(|cx| {
        // A representative few of each kind: the whole list is taller than the story.
        let mut items = Vec::new();
        // The way to the next thread that needs you is far down the list.
        let actions = if state_name == "needs-you" { usize::MAX } else { 5 };
        for (kind, count) in [
            (palette::Kind::Action, actions),
            (palette::Kind::Thread, 2),
            (palette::Kind::Project, 1),
        ] {
            items.extend(
                Workspace::palette_items()
                    .into_iter()
                    .filter(|i| i.kind == kind)
                    .take(count),
            );
        }
        let mode = if state_name == "actions" {
            // As many as the list shows without scrolling.
            items = Workspace::palette_items();
            items.retain(|i| i.kind == palette::Kind::Action);
            items.truncate(9);
            Mode::Actions
        } else {
            Mode::All
        };
        let mut p = Palette::new(mode, items, window, cx);
        if !query.is_empty() {
            p.set_query(query, window, cx);
        }
        // The search has answered: nothing was said with it.
        if state_name == "no-match" {
            p.set_found(query, Vec::new(), cx);
        }
        if state_name == "in-threads" {
            let said = |id: &str, line: &str, title: &str| {
                let at = line.to_lowercase().find(query).unwrap_or(0);
                (
                    athena_core::find::ThreadMatch {
                        session_id: id.into(),
                        speaker: athena_core::transcript::Speaker::User,
                        query: query.into(),
                        turn_row: Some(1),
                        reply: None,
                        line: line.into(),
                        line_range: at..at + query.len(),
                    },
                    title.to_string(),
                )
            };
            p.set_found(
                query,
                vec![
                    said(
                        "t4",
                        "Why does the sidebar get wider after a restart?",
                        "Fix the sidebar width",
                    ),
                    said(
                        "t5",
                        "\u{2026}the list beside the conversation should keep the side it was on \
                         when the window is narrow\u{2026}",
                        "Port the command palette to the new list component",
                    ),
                ],
                cx,
            );
        }
        p
    });
    div()
        .id("palette-frame")
        .child(entity)
        .probe()
        .into_any_element()
}

const FRAME_STATES: [State; 2] = [at_rest("default"), at_rest("panels-open")];

/// The whole frame, fake data, with the right panel closed and open.
pub static APP_FRAME: Story = Story {
    name: "app-frame",
    title: "App frame",
    size: (1024., 624.),
    themes: Themes::T3AndDelta,
    states: &FRAME_STATES,
    render: |state, window, cx| {
        let mut ui = UiState::default();
        if state.name == "panels-open" {
            ui.right_panel.open = true;
        }
        let frame = cx.new(|cx| Workspace::new(ui, None, window, cx));
        div()
            .id("frame")
            .w(px(1000.))
            .h(px(600.))
            .child(frame)
            .probe()
            .into_any_element()
    },
};

/// The details card in a window with no room beside the text: opened over the conversation
/// (CP12.8).
pub static DETAILS_OVER: Story = Story {
    name: "app-details-over",
    title: "App frame: details over the conversation",
    size: (864., 624.),
    themes: Themes::T3,
    states: &[at_rest("over")],
    render: |_, window, cx| {
        let frame = window.use_keyed_state("details-over-story", cx, |window, cx| {
            let frame = cx.new(|cx| Workspace::new(UiState::default(), None, window, cx));
            frame.update(cx, |ws, cx| {
                ws.set_frame_size(Some(gpui_kit::size(px(840.), px(600.))));
                let app = ws.model().clone();
                app.update(cx, |app, cx| app.open("t1", cx));
            });
            frame
        });
        // The card is the open thread's: the toggle is pressed once it is there.
        let done = window.use_keyed_state("details-over-story-done", cx, |_, _| false);
        let workspace = frame.read(cx).clone();
        if !*done.read(cx) && workspace.read(cx).thread_view().is_some() {
            done.update(cx, |done, _| *done = true);
            workspace.update(cx, |ws, cx| ws.toggle_details(cx));
        }
        div()
            .id("over-frame")
            .w(px(840.))
            .h(px(600.))
            .child(frame.read(cx).clone())
            .probe()
            .into_any_element()
    },
};

const MODAL_STATES: [State; 3] = [at_rest("appearance"), at_rest("small-text"), at_rest("large-text")];

/// The settings as t3code's large modal (CP8.9) over the frame: the Appearance page, and with
/// the smallest and the largest text size and compact density. `Workspace` reads the window's
/// size, so the story's window is the frame's size exactly.
fn modal_cell(state: &State, window: &mut Window, cx: &mut App, width: f32, height: f32) -> AnyElement {
    use crate::design::tokens::scale::{Density, Kind};
    let name = state.name;
    let frame = window.use_keyed_state(
        gpui_kit::ElementId::Name(format!("settings-modal-{name}-{width}").into()),
        cx,
        |window, cx| {
            let mut ui = UiState::default();
            ui.text = match name {
                "small-text" => crate::ui_state::TextPrefs {
                    ui: Kind::Ui.bounds().min,
                    chat: Kind::Chat.bounds().min,
                    code: Kind::Code.bounds().min,
                    density: Density::Compact,
                },
                "large-text" => crate::ui_state::TextPrefs {
                    ui: Kind::Ui.bounds().max,
                    chat: Kind::Chat.bounds().max,
                    code: Kind::Code.bounds().max,
                    density: Density::Comfortable,
                },
                _ => Default::default(),
            };
            let frame = cx.new(|cx| Workspace::new(ui, None, window, cx));
            frame.update(cx, |ws, cx| {
                ws.set_frame_size(Some(gpui_kit::size(px(width), px(height))));
                ws.open_settings(Some(crate::settings::Section::Appearance), window, cx)
            });
            frame
        },
    );
    div()
        .id("modal-frame")
        .w(px(width))
        .h(px(height))
        .child(frame.read(cx).clone())
        .probe()
        .into_any_element()
}

/// The settings modal in a window of 1040 x 680.
pub static SETTINGS_MODAL: Story = Story {
    name: "settings-modal",
    title: "Settings modal",
    size: (1064., 704.),
    themes: Themes::T3,
    states: &MODAL_STATES,
    render: |state, window, cx| modal_cell(state, window, cx, 1040., 680.),
};

/// The same in a narrow window (under 720 px it fills the window below the title bar).
pub static SETTINGS_MODAL_NARROW: Story = Story {
    name: "settings-modal-narrow",
    title: "Settings modal, narrow window",
    size: (704., 544.),
    themes: Themes::T3,
    states: &[at_rest("narrow")],
    render: |state, window, cx| modal_cell(state, window, cx, 680., 520.),
};
