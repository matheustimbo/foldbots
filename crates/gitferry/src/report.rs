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
use crate::fold::{self, Part};
use crate::run::Git;

/// A symlink's mode in a tree.
const SYMLINK: &[u8] = b"120000";
/// A gitlink's (a submodule commit's) mode in a tree.
const GITLINK: &[u8] = b"160000";
/// The most bytes of a path's start, and of its end, kept to show it: a longer path is shown as
/// both, the middle dropped. It is matched whole, as it streams.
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
struct Matcher {
    /// The folded parts of each path the caller protects.
    protected: Vec<Vec<Vec<u8>>>,
    /// The token being read, as far as it is kept to be shown.
    token: Shown,
    /// The path being read, matched as it comes.
    walk: Walk,
    /// The new mode of the change whose path comes next; `None` while a header is expected.
    mode: Option<Vec<u8>>,
    kept: BTreeSet<Vec<u8>>,
    more: bool,
    /// The output did not read as git's.
    broken: bool,
}

impl Matcher {
    fn new(protected: &[String]) -> Self {
        let protected: Vec<Vec<Vec<u8>>> = protected
            .iter()
            .map(|top| {
                let mut parts = fold::parts(top.as_bytes());
                while parts.last().is_some_and(Vec::is_empty) {
                    parts.pop();
                }
                parts
            })
            .filter(|parts| !parts.is_empty())
            .collect();
        let longest = protected
            .iter()
            .flatten()
            .map(Vec::len)
            .chain(fold::ALWAYS.map(str::len))
            .max()
            .unwrap_or(0);
        let walk = Walk::new(protected.len(), longest);
        Self {
            protected,
            token: Shown::default(),
            walk,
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
            let part = part.unwrap_or_default();
            self.token.push(part);
            if self.mode.is_some() {
                self.walk.push(part, &self.protected);
            }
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
                let hit = self.walk.end(&self.protected);
                if hit || mode == SYMLINK || mode == GITLINK {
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

    fn into_report(self) -> Vec<String> {
        let paths = self
            .kept
            .iter()
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .chain(self.more.then(|| "\u{2026}".to_owned()));
        broker::git::reported_paths(paths)
    }
}

/// A path being matched, part by part, as its bytes arrive: whether a part is one of
/// [`fold::ALWAYS`], and how far it still follows each protected path.
struct Walk {
    part: Part,
    depth: usize,
    /// Per protected path: whether every part so far was that path's part at the same depth.
    following: Vec<bool>,
    hit: bool,
}

impl Walk {
    fn new(protected: usize, max: usize) -> Self {
        Self {
            part: Part::new(max),
            depth: 0,
            following: vec![true; protected],
            hit: false,
        }
    }

    fn push(&mut self, bytes: &[u8], protected: &[Vec<Vec<u8>>]) {
        for b in bytes {
            if fold::is_separator(*b) {
                self.end_part(protected);
            } else {
                self.part.push(*b);
            }
        }
    }

    fn end_part(&mut self, protected: &[Vec<Vec<u8>>]) {
        let part = self.part.take();
        self.hit |= part.as_deref().is_some_and(fold::always);
        for (following, top) in self.following.iter_mut().zip(protected) {
            if !*following {
                continue;
            }
            *following = part.is_some() && top.get(self.depth) == part.as_ref();
            if *following && self.depth + 1 == top.len() {
                self.hit = true;
                *following = false;
            }
        }
        self.depth += 1;
    }

    /// Ends the path: whether it is reported. Ready for the next one.
    fn end(&mut self, protected: &[Vec<Vec<u8>>]) -> bool {
        self.end_part(protected);
        let hit = self.hit;
        self.depth = 0;
        self.hit = false;
        self.following.iter_mut().for_each(|f| *f = true);
        hit
    }
}

/// One NUL-ended field of git's output, as far as it is kept to be shown: its first
/// [`PATH_BYTES`], and, when longer, its last ones.
#[derive(Default)]
struct Shown {
    head: Vec<u8>,
    tail: Vec<u8>,
    /// Bytes neither kept in `head` nor still in `tail`.
    dropped: bool,
}

impl Shown {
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

    /// A path of exactly `len` bytes: filler folders, then `last`.
    fn path_of(len: usize, last: &str) -> String {
        let filler = len - last.len() - 1;
        let folders: String = (0..filler)
            .map(|i| if i % 50 == 49 { '/' } else { 'd' })
            .collect();
        format!("{folders}/{last}")
    }

    #[test]
    fn a_name_cut_across_the_bound_on_what_is_shown_is_still_matched() {
        for last in fold::ALWAYS {
            for len in 1000..=1100 {
                let path = path_of(len, last);
                for chunk in [1, 7, 4096] {
                    let shown = report(&[], &[("100644", &path)], chunk);
                    assert_eq!(shown.len(), 1, "{last} at {len} bytes, chunks of {chunk}");
                }
            }
        }
        for len in 1000..=1100 {
            let protected = path_of(len, "tool.json");
            for path in [protected.clone(), format!("{protected}/inner")] {
                for chunk in [1, 4096] {
                    let shown = report(&[&protected], &[("100644", &path)], chunk);
                    assert_eq!(shown.len(), 1, "protected, {len} bytes, chunks of {chunk}");
                }
            }
            let beside = format!("{protected}x");
            assert!(report(&[&protected], &[("100644", &beside)], 4096).is_empty());
        }
    }

    #[test]
    fn names_the_owners_platform_folds_are_reported() {
        for path in [
            ".git\u{200c}attributes",
            "\u{feff}.gitattributes",
            ".gitattributes\u{200d}",
            ".gitattributes::$DATA",
            ".gitattributes :x",
            "x\\.gitattributes",
            ".gitattributes\\x",
            ".lfs\u{200c}config",
            ".LFSCONFIG. .",
            ".GitModules. ",
            "src/gitatt~1",
            "GITATT~4",
            "gi7d29~1",
            "gi7d2~12",
            "gitmod~1.",
            "gi7eba~1:x",
            "lfscon~1",
            "lf0a3f~1",
            "~1234567",
            ".gitmodules/inner",
        ] {
            let shown = broker::git::reported_paths([path]);
            assert_eq!(report(&[], &[("100644", path)], 3), shown, "{path:?}");
        }
        for path in [
            "not.gitattributes",
            ".gitattributesx",
            "gitattributes",
            " .gitattributes",
            "gitatt~1x",
            "gi7d29~0",
            "gi7d29~12",
            "xi7d29~1",
            "gi7d29~123",
            "lfz~1",
        ] {
            assert!(report(&[], &[("100644", path)], 3).is_empty(), "{path:?}");
        }
        for path in [
            ".HUS\u{200c}KY/pre-commit",
            ".husky:x/pre-commit",
            ".husky\\pre-commit",
            ".husky. /pre-commit",
            "Tool.JSON",
            "tool.json::$DATA",
        ] {
            assert_eq!(
                report(&[".husky", "tool.json/"], &[("100644", path)], 2),
                broker::git::reported_paths([path]),
                "{path:?}"
            );
        }
        let folded_by_the_caller = report(&[".Hus\u{200c}ky\\"], &[("100644", ".husky/x")], 5);
        assert_eq!(folded_by_the_caller, [".husky/x"]);
        assert!(report(&[".husky"], &[("100644", ".huskyx/a")], 5).is_empty());
    }

    #[test]
    fn output_that_is_not_gits_is_noticed() {
        let mut matcher = Matcher::new(&[]);
        matcher.feed(b"not a header\0path\0");
        assert!(matcher.broken);
    }
}
