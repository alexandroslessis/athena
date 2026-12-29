//! The stories of the design layer (`crate::design`): every component in every state, under
//! t3code's light and dark themes, with layout checks over each state. Each story's states and
//! size follow the t3code reference its component's module header names, so a snapshot and the
//! screenshot can be put side by side.

use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    assets::IconName, div, px,
};

use super::{Interaction, State, Story, Themes};
use crate::design::{
    Badge, Button, EmptyState, Kbd, KbdGroup, ListRow, MiddleTruncate, Panel, SectionHeader,
    ThreadRow, Toast, Tooltip, badge,
    button::{self, Size, Variant},
    list_row::Status,
    panel::Edge,
    toast::{Kind, ToastSpec},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const fn interact(name: &'static str, interaction: Interaction) -> State {
    State { name, interaction }
}

/// The five states of anything clickable, targeting the element called `button`.
const CLICKABLE: [State; 5] = [
    at_rest("normal"),
    interact("hover", Interaction::Hover("button")),
    interact("pressed", Interaction::Press("button")),
    interact("focused", Interaction::Focus("button")),
    at_rest("disabled"),
];

/// One variant of the labelled button, in the five states.
fn variant_button(variant: Variant, state: &State) -> AnyElement {
    Button::new("button", "Save changes")
        .variant(variant)
        .disabled(state.name == "disabled")
        .into_any_element()
}

macro_rules! variant_story {
    ($ident:ident, $name:literal, $title:literal, $variant:expr) => {
        /// A button variant in its five states.
        pub static $ident: Story = Story {
            name: $name,
            title: $title,
            size: (170., 60.),
            themes: Themes::T3,
            states: &CLICKABLE,
            render: |state, _, _| variant_button($variant, state),
        };
    };
}

variant_story!(
    BUTTON_DEFAULT,
    "button-default",
    "Button: default",
    Variant::Default
);
variant_story!(
    BUTTON_OUTLINE,
    "button-outline",
    "Button: outline",
    Variant::Outline
);
variant_story!(
    BUTTON_GHOST,
    "button-ghost",
    "Button: ghost",
    Variant::Ghost
);
variant_story!(
    BUTTON_GHOST_MUTED,
    "button-ghost-muted",
    "Button: ghost-muted",
    Variant::GhostMuted
);
variant_story!(
    BUTTON_DESTRUCTIVE,
    "button-destructive",
    "Button: destructive",
    Variant::Destructive
);

const SIZE_STATES: [State; 5] = [
    at_rest("micro"),
    at_rest("xs"),
    at_rest("sm"),
    at_rest("default"),
    at_rest("lg"),
];

/// The size named by a `SIZE_STATES` state.
pub(super) fn size_of(state: &State) -> Size {
    Size::ALL
        .into_iter()
        .find(|s| s.name() == state.name)
        .expect("a size state")
}

/// The labelled and the icon-only button at each size.
pub static BUTTON_SIZES: Story = Story {
    name: "button-sizes",
    title: "Button: sizes",
    size: (200., 60.),
    themes: Themes::T3,
    states: &SIZE_STATES,
    render: |state, _, _| {
        let size = size_of(state);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("button", "Button")
                    .variant(Variant::Outline)
                    .size(size),
            )
            .child(
                button::icon_button("icon", IconName::Settings, "Settings")
                    .variant(Variant::Outline)
                    .size(size),
            )
            .into_any_element()
    },
};

const ICON_STATES: [State; 5] = [
    at_rest("normal"),
    interact("hover", Interaction::Hover("button")),
    at_rest("selected"),
    interact("focused", Interaction::Focus("button")),
    at_rest("disabled"),
];

/// The ghost icon button of the sidebar and header toggles.
pub static ICON_BUTTON: Story = Story {
    name: "icon-button",
    title: "Icon button (ghost)",
    size: (80., 60.),
    themes: Themes::T3,
    states: &ICON_STATES,
    render: |state, _, _| {
        button::icon_button("button", IconName::PanelBottom, "Toggle bottom panel")
            .variant(Variant::Ghost)
            .size(Size::Sm)
            .selected(state.name == "selected")
            .disabled(state.name == "disabled")
            .into_any_element()
    },
};

/// A sidebar-coloured box around `child`.
fn on_sidebar(width: f32, child: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .id("sidebar")
        .w(px(width))
        .p(px(8.))
        .bg(cx.design_theme().palette.sidebar.hsla())
        .child(child)
        .into_any_element()
}

const ROW_STATES: [State; 3] = [
    at_rest("normal"),
    interact("hover", Interaction::Hover("row")),
    at_rest("selected"),
];

/// A one-line sidebar row.
pub static LIST_ROW: Story = Story {
    name: "list-row",
    title: "List row",
    size: (270., 76.),
    themes: Themes::T3,
    states: &ROW_STATES,
    render: |state, _, cx| {
        on_sidebar(
            240.,
            ListRow::new("row", "New thread")
                .icon(IconName::Plus)
                .meta("Ctrl+N")
                .selected(state.name == "selected"),
            cx,
        )
    },
};

const THREAD_STATES: [State; 4] = [
    at_rest("normal"),
    interact("hover", Interaction::Hover("row")),
    at_rest("selected"),
    at_rest("done"),
];

/// The three-line thread entry (`button-session-variants-selected.png`).
pub static THREAD_ROW: Story = Story {
    name: "thread-row",
    title: "Thread row",
    size: (290., 116.),
    themes: Themes::T3,
    states: &THREAD_STATES,
    render: |state, _, cx| {
        let row = ThreadRow::new("row", "engine", "ayo")
            .branch("main")
            .time("5m")
            .selected(state.name == "selected");
        let row = if state.name == "done" {
            row.status(Status::Done)
        } else {
            row
        };
        on_sidebar(254., row, cx)
    },
};

/// The status a `STATUS_STATES` state shows.
fn status_of(name: &str) -> Status {
    match name {
        "working" => Status::Working,
        "waiting" => Status::Waiting,
        "failed" => Status::Failed,
        "unread" => Status::Unread,
        _ => Status::Done,
    }
}

const STATUS_STATES: [State; 5] = [
    at_rest("working"),
    at_rest("waiting"),
    at_rest("failed"),
    at_rest("unread"),
    at_rest("done"),
];

/// A thread row in each status.
pub static THREAD_STATUS: Story = Story {
    name: "thread-row-status",
    title: "Thread row: status",
    size: (290., 116.),
    themes: Themes::T3,
    states: &STATUS_STATES,
    render: |state, _, cx| {
        let status = status_of(state.name);
        on_sidebar(
            254.,
            ThreadRow::new("row", "athena", "Fix the sidebar")
                .branch("native/p2-design")
                .status(status),
            cx,
        )
    },
};

const HEADER_STATES: [State; 3] = [
    at_rest("open"),
    at_rest("closed"),
    interact("hover", Interaction::Hover("header")),
];

/// A group heading.
pub static SECTION_HEADER: Story = Story {
    name: "section-header",
    title: "Section header",
    size: (270., 76.),
    themes: Themes::T3,
    states: &HEADER_STATES,
    render: |state, _, cx| {
        let header = SectionHeader::new("header", "Settled")
            .meta("7")
            .collapsible(state.name != "closed");
        on_sidebar(240., header, cx)
    },
};

const PANEL_STATES: [State; 3] = [at_rest("card"), at_rest("pane-left"), at_rest("pane-top")];

/// The glass card and the two edged panes.
pub static PANEL: Story = Story {
    name: "panel",
    title: "Panel",
    size: (300., 200.),
    themes: Themes::T3,
    states: &PANEL_STATES,
    render: |state, _, _| {
        let body = div()
            .id("body")
            .p(px(12.))
            .child("Open in Zed\nAdd project script".replace('\n', " · "));
        let panel = match state.name {
            "card" => Panel::card("panel").title("Details"),
            "pane-left" => Panel::pane("panel", Edge::Left).title("Changes"),
            _ => Panel::pane("panel", Edge::Top).title("Output"),
        };
        div()
            .w(px(260.))
            .h(px(140.))
            .flex()
            .child(div().w(px(260.)).child(panel.child(body)))
            .into_any_element()
    },
};

const BADGE_STATES: [State; 7] = [
    at_rest("default"),
    at_rest("secondary"),
    at_rest("outline"),
    at_rest("info"),
    at_rest("success"),
    at_rest("warning"),
    at_rest("error"),
];

/// Each badge variant at the three sizes.
pub static BADGE: Story = Story {
    name: "badge",
    title: "Badge",
    size: (110., 120.),
    themes: Themes::T3,
    states: &BADGE_STATES,
    render: |state, _, _| {
        let variant = badge::Variant::ALL
            .into_iter()
            .find(|v| v.name() == state.name)
            .expect("a badge variant");
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .child(
                Badge::new("sm", state.name)
                    .variant(variant)
                    .size(badge::Size::Sm),
            )
            .child(Badge::new("md", state.name).variant(variant))
            .child(
                Badge::new("lg", state.name)
                    .variant(variant)
                    .size(badge::Size::Lg),
            )
            .into_any_element()
    },
};

const KBD_STATES: [State; 3] = [at_rest("key"), at_rest("chord"), at_rest("outline")];

/// A key and a chord.
pub static KBD: Story = Story {
    name: "kbd",
    title: "Kbd",
    size: (180., 50.),
    themes: Themes::T3,
    states: &KBD_STATES,
    render: |state, _, _| match state.name {
        "key" => Kbd::new("K").into_any_element(),
        "chord" => KbdGroup::new("Ctrl+Shift+P").into_any_element(),
        _ => KbdGroup::new("Ctrl+K").outline().into_any_element(),
    },
};

const TOOLTIP_STATES: [State; 2] = [at_rest("text"), at_rest("shortcut")];

/// The tooltip bubble.
pub static TOOLTIP: Story = Story {
    name: "tooltip",
    title: "Tooltip",
    size: (300., 50.),
    themes: Themes::T3,
    states: &TOOLTIP_STATES,
    render: |state, _, _| match state.name {
        "text" => Tooltip::new("Toggle sidebar").into_any_element(),
        _ => Tooltip::new("Toggle right panel")
            .shortcut("Ctrl+Alt+B")
            .into_any_element(),
    },
};

const TOAST_STATES: [State; 7] = [
    at_rest("info"),
    at_rest("success"),
    at_rest("warning"),
    at_rest("error"),
    at_rest("loading"),
    at_rest("action"),
    // CP12.13: what was taken, with its "Undo".
    at_rest("undo"),
];

/// The spec each toast state shows.
pub(super) fn toast_spec(state: &State) -> ToastSpec {
    match state.name {
        "info" => ToastSpec::new(Kind::Info, "Copied the thread").description("As Markdown."),
        "success" => ToastSpec::new(Kind::Success, "Review finished")
            .description("2 memory notes and 1 skill were saved."),
        "warning" => ToastSpec::new(Kind::Warning, "The endpoint is slow")
            .description("The last request took 41 s."),
        "error" => ToastSpec::new(Kind::Error, "The turn failed")
            .description("Connection refused (127.0.0.1:11434)."),
        "loading" => ToastSpec::new(Kind::Loading, "Exporting threads"),
        "undo" => crate::model::undo_toast("Thread archived", "Port the command palette"),
        _ => ToastSpec::new(Kind::Info, "A queued prompt could not start")
            .description("Another turn is running.")
            .action("Open thread"),
    }
}

/// A toast of each kind.
pub static TOAST: Story = Story {
    name: "toast",
    title: "Toast",
    size: (400., 130.),
    themes: Themes::T3,
    states: &TOAST_STATES,
    render: |state, _, _| Toast::new("toast", &toast_spec(state)).into_any_element(),
};

const EMPTY_STATES: [State; 3] = [at_rest("compact"), at_rest("default"), at_rest("hero")];

/// The empty-state screen at its three sizes.
pub static EMPTY_STATE: Story = Story {
    name: "empty-state",
    title: "Empty state",
    size: (460., 300.),
    themes: Themes::T3,
    states: &EMPTY_STATES,
    render: |state, _, _| {
        let size = match state.name {
            "compact" => crate::design::empty_state::Size::Compact,
            "default" => crate::design::empty_state::Size::Default,
            _ => crate::design::empty_state::Size::Hero,
        };
        div()
            .id("frame")
            .w(px(420.))
            .h(px(260.))
            .flex()
            .probe()
            .child(
                EmptyState::new("empty", "No thread open")
                    .icon(IconName::MessageSquare)
                    .description("Pick a thread in the sidebar or start a new one.")
                    .size(size)
                    .child(Button::new("new", "New thread"))
                    .child(Button::new("add", "Add project").variant(Variant::Outline)),
            )
            .into_any_element()
    },
};

const TRUNCATE_STATES: [State; 2] = [at_rest("fits"), at_rest("cut")];

/// The path that fits and the one that is cut in the middle.
pub static MIDDLE_TRUNCATE: Story = Story {
    name: "middle-truncate",
    title: "Middle truncate",
    size: (260., 50.),
    themes: Themes::T3,
    states: &TRUNCATE_STATES,
    render: |state, _, _| {
        let value = if state.name == "fits" {
            "src/lib.rs"
        } else {
            "crates/native/src/design/middle_truncate.rs"
        };
        div()
            .id("box")
            .w(px(200.))
            .text_size(px(13.))
            .child(MiddleTruncate::new("path", value))
            .probe()
            .into_any_element()
    },
};

#[cfg(test)]
mod tests {
    use gpui_kit::component::ActiveTheme as _;

    use super::*;
    use crate::design::{
        Palette, badge::colors as badge_colors, button::variant_colors, list_row::row_fill,
        tokens::Color,
    };
    use crate::gallery::open_story;
    use crate::testing::{Checks, Layout, headless_app, layout};
    use crate::theme::ThemeChoice;

    const T3: [ThemeChoice; 2] = [ThemeChoice::T3Light, ThemeChoice::T3Dark];

    fn palette_of(theme: ThemeChoice) -> Palette {
        if theme.is_dark() {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    /// Runs `check` over every state of `story` under both t3code themes.
    fn each_state(
        story: &'static Story,
        mut check: impl FnMut(&State, &Layout, &mut Checks, ThemeChoice, &Palette),
    ) {
        let mut cx = headless_app();
        for theme in T3 {
            for (ix, state) in story.states.iter().enumerate() {
                let window = open_story(&mut cx, story, ix, theme);
                let layout = layout(&mut cx, window);
                let mut checks = layout.check();
                checks.no_overflow("story");
                check(state, &layout, &mut checks, theme, &palette_of(theme));
                if !checks.failures().is_empty() {
                    eprintln!("{} / {} / {}:", story.name, theme.label(), state.name);
                }
                checks.assert();
            }
        }
    }

    fn color(c: Color) -> gpui_kit::Hsla {
        c.hsla()
    }

    #[core::prelude::v1::test]
    fn every_design_story_is_registered_and_fits_its_window() {
        let names: Vec<_> = crate::gallery::all().iter().map(|s| s.name).collect();
        let own: Vec<_> = crate::gallery::all()
            .iter()
            .filter(|s| s.themes != Themes::Kit)
            .collect();
        assert!(
            own.len() >= 18,
            "the design stories are registered: {}",
            own.len()
        );
        for story in own {
            assert!(
                names.contains(&story.name),
                "{} is not registered",
                story.name
            );
            // Names are the snapshot file stems: kebab-case, unique.
            assert_eq!(names.iter().filter(|n| **n == story.name).count(), 1);
            assert!(
                story
                    .name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '-')
            );
            each_state(story, |_, _, _, _, _| {});
        }
    }

    #[core::prelude::v1::test]
    fn buttons_in_all_variants_and_states_paint_their_tokens() {
        let variants = [
            (&BUTTON_DEFAULT, Variant::Default),
            (&BUTTON_OUTLINE, Variant::Outline),
            (&BUTTON_GHOST, Variant::Ghost),
            (&BUTTON_GHOST_MUTED, Variant::GhostMuted),
            (&BUTTON_DESTRUCTIVE, Variant::Destructive),
        ];
        for (story, variant) in variants {
            let mut heights = Vec::new();
            each_state(story, |state, layout, check, theme, palette| {
                let colors = variant_colors(variant, palette, theme.is_dark());
                check
                    .inside("button/label", "button")
                    .no_overflow("button")
                    .width_within("button", 60., 170.);
                match state.name {
                    "normal" => {
                        check
                            .background("button", color(colors.background))
                            .text_color("label", color(colors.foreground))
                            .state("button", Some(false), Some(false), Some(false));
                    }
                    "hover" => {
                        check
                            .background("button", color(colors.hover_background))
                            .text_color("label", color(colors.hover_foreground))
                            .state("button", Some(true), Some(false), Some(false));
                    }
                    // Held down: a step past the hover (CP8.6, [18]).
                    "pressed" => {
                        let held = crate::design::button::held_fill(
                            variant,
                            colors.hover_background,
                            colors.hover_foreground,
                            palette,
                        );
                        check
                            .background("button", color(held))
                            .state("button", Some(true), None, Some(false));
                    }
                    "focused" => {
                        check.state("button", Some(false), Some(true), Some(false));
                    }
                    "disabled" => {
                        check.state("button", None, None, Some(true));
                    }
                    other => panic!("unexpected state {other}"),
                }
                heights.push(layout.bounds("button").size.height.as_f32());
            });
            // t3code's default size is 32 px high in every variant and every state.
            assert!(
                heights.iter().all(|h| *h == 32.),
                "{}: {heights:?}",
                story.name
            );
        }
    }

    #[core::prelude::v1::test]
    fn button_sizes_are_t3codes_scale_and_icon_buttons_are_square() {
        each_state(&BUTTON_SIZES, |state, layout, check, _, _| {
            let size = size_of(state);
            check
                .same_row("button", "icon")
                .inside("button/label", "button")
                .no_overflow("button")
                .no_overflow("icon");
            let (button, icon) = (layout.bounds("button"), layout.bounds("icon"));
            assert_eq!(button.size.height, size.height(), "{} height", state.name);
            assert_eq!(icon.size.height, size.height());
            assert_eq!(
                icon.size.width,
                size.height(),
                "{} icon button is square",
                state.name
            );
        });
    }

    #[core::prelude::v1::test]
    fn the_ghost_icon_button_hovers_with_the_accent_and_is_chosen_more_strongly() {
        each_state(&ICON_BUTTON, |state, layout, check, _, palette| {
            check.no_overflow("button");
            let bounds = layout.bounds("button");
            assert_eq!(
                (bounds.size.width.as_f32(), bounds.size.height.as_f32()),
                (28., 28.)
            );
            match state.name {
                "normal" | "focused" => {
                    check.background("button", color(Color::rgba(0)));
                }
                "hover" => {
                    check.background("button", color(palette.accent));
                }
                "selected" => {
                    check.background("button", color(palette.chosen));
                }
                "disabled" => {
                    check.state("button", None, None, Some(true));
                }
                other => panic!("unexpected state {other}"),
            }
        });
    }

    #[core::prelude::v1::test]
    fn a_list_row_is_one_28px_line_with_the_sidebars_tints() {
        each_state(&LIST_ROW, |state, layout, check, _, palette| {
            check
                .inside("label", "row")
                .inside("meta", "row")
                .same_row("label", "meta")
                .same_height(&["row"]);
            assert_eq!(layout.bounds("row").size.height.as_f32(), 28.);
            let want = row_fill(palette, state.name == "selected", state.name == "hover");
            match want {
                Some(fill) => {
                    check.background("row", color(fill));
                }
                None => {
                    check.background("row", color(Color::rgba(0)));
                }
            }
            // The meta sits at the right edge, the label takes the rest.
            let (row, meta) = (layout.bounds("row"), layout.bounds("meta"));
            assert!(
                (row.right() - meta.right()).as_f32() <= 8.5,
                "meta is at the right"
            );
        });
    }

    /// CP11.11: the skill chips of the composer, of a sent message, and the text a chip opens.
    #[core::prelude::v1::test]
    fn the_skill_stories_show_their_chips_and_the_skills_text() {
        let named = |layout: &Layout, prefix: &str| -> Vec<String> {
            let dump = layout.dump();
            let names = dump.entries.iter().filter_map(|e| e.path.last());
            names.filter(|n| n.starts_with(prefix)).cloned().collect()
        };
        let count = |layout: &Layout, prefix: &str| named(layout, prefix).len();
        each_state(&crate::gallery::composer::COMPOSER_SKILLS, |state, layout, check, _, _| {
            check.inside("composer", "composer-frame");
            let chips = named(layout, "mention-chip:");
            match state.name {
                "skill-menu" => {
                    // Skills only: no built-in command in the middle of a message.
                    assert_eq!(count(layout, "suggest-item:"), 3);
                    assert!(chips.is_empty());
                    check.inside("composer-suggest", "composer-frame");
                }
                "skill-hint" => {
                    assert_eq!(chips, ["mention-chip:0"]);
                    check
                        .inside("composer-hint", "composer")
                        .same_row("mention-chip:0", "composer-hint");
                }
                "skill-queued" => assert_eq!(count(layout, "sent-skill"), 1),
                _ => {
                    assert_eq!(chips.len(), 3, "{}", state.name);
                    for chip in &chips {
                        check.inside(chip, "composer");
                    }
                }
            }
        });
        each_state(&crate::gallery::thread::THREAD_SKILLS, |_, layout, _, _, _| {
            assert_eq!(count(layout, "sent-skill"), 3);
        });
        // CP11.12: the two lines (the message's two names, the one the agent read), the work
        // log's card under its line, and the details card's row and list.
        each_state(&crate::gallery::thread::THREAD_LOADED, |_, layout, check, _, _| {
            assert_eq!(count(layout, "loaded-skill:"), 3);
            assert_eq!(count(layout, "entry-head:"), 1);
            for name in named(layout, "loaded-icon:") {
                check.inside(&name, "thread-frame");
            }
        });
        each_state(
            &crate::gallery::details::THREAD_DETAILS_SKILLS,
            |state, layout, check, _, _| {
                let open = state.name == "skills-open";
                assert_eq!(count(layout, "details-skill:"), if open { 4 } else { 0 });
                check
                    .inside("details-skills", "thread-details")
                    .inside("details-skills-chevron", "thread-details")
                    .apart("details-skills-label", "details-skills-count")
                    .same_row("details-skills-count", "details-skills-chevron");
                if open {
                    check
                        .inside("details-skills-menu", "details-frame")
                        .inside("details-skills-list", "details-skills-menu")
                        .inside("details-skill-name:3", "details-skill:3");
                }
            },
        );
        // CP12.4: two run (one waits), three have ended; the row says what matters most.
        each_state(
            &crate::gallery::details::THREAD_DETAILS_SUBAGENTS,
            |state, layout, check, _, _| {
                let open = state.name == "subagents-open";
                assert_eq!(count(layout, "details-subagent:"), if open { 5 } else { 0 });
                check
                    .inside("details-subagents", "thread-details")
                    .inside("details-subagents-chevron", "thread-details")
                    .apart("details-subagents-label", "details-subagents-count")
                    .same_row("details-subagents-count", "details-subagents-chevron");
                let said = layout.get("details-subagents-count").unwrap();
                let ended = state.name == "subagents-ended";
                let wanted = if ended { "3" } else { "1 waiting for you" };
                assert_eq!(said.text.as_deref(), Some(wanted));
                if open {
                    check
                        .inside("details-subagents-menu", "details-frame")
                        .inside("details-subagents-list", "details-subagents-menu")
                        .inside("details-subagents-panel", "details-subagents-menu")
                        .apart("details-subagents-list", "details-subagents-panel");
                }
            },
        );
        each_state(&crate::gallery::panel_files::PANEL_SKILL, |state, layout, check, _, _| {
            let own = state.name == "skill-own";
            assert_eq!(layout.get("file-skill-settings").is_ok(), own);
            assert_eq!(layout.get("file-refused").is_ok(), state.name == "skill-gone");
            check.no_overflow("file-header");
        });
    }

    /// CP11.17: the editor is where the message was, with the focus colour's border only while it
    /// has the keyboard, and only the rows after it are dimmed.
    #[core::prelude::v1::test]
    fn the_edit_states_show_the_editor_in_the_messages_place() {
        each_state(
            &crate::gallery::thread::THREAD_EDIT,
            |state, layout, check, _, palette| {
                let card = layout.get("message-edit");
                let border = card
                    .unwrap_or_else(|e| panic!("{}: {e}", state.name))
                    .border;
                let expected = match state.name {
                    "unfocused" => palette.muted_foreground,
                    _ => palette.ring,
                };
                assert_eq!(border, Some(expected.hsla().into()), "{}", state.name);
                check
                    .inside("message-edit", "thread-frame");
                // The question has buttons of its own.
                match state.name {
                    "question" => assert!(layout.get("message-edit-actions").is_err()),
                    _ => {
                        check.inside("message-edit-actions", "message-edit");
                    }
                }
                let card = layout.bounds("message-edit");
                let dimmed: Vec<_> = layout
                    .dump()
                    .entries
                    .iter()
                    .filter(|e| e.path.last().is_some_and(|n| n.starts_with("dimmed:")))
                    .collect();
                assert_eq!(dimmed.len(), 3, "{}", state.name);
                assert!(dimmed.iter().all(|e| e.bounds.top() >= card.bottom()));
                match state.name {
                    "attachments" => {
                        check
                            .inside("attachment-tiles", "message-edit")
                            .inside("attachment-files", "message-edit");
                    }
                    "question" => {
                        check
                            .inside("message-edit-ask", "message-edit")
                            .inside("message-edit-ask-text", "message-edit-ask")
                            .same_row("message-edit-anyway", "message-edit-keep");
                    }
                    "menu" => {
                        check.inside("composer-suggest", "thread-frame");
                    }
                    _ => {}
                }
                // The menu reaches past the card on purpose.
                if state.name != "menu" {
                    check.no_overflow("message-edit");
                }
            },
        );
    }

    /// CP11.13: a queued prompt is two lines and an ellipsis until opened; every one that may
    /// go in early has its Steer switch.
    #[core::prelude::v1::test]
    fn the_queue_states_cut_at_two_lines_and_show_the_steer_switch() {
        each_state(&crate::gallery::composer::COMPOSER_QUEUE, |state, layout, check, _, _| {
            check.inside("composer-queue", "composer-area");
            let height = |name: &str| layout.bounds(name).size.height.as_f32();
            match state.name {
                "queued-long" => {
                    assert!(layout.get("queued-more-1").is_ok());
                    assert!(layout.get("queued-more-0").is_err());
                    assert!(height("queued-text-box-1") < height("queued-text-box-0") * 2.4);
                    assert!(layout.get("queue-waits").is_err(), "a turn runs");
                }
                "queued-open" => {
                    assert!(layout.get("queued-more-1").is_err());
                    assert!(height("queued-text-box-1") > height("queued-text-box-0") * 6.);
                }
                "queued-steer" => {
                    assert!(layout.get("queued-steer-0").is_ok());
                    assert!(layout.get("queued-steer-1").is_ok());
                    // A list of two and "Show all": a queue of three shows all three.
                    assert!(layout.get("queued-steer-2").is_err(), "a /review has no switch");
                    assert!(layout.get("queued-more-1").is_ok());
                    check
                        .same_row("queued-steer-0", "queued-send-0")
                        // Under its message, not beside it (flaw 49).
                        .apart("queued-send-2", "queued-text-2")
                        .no_overflow("queued-steer-0/label");
                }
                "queued-waits" => {
                    check.inside("queue-waits", "composer-queue");
                    let (line, first) = (layout.bounds("queue-waits"), layout.bounds("queued-0"));
                    assert!(line.bottom() <= first.top());
                    assert!((line.right() - first.right()).abs() < gpui_kit::px(1.));
                }
                other => panic!("unexpected state {other}"),
            }
        });
    }

    /// CP11.10's story holds what it says: every kind of row, the first and the last both in view.
    #[core::prelude::v1::test]
    fn the_left_edge_story_shows_every_kind_of_row() {
        each_state(&crate::gallery::thread::THREAD_EDGE, |state, layout, check, _, palette| {
            let first = |prefix: &str| {
                layout
                    .dump()
                    .entries
                    .iter()
                    .find_map(|e| e.path.last().filter(|n| n.starts_with(prefix)).cloned())
                    .unwrap_or_else(|| panic!("{}: no {prefix}", state.name))
            };
            for prefix in [
                "user:",
                "reasoning-icon:",
                "assistant-body:",
                "entry-icon:",
                "taint-count:",
                "changed-files:",
                "notice-text:",
                "notice-icon:",
                "command-note:",
            ] {
                first(prefix);
            }
            check
                .inside(&first("user-bubble:"), "thread-frame")
                .inside(&first("command-note:"), "thread-frame");
            if state.name == "hover" {
                let head = crate::gallery::thread::EDGE_HOVERED;
                check.background(head, color(palette.accent));
            }
        });
    }

    /// The names of a story's probed elements that start with `prefix`.
    fn named(layout: &crate::testing::Layout, prefix: &str) -> Vec<String> {
        let names = layout.dump().entries.iter().filter_map(|e| e.path.last());
        names.filter(|name| name.starts_with(prefix)).cloned().collect()
    }

    /// CP12.1: a line for each subagent on the lane's edge, all as tall, their parts apart and
    /// their marks under each other; what follows a title is in the colour of what it says.
    #[core::prelude::v1::test]
    fn the_subagents_story_has_a_line_for_each_with_its_state() {
        let stories = [
            &crate::gallery::thread::THREAD_SUBAGENTS,
            &crate::gallery::thread::THREAD_SUBAGENTS_WAITING,
        ];
        for story in stories {
            each_state(story, |state, layout, check, _, palette| {
                let lines = named(layout, "subtask:");
                assert_eq!(lines.len(), if state.name == "ended" { 4 } else { 3 }, "{}", state.name);
                let at = |name: &str| layout.bounds(name);
                let first = |part: &str| at(&lines[0].replace("subtask", part));
                for line in &lines {
                    let part = |name: &str| line.replace("subtask", name);
                    check
                        .inside(&part("subtask-title"), line)
                        .inside(&part("subtask-facts"), line)
                        .same_row(&part("subtask-title"), &part("subtask-facts"))
                        .apart(&part("subtask-title"), &part("subtask-facts"))
                        .width_within(&part("subtask-icon"), 16., 16.)
                        .width_within(&part("subtask-state"), 16., 16.);
                    if layout.get(&part("subtask-preview")).is_ok() {
                        check
                            .same_row(&part("subtask-title"), &part("subtask-preview"))
                            .apart(&part("subtask-title"), &part("subtask-preview"))
                            .apart(&part("subtask-preview"), &part("subtask-facts"));
                    }
                    assert_eq!(at(line).size.height, gpui_kit::px(24.), "{line}");
                    assert_eq!(at(line).left(), at(&lines[0]).left(), "{line}");
                    let state = at(&part("subtask-state"));
                    assert_eq!(state.left(), first("subtask-state").left(), "{line}");
                }
                let preview = |line: usize| lines[line].replace("subtask", "subtask-preview");
                match state.name {
                    "waiting" => {
                        for line in [1, 2] {
                            check.text_color(&preview(line), color(palette.warning_foreground));
                        }
                    }
                    "ended" => {
                        check.text_color(&preview(1), color(palette.destructive_foreground));
                    }
                    "hover" => {
                        let line = crate::gallery::thread::SUBAGENT_HOVERED;
                        check.background(line, color(palette.accent));
                    }
                    _ => {}
                }
            });
        }
    }

    /// CP12.1: the Subagents tab, the list and one subagent, also at the panel's narrowest: every
    /// part inside its own and off its neighbours.
    #[core::prelude::v1::test]
    fn the_subagents_tab_keeps_its_parts_apart_at_every_width() {
        use crate::gallery::panel_subagents as stories;
        for story in [
            &stories::PANEL_SUBAGENTS,
            &stories::PANEL_SUBAGENT,
            &stories::PANEL_SUBAGENTS_NARROW,
        ] {
            each_state(story, |state, layout, check, _, _| {
                check
                    .inside("panel-tab-subagents", "panel-tabs")
                    .apart("panel-tab-files", "panel-tab-subagents");
                let rows = named(layout, "subagent-row:");
                for row in &rows {
                    let part = |name: &str| row.replace("subagent-row", name);
                    check
                        .inside(row, "subagents-rows")
                        .inside(&part("subagent-row-title"), row)
                        .inside(&part("subagent-row-state"), row)
                        .same_row(&part("subagent-row-title"), &part("subagent-row-state"))
                        .apart(&part("subagent-row-avatar"), &part("subagent-row-title"))
                        .apart(&part("subagent-row-title"), &part("subagent-row-state"));
                    assert_eq!(layout.bounds(row).size.height, layout.bounds(&rows[0]).size.height);
                }
                if !rows.is_empty() {
                    check.inside("subagents-counts", "panel-frame").apart("subagents-rows", "subagents-counts");
                    return;
                }
                assert_eq!(layout.bounds("subagent-header").size.height, gpui_kit::px(36.));
                check
                    .inside("subagent-title", "subagent-header")
                    .inside("subagent-state", "subagent-header")
                    .same_row("subagent-back", "subagent-title")
                    .apart("subagent-avatar", "subagent-title")
                    .apart("subagent-title", "subagent-state")
                    .apart("subagent-header", "subagent-area")
                    .inside("subagent-area", "panel-frame");
                // CP12.3: one that has ended is written to like one that runs, except those nothing
                // was kept of.
                let done = ["done", "failed", "stopped", "sent", "refused"].contains(&state.name);
                let closed = ["earlier", "old"].contains(&state.name);
                let runs = !done && !closed;
                assert_eq!(layout.get("subagent-stop").is_ok(), runs, "{}", state.name);
                assert_eq!(layout.get("subagent-composer").is_ok(), !closed, "{}", state.name);
                assert_eq!(layout.get("subagent-bar").is_ok(), closed, "{}", state.name);
                if runs {
                    check
                        .inside("subagent-stop", "subagent-header")
                        .apart("subagent-state", "subagent-stop");
                }
                if !closed {
                    check
                        .apart("subagent-area", "subagent-composer-area")
                        .inside("subagent-composer-area", "panel-frame")
                        .inside("subagent-input", "subagent-composer")
                        .inside("subagent-composer-footer", "subagent-composer")
                        .inside("subagent-runs-on", "subagent-composer-footer");
                } else {
                    // As wide as the composer, and level with the timeline's text.
                    let (bar, area) = (layout.bounds("subagent-bar"), layout.bounds("subagent-area"));
                    assert_eq!(bar.left(), area.left() + gpui_kit::px(12.));
                    assert_eq!(bar.right(), area.right() - gpui_kit::px(12.));
                    check
                        .inside("subagent-bar-status", "subagent-bar")
                        .inside("subagent-bar-why", "subagent-bar")
                        .apart("subagent-bar-status", "subagent-bar-why")
                        .inside("subagent-bar", "panel-frame");
                }
                if state.name == "refused" {
                    check
                        .inside("subagent-refused", "subagent-composer-area")
                        .apart("subagent-refused", "subagent-composer");
                    let (why, card) =
                        (layout.bounds("subagent-refused"), layout.bounds("subagent-composer"));
                    assert_eq!((why.left(), why.right()), (card.left(), card.right()));
                }
                // The task as wide as a message, folded or not.
                if state.name == "task" {
                    let (task, area) = (layout.bounds("subagent-task"), layout.bounds("subagent-area"));
                    let lane = area.size.width - gpui_kit::px(24.);
                    assert!((task.size.width - lane * 0.85).abs() < gpui_kit::px(1.), "{task:?}");
                    check.inside("subagent-task", "subagent-area");
                }
                if ["message", "sent"].contains(&state.name) {
                    check.inside("subagent-sent:0", "subagent-area");
                }
                if ["asking", "redirect", "question", "edit"].contains(&state.name) {
                    check.inside("ask-panel", "subagent-composer-area");
                }
            });
        }
    }

    /// Under Details a subagent's time and Stop stand over a command's, whether or not the command
    /// has a card to go to.
    fn one_column_of_stops(layout: &Layout) {
        for part in ["time", "stop"] {
            let right = |of: &str| layout.bounds(&format!("now-{of}-{part}:0")).right().as_f32();
            let (agent, command) = (right("agent"), right("command"));
            assert!((agent - command).abs() < 0.5, "{part}: {agent} {command}");
        }
    }

    /// CP12.12: what each state of `thread-readable` and of the to-do list's row is about is
    /// there and inside the thread.
    #[core::prelude::v1::test]
    fn the_easier_to_read_stories_show_what_they_are_about() {
        each_state(&crate::gallery::thread::THREAD_READABLE, |state, layout, check, _, _| {
            let shown = |name: &str| {
                layout
                    .dump()
                    .entries
                    .iter()
                    .any(|e| e.path.last().is_some_and(|n| n.starts_with(name)))
            };
            match state.name {
                "code" => {
                    assert!(shown("fold-code") && shown("wrap-code"));
                    check.inside("fold-code", "thread-frame");
                }
                "output" => assert!(shown("fold-button:") && shown("output:")),
                "todo" => assert!(shown("todo-step:") && shown("activity-step")),
                "failed" => {
                    assert!(shown("failure-providers:") && shown("failure-retry:"));
                    assert!(!shown("failure-raw:"));
                }
                _ => assert!(shown("failure-raw:") && shown("failure-copy:")),
            }
        });
        each_state(
            &crate::gallery::details::THREAD_DETAILS_TODOS,
            |state, layout, check, _, _| {
                check.inside("details-todos", "thread-details");
                if state.name == "todos-open" {
                    check.inside("details-todos-list", "details-todos-menu");
                    for n in 0..4 {
                        check.apart(&format!("details-todo:{n}"), &format!("details-todo:{}", n + 1));
                    }
                }
                let count = layout.get("details-todos-count").expect("the row");
                // The cancelled step is not counted.
                assert_eq!(count.text.as_deref(), Some("1 of 4"));
            },
        );
    }

    /// CP12.4: the line at the end of the conversation in each of its states, both themes: its
    /// parts apart and inside the thread, its details inside the list, and the sidebar's lane kept.
    #[core::prelude::v1::test]
    fn the_background_line_fits_in_each_state() {
        each_state(&crate::gallery::thread::THREAD_NOW, |state, layout, check, _, _| {
            // CP12.5: what waits for the next message has its own line, whole, on the same edge.
            let rest = match state.name {
                "will-wait" => Some("The results will wait for your next message"),
                "results-wait" => Some("3 results wait for your next message"),
                "narrow-waits" => Some("1 result waits for your next message"),
                _ => None,
            };
            let said = layout.get("now-rest-title").ok().and_then(|e| e.text.as_deref());
            assert_eq!(said, rest, "{}", state.name);
            if rest.is_some() {
                check.inside("now-rest", "now-lane").inside("now-rest-title", "now-rest");
            }
            if state.name == "results-wait" {
                assert!(layout.get("now-line").is_err());
                return;
            }
            if rest.is_some() {
                let (work, rest) = (layout.bounds("now-line"), layout.bounds("now-rest"));
                assert!(work.bottom() <= rest.top() + px(0.5), "{work:?} {rest:?}");
                assert_eq!(layout.bounds("now-icon").left(), layout.bounds("now-rest-icon").left());
            }
            check
                .inside("now-line", "now-lane")
                .same_row("now-title", "now-details")
                .apart("now-title", "now-details")
                .apart("now-details", "now-stop")
                .inside("now-stop", "now-line");
            let approval = state.name.ends_with("approval");
            assert_eq!(layout.get("now-attention").is_ok(), approval, "{}", state.name);
            if approval {
                check
                    .inside("now-attention", "now-lane")
                    .inside("now-attention-open", "now-attention")
                    .apart("now-attention-title", "now-attention-open");
            }
            let open = matches!(state.name, "details" | "eight" | "narrow");
            assert_eq!(layout.get("now-list").is_ok(), open, "{}", state.name);
            if open {
                check
                    .inside("now-agent:0", "now-list")
                    .same_row("now-agent-title:0", "now-agent-stop:0")
                    .apart("now-agent-state:0", "now-agent-time:0")
                    .apart("now-agent-time:0", "now-agent-stop:0");
                one_column_of_stops(layout);
            }
            if state.name == "stopping" {
                assert_eq!(layout.get("now-stop").unwrap().text.as_deref(), Some("Stopping..."));
            }
        });
    }

    /// CP12.4: a row with running subagents keeps the count clear of its title and its status.
    #[core::prelude::v1::test]
    fn the_sidebar_rows_keep_their_subagent_count_clear() {
        each_state(&crate::gallery::sidebar::SIDEBAR, |state, layout, check, _, _| {
            let counts: &[(&str, &str)] = match state.name {
                "subagents" => &[("t1", "1"), ("t2", "12"), ("t3", "2"), ("t4", "3")],
                "awaits" => &[("t1", "1"), ("t3", "12"), ("t4", "2"), ("t5", "1")],
                _ => return,
            };
            for (id, count) in counts {
                if state.name == "awaits" {
                    let word = layout.get(&format!("status-word-{id}")).unwrap();
                    let says = if *id == "t5" { "Failed" } else { "Waiting" };
                    assert_eq!(word.text.as_deref(), Some(says), "{id}");
                }
                let row = layout.get(&format!("subagents-{id}")).unwrap();
                assert_eq!(row.text.as_deref(), Some(*count), "{id}");
                check
                    .inside(&format!("subagents-{id}"), &format!("thread-{id}"))
                    .apart(&format!("title-{id}"), &format!("subagents-{id}"))
                    .apart(&format!("subagents-{id}"), &format!("slot-{id}"));
            }
        });
    }

    /// CP11.25: the lines that say the agent was told start on the lane's edge, whole on one line; a
    /// background subagent's line goes on with the turn over, and the line under it lists it.
    #[core::prelude::v1::test]
    fn the_told_story_has_a_line_for_each_job_and_a_subagent_that_runs_on() {
        each_state(&crate::gallery::thread::THREAD_TOLD, |state, layout, check, _, _| {
            let named = |prefix: &str| -> Vec<String> {
                let entries = layout.dump().entries.iter();
                entries
                    .filter_map(|e| e.path.last().filter(|n| n.starts_with(prefix)).cloned())
                    .collect()
            };
            let (lines, retries) = (named("job-line:"), named("retry:"));
            if state.name == "running" {
                assert_eq!((lines.len(), named("subtask:").len()), (0, 2));
                assert_eq!((named("now-agent:").len(), named("now-command-block:").len()), (1, 1));
                check
                    .inside("now-agent:0", "now-list")
                    .inside("now-command-block:0", "now-list")
                    .apart("now-agent:0", "now-command-block:0")
                    .apart("now-command:0", "now-command-show:0")
                    .same_row("now-command-show:0", "now-command-time:0")
                    .apart("now-command-show:0", "now-command-time:0");
                one_column_of_stops(layout);
                return;
            }
            assert_eq!((lines.len(), named("branch:").len(), retries.len()), (5, 3, 2));
            for (i, line) in lines.iter().enumerate() {
                let part = |name: &str| line.replace("job-line", name);
                // A command (the last three) is in the smaller code font: moved down onto the
                // baseline of the words (by 2 px with the real fonts, 0.5 with the tests' stand-in).
                let centre = |name| layout.bounds(&part(name)).center().y.as_f32();
                let down = centre("job-name") - centre("job-words");
                let wanted = if i < 2 { -0.1..0.1 } else { 0.3..3.0 };
                assert!(wanted.contains(&down), "{line}: {down}");
                check
                    .inside(&part("job-name"), line)
                    .same_row(&part("job-icon"), &part("job-words"))
                    .apart(&part("job-words"), &part("job-name"))
                    .width_within(&part("job-icon"), 16., 16.);
                let left = layout.bounds(line).left() - layout.bounds(&lines[0]).left();
                assert!(left.as_f32().abs() < 0.5, "{line}");
            }
        });
    }

    /// CP12.8: a stopped turn keeps its Retry in sight, the others' actions come on hover, and a
    /// thread that takes long to read says so.
    #[core::prelude::v1::test]
    fn the_turn_story_keeps_retry_for_the_stopped_turn() {
        each_state(&crate::gallery::thread::THREAD_TURN, |state, _, check, _, _| {
            if state.name == "loading" {
                check.inside("thread-loading-text", "thread-frame");
                return;
            }
            // The stopped turn's Retry stands before the actions that wait for the pointer; the
            // other turn's is one of them.
            check
                .inside("retry:3", "footer-hidden:3")
                .apart("retry:6", "footer-hidden:6")
                .inside("copy-message:2", "footer-hidden:3")
                .inside("retry:6", "thread-frame");
        });
    }

    /// CP12.8: with no room beside the text the details card lies over the conversation.
    #[core::prelude::v1::test]
    fn the_details_card_opens_over_a_narrow_window() {
        each_state(&crate::gallery::frame::DETAILS_OVER, |_, _, check, _, _| {
            check.inside("details-box", "over-frame");
        });
    }

    /// CP11.14: the row of a failed request that is tried again: its error, however long, wraps
    /// beside the buttons, all on the row's edge.
    #[core::prelude::v1::test]
    fn the_retry_story_wraps_the_error_beside_its_buttons() {
        each_state(&crate::gallery::thread::THREAD_RETRY, |state, layout, check, _, palette| {
            if state.name == "subagent" {
                let lines = layout
                    .dump()
                    .entries
                    .iter()
                    .filter(|e| e.path.last().is_some_and(|n| n.starts_with("subtask-preview:")))
                    .filter(|e| e.text.as_ref().is_some_and(|t| t.starts_with("Server error (503")))
                    .count();
                assert_eq!(lines, 1, "the first of the two tasks");
                assert!(layout.get("request-retry").is_err());
                return;
            }
            let trying = state.name == "trying";
            assert_eq!(layout.get("request-retry-now").is_ok(), !trying);
            assert!(layout.get("activity").is_err(), "the row stands in the dots' place");
            check
                .inside("request-retry", "thread-frame")
                .inside("request-retry-stop", "request-retry")
                .text_color("request-retry-progress", color(palette.muted_foreground));
            // The reason wraps instead of being cut, clear of the buttons.
            let error = layout.bounds("request-retry-error");
            check.no_overflow("request-retry");
            assert!(error.right() <= layout.bounds("request-retry-stop").left(), "{}", state.name);
        });
    }

    #[core::prelude::v1::test]
    fn a_thread_row_stacks_project_title_and_branch() {
        for story in [&THREAD_ROW, &THREAD_STATUS] {
            each_state(story, |state, layout, check, _, palette| {
                check
                    .inside("row/head", "row")
                    .inside("title", "row")
                    .inside("row/meta", "row")
                    .no_overflow("row")
                    .same_row("project", "monogram");
                let head = layout.bounds("row/head");
                let title = layout.bounds("title");
                let meta = layout.bounds("row/meta");
                assert!(
                    head.bottom() <= title.top() + gpui_kit::px(0.5),
                    "project above title"
                );
                assert!(
                    title.bottom() <= meta.top() + gpui_kit::px(0.5),
                    "title above branch"
                );
                assert_eq!(title.size.height.as_f32(), 20.);
                if story.name == "thread-row" {
                    match state.name {
                        "selected" => {
                            check.background("row", color(palette.sidebar_row_active));
                        }
                        "hover" => {
                            check.background("row", color(palette.sidebar_row_hover));
                        }
                        _ => {}
                    }
                }
                if state.name == "done" || story.name == "thread-row-status" {
                    // The status is t3code's icon and a word on one line, in the status colour.
                    check
                        .same_row("status-icon", "word")
                        .inside("status", "row/head");
                    let status = status_of(state.name);
                    check.text_color("word", color(status.color(palette)));
                } else {
                    check.same_row("project", "time");
                }
            });
        }
    }

    #[core::prelude::v1::test]
    fn a_section_header_is_28px_with_its_count_on_the_right() {
        each_state(&SECTION_HEADER, |state, layout, check, _, palette| {
            check
                .inside("title", "header")
                .inside("meta", "header")
                .same_row("title", "meta");
            assert_eq!(layout.bounds("header").size.height.as_f32(), 28.);
            // The chevron comes last, right of the count (t3code's "Settled 7 >").
            check
                .same_row("meta", "chevron")
                .inside("chevron", "header");
            assert!(layout.bounds("chevron").left() >= layout.bounds("meta").right());
            if state.name == "hover" {
                check.background("header", color(palette.sidebar_row_hover));
            }
        });
    }

    #[core::prelude::v1::test]
    fn panels_have_a_header_row_and_the_glass_surface() {
        each_state(&PANEL, |state, layout, check, _, palette| {
            check
                .inside("header", "panel")
                .inside("panel/header/title", "panel/header");
            assert_eq!(layout.bounds("panel/header").size.height.as_f32(), 40.);
            check.background(
                "panel",
                color(palette.panel_surface.over(palette.background)),
            );
            let _ = state;
        });
    }

    #[core::prelude::v1::test]
    fn badges_are_16_18_and_22_px_high() {
        each_state(&BADGE, |state, layout, check, theme, palette| {
            check.same_row("sm", "sm");
            let h = |name: &str| layout.bounds(name).size.height.as_f32();
            assert_eq!(
                (h("sm"), h("md"), h("lg")),
                (16., 18., 22.),
                "{}",
                state.name
            );
            let variant = badge::Variant::ALL
                .into_iter()
                .find(|v| v.name() == state.name)
                .unwrap();
            let (fill, ink, _) = badge_colors(variant, palette, theme.is_dark());
            check
                .background("md", color(fill))
                .text_color("md/label", color(ink))
                .inside("md/label", "md");
        });
    }

    #[core::prelude::v1::test]
    fn kbd_keys_are_20px_high() {
        each_state(&KBD, |state, layout, check, _, _| {
            let name = if state.name == "key" {
                "kbd"
            } else {
                "kbd-group"
            };
            assert_eq!(layout.bounds(name).size.height.as_f32(), 20.);
            check.inside(name, "story");
        });
    }

    #[core::prelude::v1::test]
    fn a_tooltip_wraps_its_text_with_8_and_4_px_padding() {
        each_state(&TOOLTIP, |_, layout, check, _, _| {
            check.inside("text", "tooltip");
            let (tooltip, text) = (layout.bounds("tooltip"), layout.bounds("text"));
            assert_eq!((text.left() - tooltip.left()).as_f32(), 9.); // 8 padding + 1 border
            assert_eq!((text.top() - tooltip.top()).as_f32(), 5.);
        });
    }

    #[core::prelude::v1::test]
    fn a_toast_is_360px_with_its_icon_on_the_title_line() {
        each_state(&TOAST, |state, layout, check, _, _| {
            check
                .inside("icon", "toast")
                .inside("title", "toast")
                .inside("dismiss", "toast")
                .same_row("icon", "title");
            assert_eq!(layout.bounds("toast").size.width.as_f32(), 360.);
            // The dismiss button is at the right, the body takes the rest.
            let (toast, dismiss) = (layout.bounds("toast"), layout.bounds("dismiss"));
            assert!((toast.right() - dismiss.right()).as_f32() <= 13.);
            if state.name == "action" {
                check.inside("action", "toast");
                assert!(layout.bounds("action").top() > layout.bounds("title").bottom());
            }
        });
    }

    #[core::prelude::v1::test]
    fn an_empty_state_centres_its_media_title_and_actions() {
        each_state(&EMPTY_STATE, |_, layout, check, _, _| {
            check
                .inside("media", "empty")
                .inside("title", "empty")
                .inside("description", "empty")
                .inside("actions", "empty");
            let order = ["media", "title", "description", "actions"].map(|n| layout.bounds(n));
            for pair in order.windows(2) {
                assert!(pair[0].bottom() <= pair[1].top() + gpui_kit::px(0.5));
            }
            let frame = layout.bounds("frame");
            for name in ["media", "title", "actions"] {
                let b = layout.bounds(name);
                assert!(
                    (b.center().x - frame.center().x).as_f32().abs() <= 1.,
                    "{name} is centred"
                );
            }
        });
    }

    #[core::prelude::v1::test]
    fn a_long_path_keeps_its_tail_and_a_short_one_is_whole() {
        each_state(&MIDDLE_TRUNCATE, |state, layout, check, _, _| {
            check.inside("path", "box").no_overflow("path");
            let path = layout.bounds("path");
            assert!(path.size.width.as_f32() <= 200.5);
            if state.name == "cut" {
                // Both parts, drawn as one line that takes the room there is.
                check.inside("cut", "path");
                let cut = layout.bounds("cut");
                assert!(cut.size.width.as_f32() > 150., "{cut:?}");
                assert!(cut.right() <= path.right() + gpui_kit::px(0.5));
            } else {
                assert!(layout.get("whole").is_ok(), "a short path is not split");
            }
        });
    }

    /// The design layer reads the active theme: the same button is another colour in dark.
    #[core::prelude::v1::test]
    fn the_light_and_dark_themes_paint_the_same_story_differently() {
        let mut cx = headless_app();
        let bg = |cx: &mut gpui_kit::HeadlessAppContext, theme| {
            let window = open_story(cx, &BUTTON_OUTLINE, 0, theme);
            layout(cx, window).color_of("button")
        };
        let (light, dark) = (
            bg(&mut cx, ThemeChoice::T3Light),
            bg(&mut cx, ThemeChoice::T3Dark),
        );
        assert_ne!(light, dark);
        let theme_bg = cx.update(|cx| cx.theme().background);
        let _ = theme_bg;
    }
}
