//! Another app's SQLite database, read without touching it: the database and its `-wal` file are
//! copied into a folder of ours and the copy is opened read-only. Opening the original, even
//! read-only, would let SQLite write its `-shm` file beside it, and the app that owns it may be
//! running. The `-wal` holds what was committed but not yet moved into the database, so it is
//! copied too; the `-shm` is rebuilt.
//!
//! A copy taken while the other app writes can be torn. SQLite checks the log's frames and drops a
//! half-written end; the database itself is copied again when it changed meanwhile, and refused
//! when it never holds still. A database with an unfinished write beside it (a `-journal`) is
//! refused too: only a rollback makes it whole, and a rollback can delete a file whose path the
//! journal names, which is outside our folder. A database that reads as damaged is said so.
//!
//! Also the tolerant readers the sources need: other apps' schemas differ by version, so a column
//! is asked for only when the table has it, and a value of an unexpected type is read as best it
//! can be.
//!
//! Ours.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};

/// The names of the copy.
const COPY: &str = "copy.db";
/// How often a database that changes while it is copied is copied again, and the pause between.
const TRIES: usize = 5;
const PAUSE: Duration = Duration::from_millis(100);
/// How a rollback journal with something to roll back starts (SQLite's file format).
const JOURNAL_MAGIC: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
/// The latest time taken for a time (the end of the year 9999), in milliseconds.
const LATEST_MS: i64 = 253_402_300_799_000;

/// A copy of `db` (and its `-wal`) in `work`, opened read-only.
pub(crate) fn open_copy(db: &Path, work: &Path) -> Result<Connection> {
    if !db.is_file() {
        bail!("{} is not a file.", db.display());
    }
    let copy = work.join(COPY);
    copy_settled(db, &copy, || {})?;
    let conn = Connection::open_with_flags(
        &copy,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening the copy of {}", db.display()))?;
    // The file is not ours: nothing its schema holds may call a function with side effects.
    conn.pragma_update(None, "trusted_schema", false)?;
    // The first read finds a file that is no database, or a torn copy.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .with_context(|| {
            format!(
                "{} can't be read as a database. If the app that owns it is running, close it \
                 and try again",
                db.display()
            )
        })?;
    Ok(conn)
}

/// Copies `db` and its `-wal` to `copy`, again while `db` changes under it (a checkpoint of the app
/// that owns it moves the log into the database: a copy across one lacks rows without a sign).
/// `copied` runs after each try, before the look (a test writes in it).
fn copy_settled(db: &Path, copy: &Path, mut copied: impl FnMut()) -> Result<()> {
    let mut unfinished = false;
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(PAUSE);
        }
        unfinished = has_journal(db);
        if unfinished {
            continue;
        }
        let before = stamp(db)?;
        copy_writable(db, copy)?;
        let (wal, wal_copy) = (beside(db, "-wal"), beside(copy, "-wal"));
        if wal.is_file() {
            copy_writable(&wal, &wal_copy)?;
        } else if wal_copy.exists() {
            // An earlier try's: it does not belong to this copy.
            std::fs::remove_file(&wal_copy)?;
        }
        copied();
        if stamp(db)? == before && !has_journal(db) {
            return Ok(());
        }
    }
    if unfinished {
        bail!(
            "{} has an unfinished write beside it (its -journal file). Start the app that owns it \
             and close it again, then try again.",
            db.display()
        );
    }
    bail!(
        "{} keeps changing while it is copied. Close the app that owns it and try again.",
        db.display()
    )
}

/// The size and time of last change, to see that a file held still.
fn stamp(path: &Path) -> Result<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).with_context(|| format!("looking at {}", path.display()))?;
    Ok((meta.len(), meta.modified().ok()))
}

/// Whether a rollback journal with something in it is beside `db` (a finished one is empty, or its
/// start is zeroed).
fn has_journal(db: &Path) -> bool {
    let mut start = [0; 8];
    std::fs::File::open(beside(db, "-journal"))
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == JOURNAL_MAGIC)
}

/// The file beside `db` with `suffix` added to its name.
fn beside(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Copies `from`, and makes the copy writable so that it can be removed again.
fn copy_writable(from: &Path, to: &Path) -> Result<()> {
    std::fs::copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    let mut permissions = std::fs::metadata(to)?.permissions();
    if permissions.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(to, permissions)?;
    }
    Ok(())
}

/// The columns of `table` (empty: no such table).
pub(crate) fn columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut statement = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let names = statement.query_map([table], |row| row.get::<_, String>(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// `column` when the table has it, else `NULL`, for a select list.
pub(crate) fn optional(have: &HashSet<String>, column: &str) -> String {
    if have.contains(column) {
        column.to_string()
    } else {
        "NULL".to_string()
    }
}

/// A column as text, whatever it was stored as; `None` for NULL.
pub(crate) fn text(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<String>> {
    Ok(match row.get_ref(at)? {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(n) => Some(n.to_string()),
        ValueRef::Text(t) | ValueRef::Blob(t) => Some(String::from_utf8_lossy(t).into_owned()),
    })
}

/// A column as a flag (a number other than 0, or `true`); NULL is not set.
pub(crate) fn flag(row: &Row<'_>, at: usize) -> rusqlite::Result<bool> {
    Ok(match row.get_ref(at)? {
        ValueRef::Integer(n) => n != 0,
        ValueRef::Real(n) => n != 0.,
        ValueRef::Text(t) => matches!(t, b"1" | b"true"),
        ValueRef::Null | ValueRef::Blob(_) => false,
    })
}

/// A number as milliseconds since the epoch: it is seconds or milliseconds; 0 when it is neither,
/// or past the year 9999.
pub(crate) fn number_ms(n: f64) -> i64 {
    // Milliseconds from 1e11 on (seconds would be past the year 5000).
    let ms = if n >= 1e11 { n } else { n * 1000. };
    if ms > 0. && ms <= LATEST_MS as f64 {
        ms as i64
    } else {
        0
    }
}

/// A time column as milliseconds since the epoch: seconds or milliseconds as a number, or an
/// RFC 3339 date; 0 when it says neither, or a time past the year 9999.
pub(crate) fn time_ms(row: &Row<'_>, at: usize) -> rusqlite::Result<i64> {
    Ok(match row.get_ref(at)? {
        ValueRef::Integer(n) => number_ms(n as f64),
        ValueRef::Real(n) => number_ms(n),
        ValueRef::Text(t) => {
            let text = String::from_utf8_lossy(t);
            let text = text.trim();
            text.parse::<f64>().map(number_ms).unwrap_or_else(|_| {
                chrono::DateTime::parse_from_rfc3339(text).map_or(0, |d| d.timestamp_millis())
            })
        }
        ValueRef::Null | ValueRef::Blob(_) => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_that_changes_while_it_is_copied_is_copied_again() {
        let dir = athena_testdir::tempdir().unwrap();
        let (db, copy) = (dir.path().join("a.db"), dir.path().join("copy.db"));
        std::fs::write(&db, "one").unwrap();
        std::fs::write(beside(&db, "-wal"), "log").unwrap();
        // The other app moves its log into the database after the first copy.
        let mut tries = 0;
        copy_settled(&db, &copy, || {
            tries += 1;
            if tries == 1 {
                std::fs::write(&db, "one and the log").unwrap();
                std::fs::remove_file(beside(&db, "-wal")).unwrap();
            }
        })
        .unwrap();
        assert_eq!(tries, 2);
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "one and the log");
        assert!(!beside(&copy, "-wal").exists());
        // One that never holds still is refused.
        let mut size = 0;
        let error = copy_settled(&db, &copy, || {
            size += 100;
            std::fs::write(&db, "x".repeat(size)).unwrap();
        })
        .unwrap_err();
        assert!(error.to_string().contains("keeps changing"), "{error}");
    }

    #[test]
    fn a_database_with_an_unfinished_write_is_refused_and_left_alone() {
        let dir = athena_testdir::tempdir().unwrap();
        let work = athena_testdir::tempdir().unwrap();
        let db = dir.path().join("a.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE sessions (id TEXT)")
            .unwrap();
        drop(conn);
        // An empty or zeroed journal has nothing to roll back.
        let journal = beside(&db, "-journal");
        std::fs::write(&journal, [0; 512]).unwrap();
        open_copy(&db, work.path()).unwrap();
        let mut hot = JOURNAL_MAGIC.to_vec();
        hot.resize(512, 1);
        std::fs::write(&journal, &hot).unwrap();
        let error = open_copy(&db, work.path()).unwrap_err();
        assert!(error.to_string().contains("unfinished write"), "{error}");
        assert_eq!(std::fs::read(&journal).unwrap(), hot);
    }

    #[test]
    fn times_are_seconds_milliseconds_or_dates_and_nonsense_is_none() {
        let conn = Connection::open_in_memory().unwrap();
        let ms = |value: &str| {
            conn.query_row(&format!("SELECT {value}"), [], |row| time_ms(row, 0))
                .unwrap()
        };
        assert_eq!(ms("1700000000.5"), 1_700_000_000_500);
        assert_eq!(ms("1700000000500"), 1_700_000_000_500);
        assert_eq!(ms("'2023-11-14T22:13:20Z'"), 1_700_000_000_000);
        for nothing in [
            "NULL",
            "-5",
            "0",
            "'soon'",
            "9e999",
            "1700000000500000000",
            "x'00'",
        ] {
            assert_eq!(ms(nothing), 0, "{nothing}");
        }
    }
}
