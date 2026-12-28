"""llm_report.py -- score the LLM arms against the flags, beside A0 (and A) on the same rows (README 15.5).

    python3 -I arms/llm_report.py --reports R.jsonl --run qwen:direct=PRIVATE/qwen_direct.jsonl ... \
        [--arm-a-spans PRIVATE/spans_dev.jsonl --arm-a-tau 0.5] --out results/2019/dev_llm.json

For every completion file (``model:variant=path``) it reports:

* **on the seeded 400** (``score_llm.seeded_ids``): serious against the flags (sensitivity,
  PPV, F1, specificity, Wilson intervals) and per criterion. B-direct twice (raw and
  verified), B-facts once. A0, K, and optionally A, on the same 400 rows;
* **on every answerable dev report**: the owner's bar (abstain and wrong rates);
* **defensibility**: quotes (or facts) given and the share found verbatim; parse failures;
  completions cut off at the token limit;
* **cost**: mean and median wall seconds per report, and the extrapolation to all 50,742
  reports of 2019 at that mean.

A row the arm did not run (a resumed run that is not finished) makes the report refuse to
write: a partial run must not be scored as complete. Counts only; nothing per report.
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import sys
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "extractor"))

import llm_ser as L  # noqa: E402
import score_llm as S  # noqa: E402

import evaluate as E  # noqa: E402

YEAR_REPORTS = 50742


def read_jsonl(path: str) -> list[dict]:
    out = []
    with open(path, encoding="utf-8") as fh:
        for n, x in enumerate(fh.read().split("\n"), 1):
            if x:
                try:
                    out.append(json.loads(x))
                except (ValueError, RecursionError):
                    raise SystemExit(f"{path} line {n}: not JSON; refusing to score") from None
    return out


def run_name(name: str) -> tuple[str, str]:
    """``MODEL:VARIANT``, both checked against the runner's own lists."""
    model, sep, variant = name.partition(":")
    if not sep or model not in L.MODELS or variant not in L.VARIANTS:
        raise SystemExit(f"--run {name!r}: expected MODEL:VARIANT with MODEL in {sorted(L.MODELS)} "
                         f"and VARIANT in {list(L.VARIANTS)}")
    return model, variant


def metrics(rows: list[dict], dec: dict[str, dict]) -> dict:
    return {"serious": E.confusion(rows, dec), "per_criterion": E.per_criterion(rows, dec)}


def score_run(dev: list[dict], seeded: set[str], ans: dict, comps: list[dict], tag: str, variant: str,
              bundle: str) -> dict:
    """Score one finished run. Every completion must carry this model ``tag``, this ``variant``
    and the committed frozen ``bundle``: output from another model, or from prompts that were
    never frozen, is refused rather than scored under the wrong name."""
    bad = sum((c.get("model"), c.get("variant"), c.get("bundle")) != (tag, variant, bundle) for c in comps)
    if bad:
        raise SystemExit(f"{bad} completions are not {tag} on the frozen {variant} bundle; refusing to score")
    by_id = {c["id"]: c for c in comps}
    need = seeded | set(ans)
    missing = sorted(need - set(by_id))
    if missing:
        raise SystemExit(f"{len(missing)} sampled reports have no completion: the run is not finished")
    rows = [r for r in dev if r["id"] in need]
    s400 = [r for r in rows if r["id"] in seeded]
    out = {"rows": len(rows), "seeded": len(s400)}
    walls = [by_id[r["id"]]["wall_s"] for r in rows]
    out["cost"] = {"mean_wall_s": round(statistics.mean(walls), 3), "median_wall_s": round(statistics.median(walls), 3),
                   "year_days_at_mean": round(statistics.mean(walls) * YEAR_REPORTS / 86400, 1)}
    out["cut_at_limit"] = sum(by_id[r["id"]]["finish_reason"] == "length" for r in rows)
    if variant == "direct":
        d = {r["id"]: S.decide_direct(r["text"], by_id[r["id"]]["raw"]) for r in rows}
        for mode in ("raw", "verified"):
            dec = {k: v[mode] for k, v in d.items()}
            out[mode] = {"seeded400": metrics(s400, dec), "bar": E.bar(rows, dec, ans)}
        out["quotes"] = sum(v["quotes"] for v in d.values())
        out["quotes_found"] = sum(v["quotes_found"] for v in d.values())
    else:
        d = {r["id"]: S.decide_facts(r["text"], by_id[r["id"]]["raw"]) for r in rows}
        dec = {k: v["decision"] for k, v in d.items()}
        out["rulebook"] = {"seeded400": metrics(s400, dec), "bar": E.bar(rows, dec, ans),
                           "rejections": E.rejection_counts(s400, dec)}
        out["facts"] = sum(v["facts"] for v in d.values())
        out["facts_found"] = sum(v["facts_found"] for v in d.values())
    out["parse_failures"] = sum(v["why"] is not None for v in d.values())
    return out


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--reports", required=True)
    ap.add_argument("--run", nargs="+", required=True, help="MODEL:VARIANT=PATH")
    ap.add_argument("--arm-a-spans", help="arm A's tagged dev spans (run_a.py tag), to score A on the same rows")
    ap.add_argument("--arm-a-tau", type=float)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    dev = [r for r in E.read_reports(a.reports) if r["split"] == "dev"]
    a0 = {r["id"]: E.arm_a0(r) for r in dev}
    ans = E.answerable(dev, a0)
    seeded = S.seeded_ids(dev)
    s400 = [r for r in dev if r["id"] in seeded]
    out = {"seeded_rows": len(s400), "seeded_positives": sum(r["serious"] for r in s400),
           "answerable_rows": len(ans), "runs": {},
           "ours": {"A0": metrics(s400, a0), "K": metrics(s400, {r["id"]: E.arm_k(r) for r in s400})}}
    if a.arm_a_spans:
        import run_a
        sp = run_a.read_spans(a.arm_a_spans)
        da = {r["id"]: run_a.arm_a(r, sp[r["id"]], a.arm_a_tau) for r in dev}
        out["ours"]["A"] = metrics(s400, da) | {"bar": E.bar(dev, da, ans), "tau": a.arm_a_tau}
    for spec in a.run:
        name, sep, path = spec.partition("=")
        model, variant = run_name(name)
        out["runs"][name] = score_run(dev, seeded, ans, read_jsonl(path), L.MODELS[model].tag, variant,
                                      L.frozen_bundle(variant))
    Path(a.out).write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for k, v in out["ours"].items():
        s = v["serious"]
        print(f"{k:16s} sens {s['sensitivity']} ppv {s['ppv']} f1 {s['f1']}")
    for name, v in out["runs"].items():
        for mode in ("raw", "verified", "rulebook"):
            if mode in v:
                s, b = v[mode]["seeded400"]["serious"], v[mode]["bar"]["any"]
                print(f"{name + '/' + mode:24s} sens {s['sensitivity']} ppv {s['ppv']} f1 {s['f1']}  "
                      f"bar abstain {b['abstain_rate']} wrong {b['wrong_rate']}  {v['cost']['mean_wall_s']}s/report")


if __name__ == "__main__":
    main()
