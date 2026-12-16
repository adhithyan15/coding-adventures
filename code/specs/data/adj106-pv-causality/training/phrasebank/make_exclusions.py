"""make_exclusions.py -- freeze the PMCIDs the phrase-bank miner must never read.

    python3 phrasebank/make_exclusions.py > phrasebank/exclusions.json

The two benchmarks (ADJ106 PV causality, ADJ105 chest pain) live on other branches, so the
miner cannot read them at run time.  This script reads each MANIFEST.json with ``git show``,
collects every ``PMC<digits>`` it names, and records the branch, the commit and the sha256
of the manifest bytes next to the sorted id list.  ``mine.py`` loads the frozen file, so a
re-run of the miner is reproducible without those branches being checked out.

Every PMCID the manifests mention is excluded, including cases the benchmark itself
flagged as not redistributable: the rule is "never train on a benchmark document".
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess

SOURCES = {
    "adj106": ("origin/claude/adj-106-pv-benchmark",
               "code/specs/data/adj106-pv-causality/benchmark/MANIFEST.json"),
    "adj105": ("origin/claude/adj-105-chest-pain-benchmark",
               "code/specs/data/adj105-chest-pain-head-to-head/MANIFEST.json"),
}


def git(*args: str) -> bytes:
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout


def main() -> None:
    out: dict = {"sources": {}, "pmcids": {}}
    for name, (branch, path) in SOURCES.items():
        raw = git("show", f"{branch}:{path}")
        ids = sorted(set(re.findall(rb"PMC[0-9]{1,10}", raw)))
        out["sources"][name] = {"branch": branch, "commit": git("rev-parse", branch).decode().strip(), "path": path,
                                "manifest_sha256": hashlib.sha256(raw).hexdigest(), "n_pmcids": len(ids)}
        out["pmcids"][name] = [i.decode() for i in ids]
    print(json.dumps(out, indent=1, sort_keys=True))


if __name__ == "__main__":
    main()
