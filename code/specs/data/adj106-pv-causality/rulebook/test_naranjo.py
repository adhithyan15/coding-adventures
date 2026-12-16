"""Tests for naranjo.py: scoring table, every category boundary, abstention, WHO-UMC.

The expected totals are written out by hand from the 1981 table (not computed with the
code under test) and checked against ``score_of``.
"""

from __future__ import annotations

import itertools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import naranjo as N  # noqa: E402


def F(pred, value, pol="present"):
    return {"predicate": pred, "polarity": pol, "value": value}


SUBJ = [F("drug_mention", "suspect"), F("ae_mention", None), F("drug_ae_link", None)]


def facts(**kw):
    return SUBJ + [F(k, v) for k, v in kw.items()]


KEYS = dict(temporal_sequence="compatible", alternative_causes="absent")  # +2 +2


def test_points_table_is_the_published_one():
    assert N.POINTS == {1: (1, 0), 2: (2, -1), 3: (1, 0), 4: (2, -1), 5: (-1, 2),
                        6: (-1, 1), 7: (1, 0), 8: (1, 0), 9: (1, 0), 10: (1, 0)}
    assert (N.SCORE_MIN, N.SCORE_MAX) == (-4, 13)


def test_category_boundaries():
    table = {-4: "doubtful", -1: "doubtful", 0: "doubtful", 1: "possible", 4: "possible",
             5: "probable", 8: "probable", 9: "definite", 13: "definite"}
    for s, c in table.items():
        assert N.naranjo_category(s) == c, s
    # every integer in the legal range lands in exactly one band, bands are contiguous
    seq = [N.naranjo_category(s) for s in range(N.SCORE_MIN, N.SCORE_MAX + 1)]
    assert seq == ["doubtful"] * 5 + ["possible"] * 4 + ["probable"] * 4 + ["definite"] * 5


def test_hand_worked_examples():
    # (facts, hand-computed total, category)
    cases = [
        # all dk/not reported but the two key items: +2 (Q2 yes) +2 (Q5 no) = 4 -> possible
        (facts(**KEYS), 4, "possible"),
        # + positive dechallenge (+1) = 5 -> probable (lower edge)
        (facts(**KEYS, dechallenge="positive"), 5, "probable"),
        # + objective evidence (+1) + literature (+1) + dechallenge (+1) = 7
        (facts(**KEYS, dechallenge="positive", objective_evidence="yes", prior_literature_reports="yes"), 7, "probable"),
        # 4 + dechallenge 1 + rechallenge 2 + obj 1 = 8 -> probable (upper edge)
        (facts(**KEYS, dechallenge="positive", rechallenge="positive", objective_evidence="yes"), 8, "probable"),
        # 8 + literature 1 = 9 -> definite (lower edge)
        (facts(**KEYS, dechallenge="positive", rechallenge="positive", objective_evidence="yes",
               prior_literature_reports="yes"), 9, "definite"),
        # max: every item at its best = 13
        (facts(prior_literature_reports="yes", temporal_sequence="compatible", dechallenge="positive",
               rechallenge="positive", alternative_causes="absent", placebo_given="no_reaction",
               drug_level_toxic="toxic", dose_response="yes", previous_similar_reaction="yes",
               objective_evidence="yes"), 13, "definite"),
        # min: every item at its worst = -4  (Q2 -1, Q4 -1, Q5 -1, Q6 -1)
        (facts(temporal_sequence="incompatible", rechallenge="negative", alternative_causes="present",
               placebo_given="reaction_recurred"), -4, "doubtful"),
        # alternative cause present: 2 + (-1) = 1 -> possible (lower edge of possible)
        (facts(temporal_sequence="compatible", alternative_causes="present"), 1, "possible"),
        # 0 -> doubtful (upper edge): +2 (Q2) -1 (Q5 yes) -1 (Q4 negative) = 0
        (facts(temporal_sequence="compatible", alternative_causes="present", rechallenge="negative"), 0, "doubtful"),
        # dk answers score 0: not_done dechallenge and rechallenge add nothing
        (facts(**KEYS, dechallenge="not_done", rechallenge="not_done"), 4, "possible"),
        # negative dechallenge scores 0 (not -1)
        (facts(**KEYS, dechallenge="negative"), 4, "possible"),
    ]
    for fs, total, cat in cases:
        r = N.assess_naranjo(fs)
        assert r["score"] == total, (r, total)
        assert r["category"] == cat and r["abstain"] is None, r


def test_each_item_contributes_exactly_its_table_entry():
    base = {5: "absent", 2: "compatible"}  # +4 baseline
    for n, pred, vmap in N.ITEMS:
        if pred in ("temporal_sequence", "alternative_causes"):
            continue
        for val, ans in vmap.items():
            fs = facts(temporal_sequence="compatible", alternative_causes="absent", **{pred: val})
            y, no = N.POINTS[n]
            expect = 4 + (y if ans == "yes" else no if ans == "no" else 0)
            assert N.assess_naranjo(fs)["score"] == expect, (pred, val)
    assert base  # keep the baseline documented


def test_score_is_order_and_duplicate_invariant():
    fs = facts(**KEYS, dechallenge="positive", objective_evidence="yes")
    r = N.assess_naranjo(fs)["score"]
    for perm in itertools.permutations(fs[:5]):
        assert N.assess_naranjo(list(perm) + fs[5:])["score"] == r
    assert N.assess_naranjo(fs + fs)["score"] == r  # same fact twice is not a contradiction


def test_abstention():
    # Key fact missing: temporal sequence
    r = N.assess_naranjo(facts(alternative_causes="absent", dechallenge="positive"))
    assert r["abstain"] == "key_fact_not_reported" and r["category"] is None
    assert r["category_if_forced"] in N.NARANJO_CATEGORIES
    # Key fact missing: alternative causes
    assert N.assess_naranjo(facts(temporal_sequence="compatible"))["abstain"] == "key_fact_not_reported"
    # Nothing to assess
    assert N.assess_naranjo([F("temporal_sequence", "compatible"), F("alternative_causes", "absent")])["abstain"] == "no_subject"
    # Negated link: the text says the drug was NOT the cause of the event -> nothing to score
    neg = [F("drug_mention", "suspect"), F("ae_mention", None), F("drug_ae_link", None, "negated"),
           F("temporal_sequence", "compatible"), F("alternative_causes", "absent")]
    assert N.assess_naranjo(neg)["abstain"] == "no_subject"
    # Contradiction is never resolved
    c = facts(**KEYS) + [F("dechallenge", "positive"), F("dechallenge", "negative")]
    r = N.assess_naranjo(c)
    assert r["abstain"] == "contradiction" and r["category"] is None
    assert "contradiction:dechallenge" in r["problems"]
    # empty facts abstain, they do not crash
    assert N.assess_naranjo([])["abstain"] == "no_subject"


def test_interval_is_sound_for_every_completion():
    fs = facts(**KEYS, dechallenge="positive")
    ans, _ = N.item_answers(fs)
    lo, hi = N.interval_of(ans)
    # exhaustively complete the unreported items and check the total stays inside
    free = [n for n, a in ans.items() if a == "not_reported"]
    for combo in itertools.product(("yes", "no", "dk"), repeat=len(free)):
        a2 = dict(ans) | dict(zip(free, combo, strict=True))
        assert lo <= N.score_of(a2) <= hi
    # and the bounds are attained
    assert lo == N.score_of(dict(ans) | {n: min(("yes", "no", "dk"), key=lambda x: _pts(n, x)) for n in free})
    assert hi == N.score_of(dict(ans) | {n: max(("yes", "no", "dk"), key=lambda x: _pts(n, x)) for n in free})
    assert N.interval_of({n: "not_reported" for n in range(1, 11)}) == (-4, 13)


def _pts(n, a):
    y, no = N.POINTS[n]
    return y if a == "yes" else no if a == "no" else 0


def test_bad_facts_are_ignored_and_reported():
    r = N.assess_naranjo(facts(**KEYS) + [F("dechallenge", "maybe"), F("rechallenge", "positive", "negated")])
    assert r["score"] == 4
    assert any(p.startswith("item_value") for p in r["problems"])
    assert any(p.startswith("item_polarity") for p in r["problems"])


def test_who_umc_rules():
    cases = [
        (facts(), "unassessable"),                                              # rule 1: no temporal
        (facts(temporal_sequence="incompatible", alternative_causes="absent"), "unlikely"),   # rule 2
        (facts(temporal_sequence="compatible", dechallenge="positive"), "conditional"),       # rule 3
        (facts(**KEYS, rechallenge="negative", dechallenge="positive"), "unlikely"),          # rule 4
        (facts(temporal_sequence="compatible", alternative_causes="present", dechallenge="negative"), "unlikely"),  # 5
        (facts(**KEYS, dechallenge="positive", objective_evidence="yes"), "certain"),         # rule 6
        (facts(**KEYS, dechallenge="positive", objective_evidence="yes", rechallenge="positive"), "certain"),
        (facts(**KEYS, dechallenge="positive"), "probable"),                                  # rule 7
        (facts(**KEYS), "possible"),                                                          # rule 8
        (facts(**KEYS, dechallenge="negative"), "possible"),
        (facts(temporal_sequence="compatible", alternative_causes="present", dechallenge="positive"), "possible"),
        (facts(**KEYS) + [F("dechallenge", "positive"), F("dechallenge", "negative")], "unassessable"),
    ]
    for fs, cat in cases:
        assert N.assess_who_umc(fs)["category"] == cat, (fs, cat)
    assert set(c for _, c in cases) == set(N.WHO_UMC_CATEGORIES)


def test_facts_from_answers_roundtrip():
    for n, pred, vmap in N.ITEMS:
        for val, ans in vmap.items():
            ans_map = {n: ans}
            got, _ = N.item_answers(N.facts_from_answers(ans_map))
            assert got[n] == ans, (pred, val)


def test_determinism_byte_identical():
    import json
    fs = facts(**KEYS, dechallenge="positive")
    a = json.dumps(N.assess_naranjo(fs), sort_keys=True)
    b = json.dumps(N.assess_naranjo(list(fs)), sort_keys=True)
    assert a == b


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
            print("ok", name)
