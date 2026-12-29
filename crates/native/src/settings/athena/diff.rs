//! A staged write's diff text as the lines the diff drawing takes. Two formats reach it:
//! a memory write's (`athena_tools::staging::memory_diff`: `#` headings, every line of an entry
//! behind `+ ` or `- `) and a skill write's (`#` notes and unified diffs). Every line of what is
//! written or removed becomes a line: **nothing of it is dropped**, because the user approves
//! exactly what is shown. git's own lines are said in the user's words instead (flaw 57): a file's
//! `---`/`+++` pair is one line naming it (`/dev/null` is "new" or "deleted"), its first `@@` is
//! left out (the line numbers stand in the gutter), a later one is "…", and a note loses its `#`.
//! (`thread::diff::parse_unified` drops what comes before a hunk, so it is not used here.)

use crate::thread::diff::{Diff, Kind, Line};

/// The numbers a hunk header starts at (`@@ -a,b +c,d @@`).
fn starts(header: &str) -> (u32, u32) {
    let number = |sign: char| {
        header
            .split_whitespace()
            .find_map(|part| part.strip_prefix(sign))
            .and_then(|part| part.split(',').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(1)
    };
    (number('-'), number('+'))
}

/// What a file's `--- from` and `+++ to` say: which file, and whether it is new or deleted.
fn file_line(from: &str, to: &str) -> String {
    let name = |side: &str| {
        side.strip_prefix("a/")
            .or_else(|| side.strip_prefix("b/"))
            .unwrap_or(side)
            .to_string()
    };
    match (from, to) {
        ("/dev/null", to) => format!("{} (new)", name(to)),
        (from, "/dev/null") => format!("{} (deleted)", name(from)),
        (_, to) => name(to),
    }
}

/// The lines of a staged write's diff.
pub fn parse(text: &str) -> Diff {
    let mut diff = Diff::default();
    let lines: Vec<&str> = text.lines().collect();
    // The line numbers inside a skill's hunk; a memory diff has none.
    let mut numbers: Option<(u32, u32)> = None;
    // Whether the next hunk is the file's first.
    let mut first_hunk = true;
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        // A file header: `--- from` followed by `+++ to` and a hunk (an entry or a file line
        // that merely starts like it has no hunk after it).
        let header = line.starts_with("--- ")
            && lines.get(at + 1).is_some_and(|l| l.starts_with("+++ "))
            && lines.get(at + 2).is_some_and(|l| l.starts_with("@@"));
        if header {
            let named = file_line(&line[4..], &lines[at + 1][4..]);
            push(&mut diff, Kind::Hunk, &named, None, None);
            numbers = None;
            first_hunk = true;
            at += 2;
            continue;
        }
        if line.starts_with("@@") {
            numbers = Some(starts(line));
            if !first_hunk {
                push(&mut diff, Kind::Hunk, "…", None, None);
            }
            first_hunk = false;
        } else if let Some(note) = line.strip_prefix('#') {
            numbers = None;
            push(&mut diff, Kind::Hunk, note.strip_prefix(' ').unwrap_or(note), None, None);
        } else if let Some(rest) = line.strip_prefix('+') {
            // The memory diff writes `+ entry`; a unified diff `+line`.
            let (text, new) = match &mut numbers {
                Some((_, new)) => {
                    *new += 1;
                    (rest, Some(*new - 1))
                }
                None => (rest.strip_prefix(' ').unwrap_or(rest), None),
            };
            push(&mut diff, Kind::Add, text, None, new);
        } else if let Some(rest) = line.strip_prefix('-') {
            let (text, old) = match &mut numbers {
                Some((old, _)) => {
                    *old += 1;
                    (rest, Some(*old - 1))
                }
                None => (rest.strip_prefix(' ').unwrap_or(rest), None),
            };
            push(&mut diff, Kind::Del, text, old, None);
        } else {
            let (text, old, new) = match (&mut numbers, line.strip_prefix(' ')) {
                (Some((old, new)), Some(rest)) => {
                    *old += 1;
                    *new += 1;
                    (rest, Some(*old - 1), Some(*new - 1))
                }
                _ => (line, None, None),
            };
            push(&mut diff, Kind::Context, text, old, new);
        }
        at += 1;
    }
    diff
}

fn push(diff: &mut Diff, kind: Kind, text: &str, old_no: Option<u32>, new_no: Option<u32>) {
    match kind {
        Kind::Add => diff.additions += 1,
        Kind::Del => diff.deletions += 1,
        _ => {}
    }
    diff.lines.push(Line {
        kind,
        text: text.to_string(),
        old_no,
        new_no,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(diff: &Diff) -> Vec<(Kind, &str)> {
        diff.lines.iter().map(|l| (l.kind, l.text.as_str())).collect()
    }

    #[test]
    fn a_memory_diff_keeps_its_heading_and_every_entry_line() {
        let diff = parse("# MEMORY.md\n# tier: archive\n+ new entry\n+ - a list line\n- old entry\n+ [tags] a, b\n");
        assert_eq!(
            shown(&diff),
            [
                (Kind::Hunk, "MEMORY.md"),
                (Kind::Hunk, "tier: archive"),
                (Kind::Add, "new entry"),
                (Kind::Add, "- a list line"),
                (Kind::Del, "old entry"),
                (Kind::Add, "[tags] a, b"),
            ]
        );
        assert_eq!((diff.additions, diff.deletions), (3, 1));
    }

    #[test]
    fn a_skill_diff_says_gits_lines_in_words_and_loses_no_line_of_the_files() {
        let text = "# new skill devops/x\n--- /dev/null\n+++ b/x/SKILL.md\n@@ -0,0 +1,3 @@\n+---\n+--- not a header\n+name: x\n--- a/x/ref.md\n+++ b/x/ref.md\n@@ -2,2 +2,2 @@\n same\n--- a removed rule\n+kept\n@@ -9 +9 @@\n-old\n# the whole skill 'y' and its files are deleted\n";
        let diff = parse(text);
        assert_eq!(
            shown(&diff),
            [
                (Kind::Hunk, "new skill devops/x"),
                (Kind::Hunk, "x/SKILL.md (new)"),
                (Kind::Add, "---"),
                (Kind::Add, "--- not a header"),
                (Kind::Add, "name: x"),
                (Kind::Hunk, "x/ref.md"),
                (Kind::Context, "same"),
                // A removed line that looks like a header is data: no `+++` and hunk follow it.
                (Kind::Del, "-- a removed rule"),
                (Kind::Add, "kept"),
                (Kind::Hunk, "…"),
                (Kind::Del, "old"),
                (Kind::Hunk, "the whole skill 'y' and its files are deleted"),
            ]
        );
        assert_eq!(diff.lines[2], Line { kind: Kind::Add, text: "---".into(), old_no: None, new_no: Some(1) });
        assert_eq!(diff.lines[7].old_no, Some(3));
    }
}
