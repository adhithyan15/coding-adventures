"""templates.py -- the *structure* of the template tier: the glue list, nothing else.

This file used to hold the phase-1 phrase tables (158 affirmative and 73 negated phrasings,
unmapped, pending and filler sentences, all written by a Claude worker).  Under the repo owner's
rule of 2026-12-16 -- every natural-language sentence or phrase in a training set comes from
licensed real text, a permissive open-weights model run locally, or the owner; **Claude-written
prose may not become training text** -- all language now lives in ``data/phrasebank/`` (mined by
``phrasebank/mine.py`` from the CC BY / CC BY-SA training pool).  The retired tables survive only
as a test fixture (``test_fixtures/retired_phase1_phrasings.json``) that the tests use to prove
none of them comes back.

``GLUE`` lists, exhaustively, every string the generator may emit that is not copied from a mined
bank entry.  It contains no words: a space between sentences, a newline between lines, between
sections, and after a heading.  The full stop is listed because the owner allows it, but the
generator never needs it: mined sentences keep their own.  ``test_phrasebank.py`` fails if a
record contains any other unattributed byte.
"""

from __future__ import annotations

#: every string the generator may emit that is not copied from a mined bank entry
GLUE: dict[str, str] = {
    "sentence_separator": " ",
    "line_separator": "\n",
    "section_separator": "\n",
    "heading_separator": "\n",
    "terminal_full_stop": ".",
}
GLUE_STRINGS = frozenset(GLUE.values())
