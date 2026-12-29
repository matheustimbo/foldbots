#!/usr/bin/env python3
"""Shows what went wrong in the log of a tool of Apple's, for a log that everybody reads.
Usage: testflight-hide.py <log> <file with what to hide, one to a line>

Only the lines that speak of an error, and in them no id, name, address or path that tells whose the account is."""
import pathlib
import re
import sys
import unicodedata


def read(path):
    # A Mac may write an accent as a letter of its own.
    return unicodedata.normalize("NFC", path.read_text(errors="replace"))


text = read(pathlib.Path(sys.argv[1]))
known = pathlib.Path(sys.argv[2])
for one in read(known).splitlines() if known.is_file() else ():
    if one:
        text = re.sub(re.escape(one), "[hidden]", text, flags=re.I)
for pattern in (
    r"(?:(?:Apple|iPhone|iOS) (?:Distribution|Development|Developer)|3rd Party Mac Developer (?:Application|Installer))(?:: [^\"\n(]*)(?:\([^)\n]*\))?",  # a certificate
    r"[\w.+-]+@[\w-]+\.[\w.]+",
    r"[0-9a-fA-F]{8}-(?:[0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}",
    r"\b[0-9a-fA-F]{40}\b",
    r"\b(?=[A-Z0-9]*[0-9])[A-Z0-9]{10}\b",  # a team or a key
    r"eyJ[\w.-]+",  # a token
):
    text = re.sub(pattern, "[hidden]", text)
said = [line.strip()[:400] for line in text.splitlines() if re.search(r"error|fail|invalid|denied|ITMS|not found|unable|expired", line, re.I)]
print("\n".join(dict.fromkeys(said[-40:])) or "(it said nothing of an error)")
