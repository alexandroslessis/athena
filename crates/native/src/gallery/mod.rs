//! The gallery: every component and screen as a story, with fake data, in each of its states. The
//! `athena-gallery` binary shows them ([`GalleryView`]); the snapshot tests
//! (`cargo test -p athena --features snapshots`) render each story's states to PNG and
//! compare them with the approved images in `crates/native/snapshots/`.
//!
//! A story is a [`Story`] constant listed once in [`register_stories!`] below; that list is what
//! both the gallery and the snapshot harness read.
//!
//! Like Zed's storybook and GPUI Kit's `story` crate (structure only; no code from either).

mod button;
mod composer;
mod design;
mod frame;
mod new_thread;
#[cfg(test)]
pub(crate) use new_thread::backend as new_thread_backend;
mod details;
mod header;
mod athena;
mod menus;
mod panel;
mod panel_files;
pub mod panel_subagents;
mod settings;
mod sidebar;
mod tabs;
mod taskbar;
mod usage;
mod welcome;
#[cfg(all(test, feature = "snapshots"))]
mod snapshots;
#[cfg(all(test, feature = "snapshots"))]
mod renders;
mod states;
mod thread;
mod tokens;
mod view;

pub use view::GalleryView;

use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Window, component::ActiveTheme as _, div,
};

use crate::dev::ProbeExt as _;

/// One component or screen, shown in each of its states.
pub struct Story {
    /// Snapshot file stem (`crates/native/snapshots/<name>-<theme>.png`): kebab-case, unique.
    pub name: &'static str,
    /// What the gallery lists.
    pub title: &'static str,
    /// The window each state is rendered in for snapshots, in logical pixels.
    pub size: (f32, f32),
    /// The themes the snapshot harness renders it under.
    pub themes: Themes,
    /// The states, left to right.
    pub states: &'static [State],
    /// Renders the story in one state.
    pub render: fn(&State, &mut Window, &mut App) -> AnyElement,
}

/// Which light and dark theme a story's snapshots are taken in. The CP0.2 and CP2.1 stories
/// (the Kit button, the token swatches) keep GPUI Kit's own themes, which their baselines were
/// made under; every story of the design layer is checked under t3code's two themes
/// (`-t3-light.png`, `-t3-dark.png`). Delta became the app's dark default after those baselines
/// were made (2026-12-11); rather than re-take every dark baseline, a few stories that show the
/// whole look (the frame, the sidebar, the thread, a running turn's shine) are also checked
/// under Delta (`-delta.png`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Themes {
    /// GPUI Kit's default light and dark (`-light.png`, `-dark.png`).
    Kit,
    /// t3code's default light and dark (`-t3-light.png`, `-t3-dark.png`).
    T3,
    /// t3code's two, then Delta, the dark default (`-delta.png`).
    T3AndDelta,
}

impl Themes {
    /// The themes, light first.
    pub fn choices(self) -> &'static [crate::theme::ThemeChoice] {
        use crate::theme::ThemeChoice;
        match self {
            Themes::Kit => &[ThemeChoice::DefaultLight, ThemeChoice::DefaultDark],
            Themes::T3 => &[ThemeChoice::T3Light, ThemeChoice::T3Dark],
            Themes::T3AndDelta => &[
                ThemeChoice::T3Light,
                ThemeChoice::T3Dark,
                ThemeChoice::Delta,
            ],
        }
    }
}

/// One state of a story: a name, and what the harness does to the rendered story to reach it
/// (hover, press, focus); states that are a property of the component (disabled) are rendered
/// by [`Story::render`] from the name.
pub struct State {
    /// The state's name, shown in the gallery (`normal`, `hover`, `pressed`, `focused`, `disabled`).
    pub name: &'static str,
    /// What the harness does after the first frame.
    pub interaction: Interaction,
}

/// What the snapshot harness and the layout tests do to put a story in a state. The gallery
/// leaves these to the person at the mouse.
#[derive(Clone, Copy, Debug)]
pub enum Interaction {
    /// Nothing.
    None,
    /// The pointer rests on the element with this id.
    Hover(&'static str),
    /// The left button is held down on the element with this id.
    Press(&'static str),
    /// Keyboard focus is on the element with this id (reached by Tab order).
    Focus(&'static str),
    /// The element with this id was clicked (a menu it opens stays open, CP8.2.5).
    Click(&'static str),
}

/// Lists the stories; the gallery and the snapshot harness both iterate [`all`].
macro_rules! register_stories {
    ($($story:path),* $(,)?) => {
        /// Every registered story, in gallery order.
        pub fn all() -> &'static [&'static Story] {
            static ALL: &[&Story] = &[$(&$story),*];
            ALL
        }
    };
}

register_stories![
    button::STATES_STORY,
    tokens::SWATCHES_STORY,
    design::BUTTON_DEFAULT,
    design::BUTTON_OUTLINE,
    design::BUTTON_GHOST,
    design::BUTTON_GHOST_MUTED,
    design::BUTTON_DESTRUCTIVE,
    design::BUTTON_SIZES,
    design::ICON_BUTTON,
    design::LIST_ROW,
    design::THREAD_ROW,
    design::THREAD_STATUS,
    design::SECTION_HEADER,
    design::PANEL,
    design::BADGE,
    design::KBD,
    design::TOOLTIP,
    design::TOAST,
    design::EMPTY_STATE,
    menus::CONTEXT_MENUS,
    menus::TOOL_SELECTION,
    menus::TREE_MENUS,
    design::MIDDLE_TRUNCATE,
    frame::TITLE_BAR,
    frame::PALETTE,
    frame::APP_FRAME,
    tabs::APP_FRAME_TABS,
    tabs::TAB_BAR,
    taskbar::TASKBAR_COUNT,
    frame::SETTINGS_MODAL,
    frame::SETTINGS_MODAL_NARROW,
    sidebar::SIDEBAR,
    sidebar::SIDEBAR_MORE,
    sidebar::SIDEBAR_CORNERS,
    sidebar::EMPTY_STATES,
    composer::COMPOSER,
    composer::COMPOSER_MENUS,
    composer::COMPOSER_NEW,
    composer::COMPOSER_QUEUE,
    composer::COMPOSER_DROP,
    composer::COMPOSER_MENTIONS,
    composer::COMPOSER_COMMANDS,
    composer::COMPOSER_SKILLS,
    composer::COMPOSER_AGENTS,
    composer::COMPOSER_ATTACHMENTS,
    composer::COMPOSER_ASKS,
    composer::COMPOSER_REASON,
    composer::COMPOSER_SUBAGENT_ASKS,
    composer::COMPOSER_MODELS,
    sidebar::SIDEBAR_WAITING,
    sidebar::SIDEBAR_CONTAINERS,
    sidebar::PROJECT_DIALOG,
    sidebar::SIDEBAR_REMOVE,
    thread::THREAD,
    thread::THREAD_LIVE,
    frame::DETAILS_OVER,
    new_thread::NEW_THREAD,
    thread::THREAD_TURN,
    thread::THREAD_TIMELINE,
    thread::THREAD_FILES,
    thread::THREAD_SKILLS,
    thread::THREAD_EDIT,
    thread::THREAD_LOADED,
    thread::THREAD_NAVIGATOR,
    thread::THREAD_COMPACTION,
    thread::THREAD_EDGE,
    thread::THREAD_RETRY,
    thread::THREAD_SUBAGENTS,
    thread::THREAD_SUBAGENTS_WAITING,
    thread::THREAD_BACKGROUND,
    thread::THREAD_NOW,
    thread::THREAD_TOLD,
    thread::THREAD_FIND,
    thread::THREAD_READABLE,
    thread::TOOLS_COMMAND,
    thread::TOOLS_EDIT,
    thread::TOOLS_LOOKUP,
    thread::TOOLS_AGENT,
    thread::TOOLS_GROUP,
    thread::TOOLS_LONG,
    thread::ACTIVITY,
    thread::LIVE_OUTPUT,
    thread::TOOLS_FOOTER,
    header::THREAD_HEADER,
    details::THREAD_DETAILS,
    details::THREAD_DETAILS_SKILLS,
    details::THREAD_DETAILS_TODOS,
    details::THREAD_DETAILS_SUBAGENTS,
    details::THREAD_DETAILS_AGENT,
    details::BRANCH_SELECTOR,
    details::PYTHON_SELECTOR,
    panel::PANEL_DIFF,
    panel_files::PANEL_FILES,
    panel_files::PANEL_SKILL,
    panel_files::FILE_FINDER,
    panel_files::PANEL_FILES_EDIT,
    panel_files::PANEL_FOLDERS,
    panel_subagents::PANEL_SUBAGENTS,
    panel_subagents::PANEL_SUBAGENT,
    panel_subagents::PANEL_SUBAGENTS_NARROW,
    settings::SETTINGS,
    settings::SETTINGS_UPDATES,
    settings::SETTINGS_IMPORT,
    athena::ATHENA_MEMORY,
    athena::ATHENA_SKILLS,
    athena::ATHENA_AGENTS,
    athena::ATHENA_STAGING,
    athena::ATHENA_LEARNED,
    usage::USAGE_PAGE,
    welcome::WELCOME_PAGE,
    states::APP,
    states::THREAD,
    states::SIDEBAR,
    states::FILES,
    states::SETTINGS_PAGES,
    states::WELCOME,
    states::COMPOSER,
    states::PALETTE,
    states::TOAST,
];

/// One story in one state, on the theme's background: the root view of a snapshot window, and
/// what the gallery shows in each column. Its element is `story`, the crop of a snapshot.
pub struct StoryCell {
    story: &'static Story,
    state: usize,
}

impl StoryCell {
    /// `story` in its `state`-th state.
    pub fn new(story: &'static Story, state: usize) -> Self {
        Self { story, state }
    }
}

impl Render for StoryCell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // As Kit's `Root` does in the app's window: a rem is the theme's text size, so that the
        // spacing that is written in rems is the app's too.
        window.set_rem_size(cx.theme().font_size);
        // The story's element takes the size of its content (the crop), not the window's.
        div()
            .size_full()
            .flex()
            .items_start()
            .bg(cx.theme().background)
            .child(story_cell(self.story, self.state, window, cx))
    }
}

/// The element of one story in one state: `story`, padded, on the theme's background, as large
/// as its content.
pub fn story_cell(story: &Story, state: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let (background, foreground) = (theme.background, theme.foreground);
    let font = theme.font_family.clone();
    div()
        .id("story")
        .flex()
        .items_start()
        .p_3()
        .bg(background)
        .text_color(foreground)
        // The app's window has Kit's `Root` under it, which names this font; a story has none,
        // and would be drawn in the system's.
        .font_family(font)
        .child((story.render)(&story.states[state], window, cx))
        .probe()
        .into_any_element()
}

/// Opens a window of the story's size showing `story` in its `state`-th state under `theme`,
/// put there by the state's interaction, and draws it.
#[cfg(test)]
pub(crate) fn open_story(
    cx: &mut gpui_kit::HeadlessAppContext,
    story: &'static Story,
    state: usize,
    theme: crate::theme::ThemeChoice,
) -> gpui_kit::AnyWindowHandle {
    // A story that sets the text size must not leave it to the next one.
    open_story_with(cx, story, state, theme, crate::ui_state::TextPrefs::default())
}

/// [`open_story`] at the given text sizes (the renders for a looker).
#[cfg(test)]
pub(crate) fn open_story_with(
    cx: &mut gpui_kit::HeadlessAppContext,
    story: &'static Story,
    state: usize,
    theme: crate::theme::ThemeChoice,
    text: crate::ui_state::TextPrefs,
) -> gpui_kit::AnyWindowHandle {
    use crate::testing::{draw, open_window};
    use gpui_kit::{AppContext as _, px, size};

    text.apply();
    cx.update(|cx| crate::theme::apply_theme(theme, cx));
    let (w, h) = story.size;
    let window = open_window(cx, size(px(w), px(h)), |_, cx| {
        cx.new(|_| StoryCell::new(story, state))
    });
    let interaction = story.states[state].interaction;
    cx.update_window(window.into(), |_, window, cx| {
        interact(interaction, window, cx)
    })
    .expect("interact with the story");
    cx.run_until_parked();
    draw(cx, window.into());
    window.into()
}

/// Puts the rendered story into `interaction`'s state (hover, press, focus) and draws the frame.
#[cfg(any(test, feature = "dev"))]
pub fn interact(interaction: Interaction, window: &mut Window, cx: &mut App) {
    use gpui_kit::{
        MouseButton,
        test::{TestEventExt as _, TestWindowExt as _},
    };
    match interaction {
        Interaction::None => {}
        Interaction::Hover(id) => window.hover(element_id(id), cx),
        Interaction::Press(id) => {
            window.hover(id, cx);
            let center = window.find(id).bounds().center();
            window.pointer_down(center, MouseButton::Left, cx);
        }
        Interaction::Click(id) => {
            window.hover(element_id(id), cx);
            let center = window.find(element_id(id)).bounds().center();
            window.pointer_down(center, MouseButton::Left, cx);
            window.pointer_up(center, MouseButton::Left, cx);
        }
        Interaction::Focus(id) => {
            // Tab order, as a keyboard user gets there; a story has few tab stops. A key press
            // first, so the window counts the input as keyboard and draws the `focus-visible`
            // ring (a bare modifier: no binding, no text).
            if let Ok(key) = gpui_kit::Keystroke::parse("shift") {
                window.dispatch_keystroke(key, cx);
            }
            for _ in 0..16 {
                window.focus_next(cx);
                window.render_frame(cx);
                // The dump also sees the focus of our own controls (by their ring).
                let layout = crate::testing::Layout::of(window);
                let found = layout.dump().named(id);
                if found.iter().any(|entry| entry.focused == Some(true)) {
                    break;
                }
            }
        }
    }
    window.render_frame(cx);
}

/// A story's element id: `"name:n"` is the `n`th element named `name` (a keyed row, as
/// `("user", 3)` in the thread), anything else a plain name.
#[cfg(any(test, feature = "dev"))]
fn element_id(id: &'static str) -> gpui_kit::ElementId {
    match id.rsplit_once(':') {
        Some((name, n)) if n.parse::<u64>().is_ok() => {
            gpui_kit::ElementId::NamedInteger(name.into(), n.parse().unwrap_or_default())
        }
        _ => id.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    use gpui_kit::canvas;

    thread_local!(static DRAWN_IN: RefCell<Option<(gpui_kit::SharedString, gpui_kit::Pixels)>> = const { RefCell::new(None) });

    /// A story that only reports the font family its text would be drawn in, and its rem.
    static FONT_PROBE: Story = Story {
        name: "font-probe",
        title: "Font probe",
        size: (100., 100.),
        themes: Themes::T3,
        states: &[State {
            name: "normal",
            interaction: Interaction::None,
        }],
        render: |_, _, _| {
            canvas(
                |_, window, _| {
                    let drawn_in = (window.text_style().font_family, window.rem_size());
                    DRAWN_IN.with(|drawn| *drawn.borrow_mut() = Some(drawn_in));
                },
                |_, _, _, _| {},
            )
            .size_full()
            .into_any_element()
        },
    };

    #[test]
    fn a_story_is_drawn_in_the_apps_font_and_rem() {
        let mut cx = crate::testing::headless_app();
        open_story(&mut cx, &FONT_PROBE, 0, crate::theme::ThemeChoice::T3Dark);
        let (family, rem) = DRAWN_IN.with(|drawn| drawn.borrow().clone()).expect("painted");
        assert_eq!(family.as_ref(), crate::theme::fonts::INTER);
        // What Kit's `Root` sets in the app's window (`theme::kit`'s `font.size`).
        assert_eq!(rem, crate::design::tokens::text::BODY.size());
    }
}
