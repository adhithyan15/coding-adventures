"""extract.py -- arm A0's facts: lexicon mentions + cue attributes (README 5.1, 7).

A fact is a dict::

    {"kind": "hospitalised", "polarity": "affirmed", "subject": "patient",
     "timing": "unknown", "setting": "none", "span": [byte_start, byte_end],
     "cues": {"polarity": "not", ...}}

Spans are BYTE offsets into the UTF-8 narrative, as in ADJ107, so a reviewer can check a
span with nothing but the bytes: ``narrative.encode()[s:e]``.

The narrative cut (README 7)
---------------------------
Every arm reads the same first 2,000 bytes (ADJ107 6.2a). The LLM arms cannot read more
at the same cost, and comparing arms on different text would not be a comparison.
``shown`` returns the cut on a character boundary.
"""

from __future__ import annotations

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import cues as C  # noqa: E402
import lexicon as LX  # noqa: E402

MAX_BYTES = 2000


def shown(text: str, limit: int = MAX_BYTES) -> str:
    """The longest prefix of ``text`` of at most ``limit`` UTF-8 bytes, cut on a character
    boundary (a continuation byte has the bit pattern 10xxxxxx; step back over them)."""
    raw = text.encode("utf-8")
    if len(raw) <= limit:
        return text
    cut = limit
    while cut > 0 and (raw[cut] & 0xC0) == 0x80:
        cut -= 1
    return raw[:cut].decode("utf-8")


def byte_span(text: str, a: int, b: int) -> list[int]:
    s = len(text[:a].encode("utf-8"))
    return [s, s + len(text[a:b].encode("utf-8"))]


def facts(text: str, vax_year: int | None) -> list[dict]:
    """All facts in the shown narrative, in text order."""
    t = shown(text)
    out = []
    for kind, a, b in LX.mentions(t):
        f = {"kind": kind, "span": byte_span(t, a, b)}
        f.update(C.attributes(t, a, b, kind, vax_year))
        out.append(f)
    return out


def keyword_kinds(text: str) -> set[str]:
    """Arm K: the criterion kinds with any mention at all, no attributes (README 7)."""
    return {k for k, _, _ in LX.mentions(shown(text)) if k in LX.CRITERIA}
