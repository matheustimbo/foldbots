#!/usr/bin/env python3
"""Shows what went wrong in the log of a tool of Apple's, for a log that everybody reads.
Usage: testflight-hide.py <log> <file with what to hide, one to a line>

Only the lines that speak of an error, and in them no id, name, address or path that tells whose the account is. A tool
may write a name in many ways: every known one is read first, and a line that cannot be read is left out."""
import html
import pathlib
import re
import sys
import unicodedata

LEFT_OUT = "(a line about an error was left out, for it cannot be read whole)"


def character(number):
    """The bytes of a character. Those of half a character are no text, and so its line is left out."""
    return chr(number).encode("utf-8", "surrogatepass") if number < 0x110000 else b"\xff"


ESCAPES = (
    (rb"\\+[uU]\{([0-9a-fA-F]{1,8})\}", lambda m: character(int(m[1], 16))),  # Swift
    (rb"\\+[uU](?:0000)?([0-9a-fA-F]{4})", lambda m: character(int(m[1], 16))),  # JSON, a dictionary of macOS
    (rb"\\+x([0-9a-fA-F]{2})", lambda m: bytes([int(m[1], 16)])),
    (rb"\\+([0-3][0-7]{2})", lambda m: bytes([int(m[1], 8)])),
    (rb"%([0-9a-fA-F]{2})", lambda m: bytes([int(m[1], 16)])),  # a URL
    (rb"&#?\w+;", lambda m: html.unescape(m[0].decode("ascii", "replace")).encode("utf-8", "surrogatepass")),  # XML
)


def read(line):
    """A line of bytes as text, or None."""
    for _ in range(6):  # one way may be inside another
        before = line
        for pattern, to in ESCAPES:
            line = re.sub(pattern, to, line)
        if line == before:
            break
    else:
        return None
    try:
        text = line.decode()
    except UnicodeDecodeError:
        return None
    if re.search(r"\\+M[-^]", text):  # as `vis` writes a byte
        return None
    # A line break that was written out would begin a line of its own, which GitHub may take for an order.
    return unicodedata.normalize("NFC", re.sub(r"[\x00-\x1f\x7f\x85\u2028\u2029]", " ", text))


def loose(name):
    """A name, also with something else in place of a letter that is not ASCII, and of a space."""
    parts = re.findall(r"[^\x00-\x7f]+|\s+|[!-~]+", unicodedata.normalize("NFC", name))
    return "".join(r".{1,24}?" if part[0] > "\x7f" else r"[\s+_]+" if part.isspace() else re.escape(part) for part in parts)


known = pathlib.Path(sys.argv[2])
names = known.read_bytes().decode("utf-8", "replace").splitlines() if known.is_file() else []
patterns = [re.compile(loose(one), re.I) for one in names if one.strip()] + [re.compile(one) for one in (
    r"(?:(?:Apple|iPhone|iOS) (?:Distribution|Development|Developer)|3rd Party Mac Developer (?:Application|Installer))(?:: [^\"\n(]*)(?:\([^)\n]*\))?",  # a certificate
    r"[\w.+-]+@[\w-]+\.[\w.]+",
    r"[0-9a-fA-F]{8}-(?:[0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}",
    r"\b[0-9a-fA-F]{40}\b",
    r"\b(?=[A-Z0-9]*[0-9])[A-Z0-9]{10}\b",  # a team or a key
    r"eyJ[\w.-]+",  # a token
)]
said = []
for line in re.split(rb"[\r\n]+", pathlib.Path(sys.argv[1]).read_bytes()):
    text = read(line)
    # Asked of both: what was written in another way may be the word itself.
    if not re.search(r"error|fail|invalid|denied|ITMS|not found|unable|expired", f"{line.decode('ascii', 'replace')} {text}", re.I):
        continue
    for pattern in patterns if text is not None else ():
        text = pattern.sub("[hidden]", text)
    said.append(LEFT_OUT if text is None else text.strip()[:400])
sys.stdout.reconfigure(encoding="utf-8")
print("\n".join(dict.fromkeys(said[-40:])) or "(it said nothing of an error)")
