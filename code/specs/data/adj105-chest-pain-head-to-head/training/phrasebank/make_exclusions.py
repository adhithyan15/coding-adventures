"""make_exclusions.py -- freeze the PMCIDs the phrase-bank miner must never read.

    python3 phrasebank/make_exclusions.py > phrasebank/exclusions.json

Three lists, each with where it came from:

* ``benchmark`` -- every ``PMC<digits>`` named anywhere in this benchmark's ``MANIFEST.json``,
  plus the file names of ``cases_open/*.json``.  The manifest's sha256 is recorded, so a later
  reader can tell which benchmark freeze the miner was checked against.  Every PMCID the
  manifest mentions is excluded, including cases the benchmark itself set aside: the rule is
  "never train on a benchmark document", not "never train on a scored case".
* ``real_tier`` -- every document the real tier labelled (``data/real_A.jsonl``, train *and*
  dev).  The template tier must not copy sentences out of real-tier documents: the real tier's
  dev split would then leak into training, and the two tiers would not be independent.
* ``cutoff`` -- the first-publication date on or after which nothing may be read (the
  benchmark's own cutoff, 2026-07-01).

Same idea as ADJ106's ``phrasebank/make_exclusions.py``; here the benchmark is in this
directory, so it is read from disk rather than with ``git show``.
"""

from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRAINING = HERE.parent
BENCH = TRAINING.parent
PMCID = re.compile(rb"PMC[0-9]{1,10}")
CUTOFF = "2026-07-01"


def benchmark_ids() -> tuple[list[str], dict]:
    raw = (BENCH / "MANIFEST.json").read_bytes()
    ids = {m.decode() for m in PMCID.findall(raw)}
    opened = sorted(p.stem for p in (BENCH / "cases_open").glob("*.json"))
    for name in opened:
        if not re.fullmatch(r"PMC[0-9]{1,10}", name):
            raise SystemExit(f"unexpected file in cases_open: {name!r}")
    ids |= set(opened)
    info = {"manifest": "MANIFEST.json", "manifest_sha256": hashlib.sha256(raw).hexdigest(),
            "cases_open_files": len(opened), "n_pmcids": len(ids)}
    return sorted(ids), info


def real_tier_ids() -> tuple[list[str], dict]:
    path = TRAINING / "data" / "real_A.jsonl"
    raw = path.read_bytes()
    ids = sorted({json.loads(line)["pmcid"] for line in raw.decode("utf-8").splitlines() if line.strip()})
    for pm in ids:
        if not re.fullmatch(r"PMC[0-9]{1,10}", pm):
            raise SystemExit(f"bad PMCID in real tier: {pm!r}")
    return ids, {"file": "training/data/real_A.jsonl", "sha256": hashlib.sha256(raw).hexdigest(), "n_pmcids": len(ids)}


def main() -> None:
    bench, binfo = benchmark_ids()
    real, rinfo = real_tier_ids()
    out = {"cutoff_first_publication_date": CUTOFF,
           "sources": {"benchmark": binfo, "real_tier": rinfo},
           "pmcids": {"benchmark": bench, "real_tier": real}}
    print(json.dumps(out, indent=1, sort_keys=True))


if __name__ == "__main__":
    main()
