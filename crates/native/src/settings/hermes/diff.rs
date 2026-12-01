//! A staged write's diff text as the lines the diff drawing takes. Two formats reach it:
//! a memory write's (`hermes_tools::staging::memory_diff`: `#` headings, every line of an entry
//! behind `+ ` or `- `) and a skill write's (`#` notes and unified diffs). Every line of the text
//! becomes a line: **nothing is dropped**, because the user approves exactly what is shown.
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

/// The lines of a staged write's diff.
pub fn parse(text: &str) -> Diff {
    let mut diff = Diff::default();
    let lines: Vec<&str> = text.lines().collect();
    // The line numbers inside a skill's hunk; a memory diff has none.
    let mut numbers: Option<(u32, u32)> = None;
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        // A file header: `--- from` followed by `+++ to` and a hunk (an entry or a file line
        // that merely starts like it has no hunk after it).
        let header = line.starts_with("--- ")
            && lines.get(at + 1).is_some_and(|l| l.starts_with("+++ "))
            && lines.get(at + 2).is_some_and(|l| l.starts_with("@@"));
        if header {
            for l in &lines[at..at + 2] {
                push(&mut diff, Kind::Hunk, l, None, None);
            }
            numbers = None;
            at += 2;
            continue;
        }
        if line.starts_with("@@") {
            numbers = Some(starts(line));
            push(&mut diff, Kind::Hunk, line, None, None);
        } else if line.starts_with('#') {
            numbers = None;
            push(&mut diff, Kind::Hunk, line, None, None);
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
                (Kind::Hunk, "# MEMORY.md"),
                (Kind::Hunk, "# tier: archive"),
                (Kind::Add, "new entry"),
                (Kind::Add, "- a list line"),
                (Kind::Del, "old entry"),
                (Kind::Add, "[tags] a, b"),
            ]
        );
        assert_eq!((diff.additions, diff.deletions), (3, 1));
    }

    #[test]
    fn a_skill_diff_keeps_notes_headers_and_numbers_and_loses_no_line() {
        let text = "# new skill devops/x\n--- /dev/null\n+++ b/x/SKILL.md\n@@ -0,0 +1,3 @@\n+---\n+--- not a header\n+name: x\n--- a/x/ref.md\n+++ b/x/ref.md\n@@ -2,2 +2,2 @@\n same\n--- a removed rule\n+kept\n# the whole skill 'y' and its files are deleted\n";
        let diff = parse(text);
        assert_eq!(diff.lines.len(), text.lines().count(), "nothing is dropped");
        assert_eq!(diff.lines[4], Line { kind: Kind::Add, text: "---".into(), old_no: None, new_no: Some(1) });
        assert_eq!(diff.lines[5].text, "--- not a header");
        // A removed line that looks like a header is data: no `+++` and hunk follow it.
        let removed = &diff.lines[11];
        assert_eq!((removed.kind, removed.text.as_str(), removed.old_no), (Kind::Del, "-- a removed rule", Some(3)));
        assert_eq!(diff.lines.last().unwrap().kind, Kind::Hunk);
    }
}
