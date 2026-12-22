//! The terminal of `foldbots-server`: where the owner reads what the app has no place for.
//!
//! A line holds words of this crate, and what T3 Code says only after [`clean`]. It never holds
//! the session token nor what the owner wrote.

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Mutex, PoisonError};

/// The most characters of T3 Code's own words in a line.
const MOST: usize = 240;

/// A run of this many characters the owner wrote is a quote of the owner.
const QUOTE: usize = 16;

pub(super) fn say(line: &str) {
    // A terminal that is gone is no reason to stop.
    writeln!(std::io::stderr(), "foldbots-server: {line}").ok();
}

/// What T3 Code says, on one line and short, with nothing a terminal would obey.
pub(super) fn clean(text: &str) -> String {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    let one_line: String = text.chars().take(MOST).map(plain).collect();
    one_line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `text` repeats words of `secret`: all of it, or a run of [`QUOTE`] characters.
pub(super) fn quotes(text: &str, secret: &str) -> bool {
    let secret = clean_all(secret);
    if secret.is_empty() {
        return false;
    }
    let text: Vec<char> = clean_all(text).chars().collect();
    if secret.chars().count() <= QUOTE {
        return text.iter().collect::<String>().contains(&secret);
    }
    text.windows(QUOTE)
        .any(|run| secret.contains(&run.iter().collect::<String>()))
}

fn clean_all(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lines about one thing, each said once until it is well again.
#[derive(Debug, Default)]
pub(super) struct Said(Mutex<BTreeSet<String>>);

impl Said {
    pub fn once(&self, line: String) {
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !said.contains(&line) {
            say(&line);
            said.insert(line);
        }
    }

    pub fn well(&self) {
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        said.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_one_short_line_of_plain_text() {
        assert_eq!(clean("a\n\x1b[31mb\r\nc\u{7}"), "a [31mb c");
        assert_eq!(clean(&"é".repeat(1000)).chars().count(), MOST);
    }

    #[test]
    fn a_quote_of_the_owner_is_found_whole_or_in_part() {
        let long = "the plans for the surprise party are in the blue folder";
        for (text, owner, quoted) in [
            ("bad input: hi there", "hi there", true),
            ("bad input: hi\nthere", "hi there", true),
            ("bad input", "hi there", false),
            ("cannot parse 'surprise party are in'", long, true),
            ("cannot parse 'party'", long, false),
            ("anything", " \n", false),
        ] {
            assert_eq!(quotes(text, owner), quoted, "{text:?} of {owner:?}");
        }
    }
}
