"""precision.py -- how often is a silver label right?  A deterministic check on a seeded sample (README 12.7).

    python3 silver/precision.py --data data --n 150 --out data/real_silver_precision.json

Nobody hand-labelled the silver spans, so their precision cannot be measured exactly.  This file gives
two bounds from two cue grammars that were written earlier for other purposes and never saw a model
output:

    B = llm_synth/ls_checks.classify_item(predicate, quote) -> the one value the quote's cues support
    A = phrasebank/cues.classify(quote)                     -> every (predicate, value) the quote's cues state

    verdict (by B)   meaning
    confirmed        B finds the gold value                      -> counted as correct (lower bound)
    contradicted     B finds another value of the same item      -> counted as a clear error
    silent           B finds no cue (or an ambiguous one)        -> unknown: paraphrase B cannot read

So ``confirmed / n`` is a lower bound on precision and ``1 - contradicted / n`` an upper bound.  A's
verdicts are reported beside B's (A is narrower: it refuses generic and multi-item sentences).

The sample: every silver fact, sorted by sha256("adj106-silver-precision:" + record id + fact id), first n.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import hashlib
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "llm_synth"))
sys.path.insert(0, str(HERE.parent / "phrasebank"))

import cues  # noqa: E402
import ls_checks  # noqa: E402

SALT = "adj106-silver-precision:"


def verdict_b(pred: str, value: str, quote: str) -> str:
    v, _ = ls_checks.classify_item(pred, quote)
    if v is None:
        return "silent"
    return "confirmed" if v == value else "contradicted"


def verdict_a(pred: str, value: str, quote: str) -> str:
    found, _ = cues.classify(quote)
    pv = {(p, v) for p, v, _ in found}
    if (pred, value) in pv:
        return "confirmed"
    if any(p == pred for p, _ in pv):
        return "contradicted"
    return "other_item" if pv else "silent"


def sample(records: list[dict], n: int) -> list[dict]:
    rows = []
    for r in records:
        for f in r["facts"]:
            key = hashlib.sha256((SALT + r["id"] + ":" + f["id"]).encode()).hexdigest()
            rows.append((key, {"id": r["id"], "fact": f["id"], "split": r["split"], "predicate": f["predicate"],
                               "value": f["value"], "byte_start": f["byte_start"], "byte_end": f["byte_end"],
                               "quote": f["quote"]}))
    rows.sort(key=lambda t: t[0])
    return [x for _, x in rows[:n]]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", required=True)
    ap.add_argument("--n", type=int, default=150)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    with gzip.open(Path(a.data) / "real_silver.jsonl.gz", "rt", encoding="utf-8") as fh:
        recs = [json.loads(ln) for ln in fh]
    s = sample(recs, a.n)
    tally_b, tally_a = collections.Counter(), collections.Counter()
    per = collections.defaultdict(collections.Counter)
    for x in s:
        x["B"] = verdict_b(x["predicate"], x["value"], x["quote"])
        x["A"] = verdict_a(x["predicate"], x["value"], x["quote"])
        tally_b[x["B"]] += 1
        tally_a[x["A"]] += 1
        per[f"{x['predicate']}={x['value']}"][x["B"]] += 1
    n = len(s)
    res = {"n": n, "rule": __doc__.split("\n\n")[2].strip(), "B": dict(tally_b), "A": dict(tally_a),
           "precision_lower_bound_B": tally_b["confirmed"] / n if n else None,
           "precision_upper_bound_B": 1 - tally_b["contradicted"] / n if n else None,
           "contradicted_rate_B": tally_b["contradicted"] / n if n else None,
           "per_class_B": {k: dict(v) for k, v in sorted(per.items())},
           "all_facts": sum(len(r["facts"]) for r in recs),
           "sample": [{k: v for k, v in x.items() if k != "quote"} for x in s]}
    Path(a.out).write_text(json.dumps(res, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: res[k] for k in ("n", "B", "A", "precision_lower_bound_B", "precision_upper_bound_B")}))


if __name__ == "__main__":
    main()
