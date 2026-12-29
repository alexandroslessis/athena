//! Counting in sentences. One helper for plurals, for the interface's text and for what the core
//! says to the user (a slash command's answer, a refusal): "1 thread", "3 threads", never
//! "thread(s)". Messages the model reads are not built here.

/// `one` when there is exactly one, else `many`.
pub fn word<'a, N>(count: N, one: &'a str, many: &'a str) -> &'a str
where
    N: PartialEq + From<u8>,
{
    if count == N::from(1) { one } else { many }
}

/// The number and its word: "1 thread", "3 threads".
pub fn plural<N>(count: N, one: &str, many: &str) -> String
where
    N: PartialEq + From<u8> + std::fmt::Display + Copy,
{
    let word = word(count, one, many);
    format!("{count} {word}")
}

/// A small number as a word, for the start of a title ("Two changes to memory"); larger ones stay
/// digits.
pub fn spelled(count: usize) -> String {
    const WORDS: [&str; 10] = [
        "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
    ];
    WORDS
        .get(count)
        .map_or_else(|| count.to_string(), |word| (*word).to_string())
}

/// `a`, `a and b`, `a, b and c`; past `most` names the rest are counted ("a, b and 2 more").
pub fn list(names: &[String], most: usize) -> String {
    let mut said: Vec<String> = names.iter().take(most.max(1)).cloned().collect();
    if names.len() > said.len() {
        said.push(format!("{} more", names.len() - said.len()));
    }
    let last = said.pop().unwrap_or_default();
    match said.is_empty() {
        true => last,
        false => format!("{} and {last}", said.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_singular_and_every_other_number_plural() {
        assert_eq!(plural(1usize, "turn", "turns"), "1 turn");
        assert_eq!(plural(0usize, "turn", "turns"), "0 turns");
        assert_eq!(plural(18i64, "message", "messages"), "18 messages");
        assert_eq!(word(1u32, "entry", "entries"), "entry");
        assert_eq!(spelled(2), "Two");
        assert_eq!(spelled(12), "12");
    }

    #[test]
    fn names_are_listed_with_an_and() {
        let names: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(list(&names[..1], 3), "a");
        assert_eq!(list(&names[..2], 3), "a and b");
        assert_eq!(list(&names[..3], 3), "a, b and c");
        assert_eq!(list(&names, 2), "a, b and 2 more");
    }
}
