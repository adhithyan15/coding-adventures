"""templates.py -- the *structure* of the template tier: which slot means which fact.

This file used to hold the phrase bank (70 Naranjo phrasings and a few hundred names written by
a Claude worker).  Under the repo owner's rule of 2026-12-16 -- every natural-language sentence
or phrase in a training set comes from licensed real text, an open-weights model whose licence
permits training on its outputs, or the owner; **Claude-written prose may not become training
text** -- all language now lives in ``data/phrasebank/`` (mined by ``phrasebank/mine.py`` from
PHEE, the CC BY real tier, Europe PMC case reports and MultiCaRe).  What remains here is code:

* ``SLOT_FACT`` maps a slot type found in a mined pattern to the fact it labels;
* ``GLUE`` lists, exhaustively, every character the generators may add that is not mined
  (``GLUE_SEPARATORS``: the subset that may stand between units).

``GLUE`` is the grey area the owner asked to have listed.  It contains no words: a single space
between sentences, a newline between a heading and its body or between sections, and the
sentence-final full stop (the mined sentence's own, split into its own piece so that noise can drop
it; the generator never adds one).  ``verify_dataset.py`` fails a record that contains any other
unattributed byte.
"""

from __future__ import annotations

# slot type -> (predicate, value, attrs).  ``LINK`` is the retained link trigger of a mined
# sentence ("induced", "associated with"); its args are filled by the renderer.
SLOT_FACT: dict[str, tuple[str, str | None, dict | None]] = {
    "DRUG": ("drug_mention", "suspect", None),
    "CDRUG": ("drug_mention", "concomitant", None),
    "AE": ("ae_mention", None, None),
    "LINK": ("drug_ae_link", None, None),
    "AGE": ("subject_age", None, None),
    "SEX": ("subject_sex", None, None),
    "DIS": ("subject_disorder", None, {"role": "subject"}),
    "IND": ("subject_disorder", None, {"role": "indication"}),
    "DOSE": ("dose", None, {"aspect": "amount"}),
    "FREQ": ("dose", None, {"aspect": "frequency"}),
    "ROUTE": ("route", None, None),
    "DUR": ("duration", None, None),
    "ONSET": ("time_to_onset", None, None),
}

#: every string the generators may emit that is not copied from a mined bank entry
GLUE: dict[str, str] = {
    "sentence_separator": " ",
    "section_separator": "\n",
    "heading_separator": "\n",
    "terminal_full_stop": ".",
}
GLUE_STRINGS = frozenset(GLUE.values())
#: the glue that may stand *between* units (``provenance.glue``).  The full stop above is never free-standing:
#: it is the unit's own mined final full stop, split into its own piece so that noise can drop it.
GLUE_SEPARATORS = frozenset({GLUE["sentence_separator"], GLUE["section_separator"], GLUE["heading_separator"]})
