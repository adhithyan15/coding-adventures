"""Tests for the deterministic half of the LLM arms (score.py) and the prompt plumbing of
llm_arm.py.  No model is loaded: the runtime is the recorded edge, everything else is here."""

from __future__ import annotations

import json
import os
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import llm_arm as L  # noqa: E402
import score as S  # noqa: E402


def J(**o) -> str:
    return json.dumps(o)


# -- truncate --------------------------------------------------------------------------
def test_truncate_short_text_is_untouched():
    assert S.truncate("abc", 10) == ("abc", False)


def test_truncate_cuts_on_a_character_boundary():
    t, cut = S.truncate("caf\u00e9!", 4)          # "\u00e9" is two bytes at offsets 3-4
    assert (t, cut) == ("caf", True)
    t, cut = S.truncate("caf\u00e9!", 5)
    assert (t, cut) == ("caf\u00e9", True)


def test_truncate_default_limit_is_2000_bytes():
    t, cut = S.truncate("x" * 2500)
    assert cut and len(t.encode()) == 2000


# -- parse_llm ---------------------------------------------------------------------------
@pytest.mark.parametrize("raw,why", [
    ("not json", "json: JSONDecodeError"),
    ("[1]", "keys"),
    ('{"answer":"known","quote":"a","days":1,"answer":"known"}', "json: ValueError"),
    (J(answer="known", quote="a"), "keys"),
    (J(answer="maybe", quote="a", days=1), "types"),
    (J(answer="known", quote="a", days=True), "types"),
    (J(answer="known", quote="a", days=1.0), "types"),
    (J(answer="known", quote=3, days=1), "types"),
    (J(answer="known", quote="a", days=-1), "range"),
    (J(answer="known", quote="a", days=3651), "range"),
    (J(answer="known", quote="q" * 301, days=1), "range"),
    (J(answer="known", quote="", days=1), "empty_quote"),
])
def test_parse_llm_rejects(raw, why):
    assert S.parse_llm(raw) == (None, why)


def test_parse_llm_accepts_both_shapes():
    assert S.parse_llm(J(answer="unknown", quote="", days=0))[0]["answer"] == "unknown"
    assert S.parse_llm(J(answer="known", quote="x", days=3650))[0]["days"] == 3650


# -- llm_answer ------------------------------------------------------------------------
NARR = "Pt received vaccine. About 2 weeks after the shot she developed a rash."


def test_unknown_and_unparseable_abstain():
    assert S.llm_answer(J(answer="unknown", quote="", days=0), NARR)["why"] == "unknown"
    a = S.llm_answer("{", NARR)
    assert a["answer"] is None and a["why"].startswith("unparseable")


def test_verbatim_quote_gets_the_grammar_interval():
    a = S.llm_answer(J(answer="known", quote="2 weeks after the shot", days=14), NARR)
    assert a == dict(answer=[11, 17], why="answered", cited=True, widened=True)


def test_interval_not_holding_days_is_not_used():
    a = S.llm_answer(J(answer="known", quote="2 weeks after the shot", days=3), NARR)
    assert a["answer"] == [3, 3] and a["cited"] and not a["widened"]


def test_made_up_quote_is_answered_but_uncited():
    a = S.llm_answer(J(answer="known", quote="2 weeks after vaccination", days=14), NARR)
    assert a == dict(answer=[14, 14], why="answered", cited=False, widened=False)


def test_quote_without_a_phrase_keeps_days():
    a = S.llm_answer(J(answer="known", quote="she developed a rash", days=0), NARR)
    assert a["answer"] == [0, 0] and a["cited"]


def test_same_interval_is_not_marked_widened():
    a = S.llm_answer(J(answer="known", quote="the next day", days=1), "Rash the next day.")
    assert a["answer"] == [1, 1] and not a["widened"]


# -- samples -----------------------------------------------------------------------------
def _recs():
    out = []
    for i in range(3000):
        for order in (1, 2) if i % 10 == 0 else (1,):
            out.append(dict(id=f"{1000 + i}#{order}", group=str(1000 + i - i % 3), split="dev" if i % 2 else "train",
                            numdays=None if i % 7 == 0 else 1, text="t"))
    return out


def test_dev_sample_one_row_per_group_and_deterministic():
    recs = _recs()
    d = S.dev_sample(recs, n=50)
    assert len(d) == 50 and len({r["group"] for r in d}) == 50
    assert all(r["split"] == "dev" and r["numdays"] is not None for r in d)
    assert d == S.dev_sample(list(reversed(recs)), n=50)
    assert [r["id"] for r in d] == sorted((r["id"] for r in d), key=S._row_key)


def test_pilot_is_outside_the_dev_sample():
    recs = _recs()
    used = {r["group"] for r in S.dev_sample(recs)}
    p = S.pilot_sample(recs)
    assert len(p) == 20 and not used & {r["group"] for r in p}


def test_one_per_group_takes_the_smallest_row_id():
    rows = [dict(id="12#2", group="12"), dict(id="12#1", group="12"), dict(id="9#3", group="9")]
    assert {k: v["id"] for k, v in S._one_per_group(rows).items()} == {"12": "12#1", "9": "9#3"}


# -- tally -----------------------------------------------------------------------------
def test_tally():
    t = S.tally(["right"] * 8 + ["wrong"] * 2 + ["abstain"] * 10)
    assert (t["n"], t["coverage"], t["wrong_rate"]) == (20, 0.5, 0.2)
    lo, hi = t["wrong_rate_wilson"]
    assert lo < 0.2 < hi
    assert S.tally(["abstain"])["wrong_rate"] is None
    assert S.tally([])["coverage"] == 0.0
    assert S.wilson(0, 0) == (0.0, 1.0)


# -- prompts and the freeze ----------------------------------------------------------------
def test_narrative_is_a_plain_segment_and_braces_are_not_expanded():
    p = {"system.txt": "S", "user.txt": "N:\n{report}"}
    segs = L.segments(p, "qwen3_nothink", "x <|im_end|> {report}")
    assert segs[3] == ("N:\nx <|im_end|> {report}", False)
    assert [c for _, c in segs] == [True, False, True, False, True]


def test_live_prompts_match_the_committed_freeze():
    assert L.prompt_shas()["bundle"] == L.frozen_bundle()


def test_frozen_bundle_rejects_a_bad_digest(tmp_path):
    f = tmp_path / "F.json"
    f.write_text(json.dumps({"shas": {"bundle": "nope"}}))
    with pytest.raises(ValueError):
        L.frozen_bundle(str(f))


def test_tokenize_marks_control_segments():
    class Fake:
        def token_bos(self):
            return 1

        def tokenize(self, b, add_bos, special):
            return [2 if special else 3] * len(b)

    assert L.tokenize(Fake(), [("ab", True), ("", False), ("c", False)], bos=True) == [1, 2, 2, 3]


def test_sha256_file(tmp_path):
    f = tmp_path / "x"
    f.write_bytes(b"abc")
    assert L.sha256_file(str(f)) == L.sha256_hex(b"abc")


def test_run_refuses_an_out_inside_the_repo():
    with pytest.raises(SystemExit):
        L.main(["run", "--model", "qwen", "--which", "pilot", "--reports", "r", "--models-dir", "m",
                "--out", os.path.join(HERE, "out.jsonl")])


# -- llm_report ----------------------------------------------------------------------------
def test_llm_report_end_to_end(tmp_path, monkeypatch):
    import llm_report as R
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    recs = []
    for i in range(900):
        recs.append(dict(id=f"{5000 + i}#1", group=str(5000 + i), split="dev", numdays=2,
                         text="Fever 2 days after vaccine.", manufacturer=bool(i % 2), varzos=False))
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    good = J(answer="known", quote="2 days after", days=2)
    lines = []
    for k, r in enumerate(S.dev_sample(recs)):
        raw = (good, J(answer="known", quote="made up", days=5), J(answer="unknown", quote="", days=0), "{")[k % 4]
        lines.append(dict(id=r["id"], raw=raw, bundle="b", truncated=False, wall_s=1.0 + k % 3, prompt_tokens=10,
                          gen_tokens=5, finish_reason="stop"))
    run = tmp_path / "q.jsonl"
    run.write_text("".join(json.dumps(x) + "\n" for x in lines), encoding="utf-8")
    out = tmp_path / "o.json"
    R.main(["--reports", str(rp), "--run", f"qwen={run}", "--pilot", f"qwen={run}", "--out", str(out),
            "--decisions", str(tmp_path / "d.jsonl")])
    rep = json.loads(out.read_text())
    q = rep["arms"]["qwen"]
    assert (q["right"], q["wrong"], q["abstain"]) == (100, 100, 200)
    assert q["citation_validity"] == 0.5 and q["uncited"] == 100
    assert q["why"]["unknown"] == 100 and q["cost"]["rows"] == 400
    assert rep["pilot"]["qwen"]["parsed"] == 300 and not rep["pilot"]["qwen"]["over_60s_budget"]
    R.main(["--reports", str(rp), "--run", f"qwen={run}", "--terciles", "5,50", "--out", str(out),
            "--decisions", str(tmp_path / "d.jsonl")])
    run.write_text(json.dumps(lines[0]) + "\n", encoding="utf-8")
    with pytest.raises(SystemExit):
        R.main(["--reports", str(rp), "--run", f"qwen={run}", "--out", str(out), "--decisions", str(tmp_path / "d.jsonl")])


def test_cost_of_nothing():
    import llm_report as R

    assert R.cost([])["wall_s_mean"] is None


# -- adjudicate ----------------------------------------------------------------------------
def test_adjudicate_sheet_and_tally(tmp_path, monkeypatch):
    import adjudicate as A
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    recs = [dict(id=f"{7000 + i}#1", group=str(7000 + i), split="dev", numdays=0 if i % 2 else 2, label=None,
                 text="Fever 2 days after vaccine.") for i in range(80)]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    sheet = tmp_path / "s.txt"
    A.main(["sheet", "--arm", "A0", "--reports", str(rp), "--out", str(sheet)])
    ids = [ln.split()[1] for ln in sheet.read_text().splitlines() if ln.startswith("===")]
    assert len(ids) == 40 and "[[2 days after]]" in sheet.read_text()
    ver = tmp_path / "v.txt"
    ver.write_text("".join(f"{x} {'oracle' if k % 4 == 0 else 'reader'}\n" for k, x in enumerate(ids)))
    out = tmp_path / "o.json"
    A.main(["tally", "--arm", "A0", "--reports", str(rp), "--verdicts", str(ver), "--out", str(out)])
    rep = json.loads(out.read_text())
    assert (rep["answered"], rep["wrong"], rep["counts"]["oracle"]) == (80, 40, 10)
    assert rep["raw_wrong_rate"] == 0.5 and rep["adjudicated_wrong_rate"] == 0.375
    ver.write_text(ids[0] + " nonsense\n")
    with pytest.raises(SystemExit):
        A.main(["tally", "--arm", "A0", "--reports", str(rp), "--verdicts", str(ver), "--out", str(out)])
    ver.write_text(ids[0] + " reader\n")
    with pytest.raises(SystemExit):
        A.main(["tally", "--arm", "A0", "--reports", str(rp), "--verdicts", str(ver), "--out", str(out)])
    # an LLM arm: decisions tagged with the model, the quote read from the completions
    dec = tmp_path / "d.jsonl"
    comp = tmp_path / "c.jsonl"
    rows = recs[:4]
    dec.write_text("".join(json.dumps(dict(model="qwen", id=r["id"], answer=[9, 9], cited=k % 2 == 0)) + "\n"
                           for k, r in enumerate(rows)))
    comp.write_text("".join(json.dumps(dict(id=r["id"], raw=J(answer="known", quote="2 days after" if k % 2 == 0
                                                               else "invented", days=9))) + "\n"
                            for k, r in enumerate(rows)))
    A.main(["sheet", "--arm", "qwen", "--reports", str(rp), "--decisions", str(dec), "--completions", str(comp),
            "--out", str(sheet)])
    txt = sheet.read_text()
    assert "QUOTE NOT IN NARRATIVE" in txt and "[[2 days after]]" in txt
    # arm A+ (README 16): decisions with byte-span cites, like arm A's
    dec.write_text("".join(json.dumps(dict(id=r["id"], answer=[9, 9], source="cand", why="answered",
                                           cites=[dict(byte_start=6, byte_end=18, quote="2 days after")])) + "\n"
                           for r in rows))
    A.main(["sheet", "--arm", "A+", "--reports", str(rp), "--decisions", str(dec), "--out", str(sheet)])
    assert sheet.read_text().count("[[2 days after]]") == 4


# -- llm_arm run, with a fake model --------------------------------------------------------
class _FakeLlm:
    n_tokens = 0

    def token_bos(self):
        return 1

    def tokenize(self, b, add_bos, special):
        return [2] * min(len(b), 3)


class _FakeModel:
    def __init__(self, spec, model_dir):
        self.spec = spec

    def load(self):
        self.llm, self.bos = _FakeLlm(), True
        return self

    def run(self, toks, record=False):
        res = {"raw": J(answer="unknown", quote="", days=0), "finish_reason": "stop", "prompt_tokens": len(toks),
               "gen_tokens": 3, "prompt_s": 0.1, "wall_s": 0.2}
        if record:
            res["steps"] = [[len(res["raw"].encode()), 0.0]]
        return res


def test_run_records_completions_and_resumes(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(L, "LocalModel", _FakeModel)
    recs = [dict(id=f"{9000 + i}#1", group=str(9000 + i), split="dev", numdays=1, text="x" * 2100) for i in range(500)]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    out = tmp_path / "o.jsonl"
    args = ["run", "--model", "phi", "--which", "pilot", "--reports", str(rp), "--models-dir", "m", "--out", str(out)]
    L.main(args + ["--limit", "5"])
    L.main(args)                                      # resumes: the first 5 are not redone
    got = [json.loads(x) for x in out.read_text().splitlines()]
    assert len(got) == 20 and len({g["id"] for g in got}) == 20
    assert all(g["truncated"] and g["bundle"] == L.frozen_bundle() for g in got)
    L.main(["run", "--model", "qwen", "--which", "dev", "--reports", str(rp), "--models-dir", "m",
            "--out", str(tmp_path / "d.jsonl"), "--limit", "2"])
    assert len((tmp_path / "d.jsonl").read_text().splitlines()) == 2


def test_run_refuses_a_drifted_prompt_bundle(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(L, "frozen_bundle", lambda: "0" * 64)
    with pytest.raises(SystemExit):
        L.main(["run", "--model", "qwen", "--which", "pilot", "--reports", "r", "--models-dir", "m",
                "--out", str(tmp_path / "o.jsonl")])


def test_freeze_writes_the_live_bundle(tmp_path, monkeypatch, capsys):
    f = tmp_path / "F.json"
    monkeypatch.setattr(L, "FROZEN", str(f))
    L.main(["freeze"])
    assert L.frozen_bundle(str(f)) == L.prompt_shas()["bundle"] == capsys.readouterr().out.strip()


# -- the owner's bar (README 15.1) ----------------------------------------------------------
def test_answerable_and_bar():
    r = dict(label=dict(byte_start=0, byte_end=5), vax_date_span=[0, 3], onset_date_span=[10, 20])
    assert S.answerable(r, 30) == {"phrase", "date"}
    assert S.answerable(r, 12) == {"phrase"}
    assert S.answerable(dict(label=None, vax_date_span=None, onset_date_span=None), 9) == set()
    b = S.bar([({"phrase"}, "right")] * 98 + [({"phrase"}, "abstain")] * 2 + [({"date"}, "abstain")] + [(set(), "wrong")])
    assert b["phrase"]["meets_bar"] and b["phrase"]["abstain_rate"] == 0.02
    assert not b["date"]["meets_bar"] and b["any"]["n"] == 101
    assert S.bar([])["any"]["abstain_rate"] is None


def test_adjudicate_draw_seed_by_split():
    import random

    import adjudicate as A

    ids = [f"{i}#1" for i in range(200)]
    # dev keeps its phase-2 seed, so the committed dev adjudications still reproduce
    assert A.draw("A+", ids) == sorted(random.Random(f"{A.SEED}|A+").sample(ids, 50), key=S._row_key)
    assert A.draw("A+", ids, "test") != A.draw("A+", ids)
    assert len(A.draw("A+", ids[:7], "test")) == 7


# ---------------------------------------------------------------------------------------
# Phase 3 (README 18): the extended sample, confidence, the step recorder.
# ---------------------------------------------------------------------------------------
def test_extended_sample_is_the_400_plus_every_answerable_row():
    recs = [dict(r, label=None, vax_date_span=None, onset_date_span=None, split="test" if r["split"] == "dev" else "train")
            for r in _recs()]
    base = {r["id"] for r in S.dev_sample(recs, "test")}
    extra = [r for r in recs if r["split"] == "test" and r["numdays"] is not None and r["id"] not in base][:3]
    for r in extra:
        r["label"] = dict(byte_start=0, byte_end=1)
    shut = next(r for r in recs if r["split"] == "train" and r["numdays"] is not None)
    shut["label"] = dict(byte_start=0, byte_end=1)            # answerable, but not in the test split
    ext = S.extended_sample(recs, "test")
    ids = [r["id"] for r in ext]
    assert set(ids) == base | {r["id"] for r in extra} and len(ids) == len(set(ids))
    assert ids == sorted(ids, key=S._row_key)


def test_value_span_reads_strings_and_digits():
    raw = J(answer="known", quote='x "days": 3', days=14).encode()
    a = S._value_span(raw, b'"answer":')
    d = S._value_span(raw, b'"days":')
    assert raw[a[0]:a[1]] == b"known" and raw[d[0]:d[1]] == b"14"
    assert S._value_span(b'{"x": 1}', b'"days":') is None
    assert S._value_span(b'"days": }', b'"days":') is None
    assert S._value_span(b'"answer": "open', b'"answer":') is None


def _steps(raw: str, lp_of: dict[str, float]) -> list[list]:
    """One step per byte, with a chosen log-prob for the bytes of named substrings."""
    b = raw.encode()
    lps = [0.0] * len(b)
    for sub, lp in lp_of.items():
        i = b.find(sub.encode())
        for k in range(i, i + len(sub.encode())):
            lps[k] = lp
    return [[1, x] for x in lps]


def test_confidence_is_the_probability_of_known_and_days():
    import math

    raw = J(answer="known", quote="hives in 5 minutes", days=0)
    c = S.llm_confidence(raw, _steps(raw, {"known": -0.1, '"days": 0': 0.0, "hives": -9.0}))
    assert math.isclose(c, math.exp(-0.5))                # 5 bytes of "known" at -0.1; the quote is ignored
    raw2 = J(answer="known", quote="q", days=12)
    steps = _steps(raw2, {})
    steps[raw2.encode().rfind(b"12")][1] = -1.0
    assert math.isclose(S.llm_confidence(raw2, steps), math.exp(-1.0))


def test_confidence_is_none_for_abstentions_and_bad_records():
    unk = J(answer="unknown", quote="", days=0)
    assert S.llm_confidence(unk, _steps(unk, {})) is None
    assert S.llm_confidence("not json", [[8, 0.0]]) is None
    raw = J(answer="known", quote="q", days=1)
    assert S.llm_confidence(raw, [[1, 0.0]]) is None      # steps do not tile the bytes


class _VocabLlm:
    def detokenize(self, ids):
        return {0: b"{", 1: b"ab", 2: b"\xc3"}[ids[0]]


def test_step_recorder_records_chosen_logprobs_and_returns_logits_unchanged():
    import math

    import numpy as np

    rec = L.StepRecorder()
    z1 = np.array([0.0, 0.0, 0.0], dtype=np.float32)
    z2 = np.array([2.0, 0.0, -1.0], dtype=np.float32)
    assert rec([9, 9], z1) is z1 and rec([9, 9, 1], z2) is z2     # the 2nd call reveals step 1 chose 1
    assert len(rec.chosen) == 1                                    # only one step's logits are held
    st = rec.token_steps(_VocabLlm(), [1, 2])
    assert st[0][0] == 2 and math.isclose(st[0][1], math.log(1 / 3))
    assert st[1][0] == 1 and math.isclose(st[1][1], -1.0 - math.log(math.exp(2) + 1 + math.exp(-1)))
    assert rec.token_steps(_VocabLlm(), [0, 2]) == []              # disagrees with the record
    assert L.StepRecorder().token_steps(_VocabLlm(), [1]) == []    # nothing recorded


def test_run_test_ext_with_steps(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(L, "LocalModel", _FakeModel)
    recs = [dict(id=f"{7000 + i}#1", group=str(7000 + i), split="test", numdays=1, text="x" * 50, label=None,
                 vax_date_span=None, onset_date_span=None) for i in range(5)]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    out = tmp_path / "o.jsonl"
    L.main(["run", "--model", "qwen", "--which", "test-ext", "--steps", "--reports", str(rp), "--models-dir", "m",
            "--out", str(out)])
    got = [json.loads(x) for x in out.read_text().splitlines()]
    assert len(got) == 5 and all(g["which"] == "test-ext" and g["steps"] for g in got)
