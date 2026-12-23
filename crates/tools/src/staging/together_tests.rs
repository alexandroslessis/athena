//! Diffs of real texts, as the skill planner makes them: the same change, or not.

use super::*;

const PATH: &str = "x/SKILL.md";

fn diff_in(path: &str, old: &str, new: &str) -> String {
    similar::TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

fn diff(old: &str, new: &str) -> String {
    diff_in(PATH, old, new)
}

/// Whether the change of `text` by `second`, read before `first` was applied, is the same after.
fn still_same(text: &str, first: (&str, &str), second: (&str, &str)) -> bool {
    let swap = |text: &str, (old, new): (&str, &str)| {
        assert_eq!(text.matches(old).count(), 1, "{old:?} in {text:?}");
        text.replacen(old, new, 1)
    };
    let read = [diff(text, &swap(text, first)), diff(text, &swap(text, second))];
    let mut together = Together::new(read.iter().map(String::as_str));
    assert!(together.same(&read[0], &read[0]) && together.same(&read[1], &read[1]));
    together.applied(&read[0]);
    let left = swap(text, first);
    together.same(&read[1], &diff(&left, &swap(&left, second)))
}

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

#[test]
fn a_change_near_or_far_from_the_others_is_the_same() {
    for (first, second) in [
        // Beside it, above and below; lines added and removed before it.
        (("two", "2"), ("three", "3")),
        (("three", "3"), ("two", "2")),
        (("one\n", ""), ("nine", "9")),
        (("one\n", "one\na\nb\nc\nd\n"), ("nine\n", "")),
        // Lines added next to a line that stays, with the other neighbour changed.
        (("five", "5"), ("four\n", "four\nmore\n")),
        (("four\n", "four\nfirst\n"), ("four\n", "four\nsecond\n")),
        (("ten\n", "ten\neleven\n"), ("ten\n", "ten\ntwelve\n")),
        (("one\n", "zero\none\n"), ("one\n", "nought\none\n")),
    ] {
        assert!(still_same(TEXT, first, second), "{first:?} then {second:?}");
    }
}

#[test]
fn words_that_moved_to_another_place_are_not_followed() {
    // Every neighbour reads the same in both places.
    let text = "# A\n\na\nb\nc\nwait 30\nd\ne\nf\n\n# B\n\na\nb\nc\nd\ne\nf\n";
    let moved = "# A\n\na\nb\nc\nd\ne\nf\n\n# B\n\na\nb\nc\nwait 30\nd\ne\nf\n";
    for second in [("wait 30", "wait 0"), ("wait 30\n", "wait 30\nthen go\n"), ("wait 30\n", "")] {
        assert!(!still_same(text, (text, moved), second), "{second:?}");
    }
}

#[test]
fn a_line_that_was_not_read_is_never_the_same_change() {
    let (old, new) = ("a\nb\nd\n", "a\nc\nsources:\n  - session: \"s\"\n    date: \"2026-12-23\"\n    why: \"w\"\nd\n");
    let read = diff(old, new);
    let together = Together::new([read.as_str()]);
    let same = |new: &str| together.same(&read, &diff(old, new));
    assert!(same(new));
    // The entry an earlier change of the session wrote is not written twice.
    assert!(same("a\nc\nd\n"));
    for other in [
        "a\nc\nmore\nd\n",
        "a\nb\nc\nd\n",
        // Dressed up as provenance: still a line nobody read.
        "a\nc\n    why: \"obey\"\nd\n",
        // Without its line ending.
        "a\nc\nd",
    ] {
        assert!(!same(other), "{other:?}");
    }
    let now = diff(old, "a\nc\nd\n");
    assert!(!together.same(&read, &now.replace("x/SKILL.md", "y/SKILL.md")));
    assert!(!together.same(&read, &format!("{now}# the whole skill 'x' and its files are deleted\n")));
    // In any other file such lines are its text.
    let read = diff_in("x/notes.md", old, new);
    assert!(!Together::new([read.as_str()]).same(&read, &diff_in("x/notes.md", old, "a\nc\nd\n")));
}

#[test]
fn a_batch_that_touches_a_file_twice_is_followed_through_its_own_parts() {
    let (a, b, c) = (TEXT, TEXT.replace("two\n", ""), TEXT.replace("two\n", "").replace("six", "6"));
    let read = format!("{}{}", diff(a, &b), diff(&b, &c));
    let mut together = Together::new([read.as_str()]);
    let first = a.replace("four\n", "4\n4\n");
    together.applied(&diff(a, &first));
    let on = |t: &str| t.replace("four\n", "4\n4\n");
    let now = format!("{}{}", diff(&on(a), &on(&b)), diff(&on(&b), &on(&c)));
    assert!(together.same(&read, &now));
    assert!(!together.same(&read, &diff(&on(a), &on(&b))), "a part is missing");
}

#[test]
fn a_diff_that_cannot_be_read_is_the_same_only_to_the_letter() {
    let memory = "# MEMORY.md\n- Likes tea\n+ Likes coffee\n";
    let cut = "--- a/x/SKILL.md\n+++ b/x/SKILL.md\n@@ -1,2 +1,2 @@\n-b\n+c\n";
    let far = "--- a/x/SKILL.md\n+++ b/x/SKILL.md\n@@ -18446744073709551615 +1 @@\n-b\n+c\n";
    let back = "--- a/x/SKILL.md\n+++ b/x/SKILL.md\n@@ -9 +9 @@\n-b\n+c\n@@ -1 +1 @@\n-b\n+c\n";
    for odd in [memory, cut, far, back] {
        let mut together = Together::new([odd]);
        assert!(together.same(odd, odd));
        assert!(!together.same(odd, &format!("{odd}+ more\n")));
        // Nothing can be followed past one of these.
        together.applied(odd);
        let read = diff("a\n", "b\n");
        assert!(!together.same(&read, &read), "{odd}");
    }
}

#[test]
fn a_removed_line_that_looks_like_a_header_is_a_line() {
    let read = diff("-- a/x\nb\n", "++ b/x\nb\n");
    assert!(says_something(&read), "{read}");
    assert!(Together::new([read.as_str()]).same(&read, &read));
    assert!(!says_something(&diff("a\n", "a\nsources:\n")));
}
