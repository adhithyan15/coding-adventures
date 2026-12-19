"""textutil.py -- sentence segmentation, shapes and casing for the phrase-bank miner.

Everything here is plain string handling, no model and no network.  The functions are used by
``mine.py`` (to cut real text into sentences with exact byte spans) and by ``bank.py`` (to
choose slot values whose *shape* matches the real value they replace).
"""

from __future__ import annotations

import re

from common import char_to_byte_offsets

#: words after which a full stop does not end a sentence ("Dr. Smith", "e.g. rash", "vs. placebo")
ABBREVIATIONS = {"dr", "mr", "mrs", "ms", "prof", "vs", "fig", "figs", "no", "nos", "approx", "ca", "e.g", "i.e", "st", "al",
                 "etc", "cf", "ref", "refs", "sp", "spp", "inc", "ltd", "jr", "sr", "mt"}
_BOUNDARY = re.compile(r"""(?<=[.!?])["')\]]*\s+(?=["'(\[]?[A-Z0-9])""")
_TAIL_WORD = re.compile(r"([A-Za-z][A-Za-z.]*)\.$")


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
        tail = _TAIL_WORD.search(before)
        word = tail.group(1).lower().replace(".", "") if tail else ""
        if before.endswith(".") and (word in ABBREVIATIONS or len(word) == 1):
            continue
        end = m.start()
        # a closing bracket/quote that belongs to the sentence stays inside it
        while end < m.end() and text[end] in "\"')]":
            end += 1
        spans.append((start, end))
        start = m.end()
    if text[start:].strip():
        spans.append((start, len(text.rstrip())))
    return [(a, b) for a, b in spans if text[a:b].strip()]


def byte_span(text: str, a: int, b: int, *, base: int = 0) -> tuple[int, int]:
    """UTF-8 byte span of ``text[a:b]`` (plus ``base`` bytes of preceding text)."""
    (bs, be), = char_to_byte_offsets(text, [(a, b)])
    return base + bs, base + be


def shape_of(value: str) -> str:
    """A value's *shape*: lower case, every run of digits becomes ``#``.

    ``"45-year-old"`` and ``"7-year-old"`` share a shape, so one can stand in for the other in a
    mined sentence without changing its grammar; ``"500 mg"`` and ``"45-year-old"`` do not.
    """
    return re.sub(r"\d+(?:[.,]\d+)?", "#", value.strip().lower())


_TOKEN = re.compile(r"[A-Za-z][A-Za-z0-9'-]*")


def normalise_casing(value: str, *, sentence_initial: bool = False, keep_caps: frozenset[str]) -> str:
    """Normalised casing for a mined entity string.

    A word written ``Capitalised`` (first letter upper, the rest lower) is lowered unless it is a
    proper name, i.e. in ``keep_caps`` (words that are capitalised in PHEE labelled spans *and are
    never written lower-case anywhere in PHEE*, such as ``Stevens-Johnson``).  Acronyms
    (``NSAID``), mixed-case words and hyphenated names are left exactly as the authors wrote them.
    ``sentence_initial`` is accepted for call-site clarity; the rule does not depend on it.
    """
    value = re.sub(r"\s+", " ", value.strip())

    def fix(m: re.Match) -> str:
        w = m.group(0)
        if len(w) > 1 and w[0].isupper() and w[1:].islower() and w not in keep_caps:
            return w.lower()
        return w

    return _TOKEN.sub(fix, value)


def a_an(next_word: str) -> str:
    """The English indefinite article for ``next_word`` (by first letter; ``u``/``h`` exceptions
    are not attempted: a mined word list is not a pronunciation dictionary)."""
    return "an" if next_word[:1].lower() in "aeiou" else "a"
