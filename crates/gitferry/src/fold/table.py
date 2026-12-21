#!/usr/bin/env python3
"""Writes table.rs beside this file: each non-ASCII code point that Unicode's own mappings turn
into ASCII, and the ASCII it becomes. Writes crates/broker/src/git/masked.rs from the same
Unicode version: the code points the broker shows as `?` in what reaches the owner's log.

A code point c becomes the first of these that is all ASCII and not empty, each repeated until
it no longer changes: full case folding, then NFKD, then dropping every combining mark (general
category M), applied to c, to c's full uppercase, and to c's full lowercase. The uppercase is
there for U+0131 (dotless i), which case folding leaves as it is and an uppercasing filesystem
reads as I. A code point with none is not listed: the report drops it.

The masked code points are general categories Cc, Cf, Zl and Zp, Zs but for U+0020, and every
Default_Ignorable_Code_Point. That property is Other_Default_Ignorable_Code_Point, Cf and
Variation_Selector less a few Cf code points (DerivedCoreProperties.txt), so with all of Cf it is
Cf and those two lists. `unicodedata` carries neither list: they are copied below from
PropList.txt of the same version, which is why this refuses any other.

The mappings are those of the Unicode Character Database that Python's `unicodedata` embeds; the
version is written into each table. Run: python3 -I table.py
"""

import pathlib
import sys
import unicodedata as ucd

VERSION = "16.0.0"

# PropList.txt 16.0.0, Other_Default_Ignorable_Code_Point (3776 code points).
OTHER_DEFAULT_IGNORABLE = [
    (0x034F, 0x034F), (0x115F, 0x1160), (0x17B4, 0x17B5), (0x2065, 0x2065), (0x3164, 0x3164),
    (0xFFA0, 0xFFA0), (0xFFF0, 0xFFF8), (0xE0000, 0xE0000), (0xE0002, 0xE001F),
    (0xE0080, 0xE00FF), (0xE01F0, 0xE0FFF),
]
# PropList.txt 16.0.0, Variation_Selector (260 code points).
VARIATION_SELECTOR = [(0x180B, 0x180D), (0x180F, 0x180F), (0xFE00, 0xFE0F), (0xE0100, 0xE01EF)]


def strip_marks(text):
    return "".join(c for c in text if not ucd.category(c).startswith("M"))


def fold(text):
    for _ in range(16):
        folded = strip_marks(ucd.normalize("NFKD", text.casefold()))
        if folded == text:
            return text
        text = folded
    raise SystemExit(f"no fixed point for {text!r}")


def ascii_of(c):
    found = [f for f in (fold(c), fold(c.upper()), fold(c.lower())) if f.isascii() and f]
    if len(set(found)) > 1:
        raise SystemExit(f"U+{ord(c):04X} becomes more than one ASCII text: {found}")
    return found[0] if found else None


def rust(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def count(ranges):
    return sum(b - a + 1 for a, b in ranges)


def masked():
    listed = set()
    for a, b in OTHER_DEFAULT_IGNORABLE + VARIATION_SELECTOR:
        listed.update(range(a, b + 1))
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        category = ucd.category(chr(cp))
        if category in ("Cc", "Cf", "Zl", "Zp") or (category == "Zs" and cp != 0x20):
            listed.add(cp)
    ranges = []
    for cp in sorted(listed):
        if ranges and ranges[-1][1] == cp - 1:
            ranges[-1][1] = cp
        else:
            ranges.append([cp, cp])
    return ranges


def write_masked():
    ranges = masked()
    rows = [f"('\\u{{{a:x}}}', '\\u{{{b:x}}}')" for a, b in ranges]
    lines = [", ".join(rows[i : i + 4]) + "," for i in range(0, len(rows), 4)]
    out = pathlib.Path(__file__).parents[3] / "broker" / "src" / "git" / "masked.rs"
    out.write_text(
        "// Written by crates/gitferry/src/fold/table.py from the Unicode Character Database "
        f"{ucd.unidata_version} (Python {sys.version.split()[0]}). Do not edit.\n\n"
        "/// The code points shown as `?`, as ranges in order: general categories Cc, Cf, Zl, Zp,\n"
        "/// Zs but for U+0020, and every Default_Ignorable_Code_Point. "
        f"{count(ranges)} code points.\n"
        "#[rustfmt::skip]\n"
        "pub(super) const MASKED: &[(char, char)] = &[\n"
        + "".join(f"    {line}\n" for line in lines)
        + "];\n"
        f"\n#[cfg(test)]\npub(super) const MASKED_COUNT: u32 = {count(ranges)};\n"
        f"\n#[cfg(test)]\npub(super) const UNICODE_VERSION: &str = \"{ucd.unidata_version}\";\n"
    )


def main():
    if ucd.unidata_version != VERSION:
        raise SystemExit(
            f"this Python's Unicode is {ucd.unidata_version}; the tables and the lists copied "
            f"here are {VERSION}: run a Python that embeds {VERSION} (3.14 does)"
        )
    if count(OTHER_DEFAULT_IGNORABLE) != 3776 or count(VARIATION_SELECTOR) != 260:
        raise SystemExit("the lists copied from PropList.txt do not add up to its totals")
    write_masked()
    rows = []
    for cp in range(0x80, 0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        text = ascii_of(chr(cp))
        if text is not None:
            rows.append(f"('\\u{{{cp:x}}}', {rust(text)})")
    lines = [", ".join(rows[i : i + 6]) + "," for i in range(0, len(rows), 6)]
    out = pathlib.Path(__file__).with_name("table.rs")
    out.write_text(
        "// Written by table.py from the Unicode Character Database "
        f"{ucd.unidata_version} (Python {sys.version.split()[0]}). Do not edit.\n\n"
        "/// Each non-ASCII code point Unicode's mappings turn into ASCII, and that ASCII, in order\n"
        f"/// of code point: {len(rows)} of them. See table.py beside this file.\n"
        "#[rustfmt::skip]\n"
        "pub(super) const ASCII_OF: &[(char, &str)] = &[\n"
        + "".join(f"    {line}\n" for line in lines)
        + "];\n"
        f"\n#[cfg(test)]\npub(super) const UNICODE_VERSION: &str = \"{ucd.unidata_version}\";\n"
    )


main()
