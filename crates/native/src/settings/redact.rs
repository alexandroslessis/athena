//! What the settings screens show of a text that came from the core or a provider (an error, a
//! test's result, an endpoint's URL): keys masked as the tools mask them
//! (`hermes_tools::redact`), and the credentials of a URL (`http://user:pass@host`) hidden, which
//! that pass leaves alone. The form's own URL field keeps the real text (it is what is edited and
//! saved); every other place (a row's description, a status line, a toast, the test's note) goes
//! through [`shown`]. Ours (CP7.1 review); Hermes: none.

use hermes_tools::redact::{Source, redact};

/// `text` with secrets masked, for the screen.
pub fn shown(text: &str) -> String {
    hide_url_credentials(&redact(text, Source::Output))
}

/// Every `scheme://user:pass@` (or `scheme://token@`) in `text` becomes `scheme://***@`.
pub fn hide_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        // The authority ends at the first `/`, `?`, `#` or blank; credentials end at its last `@`.
        let end = after
            .find(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace())
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(cut) => {
                out.push_str("***");
                out.push_str(&authority[cut..]);
            }
            None => out.push_str(authority),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_credentials_and_keys_are_hidden() {
        assert_eq!(
            hide_url_credentials("error sending request for url (http://me:hunter2@host:8080/v1/models)"),
            "error sending request for url (http://***@host:8080/v1/models)"
        );
        assert_eq!(hide_url_credentials("https://tok@x.io a http://plain/b"), "https://***@x.io a http://plain/b");
        assert_eq!(hide_url_credentials("no url here"), "no url here");
        assert_eq!(hide_url_credentials("http://h/p?u=a@b"), "http://h/p?u=a@b");
        let said = shown("Could not reach http://u:p4ss@h/v1 with sk-test-NOTAREALKEY1234567890");
        assert!(!said.contains("p4ss") && !said.contains("NOTAREALKEY1234567890"), "{said}");
    }
}
