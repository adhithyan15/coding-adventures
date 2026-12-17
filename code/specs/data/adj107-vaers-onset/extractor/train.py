"""train.py -- train arm A on the ADJ107 train split (README 12.1).

    python3 -I extractor/train.py --reports DIR/reports.jsonl --out WEIGHTS_DIR --meta results/2019/train_meta.json

Reads exactly the local reports file (records from builder/build.py) and keeps only the
train split; dev and test rows are dropped before any window is built. Writes the
checkpoints to WEIGHTS_DIR (outside the repository; weights are not committed, README 6.6)
and the meta record (digests, counts, hyperparameters, no text) to --meta.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import adj107_core as C  # noqa: E402

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "builder"))
import paths  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--reports", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--meta", required=True)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--steps", type=int, default=C.HP["steps"])
    ap.add_argument("--neg-mask", action="store_true", help="v2 (README 14.1): ignore context-passing phrases in neg rows")
    a = ap.parse_args(argv)
    if not os.path.isdir(a.out):
        raise SystemExit(f"--out {a.out} must be an existing directory")
    paths.refuse_inside_repo(Path(a.out), "--out")         # weights are not committed (README 6.6)
    with open(a.reports, "rb") as fh:
        blob = fh.read()
    # split on "\n" only: str.splitlines() also breaks at U+0085 and U+2028, which occur inside narratives
    recs = [json.loads(line) for line in blob.decode("utf-8").split("\n") if line]
    train = [r for r in recs if r["split"] == "train"]
    tw = C.build_windows(train, neg_mask=a.neg_mask)
    hp = dict(C.HP, steps=a.steps, ckpt=tuple(s for s in C.HP["ckpt"] if s <= a.steps) or (a.steps,))
    tag = "adj107v2" if a.neg_mask else "adj107"
    meta = C.train(tw, a.seed, os.path.join(a.out, f"{tag}_s{a.seed}"), hp)
    meta["variant"] = "v2-neg-mask" if a.neg_mask else "v1"
    meta["reports_sha256"] = hashlib.sha256(blob).hexdigest()
    meta["train_rows"] = len(train)
    with open(a.meta, "w", encoding="utf-8") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(json.dumps({k: meta[k] for k in ("final_loss", "train_seconds", "windows", "checkpoints")}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
