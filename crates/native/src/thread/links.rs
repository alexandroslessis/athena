//! Addresses in a command's output (CP12.12): which pieces of a printed line are a web address
//! that may be clicked, and which of them is a server on this machine (the background line's
//! "Open"). Output is whatever a program or a page printed, so the rule is narrow on purpose: a
//! click must go where the reader sees it going.
//!
//! - Only `http://` and `https://`. The address opened is the text on screen (only `0.0.0.0` and
//!   `[::]`, which a browser on Windows cannot open, become `localhost`).
//! - The whole address is printable ASCII: a letter from another alphabet that looks like a Latin
//!   one, or a character that does not show, makes it plain text.
//! - No user name before the host (`https://github.com@evil.example`), no `%` or `\` in the host.
//! - A line with a bidirectional override has no links: it can show an address backwards.
//!
//! t3code: `apps/web/src/terminal-links.ts` (addresses in terminal output are links, trailing
//! punctuation is not part of them).

use std::ops::Range;

use super::ansi;

/// The longest address that is a link.
const MAX_URL: usize = 2048;

/// One clickable address of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Its bytes in the line's text.
    pub range: Range<usize>,
    /// What a click opens.
    pub url: String,
    /// Where its host and port end in the line: a line cut before there must not offer it.
    pub authority_end: usize,
}

/// The addresses of one line of output.
pub fn find(line: &str) -> Vec<Link> {
    let mut found = Vec::new();
    if !line.contains("://") || line.chars().any(reorders) {
        return found;
    }
    let bytes = line.as_bytes();
    let mut from = 0;
    while let Some(at) = line[from..].find("://").map(|at| from + at) {
        from = at + 3;
        // The scheme is the whole word before `://`.
        let start = bytes[..at]
            .iter()
            .rposition(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'+' | b'-' | b'.'))
            .map_or(0, |i| i + 1);
        let scheme = &line[start..at];
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            continue;
        }
        // A letter of another alphabet right before is part of the same word.
        if line[..start].chars().next_back().is_some_and(char::is_alphanumeric) {
            continue;
        }
        let end = line[from..]
            .find(|c: char| {
                c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '`')
            })
            .map_or(line.len(), |i| from + i);
        let token = trimmed(&line[start..end]);
        from = end;
        if let Some((url, authority)) = checked(token) {
            found.push(Link {
                range: start..start + token.len(),
                url,
                authority_end: start + authority,
            });
        }
    }
    found
}

/// Characters that change the order text is shown in.
fn reorders(c: char) -> bool {
    matches!(
        c,
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}'
    )
}

/// `token` without the punctuation of the sentence around it, and without a closing bracket that
/// has no opening one inside.
fn trimmed(token: &str) -> &str {
    let mut token = token;
    loop {
        let Some(last) = token.chars().next_back() else {
            return token;
        };
        let cut = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '|' => true,
            ')' | ']' | '}' => {
                let open = match last {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                token.matches(last).count() > token.matches(open).count()
            }
            _ => false,
        };
        if !cut {
            return token;
        }
        token = &token[..token.len() - last.len_utf8()];
    }
}

/// What `token` (`http(s)://…`) opens and where its host and port end, when it may be a link.
fn checked(token: &str) -> Option<(String, usize)> {
    if token.len() > MAX_URL || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let after = token.find("://")? + 3;
    let rest = &token[after..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let (host, port) = host_and_port(authority)?;
    let end = after + authority.len();
    if let Some(port) = port
        && port.parse::<u16>().map_or(true, |port| port == 0)
    {
        return None;
    }
    let url = match host {
        "0.0.0.0" | "[::]" => format!(
            "{}localhost{}",
            &token[..after],
            &token[after + host.len()..]
        ),
        _ => token.to_string(),
    };
    Some((url, end))
}

/// `host[:port]`, when it is nothing else.
fn host_and_port(authority: &str) -> Option<(&str, Option<&str>)> {
    let (host, port) = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let inside = &authority[1..close];
        if inside.is_empty()
            || !inside
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'))
        {
            return None;
        }
        let after = &authority[close + 1..];
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (&authority[..=close], port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return None;
        }
        (host, port)
    };
    if port.is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some((host, port))
}

/// Whether `url` (of a [`Link`]) is a server on this machine.
pub fn is_local(url: &str) -> bool {
    let Some(rest) = url.split_once("://").map(|(_, rest)| rest) else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let Some((host, _)) = host_and_port(authority) else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "[::1]"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The first address of this machine that `lines`, a running command's newest ones, print, and
/// whether its line is whole: the last two may be ones stdout and stderr have only begun.
pub fn first_local(lines: &[ansi::Line]) -> Option<(String, bool)> {
    lines.iter().enumerate().find_map(|(ix, line)| {
        let found = find(&line.text).into_iter().find(|link| is_local(&link.url))?;
        Some((found.url, ix + 2 < lines.len()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(line: &str) -> Vec<String> {
        find(line).into_iter().map(|link| link.url).collect()
    }

    #[test]
    fn web_addresses_are_found_without_the_punctuation_around_them() {
        assert_eq!(urls("  Local:   http://localhost:5173/"), ["http://localhost:5173/"]);
        assert_eq!(
            urls("see https://example.com/a_(b). and (http://127.0.0.1:8000/x?q=1&r=2),"),
            ["https://example.com/a_(b)", "http://127.0.0.1:8000/x?q=1&r=2"]
        );
        assert_eq!(urls("<HTTPS://Example.com/>"), ["HTTPS://Example.com/"]);
        assert_eq!(urls("open [http://[::1]:3000/]"), ["http://[::1]:3000/"]);
        // What cannot be opened as printed is opened as this machine.
        assert_eq!(urls("Serving on http://0.0.0.0:8000"), ["http://localhost:8000"]);
        assert_eq!(urls("http://[::]:80/x"), ["http://localhost:80/x"]);
        let link = &find("go http://localhost:5173/app now")[0];
        assert_eq!(&"go http://localhost:5173/app now"[link.range.clone()], "http://localhost:5173/app");
        assert_eq!(&"go http://localhost:5173/app now"[..link.authority_end], "go http://localhost:5173");
    }

    #[test]
    fn a_program_or_a_page_cannot_make_a_dangerous_link() {
        for line in [
            // Not the web.
            "javascript://alert(1)",
            "file://C:/Windows/System32/calc.exe",
            "ftp://example.com",
            "ms-settings://privacy",
            "vbscript:msgbox",
            "xhttp://example.com",
            "shttps://example.com",
            "éhttp://example.com",
            // A name that reads as one host and goes to another.
            "https://github.com@evil.example/x",
            "https://user:pw@evil.example",
            "http://good.example\\@evil.example",
            "http://good.example%2f@evil.example",
            "http://%65vil.example",
            // Letters that look like others, and characters that do not show.
            "https://gіthub.com/x",
            "https://example.com\u{200b}.evil.example",
            "see \u{202e}http://example.com",
            "http://example.com/\u{2026}",
            // No host, or no address at all.
            "http://",
            "http:///etc",
            "http://:80",
            "http://localhost:99999",
            "http://localhost:0",
            "http://localhost:abc",
            "http://[not-hex]/",
        ] {
            assert_eq!(urls(line), Vec::<String>::new(), "{line:?}");
        }
        // Quotes and angle brackets end an address: what follows is not part of it.
        assert_eq!(urls("\"http://a.example\"onclick=x"), ["http://a.example"]);
        let long = format!("http://a.example/{}", "x".repeat(MAX_URL));
        assert_eq!(urls(&long), Vec::<String>::new());
    }

    #[test]
    fn only_this_machines_addresses_are_local() {
        for url in [
            "http://localhost:5173/",
            "https://app.localhost",
            "http://127.0.0.1:8000",
            "http://127.1.2.3",
            "http://[::1]:3000/x",
            "http://LOCALHOST",
        ] {
            assert!(is_local(url), "{url}");
        }
        for url in [
            "https://example.com",
            "http://localhost.evil.example",
            "http://192.168.1.10:8000",
            "http://127.0.0.1.evil.example",
        ] {
            assert!(!is_local(url), "{url}");
        }
        let lines = ansi::parse("docs https://example.com\n\u{1b}[32mLocal: http://localhost:3000/\u{1b}[0m");
        assert_eq!(first_local(&lines), Some(("http://localhost:3000/".into(), false)));
        let lines = ansi::parse("Local: http://localhost:3000/\nready\npress h");
        assert_eq!(first_local(&lines), Some(("http://localhost:3000/".into(), true)));
    }

    #[test]
    fn a_hidden_terminal_hyperlink_does_not_become_the_target() {
        // OSC 8 carries its own address behind other words: only printed text is read.
        let lines = ansi::parse("\u{1b}]8;;http://evil.example\u{7}http://good.example\u{1b}]8;;\u{7}");
        let all: Vec<String> = lines.iter().flat_map(|l| urls(&l.text)).collect();
        assert!(!all.iter().any(|url| url.contains("evil")), "{all:?}");
    }
}
