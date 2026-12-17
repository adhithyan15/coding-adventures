"""evaluate.py -- arm A on dev: tag every dev row with each checkpoint, then select (README 12.3).

Two steps, so the expensive one runs once:

``tag``     (nondeterministic edge, JAX)  For one checkpoint, run the tagger over every dev row
            (narrative cut to 2,000 bytes, 6.2a) and record each row's decoded spans with their
            scores and the sha256 of its logits.  Written outside the repository: spans point
            into narratives and are per-report outputs (2.4).
``select``  (deterministic, no model)     For every checkpoint x tau in the 12.3 grid, run the
            resolver on the recorded spans and score it.  Pick the setting per 12.3, then report
            arm A (selected), A0 and M on the full dev split and on the shared 400 (12.5), with
            citation validity, span metrics, per-stratum breakdown and a replay digest.

The selection rule (12.3), verbatim in code::

    eligible  = settings whose dev P-label coverage >= 0.50
    selected  = min over eligible of (P-all wrong rate, -P-all coverage, checkpoint, tau)

Usage::

    python -I evaluate.py tag    --reports R.jsonl --weights W/adj107_s0.step1000.npz --out T1000.jsonl
    python -I evaluate.py select --reports R.jsonl --tags 1000=T1000.jsonl ... --out dev_armA.json \\
                                 --decisions D.jsonl

Later subcommands: ``cands`` and ``plus`` (README 15-16: the owner's bar), and ``frozen``
(6.5, 16.6): the frozen arms applied unchanged to one split, for the single test run.
``tag`` and ``cands`` take ``--split`` (default dev).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from collections import Counter
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "builder"))
sys.path.insert(0, os.path.join(ROOT, "arms"))

import onset as G  # noqa: E402
import paths  # noqa: E402
import score as S  # noqa: E402

TAUS = (0.5, 0.6, 0.7, 0.8, 0.9, 0.95)
CKPTS = (1000, 2000, 3000)
MIN_LABEL_COVERAGE = 0.50


def read_reports(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        return [json.loads(x) for x in fh.read().split("\n") if x]


def canon(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


# ---------------------------------------------------------------------------------------
# tag
# ---------------------------------------------------------------------------------------
def cmd_tag(a) -> None:
    import adj107_core as C  # imported here: select must not need JAX

    out = Path(a.out)
    paths.refuse_inside_repo(out.parent, "--out directory")
    p = C.load_weights(a.weights)
    rows = [r for r in read_reports(a.reports) if r["split"] == a.split]
    with paths.open_private(out, "--out") as fh:
        for i, r in enumerate(rows):
            shown, cut = S.truncate(r["text"])
            spans, lsha = C.tag(p, shown.encode("utf-8"))
            fh.write(canon(dict(id=r["id"], spans=spans, logits_sha256=lsha, truncated=cut)) + "\n")
            if i % 500 == 0:
                print(f"{i}/{len(rows)}", flush=True)
    print(json.dumps(dict(weights_sha256=C.weights_sha256(p), rows=len(rows), code_sha256=C.code_sha256())))


# ---------------------------------------------------------------------------------------
# cands (README 15.3): grammar-proposed, model-scored candidates
# ---------------------------------------------------------------------------------------
def byte_mass(C, p, raw: bytes):
    """P(B) + P(I) for every byte of ``raw``, from the tagger's (non-overlapping) windows."""
    import numpy as np

    mass = np.zeros(len(raw), np.float64)
    for s, e in C.windows(raw):
        pr, _ = C.window_probs(p, raw, s, e)
        mass[s:e] = pr[:, C.B_LABEL] + pr[:, C.I_LABEL]
    return mass


def candidates(text: str, mass) -> list[dict]:
    """Every G2 phrase in ``text`` (context filter ignored) with its byte span, interval and
    score = mean byte mass over the span.  None-safe: more than MAX_PHRASES -> no candidates."""
    out = []
    for ph in G.phrases(text) or []:
        b0 = len(text[: ph.start].encode("utf-8"))
        b1 = b0 + len(text[ph.start: ph.end].encode("utf-8"))
        out.append(dict(byte_start=b0, byte_end=b1, lo=ph.lo, hi=ph.hi,
                        score=round(float(mass[b0:b1].mean()), 6) if b1 > b0 else 0.0))
    return out


def cmd_cands(a) -> None:
    import adj107_core as C

    out = Path(a.out)
    paths.refuse_inside_repo(out.parent, "--out directory")
    p = C.load_weights(a.weights)
    rows = [r for r in read_reports(a.reports) if r["split"] == a.split]
    with paths.open_private(out, "--out") as fh:
        for i, r in enumerate(rows):
            shown, cut = S.truncate(r["text"])
            raw = shown.encode("utf-8")
            fh.write(canon(dict(id=r["id"], cands=candidates(shown, byte_mass(C, p, raw)), truncated=cut)) + "\n")
            if i % 1000 == 0:
                print(f"{i}/{len(rows)}", flush=True)
    print(json.dumps(dict(weights_sha256=C.weights_sha256(p), rows=len(rows), code_sha256=C.code_sha256())))


def decide_cand(raw: bytes, cands: list[dict], tau: float) -> dict:
    """15.3: the top-scoring candidate if its score >= tau (ties: earlier span), else abstain."""
    if not cands:
        return dict(answer=None, why="no_candidate", cites=[])
    best = min(cands, key=lambda c: (-c["score"], c["byte_start"]))
    if best["score"] < tau:
        return dict(answer=None, why="low_score", cites=[])
    cite = dict(byte_start=best["byte_start"], byte_end=best["byte_end"],
                quote=raw[best["byte_start"]:best["byte_end"]].decode("utf-8", "replace"), score=best["score"])
    return dict(answer=[best["lo"], best["hi"]], why="answered", cites=[cite])


# ---------------------------------------------------------------------------------------
# select
# ---------------------------------------------------------------------------------------
def resolve(raw: bytes, spans: list[dict], tau: float) -> dict:
    """The 12.2 resolver, copied from adj107_core so selection runs without JAX.  A test
    asserts the two give identical output."""
    kept = [sp for sp in spans if sp["score"] >= tau]
    if not kept:
        return dict(answer=None, why="no_span", cites=[])
    parsed = []
    for sp in kept:
        ms = list(G.PHRASE.finditer(raw[sp["byte_start"]:sp["byte_end"]].decode("utf-8", "replace")))
        if len(ms) == 1:
            parsed.append((sp, G.stated(ms[0])))
    if not parsed:
        return dict(answer=None, why="unparseable", cites=[])
    lo = max(iv[0] for _, iv in parsed)
    hi = min(iv[1] for _, iv in parsed)
    cites = [dict(byte_start=sp["byte_start"], byte_end=sp["byte_end"],
                  quote=raw[sp["byte_start"]:sp["byte_end"]].decode("utf-8", "replace"), score=sp["score"])
             for sp, _ in parsed]
    if lo > hi:
        return dict(answer=None, why="conflict", cites=cites)
    return dict(answer=[lo, hi], why="answered", cites=cites)


def cites_valid(raw: bytes, cites: list[dict]) -> bool:
    """Strict byte check: every cited quote is exactly the bytes at its offsets."""
    return all(0 <= c["byte_start"] < c["byte_end"] <= len(raw)
               and raw[c["byte_start"]:c["byte_end"]] == c["quote"].encode("utf-8") for c in cites)


def label_in_view(r: dict, raw: bytes) -> bool:
    return r["label"] is not None and r["label"]["byte_end"] <= len(raw)


def setting_metrics(rows: list[dict], views: dict, spans: dict, tau: float) -> dict:
    outs, lab_ans, lab_n = [], 0, 0
    for r in rows:
        d = resolve(views[r["id"]], spans[r["id"]], tau)
        outs.append(G.score(tuple(d["answer"]) if d["answer"] else None, r["numdays"]))
        if label_in_view(r, views[r["id"]]):
            lab_n += 1
            lab_ans += d["answer"] is not None
    t = S.tally(outs)
    t["label_coverage"] = round(lab_ans / lab_n, 4) if lab_n else 0.0
    return t


def select(grid: dict) -> tuple[int, float] | None:
    """12.3: lowest P-all wrong rate among settings with P-label coverage >= 0.50; ties to
    higher coverage, then the earlier checkpoint, then the lower tau."""
    ok = [(m["wrong_rate"] if m["wrong_rate"] is not None else 1.0, -m["coverage"], ck, tau)
          for (ck, tau), m in grid.items() if m["label_coverage"] >= MIN_LABEL_COVERAGE]
    if not ok:
        return None
    _, _, ck, tau = min(ok)
    return ck, tau


def strata(r: dict, raw: bytes, terciles: tuple[int, int]) -> dict[str, str]:
    """6.2 per-stratum keys of one row (on the narrative as shown)."""
    n = len(raw)
    ps = G.phrases(raw.decode("utf-8"))
    k = len(ps) if ps is not None else G.MAX_PHRASES + 1
    return {"manufacturer": "yes" if r["manufacturer"] else "no", "varzos": "yes" if r["varzos"] else "no",
            "length": "short" if n <= terciles[0] else ("medium" if n <= terciles[1] else "long"),
            "phrases": "0" if k == 0 else ("1" if k == 1 else "2+")}


def span_metrics(pairs: list[tuple[tuple[int, int] | None, list[tuple[int, int]]]]) -> dict:
    """Exact and overlap P/R/F1 of cited spans against label spans (P-label, 6.2).  One
    gold span per row; a row's predicted spans are its citations."""
    tp_e = tp_o = n_pred = n_gold = 0
    for gold, preds in pairs:
        n_pred += len(preds)
        if gold is None:
            continue
        n_gold += 1
        tp_e += any(p == gold for p in preds)
        tp_o += any(p[0] < gold[1] and gold[0] < p[1] for p in preds)

    def f(tp):
        pr = tp / n_pred if n_pred else 0.0
        rc = tp / n_gold if n_gold else 0.0
        return dict(precision=round(pr, 4), recall=round(rc, 4), f1=round(2 * pr * rc / (pr + rc), 4) if pr + rc else 0.0)

    return dict(exact=f(tp_e), overlap=f(tp_o), gold=n_gold, predicted=n_pred)


def arm_report(rows, decide, views, terciles) -> dict:
    """right/wrong/abstain overall and per stratum for one arm; ``decide(r) -> (answer, cites)``."""
    outs, by, valid, answered = [], {}, 0, 0
    for r in rows:
        ans, cites = decide(r)
        o = G.score(tuple(ans) if ans else None, r["numdays"])
        outs.append(o)
        if ans is not None:
            answered += 1
            valid += cites is not None and cites_valid(views[r["id"]], cites)
        for k, v in strata(r, views[r["id"]], terciles).items():
            by.setdefault(f"{k}={v}", []).append(o)
    t = S.tally(outs)
    t["citation_validity"] = round(valid / answered, 4) if answered else None
    t["strata"] = {k: S.tally(v) for k, v in sorted(by.items())}
    return t


def cmd_select(a) -> None:
    dec_out = Path(a.decisions)
    paths.refuse_inside_repo(dec_out.parent, "--decisions directory")
    recs = read_reports(a.reports)
    dev = [r for r in recs if r["split"] == "dev"]
    pall = [r for r in dev if r["numdays"] is not None]
    views = {r["id"]: S.truncate(r["text"])[0].encode("utf-8") for r in dev}
    tags = {}
    for item in a.tags:
        ck, path = item.split("=", 1)
        with open(path, encoding="utf-8") as fh:
            tags[int(ck)] = {o["id"]: o["spans"] for o in map(json.loads, fh.read().split("\n")[:-1])}
    grid = {(ck, tau): setting_metrics(pall, views, tags[ck], tau) for ck in sorted(tags) for tau in TAUS}
    chosen = select(grid)
    lens = sorted(len(views[r["id"]]) for r in pall)
    terciles = (lens[len(lens) // 3], lens[2 * len(lens) // 3])
    mode = Counter(r["numdays"] for r in recs if r["split"] == "train" and r["numdays"] is not None).most_common(1)[0][0]
    sample_ids = {r["id"] for r in S.dev_sample(recs)}

    decisions = {}
    if chosen:
        ck, tau = chosen
        for r in dev:
            decisions[r["id"]] = resolve(views[r["id"]], tags[ck][r["id"]], tau)

    def arm_a(r):
        d = decisions[r["id"]]
        return d["answer"], d["cites"]

    def arm_a0(r):
        raw = views[r["id"]]
        x = G.a0_answer(raw.decode("utf-8"))
        if x is None:
            return None, None
        lo, hi, b0, b1 = x
        return [lo, hi], [dict(byte_start=b0, byte_end=b1, quote=raw[b0:b1].decode("utf-8", "replace"))]

    def arm_m(r):
        return [mode, mode], None

    arms = {"A": arm_a, "A0": arm_a0, "M": arm_m} if chosen else {"A0": arm_a0, "M": arm_m}
    rep = {"selection": {"grid": {f"{ck}@{tau}": m for (ck, tau), m in sorted(grid.items())},
                         "selected": {"checkpoint": chosen[0], "tau": chosen[1]} if chosen else None,
                         "rule": "min P-all wrong rate s.t. P-label coverage >= 0.50; ties: coverage, checkpoint, tau"},
           "majority_numdays": mode, "length_terciles_bytes": list(terciles),
           "dev_rows": len(dev), "p_all": len(pall), "sample_400_rows": len(sample_ids),
           "truncated_rows_p_all": sum(S.truncate(r["text"])[1] for r in pall),
           "full_dev": {k: arm_report(pall, f, views, terciles) for k, f in arms.items()},
           "sample_400": {k: arm_report([r for r in pall if r["id"] in sample_ids], f, views, terciles)
                          for k, f in arms.items()}}
    if chosen:
        plab = [r for r in pall if label_in_view(r, views[r["id"]])]
        pairs = [((r["label"]["byte_start"], r["label"]["byte_end"]),
                  [(c["byte_start"], c["byte_end"]) for c in decisions[r["id"]]["cites"]]) for r in plab]
        rep["span_metrics_p_label"] = span_metrics(pairs)
        rep["why"] = dict(sorted(Counter(decisions[r["id"]]["why"] for r in pall).items()))
        d1 = hashlib.sha256(canon([decisions[r["id"]] for r in dev]).encode()).hexdigest()
        d2 = hashlib.sha256(canon([resolve(views[r["id"]], tags[chosen[0]][r["id"]], chosen[1])
                                   for r in dev]).encode()).hexdigest()
        rep["replay"] = {"decisions_sha256": d1, "replayed_sha256": d2, "identical": d1 == d2}
    with paths.open_private(dec_out, "--decisions") as fh:
        for rid in sorted(decisions, key=S._row_key):
            fh.write(canon(dict(id=rid, **decisions[rid])) + "\n")
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    print(json.dumps(rep["selection"]["selected"]), json.dumps({k: {x: v[x] for x in ("coverage", "wrong_rate")}
                                                               for k, v in rep["full_dev"].items()}))


# ---------------------------------------------------------------------------------------
# plus (README 15.5): A-cand with the date reader D as fallback, selected by the owner's bar
# ---------------------------------------------------------------------------------------
TAUS15 = (0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.7, 0.9)
VARIANT_ORDER = {"v1": 0, "v2": 1}


def combine(cand: dict, date: dict) -> tuple[dict, bool]:
    """A+ (README 15.5, as amended by 16.3): A-cand answers first; D answers when A-cand
    abstains.  When BOTH answer and their intervals do not meet, the two readings of the
    same report disagree, and A+ abstains (``why: clash``).

    Why fail closed rather than prefer one: on train, when the phrase grammar and the date
    reader disagree, each is right about as often as the other (16.3), so neither answer
    can be defended to an auditor.  Returns (decision, whether there was a clash).

        A-cand   D        A+
        answer   none     A-cand
        none     answer   D
        answer   answer   A-cand if the intervals meet, else abstain (clash)
        none     none     abstain
    """
    if cand["answer"] is not None:
        clash = date["answer"] is not None and not (cand["answer"][0] <= date["answer"][1]
                                                     and date["answer"][0] <= cand["answer"][1])
        if clash:
            return dict(answer=None, why="clash", cites=[], source=None), True
        return dict(cand, source="cand"), False
    if date["answer"] is not None:
        return dict(date, source="date"), False
    return dict(answer=None, why=f"{cand['why']}+{date['why']}", cites=[], source=None), False


def select_plus(grid: dict) -> tuple[tuple, str]:
    """16.3 selection over checkpoint x tau, on dev phrase-answerable rows (the bar of 15.1).

        1. settings with abstention <= 2% AND wrong <= 2%: lowest P-all wrong rate
        2. else settings with abstention <= 2%: lowest phrase-answerable wrong rate
        3. else lowest phrase-answerable abstention

    Ties: P-all wrong rate, v1 over v2, checkpoint, tau.  Returns (key, which tier chose):
    "both", "abstention" or "none" -- how much of the bar was met on dev."""
    def wr(m):
        return m["p_all"]["wrong_rate"] if m["p_all"]["wrong_rate"] is not None else 1.0

    def pw(m):
        w = m["bar"]["phrase"]["wrong_rate"]
        return w if w is not None else 1.0

    def order(k):
        return (VARIANT_ORDER[k[0]], k[1], k[2])

    def abst(m):
        a = m["bar"]["phrase"]["abstain_rate"]
        return a if a is not None else 1.0

    ok = [k for k, m in grid.items() if abst(m) <= S.BAR_ABSTAIN]
    both = [k for k in ok if pw(grid[k]) <= S.BAR_WRONG]
    if both:
        return min(both, key=lambda k: (wr(grid[k]), *order(k))), "both"
    if ok:
        return min(ok, key=lambda k: (pw(grid[k]), wr(grid[k]), *order(k))), "abstention"
    return min(grid, key=lambda k: (abst(grid[k]), wr(grid[k]), *order(k))), "none"


def cmd_plus(a) -> None:
    import dates as D

    dec_out = Path(a.decisions)
    paths.refuse_inside_repo(dec_out.parent, "--decisions directory")
    recs = read_reports(a.reports)
    dev = [r for r in recs if r["split"] == "dev"]
    pall = [r for r in dev if r["numdays"] is not None]
    shown = {r["id"]: S.truncate(r["text"])[0] for r in dev}
    views = {k: v.encode("utf-8") for k, v in shown.items()}
    kinds = {r["id"]: S.answerable(r, len(views[r["id"]])) for r in pall}
    dread = {r["id"]: D.read(shown[r["id"]]) for r in pall}
    cands = {}
    for item in a.cands:
        key, path = item.split("=", 1)
        var, ck = key.split(":")
        with open(path, encoding="utf-8") as fh:
            cands[(var, int(ck))] = {o["id"]: o["cands"] for o in map(json.loads, fh.read().split("\n")[:-1])}

    def outcome(ans, r):
        return G.score(tuple(ans) if ans else None, r["numdays"])

    grid = {}
    for (var, ck), cc in sorted(cands.items()):
        for tau in TAUS15:
            outs, pairs = [], []
            for r in pall:
                d, _ = combine(decide_cand(views[r["id"]], cc[r["id"]], tau), dread[r["id"]])
                o = outcome(d["answer"], r)
                outs.append(o)
                pairs.append((kinds[r["id"]], o))
            grid[(var, ck, tau)] = dict(p_all=S.tally(outs), bar=S.bar(pairs))
    key, met = select_plus(grid)
    var, ck, tau = key
    lens = sorted(len(views[r["id"]]) for r in pall)
    terciles = (lens[len(lens) // 3], lens[2 * len(lens) // 3])
    sample_ids = {r["id"] for r in S.dev_sample(recs)}

    final, clashes, sources = {}, 0, Counter()
    for r in dev:
        dr = dread.get(r["id"]) or D.read(shown[r["id"]])
        d, clash = combine(decide_cand(views[r["id"]], cands[key[:2]][r["id"]], tau), dr)
        final[r["id"]] = d
        if r["numdays"] is not None:
            clashes += clash
            sources[d["source"] or "abstain"] += 1

    a0 = {r["id"]: G.a0_answer(shown[r["id"]]) for r in pall}
    a1 = {}
    if a.armA_decisions:
        with open(a.armA_decisions, encoding="utf-8") as fh:
            a1 = {o["id"]: o["answer"] for o in map(json.loads, fh.read().split("\n")[:-1])}
    mode = Counter(r["numdays"] for r in recs if r["split"] == "train" and r["numdays"] is not None).most_common(1)[0][0]
    answers = {
        "A+": lambda r: final[r["id"]]["answer"],
        "A-cand": lambda r: decide_cand(views[r["id"]], cands[key[:2]][r["id"]], tau)["answer"],
        "D": lambda r: dread[r["id"]]["answer"],
        "A0": lambda r: None if a0[r["id"]] is None else list(a0[r["id"]][:2]),
        "M": lambda r: [mode, mode],
    }
    if a1:
        answers["A (12.3, v1)"] = lambda r: a1[r["id"]]
    rep = {"grid": {f"{v}:{c}@{t}": m for (v, c, t), m in sorted(grid.items())},
           "selected": {"variant": var, "checkpoint": ck, "tau": tau, "phrase_bar_met_on_dev": met},
           "answerable_counts": {k: sum(k in x for x in kinds.values()) for k in ("phrase", "date")}
           | {"any": sum(bool(x) for x in kinds.values())},
           "a_plus_sources": dict(sorted(sources.items())), "cand_date_clashes": clashes,
           "arms": {}}
    for name, f in answers.items():
        for scope, rows in (("full_dev", pall), ("sample_400", [r for r in pall if r["id"] in sample_ids])):
            outs = [outcome(f(r), r) for r in rows]
            rep["arms"].setdefault(name, {})[scope] = dict(
                p_all=S.tally(outs), bar=S.bar([(kinds[r["id"]], o) for r, o in zip(rows, outs)]))
    by = {}
    for r in pall:
        o = outcome(final[r["id"]]["answer"], r)
        for k, v in strata(r, views[r["id"]], terciles).items():
            by.setdefault(f"{k}={v}", []).append(o)
    rep["arms"]["A+"]["strata"] = {k: S.tally(v) for k, v in sorted(by.items())}
    answered = [r for r in pall if final[r["id"]]["answer"] is not None]
    rep["arms"]["A+"]["citation_validity"] = round(sum(cites_valid(views[r["id"]], final[r["id"]]["cites"])
                                                       and bool(final[r["id"]]["cites"]) for r in answered)
                                                   / len(answered), 4) if answered else None
    d1 = hashlib.sha256(canon([final[r["id"]] for r in dev]).encode()).hexdigest()
    d2 = hashlib.sha256(canon([combine(decide_cand(views[r["id"]], cands[key[:2]][r["id"]], tau),
                                       D.read(shown[r["id"]]))[0] for r in dev]).encode()).hexdigest()
    rep["replay"] = {"decisions_sha256": d1, "replayed_sha256": d2, "identical": d1 == d2}
    with paths.open_private(dec_out, "--decisions") as fh:
        for rid in sorted(final, key=S._row_key):
            fh.write(canon(dict(id=rid, **final[rid])) + "\n")
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    print(json.dumps(rep["selected"]))
    for name, v in rep["arms"].items():
        m, b = v["full_dev"]["p_all"], v["full_dev"]["bar"]
        print(f"{name:14s} cov {m['coverage']:.3f} wrong {m['wrong_rate']} | phrase abstain "
              f"{b['phrase']['abstain_rate']} wrong {b['phrase']['wrong_rate']} | date abstain "
              f"{b['date']['abstain_rate']} wrong {b['date']['wrong_rate']}")


# ---------------------------------------------------------------------------------------
# frozen (README 6.5, 16.6): the frozen arms, unchanged, on one split -- no selection here
# ---------------------------------------------------------------------------------------
def file_sha256(path: str) -> str:
    with open(path, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def cmd_frozen(a) -> None:
    """Apply the frozen arms to ``--split`` and score them.  Nothing is chosen: the settings
    come in as arguments (16.6), the inputs come in as recorded files, and every number is
    computed once.  Run on dev first, it must reproduce the dev results exactly -- the check
    that the plumbing, not the arms, is what changed.

        A+   decide_cand(cands, tau_plus), falling back to D v2; a clash abstains (16.3)
        A    the 12.3 resolver on recorded tags at tau_a
        A0   the grammar alone;  M  the train majority;  A-cand and D reported alone too
    """
    import dates as D

    outs = [Path(a.decisions_plus), Path(a.decisions_a)]
    for o in outs:
        paths.refuse_inside_repo(o.parent, "decisions directory")
    recs = read_reports(a.reports)
    rows = [r for r in recs if r["split"] == a.split]
    pall = [r for r in rows if r["numdays"] is not None]
    shown = {r["id"]: S.truncate(r["text"])[0] for r in rows}
    views = {k: v.encode("utf-8") for k, v in shown.items()}
    kinds = {r["id"]: S.answerable(r, len(views[r["id"]])) for r in pall}

    def load(path, key):
        with open(path, encoding="utf-8") as fh:
            got = {o["id"]: o[key] for o in map(json.loads, fh.read().split("\n")[:-1])}
        if set(got) != {r["id"] for r in rows}:
            raise SystemExit(f"{path}: rows do not match the {a.split} split")
        return got

    tags, cands = load(a.tags_a, "spans"), load(a.cands, "cands")
    mode = Counter(r["numdays"] for r in recs if r["split"] == "train" and r["numdays"] is not None).most_common(1)[0][0]
    terciles = tuple(int(x) for x in a.terciles.split(","))
    sample_ids = {r["id"] for r in S.dev_sample(recs, a.split)}

    dread = {r["id"]: D.read(shown[r["id"]]) for r in rows}
    cand = {r["id"]: decide_cand(views[r["id"]], cands[r["id"]], a.tau_plus) for r in rows}
    plus, clashes, sources = {}, 0, Counter()
    for r in rows:
        d, clash = combine(cand[r["id"]], dread[r["id"]])
        plus[r["id"]] = d
        if r["numdays"] is not None:
            clashes += clash
            sources[d["source"] or ("clash" if clash else "abstain")] += 1
    arm_a = {r["id"]: resolve(views[r["id"]], tags[r["id"]], a.tau_a) for r in rows}

    def a0(r):
        x = G.a0_answer(shown[r["id"]])
        if x is None:
            return None, None
        raw = views[r["id"]]
        return [x[0], x[1]], [dict(byte_start=x[2], byte_end=x[3], quote=raw[x[2]:x[3]].decode("utf-8", "replace"))]

    arms = {
        "A+": lambda r: (plus[r["id"]]["answer"], plus[r["id"]]["cites"]),
        "A": lambda r: (arm_a[r["id"]]["answer"], arm_a[r["id"]]["cites"]),
        "A-cand": lambda r: (cand[r["id"]]["answer"], cand[r["id"]]["cites"]),
        "D": lambda r: (dread[r["id"]]["answer"], dread[r["id"]]["cites"]),
        "A0": a0,
        "M": lambda r: ([mode, mode], None),
    }
    rep = {"split": a.split, "frozen": {"tau_plus": a.tau_plus, "tau_a": a.tau_a, "terciles": list(terciles)},
           "inputs_sha256": {"cands": file_sha256(a.cands), "tags_a": file_sha256(a.tags_a)},
           "rows": len(rows), "p_all": len(pall), "sample_400_rows": len(sample_ids),
           "answerable_counts": {k: sum(k in x for x in kinds.values()) for k in ("phrase", "date")}
           | {"any": sum(bool(x) for x in kinds.values())},
           "a_plus_sources": dict(sorted(sources.items())), "cand_date_clashes": clashes,
           "majority_numdays": mode, "arms": {}}
    for name, f in arms.items():
        for scope, rr in (("full", pall), ("sample_400", [r for r in pall if r["id"] in sample_ids])):
            o = [G.score(tuple(f(r)[0]) if f(r)[0] else None, r["numdays"]) for r in rr]
            rep["arms"].setdefault(name, {})[scope] = dict(
                p_all=S.tally(o), bar=S.bar([(kinds[r["id"]], x) for r, x in zip(rr, o)]))
        rep["arms"][name]["report"] = arm_report(pall, f, views, terciles)
    rep["arms"]["A+"]["why"] = dict(sorted(Counter(plus[r["id"]]["why"] for r in pall).items()))
    rep["arms"]["A"]["why"] = dict(sorted(Counter(arm_a[r["id"]]["why"] for r in pall).items()))

    def digest(ds):
        return hashlib.sha256(canon([ds[r["id"]] for r in rows]).encode()).hexdigest()

    rep["replay"] = {
        "A+": digest(plus) == digest({r["id"]: combine(decide_cand(views[r["id"]], cands[r["id"]], a.tau_plus),
                                                       D.read(shown[r["id"]]))[0] for r in rows}),
        "A": digest(arm_a) == digest({r["id"]: resolve(views[r["id"]], tags[r["id"]], a.tau_a) for r in rows}),
        "decisions_sha256": {"A+": digest(plus), "A": digest(arm_a)}}
    for path, ds in zip(outs, (plus, arm_a)):
        with paths.open_private(path, "decisions") as fh:
            for rid in sorted(ds, key=S._row_key):
                fh.write(canon(dict(id=rid, **ds[rid])) + "\n")
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    for name, v in rep["arms"].items():
        m, b = v["full"]["p_all"], v["full"]["bar"]
        print(f"{name:7s} cov {m['coverage']:.3f} wrong {m['wrong_rate']} | phrase abstain "
              f"{b['phrase']['abstain_rate']} wrong {b['phrase']['wrong_rate']} | date abstain "
              f"{b['date']['abstain_rate']} wrong {b['date']['wrong_rate']}")


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("tag")
    t.add_argument("--reports", required=True)
    t.add_argument("--weights", required=True)
    t.add_argument("--out", required=True)
    t.add_argument("--split", choices=("dev", "test"), default="dev")
    s = sub.add_parser("select")
    s.add_argument("--reports", required=True)
    s.add_argument("--tags", nargs="+", required=True, help="CHECKPOINT=path pairs")
    s.add_argument("--out", required=True)
    s.add_argument("--decisions", required=True)
    c = sub.add_parser("cands")
    c.add_argument("--reports", required=True)
    c.add_argument("--weights", required=True)
    c.add_argument("--out", required=True)
    c.add_argument("--split", choices=("dev", "test"), default="dev")
    q = sub.add_parser("plus")
    q.add_argument("--reports", required=True)
    q.add_argument("--cands", nargs="+", required=True, help="VARIANT:CHECKPOINT=path, e.g. v1:2000=c2000.jsonl")
    q.add_argument("--armA-decisions", dest="armA_decisions", default="")
    q.add_argument("--out", required=True)
    q.add_argument("--decisions", required=True)
    f = sub.add_parser("frozen")
    f.add_argument("--reports", required=True)
    f.add_argument("--split", choices=("dev", "test"), required=True)
    f.add_argument("--cands", required=True, help="A+ candidates for the split (frozen checkpoint)")
    f.add_argument("--tau-plus", dest="tau_plus", type=float, required=True)
    f.add_argument("--tags-a", dest="tags_a", required=True, help="arm A tags for the split (frozen checkpoint)")
    f.add_argument("--tau-a", dest="tau_a", type=float, required=True)
    f.add_argument("--terciles", required=True, help="lo,hi length terciles in bytes (dev's, 6.2)")
    f.add_argument("--out", required=True)
    f.add_argument("--decisions-plus", dest="decisions_plus", required=True)
    f.add_argument("--decisions-a", dest="decisions_a", required=True)
    a = ap.parse_args(argv)
    {"tag": cmd_tag, "select": cmd_select, "cands": cmd_cands, "plus": cmd_plus, "frozen": cmd_frozen}[a.cmd](a)


if __name__ == "__main__":
    main()
