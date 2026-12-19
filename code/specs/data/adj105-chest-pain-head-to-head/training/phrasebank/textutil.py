"""textutil.py -- sentence segmentation and offset arithmetic for the phrase-bank miner.

Plain string handling, no model, no network.  ``mine.py`` uses it to cut real case-report
text into sentences with exact spans; ``render.py`` uses ``char_to_byte_offsets`` to turn the
character ranges of assembled pieces into the UTF-8 byte ranges every label is stored as.

(Adapted from ADJ106's ``phrasebank/textutil.py``; the abbreviation list there is code, not
training text: it only decides where a sentence ends.)
"""

from __future__ import annotations

import re

#: words after which a full stop does not end a sentence ("Dr. Smith", "e.g. rash", "vs. placebo")
ABBREVIATIONS = {"dr", "mr", "mrs", "ms", "prof", "vs", "fig", "figs", "no", "nos", "approx", "ca", "e.g", "i.e", "st", "al",
                 "etc", "cf", "ref", "refs", "inc", "ltd", "jr", "sr", "mt", "min", "max"}
# bounded quantifiers only: every repetition below has a fixed upper limit
_BOUNDARY = re.compile(r"""(?<=[.!?])["')\]]{0,3}\s{1,10}(?=["'(\[]?[A-Z0-9])""")
_TAIL_WORD = re.compile(r"([A-Za-z][A-Za-z.]{0,20})\.$")


def split_sentences(text: str) -> list[tuple[int, int]]:
    """Half-open *character* spans of the sentences of one line of text.

    A boundary is whitespace that follows ``.``, ``!`` or ``?`` and precedes a capital letter,
    digit or opening bracket, unless the word before the full stop is a known abbreviation or a
    single letter (an initial).  Spans never include the separating whitespace.
    """
    spans: list[tuple[int, int]] = []
    start = 0
    for m in _BOUNDARY.finditer(text):
        before = text[start:m.start()].rstrip("\"')]")
        tail = _TAIL_WORD.search(before[-24:])
        word = tail.group(1).lower().replace(".", "") if tail else ""
        if before.endswith(".") and (word in ABBREVIATIONS or len(word) == 1):
            continue
        end = m.start()
        while end < m.end() and text[end] in "\"')]":
            end += 1
        spans.append((start, end))
        start = m.end()
    if text[start:].strip():
        spans.append((start, len(text.rstrip())))
    return [(a, b) for a, b in spans if text[a:b].strip()]


def char_to_byte_offsets(text: str, spans: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """Convert half-open *character* offsets to half-open UTF-8 *byte* offsets.

    One pass builds a char-index -> byte-index table, so the cost is linear in the text plus the
    number of spans.  Offsets outside ``0..len(text)`` or reversed raise ``ValueError``.
    """
    table = [0] * (len(text) + 1)
    pos = 0
    for i, ch in enumerate(text):
        table[i] = pos
        pos += len(ch.encode("utf-8"))
    table[len(text)] = pos
    out = []
    for s, e in spans:
        if type(s) is not int or type(e) is not int or not (0 <= s <= e <= len(text)):
            raise ValueError(f"bad character span {(s, e)!r}")
        out.append((table[s], table[e]))
    return out


def a_an(next_word: str) -> str:
    """The English indefinite article for ``next_word`` (by first letter or digit sound).

    Mechanical agreement only: the article itself is the mined one, only its form changes.
    Digits are read the way ages are spoken ("an 8-", "an 11-", "an 18-", "an 80-year-old").
    """
    w = next_word.lower()
    if w[:1].isdigit():
        num = re.match(r"\d{1,3}", w).group(0)
        return "an" if num.startswith("8") or num in ("11", "18") else "a"
    return "an" if w[:1] in "aeiou" else "a"
