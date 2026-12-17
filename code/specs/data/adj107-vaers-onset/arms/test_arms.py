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
