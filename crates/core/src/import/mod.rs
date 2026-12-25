//! Import threads (CP11.19): conversations another app stored, copied into Athena from
//! Settings ▸ General ▸ Import threads. Each app is a [`Source`] (what it is, where it is looked
//! for, how it is opened) whose [`Importer`] lists the threads there and reads one of them whole
//! into Athena's own [`Message`]s. `sources.rs` and `opencode/` (CP11.20) hold the sources,
//! `sqlite.rs` reads a copy of a database, `history.rs` makes a history a provider accepts,
//! `record.rs` remembers what came in.
//!
//! The source is never written: a database is copied, with its `-wal` file, into a folder under
//! the data folder, the copy is opened read-only, and the folder goes afterwards (files of JSON
//! are read as they are). What is read is
//! data. None of it is run, followed or made a setting; the other app's system prompt is dropped
//! (the thread gets Athena's), and the folder it names is only written down.
//!
//! What arrives (decisions a reader would question):
//!
//! - The thread is in No project (`projects.json`'s kept-out record, CP11.8) with its own title,
//!   dates and model name. The model name is kept although no endpoint here may offer it (the
//!   first message then fails and the model picker fixes it); the provider is kept when an
//!   endpoint of that name exists, else it is the default one.
//! - Like every thread of No project it works in a scratch folder of its own, never in the
//!   folder it ran in (the user moves it to a project). That folder is kept in `imports.json` and
//!   said in a line at the top of the thread that the model does not get.
//! - Every imported thread is marked tainted (`athena_tools::taint`), as if Athena had read its
//!   text in a file: risky commands ask, and the background review's memory writes wait for the
//!   user. Not only one with tool results: a summary holds what they said, and nothing shows that
//!   a file someone picks says truly who wrote what.
//! - A thread already here is listed unticked, and "Select all" leaves it so; ticking it itself
//!   makes a second copy, and the card says so. Nothing is ever updated in place.
//! - The auto-archive sweep counts an imported thread from when it came in (`sessions.rs`): a
//!   year-old thread would otherwise be archived the same day.
//!
//! Ours: t3code imports no threads.

mod history;
mod opencode;
mod record;
mod sources;
mod sqlite;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result, bail};
use athena_llm::conversation::message::Message;
use athena_runtime::ImportedSession;
use athena_store::Store;

use crate::providers::Settings;
use crate::{Core, transcript};

pub(crate) use record::Imports;
pub use record::Record;

/// The folder under the data folder the copies of databases are made in.
const WORK: &str = "import-tmp";
/// A title is at most this long.
const TITLE_CHARS: usize = 120;
/// A title made from the first message is at most this long.
const FIRST_WORDS: usize = 60;
/// What the taint of an imported thread says was read.
const TAINT: &str = "an imported thread";

/// What a source is, for the screen that offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    /// Kept in `imports.json`: it never changes.
    pub id: &'static str,
    pub name: &'static str,
    /// What to pick, said after "Pick".
    pub wants: &'static str,
}

/// An app whose threads can be imported.
pub trait Source: Send + Sync {
    fn info(&self) -> SourceInfo;
    /// The databases or files found in the usual places (nothing is opened). Blocking.
    fn usual(&self, places: &Places) -> Vec<PathBuf>;
    /// Opens what the user picked: a file, or a folder the source knows how to look in. `work` is
    /// an empty folder for copies, the caller's to remove once the importer is dropped. Blocking.
    fn open(&self, picked: &Path, work: &Path) -> Result<Box<dyn Importer>>;
}

/// An opened source. Blocking.
pub trait Importer {
    /// What this version of the source has no place for and an import therefore lacks, as nouns
    /// ("models", "thinking"): said above the list, so that a renamed column is seen.
    fn missing(&self) -> Vec<&'static str>;
    /// The threads there, without their messages.
    fn list(&mut self) -> Result<Vec<Found>>;
    /// The thread `id` (a [`Found::id`]) whole.
    fn read(&mut self, id: &str) -> Result<Thread>;
}

/// A thread a source holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The source's own id.
    pub id: String,
    /// Empty when the source has none and no message to make one from.
    pub title: String,
    /// Milliseconds since the epoch; 0 when the source does not say.
    pub created_ms: i64,
    pub updated_ms: i64,
    /// Messages of the user and the assistant.
    pub messages: usize,
    /// The folder it ran in, as the source wrote it.
    pub folder: Option<String>,
    pub archived: bool,
    /// A subagent's thread (one with a parent).
    pub subagent: bool,
}

/// One thread, read whole. Its messages need not be a valid history: [`history::settle`] makes
/// them one.
#[derive(Clone, Debug, Default)]
pub struct Thread {
    pub title: Option<String>,
    pub created_ms: i64,
    pub updated_ms: i64,
    pub folder: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub messages: Vec<Message>,
    /// Messages or parts of them that could not be read and were left out.
    pub unreadable: usize,
}

/// Where the sources look first. Nothing outside these folders is opened without the user picking
/// it, and a test gives its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// `%LOCALAPPDATA%`.
    pub local: Option<PathBuf>,
    /// `%APPDATA%`.
    pub roaming: Option<PathBuf>,
    /// The user's folder.
    pub home: Option<PathBuf>,
    /// The folder a source's own environment variable names.
    pub named: Option<PathBuf>,
    /// `XDG_DATA_HOME`.
    pub data_home: Option<PathBuf>,
}

impl Places {
    /// This user's folders. A test instance (`ATHENA_HOME`, the checks' data folder) has none, so
    /// that it never looks at the real ones; `ATHENA_IMPORT_ROOT` puts them all under one folder.
    pub fn of_this_user() -> Self {
        if let Some(root) = std::env::var_os("ATHENA_IMPORT_ROOT") {
            return Self::under(Path::new(&root));
        }
        if std::env::var_os("ATHENA_HOME").is_some() {
            return Self::default();
        }
        Self {
            local: dirs::data_local_dir(),
            roaming: dirs::data_dir(),
            home: dirs::home_dir(),
            named: sources::named_by_environment(),
            data_home: std::env::var_os("XDG_DATA_HOME")
                .filter(|h| !h.is_empty())
                .map(PathBuf::from),
        }
    }

    /// All of them under `root` (`local`, `roaming`, `home`).
    pub fn under(root: &Path) -> Self {
        Self {
            local: Some(root.join("local")),
            roaming: Some(root.join("roaming")),
            home: Some(root.join("home")),
            named: None,
            data_home: None,
        }
    }
}

/// The sources, in the order the screen offers them.
fn all() -> &'static [&'static dyn Source] {
    &[&sources::Agent, &sources::Port, &opencode::OpenCode]
}

/// What the screen offers to import from.
pub fn sources() -> Vec<SourceInfo> {
    all().iter().map(|s| s.info()).collect()
}

fn source(id: &str) -> Result<&'static dyn Source> {
    all()
        .iter()
        .copied()
        .find(|s| s.info().id == id)
        .with_context(|| format!("No source {id}."))
}

/// A thread of a scan, and what Athena knows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub found: Found,
    /// The thread here it became, when it was imported before and is still here.
    pub imported: Option<String>,
}

impl Listed {
    /// Ticked when the list is first shown: not here yet, not archived, not a subagent's.
    pub fn ticked_at_first(&self) -> bool {
        self.imported.is_none() && !self.found.archived && !self.found.subagent
    }
}

/// What a source was found to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    /// Newest first.
    pub threads: Vec<Listed>,
    /// Threads with no messages, left out.
    pub empty: usize,
    /// What the source does not say of its threads ([`Importer::missing`]).
    pub missing: Vec<&'static str>,
}

/// How far an import is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Threads dealt with.
    pub done: usize,
    pub total: usize,
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The new threads' ids.
    pub imported: Vec<String>,
    /// Threads that could not be imported: their titles and why.
    pub failed: Vec<(String, String)>,
    /// Messages or parts of them left out of the imported threads because they could not be read.
    pub unreadable: usize,
    /// Stopped by Cancel; the threads already imported stay, whole.
    pub cancelled: bool,
}

impl Core {
    /// What [`Core::import_scan`] can be pointed at without the file picker: what a source's
    /// usual places hold. Blocking.
    pub fn import_usual(&self, id: &str) -> Result<Vec<PathBuf>> {
        Ok(source(id)?.usual(&self.import_places()))
    }

    /// The places the sources look in first.
    pub fn import_places(&self) -> Places {
        self.import_places
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Looks somewhere else for the usual places (tests).
    pub fn set_import_places(&self, places: Places) {
        *self.import_places.lock().unwrap_or_else(|e| e.into_inner()) = places;
    }

    /// Lists the threads in `picked`, a source's database, file or folder. Blocking.
    pub fn import_scan(&self, id: &str, picked: &Path) -> Result<Scan> {
        let source = source(id)?;
        let _one = self.importing.lock().unwrap_or_else(|e| e.into_inner());
        let work = Work::new(&self.data_dir)?;
        let mut importer = source.open(picked, work.path())?;
        let mut found = importer.list()?;
        let missing = importer.missing();
        drop(importer);
        let before = found.len();
        found.retain(|f| f.messages > 0);
        let empty = before - found.len();
        // Newest first; threads of the same time keep the source's order.
        found.sort_by_key(|f| std::cmp::Reverse(f.updated_ms));
        let here = self.imported_here(id);
        let threads = found
            .into_iter()
            .map(|mut found| {
                found.title = title(&found.title, &[]);
                Listed {
                    imported: here.get(&found.id).cloned(),
                    found,
                }
            })
            .collect();
        Ok(Scan {
            threads,
            empty,
            missing,
        })
    }

    /// Original id → the thread here, of the threads imported from source `id` that still exist
    /// (the latest, when there are more copies).
    fn imported_here(&self, id: &str) -> HashMap<String, String> {
        let store = self.runtime.store();
        self.import_record
            .of_source(id)
            .into_iter()
            .filter(|(_, session)| store.session(session).ok().flatten().is_some())
            .collect()
    }

    /// Copies the threads `ids` of `picked` in, one at a time, telling `progress` how many are
    /// done; stops between two once `cancel` is set. A thread that cannot be read is skipped and
    /// named in the outcome. Blocking.
    pub fn import_threads(
        &self,
        id: &str,
        picked: &Path,
        ids: &[String],
        cancel: &AtomicBool,
        progress: &dyn Fn(Progress),
    ) -> Result<Outcome> {
        let source = source(id)?;
        let _one = self.importing.lock().unwrap_or_else(|e| e.into_inner());
        let work = Work::new(&self.data_dir)?;
        let mut importer = source.open(picked, work.path())?;
        let titles: HashMap<String, String> = importer
            .list()?
            .into_iter()
            .map(|f| (f.id, title(&f.title, &[])))
            .collect();
        let settings = Settings::load(&self.data_dir);
        let total = ids.len();
        let mut outcome = Outcome::default();
        for (done, original) in ids.iter().enumerate() {
            let listed = titles.get(original).map_or("", String::as_str);
            progress(Progress { done, total });
            if cancel.load(Ordering::SeqCst) {
                outcome.cancelled = true;
                break;
            }
            let added = importer.read(original).and_then(|thread| {
                // A Cancel pressed while a long thread was read: it is not added.
                if cancel.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                let unreadable = thread.unreadable;
                let session =
                    self.add_imported(source.info(), (original, listed), thread, &settings)?;
                Ok(Some((session, unreadable)))
            });
            match added {
                Ok(Some((session, unreadable))) => {
                    outcome.imported.push(session);
                    outcome.unreadable += unreadable;
                }
                Ok(None) => {
                    outcome.cancelled = true;
                    break;
                }
                Err(error) => {
                    tracing::warn!("importing {original}: {error:#}");
                    let name = match listed {
                        "" => original,
                        title => title,
                    };
                    outcome
                        .failed
                        .push((name.to_string(), format!("{error:#}")));
                }
            }
        }
        if !outcome.cancelled {
            progress(Progress { done: total, total });
        }
        Ok(outcome)
    }

    /// Stores one thread, whole or not at all. Returns its id. `original` and `listed`: the
    /// source's id and the title the list showed.
    fn add_imported(
        &self,
        source: SourceInfo,
        (original, listed): (&str, &str),
        thread: Thread,
        settings: &Settings,
    ) -> Result<String> {
        let mut messages = history::settle(thread.messages);
        if messages.is_empty() {
            bail!("it has no messages");
        }
        let provider = thread
            .provider
            .filter(|p| settings.provider(p).is_some())
            .or_else(|| settings.active().map(|p| p.id.clone()))
            .unwrap_or_default();
        let model = thread
            .model
            .filter(|m| !m.trim().is_empty())
            .or_else(|| settings.model.clone())
            .unwrap_or_default();
        // A time to come (a clock that was wrong) would keep it at the top of the sidebar.
        let now = chrono::Utc::now().timestamp_millis();
        let created_at = if thread.created_ms > 0 {
            thread.created_ms.min(now)
        } else {
            now
        };
        date_messages(&mut messages, created_at / 1000, now / 1000);
        let session = Store::new_session_id();
        let given = thread.title.as_deref().filter(|t| !t.trim().is_empty());
        let title = title(given.unwrap_or(listed), &messages);
        // Before the thread exists, so that no list ever shows it in a folder's project, and so
        // that a second look knows it even if the app closes right after it is stored.
        self.project_data
            .keep_out(std::slice::from_ref(&session))
            .context("putting it in No project")?;
        let recorded = self.import_record.add(Record {
            source: source.id.to_string(),
            id: original.to_string(),
            session: session.clone(),
            at: now,
            folder: thread.folder.clone(),
        });
        if let Err(error) = recorded {
            let _ = self.project_data.let_in(std::slice::from_ref(&session));
            return Err(error);
        }
        athena_tools::taint::save(&self.data_dir, &session, &[TAINT.to_string()]);
        if let Some(folder) = thread.folder.as_deref().filter(|f| !f.trim().is_empty()) {
            messages.insert(0, where_it_ran(source, folder, created_at));
        }
        let stored = self.runtime.import_session(
            ImportedSession {
                id: session.clone(),
                title: Some(title),
                provider,
                model,
                created_at,
                updated_at: thread.updated_ms.min(now).max(created_at),
            },
            &messages,
        );
        if let Err(error) = stored {
            let _ = self.project_data.let_in(std::slice::from_ref(&session));
            let _ = self.import_record.remove(&session);
            athena_tools::taint::forget(&self.data_dir, &session);
            return Err(error);
        }
        Ok(session)
    }
}

/// Gives a message with no time, or one that cannot be (not between 1970 and `now`), the time of
/// the message before it, the first one `start`. Seconds.
fn date_messages(messages: &mut [Message], start: i64, now: i64) {
    let mut last = start;
    for message in messages {
        if message.created <= 0 || message.created > now {
            message.created = last;
        }
        last = message.created;
    }
}

/// A title on one line, at most [`TITLE_CHARS`]; an empty one is made from the first thing the
/// user typed, else it says what it is.
fn title(given: &str, messages: &[Message]) -> String {
    let one = |text: &str, most: usize| {
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        words.chars().take(most).collect::<String>()
    };
    let given = one(given, TITLE_CHARS);
    if !given.is_empty() {
        return given;
    }
    let first = transcript::user_messages(messages, None)
        .into_iter()
        .map(|m| one(athena_store::user_request(&m.text), FIRST_WORDS))
        .find(|t| !t.is_empty());
    first.unwrap_or_else(|| "Untitled thread".to_string())
}

/// The line at the top of a thread that ran in a folder: for the reader, not for the model.
fn where_it_ran(source: SourceInfo, folder: &str, created_at: i64) -> Message {
    // In backticks, one line: the folder's name is the other app's text.
    let folder: String = folder
        .chars()
        .filter(|c| !c.is_control() && *c != '`')
        .take(400)
        .collect();
    let mut note = Message::assistant()
        .with_text(format!(
            "*Imported from {}. It ran in* `{folder}`",
            source.name
        ))
        .with_visibility(true, false)
        .with_generated_id_if_missing();
    note.created = created_at / 1000;
    note
}

/// Removes what a crash left of a copy: it is someone's conversations (`Core::start`).
pub(crate) fn remove_copies(data_dir: &Path) {
    let all = data_dir.join(WORK);
    match std::fs::remove_dir_all(&all) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!("removing the import's copy in {}: {error}", all.display());
        }
        _ => {}
    }
}

/// The folder copies are made in while a source is read; removed afterwards, and by the app's
/// next start or the next look if the process ended first.
struct Work {
    path: PathBuf,
}

impl Work {
    fn new(data_dir: &Path) -> Result<Self> {
        let all = data_dir.join(WORK);
        remove_copies(data_dir);
        let path = all.join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir_all(&path)
            .with_context(|| format!("making a folder for the copy in {}", all.display()))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Some(data_dir) = self.path.parent().and_then(Path::parent) {
            remove_copies(data_dir);
        }
    }
}
