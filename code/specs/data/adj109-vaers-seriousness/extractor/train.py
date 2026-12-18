"""train.py -- train arm A on the ADJ109 train split (README 15.1).

    python3 -I extractor/train.py --reports DIR/ser_reports.jsonl --out WEIGHTS_DIR --meta results/2019/train_meta.json

Reads the local report rows from builder/build.py and keeps only the train split: dev and
test rows are dropped before any window is built. Checkpoints go to WEIGHTS_DIR, which must
be outside the repository (weights are learned from narratives and are not committed).
The meta record, written to --meta, holds digests, counts and hyperparameters, and no
text.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "builder"))

import paths  # noqa: E402
import ser_core as C  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--reports", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--meta", required=True)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--steps", type=int, default=C.HP["steps"])
    ap.add_argument("--flag-n", choices=C.FLAG_N, default=C.HP["flag_n"],
                    help="what a flag-N criterion mention becomes: O (arm A) or ignore (phase 2c, README 17)")
    a = ap.parse_args(argv)
    if not os.path.isdir(a.out):
        raise SystemExit(f"--out {a.out} must be an existing directory")
    paths.refuse_inside_repo(Path(a.out), "--out")
    with open(a.reports, "rb") as fh:
        blob = fh.read()
    # split on "\n" only: str.splitlines() also breaks at U+0085 and U+2028, which occur inside narratives
    recs = [json.loads(line) for line in blob.decode("utf-8").split("\n") if line]
    train = [r for r in recs if r["split"] == "train"]
    hp = dict(C.HP, steps=a.steps, ckpt=tuple(s for s in C.HP["ckpt"] if s <= a.steps) or (a.steps,), flag_n=a.flag_n)
    tw = C.build_windows(train, hp["flag_n"])
    meta = C.train(tw, a.seed, os.path.join(a.out, f"adj109_s{a.seed}"), hp)
    meta["reports_sha256"] = hashlib.sha256(blob).hexdigest()
    meta["train_rows"] = len(train)
    with open(a.meta, "w", encoding="utf-8") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(json.dumps({k: meta[k] for k in ("final_loss", "train_seconds", "windows", "span_counts")}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
