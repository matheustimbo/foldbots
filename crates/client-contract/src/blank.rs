//! What counts as blank.

/// The characters that are blank, as ranges of code points, both ends included: the 25 that
/// Unicode 16.0 gives the property `White_Space`, and U+FEFF, which JavaScript trims too.
///
/// The list is the definition. A language's own `trim` is not: Rust's leaves U+FEFF, JavaScript's
/// leaves U+0085, and either may change with Unicode. Characters that show nothing but are not
/// space, such as U+200B, are not blank: the list stays one anyone can read.
pub const BLANK: [(u32, u32); 11] = [
    (0x0009, 0x000D),
    (0x0020, 0x0020),
    (0x0085, 0x0085),
    (0x00A0, 0x00A0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xFEFF, 0xFEFF),
];

/// Whether a text holds nothing but [`BLANK`] characters. The empty text is blank.
///
/// The service answers `invalid` to a message, a bot's name, or the owner's own words to a
/// question that must be answered, when it is blank. A client uses the same test before it lets
/// the owner send one. It is the service's check, not a decoder's: a decoder that refused a blank
/// text would close the connection where the service answers.
pub fn is_blank(text: &str) -> bool {
    text.chars().all(|c| {
        BLANK
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&u32::from(c)))
    })
}
