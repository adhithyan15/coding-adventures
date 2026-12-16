"""make_manifest.py -- count every committed data file and write data/manifest.json.

Counts are computed by reading the files (not copied from generator logs), so DATASET.md
numbers come from here.  Includes sha256 of every data file and of the canonical-text
helper copied from ADJ105.
"""

from __future__ import annotations

import collections
import gzip
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"


def main() -> None:
    files = {}
    tiers: dict = {}
    for p in sorted(DATA.glob("*.jsonl.gz")):
        files[p.name] = hashlib.sha256(p.read_bytes()).hexdigest()
        with gzip.open(p, "rt", encoding="utf-8") as fh:
            for ln in fh:
                r = json.loads(ln)
                t = tiers.setdefault(r["tier"], {"records": collections.Counter(), "facts": collections.Counter(),
                                                 "predicates": collections.Counter()})
                t["records"][r["split"]] += 1
                for f in r["facts"]:
                    key = f["predicate"] + (f"={f['value']}" if f.get("value") else "")
                    t["facts"][r["split"]] += 1
                    t["predicates"][key] += 1
    pb = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted((DATA / "phrasebank").glob("*.jsonl.gz"))}
    excl = hashlib.sha256((HERE / "phrasebank" / "exclusions.json").read_bytes()).hexdigest()
    out = {"files_sha256": files, "phrasebank_sha256": pb, "exclusions_json_sha256": excl, "canon_py_sha256": hashlib.sha256((HERE / "canon.py").read_bytes()).hexdigest(),
           "tiers": {k: {"records": dict(v["records"]), "records_total": sum(v["records"].values()),
                         "facts_total": sum(v["facts"].values()), "facts_per_split": dict(v["facts"]),
                         "predicates": dict(sorted(v["predicates"].items()))} for k, v in sorted(tiers.items())}}
    (DATA / "manifest.json").write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    for k, v in out["tiers"].items():
        print(k, v["records_total"], "records", v["facts_total"], "facts", v["records"])


if __name__ == "__main__":
    main()
