#!/usr/bin/env python3
"""Writes table.rs beside this file: each non-ASCII code point that Unicode's own mappings turn
into ASCII, and the ASCII it becomes.

A code point c becomes the first of these that is all ASCII and not empty, each repeated until
it no longer changes: full case folding, then NFKD, then dropping every combining mark (general
category M), applied to c, to c's full uppercase, and to c's full lowercase. The uppercase is
there for U+0131 (dotless i), which case folding leaves as it is and an uppercasing filesystem
reads as I. A code point with none is not listed: the report drops it.

The mappings are those of the Unicode Character Database that Python's `unicodedata` embeds; the
version is written into the table. Run: python3 -I table.py
"""

import pathlib
import sys
import unicodedata as ucd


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


def main():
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
