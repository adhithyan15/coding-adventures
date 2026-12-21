"""Tests for arm A: windows and labels, the pools, the resolver (both copies), dev selection
and the reporting helpers.  One tiny training run exercises the trainer end to end."""

from __future__ import annotations

import json
import os
import sys

import numpy as np
import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import adj107_core as C  # noqa: E402
import evaluate as E  # noqa: E402


# -- windows and labels ------------------------------------------------------------------
def test_windows_cover_the_text_and_respect_w():
    raw = ("Patient got the vaccine. " * 40 + "x" * 700).encode()
    ws = C.windows(raw)
    assert ws[0][0] == 0 and ws[-1][1] == len(raw)
    assert all(e - s <= C.W for s, e in ws)
    assert all(a[1] == b[0] for a, b in zip(ws, ws[1:]))


def test_hard_cut_never_splits_a_utf8_character():
    raw = ("\u00e9" * 400).encode()                 # no spaces: a hard cut at a boundary
    for s, e in C.windows(raw):
        raw[s:e].decode("utf-8")


def test_label_window_marks_b_i_and_straddle():
    y = C.label_window((5, 8), 0, 20)
    assert y[5] == C.B_LABEL and (y[6:8] == C.I_LABEL).all() and y[8] == C.O_LABEL and y[20] == -2
    y = C.label_window((15, 25), 0, 20)
    assert (y[15:20] == -1).all()
    assert (C.label_window(None, 0, 4)[:4] == C.O_LABEL).all()


def test_pool_of():
    assert C.pool_of(dict(label={"x": 1}, numdays=1, reason="labelled")) == "pos"
    assert C.pool_of(dict(label=None, numdays=None, reason="no_numdays")) is None
    assert C.pool_of(dict(label=None, numdays=2, reason="none_agree")) == "neg"
    assert C.pool_of(dict(label=None, numdays=2, reason="no_phrase")) == "bg"
    assert C.pool_of(dict(label=None, numdays=2, reason="several_agree")) is None


def _rec(text, label=None, numdays=1, reason="labelled", split="train", rid="1#1"):
    return dict(id=rid, text=text, label=label, numdays=numdays, reason=reason, split=split, group=rid.split("#")[0],
                manufacturer=False, varzos=False)


def test_build_windows_pools_and_focus():
    t = "Rash 2 days after the vaccine."
    s = t.index("2 days after")
    recs = [_rec(t, dict(byte_start=s, byte_end=s + 12, lo=2, hi=2, family="days")),
            _rec("Fever 3 days after the shot.", None, 1, "none_agree"),
            _rec("Fever.", None, 1, "no_phrase"),
            _rec("Nothing.", None, None, "no_numdays")]
    tw = C.build_windows(recs)
    assert [len(tw[k]["x"]) for k in ("pos", "neg", "bg")] == [1, 1, 1]
    assert tw["pos"]["focus"].all() and tw["neg"]["focus"].all() and tw["lost"] == 0
    with pytest.raises(ValueError):
        C.build_windows([_rec("x", split="dev")])


def test_viterbi_never_starts_with_i():
    lp = np.log(np.array([[0.1, 0.1, 0.8], [0.1, 0.1, 0.8], [0.8, 0.1, 0.1]]))
    path = C.viterbi(lp).tolist()
    assert path[0] != C.I_LABEL


# -- the resolver ------------------------------------------------------------------------
RAW = b"Fever 2 days after vaccine. Rash the next day."


def _sp(sub: bytes, score: float, raw: bytes = RAW) -> dict:
    s = raw.index(sub)
    return dict(byte_start=s, byte_end=s + len(sub), score=score)


@pytest.mark.parametrize("spans,tau,why,answer", [
    ([], 0.5, "no_span", None),
    ([_sp(b"2 days after", 0.4)], 0.5, "no_span", None),
    ([_sp(b"Fever", 0.9)], 0.5, "unparseable", None),
    ([_sp(b"2 days after", 0.9)], 0.5, "answered", [2, 2]),
    ([_sp(b"2 days after", 0.9), _sp(b"the next day", 0.9)], 0.5, "conflict", None),
])
def test_resolve_and_the_copy_agree(spans, tau, why, answer):
    a = C.resolve(RAW, spans, tau)
    b = E.resolve(RAW, spans, tau)
    assert a == b and a["why"] == why and a["answer"] == answer


def test_cites_valid():
    d = E.resolve(RAW, [_sp(b"2 days after", 0.9)], 0.5)
    assert E.cites_valid(RAW, d["cites"])
    assert not E.cites_valid(RAW, [dict(byte_start=0, byte_end=3, quote="Fxx")])
    assert not E.cites_valid(RAW, [dict(byte_start=0, byte_end=999, quote="x")])


# -- selection ---------------------------------------------------------------------------
def _m(wr, cov, lc):
    return dict(wrong_rate=wr, coverage=cov, label_coverage=lc)


def test_select_rule():
    grid = {(1000, 0.5): _m(0.10, 0.3, 0.9), (2000, 0.5): _m(0.05, 0.2, 0.4),     # ineligible
            (2000, 0.6): _m(0.10, 0.4, 0.6), (3000, 0.5): _m(0.10, 0.4, 0.7)}
    assert E.select(grid) == (2000, 0.6)                    # tie on rate and coverage -> earlier ckpt
    grid[(1000, 0.9)] = _m(None, 0.0, 0.55)                  # nothing answered counts as rate 1.0
    assert E.select(grid) == (2000, 0.6)
    assert E.select({(1000, 0.5): _m(0.0, 0.1, 0.1)}) is None


def test_setting_metrics_counts_label_coverage_in_view():
    t = "Fever 2 days after vaccine."
    s = t.index("2 days after")
    r1 = _rec(t, dict(byte_start=s, byte_end=s + 12, lo=2, hi=2, family="days"), 2, rid="1#1")
    r2 = _rec("Fever.", None, 0, "no_phrase", rid="2#1")
    views = {"1#1": t.encode(), "2#1": b"Fever."}
    spans = {"1#1": [_sp(b"2 days after", 0.9, t.encode())], "2#1": []}
    m = E.setting_metrics([r1, r2], views, spans, 0.5)
    assert (m["right"], m["abstain"], m["label_coverage"]) == (1, 1, 1.0)
    assert E.setting_metrics([r2], views, spans, 0.5)["label_coverage"] == 0.0


def test_span_metrics():
    m = E.span_metrics([((0, 5), [(0, 5)]), ((10, 20), [(15, 25)]), ((30, 40), []), (None, [(1, 2)])])
    assert m["exact"]["recall"] == round(1 / 3, 4) and m["overlap"]["recall"] == round(2 / 3, 4)
    assert m["predicted"] == 3 and m["gold"] == 3
    assert E.span_metrics([])["exact"]["f1"] == 0.0


def test_strata_keys():
    r = _rec("x")
    k = E.strata(r, b"Fever 2 days after vaccine.", (10, 100))
    assert k == {"manufacturer": "no", "varzos": "no", "length": "medium", "phrases": "1"}
    assert E.strata(r, b"ok", (10, 100))["phrases"] == "0"
    assert E.strata(r, b"x" * 200, (10, 100))["length"] == "long"


# -- end to end on a toy corpus ------------------------------------------------------------
def _corpus():
    recs = []
    for i in range(60):
        split = ("train", "dev")[i % 2]
        if i % 3 == 0:
            t = f"Rash {i % 5 + 1} days after the vaccine."
            s = t.index("days") - 2
            recs.append(_rec(t, dict(byte_start=s, byte_end=s + 12, lo=i % 5 + 1, hi=i % 5 + 1, family="days"),
                             i % 5 + 1, split=split, rid=f"{100 + i}#1"))
        else:
            recs.append(_rec("Fever and chills.", None, 0, "no_phrase", split=split, rid=f"{100 + i}#1"))
    return recs


def test_train_tag_select_end_to_end(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    recs = _corpus()
    rp = tmp_path / "reports.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    tw = C.build_windows([r for r in recs if r["split"] == "train"])
    hp = dict(C.HP, steps=4, warmup=1, ckpt=(2, 4), mix=dict(pos=2, neg=0, any=2))
    meta = C.train(tw, 0, str(tmp_path / "w"), hp)
    assert set(meta["checkpoints"]) == {"2", "4"} and meta["code_sha256"] == meta["code_sha256_at_end"]
    for ck in (2, 4):
        E.main(["tag", "--reports", str(rp), "--weights", str(tmp_path / f"w.step{ck}.npz"),
                "--out", str(tmp_path / f"t{ck}.jsonl")])
    out = tmp_path / "dev.json"
    E.main(["select", "--reports", str(rp), "--tags", f"2={tmp_path / 't2.jsonl'}", f"4={tmp_path / 't4.jsonl'}",
            "--out", str(out), "--decisions", str(tmp_path / "d.jsonl")])
    rep = json.loads(out.read_text())
    assert rep["dev_rows"] == 30 and "A0" in rep["full_dev"] and "M" in rep["full_dev"]
    assert rep["full_dev"]["M"]["coverage"] == 1.0
    if rep["selection"]["selected"]:
        assert rep["replay"]["identical"]
        assert rep["full_dev"]["A"]["citation_validity"] in (None, 1.0)


# -- v2: masked negatives (README 14.1) ------------------------------------------------------
def test_neg_mask_ignores_only_context_passing_phrases():
    t = "Rash 3 days after the vaccine. It lasted for 2 days after that."
    recs = [_rec(t, None, 1, "none_agree")]
    plain = C.build_windows(recs)
    v2 = C.build_windows(recs, neg_mask=True)
    s = t.encode().index(b"3 days after")
    y1, y2 = plain["neg"]["y"][0], v2["neg"]["y"][0]
    assert (y1[s:s + 12] == C.O_LABEL).all() and (y2[s:s + 12] == -1).all()
    d = t.encode().index(b"2 days after")                  # a duration: the filter rejects it, stays O
    assert (y2[d:d + 12] == C.O_LABEL).all()
    assert v2["neg_masked_phrases"] == 1 and plain["neg_masked_phrases"] == 0
    assert C.neg_mask_spans("caf\u00e9 fever 2 days after the shot.") == [(12, 24)]   # \u00e9 is 2 bytes


def test_save_weights_refuses_a_symlink(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    p = C.init(C.jax.random.PRNGKey(0))
    target = tmp_path / "t.npz"
    target.write_bytes(b"keep")
    (tmp_path / "l.npz").symlink_to(target)
    with pytest.raises(SystemExit):
        C.save_weights(p, str(tmp_path / "l.npz"))
    C.save_weights(p, str(tmp_path / "w.npz"))
    assert C.weights_sha256(C.load_weights(str(tmp_path / "w.npz"))) == C.weights_sha256(p)


# -- arm D: the date reader (README 15.4) ----------------------------------------------------
import dates as D  # noqa: E402


@pytest.mark.parametrize("s,iso", [
    ("03/09/2019", "2019-03-09"), ("3-9-19", "2019-03-09"), ("2019-03-09", "2019-03-09"),
    ("March 9, 2019", "2019-03-09"), ("9 March 2019", "2019-03-09"), ("09-MAR-2019", "2019-03-09"),
    ("9th Mar 2019", "2019-03-09"),
])
def test_date_forms(s, iso):
    m = D.DATE_RE.search(f"on {s} she")
    assert m and str(D.parse_date(m)) == iso


def test_impossible_date_is_dropped():
    assert D.parse_date(D.DATE_RE.search("13/45/2019")) is None


@pytest.mark.parametrize("text,answer,why", [
    ("Pt received Shingrix on 03/04/2019. On 03/09/2019 she developed a rash.", [5, 5], "answered"),
    ("On 2nd December 2019, the patient received the 2nd dose of Shingrix. On 3rd December 2019, "
     "1 days after receiving Shingrix, the patient experienced fever.", [1, 1], "answered"),
    ("patient received vaccination 7/24/2019 and noticed in the morning on 7/25/2019 that the site was red.",
     [1, 1], "answered"),
    ("Patient had Vaccine 11/27/2019, woke up 11/28/19 with chills.", [1, 1], "answered"),
    ("Received dose 1 on 1/2/2019. Received dose 2 on 3/1/2019. On 3/3/2019 she developed hives. "
     "On 3/9/2019 she developed fever.", [2, 2], "answered"),
    ("On 1/2/2019 the patient received VARIVAX (lot X, expiration date 22-AUG-2020).", None, "no_onset_date"),
    ("She developed a rash on 1/2/2019.", None, "no_vax_date"),
    ("She developed a rash on 1/2/2019. She received the vaccine on 1/5/2019.", None, "onset_before_vax"),
    ("Received vaccine 4/18/2019, was seen in clinic 4/22/19 for swelling.", None, "no_onset_date"),
    # D v2 (README 16.3): "given" with a vaccine named in the sentence is a vaccination ...
    ("Patient was given the Quadracel in the right deltoid on 5/22/19. Mother reported redness, "
     "swelling to the deltoid on 5/23/19.", [1, 1], "answered"),
    # ... and without one it is a drug ("motrin given PO")
    ("Motrin given PO on 1/8/2019. Rash started on 1/9/2019.", None, "no_vax_date"),
    ("July 22, 2019 5:00 pm injection of Shingrix.  July 23, 2019 8:00 am Extreme headache.", [1, 1], "answered"),
    ("Patient came to pharmacy 8/21/19 after getting immunizations 8/19/19 with a rash.", None, "no_onset_date"),
    ("Pt stated on 3/18/19 that the soreness was immediate. Imz given on 3/15/19.", None, "no_onset_date"),
    ("Received Shingrix 1/14/2018. She felt better by 1/15/2018.", None, "no_onset_date"),
    ("On 08-Oct-2017 the patient was administered FLUCELVAX. Update received on 26-SEP-2018: "
     "the patient experienced pain.", None, "no_onset_date"),
])
def test_read(text, answer, why):
    d = D.read(text)
    assert (d["answer"], d["why"]) == (answer, why)
    if answer:
        raw = text.encode()
        assert {c["role"] for c in d["cites"]} == {"vax", "onset"}
        assert all(raw[c["byte_start"]:c["byte_end"]].decode() == c["quote"] for c in d["cites"])


def test_role_tie_and_no_cue():
    assert D.role("on 1/2/2019 nothing", 3, 11) is None
    assert D.role("noted 1/2/2019", 6, 14) is None


def test_cands_and_plus_end_to_end(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    recs = _corpus()
    recs.append(_rec("Received vaccine on 03/04/2019. On 03/09/2019 she developed a rash.", None, 5, "no_phrase",
                     split="dev", rid="999#1"))
    rp = tmp_path / "reports.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs), encoding="utf-8")
    tw = C.build_windows([r for r in recs if r["split"] == "train"])
    C.train(tw, 0, str(tmp_path / "w"), dict(C.HP, steps=2, warmup=1, ckpt=(2,), mix=dict(pos=2, neg=0, any=2)))
    E.main(["cands", "--reports", str(rp), "--weights", str(tmp_path / "w.step2.npz"), "--out", str(tmp_path / "c.jsonl")])
    first = json.loads((tmp_path / "c.jsonl").read_text().splitlines()[0])
    assert all({"byte_start", "byte_end", "lo", "hi", "score"} <= set(c) for c in first["cands"])
    out = tmp_path / "plus.json"
    E.main(["plus", "--reports", str(rp), "--cands", f"v1:2={tmp_path / 'c.jsonl'}", "--out", str(out),
            "--decisions", str(tmp_path / "d.jsonl")])
    rep = json.loads(out.read_text())
    assert rep["replay"]["identical"] and rep["selected"]["variant"] == "v1"
    assert {"A+", "A-cand", "D", "A0", "M"} <= set(rep["arms"])
    assert rep["arms"]["D"]["full_dev"]["p_all"]["right"] == 1      # the date-only row
    # frozen (16.6): the same arms applied unchanged reproduce plus's numbers on dev
    E.main(["tag", "--reports", str(rp), "--weights", str(tmp_path / "w.step2.npz"), "--out", str(tmp_path / "t.jsonl")])
    tau = rep["selected"]["tau"]
    fz = tmp_path / "frozen.json"
    args = ["frozen", "--reports", str(rp), "--split", "dev", "--cands", str(tmp_path / "c.jsonl"),
            "--tau-plus", str(tau), "--tags-a", str(tmp_path / "t.jsonl"), "--tau-a", "0.9", "--terciles", "50,100",
            "--out", str(fz), "--decisions-plus", str(tmp_path / "fp.jsonl"), "--decisions-a", str(tmp_path / "fa.jsonl")]
    E.main(args)
    f = json.loads(fz.read_text())
    assert f["replay"]["A+"] and f["replay"]["A"]
    assert f["arms"]["A+"]["full"] == rep["arms"]["A+"]["full_dev"]
    assert (tmp_path / "fp.jsonl").read_text() == (tmp_path / "d.jsonl").read_text()
    # the split's rows must match the recorded files exactly
    E.main(["cands", "--reports", str(rp), "--weights", str(tmp_path / "w.step2.npz"), "--split", "test",
            "--out", str(tmp_path / "ct.jsonl")])
    with pytest.raises(SystemExit):
        E.main(args[:5] + [str(tmp_path / "ct.jsonl")] + args[6:])


def test_decide_cand_and_combine():
    raw = b"Fever 2 days after vaccine."
    c = [dict(byte_start=6, byte_end=18, lo=2, hi=2, score=0.3), dict(byte_start=0, byte_end=5, lo=9, hi=9, score=0.3)]
    assert E.decide_cand(raw, [], 0.1)["why"] == "no_candidate"
    assert E.decide_cand(raw, c, 0.5)["why"] == "low_score"
    d = E.decide_cand(raw, c, 0.2)
    assert d["answer"] == [9, 9] and d["cites"][0]["quote"] == "Fever"       # tie -> earlier span
    date = dict(answer=[5, 5], why="answered", cites=[])
    assert E.combine(d, date) == (dict(answer=None, why="clash", cites=[], source=None), True)   # 16.3
    assert E.combine(d, dict(date, answer=[8, 10])) == (dict(d, source="cand"), False)           # they meet
    none = dict(answer=None, why="low_score", cites=[])
    assert E.combine(none, date)[0]["source"] == "date"
    assert E.combine(none, dict(answer=None, why="no_vax_date", cites=[]))[0]["why"] == "low_score+no_vax_date"


def test_select_plus_rule():
    def m(wr, ab, pw=0.01):
        return dict(p_all=dict(wrong_rate=wr), bar=dict(phrase=dict(abstain_rate=ab, wrong_rate=pw)))

    # tier 1: both halves met -> lowest P-all wrong among them
    g = {("v1", 1000, 0.1): m(0.10, 0.01), ("v2", 1000, 0.1): m(0.08, 0.02), ("v1", 2000, 0.5): m(0.05, 0.10),
         ("v2", 2000, 0.1): m(0.01, 0.01, pw=0.03)}
    assert E.select_plus(g) == (("v2", 1000, 0.1), "both")
    # tier 2: abstention met, wrong missed everywhere -> lowest phrase wrong
    g = {("v1", 1000, 0.1): m(0.10, 0.01, pw=0.05), ("v2", 1000, 0.1): m(0.01, 0.02, pw=0.03)}
    assert E.select_plus(g) == (("v2", 1000, 0.1), "abstention")
    # tier 3: nothing meets abstention -> lowest abstention (None counts as worst)
    g = {("v1", 1000, 0.1): m(0.10, 0.05), ("v2", 1000, 0.1): m(None, 0.04), ("v2", 2000, 0.1): m(0.1, None)}
    assert E.select_plus(g) == (("v2", 1000, 0.1), "none")
