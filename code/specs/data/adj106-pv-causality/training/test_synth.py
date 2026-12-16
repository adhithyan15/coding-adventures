"""test_synth.py -- independent checks on the template tier.

(run: ``python3 -m pytest -q`` in this directory)

The generator labels by construction, so the dangerous failure is a *systematic* one: a
template table whose (predicate, value) key does not describe what the sentence says
(ADJ105 had exactly this).  Byte verification cannot see it.  So the label of every
quote is re-derived here by routes that do not use the generator's bookkeeping:

1. **registry route** -- every labelled quote must match a template body registered for
   exactly that (predicate, value) (and no template of another value of the same predicate
   may be the only match);
2. **keyword route** -- a hand-written classifier that reads only the quote text, with
   rules written independently of the templates, must agree on every item fact;
3. **rulebook route** -- the Naranjo score recomputed from the *parsed-back* facts must
   equal the score computed directly from the sampled answers with arithmetic written in
   this file.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "rulebook"))

import naranjo  # noqa: E402
import synth  # noqa: E402
import templates as T  # noqa: E402
from common import verify_record  # noqa: E402

SLOT = re.compile(r"\{\w+\}")
MARK = re.compile(r"\[\[(\w+)\|(.*?)\]\]")


def body_re(body: str) -> re.Pattern:
    parts = SLOT.split(body)
    return re.compile("^" + ".+?".join(re.escape(p) for p in parts) + "$", re.I)


def registry():
    reg: dict[tuple, list] = {}
    for key, tpls in T.ITEM.items():
        reg[key] = [body_re(MARK.search(t).group(2)) for t in tpls]
    return reg


# independent keyword classifier: (predicate, value) from the quote alone ----------------
def classify(q: str) -> tuple[str, str] | None:
    q = q.lower()
    rules = [
        (r"placebo", "placebo_given", lambda q: "no_reaction" if re.search(r"no reaction|did not provoke", q) else "reaction_recurred"),
        (r"literature|published|recognised|described in previous|not been reported", "prior_literature_reports",
         lambda q: "no" if re.search(r"not been reported|no previous", q) else "yes"),
        (r"restart|re-?introduc|re-?administ|re-?expos|rechallenge|given again", "rechallenge",
         lambda q: "not_done" if re.search(r"not attempted|not given again|no re-exposure", q)
         else "negative" if re.search(r"without any recurrence|did not reproduce|free of", q) else "positive"),
        (r"withdr|stopp|discontinu|dechallenge|continued and|maintained", "dechallenge",
         lambda q: "not_done" if re.search(r"continued and was not|could not be stopped|not performed|maintained", q)
         else "negative" if re.search(r"persisted|no improvement|unchanged|did not alter", q) else "positive"),
        (r"serum drug level|plasma|supratherapeutic", "drug_level_toxic",
         lambda q: "not_toxic" if re.search(r"therapeutic range|not in the toxic", q) else "toxic"),
        (r"dose-|dose was|changing the dose", "dose_response", lambda q: "no" if re.search(r"no difference|no dose", q) else "yes"),
        (r"previous|past|earlier|history of a similar|tolerated", "previous_similar_reaction",
         lambda q: "no" if re.search(r"tolerated|no history", q) else "yes"),
        (r"other cause|alternative|ruled out|excluded|could also|equally|by itself|no other plausible", "alternative_causes",
         lambda q: "present" if re.search(r"could not be excluded|could also|equally|by itself", q) else "absent"),
        (r"biops|laboratory tests objectively|histology|objective|confirmatory", "objective_evidence",
         lambda q: "no" if re.search(r"no objective|without any confirmatory", q) else "yes"),
        (r"before|predate|preceded|after|followed|came on|started only|timing", "temporal_sequence",
         lambda q: "incompatible" if re.search(r"before the drug|predated|preceded", q) else "compatible"),
    ]
    for rx, pred, val in rules:
        if re.search(rx, q):
            return pred, val(q)
    return None


def _recs(n=600, seed=7):
    return synth.build(n, seed)


def test_registry_route():
    reg = registry()
    bad = []
    for r in _recs():
        for f in r["facts"]:
            if f["predicate"] in naranjo.ITEM_PREDICATES:
                if not any(p.match(f["quote"]) for p in reg[(f["predicate"], f["value"])]):
                    bad.append((r["id"], f["predicate"], f["value"], f["quote"]))
    assert not bad, bad[:5]


def test_keyword_route_agrees_on_every_item_fact():
    bad = []
    n = 0
    for r in _recs():
        for f in r["facts"]:
            if f["predicate"] in naranjo.ITEM_PREDICATES:
                n += 1
                got = classify(f["quote"])
                if got != (f["predicate"], f["value"]):
                    bad.append((f["predicate"], f["value"], got, f["quote"]))
    assert n > 1000
    assert not bad, bad[:8]


def test_rulebook_route_matches_direct_arithmetic():
    table = {"prior_literature_reports": {"yes": 1, "no": 0}, "temporal_sequence": {"compatible": 2, "incompatible": -1},
             "dechallenge": {"positive": 1, "negative": 0, "not_done": 0},
             "rechallenge": {"positive": 2, "negative": -1, "not_done": 0},
             "alternative_causes": {"present": -1, "absent": 2}, "placebo_given": {"reaction_recurred": -1, "no_reaction": 1},
             "drug_level_toxic": {"toxic": 1, "not_toxic": 0}, "dose_response": {"yes": 1, "no": 0},
             "previous_similar_reaction": {"yes": 1, "no": 0}, "objective_evidence": {"yes": 1, "no": 0}}
    for r in _recs():
        if r["meta"]["contradiction"]:
            assert r["meta"]["gold"]["naranjo"]["abstain"] == "contradiction"
            continue
        direct = sum(table[p][v] for p, v in r["meta"]["sampled_items"].items())
        assert r["meta"]["gold"]["naranjo"]["score"] == direct, r["id"]
        cat = "definite" if direct >= 9 else "probable" if direct >= 5 else "possible" if direct >= 1 else "doubtful"
        assert r["meta"]["gold"]["naranjo"]["category_if_forced"] == cat


def test_every_record_verifies_and_marks_are_gone():
    for r in _recs(300, 3):
        assert verify_record(r) == []
        assert "[[" not in r["text"] and "]]" not in r["text"] and "{" not in r["text"]


def test_item_templates_have_exactly_one_span_and_no_names():
    for key, tpls in T.ITEM.items():
        assert key[0] in naranjo.ITEM_PREDICATES
        for t in tpls:
            assert t.count("[[") == 1 and t.count("]]") == 1, t
            assert MARK.match(t).group(1) == "item"
            for name in T.DRUGS + T.CDRUGS + T.EVENTS:
                assert name not in t, (name, t)
    # every value of every item predicate has at least one template
    assert set(T.ITEM) == {(p, v) for p, spec in naranjo.ITEM_PREDICATES.items() for v in spec[1]}


def test_traps_carry_no_label():
    for r in _recs(300, 5):
        spans = {(f["byte_start"], f["byte_end"]) for f in r["facts"]}
        for trap in T.TRAPS:
            stem = SLOT.split(trap)[0]
            if stem and stem in r["text"]:
                i = r["text"].encode().index(stem.encode())
                assert not any(s <= i < e for s, e in spans), trap


def test_links_point_at_same_sentence_drug_and_event():
    for r in _recs(300, 11):
        by = {f["id"]: f for f in r["facts"]}
        for f in r["facts"]:
            if f["predicate"] == "drug_ae_link":
                d, e = by[f["args"]["drugs"][0]], by[f["args"]["events"][0]]
                lo, hi = min(d["byte_start"], e["byte_start"]), max(d["byte_end"], e["byte_end"])
                seg = r["text"].encode()[lo:hi].decode()
                assert f["quote"] in seg and ". " not in seg  # one sentence
                assert (f["polarity"] == "negated") == (d["value"] == "concomitant")


def test_determinism():
    a, b = synth.build(50, 3), synth.build(50, 3)
    assert [r["text_sha256"] for r in a] == [r["text_sha256"] for r in b]


def test_committed_template_file_is_what_the_generator_produces_now():
    """The data file must not go stale when templates change (it did once, during development)."""
    import gzip
    import json

    path = Path(__file__).resolve().parent / "data" / "template.jsonl.gz"
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        stored = [json.loads(next(fh)) for _ in range(200)]
    assert stored == synth.build(200, 106)[:200]


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
            print("ok", name)
