//! The branch selector of the thread details (CP11.3): the list the branch row opens. A filter
//! field on top (with the All / Local / Remote toggle beside it), the local branches then the
//! remote ones, each with its last commit's age and subject, the current one marked; `Enter` or a
//! click checks one out; a text that names no branch offers to create it, from `HEAD`
//! or from the default branch; a local branch other than the current one can be deleted, forced
//! only after a second confirm. The list reads and deletes by itself; a checkout is the card's
//! ([`BranchMenuEvent`]), which shows how it went in the row.
//!
//! The behaviour, the words and the keys (`Ctrl+Shift+Backspace`, `Ctrl+Shift+I`, `Ctrl+Enter`)
//! follow Zed's branch picker (`crates/git_ui/src/branch_picker.rs`
//! at `dae18d9`); no code is copied from it (it is GPL). Differences: a forced delete is only ever
//! the answer to the question a delete git refused as not fully merged asks, in the list (Zed also
//! has a key that forces at once), and a branch made "from" the default branch does not track it (Push would refuse a branch whose upstream has another name).
//!
//! t3code: none (the look of the composer's menus, [`crate::design::menu`]).

use crate::design::tokens::TextWeight as _;
use std::sync::Arc;

use athena_core::git::{Branch, Branches, DeleteError};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Sizable as _, Size as KitSize,
        input::{Input, InputEvent, InputState, MoveDown, MoveUp},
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
    tokens::{radius, text},
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::model::Backend;
use crate::sidebar::data::relative_time;
use crate::theme::DesignTheme as _;

/// The list's box.
pub const WIDTH: f32 = 360.;
/// The most its rows take before they scroll.
const LIST_HEIGHT: f32 = 320.;
/// How many branches are drawn at once (the filter narrows the rest).
const SHOWN: usize = 200;
/// The key context of the list.
pub const CONTEXT: &str = "BranchMenu";

gpui_kit::actions!(
    branch_menu,
    [DeleteBranch, CycleBranchFilter]
);

/// The list's keys, Zed's. Bound at the filter field too: they go before the field's own.
pub fn bind(cx: &mut App) {
    let input = format!("{CONTEXT} > Input");
    let mut bindings = Vec::new();
    for context in [CONTEXT, input.as_str()] {
        bindings.push(KeyBinding::new("ctrl-shift-backspace", DeleteBranch, Some(context)));
        bindings.push(KeyBinding::new("ctrl-shift-i", CycleBranchFilter, Some(context)));
    }
    cx.bind_keys(bindings);
}

/// Which branches are listed (Zed's filter), kept for the app's run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Local,
    Remote,
}

impl Filter {
    pub fn next(self) -> Self {
        match self {
            Filter::All => Filter::Local,
            Filter::Local => Filter::Remote,
            Filter::Remote => Filter::All,
        }
    }

    /// What the toggle says.
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Local => "Local",
            Filter::Remote => "Remote",
        }
    }
}

#[derive(Default)]
struct LastFilter(Filter);

impl gpui_kit::Global for LastFilter {}

/// Whose repository a list is about: a thread's folder, or, on the new-thread screen (CP12.10),
/// the folder of the project the thread will be in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Thread(String),
    Project(String),
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Branch(Branch),
    /// "Create branch <name>": the filter names none.
    Create(String),
}

/// The rows for what is typed: the branches the filter keeps, those matching every word of the
/// query (the best first, local ones before remote ones), and, when the text is no branch's name,
/// the row that creates it (spaces become dashes, as in Zed).
pub fn entries(branches: &[Branch], query: &str, filter: Filter) -> Vec<Entry> {
    let query = query.trim();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(i32, &Branch)> = branches
        .iter()
        .filter(|b| match filter {
            Filter::All => true,
            Filter::Local => !b.remote,
            Filter::Remote => b.remote,
        })
        .filter_map(|b| {
            words
                .iter()
                .try_fold(0, |score, word| {
                    crate::palette::fuzzy(word, &b.name).map(|(s, _)| score + s)
                })
                .map(|score| (score, b))
        })
        .collect();
    // Stable: with nothing typed the core's order stays.
    found.sort_by_key(|(score, b)| (b.remote, std::cmp::Reverse(*score)));
    let mut rows: Vec<Entry> = found.into_iter().map(|(_, b)| Entry::Branch(b.clone())).collect();
    let name = query.replace(' ', "-");
    if !name.is_empty()
        && !name.starts_with('-')
        && !branches.iter().any(|b| b.name == query || b.name == name)
    {
        rows.push(Entry::Create(name));
    }
    rows
}

/// What the card does for the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchMenuEvent {
    Switch { name: String, remote: bool },
    Create { name: String, base: Option<String> },
    /// Nothing to do but close (the current branch was picked).
    Dismiss,
}

impl EventEmitter<BranchMenuEvent> for BranchMenu {}

enum Load {
    Loading,
    Ready(Branches),
    Failed(String),
}

/// The open list.
pub struct BranchMenu {
    backend: Arc<dyn Backend>,
    place: Place,
    now_ms: i64,
    search: Entity<InputState>,
    load: Load,
    filter: Filter,
    highlight: usize,
    scroll: ScrollHandle,
    /// The branch whose forced delete waits for its confirm.
    confirm: Option<String>,
    /// Why the last delete did not happen.
    error: Option<String>,
    deleting: bool,
    /// The filter field took the keyboard (once, at the first frame).
    focused: bool,
    _subscription: Subscription,
}

impl BranchMenu {
    /// The list of `place`'s repository, read in the background.
    pub fn new(
        backend: Arc<dyn Backend>,
        place: Place,
        now_ms: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Switch or type to create a branch…")
        });
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.highlight = 0;
                this.confirm = None;
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
            // Ctrl+Enter creates from the default branch (Zed's secondary confirm).
            InputEvent::PressEnter { secondary, .. } => {
                this.activate(this.highlight, *secondary, cx)
            }
            _ => {}
        });
        let filter = cx.default_global::<LastFilter>().0;
        let mut menu = Self {
            backend,
            place,
            now_ms,
            search,
            load: Load::Loading,
            filter,
            highlight: 0,
            scroll: ScrollHandle::new(),
            confirm: None,
            error: None,
            deleting: false,
            focused: false,
            _subscription: subscription,
        };
        menu.read(cx);
        menu
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let (backend, place) = (self.backend.clone(), self.place.clone());
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    match &place {
                        Place::Thread(session) => backend.branches(session),
                        Place::Project(project) => backend.project_branches(project),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.load = match read {
                    Ok(branches) => Load::Ready(branches),
                    Err(why) => Load::Failed(why),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The filter field.
    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The rows shown now.
    pub fn rows(&self, cx: &App) -> Vec<Entry> {
        let Load::Ready(found) = &self.load else {
            return Vec::new();
        };
        let mut rows = entries(&found.branches, &self.search.read(cx).value(), self.filter);
        if rows.len() > SHOWN {
            // The create row, if any, stays.
            let create = rows.pop_if(|row| matches!(row, Entry::Create(_)));
            rows.truncate(SHOWN);
            rows.extend(create);
        }
        rows
    }

    fn default_branch(&self) -> Option<&str> {
        match &self.load {
            Load::Ready(found) => found.default_branch.as_deref(),
            _ => None,
        }
    }

    /// The branch whose forced delete waits for its confirm.
    pub fn confirming(&self) -> Option<&str> {
        self.confirm.as_deref()
    }

    /// Why the last delete did not happen.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn cycle_filter(&mut self, cx: &mut Context<Self>) {
        self.filter = self.filter.next();
        cx.default_global::<LastFilter>().0 = self.filter;
        self.highlight = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.rows(cx).len();
        if count == 0 {
            return;
        }
        self.highlight = (self.highlight as isize + by).rem_euclid(count as isize) as usize;
        self.scroll.scroll_to_item(self.highlight);
        cx.notify();
    }

    /// Picks row `ix`; `from_default` creates from the default branch instead of `HEAD`.
    pub fn activate(&mut self, ix: usize, from_default: bool, cx: &mut Context<Self>) {
        // A question is open: only its buttons answer it.
        if self.confirm.is_some() || self.deleting {
            return;
        }
        let Some(entry) = self.rows(cx).get(ix).cloned() else {
            return;
        };
        cx.emit(match entry {
            Entry::Branch(branch) if branch.current => BranchMenuEvent::Dismiss,
            Entry::Branch(branch) => BranchMenuEvent::Switch {
                name: branch.name,
                remote: branch.remote,
            },
            Entry::Create(name) => BranchMenuEvent::Create {
                name,
                base: self
                    .default_branch()
                    .filter(|_| from_default)
                    .map(str::to_string),
            },
        });
    }

    fn delete_highlighted(&mut self, cx: &mut Context<Self>) {
        if let Some(Entry::Branch(branch)) = self.rows(cx).get(self.highlight).cloned() {
            self.delete(&branch, cx);
        }
    }

    /// Deletes a local branch that is not the current one (never forced: see
    /// [`Self::force_delete`]).
    pub fn delete(&mut self, branch: &Branch, cx: &mut Context<Self>) {
        if branch.remote || branch.current {
            return;
        }
        self.delete_named(branch.name.clone(), false, cx);
    }

    fn delete_named(&mut self, name: String, force: bool, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        self.deleting = true;
        self.confirm = None;
        self.error = None;
        cx.notify();
        let (backend, place) = (self.backend.clone(), self.place.clone());
        cx.spawn(async move |this, cx| {
            let branch = name.clone();
            let made = cx
                .background_spawn(async move {
                    match &place {
                        Place::Thread(session) => backend.delete_branch(session, &branch, force),
                        Place::Project(project) => {
                            backend.delete_project_branch(project, &branch, force)
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = false;
                match made {
                    Ok(()) => {
                        if let Load::Ready(found) = &mut this.load {
                            found.branches.retain(|b| b.remote || b.name != name);
                        }
                        let count = this.rows(cx).len();
                        this.highlight = this.highlight.min(count.saturating_sub(1));
                    }
                    Err(DeleteError::NotMerged) => this.confirm = Some(name),
                    Err(DeleteError::Failed(why)) => this.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The confirm's "Force delete".
    pub fn force_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.confirm.clone() {
            self.delete_named(name, true, cx);
        }
    }

    /// The confirm's "Cancel".
    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }

    fn row(
        &self,
        ix: usize,
        entry: Entry,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let lit = ix == self.highlight;
        let muted = palette.muted_foreground.hsla();
        let (glyph, title, meta, name, current, deletable) = match &entry {
            Entry::Branch(b) => {
                let age = relative_time(self.now_ms, b.committed.saturating_mul(1000));
                let glyph = if b.current {
                    IconName::Check
                } else if b.remote {
                    IconName::Server
                } else {
                    IconName::GitBranch
                };
                let kind = if b.current {
                    ", current"
                } else if b.remote {
                    ", remote"
                } else {
                    ""
                };
                (
                    glyph,
                    b.name.clone(),
                    format!("{age} · {}", b.subject),
                    format!("Branch {}{kind}", b.name),
                    b.current,
                    !b.remote && !b.current,
                )
            }
            Entry::Create(name) => {
                let head = match &self.load {
                    Load::Ready(found) => found
                        .branches
                        .iter()
                        .find(|b| b.current)
                        .map(|b| b.name.clone()),
                    _ => None,
                };
                (
                    IconName::Plus,
                    format!("Create branch {name}"),
                    format!("Based off {}", head.as_deref().unwrap_or("the current commit")),
                    format!("Create branch {name}"),
                    false,
                    false,
                )
            }
        };
        let creating = matches!(entry, Entry::Create(_));
        let from_default = self.default_branch().filter(|_| creating).map(str::to_string);
        let fill = palette.accent.hsla();
        let this = cx.entity();
        let hover_this = this.clone();
        let click_this = this.clone();
        div()
            .id(ElementId::Name(format!("branch-row-{ix}").into()))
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
                click_this.update(cx, |this, cx| this.activate(ix, false, cx));
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(if current { palette.primary.hsla() } else { muted })
                    .child(icons::icon(glyph).with_size(KitSize::Size(px(14.)))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("branch-name")
                            .flex()
                            .weight_medium()
                            .min_w_0()
                            .text_size(text::SM.size())
                            .line_height(text::SM.line_height())
                            .child(MiddleTruncate::new("name", title))
                            .probe(),
                    )
                    .child(
                        div()
                            .id("branch-meta")
                            .truncate()
                            .text_size(text::XS.size())
                            .line_height(text::XS.line_height())
                            .text_color(muted)
                            .child(SharedString::from(meta)),
                    ),
            )
            .when_some(from_default, |row, base| {
                let this = this.clone();
                row.child(
                    Button::new("branch-from-default", format!("from {base}"))
                        .variant(button::Variant::Outline)
                        .size(button::Size::Xs)
                        .tooltip(format!("Create new from {base} (Ctrl+Enter)"))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            this.update(cx, |this, cx| this.activate(ix, true, cx));
                        }),
                )
            })
            .when(deletable && lit, |row| {
                let Entry::Branch(branch) = entry.clone() else {
                    return row;
                };
                let this = this.clone();
                row.child(
                    div()
                        .id("branch-delete")
                        .control(
                            gpui_kit::Role::Button,
                            format!("Delete branch {}", branch.name),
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
                            crate::design::tooltip::view(
                                "Delete branch (Ctrl+Shift+Backspace)".into(),
                                None,
                                window,
                                cx,
                            )
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            this.update(cx, |this, cx| this.delete(&branch, cx));
                        })
                        .child(icons::icon(IconName::Trash).with_size(KitSize::Size(px(14.))))
                        .probe(),
                )
            })
            .probe()
            .into_any_element()
    }
}

/// A line of the list that is not a row.
fn note(id: &'static str, words: impl Into<SharedString>, ink: gpui_kit::Hsla) -> gpui_kit::AnyElement {
    let words: SharedString = words.into();
    // Git's messages have lines: not `probe_text`, which shapes one.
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

impl Render for BranchMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            self.search.update(cx, |search, cx| search.focus(window, cx));
        }
        let palette = cx.design_theme().palette;
        let muted = palette.muted_foreground.hsla();
        let entries = self.rows(cx);
        let status = match &self.load {
            Load::Loading => Some("Loading branches…".to_string()),
            Load::Failed(why) => Some(why.clone()),
            Load::Ready(_) if entries.is_empty() => Some("No branches found".to_string()),
            Load::Ready(_) => None,
        };
        let count = entries.len();
        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(ix, entry)| self.row(ix, entry, &palette, cx))
            .collect();
        let confirm = self.confirm.clone().map(|name| {
            let (force, cancel) = (cx.entity(), cx.entity());
            div()
                .id("branch-confirm")
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(palette.border.hsla())
                .child(note(
                    "branch-confirm-text",
                    format!("Branch \"{name}\" is not fully merged. Force delete it?"),
                    palette.foreground.hsla(),
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("branch-confirm-cancel", "Cancel")
                                .variant(button::Variant::Outline)
                                .size(button::Size::Xs)
                                .on_click(move |_, _, cx| {
                                    cancel.update(cx, |this, cx| this.cancel_delete(cx));
                                }),
                        )
                        .child(
                            Button::new("branch-confirm-force", "Force delete")
                                .variant(button::Variant::Destructive)
                                .size(button::Size::Xs)
                                .on_click(move |_, _, cx| {
                                    force.update(cx, |this, cx| this.force_delete(cx));
                                }),
                        ),
                )
                .probe()
        });
        let toggle = cx.entity();
        let filter = self.filter;
        selector::panel("branch-menu", WIDTH, &palette)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &DeleteBranch, _, cx| this.delete_highlighted(cx)))
            .on_action(cx.listener(|this, _: &CycleBranchFilter, _, cx| this.cycle_filter(cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.step(-1, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.step(1, cx);
            }))
            .child(
                div()
                    .id("branch-search")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(palette.border.hsla())
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .aria_label("Filter branches")
                                .appearance(false)
                                .bordered(false),
                        ),
                    )
                    .child(
                        Button::new("branch-filter", filter.label())
                            .variant(button::Variant::GhostMuted)
                            .size(button::Size::Xs)
                            .tooltip(format!("{} branches (Ctrl+Shift+I)", filter.label()))
                            .on_click(move |_, _, cx| {
                                toggle.update(cx, |this, cx| this.cycle_filter(cx));
                            }),
                    )
                    .probe(),
            )
            .children(confirm)
            .children(
                self.error
                    .clone()
                    .map(|why| note("branch-menu-error", why, palette.error_foreground.hsla())),
            )
            .child(
                selector::list_inset(div().id("branch-list"))
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .scroll_area(&self.scroll)
                    .children(rows)
                    .when_some(status, |list, status| {
                        list.child(note("branch-status", status, muted))
                    })
                    .when(count > SHOWN, |list| {
                        list.child(note("branch-more", "Type to see more", muted))
                    })
                    .probe(),
            )
            .probe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, remote: bool) -> Branch {
        Branch {
            name: name.into(),
            remote,
            current: name == "main",
            committed: 0,
            subject: String::new(),
        }
    }

    fn names(rows: Vec<Entry>) -> Vec<String> {
        rows.into_iter()
            .map(|row| match row {
                Entry::Branch(b) => b.name,
                Entry::Create(name) => format!("+{name}"),
            })
            .collect()
    }

    #[test]
    fn the_rows_keep_their_order_match_every_word_and_offer_a_new_name() {
        let all = [
            branch("main", false),
            branch("feature/search-box", false),
            branch("origin/search", true),
        ];
        assert_eq!(
            names(entries(&all, "  ", Filter::All)),
            ["main", "feature/search-box", "origin/search"]
        );
        assert_eq!(names(entries(&all, "", Filter::Local)), ["main", "feature/search-box"]);
        assert_eq!(names(entries(&all, "", Filter::Remote)), ["origin/search"]);
        // Local before remote, whatever the score; spaces become dashes in the new name.
        assert_eq!(
            names(entries(&all, "sea box", Filter::All)),
            ["feature/search-box", "+sea-box"]
        );
        // A branch's name, typed with spaces too, offers nothing; nor does a name like an option.
        assert_eq!(names(entries(&all, "main", Filter::All)), ["main"]);
        assert!(!names(entries(&all, "feature/search box", Filter::All)).contains(&"+feature/search-box".to_string()));
        assert!(entries(&all, "-f", Filter::All).iter().all(|r| !matches!(r, Entry::Create(_))));
    }
}
