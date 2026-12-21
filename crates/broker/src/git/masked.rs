// Written by crates/gitferry/src/fold/table.py from the Unicode Character Database 16.0.0 (Python 3.14.10). Do not edit.

/// The code points shown as `?`, as ranges in order: general categories Cc, Cf, Zl, Zp,
/// Zs but for U+0020, and every Default_Ignorable_Code_Point. 4289 code points.
#[rustfmt::skip]
pub(super) const MASKED: &[(char, char)] = &[
    ('\u{0}', '\u{1f}'), ('\u{7f}', '\u{a0}'), ('\u{ad}', '\u{ad}'), ('\u{34f}', '\u{34f}'),
    ('\u{600}', '\u{605}'), ('\u{61c}', '\u{61c}'), ('\u{6dd}', '\u{6dd}'), ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'), ('\u{8e2}', '\u{8e2}'), ('\u{115f}', '\u{1160}'), ('\u{1680}', '\u{1680}'),
    ('\u{17b4}', '\u{17b5}'), ('\u{180b}', '\u{180f}'), ('\u{2000}', '\u{200f}'), ('\u{2028}', '\u{202f}'),
    ('\u{205f}', '\u{206f}'), ('\u{3000}', '\u{3000}'), ('\u{3164}', '\u{3164}'), ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'), ('\u{ffa0}', '\u{ffa0}'), ('\u{fff0}', '\u{fffb}'), ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'), ('\u{13430}', '\u{1343f}'), ('\u{1bca0}', '\u{1bca3}'), ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

#[cfg(test)]
pub(super) const MASKED_COUNT: u32 = 4289;

#[cfg(test)]
pub(super) const UNICODE_VERSION: &str = "16.0.0";
