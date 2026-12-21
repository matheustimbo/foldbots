//! A path's parts as the owner's platform may read them, for the report.
//!
//! Wider than any one platform reads them. `\` separates parts as `/` does (NTFS). A part is
//! decoded as UTF-8, bytes that are not dropped. Each non-ASCII code point becomes the ASCII that
//! Unicode's full case folding, compatibility decomposition (NFKD) and the dropping of combining
//! marks make of it, or of its uppercase (`ſ` and `ｓ` become `s`, the Kelvin sign `k`, `ı` and
//! `İ` `i`, `ﬁ` `fi`, `ß` `ss`, `é` `e`), and is dropped when they make no ASCII of it (HFS+ and
//! casefold filesystems ignore some, such as U+200C and U+FEFF). The table is generated from the
//! Unicode Character Database (`table.py` beside this file). Then everything from the first `:`
//! on is dropped (an NTFS stream, `.gitattributes::$DATA`), the part is put in ASCII lower case,
//! and its trailing dots and spaces are dropped (NTFS). Measured on this machine's casefold tmpfs
//! (`r4/exp/casefold-names.log` in the evidence): `.gitattribute\u{17f}`, `.lfscon\u{fb01}g` and
//! `.hus\u{212a}y` open the ASCII names. Git's `fsck` folds fewer forms than this.

mod short;
mod table;

pub(crate) use short::Name;

/// The names whose change is always reported, wherever they are: git reads each as
/// configuration of the work tree it is checked out in.
pub(crate) const ALWAYS: [&str; 3] = [".gitattributes", ".gitmodules", ".lfsconfig"];

/// Whether `b` separates parts of a path.
pub(crate) fn is_separator(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

/// One part of a path, folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Folded {
    /// What the part reads as: never empty.
    Name(Vec<u8>),
    /// Longer than the bound it was folded with: equal to no name it is compared with.
    Long,
    /// Nothing once folded, as `.` or the empty part between two separators: the folder it is in.
    Here,
    /// Nothing once folded, from bytes that are not ASCII, as `文档`: the part's bytes up to any
    /// `:`, as they are, compared as they are.
    Raw(Vec<u8>),
    /// Nothing once folded but for two dots or more, as `..`: it may climb.
    Up,
}

/// The folded parts of a whole path.
pub(crate) fn parts(path: &[u8]) -> Vec<Folded> {
    path.split(|b| is_separator(*b))
        .map(|raw| {
            let mut part = Part::new(usize::MAX);
            raw.iter().for_each(|b| part.push(*b));
            part.take()
        })
        .collect()
}

/// Whether a part of `path` may climb (`..`).
pub(crate) fn climbs(path: &str) -> bool {
    parts(path.as_bytes()).contains(&Folded::Up)
}

/// Whether `path`, as a protected path, can match no path of a work tree: it is absolute, or it
/// has no part left once `.` and empty parts are dropped.
pub(crate) fn matches_nothing(path: &str) -> bool {
    path.starts_with(['/', '\\']) || parts(path.as_bytes()).iter().all(|p| *p == Folded::Here)
}

/// The ASCII the non-ASCII `c` folds to: empty when it folds to none.
fn ascii_of(c: char) -> &'static str {
    table::ASCII_OF
        .binary_search_by_key(&c, |(from, _)| *from)
        .ok()
        .and_then(|at| table::ASCII_OF.get(at))
        .map_or("", |(_, to)| to)
}

/// How many bytes the UTF-8 sequence that `lead` starts has; 0 when no sequence starts so.
fn sequence_len(lead: u8) -> usize {
    match lead {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 0,
    }
}

/// One part of a path, folded as its bytes arrive, keeping at most `max` bytes: a longer part
/// equals no name this is compared with.
pub(crate) struct Part {
    max: usize,
    /// The folded bytes up to the last that is not a dot or a space.
    kept: Vec<u8>,
    /// The dots and spaces since, kept only if more follows: up to `max` of them, and whether
    /// there were more.
    run: Vec<u8>,
    run_over: bool,
    long: bool,
    /// A `:` was seen: the rest of the part is a stream's name.
    stream: bool,
    /// The dots folded, up to two: a part that folds to nothing but them may climb.
    dots: u8,
    /// The bytes of a UTF-8 sequence not yet whole.
    pending: Vec<u8>,
    /// The part's bytes as they came, up to a `:`, while there are at most `max` of them.
    raw: Vec<u8>,
    raw_long: bool,
    /// A byte that is not ASCII came before any `:`.
    foreign: bool,
}

impl Part {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max,
            kept: Vec::new(),
            run: Vec::new(),
            run_over: false,
            long: false,
            stream: false,
            dots: 0,
            pending: Vec::new(),
            raw: Vec::new(),
            raw_long: false,
            foreign: false,
        }
    }

    /// One byte of the part, never a separator.
    pub(crate) fn push(&mut self, b: u8) {
        if self.stream {
            return;
        }
        if b != b':' {
            self.foreign |= !b.is_ascii();
            if self.raw.len() < self.max {
                self.raw.push(b);
            } else {
                self.raw_long = true;
            }
        }
        if let Some(&lead) = self.pending.first() {
            if b & 0xc0 == 0x80 {
                self.pending.push(b);
                if self.pending.len() == sequence_len(lead) {
                    let sequence = std::mem::take(&mut self.pending);
                    if let Ok(text) = std::str::from_utf8(&sequence) {
                        text.chars()
                            .flat_map(|c| ascii_of(c).bytes())
                            .for_each(|a| self.ascii(a));
                    }
                }
                return;
            }
            // Not UTF-8: what came so far is dropped, and `b` starts afresh.
            self.pending.clear();
        }
        if b.is_ascii() {
            self.ascii(b);
        } else if sequence_len(b) > 0 {
            self.pending.push(b);
        }
    }

    /// One ASCII byte the part folds to.
    fn ascii(&mut self, b: u8) {
        if self.stream {
            return;
        }
        if b == b'.' {
            self.dots = self.dots.saturating_add(1).min(2);
        }
        match b {
            b':' => self.stream = true,
            b'.' | b' ' if self.run.len() < self.max => self.run.push(b),
            b'.' | b' ' => self.run_over = true,
            _ if self.long => {}
            _ => {
                self.kept.append(&mut self.run);
                self.kept.push(b.to_ascii_lowercase());
                self.long = self.run_over || self.kept.len() > self.max;
                self.run_over = false;
                if self.long {
                    self.kept = Vec::new();
                }
            }
        }
    }

    /// The part folded; and ready for the next one.
    pub(crate) fn take(&mut self) -> Folded {
        let part = std::mem::replace(self, Self::new(self.max));
        if part.long {
            Folded::Long
        } else if !part.kept.is_empty() {
            Folded::Name(part.kept)
        } else if part.dots >= 2 {
            Folded::Up
        } else if !part.foreign {
            Folded::Here
        } else if part.raw_long {
            Folded::Long
        } else {
            Folded::Raw(part.raw)
        }
    }
}

#[cfg(test)]
mod tests;
