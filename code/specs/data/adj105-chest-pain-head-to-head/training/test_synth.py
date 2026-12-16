"""test_synth.py -- independent checks on the template tier (run: python3 -m pytest -q).

The generator labels by construction, so the dangerous failure is a *systematic* one: a
key->fact map that drifts (it happened once in phase 1: fragments were numbered before being
shuffled; every byte range was exact and ~90% of labels named the wrong predicate).  Byte
verification cannot see that.  These tests re-derive each label by a second route: the unit
that carries a fact names its bank entry, and both mining classifiers, re-run on that entry's
sentence *now*, must state the same (predicate, polarity) at the same characters.
"""

from __future__ import annotations

import collections
import gzip
import hashlib
from pathlib import Path

import pytest

import synth
from phrasebank import concepts, cues
from phrasebank.bank import Bank
from verify_dataset import scan_template_record

HERE = Path(__file__).resolve().parent
BANK = Bank.load()


@pytest.fixture(scope="module")
def recs() -> list[dict]:
    out, _ = synth.build_templates(500, 7, BANK)
    return out


def test_every_label_rederives_from_its_bank_sentence(recs):
    bad = []
    for r in recs:
        edited = {e["fact"]: e["clean_quote"] for e in r["meta"]["noise"]["edited"]}
        for u in r["provenance"]["units"]:
            entry = BANK.by_id[u["bank_id"]]
            reading = cues.classify(entry["text"])
            a_cells = {(f.predicate, f.polarity, f.start, f.end) for f in reading.facts}
            b_cells = concepts.predicates(entry["text"])
            for fi, bj in u["facts"]:
                f, e = r["facts"][fi], entry["facts"][bj]
                if (f["predicate"], f["polarity"], e["start"], e["end"]) not in a_cells:
                    bad.append((r["id"], "classifier_A", f["predicate"], f["quote"]))
                if f["predicate"] != "unmapped" and (f["predicate"], f["polarity"]) not in b_cells:
                    bad.append((r["id"], "classifier_B", f["predicate"], f["quote"]))
                clean = edited.get(fi, f["quote"])
                if clean != entry["text"][e["start"]:e["end"]]:
                    bad.append((r["id"], "quote", clean, entry["text"][e["start"]:e["end"]]))
    assert not bad, bad[:5]


def test_every_record_passes_the_verifier_and_the_provenance_scan(recs):
    from verify_dataset import check_record

    for r in recs:
        assert check_record(r, None, BANK)[0] == [], r["id"]
        assert scan_template_record(r, BANK) == [], r["id"]


def test_no_mapped_fact_outside_the_target(recs):
    """The realiser may drop a target fact it cannot carry; it may never add a rulebook fact."""
    for r in recs:
        target = {tuple(t.rsplit("|", 1)) for t in r["meta"]["target"]}
        for f in r["facts"]:
            if f["predicate"] != "unmapped":
                assert (f["predicate"], f["polarity"]) in target, (r["id"], f["predicate"], f["polarity"])


def test_contradictions_carry_both_claims_in_two_sections(recs):
    n = 0
    for r in recs:
        groups = collections.defaultdict(list)
        for f in r["facts"]:
            if f.get("contradiction_group"):
                groups[f["contradiction_group"]].append(f)
        if r["meta"]["contradiction"]:
            n += 1
            assert r["meta"]["style"] == "contradiction"
            assert groups, r["id"]
        for fs in groups.values():
            assert {f["source_section"] for f in fs} == {"section_1", "section_2"}, r["id"]
    assert n >= 10


def test_noise_none_makes_no_text_edit():
    out, _ = synth.build_templates(60, 11, BANK, noise="none")
    for r in out:
        assert r["meta"]["noise"]["ops"] == []
        assert all(not u["flags"].get("edits") for u in r["provenance"]["units"])


def test_naive_posterior_is_recomputed_from_realised_facts(recs):
    for r in recs[:100]:
        present = {f["predicate"] for f in r["facts"] if f["polarity"] == "present" and f["predicate"] != "unmapped"}
        assert r["meta"]["naive_posterior"] == round(synth.naive_posterior(present), 4)


def test_determinism():
    a, _ = synth.build_templates(40, 3, BANK)
    b, _ = synth.build_templates(40, 3, BANK)
    assert [r["text_sha256"] for r in a] == [r["text_sha256"] for r in b]


def test_committed_template_file_regenerates_byte_for_byte(tmp_path):
    committed = HERE / "data" / "templates.jsonl.gz"
    recs, _ = synth.build_templates(3000, 105, BANK)
    synth.write_records(tmp_path / "t.jsonl.gz", recs)
    with gzip.open(committed, "rb") as a, gzip.open(tmp_path / "t.jsonl.gz", "rb") as b:
        assert hashlib.sha256(a.read()).hexdigest() == hashlib.sha256(b.read()).hexdigest()
