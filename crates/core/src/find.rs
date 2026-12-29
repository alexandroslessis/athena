//! Find in the thread (`Ctrl+F`, CP10.7): the thread's whole conversation searched for a piece
//! of text, loaded in the app or not, the matches in the order they are read.
//!
//! **What is searched** is what the timeline shows as messages ([`shown_messages`]): the text the
//! user typed (as the thread shows it: the context the runtime put under it left out, the files
//! attached named as chips, a loaded skill as its command) and the replies' text. Reasoning, tool
//! calls and their output, a compaction's summary (the divider shows no text) and the notice of a
//! failed turn are not: the user asked for the conversation, not the work under it. The text is
//! the message's Markdown source, as stored: `**bold**` is found by `bold`, but a query that runs
//! over a mark (`a **b**` searched as `a b`) is not.
//!
//! **One continuous text, within reason.** A match never runs from one message into the next (a
//! message's end is not a space in the text the user reads, and a match spanning two bubbles could
//! not be shown). Inside a message, white space is one space whatever it is: a query `foo bar`
//! finds `foo` at the end of one line and `bar` at the start of the next (a soft line break, a
//! wrapped paragraph), and `foo   bar` too. Case is ignored unless asked (Unicode lower case, so
//! `ΚΑΛΗ` finds `καλη`). Matches do not overlap: `aa` in `aaaa` is two.
//!
//! Each [`Hit`] names its message the way the app's timeline can find it without a stored row of
//! its own for a reply: the typed message that started its turn ([`Hit::turn_row`]) and, for a
//! reply, which reply of that turn it is ([`Hit::reply`]); and which match of the message it is
//! ([`Hit::occurrence`]), so the app highlights the same one in the text it draws.
//!
//! [`Core::find_in_thread`] reads the store (the session is not woken) and is blocking: the app
//! calls it on a background thread, a new query dropping the answer to an older one.
//!
//! **Over every thread** ([`Core::search_threads`], the command palette's "In threads", CP12.13).
//! The store's search index says which messages hold the words (as the starts of words, in one
//! message); each is then read as the thread shows it, so only what was said is found, and the
//! answer places the match as a find does, for the app to open the thread there.

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use athena_llm::conversation::message::Message;
use athena_store::{SearchQuery, SearchSort};

use crate::Core;
use crate::transcript::{self, Entry, Speaker};

/// At most this many matches are listed; past it [`Found::truncated`] says there are more.
pub const MAX_HITS: usize = 10_000;
/// A match's line ([`Hit::line`]) is cut to about this many characters around the match.
pub const LINE_CHARS: usize = 120;
/// How many characters of the line before the match stay when it is cut.
const LINE_LEAD: usize = 30;
/// A search over every thread starts at this many characters.
pub const MIN_QUERY_CHARS: usize = 2;
/// At most this many matching messages are read from the index at once.
const INDEX_ROWS: usize = 400;
/// How often the index is read again, without the threads found so far, while it has more.
const INDEX_READS: usize = 4;
/// SQLite takes about 32,000 values in a query: at most this many threads are named as left out.
const MAX_LEFT_OUT: usize = 30_000;
/// At most this many words of a query are searched (a pasted text is no search, and the index
/// refuses an expression of thousands).
const MAX_WORDS: usize = 16;
/// At most this many matching messages of one thread are tried before the next thread.
const TRIED_PER_THREAD: usize = 4;

/// A thread found by what was said in it: its best matching message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMatch {
    pub session_id: String,
    pub speaker: Speaker,
    /// What of the query the message holds, as typed: what a find in the thread looks for.
    pub query: String,
    /// The message's place, as [`Hit`] gives it.
    pub turn_row: Option<usize>,
    pub reply: Option<usize>,
    /// The line it was found on, cut as [`Hit::line`] is, and the match in it, in bytes.
    pub line: String,
    pub line_range: Range<usize>,
}

/// One message as the timeline shows it, with what places it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub speaker: Speaker,
    /// The shown text (Markdown).
    pub text: String,
    /// The stored row of the typed message whose turn this is (`None` for a reply before the
    /// first typed message).
    pub turn_row: Option<usize>,
    /// A reply's place among its turn's replies (0-based); `None` for a typed message.
    pub reply: Option<usize>,
}

/// One match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub speaker: Speaker,
    /// The message's turn: [`Shown::turn_row`].
    pub turn_row: Option<usize>,
    /// [`Shown::reply`].
    pub reply: Option<usize>,
    /// Which match of its message this is (0-based), in reading order.
    pub occurrence: usize,
    /// The match in the message's shown text, in bytes.
    pub range: Range<usize>,
    /// The line the match starts on, trimmed and cut to about [`LINE_CHARS`] characters
    /// (an ellipsis where it was cut).
    pub line: String,
    /// The match in [`Self::line`], in bytes (cut at the line's end when the match runs on).
    pub line_range: Range<usize>,
}

/// The answer to a search: every match in reading order, oldest message first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// There were more than [`MAX_HITS`] matches; the first ones are listed.
    pub truncated: bool,
}

impl Core {
    /// Every match of `query` in session `id`'s conversation ([`search`] over
    /// [`shown_messages`]). Read from the store, not the runtime, so the session is not woken.
    /// Blocking (a store read and a pass over the whole text): call it off the UI thread, and
    /// from `spawn_blocking` in async code.
    pub fn find_in_thread(&self, id: &str, query: &str, case_sensitive: bool) -> Result<Found> {
        let store = self.runtime.store();
        let messages = store
            .load_messages(id)
            .with_context(|| format!("reading the messages of {id}"))?;
        let cwd = store
            .session(id)
            .ok()
            .flatten()
            .map(|record| PathBuf::from(record.cwd));
        Ok(search(
            &shown_messages(&messages, cwd.as_deref()),
            query,
            case_sensitive,
        ))
    }

    /// The threads in which something with the words of `query` was said, at most `limit`, the
    /// best matches first, one match a thread. Archived threads are left out. Nothing for a query
    /// under [`MIN_QUERY_CHARS`]. Blocking (the index, then each found thread's messages).
    pub fn search_threads(&self, query: &str, limit: usize) -> Result<Vec<ThreadMatch>> {
        let query = query.trim();
        if query.chars().count() < MIN_QUERY_CHARS || limit == 0 {
            return Ok(Vec::new());
        }
        // A control character is no part of a word (the index refuses a query with a NUL).
        let terms: Vec<&str> = query
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|term| !term.is_empty())
            .take(MAX_WORDS)
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        // Each word as the start of a word, so a search finds as it is typed.
        let words = terms
            .iter()
            .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let store = self.runtime.store();
        let roles = ["user".to_string(), "assistant".to_string()];
        // Left out in the index, so their messages do not take the places of listed threads'.
        let mut left_out = self.archive.ids();
        left_out.truncate(MAX_LEFT_OUT);
        let mut out = Vec::new();
        for _ in 0..INDEX_READS {
            let found = store.search(&SearchQuery {
                query: &words,
                roles: &roles,
                exclude_sessions: &left_out,
                after_ms: None,
                before_ms: None,
                sort: SearchSort::Relevance,
                limit: INDEX_ROWS,
            })?;
            let more = found.len() == INDEX_ROWS;
            // The threads in the order of their best row, each with the places of its rows.
            let mut threads: Vec<(String, Vec<usize>)> = Vec::new();
            for hit in found {
                match threads.iter_mut().find(|(id, _)| *id == hit.session_id) {
                    Some((_, rows)) => rows.push(hit.seq),
                    None => threads.push((hit.session_id, vec![hit.seq])),
                }
            }
            for (session_id, rows) in threads {
                if out.len() == limit {
                    return Ok(out);
                }
                if !self.archive.is_archived(&session_id) {
                    out.extend(self.said_in(&session_id, &rows, query, &terms));
                }
                left_out.push(session_id);
            }
            // A few long threads may have filled the rows: the others are asked for without them.
            if !more {
                break;
            }
        }
        Ok(out)
    }

    /// The best of the messages at `rows` (best first) that shows the query. A thread that cannot
    /// be read is left out: it does not take the others' lines with it.
    fn said_in(
        &self,
        session_id: &str,
        rows: &[usize],
        query: &str,
        terms: &[&str],
    ) -> Option<ThreadMatch> {
        let store = self.runtime.store();
        let messages = match store.load_messages(session_id) {
            Ok(messages) => messages,
            Err(why) => {
                tracing::warn!("searching {session_id}'s messages: {why:#}");
                return None;
            }
        };
        let cwd = store
            .session(session_id)
            .ok()
            .flatten()
            .map(|record| PathBuf::from(record.cwd));
        let shown = shown_with_places(&messages, cwd.as_deref());
        rows.iter()
            .take(TRIED_PER_THREAD)
            .find_map(|seq| place_of(session_id, &shown, *seq, query, terms))
    }
}

/// The shown message of the stored message at `seq`, when it holds the query or one of its words.
fn place_of(
    session_id: &str,
    shown: &[(usize, Shown)],
    seq: usize,
    query: &str,
    terms: &[&str],
) -> Option<ThreadMatch> {
    let row = transcript::row_id(seq);
    // A reply that was cut off and went on is one message, filed under its last part's row.
    let (at, message) = shown.iter().find(|(at, _)| *at >= row)?;
    if message.speaker == Speaker::User && *at != row {
        return None;
    }
    let (wanted, range) = std::iter::once(query)
        .chain(terms.iter().copied())
        .find_map(|wanted| {
            let range = matches(&message.text, wanted, false).into_iter().next()?;
            Some((wanted, range))
        })?;
    let (line, line_range) = line_of(&message.text, &range);
    Some(ThreadMatch {
        session_id: session_id.to_string(),
        speaker: message.speaker,
        query: wanted.to_string(),
        turn_row: message.turn_row,
        reply: message.reply,
        line,
        line_range,
    })
}

/// The messages of a stored conversation as the timeline shows them, oldest first: what the user
/// typed and the replies with text, nothing else (see the module's header). `cwd`, the thread's
/// folder, is where the files attached to a prompt are looked for, as the timeline does.
pub fn shown_messages(messages: &[Message], cwd: Option<&Path>) -> Vec<Shown> {
    shown_with_places(messages, cwd)
        .into_iter()
        .map(|(_, shown)| shown)
        .collect()
}

/// [`shown_messages`], each with the row it is filed under ([`transcript::row_id`]).
fn shown_with_places(messages: &[Message], cwd: Option<&Path>) -> Vec<(usize, Shown)> {
    let mut out = Vec::new();
    let mut turn: Option<usize> = None;
    let mut reply = 0;
    for entry in transcript::entries(messages) {
        let Entry::Message(message) = entry else {
            continue;
        };
        // The compaction's summary is drawn as a divider with no text; a failed turn's notice
        // is the app's words, not the conversation's.
        if message.compaction.is_some() || message.failed_turn.is_some() {
            continue;
        }
        match message.speaker {
            Speaker::User => {
                // As the timeline shows a prompt: the files attached as chips, not the lines
                // naming them, a command as the command.
                let text = message
                    .row_id
                    .checked_sub(1)
                    .and_then(|ix| messages.get(ix))
                    .map(|stored| transcript::shown_prompt(stored, cwd).text)
                    .unwrap_or(message.text);
                turn = Some(message.row_id);
                reply = 0;
                let shown = Shown {
                    speaker: Speaker::User,
                    text,
                    turn_row: turn,
                    reply: None,
                };
                out.push((message.row_id, shown));
            }
            Speaker::Assistant => {
                // A reply with reasoning only has no text row in the timeline.
                if message.text.trim().is_empty() {
                    continue;
                }
                let shown = Shown {
                    speaker: Speaker::Assistant,
                    text: message.text,
                    turn_row: turn,
                    reply: Some(reply),
                };
                out.push((message.row_id, shown));
                reply += 1;
            }
        }
    }
    out
}

/// Every match of `query` in `messages`, in reading order (see the module's header for what
/// matches). An empty query, or one of white space only, finds nothing.
pub fn search(messages: &[Shown], query: &str, case_sensitive: bool) -> Found {
    let mut found = Found::default();
    if query.trim().is_empty() {
        return found;
    }
    let needle = Folded::new(query, case_sensitive).text;
    for message in messages {
        let ranges = find_folded(&message.text, &needle, case_sensitive);
        for (occurrence, range) in ranges.into_iter().enumerate() {
            if found.hits.len() == MAX_HITS {
                found.truncated = true;
                return found;
            }
            let (line, line_range) = line_of(&message.text, &range);
            found.hits.push(Hit {
                speaker: message.speaker,
                turn_row: message.turn_row,
                reply: message.reply,
                occurrence,
                range,
                line,
                line_range,
            });
        }
    }
    found
}

/// The matches of `query` in one text, in bytes of `text`, in order: what [`search`] finds in a
/// message. The app runs it over the text a message's view draws, to highlight the same matches.
pub fn matches(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    find_folded(
        text,
        &Folded::new(query, case_sensitive).text,
        case_sensitive,
    )
}

/// The matches of `needle` (already folded) in `text`.
fn find_folded(text: &str, needle: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    let hay = Folded::new(text, case_sensitive);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = hay.text[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        out.push(hay.source(start..end));
        from = end;
    }
    out
}

/// A text made ready to compare: every run of white space one space, and in lower case unless
/// the search is case sensitive; each character of it knows the bytes of the text it came from.
struct Folded {
    text: String,
    /// For each character of `text`: where it starts in `text`, and the bytes of the original it
    /// came from (a run of white space, or the one character it is the lower case of).
    origin: Vec<(usize, Range<usize>)>,
}

impl Folded {
    fn new(text: &str, case_sensitive: bool) -> Self {
        let mut out = String::with_capacity(text.len());
        let mut origin: Vec<(usize, Range<usize>)> = Vec::with_capacity(text.len());
        // The space a run of white space is being folded into.
        let mut space: Option<usize> = None;
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            if c.is_whitespace() {
                match space {
                    Some(i) => origin[i].1.end = end,
                    None => {
                        space = Some(origin.len());
                        origin.push((out.len(), at..end));
                        out.push(' ');
                    }
                }
                continue;
            }
            space = None;
            if case_sensitive {
                origin.push((out.len(), at..end));
                out.push(c);
            } else {
                for lower in c.to_lowercase() {
                    origin.push((out.len(), at..end));
                    out.push(lower);
                }
            }
        }
        Self { text: out, origin }
    }

    /// The bytes of the original that `folded` (a range of [`Self::text`] on its character
    /// boundaries, not empty) came from.
    fn source(&self, folded: Range<usize>) -> Range<usize> {
        let first = self.origin.partition_point(|(at, _)| *at < folded.start);
        let last = self
            .origin
            .partition_point(|(at, _)| *at < folded.end)
            .saturating_sub(1)
            .max(first);
        self.origin[first].1.start..self.origin[last].1.end
    }
}

/// The line `range` starts on, trimmed, cut to about [`LINE_CHARS`] characters around the match,
/// and where the match is in it.
fn line_of(text: &str, range: &Range<usize>) -> (String, Range<usize>) {
    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[range.start..]
        .find('\n')
        .map_or(text.len(), |i| range.start + i);
    let raw = &text[line_start..line_end];
    let line = raw.trim();
    let lead = raw.len() - raw.trim_start().len();
    let start = (range.start - line_start)
        .saturating_sub(lead)
        .min(line.len());
    let end = (range.end.min(line_end) - line_start)
        .saturating_sub(lead)
        .clamp(start, line.len());
    excerpt(line, start..end)
}

/// `line` cut to [`LINE_CHARS`] characters keeping the match `m` in view, with an ellipsis where
/// it was cut, and `m` moved with it.
fn excerpt(line: &str, m: Range<usize>) -> (String, Range<usize>) {
    let chars: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
    if chars.len() <= LINE_CHARS {
        return (line.to_string(), m);
    }
    let match_char = chars.partition_point(|at| *at < m.start);
    let from = match_char
        .saturating_sub(LINE_LEAD)
        .min(chars.len() - LINE_CHARS);
    let to = from + LINE_CHARS;
    let (start, end) = (chars[from], chars.get(to).copied().unwrap_or(line.len()));
    let mut out = String::new();
    if from > 0 {
        out.push('\u{2026}');
    }
    let shift = out.len();
    out.push_str(&line[start..end]);
    if end < line.len() {
        out.push('\u{2026}');
    }
    let m_start = m.start.clamp(start, end) - start + shift;
    let m_end = m.end.clamp(start, end) - start + shift;
    (out, m_start..m_end.max(m_start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_llm::conversation::message::Message;

    fn shown(messages: &[(&str, Speaker)]) -> Vec<Shown> {
        let mut turn = None;
        let mut reply = 0;
        messages
            .iter()
            .enumerate()
            .map(|(i, (text, speaker))| {
                let place = match speaker {
                    Speaker::User => {
                        turn = Some(i + 1);
                        reply = 0;
                        None
                    }
                    Speaker::Assistant => {
                        reply += 1;
                        Some(reply - 1)
                    }
                };
                Shown {
                    speaker: *speaker,
                    text: text.to_string(),
                    turn_row: turn,
                    reply: place,
                }
            })
            .collect()
    }

    fn found_texts(found: &Found, messages: &[Shown]) -> Vec<String> {
        found
            .hits
            .iter()
            .map(|hit| {
                let message = messages
                    .iter()
                    .find(|m| m.turn_row == hit.turn_row && m.reply == hit.reply)
                    .unwrap();
                message.text[hit.range.clone()].to_string()
            })
            .collect()
    }

    #[test]
    fn case_is_ignored_unless_asked() {
        let messages = shown(&[
            ("Build the Parser", Speaker::User),
            (
                "The parser is built. PARSER tests pass.",
                Speaker::Assistant,
            ),
        ]);
        let found = search(&messages, "parser", false);
        assert_eq!(
            found_texts(&found, &messages),
            ["Parser", "parser", "PARSER"]
        );
        let found = search(&messages, "parser", true);
        assert_eq!(found_texts(&found, &messages), ["parser"]);
        assert_eq!(found.hits[0].speaker, Speaker::Assistant);
        assert_eq!(
            (found.hits[0].reply, found.hits[0].occurrence),
            (Some(0), 0)
        );
        // Unicode lower case, not ASCII only.
        let greek = shown(&[("ΚΑΛΗΜΕΡΑ κόσμε", Speaker::User)]);
        assert_eq!(
            found_texts(&search(&greek, "καλη", false), &greek),
            ["ΚΑΛΗ"]
        );
        assert!(search(&greek, "καλη", true).hits.is_empty());
    }

    #[test]
    fn white_space_is_one_space_within_a_message_and_a_match_never_crosses_messages() {
        let messages = shown(&[
            ("wrap the\nline here", Speaker::User),
            ("the end of one", Speaker::Assistant),
            ("one more", Speaker::Assistant),
        ]);
        // A soft line break, and several spaces, match one space.
        let found = search(&messages, "the line", false);
        assert_eq!(found_texts(&found, &messages), ["the\nline"]);
        assert_eq!(found.hits[0].line, "wrap the");
        assert_eq!(&found.hits[0].line[found.hits[0].line_range.clone()], "the");
        let spaced = shown(&[("a  \t b", Speaker::User)]);
        assert_eq!(
            found_texts(&search(&spaced, "a b", false), &spaced),
            ["a  \t b"]
        );
        // The end of one message and the start of the next are not one text.
        assert!(search(&messages, "one one", false).hits.is_empty());
        assert!(search(&messages, "one more", false).hits.len() == 1);
        // Results in reading order, each knowing its place in its message and its turn.
        let found = search(&messages, "one", false);
        let places: Vec<_> = found
            .hits
            .iter()
            .map(|h| (h.turn_row, h.reply, h.occurrence))
            .collect();
        assert_eq!(places, [(Some(1), Some(0), 0), (Some(1), Some(1), 0)]);
    }

    #[test]
    fn matches_do_not_overlap_and_nothing_is_found_for_nothing() {
        assert_eq!(matches("aaaa", "aa", false), [0..2, 2..4]);
        assert!(matches("text", "", false).is_empty());
        assert!(matches("a b", "   ", false).is_empty());
        // Byte ranges of the original text, multi-byte characters included.
        let text = "café CAFÉ";
        let found = matches(text, "café", false);
        assert_eq!(
            found.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(),
            ["café", "CAFÉ"]
        );
    }

    #[test]
    fn a_long_line_is_cut_around_its_match() {
        let text = format!("{} needle {}", "x".repeat(300), "y".repeat(300));
        let messages = shown(&[(&text, Speaker::User)]);
        let hit = &search(&messages, "needle", false).hits[0];
        assert!(hit.line.chars().count() <= LINE_CHARS + 2, "{}", hit.line);
        assert!(hit.line.starts_with('\u{2026}') && hit.line.ends_with('\u{2026}'));
        assert_eq!(&hit.line[hit.line_range.clone()], "needle");
    }

    #[test]
    fn too_many_matches_are_cut_and_said_so() {
        let text = "a ".repeat(MAX_HITS + 10);
        let messages = shown(&[(&text, Speaker::User)]);
        let found = search(&messages, "a", false);
        assert_eq!(found.hits.len(), MAX_HITS);
        assert!(found.truncated);
    }

    /// Reasoning, tool calls and their output, the compaction's summary and a failed turn's
    /// notice are not searched; typed messages and replies are, each placed in its turn.
    #[test]
    fn only_typed_messages_and_replies_are_searched() {
        let call = Message::assistant()
            .with_text("Reading needle.rs now.")
            .with_tool_request(
                "c1",
                Ok(rmcp::model::CallToolRequestParams::new("needle_tool")),
            );
        let result = Message::user().with_tool_response(
            "c1",
            Ok(rmcp::model::CallToolResult::success(vec![
                rmcp::model::ContentBlock::text("a needle in the output"),
            ])),
        );
        let thinking = Message::assistant()
            .with_thinking("a needle in the reasoning", "")
            .with_text("The needle was found.");
        let mut marker = Message::assistant()
            .with_text("Summary: the needle is in the summary.")
            .with_visibility(true, false);
        // The marker compression stores (`athena_runtime::compress`, note "compaction").
        marker.metadata.set_operation_note(
            "compaction",
            "notice",
            serde_json::json!({"summarized": 3, "tokens_before": 1000, "tokens_after": 100, "focus": null}),
        );
        let stored = vec![
            Message::user().with_text("Find the needle"),
            call,
            result,
            thinking,
            marker,
            Message::user().with_text("again"),
            Message::assistant().with_text("No needle here, but a NEEDLE."),
        ];
        let messages = shown_messages(&stored, None);
        assert_eq!(
            messages
                .iter()
                .map(|m| (m.speaker, m.turn_row, m.reply))
                .collect::<Vec<_>>(),
            [
                (Speaker::User, Some(1), None),
                (Speaker::Assistant, Some(1), Some(0)),
                (Speaker::Assistant, Some(1), Some(1)),
                (Speaker::User, Some(6), None),
                (Speaker::Assistant, Some(6), Some(0)),
            ]
        );
        let found = search(&messages, "needle", false);
        let lines: Vec<&str> = found.hits.iter().map(|h| h.line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Find the needle",
                "Reading needle.rs now.",
                "The needle was found.",
                "No needle here, but a NEEDLE.",
                "No needle here, but a NEEDLE.",
            ]
        );
        assert_eq!(found.hits[4].occurrence, 1);
        assert!(found.hits.iter().all(|h| !h.line.contains("output")
            && !h.line.contains("reasoning")
            && !h.line.contains("summary")));
    }
}
