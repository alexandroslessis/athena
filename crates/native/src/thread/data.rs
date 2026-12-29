//! The thread view's data with no GPUI in it: what the backend hands over for a page of history
//! ([`HistoryItem`], [`HistoryPage`]), how the core's stored transcript becomes those items
//! ([`items_from_entries`]), and the small rules the view follows: which link is a file
//! ([`file_target`]), how a duration reads ([`duration_label`]), what a generic tool card says
//! ([`tool_summary`]), what a compaction's divider says ([`compaction_label`]).
//!
//! A stored assistant message carries its reasoning; here they are two items (the reasoning first,
//! collapsed), as t3code shows a reasoning work entry above the reply. A stored message does not
//! keep how long the model thought, so a reasoning item from history has no duration (the live
//! turn measures its own).
//!
//! t3code: `apps/web/src/components/chat/MessagesTimeline.logic.ts` (rows from the thread's items),
//! `chat/MarkdownFileLink.tsx` and `markdown-links.ts` (which hrefs are files, `#L12` and `:12`
//! line suffixes), `TimelineWorkEntryRow.tsx` (reasoning: "Thought"), `MessagesTimeline.tsx`
//! (`Worked for 2.8s`: the duration's spelling).

use std::collections::HashMap;
use std::sync::Arc;

use athena_core::transcript::{Entry, INTERRUPTED_CALL, Speaker};
use athena_llm::conversation::message::MessageErrorKind;
use athena_tools::background_results::FinishedJob;
use serde_json::Value;

use super::tools::{ChangedFile, ToolCard, ToolKind, changed_files};

/// How many items a page of history holds (the first page, and each older one).
pub const PAGE: usize = 60;

/// An image attached to a user message: its bytes (decoded), for a thumbnail.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// What the thumbnail's tooltip says (`image 1`, or the file's name when known).
    pub name: String,
    /// `image/png`, `image/jpeg`, ...
    pub mime: String,
    pub bytes: Arc<Vec<u8>>,
}

/// A file attached to a user message, shown as a chip: the agent reads it from the thread's
/// folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChip {
    pub name: String,
    /// `None` when the copy is gone.
    pub size: Option<u64>,
}

/// One entry of a thread's history as the timeline shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryItem {
    /// What the user typed, with the images and files attached to it.
    User {
        text: String,
        images: Vec<Attachment>,
        files: Vec<FileChip>,
        at_ms: i64,
        /// The stored message's row id (what Retry names; `None` for made-up history).
        row: Option<usize>,
        /// The skills loaded for it: the `/name`s of the text that are chips.
        skills: Vec<String>,
    },
    /// The skills whose text came in with the message before (attached to it, or named by it):
    /// the "Skill loaded" line (CP11.12).
    Skills { names: Vec<String> },
    /// A reply (markdown).
    Assistant { text: String, at_ms: i64 },
    /// What the model thought before a reply; `duration_ms` when it was measured.
    Reasoning {
        text: String,
        duration_ms: Option<u64>,
    },
    /// A tool call and, once it has one, its result text (a call with none was stopped). `at_ms` is
    /// when its message was stored (second resolution).
    Tool {
        id: String,
        name: String,
        args: Value,
        result: Option<String>,
        /// The stored error flag (`transcript::ToolEntry::is_error`).
        is_error: bool,
        at_ms: i64,
    },
    /// The agent was told here that a background job ended (CP11.25).
    Background { job: Arc<FinishedJob> },
    /// The end of a turn: the files it changed and the stored rows its Retry and Branch actions
    /// name (the turn's typed prompt, `None` when background work started it, and its last reply).
    TurnFooter {
        files: Vec<ChangedFile>,
        user_row: Option<usize>,
        last_row: Option<usize>,
        /// The turn failed or was stopped.
        broken: bool,
    },
    /// A failed turn's boundary ("Your request was not processed...") and the provider's error.
    Failed {
        text: String,
        kind: MessageErrorKind,
        error: String,
    },
    /// Where a context compaction happened, with the sizes it went between (the marker the
    /// compression stored, CP10.4): drawn as a divider. Its summary is the model's, not shown.
    Compaction {
        tokens_before: usize,
        tokens_after: usize,
        at_ms: i64,
    },
}

/// A slice of a thread's history, oldest first: items `start..start + items.len()` of `total`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryPage {
    pub items: Vec<HistoryItem>,
    /// Where `items` start in the whole history.
    pub start: usize,
    /// How many items the whole history has.
    pub total: usize,
    /// The stored messages' ids of the prompts the page shows or its footers name, by row: what
    /// Retry checks a row against.
    pub message_ids: HashMap<usize, String>,
}

impl HistoryPage {
    /// Whether there is history before this page.
    pub fn has_older(&self) -> bool {
        self.start > 0
    }
}

/// The page of `all` that ends before item `before` (the end when `None`), at most `limit` long.
pub fn page(all: &[HistoryItem], before: Option<usize>, limit: usize) -> HistoryPage {
    let end = before.unwrap_or(all.len()).min(all.len());
    let start = end.saturating_sub(limit);
    HistoryPage {
        items: all[start..end].to_vec(),
        start,
        total: all.len(),
        message_ids: HashMap::new(),
    }
}

/// The timeline's items from the core's transcript entries. `images(row_id, item)` gives the
/// images attached to the stored message `row_id`, which becomes item number `item` (the
/// transcript's entries do not carry them; a caller that wants one page decodes only its own).
pub fn items_from_entries(
    entries: &[Entry],
    images: impl Fn(usize, usize) -> Vec<Attachment>,
) -> Vec<HistoryItem> {
    items_of(entries, |_| false, images)
}

/// [`items_from_entries`], where `stopped(row_id)` says that the turn of that prompt was stopped.
pub fn items_of(
    entries: &[Entry],
    stopped: impl Fn(usize) -> bool,
    images: impl Fn(usize, usize) -> Vec<Attachment>,
) -> Vec<HistoryItem> {
    /// What the turn being read has so far, for its footer.
    #[derive(Default)]
    struct Turn {
        user_row: Option<usize>,
        /// Background work started it, not a prompt.
        woken: bool,
        last_row: Option<usize>,
        edits: Vec<ToolCard>,
        /// It failed or was stopped (`stopped`, or a tool call that Stop cut short: the only trace
        /// the store keeps).
        broken: bool,
    }
    fn close(turn: Turn, items: &mut Vec<HistoryItem>) {
        let files = changed_files(&turn.edits);
        // A turn that answered, changed files, failed or was stopped has a footer, as every
        // live turn does (its Branch; Retry is the newest turn's only, `ThreadModel::retry`).
        let started = turn.user_row.is_some() || turn.woken;
        if started && (!files.is_empty() || turn.last_row.is_some() || turn.broken) {
            items.push(HistoryItem::TurnFooter {
                files,
                user_row: turn.user_row,
                last_row: turn.last_row,
                broken: turn.broken,
            });
        }
    }
    let mut items = Vec::with_capacity(entries.len());
    let mut turn = Turn::default();
    for entry in entries {
        match entry {
            Entry::Tool(tool) => {
                turn.broken |= tool.result.as_deref() == Some(INTERRUPTED_CALL);
                if ToolKind::of(&tool.name) == ToolKind::Edit {
                    turn.edits.push(ToolCard::from_stored(
                        &tool.name,
                        &tool.args,
                        tool.result.as_deref(),
                        tool.is_error,
                    ));
                }
                items.push(HistoryItem::Tool {
                    id: tool.call_id.clone(),
                    name: tool.name.clone(),
                    args: tool.args.clone(),
                    result: tool.result.clone(),
                    is_error: tool.is_error,
                    at_ms: (tool.timestamp * 1000.) as i64,
                });
            }
            Entry::Background(told) => {
                if told.starts_turn {
                    close(std::mem::take(&mut turn), &mut items);
                    turn.woken = true;
                }
                let jobs = told.jobs.iter().cloned().map(Arc::new);
                items.extend(jobs.map(|job| HistoryItem::Background { job }));
            }
            Entry::Message(message) => {
                let at_ms = (message.timestamp * 1000.) as i64;
                if let Some(compaction) = message.compaction {
                    // The marker sits before the prompt of the turn that compacted (or at the
                    // end for `/compact`): the turn before it ends here, its footer above it.
                    close(std::mem::take(&mut turn), &mut items);
                    items.push(HistoryItem::Compaction {
                        tokens_before: compaction.tokens_before,
                        tokens_after: compaction.tokens_after,
                        at_ms,
                    });
                    continue;
                }
                if let Some(failed) = &message.failed_turn {
                    turn.broken = true;
                    items.push(HistoryItem::Failed {
                        text: message.text.clone(),
                        kind: failed.kind,
                        error: failed.error.clone(),
                    });
                    continue;
                }
                match message.speaker {
                    Speaker::User => {
                        close(std::mem::take(&mut turn), &mut items);
                        turn.user_row = Some(message.row_id);
                        turn.broken = stopped(message.row_id);
                        items.push(HistoryItem::User {
                            text: message.text.clone(),
                            images: images(message.row_id, items.len()),
                            files: Vec::new(),
                            at_ms,
                            row: Some(message.row_id),
                            skills: Vec::new(),
                        });
                        let mut names: Vec<String> = Vec::new();
                        for skill in &message.skills {
                            if !names.contains(&skill.name) {
                                names.push(skill.name.clone());
                            }
                        }
                        if !names.is_empty() {
                            items.push(HistoryItem::Skills { names });
                        }
                    }
                    Speaker::Assistant => {
                        if let Some(reasoning) =
                            message.reasoning.as_ref().filter(|r| !r.is_empty())
                        {
                            items.push(HistoryItem::Reasoning {
                                text: reasoning.clone(),
                                duration_ms: None,
                            });
                        }
                        if !message.text.trim().is_empty() {
                            turn.last_row = Some(message.row_id);
                            items.push(HistoryItem::Assistant {
                                text: message.text.clone(),
                                at_ms,
                            });
                        }
                    }
                }
            }
        }
    }
    close(turn, &mut items);
    items
}

/// The one-line summary of a tool the cards do not know: its most telling argument (a path, a
/// command, a query, a URL), else nothing.
pub fn tool_summary(_name: &str, args: &Value) -> String {
    const KEYS: [&str; 8] = [
        "path",
        "file_path",
        "command",
        "query",
        "pattern",
        "url",
        "goal",
        "name",
    ];
    let Some(object) = args.as_object() else {
        return String::new();
    };
    KEYS.iter()
        .find_map(|key| object.get(*key).and_then(Value::as_str))
        .map(|text| text.lines().next().unwrap_or_default().to_string())
        .unwrap_or_default()
}

/// What a compaction's divider says: `Context compacted: 231k to 40k tokens` (CP10.4).
pub fn compaction_label(tokens_before: usize, tokens_after: usize) -> String {
    use super::composer::data::format_tokens;
    format!(
        "Context compacted: {} to {} tokens",
        format_tokens(tokens_before),
        format_tokens(tokens_after)
    )
}

/// How long something took, as t3code spells it: `0.4s`, `2.8s`, `12s`, `1m 12s`, `1h 3m`.
pub fn duration_label(ms: u64) -> String {
    let seconds = ms as f64 / 1000.;
    if seconds < 10. {
        format!("{seconds:.1}s")
    } else if seconds < 60. {
        format!("{}s", seconds.floor() as u64)
    } else if seconds < 3600. {
        let whole = seconds.floor() as u64;
        format!("{}m {}s", whole / 60, whole % 60)
    } else {
        let whole = seconds.floor() as u64;
        format!("{}h {}m", whole / 3600, (whole % 3600) / 60)
    }
}

/// The reasoning row's label: "Thinking" while it streams, "Thought for 2.8s" once measured,
/// "Thought" for one from history.
pub fn reasoning_label(live: bool, duration_ms: Option<u64>) -> String {
    match (live, duration_ms) {
        (true, _) => "Thinking".to_string(),
        (false, Some(ms)) => format!("Thought for {}", duration_label(ms)),
        (false, None) => "Thought".to_string(),
    }
}

/// A file a link in a message points at: what the right panel opens (Phase 6), with the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    pub path: String,
    pub line: Option<u32>,
}

impl FileTarget {
    /// `path:line`, or the path alone.
    pub fn label(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.path),
            None => self.path.clone(),
        }
    }
}

/// The file a link's `url` names, or `None` for a web (or other scheme's) link. Files are a
/// `file://` URI, a Windows path (`C:\x`, `C:/x`), an absolute or relative path (`src/main.rs`),
/// with an optional line: `#L12`, `#L12-L20` or `:12` (`:12:3` keeps the line).
pub fn file_target(url: &str) -> Option<FileTarget> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('#') || url.starts_with("www.") {
        return None;
    }
    let path = if let Some(rest) = url.strip_prefix("file://") {
        let decoded = athena_core::files::percent_decode(rest);
        // `file:///C:/x` keeps a slash before the drive letter.
        match decoded.strip_prefix('/') {
            Some(after) if is_drive_path(after) => after.to_string(),
            _ => decoded,
        }
    } else if has_scheme(url) {
        return None;
    } else {
        url.to_string()
    };
    let (path, line) = split_line(&path);
    (!path.is_empty()).then(|| FileTarget {
        path: path.to_string(),
        line,
    })
}

/// `C:\` or `C:/` at the start.
fn is_drive_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// A URL scheme (`https:`, `mailto:`): two or more letters before the colon, so a drive letter
/// is not one.
fn has_scheme(url: &str) -> bool {
    if is_drive_path(url) {
        return false;
    }
    let Some(colon) = url.find(':') else {
        return false;
    };
    let scheme = &url[..colon];
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The path and the line of `path#L12`, `path#L12-L20`, `path:12` or `path:12:3`.
fn split_line(path: &str) -> (&str, Option<u32>) {
    if let Some((before, anchor)) = path.rsplit_once("#L") {
        let digits: String = anchor.chars().take_while(char::is_ascii_digit).collect();
        return (before, digits.parse().ok());
    }
    let path = path.split('#').next().unwrap_or(path);
    // `:12` and `:12:3` at the end; a drive letter's colon is not a line.
    let mut rest = path;
    let mut numbers = Vec::new();
    while let Some((before, last)) = rest.rsplit_once(':') {
        if last.is_empty() || !last.chars().all(|c| c.is_ascii_digit()) || before.len() < 2 {
            break;
        }
        numbers.push(last);
        rest = before;
        if numbers.len() == 2 {
            break;
        }
    }
    match numbers.last() {
        Some(line) => (rest, line.parse().ok()),
        None => (path, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::transcript::{MessageEntry, ToolEntry};
    use serde_json::json;

    fn message(speaker: Speaker, text: &str, row_id: usize) -> Entry {
        Entry::Message(MessageEntry {
            speaker,
            text: text.into(),
            reasoning: None,
            timestamp: 1_700_000_000.,
            row_id,
            failed_turn: None,
            compaction: None,
            skills: Vec::new(),
        })
    }

    #[test]
    fn entries_become_items_with_reasoning_first_and_images_from_their_row() {
        let mut reply = message(Speaker::Assistant, "The answer", 2);
        if let Entry::Message(m) = &mut reply {
            m.reasoning = Some("Let me think".into());
        }
        let entries = vec![
            message(Speaker::User, "question", 1),
            reply,
            Entry::Tool(ToolEntry {
                name: "read_file".into(),
                args: json!({"path": "src/main.rs"}),
                call_id: "c1".into(),
                result: Some("fn main() {}".into()),
                is_error: false,
                timestamp: 0.,
            }),
        ];
        let image = Attachment {
            name: "image 1".into(),
            mime: "image/png".into(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        let items = items_from_entries(&entries, |row, _| {
            if row == 1 {
                vec![image.clone()]
            } else {
                Vec::new()
            }
        });
        assert_eq!(
            items,
            vec![
                HistoryItem::User {
                    text: "question".into(),
                    images: vec![image],
                    files: Vec::new(),
                    at_ms: 1_700_000_000_000,
                    row: Some(1),
                    skills: Vec::new(),
                },
                HistoryItem::Reasoning {
                    text: "Let me think".into(),
                    duration_ms: None
                },
                HistoryItem::Assistant {
                    text: "The answer".into(),
                    at_ms: 1_700_000_000_000
                },
                HistoryItem::Tool {
                    id: "c1".into(),
                    name: "read_file".into(),
                    args: json!({"path": "src/main.rs"}),
                    result: Some("fn main() {}".into()),
                    is_error: false,
                    at_ms: 0,
                },
                // The turn answered, so it has a footer (Branch; Retry on the newest).
                HistoryItem::TurnFooter {
                    files: vec![],
                    user_row: Some(1),
                    last_row: Some(2),
                    broken: false,
                },
            ]
        );
    }

    #[test]
    fn a_failed_or_stopped_turn_has_a_footer_that_says_so() {
        let mut failed = message(Speaker::Assistant, "Your request was not processed.", 2);
        if let Entry::Message(m) = &mut failed {
            m.failed_turn = Some(athena_core::transcript::FailedTurn {
                kind: athena_llm::conversation::message::MessageErrorKind::Network,
                error: "connection refused".into(),
            });
        }
        let stopped = Entry::Tool(ToolEntry {
            name: "terminal".into(),
            args: json!({"command": "cargo test"}),
            call_id: "c1".into(),
            result: Some(INTERRUPTED_CALL.into()),
            is_error: true,
            timestamp: 0.,
        });
        for (cut, what) in [(failed, "failed"), (stopped, "stopped")] {
            let entries = [message(Speaker::User, "question", 1), cut];
            let items = items_from_entries(&entries, |_, _| Vec::new());
            assert!(
                matches!(
                    items.last(),
                    Some(HistoryItem::TurnFooter {
                        user_row: Some(1),
                        last_row: None,
                        broken: true,
                        ..
                    })
                ),
                "{what}: {items:?}"
            );
        }
    }

    #[test]
    fn an_answered_turn_has_a_footer_with_its_files_and_an_unanswered_one_has_none() {
        let patch = |path: &str| {
            Entry::Tool(ToolEntry {
                name: "patch".into(),
                args: json!({"path": path, "old_string": "a", "new_string": "b"}),
                call_id: format!("p-{path}"),
                result: Some(
                    json!({"success": true, "diff": format!("--- a/{path}
+++ b/{path}
@@ -1,1 +1,1 @@
-a
+b
"), "files_modified": [path]})
                    .to_string(),
                ),
                is_error: false,
                timestamp: 0.,
            })
        };
        let entries = vec![
            message(Speaker::User, "fix it", 1),
            patch("src/a.rs"),
            message(Speaker::Assistant, "done", 4),
            message(Speaker::User, "thanks", 5),
            message(Speaker::Assistant, "welcome", 6),
            message(Speaker::User, "one more", 7),
        ];
        let items = items_from_entries(&entries, |_, _| Vec::new());
        let footers: Vec<(usize, &HistoryItem)> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| matches!(i, HistoryItem::TurnFooter { .. }))
            .collect();
        assert_eq!(
            footers.len(),
            2,
            "the two answered turns: the newest has no answer yet"
        );
        assert!(matches!(
            footers[1].1,
            HistoryItem::TurnFooter { files, user_row: Some(5), last_row: Some(6), .. } if files.is_empty()
        ));
        assert!(matches!(
            footers[0].1,
            HistoryItem::TurnFooter { files, user_row: Some(1), last_row: Some(4), .. }
                if files.len() == 1 && files[0].path == "src/a.rs" && files[0].additions == 1
        ));
        assert_eq!(
            footers[0].0, 3,
            "after the turn's last item, before the next prompt"
        );
    }

    /// A turn stopped in the middle of its text keeps Retry in sight when the thread is read again;
    /// so does one stopped before its first word, which has nothing else to show.
    #[test]
    fn a_stopped_turns_footer_keeps_its_mark() {
        let entries = vec![
            message(Speaker::User, "first", 1),
            message(Speaker::Assistant, "whole", 2),
            message(Speaker::User, "second", 3),
            message(Speaker::Assistant, "hal", 4),
            message(Speaker::User, "third", 5),
        ];
        let items = items_of(&entries, |row| row == 3 || row == 5, |_, _| Vec::new());
        let footers: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                HistoryItem::TurnFooter { user_row, last_row, broken, .. } => {
                    Some((user_row.unwrap(), *last_row, *broken))
                }
                _ => None,
            })
            .collect();
        assert_eq!(footers, [(1, Some(2), false), (3, Some(4), true), (5, None, true)]);
    }

    /// A compaction's marker is a divider, not a reply: the turn before it keeps its footer
    /// above it and the summary is not shown (CP10.4).
    #[test]
    fn a_compaction_marker_is_a_divider_after_the_turn_before_it() {
        let mut marker = message(Speaker::Assistant, "## Goal\nthe summary", 3);
        if let Entry::Message(m) = &mut marker {
            m.compaction = Some(athena_core::transcript::Compaction {
                tokens_before: 231_000,
                tokens_after: 40_000,
            });
        }
        let entries = vec![
            message(Speaker::User, "first", 1),
            message(Speaker::Assistant, "one", 2),
            marker,
            message(Speaker::User, "second", 4),
        ];
        let items = items_from_entries(&entries, |_, _| Vec::new());
        let kinds: Vec<&str> = items
            .iter()
            .map(|i| match i {
                HistoryItem::User { .. } => "user",
                HistoryItem::Assistant { .. } => "reply",
                HistoryItem::TurnFooter { .. } => "footer",
                HistoryItem::Compaction { .. } => "compaction",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["user", "reply", "footer", "compaction", "user"]);
        assert_eq!(
            items[3],
            HistoryItem::Compaction {
                tokens_before: 231_000,
                tokens_after: 40_000,
                at_ms: 1_700_000_000_000,
            }
        );
    }

    #[test]
    fn pages_end_where_asked_and_say_whether_there_is_more() {
        let all: Vec<HistoryItem> = (0..150)
            .map(|i| HistoryItem::Failed {
                text: i.to_string(),
                kind: athena_llm::conversation::message::MessageErrorKind::Other,
                error: String::new(),
            })
            .collect();
        let last = page(&all, None, PAGE);
        assert_eq!((last.start, last.items.len(), last.total), (90, 60, 150));
        assert!(last.has_older());
        let older = page(&all, Some(last.start), PAGE);
        assert_eq!((older.start, older.items.len()), (30, 60));
        let first = page(&all, Some(older.start), PAGE);
        assert_eq!((first.start, first.items.len()), (0, 30));
        assert!(!first.has_older());
        assert_eq!(page(&[], None, PAGE), HistoryPage::default());
    }

    #[test]
    fn links_to_files_are_told_from_web_links() {
        let file = |path: &str, line: Option<u32>| {
            Some(FileTarget {
                path: path.into(),
                line,
            })
        };
        assert_eq!(file_target("src/main.rs"), file("src/main.rs", None));
        assert_eq!(
            file_target("src/main.rs#L12"),
            file("src/main.rs", Some(12))
        );
        assert_eq!(
            file_target("src/main.rs#L12-L20"),
            file("src/main.rs", Some(12))
        );
        assert_eq!(file_target("src/main.rs:42"), file("src/main.rs", Some(42)));
        assert_eq!(
            file_target("src/main.rs:42:7"),
            file("src/main.rs", Some(42))
        );
        assert_eq!(
            file_target(r"C:\work\engine\lib.rs"),
            file(r"C:\work\engine\lib.rs", None)
        );
        assert_eq!(
            file_target("C:/work/engine/lib.rs:3"),
            file("C:/work/engine/lib.rs", Some(3))
        );
        assert_eq!(
            file_target("file:///C:/work/my%20file.rs"),
            file("C:/work/my file.rs", None)
        );
        for web in [
            "https://example.com/a.rs",
            "http://x",
            "mailto:me@example.com",
            "#section",
            "www.example.com",
            "",
        ] {
            assert_eq!(file_target(web), None, "{web}");
        }
        assert_eq!(
            FileTarget {
                path: "a.rs".into(),
                line: Some(3)
            }
            .label(),
            "a.rs:3"
        );
    }

    #[test]
    fn a_compaction_reads_as_the_sizes_it_went_between() {
        assert_eq!(
            compaction_label(231_400, 40_000),
            "Context compacted: 231.4k to 40k tokens"
        );
        assert_eq!(
            compaction_label(1_200_000, 900),
            "Context compacted: 1.2M to 900 tokens"
        );
    }

    #[test]
    fn durations_read_like_t3codes() {
        assert_eq!(duration_label(400), "0.4s");
        assert_eq!(duration_label(2_800), "2.8s");
        assert_eq!(duration_label(12_400), "12s");
        assert_eq!(duration_label(72_000), "1m 12s");
        assert_eq!(duration_label(3_780_000), "1h 3m");
        assert_eq!(reasoning_label(true, Some(5)), "Thinking");
        assert_eq!(reasoning_label(false, Some(2_800)), "Thought for 2.8s");
        assert_eq!(reasoning_label(false, None), "Thought");
    }

    #[test]
    fn a_tool_line_names_its_most_telling_argument() {
        assert_eq!(
            tool_summary("terminal", &json!({"command": "cargo test\nmore"})),
            "cargo test"
        );
        assert_eq!(tool_summary("x", &json!({"other": 1})), "");
        assert_eq!(tool_summary("x", &json!("not an object")), "");
    }
}
