//! The models the configured endpoints offer, read once for the app and kept (CP8.10, the user:
//! "the model picker seems to reload all models every time it's opened. Just load the models once
//! in the beginning and re-use it"). Before, every composer (one per open thread) asked every
//! endpoint's `/models` the first time its picker opened, and the settings screen asked again each
//! time it opened: a local server (LM Studio, llama.cpp, Ollama) was asked on every thread switch.
//!
//! Now there is one [`ModelList`] per backend (in practice one for the app):
//! - **read at start-up**, off the UI thread ([`AppModel::connect`](super::AppModel::connect)), so
//!   the picker opens with its list at once;
//! - **reused** by every composer and by the settings screen: opening a menu never reaches the
//!   network ([`ModelList::ensure`] reads only when there is no list at all: the first read
//!   failed or has not been made);
//! - **read again in the background** every [`REFRESH`] (ten minutes, the user's figure: a model
//!   loaded or pulled meanwhile appears without a restart; a local server is asked six times an
//!   hour at most), and at once when an endpoint is saved, removed or made the active one
//!   ([`ModelList::invalidate`]);
//! - a failed read **keeps the list** it had (a server that is down for a moment does not empty
//!   the picker); with no list yet the failure is shown, and the next opening of a menu asks again.
//!   An endpoint that does not answer is *not* a failed read: the core lists it with only its
//!   configured models (`athena_core` `picker_ids`, `list_models().unwrap_or_default()`), so the
//!   picker shows that until the next read (at most [`REFRESH`], or an endpoint saved).
//!
//! The list is the same for every thread: which model is a thread's own is the composer's
//! (`Controls`), not the list's.
//!
//! It also holds the user's favourite and recently picked models ([`ModelMemory`], CP12.9), which
//! every picker shows on top. The workspace gives it what `native-ui.json` kept and writes back
//! what changes.
//!
//! Views never hold the backend: the composer and the settings screen reach the list through
//! [`ModelList::shared`] with the backend their model already has.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};

use super::Backend;
use crate::thread::composer::Choices;
use crate::thread::composer::data::{ModelChoices, ModelMemory};

/// How often the list is read again in the background.
pub const REFRESH: Duration = Duration::from_secs(10 * 60);

/// The models one backend's endpoints offer.
pub struct ModelList {
    backend: Weak<dyn Backend>,
    /// The last list read (kept through a failed read).
    list: Option<ModelChoices>,
    /// The favourites and the recent picks.
    memory: ModelMemory,
    /// Why the last read failed, while there is no list.
    error: Option<String>,
    /// A read is on its way.
    reading: bool,
    /// Bumped by [`ModelList::invalidate`]: a read started before it is read again.
    generation: u64,
    /// When the last read ended (the executor's clock).
    read_at: Option<Instant>,
    /// The next background read.
    timer: Option<Task<()>>,
    /// Reads started (tests).
    reads: usize,
}

/// Every backend's list, by the backend's address (one in the app; the tests and the gallery
/// make several backends in one process).
#[derive(Default)]
struct Lists(HashMap<usize, (Weak<dyn Backend>, Entity<ModelList>)>);

impl Global for Lists {}

fn key(backend: &Arc<dyn Backend>) -> usize {
    Arc::as_ptr(backend).cast::<()>() as usize
}

impl ModelList {
    /// The list of `backend`, made on first use (not read yet: [`ModelList::ensure`] or
    /// [`ModelList::refresh`] reads it).
    pub fn shared(backend: &Arc<dyn Backend>, cx: &mut App) -> Entity<ModelList> {
        let lists = cx.default_global::<Lists>();
        // Lists of backends that are gone go with them.
        lists.0.retain(|_, (weak, _)| weak.strong_count() > 0);
        if let Some((_, list)) = lists.0.get(&key(backend)) {
            return list.clone();
        }
        let weak = Arc::downgrade(backend);
        let list = cx.new(|_| ModelList {
            backend: weak.clone(),
            list: None,
            memory: ModelMemory::default(),
            error: None,
            reading: false,
            generation: 0,
            read_at: None,
            timer: None,
            reads: 0,
        });
        cx.default_global::<Lists>()
            .0
            .insert(key(backend), (weak, list.clone()));
        list
    }

    /// What a line calls `model`, a subagent's say, of which only the id is known: the readable
    /// name an endpoint of `backend` gave it, else the id.
    pub fn title_of(backend: &Arc<dyn Backend>, model: &str, cx: &App) -> String {
        cx.try_global::<Lists>()
            .and_then(|lists| lists.0.get(&key(backend)))
            .and_then(|(_, list)| list.read(cx).list.as_ref()?.entries.iter().find(|e| e.model == model))
            .map_or_else(|| model.to_string(), |e| e.title().to_string())
    }

    /// What a picker shows: the list (also while it is read again), or that it is being read, or
    /// why it could not be.
    pub fn choices(&self) -> Choices {
        match (&self.list, &self.error) {
            (Some(list), _) => Choices::Ready(list.clone()),
            (None, _) if self.reading => Choices::Loading,
            (None, Some(why)) => Choices::Failed(why.clone()),
            (None, None) => Choices::Idle,
        }
    }

    /// The list, if one was read.
    pub fn list(&self) -> Option<&ModelChoices> {
        self.list.as_ref()
    }

    /// The favourite and recently picked models.
    pub fn memory(&self) -> &ModelMemory {
        &self.memory
    }

    /// What `native-ui.json` kept.
    pub fn set_memory(&mut self, memory: ModelMemory, cx: &mut Context<Self>) {
        if self.memory != memory {
            self.memory = memory;
            cx.notify();
        }
    }

    /// Stars the model, or takes its star off.
    pub fn toggle_favourite(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        self.memory.toggle_favourite(provider, model);
        cx.notify();
    }

    /// A model was picked in one of the pickers.
    pub fn used(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        self.memory.used(provider, model);
        cx.notify();
    }

    /// Whether a read is on its way.
    pub fn reading(&self) -> bool {
        self.reading
    }

    /// How many reads were started (tests).
    pub fn reads(&self) -> usize {
        self.reads
    }

    /// When the last read ended.
    pub fn read_at(&self) -> Option<Instant> {
        self.read_at
    }

    /// Stays at "being asked" (stories: the picker while the endpoints have not answered). Call
    /// it before anything reads the list.
    pub fn hold_loading(&mut self, cx: &mut Context<Self>) {
        (self.list, self.error, self.reading) = (None, None, true);
        cx.notify();
    }

    /// Reads the list if there is none and none is on its way (a menu opening: with a list, it
    /// asks nothing).
    pub fn ensure(&mut self, cx: &mut Context<Self>) {
        if self.list.is_none() && !self.reading {
            self.refresh(cx);
        }
    }

    /// Reads the list again in the background; the old one stays until the new one is in, and
    /// stays if the read fails.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        let Some(backend) = self.backend.upgrade() else {
            return;
        };
        self.reading = true;
        self.reads += 1;
        self.timer = None;
        let generation = self.generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // The endpoints are asked over the network: a background thread (ground rule 5).
            let read = cx
                .background_spawn(async move { backend.model_choices(None) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                this.read_at = Some(cx.background_executor().now());
                match read {
                    Ok(list) => {
                        this.list = Some(list);
                        this.error = None;
                    }
                    // A list read before stays; the error shows only when there is none.
                    Err(why) => {
                        if this.list.is_none() {
                            this.error = Some(why);
                        } else {
                            tracing::warn!("reading the endpoints' models again failed: {why}");
                        }
                    }
                }
                if this.generation != generation {
                    // The endpoints changed while it was read: read them again now.
                    this.refresh(cx);
                } else {
                    this.arm(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The endpoints changed (one saved, removed or made the active one): read the list again
    /// now (a read on its way is read again when it lands).
    pub fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        if !self.reading {
            self.refresh(cx);
        }
    }

    /// The next background read, [`REFRESH`] after this one.
    fn arm(&mut self, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH).await;
            let _ = this.update(cx, |this, cx| {
                this.timer = None;
                this.refresh(cx);
            });
        }));
    }
}

/// The backend's list, told that the endpoints changed (the settings screen, after it saved,
/// removed or activated one).
pub fn invalidate(backend: &Arc<dyn Backend>, cx: &mut App) {
    let list = ModelList::shared(backend, cx);
    list.update(cx, |list, cx| list.invalidate(cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppModel, FixtureBackend, fixture};
    use crate::thread::composer::data::ModelEntry;
    use crate::thread::composer::{ComposerModel, Target};
    use gpui_kit::TestAppContext;

    fn entry(model: &str) -> ModelEntry {
        let mut e = FixtureBackend::default_choices().entries.remove(0);
        e.model = model.to_string();
        e
    }

    /// The app connects: the list is read once in the background; then any number of pickers in
    /// any number of threads open without a read.
    #[gpui_kit::test]
    fn the_models_are_read_once_and_every_picker_reuses_them(cx: &mut TestAppContext) {
        let backend = FixtureBackend::new(fixture::snapshot());
        let app = {
            let backend = backend.clone();
            cx.new(|cx| AppModel::with_backend(backend, cx))
        };
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 1, "read at start-up");
        let shared: Arc<dyn Backend> = backend.clone();
        for n in 0..10 {
            let thread = Target::Thread(format!("t{}", n % 3 + 1));
            let composer = cx.new(|cx| ComposerModel::new(thread, shared.clone(), None, cx));
            composer.update(cx, |c, cx| c.load_choices(cx));
            cx.run_until_parked();
            assert!(
                matches!(
                    composer.read_with(cx, |c, _| c.choices().clone()),
                    Choices::Ready(_)
                ),
                "opening {n}: the list at once"
            );
        }
        assert_eq!(backend.choice_reads(), 1, "ten openings, no read");
        drop(app);
    }

    /// Ten minutes on, the list is read again in the background; a failed read keeps the list.
    #[gpui_kit::test]
    fn the_list_is_read_again_every_ten_minutes_and_kept_through_a_failure(
        cx: &mut TestAppContext,
    ) {
        let backend = FixtureBackend::new(fixture::snapshot());
        let shared: Arc<dyn Backend> = backend.clone();
        let list = cx.update(|cx| ModelList::shared(&shared, cx));
        list.update(cx, |l, cx| l.ensure(cx));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 1);
        cx.executor()
            .advance_clock(REFRESH - Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 1, "not before ten minutes");
        backend.set_choices(ModelChoices {
            entries: vec![entry("newly-pulled")],
        });
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 2, "read again after ten minutes");
        let models = |cx: &mut TestAppContext| {
            list.read_with(cx, |l, _| {
                l.list().map(|c| {
                    c.entries
                        .iter()
                        .map(|e| e.model.clone())
                        .collect::<Vec<_>>()
                })
            })
        };
        assert_eq!(models(cx), Some(vec!["newly-pulled".to_string()]));
        // The server is down at the next read: the picker keeps what it had.
        backend.fail_choices(Some("connection refused"));
        cx.executor()
            .advance_clock(REFRESH + Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 3);
        assert_eq!(models(cx), Some(vec!["newly-pulled".to_string()]), "kept");
        assert!(matches!(
            list.read_with(cx, |l, _| l.choices()),
            Choices::Ready(_)
        ));
        // Still armed: it tries again ten minutes later.
        backend.fail_choices(None);
        cx.executor()
            .advance_clock(REFRESH + Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 4);
    }

    /// With no list yet a failure is shown, and the next opening asks again.
    #[gpui_kit::test]
    fn a_first_read_that_fails_is_shown_and_asked_again_on_the_next_opening(
        cx: &mut TestAppContext,
    ) {
        let backend = FixtureBackend::new(fixture::snapshot());
        backend.fail_choices(Some("no endpoint answers"));
        let shared: Arc<dyn Backend> = backend.clone();
        let list = cx.update(|cx| ModelList::shared(&shared, cx));
        list.update(cx, |l, cx| l.ensure(cx));
        cx.run_until_parked();
        assert!(matches!(
            list.read_with(cx, |l, _| l.choices()),
            Choices::Failed(_)
        ));
        backend.fail_choices(None);
        list.update(cx, |l, cx| l.ensure(cx));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 2);
        assert!(matches!(
            list.read_with(cx, |l, _| l.choices()),
            Choices::Ready(_)
        ));
    }

    /// An endpoint saved, removed or made active: the list is read again at once, and a read that
    /// was on its way when it changed is read again after it.
    #[gpui_kit::test]
    fn a_change_of_the_endpoints_reads_the_list_again(cx: &mut TestAppContext) {
        let backend = FixtureBackend::new(fixture::snapshot());
        let shared: Arc<dyn Backend> = backend.clone();
        let list = cx.update(|cx| ModelList::shared(&shared, cx));
        list.update(cx, |l, cx| l.ensure(cx));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 1);
        cx.update(|cx| invalidate(&shared, cx));
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 2, "read again at once");
        // A change while a read is on its way: that read lands, then one more.
        list.update(cx, |l, cx| {
            l.refresh(cx);
            l.invalidate(cx);
        });
        cx.run_until_parked();
        assert_eq!(backend.choice_reads(), 4);
        assert!(!list.read_with(cx, |l, _| l.reading()));
    }
}
