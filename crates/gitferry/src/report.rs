//! The report of protected changes: the paths the commits reachable from one commit, and from
//! none of a set of tips, change, that the caller names as protected, and those always reported:
//! `.gitattributes`, `.gitmodules` and `.lfsconfig` at any depth, a new or changed symlink, and a
//! gitlink. Git's output is read as it comes and only matches are kept, so no history is too long
//! to report whole.

use std::collections::BTreeSet;
use std::io;
use std::time::Instant;

use broker::CommitId;

use crate::error::Error;
use crate::run::Git;

/// The names whose change is always reported, wherever they are: git reads each as
/// configuration of the work tree it is checked out in.
const ALWAYS: [&str; 3] = [".gitattributes", ".gitmodules", ".lfsconfig"];
/// A symlink's mode in a tree.
const SYMLINK: &[u8] = b"120000";
/// A gitlink's (a submodule commit's) mode in a tree.
const GITLINK: &[u8] = b"160000";
/// The most bytes kept of a path's start, and of its end: a longer path is matched on both and
/// shown as both, the middle dropped.
const PATH_BYTES: usize = 1024;
/// The most matching paths kept. More are noted, not kept.
const KEPT: usize = broker::git::MAX_REPORTED_PATHS;

/// The report of `commit` against `tips`, from `git` run in a repository that holds both.
pub(crate) fn protected_changes(
    git: Git<'_>,
    commit: &CommitId,
    tips: &[String],
    protected: &[String],
    deadline: Instant,
) -> Result<Vec<String>, Error> {
    let mut input = revisions(commit, tips);
    let mut matcher = Matcher::new(protected);
    let output = git
        .args([
            "-c",
            "log.showRoot=true",
            "log",
            "--stdin",
            "--format=",
            "--raw",
            "-z",
            "--no-abbrev",
            "--no-renames",
            "--no-relative",
            "--no-ext-diff",
            "--no-textconv",
            "--no-show-signature",
            "--ignore-submodules=none",
            "--diff-merges=separate",
        ])
        .stream(Some(&mut input), deadline, &mut |chunk| matcher.feed(chunk))?;
    if !output.ok() || matcher.broken {
        return Err(Error::Failed(format!(
            "the changed paths could not be listed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(matcher.into_report())
}

/// `commit` and `^tip` for each tip, one per line, as `--stdin` reads them.
pub(crate) fn revisions(commit: &CommitId, tips: &[String]) -> io::Cursor<Vec<u8>> {
    let mut text = format!("{commit}\n");
    for tip in tips {
        text.push('^');
        text.push_str(tip);
        text.push('\n');
    }
    io::Cursor::new(text.into_bytes())
}

/// Reads `git log --raw -z` output: a header `:<old mode> <new mode> <old id> <new id> <status>`
/// and a path, each ended by a NUL, one change after another.
struct Matcher<'p> {
    protected: &'p [String],
    /// The token being read.
    token: Token,
    /// The new mode of the change whose path comes next; `None` while a header is expected.
    mode: Option<Vec<u8>>,
    kept: BTreeSet<Vec<u8>>,
    more: bool,
    /// The output did not read as git's.
    broken: bool,
}

impl<'p> Matcher<'p> {
    fn new(protected: &'p [String]) -> Self {
        Self {
            protected,
            token: Token::default(),
            mode: None,
            kept: BTreeSet::new(),
            more: false,
            broken: false,
        }
    }

    fn feed(&mut self, mut chunk: &[u8]) {
        while !chunk.is_empty() {
            let (part, rest) = match chunk.iter().position(|b| *b == 0) {
                Some(end) => (chunk.get(..end), chunk.get(end + 1..)),
                None => (Some(chunk), None),
            };
            self.token.push(part.unwrap_or_default());
            match rest {
                Some(rest) => {
                    self.end_token();
                    chunk = rest;
                }
                None => return,
            }
        }
    }

    fn end_token(&mut self) {
        let token = std::mem::take(&mut self.token);
        match self.mode.take() {
            None if token.head.is_empty() => {}
            None => match header_mode(&token.head).filter(|_| token.tail.is_empty()) {
                Some(mode) => self.mode = Some(mode.to_vec()),
                None => self.broken = true,
            },
            Some(mode) => {
                if self.matches(&token, &mode) {
                    let shown = token.shown();
                    if self.kept.len() < KEPT || self.kept.contains(&shown) {
                        self.kept.insert(shown);
                    } else {
                        self.more = true;
                    }
                }
            }
        }
    }

    fn matches(&self, path: &Token, new_mode: &[u8]) -> bool {
        let end = path.end();
        let name = end.rsplit(|b| *b == b'/').next().unwrap_or(end);
        let name = trim_trailing(name);
        new_mode == SYMLINK
            || new_mode == GITLINK
            || ALWAYS
                .iter()
                .any(|a| name.eq_ignore_ascii_case(a.as_bytes()))
            || self.protected.iter().any(|top| below(path, top.as_bytes()))
    }

    fn into_report(self) -> Vec<String> {
        let paths = self
            .kept
            .iter()
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .chain(self.more.then(|| "\u{2026}".to_owned()));
        broker::git::reported_paths(paths)
    }
}

/// One NUL-ended field of git's output, as far as it is kept: its first [`PATH_BYTES`], and, when
/// longer, its last ones.
#[derive(Default)]
struct Token {
    head: Vec<u8>,
    tail: Vec<u8>,
    /// Bytes neither kept in `head` nor still in `tail`.
    dropped: bool,
}

impl Token {
    fn push(&mut self, mut bytes: &[u8]) {
        let room = PATH_BYTES.saturating_sub(self.head.len());
        let (first, rest) = bytes.split_at(bytes.len().min(room));
        self.head.extend_from_slice(first);
        bytes = rest;
        if bytes.is_empty() {
            return;
        }
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > 2 * PATH_BYTES {
            self.tail.drain(..self.tail.len() - PATH_BYTES);
            self.dropped = true;
        }
    }

    /// The field's last bytes, as many as are kept.
    fn end(&self) -> &[u8] {
        if self.tail.is_empty() {
            &self.head
        } else {
            &self.tail
        }
    }

    /// The field whole, or its start and its end with a mark between.
    fn shown(&self) -> Vec<u8> {
        let mut shown = self.head.clone();
        if self.dropped {
            shown.extend_from_slice("\u{2026}".as_bytes());
        }
        shown.extend_from_slice(&self.tail);
        shown
    }
}

/// The new mode of a change's header, `None` when it is not one.
fn header_mode(header: &[u8]) -> Option<&[u8]> {
    let mut fields = header.strip_prefix(b":")?.split(|b| *b == b' ');
    let _old = fields.next()?;
    let new = fields.next()?;
    (new.len() == 6 && new.iter().all(u8::is_ascii_digit)).then_some(new)
}

/// A name without the trailing dots and spaces a Windows filesystem drops.
fn trim_trailing(name: &[u8]) -> &[u8] {
    let end = name
        .iter()
        .rposition(|b| *b != b'.' && *b != b' ')
        .map_or(0, |i| i + 1);
    name.get(..end).unwrap_or(name)
}

/// Whether `path` is `top` or below it, compared without ASCII case as the owner's filesystem may.
fn below(path: &Token, top: &[u8]) -> bool {
    let top = top.strip_suffix(b"/").unwrap_or(top);
    let start = &path.head;
    let whole = path.tail.is_empty();
    !top.is_empty()
        && start.len() >= top.len()
        && start
            .get(..top.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(top))
        && start
            .get(top.len()..)
            .is_some_and(|rest| (whole && rest.is_empty()) || rest.starts_with(b"/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(new_mode: &str, path: &str) -> Vec<u8> {
        let zero = "0".repeat(40);
        let mut bytes = format!(":100644 {new_mode} {zero} {zero} M\0").into_bytes();
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
        bytes
    }

    fn report(protected: &[&str], changes: &[(&str, &str)], chunk: usize) -> Vec<String> {
        let protected: Vec<String> = protected.iter().map(|p| (*p).to_owned()).collect();
        let mut matcher = Matcher::new(&protected);
        let stream: Vec<u8> = changes.iter().flat_map(|(m, p)| change(m, p)).collect();
        for piece in stream.chunks(chunk) {
            matcher.feed(piece);
        }
        assert!(!matcher.broken);
        matcher.into_report()
    }

    #[test]
    fn the_callers_paths_and_those_git_reads_as_configuration_are_reported() {
        let changes = [
            ("100644", ".husky/pre-commit"),
            ("100644", ".HUSKY/x"),
            ("100644", ".huskyrc"),
            ("100644", "src/a"),
            ("100644", "deep/dir/.GitAttributes"),
            ("100644", "x/.gitmodules. "),
            ("100644", ".lfsconfig"),
            ("100644", "not.gitattributes"),
            ("120000", "src/link"),
            ("160000", "vendor/lib"),
            ("100644", "tool.json"),
        ];
        let expected = [
            ".HUSKY/x",
            ".husky/pre-commit",
            ".lfsconfig",
            "deep/dir/.GitAttributes",
            "src/link",
            "tool.json",
            "vendor/lib",
            "x/.gitmodules. ",
        ];
        for chunk in [1, 7, 4096] {
            assert_eq!(
                report(&[".husky", "tool.json/"], &changes, chunk),
                expected,
                "{chunk}"
            );
        }
        assert_eq!(
            report(&[], &[("100644", "src/a"), ("100755", "b")], 3),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_long_path_is_matched_by_its_start_and_its_end_and_many_matches_end_in_a_mark() {
        let deep = format!("{}/.gitattributes", "d/".repeat(20_000));
        let below = format!(".husky/{}", "x".repeat(40_000));
        for chunk in [100, 4096] {
            let shown = report(&[".husky"], &[("100644", &deep), ("100644", &below)], chunk);
            assert_eq!(shown.len(), 2, "{chunk}");
            assert!(shown[0].starts_with(".husky/x"));
            assert!(shown[1].starts_with("d/d/") && shown[1].contains('\u{2026}'));
        }
        let long_name = format!("{}.gitattributes", "x".repeat(5000));
        assert!(report(&[], &[("100644", &long_name)], 64).is_empty());
        let many: Vec<String> = (0..KEPT + 5).map(|i| format!("{i}/.gitmodules")).collect();
        let changes: Vec<(&str, &str)> = many.iter().map(|p| ("100644", p.as_str())).collect();
        let shown = report(&[], &changes, 4096);
        assert_eq!(shown.last().map(String::as_str), Some("\u{2026}"));
    }

    #[test]
    fn output_that_is_not_gits_is_noticed() {
        let mut matcher = Matcher::new(&[]);
        matcher.feed(b"not a header\0path\0");
        assert!(matcher.broken);
    }
}
