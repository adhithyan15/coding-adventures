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
    ("[" * 5000, "not_json"),
    (" " * (S.MAX_RAW_CHARS + 1), "too_long"),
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

    def check(self):
        pass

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


def test_resume_refuses_foreign_or_corrupt_records(tmp_path, monkeypatch):
    import paths
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(L, "frozen_bundle", lambda v: L.prompt_shas(v)["bundle"])
    rp = tmp_path / "r.jsonl"
    rp.write_text(json.dumps(rep(0, "He died.", died=True)) + "\n", encoding="utf-8")
    out = tmp_path / "o.jsonl"
    args = ["run", "--model", "qwen", "--variant", "direct", "--reports", str(rp), "--models-dir", "m", "--out", str(out)]
    good = {"id": "x", "model": L.MODELS["qwen"].tag, "variant": "direct", "bundle": L.prompt_shas("direct")["bundle"]}
    for bad, why in ((dict(good, bundle="0" * 64), "bundle"), (dict(good, model=L.MODELS["phi"].tag), "bundle"),
                     (dict(good, variant="facts"), "bundle"), ({"id": "x"}, "not a completion"), ("[1]", "not a"),
                     (dict(good, id=["x"]), "not a completion"), ("[" * 5000, "not a completion")):
        out.write_text((bad if isinstance(bad, str) else json.dumps(bad)) + "\n")
        with pytest.raises(SystemExit, match=why):
            L.main(args, model_cls=_FakeModel)
    out.write_bytes(b"\xff\xfe\n")
    with pytest.raises(SystemExit, match="UTF-8"):
        L.main(args, model_cls=_FakeModel)
    out.write_text(json.dumps(good) + "\n\n")
    L.main(args, model_cls=_FakeModel)
    assert len([x for x in out.read_text().splitlines() if x]) == 2


def test_prompt_bytes_are_read_once_and_hashed():
    raw = L.read_prompt_bytes("direct")
    assert L.prompt_shas("direct", raw) == L.prompt_shas("direct")
    assert L.load_prompts("direct", raw)["user.txt"] == raw["user.txt"].decode()
    changed = dict(raw, **{"system.txt": raw["system.txt"] + b" "})
    assert L.prompt_shas("direct", changed)["bundle"] != L.prompt_shas("direct")["bundle"]


def test_gguf_hash_refuses_links_and_reports_identity(tmp_path):
    import hashlib
    f = tmp_path / "m.gguf"
    f.write_bytes(b"GGUF" * 1000)
    h, ident = L.sha256_fd_checked(str(f), chunk=7)
    assert h == hashlib.sha256(b"GGUF" * 1000).hexdigest()
    assert ident == L.file_identity(os.stat(f, follow_symlinks=False))
    (tmp_path / "link").symlink_to(f)
    with pytest.raises(OSError):
        L.sha256_fd_checked(str(tmp_path / "link"))
    with pytest.raises(RuntimeError):
        L.sha256_fd_checked(str(tmp_path))
    os.mkfifo(tmp_path / "fifo")
    with pytest.raises(RuntimeError):
        L.sha256_fd_checked(str(tmp_path / "fifo"))


def test_local_model_refuses_a_changed_gguf(tmp_path):
    f = tmp_path / "m.gguf"
    f.write_bytes(b"GGUF")
    m = L.LocalModel(L.MODELS["qwen"], str(tmp_path), "direct")
    m.path = str(f)
    m.identity = L.sha256_fd_checked(str(f))[1]
    m.check()
    f.write_bytes(b"GGUX")
    with pytest.raises(RuntimeError, match="changed"):
        m.check()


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


def test_llm_report(tmp_path, monkeypatch):
    import llm_report as LR
    rows = [rep(i, "He died." if i % 3 == 0 else "Sore arm.", died=(i % 3 == 0)) for i in range(30)]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    f = dict(polarity="affirmed", subject="patient", timing="after_vaccination", setting="none")

    def comp(r, variant):
        if variant == "direct":
            raw = J(serious="yes", criteria=[{"criterion": "death", "quote": "died"}]) if "died" in r["text"] \
                else J(serious="no", criteria=[])
        else:
            raw = J(facts=[dict(f, kind="death", quote="died")] if "died" in r["text"] else [])
        return {"id": r["id"], "raw": raw, "wall_s": 2.0, "finish_reason": "stop", "variant": variant,
                "bundle": L.frozen_bundle(variant), "model": L.MODELS["qwen"].tag}
    for v in ("direct", "facts"):
        (tmp_path / f"{v}.jsonl").write_text("".join(json.dumps(comp(r, v)) + "\n" for r in rows))
    out = tmp_path / "o.json"
    LR.main(["--reports", str(rp), "--run", f"qwen:direct={tmp_path / 'direct.jsonl'}",
             f"qwen:facts={tmp_path / 'facts.jsonl'}", "--out", str(out)])
    d = json.loads(out.read_text())
    assert d["seeded_rows"] == 30 and d["answerable_rows"] == 10
    r = d["runs"]["qwen:direct"]
    assert r["verified"]["seeded400"]["serious"]["ppv"] == 1.0 and r["quotes_found"] == r["quotes"] == 10
    assert d["runs"]["qwen:facts"]["rulebook"]["bar"]["any"]["right"] == 10
    assert r["cost"]["year_days_at_mean"] == round(2.0 * LR.YEAR_REPORTS / 86400, 1)
    stale = [dict(comp(r, "direct"), bundle="0" * 64) for r in rows]
    (tmp_path / "stale.jsonl").write_text("".join(json.dumps(c) + "\n" for c in stale))
    with pytest.raises(SystemExit, match="frozen"):
        LR.main(["--reports", str(rp), "--run", f"qwen:direct={tmp_path / 'stale.jsonl'}", "--out", str(out)])
    with pytest.raises(SystemExit, match="phi"):
        LR.main(["--reports", str(rp), "--run", f"phi:direct={tmp_path / 'direct.jsonl'}", "--out", str(out)])
    for bad in ("qwen", "qwen:../x", "gpt:direct"):
        with pytest.raises(SystemExit, match="MODEL:VARIANT"):
            LR.main(["--reports", str(rp), "--run", f"{bad}={tmp_path / 'direct.jsonl'}", "--out", str(out)])
    (tmp_path / "deep.jsonl").write_text("[" * 5000 + "\n")
    with pytest.raises(SystemExit, match="line 1"):
        LR.main(["--reports", str(rp), "--run", f"qwen:direct={tmp_path / 'deep.jsonl'}", "--out", str(out)])
    (tmp_path / "facts.jsonl").write_text("")
    with pytest.raises(SystemExit):
        LR.main(["--reports", str(rp), "--run", f"qwen:facts={tmp_path / 'facts.jsonl'}", "--out", str(out)])
