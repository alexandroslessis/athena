//! The two empty states of the main area that belong to the sidebar's world: `NoProjectsHero`
//! (nothing added yet: "What should we work on?", add a folder, or start without one) and
//! `NoActiveThreadState` ("Pick a thread to continue"), which is a start page (CP12.13): under
//! its title "New thread" and the [`RECENT`] threads last worked in, each opened by a click or
//! Enter. The list is ours; t3code's state has the title and a line of text only.
//!
//! t3code: `apps/web/src/components/NoProjectsHero.tsx` (hero size; the primary "Add project"
//! button and the outline "Start without a project"), `NoActiveThreadState.tsx` (default size,
//! with the muted "No active thread" label in the header, which the frame's title bar shows).
//! No screenshot of either in the reference set (`app-empty-dark.png` is the frame with an empty
//! thread); sizes and texts follow the source. Gallery story: `empty-states`.

use std::rc::Rc;

use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, assets::IconName, div,
    prelude::FluentBuilder as _, px,
};

use super::data::{Snapshot, relative_time};
use crate::design::a11y::AccessibleExt as _;
use crate::design::{
    Button, EmptyState,
    button::{self, Variant},
    empty_state::Size,
    tokens::{TextWeight as _, radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// How many threads the start page lists.
pub const RECENT: usize = 5;
/// The start page's column.
const COLUMN: f32 = 440.;

/// A thread of the start page's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub id: String,
    pub title: String,
    pub project: String,
    /// How long ago it was worked in (`3h`).
    pub age: String,
}

/// The [`RECENT`] threads of `snapshot` last worked in, newest first.
pub fn recent_threads(snapshot: &Snapshot, now_ms: i64) -> Vec<Recent> {
    let mut threads: Vec<_> = snapshot.threads.iter().collect();
    threads.sort_by_key(|t| std::cmp::Reverse(t.updated_ms));
    threads
        .into_iter()
        .take(RECENT)
        .map(|thread| Recent {
            id: thread.id.clone(),
            title: thread.display_title().to_string(),
            project: snapshot
                .project(&thread.project)
                .map_or_else(String::new, |p| p.name.clone()),
            age: relative_time(now_ms, thread.updated_ms),
        })
        .collect()
}

/// The first-run state: no project, no thread.
pub fn no_projects_hero(
    on_add: impl Fn(&mut Window, &mut App) + 'static,
    on_scratch: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    EmptyState::new("no-projects", "What should we work on?")
        .description("Add a project, or start without one.")
        .size(Size::Hero)
        .child(
            Button::new("add-project-hero", "Add project")
                .icon(IconName::Plus)
                .size(button::Size::Sm)
                .on_click(move |_, window, cx| on_add(window, cx)),
        )
        .child(
            Button::new("start-without-project", "Start without a project")
                .icon(IconName::MessageSquare)
                .variant(Variant::Outline)
                .size(button::Size::Sm)
                .on_click(move |_, window, cx| on_scratch(window, cx)),
        )
}

type Open = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Threads exist, none is open: the start page.
#[derive(IntoElement)]
pub struct NoActiveThread {
    recent: Vec<Recent>,
    on_open: Open,
    on_new: Rc<dyn Fn(&mut Window, &mut App)>,
}

/// The start page over the last threads ([`recent_threads`]).
pub fn no_active_thread(
    recent: Vec<Recent>,
    on_open: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_new: impl Fn(&mut Window, &mut App) + 'static,
) -> NoActiveThread {
    NoActiveThread {
        recent,
        on_open: Rc::new(on_open),
        on_new: Rc::new(on_new),
    }
}

impl RenderOnce for NoActiveThread {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let muted = palette.muted_foreground.hsla();
        let on_new = self.on_new;
        let rows = self.recent.iter().enumerate().map(|(at, thread)| {
            let (open, id) = (self.on_open.clone(), thread.id.clone());
            let name: SharedString =
                format!("{}, {}, {}", thread.title, thread.project, thread.age).into();
            div()
                .id(("recent", at))
                .control(gpui_kit::Role::Button, name, palette.ring.hsla())
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(10.))
                .h(px(36.))
                .px(px(10.))
                .rounded(radius::MD)
                .cursor_pointer()
                .hover(|s| s.bg(palette.accent.hsla()))
                .on_click(move |_, window, cx| open(&id, window, cx))
                .child(
                    div()
                        .id(("recent-title", at))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(text::SM.size())
                        .line_height(text::SM.line_height())
                        .child(thread.title.clone())
                        .probe(),
                )
                .child(
                    div()
                        .id(("recent-project", at))
                        .flex_shrink_0()
                        .max_w(px(140.))
                        .truncate()
                        .text_size(text::XS.size())
                        .text_color(muted)
                        .child(thread.project.clone())
                        .probe(),
                )
                .child(
                    div()
                        .id(("recent-age", at))
                        .flex_shrink_0()
                        .w(px(28.))
                        .text_right()
                        .whitespace_nowrap()
                        .text_size(text::XS.size())
                        .text_color(muted)
                        .child(thread.age.clone())
                        .probe(),
                )
                .probe()
        });
        let column = div()
            .id("start-column")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .items_center()
            .w_full()
            .max_w(px(COLUMN))
            // The column sits in the middle while it fits, and scrolls from its top when not.
            .my_auto()
            .gap(px(16.))
            .child(
                div()
                    .id("start-title")
                    .text_center()
                    .text_size(px(Size::Default.title()))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child("Pick a thread to continue")
                    .probe(),
            )
            .child(
                Button::new("start-new-thread", "New thread")
                    .icon(IconName::SquarePen)
                    .size(button::Size::Sm)
                    .on_click(move |_, window, cx| on_new(window, cx)),
            )
            .when(!self.recent.is_empty(), |column| {
                column.child(
                    div()
                        .id("recent-threads")
                        .flex()
                        .flex_col()
                        .w_full()
                        .gap(px(2.))
                        .child(
                            div()
                                .px(px(10.))
                                .pb(px(4.))
                                .text_size(text::XS.size())
                                .weight_medium()
                                .text_color(muted)
                                .child("Recent threads"),
                        )
                        .children(rows)
                        .probe(),
                )
            })
            .probe();
        div()
            .id("no-active-thread")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .p(px(24.))
            .overflow_y_scroll()
            .child(column)
            .probe()
    }
}
