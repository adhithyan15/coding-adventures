"""Tests for the ADJ109 LLM arms: sample, schemas, strict parsing, the byte check and the
decisions, and the runner with a fake model. No model is loaded."""

from __future__ import annotations

import json
import os
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import llm_ser as L  # noqa: E402
import score_llm as S  # noqa: E402


def rep(i, text, split="dev", **flags):
    f = {k: False for k in ("died", "l_threat", "hospital", "x_stay", "disable", "birth_defect", "er", "office")}
    f.update(flags)
    return {"id": f"{i}#1", "group": str(i), "split": split, "text": text, "vax_year": 2019, "flags": f,
            "serious": any(f[k] for k in ("died", "l_threat", "hospital", "x_stay", "disable", "birth_defect"))}


def J(**o):
    return json.dumps(o)


def test_sample_is_seeded_and_adds_answerable():
    rows = [rep(i, "x") for i in range(1000)] + [rep(5000, "x", split="train")]
    s = S.sample(rows, {"999#1"}, n=10)
    assert len(s) in (10, 11) and "999#1" in {r["id"] for r in s}
    assert [r["id"] for r in s] == [r["id"] for r in S.sample(rows, {"999#1"}, n=10)]
    assert S.seeded_ids(rows, n=10) <= {r["id"] for r in s}
    assert all(r["split"] == "dev" for r in s)


def test_schema_variants():
    assert S.schema("direct")["properties"]["serious"]["enum"] == ["yes", "no", "insufficient_evidence"]
    assert S.schema("facts")["properties"]["facts"]["maxItems"] == S.MAX_FACTS
    with pytest.raises(ValueError):
        S.schema("other")


@pytest.mark.parametrize("raw, why", [
    ("not json", "not_json"),
    ("[1]", "not_object"),
    (J(serious="yes"), "keys"),
    (J(serious="yes", criteria="x"), "items"),
    (J(serious="yes", criteria=[{"criterion": "death"}]), "item_keys"),
    (J(serious="yes", criteria=[{"criterion": "flu", "quote": "q"}]), "enum:criterion"),
    (J(serious="yes", criteria=[{"criterion": "death", "quote": ""}]), "quote"),
    (J(serious="maybe", criteria=[]), "enum:serious"),
    ('{"serious": "no", "serious": "no", "criteria": []}', "not_json"),
])
def test_parse_direct_rejects(raw, why):
    o, w = S.parse(raw, "direct")
    assert o is None and w.startswith(why)


def test_locate_bytes():
    t = "Café: he died."
    sp = S.locate(t, "died")
    assert t.encode()[sp[0]:sp[1]] == b"died"
    assert S.locate(t, "dead") is None


def test_decide_direct_raw_and_verified():
    text = "He died at home."
    d = S.decide_direct(text, J(serious="yes", criteria=[{"criterion": "death", "quote": "died"},
                                                         {"criterion": "hospitalised", "quote": "admitted"}]))
    assert d["raw"]["output"] == "serious" and set(d["raw"]["criteria"]) == {"death", "hospitalised"}
    assert d["verified"] == {"output": "serious", "criteria": {"death": [[3, 7]]}}
    assert d["quotes"] == 2 and d["quotes_found"] == 1
    d = S.decide_direct(text, J(serious="yes", criteria=[{"criterion": "death", "quote": "passed"}]))
    assert d["raw"]["output"] == "serious" and d["verified"]["output"] == "not_serious"
    d = S.decide_direct(text, J(serious="no", criteria=[]))
    assert d["raw"]["output"] == d["verified"]["output"] == "not_serious"
    d = S.decide_direct(text, "{")
    assert d["raw"]["output"] == "insufficient_evidence" and d["why"]


def test_decide_facts_runs_our_rulebook():
    text = "No hospitalization. He died."
    f = dict(polarity="affirmed", subject="patient", timing="after_vaccination", setting="none")
    raw = J(facts=[dict(f, kind="hospitalised", polarity="negated", quote="No hospitalization"),
                   dict(f, kind="death", quote="died"), dict(f, kind="death", quote="not in text")])
    d = S.decide_facts(text, raw)
    assert d["decision"]["output"] == "serious" and d["facts"] == 3 and d["facts_found"] == 2
    assert d["decision"]["rejected"][0][2] == "negation"
    bad = S.decide_facts(text, J(facts=[dict(f, kind="death", quote="died", timing="later")]))
    assert bad["decision"]["output"] == "not_serious" and bad["why"] == "enum:timing"


class _FakeLlm:
    n_tokens = 0

    def token_bos(self):
        return 1

    def tokenize(self, b, add_bos=False, special=False):
        return list(b[:3])


class _FakeModel:
    def __init__(self, spec, models_dir, variant):
        self.spec, self.variant = spec, variant

    def load(self):
        self.llm, self.bos = _FakeLlm(), True
        return self

    def run(self, toks):
        return {"raw": J(serious="no", criteria=[]), "finish_reason": "stop", "prompt_tokens": len(toks),
                "gen_tokens": 5, "prompt_s": 0.1, "wall_s": 0.2}


def test_freeze_bundle_and_segments(tmp_path, monkeypatch):
    for v in L.VARIANTS:
        assert L.prompt_shas(v)["bundle"] == L.prompt_shas(v)["bundle"]
        assert "{report}" in L.load_prompts(v)["user.txt"]
    segs = L.segments(L.load_prompts("direct"), "qwen3_nothink", "a {report} b")
    assert segs[3][0].endswith("a {report} b") and [c for _, c in segs] == [True, False, True, False, True]
    with pytest.raises(ValueError):
        L.prompt_dir("other")
    assert L.tokenize(_FakeLlm(), [("ab", False), ("", True)], True) == [1, 97, 98]


def test_run_resumes_and_refuses_a_changed_bundle(tmp_path, monkeypatch):
    import paths
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(L, "frozen_bundle", lambda v: L.prompt_shas(v)["bundle"])
    rows = [rep(i, "He died.", died=True) for i in range(5)]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    out = tmp_path / "o.jsonl"
    args = ["run", "--model", "qwen", "--variant", "direct", "--reports", str(rp), "--models-dir", "m", "--out", str(out)]
    L.main(args + ["--limit", "2"], model_cls=_FakeModel)
    L.main(args, model_cls=_FakeModel)
    got = [json.loads(x) for x in out.read_text().splitlines()]
    assert len(got) == 5 and len({g["id"] for g in got}) == 5 and got[0]["variant"] == "direct"
    monkeypatch.setattr(L, "frozen_bundle", lambda v: "0" * 64)
    with pytest.raises(SystemExit):
        L.main(args, model_cls=_FakeModel)


def test_freeze_writes(tmp_path, monkeypatch):
    monkeypatch.setattr(L, "PROMPT_ROOT", str(tmp_path))
    for v in L.VARIANTS:
        (tmp_path / v).mkdir()
        for f in L.PROMPT_FILES:
            (tmp_path / v / f).write_text("x {report}")
        L.main(["freeze", "--variant", v])
        assert L.frozen_bundle(v) == L.prompt_shas(v)["bundle"]
    (tmp_path / "direct" / "FROZEN.json").write_text(json.dumps({"shas": {"bundle": "nope"}}))
    with pytest.raises(ValueError):
        L.frozen_bundle("direct")
