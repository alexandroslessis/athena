//! "Check for updates" (CP10.6): where the user is in finding, downloading and installing a newer
//! Athena. Settings ▸ About shows [`UpdateState`] and sends the user's presses here; the work is
//! `athena_core::update` (GitHub's latest release, a download checked against the release's
//! SHA-256 file, starting the installer), reached through [`crate::settings::api::SettingsApi`].
//!
//! It lives in the app model, not in the Settings screen, so closing Settings does not lose a
//! download in progress. Nothing here starts by itself: no check at start, no timer; every step is
//! the user's press ("Check for updates", "Download", "Install and restart" and its second
//! question). Every call runs on the background executor (ground rule 5); the progress is two
//! atomics a ticker reads while the download is under way.
//!
//! Installing hands over to the installer and then asks the frame to close the app
//! ([`super::ModelEvent::InstallStarted`]): the installer waits for `athena.exe` to exit
//! (`installer/athena.nsi`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use athena_core::update::{Check, Release};
use gpui_kit::{AppContext as _, Context};

use super::{AppModel, ModelEvent};

/// How much of a download has arrived: written by the download's thread, read by the screen.
#[derive(Debug, Default)]
pub struct UpdateProgress {
    done: AtomicU64,
    /// 0: not known.
    total: AtomicU64,
}

impl UpdateProgress {
    pub fn set(&self, done: u64, total: Option<u64>) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total.unwrap_or(0), Ordering::Relaxed);
    }

    /// `(bytes so far, bytes in all when known)`.
    pub fn get(&self) -> (u64, Option<u64>) {
        let total = self.total.load(Ordering::Relaxed);
        (self.done.load(Ordering::Relaxed), (total > 0).then_some(total))
    }
}

/// What Settings ▸ About shows of updating.
#[derive(Clone, Debug, Default)]
pub enum UpdateState {
    /// Nothing asked yet.
    #[default]
    Idle,
    /// Asking GitHub.
    Checking,
    /// The latest release is this version or older (the running build is ahead of it).
    UpToDate {
        /// The latest release, `x.y.z`.
        latest: String,
        /// The running build is newer than the latest release.
        ahead: bool,
    },
    /// A newer release, with its notes.
    Available(Release),
    Downloading {
        release: Release,
        progress: Arc<UpdateProgress>,
    },
    /// Downloaded and checked against the release's hash; waits for "Install and restart".
    Ready { release: Release, path: PathBuf },
    /// The installer was started; the app is closing.
    Installing { version: String },
    /// A step failed (what to show); with the release when the download can be tried again.
    Failed {
        error: String,
        release: Option<Release>,
    },
}

impl UpdateState {
    /// A step is under way (the page disables "Check for updates").
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. } | Self::Installing { .. })
    }
}

impl AppModel {
    /// Where updating is.
    pub fn update(&self) -> &UpdateState {
        &self.update
    }

    /// Sets the state (a story or a test shows each state without a network).
    pub fn set_update(&mut self, state: UpdateState, cx: &mut Context<Self>) {
        self.update = state;
        cx.notify();
    }

    /// "Check for updates": asks GitHub for the latest release.
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update.busy() {
            return;
        }
        let Some(api) = self.backend.as_ref().and_then(|b| b.settings()) else {
            self.update = UpdateState::Failed {
                error: "Updating needs the app's backend, which is not running.".into(),
                release: None,
            };
            cx.notify();
            return;
        };
        self.update = UpdateState::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { api.check_update() }).await;
            let _ = this.update(cx, |this, cx| {
                // A check that comes back after the user did something else changes nothing.
                if !matches!(this.update, UpdateState::Checking) {
                    return;
                }
                this.update = match found {
                    Ok(Check::Newer(release)) => UpdateState::Available(release),
                    Ok(Check::Same(latest)) => UpdateState::UpToDate { latest, ahead: false },
                    Ok(Check::Older { latest }) => UpdateState::UpToDate { latest, ahead: true },
                    Err(error) => UpdateState::Failed { error, release: None },
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// "Download": the installer into the data folder's `updates/`, checked against its hash.
    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let release = match &self.update {
            UpdateState::Available(release) => release.clone(),
            UpdateState::Failed { release: Some(release), .. } => release.clone(),
            _ => return,
        };
        let Some(api) = self.backend.as_ref().and_then(|b| b.settings()) else {
            return;
        };
        let progress = Arc::new(UpdateProgress::default());
        self.update = UpdateState::Downloading {
            release: release.clone(),
            progress: progress.clone(),
        };
        cx.notify();
        let version = release.version.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { api.download_update(&release, &progress) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let UpdateState::Downloading { release, .. } = &this.update else {
                    return;
                };
                let release = release.clone();
                this.update = match found {
                    Ok(path) => UpdateState::Ready { release, path },
                    Err(error) => UpdateState::Failed { error, release: Some(release) },
                };
                cx.notify();
            });
        })
        .detach();
        // Repaint while it downloads: the progress is read from the atomics, not pushed.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let still = this.update(cx, |this, cx| {
                    let going = matches!(&this.update,
                        UpdateState::Downloading { release, .. } if release.version == version);
                    if going {
                        cx.notify();
                    }
                    going
                });
                if !still.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// "Install and restart", after the second question: starts the installer, then the frame
    /// closes the app.
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Ready { release, path } = &self.update else {
            return;
        };
        let (version, path) = (release.version.clone(), path.clone());
        let Some(api) = self.backend.as_ref().and_then(|b| b.settings()) else {
            return;
        };
        self.update = UpdateState::Installing { version: version.clone() };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { api.install_update(&path) }).await;
            let _ = this.update(cx, |this, cx| {
                match started {
                    Ok(()) => cx.emit(ModelEvent::InstallStarted { version }),
                    Err(error) => {
                        this.update = UpdateState::Failed { error, release: None };
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
