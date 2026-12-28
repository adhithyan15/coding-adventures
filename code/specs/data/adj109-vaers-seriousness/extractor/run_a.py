"""run_a.py -- arm A on a split: tag with a checkpoint, then score against the flags (README 15.2).

    python3 -I extractor/run_a.py tag  --reports R.jsonl --split dev --weights W.npz --out PRIVATE/spans_dev_s3000.jsonl
    python3 -I extractor/run_a.py eval --reports R.jsonl --split dev --spans step3000=PRIVATE/spans_dev_s3000.jsonl ... \
                                      --out results/2019/dev_armA.json

``tag`` writes one line per report: its id, every decoded span (criterion, bytes, score)
and the sha256 of the window logits (the replay witness). That is per-report output, so
it goes through ``paths.open_private`` and never into the repository.

``eval`` turns spans into facts (``ser_core.facts_from_spans``: cue rules over the same
cut), decides with the rulebook, and scores every (checkpoint, tau) cell with the same
metrics as A0 and K (evaluate.py). It writes counts only.

Selection rule (README 15.2, fixed before the first dev score was read): the cell with
the highest F1 for "serious" on dev; ties go to the higher PPV, then the earlier
checkpoint, then the higher tau. The selected cell is frozen before test.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.dirname(HERE))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "builder"))

import paths  # noqa: E402
import ser_core as C  # noqa: E402

import evaluate as E  # noqa: E402

TAUS = (0.3, 0.5, 0.7, 0.9)


def cmd_tag(a) -> None:
    rows = [r for r in E.read_reports(a.reports) if r["split"] == a.split]
    p = C.load_weights(a.weights)
    t0 = time.time()
    with paths.open_private(a.out, "--out") as fh:
        for r in rows:
            spans, wsha = C.tag(p, C.X.shown(r["text"]).encode("utf-8"), a.whole_words, a.majority_words)
            fh.write(json.dumps({"id": r["id"], "spans": spans, "logits_sha256": wsha}, sort_keys=True) + "\n")
    print(f"tagged {len(rows)} reports in {time.time() - t0:.1f}s -> {a.out}")


def read_spans(path: str) -> dict[str, list[dict]]:
    with open(path, encoding="utf-8") as fh:
        return {d["id"]: d["spans"] for d in (json.loads(x) for x in fh.read().split("\n") if x)}


def arm_a(r: dict, spans: list[dict], tau: float) -> dict:
    return C.R.decide(C.facts_from_spans(r["text"], r["vax_year"], spans, tau))


def select(cells: dict) -> str:
    """The selection rule in the module docstring."""
    def key(name):
        s = cells[name]["serious"]
        ck, tau = name.split("@")
        return (-(s["f1"] or 0.0), -(s["ppv"] or 0.0), int(ck.replace("step", "")), -float(tau))
    return min(cells, key=key)


def cmd_eval(a) -> None:
    rows = [r for r in E.read_reports(a.reports) if r["split"] == a.split]
    a0 = {r["id"]: E.arm_a0(r) for r in rows}
    ans = E.answerable(rows, a0)
    cells = {}
    for spec in a.spans:
        ck, path = spec.split("=", 1)
        sp = read_spans(path)
        missing = [r["id"] for r in rows if r["id"] not in sp]
        if missing:
            raise SystemExit(f"{path}: {len(missing)} reports of {a.split} were not tagged")
        for tau in TAUS:
            dec = {r["id"]: arm_a(r, sp[r["id"]], tau) for r in rows}
            cells[f"{ck}@{tau}"] = {"serious": E.confusion(rows, dec), "per_criterion": E.per_criterion(rows, dec),
                                    "bar": E.bar(rows, dec, ans), "rejections": E.rejection_counts(rows, dec)}
    out = {"split": a.split, "rows": len(rows), "answerable_rows": len(ans), "taus": list(TAUS),
           "cells": cells, "selected": select(cells)}
    Path(a.out).write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for name, v in cells.items():
        s, b = v["serious"], v["bar"]["any"]
        print(f"{name:14s} sens {s['sensitivity']} ppv {s['ppv']} f1 {s['f1']}  "
              f"bar: abstain {b['abstain_rate']} wrong {b['wrong_rate']}")
    print("selected:", out["selected"])


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("tag")
    t.add_argument("--reports", required=True)
    t.add_argument("--split", choices=("dev", "test"), required=True)
    t.add_argument("--weights", required=True)
    t.add_argument("--out", required=True)
    rule = t.add_mutually_exclusive_group()
    rule.add_argument("--whole-words", action="store_true",
                      help="decode with the whole-word rule of README 18 (labels change only at word boundaries)")
    rule.add_argument("--majority-words", action="store_true",
                      help="snap spans to the words they cover by more than half (README 19)")
    e = sub.add_parser("eval")
    e.add_argument("--reports", required=True)
    e.add_argument("--split", choices=("dev", "test"), required=True)
    e.add_argument("--spans", nargs="+", required=True, help="CHECKPOINT=PATH, e.g. step3000=/scratch/spans.jsonl")
    e.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    {"tag": cmd_tag, "eval": cmd_eval}[a.cmd](a)


if __name__ == "__main__":
    main()
