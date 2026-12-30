//! The Python environment selector of the thread details (CP11.4): the list the Python row opens,
//! Zed's toolchain selector rebuilt (`crates/toolchain_selector/src/toolchain_selector.rs` at
//! `dae18d9`; the behaviour, the words and the key, no code: it is GPL).
//!
//! - **Search**: a filter field ("Select a virtual environment for the project root…", or for the
//!   subproject's path), the environments the user added first (each with a trash button), then
//!   the ones found (`athena_core::python_env`, in Zed's order); each row the name and the
//!   interpreter's path, relative to the root (`.\.venv\Scripts\python.exe`). The active one has a
//!   check and is highlighted when the list opens; with none active, the suggested one (the first
//!   found) is highlighted and tagged "Suggested", without a check. `Enter` or a click picks,
//!   the suggested row too (the card runs it: [`PythonMenuEvent`]).
//! - **Add Virtual Environment** (`Ctrl+Shift+A`, Zed's): a path (an interpreter or an
//!   environment folder; typed, or Browse for a folder), resolved without running anything; then
//!   its name (prefilled) and Zed's three scopes, the suggested one selected (Global, Project,
//!   Subproject; Subproject only inside one). "Add" adds it to the list (not picked, as in Zed;
//!   a Project or Subproject one is active where nothing is picked, a Global one only where it is
//!   picked). `Escape` goes back to the list.
//!
//! Differences from Zed: Zed's path step is a file browser of the project; here a path field and
//! the system's folder dialog. Zed offers Subproject always; here it is disabled outside one.
//!
//! t3code: none (the look of the branch list, [`super::branch_menu`]).

use std::sync::Arc;

use athena_core::python_env::api::{PythonMenu, PythonResolved};
use athena_core::python_env::{Scope, Toolchain};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, PathPromptOptions, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Sizable as _, Size as KitSize,
        input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::selector;
use crate::design::{
    Button, MiddleTruncate, Palette,
    a11y::AccessibleExt as _,
    button, icons, menu,
    scroll::ScrollAreaExt as _,
    tokens::{radius, scale, text},
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::model::Backend;
use crate::theme::DesignTheme as _;

/// The list's box.
pub const WIDTH: f32 = 380.;
/// The most its rows take before they scroll.
const LIST_HEIGHT: f32 = 320.;
/// The key context of the list.
pub const CONTEXT: &str = "PythonMenu";
/// What Zed calls the kind of toolchain (`meta.term`).
pub const TERM: &str = "Virtual Environment";

gpui_kit::actions!(python_menu, [AddVirtualEnvironment]);

/// The list's key, Zed's (`toolchain::AddToolchain`). Bound at the fields too.
pub fn bind(cx: &mut App) {
    let input = format!("{CONTEXT} > Input");
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-a", AddVirtualEnvironment, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-a", AddVirtualEnvironment, Some(input.as_str())),
    ]);
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// One the user added, with where it is offered.
    Added(Toolchain, Scope),
    Found(Toolchain),
}

impl Entry {
    pub fn toolchain(&self) -> &Toolchain {
        match self {
            Entry::Added(toolchain, _) | Entry::Found(toolchain) => toolchain,
        }
    }
}

/// Zed's `relativize_path`: an interpreter under the root as `.\rest`, else as it is.
pub fn relative_path(root: &str, path: &str) -> String {
    let root = std::path::Path::new(root);
    match std::path::Path::new(path).strip_prefix(root) {
        Ok(rest) if !root.as_os_str().is_empty() => format!(".\\{}", rest.display()),
        _ => path.to_string(),
    }
}

/// The rows for what is typed: the added ones then the found ones, those whose name or path
/// matches every word (the best first within each group; with nothing typed, the order stays).
pub fn entries(menu: &PythonMenu, query: &str) -> Vec<Entry> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let score = |toolchain: &Toolchain| {
        let text = format!("{} {}", toolchain.name, relative_path(&menu.root, &toolchain.path));
        words.iter().try_fold(0, |total, word| {
            crate::palette::fuzzy(word, &text).map(|(s, _)| total + s)
        })
    };
    let mut added: Vec<(i32, Entry)> = menu
        .added
        .iter()
        .filter_map(|(t, s)| score(t).map(|n| (n, Entry::Added(t.clone(), *s))))
        .collect();
    let mut found: Vec<(i32, Entry)> = menu
        .found
        .iter()
        .filter_map(|t| score(t).map(|n| (n, Entry::Found(t.clone()))))
        .collect();
    added.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    added.into_iter().chain(found).map(|(_, e)| e).collect()
}

/// What the card does for the list.
#[derive(Clone, Debug, PartialEq)]
pub enum PythonMenuEvent {
    Chose(Toolchain),
}

impl EventEmitter<PythonMenuEvent> for PythonPicker {}

enum Load {
    Loading,
    Ready(PythonMenu),
    Failed(String),
}

/// Where the list is.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Search,
    /// "Add Virtual Environment": the path.
    Path {
        resolving: bool,
        error: Option<String>,
    },
    /// The path resolved: its name and scope.
    Name { resolved: PythonResolved, scope: Scope, error: Option<String> },
}

/// The open list.
pub struct PythonPicker {
    backend: Arc<dyn Backend>,
    session: String,
    search: Entity<InputState>,
    path: Entity<InputState>,
    name: Entity<InputState>,
    load: Load,
    step: Step,
    highlight: usize,
    scroll: ScrollHandle,
    /// The field of the step takes the keyboard at the next frame.
    focus: bool,
    adding: bool,
    /// Text for the path and name fields at the next frame (setting a field needs the window).
    pending_path: Option<String>,
    pending_name: Option<String>,
    pending_placeholder: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl PythonPicker {
    /// The list of thread `session`'s environments, read in the background (the search).
    pub fn new(
        backend: Arc<dyn Backend>,
        session: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder(format!("Select a {}…", TERM.to_lowercase()))
        });
        let path = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Path to a Python interpreter or an environment folder")
        });
        let name = cx.new(|cx| InputState::new(window, cx).context_menu(false));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.highlight = 0;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.activate(this.highlight, cx),
                _ => {}
            }),
            cx.subscribe(&path, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.resolve(cx);
                }
            }),
            cx.subscribe(&name, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.add(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        let mut picker = Self {
            backend,
            session,
            search,
            path,
            name,
            load: Load::Loading,
            step: Step::Search,
            highlight: 0,
            scroll: ScrollHandle::new(),
            focus: true,
            adding: false,
            pending_path: None,
            pending_name: None,
            pending_placeholder: None,
            _subscriptions: subscriptions,
        };
        picker.read(true, cx);
        picker
    }

    /// Reads the lists; `at_active`: the highlight goes to the chosen one (Zed opens there).
    fn read(&mut self, at_active: bool, cx: &mut Context<Self>) {
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move { backend.python_menu(&session) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.load = match read {
                    Ok(menu) => Load::Ready(menu),
                    Err(why) => Load::Failed(why),
                };
                if let Load::Ready(menu) = &this.load {
                    this.pending_placeholder = Some(menu.placeholder.clone());
                }
                if at_active {
                    // At the active one, else the suggested one (Zed opens at the active).
                    this.highlight = this.active_index(cx).unwrap_or(0);
                    this.scroll.scroll_to_item(this.highlight);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn active_index(&self, cx: &App) -> Option<usize> {
        let Load::Ready(menu) = &self.load else {
            return None;
        };
        let active = menu.active.as_ref().or(menu.suggested.as_ref())?;
        self.rows(cx).iter().position(|e| e.toolchain().same(active))
    }

    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    pub fn path_field(&self) -> &Entity<InputState> {
        &self.path
    }

    pub fn name_field(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    /// The rows shown now.
    pub fn rows(&self, cx: &App) -> Vec<Entry> {
        match &self.load {
            Load::Ready(menu) => entries(menu, &self.search.read(cx).value()),
            _ => Vec::new(),
        }
    }

    pub fn highlight(&self) -> usize {
        self.highlight
    }

    fn step_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.rows(cx).len();
        if count == 0 || self.step != Step::Search {
            return;
        }
        self.highlight = (self.highlight as isize + by).rem_euclid(count as isize) as usize;
        self.scroll.scroll_to_item(self.highlight);
        cx.notify();
    }

    /// Chooses row `ix`.
    pub fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.step != Step::Search {
            return;
        }
        if let Some(entry) = self.rows(cx).get(ix) {
            cx.emit(PythonMenuEvent::Chose(entry.toolchain().clone()));
        }
    }

    /// "Add Virtual Environment": the path step.
    pub fn start_add(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Path {
            resolving: false,
            error: None,
        };
        self.focus = true;
        cx.notify();
    }

    /// Back to the list (Escape in the add steps).
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Search;
        self.focus = true;
        cx.notify();
    }

    /// The system's folder dialog for the path field.
    pub fn browse(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose the environment's folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.set_path(&folder.display().to_string(), cx);
                    this.resolve(cx);
                });
            }
        })
        .detach();
    }

    /// Puts `text` in the path field (Browse, the gallery), at the next frame.
    pub fn set_path(&mut self, text: &str, cx: &mut Context<Self>) {
        self.pending_path = Some(text.to_string());
        cx.notify();
    }

    /// Resolves the path field (files only, in the background); then the name step.
    pub fn resolve(&mut self, cx: &mut Context<Self>) {
        if matches!(self.step, Step::Path { resolving: true, .. }) {
            return;
        }
        let path = self
            .pending_path
            .clone()
            .unwrap_or_else(|| self.path.read(cx).value().to_string());
        self.step = Step::Path {
            resolving: true,
            error: None,
        };
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let resolved = cx
                .background_spawn(async move { backend.python_resolve(&session, &path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.step = match resolved {
                    Ok(resolved) => {
                        this.pending_name = Some(resolved.toolchain.name.clone());
                        let scope = resolved.scope;
                        Step::Name {
                            resolved,
                            scope,
                            error: None,
                        }
                    }
                    Err(why) => Step::Path {
                        resolving: false,
                        error: Some(why),
                    },
                };
                this.focus = true;
                cx.notify();
            });
        })
        .detach();
    }

    /// Picks a scope in the name step (Subproject only inside one).
    pub fn select_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if let Step::Name {
            resolved,
            scope: chosen,
            ..
        } = &mut self.step
            && (scope != Scope::Subproject || resolved.in_subproject)
        {
            *chosen = scope;
            // The name keeps the keyboard: Enter adds.
            self.focus = true;
            cx.notify();
        }
    }

    /// "Add": the environment under the name typed, then back to the list (it is not chosen).
    pub fn add(&mut self, cx: &mut Context<Self>) {
        let Step::Name { resolved, scope, .. } = &self.step else {
            return;
        };
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() || self.adding {
            return;
        }
        let (toolchain, scope) = (resolved.toolchain.clone(), *scope);
        self.adding = true;
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let added = cx
                .background_spawn(async move { backend.python_add(&session, toolchain, &name, scope) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.adding = false;
                match added {
                    Ok(_) => {
                        this.step = Step::Search;
                        this.focus = true;
                        this.read(false, cx);
                    }
                    Err(why) => {
                        if let Step::Name { error, .. } = &mut this.step {
                            *error = Some(why);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The trash button of an added one.
    pub fn remove(&mut self, toolchain: Toolchain, scope: Scope, cx: &mut Context<Self>) {
        if let Load::Ready(menu) = &mut self.load {
            menu.added.retain(|(t, s)| !(t.same(&toolchain) && *s == scope));
        }
        let count = self.rows(cx).len();
        self.highlight = self.highlight.min(count.saturating_sub(1));
        cx.notify();
        let (backend, session) = (self.backend.clone(), self.session.clone());
        cx.spawn(async move |this, cx| {
            let removed = cx
                .background_spawn(async move { backend.python_remove(&session, &toolchain, scope) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(why) = removed {
                    this.load = Load::Failed(why);
                }
                // The chosen one may have gone with it.
                this.read(false, cx);
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, ix: usize, entry: Entry, root: &str, active: Option<&Toolchain>, suggested: Option<&Toolchain>, palette: &Palette, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let lit = ix == self.highlight;
        let muted = palette.muted_foreground.hsla();
        let toolchain = entry.toolchain().clone();
        let current = active.is_some_and(|a| a.same(&toolchain));
        // Found, nothing picked: offered, not active (no check; a pick of it activates it).
        let offered = !current && suggested.is_some_and(|s| s.same(&toolchain));
        let path = relative_path(root, &toolchain.path);
        let name = format!(
            "{}{}",
            toolchain.name,
            if current {
                ", current"
            } else if offered {
                ", suggested, not active"
            } else {
                ""
            }
        );
        let fill = palette.accent.hsla();
        let this = cx.entity();
        let hover_this = this.clone();
        let click_this = this.clone();
        div()
            .id(ElementId::Name(format!("python-row-{ix}").into()))
            .control(gpui_kit::Role::Button, name, palette.ring.hsla())
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_w_0()
            .px(px(8.))
            .py(px(4.))
            .rounded(menu::LIST.row_radius())
            .cursor_pointer()
            .when(lit, move |d| d.bg(fill))
            .on_hover(move |over, _, cx| {
                if *over {
                    hover_this.update(cx, |this, cx| {
                        this.highlight = ix;
                        cx.notify();
                    });
                }
            })
            .on_click(move |_, _, cx| {
                click_this.update(cx, |this, cx| this.activate(ix, cx));
            })
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(14.))
                    .text_color(palette.primary.hsla())
                    .when(current, |d| {
                        d.child(icons::icon(IconName::Check).with_size(KitSize::Size(px(14.))))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("python-name")
                            .truncate()
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .child(SharedString::from(toolchain.name.clone()))
                            .probe_text(toolchain.name.clone()),
                    )
                    .child(
                        div()
                            .id("python-path")
                            .flex()
                            .min_w_0()
                            .text_size(text::XS.size())
                            .line_height(text::XS.line_height())
                            .text_color(muted)
                            .child(MiddleTruncate::new("path", path))
                            .probe(),
                    ),
            )
            .when(offered, |row| {
                row.child(
                    div()
                        .id("python-suggested")
                        .flex_shrink_0()
                        .text_size(text::XS.size())
                        .text_color(muted)
                        .child("Suggested")
                        .probe_text("Suggested"),
                )
            })
            .when_some(
                match &entry {
                    Entry::Added(_, scope) => Some(*scope),
                    Entry::Found(_) => None,
                },
                |row, scope| {
                    let this = this.clone();
                    let gone = toolchain.clone();
                    row.child(
                        div()
                            .id("python-scope")
                            .flex_shrink_0()
                            .text_size(text::XS.size())
                            .text_color(muted)
                            .child(scope.label())
                            .probe_text(scope.label()),
                    )
                    .child(
                        div()
                            .id("python-delete")
                            .control(
                                gpui_kit::Role::Button,
                                format!("Remove {}", toolchain.name),
                                palette.ring.hsla(),
                            )
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .size(px(24.))
                            .rounded(radius::MD)
                            .text_color(muted)
                            .hover({
                                let ink = palette.error_foreground.hsla();
                                move |s| s.text_color(ink)
                            })
                            .tip(|window, cx| {
                                crate::design::tooltip::view("Remove".into(), None, window, cx)
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let gone = gone.clone();
                                this.update(cx, |this, cx| this.remove(gone, scope, cx));
                            })
                            .child(icons::icon(IconName::Trash).with_size(KitSize::Size(px(14.))))
                            .probe(),
                    )
                },
            )
            .probe()
            .into_any_element()
    }

    fn search_view(&mut self, palette: &Palette, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let muted = palette.muted_foreground.hsla();
        let entries = self.rows(cx);
        let (root, active, suggested) = match &self.load {
            Load::Ready(menu) => (menu.root.clone(), menu.active.clone(), menu.suggested.clone()),
            _ => (String::new(), None, None),
        };
        let status = match &self.load {
            Load::Loading => Some("Looking for environments…".to_string()),
            Load::Failed(why) => Some(why.clone()),
            Load::Ready(_) if entries.is_empty() => Some(format!("No {} found", TERM.to_lowercase())),
            Load::Ready(_) => None,
        };
        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(ix, entry)| self.row(ix, entry, &root, active.as_ref(), suggested.as_ref(), palette, cx))
            .collect();
        let add = cx.entity();
        vec![
            field("python-search", &self.search, "Filter Python environments", palette),
            selector::list_inset(div().id("python-list"))
                .flex()
                .flex_col()
                .max_h(px(LIST_HEIGHT))
                .scroll_area(&self.scroll)
                .children(rows)
                .when_some(status, |list, status| list.child(note("python-status", status, muted)))
                .probe()
                .into_any_element(),
            footer(
                Button::new("python-add", format!("Add {TERM}"))
                    .variant(button::Variant::Outline)
                    .size(button::Size::Xs)
                    .tooltip(format!("Add {TERM} (Ctrl+Shift+A)"))
                    .on_click(move |_, _, cx| add.update(cx, |this, cx| this.start_add(cx))),
                palette,
            ),
        ]
    }

    fn path_view(&self, resolving: bool, error: Option<&str>, palette: &Palette, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let (browse, go) = (cx.entity(), cx.entity());
        // The step's title (Zed's prompt) above the field, so the field is the one line to type
        // in; the row under it holds the buttons, and "Resolving…" while that runs.
        vec![
            note("python-path-label", format!("Select {TERM} Path"), palette.muted_foreground.hsla()),
            field("python-path-field", &self.path, "Path of the environment", palette),
            div()
                .id("python-path-step")
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .child(note(
                    "python-path-status",
                    if resolving {
                        format!("Resolving the {}…", TERM.to_lowercase())
                    } else {
                        String::new()
                    },
                    palette.muted_foreground.hsla(),
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            Button::new("python-browse", "Browse…")
                                .variant(button::Variant::Outline)
                                .size(button::Size::Xs)
                                .on_click(move |_, _, cx| browse.update(cx, |this, cx| this.browse(cx))),
                        )
                        .child(
                            Button::new("python-resolve", "Next")
                                .variant(button::Variant::Default)
                                .size(button::Size::Xs)
                                .disabled(resolving)
                                .on_click(move |_, _, cx| go.update(cx, |this, cx| this.resolve(cx))),
                        ),
                )
                .probe()
                .into_any_element(),
        ]
        .into_iter()
        .chain(error.map(|why| note("python-path-error", why.to_string(), palette.error_foreground.hsla())))
        .collect()
    }

    fn name_view(
        &self,
        resolved: &PythonResolved,
        selected: Scope,
        error: Option<&str>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let muted = palette.muted_foreground.hsla();
        let empty = self.name.read(cx).value().trim().is_empty();
        // Zed's order.
        let scopes = [Scope::Global, Scope::Project, Scope::Subproject];
        let rows: Vec<_> = scopes
            .into_iter()
            .map(|scope| {
                let enabled = scope != Scope::Subproject || resolved.in_subproject;
                let lit = scope == selected;
                let this = cx.entity();
                let fill = palette.accent.hsla();
                div()
                    .id(ElementId::Name(format!("python-scope-{}", scope.label().to_lowercase()).into()))
                    .control(
                        gpui_kit::Role::Button,
                        format!("{}: {}{}", scope.label(), scope.description(), if lit { ", selected" } else { "" }),
                        palette.ring.hsla(),
                    )
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(menu::LIST.row_radius())
                    .when(lit, move |d| d.bg(fill))
                    .when(!enabled, |d| d.opacity(0.5))
                    .when(enabled, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.select_scope(scope, cx));
                        })
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(text::SM.size())
                            .child(scope.label()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(text::XS.size())
                            .text_color(muted)
                            .child(scope.description()),
                    )
                    .probe()
                    .into_any_element()
            })
            .collect();
        let add = cx.entity();
        let mut view = vec![
            field("python-name-field", &self.name, "Name of the environment", palette),
            note("python-scope-label", "Scope", muted),
            selector::list_inset(div().id("python-scopes"))
                .flex()
                .flex_col()
                .children(rows)
                .probe()
                .into_any_element(),
        ];
        if let Some(why) = error {
            view.push(note("python-add-error", why.to_string(), palette.error_foreground.hsla()));
        }
        view.push(footer(
            Button::new("python-add-confirm", "Add")
                .variant(button::Variant::Default)
                .size(button::Size::Xs)
                .disabled(empty || self.adding)
                .tooltip("Add (Enter)")
                .on_click(move |_, _, cx| add.update(cx, |this, cx| this.add(cx))),
            palette,
        ));
        view
    }
}

/// A field on top of the box.
fn field(id: &'static str, state: &Entity<InputState>, label: &'static str, palette: &Palette) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .px(px(8.))
        .py(px(6.))
        .border_b_1()
        .border_color(palette.border.hsla())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(state).aria_label(label).appearance(false).bordered(false)),
        )
        .probe()
        .into_any_element()
}

/// The footer: a hairline and the button at the right (Zed's).
fn footer(button: impl IntoElement, palette: &Palette) -> gpui_kit::AnyElement {
    div()
        .id("python-footer")
        .flex()
        .justify_end()
        .px(px(8.))
        .py(px(6.))
        .border_t_1()
        .border_color(palette.border.hsla())
        .child(button)
        .probe()
        .into_any_element()
}

/// A line of the list that is not a row.
fn note(id: &'static str, words: impl Into<SharedString>, ink: gpui_kit::Hsla) -> gpui_kit::AnyElement {
    let words: SharedString = words.into();
    div()
        .id(id)
        .px(px(8.))
        .py(px(6.))
        .text_size(text::XS.size())
        .line_height(text::XS.line_height())
        .text_color(ink)
        .child(words)
        .probe()
        .into_any_element()
}

impl Render for PythonPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(text) = self.pending_path.take() {
            self.path.update(cx, |path, cx| path.set_value(text, window, cx));
        }
        if let Some(text) = self.pending_placeholder.take() {
            self.search.update(cx, |search, cx| search.set_placeholder(text, window, cx));
        }
        if let Some(text) = self.pending_name.take() {
            self.name.update(cx, |name, cx| name.set_value(text, window, cx));
        }
        if self.focus {
            self.focus = false;
            let field = match self.step {
                Step::Search => &self.search,
                Step::Path { .. } => &self.path,
                Step::Name { .. } => &self.name,
            };
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        let palette = cx.design_theme().palette;
        let body = match self.step.clone() {
            Step::Search => self.search_view(&palette, cx),
            Step::Path { resolving, error } => self.path_view(resolving, error.as_deref(), &palette, cx),
            Step::Name { resolved, scope, error } => {
                self.name_view(&resolved, scope, error.as_deref(), &palette, cx)
            }
        };
        // Wider with a larger text size: the search's hint cannot wrap or end in "…" (CP12.14).
        let factor = scale::factor(scale::Kind::Ui).max(1.);
        let fits = f32::from(window.viewport_size().width) - 32.;
        selector::panel("python-menu", (WIDTH * factor).min(fits).round(), &palette)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &AddVirtualEnvironment, _, cx| {
                if this.step == Step::Search {
                    this.start_add(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.step != Step::Search {
                    cx.stop_propagation();
                    this.back(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.step == Step::Search {
                    cx.stop_propagation();
                    this.step_by(-1, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.step == Step::Search {
                    cx.stop_propagation();
                    this.step_by(1, cx);
                }
            }))
            .children(body)
            .probe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toolchain(name: &str, path: &str) -> Toolchain {
        Toolchain {
            name: name.into(),
            path: path.into(),
            environment: Default::default(),
        }
    }

    #[test]
    fn paths_under_the_root_read_from_it() {
        assert_eq!(
            relative_path(r"C:\code\proj", r"C:\code\proj\.venv\Scripts\python.exe"),
            r".\.venv\Scripts\python.exe"
        );
        assert_eq!(
            relative_path(r"C:\code\proj", r"C:\miniconda3\python.exe"),
            r"C:\miniconda3\python.exe"
        );
    }

    #[test]
    fn added_ones_come_first_and_every_word_must_match() {
        let menu = PythonMenu {
            root: r"C:\p".into(),
            added: vec![(toolchain("Tools env", r"C:\p\tools\python.exe"), Scope::Project)],
            found: vec![
                toolchain("Python 3.12.1 (p; uv)", r"C:\p\.venv\Scripts\python.exe"),
                toolchain("Python 3.11.9 (ml; Conda)", r"C:\conda\envs\ml\python.exe"),
            ],
            ..PythonMenu::default()
        };
        let names = |q: &str| -> Vec<String> {
            entries(&menu, q).iter().map(|e| e.toolchain().name.clone()).collect()
        };
        assert_eq!(
            names(""),
            ["Tools env", "Python 3.12.1 (p; uv)", "Python 3.11.9 (ml; Conda)"]
        );
        assert_eq!(names("conda ml"), ["Python 3.11.9 (ml; Conda)"]);
        assert!(matches!(entries(&menu, "")[0], Entry::Added(_, Scope::Project)));
        assert!(names("nothing-like-it").is_empty());
    }
}
