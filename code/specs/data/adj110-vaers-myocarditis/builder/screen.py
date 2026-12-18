"""screen.py -- the seed screen v1 (README 4.1): which mRNA reports enter ADJ110.

A report enters when its narrative (``SYMPTOM_TEXT``) mentions myocarditis or
pericarditis, or mentions chest pain together with a troponin or a cardiac test:

    hits                                passes?
    ----------------------------------  -------
    {myo}                               yes
    {peri}                              yes
    {chest, trop}                       yes
    {chest, test}                       yes
    {chest}                             no      (chest pain alone is far too common)
    {trop, test}                        no      (no symptom and no diagnosis)

These are the feasibility patterns of README 3, fixed here before any split exists so the
population cannot be tuned on test. They err towards inclusion: a mention of an ECG
counts, not only an abnormal one, and the rulebook decides the case. The lexicons the
extractor learns from are mined later, on train only.

The vaccine side of the screen is a COVID-19 mRNA record in the vaccine CSV:
``VAX_TYPE == "COVID19"`` and ``VAX_MANU`` Pfizer-BioNTech or Moderna (written exactly as
VAERS writes them).
"""

from __future__ import annotations

import re

PATTERNS = {
    "myo": re.compile(r"\b(myo|peri ?myo|myoperi)carditis\b|\bmyopericarditis\b|\bperimyocarditis\b", re.I),
    "peri": re.compile(r"\bpericarditis\b", re.I),
    "trop": re.compile(r"\btroponin|\btrop\b|\btnt\b|\btni\b", re.I),
    "chest": re.compile(r"chest (pain|pressure|discomfort|tightness)", re.I),
    "test": re.compile(r"\b(ecg|ekg|echo|echocardiogram|mri|cmr)\b", re.I),
}
MRNA_MANUFACTURERS = {"PFIZER\\BIONTECH": "pfizer", "MODERNA": "moderna"}
MAX_TEXT = 65_536            # a VAERS free-text field is at most 32,000 characters


def hits(text: str) -> frozenset[str]:
    """The seed patterns that match ``text``. Text over MAX_TEXT is refused, not cut,
    because a longer field is not the pinned data."""
    if len(text) > MAX_TEXT:
        raise ValueError("free-text field longer than any VAERS field")
    return frozenset(k for k, rx in PATTERNS.items() if rx.search(text))


def passes(h: frozenset[str]) -> bool:
    return "myo" in h or "peri" in h or ("chest" in h and ("trop" in h or "test" in h))


def mrna_manufacturer(vax_type: str, vax_manu: str) -> str | None:
    if (vax_type or "").strip() != "COVID19":
        return None
    return MRNA_MANUFACTURERS.get((vax_manu or "").strip())
