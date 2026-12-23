//! The terminal of `foldbots-server`: where the owner reads what the app has no place for.
//!
//! A line holds words of this crate, and of T3 Code only names, after [`clean`]: a version, a scope,
//! a kind of request. Its sentences can quote the owner, so none is printed. A line never holds the
//! session token either.

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Mutex, PoisonError};

/// The most characters of T3 Code's own words in a line.
const MOST: usize = 240;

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
}
