//! Whether one of several changes approved together is still the change the user read.
//!
//! **Apply all** opens every diff first and applies them after, so each change applied moves the
//! text under the next, whose diff then can't be the one that was read to the letter: other line
//! numbers, other neighbours. The same added and removed lines are not enough either: when an
//! earlier change took a line out of one section and wrote the same words into another, a later
//! patch of those words follows them there, and the user read it in the first place.
//!
//! So [`Together`] keeps, for every file, **which line each line is**: the lines of the text the
//! user read are numbered, and the diffs applied since are replayed on the numbers. A change
//! ([`Together::same`]) is the one that was read when it removes and adds the same lines, takes
//! away the very lines it was read to take away, and puts its own next to the line they were read
//! next to. Whatever can't be shown to be so is not the same; the user then reads the new diff.
//!
//! One thing may differ: a provenance entry (a SKILL.md's `sources`, which the app writes) that an
//! earlier change of the same session put there already is not added twice.

use std::collections::BTreeMap;

/// A line of a file: its number in the text the user read, or a number of its own when a change
/// wrote it. A file is taken to be as long as the diffs may ask, so no text is needed here.
type LineId = u64;

/// Numbers for written lines start here.
const WRITTEN: LineId = 1 << 40;
const START: LineId = LineId::MAX;
const END: LineId = LineId::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Same,
    Added,
    Removed,
}

#[derive(Debug, PartialEq, Eq)]
struct Line<'a> {
    mark: Mark,
    text: &'a str,
    /// The file ends here without a line ending.
    ends_bare: bool,
}

#[derive(Debug)]
struct Hunk<'a> {
    /// Lines of the old text before it.
    old_at: usize,
    lines: Vec<Line<'a>>,
}

#[derive(Debug)]
struct FileDiff<'a> {
    from: &'a str,
    to: &'a str,
    hunks: Vec<Hunk<'a>>,
}

impl<'a> FileDiff<'a> {
    fn path(&self) -> &'a str {
        let named = |p: &'a str, side: &str| p.strip_prefix(side);
        named(self.to, "b/").or(named(self.from, "a/")).unwrap_or(self.to)
    }
}

/// A part of a skill write's diff: one operation can have several, and a file can come again.
#[derive(Debug)]
enum Part<'a> {
    /// `# the whole skill 'x' and its files are deleted`
    Note(&'a str),
    File(FileDiff<'a>),
}

/// More lines than a file a skill may hold has (1 MiB).
const MAX_LINES: usize = 1 << 21;

/// `12,3` or `12`: how many lines come before the range, and its length.
fn range(text: &str) -> Option<(usize, usize)> {
    let (at, len) = match text.split_once(',') {
        Some((at, len)) => (at.parse::<usize>().ok()?, len.parse().ok()?),
        None => (text.parse::<usize>().ok()?, 1),
    };
    // An empty range names the line before it.
    let before = if len == 0 { at } else { at.checked_sub(1)? };
    (before <= MAX_LINES && len <= MAX_LINES).then_some((before, len))
}

/// Reads a skill write's diff by the counts of its hunks, so no line of a file can pass for a
/// header. `None`: it is not one (a memory write's), or not whole.
fn parse(diff: &str) -> Option<Vec<Part<'_>>> {
    let mut parts = Vec::new();
    let mut lines = diff.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with('#') {
            parts.push(Part::Note(line));
            continue;
        }
        let from = line.strip_prefix("--- ")?;
        let to = lines.next()?.strip_prefix("+++ ")?;
        let mut hunks = Vec::new();
        let mut read_to = 0;
        while let Some(header) = lines.next_if(|l| l.starts_with("@@ ")) {
            let mut ranges = header.strip_prefix("@@ -")?.strip_suffix(" @@")?.split(" +");
            let (old_at, mut old_left) = range(ranges.next()?)?;
            let (_, mut new_left) = range(ranges.next()?)?;
            if old_at < read_to {
                return None;
            }
            read_to = old_at + old_left;
            let mut hunk = Hunk { old_at, lines: Vec::new() };
            while old_left > 0 || new_left > 0 {
                let line = lines.next()?;
                let mark = match line.as_bytes().first()? {
                    b' ' => Mark::Same,
                    b'+' => Mark::Added,
                    b'-' => Mark::Removed,
                    _ => return None,
                };
                if mark != Mark::Added {
                    old_left = old_left.checked_sub(1)?;
                }
                if mark != Mark::Removed {
                    new_left = new_left.checked_sub(1)?;
                }
                let ends_bare = lines.next_if(|l| l.starts_with('\\')).is_some();
                hunk.lines.push(Line { mark, text: &line[1..], ends_bare });
            }
            hunks.push(hunk);
        }
        if hunks.is_empty() {
            return None;
        }
        parts.push(Part::File(FileDiff { from, to, hunks }));
    }
    Some(parts)
}

/// A line of a SKILL.md's `sources` list.
fn is_provenance(path: &str, text: &str) -> bool {
    path.ends_with("/SKILL.md")
        && (text.trim_end() == "sources:"
            || ["- session: \"", "date: \"", "why: \""]
                .iter()
                .any(|key| text.trim_start().starts_with(key)))
}

/// Whether a diff changes anything beyond a SKILL.md's `sources`.
pub(super) fn says_something(diff: &str) -> bool {
    parse(diff).is_none_or(|parts| {
        parts.iter().any(|part| match part {
            Part::Note(_) => true,
            Part::File(file) => file
                .hunks
                .iter()
                .flat_map(|h| &h.lines)
                .any(|l| l.mark != Mark::Same && !is_provenance(file.path(), l.text)),
        })
    })
}

/// A line a diff changes, and where.
struct Changed<'d> {
    line: &'d Line<'d>,
    /// Which run of changed lines it is in, unbroken by a line that stays.
    block: usize,
    /// Where: a removed line in the old text, an added one in the new.
    at: usize,
}

/// The changed lines of a file's diff, in order.
fn changed<'d>(file: &'d FileDiff<'_>) -> Vec<Changed<'d>> {
    let mut out = Vec::new();
    let (mut block, mut added, mut removed) = (0, 0, 0);
    for hunk in &file.hunks {
        block += 1;
        let mut old = hunk.old_at;
        for line in &hunk.lines {
            // What the lines so far have moved the new text by.
            let new = old + added - removed;
            match line.mark {
                Mark::Same => {
                    old += 1;
                    block += 1;
                }
                Mark::Added => {
                    out.push(Changed { line, block, at: new });
                    added += 1;
                }
                Mark::Removed => {
                    out.push(Changed { line, block, at: old });
                    old += 1;
                    removed += 1;
                }
            }
        }
    }
    out
}

/// `text` after `changes`, the added lines numbered by `ids`. `None`: it does not reach that far.
fn after(text: &[LineId], changes: &[Changed<'_>], ids: &[LineId]) -> Option<Vec<LineId>> {
    let mut gone = vec![false; text.len()];
    for change in changes.iter().filter(|c| c.line.mark == Mark::Removed) {
        *gone.get_mut(change.at)? = true;
    }
    let mut kept = text.iter().zip(gone).filter(|(_, gone)| !gone).map(|(id, _)| *id);
    let mut out = Vec::with_capacity(text.len() + ids.len());
    for (change, id) in changes.iter().zip(ids) {
        if change.line.mark == Mark::Added {
            while out.len() < change.at {
                out.push(kept.next()?);
            }
            out.push(*id);
        }
    }
    out.extend(kept);
    Some(out)
}

fn neighbour(text: &[LineId], at: usize, before: bool) -> LineId {
    match before {
        true => at.checked_sub(1).map_or(START, |i| text[i]),
        false => text.get(at + 1).copied().unwrap_or(END),
    }
}

/// The texts of the changes approved together, line by line (the module doc).
#[derive(Clone, Debug)]
pub struct Together {
    /// How long a file is taken to be: further than any of the diffs reaches.
    length: u64,
    files: BTreeMap<String, Vec<LineId>>,
    written: LineId,
    /// A diff was applied that can't be followed: nothing after it is known to be the same.
    lost: bool,
}

impl Together {
    /// For the changes whose diffs, all made from the text as it is now, are `read`.
    pub fn new<'a>(read: impl IntoIterator<Item = &'a str>) -> Self {
        let (mut furthest, mut lines) = (0, 0);
        for diff in read {
            lines += diff.lines().count();
            for part in parse(diff).unwrap_or_default() {
                if let Part::File(file) = part {
                    let last = file.hunks.last().map_or(0, |h| h.old_at + h.lines.len());
                    furthest = furthest.max(last);
                }
            }
        }
        Self {
            length: (furthest + lines + 1) as u64,
            files: BTreeMap::new(),
            written: WRITTEN,
            lost: false,
        }
    }

    fn as_read(&self) -> Vec<LineId> {
        (0..self.length).collect()
    }

    /// Whether `now`, made from the text the changes applied so far left, is the change the user
    /// read as `read`.
    pub fn same(&self, read: &str, now: &str) -> bool {
        let (Some(read_parts), Some(now_parts)) = (parse(read), parse(now)) else {
            return read == now;
        };
        !self.lost
            && read_parts.len() == now_parts.len()
            && self.same_parts(&read_parts, &now_parts).is_some()
    }

    fn same_parts(&self, read: &[Part<'_>], now: &[Part<'_>]) -> Option<()> {
        // A later part of one diff is made from what the parts before it left.
        let mut texts: BTreeMap<&str, [Vec<LineId>; 2]> = BTreeMap::new();
        let mut next = self.written;
        for parts in read.iter().zip(now) {
            let (read, now) = match parts {
                (Part::Note(read), Part::Note(now)) if read == now => continue,
                (Part::File(read), Part::File(now)) if (read.from, read.to) == (now.from, now.to) => (read, now),
                _ => return None,
            };
            let path = now.path();
            let (read, now) = (changed(read), changed(now));
            let pairs = pair(path, &read, &now)?;
            let read_ids: Vec<LineId> = (next..).take(read.len()).collect();
            let now_ids: Vec<LineId> = pairs.iter().map(|&i| read_ids[i]).collect();
            next += read.len() as LineId;
            let texts = texts.entry(path).or_insert_with(|| {
                let now = self.files.get(path).cloned();
                [self.as_read(), now.unwrap_or_else(|| self.as_read())]
            });
            let new = [after(&texts[0], &read, &read_ids)?, after(&texts[1], &now, &now_ids)?];
            in_place(texts, &new, &read, &now, &pairs)?;
            *texts = new;
        }
        Some(())
    }

    /// The skill write of `diff` was applied.
    pub fn applied(&mut self, diff: &str) {
        if self.follow(diff).is_none() {
            self.lost = true;
        }
    }

    fn follow(&mut self, diff: &str) -> Option<()> {
        for part in parse(diff)? {
            let Part::File(file) = part else { continue };
            let changes = changed(&file);
            let ids: Vec<LineId> = (self.written..).take(changes.len()).collect();
            self.written += changes.len() as LineId;
            let text = match self.files.get(file.path()) {
                Some(text) => after(text, &changes, &ids)?,
                None => after(&self.as_read(), &changes, &ids)?,
            };
            self.files.insert(file.path().to_string(), text);
        }
        Some(())
    }
}

/// For every line `now` changes, the one of `read` it is, in the same order. Only a provenance
/// line may be missing from `now`, and nothing from `read`.
fn pair(path: &str, read: &[Changed<'_>], now: &[Changed<'_>]) -> Option<Vec<usize>> {
    let mut pairs = Vec::with_capacity(now.len());
    for (i, change) in read.iter().enumerate() {
        if now.get(pairs.len()).is_some_and(|n| n.line == change.line) {
            pairs.push(i);
        } else if !is_provenance(path, change.line.text) {
            return None;
        }
    }
    (pairs.len() == now.len()).then_some(pairs)
}

/// Whether every line `now` changes is where it was read: `old` and `new` are the text that was
/// read and the text now, before and after the change.
fn in_place(
    old: &[Vec<LineId>; 2],
    new: &[Vec<LineId>; 2],
    read: &[Changed<'_>],
    now: &[Changed<'_>],
    pairs: &[usize],
) -> Option<()> {
    let both = || now.iter().zip(pairs.iter().map(|&i| &read[i]));
    // The blocks where a line that was read to go goes: what is written there replaces it.
    let mut replaced = Vec::new();
    for (n, r) in both().filter(|(n, _)| n.line.mark == Mark::Removed) {
        if old[0].get(r.at)? != old[1].get(n.at)? {
            return None;
        }
        replaced.push((n.block, r.block));
    }
    let added: Vec<_> = both().filter(|(n, _)| n.line.mark == Mark::Added).collect();
    // Lines written one after the other, then and now, stand or fall together.
    let runs = added.chunk_by(|a, b| a.0.at + 1 == b.0.at && a.1.at + 1 == b.1.at);
    for run in runs {
        let (first, last) = (run.first()?, run.last()?);
        let next_to = |(n, r): &(&Changed<'_>, &Changed<'_>), before| {
            neighbour(&new[0], r.at, before) == neighbour(&new[1], n.at, before)
        };
        let placed = run.iter().any(|(n, r)| replaced.contains(&(n.block, r.block)))
            || next_to(first, true)
            || next_to(last, false);
        if !placed {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
#[path = "together_tests.rs"]
mod tests;
