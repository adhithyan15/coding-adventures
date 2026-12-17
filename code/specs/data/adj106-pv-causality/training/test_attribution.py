"""test_attribution.py -- negative controls for the verifier's byte-attribution scan of the template tier.

(run: ``python3 -m pytest -q`` in this directory)

THE RULE (repo owner, 2026-12-16): every sentence or phrase in a training set comes from licensed real text,
a permissive local open-weights model, or the owner.  ``verify_dataset.py`` is the evidence that the rule
holds for the template tier: it traces every byte of every template record to a mined phrase-bank unit, a
declared slot value, or listed glue.  A verifier that has never been seen to fail proves nothing, so each
test below takes a committed record, forges one thing the way an attacker (or a buggy generator) would, and
asserts the *specific* diagnostic.  The forgeries are kept otherwise consistent (text hash, later offsets)
where that matters, so the check under test is the one that catches them.

Forged strings in this file ("FORGED", runs of "x") are test inputs; they are in no tier.

Bypasses found by the ADJ105 security reviews, each closed here from the start:

1. a trusted edit log (one "typo" edit replaced a whole sentence)        -> ``test_bypass1_*``
2. chained edits on one word, part-word typos, too many edits             -> ``test_bypass2_*``
3. dispatch on a self-declared tier or id                                 -> ``test_bypass3_*``
4. dropped / added / relabelled labels                                    -> ``test_bypass4_*``
5. a "real" record not checked against its source                         -> ``test_bypass5_*``

plus slot-fill forgery (``test_slot_*``) and glue forgery (``test_glue_*``).
"""

from __future__ import annotations

import collections
import copy
import gzip
import hashlib
import json
import random
import re
from pathlib import Path

import noise as N
import pytest
import synth
import verify_dataset as V
from common import PREDICATES, dumps
from phrasebank.bank import Bank
from render import TOKEN, layout

DATA = Path(__file__).resolve().parent / "data"
BANK = Bank.load()
IDX = V.BankIndex(BANK)


def _read(name: str) -> list[dict]:
    with gzip.open(DATA / name, "rt", encoding="utf-8") as fh:
        return [json.loads(ln) for ln in fh]


TEMPLATES = _read("template.jsonl.gz")


def scan(r: dict, **kw) -> list[str]:
    return V.scan_template_record(r, IDX, **kw)


def check(r: dict, **kw) -> list[str]:
    return V.check_record(r, None, None, IDX, **kw)[0]


def has(problems: list[str], prefix: str) -> bool:
    return any(p.startswith(prefix) for p in problems)


def pick(pred) -> tuple[dict, int]:
    """A deep copy of the first committed record with a unit satisfying ``pred(record, unit)``, and that unit's index."""
    for r in TEMPLATES:
        for i, u in enumerate(r["provenance"]["units"]):
            if pred(r, u):
                return copy.deepcopy(r), i
    raise AssertionError("no committed record has such a unit")


def unit_text(r: dict, u: dict) -> str:
    return r["text"].encode("utf-8")[u["byte_start"]:u["byte_end"]].decode("utf-8")


def replace_unit_text(r: dict, ui: int, new: str) -> None:
    """Put ``new`` in place of unit ``ui``'s bytes and keep the rest of the record consistent (later units, glue
    and facts shifted; facts inside the unit clamped to it, quotes refreshed; text hash recomputed)."""
    raw = r["text"].encode("utf-8")
    u = r["provenance"]["units"][ui]
    a, b = u["byte_start"], u["byte_end"]
    nb = new.encode("utf-8")
    d = len(nb) - (b - a)
    out = raw[:a] + nb + raw[b:]
    u["byte_end"] = a + len(nb)
    for x in r["provenance"]["units"]:
        if x["byte_start"] >= b:
            x["byte_start"] += d
            x["byte_end"] += d
    for g in r["provenance"]["glue"]:
        if g[0] >= b:
            g[0] += d
            g[1] += d
    for f in r["facts"]:
        if f["byte_start"] >= b:
            f["byte_start"] += d
            f["byte_end"] += d
        elif f["byte_start"] >= a:
            f["byte_start"], f["byte_end"] = a, a + len(nb)
            f["quote"] = nb.decode("utf-8")
    r["text"] = out.decode("utf-8")
    r["text_sha256"] = hashlib.sha256(out).hexdigest()


def pieces_of(r: dict, u: dict):
    """The unit's pieces as the generator laid them out (before its edits)."""
    entry = IDX.by_kind[u["kind"]][u["bank_id"]]
    return layout(entry["pattern"], [f["text"] for f in u["fills"]])[0]


def _unedited(kind: str | None = None, facts: bool | None = None):
    def ok(r, u):
        return (not u["edits"] and u["kind"] != "header" and (kind is None or u["kind"] == kind)
                and (facts is None or bool(u["facts"]) == facts))
    return ok


# ---- the committed data and freshly generated data pass ---------------------------------------------------
def test_every_committed_template_record_is_attributed():
    bad = [(r["id"], p) for r in TEMPLATES for p in [scan(r)] if p]
    assert len(TEMPLATES) == 3000 and not bad, bad[:5]


def test_freshly_generated_records_with_another_seed_are_attributed():
    """The generator holds itself to the verifier's rules on a seed the committed file does not use."""
    recs = synth.build(400, 7, BANK)
    run = {"seed": 7, "n": 400, "noise": "standard", "hard_rate": 0.25, "label_noise": 0.0}
    bad = [(r["id"], p) for r in recs for p in [check(r, template_run=run)] if p]
    assert not bad, bad[:5]
    assert sum(len(u["edits"]) for r in recs for u in r["provenance"]["units"]) > 100  # noise really ran


# ---- bypass 1: the edit log is not trusted ----------------------------------------------------------------
def test_bypass1_a_typo_edit_cannot_replace_a_whole_sentence():
    r, ui = pick(_unedited(facts=False))
    u = r["provenance"]["units"][ui]
    old = unit_text(r, u)
    new = "FORGED " + "x" * 20
    u["edits"] = [{"op": "typo", "at": 0, "before": old, "after": new}]
    replace_unit_text(r, ui, new)
    assert has(scan(r), "edit_rejected:typo_not_a_single_slip"), scan(r)


@pytest.mark.parametrize(("edit", "why"), [
    ({"op": "punct", "at": None, "before": ", ", "after": " FORGED "}, "punct_not_a_noise_edit"),
    ({"op": "abbrev", "at": None, "before": None, "after": "FORGED"}, "abbrev_not_in_bank"),
    ({"op": "rewrite", "at": None, "before": None, "after": "FORGED"}, "unknown_edit_op"),
    ({"op": "typo", "at": None, "before": None, "after": None, "extra": 1}, "edit_fields"),
])
def test_bypass1_only_edits_noise_can_make_are_replayed(edit, why):
    r, ui = pick(lambda r, u: _unedited(facts=False)(r, u) and ", " in unit_text(r, u)
                 and re.search(r"\b[a-z]{6,}\b", unit_text(r, u)))
    u = r["provenance"]["units"][ui]
    t = unit_text(r, u)
    e = dict(edit)
    if e["before"] is None:
        e["before"] = re.search(r"\b[a-z]{6,}\b", t).group(0)
    if e["after"] is None:
        e["after"] = e["before"][0] + e["before"][2] + e["before"][1] + e["before"][3:]
    e["at"] = t.index(e["before"])
    u["edits"] = [e]
    replace_unit_text(r, ui, t[:e["at"]] + e["after"] + t[e["at"] + len(e["before"]):])
    assert has(scan(r), f"edit_rejected:{why}"), scan(r)


def test_bypass1_an_edit_may_not_touch_a_slot_fill_or_a_link_trigger():
    def drug_unit(r, u):
        return (not u["edits"] and u["kind"] == "structural"
                and any(f["slot"] == "DRUG" and re.fullmatch(r"[a-z]{6,}", f["text"]) for f in u["fills"]))
    r, ui = pick(drug_unit)
    u = r["provenance"]["units"][ui]
    pieces = pieces_of(r, u)
    off = 0
    for p in pieces:
        if p.kind == "slot" and re.fullmatch(r"[a-z]{6,}", p.text) and N.whole_word("".join(q.text for q in pieces), off, off + len(p.text)):
            break
        off += len(p.text)
    else:
        pytest.skip("no whole-word drug fill")
    w = p.text
    after = w[0] + w[2] + w[1] + w[3:]
    t = unit_text(r, u)
    u["edits"] = [{"op": "typo", "at": off, "before": w, "after": after}]
    replace_unit_text(r, ui, t[:off] + after + t[off + len(w):])
    assert has(scan(r), "edit_rejected:edit_outside_mined_text"), scan(r)


def test_bypass1_dropping_a_full_stop_must_be_the_units_own_final_stop():
    r, ui = pick(lambda r, u: _unedited(facts=False)(r, u) and ". " in unit_text(r, u)[:-1])
    u = r["provenance"]["units"][ui]
    t = unit_text(r, u)
    at = t.index(". ")
    u["edits"] = [{"op": "punct", "at": at, "before": ".", "after": ""}]
    replace_unit_text(r, ui, t[:at] + t[at + 1:])
    assert has(scan(r), "edit_rejected:punct_not_a_noise_edit"), scan(r)


# ---- bypass 2: no chained edits, whole words only, the generator's own maxima ------------------------------
def test_bypass2_chained_typos_cannot_rewrite_a_word():
    """Each link of the chain is a valid one-letter slip on its own; together they would turn one word into
    another (ADJ105 poc3: "without" -> "with").  An edit may not touch what an earlier edit wrote."""
    r, ui = pick(lambda r, u: _unedited()(r, u) and re.search(r"\b[a-z]{7,}\b", "".join(
        p.text for p in pieces_of(r, u) if p.kind == "bank")))
    u = r["provenance"]["units"][ui]
    t = unit_text(r, u)
    m = next(m for m in re.finditer(r"\b[a-z]{7,}\b", t)
             if all(p.kind == "bank" for p in [_piece_at(pieces_of(r, u), m.start())]))
    w, at = m.group(0), m.start()
    step1 = w[:2] + w[3:]  # drop
    step2 = step1[:2] + step1[3:]  # drop again, inside the stretch the first edit wrote
    assert step1 in N.typo_outputs(w) and step2 in N.typo_outputs(step1)
    u["edits"] = [{"op": "typo", "at": at, "before": w, "after": step1},
                  {"op": "typo", "at": at, "before": step1, "after": step2}]
    replace_unit_text(r, ui, t[:at] + step2 + t[m.end():])
    assert has(scan(r), "edit_rejected:edit_overlaps_an_earlier_edit"), scan(r)


def _piece_at(pieces, at: int):
    off = 0
    for p in pieces:
        if off <= at < off + len(p.text):
            return p
        off += len(p.text)
    return pieces[-1]


def test_bypass2_a_typo_must_be_a_whole_word():
    r, ui = pick(lambda r, u: _unedited()(r, u) and re.search(r"\b[a-z]{8,}\b", unit_text(r, u)))
    u = r["provenance"]["units"][ui]
    t = unit_text(r, u)
    m = re.search(r"\b[a-z]{8,}\b", t)
    frag = m.group(0)[1:]  # the word without its first letter: a "slip" here would hit the first letter
    after = sorted(N.typo_outputs(frag))[0]
    u["edits"] = [{"op": "typo", "at": m.start() + 1, "before": frag, "after": after}]
    replace_unit_text(r, ui, t[:m.start() + 1] + after + t[m.end():])
    assert has(scan(r), "edit_rejected:typo_not_a_whole_word"), scan(r)


def test_bypass2_per_record_edit_limits_are_the_generators_maxima():
    assert N.RECORD_EDIT_LIMITS == {"typo": 3, "abbrev": 2, "punct:full_stop": 2, "punct:comma": 1}
    # one more typo than the generator ever makes, each on a different whole word of mined text
    n = N.RECORD_EDIT_LIMITS["typo"] + 1
    r, ui = pick(lambda r, u: _unedited()(r, u) and len(_bank_words(r, u)) >= n
                 and not any(x["edits"] for x in r["provenance"]["units"]))
    u = r["provenance"]["units"][ui]
    t, edits = unit_text(r, u), []
    for m in reversed(_bank_words(r, u)[:n]):  # right to left, so earlier offsets stay valid
        w = m.group(0)
        a = w[0] + w[2] + w[1] + w[3:]
        if a == w:
            a = w[0] + w[1] + w[1:]
        edits.insert(0, {"op": "typo", "at": m.start(), "before": w, "after": a})
        t = t[:m.start()] + a + t[m.end():]
    shift = 0
    for e in edits:  # re-express each offset in the text as it is when that edit is applied
        e["at"] += shift
        shift += len(e["after"]) - len(e["before"])
    u["edits"] = edits
    replace_unit_text(r, ui, t)
    assert has(scan(r), "edit_rejected:too_many_typo_edits_in_record"), scan(r)


def _bank_words(r, u):
    pieces = pieces_of(r, u)
    text = "".join(p.text for p in pieces)
    return [m for m in re.finditer(r"[A-Za-z]{5,64}", text)
            if N.whole_word(text, m.start(), m.end()) and _piece_at(pieces, m.start()).kind == "bank"
            and m.end() <= _end_of(pieces, _piece_at(pieces, m.start()))]


def _end_of(pieces, target) -> int:
    off = 0
    for p in pieces:
        off += len(p.text)
        if p is target:
            return off
    return off


def test_typo_outputs_cover_every_typo_the_generator_makes():
    rng = random.Random(0)
    for w in ("patient", "discontinued", "reaction", "Hepatitis", "rashes"):
        allowed = N.typo_outputs(w)
        for _ in range(300):
            out, _kind = N.typo_word(w, rng)
            assert out in allowed and out[0] == w[0]


@pytest.mark.parametrize(("edit", "text", "why"), [
    ({"op": "typo", "at": 4, "before": "patient", "after": "pateint"}, "The patient", None),
    ({"op": "typo", "at": 4, "before": "patient", "after": "xatient"}, "The patient", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 4, "before": "patient", "after": "pat"}, "The patient", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 5, "before": "atient", "after": "atinet"}, "The patient", "typo_not_a_whole_word"),
    ({"op": "typo", "at": 4, "before": "pat", "after": "pta"}, "The pat", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 3, "before": "patient", "after": "pateint"}, "The patient", "edit_does_not_apply"),
    ({"op": "typo", "at": True, "before": "patient", "after": "pateint"}, "The patient", "edit_field_types"),
    ({"op": "punct", "at": 11, "before": ".", "after": ""}, "The patient.", None),
    ({"op": "punct", "at": 3, "before": ".", "after": ""}, "The. patient.", "punct_not_a_noise_edit"),
    ({"op": "punct", "at": 3, "before": ", ", "after": " "}, "The, patient", None),
    ({"op": "punct", "at": 3, "before": ", ", "after": ""}, "The, patient", "punct_not_a_noise_edit"),
])
def test_edit_validator(edit, text, why):
    assert N.edit_problem(edit, text, {}) == why


def test_edit_validator_abbreviations_are_bank_defined_and_whole_words():
    ab = {"absolute neutrophil count": {"ANC"}}
    ok = {"op": "abbrev", "at": 4, "before": "absolute neutrophil count", "after": "ANC"}
    assert N.edit_problem(ok, "Low absolute neutrophil count", ab) is None
    assert N.edit_problem(dict(ok, after="ABC"), "Low absolute neutrophil count", ab) == "abbrev_not_in_bank"
    assert N.edit_problem(dict(ok, at=5), "Lowxabsolute neutrophil count", ab) == "edit_does_not_apply"
    glued = {"op": "abbrev", "at": 3, "before": "absolute neutrophil count", "after": "ANC"}
    assert N.edit_problem(glued, "Lowabsolute neutrophil count", ab) == "abbrev_inside_a_word"


def test_the_generator_never_re_edits_its_own_edits():
    """Before this verifier, the generator itself chained typos (45 of the 3000 committed records)."""
    for r in synth.build(300, 11, BANK):
        for u in r["provenance"]["units"]:
            seen: list[tuple[int, int]] = []
            for e in u["edits"]:
                assert not N.overlaps(e["at"], e["at"] + len(e["before"]), seen), (r["id"], u["edits"])
                d = len(e["after"]) - len(e["before"])
                seen = [(s + d, x + d) if s >= e["at"] + len(e["before"]) else (s, x) for s, x in seen]
                seen.append((e["at"], e["at"] + len(e["after"])))


# ---- bypass 3: dispatch is fail-closed --------------------------------------------------------------------
@pytest.mark.parametrize("tier", ["phee", "real_naranjo", "llm_synth", "paraphrase", None])
def test_bypass3_a_template_record_relabelled_to_another_tier_fails(tier):
    r = copy.deepcopy(TEMPLATES[0])
    r["tier"] = tier
    p = check(r)
    assert "template_markers_on_a_non_template_tier" in p, p
    if tier not in V.TIERS:
        assert has(p, "tier_not_allowed"), p


def test_bypass3_a_stripped_template_record_claiming_phee_fails_the_phee_shape():
    r = copy.deepcopy(TEMPLATES[0])
    r.update(tier="phee", id="phee-train-99999", provenance={"source": "mneb/phee", "upstream": "ZhaoyueSun/PHEE",
                                                              "licence": "MIT", "row": 99998})
    assert "phee_id_not_its_row" in check(r)


def test_bypass3_phee_shape_passes_but_the_raw_row_does_not(tmp_path, monkeypatch):
    """With every marker stripped and PHEE's provenance copied, only the raw source can tell: --phee-dir
    re-runs ingest_phee on the row and the record must equal it.  (Without --phee-dir the command line
    fails it unless --allow-unchecked-phee: ``test_round1_poc2_*``.)"""
    import test_phee as TP

    raw_row = TP.rec(TP.AE)
    line = json.dumps(raw_row, ensure_ascii=False) + "\n"
    (tmp_path / "train.jsonl").write_text(line, encoding="utf-8")
    monkeypatch.setattr(V, "PHEE_SHA256", dict(V.PHEE_SHA256, train=hashlib.sha256(line.encode()).hexdigest()))
    monkeypatch.setattr(V, "_PHEE_ROWS", {})
    good = __import__("ingest_phee").convert_record(raw_row, "train", 0, collections.Counter())
    assert V.check_record(good, None, phee_dir=tmp_path)[0] == []
    forged = copy.deepcopy(good)
    forged["text"] = "FORGED" + forged["text"][6:]
    forged["text_sha256"] = hashlib.sha256(forged["text"].encode()).hexdigest()
    assert V.check_record(forged, None)[0] == []  # shape only at the record level; main() adds the source check
    assert V.check_record(forged, None, phee_dir=tmp_path)[0] == ["phee_record_differs_from_source"]
    monkeypatch.setattr(V, "_PHEE_ROWS", {})
    monkeypatch.setattr(V, "PHEE_SHA256", dict(V.PHEE_SHA256, train="0" * 64))
    assert V.check_record(good, None, phee_dir=tmp_path)[0] == ["phee_raw_missing_or_hash_differs"]


def test_bypass3_an_ls_id_runs_the_llm_checks_whatever_the_tier():
    r = copy.deepcopy(TEMPLATES[0])
    r["id"] = "ls-1-00000"
    assert has(check(r), "provenance_"), check(r)


def test_bypass3_a_template_record_without_unit_provenance_fails():
    r = copy.deepcopy(TEMPLATES[0])
    r["provenance"] = {"generator": "synth.py"}
    assert "template_without_unit_provenance" in check(r)


def test_bypass3_the_command_line_counts_a_bad_tier_as_failing(tmp_path):
    r = copy.deepcopy(TEMPLATES[0])
    r["tier"] = "paraphrase"
    p = tmp_path / "template.jsonl"
    p.write_text(dumps(r) + "\n")
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1


# ---- bypass 4: every bank label present, nothing else -----------------------------------------------------
def _drop_fact(r: dict, fid: str) -> None:
    r["facts"] = [f for f in r["facts"] if f["id"] != fid]
    for f in r["facts"]:
        if "args" in f:
            f["args"] = {k: [x for x in v if x != fid] for k, v in f["args"].items()}


def test_bypass4_a_dropped_item_label_is_caught():
    r, ui = pick(lambda r, u: u["kind"] == "item")
    u = r["provenance"]["units"][ui]
    fid = u["facts"][0]
    _drop_fact(r, fid)
    u["facts"] = u["facts"][1:]  # and the unit's own list, so the record is self-consistent
    assert has(check(r), "unit_labels_differ_from_bank"), check(r)
    r2, ui2 = pick(lambda r, u: u["kind"] == "item")
    _drop_fact(r2, r2["provenance"]["units"][ui2]["facts"][0])  # unit list left alone
    assert has(check(r2), "unit_label_missing"), check(r2)


def test_bypass4_a_dropped_entity_label_is_caught():
    r, ui = pick(lambda r, u: u["kind"] == "structural" and len(u["facts"]) >= 3)
    u = r["provenance"]["units"][ui]
    victim = next(fid for fid in u["facts"] if next(f for f in r["facts"] if f["id"] == fid)["predicate"] == "subject_age"
                  ) if any(f["slot"] == "AGE" for f in u["fills"]) else u["facts"][-1]
    _drop_fact(r, victim)
    u["facts"] = [x for x in u["facts"] if x != victim]
    assert has(check(r), "unit_labels_differ_from_bank"), check(r)


def test_bypass4_a_relabelled_item_value_is_caught():
    r, ui = pick(lambda r, u: u["kind"] == "item")
    fid = r["provenance"]["units"][ui]["facts"][0]
    f = next(f for f in r["facts"] if f["id"] == fid)
    f["value"] = next(v for v in sorted(PREDICATES[f["predicate"]]) if v != f["value"])  # still in the vocabulary
    assert has(check(r), "fact_label_differs_from_bank"), check(r)


def test_bypass4_a_moved_item_span_is_caught():
    r, ui = pick(lambda r, u: u["kind"] == "item")
    fid = r["provenance"]["units"][ui]["facts"][0]
    f = next(f for f in r["facts"] if f["id"] == fid)
    f["byte_end"] -= 1  # still inside the unit and a verbatim quote, but not the bank's span
    f["quote"] = r["text"].encode("utf-8")[f["byte_start"]:f["byte_end"]].decode("utf-8", "replace")
    assert has(check(r), "fact_span_differs_from_bank"), check(r)


@pytest.mark.parametrize("kind", ["distractor", "trap", "header"])
def test_bypass4_units_without_item_facts_cannot_carry_a_label(kind):
    r, ui = pick(lambda r, u: u["kind"] == kind and not u["facts"])
    u = r["provenance"]["units"][ui]
    raw = r["text"].encode("utf-8")
    item_pred = next(f for f in r["facts"] if f["predicate"] in V.ITEM_PREDICATES) if any(
        f["predicate"] in V.ITEM_PREDICATES for f in r["facts"]) else None
    f = {"id": "f999", "predicate": item_pred["predicate"] if item_pred else "dechallenge", "polarity": "present",
         "value": item_pred["value"] if item_pred else "positive", "byte_start": u["byte_start"],
         "byte_end": u["byte_end"], "quote": raw[u["byte_start"]:u["byte_end"]].decode("utf-8")}
    r["facts"].append(f)
    assert has(check(r), "fact_without_a_bank_unit"), check(r)  # an unclaimed label
    u["facts"] = ["f999"]
    want = "header_with_fills_edits_or_facts" if kind == "header" else "unit_labels_differ_from_bank"
    assert has(check(r), want), check(r)


def test_bypass4_a_unit_cannot_change_its_kind_to_shed_its_label():
    r, ui = pick(lambda r, u: u["kind"] == "item")
    u = r["provenance"]["units"][ui]
    u["kind"] = "trap"
    for fid in u["facts"]:
        _drop_fact(r, fid)
    u["facts"] = []
    assert has(check(r), "unit_not_in_bank:trap"), check(r)


def test_bypass4_label_noise_fails_unless_allowed_and_then_only_from_the_bank_value():
    r = synth.build(60, 5, BANK, label_noise=1.0)
    rec = next(x for x in r if x["provenance"]["label_noise"]["flipped"])
    run = {"seed": 5, "n": 60, "noise": "standard", "hard_rate": 0.25, "label_noise": 1.0}
    assert has(check(rec, template_run=run), "label_noise_present")
    assert check(rec, allow_label_noise=True, template_run=run) == []
    bad = copy.deepcopy(rec)
    bad["provenance"]["label_noise"]["flipped"][0]["from"] = "FORGED"
    assert has(check(bad, allow_label_noise=True, template_run=run), "label_flip_not_from_bank_value")


# ---- bypass 5: a real record not checked against its source fails ------------------------------------------
def test_bypass5_unchecked_real_records_fail_unless_explicitly_allowed():
    path = str(DATA / "real_naranjo.jsonl.gz")
    assert V.main([path, "--allow-subset"]) == 1
    assert V.main([path, "--allow-unchecked-real", "--allow-subset"]) == 0  # one pinned file: a partial run, said so


def test_bypass5_a_template_record_with_a_real_marker_is_held_to_the_real_check():
    r = copy.deepcopy(TEMPLATES[0])
    r["provenance"]["pmcid"] = "PMC1"
    p, unchecked = V.check_record(r, None, None, IDX)
    assert unchecked is True and "real_markers_on_a_non_real_tier" in p


def test_bypass5_a_real_tier_record_needs_a_real_shape():
    r = copy.deepcopy(_read("real_naranjo.jsonl.gz")[0])
    assert V.real_record_problems(r) == []
    r["provenance"]["pmcid"] = "PMC1; rm -rf"
    del r["provenance"]["canonical_text_sha256"]
    r["provenance"]["units"] = []
    assert V.real_record_problems(r) == ["real_without_valid_pmcid", "real_without_canonical_text_sha256",
                                         "real_with_template_markers"]


# ---- slot fills are declared bank values of the slot's type ---------------------------------------------------
def _fill_unit(slot: str):
    return lambda r, u: not u["edits"] and any(f["slot"] == slot for f in u["fills"])


def _refill(r: dict, ui: int, slot: str, **changes) -> None:
    """Change the first ``slot`` fill of unit ``ui`` and re-render the unit text from the bank pattern, so the
    text agrees with the forged fill (as a forger would make it)."""
    u = r["provenance"]["units"][ui]
    f = next(f for f in u["fills"] if f["slot"] == slot)
    f.update(changes)
    replace_unit_text(r, ui, "".join(p.text for p in pieces_of(r, u)))


def test_slot_free_text_in_a_fill_fails():
    r, ui = pick(_fill_unit("DRUG"))
    _refill(r, ui, "DRUG", text="FORGED")
    assert has(scan(r), "fill_text_differs_from_pair:DRUG"), scan(r)


def test_slot_value_id_must_exist_in_the_bank():
    r, ui = pick(_fill_unit("AE"))
    _refill(r, ui, "AE", value_id="pp-000000000000")
    assert has(scan(r), "fill_not_a_mined_pair:AE"), scan(r)


def test_slot_value_row_must_be_of_the_slots_type():
    r, ui = pick(_fill_unit("IND"))
    wrong = next(v for v in BANK.value_rows if v["slot"] == "ROUTE")
    _refill(r, ui, "IND", value_id=wrong["id"], text=wrong["value"])
    assert has(scan(r), "fill_not_a_declared_value:IND"), scan(r)


def test_slot_value_row_must_have_the_replaced_spans_shape():
    def ok(r, u):
        return _fill_unit("DOSE")(r, u) and u["kind"] == "structural"
    r, ui = pick(ok)
    u = r["provenance"]["units"][ui]
    cur = IDX.values[next(f for f in u["fills"] if f["slot"] == "DOSE")["value_id"]]
    wrong = next(v for v in BANK.value_rows if v["slot"] == "DOSE" and v["shape"] != cur["shape"])
    _refill(r, ui, "DOSE", value_id=wrong["id"], text=wrong["value"])
    assert has(scan(r), "fill_shape_differs:DOSE"), scan(r)


def test_slot_age_must_be_the_mined_value_with_a_sampled_age():
    r, ui = pick(_fill_unit("AGE"))
    f = next(f for f in r["provenance"]["units"][ui]["fills"] if f["slot"] == "AGE")
    _refill(r, ui, "AGE", text=re.sub(r"\d+", "150", f["text"], count=1))
    assert has(scan(r), "fill_age_not_the_value_with_a_sampled_age"), scan(r)
    r2, ui2 = pick(_fill_unit("AGE"))
    f2 = next(f for f in r2["provenance"]["units"][ui2]["fills"] if f["slot"] == "AGE")
    _refill(r2, ui2, "AGE", text=f2["text"] + " FORGED")
    assert has(scan(r2), "fill_age_not_the_value_with_a_sampled_age"), scan(r2)


def test_slot_sex_word_must_be_a_banked_word_of_the_same_kind():
    r, ui = pick(_fill_unit("SEX"))
    f = next(f for f in r["provenance"]["units"][ui]["fills"] if f["slot"] == "SEX")
    assert f["text"] in V.SEX_WORDS[True] | V.SEX_WORDS[False]
    noun = f["text"] in V.SEX_WORDS[True]
    # a banked word, but a pronoun, not one Case.fill picks
    pron = next(v for v in BANK.values["SEX"] if v["value"] in ("he", "she"))
    r1 = copy.deepcopy(r)
    _refill(r1, ui, "SEX", value_id=pron["id"], text=pron["value"])
    assert has(scan(r1), "fill_sex_word"), scan(r1)
    # a banked word of the other kind (an adjective where the mined sentence had a noun, or vice versa)
    swap = next(v for v in BANK.values["SEX"] if v["value"] in V.SEX_WORDS[not noun])
    _refill(r, ui, "SEX", value_id=swap["id"], text=swap["value"])
    assert has(scan(r), "fill_sex_word"), scan(r)


def test_slot_drug_must_be_the_records_own_pair_and_cdrug_another_drug():
    r, ui = pick(_fill_unit("DRUG"))
    other = next(p for p in BANK.pairs if p["id"] != r["meta"]["pair_id"])
    _refill(r, ui, "DRUG", value_id=other["id"], text=other["drug"])
    assert has(scan(r), "fill_pair_differs_from_case:DRUG"), scan(r)
    r2, ui2 = pick(_fill_unit("CDRUG"))
    own = IDX.pairs[r2["meta"]["pair_id"]]
    _refill(r2, ui2, "CDRUG", value_id=own["id"], text=own["drug"])
    assert has(scan(r2), "concomitant_is_the_suspect"), scan(r2)


def test_slot_fills_must_match_the_patterns_slots():
    r, ui = pick(_fill_unit("DRUG"))
    u = r["provenance"]["units"][ui]
    u["fills"].append(dict(u["fills"][0]))
    assert has(scan(r), "fills_differ_from_pattern_slots"), scan(r)
    r2, ui2 = pick(lambda r, u: u["kind"] == "item" and not u["fills"])
    r2["provenance"]["units"][ui2]["fills"] = [{"slot": "DOSE", "value_id": BANK.values["DOSE"][0]["id"],
                                                "text": BANK.values["DOSE"][0]["value"]}]
    assert has(scan(r2), "fills_differ_from_pattern_slots"), scan(r2)


def test_slot_only_entities_outside_structural_sentences():
    item = next(e for e in BANK.item_rows if "{DRUG}" in e["pattern"])
    assert V.fill_problem({"slot": "DOSE", "value_id": "x", "text": "x"}, "item", None, IDX, None) == "slot_not_allowed_in_item:DOSE"
    assert [m.group(1) for m in TOKEN.finditer(item["pattern"])][0] in V.ENTITY_SLOTS


# ---- glue: only a space or a newline between units --------------------------------------------------------
def test_glue_a_listed_separator_replaced_by_words_fails():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["provenance"]["glue"]))
    g = r["provenance"]["glue"][0]
    raw = r["text"].encode("utf-8")
    forged = b" FORGED "
    d = len(forged) - (g[1] - g[0])
    out = raw[:g[0]] + forged + raw[g[1]:]
    for u in r["provenance"]["units"]:
        if u["byte_start"] >= g[1]:
            u["byte_start"] += d
            u["byte_end"] += d
    for h in r["provenance"]["glue"][1:]:
        h[0] += d
        h[1] += d
    for f in r["facts"]:
        if f["byte_start"] >= g[1]:
            f["byte_start"] += d
            f["byte_end"] += d
    g[1], g[2] = g[0] + len(forged), forged.decode()
    r["text"], r["text_sha256"] = out.decode(), hashlib.sha256(out).hexdigest()
    # both independent template checks object: the attribution scan and the regeneration
    assert check(r) == [f"glue_not_listed:{forged.decode()!r}", "template_differs_from_regeneration"], check(r)


def test_glue_a_free_standing_full_stop_is_not_a_separator():
    r = copy.deepcopy(next(x for x in TEMPLATES if " " in [g[2] for g in x["provenance"]["glue"]]))
    g = next(g for g in r["provenance"]["glue"] if g[2] == " ")
    raw = r["text"].encode("utf-8")
    out = raw[:g[0]] + b"." + raw[g[1]:]  # same length: nothing else moves
    g[2] = "."
    r["text"], r["text_sha256"] = out.decode(), hashlib.sha256(out).hexdigest()
    assert has(check(r), "glue_not_listed:'.'"), check(r)


def test_glue_text_appended_after_the_last_unit_is_unattributed():
    r = copy.deepcopy(TEMPLATES[0])
    r["text"] += " FORGED"
    r["text_sha256"] = hashlib.sha256(r["text"].encode()).hexdigest()
    assert "unattributed_bytes_after_last_unit" in check(r)


def test_glue_text_hidden_inside_a_widened_glue_range_fails():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["provenance"]["glue"]))
    g = r["provenance"]["glue"][0]
    raw = r["text"].encode("utf-8")
    out = raw[:g[1]] + b"FORGED " + raw[g[1]:]
    for u in r["provenance"]["units"]:
        if u["byte_start"] >= g[1]:
            u["byte_start"] += 7
            u["byte_end"] += 7
    for h in r["provenance"]["glue"][1:]:
        h[0] += 7
        h[1] += 7
    for f in r["facts"]:
        if f["byte_start"] >= g[1]:
            f["byte_start"] += 7
            f["byte_end"] += 7
    r["text"], r["text_sha256"] = out.decode(), hashlib.sha256(out).hexdigest()
    assert has(check(r), "units_do_not_tile_the_text"), check(r)  # 7 bytes nobody claims
    g[1] += 7
    assert has(check(r), "glue_bytes_differ"), check(r)  # claimed by a glue entry whose text is " "


def test_glue_count_and_shape_are_checked():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["provenance"]["glue"]))
    r["provenance"]["glue"].append([0, 1, " "])
    assert has(scan(r), "glue_count_differs_from_unit_gaps")
    r2 = copy.deepcopy(next(x for x in TEMPLATES if x["provenance"]["glue"]))
    r2["provenance"]["glue"][0] = [True, 2, " "]
    assert has(scan(r2), "glue_malformed")


# ---- the clean-quote field cannot carry text of its own ---------------------------------------------------
def test_meta_edited_items_must_be_the_replayed_clean_quotes():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["meta"]["noise"]["edited_items"]))
    fid = next(iter(r["meta"]["noise"]["edited_items"]))
    r["meta"]["noise"]["edited_items"][fid] = "FORGED"
    assert "meta_edited_items_differ_from_replay" in scan(r)
    r2 = copy.deepcopy(TEMPLATES[0])
    r2["meta"]["noise"]["edited_items"] = {"f0": "FORGED"}
    assert "meta_edited_items_differ_from_replay" in scan(r2)



# ---- security review round 1 (PoCs poc1-poc6): every field closed or recomputed ---------------------------------
PROSE = "FORGED free text in a field the byte scan does not read"  # a test input; in no tier


def test_round1_poc1a_gold_is_recomputed_from_the_facts():
    r = copy.deepcopy(TEMPLATES[0])
    r["meta"]["gold"]["naranjo"].update(category="definite", category_if_forced="definite", score=13, interval=[13, 13])
    assert "meta_gold_differs_from_rulebook" in scan(r)
    r2 = copy.deepcopy(TEMPLATES[0])
    r2["meta"]["gold"]["who_umc"]["category"] = "certain"
    assert "meta_gold_differs_from_rulebook" in scan(r2)


def test_round1_poc1a_sampled_items_and_contradiction_are_recomputed():
    r = copy.deepcopy(next(x for x in TEMPLATES if "rechallenge" in x["meta"]["sampled_items"]))
    v = r["meta"]["sampled_items"]["rechallenge"]
    r["meta"]["sampled_items"]["rechallenge"] = "negative" if v != "negative" else "positive"
    assert "meta_sampled_items_differ_from_item_units" in scan(r)
    r2 = copy.deepcopy(next(x for x in TEMPLATES if x["meta"]["contradiction"] is None and x["meta"]["sampled_items"]))
    r2["meta"]["contradiction"] = sorted(r2["meta"]["sampled_items"])[0]
    assert "meta_contradiction_differs_from_item_units" in scan(r2)
    r3 = copy.deepcopy(next(x for x in TEMPLATES if x["meta"]["contradiction"]))
    assert scan(r3) == []  # a real contradiction recomputes
    r3["meta"]["contradiction"] = None
    assert "meta_contradiction_differs_from_item_units" in scan(r3)
    r4 = copy.deepcopy(TEMPLATES[0])
    r4["meta"]["likely"] = PROSE
    assert "meta_likely_sparse_not_bool" in scan(r4)


@pytest.mark.parametrize("where", ["record", "gold.problems", "contradiction", "ops.word_after", "unit.flags",
                                   "unit.extra", "provenance.extra", "meta.extra", "fact.extra", "fill.extra",
                                   "noise.extra", "ops.extra"])
def test_round1_poc1b_free_text_in_an_unread_field_fails(where):
    r = copy.deepcopy(next(x for x in TEMPLATES if any(o["op"] == "typo" for o in x["meta"]["noise"]["ops"])
                           and any(u["fills"] for u in x["provenance"]["units"])))
    u0, u1 = r["provenance"]["units"][0], next(u for u in r["provenance"]["units"] if u["fills"])
    typo = next(o for o in r["meta"]["noise"]["ops"] if o["op"] == "typo")
    {"record": lambda: r.update(summary=PROSE),
     "gold.problems": lambda: r["meta"]["gold"]["naranjo"].update(problems=[PROSE]),
     "contradiction": lambda: r["meta"].update(contradiction=PROSE),
     "ops.word_after": lambda: typo.update(word_after=PROSE),
     "unit.flags": lambda: u0["flags"].update(note=PROSE),
     "unit.extra": lambda: u0.update(comment=PROSE),
     "provenance.extra": lambda: r["provenance"].update(comment=PROSE),
     "meta.extra": lambda: r["meta"].update(comment=PROSE),
     "fact.extra": lambda: r["facts"][0].update(comment=PROSE),
     "fill.extra": lambda: u1["fills"][0].update(comment=PROSE),
     "noise.extra": lambda: r["meta"]["noise"].update(comment=PROSE),
     "ops.extra": lambda: typo.update(comment=PROSE)}[where]()
    assert scan(r), where


def test_round1_poc1c_split_and_id_are_bound_to_seed_and_index():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["split"] == "train"))
    r["split"] = "test"
    assert "split_not_its_seed_and_index" in scan(r)
    r2 = copy.deepcopy(TEMPLATES[0])
    r2["id"] = "tpl-106-99991"
    assert "id_not_its_seed_and_index" in scan(r2)
    r3 = copy.deepcopy(TEMPLATES[0])
    r3["provenance"]["generator"] = PROSE
    assert "provenance_values" in scan(r3)


def test_round1_noise_ops_must_agree_with_the_replay():
    r = copy.deepcopy(next(x for x in TEMPLATES if any(o["op"] == "distract" for o in x["meta"]["noise"]["ops"])))
    r["meta"]["noise"]["ops"] = [o for o in r["meta"]["noise"]["ops"] if o["op"] != "distract"]
    assert "noise_ops_differ_from_distractor_units" in scan(r)
    r2 = copy.deepcopy(next(x for x in TEMPLATES if any(o["op"] == "typo" for o in x["meta"]["noise"]["ops"])))
    r2["meta"]["noise"]["ops"] = [o for o in r2["meta"]["noise"]["ops"] if o["op"] != "typo"]
    assert "noise_ops_differ_from_replayed_edits" in scan(r2)
    r3 = copy.deepcopy(next(x for x in TEMPLATES if any(u["flags"].get("duplicate_of") for u in x["provenance"]["units"])))
    u = next(u for u in r3["provenance"]["units"] if u["flags"].get("duplicate_of"))
    del u["flags"]["duplicate_of"]
    assert "noise_ops_differ_from_duplicate_units" in scan(r3)
    r4 = copy.deepcopy(next(x for x in TEMPLATES if any(u["flags"].get("initial_cap") for u in x["provenance"]["units"]
                                                         if u["kind"] != "header")))
    u = next(u for u in r4["provenance"]["units"] if u["kind"] != "header" and u["flags"].get("initial_cap"))
    u["flags"]["a_an_fixed"] = True
    assert has(scan(r4), "unit_flags_differ_from_replay")


def test_round1_poc2_a_phee_shaped_forgery_fails_without_phee_dir(tmp_path):
    """The PHEE shape check passes a forgery that copies PHEE's provenance; only the raw row can tell.  Without
    --phee-dir the command line now FAILS every PHEE record unless --allow-unchecked-phee."""
    text = "FORGED drugname caused eventname."
    raw = text.encode()

    def f(word, pred, value=None, fid="f0", **kw):
        a = raw.index(word.encode())
        return {"id": fid, "predicate": pred, "polarity": "present", "value": value, "quote": word,
                "byte_start": a, "byte_end": a + len(word), **kw}
    forged = {"id": "phee-train-02000", "tier": "phee", "split": "train", "text": text,
              "text_sha256": hashlib.sha256(raw).hexdigest(), "meta": {"n_events": 1},
              "facts": [f("drugname", "drug_mention", "suspect", "f0"), f("eventname", "ae_mention", None, "f1"),
                        f("caused", "drug_ae_link", None, "f2", args={"drugs": ["f0"], "events": ["f1"]})],
              "provenance": {"licence": "MIT", "row": 2000, "source": "mneb/phee", "upstream": "ZhaoyueSun/PHEE"}}
    p = tmp_path / "phee_train.jsonl"
    p.write_text(dumps(forged) + "\n")
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1
    assert V.main([str(p), "--allow-unchecked-phee", "--allow-unpinned-files", "--allow-subset"]) == 0  # the explicit, documented opt-out
    # hidden in another tier's file: fails whatever the flags
    q = tmp_path / "template.jsonl"
    q.write_text(dumps(TEMPLATES[0]) + "\n" + dumps(forged) + "\n")
    assert V.main([str(q), "--allow-unchecked-phee", "--allow-unpinned-files", "--allow-subset"]) == 1
    assert V.file_problems(forged, str(q)) == ["record_not_in_its_tiers_file"]
    assert V.file_problems(forged, "phee_test.jsonl.gz") == ["phee_record_not_in_its_splits_file"]
    assert V.file_problems(TEMPLATES[0], "data/template.jsonl.gz") == []


def test_round1_poc3_llm_synth_records_fail_unless_allowed_with_specs(tmp_path):
    """poc3: an llm_synth record with a hand-written sentence appended passed on its self-declared renderer.
    The tier now fails unless --allow-llm-synth, and that flag requires --llm-specs."""
    r = {"id": "ls-106-00000", "tier": "llm_synth", "split": "train", "text": PROSE,
         "text_sha256": hashlib.sha256(PROSE.encode()).hexdigest(), "facts": [], "meta": {},
         "provenance": {"generator": "llm_synth/ingest.py", "renderer_model": "Qwen/Qwen3-8B-GGUF"}}
    assert "llm_synth_not_allowed" in V.check_record(r, None)[0]
    assert "llm_synth_without_specs" in V.check_record(r, None, allow_llm_synth=True)[0]
    p = tmp_path / "llm_synth.jsonl"
    p.write_text(dumps(r) + "\n")
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1
    assert V.main([str(p), "--allow-llm-synth", "--allow-subset"]) == 2


def test_round1_poc4_one_age_one_sex_and_the_generators_word_rule():
    def sex_unit(r, u):
        return u["kind"] == "structural" and not u["edits"] and any(f["slot"] == "SEX" for f in u["fills"])
    opp = {"girl": "boy", "boy": "girl", "man": "woman", "woman": "man", "male": "female", "female": "male"}
    sex_rows = {v["value"]: v["id"] for v in BANK.values["SEX"]}
    r, ui = pick(sex_unit)
    f = next(f for f in r["provenance"]["units"][ui]["fills"] if f["slot"] == "SEX")
    _refill(r, ui, "SEX", value_id=sex_rows[opp[f["text"]]], text=opp[f["text"]])
    assert has(scan(r), "fill_sex_word_differs_from_case"), scan(r)  # the other sex
    # a child noun at an adult age (and vice versa): the generator's own rule is boy/girl iff age < 16
    r2, ui2 = pick(lambda r, u: sex_unit(r, u) and any(f["text"] in ("man", "woman", "boy", "girl") for f in u["fills"]))
    r2["meta"]["case"]["age"] = 89 if r2["meta"]["case"]["age"] < V.CHILD_AGE else 5
    assert has(scan(r2), "fill_sex_word_differs_from_case") or has(scan(r2), "fill_age_differs_from_case")
    # two ages in one record
    r3, ui3 = pick(lambda r, u: u["kind"] == "structural" and not u["edits"] and any(
        f["slot"] == "AGE" and re.search(r"\d", f["text"]) for f in u["fills"]))
    g = next(f for f in r3["provenance"]["units"][ui3]["fills"] if f["slot"] == "AGE")
    age = r3["meta"]["case"]["age"]
    _refill(r3, ui3, "AGE", text=re.sub(r"\d+", str(age + 1 if age < 89 else age - 1), g["text"], count=1))
    assert has(scan(r3), "fill_age_differs_from_case"), scan(r3)
    # a sentence the miner found gendered for the other sex
    r4, _ = pick(lambda r, u: u["kind"] != "header" and IDX.by_kind[u["kind"]][u["bank_id"]].get("gender"))
    r4["meta"]["case"]["sex"] = "m" if r4["meta"]["case"]["sex"] == "f" else "f"
    assert has(scan(r4), "unit_gender_differs_from_case"), scan(r4)
    r5 = copy.deepcopy(TEMPLATES[0])
    r5["meta"]["case"] = {"age": PROSE, "sex": "m"}
    assert "meta_case_malformed" in scan(r5)


def test_round1_poc5_real_records_are_bound_to_the_manifest_without_xml():
    real = _read("real_naranjo.jsonl.gz")[0]
    assert V.real_record_problems(real) == []
    a = copy.deepcopy(real)  # a sentence spliced into the text (text hash refreshed, canonical hash left)
    a["text"] = PROSE + a["text"]
    a["text_sha256"] = hashlib.sha256(a["text"].encode()).hexdigest()
    assert "real_text_differs_from_manifest_canonical_sha256" in V.real_record_problems(a)
    b = copy.deepcopy(real)  # a brand-new "real" record under another id
    b["id"], b["provenance"]["pmcid"] = "case-PMC99999999", "PMC99999999"
    b["text"], b["text_sha256"] = PROSE, hashlib.sha256(PROSE.encode()).hexdigest()
    b["provenance"]["canonical_text_sha256"] = b["text_sha256"]
    assert {"real_id_not_its_pmcid", "real_pmcid_not_in_manifest"} <= set(V.real_record_problems(b))


def test_round1_poc5_the_id_manifest_is_consulted_whatever_the_file_name(tmp_path):
    real = _read("real_naranjo.jsonl.gz")[0]
    p = tmp_path / "renamed.jsonl"
    p.write_text(dumps(real) + "\n")
    assert V.main([str(p), "--allow-unchecked-real", "--allow-unpinned-files", "--allow-subset"]) == 1  # wrong file, and the id set is not the manifest's


def test_round1_poc6_pair_id_and_noise_must_be_bank_values():
    r = copy.deepcopy(TEMPLATES[0])
    r["meta"]["pair_id"] = PROSE
    assert "meta_pair_id_not_a_bank_pair" in scan(r)
    r2 = copy.deepcopy(TEMPLATES[0])
    r2["meta"]["noise"] = PROSE
    assert "meta_noise_malformed" in scan(r2)


# ---- INFO items -------------------------------------------------------------------------------------------
def test_bank_files_must_match_the_manifest(tmp_path, monkeypatch):
    import shutil

    d = tmp_path / "bank"
    shutil.copytree(DATA / "phrasebank", d)
    assert V.bank_integrity(d) == []
    rows = [json.loads(ln) for ln in gzip.open(d / "headers.jsonl.gz", "rt", encoding="utf-8")]
    rows[0]["text"] = PROSE
    with gzip.open(d / "headers.jsonl.gz", "wt", encoding="utf-8") as fh:
        fh.write("".join(json.dumps(x) + "\n" for x in rows))
    assert V.bank_integrity(d) == ["bank_file_sha256_differs:headers.jsonl.gz"]
    forged_bank = V.BankIndex(Bank.load(d))
    assert "bank_file_sha256_differs:headers.jsonl.gz" in V.scan_template_record(TEMPLATES[0], forged_bank)


def test_abbreviation_full_forms_never_start_with_a_stopword():
    from phrasebank.mine import ABBR_STOPWORDS, bank_abbreviations

    assert BANK.abbreviations and all(a["full"].split()[0] not in ABBR_STOPWORDS for a in BANK.abbreviations)
    rows = [{"full": "and albumin", "abbr": "ALB"}, {"full": "albumin", "abbr": "ALB"}]
    assert bank_abbreviations(rows) == rows[1:]


# ---- security review round 2 (PoCs pocA-pocF): regeneration, pinned run, strict container ------------------
RUN = V.pinned_template_run()


def _rename_fact(r: dict, old: str, new: str) -> None:
    for f in r["facts"]:
        if f["id"] == old:
            f["id"] = new
        for k in f.get("args", {}):
            f["args"][k] = [new if x == old else x for x in f["args"][k]]
    for u in r["provenance"]["units"]:
        u["facts"] = [new if x == old else x for x in u["facts"]]
    ei = r["meta"]["noise"]["edited_items"]
    if old in ei:
        ei[new] = ei.pop(old)


def test_round2_the_manifest_pins_one_generator_run_and_reproduce_sh_runs_it():
    assert RUN == {"seed": 106, "n": 3000, "noise": "standard", "hard_rate": 0.25, "label_noise": 0.0}
    sh = (Path(__file__).resolve().parent / "reproduce.sh").read_text()
    assert f"synth.py --n {RUN['n']} --seed {RUN['seed']} --out data/template.jsonl.gz\n" in sh  # other args: defaults
    assert [r["provenance"]["index"] for r in TEMPLATES] == list(range(RUN["n"]))


def test_round2_every_committed_template_record_regenerates_byte_for_byte():
    bad = [r["id"] for r in TEMPLATES[:500] if V.regeneration_problems(r, IDX, RUN)]
    assert not bad, bad[:5]


def test_round2_pocB_prose_in_a_fact_id_fails_regeneration():
    r = copy.deepcopy(next(x for x in TEMPLATES if x["meta"]["noise"]["edited_items"]
                           and any(f["predicate"] == "drug_ae_link" for f in x["facts"])))
    _rename_fact(r, next(iter(r["meta"]["noise"]["edited_items"])), PROSE)
    link = next(f for f in r["facts"] if f["predicate"] == "drug_ae_link")
    _rename_fact(r, link["args"]["drugs"][0], PROSE + " (drug)")
    assert "template_differs_from_regeneration" in check(r)


@pytest.mark.parametrize("what", ["float score", "bool flag", "likely", "sparse", "hard_rate", "at_index"])
def test_round2_pocC_pocE_values_only_regeneration_binds(what):
    r = copy.deepcopy(next(x for x in TEMPLATES if any(o["op"] in ("distract", "duplicate")
                                                       and "at_index" in o for o in x["meta"]["noise"]["ops"])))
    {"float score": lambda: r["meta"]["gold"]["naranjo"].update(score=float(r["meta"]["gold"]["naranjo"]["score"])),
     "bool flag": lambda: r["provenance"]["units"][0]["flags"].update(initial_cap=1),
     "likely": lambda: r["meta"].update(likely=not r["meta"]["likely"]),
     "sparse": lambda: r["meta"].update(sparse=not r["meta"]["sparse"]),
     "hard_rate": lambda: r["provenance"].update(hard_rate=0.1234567890123456),
     "at_index": lambda: next(o for o in r["meta"]["noise"]["ops"] if "at_index" in o).update(
         at_index=int.from_bytes(b"more hidden prose in a position field", "big"))}[what]()
    assert "template_differs_from_regeneration" in check(r), what


def test_round2_pocC4_meta_case_without_an_age_or_sex_word_is_bound_by_regeneration():
    r = copy.deepcopy(next(x for x in TEMPLATES if not any(
        f["slot"] in ("AGE", "SEX") for u in x["provenance"]["units"] for f in u["fills"])))
    r["meta"]["case"] = {"age": 50 if r["meta"]["case"]["age"] != 50 else 30,
                         "sex": "m" if r["meta"]["case"]["sex"] == "f" else "f"}
    assert not has(scan(r), "fill_") and not has(scan(r), "unit_gender")  # nothing in the text to contradict it
    assert "template_differs_from_regeneration" in check(r)


def test_round2_pocE_the_seed_and_index_are_the_pinned_runs():
    r = copy.deepcopy(TEMPLATES[0])
    seed = int.from_bytes(PROSE.encode(), "big")
    r["provenance"]["seed"], r["id"] = seed, f"tpl-{seed}-00000"
    assert "template_seed_not_the_pinned_run" in check(r)
    for idx in (RUN["n"], -1, True, 3.0):
        r2 = copy.deepcopy(TEMPLATES[0])
        r2["provenance"]["index"] = idx
        assert "template_index_outside_pinned_run" in check(r2), idx
    assert V.regeneration_problems(TEMPLATES[0], IDX, None) == ["template_run_missing_from_manifest"]


def test_round2_pocC_strict_json_lines():
    line = dumps(TEMPLATES[1]) + "\n"
    assert V.parse_line(line) == (TEMPLATES[1], [])
    dup = '{"text":"' + PROSE + '",' + line[1:]
    assert V.parse_line(dup) == (None, ["json_duplicate_key"])
    for const in ("NaN", "Infinity", "-Infinity"):
        assert V.parse_line('{"a":' + const + "}\n") == (None, ["json_non_finite_number"])
    assert V.parse_line('{"id":' + "9" * 5000 + "}\n") == (None, ["json_value_error"])  # not an uncaught ValueError
    assert V.parse_line(json.dumps(TEMPLATES[1]) + "\n")[1] == ["line_not_canonical_json"]  # spaces after separators
    assert V.parse_line(dumps(TEMPLATES[1]))[1] == ["line_not_canonical_json"]  # no newline
    assert V.parse_line(dumps(TEMPLATES[1]) + " \n")[1] == ["line_not_canonical_json"]
    assert V.parse_line("[1]\n") == (None, ["not_an_object"])


def test_round2_pocC5_a_huge_integer_fails_its_line_not_the_run(tmp_path, capsys):
    p = tmp_path / "template.jsonl"
    p.write_text(dumps(TEMPLATES[3]) + "\n" + '{"id":' + "9" * 5000 + "}\n")
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1
    out = capsys.readouterr().out
    assert "json_value_error" in out and "2 examples" in out and "1 failing" in out


def test_round2_pocC6_duplicate_ids_fail_within_and_across_files(tmp_path, capsys):
    p = tmp_path / "template.jsonl"
    p.write_text(dumps(TEMPLATES[4]) + "\n")
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 0
    p.write_text((dumps(TEMPLATES[4]) + "\n") * 3)
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1
    assert capsys.readouterr().out.count("duplicate_id") == 2
    q = tmp_path / "again" / "template.jsonl"
    q.parent.mkdir()
    p.write_text(dumps(TEMPLATES[4]) + "\n")
    q.write_text(dumps(TEMPLATES[4]) + "\n")
    assert V.main([str(p), str(q), "--allow-unpinned-files", "--allow-subset"]) == 1


def _gz_member(payload: bytes, *, fname: bytes | None = None, comment: bytes | None = None,
               extra: bytes | None = None) -> bytes:
    import struct
    import zlib

    flg = (0x08 if fname is not None else 0) | (0x10 if comment is not None else 0) | (0x04 if extra is not None else 0)
    hdr = b"\x1f\x8b\x08" + bytes([flg]) + struct.pack("<I", 0) + b"\x00\xff"
    if extra is not None:
        sub = b"CW" + struct.pack("<H", len(extra)) + extra
        hdr += struct.pack("<H", len(sub)) + sub
    if fname is not None:
        hdr += fname + b"\x00"
    if comment is not None:
        hdr += comment + b"\x00"
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    return hdr + c.compress(payload) + c.flush() + struct.pack("<II", zlib.crc32(payload), len(payload))


def test_round2_pocD_gzip_framing_is_the_writers_own():
    payload = (dumps(TEMPLATES[0]) + "\n").encode()
    name, lim = "template.jsonl.gz", 10**8
    assert V.gunzip_strict(_gz_member(payload, fname=b"template.jsonl"), name, lim) == (payload, [])
    assert V.gunzip_strict(_gz_member(payload), name, lim) == (payload, [])
    committed = (DATA / name).read_bytes()
    assert V.gunzip_strict(committed, name, lim)[1] == []
    prose = PROSE.encode()
    for bad in (_gz_member(payload, comment=prose), _gz_member(payload, extra=prose),
                _gz_member(payload, fname=prose)):
        assert V.gunzip_strict(bad, name, lim) == (None, ["gzip_header_fields"])
    assert V.gunzip_strict(committed + _gz_member(b"", comment=prose), name, lim) == (
        None, ["gzip_extra_member_or_trailing_bytes"])
    assert V.gunzip_strict(committed + prose, name, lim) == (None, ["gzip_extra_member_or_trailing_bytes"])
    assert V.gunzip_strict(committed[:-4], name, lim) == (None, ["gzip_truncated"])
    flipped = bytearray(_gz_member(payload))
    flipped[-8] ^= 1
    assert V.gunzip_strict(bytes(flipped), name, lim) == (None, ["gzip_checksum"])


def test_round2_pocD_the_cli_fails_a_smuggling_gzip_and_any_unpinned_file(tmp_path):
    d = tmp_path / "data"
    d.mkdir()
    p = d / "template.jsonl.gz"
    p.write_bytes((DATA / "template.jsonl.gz").read_bytes() + _gz_member(b"", comment=PROSE.encode()))
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 1
    assert V.file_pin_problems("template.jsonl.gz", p.read_bytes()) == ["file_sha256_differs_from_manifest"]
    assert V.file_pin_problems("template.jsonl.gz", (DATA / "template.jsonl.gz").read_bytes()) == []
    assert V.file_pin_problems("extra.jsonl.gz", b"") == ["file_not_in_manifest"]


def test_round2_bank_hashes_are_of_the_bytes_bank_load_parsed_stats_json_included(tmp_path):
    import shutil

    assert set(BANK.file_sha256) == set(json.loads((DATA / "manifest.json").read_text())["phrasebank_sha256"])
    assert IDX.integrity == []
    d = tmp_path / "bank"
    shutil.copytree(DATA / "phrasebank", d)
    (d / "stats.json").write_text((d / "stats.json").read_text() + " ")
    assert V.bank_integrity(Bank.load(d)) == ["bank_file_sha256_differs:stats.json"]
    assert V.bank_integrity(d) == ["bank_file_sha256_differs:stats.json"]


def test_round2_pocA_real_search_metadata_is_pinned_offline():
    import extract_real

    assert V.REAL_CUTOFF == extract_real.CUTOFF and V.REAL_META_FIELDS == extract_real.INDEX_META_FIELDS
    real = _read("real_naranjo.jsonl.gz")[0]
    assert V.real_record_problems(real) == []
    for k, v in [("title", PROSE), ("doi", PROSE), ("journal", PROSE), ("pubType", "case-report; " + PROSE),
                 ("firstPublicationDate", "2023 " + PROSE), ("title", None)]:
        r = copy.deepcopy(real)
        r["provenance"][k] = v
        assert "real_provenance_metadata_differs_from_manifest" in V.real_record_problems(r), k
    r = copy.deepcopy(real)
    r["provenance"]["firstPublicationDate"] = "2023 " + PROSE
    assert "real_publication_date_not_a_date_before_cutoff" in V.real_record_problems(r)


def test_round2_real_stats_must_be_the_manifests_bytes(monkeypatch):
    monkeypatch.setattr(V, "_REAL_STATS", {})
    assert V.real_stats() is not None
    m = copy.deepcopy(V.manifest())
    m["aux_sha256"]["real_naranjo_stats.json"] = "0" * 64
    monkeypatch.setattr(V, "manifest", lambda: m)
    monkeypatch.setattr(V, "_REAL_STATS", {})
    assert V.real_stats() is None
    assert "real_stats_missing_or_unreadable" in V.real_record_problems(_read("real_naranjo.jsonl.gz")[0])


# ---- review of #21710 (LOW): pocG / pocH / pocI ---------------------------------------------------------
# Each PoC is run the way the reviewer ran it: the FULL command (default arguments, every data/*.jsonl.gz) on a
# self-contained copy of training/ + rulebook/.  To keep it fast the copy's template.jsonl.gz holds the first few
# committed records (re-pinned in the copy's manifest); everything else is the committed bytes.
ADJ106 = Path(__file__).resolve().parent.parent


@pytest.fixture
def tree(tmp_path):
    import shutil

    dst = tmp_path / "tree"
    ign = shutil.ignore_patterns("__pycache__", ".pytest_cache", "raw")
    shutil.copytree(ADJ106 / "training", dst / "training", ignore=ign)
    shutil.copytree(ADJ106 / "rulebook", dst / "rulebook", ignore=ign)
    # The silver tier's verifier reads the benchmark manifest (PMCIDs and DOIs only) to prove no silver record
    # is a benchmark case; without it every silver record fails closed (``silver_benchmark_manifest_unreadable``).
    (dst / "benchmark").mkdir()
    shutil.copy2(ADJ106 / "benchmark" / "MANIFEST.json", dst / "benchmark" / "MANIFEST.json")
    t = dst / "training"
    keep = "".join(gzip.open(DATA / "template.jsonl.gz", "rt", encoding="utf-8").readlines()[:3])
    _write_pinned(t, "template.jsonl.gz", keep)
    return t


def _write_pinned(t: Path, name: str, text: str) -> None:
    """Write data/<name> as gzip.GzipFile does (the verifier's container rule) and re-pin it in the copy's manifest."""
    p = t / "data" / name
    with gzip.GzipFile(p, "wb", mtime=0) as gz:
        gz.write(text.encode("utf-8"))
    m = json.loads((t / "data" / "manifest.json").read_text())
    m["files_sha256"][name] = hashlib.sha256(p.read_bytes()).hexdigest()
    (t / "data" / "manifest.json").write_text(json.dumps(m, indent=1, sort_keys=True) + "\n")


def _full_command(t: Path, *extra: str) -> tuple[int, str]:
    import subprocess
    import sys

    files = sorted(str(p) for p in (t / "data").glob("*.jsonl.gz"))
    r = subprocess.run([sys.executable, "verify_dataset.py", *files, "--allow-unchecked-real", "--allow-unchecked-phee",
                        "--allow-unchecked-silver", *extra],
                       cwd=t, capture_output=True, text=True, timeout=600)
    return r.returncode, r.stdout + r.stderr


def test_round3_the_copied_tree_verifies(tree):
    code, out = _full_command(tree)
    assert code == 0, out[-2000:]
    assert " 0 failing" in out


@pytest.mark.parametrize("what", ["extra_bank_table", "phee_stats_edited", "stray_data_file", "hidden_file", "symlink"])
def test_round3_pocG_every_file_under_data_is_pinned(tree, what):
    """pocG: an extra phrase-bank table, prose in data/phee_stats.json and a stray data/extra.jsonl were never read or
    pinned, so the full command passed.  Now the data directory is closed and phee_stats.json is in aux_sha256."""
    d = tree / "data"
    rec = dumps({"id": "x", "text": PROSE, "label": "probable"}) + "\n"
    if what == "extra_bank_table":
        with gzip.GzipFile(d / "phrasebank" / "extra_sentences.jsonl.gz", "wb", mtime=0) as gz:
            gz.write(rec.encode())
        want = "data_tree:file_not_pinned_by_manifest:'phrasebank/extra_sentences.jsonl.gz'"
    elif what == "phee_stats_edited":
        st = json.loads((d / "phee_stats.json").read_text())
        st["note"] = PROSE
        (d / "phee_stats.json").write_text(json.dumps(st, indent=1))
        want = "data_tree:aux_sha256_differs:'phee_stats.json'"
    elif what == "stray_data_file":
        (d / "extra.jsonl").write_text(rec)
        want = "data_tree:file_not_pinned_by_manifest:'extra.jsonl'"
    elif what == "hidden_file":
        (d / "phrasebank" / ".notes").write_text(rec)
        want = "data_tree:file_not_pinned_by_manifest:'phrasebank/.notes'"
    else:
        (d / "phrasebank" / "link.jsonl.gz").symlink_to(d / "phrasebank" / "pairs.jsonl.gz")
        want = "data_tree:symlink:'phrasebank/link.jsonl.gz'"
    code, out = _full_command(tree)
    assert code == 1 and want in out, out[-2000:]
    assert "phee_stats.json" in json.loads((d / "manifest.json").read_text())["aux_sha256"]


def test_round3_pocI_a_deleted_pinned_file_fails(tree):
    """pocI: deleting real_naranjo.jsonl.gz and phee_test.jsonl.gz (both pinned) still gave 0 failing."""
    (tree / "data" / "real_naranjo.jsonl.gz").unlink()
    (tree / "data" / "phee_test.jsonl.gz").unlink()
    code, out = _full_command(tree)
    assert code == 1, out[-2000:]
    assert "FAIL: pinned file(s) not checked: ['phee_test.jsonl.gz', 'real_naranjo.jsonl.gz']" in out
    assert "data_tree:pinned_file_missing:'real_naranjo.jsonl.gz'" in out
    assert "real ids differ from data/real_naranjo_stats.json" in out  # the manifest pins the real tier: checked anyway


def test_round3_pocI_a_pinned_file_left_off_the_command_line_fails(tree):
    import subprocess
    import sys

    files = sorted(str(p) for p in (tree / "data").glob("*.jsonl.gz") if "phee_test" not in p.name)
    args = [sys.executable, "verify_dataset.py", *files, "--allow-unchecked-real", "--allow-unchecked-phee",
            "--allow-unchecked-silver"]
    r = subprocess.run(args, cwd=tree, capture_output=True, text=True, timeout=600)
    assert r.returncode == 1 and "FAIL: pinned file(s) not checked: ['phee_test.jsonl.gz']" in r.stdout
    r = subprocess.run([*args, "--allow-subset"], cwd=tree, capture_output=True, text=True, timeout=600)
    assert r.returncode == 0 and "WARN: pinned file(s) not checked" in r.stdout  # the explicit, documented opt-out


def test_round3_the_real_id_check_runs_whenever_the_manifest_pins_the_real_tier(tree):
    """Only the template file given, no real file and no --allow-subset: the real ids are still checked (and the
    missing pinned files fail)."""
    import subprocess
    import sys

    r = subprocess.run([sys.executable, "verify_dataset.py", str(tree / "data" / "template.jsonl.gz")], cwd=tree,
                       capture_output=True, text=True, timeout=600)
    assert r.returncode == 1 and "real ids differ from data/real_naranjo_stats.json" in r.stdout


def _lookalike_phee(r: dict) -> int:
    n = 0
    for f in r["facts"]:
        for i, e in enumerate(f.get("phee_events", [])):
            f["phee_events"][i] = float(e)
            n += 1
    return n


def test_round3_pocH_phee_source_comparison_is_by_dumps_bytes(monkeypatch):
    """pocH: 1 and 1.0 (and true) are == in Python, so verify_phee_source let a bit ride in a number's type.  The raw
    row and its conversion are stubbed with the committed record itself (the source re-derivation is exercised end to
    end by ``test_round3_pocH_full_command_with_raw_sources`` when the raw files are present)."""
    import ingest_phee

    r = _read("phee_train.jsonl.gz")[0]
    split, row = r["split"], r["provenance"]["row"]
    monkeypatch.setattr(V, "_PHEE_ROWS", {("RAW", split): ["{}"] * (row + 1)})
    monkeypatch.setattr(ingest_phee, "convert_record", lambda *a: copy.deepcopy(r))
    assert V.verify_phee_source(r, Path("RAW")) == []
    forged = copy.deepcopy(r)
    assert _lookalike_phee(forged) > 0 and forged == r  # equal under Python ==, different bytes
    assert V.verify_phee_source(forged, Path("RAW")) == ["phee_record_differs_from_source"]


@pytest.mark.parametrize("edit,want", [
    (lambda r: r["meta"].update(total_checked=1), "record_differs_from_recomputation:meta"),
    (lambda r: r["meta"].update(n_items=float(r["meta"]["n_items"])), "record_differs_from_recomputation:meta"),
    (lambda r: r["facts"][0].update(byte_start=float(r["facts"][0]["byte_start"])), "facts_differ_from_recomputation"),
])
def test_round3_pocH_real_recomputation_is_compared_by_dumps_bytes(edit, want):
    real = _read("real_naranjo.jsonl.gz")[0]
    assert V.recomputation_problems(copy.deepcopy(real), real) == []
    forged = copy.deepcopy(real)
    edit(forged)
    assert forged == real and dumps(forged) != dumps(real)
    assert V.recomputation_problems(real, forged) == [want]


# the raw sources are not committed; by default they are looked for in the sibling data worktree
RAW = Path(__import__("os").environ.get(
    "ADJ106_RAW_DIR", str(ADJ106.parents[4] / "adj106-data" / "code" / "specs" / "data" / "adj106-pv-causality" / "training" / "raw")))


@pytest.mark.skipif(not (RAW / "epmc").is_dir() or not (RAW / "phee").is_dir(),
                    reason="raw sources (ADJ106_RAW_DIR with epmc/ and phee/) not present")
def test_round3_pocH_full_command_with_raw_sources(tree):
    """pocH end to end, exactly as the reviewer ran it: float / int look-alikes in phee_train and the real tier,
    manifest re-pinned, full command with --xml-dir and --phee-dir."""
    import subprocess
    import sys

    def rw(name, fn):
        recs = [json.loads(ln) for ln in gzip.open(tree / "data" / name, "rt", encoding="utf-8")]
        for r in recs[:5]:
            fn(r)
        _write_pinned(tree, name, "".join(dumps(r) + "\n" for r in recs))
    rw("phee_train.jsonl.gz", _lookalike_phee)
    rw("real_naranjo.jsonl.gz", lambda r: r["meta"].update(total_checked=1, n_items=float(r["meta"]["n_items"])))
    files = sorted(str(p) for p in (tree / "data").glob("*.jsonl.gz"))
    r = subprocess.run([sys.executable, "verify_dataset.py", *files, "--xml-dir", str(RAW / "epmc"), "--phee-dir", str(RAW / "phee")],
                       cwd=tree, capture_output=True, text=True, timeout=3600)
    assert r.returncode == 1
    assert "phee_record_differs_from_source" in r.stdout and "record_differs_from_recomputation:meta" in r.stdout


def test_round4_an_unreadable_directory_under_data_fails(tree, monkeypatch):
    """os.walk skips a directory it cannot list unless ``onerror`` is set, which would hide unpinned files inside it.
    (Running as root ignores mode 000, so the listing error is simulated.)"""
    import os

    import verify_dataset as vd

    real_walk = os.walk

    def walk_with_error(top, *a, **kw):
        err = PermissionError(13, "Permission denied", str(Path(top) / "locked"))
        if kw.get("onerror"):
            kw["onerror"](err)
        yield from real_walk(top, *a, **kw)

    monkeypatch.setattr(vd.os, "walk", walk_with_error)
    probs = vd.data_tree_problems(tree / "data")
    assert any(p.startswith("data_tree:unreadable:") for p in probs), probs
