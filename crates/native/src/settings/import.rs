//! Settings ▸ General ▸ Import threads (CP11.19): a card over the settings. Pick the app and its
//! database (the usual places are looked in first; a file or a folder can always be picked), then
//! tick the threads in the list of what was found and import them. The reading and copying are
//! `athena_core::import`; the run itself is the app model's ([`crate::model::import`]), so it
//! goes on when the card or the settings are closed, and the card shows it again when opened.
//!
//! The list is a `uniform_list`: only the rows in view are built, whatever a source holds. Every
//! row is a checkbox of its own for the keyboard and a screen reader.
//!
//! t3code: none (it imports no threads). The card is the settings' question card (`render.rs`),
//! its rows the composer's checkbox mark.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, PathPromptOptions, Pixels, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, assets::IconName,
    accesskit::Toggled, component::FocusTrapElement as _, div, prelude::FluentBuilder as _, px, uniform_list,
};

use super::SettingsView;
use super::api::{Outcome, Scan, SourceInfo};
use crate::design::a11y::AccessibleExt as _;
use crate::design::{
    Badge, Button, MiddleTruncate,
    badge::Variant as BadgeVariant,
    button::{self, Variant, icon_button},
    scroll::ScrollAreaExt as _,
    tokens::{Palette, radius, text},
    when,
};
use crate::dev::ProbeExt as _;
use crate::model::import::{ImportRun, Running, threads};
use crate::theme::DesignTheme as _;
use crate::thread::composer::panel::{checkbox, checkbox_mixed};

/// The card is at most this wide, and with the list this high.
const WIDTH: f32 = 560.;
const LIST_HEIGHT: f32 = 520.;
/// The usual places found are at most this high (then they scroll).
const USUAL_HEIGHT: f32 = 150.;
/// Failures named in the summary; the rest are counted.
const FAILURES_SHOWN: usize = 5;

/// The open card.
pub struct Dialog {
    pub sources: Vec<SourceInfo>,
    /// The chosen one's place in `sources`.
    pub source: usize,
    pub stage: Stage,
    /// The chosen source's usual places; `None` while they are looked at.
    pub usual: Option<Vec<PathBuf>>,
    /// Why the last pick was not read.
    pub error: Option<String>,
    /// The question each answer is expected for: an older one's answer is dropped.
    looking: u64,
    reading: u64,
    scroll: UniformListScrollHandle,
    usual_scroll: ScrollHandle,
}

/// What the card shows while no import runs.
#[derive(Clone, Debug)]
pub enum Stage {
    Pick,
    Reading(PathBuf),
    List(List),
}

/// What a source was found to hold, and what is ticked of it.
#[derive(Clone, Debug)]
pub struct List {
    pub path: PathBuf,
    pub scan: Arc<Scan>,
    /// By place in `scan.threads`.
    pub ticked: Vec<bool>,
}

impl List {
    /// As first shown: ticked except what is here already, archived or a subagent's.
    pub fn new(path: PathBuf, scan: Scan) -> Self {
        let ticked = scan.threads.iter().map(|t| t.ticked_at_first()).collect();
        Self {
            path,
            scan: Arc::new(scan),
            ticked,
        }
    }

    /// The ticked threads' ids, newest first (as listed): a stopped import has the newest.
    pub fn picked(&self) -> Vec<String> {
        self.scan
            .threads
            .iter()
            .zip(&self.ticked)
            .filter(|(_, ticked)| **ticked)
            .map(|(t, _)| t.found.id.clone())
            .collect()
    }

    /// What "Select all" shows: on when every thread not here yet is ticked, mixed when only some
    /// of the list are.
    pub fn all(&self) -> Toggled {
        let mut new = self
            .scan
            .threads
            .iter()
            .zip(&self.ticked)
            .filter(|(t, _)| t.imported.is_none())
            .peekable();
        if new.peek().is_some() && new.all(|(_, ticked)| *ticked) {
            Toggled::True
        } else if self.ticked.contains(&true) {
            Toggled::Mixed
        } else {
            Toggled::False
        }
    }

    /// Ticks every thread not here yet (the others stay as they are: ticking one makes a second
    /// copy, so that is the user's own click); none when there is nothing left to tick.
    pub fn tick_all(&mut self) {
        let left = self
            .scan
            .threads
            .iter()
            .zip(&self.ticked)
            .any(|(t, ticked)| t.imported.is_none() && !ticked);
        for (thread, ticked) in self.scan.threads.iter().zip(&mut self.ticked) {
            *ticked = left && (*ticked || thread.imported.is_none());
        }
    }

    /// Ticked threads that are here already.
    pub fn again(&self) -> usize {
        self.scan
            .threads
            .iter()
            .zip(&self.ticked)
            .filter(|(t, ticked)| **ticked && t.imported.is_some())
            .count()
    }
}

fn row_height() -> Pixels {
    text::SM.line_height() + text::XS.line_height() + px(12.)
}

fn element_id(text: String) -> SharedString {
    SharedString::from(text)
}

/// A line of muted small text.
fn muted(id: &'static str, words: impl Into<SharedString>, palette: &Palette) -> AnyElement {
    let words = words.into();
    div()
        .id(id)
        .text_size(text::XS.size())
        .line_height(px(18.))
        .text_color(palette.muted_foreground.hsla())
        .child(words.clone())
        .probe_text(words)
        .into_any_element()
}

/// The buttons at the card's foot: `left` at the left, `right` at the right.
fn footer(left: Vec<AnyElement>, right: Vec<AnyElement>) -> AnyElement {
    div()
        .id("import-footer")
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(div().flex().flex_wrap().gap(px(8.)).children(left))
        .child(
            div()
                .flex()
                .flex_1()
                .justify_end()
                .gap(px(8.))
                .children(right),
        )
        .probe()
        .into_any_element()
}

impl SettingsView {
    /// The card, while it is open.
    pub fn import_dialog(&self) -> Option<&Dialog> {
        self.import.as_ref()
    }

    /// Opens the card: on the import that runs, else at the start.
    pub fn open_import(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let running = matches!(self.app.read(cx).import_run(), ImportRun::Running(_));
        if !running {
            self.app.update(cx, |app, cx| app.dismiss_import(cx));
        }
        self.import = Some(Dialog {
            sources: api.import_sources(),
            source: 0,
            stage: Stage::Pick,
            usual: None,
            error: None,
            looking: 0,
            reading: 0,
            scroll: UniformListScrollHandle::new(),
            usual_scroll: ScrollHandle::new(),
        });
        self.import_look(cx);
        cx.notify();
    }

    /// Closes the card; an import that runs goes on.
    pub fn close_import(&mut self, cx: &mut Context<Self>) {
        self.import = None;
        self.app.update(cx, |app, cx| app.dismiss_import(cx));
        cx.notify();
    }

    /// Another app is chosen.
    pub fn import_source(&mut self, source: usize, cx: &mut Context<Self>) {
        let Some(dialog) = self.import.as_mut() else {
            return;
        };
        if source >= dialog.sources.len() {
            return;
        }
        dialog.source = source;
        dialog.stage = Stage::Pick;
        dialog.error = None;
        dialog.reading = 0;
        self.import_look(cx);
        cx.notify();
    }

    fn import_question(&mut self) -> u64 {
        self.import_questions += 1;
        self.import_questions
    }

    /// Looks in the chosen source's usual places.
    fn import_look(&mut self, cx: &mut Context<Self>) {
        let question = self.import_question();
        let (Some(api), Some(dialog)) = (self.api.clone(), self.import.as_mut()) else {
            return;
        };
        let Some(source) = dialog.sources.get(dialog.source).map(|s| s.id) else {
            return;
        };
        dialog.looking = question;
        dialog.usual = None;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { api.import_usual(source) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(dialog) = this.import.as_mut()
                    && dialog.looking == question
                {
                    dialog.usual = Some(found.unwrap_or_default());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The system's picker, for a file or (`folder`) a folder.
    pub fn import_browse(&mut self, folder: bool, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some("Import threads from here".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.import_read(path, cx));
            }
        })
        .detach();
    }

    /// Reads what the chosen source finds in `path`.
    pub fn import_read(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let question = self.import_question();
        let (Some(api), Some(dialog)) = (self.api.clone(), self.import.as_mut()) else {
            return;
        };
        let Some(source) = dialog.sources.get(dialog.source).map(|s| s.id) else {
            return;
        };
        dialog.reading = question;
        dialog.error = None;
        dialog.stage = Stage::Reading(path.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let at = path.clone();
            let found = cx
                .background_spawn(async move { api.import_scan(source, &at) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(dialog) = this.import.as_mut() else {
                    return;
                };
                if dialog.reading != question {
                    return;
                }
                match found {
                    Ok(scan) => dialog.stage = Stage::List(List::new(path, scan)),
                    Err(why) => {
                        dialog.stage = Stage::Pick;
                        dialog.error = Some(why);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Back to picking a source.
    pub fn import_back(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.import.as_mut() {
            dialog.stage = Stage::Pick;
            dialog.reading = 0;
            cx.notify();
        }
    }

    fn import_list(&mut self) -> Option<&mut List> {
        match self.import.as_mut() {
            Some(Dialog {
                stage: Stage::List(list),
                ..
            }) => Some(list),
            _ => None,
        }
    }

    /// Ticks or unticks the thread at `at` of the list.
    pub fn import_tick(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(ticked) = self.import_list().and_then(|l| l.ticked.get_mut(at)) {
            *ticked = !*ticked;
            cx.notify();
        }
    }

    /// "Select all" ([`List::tick_all`]).
    pub fn import_tick_all(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = self.import_list() {
            list.tick_all();
            cx.notify();
        }
    }

    /// "Import": the ticked threads.
    pub fn import_start(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &self.import else { return };
        let Stage::List(list) = &dialog.stage else {
            return;
        };
        let Some(source) = dialog.sources.get(dialog.source).copied() else {
            return;
        };
        let (path, ids) = (list.path.clone(), list.picked());
        self.app
            .update(cx, |app, cx| app.start_import(source, path, ids, cx));
        cx.notify();
    }

    /// The card at `stage`, for a story or a test (no source is read).
    pub fn preset_import(&mut self, stage: Stage, usual: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.open_import(cx);
        if let Some(dialog) = self.import.as_mut() {
            dialog.stage = stage;
            dialog.usual = Some(usual);
            // The look started by opening is not to overwrite it.
            dialog.looking = 0;
        }
        cx.notify();
    }

    // --- drawing --------------------------------------------------------------------------------

    pub(crate) fn import_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.import.as_ref()?;
        let palette = cx.design_theme().palette;
        let run = self.app.read(cx).import_run().clone();
        let name = dialog.sources.get(dialog.source).map_or("", |s| s.name);
        let listing = matches!(run, ImportRun::Idle) && matches!(dialog.stage, Stage::List(_));
        let title = match &run {
            ImportRun::Running(running) => format!("Importing from {}", running.source.name),
            ImportRun::Idle if listing => format!("Import threads from {name}"),
            _ => "Import threads".to_string(),
        };
        let body = match run {
            ImportRun::Running(running) => self.import_running(&running, &palette, cx),
            ImportRun::Done(outcome) => self.import_done(&outcome, &palette, cx),
            ImportRun::Failed(why) => self.import_failed(why, &palette, cx),
            ImportRun::Idle => match &self.import.as_ref()?.stage {
                Stage::Pick => self.import_pick(&palette, cx),
                Stage::Reading(path) => {
                    let path = path.display().to_string();
                    self.import_wait(path, &palette, cx)
                }
                Stage::List(list) => {
                    let list = list.clone();
                    self.import_found(&list, &palette, cx)
                }
            },
        };
        Some(
            div()
                .id("import-layer")
                // a11y: the backdrop; Escape and the close button close the card. A press here
                // does nothing: a long list's ticks are not lost to a stray click.
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(12.))
                .bg(palette.background.with_alpha(163).hsla())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("import")
                        .named(gpui_kit::Role::Dialog, title.clone())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .w(px(WIDTH))
                        .max_w_full()
                        .when(listing, |d| d.h(px(LIST_HEIGHT)))
                        .max_h_full()
                        .p(px(16.))
                        .rounded(radius::XL)
                        .border_1()
                        .border_color(palette.panel_edge.hsla())
                        .bg(palette.panel_surface.over(palette.background).hsla())
                        .text_color(palette.popover_foreground.hsla())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id("import-title")
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title.clone())
                                        .probe_text(title),
                                )
                                .child(
                                    icon_button("import-close", IconName::Close, "Close (Esc)")
                                        .variant(Variant::GhostMuted)
                                        .size(button::Size::Sm)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.close_import(cx)),
                                        ),
                                ),
                        )
                        .child(body)
                        .probe()
                        .focus_trap("import", &self.modal.handle),
                )
                .probe()
                .into_any_element(),
        )
    }

    fn import_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        variant: Variant,
        disabled: bool,
        press: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Button::new(id, label)
            .variant(variant)
            .size(button::Size::Sm)
            .disabled(disabled)
            .on_click(cx.listener(move |this, _, _, cx| press(this, cx)))
            .into_any_element()
    }

    /// The content of a stage: what is said, then the buttons.
    fn import_body(children: Vec<AnyElement>) -> AnyElement {
        div()
            .id("import-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(12.))
            .children(children)
            .probe()
            .into_any_element()
    }

    fn import_pick(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(dialog) = &self.import else {
            return div().into_any_element();
        };
        let mut children = vec![muted(
            "import-intro",
            "Threads are copied into No project, with their titles and dates. The other app's files are only read.",
            palette,
        )];
        let choices = dialog.sources.iter().enumerate().map(|(at, source)| {
            Button::new(element_id(format!("import-source-{at}")), source.name)
                .variant(if at == dialog.source {
                    Variant::Default
                } else {
                    Variant::Outline
                })
                .size(button::Size::Sm)
                .on_click(cx.listener(move |this, _, _, cx| this.import_source(at, cx)))
        });
        children.push(
            div()
                .id("import-sources")
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .children(choices)
                .probe()
                .into_any_element(),
        );
        if let Some(source) = dialog.sources.get(dialog.source) {
            children.push(muted(
                "import-wants",
                format!("Pick {}.", source.wants),
                palette,
            ));
        }
        match &dialog.usual {
            None => children.push(muted(
                "import-looking",
                "Looking in the usual places…",
                palette,
            )),
            Some(found) if found.is_empty() => children.push(muted(
                "import-none",
                "Nothing was found in the usual places. Choose it yourself.",
                palette,
            )),
            Some(found) => {
                let rows = found.iter().enumerate().map(|(at, path)| {
                    let read = path.clone();
                    div()
                        .id(element_id(format!("import-usual-{at}")))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(text::XS.size())
                        .child(div().flex_1().min_w_0().child(MiddleTruncate::new(
                            element_id(format!("import-usual-path-{at}")),
                            path.display().to_string(),
                        )))
                        .child(
                            Button::new(element_id(format!("import-use-{at}")), "Use")
                                .variant(Variant::Outline)
                                .size(button::Size::Sm)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.import_read(read.clone(), cx)
                                })),
                        )
                        .probe()
                });
                children.push(
                    div()
                        .id("import-found")
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(muted(
                            "import-found-title",
                            "Found in the usual places",
                            palette,
                        ))
                        .child(
                            // Profiles can make a long list: it scrolls on its own.
                            div()
                                .id("import-usual-list")
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .max_h(px(USUAL_HEIGHT))
                                .scroll_area(&dialog.usual_scroll)
                                .children(rows)
                                .probe(),
                        )
                        .probe()
                        .into_any_element(),
                );
            }
        }
        if let Some(why) = &dialog.error {
            children.push(
                div()
                    .id("import-error")
                    .text_size(text::XS.size())
                    .line_height(px(18.))
                    .text_color(palette.destructive_foreground.hsla())
                    .child(why.clone())
                    .probe_text(why.clone())
                    .into_any_element(),
            );
        }
        children.push(footer(
            vec![
                self.import_button(
                    "import-file",
                    "Choose a file…",
                    Variant::Outline,
                    false,
                    |this, cx| this.import_browse(false, cx),
                    cx,
                ),
                self.import_button(
                    "import-folder",
                    "Choose a folder…",
                    Variant::Outline,
                    false,
                    |this, cx| this.import_browse(true, cx),
                    cx,
                ),
            ],
            vec![self.import_button(
                "import-cancel",
                "Cancel",
                Variant::GhostMuted,
                false,
                Self::close_import,
                cx,
            )],
        ));
        Self::import_body(children)
    }

    fn import_wait(&self, path: String, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        Self::import_body(vec![
            muted("import-reading", "Reading a copy of it…", palette),
            div()
                .text_size(text::XS.size())
                .child(MiddleTruncate::new("import-reading-path", path))
                .into_any_element(),
            footer(
                Vec::new(),
                vec![self.import_button(
                    "import-cancel",
                    "Cancel",
                    Variant::GhostMuted,
                    false,
                    Self::import_back,
                    cx,
                )],
            ),
        ])
    }

    fn import_found(
        &mut self,
        list: &List,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(scroll) = self.import.as_ref().map(|d| d.scroll.clone()) else {
            return div().into_any_element();
        };
        let count = list.scan.threads.len();
        let ticked = list.ticked.iter().filter(|t| **t).count();
        let mut found = threads(count);
        if list.scan.empty > 0 {
            found.push_str(&format!(" · {} empty left out", list.scan.empty));
        }
        let mut children = vec![
            div()
                .id("import-path")
                .text_size(text::XS.size())
                .text_color(palette.muted_foreground.hsla())
                .child(MiddleTruncate::new(
                    "import-path-text",
                    list.path.display().to_string(),
                ))
                .probe()
                .into_any_element(),
        ];
        if count == 0 {
            children.push(muted(
                "import-empty",
                "No threads were found in it.",
                palette,
            ));
        } else {
            let all = list.all();
            let mark = match all {
                Toggled::Mixed => checkbox_mixed(palette),
                all => checkbox(all == Toggled::True, palette),
            };
            let ring = palette.ring.hsla();
            children.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .text_size(text::XS.size())
                    .child(
                        div()
                            .id("import-all")
                            .control(gpui_kit::Role::CheckBox, "Select all", ring)
                            .aria_toggled(all)
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(radius::SM)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.import_tick_all(cx)))
                            .child(mark)
                            .child("Select all")
                            .probe(),
                    )
                    .child(muted(
                        "import-count",
                        format!("{ticked} of {count} selected · {found}"),
                        palette,
                    ))
                    .into_any_element(),
            );
            let this = cx.entity();
            children.push(
                div()
                    .id("import-list")
                    .flex_1()
                    .min_h_0()
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(palette.border.hsla())
                    .overflow_hidden()
                    .child(
                        uniform_list("import-rows", count, move |range: Range<usize>, _, cx| {
                            this.update(cx, |this, cx| {
                                range
                                    .filter_map(|at| this.import_row(at, cx))
                                    .collect::<Vec<_>>()
                            })
                        })
                        .track_scroll(&scroll)
                        .size_full(),
                    )
                    .probe()
                    .into_any_element(),
            );
        }
        if !list.scan.missing.is_empty() {
            children.push(muted(
                "import-missing",
                format!(
                    "Not in this database, so not imported: {}.",
                    list.scan.missing.join(", ")
                ),
                palette,
            ));
        }
        match list.again() {
            0 => {}
            n => children.push(muted(
                "import-again",
                format!(
                    "{} here already: importing makes a second copy.",
                    match n {
                        1 => "1 of the ticked threads is".to_string(),
                        n => format!("{n} of the ticked threads are"),
                    }
                ),
                palette,
            )),
        }
        let go = match ticked {
            0 => "Import".to_string(),
            n => format!("Import {}", threads(n)),
        };
        children.push(footer(
            vec![self.import_button(
                "import-back",
                "Back",
                Variant::GhostMuted,
                false,
                Self::import_back,
                cx,
            )],
            vec![
                self.import_button(
                    "import-cancel",
                    "Cancel",
                    Variant::Outline,
                    false,
                    Self::close_import,
                    cx,
                ),
                self.import_button(
                    "import-go",
                    go,
                    Variant::Default,
                    ticked == 0,
                    Self::import_start,
                    cx,
                ),
            ],
        ));
        Self::import_body(children)
    }

    /// One thread of the list.
    fn import_row(&mut self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now_ms = self.now_ms;
        let list = self.import_list()?;
        let listed = list.scan.threads.get(at)?;
        let ticked = list.ticked.get(at).copied().unwrap_or(false);
        let thread = &listed.found;
        let badges: Vec<&'static str> = [
            (listed.imported.is_some(), "Imported"),
            (thread.archived, "Archived"),
            (thread.subagent, "Subagent"),
        ]
        .into_iter()
        .filter_map(|(on, label)| on.then_some(label))
        .collect();
        let at_ms = match thread.updated_ms {
            0 => thread.created_ms,
            updated => updated,
        };
        let date = match at_ms {
            0 => "No date".to_string(),
            ms => when::ago_local(now_ms, ms),
        };
        let messages = format!(
            "{} message{}",
            thread.messages,
            if thread.messages == 1 { "" } else { "s" }
        );
        let title = if thread.title.is_empty() {
            "Untitled thread".to_string()
        } else {
            thread.title.clone()
        };
        let facts = format!("{date} · {messages}");
        let name = format!(
            "{title}, {facts}{}",
            badges.iter().map(|b| format!(", {b}")).collect::<String>()
        );
        let folder = thread.folder.clone();
        let palette = cx.design_theme().palette;
        let hover = palette.accent.hsla();
        Some(
            div()
                .id(element_id(format!("import-row:{at}")))
                .control(gpui_kit::Role::CheckBox, name, palette.ring.hsla())
                .aria_toggled(ticked.into())
                .flex()
                .items_center()
                .gap(px(10.))
                .w_full()
                .h(row_height())
                .px(px(8.))
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .on_click(cx.listener(move |this, _, _, cx| this.import_tick(at, cx)))
                .child(div().flex_shrink_0().child(checkbox(ticked, &palette)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .id(element_id(format!("import-title:{at}")))
                                .text_size(text::SM.size())
                                .line_height(text::SM.line_height())
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(title.clone())
                                .probe_text(title),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .text_size(text::XS.size())
                                .line_height(text::XS.line_height())
                                .text_color(palette.muted_foreground.hsla())
                                .child(
                                    div()
                                        .id(element_id(format!("import-facts:{at}")))
                                        .flex_shrink_0()
                                        .child(facts.clone())
                                        .probe_text(facts),
                                )
                                .children(folder.map(|folder| {
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(4.))
                                        .child("·")
                                        .child(MiddleTruncate::new(
                                            element_id(format!("import-folder:{at}")),
                                            folder,
                                        ))
                                })),
                        ),
                )
                .children(badges.into_iter().enumerate().map(|(n, label)| {
                    div().flex_shrink_0().child(
                        Badge::new(element_id(format!("import-badge:{at}:{n}")), label)
                            .variant(BadgeVariant::Secondary),
                    )
                }))
                .probe()
                .into_any_element(),
        )
    }

    fn import_running(
        &self,
        running: &Running,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let done = running.done().min(running.total);
        let line = if running.stopping() {
            "Stopping after this thread…".to_string()
        } else {
            format!(
                "Thread {} of {}",
                (done + 1).min(running.total),
                running.total
            )
        };
        let part = done as f32 / running.total.max(1) as f32;
        Self::import_body(vec![
            muted("import-progress", line, palette),
            div()
                .id("import-meter")
                .h(px(4.))
                .rounded_full()
                .bg(palette.border.hsla())
                .overflow_hidden()
                .child(
                    div()
                        .id("import-meter-fill")
                        .h_full()
                        .w(gpui_kit::relative(part))
                        .bg(palette.primary.hsla())
                        .probe(),
                )
                .probe()
                .into_any_element(),
            muted(
                "import-note",
                "It goes on if you close this. Threads already imported stay when you stop it.",
                palette,
            ),
            footer(
                Vec::new(),
                vec![
                    self.import_button(
                        "import-hide",
                        "Hide",
                        Variant::GhostMuted,
                        false,
                        Self::close_import,
                        cx,
                    ),
                    self.import_button(
                        "import-stop",
                        "Cancel import",
                        Variant::Outline,
                        running.stopping(),
                        |this, cx| this.app.update(cx, |app, cx| app.cancel_import(cx)),
                        cx,
                    ),
                ],
            ),
        ])
    }

    fn import_done(
        &self,
        outcome: &Outcome,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let imported = threads(outcome.imported.len());
        let summary = if outcome.cancelled {
            format!("Stopped. Imported {imported} into No project.")
        } else {
            format!("Imported {imported} into No project.")
        };
        let mut children = vec![
            div()
                .id("import-summary")
                .child(summary.clone())
                .probe_text(summary)
                .into_any_element(),
        ];
        if !outcome.failed.is_empty() {
            children.push(muted(
                "import-failed",
                format!("{} could not be imported:", threads(outcome.failed.len())),
                palette,
            ));
            let shown = outcome.failed.iter().take(FAILURES_SHOWN);
            children.push(
                div()
                    .id("import-failures")
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(text::XS.size())
                    .line_height(px(18.))
                    .children(shown.enumerate().map(|(at, (title, why))| {
                        let line = format!("{title}: {why}");
                        div()
                            .id(element_id(format!("import-failure-{at}")))
                            .child(line.clone())
                            .probe_text(line)
                    }))
                    .probe()
                    .into_any_element(),
            );
            if let Some(more) = outcome.failed.len().checked_sub(FAILURES_SHOWN)
                && more > 0
            {
                children.push(muted("import-more", format!("And {more} more."), palette));
            }
        }
        if outcome.unreadable > 0 {
            let n = outcome.unreadable;
            children.push(muted(
                "import-unreadable",
                format!(
                    "{n} message{} or parts of them could not be read and {} left out.",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "was" } else { "were" }
                ),
                palette,
            ));
        }
        children.push(footer(
            Vec::new(),
            vec![self.import_button(
                "import-done",
                "Done",
                Variant::Default,
                false,
                Self::close_import,
                cx,
            )],
        ));
        Self::import_body(children)
    }

    fn import_failed(&self, why: String, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        Self::import_body(vec![
            muted("import-nothing", "Nothing was imported.", palette),
            div()
                .id("import-error")
                .text_size(text::XS.size())
                .text_color(palette.destructive_foreground.hsla())
                .child(why.clone())
                .probe_text(why)
                .into_any_element(),
            footer(
                Vec::new(),
                vec![self.import_button(
                    "import-done",
                    "Close",
                    Variant::Outline,
                    false,
                    Self::close_import,
                    cx,
                )],
            ),
        ])
    }
}
