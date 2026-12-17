"""llm_report.py -- score recorded LLM completions on dev (README 12.4, 12.5), with no model.

Reads the raw completions ``llm_arm.py run`` recorded, applies ``score.llm_answer`` against
the narrative each model was shown (the same 2,000-byte cut), and writes counts only:

* right / wrong / abstain, coverage, wrong rate with Wilson bounds;
* citation validity (share of answers whose quote passes the strict byte check), how many
  answers used the grammar benefit, and why rows abstained;
* the 6.2 per-stratum breakdown;
* cost: wall seconds and tokens per report;
* a pilot check (parse rate, seconds per report) when given pilot files.

Also writes a local per-row decision file (outside the repository) for the 6.7 adjudication.

Usage::

    python -I llm_report.py --reports R.jsonl --run qwen=Q.jsonl --run phi=P.jsonl \\
        --out dev_llm.json --decisions D.jsonl [--pilot qwen=QP.jsonl ...]
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import sys
from collections import Counter
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "builder"))
sys.path.insert(0, os.path.join(ROOT, "extractor"))

import onset as G  # noqa: E402
import paths  # noqa: E402
import score as S  # noqa: E402
from evaluate import strata  # noqa: E402


def read_jsonl(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        return [json.loads(x) for x in fh.read().split("\n") if x]


def _pairs(items: list[str]) -> dict[str, str]:
    return dict(x.split("=", 1) for x in items or [])


def cost(runs: list[dict]) -> dict:
    w = [r["wall_s"] for r in runs]
    return dict(rows=len(runs), wall_s_mean=round(statistics.fmean(w), 2) if w else None,
                wall_s_median=round(statistics.median(w), 2) if w else None,
                prompt_tokens_mean=round(statistics.fmean(r["prompt_tokens"] for r in runs), 1) if runs else None,
                gen_tokens_mean=round(statistics.fmean(r["gen_tokens"] for r in runs), 1) if runs else None,
                hit_max_tokens=sum(r["finish_reason"] == "length" for r in runs))


def score_run(rows: list[dict], runs: dict[str, dict], terciles) -> tuple[dict, dict]:
    outs, why, by, pairs = [], Counter(), {}, []
    cited = widened = answered = 0
    decisions = {}
    for r in rows:
        shown, _ = S.truncate(r["text"])
        d = S.llm_answer(runs[r["id"]]["raw"], shown)
        decisions[r["id"]] = d
        o = G.score(tuple(d["answer"]) if d["answer"] else None, r["numdays"])
        outs.append(o)
        pairs.append((S.answerable(r, len(shown.encode("utf-8"))), o))
        why[d["why"]] += 1
        if d["answer"] is not None:
            answered += 1
            cited += d["cited"]
            widened += d["widened"]
        for k, v in strata(r, shown.encode("utf-8"), terciles).items():
            by.setdefault(f"{k}={v}", []).append(o)
    t = S.tally(outs)
    t.update(citation_validity=round(cited / answered, 4) if answered else None, uncited=answered - cited,
              widened_by_grammar=widened, why=dict(sorted(why.items())),
              strata={k: S.tally(v) for k, v in sorted(by.items())}, bar=S.bar(pairs))
    return t, decisions


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--reports", required=True)
    ap.add_argument("--run", nargs="+", required=True, help="MODEL=completions.jsonl")
    ap.add_argument("--pilot", nargs="*", default=[], help="MODEL=pilot.jsonl")
    ap.add_argument("--terciles", default="", help="lo,hi length terciles in bytes (from dev_armA.json)")
    ap.add_argument("--out", required=True)
    ap.add_argument("--decisions", required=True)
    ap.add_argument("--split", choices=("dev", "test"), default="dev")
    a = ap.parse_args(argv)
    paths.refuse_inside_repo(Path(a.decisions).parent, "--decisions directory")
    recs = read_jsonl(a.reports)
    rows = S.dev_sample(recs, a.split)
    if a.terciles:
        terciles = tuple(int(x) for x in a.terciles.split(","))
    else:
        lens = sorted(len(S.truncate(r["text"])[0].encode()) for r in S.p_all(recs, a.split))
        terciles = (lens[len(lens) // 3], lens[2 * len(lens) // 3])
    rep = {"split": a.split, "sample_rows": len(rows), "length_terciles_bytes": list(terciles), "arms": {}, "pilot": {}}
    all_dec = {}
    for model, path in _pairs(a.run).items():
        runs = {x["id"]: x for x in read_jsonl(path)}
        missing = [r["id"] for r in rows if r["id"] not in runs]
        if missing:
            raise SystemExit(f"{model}: {len(missing)} sample rows have no completion")
        bundles = {runs[r["id"]]["bundle"] for r in rows}
        t, dec = score_run(rows, runs, terciles)
        t["cost"] = cost([runs[r["id"]] for r in rows])
        t["prompt_bundles"] = sorted(bundles)
        t["truncated_rows"] = sum(runs[r["id"]]["truncated"] for r in rows)
        rep["arms"][model] = t
        all_dec[model] = dec
    for model, path in _pairs(a.pilot).items():
        pr = read_jsonl(path)
        parsed = sum(S.parse_llm(x["raw"])[0] is not None for x in pr)
        rep["pilot"][model] = dict(cost(pr), parsed=parsed, over_60s_budget=bool(pr) and statistics.fmean(
            x["wall_s"] for x in pr) > 60)
    with paths.open_private(a.decisions, "--decisions") as fh:
        for model, dec in all_dec.items():
            for rid in sorted(dec, key=S._row_key):
                fh.write(json.dumps(dict(model=model, id=rid, **dec[rid]), sort_keys=True) + "\n")
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    print(json.dumps({m: {k: v[k] for k in ("coverage", "wrong_rate", "citation_validity")}
                      for m, v in rep["arms"].items()}))


if __name__ == "__main__":
    main()
