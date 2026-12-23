//! What was imported (`imports.json` in the data folder; the store's schema stays as it is):
//! for each imported thread, its source, the source's own id, the thread it became, when, and
//! the folder it had there. A file that cannot be read says nothing was imported and is never
//! written over.
//!
//! Ours.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::project_data::write_atomic;

const FILE: &str = "imports.json";

/// One imported thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The source's id (`SourceInfo::id`).
    pub source: String,
    /// The source's own id of the thread.
    pub id: String,
    /// The thread here.
    pub session: String,
    /// When it came in, milliseconds since the epoch.
    pub at: i64,
    /// The folder it ran in there, as the source wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Doc {
    #[serde(default)]
    threads: Vec<Record>,
}

/// The side file.
pub struct Imports {
    path: PathBuf,
    write: Mutex<()>,
}

impl Imports {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE),
            write: Mutex::new(()),
        }
    }

    /// `Ok` with an empty list for a file that is not there.
    fn read(&self) -> Result<Doc> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                anyhow::anyhow!(
                    "{FILE} in the data folder can't be read: {e}. Fix or remove it; it is not \
                     overwritten."
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Doc::default()),
            Err(e) => bail!("reading {FILE} in the data folder: {e}"),
        }
    }

    /// `(source id, thread here)` of everything imported from `source`, oldest first. An id is
    /// there once for each copy made of it.
    pub fn of_source(&self, source: &str) -> Vec<(String, String)> {
        self.read()
            .unwrap_or_default()
            .threads
            .into_iter()
            .filter(|r| r.source == source)
            .map(|r| (r.id, r.session))
            .collect()
    }

    /// Thread here → when it came in.
    pub fn arrivals(&self) -> HashMap<String, i64> {
        self.read()
            .unwrap_or_default()
            .threads
            .into_iter()
            .map(|r| (r.session, r.at))
            .collect()
    }

    pub fn add(&self, record: Record) -> Result<()> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut doc = self.read()?;
        doc.threads.push(record);
        write_atomic(&self.path, serde_json::to_string_pretty(&doc)?.as_bytes())
    }

    /// Takes back the record of a thread that was not stored after all.
    pub fn remove(&self, session: &str) -> Result<()> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut doc = self.read()?;
        doc.threads.retain(|r| r.session != session);
        write_atomic(&self.path, serde_json::to_string_pretty(&doc)?.as_bytes())
    }
}
