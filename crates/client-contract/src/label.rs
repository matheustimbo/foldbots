//! What may stand as one line of a list: a name, a job, a step.

use std::ops::RangeInclusive;

use crate::is_blank;

/// The characters that reorder the text around them, as the contract names them for what an owner
/// approves, and two of no width, U+200B and U+FEFF.
const HIDING: [RangeInclusive<char>; 6] = [
    '\u{61C}'..='\u{61C}',
    '\u{200B}'..='\u{200B}',
    '\u{200E}'..='\u{200F}',
    '\u{202A}'..='\u{202E}',
    '\u{2066}'..='\u{2069}',
    '\u{FEFF}'..='\u{FEFF}',
];

/// One line that says something: no character Unicode breaks a line at, and not [blank](is_blank).
pub fn is_one_line(text: &str) -> bool {
    let breaks = |c| matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}');
    !text.contains(breaks) && !is_blank(text)
}

/// No control character but a line feed, since a terminal could obey one, and none that reorders the
/// text or has no width. It is not all that shows nothing: U+200D, which joins emoji, is taken, and so
/// are rarer ones such as U+2060.
pub fn is_plain(text: &str) -> bool {
    let bad = |c: char| (c.is_control() && c != '\n') || HIDING.iter().any(|r| r.contains(&c));
    !text.chars().any(bad)
}

/// [One line](is_one_line) of [plain](is_plain) text.
pub fn is_label(text: &str) -> bool {
    is_one_line(text) && is_plain(text)
}
