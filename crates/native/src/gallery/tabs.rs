//! Stories of the session tabs (CP11.5). `tab-bar`: the bar alone at the width of the thread with
//! the sidebar open, with fake tabs: `many` (a pinned tab, kept ones, each status, the active one
//! and the preview tab in italics), `hover` (the pointer on a tab that is not active: its close
//! button shows), `overflow` (more tabs than fit, at the narrow window's width: the list scrolls
//! and the buttons stay), `one` (a single preview tab, nothing to go back to) and `empty` (every
//! tab closed: the arrows and `+`). `app-frame-tabs`: the whole frame with tabs on, three threads
//! open and the second active. t3code has no tabs; the bar follows Zed's pane tab bar (behaviour
//! only), drawn with our tokens.

use gpui_kit::{
    AnyElement, App, AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollHandle, Styled as _, Window, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{
    dev::ProbeExt as _,
    sidebar::data::RowStatus,
    tabs::bar::{self, BarSpec, TabSpec},
    ui_state::UiState,
    workspace::Workspace,
};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const BAR_STATES: [State; 5] = [
    at_rest("many"),
    State {
        name: "hover",
        interaction: Interaction::Hover("tab-t3"),
    },
    at_rest("overflow"),
    at_rest("one"),
    at_rest("empty"),
];

/// The thread's width beside an open sidebar at the medium window (1100 - 256), and the main
/// area's width at the small one with the sidebar closed.
const WIDE: f32 = 844.;
const NARROW: f32 = 480.;

fn tab(id: &str, title: &str, status: Option<RowStatus>) -> TabSpec {
    TabSpec {
        id: id.to_string(),
        title: title.to_string().into(),
        status,
        active: false,
        preview: false,
        pinned: false,
    }
}

fn spec(name: &str) -> BarSpec {
    let mut tabs = vec![
        TabSpec {
            pinned: true,
            ..tab("t1", "halo", None)
        },
        tab(
            "t2",
            "Fix the flaky build on Windows runners",
            Some(RowStatus::Working),
        ),
        tab(
            "t3",
            "Plan for the release notes",
            Some(RowStatus::Approval),
        ),
        TabSpec {
            active: true,
            ..tab(
                "t4",
                "Review the diff of the parser",
                Some(RowStatus::Failed),
            )
        },
        tab("t5", "Questions", Some(RowStatus::Input)),
        TabSpec {
            preview: true,
            ..tab(
                "t6",
                "Sidebar polish and a much longer title than fits",
                Some(RowStatus::Unread),
            )
        },
    ];
    match name {
        "overflow" => {
            for (ix, title) in ["Tokens", "Memory notes", "Usage page", "Skills"]
                .iter()
                .enumerate()
            {
                tabs.push(tab(&format!("t{}", ix + 7), title, None));
            }
            for t in &mut tabs {
                t.active = t.id == "t2";
            }
        }
        "one" => {
            tabs = vec![TabSpec {
                active: true,
                preview: true,
                ..tab("t1", "halo", None)
            }];
        }
        "empty" => tabs.clear(),
        _ => {}
    }
    BarSpec {
        tabs,
        can_go_back: !matches!(name, "one" | "empty"),
        can_go_forward: name == "many",
    }
}

fn bar_cell(state: &State, _window: &mut Window, cx: &mut App) -> AnyElement {
    let width = if state.name == "overflow" {
        NARROW
    } else {
        WIDE
    };
    let scroll = ScrollHandle::new();
    div()
        .id("tab-bar-frame")
        .w(px(width))
        .child(bar::bar(&spec(state.name), None, &scroll, cx))
        .probe()
        .into_any_element()
}

/// The tab bar alone, in five states.
pub static TAB_BAR: Story = Story {
    name: "tab-bar",
    title: "Session tabs",
    size: (WIDE + 24., bar::HEIGHT + 24.),
    themes: Themes::T3,
    states: &BAR_STATES,
    render: bar_cell,
};

/// The whole frame with tabs on: `t1` pinned, `t2` active, `t3` the preview.
pub static APP_FRAME_TABS: Story = Story {
    name: "app-frame-tabs",
    title: "App frame with tabs",
    size: (1024., 624.),
    themes: Themes::T3,
    states: &[at_rest("default")],
    render: |_, window, cx| {
        // Kept in the window's element state: opening the active tab's thread at start redraws,
        // and a frame made anew on every draw would open it again, for ever.
        let frame = window.use_keyed_state(
            gpui_kit::ElementId::Name("app-frame-tabs-story".into()),
            cx,
            |window, cx| {
                let mut ui = UiState::default();
                ui.thread_tabs = true;
                ui.tabs.show("t1", true);
                ui.tabs.set_pinned("t1", true);
                ui.tabs.show("t2", true);
                ui.tabs.show("t3", false);
                ui.tabs.activate("t2");
                cx.new(|cx| Workspace::new(ui, None, window, cx))
            },
        );
        let frame = frame.read(cx).clone();
        div()
            .id("frame")
            .w(px(1000.))
            .h(px(600.))
            .child(frame)
            .probe()
            .into_any_element()
    },
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery::open_story;
    use crate::testing::{headless_app, layout};
    use crate::theme::ThemeChoice;

    /// Every state: the bar is its height and fills its frame; the arrows and `+` are inside it
    /// and on its row; the tabs that fit are within their limits.
    #[test]
    fn the_tab_bar_story_keeps_the_buttons_and_the_tabs_within_their_limits() {
        let mut cx = headless_app();
        for theme in [ThemeChoice::T3Light, ThemeChoice::T3Dark] {
            for (ix, state) in TAB_BAR.states.iter().enumerate() {
                let window = open_story(&mut cx, &TAB_BAR, ix, theme);
                let l = layout(&mut cx, window);
                let bar = l.bounds("tab-bar");
                assert_eq!(bar.size.height.as_f32(), bar::HEIGHT, "{}", state.name);
                assert_eq!(bar.size.width, l.bounds("tab-bar-frame").size.width);
                l.check()
                    .inside("tab-back", "tab-bar")
                    .inside("tab-new", "tab-bar")
                    .same_row("tab-back", "tab-new")
                    .assert();
                for t in spec(state.name).tabs {
                    let name = format!("tab-{}", t.id);
                    let b = l.bounds(&name);
                    let w = b.size.width.as_f32();
                    assert!(
                        (bar::MIN_WIDTH - 0.5..=bar::MAX_WIDTH + 0.5).contains(&w),
                        "{} {name}: {w}",
                        state.name
                    );
                    // A pinned tab has its pin, the others a close button (shown or not).
                    let end = if t.pinned { "tab-pin-" } else { "tab-close-" };
                    assert!(
                        l.get(&format!("{end}{}", t.id)).is_ok(),
                        "{} {name}",
                        state.name
                    );
                }
                if state.name == "empty" {
                    assert!(l.get("tab-t1").is_err());
                }
            }
        }
    }

    #[test]
    fn the_frame_with_tabs_shows_the_kept_tabs_over_the_active_thread() {
        let mut cx = headless_app();
        let window = open_story(&mut cx, &APP_FRAME_TABS, 0, ThemeChoice::T3Dark);
        let l = layout(&mut cx, window);
        for id in ["t1", "t2", "t3"] {
            assert!(l.get(&format!("tab-{id}")).is_ok(), "{id}");
        }
        assert_eq!(l.bounds("tab-bar").top(), l.bounds("titlebar").bottom());
        assert_eq!(l.bounds("thread-slot").top(), l.bounds("tab-bar").bottom());
    }
}
