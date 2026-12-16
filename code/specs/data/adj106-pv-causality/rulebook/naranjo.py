"""naranjo.py -- the Naranjo adverse-drug-reaction probability scale and a WHO-UMC
operationalisation, as a deterministic function of closed-vocabulary facts.

Why this file exists (ADJ-CPU-FIRST): the *extractor* is the nondeterministic edge and
its output is recorded; this evaluator is the deterministic core and is recomputed from
the recorded facts.  It never reads text, only facts, so the same facts always give the
same bytes out.

Naranjo CA et al., "A method for estimating the probability of adverse drug reactions",
Clin Pharmacol Ther 1981;30:239-245.  Ten questions, each answered yes / no / don't know:

     #  question                                              yes  no  dk
     1  previous conclusive reports on this reaction?         +1    0   0
     2  event appeared after the suspected drug was given?    +2   -1   0
     3  improved when drug stopped / antagonist given?        +1    0   0
     4  reappeared when the drug was re-administered?         +2   -1   0
     5  alternative causes that could on their own explain?   -1   +2   0
     6  reappeared when a placebo was given?                  -1   +1   0
     7  drug detected in blood/fluids in toxic concentration? +1    0   0
     8  more severe when dose up / less severe when dose down?+1    0   0
     9  similar reaction to same/similar drug previously?     +1    0   0
    10  confirmed by objective evidence?                      +1    0   0

Total ranges -4..+13: definite >= 9, probable 5..8, possible 1..4, doubtful <= 0.

Facts in, answers out.  A "fact" here is a dict with at least ``predicate`` and
``value``; ``polarity`` must be ``present`` for item predicates (an item the text is
silent about simply has no fact: *not reported*, scored as don't-know = 0, the convention
case-report authors use).
"""

from __future__ import annotations

# ---------------------------------------------------------------------------
# The ten items.  Each maps predicate -> {fact value: answer}.  Answers are
# "yes" / "no" / "dk"; the points table below turns an answer into an integer.
# ---------------------------------------------------------------------------
ITEMS: list[tuple[int, str, dict[str, str]]] = [
    (1, "prior_literature_reports", {"yes": "yes", "no": "no"}),
    (2, "temporal_sequence", {"compatible": "yes", "incompatible": "no"}),
    (3, "dechallenge", {"positive": "yes", "negative": "no", "not_done": "dk"}),
    (4, "rechallenge", {"positive": "yes", "negative": "no", "not_done": "dk"}),
    (5, "alternative_causes", {"present": "yes", "absent": "no"}),
    (6, "placebo_given", {"reaction_recurred": "yes", "no_reaction": "no"}),
    (7, "drug_level_toxic", {"toxic": "yes", "not_toxic": "no"}),
    (8, "dose_response", {"yes": "yes", "no": "no"}),
    (9, "previous_similar_reaction", {"yes": "yes", "no": "no"}),
    (10, "objective_evidence", {"yes": "yes", "no": "no"}),
]

#: (points for yes, points for no); don't-know is always 0.
POINTS: dict[int, tuple[int, int]] = {
    1: (1, 0), 2: (2, -1), 3: (1, 0), 4: (2, -1), 5: (-1, 2),
    6: (-1, 1), 7: (1, 0), 8: (1, 0), 9: (1, 0), 10: (1, 0),
}

ITEM_PREDICATES = {pred: (n, vmap) for n, pred, vmap in ITEMS}

#: Items whose absence makes the category a guess (see README 6.2).
KEY_PREDICATES = ("temporal_sequence", "alternative_causes")

SCORE_MIN = sum(min(y, n, 0) for y, n in POINTS.values())  # -4
SCORE_MAX = sum(max(y, n, 0) for y, n in POINTS.values())  # +13

NARANJO_CATEGORIES = ("definite", "probable", "possible", "doubtful")
WHO_UMC_CATEGORIES = ("certain", "probable", "possible", "unlikely", "conditional", "unassessable")


def naranjo_category(score: int) -> str:
    """Banding of the integer total.  Every boundary is tested in test_naranjo.py."""
    if type(score) is not int:
        raise TypeError("score must be an int")
    if score >= 9:
        return "definite"
    if score >= 5:
        return "probable"
    if score >= 1:
        return "possible"
    return "doubtful"


def item_answers(facts: list[dict]) -> tuple[dict[int, str], list[str]]:
    """Collapse facts to one answer per item.

    Returns ``({item_no: answer}, problems)``.  ``answer`` is "yes" / "no" / "dk" or
    "not_reported" (no fact).  Two facts that map to *different* answers for one item
    are a contradiction: the item is reported as "contradiction" and listed in
    ``problems``.  Facts with an unknown value or a non-``present`` polarity on an item
    predicate are ignored and listed too (the verifier gate should have dropped them).
    """
    seen: dict[int, set[str]] = {}
    problems: list[str] = []
    for f in facts:
        spec = ITEM_PREDICATES.get(f.get("predicate"))
        if spec is None:
            continue
        n, vmap = spec
        if f.get("polarity") != "present":
            problems.append(f"item_polarity:{f.get('predicate')}")
            continue
        ans = vmap.get(f.get("value"))
        if ans is None:
            problems.append(f"item_value:{f.get('predicate')}={f.get('value')!r}")
            continue
        seen.setdefault(n, set()).add(ans)
    out: dict[int, str] = {}
    for n, _, _ in ITEMS:
        got = seen.get(n, set())
        if not got:
            out[n] = "not_reported"
        elif len(got) == 1:
            out[n] = next(iter(got))
        else:
            out[n] = "contradiction"
            problems.append(f"contradiction:{ITEMS[n - 1][1]}")
    return out, problems


def score_of(answers: dict[int, str]) -> int:
    """Integer total; not_reported and dk score 0; a contradiction scores 0 too (the
    case abstains anyway, see :func:`assess`)."""
    total = 0
    for n, ans in answers.items():
        y, no = POINTS[n]
        total += y if ans == "yes" else no if ans == "no" else 0
    return total


def interval_of(answers: dict[int, str]) -> tuple[int, int]:
    """Sound bounds on the total if every *unreported* item could take any allowed
    answer.  Reported items (including dk) are fixed.  Evidence only; never used to
    answer."""
    lo = hi = 0
    for n, ans in answers.items():
        y, no = POINTS[n]
        if ans == "not_reported":
            lo += min(y, no, 0)
            hi += max(y, no, 0)
        else:
            v = y if ans == "yes" else no if ans == "no" else 0
            lo += v
            hi += v
    return lo, hi


def has_subject(facts: list[dict]) -> bool:
    """Something to assess: a drug, an event, and a link that is not negated."""
    preds = {f.get("predicate") for f in facts if f.get("polarity") == "present"}
    linked = any(f.get("predicate") == "drug_ae_link" and f.get("polarity") == "present" for f in facts)
    negated_link = any(f.get("predicate") == "drug_ae_link" and f.get("polarity") == "negated" for f in facts)
    return {"drug_mention", "ae_mention"} <= preds and (linked or not negated_link)


def assess_naranjo(facts: list[dict]) -> dict:
    """Naranjo result: score, category, abstention and the evidence behind it.

    ``abstain`` is None when a category is returned, otherwise the typed reason:
    ``no_subject`` | ``contradiction`` | ``key_fact_not_reported``.
    """
    answers, problems = item_answers(facts)
    score = score_of(answers)
    lo, hi = interval_of(answers)
    abstain = None
    if not has_subject(facts):
        abstain = "no_subject"
    elif any(a == "contradiction" for a in answers.values()):
        abstain = "contradiction"
    elif any(answers[ITEM_PREDICATES[p][0]] == "not_reported" for p in KEY_PREDICATES):
        abstain = "key_fact_not_reported"
    return {
        "score": score,
        "category": None if abstain else naranjo_category(score),
        "category_if_forced": naranjo_category(score),
        "abstain": abstain,
        "answers": {str(n): a for n, a in answers.items()},
        "interval": [lo, hi],
        "problems": problems,
    }


def assess_who_umc(facts: list[dict]) -> dict:
    """WHO-UMC operationalisation (README 6.3); first matching rule wins.

    WHO-UMC is a verbal scale rather than an algorithm.  This is a documented, testable
    reading of it, not the official WHO-UMC procedure.
    """
    answers, problems = item_answers(facts)
    v = {pred: _value(facts, pred) for _, pred, _ in ITEMS}
    if any(a == "contradiction" for a in answers.values()):
        cat, rule = "unassessable", 1
    elif not has_subject(facts) or v["temporal_sequence"] is None:
        cat, rule = "unassessable", 1
    elif v["temporal_sequence"] == "incompatible":
        cat, rule = "unlikely", 2
    elif v["alternative_causes"] is None:
        cat, rule = "conditional", 3
    elif v["rechallenge"] == "negative":
        cat, rule = "unlikely", 4
    elif v["dechallenge"] == "negative" and v["alternative_causes"] == "present":
        cat, rule = "unlikely", 5
    elif v["alternative_causes"] == "absent" and v["dechallenge"] == "positive" and v["objective_evidence"] == "yes":
        cat, rule = "certain", 6
    elif v["alternative_causes"] == "absent" and v["dechallenge"] == "positive":
        cat, rule = "probable", 7
    else:
        cat, rule = "possible", 8
    return {"category": cat, "rule": rule, "problems": problems}


def _value(facts: list[dict], predicate: str) -> str | None:
    """The single present value for a predicate, or None (absent or contradictory)."""
    vals = {f.get("value") for f in facts if f.get("predicate") == predicate and f.get("polarity") == "present"}
    return next(iter(vals)) if len(vals) == 1 else None


def facts_from_answers(answers: dict[int, str]) -> list[dict]:
    """Build the minimal fact list that realises ``{item: 'yes'|'no'|'dk'}`` (test helper
    and the template generator's re-derivation route).  Adds the three subject facts."""
    facts = [{"predicate": p, "polarity": "present", "value": None} for p in ("drug_mention", "ae_mention")]
    facts.append({"predicate": "drug_ae_link", "polarity": "present", "value": None})
    for n, pred, vmap in ITEMS:
        a = answers.get(n)
        if a is None:
            continue
        inv = {ans: val for val, ans in vmap.items()}
        if a not in inv:
            continue  # item has no explicit dk value (e.g. temporal_sequence): leave not reported
        facts.append({"predicate": pred, "polarity": "present", "value": inv[a]})
    return facts
