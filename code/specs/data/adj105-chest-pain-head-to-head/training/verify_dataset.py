"""verify_dataset.py -- re-check a dataset file with no model and no network.

    python3 verify_dataset.py train.jsonl dev.jsonl

For every example: sha256 of the text, every fact's byte range equals its quote,
every predicate is in the closed vocabulary, "pending" only on "unmapped".
Exit status 1 on any failure.  This is the same check ``assemble.py`` runs.
"""

from __future__ import annotations

import json
import sys

from assemble import verify

if __name__ == "__main__":
    bad = n = 0
    for path in sys.argv[1:]:
        for ln in open(path):
            r = json.loads(ln)
            n += 1
            p = verify(r)
            if p:
                bad += 1
                print(r["id"], p)
    print(f"{n} examples, {bad} failing")
    sys.exit(1 if bad else 0)
