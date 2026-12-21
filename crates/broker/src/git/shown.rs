//! What of a git call reaches the owner's log: paths and a remote's words, bounded and with
//! every character that would hide or change how the text around it reads shown as `?`.

/// The most paths a report holds.
pub const MAX_REPORTED_PATHS: usize = 100;
/// The most characters of one reported path.
pub const MAX_REPORTED_PATH: usize = 256;
/// The most characters of one report, its paths together.
pub const MAX_REPORTED_CHARS: usize = 4096;
/// The most characters of a remote's answer kept.
pub const MAX_REMOTE_SAID: usize = 2000;

/// What marks a text cut short.
const CUT: char = '\u{2026}';

/// Whether `c` is a character a log line must not carry as itself: a control character, a line
/// or paragraph separator, or one that changes how the text around it reads without showing
/// (bidirectional marks and isolates, zero-width characters, the byte order mark, tag characters,
/// variation selectors, and the Hangul fillers, which show as blank), or a space other than
/// U+0020 (the no-break and typographic spaces, the ideographic one, and the blank Braille
/// pattern), which shows as one or as nothing, so two names never look alike.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00a0}'
                | '\u{00ad}'
                | '\u{061c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{1680}'
                | '\u{180e}'
                | '\u{2000}'..='\u{200f}'
                | '\u{2028}'..='\u{202f}'
                | '\u{205f}'..='\u{2064}'
                | '\u{2066}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3000}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}'
        )
}

fn masked(c: char, newlines: bool) -> char {
    if hidden(c) && !(newlines && c == '\n') {
        '?'
    } else {
        c
    }
}

/// `text` as the owner's log shows it: at most `max` characters, the last a `…` when it was cut,
/// each [hidden](hidden) character shown as `?`, a newline kept only when `newlines`.
pub fn for_owner(text: &str, max: usize, newlines: bool) -> String {
    let mut shown: String = text
        .chars()
        .take(max.saturating_add(1))
        .map(|c| masked(c, newlines))
        .collect();
    if shown.chars().count() > max {
        shown = shown.chars().take(max.saturating_sub(1)).collect();
        shown.push(CUT);
    }
    shown
}

/// A path as the owner's log shows it: masked as [`for_owner`] masks, and past
/// [`MAX_REPORTED_PATH`] characters its start, `…`, and its last part (from its last `/` or `\`),
/// so the name always shows; of a last part longer than half the bound, its end.
fn path_for_owner(path: &str) -> String {
    let len = path.chars().count();
    if len <= MAX_REPORTED_PATH {
        return path.chars().map(|c| masked(c, false)).collect();
    }
    let last = path
        .rfind(['/', '\\'])
        .map_or(0, |at| path[..at].chars().count());
    let tail = (len - last).min(MAX_REPORTED_PATH / 2);
    let head = MAX_REPORTED_PATH - 1 - tail;
    path.chars()
        .take(head)
        .chain(std::iter::once(CUT))
        .chain(path.chars().skip(len - tail))
        .map(|c| masked(c, false))
        .collect()
}

/// Paths as a report shows them: each as [`path_for_owner`] shows it, at most [`MAX_REPORTED_PATHS`] of them and [`MAX_REPORTED_CHARS`] together. A report
/// that had more ends with the path `…`.
pub fn reported_paths<S: AsRef<str>>(paths: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut shown = Vec::new();
    let mut room = MAX_REPORTED_CHARS;
    let mut paths = paths.into_iter().peekable();
    while let Some(path) = paths.next() {
        let path = path_for_owner(path.as_ref());
        let len = path.chars().count();
        let last = shown.len() == MAX_REPORTED_PATHS - 1 && paths.peek().is_some();
        if last || len >= room {
            shown.push(CUT.to_string());
            return shown;
        }
        room -= len;
        shown.push(path);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reaches_the_owners_log_shows_no_hidden_character_and_is_bounded() {
        assert_eq!(
            for_owner("a\u{1b}[31mb\nc\u{202e}d\u{200b}e", 100, false),
            "a?[31mb?c?d?e"
        );
        assert_eq!(for_owner("a\nb\r", 100, true), "a\nb?");
        assert_eq!(for_owner("abcdef", 4, false), "abc\u{2026}");
        assert_eq!(for_owner("abcd", 4, false), "abcd");
        let long = "x".repeat(40_000);
        let paths = reported_paths([long.as_str(), "ok\u{2066}"]);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0].chars().count(), MAX_REPORTED_PATH);
        assert_eq!(paths[1], "ok?");
        let many: Vec<String> = (0..1000).map(|i| format!("{i:0>200}")).collect();
        let shown = reported_paths(&many);
        let total: usize = shown.iter().map(|p| p.chars().count()).sum();
        assert!(total <= MAX_REPORTED_CHARS && shown.len() <= MAX_REPORTED_PATHS);
        assert_eq!(shown.last().map(String::as_str), Some("\u{2026}"));
        let few: Vec<String> = (0..MAX_REPORTED_PATHS * 2).map(|i| i.to_string()).collect();
        let shown = reported_paths(&few);
        assert_eq!(shown.len(), MAX_REPORTED_PATHS);
        assert_eq!(shown.last().map(String::as_str), Some("\u{2026}"));
        assert_eq!(reported_paths(&few[..3]), ["0", "1", "2"]);
        assert_eq!(
            reported_paths(&few[..MAX_REPORTED_PATHS]),
            few[..MAX_REPORTED_PATHS]
        );
    }

    #[test]
    fn line_separators_tags_selectors_and_fillers_are_masked() {
        let text = "a\u{2028}b\u{2029}c\u{e0041}d\u{e007f}e\u{fe0f}f\u{e0100}g\u{115f}h\u{1160}i\u{3164}j\u{ffa0}k";
        assert_eq!(for_owner(text, 100, true), "a?b?c?d?e?f?g?h?i?j?k");
        assert_eq!(reported_paths([text]), ["a?b?c?d?e?f?g?h?i?j?k"]);
    }

    #[test]
    fn spaces_that_look_like_a_space_or_nothing_are_masked() {
        let spaces = [
            '\u{a0}', '\u{1680}', '\u{2000}', '\u{2005}', '\u{200a}', '\u{202f}', '\u{205f}',
            '\u{2800}', '\u{3000}',
        ];
        for c in spaces {
            let text = format!(".husky{c}/pre-commit");
            assert_eq!(for_owner(&text, 100, false), ".husky?/pre-commit", "{c:?}");
            assert_eq!(reported_paths([&text]), [".husky?/pre-commit"], "{c:?}");
        }
        // Two names that differ only by such a space never look alike to the owner.
        assert_ne!(
            reported_paths([".husky\u{2002}x"]),
            reported_paths([".husky x"])
        );
        assert_eq!(for_owner("a b", 10, false), "a b");
    }

    #[test]
    fn a_long_path_shows_its_start_and_its_last_part() {
        let deep = "d/".repeat(400);
        let one = format!("{deep}x/.gitattributes");
        let other = format!("{deep}y/.gitmodules");
        let shown = reported_paths([&one, &other]);
        assert_eq!(shown.len(), 2);
        for (path, name) in shown.iter().zip(["/.gitattributes", "/.gitmodules"]) {
            assert_eq!(path.chars().count(), MAX_REPORTED_PATH, "{path}");
            assert!(path.starts_with("d/d/"), "{path}");
            assert!(path.ends_with(name), "{path}");
            assert!(path.contains('\u{2026}'), "{path}");
            // After the cut, the last part alone: the rest of the room goes to the start.
            assert_eq!(path.split('\u{2026}').nth(1), Some(name), "{path}");
        }
        assert_ne!(shown[0], shown[1]);
        // A last part longer than the bound shows its own end.
        let long_name = format!("a/{}.gitattributes", "n".repeat(2000));
        let [shown] = reported_paths([&long_name]).try_into().expect("one path");
        assert_eq!(shown.chars().count(), MAX_REPORTED_PATH);
        assert!(
            shown.starts_with("a/n") && shown.ends_with("n.gitattributes"),
            "{shown}"
        );
        // A path within the bound shows whole.
        assert_eq!(reported_paths(["a/b\\c"]), ["a/b\\c"]);
    }
}
