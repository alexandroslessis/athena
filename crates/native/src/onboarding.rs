//! First run (CP8.1): the welcome page shown when no endpoint is configured, in t3code's layout (a
//! title, a line under it, bands with a muted label at the left and rows at the right, the actions
//! at the foot). Two bands: **Model** (the endpoint list and form of Settings ▸ Providers, the
//! very same rows and fields, so the API key is handled exactly as there: masked, sent once,
//! stored in Windows Credential Manager, shown back only as the core's mask) and **Projects** (add
//! a folder). "Start" is enabled once an endpoint exists; "Start without a model" skips. Either
//! is remembered in `native-ui.json` (`welcome_done`), and the page is not shown again. With no
//! project left, the main area's [`crate::sidebar::empty`] hero asks for a folder.
//!
//! The page is a mode of [`SettingsView`] (`welcome`): the frame puts it where the settings go
//! ([`crate::workspace::Workspace::check_first_run`]). Escape closes an open question or puts back
//! unsaved text, and never skips the page.
//!
//! t3code: `components/onboarding/WelcomePage.tsx` (the page: `max-w-3xl px-6 pt-20`, the
//! `WelcomeSection` band `sm:grid-cols-[6rem_minmax(0,1fr)] gap-x-10 border-b py-4`, the foot with
//! "Start without an agent" and the primary button), `FirstRunGate.tsx` (shown for a fresh
//! install only). Left out: agents to sign in to, history import, the phone, the privacy notice.
//! Gallery story: `welcome`.

use crate::design::tokens::TextWeight as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, assets::IconName, div,
    prelude::FluentBuilder as _, px,
};

use crate::design::{
    Button, MiddleTruncate,
    button::{self, Variant},
    tokens::{Palette, text},
};
use crate::dev::ProbeExt as _;
use crate::settings::{Load, Section, SettingsEvent, SettingsView};
use crate::sidebar::data::ProjectKind;
use crate::theme::DesignTheme as _;

/// The page's widest content (`max-w-3xl`).
pub const MAX_WIDTH: f32 = 768.;
/// The page's side padding (`px-6`).
const PAD: f32 = 24.;
/// From this width up the band's label sits beside its rows (`sm:`).
const BANDS_BESIDE: f32 = 640.;
/// The label column and the gap after it.
const LABEL: f32 = 96.;
const LABEL_GAP: f32 = 40.;

impl SettingsView {
    /// The welcome page, in place of the section list and the page.
    pub(crate) fn welcome_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.design_theme().palette;
        let beside = self.width >= BANDS_BESIDE;
        let content = self.width.min(MAX_WIDTH) - 2. * PAD;
        let rows_width = if beside {
            content - LABEL - LABEL_GAP
        } else {
            content
        };
        // A row's own 16 px sides.
        let stacked = rows_width - 32. < crate::settings::render::ROW_TWO_COLUMNS;
        let has_endpoint = self.data().is_some_and(|d| !d.endpoints.is_empty());

        let model_rows: AnyElement = match self.load().clone() {
            Load::Loading => note("welcome-loading", "Loading the settings…", &palette),
            Load::Failed(why) => note(
                "welcome-failed",
                &format!("The settings could not be read: {why}"),
                &palette,
            ),
            Load::Ready => {
                let groups = self.groups(Section::Providers, cx);
                let mut rows: Vec<AnyElement> = Vec::new();
                for group in &groups {
                    for row in &group.rows {
                        let first = rows.is_empty();
                        rows.push(self.row(row, false, first, stacked, &palette, window, cx));
                    }
                }
                let adding = self.draft().is_some_and(|d| d.id.is_empty());
                div()
                    .id("welcome-model-rows")
                    .flex()
                    .flex_col()
                    .when(rows.is_empty(), |d| {
                        d.child(note(
                            "welcome-no-endpoint",
                            "No endpoint yet. Add the server your models run on.",
                            &palette,
                        ))
                    })
                    .children(rows)
                    .when(!adding, |d| {
                        d.child(
                            div().flex().px(px(16.)).py(px(8.)).child(
                                Button::new("welcome-add-endpoint", "Add endpoint")
                                    .icon(IconName::Plus)
                                    .variant(Variant::Outline)
                                    .size(button::Size::Sm)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_form("", window, cx)
                                    })),
                            ),
                        )
                    })
                    .probe()
                    .into_any_element()
            }
        };
        let projects = self.welcome_projects(&palette, cx);

        let band = |key: &'static str, title: &'static str, rows: AnyElement| {
            div()
                .id(key)
                .flex()
                .when(!beside, |d| d.flex_col())
                .gap(px(if beside { LABEL_GAP } else { 4. }))
                .py(px(16.))
                .border_b_1()
                .border_color(palette.border.hsla())
                .child(
                    div()
                        .id("band-title")
                        .named_heading(title)
                        .flex_shrink_0()
                        .when(beside, |d| d.w(px(LABEL)))
                        .text_size(text::SM.size())
                        .line_height(px(40.))
                        .text_color(palette.muted_foreground.hsla())
                        .child(title)
                        .probe(),
                )
                .child(div().flex_1().min_w_0().child(rows))
                .probe()
        };

        let foot = div()
            .id("welcome-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .w_full()
            .max_w(px(MAX_WIDTH))
            .px(px(PAD))
            .py(px(12.))
            .child(if has_endpoint {
                div().into_any_element()
            } else {
                // Its text stands on the page's left edge, not its (unseen) box (flaw 68).
                div()
                    .ml(px(-button::Size::Default.inset(false)))
                    .child(
                        Button::new("welcome-skip", "Start without a model")
                            .variant(Variant::GhostMuted)
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SettingsEvent::WelcomeDone)
                            })),
                    )
                    .into_any_element()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    // On the page's right edge also where the row wraps.
                    .ml_auto()
                    .when(!has_endpoint, |d| {
                        d.child(
                            div()
                                .id("welcome-hint")
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child("Set up one endpoint to start.")
                                .probe(),
                        )
                    })
                    .child(
                        Button::new("welcome-start", "Start")
                            .disabled(!has_endpoint)
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::WelcomeDone)),
                            ),
                    ),
            )
            .probe();

        // The actions stay at the foot of the window, below the part that scrolls: the open
        // endpoint form is taller than a small window, and "Start" must not hide below it.
        let scroller = div()
            .id("welcome-scroll")
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .id("welcome-column")
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .w_full()
                    .max_w(px(MAX_WIDTH))
                    .px(px(PAD))
                    .pt(px(if beside { 80. } else { 48. }))
                    .pb(px(32.))
                    .child(
                        div()
                            .id("welcome-mark")
                            .mb(px(16.))
                            .child(crate::design::icons::brand_mark(40., palette.foreground.hsla()))
                            .probe(),
                    )
                    .child(
                        div()
                            .id("welcome-title")
                            .named_heading("Welcome to Athena")
                            .text_size(text::XL2.size())
                            .line_height(text::XL2.line_height())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Welcome to Athena")
                            .probe(),
                    )
                    .child(
                        div()
                            .id("welcome-subtitle")
                            .mt(px(6.))
                            .text_size(text::SM.size())
                            .text_color(palette.muted_foreground.hsla())
                            .child("Connect the model your agent runs on, then add a folder to work in.")
                            .probe(),
                    )
                    .child(
                        div()
                            .id("welcome-bands")
                            .mt(px(40.))
                            .border_t_1()
                            .border_color(palette.border.hsla())
                            .child(band("band-model", "Model", model_rows))
                            .child(band("band-projects", "Projects", projects))
                            .probe(),
                    )
                    .probe(),
            )
            .probe();

        div()
            .id("welcome")
            .flex()
            .flex_col()
            .size_full()
            .child(scroller)
            .child(
                div()
                    .id("welcome-foot")
                    .flex()
                    .flex_shrink_0()
                    .justify_center()
                    .w_full()
                    .border_t_1()
                    .border_color(palette.border.hsla())
                    .child(foot)
                    .probe(),
            )
            .probe()
            .into_any_element()
    }

    /// The user's folders, and the button that adds one.
    fn welcome_projects(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let folders: Vec<(String, String)> = self
            .app
            .read(cx)
            .snapshot()
            .projects
            .iter()
            .filter(|p| p.kind == ProjectKind::User)
            .map(|p| (p.name.clone(), p.path.clone().unwrap_or_default()))
            .collect();
        let mono = gpui_kit::component::ActiveTheme::theme(&**cx)
            .mono_font_family
            .clone();
        div()
            .id("welcome-project-rows")
            .flex()
            .flex_col()
            .px(px(16.))
            .py(px(8.))
            .gap(px(8.))
            .when(folders.is_empty(), |d| {
                d.child(
                    div()
                        .id("welcome-no-project")
                        .text_size(text::XS.size())
                        .text_color(palette.muted_foreground.hsla())
                        .child(
                            "No folder yet. The agent reads and edits files in the folder you add.",
                        )
                        .probe(),
                )
            })
            .children(folders.into_iter().enumerate().map(|(ix, (name, path))| {
                div()
                    .id(("welcome-project", ix))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .min_w_0()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(text::SM.size())
                            .weight_medium()
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_family(mono.clone())
                            .text_size(text::XS.size())
                            .text_color(palette.muted_foreground.hsla())
                            .child(MiddleTruncate::new(("welcome-path", ix), path).tail(20)),
                    )
                    .probe()
            }))
            .child(
                div().flex().child(
                    Button::new("welcome-add-project", "Add folder")
                        .icon(IconName::FolderPlus)
                        .variant(Variant::Outline)
                        .size(button::Size::Sm)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::AddProject))),
                ),
            )
            .probe()
            .into_any_element()
    }
}

/// `config.json` in `data_dir` exists but is not a JSON object (a hand edit gone wrong). The core
/// then reads no endpoint, and saving one would replace the file: the first-run page is not shown
/// over it, so an existing user's settings are never overwritten by it.
pub fn config_unreadable(data_dir: &std::path::Path) -> bool {
    match std::fs::read(data_dir.join("config.json")) {
        Ok(bytes) => {
            !serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|v| v.is_object())
        }
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

fn note(id: &'static str, what: &str, palette: &Palette) -> AnyElement {
    div()
        .id(id)
        .px(px(16.))
        .py(px(10.))
        .text_size(text::XS.size())
        .text_color(palette.muted_foreground.hsla())
        .child(what.to_string())
        .probe()
        .into_any_element()
}

/// A heading a screen reader can jump to.
trait Heading: gpui_kit::StatefulInteractiveElement + Sized {
    fn named_heading(self, name: &'static str) -> Self {
        self.role(gpui_kit::Role::Heading).aria_label(name)
    }
}

impl<E: gpui_kit::StatefulInteractiveElement> Heading for E {}

#[cfg(test)]
mod tests;
