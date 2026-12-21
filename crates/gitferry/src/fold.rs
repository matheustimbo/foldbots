//! A path's parts as the owner's platform may read them, for the report.
//!
//! Over-approximated from what git's own `fsck` folds (measured with git 2.56.1,
//! `exp3/fold-names.sh` in the evidence): a part is read with every non-ASCII code point dropped
//! (HFS+ ignores some, such as U+200C and U+FEFF), with everything from its first `:` on dropped
//! (an NTFS stream, `.gitattributes::$DATA`), in ASCII lower case, and with trailing dots and
//! spaces dropped (NTFS). `\` separates parts as `/` does (NTFS). Git folds fewer forms than this:
//! it ignores only some non-ASCII code points (not U+200B, not U+00AD), and it reads `\` as a
//! separator before `.gitmodules` but not before `.gitattributes`.

/// The names whose change is always reported, wherever they are: git reads each as
/// configuration of the work tree it is checked out in.
pub(crate) const ALWAYS: [&str; 3] = [".gitattributes", ".gitmodules", ".lfsconfig"];

/// What an NTFS short name of one of [`ALWAYS`] may start with: `gitatt` and `gitmod`, git's
/// regular short names of `.gitattributes` and `.gitmodules` (`gitatt~1` to `~4`), `gi7d29` and
/// `gi7eba`, the stems git checks for the hashed ones Windows makes past `~4`, and `lfscon`,
/// the regular short name of `.lfsconfig`, which git does not check at all.
const SHORT_STEMS: [&str; 5] = ["gitatt", "gitmod", "gi7d29", "gi7eba", "lfscon"];

/// Whether `b` separates parts of a path.
pub(crate) fn is_separator(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

/// Whether the folded part `part` is one of [`ALWAYS`] or could be an NTFS short name of one.
///
/// A short name is at most 8 characters: a stem, `~`, and a number that does not start with 0.
/// Git takes the stem as a prefix of its own stems at the same place (so `gi7d2~12`, `gi~12345`
/// and `~1234567` are `.gitattributes` to it), with `~1` to `~4` after the full regular stem; this
/// takes any number, and for `.lfsconfig` also `lf` followed by hexadecimal digits, the form
/// Windows makes for it past `~4`.
pub(crate) fn always(part: &[u8]) -> bool {
    if ALWAYS.iter().any(|name| part == name.as_bytes()) {
        return true;
    }
    let Some(tilde) = part.iter().position(|b| *b == b'~') else {
        return false;
    };
    let (stem, number) = part.split_at(tilde);
    let number = number.get(1..).unwrap_or_default();
    part.len() <= 8
        && number.first().is_some_and(|d| (b'1'..=b'9').contains(d))
        && number.iter().all(u8::is_ascii_digit)
        && (SHORT_STEMS.iter().any(|s| s.as_bytes().starts_with(stem))
            || stem
                .strip_prefix(b"lf")
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)))
}

/// The folded parts of a whole path.
pub(crate) fn parts(path: &[u8]) -> Vec<Vec<u8>> {
    path.split(|b| is_separator(*b))
        .map(|raw| {
            let mut part = Part::new(usize::MAX);
            raw.iter().for_each(|b| part.push(*b));
            part.take().unwrap_or_default()
        })
        .collect()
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
        }
    }

    /// One byte of the part, never a separator.
    pub(crate) fn push(&mut self, b: u8) {
        if self.stream || !b.is_ascii() {
            return;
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

    /// The part folded, `None` when it was longer than the bound; and ready for the next one.
    pub(crate) fn take(&mut self) -> Option<Vec<u8>> {
        let part = std::mem::replace(self, Self::new(self.max));
        (!part.long).then_some(part.kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_folded_and_bounded() {
        let fold = |text: &str, max: usize| {
            let mut part = Part::new(max);
            text.bytes().for_each(|b| part.push(b));
            part.take()
        };
        assert_eq!(
            fold(".Git\u{200c}Attributes. .", 20).as_deref(),
            Some(&b".gitattributes"[..])
        );
        assert_eq!(fold("a. b::$DATA", 20).as_deref(), Some(&b"a. b"[..]));
        assert_eq!(fold("abcdef", 5), None);
        assert_eq!(fold("abcde.....", 5).as_deref(), Some(&b"abcde"[..]));
        let trailing = format!("abcde{}", ". ".repeat(5000));
        assert_eq!(fold(&trailing, 5).as_deref(), Some(&b"abcde"[..]));
        assert_eq!(fold("abc...x", 5), None, "the dots count once more follows");
        assert_eq!(fold(&format!("a{}b", ".".repeat(5000)), 5), None);
        assert_eq!(
            parts(b"A\\b/C."),
            [b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
        );
    }
}
