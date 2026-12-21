//! A name the report looks for, and the NTFS short names (8.3) that may stand for it.
//!
//! Over-approximated: a part that could be a short name of the name is taken for it. Git's own
//! check (`is_ntfs_dot_generic` in git 2.43.0's `path.c`) gives the two forms: the regular one,
//! the first six characters of the name without its leading dot, `~` and a number (`gitatt~1`),
//! and the fall-back one, two characters and four hexadecimal digits of a hash (`gi7d29~1`), each
//! shortened at its end as the number grows, the whole eight characters (`gi7d2~12`), or fewer
//! only when the stem is shorter than six (`husky~1`, `a1b2c~1`), so `~1` and `g~1` are no short
//! name of `.gitattributes`. A
//! name with an extension keeps up to three characters of it after a dot (`tool~1.jso`). The stem
//! is the name without its leading dots up to its last dot, taken both as it is and as NTFS
//! cleans it, spaces and dots dropped and each of `+,;=[]` made `_`. Any number counts, not only
//! `~1` to `~4`, and the extension may be left out.

/// A name, folded, and the stems its short names start with.
pub(crate) struct Name {
    long: Vec<u8>,
    stems: Vec<Stem>,
}

/// One way of shortening a name: the first six characters of its stem, its first two, and the
/// first three of its extension.
#[derive(PartialEq, Eq)]
struct Stem {
    six: Vec<u8>,
    two: Vec<u8>,
    ext: Vec<u8>,
}

impl Stem {
    fn new(base: &[u8], ext: &[u8]) -> Self {
        let first = |bytes: &[u8], n: usize| bytes.get(..n).unwrap_or(bytes).to_vec();
        Self {
            six: first(base, 6),
            two: first(base, 2),
            ext: first(ext, 3),
        }
    }

    /// Whether the folded part `part` could be a short name with this stem.
    fn short(&self, part: &[u8]) -> bool {
        let (left, ext) = match part.iter().position(|b| *b == b'.') {
            Some(at) => (part.get(..at).unwrap_or(part), part.get(at + 1..)),
            None => (part, None),
        };
        let Some(tilde) = left.iter().rposition(|b| *b == b'~') else {
            return false;
        };
        let (head, number) = left.split_at(tilde);
        let number = number.get(1..).unwrap_or_default();
        // Eight characters, or fewer only where the stem leaves nothing to add before the `~`.
        let full = left.len() == 8;
        let hashed = |head: &[u8]| {
            head.strip_prefix(self.two.as_slice()).is_some_and(|hex| {
                (1..=4).contains(&hex.len())
                    && hex.iter().all(u8::is_ascii_hexdigit)
                    && (full || hex.len() == 4)
            })
        };
        left.len() <= 8
            && number.first().is_some_and(|d| (b'1'..=b'9').contains(d))
            && number.iter().all(u8::is_ascii_digit)
            && ext.is_none_or(|ext| ext.len() <= 3 && self.ext.starts_with(ext))
            && ((self.six.starts_with(head) && (full || head == self.six)) || hashed(head))
    }
}

impl Name {
    /// The name `long`, folded (`super::Part`).
    pub(crate) fn new(long: &[u8]) -> Self {
        let bare = long
            .iter()
            .position(|b| *b != b'.')
            .and_then(|at| long.get(at..))
            .unwrap_or_default();
        let (base, ext) = match bare.iter().rposition(|b| *b == b'.') {
            Some(at) => (bare.get(..at).unwrap_or(bare), bare.get(at + 1..)),
            None => (bare, None),
        };
        let ext = ext.unwrap_or_default();
        let cleaned = |bytes: &[u8]| -> Vec<u8> {
            bytes
                .iter()
                .filter(|b| !matches!(b, b'.' | b' '))
                .map(|b| if b"+,;=[]".contains(b) { b'_' } else { *b })
                .collect()
        };
        let mut stems = vec![Stem::new(base, ext)];
        let ntfs = Stem::new(&cleaned(base), &cleaned(ext));
        if !stems.contains(&ntfs) {
            stems.push(ntfs);
        }
        Self {
            long: long.to_vec(),
            stems,
        }
    }

    /// The part `raw` as it is, with no short name: a part that folds to nothing.
    pub(crate) fn exact(raw: &[u8]) -> Self {
        Self {
            long: raw.to_vec(),
            stems: Vec::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.long.len()
    }

    /// Whether the folded part `part` is this name or could be a short name of it.
    pub(crate) fn matches(&self, part: &[u8]) -> bool {
        part == self.long || self.stems.iter().any(|stem| stem.short(part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_that_could_be_a_short_name_of_the_name_matches_it() {
        let rows: [(&str, &[&str], &[&str]); 8] = [
            (
                ".gitattributes",
                &[
                    ".gitattributes",
                    "gitatt~1",
                    "gitatt~4",
                    "gitatt~9",
                    "gi7d29~1",
                    "gi7d2~12",
                    "gi7eba~1",
                    "gi0000~1",
                    "gitat~12",
                    "g~123456",
                    "~1234567",
                ],
                &[
                    "gitatt~1x",
                    "gitatt~0",
                    "gi7d29~12",
                    "xi7d29~1",
                    "gi7d29~123",
                    "gitattr~1",
                    "gitatt~1.x",
                    "gitatt1",
                    "gi7d2g~1",
                    // Shorter than eight characters, from a stem that is not.
                    "~1",
                    "g~1",
                    "gitat~1",
                    "gi7d~1",
                ],
            ),
            (
                ".lfsconfig",
                &["lfscon~1", "lf0a3f~1"],
                &["lfz~1", "lfsconf~1"],
            ),
            (
                ".husky",
                &["husky~1", "hu1234~1", "husk~123"],
                &["huskyx~1", "husky1"],
            ),
            (".githooks", &["githoo~1", "gi4b2f~2"], &["githook~1"]),
            ("scripts", &["script~1", "sc12ab~3"], &["scripts~1"]),
            (
                "fmt.sh",
                &["fmt~1.sh", "fmt~1", "fmt~1.s", "fm9e0f~1.sh"],
                &["fmt~1.shx", "fmt~1.c"],
            ),
            (
                "a b+c.d.json",
                &["ab_cd~1.jso", "ab_cd~1"],
                &["ab+cd~1", "a~1.json", "a~1.jso", "a b+c~1"],
            ),
            // A stem of one letter leaves room for five hex digits, which git never writes.
            ("a", &["a~1", "a1b2c~1"], &["a1b2c3~1"]),
        ];
        for (long, alike, other) in rows {
            let name = Name::new(long.as_bytes());
            for part in alike {
                assert!(name.matches(part.as_bytes()), "{part} for {long}");
            }
            for part in other {
                assert!(!name.matches(part.as_bytes()), "{part} for {long}");
            }
        }
    }
}
