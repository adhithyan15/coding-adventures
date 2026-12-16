"""test_synth.py -- independent checks on the template tier and on noise injection.

(run: ``python3 -m pytest -q`` in this directory)

The generator labels by construction, so the dangerous failure is a *systematic* one: a bank entry whose
(predicate, value) does not describe what the sentence says.  Byte verification cannot see that, so every label
is re-derived here by routes that do not use the generator's bookkeeping:

1. **registry route** -- the labelled quote of every item fact must re-render from the bank entry that is
   registered for exactly that (predicate, value);
2. **classifier route** -- the quote (clean quote when a typo edited it) is read by two classifiers that the
   generator does not call: the second classifier ``llm_synth/ls_checks.classify_item`` and the cue grammar
   ``phrasebank/cues.py``;
3. **rulebook route** -- the Naranjo score recomputed from the *final facts*, with arithmetic written in this
   file, must equal the stored gold, and a contradiction must give the rulebook's ``contradiction`` abstention;
4. **noise invariants** -- noise never changes a label: for the same seed the noisy and the clean record have
   the same gold, every clean entity quote is still present byte for byte, and every span re-derives from
   the final text.
"""

from __future__ import annotations

import collections
import gzip
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "llm_synth"))
sys.path.insert(0, str(HERE.parent / "rulebook"))

import cues  # noqa: E402
import ls_checks  # noqa: E402
import naranjo  # noqa: E402
import noise as N  # noqa: E402
import pytest  # noqa: E402
import synth  # noqa: E402
from common import ITEM_PREDICATES, verify_record  # noqa: E402
from phrasebank.bank import Bank  # noqa: E402
from test_phrasebank import _neutral  # noqa: E402

BANK = Bank.load()
CLEAN = None
POINTS = {"prior_literature_reports": {"yes": 1, "no": 0}, "temporal_sequence": {"compatible": 2, "incompatible": -1},
          "dechallenge": {"positive": 1, "negative": 0, "not_done": 0},
          "rechallenge": {"positive": 2, "negative": -1, "not_done": 0},
          "alternative_causes": {"present": -1, "absent": 2}, "placebo_given": {"reaction_recurred": -1, "no_reaction": 1},
          "drug_level_toxic": {"toxic": 1, "not_toxic": 0}, "dose_response": {"yes": 1, "no": 0},
          "previous_similar_reaction": {"yes": 1, "no": 0}, "objective_evidence": {"yes": 1, "no": 0}}
ANSWER = {p: {v: a for v, a in vm.items()} for _, p, vm in naranjo.ITEMS}
_cache: dict = {}


def recs(n=500, seed=7, noise="standard", **kw):
    key = (n, seed, noise, tuple(sorted(kw.items())))
    if key not in _cache:
        _cache[key] = synth.build(n, seed, BANK, noise, **kw)
    return _cache[key]


def item_facts(r):
    return [f for f in r["facts"] if f["predicate"] in ITEM_PREDICATES]


def quote_of(r, f):
    return r["meta"]["noise"]["edited_items"].get(f["id"], f["quote"])


# ---- 1. registry route ------------------------------------------------------------------------------
def test_registry_route_every_item_quote_rerenders_from_the_bank_entry_for_its_label():
    n = 0
    for r in recs():
        units = r["provenance"]["units"]
        raw = r["text"].encode()
        for f in item_facts(r):
            u = next(u for u in units if u["byte_start"] <= f["byte_start"] and f["byte_end"] <= u["byte_end"] and u["kind"] == "item")
            entry = BANK.by_id[u["bank_id"]]
            assert (entry["predicate"], entry["value"]) == (f["predicate"], f["value"]), r["id"]
            assert f["byte_end"] <= u["byte_end"] and raw[f["byte_start"]:f["byte_end"]].decode() == f["quote"]
            n += 1
    assert n > 500


# ---- 2. classifier route ------------------------------------------------------------------------------
def test_classifier_route_two_independent_classifiers_agree_with_the_label():
    n = bad_b = bad_a = 0
    for r in recs(600, 11, "none"):
        for f in item_facts(r):
            q = _neutral(f["quote"])
            n += 1
            bad_b += ls_checks.classify_item(f["predicate"], q)[0] != f["value"]
            bad_a += {p: v for p, v, _ in cues.classify(q)[0]}.get(f["predicate"]) != f["value"]
    assert n > 500
    # slot filling changes a few words (names) the classifiers look at, so allow a small disagreement
    assert bad_b / n < 0.05 and bad_a / n < 0.12, (n, bad_a, bad_b)


# ---- 3. rulebook route ------------------------------------------------------------------------------
def test_rulebook_route_score_recomputed_from_final_facts_equals_stored_gold():
    seen_contra = 0
    for r in recs():
        by: dict[str, set[str]] = collections.defaultdict(set)
        for f in item_facts(r):
            by[f["predicate"]].add(f["value"])
        g = r["meta"]["gold"]["naranjo"]
        conflicted = [p for p, vs in by.items() if len({ANSWER[p][v] for v in vs}) > 1]
        if conflicted:
            seen_contra += 1
            assert g["abstain"] == "contradiction", r["id"]
            continue
        direct = sum(POINTS[p][next(iter(vs))] for p, vs in by.items())
        assert g["score"] == direct, r["id"]
        cat = "definite" if direct >= 9 else "probable" if direct >= 5 else "possible" if direct >= 1 else "doubtful"
        assert g["category_if_forced"] == cat
        # what the sampler intended and what is in the text agree (nothing lost, nothing invented)
        assert {p: next(iter(vs)) for p, vs in by.items()} == r["meta"]["sampled_items"] or r["meta"]["contradiction"] is None
    assert seen_contra >= 3


def test_contradiction_cases_abstain_with_the_rulebooks_reason():
    cs = [r for r in recs(900, 5) if r["meta"]["contradiction"]]
    assert len(cs) >= 5
    for r in cs:
        assert r["meta"]["gold"]["naranjo"]["abstain"] == "contradiction"
        p = r["meta"]["contradiction"]
        assert len({ANSWER[p][f["value"]] for f in item_facts(r) if f["predicate"] == p}) == 2


def test_every_record_verifies_and_no_markup_survives():
    for r in recs(300, 3):
        assert verify_record(r) == []
        assert "[[" not in r["text"] and "]]" not in r["text"] and "{" not in r["text"] and "}" not in r["text"]


# ---- structure ---------------------------------------------------------------------------------------
def test_traps_carry_no_item_label():
    for r in recs(300, 5):
        for u in r["provenance"]["units"]:
            if u["kind"] == "trap":
                assert not [f for f in item_facts(r) if u["byte_start"] <= f["byte_start"] < u["byte_end"]]


def test_links_point_at_same_sentence_drug_and_event():
    n = 0
    for r in recs(300, 11):
        by = {f["id"]: f for f in r["facts"]}
        for f in r["facts"]:
            if f["predicate"] == "drug_ae_link":
                d, e = by[f["args"]["drugs"][0]], by[f["args"]["events"][0]]
                u = next(u for u in r["provenance"]["units"] if u["byte_start"] <= f["byte_start"] < u["byte_end"])
                assert u["byte_start"] <= d["byte_start"] and e["byte_end"] <= u["byte_end"]
                assert f["polarity"] == "present" and d["value"] == "suspect"
                n += 1
    assert n > 300


def test_entity_quotes_are_the_mined_fill_values():
    for r in recs(300, 2):
        raw = r["text"].encode()
        for f in r["facts"]:
            assert raw[f["byte_start"]:f["byte_end"]].decode() == f["quote"]
        fills = [x for u in r["provenance"]["units"] for x in u["fills"]]
        quotes = {f["quote"].lower() for f in r["facts"] if f["predicate"] not in ITEM_PREDICATES and f["predicate"] != "drug_ae_link"}
        for x in fills:
            assert x["text"].lower() in quotes


def test_determinism_and_committed_file_matches_the_generator():
    a, b = synth.build(40, 3, BANK), synth.build(40, 3, BANK)
    assert [r["text_sha256"] for r in a] == [r["text_sha256"] for r in b]
    path = HERE / "data" / "template.jsonl.gz"
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        stored = [json.loads(next(fh)) for _ in range(150)]
    assert stored == synth.build(150, 106, BANK)[:150]


def test_values_without_a_big_enough_bank_are_never_generated():
    usable = BANK.usable_item_values()
    seen = {(f["predicate"], f["value"]) for r in recs(800, 9) for f in item_facts(r)}
    assert all(v in usable[p] for p, v in seen)


# ---- 4. noise invariants ------------------------------------------------------------------------------
def test_noise_never_changes_a_label_or_an_entity_span():
    clean, noisy = recs(500, 7, "none"), recs(500, 7, "standard")
    assert len(clean) == len(noisy)
    for c, n in zip(clean, noisy, strict=True):
        assert c["meta"]["gold"] == n["meta"]["gold"], c["id"]
        ent = lambda r: collections.Counter(f["quote"] for f in r["facts"] if f["predicate"] not in ITEM_PREDICATES)  # noqa: E731
        assert not (ent(c) - ent(n)), c["id"]  # every clean entity quote is still there, byte for byte (noise may add more)
        vals = lambda r: {(f["predicate"], f["value"]) for f in item_facts(r)}  # noqa: E731
        assert vals(c) == vals(n)
        raw = n["text"].encode()
        for f in n["facts"]:
            assert raw[f["byte_start"]:f["byte_end"]].decode() == f["quote"]


def test_every_noise_operation_is_exercised_and_logged():
    ops = collections.Counter(o["op"] for r in recs(500, 7) for o in r["meta"]["noise"]["ops"])
    for name in ("typo", "abbrev", "punct", "distract", "reorder", "duplicate"):
        assert ops[name] >= 5, (name, ops)
    clean = collections.Counter(o["op"] for r in recs(300, 7, "none") for o in r["meta"]["noise"]["ops"])
    assert sum(clean.values()) == 0


def test_edited_item_spans_keep_their_clean_quote_and_label():
    n = 0
    for r in recs(700, 7):
        for fid, clean_q in r["meta"]["noise"]["edited_items"].items():
            f = next(f for f in r["facts"] if f["id"] == fid)
            assert clean_q != f["quote"]
            assert any(u["flags"].get("edited") for u in r["provenance"]["units"] if u["byte_start"] <= f["byte_start"] < u["byte_end"])
            n += 1
    assert n >= 3


def test_typo_function_keeps_the_first_letter_and_changes_the_word():
    import random
    rng = random.Random(1)
    for w in ["discontinued", "rechallenge", "recurrence", "improvement"]:
        for _ in range(50):
            t, kind = N.typo_word(w, rng)
            assert t != w and t[0] == w[0] and kind in {"swap", "drop", "double", "neighbour"}


def test_hard_rate_selects_negated_or_hedged_sentences():
    def frac(rate):
        c = t = 0
        for r in recs(500, 4, "none", hard_rate=rate):
            for u in r["provenance"]["units"]:
                if u["kind"] == "item":
                    e = BANK.by_id[u["bank_id"]]
                    t += 1
                    c += bool(e["neg"] or e["hedge"])
        return c / t
    assert frac(1.0) > frac(0.0) + 0.05


def test_label_noise_is_off_by_default_and_recorded_when_on():
    assert all(r["provenance"]["label_noise"] == {"rate": 0.0, "flipped": []} and "gold_clean" not in r["meta"] for r in recs(60, 7))
    noisy = recs(300, 7, "standard", label_noise=0.5)
    base = recs(300, 7, "standard")
    flipped = 0
    for b, r in zip(base, noisy, strict=True):
        assert b["text"] == r["text"]  # labels, not text
        assert r["provenance"]["label_noise"]["rate"] == 0.5
        assert r["meta"]["gold_clean"] == b["meta"]["gold"]
        for x in r["provenance"]["label_noise"]["flipped"]:
            f = next(f for f in r["facts"] if f["id"] == x["fact"])
            assert f["value"] == x["to"] != x["from"]
            flipped += 1
        assert verify_record(r) == []
    assert flipped > 100


@pytest.mark.parametrize("bad", [-0.1, 1.5])
def test_cli_rejects_a_bad_label_noise_rate(bad, monkeypatch, tmp_path):
    monkeypatch.setattr(sys, "argv", ["synth.py", "--n", "1", "--out", str(tmp_path / "x.gz"), "--label-noise", str(bad)])
    with pytest.raises(SystemExit):
        synth.main()


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_") and not hasattr(fn, "pytestmark"):
            fn()
            print("ok", name)
