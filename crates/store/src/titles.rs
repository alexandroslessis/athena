//! What a thread is called when the editor it was started from wrapped its first prompt.
//!
//! t3code has no other way to give an agent its instructions over the Agent Client Protocol than to
//! put them in front of the first prompt: `<t3_code_instructions>…</t3_code_instructions>`, then
//! the user's text in `<user_request>…</user_request>` (`t3AcpPromptWithInstructions` in its
//! `packages/provider-core/src/server/orchestrationInstructions.ts`; the shape is read here, no
//! code is copied). A title made from the prompt's first line was that tag.
//!
//! [`user_request`] gives the user's own text, for a new title (`athena_core`'s `turns.rs`). A thread
//! that has the tag as its title already is given its first real line whenever its record is read
//! ([`shown_title`]); the store keeps what it has.
//!
//! Only the whole envelope counts, with nothing behind it but what t3code puts there (attached files,
//! then its `<runtime_info>`): a prompt a user begins with a tag of their own (`<instructions>`, a
//! piece of XML), or a pasted envelope they wrote something under, is theirs and stays as it is.

use athena_llm::conversation::message::Message;
use rusqlite::Connection;

use crate::search::without_attached_context;

/// The tags of the wrapper blocks, without their brackets.
const WRAPPERS: [&str; 2] = ["t3_code_instructions", "t3_code_orchestration_instructions"];
const OPEN: &str = "<user_request>";
const CLOSE: &str = "</user_request>";
/// What t3code ends a first prompt with, after the files attached to it.
const RUNTIME: &str = "<runtime_info>";
/// The most characters of a prompt's line a title takes (as a new thread's has).
const TITLE_CHARS: usize = 60;
/// How many of a thread's first user messages are looked at for the wrapped one.
const LOOKED_AT: usize = 3;

/// The user's own text of a prompt that an editor wrapped, else `prompt` as it is.
pub fn user_request(prompt: &str) -> &str {
    unwrapped(prompt).unwrap_or(prompt)
}

fn unwrapped(prompt: &str) -> Option<&str> {
    let text = prompt.trim_start();
    WRAPPERS.iter().find_map(|tag| {
        let body = text.strip_prefix(&format!("<{tag}>"))?;
        let end = format!("</{tag}>");
        // The instructions may name their own closing tag: the block ends at the one the request
        // follows.
        let request = body.match_indices(&end).find_map(|(at, _)| {
            body[at + end.len()..].trim_start().strip_prefix(OPEN)
        })?;
        // The last one: the request may quote the tag.
        let end = request.rfind(CLOSE)?;
        let behind = &request[end + CLOSE.len()..];
        (behind.trim().is_empty() || behind.contains(RUNTIME)).then(|| request[..end].trim())
    })
}

/// Whether `title` is what the first line of a wrapped prompt gave.
fn is_wrapper(title: &str) -> bool {
    title
        .trim()
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .is_some_and(|tag| WRAPPERS.contains(&tag))
}

/// The title to show for a session whose stored one is `title`: the first line the user wrote when
/// `title` is an editor's wrapper, else (also when that line is not to be found) `title`.
pub(crate) fn shown_title(conn: &Connection, id: &str, title: Option<String>) -> Option<String> {
    if !title.as_deref().is_some_and(is_wrapper) {
        return title;
    }
    first_line(conn, id).or(title)
}

fn first_line(conn: &Connection, id: &str) -> Option<String> {
    let mut statement = conn
        .prepare_cached(
            "SELECT json FROM messages WHERE session_id = ?1 AND role = 'user' ORDER BY seq LIMIT ?2",
        )
        .ok()?;
    let rows = statement
        .query_map(rusqlite::params![id, LOOKED_AT as i64], |row| {
            row.get::<_, String>(0)
        })
        .ok()?;
    rows.filter_map(|json| serde_json::from_str::<Message>(&json.ok()?).ok())
        .find_map(|message| {
            let text = without_attached_context(&message, message.as_concat_text());
            let line = unwrapped(&text)?
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())?;
            Some(line.chars().take(TITLE_CHARS).collect())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewSession, Store};

    fn wrapped(request: &str) -> String {
        format!(
            "<t3_code_instructions>\n## T3 Code interaction mode: Default\n\nPrefer <this>.\n\
             </t3_code_instructions>\n\n<user_request>\n{request}\n</user_request>"
        )
    }

    #[test]
    fn an_editors_instructions_are_not_the_users_words() {
        let asked = "Fix the login button\n\nIt is broken.";
        assert_eq!(user_request(&wrapped(asked)), asked);
        // Line ends of Windows, the other tag, and what t3code may put behind the request.
        assert_eq!(user_request(&wrapped(asked).replace('\n', "\r\n")), asked.replace('\n', "\r\n"));
        let other = "<t3_code_orchestration_instructions>Do.</t3_code_orchestration_instructions>\n\n\
                     <user_request>\nhello\n</user_request>\n<runtime_info>T3</runtime_info>";
        assert_eq!(user_request(other), "hello");
        let with_file = format!("{}\n\n[File: a.txt]\n\n<runtime_info>T3</runtime_info>", wrapped("read it"));
        assert_eq!(user_request(&with_file), "read it");
        // The request quotes the envelope: it is kept whole.
        let quoted = "Why does it send </t3_code_instructions> <user_request>x</user_request>?";
        assert_eq!(user_request(&wrapped(quoted)), quoted);
        assert_eq!(user_request(&wrapped("")), "");
    }

    #[test]
    fn a_users_own_tags_are_never_cut() {
        for own in [
            "<instructions>\nBe brief.\n</instructions>\nSummarise the notes",
            "<div>a</div>\nWhy is this not centred?",
            "<user_request>\nx\n</user_request>",
            "<t3_code_instructions>",
            "<t3_code_instructions> is the title of my threads, why?",
            "<t3_code_instructions>\na\n</t3_code_instructions>\nwhat is this block?",
            "<t3_code_instructions>\na\n</t3_code_instructions>\n<user_request>\nnever closed",
            "<t3_code_instructions>\na\n</t3_code_instructions>\n<user_request>\nb\n</user_request>\nWhat is this?",
            "Look: <t3_code_instructions>a</t3_code_instructions><user_request>b</user_request>",
            "",
        ] {
            assert_eq!(user_request(own), own);
        }
    }

    fn session(store: &Store, title: &str, prompt: &str) -> String {
        let new = NewSession {
            cwd: "C:/work".into(),
            provider: "p".into(),
            model: "m".into(),
            system_prompt: "s".into(),
        };
        let id = store.create_session(new).unwrap().id;
        let messages = [
            Message::user().with_generated_id().with_text(prompt),
            Message::assistant().with_generated_id().with_text("ok"),
        ];
        store.replace_messages(&id, &messages).unwrap();
        store.set_title(&id, title).unwrap();
        id
    }

    #[test]
    fn a_thread_titled_by_the_wrapper_shows_its_first_real_line() {
        let store = Store::open_in_memory().unwrap();
        let tag = "<t3_code_instructions>";
        let long = format!("\n  {}\nmore", "Ünïcode words ".repeat(10));
        let wrong = session(&store, tag, &wrapped(&long));
        let lost = session(&store, tag, "a prompt that is not wrapped");
        let named = session(&store, "My <t3_code_instructions> notes", &wrapped("x"));
        let title = |id: &str| store.session(id).unwrap().unwrap().title.unwrap();
        assert_eq!(title(&wrong), "Ünïcode words ".repeat(10)[..].chars().take(60).collect::<String>());
        assert_eq!(title(&lost), tag);
        assert_eq!(title(&named), "My <t3_code_instructions> notes");
        // The list says the same, and nothing was written.
        for record in store.list_sessions(10).unwrap() {
            assert_eq!(record.title.unwrap(), title(&record.id));
        }
        let kept: String = store
            .read()
            .query_row("SELECT title FROM sessions WHERE id = ?1", [&wrong], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, tag);
        // Renamed, it has the new name.
        store.set_title(&wrong, "Mine").unwrap();
        assert_eq!(title(&wrong), "Mine");
    }
}
