//! When two names are the same name.

use icu_normalizer::DecomposingNormalizerBorrowed;

/// The accents that Unicode takes apart from a Latin, Greek, or Cyrillic letter. The marks of other
/// scripts are vowels and tones, and tell one name from another.
const ACCENTS: std::ops::RangeInclusive<char> = '\u{300}'..='\u{36F}';

/// What a name is compared by. Capitals, accents, and extra spaces make no other name.
pub(crate) fn key(name: &str) -> String {
    let apart = |text: &str| {
        DecomposingNormalizerBorrowed::new_nfd()
            .normalize(text)
            .into_owned()
    };
    // Once more after the small letters: that of `İ` brings an accent of its own.
    let small = apart(&apart(name).to_lowercase());
    let bare: String = small.chars().filter(|c| !ACCENTS.contains(c)).collect();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn capitals_accents_and_extra_spaces_make_no_other_name() {
        for (one, other) in [
            ("Pipa", "PIPA"),
            ("José", "jose"),
            ("José", "Jose\u{301}"),
            ("  Bia   Luz ", "bia luz"),
            ("Bia\u{a0}Luz", "Bia Luz"),
            ("ÇÃO", "cao"),
            ("İnci", "inci"),
        ] {
            assert_eq!(key(one), key(other), "{one} and {other}");
        }
        for (one, other) in [("Pipa", "Pipo"), ("Bia Luz", "BiaLuz"), ("कु", "कू")] {
            assert_ne!(key(one), key(other), "{one} and {other}");
        }
    }
}
