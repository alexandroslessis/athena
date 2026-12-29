//! Fake projects and threads for the gallery, the snapshots, the tests and `athena
//! --fixture`: the names are the ones in t3code's screenshots (structure, engine, athena; the
//! threads halo, ayo, hi), plus a project with no thread, an automatic repository, a "No project"
//! thread and enough threads in one project to show "Show more". The clock is fixed
//! ([`NOW_MS`]), so the relative times in a snapshot never change.
//!
//! The threads have histories ([`history`]): "halo" is the exchange of `app-thread-dark.png`,
//! "ayo" the primes code of `app-codeblock_closeup-dark.png` with a message carrying two images,
//! "Fix the sidebar width" every markdown kind the thread view extends (alerts, a wide table, file
//! links, code) plus a tool call and a failed turn; [`long_history`] makes a thread of any length.

use std::sync::Arc;

use crate::sidebar::data::{
    NO_PROJECT, NO_PROJECT_LABEL, ProjectItem, ProjectKind, Snapshot, ThreadItem,
};
use crate::thread::data::{Attachment, HistoryItem};

/// The fixed "now" of every fixture and snapshot (an arbitrary instant).
pub const NOW_MS: i64 = 1_800_000_000_000;
const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

fn project(id: &str, name: &str, path: &str, kind: ProjectKind) -> ProjectItem {
    ProjectItem::new(id, name, Some(path), kind)
}

fn thread(id: &str, title: &str, project: &ProjectItem, ago_ms: i64) -> ThreadItem {
    ThreadItem {
        id: id.into(),
        title: title.into(),
        project: project.id.clone(),
        cwd: project.path.clone().unwrap_or_default(),
        pinned: false,
        updated_ms: NOW_MS - ago_ms,
        working: false,
        waiting: false,
        asking: false,
        branch: None,
        subagents: 0,
        awaits: false,
    }
}

/// The projects of the screenshots, with their threads.
pub fn snapshot() -> Snapshot {
    let structure = project(
        "prj_structure",
        "structure",
        r"C:\work\structure",
        ProjectKind::User,
    );
    let engine = project("prj_engine", "engine", r"C:\work\engine", ProjectKind::User);
    let athena = project(
        "prj_athena",
        "athena",
        r"C:\Users\me\repos\athena",
        ProjectKind::User,
    );
    let docs = project("prj_docs", "docs", r"C:\work\docs", ProjectKind::User);
    let auto = project(
        r"C:\repos\scratch-repo",
        "scratch-repo",
        r"C:\repos\scratch-repo",
        ProjectKind::Auto,
    );
    let threads = vec![
        thread("t1", "halo", &structure, 5 * MIN),
        thread("t2", "ayo", &engine, 7 * MIN),
        thread("t3", "hi", &athena, 20 * HOUR),
        thread("t4", "Fix the sidebar width", &athena, 3 * MIN),
        thread("t5", "Port the command palette", &athena, DAY + HOUR),
        thread("t7", "Try the repository", &auto, 3 * DAY),
    ];
    let mut threads = threads;
    threads[3].branch = Some("native/p2-design".into());
    threads[0].branch = Some("master".into());
    let none = ProjectItem::new(NO_PROJECT, NO_PROJECT_LABEL, None, ProjectKind::None);
    let mut scratch = thread("t6", "Quick question about regex", &none, 30_000);
    scratch.cwd = r"C:\Users\me".into();
    threads.push(scratch);
    Snapshot {
        projects: vec![structure, engine, athena, docs, auto, none],
        threads,
        ..Default::default()
    }
}

/// The screenshots' projects plus CP8.3's containers: `ideas`, a project with no folder and a
/// glyph icon holding a thread that works in its own scratch folder, and `notes`, an empty
/// project with no folder and no thread.
pub fn containers() -> Snapshot {
    let mut snapshot = snapshot();
    let mut ideas = ProjectItem::new("prj_ideas", "ideas", None, ProjectKind::User);
    ideas.icon = Some(crate::sidebar::data::ProjectIcon::Glyph("rocket".into()));
    let notes = ProjectItem::new("prj_notes", "notes", None, ProjectKind::User);
    let mut brainstorm = thread("t8", "Brainstorm the launch", &ideas, 2 * MIN);
    brainstorm.cwd = r"C:\Users\me\AppData\Roaming\athena\scratch\t8".into();
    snapshot.threads.push(brainstorm);
    snapshot.scratch = Some(r"C:\Users\me\AppData\Roaming\athena\scratch".into());
    // After the user's other projects.
    snapshot.projects.insert(4, notes);
    snapshot.projects.insert(4, ideas);
    snapshot
}

/// A project with `count` threads (for "Show more").
pub fn many(count: usize) -> Snapshot {
    let big = project(
        "prj_big",
        "big-project",
        r"C:\work\big-project",
        ProjectKind::User,
    );
    let threads = (0..count)
        .map(|i| {
            thread(
                &format!("m{i}"),
                &format!("Thread number {}", count - i),
                &big,
                (i as i64 + 1) * HOUR,
            )
        })
        .collect();
    Snapshot {
        projects: vec![big],
        threads,
        ..Default::default()
    }
}

/// An empty app: no project, no thread.
pub fn empty() -> Snapshot {
    Snapshot::default()
}

fn user(text: &str, ago_ms: i64) -> HistoryItem {
    HistoryItem::User {
        text: text.into(),
        images: Vec::new(),
        files: Vec::new(),
        at_ms: NOW_MS - ago_ms,
        row: None,
        skills: Vec::new(),
    }
}

/// A made-up skill's document: any name but `gone`, read-only when it is one of Athena's own.
pub fn skill_document(name: &str) -> Option<athena_core::skills::SkillDocument> {
    let own = name == "release-notes";
    // As the composer's menu describes them.
    let about = if own {
        "Writes the release notes from the changelog"
    } else {
        "Walk through the release checklist"
    };
    (name != "gone").then(|| athena_core::skills::SkillDocument {
        name: name.to_string(),
        content: SKILL.replace("{name}", name).replace("{about}", about),
        path: format!("C:\\Users\\me\\AppData\\Roaming\\athena\\skills\\{name}\\SKILL.md"),
        origin: if own { "Your skill" } else { "Built in" },
        read_only: !own,
    })
}

const SKILL: &str = "---\nname: {name}\ndescription: {about}\n---\n\n# Release checklist\n\nWork through the list in order and stop at the first step that fails.\n\n1. The tests pass on a clean checkout.\n2. The changelog names every change a user sees.\n3. The version is the same in every file.\n\n```powershell\ncargo test --workspace --locked\n```\n\nSee [the release guide](references/releasing.md) and [semver](https://semver.org).\n";

/// `items` with a stored row on every user message that has none: its place in the history,
/// counted from 1 (as the core's row ids are), so Retry has a row to name.
pub fn with_rows(mut items: Vec<HistoryItem>) -> Vec<HistoryItem> {
    for (ix, item) in items.iter_mut().enumerate() {
        if let HistoryItem::User { row: row @ None, .. } = item {
            *row = Some(ix + 1);
        }
    }
    items
}

fn reply(text: &str, ago_ms: i64) -> HistoryItem {
    HistoryItem::Assistant {
        text: text.into(),
        at_ms: NOW_MS - ago_ms,
    }
}

/// Two small images (a gradient and a striped "screenshot") for thumbnails.
pub fn images() -> Vec<Attachment> {
    vec![
        Attachment {
            name: "sunset.png".into(),
            mime: "image/png".into(),
            bytes: Arc::new(include_bytes!("../../fixtures/thumb-sunset.png").to_vec()),
        },
        Attachment {
            name: "stripes.png".into(),
            mime: "image/png".into(),
            bytes: Arc::new(include_bytes!("../../fixtures/thumb-stripes.png").to_vec()),
        },
    ]
}

/// The primes code of `app-codeblock_closeup-dark.png`.
pub const PRIMES: &str = "```python\ndef primes_up_to(n: int) -> list[int]:\n    \"\"\"Return all primes <= n using a Sieve of Eratosthenes.\"\"\"\n    if n < 2:\n        return []\n    sieve = bytearray([1]) * (n + 1)\n    sieve[0:2] = b\"\\x00\\x00\"\n    for i in range(2, int(n**0.5) + 1):\n        if sieve[i]:\n            sieve[i * i :: i] = b\"\\x00\" * len(sieve[i * i :: i])\n    return [i for i, is_prime in enumerate(sieve) if is_prime]\n```";

/// Every markdown kind the thread view extends, in one reply.
pub const RICH: &str = "## Why the sidebar grows\n\nThe width is read from `native-ui.json` before the clamp, so a stale value wins. See [workspace.rs](crates/native/src/workspace.rs#L89) and [the t3code source](https://github.com/pingdotgg/t3code).\n\n> [!WARNING]\n> A width saved on a larger monitor is not clamped until the next drag.\n\n> [!TIP]\n> Double-click the border to reset it.\n\n| Window | Sidebar before | Sidebar after | Right panel before | Right panel after | Main area |\n|---|---|---|---|---|---|\n| 640 x 480 | 256 px (clamped late) | 208 px | hidden | hidden | 432 px |\n| 1100 x 700 | 300 px | 256 px | 420 px | 420 px | 424 px |\n\n```rust\npub fn frame_layout(window: Size<Pixels>, state: &UiState) -> FrameLayout {\n    let w = window.width.as_f32();\n    let sidebar = state.sidebar.size.clamp(MIN, MAX).min(w - MAIN_MIN_WIDTH);\n    FrameLayout { sidebar, ..Default::default() }\n}\n```\n\n1. Clamp on load.\n2. Clamp on every window resize.";

/// The history of a fixture thread (`id`): see the module docs.
pub fn history(id: &str) -> Vec<HistoryItem> {
    match id {
        "t1" => vec![
            user("halo", 5 * MIN),
            HistoryItem::Reasoning {
                text: "The user greets me in a playful way. I answer in kind and offer help."
                    .into(),
                duration_ms: Some(2_800),
            },
            reply("Halo! How can I help you today?", 5 * MIN),
        ],
        "t2" => vec![
            HistoryItem::User {
                text: "Write a primes function like the one in these screenshots.".into(),
                images: images(),
                files: Vec::new(),
                at_ms: NOW_MS - 9 * MIN,
                row: None,
                skills: Vec::new(),
            },
            reply(
                &format!(
                    "{PRIMES}\n\n`primes_up_to(30)` \u{2192} `[2, 3, 5, 7, 11, 13, 17, 19, 23, 29]`"
                ),
                8 * MIN,
            ),
            user("ayo", 7 * MIN),
            reply("Ayo. Anything else?", 7 * MIN),
        ],
        "t4" => vec![
            user("Why does the sidebar get wider after a restart?", 4 * MIN),
            HistoryItem::Tool {
                id: "call-1".into(),
                name: "read_file".into(),
                args: serde_json::json!({"path": "crates/native/src/workspace.rs"}),
                result: Some(
                    serde_json::json!({"content": "1|//! The frame", "total_lines": 412, "file_size": 15000})
                        .to_string(),
                ),
                is_error: false,
                at_ms: NOW_MS - 4 * MIN,
            },
            reply(RICH, 3 * MIN),
            user("Try it on the small window.", 3 * MIN),
            HistoryItem::Failed {
                text: "Your request was not processed. Send it again if you still want me to carry it out.".into(),
                kind: athena_llm::conversation::message::MessageErrorKind::Network,
                error: "error sending request for url (http://127.0.0.1:11434/v1/chat/completions): connection refused".into(),
            },
            // As a stored turn ends: its Retry is with the error.
            HistoryItem::TurnFooter {
                files: Vec::new(),
                user_row: Some(4),
                last_row: None,
                broken: true,
            },
        ],
        _ => vec![
            user("hi", 20 * HOUR),
            reply("Hi. What are we working on?", 20 * HOUR),
        ],
    }
}

/// A thread of `count` items: user questions and replies of mixed lengths (some with a list or
/// code), oldest first, a minute apart.
pub fn long_history(count: usize) -> Vec<HistoryItem> {
    (0..count)
        .map(|i| {
            let ago = (count - i) as i64 * MIN;
            if i % 2 == 0 {
                user(&format!("Question {i}: what does step {i} change?"), ago)
            } else {
                let body = match i % 6 {
                    1 => format!("Reply {i}: one short line."),
                    3 => format!(
                        "Reply {i}: a longer answer that wraps over a few lines, because the \
                         timeline must measure rows of different heights and keep the scroll \
                         position steady while it does.\n\n- first point\n- second point"
                    ),
                    _ => {
                        format!("Reply {i}:\n\n```rust\nfn step_{i}() -> u32 {{\n    {i}\n}}\n```")
                    }
                };
                reply(&body, ago)
            }
        })
        .collect()
}

/// A prompt of 24 lines: folded at ten (CP8.4's stories and tests).
pub fn long_prompt() -> String {
    (1..=24)
        .map(|i| format!("Line {i} of a long request: keep the scroll steady while rows change."))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Made-up agents: one with a long description, one of the project whose model is not set up.
pub fn agents() -> Vec<athena_core::AgentChoice> {
    let agent = |name: &str, description: &str| athena_core::AgentChoice {
        name: name.into(),
        description: description.into(),
        ..Default::default()
    };
    let mut reviewer = agent(
        "code-reviewer",
        "Reviews a change for bugs, style and missing tests. Use it after writing code.",
    );
    reviewer.project = true;
    reviewer.model_missing = Some("sonnet".into());
    let mut orchestrator = agent(
        "orchestrator",
        "Splits a task into parts, hands each to a subagent and checks what comes back before it answers.",
    );
    orchestrator.model = Some(("fixture".into(), "fixture-model-large".into()));
    vec![reviewer, orchestrator, agent("plan", "Plans a change without making it.")]
}
