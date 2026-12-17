//! `python-envs.json` in the data folder (AGENTS.md rule 4: a side file, not the store): the
//! Python environment the user picked for each root and subproject, and the ones the user added,
//! each with its scope (Zed keeps both in its workspace database).
//!
//! Only the user's own picks are kept (`picked`): nothing Athena suggests is written here, so an
//! entry is always consent to activate that environment there. The first CP11.4 build (never
//! released) wrote the default it chose by itself under `chosen`, mixed with real picks; that key
//! is not read, so such an entry activates nothing (the user picks again).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::{Place, Scope, Toolchain};

const FILE: &str = "python-envs.json";

/// An added environment and where it is offered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub scope: Scope,
    /// The root's key (`Place::root_key`) for a project or subproject scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// The subproject for a subproject scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subproject: Option<String>,
    pub toolchain: Toolchain,
}

impl Added {
    /// Whether it is offered at `place`.
    pub fn offered_at(&self, place: &Place) -> bool {
        match self.scope {
            Scope::Global => true,
            Scope::Project => self.root.as_deref() == Some(place.root_key().as_str()),
            Scope::Subproject => {
                self.root.as_deref() == Some(place.root_key().as_str())
                    && self.subproject.as_deref() == Some(place.subproject.as_str())
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Record {
    /// `<root key>|<subproject>` → the environment the user picked there.
    #[serde(default)]
    picked: BTreeMap<String, Toolchain>,
    #[serde(default)]
    added: Vec<Added>,
}

pub struct PythonEnvs {
    path: PathBuf,
    record: Mutex<Record>,
}

fn key(place: &Place) -> String {
    format!("{}|{}", place.root_key(), place.subproject)
}

impl PythonEnvs {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let record = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            record: Mutex::new(record),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, record: &Record) {
        if let Ok(bytes) = serde_json::to_vec_pretty(record) {
            let _ = crate::config::replace_file(&self.path, &bytes);
        }
    }

    /// What the user picked at `place` (never a suggestion).
    pub fn picked(&self, place: &Place) -> Option<Toolchain> {
        self.lock().picked.get(&key(place)).cloned()
    }

    /// The user's pick at `place` (`None`: the pick is forgotten).
    pub fn pick(&self, place: &Place, toolchain: Option<&Toolchain>) {
        let mut record = self.lock();
        match toolchain {
            Some(toolchain) => {
                record.picked.insert(key(place), toolchain.clone());
            }
            None => {
                record.picked.remove(&key(place));
            }
        }
        self.save(&record);
    }

    /// The added environments offered at `place`, in the order added.
    pub fn added_at(&self, place: &Place) -> Vec<Added> {
        self.lock()
            .added
            .iter()
            .filter(|added| added.offered_at(place))
            .cloned()
            .collect()
    }

    /// Adds `toolchain` at `place` with `scope` (again: moved to the end, renamed).
    pub fn add(&self, place: &Place, toolchain: Toolchain, scope: Scope) -> Added {
        let added = Added {
            scope,
            root: (scope != Scope::Global).then(|| place.root_key()),
            subproject: (scope == Scope::Subproject).then(|| place.subproject.clone()),
            toolchain,
        };
        let mut record = self.lock();
        record.added.retain(|old| {
            !(old.scope == added.scope
                && old.root == added.root
                && old.subproject == added.subproject
                && super::norm(&old.toolchain.path) == super::norm(&added.toolchain.path))
        });
        record.added.push(added.clone());
        self.save(&record);
        added
    }

    /// Removes an added environment offered at `place`; a pick of it there goes too.
    pub fn remove(&self, place: &Place, toolchain: &Toolchain, scope: Scope) -> bool {
        let mut record = self.lock();
        let before = record.added.len();
        record.added.retain(|old| {
            !(old.scope == scope && old.offered_at(place) && old.toolchain.same(toolchain))
        });
        let removed = record.added.len() != before;
        if removed {
            let key = key(place);
            if record.picked.get(&key).is_some_and(|c| c.same(toolchain)) {
                record.picked.remove(&key);
            }
            self.save(&record);
        }
        removed
    }
}
