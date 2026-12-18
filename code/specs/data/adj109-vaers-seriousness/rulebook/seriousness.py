"""seriousness.py -- the Python reference rulebook (README 5.2, 5.3).

Facts in, a decision and its derivation out. No model, no I/O, no randomness: the same
facts give the same bytes of output on any machine.

The rules, as a reviewer reads them
-----------------------------------
A fact can meet criterion ``c`` only if it passes every gate, in this order. The first
gate it fails is recorded as the reason it was rejected::

    gate             rejects a fact when ...                          ablation flag
    ---------------  -----------------------------------------------  -------------
    non_criterion    its kind is er_visit, observation, office_visit  (none: always on)
    negation         polarity is "negated"                            "negation"
    uncertainty      polarity is "uncertain"                          "uncertainty"
    subject          subject is "other"                               "subject"
    timing           timing is "before_vaccination"                   "timing"
    setting          an admission is to the ER, or for observation    "setting"

Then::

    met       = {c : some fact of kind c passed every gate}
    serious   = met is not empty
    output    = "serious"                if met
                "insufficient_evidence"  if not met, but some criterion fact was
                                         rejected ONLY for uncertainty
                "not_serious"            otherwise

``off`` turns gates off for the ablation (README 7): a gate that is off lets the fact
through, as a keyword reader would.

Why ER and observation are rejected
-----------------------------------
The regulatory criterion is inpatient hospitalisation. An emergency-department visit, or
an observation stay without admission, is not one. Reporters often write "admitted to the
ER", so the admission word alone is not enough. The ``setting`` cue (``cues.py``) marks
these mentions, and this gate rejects them, with the reason recorded.
"""

from __future__ import annotations

CRITERIA = ("death", "life_threatening", "hospitalised", "hospital_prolonged", "disability", "congenital_anomaly")
GATES = ("non_criterion", "negation", "uncertainty", "subject", "timing", "setting")
ABLATABLE = ("negation", "uncertainty", "subject", "timing", "setting")


def gate_of(f: dict, off: frozenset = frozenset()) -> str | None:
    """The first gate fact ``f`` fails, or None if it passes them all."""
    if f["kind"] not in CRITERIA:
        return "non_criterion"
    if f["polarity"] == "negated" and "negation" not in off:
        return "negation"
    if f["polarity"] == "uncertain" and "uncertainty" not in off:
        return "uncertainty"
    if f["subject"] == "other" and "subject" not in off:
        return "subject"
    if f["timing"] == "before_vaccination" and "timing" not in off:
        return "timing"
    if f["kind"] == "hospitalised" and f.get("setting", "none") != "none" and "setting" not in off:
        return "setting"
    return None


def decide(facts: list[dict], off: frozenset = frozenset()) -> dict:
    """The decision for one report::

        {"output": "serious" | "not_serious" | "insufficient_evidence",
         "criteria": {criterion: [span, ...]},          # only criteria met
         "rejected": [[kind, span, gate], ...]}         # every fact that failed a gate
    """
    met: dict[str, list] = {}
    rejected = []
    for f in facts:
        g = gate_of(f, off)
        if g is None:
            met.setdefault(f["kind"], []).append(list(f["span"]))
        else:
            rejected.append([f["kind"], list(f["span"]), g])
    if met:
        output = "serious"
    elif any(g == "uncertainty" and k in CRITERIA for k, _, g in rejected):
        output = "insufficient_evidence"
    else:
        output = "not_serious"
    return {"output": output, "criteria": {k: met[k] for k in sorted(met)}, "rejected": rejected}
