"""Tests for arm A's tagger plumbing: labels, windows, Viterbi, decoding, facts, selection.

The model is exercised for shape and replay only. Fixture strings are short structural
sentences written for the tests: test inputs, not training data.
"""

from __future__ import annotations

import json
import os
import sys

import numpy as np
import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import run_a as A  # noqa: E402
import ser_core as C  # noqa: E402


def rep(i, text, split="train", **flags):
    f = {k: False for k in ("died", "l_threat", "hospital", "x_stay", "disable", "birth_defect", "er", "office")}
    f.update(flags)
    return {"id": f"{i}#1", "group": str(i), "split": split, "text": text, "vax_year": 2019, "flags": f,
            "serious": any(f[k] for k in ("died", "l_threat", "hospital", "x_stay", "disable", "birth_defect"))}


def test_label_ids_roundtrip():
    assert C.NLAB == 13
    for k in C.KINDS:
        assert C.kind_of(C.b_label(k)) == k == C.kind_of(C.i_label(k))
    assert C.kind_of(C.O_LABEL) is None


def test_label_window_spans_ignore_and_straddle():
    y = C.label_window([(2, 5, 0), (7, 9, -1), (8, 30, 2)], 0, 10)
    assert list(y[:10]) == [0, 0, 1, 2, 2, 0, 0, -1, -1, -1]      # B/I death; ignored; straddling span ignored
    assert y[10] == -2


def test_span_labels_pools():
    pos = rep(1, "The patient was hospitalized for 3 days.", hospital=True)
    pool, sp = C.span_labels(pos)
    assert pool == "pos" and sp and sp[0][2] == C.KINDS.index("hospitalised")
    neg = rep(2, "The patient was hospitalized for 3 days.")
    assert C.span_labels(neg) == ("neg", [])                        # flag N: an O span, nothing listed
    pool, sp = C.span_labels(neg, "ignore")                          # 2c: flag N becomes ignored
    assert pool == "neg" and len(sp) == 1 and sp[0][2] == -1
    with pytest.raises(ValueError):
        C.span_labels(neg, "drop")
    tw = C.build_windows([neg], "ignore")
    assert tw["counts"]["unknown"] == 1 and (tw["neg"]["y"] == -1).any()
    unk = rep(3, "The patient was not hospitalized.", hospital=True)
    pool, sp = C.span_labels(unk)
    assert pool == "neg" and sp[0][2] == -1                         # flag Y but negated: unknown
    assert C.span_labels(rep(4, "Sore arm."))[0] == "bg"
    with pytest.raises(ValueError):
        C.build_windows([rep(5, "x", split="dev")])


def test_build_windows_counts():
    tw = C.build_windows([rep(1, "The patient was hospitalized for 3 days.", hospital=True),
                          rep(2, "He died."), rep(3, "Sore arm.")])
    assert len(tw["pos"]["x"]) == 1 and tw["pos"]["focus"].all()
    assert len(tw["neg"]["x"]) == 1 and tw["neg"]["focus"].all()
    assert len(tw["bg"]["x"]) == 1 and tw["counts"] == {"verified": 1, "unknown": 0, "lost": 0}


def _lp(path):
    lp = np.full((len(path), C.NLAB), np.log(1e-6))
    for t, lab in enumerate(path):
        lp[t, lab] = 0.0
    return lp


def test_viterbi_forbids_bad_i():
    b, i = C.b_label("death"), C.i_label("death")
    assert C.viterbi(_lp([0, b, i, i, 0])).tolist() == [0, b, i, i, 0]
    out = C.viterbi(_lp([i, i])).tolist()                                     # no I at the start
    assert out[0] != i
    hi = C.i_label("hospitalised")
    out = C.viterbi(_lp([b, hi])).tolist()                                    # I of another kind cannot follow B
    assert not (out[0] == b and out[1] == hi)


def test_tag_decodes_kinds_and_replays(monkeypatch):
    raw = b"He died. Then admitted to the hospital."
    b, i = C.b_label("death"), C.i_label("death")
    path = [C.O_LABEL] * len(raw)
    s = raw.index(b"died")
    path[s] = b
    for t in range(s + 1, s + 4):
        path[t] = i

    def fake(p, raw_, s0, e0):
        pr = np.full((e0 - s0, C.NLAB), 1e-6)
        for t in range(e0 - s0):
            pr[t, path[s0 + t]] = 1.0
        return pr / pr.sum(-1, keepdims=True), np.zeros((e0 - s0, C.NLAB), np.float32)
    monkeypatch.setattr(C, "window_probs", fake)
    spans, h = C.tag(None, raw)
    assert spans == [{"kind": "death", "byte_start": s, "byte_end": s + 4, "score": pytest.approx(1.0, abs=1e-4)}]
    assert C.tag(None, raw)[1] == h


def test_facts_from_spans_threshold_and_non_criteria():
    text = "Pt went to the ER. He died."
    s = text.encode().index(b"died")
    sp = [{"kind": "death", "byte_start": s, "byte_end": s + 4, "score": 0.8}]
    fs = C.facts_from_spans(text, 2019, sp, 0.5)
    assert [f["kind"] for f in fs] == ["er_visit", "death"] and fs[1]["polarity"] == "affirmed"
    assert [f["kind"] for f in C.facts_from_spans(text, 2019, sp, 0.9)] == ["er_visit"]
    assert A.arm_a(rep(1, text), sp, 0.5)["output"] == "serious"


def test_model_shapes_and_weights_roundtrip(tmp_path, monkeypatch):
    import jax
    import paths
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    p = C.init(jax.random.PRNGKey(0))
    raw = b"He died."
    pr, lg = C.window_probs(p, raw, 0, len(raw))
    assert pr.shape == (len(raw), C.NLAB) and np.allclose(pr.sum(-1), 1.0)
    C.save_weights(p, str(tmp_path / "w.npz"))
    assert C.weights_sha256(C.load_weights(str(tmp_path / "w.npz"))) == C.weights_sha256(p)
    assert C.param_count(p) > 600_000 and len(C.code_sha256()) == 64


def test_train_resume_is_bit_identical(tmp_path, monkeypatch):
    import paths
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    tw = C.build_windows([rep(1, "The patient was hospitalized for 3 days.", hospital=True),
                          rep(2, "He died."), rep(3, "Sore arm.")])
    hp = dict(C.HP, steps=6, warmup=2, ckpt=(3, 6), mix=dict(pos=2, neg=2, any=2))
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    whole = C.train(tw, 0, str(tmp_path / "a" / "m"), hp, save_every=2)
    assert not (tmp_path / "a" / "m.resume.npz").exists() and whole["resumed"] == 0
    assert C.train(tw, 0, str(tmp_path / "b" / "m"), hp, save_every=100, stop_after=3) is None
    assert (tmp_path / "b" / "m.resume.npz").exists()
    split = C.train(tw, 0, str(tmp_path / "b" / "m"), hp)
    assert split["checkpoints"] == whole["checkpoints"] and split["final_loss"] == whole["final_loss"]
    assert split["resumed"] == 1 and not (tmp_path / "b" / "m.resume.npz").exists()
    # a resume over other data, or under another seed, is refused rather than continued
    C.train(tw, 0, str(tmp_path / "b" / "n"), hp, stop_after=3)
    other = C.build_windows([rep(4, "She was hospitalized.", hospital=True), rep(5, "He died.")])
    with pytest.raises(SystemExit, match="replayed"):
        C.train(other, 0, str(tmp_path / "b" / "n"), hp)
    with pytest.raises(SystemExit, match="other code, hyperparameters"):
        C.train(tw, 1, str(tmp_path / "b" / "n"), hp)
    with pytest.raises(SystemExit, match="other code, hyperparameters"):
        C.train(tw, 0, str(tmp_path / "b" / "n"), dict(hp, steps=5))
    # a tampered state file is refused: forged checkpoint records, or weights that are not the saved ones
    import json as _j
    sp = tmp_path / "b" / "n.resume.npz"
    z = dict(np.load(sp))
    meta = _j.loads(z["meta"].tobytes())
    for bad, why in ((dict(meta, ck={"6": {"weights_sha256": "0" * 64, "batches_sha256": "0" * 64}}), "checkpoint"),
                     (dict(meta, n=10**9), "step out of range"), (dict(meta, state="0" * 64), "restored arrays"),
                     (dict(meta, ck={}), "checkpoint records"), (dict(meta, seconds=10**400), "meta fields"),
                     (dict(meta, ck={"3": dict(meta["ck"]["3"], batches_sha256="0" * 64)}), "checkpoint 3"),
                     (dict(meta, ck={"3": dict(meta["ck"]["3"], weights_sha256="0" * 64)}), "checkpoint 3 on disk")):
        np.savez(sp, **dict(z, meta=np.frombuffer(_j.dumps(bad).encode(), np.uint8)))
        with pytest.raises(SystemExit, match=why):
            C.train(tw, 0, str(tmp_path / "b" / "n"), hp)
    # duplicate member names (the later one unchecked) and a file that is not a zip are refused
    import zipfile
    np.savez(sp, **z)
    with zipfile.ZipFile(sp, "a") as zf, pytest.warns(UserWarning):
        zf.writestr("meta.npy", b"x" * 100)
    with pytest.raises(SystemExit, match="members differ"):
        C.train(tw, 0, str(tmp_path / "b" / "n"), hp)
    sp.write_bytes(b"not a zip")
    with pytest.raises(SystemExit, match="unreadable"):
        C.train(tw, 0, str(tmp_path / "b" / "n"), hp)


def test_select_rule():
    def cell(f1, ppv):
        return {"serious": {"f1": f1, "ppv": ppv}}
    cells = {"step1000@0.5": cell(0.7, 0.9), "step3000@0.5": cell(0.7, 0.9), "step2000@0.9": cell(0.6, 0.99),
             "step1000@0.7": cell(0.7, 0.9)}
    assert A.select(cells) == "step1000@0.7"


def test_tag_and_eval_commands(tmp_path, monkeypatch):
    import paths
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    monkeypatch.setattr(C, "load_weights", lambda path: None)
    monkeypatch.setattr(C, "tag", lambda p, raw: ([], "0" * 64))
    rows = [rep(1, "He died.", split="dev", died=True), rep(2, "Sore arm.", split="dev")]
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    sp = tmp_path / "s.jsonl"
    A.main(["tag", "--reports", str(rp), "--split", "dev", "--weights", "w", "--out", str(sp)])
    out = tmp_path / "e.json"
    A.main(["eval", "--reports", str(rp), "--split", "dev", "--spans", f"step5={sp}", "--out", str(out)])
    d = json.loads(out.read_text())
    assert d["rows"] == 2 and d["selected"].startswith("step5@") and len(d["cells"]) == len(A.TAUS)
    sp.write_text(json.dumps({"id": "1#1", "spans": []}) + "\n")
    with pytest.raises(SystemExit):
        A.main(["eval", "--reports", str(rp), "--split", "dev", "--spans", f"step5={sp}", "--out", str(out)])
