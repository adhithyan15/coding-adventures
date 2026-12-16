"""pairs.py -- the drug / adverse-event pairs and detail values for ``make_specs.py``, read from the mined phrase bank.

This file used to hold 173 pairs, indications, doses, latency classes, alternative causes and
occupations written by a Claude worker.  Under the repo owner's rule (2026-12-16) -- no Claude-written
phrase or name banks -- every string here is now **mined**: drug/event pairs from PHEE's drug->AE links
and CC BY case-report titles (``phrasebank/mine.py``), and indication / dose / route / frequency /
duration / onset / alternative-cause strings from PHEE's human-labelled spans.  ``make_specs.py`` only
selects among them.

A mined onset and duration are independent draws, so ``draw_details`` re-draws until the duration is not
shorter than the onset (both parsed to days; strings that do not parse are accepted as they are).
"""

from __future__ import annotations

import random
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from phrasebank.bank import Bank  # noqa: E402

_BANK = Bank.load()
PAIRS: list[dict] = sorted(_BANK.pairs, key=lambda p: p["id"])
CONCOMITANT: list[str] = sorted({p["drug"] for p in PAIRS})

def _no_scale_words(v: str) -> bool:
    """A mined value that itself contains a causality-scale word ("probable respiratory infection") would leak it into the renderer view."""
    from ls_checks import leakage

    return not leakage(v)


_SLOTS = {s: sorted({r["value"] for r in _BANK.values.get(s, []) if _no_scale_words(r["value"])}) for s in ("IND", "DOSE", "FREQ", "ROUTE", "ONSET", "DUR", "DIS")}
#: mined disorder names, used as "another plausible cause" strings
ALT_CAUSES: list[str] = _SLOTS["DIS"]

_UNIT_DAYS = {"hour": 1 / 24, "day": 1, "week": 7, "month": 30, "year": 365}


def to_days(text: str) -> float | None:
    m = re.search(r"(\d+(?:\.\d+)?)\s*[- ]?(hour|day|week|month|year)", text.lower())
    return float(m.group(1)) * _UNIT_DAYS[m.group(2)] if m else None


def draw_details(rng: random.Random, pair: dict) -> dict:
    """Indication, dose, route, frequency, onset and duration strings for one spec (all mined)."""
    out = {"indication": rng.choice(_SLOTS["IND"]), "dose": rng.choice(_SLOTS["DOSE"]), "route": rng.choice(_SLOTS["ROUTE"]),
           "frequency": rng.choice(_SLOTS["FREQ"])}
    for _ in range(60):
        onset, duration = rng.choice(_SLOTS["ONSET"]), rng.choice(_SLOTS["DUR"])
        a, b = to_days(onset), to_days(duration)
        if a is None or b is None or b >= a:
            break
    out["onset"], out["duration"] = onset, duration
    return out
