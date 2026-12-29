//! The interface's text says counts in words ("1 thread", "3 threads", through
//! `athena_core::words`), never "thread(s)", and uses straight quotes (flaw 67). This reads the
//! string literals of the app's and the core's sources; comments and test code are not the
//! interface, and messages the model reads live in other crates.

use std::path::{Path, PathBuf};

/// Not the interface's words: what these read in a message written for the model, to say it in
/// the user's (`thread/tools.rs`, `athena_core::memory::in_words`).
const READ_FROM_THE_MODELS_TEXT: [&str; 2] = [" operation(s).", "threat pattern(s): "];

/// The contents of every string literal of a Rust source, with its line.
fn literals(source: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
    while i < chars.len() {
        match (at(i), at(i + 1)) {
            ('\n', _) => line += 1,
            ('/', '/') => {
                while i + 1 < chars.len() && at(i + 1) != '\n' {
                    i += 1;
                }
            }
            ('/', '*') => {
                i += 2;
                while i < chars.len() && !(at(i) == '*' && at(i + 1) == '/') {
                    line += usize::from(at(i) == '\n');
                    i += 1;
                }
                i += 1;
            }
            // A character literal ('"' must not open a string); a lifetime has no closing quote.
            ('\'', '\\') => {
                i += 2;
                while i < chars.len() && at(i + 1) != '\'' {
                    i += 1;
                }
                i += 1;
            }
            ('\'', _) if at(i + 2) == '\'' => i += 2,
            ('r', '"' | '#') if !at(i.wrapping_sub(1)).is_alphanumeric() => {
                let hashes = (i + 1..).take_while(|j| at(*j) == '#').count();
                let start = i + 2 + hashes;
                if at(start - 1) == '"' {
                    let began = line;
                    let mut text = String::new();
                    let mut j = start;
                    while j < chars.len()
                        && !(at(j) == '"' && (1..=hashes).all(|k| at(j + k) == '#'))
                    {
                        line += usize::from(at(j) == '\n');
                        text.push(at(j));
                        j += 1;
                    }
                    out.push((began, text));
                    i = j + hashes;
                }
            }
            ('"', _) => {
                let began = line;
                let mut text = String::new();
                i += 1;
                while i < chars.len() && at(i) != '"' {
                    if at(i) == '\\' {
                        text.push(at(i));
                        i += 1;
                    }
                    line += usize::from(at(i) == '\n');
                    text.push(at(i));
                    i += 1;
                }
                out.push((began, text));
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The `.rs` files under `dir` that are not tests.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let test = ["test", "snapshots"].iter().any(|part| name.contains(part));
        if test {
            continue;
        }
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_interfaces_text_has_no_bracketed_plurals_and_no_curly_quotes() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for root in [here.join("src"), here.join("../core/src")] {
        sources(&root, &mut files);
    }
    assert!(files.len() > 100, "the sources were read: {}", files.len());
    let curly = [
        "\u{2018}", "\u{2019}", "\u{201c}", "\u{201d}", "\\u{2018}", "\\u{2019}", "\\u{201c}",
        "\\u{201d}",
    ];
    let mut found = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("a source file");
        // The unit tests at the end of a module are not the interface.
        let shown = source
            .find("#[cfg(test)]\nmod tests {")
            .or_else(|| source.find("#[cfg(test)]\r\nmod tests {"))
            .map_or(source.as_str(), |at| &source[..at]);
        // The shell quoting of a command line has to know every quote a shell reads.
        let quotes_are_logic = file.to_string_lossy().contains("python_env");
        for (line, text) in literals(shown) {
            let bracketed =
                text.contains("(s)") && !READ_FROM_THE_MODELS_TEXT.contains(&text.as_str());
            let quoted = !quotes_are_logic && curly.iter().any(|c| text.contains(c));
            if bracketed || quoted {
                found.push(format!("{}:{line}: {text}", file.display()));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_scan_reads_strings_and_skips_comments() {
    let source = "// \"a(s)\"\nlet q = '\"'; /* \"b(s)\" */ f(\"c(s)\", r#\"d \"e\"(s)\"#);\nlet s: &'a str = \"f\\\"g\";";
    assert_eq!(
        literals(source),
        [
            (2, "c(s)".to_string()),
            (2, "d \"e\"(s)".to_string()),
            (3, "f\\\"g".to_string()),
        ]
    );
}
