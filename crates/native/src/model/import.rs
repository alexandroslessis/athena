//! The run of an import of threads (Settings ▸ General ▸ Import threads, CP11.19): the work is
//! `athena_core::import`, reached through [`crate::settings::api::SettingsApi`]; the dialog
//! (`settings/import.rs`) picks and shows.
//!
//! It lives in the app model, not in the dialog, so that closing Settings neither stops an import
//! nor loses how far it is: the sidebar is read again and a notice says what came in, wherever
//! the user is by then. It runs on the background executor (ground rule 5); how far it is, is one
//! atomic a ticker reads, and Cancel is one atomic the core reads between two threads.
//!
//! t3code: none (it imports no threads).

use athena_core::words::plural;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use athena_core::import::{Outcome, Progress, SourceInfo};
use gpui_kit::{AppContext as _, Context};

use super::AppModel;
use crate::design::toast::{Kind, ToastSpec};

/// An import under way.
#[derive(Clone, Debug)]
pub struct Running {
    pub source: SourceInfo,
    pub total: usize,
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

impl Running {
    /// Threads dealt with so far.
    pub fn done(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }

    /// Cancel was pressed; it stops after the thread it is on.
    pub fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// An import at `done` of `total`, for a story: nothing runs behind it.
    pub fn preset(source: SourceInfo, done: usize, total: usize) -> Self {
        Self {
            source,
            total,
            done: Arc::new(AtomicUsize::new(done)),
            cancel: Arc::default(),
        }
    }
}

/// Where an import stands.
#[derive(Clone, Debug, Default)]
pub enum ImportRun {
    #[default]
    Idle,
    Running(Running),
    /// Over (or cancelled); shown until the dialog is closed.
    Done(Outcome),
    /// The source could not be read at all.
    Failed(String),
}

impl AppModel {
    /// Where the import is.
    pub fn import_run(&self) -> &ImportRun {
        &self.import
    }

    /// Sets the state (a story shows each state without a run).
    pub fn set_import_run(&mut self, run: ImportRun, cx: &mut Context<Self>) {
        self.import = run;
        cx.notify();
    }

    /// Forgets how the last import ended.
    pub fn dismiss_import(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.import, ImportRun::Running(_)) {
            self.import = ImportRun::Idle;
            cx.notify();
        }
    }

    /// Stops the import after the thread it is on.
    pub fn cancel_import(&mut self, cx: &mut Context<Self>) {
        if let ImportRun::Running(running) = &self.import {
            running.cancel.store(true, Ordering::SeqCst);
            cx.notify();
        }
    }

    /// Imports the threads `ids` of `path`. One at a time: a second call while one runs does
    /// nothing.
    pub fn start_import(
        &mut self,
        source: SourceInfo,
        path: PathBuf,
        ids: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.import, ImportRun::Running(_)) || ids.is_empty() {
            return;
        }
        let Some(api) = self.backend.as_ref().and_then(|b| b.settings()) else {
            return;
        };
        let running = Running {
            source,
            total: ids.len(),
            done: Arc::default(),
            cancel: Arc::default(),
        };
        let (done, cancel) = (running.done.clone(), running.cancel.clone());
        self.import = ImportRun::Running(running);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let told = |progress: Progress| done.store(progress.done, Ordering::Relaxed);
                    api.import_threads(source.id, &path, &ids, &cancel, &told)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.import_ended(result, cx));
        })
        .detach();
        // Repaint while it runs: how far it is, is read, not pushed.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let going = this.update(cx, |this, cx| {
                    let going = matches!(this.import, ImportRun::Running(_));
                    if going {
                        cx.notify();
                    }
                    going
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn import_ended(&mut self, result: Result<Outcome, String>, cx: &mut Context<Self>) {
        self.import = match result {
            Ok(outcome) => {
                self.toast(notice(&outcome), None, cx);
                ImportRun::Done(outcome)
            }
            Err(why) => {
                self.toast(
                    ToastSpec::new(Kind::Error, "Nothing was imported").description(why.clone()),
                    None,
                    cx,
                );
                ImportRun::Failed(why)
            }
        };
        self.refresh(cx);
        cx.notify();
    }
}

/// "1 thread", "3 threads".
pub fn threads(n: usize) -> String {
    plural(n, "thread", "threads")
}

/// The notice an ended import gives.
fn notice(outcome: &Outcome) -> ToastSpec {
    let mut title = format!("Imported {}", threads(outcome.imported.len()));
    if outcome.cancelled {
        title.push_str(", then stopped");
    }
    let (kind, mut detail) = match outcome.failed.len() {
        0 => (Kind::Success, String::new()),
        n => (
            Kind::Warning,
            format!("{} could not be imported. ", threads(n)),
        ),
    };
    if !outcome.imported.is_empty() {
        detail.push_str("In No project.");
    }
    let spec = ToastSpec::new(kind, title);
    match detail.trim() {
        "" => spec,
        detail => spec.description(detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_says_what_came_in() {
        let outcome = Outcome {
            imported: vec!["a".into()],
            ..Default::default()
        };
        let spec = notice(&outcome);
        assert_eq!(
            (spec.kind, spec.title.as_str()),
            (Kind::Success, "Imported 1 thread")
        );
        assert_eq!(spec.description.as_deref(), Some("In No project."));
        let outcome = Outcome {
            failed: vec![("x".into(), "y".into()), ("z".into(), "w".into())],
            cancelled: true,
            ..Default::default()
        };
        let spec = notice(&outcome);
        assert_eq!(spec.title, "Imported 0 threads, then stopped");
        assert_eq!(spec.kind, Kind::Warning);
        assert_eq!(
            spec.description.as_deref(),
            Some("2 threads could not be imported.")
        );
    }
}
