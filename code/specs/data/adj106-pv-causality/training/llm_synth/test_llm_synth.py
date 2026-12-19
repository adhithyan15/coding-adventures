"""test_llm_synth.py -- the llm_synth tier: specs, classifier calibration, ingest, verifier controls.

(run: ``python3 -m pytest -q`` in this directory)

A checker that has never been seen to reject proves nothing, so most of this file is negative
controls: each takes a good record, breaks exactly one thing, re-seals the text hash and byte offsets
so that *only* the targeted check can fire, and asserts the verifier reports it.

The "good" records come from ``fixtures.py``: renderer-shaped outputs **built by program from mined
real sentences** (no model was run and no Claude-written prose is involved).  The fixture renderer
name is added to ``ls_checks.ALLOWED_RENDERERS`` in-process for the duration of these tests only; the
committed registry (``llm.ALLOWED_RENDERERS``) lists open-weights local models and nothing else.
"""

from __future__ import annotations

import collections
import copy
import gzip
import json
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent / "rulebook"))

import fixtures as FX  # noqa: E402
import ingest as I_  # noqa: E402
import ls_checks as C  # noqa: E402
import make_specs as M  # noqa: E402
import naranjo  # noqa: E402
import pytest  # noqa: E402
import verify_dataset as V  # noqa: E402
from common import char_to_byte_offsets, dumps, sha256_hex  # noqa: E402
from llm import ALLOWED_RENDERERS  # noqa: E402
from phrasebank.bank import Bank  # noqa: E402

SPECS = {json.loads(ln)["spec_id"]: json.loads(ln) for ln in (HERE / "specs.jsonl").read_text().splitlines()}
PROMPT_SHA = sha256_hex((HERE / "prompt.md").read_bytes())
MODEL = FX.FIXTURE_MODEL


@pytest.fixture(autouse=True)
def _fixture_renderer(monkeypatch):
    monkeypatch.setattr(C, "ALLOWED_RENDERERS", frozenset({MODEL}))


def _build_good() -> list[dict]:
    bank = Bank.load()
    old = C.ALLOWED_RENDERERS
    C.ALLOWED_RENDERERS = frozenset({MODEL})
    try:
        out: list[dict] = []
        for s in list(SPECS.values())[:800]:
            for k in range(4):
                o = FX.build_output(s, bank, random.Random(k))
                if o is None:
                    break
                rec, _ = I_.ingest_one(s, o, json.dumps(o).encode(), MODEL, PROMPT_SHA)
                if rec is not None:
                    out.append(o)
                    break
            if len(out) >= 12:
                break
        return out
    finally:
        C.ALLOWED_RENDERERS = old


OUTPUTS = _build_good()


# ---- specs -------------------------------------------------------------------------------------
def test_committed_specs_are_what_the_generator_produces_now():
    fresh = M.build(200, 106)
    stored = list(SPECS.values())
    assert stored[:200] == fresh
    assert len(SPECS) == 2000
    assert all(s["spec_id"].startswith("ls-106-") for s in stored)


def test_prompt_hash_file_matches_prompt():
    want = (HERE / "prompt.sha256").read_text().split()[0]
    assert sha256_hex((HERE / "prompt.md").read_bytes()) == want


def test_spec_hash_binds_every_field_and_gold_is_the_rulebooks():
    for s in list(SPECS.values())[:300]:
        assert M.spec_hash(s) == s["spec_sha256"]
        t = copy.deepcopy(s)
        t["patient"]["age"] += 1
        assert M.spec_hash(t) != s["spec_sha256"]
        facts = [{"predicate": f["predicate"], "polarity": f["polarity"], "value": f["value"]} for f in s["facts"]]
        g = naranjo.assess_naranjo(facts)
        assert (g["score"], g["category"], g["abstain"]) == (s["gold"]["naranjo"]["score"], s["gold"]["naranjo"]["category"],
                                                              s["gold"]["naranjo"]["abstain"])


def test_buckets_balanced_and_rare_values_present():
    specs = list(SPECS.values())
    cats = collections.Counter(s["gold"]["naranjo"]["category"] for s in specs)
    assert {k: cats[k] for k in ("definite", "probable", "possible", "doubtful", None)} == dict.fromkeys(
        ("definite", "probable", "possible", "doubtful", None), 400)
    ab = collections.Counter(s["gold"]["naranjo"]["abstain"] for s in specs)
    assert ab["key_fact_not_reported"] > 250 and ab["no_subject"] > 40 and ab["contradiction"] == 0
    vals = collections.Counter((p, v) for s in specs for p, v in s["naranjo_items"].items())
    for key in M.RARE:
        assert vals[key] >= 200, key  # each rare value in at least 10% of specs
    # every closed-vocabulary value of every item occurs, as does not_reported
    for p, vs in M.VALUES.items():
        for v in [*vs, "not_reported"]:
            assert vals[(p, v)] > 0, (p, v)


def test_not_reported_items_have_no_fact_and_clinical_coherence():
    for s in SPECS.values():
        preds = {f["predicate"] for f in s["facts"]}
        for p in s["not_reported"]:
            assert p not in preds
        it = s["naranjo_items"]
        if it["rechallenge"] in ("positive", "negative"):
            assert it["dechallenge"] == "positive"
        if it["temporal_sequence"] != "compatible":
            assert not preds & {"time_to_onset", "duration"}


def test_renderer_view_hides_gold_and_scale_words():
    for s in list(SPECS.values())[:400]:
        v = M.render_view(s)
        blob = json.dumps(v)
        assert "gold" not in v and "bucket" not in v and "naranjo_items" not in v
        assert C.leakage(blob) == [], (s["spec_id"], C.leakage(blob))
        assert [f["fact_id"] for f in v["facts"]] == [f["id"] for f in s["facts"]]


# ---- classifier calibration (template tier = labels exact by construction) -----------------------
def test_item_classifier_agrees_with_template_tier():
    path = HERE.parent / "data" / "template.jsonl.gz"
    n = bad = 0
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        for ln in fh:
            for f in json.loads(ln)["facts"]:
                if f["predicate"] in C.ITEMS:
                    n += 1
                    bad += C.classify_item(f["predicate"], f["quote"])[0] != f["value"]
    assert n > 1000 and bad / n < 0.15, (n, bad)  # mined sentences: A and B agreed when mined, so residual bad = noise edits


@pytest.mark.parametrize("pred,quote,want", [
    ("dechallenge", "The rash resolved completely within five days of stopping the drug", "positive"),
    ("dechallenge", "Despite withdrawal of the drug the eruption persisted", "negative"),
    ("dechallenge", "After stopping the drug there was no improvement", "negative"),
    ("dechallenge", "The drug was continued throughout the admission", "not_done"),
    ("rechallenge", "On re-exposure the same rash returned within two days", "positive"),
    ("rechallenge", "He was restarted on the drug without any recurrence", "negative"),
    ("rechallenge", "Rechallenge was deliberately avoided", "not_done"),
    ("alternative_causes", "Sepsis could not be excluded as a contributing cause", "present"),
    ("alternative_causes", "A full work-up found no other cause", "absent"),
    ("drug_level_toxic", "The trough level was above the therapeutic range", "toxic"),
    ("drug_level_toxic", "The serum level was within the therapeutic range", "not_toxic"),
    ("placebo_given", "A placebo did not provoke the reaction", "no_reaction"),
    ("placebo_given", "Placebo administration produced the same rash", "reaction_recurred"),
    ("temporal_sequence", "The swelling started three days after the first dose", "compatible"),
    ("temporal_sequence", "The rash was present for weeks before the drug was started", "incompatible"),
    ("objective_evidence", "No biopsy or test could confirm the reaction", "no"),
    ("prior_literature_reports", "The reaction has been described in several published reports", "yes"),
])
def test_classifier_cases(pred, quote, want):
    assert C.classify_item(pred, quote)[0] == want


def test_classifier_refuses_ambiguous_and_cueless_quotes():
    assert C.classify_item("dechallenge", "The patient was seen in clinic")[0] is None
    assert C.classify_item("temporal_sequence", "It began after the dose but before the second one")[0] is None


# ---- ingest --------------------------------------------------------------------------------------
def test_fixture_builder_yields_good_outputs_and_records_the_gap():
    assert len(OUTPUTS) >= 10
    bank = Bank.load()
    unbuildable = [s for s in list(SPECS.values())[:300] if FX.build_output(s, bank, random.Random(0)) is None]
    assert len(unbuildable) > 100  # rare item values have no mined sentence: the local renderer's job


def _ingest(o: dict):
    return I_.ingest_one(SPECS[o["spec_id"]], o, json.dumps(o).encode(), MODEL, PROMPT_SHA)


def test_every_fixture_ingests_and_records_provenance():
    for o in OUTPUTS:
        rec, why = _ingest(o)
        assert why == [] and rec["tier"] == "llm_synth" and rec["id"].startswith("ls-")
        assert rec["provenance"]["raw_output_sha256"] == sha256_hex(json.dumps(o).encode())
        assert rec["provenance"]["spec_sha256"] == SPECS[o["spec_id"]]["spec_sha256"]
        assert rec["provenance"]["prompt_sha256"] == PROMPT_SHA and rec["split"] == I_.split_of(rec["id"])


def test_repeated_quote_takes_the_first_occurrence_and_says_so():
    o = copy.deepcopy(OUTPUTS[0])
    lit = next(f["must_contain"] for f in SPECS[o["spec_id"]]["facts"] if f["predicate"] == "drug_mention" and f["value"] == "suspect")
    # the suspect drug already occurs on the first line and in the link sentence
    rec, why = _ingest(o)
    assert why == [] and max(rec["meta"]["quote_occurrences"].values(), default=1) >= 1
    fid = next(f["id"] for f in SPECS[o["spec_id"]]["facts"] if f["predicate"] == "drug_mention" and f["value"] == "suspect")
    assert rec["meta"]["quote_occurrences"].get(fid, 1) >= 2
    assert next(f for f in rec["facts"] if f["id"] == fid)["byte_start"] == o["text"].index(lit)


def _first(pred):
    return next(f["id"] for f in SPECS[OUTPUTS[0]["spec_id"]]["facts"] if f["predicate"] == pred)


@pytest.mark.parametrize("name", ["missing", "extra", "not_in_text", "leak", "sex", "age", "inside_word", "item_contradiction"])
def test_ingest_rejects(name):
    o = copy.deepcopy(OUTPUTS[0])
    spec = SPECS[o["spec_id"]]
    sex = spec["patient"]["sex"]
    if name == "missing":
        o["quotes"].pop(_first("drug_ae_link"))
        want = "missing_quote:"
    elif name == "extra":
        o["quotes"]["f99"] = o["text"].split("\n")[0]
        want = "extra_quote:f99"
    elif name == "not_in_text":
        o["quotes"][_first("ae_mention")] = "zzz-not-there"
        want = "quote_not_in_text:"
    elif name == "leak":
        o["text"] += "\nThis was a definite reaction."
        want = "leak:definite"
    elif name == "sex":
        o["text"] += "\nHe was well." if sex == "female" else "\nShe was well."
        want = "sex_inconsistent:"
    elif name == "age":
        o["text"] += "\nHer sister is 51 years old."
        want = "age_inconsistent:"
    elif name == "inside_word":
        o["text"] = "management\n" + o["text"]
        o["quotes"][_first("subject_sex")] = "man"  # first occurrence is inside "management"
        want = "quote_first_occurrence_inside_a_word:"
    else:
        item = next(f for f in spec["facts"] if f["predicate"] in M.VALUES)
        other = {"yes": "no", "no": "yes", "positive": "negative", "negative": "positive", "present": "absent", "absent": "present",
                 "compatible": "incompatible", "toxic": "not_toxic", "not_toxic": "toxic", "not_done": "positive"}[item["value"]]
        bank = Bank.load()
        alt = next((e for e in bank.items.get((item["predicate"], other), [])), None)
        if alt is None:
            pytest.skip("no mined sentence for the contrast value")
        o["quotes"][item["id"]] = alt["pattern"].replace("{DRUG}", "x").replace("{AE}", "y")
        o["text"] += "\n" + o["quotes"][item["id"]]
        want = "quote_contradicts_value:"
    rec, why = _ingest(o)
    assert rec is None and any(w.startswith(want) for w in why), (name, why)


def test_run_level_rejections(tmp_path):
    good = json.dumps(OUTPUTS[0])
    spec = json.loads(json.dumps(SPECS[OUTPUTS[0]["spec_id"]]))
    lines = ["not json", json.dumps({"spec_id": "nope", "text": "x", "quotes": {}}), good, good]
    p = tmp_path / "o.jsonl"
    p.write_text("\n".join(lines))
    recs, log = I_.run({spec["spec_id"]: spec}, [p], MODEL, PROMPT_SHA)
    assert [x["reasons"] for x in log] == [["bad_json"], ["unknown_spec_id"], [], ["duplicate_output_for_spec"]]
    assert len(recs) == 1
    tampered = copy.deepcopy(spec)
    tampered["patient"]["age"] += 1
    recs, log = I_.run({spec["spec_id"]: tampered}, [p], MODEL, PROMPT_SHA)
    assert log[2]["reasons"] == ["spec_sha256_mismatch"] and not recs


def test_split_is_sha256_of_spec_id_80_10_10():
    c = collections.Counter(I_.split_of(sid) for sid in SPECS)
    assert abs(c["train"] / 2000 - 0.8) < 0.03 and abs(c["validation"] / 2000 - 0.1) < 0.025 and abs(c["test"] / 2000 - 0.1) < 0.025


def test_renderer_registry_is_local_open_weights_only():
    assert ALLOWED_RENDERERS and all(("Qwen3" in r or "Phi-4" in r) for r in ALLOWED_RENDERERS)
    assert not any("claude" in r.lower() or "anthropic" in r.lower() for r in ALLOWED_RENDERERS)
    rec = I_.ingest_one(SPECS[OUTPUTS[0]["spec_id"]], OUTPUTS[0], json.dumps(OUTPUTS[0]).encode(), "claude-whatever", PROMPT_SHA)[0]
    assert rec is None  # the in-process fixture name is the only extra; an arbitrary model name is refused


# ---- verifier negative controls (tier llm_synth) ------------------------------------------------
def reseal(rec: dict, old: str | None = None, new: str | None = None, extra: str = "") -> dict:
    """Apply a text edit, then recompute the hash and every span so that only content checks can fire."""
    r = copy.deepcopy(rec)
    text = r["text"]
    if old is not None:
        text = text.replace(old, new, 1)
        for f in r["facts"]:
            f["quote"] = f["quote"].replace(old, new, 1)
    text += extra
    r["text"] = text
    r["text_sha256"] = sha256_hex(text.encode())
    for f in r["facts"]:
        c0 = text.index(f["quote"])
        ((f["byte_start"], f["byte_end"]),) = char_to_byte_offsets(text, [(c0, c0 + len(f["quote"]))])
    return r


def good_records() -> list[dict]:
    return [_ingest(o)[0] for o in OUTPUTS]


def check(rec, specs=None):
    return V.check_record(rec, None, specs, allow_llm_synth=True)[0]


def test_good_records_pass_only_when_allowed_and_with_specs():
    for r in good_records():
        assert check(r, SPECS) == []
        assert check(r) == ["llm_synth_without_specs"]  # --allow-llm-synth needs --llm-specs
        assert V.check_record(r, None, SPECS)[0] == ["llm_synth_not_allowed"]  # off by default


CONTROLS = {
    "quote_not_in_text": (lambda r: {**r, "facts": [{**r["facts"][0], "quote": "zzz-not-there"}, *r["facts"][1:]]}, "quote_bytes"),
    "leakage_word": (lambda r: reseal(r, extra="\nThis is a probable adverse reaction."), "leak:probable"),
    "leakage_naranjo": (lambda r: reseal(r, extra="\nNaranjo assessment was done."), "leak:naranjo"),
    "wrong_sex": (lambda r: reseal(r, extra="\nHe recovered." if "woman" in r["text"] else "\nShe recovered."), "sex_inconsistent"),
    "wrong_split": (lambda r: {**r, "split": "test" if r["split"] != "test" else "train"}, "split_not_bound_to_spec_id"),
    "missing_renderer_model": (lambda r: {**r, "provenance": {**r["provenance"], "renderer_model": ""}}, "provenance_renderer_model"),
    "claude_renderer_model": (lambda r: {**r, "provenance": {**r["provenance"], "renderer_model": "claude-sonnet"}}, "provenance_renderer_model"),
    "bad_prompt_sha": (lambda r: {**r, "provenance": {**r["provenance"], "prompt_sha256": "abc"}}, "provenance_prompt_sha256"),
    "gold_tampered": (lambda r: {**r, "meta": {**r["meta"], "gold": {**r["meta"]["gold"], "who_umc": {"category": "certain", "rule": 6, "problems": []}}}},
                      "gold_not_recomputable"),
    "wrong_tier_id": (lambda r: {**r, "id": "tpl-1"}, "id_prefix"),
}


@pytest.mark.parametrize("name", CONTROLS)
def test_verifier_negative_controls(name):
    mut, want = CONTROLS[name]
    problems = check(mut(copy.deepcopy(good_records()[0])))
    assert any(want in p for p in problems), (name, problems)


def test_not_reported_item_gets_a_fact_is_caught():
    r = copy.deepcopy(good_records()[0])
    r["meta"]["not_reported"] = [*r["meta"]["not_reported"], next(f["predicate"] for f in r["facts"] if f["predicate"] in M.VALUES)]
    assert any("not_reported_item_has_a_fact" in p for p in check(r))


def test_spec_binding_controls():
    g = good_records()[0]
    r = copy.deepcopy(g)
    r["facts"][-1] = {**r["facts"][-1], "predicate": "drug_ae_link" if r["facts"][-1]["predicate"] != "drug_ae_link" else "ae_mention"}
    assert "facts_differ_from_spec" in check(r, SPECS)
    r2 = copy.deepcopy(g)
    r2["provenance"]["spec_sha256"] = "0" * 64
    assert "spec_sha256" in check(r2, SPECS)
    assert "no_spec_for_record" in check(g, {})


def test_dataset_cli_accepts_the_fixture_tier(tmp_path, monkeypatch):
    p = tmp_path / "llm_synth.jsonl"  # the tier's own file name (verify_dataset.TIER_FILES)
    # canonical lines (verify_dataset.parse_line); the fixture file is not in data/manifest.json, so it is unpinned
    p.write_text("".join(dumps(r) + "\n" for r in good_records()))
    specs = str(HERE / "specs.jsonl")
    assert V.main([str(p), "--allow-llm-synth", "--llm-specs", specs, "--allow-unpinned-files", "--allow-subset"]) == 0
    assert V.main([str(p), "--allow-llm-synth", "--llm-specs", specs, "--allow-subset"]) == 1  # not the manifest's bytes
    assert V.main([str(p), "--llm-specs", specs, "--allow-unpinned-files", "--allow-subset"]) == 1  # not allowed by default
    assert V.main([str(p), "--allow-llm-synth", "--allow-subset"]) == 2  # allowed only against specs
    bad = good_records()
    bad[0] = reseal(bad[0], extra="\nA probable case.")
    p.write_text("".join(dumps(r) + "\n" for r in bad))
    assert V.main([str(p), "--allow-llm-synth", "--llm-specs", specs, "--allow-unpinned-files", "--allow-subset"]) == 1


# --- negative controls added after the security review: invisible / look-alike characters ---

def test_charset_gate_rejects_zero_width_and_homoglyphs():
    import ls_checks

    hidden = "The drug was disc​ontinued and the rash res​olved."
    assert ls_checks.charset_problems(hidden, []) == ["non_ascii_or_control_in_text"]
    cyrillic_o = "The drug was discоntinued."
    assert ls_checks.charset_problems(cyrillic_o, []) == ["non_ascii_or_control_in_text"]
    assert ls_checks.charset_problems("Plain ASCII.\nSecond line.", [{"id": "f1", "quote": "Plain"}]) == []
    assert ls_checks.charset_problems("ok", [{"id": "f1", "quote": "bi‮di"}]) == ["non_ascii_or_control_in_quote:f1"]


def test_charset_gate_survives_lone_surrogates():
    import ls_checks

    assert ls_checks.charset_problems("A man \ud800 had a rash.", []) == ["non_ascii_or_control_in_text"]
    assert ls_checks.charset_problems("ok", [{"id": ascii("\ud800x"), "quote": "\udfff"}]) == [
        "non_ascii_or_control_in_quote:'\\ud800x'"]
