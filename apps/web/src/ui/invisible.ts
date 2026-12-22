// Written by scripts/invisible.mjs from crates/broker/src/git/masked.rs, Unicode Character
// Database 16.0.0. Do not edit.

/**
 * The characters a reader may not see, as the inside of a regular expression's class: general
 * categories Cc, Cf, Zl, Zp, Zs but for U+0020, every Default_Ignorable_Code_Point, and
 * U+2800, U+13441, U+13442, U+16FE4, U+1D159, which are drawn blank. 4294 code points.
 */
export const INVISIBLE =
  "\\u{0}-\\u{1F}\\u{7F}-\\u{A0}\\u{AD}\\u{34F}\\u{600}-\\u{605}" +
  "\\u{61C}\\u{6DD}\\u{70F}\\u{890}-\\u{891}\\u{8E2}" +
  "\\u{115F}-\\u{1160}\\u{1680}\\u{17B4}-\\u{17B5}\\u{180B}-\\u{180F}\\u{2000}-\\u{200F}" +
  "\\u{2028}-\\u{202F}\\u{205F}-\\u{206F}\\u{2800}\\u{3000}\\u{3164}" +
  "\\u{FE00}-\\u{FE0F}\\u{FEFF}\\u{FFA0}\\u{FFF0}-\\u{FFFB}\\u{110BD}" +
  "\\u{110CD}\\u{13430}-\\u{1343F}\\u{13441}-\\u{13442}\\u{16FE4}\\u{1BCA0}-\\u{1BCA3}" +
  "\\u{1D159}\\u{1D173}-\\u{1D17A}\\u{E0000}-\\u{E0FFF}";
