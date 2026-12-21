"""evaluate.py -- arms K, A0 (with the rule ablation) and M against the flags (README 7, 8).

    python3 -I evaluate.py arms  --reports ser_reports.jsonl --split dev --out results/2019/dev_arms.json
    python3 -I evaluate.py audit --reports ser_reports.jsonl --n 60 --seed 109 --out SCRATCH/audit.txt
    python3 -I evaluate.py scale --reports ser_reports.jsonl --out results/2019/scale_a0.json

``arms`` writes counts only. ``audit`` writes a sheet of narrative excerpts for the phase-1
precision audit (README 10). The sheet goes through ``paths.open_private``, so it can never
land inside the repository.

Scoring one report (README 8)
-----------------------------
The reporter's flags are the reference. A report is *positive* when any of the six
seriousness flags is ticked::

                    arm says serious    not_serious    insufficient_evidence
    positive        TP                  FN             abstain (positive)
    negative        FP                  TN             abstain (negative)

    sensitivity = TP / positives      PPV = TP / (TP + FP)      specificity = TN / negatives

Per criterion ``c``, "predicted" means ``c`` is among the criteria met, and the reference
is ``c``'s own flag.

The owner's bar (README 6.3)
----------------------------
A report is answerable for ``c`` when A0 finds a fact of kind ``c`` that passes every gate,
and the flag for ``c`` is ticked: the text says it and the reporter ticked it. On those
reports an arm is right if it outputs serious with ``c`` among its criteria, abstains if it
says insufficient evidence, and is wrong otherwise.

A0 defines the answerable set, so it is right on all of it by construction. The bar is
informative for the arms that read differently (A, the LLMs). For A0 and K, the
informative numbers are on ALL reports.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import random
import sys
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
for sub in ("facts", "rulebook", "builder"):
    sys.path.insert(0, os.path.join(HERE, sub))

import extract as X  # noqa: E402
import lexicon as LX  # noqa: E402
import paths  # noqa: E402
import seriousness as R  # noqa: E402


def wilson(k: int, n: int, z: float = 1.96) -> list[float]:
    if n == 0:
        return [0.0, 1.0]
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return [round(c - h, 4), round(c + h, 4)]


def rate(k: int, n: int) -> float | None:
    return round(k / n, 4) if n else None


def read_reports(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        return [json.loads(x) for x in fh.read().split("\n") if x]


# ---------------------------------------------------------------------------------------
# Arms: each maps a report to a decision {"output", "criteria"}.
# ---------------------------------------------------------------------------------------
def arm_k(r: dict) -> dict:
    kinds = X.keyword_kinds(r["text"])
    return {"output": "serious" if kinds else "not_serious", "criteria": {k: [] for k in sorted(kinds)}}


def arm_a0(r: dict, off: frozenset = frozenset(), _cache: dict | None = None) -> dict:
    fs = _cache[r["id"]] if _cache is not None else X.facts(r["text"], r["vax_year"])
    return R.decide(fs, off)


def arm_m(_r: dict) -> dict:
    return {"output": "not_serious", "criteria": {}}


# ---------------------------------------------------------------------------------------
# Metrics.
# ---------------------------------------------------------------------------------------
def confusion(rows: list[dict], decisions: dict[str, dict]) -> dict:
    c = dict(tp=0, fn=0, fp=0, tn=0, abstain_pos=0, abstain_neg=0)
    for r in rows:
        out = decisions[r["id"]]["output"]
        pos = r["serious"]
        if out == "insufficient_evidence":
            c["abstain_pos" if pos else "abstain_neg"] += 1
        elif out == "serious":
            c["tp" if pos else "fp"] += 1
        else:
            c["fn" if pos else "tn"] += 1
    npos = c["tp"] + c["fn"] + c["abstain_pos"]
    nneg = c["fp"] + c["tn"] + c["abstain_neg"]
    sens, ppv = rate(c["tp"], npos), rate(c["tp"], c["tp"] + c["fp"])
    c.update(n=len(rows), positives=npos, sensitivity=sens, sensitivity_wilson=wilson(c["tp"], npos),
             ppv=ppv, ppv_wilson=wilson(c["tp"], c["tp"] + c["fp"]), specificity=rate(c["tn"], nneg),
             f1=round(2 * sens * ppv / (sens + ppv), 4) if sens and ppv else None)
    return c


def per_criterion(rows: list[dict], decisions: dict[str, dict]) -> dict:
    out = {}
    for kind in LX.CRITERIA:
        flag = LX.FLAG_OF[kind]
        tp = sum(1 for r in rows if r["flags"][flag] and kind in decisions[r["id"]]["criteria"])
        fp = sum(1 for r in rows if not r["flags"][flag] and kind in decisions[r["id"]]["criteria"])
        npos = sum(1 for r in rows if r["flags"][flag])
        out[kind] = dict(positives=npos, tp=tp, fp=fp, sensitivity=rate(tp, npos), ppv=rate(tp, tp + fp))
    return out


def answerable(rows: list[dict], a0: dict[str, dict]) -> dict[str, set]:
    """Row id -> the criteria it is answerable for (README 6.3)."""
    out = {}
    for r in rows:
        ks = {k for k in a0[r["id"]]["criteria"] if r["flags"][LX.FLAG_OF[k]]}
        if ks:
            out[r["id"]] = ks
    return out


def bar(rows: list[dict], decisions: dict[str, dict], ans: dict[str, set]) -> dict:
    res = {}
    for scope in ("any", *LX.CRITERIA):
        right = wrong = abst = 0
        for r in rows:
            ks = ans.get(r["id"], set())
            if not ks or (scope != "any" and scope not in ks):
                continue
            d = decisions[r["id"]]
            want = ks if scope == "any" else {scope}
            if d["output"] == "insufficient_evidence":
                abst += 1
            elif d["output"] == "serious" and want & set(d["criteria"]):
                right += 1
            else:
                wrong += 1
        n = right + wrong + abst
        if n:
            res[scope] = dict(n=n, right=right, wrong=wrong, abstain=abst, abstain_rate=rate(abst, n),
                              wrong_rate=rate(wrong, right + wrong), wrong_wilson=wilson(wrong, right + wrong),
                              meets_bar=abst / n <= 0.02 and (wrong / (right + wrong) if right + wrong else 0) <= 0.02)
    return res


def rejection_counts(rows: list[dict], decisions: dict[str, dict]) -> dict:
    """How often each gate rejected a criterion fact, split by whether the report is positive."""
    c: dict[str, int] = {}
    for r in rows:
        for kind, _, g in decisions[r["id"]].get("rejected", []):
            if kind in LX.CRITERIA:
                key = f"{g}_{'pos' if r['serious'] else 'neg'}"
                c[key] = c.get(key, 0) + 1
    return dict(sorted(c.items()))


def cmd_arms(a) -> None:
    rows = [r for r in read_reports(a.reports) if r["split"] == a.split]
    cache = {r["id"]: X.facts(r["text"], r["vax_year"]) for r in rows}
    a0 = {r["id"]: arm_a0(r, _cache=cache) for r in rows}
    ans = answerable(rows, a0)
    arms = {"K": {r["id"]: arm_k(r) for r in rows}, "A0": a0, "M": {r["id"]: arm_m(r) for r in rows}}
    for g in R.ABLATABLE:
        arms[f"A0-no-{g}"] = {r["id"]: arm_a0(r, frozenset({g}), cache) for r in rows}
    arms["A0-no-rules"] = {r["id"]: arm_a0(r, frozenset(R.ABLATABLE), cache) for r in rows}
    out = {"split": a.split, "rows": len(rows), "positives": sum(r["serious"] for r in rows),
           "answerable_rows": len(ans), "arms": {}}
    for name, dec in arms.items():
        out["arms"][name] = {"serious": confusion(rows, dec), "per_criterion": per_criterion(rows, dec),
                             "bar": bar(rows, dec, ans)}
    out["arms"]["A0"]["rejections"] = rejection_counts(rows, a0)
    Path(a.out).write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for name, v in out["arms"].items():
        s = v["serious"]
        print(f"{name:16s} sens {s['sensitivity']}  ppv {s['ppv']}  f1 {s['f1']}  spec {s['specificity']}  "
              f"abst+ {s['abstain_pos']} abst- {s['abstain_neg']}")


def cmd_audit(a) -> None:
    """A seeded sample of A0 facts that pass every gate, from TRAIN reports whose flag for that
    kind is ticked (README 6.2's verified spans), for a human or reviewer to read."""
    rows = [r for r in read_reports(a.reports) if r["split"] == "train"]
    cands = []
    for r in rows:
        t = X.shown(r["text"])
        for f in X.facts(r["text"], r["vax_year"]):
            if R.gate_of(f) is None and r["flags"][LX.FLAG_OF[f["kind"]]]:
                cands.append((r["id"], f, t))
    pick = random.Random(a.seed).sample(cands, min(a.n, len(cands)))
    with paths.open_private(a.out, "--out") as fh:
        for rid, f, t in pick:
            b = t.encode("utf-8")
            s, e = f["span"]
            ctx = (b[max(0, s - 200):s].decode("utf-8", "ignore") + "[[" + b[s:e].decode("utf-8") + "]]"
                   + b[e:e + 200].decode("utf-8", "ignore"))
            fh.write(f"=== {rid} {f['kind']} cues={f['cues']}\n  {ctx}\n\n")
    print(f"{len(pick)} of {len(cands)} verified spans -> {a.out}")


def span_ok(text: str, kind: str, span: list[int]) -> bool:
    """The byte check (README 8, defensibility): the cited bytes of the shown cut decode as
    UTF-8 and, read on their own, are again a lexicon mention of ``kind``. A span that fails
    is a citation that does not say what the decision claims it says."""
    b = X.shown(text).encode("utf-8")
    s, e = span
    if not 0 <= s < e <= len(b):
        return False
    try:
        cited = b[s:e].decode("utf-8")
    except UnicodeDecodeError:
        return False
    return any(k == kind for k, _, _ in LX.mentions(cited))


def decisions_digest(rows: list[dict], dec: dict[str, dict]) -> str:
    """sha256 over every decision in row order: two runs agree byte for byte iff equal."""
    h = hashlib.sha256()
    for r in rows:
        h.update(json.dumps([r["id"], dec[r["id"]]], sort_keys=True).encode("utf-8"))
    return h.hexdigest()


def cmd_scale(a, clock=None, peak_rss_kb=None) -> dict:
    """README 8, scale and defensibility: A0 over EVERY report of the year (all splits), twice.

    Records wall time and peak memory for the first pass, rulebook replay identity (the two
    passes' decision digests are equal), and the share of met criteria whose spans pass the
    byte check. The clock and the RSS probe are injected; the CLI binds the host ones."""
    rows = read_reports(a.reports)
    t0 = clock()
    first = {r["id"]: arm_a0(r) for r in rows}
    secs = clock() - t0
    second = {r["id"]: arm_a0(r) for r in rows}
    d1, d2 = decisions_digest(rows, first), decisions_digest(rows, second)
    by_id = {r["id"]: r for r in rows}
    cited = ok = 0
    for rid, d in first.items():
        for kind, spans in d["criteria"].items():
            for sp in spans:
                cited += 1
                ok += span_ok(by_id[rid]["text"], kind, sp)
    outs = [d["output"] for d in first.values()]
    out = {"arm": "A0", "reports": len(rows), "cores": 1, "seconds": round(secs, 2),
           "ms_per_report": round(1000 * secs / len(rows), 4) if rows else None,
           "reports_per_second": round(len(rows) / secs) if secs else None,
           "peak_rss_mb": round(peak_rss_kb() / 1024, 1),
           "outputs": {k: outs.count(k) for k in ("serious", "not_serious", "insufficient_evidence")},
           "replay_identical": d1 == d2, "decisions_sha256": d1,
           "cited_spans": cited, "cited_spans_byte_ok": ok}
    Path(a.out).write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(out, sort_keys=True))
    return out


def _host_peak_rss_kb() -> int:
    import resource
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("arms")
    p.add_argument("--reports", required=True)
    p.add_argument("--split", choices=("dev", "test", "train"), required=True)
    p.add_argument("--out", required=True)
    q = sub.add_parser("audit")
    q.add_argument("--reports", required=True)
    q.add_argument("--n", type=int, default=60)
    q.add_argument("--seed", type=int, default=109)
    q.add_argument("--out", required=True)
    s = sub.add_parser("scale")
    s.add_argument("--reports", required=True)
    s.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    if a.cmd == "scale":
        import time
        cmd_scale(a, clock=time.perf_counter, peak_rss_kb=_host_peak_rss_kb)
        return
    {"arms": cmd_arms, "audit": cmd_audit}[a.cmd](a)


if __name__ == "__main__":
    main()
