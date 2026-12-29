//! The open tabs of Settings ▸ General ▸ "Show threads as tabs" (CP11.5), with no GPUI in them:
//! which threads are open as tabs and in what order, which one is active, the preview tab, the
//! pinned ones, the most recent order `Ctrl+Tab` walks, the closed tabs `Ctrl+Shift+T` reopens and
//! the back and forward history of the bar's arrows. The workspace drives it
//! ([`crate::workspace::Workspace`]) and keeps its persistent part in `native-ui.json`.
//!
//! The behaviour is Zed's pane (`crates/workspace/src/pane.rs`, read at `dae18d9`; GPL, so
//! replicated here, not copied):
//!
//! - **The preview tab.** Opening a thread that has no tab (a click in the sidebar, the palette, a
//!   toast) puts it in the preview tab, which takes the place of the previous preview; with no
//!   preview tab it goes right after the active tab. Sending a message in it, double-clicking the
//!   tab or the sidebar row, pinning it or dragging it makes it a kept tab.
//! - **Pinned tabs** come first and are left alone by Close Others, Close to the Right, Close All
//!   and `Ctrl+W` (Zed's `close_pinned: false`); the menu's Close closes one.
//! - **Closing the active tab** activates the most recently used of the others (Zed's
//!   `activate_on_close: history`). A closed tab is remembered, where it was, for reopening.
//! - **`Ctrl+Tab`** walks the tabs in the most recent order while `Ctrl` is held, Zed's tab
//!   switcher without its list: one press and release goes back to the last tab, more presses go
//!   further; `Ctrl+Shift+Tab` starts at the least recent. The order changes only when the walk ends.
//! - **Dragging** a tab onto another puts it at that tab's place; dropped among the pinned tabs it
//!   is pinned, among the others it is not.
//!
//! t3code: none (t3code has no tabs; the bar is Zed's, `ui`'s `tab.rs` and `tab_bar.rs`).

use serde::{Deserialize, Serialize};

/// How many closed tabs are remembered for `Ctrl+Shift+T`.
pub const CLOSED_KEPT: usize = 20;
/// How many steps back the arrows remember.
pub const HISTORY_KEPT: usize = 50;

/// One open tab: a thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// The thread's id.
    pub id: String,
    /// Pinned: first in the bar, no close button, left by the "close many" commands.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The preview tab (its title in italics): the next thread opened takes its place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
}

/// A closed tab, for reopening.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Closed {
    id: String,
    index: usize,
    pinned: bool,
}

/// A `Ctrl+Tab` walk under way: the most recent order when it began, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Walk {
    order: Vec<String>,
    at: usize,
}

/// The tabs. `open` and `active` are kept in `native-ui.json`; the rest lives for the run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tabs {
    /// The tabs in the bar's order, the pinned ones first.
    open: Vec<Tab>,
    /// The tab whose thread is shown (none while nothing, or a new thread, is shown).
    active: Option<String>,
    /// The most recent first.
    #[serde(skip)]
    recent: Vec<String>,
    /// The latest last.
    #[serde(skip)]
    closed: Vec<Closed>,
    /// Tabs [`Self::retain`] dropped, each with the threads whose tabs stood before it, for an
    /// "Undo" (CP12.13).
    #[serde(skip)]
    dropped: Vec<(Vec<String>, Tab)>,
    /// The threads an "Undo" is bringing back: their tabs return when they are listed.
    #[serde(skip)]
    wanted: std::collections::HashSet<String>,
    #[serde(skip)]
    back: Vec<String>,
    #[serde(skip)]
    forward: Vec<String>,
    #[serde(skip)]
    walk: Option<Walk>,
}

impl Tabs {
    /// Tabs read from a file: duplicates dropped, the pinned ones first, only one preview, an
    /// active tab that is open (a hand-edited file can hold anything).
    pub fn sanitized(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.open
            .retain(|t| !t.id.is_empty() && seen.insert(t.id.clone()));
        let (mut pinned, rest): (Vec<Tab>, Vec<Tab>) =
            self.open.into_iter().partition(|t| t.pinned);
        pinned.extend(rest);
        self.open = pinned;
        let mut preview = false;
        for tab in &mut self.open {
            tab.preview &= !tab.pinned && !preview;
            preview |= tab.preview;
        }
        if self.active.as_ref().is_some_and(|a| !self.has(a)) {
            self.active = None;
        }
        self.recent = self.active.iter().cloned().collect();
        self.recent.extend(
            self.open
                .iter()
                .map(|t| t.id.clone())
                .filter(|id| Some(id) != self.active.as_ref()),
        );
        self
    }

    /// The tabs in order.
    pub fn open(&self) -> &[Tab] {
        &self.open
    }

    /// The active tab's thread.
    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Whether `id` has a tab.
    pub fn has(&self, id: &str) -> bool {
        self.index(id).is_some()
    }

    /// The tab of `id`.
    pub fn get(&self, id: &str) -> Option<&Tab> {
        self.open.iter().find(|t| t.id == id)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.open.iter().position(|t| t.id == id)
    }

    fn pinned_count(&self) -> usize {
        self.open.iter().take_while(|t| t.pinned).count()
    }

    /// The thread of the preview tab.
    pub fn preview(&self) -> Option<&str> {
        self.open.iter().find(|t| t.preview).map(|t| t.id.as_str())
    }

    /// The most recent first (`Ctrl+Tab`'s order).
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// The arrows have somewhere to go.
    pub fn can_go_back(&self) -> bool {
        self.back.iter().any(|id| self.has(id))
    }

    pub fn can_go_forward(&self) -> bool {
        self.forward.iter().any(|id| self.has(id))
    }

    /// A closed tab is there to reopen.
    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    // --- what the frame shows -----------------------------------------------------------------

    /// The thread `id` is shown (opened from the sidebar, the palette, a toast...): its tab
    /// becomes the active one; a thread with no tab goes into the preview tab (`keep`: into a kept
    /// tab of its own).
    pub fn show(&mut self, id: &str, keep: bool) {
        if !self.has(id) {
            let tab = Tab {
                id: id.to_string(),
                pinned: false,
                preview: !keep,
            };
            match self.open.iter().position(|t| t.preview) {
                // Zed: the preview item is replaced where it stands.
                Some(ix) if !keep => self.open[ix] = tab,
                _ => {
                    let after = self
                        .active
                        .as_deref()
                        .and_then(|a| self.index(a))
                        .map_or(self.open.len(), |ix| ix + 1)
                        .max(self.pinned_count());
                    self.open.insert(after.min(self.open.len()), tab);
                }
            }
            self.forget_missing();
        } else if keep {
            self.keep(id);
        }
        self.activate(id);
    }

    /// Nothing, or a new thread, is shown: no tab is active.
    pub fn show_none(&mut self) {
        self.end_walk();
        if let Some(previous) = self.active.take() {
            self.push_back(previous);
        }
    }

    /// Makes `id` the active tab (a click on it).
    pub fn activate(&mut self, id: &str) {
        if !self.has(id) {
            return;
        }
        self.end_walk();
        if self.active.as_deref() != Some(id) {
            if let Some(previous) = self.active.take() {
                self.push_back(previous);
            }
            self.forward.clear();
            self.active = Some(id.to_string());
        }
        self.touch(id);
    }

    fn push_back(&mut self, id: String) {
        if self.back.last() != Some(&id) {
            self.back.push(id);
        }
        if self.back.len() > HISTORY_KEPT {
            self.back.remove(0);
        }
    }

    fn touch(&mut self, id: &str) {
        self.recent.retain(|r| r != id);
        self.recent.insert(0, id.to_string());
    }

    /// The preview tab of `id` becomes a kept tab (a message sent, a double click).
    pub fn keep(&mut self, id: &str) {
        if let Some(ix) = self.index(id) {
            self.open[ix].preview = false;
        }
    }

    // --- closing ------------------------------------------------------------------------------

    /// Closes the tab of `id`. Returns the thread to show next when it was the active tab (the most
    /// recently used of the others; `None` when it was the last tab or not the active one).
    pub fn close(&mut self, id: &str) -> Option<String> {
        let ix = self.index(id)?;
        self.end_walk();
        let tab = self.open.remove(ix);
        self.closed.push(Closed {
            id: tab.id.clone(),
            index: ix,
            pinned: tab.pinned,
        });
        if self.closed.len() > CLOSED_KEPT {
            self.closed.remove(0);
        }
        self.recent.retain(|r| r != id);
        if self.active.as_deref() != Some(id) {
            return None;
        }
        self.active = None;
        let next = self.recent.iter().find(|r| self.has(r)).cloned();
        if let Some(next) = &next {
            self.active = Some(next.clone());
            self.touch(next);
        }
        next
    }

    /// `Ctrl+W`: closes the active tab unless it is pinned. `Some(next)` when a tab was closed
    /// (`next` is what to show: `None` for nothing).
    pub fn close_active(&mut self) -> Option<Option<String>> {
        let active = self.active.clone()?;
        if self.get(&active).is_some_and(|t| t.pinned) {
            return None;
        }
        Some(self.close(&active))
    }

    /// Closes the unpinned tabs `which` picks. Returns whether any was closed.
    fn close_where(&mut self, which: impl Fn(&Tab) -> bool) -> bool {
        let doomed: Vec<String> = self
            .open
            .iter()
            .filter(|t| !t.pinned && which(t))
            .map(|t| t.id.clone())
            .collect();
        for id in &doomed {
            self.close(id);
        }
        !doomed.is_empty()
    }

    /// Close Others: every unpinned tab but `id`'s, which is then shown. `Some(thread to show)`
    /// when anything was closed.
    pub fn close_others(&mut self, id: &str) -> Option<Option<String>> {
        if !self.has(id) || !self.close_where(|t| t.id != id) {
            return None;
        }
        self.activate(id);
        Some(Some(id.to_string()))
    }

    /// Close to the Right: the unpinned tabs after `id`'s; `id`'s is then shown.
    pub fn close_right(&mut self, id: &str) -> Option<Option<String>> {
        let at = self.index(id)?;
        let after: Vec<String> = self.open[at + 1..].iter().map(|t| t.id.clone()).collect();
        if !self.close_where(|t| after.contains(&t.id)) {
            return None;
        }
        self.activate(id);
        Some(Some(id.to_string()))
    }

    /// Close All: every unpinned tab. `Some(what to show)` when the active tab went: a pinned tab,
    /// or nothing.
    pub fn close_all(&mut self) -> Option<Option<String>> {
        let active = self.active.clone();
        if !self.close_where(|_| true) {
            return None;
        }
        (self.active != active).then(|| self.active.clone())
    }

    /// `Ctrl+Shift+T`: the last closed tab comes back where it was, kept. `listed` says which
    /// threads still exist (a deleted thread is skipped). Returns the thread to show.
    pub fn reopen(&mut self, listed: impl Fn(&str) -> bool) -> Option<String> {
        while let Some(closed) = self.closed.pop() {
            if self.has(&closed.id) {
                self.activate(&closed.id);
                return Some(closed.id);
            }
            if !listed(&closed.id) {
                continue;
            }
            let pinned = self.pinned_count();
            let index = if closed.pinned {
                closed.index.min(pinned)
            } else {
                closed.index.clamp(pinned, self.open.len())
            };
            self.open.insert(
                index,
                Tab {
                    id: closed.id.clone(),
                    pinned: closed.pinned,
                    preview: false,
                },
            );
            self.activate(&closed.id);
            return Some(closed.id);
        }
        None
    }

    // --- pinning and order ---------------------------------------------------------------------

    /// Pins `id`'s tab (last of the pinned ones), or unpins it (first of the others).
    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        let Some(ix) = self.index(id) else {
            return;
        };
        if self.open[ix].pinned == pinned {
            return;
        }
        let mut tab = self.open.remove(ix);
        tab.pinned = pinned;
        tab.preview = false;
        let at = self.pinned_count();
        self.open.insert(at, tab);
    }

    /// Puts `id`'s tab at `to` (a drop on the tab there; `to` past the end: last). A tab dropped
    /// among the pinned ones is pinned, among the others it is not; it is kept either way.
    pub fn move_to(&mut self, id: &str, to: usize) {
        let Some(from) = self.index(id) else {
            return;
        };
        let mut tab = self.open.remove(from);
        let to = to.min(self.open.len());
        // Inside the pinned group it is pinned, past it it is not; on the edge between the two it
        // stays what it was.
        let pinned = self.pinned_count();
        if to != pinned {
            tab.pinned = to < pinned;
        }
        tab.preview = false;
        self.open.insert(to, tab);
    }

    // --- walking ------------------------------------------------------------------------------

    /// `Ctrl+Tab` (`back: false`) or `Ctrl+Shift+Tab`: the next tab of the walk in the most recent
    /// order, to show. The order is the one the walk began with until [`Self::end_walk`].
    pub fn walk(&mut self, back: bool) -> Option<String> {
        if self.open.len() < 2 {
            return None;
        }
        if self.walk.is_none() {
            let mut order: Vec<String> = self
                .recent
                .iter()
                .filter(|r| self.has(r))
                .cloned()
                .collect();
            for tab in &self.open {
                if !order.contains(&tab.id) {
                    order.push(tab.id.clone());
                }
            }
            // The walk starts from what is shown; with no tab shown (a new thread, nothing), the
            // first press goes to the most recent tab (`Ctrl+Shift+Tab`: the least recent).
            let shown = self
                .active
                .as_ref()
                .and_then(|active| order.iter().position(|o| o == active));
            let at = match shown {
                Some(ix) => {
                    let id = order.remove(ix);
                    order.insert(0, id);
                    0
                }
                None if back => 0,
                None => order.len() - 1,
            };
            self.walk = Some(Walk { order, at });
        }
        let Some(walk) = self.walk.as_mut() else {
            return None;
        };
        let len = walk.order.len();
        walk.at = if back {
            (walk.at + len - 1) % len
        } else {
            (walk.at + 1) % len
        };
        let id = walk.order[walk.at].clone();
        if self.active.as_deref() != Some(id.as_str()) {
            if let Some(previous) = self.active.take() {
                self.push_back(previous);
            }
            self.forward.clear();
            self.active = Some(id.clone());
        }
        Some(id)
    }

    /// `Ctrl` was let go: the tab the walk stopped on becomes the most recent.
    pub fn end_walk(&mut self) {
        if self.walk.take().is_some()
            && let Some(active) = self.active.clone()
        {
            self.touch(&active);
        }
    }

    /// A walk is under way.
    pub fn walking(&self) -> bool {
        self.walk.is_some()
    }

    /// The arrows: the tab shown before (`back`), or after going back. Returns what to show.
    pub fn go(&mut self, back: bool) -> Option<String> {
        self.end_walk();
        let (from, to) = if back {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        let open: Vec<&str> = self.open.iter().map(|t| t.id.as_str()).collect();
        let next = loop {
            let id = from.pop()?;
            if open.contains(&id.as_str()) {
                break id;
            }
        };
        if let Some(current) = self.active.take() {
            to.push(current);
        }
        self.active = Some(next.clone());
        self.touch(&next);
        Some(next)
    }

    /// `Alt+N`: the thread of the `n`-th tab (from 0).
    pub fn nth(&self, n: usize) -> Option<&str> {
        self.open.get(n).map(|t| t.id.as_str())
    }

    // --- the list changed ---------------------------------------------------------------------

    /// The thread `id` is coming back ("Undo"): its tab returns to its place with it.
    pub fn put_back(&mut self, id: &str) {
        self.wanted.insert(id.to_string());
    }

    /// Puts back the dropped tabs that were asked for and whose threads are listed again.
    fn take_back(&mut self, listed: &impl Fn(&str) -> bool) {
        let mut at = self.dropped.len();
        while at > 0 {
            at -= 1;
            let id = &self.dropped[at].1.id;
            if !self.wanted.contains(id) || !listed(id) {
                continue;
            }
            let (before, mut tab) = self.dropped.remove(at);
            self.wanted.remove(&tab.id);
            if self.has(&tab.id) {
                continue;
            }
            // After the nearest tab that stood before it: others may have left with it.
            let place = self
                .open
                .iter()
                .rposition(|t| before.contains(&t.id))
                .map_or(0, |found| found + 1);
            // Pinned tabs stay first, and there is one preview tab.
            let pinned = self.open.iter().filter(|t| t.pinned).count();
            let place = if tab.pinned {
                place.min(pinned)
            } else {
                place.max(pinned)
            };
            tab.preview &= !self.open.iter().any(|t| t.preview);
            self.open.insert(place, tab);
        }
    }

    /// Drops the tabs of threads that are gone (archived, deleted elsewhere). Returns whether the
    /// active tab went.
    pub fn retain(&mut self, listed: impl Fn(&str) -> bool) -> bool {
        self.take_back(&listed);
        let before = self.open.len();
        for (place, tab) in self.open.iter().enumerate() {
            if !listed(&tab.id) {
                self.dropped.retain(|(_, held)| held.id != tab.id);
                let ahead = self.open[..place].iter().map(|t| t.id.clone()).collect();
                self.dropped.push((ahead, tab.clone()));
            }
        }
        self.open.retain(|t| listed(&t.id));
        if self.open.len() == before {
            return false;
        }
        self.forget_missing();
        match &self.active {
            Some(active) if !self.has(active) => {
                self.active = None;
                true
            }
            _ => false,
        }
    }

    /// The most recent order and the history hold open tabs only.
    fn forget_missing(&mut self) {
        let open: Vec<String> = self.open.iter().map(|t| t.id.clone()).collect();
        self.recent.retain(|r| open.contains(r));
        self.back.retain(|r| open.contains(r));
        self.forward.retain(|r| open.contains(r));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(tabs: &Tabs) -> Vec<String> {
        tabs.open()
            .iter()
            .map(|t| {
                let mut s = t.id.clone();
                if t.pinned {
                    s.push('*');
                }
                if t.preview {
                    s.push('~');
                }
                s
            })
            .collect()
    }

    fn kept(list: &[&str]) -> Tabs {
        let mut tabs = Tabs::default();
        for id in list {
            tabs.show(id, true);
        }
        tabs
    }

    #[test]
    fn a_thread_opened_goes_into_the_preview_tab_and_replaces_the_last_preview() {
        let mut tabs = Tabs::default();
        tabs.show("a", false);
        assert_eq!(ids(&tabs), ["a~"]);
        tabs.show("b", false);
        assert_eq!(ids(&tabs), ["b~"], "the preview is replaced, not added");
        assert_eq!(tabs.active(), Some("b"));
        tabs.keep("b");
        tabs.show("c", false);
        assert_eq!(ids(&tabs), ["b", "c~"]);
        // An open thread is activated, not moved or replaced.
        tabs.show("b", false);
        assert_eq!(ids(&tabs), ["b", "c~"]);
        assert_eq!(tabs.active(), Some("b"));
        // The preview is replaced where it stands, even when another tab is active.
        tabs.show("d", false);
        assert_eq!(ids(&tabs), ["b", "d~"]);
    }

    #[test]
    fn a_new_tab_goes_right_after_the_active_one() {
        let mut tabs = kept(&["a", "b", "c"]);
        tabs.activate("a");
        tabs.show("d", false);
        assert_eq!(ids(&tabs), ["a", "d~", "b", "c"]);
    }

    #[test]
    fn sending_or_a_double_click_keeps_the_preview_tab() {
        let mut tabs = Tabs::default();
        tabs.show("a", false);
        tabs.keep("a");
        assert_eq!(tabs.preview(), None);
        tabs.show("b", false);
        assert_eq!(ids(&tabs), ["a", "b~"]);
        // Showing it as kept (a double click on the sidebar row).
        tabs.show("b", true);
        assert_eq!(ids(&tabs), ["a", "b"]);
    }

    #[test]
    fn closing_the_active_tab_shows_the_most_recent_other() {
        let mut tabs = kept(&["a", "b", "c", "d"]);
        tabs.activate("b");
        tabs.activate("d");
        assert_eq!(tabs.close("d"), Some("b".to_string()));
        assert_eq!(tabs.active(), Some("b"));
        assert_eq!(ids(&tabs), ["a", "b", "c"]);
        // Not the active one: nothing else changes.
        assert_eq!(tabs.close("a"), None);
        assert_eq!(tabs.active(), Some("b"));
        assert_eq!(tabs.close("c"), None);
        // The last tab: nothing to show.
        assert_eq!(tabs.close("b"), None);
        assert_eq!(tabs.active(), None);
        assert!(tabs.open().is_empty());
    }

    #[test]
    fn the_last_closed_tab_comes_back_where_it_was() {
        let mut tabs = kept(&["a", "b", "c"]);
        tabs.close("b");
        tabs.close("a");
        assert_eq!(tabs.reopen(|_| true), Some("a".to_string()));
        assert_eq!(ids(&tabs), ["a", "c"]);
        assert_eq!(tabs.reopen(|_| true), Some("b".to_string()));
        assert_eq!(ids(&tabs), ["a", "b", "c"]);
        assert_eq!(tabs.active(), Some("b"));
        assert_eq!(tabs.reopen(|_| true), None);
        // A thread deleted since is skipped.
        tabs.close("c");
        tabs.close("a");
        assert_eq!(tabs.reopen(|id| id != "a"), Some("c".to_string()));
        assert!(!tabs.can_reopen());
    }

    #[test]
    fn a_reopened_preview_comes_back_kept() {
        let mut tabs = Tabs::default();
        tabs.show("a", false);
        tabs.close("a");
        tabs.reopen(|_| true);
        assert_eq!(ids(&tabs), ["a"]);
    }

    #[test]
    fn pinned_tabs_go_first_and_stay_when_many_are_closed() {
        let mut tabs = kept(&["a", "b", "c", "d"]);
        tabs.set_pinned("c", true);
        assert_eq!(ids(&tabs), ["c*", "a", "b", "d"]);
        tabs.set_pinned("d", true);
        assert_eq!(ids(&tabs), ["c*", "d*", "a", "b"]);
        tabs.activate("a");
        assert_eq!(tabs.close_others("a"), Some(Some("a".to_string())));
        assert_eq!(ids(&tabs), ["c*", "d*", "a"]);
        tabs.show("e", true);
        tabs.show("f", true);
        assert_eq!(ids(&tabs), ["c*", "d*", "a", "e", "f"]);
        tabs.activate("f");
        assert_eq!(tabs.close_right("a"), Some(Some("a".to_string())));
        assert_eq!(ids(&tabs), ["c*", "d*", "a"]);
        // Close All leaves the pinned ones and shows one of them.
        let shown = tabs.close_all();
        assert_eq!(ids(&tabs), ["c*", "d*"]);
        assert!(
            matches!(shown, Some(Some(ref id)) if id == "c" || id == "d"),
            "{shown:?}"
        );
        // Ctrl+W leaves a pinned tab.
        assert_eq!(tabs.close_active(), None);
        assert_eq!(tabs.open().len(), 2);
        // The menu's Close closes it.
        let active = tabs.active().unwrap().to_string();
        tabs.close(&active);
        assert_eq!(tabs.open().len(), 1);
        // Unpinned: first of the others.
        tabs.show("g", true);
        let pinned = tabs.open()[0].id.clone();
        tabs.set_pinned(&pinned, false);
        assert_eq!(tabs.open()[0].id, pinned);
        assert!(!tabs.open()[0].pinned);
    }

    #[test]
    fn closing_all_with_nothing_pinned_leaves_nothing_to_show() {
        let mut tabs = kept(&["a", "b"]);
        assert_eq!(tabs.close_all(), Some(None));
        assert!(tabs.open().is_empty() && tabs.active().is_none());
        // Nothing to close: nothing changes.
        assert_eq!(tabs.close_all(), None);
    }

    #[test]
    fn close_others_with_the_active_tab_kept_changes_nothing_shown() {
        let mut tabs = kept(&["a", "b"]);
        tabs.activate("a");
        assert_eq!(tabs.close_others("a"), Some(Some("a".to_string())));
        assert_eq!(tabs.close_others("a"), None, "nothing left to close");
    }

    #[test]
    fn pinning_the_preview_keeps_it() {
        let mut tabs = Tabs::default();
        tabs.show("a", false);
        tabs.set_pinned("a", true);
        assert_eq!(ids(&tabs), ["a*"]);
        tabs.show("b", false);
        assert_eq!(ids(&tabs), ["a*", "b~"]);
    }

    #[test]
    fn ctrl_tab_walks_the_most_recent_order_until_ctrl_is_let_go() {
        let mut tabs = kept(&["a", "b", "c", "d"]);
        // Most recent: d, c, b, a. One press and release goes back to c.
        assert_eq!(tabs.walk(false).as_deref(), Some("c"));
        tabs.end_walk();
        assert_eq!(tabs.recent()[..2], ["c".to_string(), "d".to_string()]);
        // Again: back to d.
        assert_eq!(tabs.walk(false).as_deref(), Some("d"));
        tabs.end_walk();
        // Holding Ctrl: d, then c, b, a.
        assert_eq!(tabs.walk(false).as_deref(), Some("c"));
        assert_eq!(tabs.walk(false).as_deref(), Some("b"));
        assert_eq!(tabs.walk(false).as_deref(), Some("a"));
        // The order did not move while walking.
        assert_eq!(tabs.recent()[0], "d");
        tabs.end_walk();
        assert_eq!(tabs.recent()[..2], ["a".to_string(), "d".to_string()]);
        // Ctrl+Shift+Tab starts at the least recent.
        assert_eq!(tabs.walk(true).as_deref(), Some("b"));
        tabs.end_walk();
        // One tab: nowhere to go.
        let mut one = kept(&["x"]);
        assert_eq!(one.walk(false), None);
        // No tab shown (a new thread): the most recent first, or with Shift the least recent.
        let mut none = kept(&["a", "b", "c"]);
        none.show_none();
        assert_eq!(none.walk(false).as_deref(), Some("c"));
        none.end_walk();
        none.show_none();
        assert_eq!(none.walk(true).as_deref(), Some("a"));
    }

    #[test]
    fn back_and_forward_follow_what_was_shown() {
        let mut tabs = kept(&["a", "b", "c"]);
        assert!(tabs.can_go_back() && !tabs.can_go_forward());
        assert_eq!(tabs.go(true).as_deref(), Some("b"));
        assert_eq!(tabs.go(true).as_deref(), Some("a"));
        assert_eq!(tabs.go(true), None);
        assert_eq!(tabs.go(false).as_deref(), Some("b"));
        assert_eq!(tabs.go(false).as_deref(), Some("c"));
        assert!(!tabs.can_go_forward());
        // A closed tab is skipped.
        tabs.go(true);
        tabs.go(true);
        tabs.close("b");
        assert_eq!(tabs.go(false).as_deref(), Some("c"));
        // A tab clicked clears what is ahead.
        tabs.go(true);
        tabs.activate("c");
        assert!(!tabs.can_go_forward());
    }

    #[test]
    fn dragging_a_tab_puts_it_at_the_drop_and_pins_it_among_the_pinned() {
        let mut tabs = kept(&["a", "b", "c", "d"]);
        tabs.move_to("d", 0);
        assert_eq!(ids(&tabs), ["d", "a", "b", "c"]);
        tabs.move_to("d", 99);
        assert_eq!(ids(&tabs), ["a", "b", "c", "d"]);
        tabs.set_pinned("a", true);
        tabs.move_to("c", 0);
        assert_eq!(ids(&tabs), ["c*", "a*", "b", "d"]);
        // Dropped among the others: no longer pinned.
        tabs.move_to("c", 3);
        assert_eq!(ids(&tabs), ["a*", "b", "d", "c"]);
        // A preview dragged is kept.
        tabs.show("e", false);
        tabs.move_to("e", 1);
        assert_eq!(ids(&tabs), ["a*", "e", "b", "d", "c"]);
    }

    #[test]
    fn tabs_of_threads_that_are_gone_are_dropped() {
        let mut tabs = kept(&["a", "b", "c"]);
        assert!(!tabs.retain(|_| true));
        assert!(!tabs.retain(|id| id != "a"));
        assert_eq!(ids(&tabs), ["b", "c"]);
        assert!(tabs.retain(|id| id != "c"), "the active tab went");
        assert_eq!(tabs.active(), None);
    }

    #[test]
    fn what_is_kept_round_trips_and_a_bad_file_is_made_sane() {
        let mut tabs = kept(&["a", "b"]);
        tabs.set_pinned("b", true);
        tabs.show("c", false);
        let json = serde_json::to_value(&tabs).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "open": [{"id": "b", "pinned": true}, {"id": "c", "preview": true}, {"id": "a"}],
                "active": "c"
            })
        );
        let back: Tabs = serde_json::from_value::<Tabs>(json).unwrap().sanitized();
        assert_eq!(ids(&back), ids(&tabs));
        assert_eq!(back.active(), Some("c"));
        assert_eq!(back.recent()[0], "c");
        // Duplicates, a pinned preview, two previews, a pinned tab last, an active tab not open.
        let bad: Tabs = serde_json::from_value::<Tabs>(serde_json::json!({
            "open": [
                {"id": "a", "preview": true},
                {"id": "a"},
                {"id": "b", "preview": true},
                {"id": "c", "pinned": true, "preview": true},
                {"id": ""}
            ],
            "active": "zzz"
        }))
        .unwrap()
        .sanitized();
        assert_eq!(ids(&bad), ["c*", "a~", "b"]);
        assert_eq!(bad.active(), None);
    }

    #[test]
    fn alt_n_names_the_nth_tab() {
        let tabs = kept(&["a", "b"]);
        assert_eq!(tabs.nth(1), Some("b"));
        assert_eq!(tabs.nth(5), None);
    }

    /// CP12.13: tabs that left with their threads return to their places on "Undo", the pinned
    /// one first again, and only those asked for.
    #[test]
    fn an_undo_puts_the_dropped_tabs_back_where_they_were() {
        let mut tabs = kept(&["a", "b", "c", "d"]);
        tabs.set_pinned("a", true);
        tabs.activate("d");
        tabs.retain(|id| id != "a" && id != "c");
        assert_eq!(ids(&tabs), ["b", "d"]);
        tabs.put_back("c");
        // Not listed yet: it waits.
        tabs.retain(|id| id != "a" && id != "c");
        assert_eq!(ids(&tabs), ["b", "d"]);
        tabs.retain(|id| id != "a");
        assert_eq!(ids(&tabs), ["b", "c", "d"]);
        tabs.put_back("a");
        tabs.retain(|_| true);
        assert_eq!(ids(&tabs), ["a*", "b", "c", "d"]);
        // A preview comes back as a kept tab when another preview stands.
        tabs.show("p", false);
        tabs.retain(|id| id != "p");
        tabs.show("q", false);
        tabs.put_back("p");
        tabs.retain(|_| true);
        assert_eq!(tabs.preview(), Some("q"));
        assert!(ids(&tabs).contains(&"p".to_string()));
    }
}
