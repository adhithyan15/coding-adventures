"""lexicon.py -- surface patterns for the outcome kinds (README 5.1, 6.2).

This file holds code written by Claude, not training text: each kind is one regular
expression over narrative text. The patterns are checked on the TRAIN split only. Their
precision is audited on a seeded sample of train matches before any dev number is read
(README 10, phase 1).

Kinds, and what a match means
-----------------------------
================== =====================================================================
kind               a mention of ...
================== =====================================================================
death              someone dying ("died", "passed away", "death", "deceased", "fatal")
life_threatening   an outcome called life-threatening ("life threatening", "near death")
hospitalised       an inpatient admission ("admitted", "hospitalized", "inpatient")
hospital_prolonged a hospital stay made longer ("prolonged hospitalization", "extended stay")
disability         lasting incapacity ("disabled", "disability", "permanent ...").  A bare
                   "paralyzed" is NOT a disability mention: on train it was mostly transient
                   ("arm felt paralyzed", Bell's palsy, "paralysis for 2.5 hours")
congenital_anomaly a birth defect ("birth defect", "congenital", "malformation")
er_visit           an emergency visit ("ER", "ED", "emergency room/department")
observation        observation without admission ("kept for observation")
office_visit       a clinic or office visit ("doctor's office", "urgent care", "clinic")
================== =====================================================================

A match is only a *mention*. Whether it says the patient had that outcome after
vaccination is decided by the cue rules (``cues.py``) and then the rulebook. Patterns are
deliberately broad: a mention the rules reject still appears in the derivation tree as a
rejected fact, which is what makes "not serious" defensible.

Known traps written into the patterns
-------------------------------------
* "expired" in VAERS is nearly always an expired *product* ("expired vaccine
  administered"), so it is not a death word.
* "ER"/"ED" are matched only as standalone capitalised tokens: "ED" inside "administered"
  or "ER" inside "after" must not count.
* "admitted" also means "conceded" ("she admitted she had a cold"). The pattern requires
  a place word nearby (hospital, ICU, ward, floor, unit) or the passive form "was/were
  admitted".
"""

from __future__ import annotations

import re

I = re.IGNORECASE  # noqa: E741  (a flag, not a variable name)

KINDS = ("death", "life_threatening", "hospitalised", "hospital_prolonged", "disability", "congenital_anomaly",
         "er_visit", "observation", "office_visit")
CRITERIA = ("death", "life_threatening", "hospitalised", "hospital_prolonged", "disability", "congenital_anomaly")

#: kind -> the README 3 flag it is checked against.
FLAG_OF = {"death": "died", "life_threatening": "l_threat", "hospitalised": "hospital",
           "hospital_prolonged": "x_stay", "disability": "disable", "congenital_anomaly": "birth_defect"}

PATTERNS: dict[str, re.Pattern] = {
    "death": re.compile(r"\b(?:died|dies|dying|death|deceased|passed\s+away|fatal(?:ity)?|demise|"
                        r"pronounced\s+dead|was\s+found\s+dead|found\s+unresponsive\s+and\s+dead)\b", I),
    "life_threatening": re.compile(r"\b(?:life[\s-]*threatening|near[\s-]+death|nearly\s+died|almost\s+died)\b", I),
    "hospitalised": re.compile(
        r"\b(?:hospitali[sz](?:ed|ation|ations)|inpatient|in-patient|"
        r"(?:was|were|been|being|got|is|be)\s+admitted|"
        r"admitted\s+(?:to|into|in|at)\s+(?:the\s+)?(?:hospital|icu|picu|nicu|ward|floor|unit|pediatric|"
        r"intensive|medical|general|[A-Z][a-z]+\s+(?:hospital|medical))|"
        r"admission\s+(?:to|into)\s+(?:the\s+)?(?:hospital|icu|picu|nicu|ward)|"
        r"admitted\s+(?:to|into|in|at|through|via)\s+(?:the\s+)?(?:er|ed|e\.r\.|emergency)|"
        r"hospital\s+admission|admitted\s+for)\b", I),
    "hospital_prolonged": re.compile(r"\b(?:prolong(?:ed|ation\s+of)\s+(?:the\s+)?hospitali[sz]ation|"
                                     r"(?:extended|prolonged|longer)\s+(?:hospital\s+)?stay)\b", I),
    "disability": re.compile(r"\b(?:disabled|disability|disabilities|incapacitat(?:ed|ion)|"
                             r"permanent(?:ly)?\s+(?:damage|disab\w*|injur\w*|loss|paraly\w*|impair\w*))\b", I),
    "congenital_anomaly": re.compile(r"\b(?:birth\s+defects?|congenital|malformations?)\b", I),
    "er_visit": re.compile(r"(?:\b(?:ER|ED|E\.R\.)\b|\bemergency\s+(?:room|department|dept|services|care)\b)"),
    "observation": re.compile(r"\b(?:kept|held|stayed|monitored|placed)\s+(?:\w+\s+){0,3}(?:for|under)\s+observation\b|"
                              r"\bobservation\s+(?:status|unit|overnight)\b", I),
    "office_visit": re.compile(r"\b(?:(?:doctor|physician|provider|pcp|pediatrician)'?s?\s+office|urgent\s+care|"
                               r"office\s+visit|clinic\s+visit|walk[\s-]in\s+clinic)\b", I),
}
# "ER" / "ED" must stay case-sensitive (see the module notes); the long forms are matched
# case-insensitively by a second pattern.
_ER_LONG = re.compile(r"\bemergency\s+(?:room|department|dept|services|care)\b", I)


def mentions(text: str) -> list[tuple[str, int, int]]:
    """Every (kind, char_start, char_end) match in ``text``, in text order. Overlapping
    matches of different kinds are all kept: "prolonged hospitalization" is both a
    prolonged stay and a hospitalisation."""
    out = []
    for kind, rx in PATTERNS.items():
        if kind == "er_visit":
            spans = {m.span() for m in rx.finditer(text)} | {m.span() for m in _ER_LONG.finditer(text)}
            out.extend((kind, a, b) for a, b in spans)
        else:
            out.extend((kind, m.start(), m.end()) for m in rx.finditer(text))
    return sorted(out, key=lambda t: (t[1], t[2], t[0]))
