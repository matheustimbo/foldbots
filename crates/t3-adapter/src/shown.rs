//! The pictures that a bot shows in what it writes: `![what it shows](/path/of/it.png)`, as Markdown has them. The
//! central service's connector takes them out of the text it tells the owner, and the node's gate reads the same text
//! again before it gives one of them. Both by [`read`], so that nothing is asked for which the bot did not show.
//!
//! - **A mark is on one line**, and stands neither in a block of code nor between backticks. One after a backslash is
//!   none.
//! - **What stands for a picture** are its words, or the name of its file when it has none. The path is never told.
//! - **A path** may hold spaces, stand between `<` and `>`, and be a `file:` address. A title after it is left out.
//! - **An address of the web is not fetched**, by nobody here and by no device: that would tell whoever is there that the
//!   owner reads. It becomes a link with the words, which the owner may follow.
//! - **A text that still grows is read up to where more of it could change the reading.** So what was told once stays:
//!   see [`read`].

use central::engine::SHOWN_WORDS_MAX;
use client_contract::is_blank;

/// The longest path that is taken for one. Linux takes no longer.
const PATH_MAX: usize = 4096;

/// What stands for a picture without words whose file has no name either.
const NAMELESS: &str = "image";

/// A part of what a bot wrote.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    /// As the owner reads it.
    Words(String),
    Picture {
        /// They stand for it, and are not blank.
        words: String,
        /// Where it is, as the bot wrote it. `None` for what is no path, as the bytes themselves in a `data:` address.
        path: Option<String>,
    },
}

impl Piece {
    pub fn words(&self) -> &str {
        match self {
            Self::Words(words) | Self::Picture { words, .. } => words,
        }
    }
}

/// The parts of a text. When it is not `whole`, more of it is to come, and an end that this could change is left out:
/// so the words and the pictures of the start of a text begin those of all of it.
pub(crate) fn read(text: &str, whole: bool) -> Vec<Piece> {
    let mut out = Out::default();
    let mut fence: Option<Fence> = None;
    for line in text.split_inclusive('\n') {
        let is_over = whole || line.ends_with('\n');
        let bare = line.trim_start_matches([' ', '\t', '>']);
        if let Some(open) = &fence {
            out.words(line);
            if is_over && open.is_closed_by(bare) {
                fence = None;
            }
        } else if bare.starts_with("```") || bare.starts_with("~~~") {
            out.words(line);
            // Whether it opens a block is known at its end.
            fence = Fence::opened_by(bare).filter(|_| is_over);
        } else {
            read_line(line, is_over, &mut out);
        }
    }
    out.pieces
}

/// Whether the bot shows a picture of this path in its text.
pub(crate) fn shows(text: &str, path: &str) -> bool {
    let is_it = |piece: &Piece| matches!(piece, Piece::Picture { path: Some(p), .. } if p == path);
    read(text, true).iter().any(is_it)
}

#[derive(Default)]
struct Out {
    pieces: Vec<Piece>,
}

impl Out {
    fn words(&mut self, words: &str) {
        match self.pieces.last_mut() {
            _ if words.is_empty() => {}
            Some(Piece::Words(last)) => last.push_str(words),
            _ => self.pieces.push(Piece::Words(words.to_owned())),
        }
    }
}

struct Fence {
    mark: char,
    long: usize,
}

impl Fence {
    fn opened_by(line: &str) -> Option<Self> {
        let mark = line.chars().next()?;
        let rest = line.trim_start_matches(mark);
        let long = line.len() - rest.len();
        // Backticks after the first ones make it words between backticks.
        (mark == '~' || !rest.contains('`')).then_some(Self { mark, long })
    }

    fn is_closed_by(&self, line: &str) -> bool {
        let line = line.trim_end();
        line.len() >= self.long && line.chars().all(|c| c == self.mark)
    }
}

/// Reads one line that is no part of a block of code. When it is not over, it stops where more of it may matter.
fn read_line(line: &str, is_over: bool, out: &mut Out) {
    let bytes = line.as_bytes();
    // From where on is not told yet.
    let mut from = 0;
    let mut at = 0;
    // Backticks before this may still find others that close them, which would make words of what comes after.
    let mut unsure = false;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                let long = run(&bytes[at..]);
                match closes(bytes, at + long, long) {
                    // Another backtick would make the last ones longer, and no end of these.
                    Some(end) if is_over || end < bytes.len() => at = end,
                    _ => {
                        unsure = !is_over;
                        at += long;
                    }
                }
            }
            b'!' if at + 1 == bytes.len() && !is_over => break,
            b'!' if bytes.get(at + 1) == Some(&b'[') => {
                if unsure {
                    break;
                }
                match mark(&line[at..]) {
                    Mark::Is { alt, to, long } => {
                        out.words(&line[from..at]);
                        let in_link = at > 0 && bytes[at - 1] == b'[';
                        tell(&line[at..at + long], alt, to, in_link, out);
                        at += long;
                        from = at;
                    }
                    Mark::Not => at += 2,
                    Mark::Open if is_over => at += 2,
                    Mark::Open => break,
                }
            }
            _ => at += 1,
        }
    }
    out.words(&line[from..at.min(line.len())]);
}

/// How many backticks these begin with.
fn run(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|b| **b == b'`').count()
}

/// The end of the next backticks from `at` on that are `long`.
fn closes(bytes: &[u8], mut at: usize, long: usize) -> Option<usize> {
    while at < bytes.len() {
        match run(&bytes[at..]) {
            0 => at += 1,
            this if this == long => return Some(at + this),
            this => at += this,
        }
    }
    None
}

enum Mark<'a> {
    Is {
        alt: &'a str,
        to: &'a str,
        /// How many bytes the mark takes.
        long: usize,
    },
    Not,
    /// The text ends before the mark does.
    Open,
}

/// Reads the mark at the start of this, which begins with `![`. Another one inside makes this one none, so no
/// character is gone over more than a few times, however many marks a text has.
fn mark(text: &str) -> Mark<'_> {
    let Some(end) = inside(text, 2, b'[', b']') else {
        return Mark::Open;
    };
    let Some(end) = end else { return Mark::Not };
    let alt = &text[2..end];
    match text.as_bytes().get(end + 1) {
        None => return Mark::Open,
        Some(b'(') => {}
        Some(_) => return Mark::Not,
    }
    let begins = end + 2;
    match inside(text, begins, b'(', b')') {
        None => Mark::Open,
        Some(None) => Mark::Not,
        Some(Some(end)) => Mark::Is {
            alt,
            to: &text[begins..end],
            long: end + 1,
        },
    }
}

/// Where what opened before `at` closes. `None` when the text ends first, and `Some(None)` when it does not close.
fn inside(text: &str, mut at: usize, opens: u8, close: u8) -> Option<Option<usize>> {
    let bytes = text.as_bytes();
    let mut depth = 0;
    loop {
        match *bytes.get(at)? {
            b'\\' => at += 1,
            b'\n' => return Some(None),
            // The next character may be what makes it one.
            b'!' if *bytes.get(at + 1)? == b'[' => return Some(None),
            b if b == opens => depth += 1,
            b if b == close && depth == 0 => return Some(Some(at)),
            b if b == close => depth -= 1,
            _ => {}
        }
        at += 1;
    }
}

/// Tells what one mark is. `in_link`: it stands at the start of a link's words, as a badge does.
fn tell(mark: &str, alt: &str, to: &str, in_link: bool, out: &mut Out) {
    let to = address(to);
    let named = to.rsplit(['/', '\\']).find(|name| !is_blank(name));
    let scheme = scheme(&to);
    // A context reference is part of the conversation. Keep it verbatim so that
    // central::hear can neutralise it when quoting this message to another bot.
    if scheme.as_deref() == Some("t3-context") {
        return out.words(mark);
    }
    let web = matches!(scheme.as_deref(), Some("http" | "https"));
    let words = [clean(&unescaped(alt)), clean(named.unwrap_or_default())];
    let words = words.into_iter().find(|words| !is_blank(words));
    let words = match (words, scheme.as_deref()) {
        // What comes after another scheme is no name of a file.
        (_, Some("data")) if is_blank(alt) => NAMELESS.to_owned(),
        (Some(words), _) => words,
        (None, _) => NAMELESS.to_owned(),
    };
    if web {
        // A link in the words of another is none.
        return match in_link || to.contains(['<', '>', ' ']) {
            true => out.words(&words),
            false => out.words(&format!("[{}](<{to}>)", words.replace(['[', ']'], " "))),
        };
    }
    let path = match scheme.as_deref() {
        None => Some(to),
        Some("file") => file_path(&to),
        Some(_) => None,
    };
    let is_path = |path: &String| (1..=PATH_MAX).contains(&path.len()) && !path.contains('\0');
    out.pieces.push(Piece::Picture {
        words,
        path: path.filter(is_path),
    });
}

/// What a mark leads to, without its title.
fn address(to: &str) -> String {
    let to = to.trim();
    if let Some((to, _)) = to.strip_prefix('<').and_then(|to| to.split_once('>')) {
        return unescaped(to);
    }
    let title = [('"', '"'), ('\'', '\'')].iter().find_map(|(opens, ends)| {
        let rest = to.strip_suffix(*ends)?;
        let (before, _) = rest.rsplit_once(*opens)?;
        before
            .ends_with([' ', '\t'])
            .then(|| before.trim_end())
            .filter(|before| !before.is_empty())
    });
    unescaped(title.unwrap_or(to))
}

/// The scheme of an address, in small letters. A path has none.
fn scheme(to: &str) -> Option<String> {
    let (scheme, _) = to.split_once(':')?;
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.');
    let is_one =
        scheme.len() > 1 && scheme.as_bytes()[0].is_ascii_alphabetic() && scheme.bytes().all(known);
    is_one.then(|| scheme.to_ascii_lowercase())
}

/// The path of a `file:` address of this computer.
fn file_path(to: &str) -> Option<String> {
    let rest = to.split_once(':')?.1;
    let path = match rest.strip_prefix("//") {
        Some(rest) => rest.strip_prefix("localhost").unwrap_or(rest),
        None => rest,
    };
    path.starts_with('/').then(|| decoded(path))?
}

/// A path with each `%` and its two digits as the byte they stand for. `None` when that is no text.
pub(crate) fn decoded(path: &str) -> Option<String> {
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.as_bytes();
    while let Some((first, rest)) = bytes.split_first() {
        let digits = rest.get(..2).filter(|_| *first == b'%');
        let byte = digits
            .filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        out.push(byte.unwrap_or(*first));
        bytes = if byte.is_some() { &rest[2..] } else { rest };
    }
    String::from_utf8(out).ok()
}

/// Without the backslashes that keep a mark from being one.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && next.is_ascii_punctuation() => {
                out.push(*next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// Words on one line, and no more of them than the service takes.
fn clean(words: &str) -> String {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    let words: String = words.chars().map(plain).collect();
    let words = words.trim();
    match words.chars().count() > SHOWN_WORDS_MAX {
        true => words
            .chars()
            .take(SHOWN_WORDS_MAX - 1)
            .chain(['…'])
            .collect(),
        false => words.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &str) -> Piece {
        Piece::Words(words.into())
    }

    fn picture(words: &str, path: &str) -> Piece {
        Piece::Picture {
            words: words.into(),
            path: Some(path.into()),
        }
    }

    #[test]
    fn a_picture_is_taken_out_of_the_words_around_it() {
        let text = "Olha:\n\n![Um gráfico](/home/ana/a.png)\n\nBom?";
        let expected = [
            words("Olha:\n\n"),
            picture("Um gráfico", "/home/ana/a.png"),
            words("\n\nBom?"),
        ];
        assert_eq!(read(text, true), expected);
    }

    #[test]
    fn a_path_is_read_as_a_bot_may_write_it() {
        for (to, path) in [
            ("a.png", "a.png"),
            ("./out/a.png", "./out/a.png"),
            ("/a/My File (1).png", "/a/My File (1).png"),
            ("</a/b c.png>", "/a/b c.png"),
            ("</a/b.png> \"T\"", "/a/b.png"),
            ("/a/b.png \"A title\"", "/a/b.png"),
            ("/a/b.png 'A title'", "/a/b.png"),
            (r"/a/b\).png", "/a/b).png"),
            ("file:///a/b%20c.png", "/a/b c.png"),
            ("file://localhost/a/b.png", "/a/b.png"),
            // Only a `file:` address says that it is written so.
            ("/a/b%20c.png", "/a/b%20c.png"),
            ("/a/é.png", "/a/é.png"),
        ] {
            assert_eq!(
                read(&format!("![x]({to})"), true),
                [picture("x", path)],
                "{to}"
            );
        }
    }

    #[test]
    fn a_context_reference_stays_in_the_text_for_the_next_bot() {
        let text = "Soup. ![x](t3-context://v1/file/abc)";
        for whole in [false, true] {
            assert_eq!(read(text, whole), [words(text)]);
        }
    }

    #[test]
    fn what_is_no_path_leads_nowhere() {
        let long = "a".repeat(PATH_MAX + 1);
        for to in [
            "",
            "data:image/png;base64,AAAA",
            "ftp://x/a.png",
            "file://elsewhere/a.png",
            "file:a.png",
            &long,
        ] {
            let read = read(&format!("![x]({to})"), true);
            assert!(
                matches!(&read[..], [Piece::Picture { words, path: None }] if words == "x"),
                "{to}"
            );
        }
    }

    #[test]
    fn a_picture_without_words_has_the_name_of_its_file() {
        for (text, name) in [
            ("![](/a/b/chart.png)", "chart.png"),
            ("![ \t](chart.png)", "chart.png"),
            ("![](/a/b/)", "b"),
            ("![](/)", NAMELESS),
            ("![](data:image/png;base64,AA/AA)", NAMELESS),
        ] {
            assert_eq!(read(text, true)[0].words(), name, "{text}");
        }
        let long = format!("![{}](a.png)", "é".repeat(SHOWN_WORDS_MAX + 1));
        let read = read(&long, true);
        assert_eq!(read[0].words().chars().count(), SHOWN_WORDS_MAX);
    }

    #[test]
    fn a_picture_of_the_web_is_a_link() {
        for (text, told) in [
            (
                "![A chart](https://x.example/a.png)",
                "[A chart](<https://x.example/a.png>)",
            ),
            (
                "![](https://x.example/a.png)",
                "[a.png](<https://x.example/a.png>)",
            ),
            // A badge is the words of its link.
            (
                "[![Build](https://x.example/b.svg)](https://x.example)",
                "[Build](https://x.example)",
            ),
        ] {
            assert_eq!(read(text, true), [words(told)], "{text}");
        }
    }

    #[test]
    fn code_and_what_is_no_mark_stay_as_they_are() {
        for text in [
            "`![x](a.png)`",
            "`` ` ![x](a.png) ``",
            "```\n![x](a.png)\n```\n",
            "~~~md\n![x](a.png)\n```\n![x](a.png)\n~~~",
            "> ```\n> ![x](a.png)\n> ```",
            "```\n![x](a.png)",
            r"\![x](a.png)",
            "![x]",
            "![x][a]",
            "![x] (a.png)",
            "![x\n](a.png)",
            "![x](a.png",
            "Wow! [x](a.png)",
            "!",
        ] {
            assert_eq!(read(text, true), [words(text)], "{text}");
        }
        // Backticks that nothing closes are none.
        assert_eq!(read("a ` b ![x](a.png)", true)[1], picture("x", "a.png"));
        assert_eq!(
            read("```a``` ![x](a.png)\n![y](b.png)", true).last(),
            Some(&picture("y", "b.png"))
        );
    }

    #[test]
    fn a_mark_in_another_is_the_one_that_counts() {
        let read = read("![a ![b](c.png)](d.png)", true);
        assert_eq!(
            read,
            [words("![a "), picture("b", "c.png"), words("](d.png)")]
        );
    }

    /// What was told of a text stays when more of it comes.
    #[test]
    fn the_start_of_a_text_reads_as_the_start_of_the_whole() {
        let parts = [
            "![",
            "](",
            ")",
            "!",
            "[",
            "]",
            "`",
            "``",
            "```",
            "\n",
            "\\",
            "a",
            " ",
            "é",
            "<",
            ">",
            "\"",
            "~~~",
            "https://x/",
            "/a.png",
            "(",
            "![b](c.png)",
        ];
        let mut seed = 7_u64;
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % most
        };
        for _ in 0..4_000 {
            let long = 1 + next(24);
            let text: String = (0..long).map(|_| parts[next(parts.len())]).collect();
            let all = read(&text, true);
            for (at, _) in text.char_indices() {
                let start = read(&text[..at], false);
                assert!(begins(&start, &all), "{:?} of {text:?}", &text[..at]);
            }
            assert!(begins(&read(&text, false), &all), "{text:?}");
        }
    }

    fn begins(start: &[Piece], all: &[Piece]) -> bool {
        let Some((last, before)) = start.split_last() else {
            return true;
        };
        let same = all.starts_with(before);
        same && match (last, all.get(before.len())) {
            (Piece::Words(last), Some(Piece::Words(all))) => all.starts_with(last.as_str()),
            (last, all) => Some(last) == all,
        }
    }

    #[test]
    fn a_text_that_grows_waits_only_for_what_may_be_a_picture() {
        for (text, told) in [
            ("Done!", "Done"),
            ("a `b", "a `b"),
            ("a `b ![", "a `b "),
            ("see ![x](/a", "see "),
            ("see [x](/a", "see [x](/a"),
        ] {
            assert_eq!(read(text, false), [words(told)], "{text}");
        }
    }

    #[test]
    fn a_long_text_of_half_marks_is_read_in_time() {
        for part in ["![", "![a](", "`![", "``` ![", "![a](b", "!", "\\"] {
            let text = part.repeat(200_000);
            let begun = std::time::Instant::now();
            read(&text, true);
            read(&text, false);
            assert!(begun.elapsed().as_secs() < 5, "{part}");
        }
    }
}
