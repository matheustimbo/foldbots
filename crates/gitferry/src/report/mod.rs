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
use crate::fold::{self, Folded, Name, Part};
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
    let mut matcher = Matcher::new(protected)?;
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
    sought: Sought,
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
    /// Refused when a path the caller protects may climb (`..`).
    fn new(protected: &[String]) -> Result<Self, Error> {
        let sought = Sought::new(protected)?;
        let longest = sought
            .always
            .iter()
            .chain(sought.protected.iter().flatten())
            .map(Name::len)
            .max()
            .unwrap_or(0);
        let walk = Walk::new(sought.protected.len(), longest);
        Ok(Self {
            sought,
            token: Shown::default(),
            walk,
            mode: None,
            kept: BTreeSet::new(),
            more: false,
            broken: false,
        })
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
                self.walk.push(part, &self.sought);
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
                let hit = self.walk.end(&self.sought);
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

/// What a path is matched against: the names always reported, and each path the caller
/// protects, part by part, with its `.` and empty parts dropped and a part that folds to nothing
/// from other bytes kept as those bytes.
struct Sought {
    always: Vec<Name>,
    protected: Vec<Vec<Name>>,
}

impl Sought {
    fn new(protected: &[String]) -> Result<Self, Error> {
        let mut tops = Vec::new();
        for top in protected {
            if fold::matches_nothing(top) {
                return Err(Error::Refused(
                    "a protected path the owner named is absolute or has no part",
                ));
            }
            let mut names = Vec::new();
            for part in fold::parts(top.as_bytes()) {
                match part {
                    Folded::Name(name) => names.push(Name::new(&name)),
                    Folded::Raw(raw) => names.push(Name::exact(&raw)),
                    Folded::Up => {
                        return Err(Error::Refused("a protected path the owner named climbs"));
                    }
                    Folded::Here | Folded::Long => {}
                }
            }
            tops.push(names);
        }
        Ok(Self {
            always: fold::ALWAYS.map(|name| Name::new(name.as_bytes())).into(),
            protected: tops,
        })
    }
}

/// A path being matched, part by part, as its bytes arrive: whether a part is one of
/// [`fold::ALWAYS`] or may climb, and how far it still follows each protected path. A `.` or
/// empty part is skipped; one that may climb (`..`) has the path reported.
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

    fn push(&mut self, bytes: &[u8], sought: &Sought) {
        for b in bytes {
            if fold::is_separator(*b) {
                self.end_part(sought);
            } else {
                self.part.push(*b);
            }
        }
    }

    fn end_part(&mut self, sought: &Sought) {
        let part = match self.part.take() {
            Folded::Here => return,
            Folded::Up => {
                self.hit = true;
                return;
            }
            Folded::Long => None,
            // Never equal to a folded name, which is ASCII: only to a protected part of the same
            // bytes.
            Folded::Name(part) | Folded::Raw(part) => Some(part),
        };
        let is = |name: &Name| part.as_deref().is_some_and(|part| name.matches(part));
        self.hit |= sought.always.iter().any(is);
        for (following, top) in self.following.iter_mut().zip(&sought.protected) {
            if !*following {
                continue;
            }
            *following = top.get(self.depth).is_some_and(is);
            if *following && self.depth + 1 == top.len() {
                self.hit = true;
                *following = false;
            }
        }
        self.depth += 1;
    }

    /// Ends the path: whether it is reported. Ready for the next one.
    fn end(&mut self, sought: &Sought) -> bool {
        self.end_part(sought);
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
mod tests;
