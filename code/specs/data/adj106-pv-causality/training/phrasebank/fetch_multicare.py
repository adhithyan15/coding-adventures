"""fetch_multicare.py -- download MultiCaRe (OpenMed, CC BY 4.0) and cut it down to what the miner may read.

    PYTHONPATH=<dir with pyarrow> python3 phrasebank/fetch_multicare.py --out raw/multicare

Two files are fetched at *pinned* Hugging Face revisions and hash-checked:

* ``OpenMed/multicare-articles`` ``articles.parquet`` -- per-article metadata, including the
  article's own ``license`` string and its publication ``year``;
* ``OpenMed/multicare-cases`` ``cases.parquet`` -- the de-identified case narratives.

The dataset card says CC BY 4.0, but that is the *compilation*; each article carries its own
licence, and 40 percent of the articles are NonCommercial or NoDerivatives.  So the filter is
per document:

* licence exactly ``CC BY`` or ``CC BY-SA`` (``CC BY-NC*``, ``CC BY-ND``, ``CC0``,
  ``NO-CC CODE`` and ``author_manuscript`` are all dropped, and counted);
* ``year`` an integer below 2026 (only the year is published, so a 2026 article is dropped
  whole: the 2026-07-01 cut-off cannot be checked finer than that, and the dataset was
  built in September 2025, so in practice none are present);
* the case text mentions at least one drug-effect word (this only keeps the output small).

pyarrow is needed for *this* step only; ``mine.py`` reads the resulting JSON lines.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

REPO = "https://huggingface.co/datasets/OpenMed"
FILES = {
    "articles.parquet": (f"{REPO}/multicare-articles/resolve/25f4031bd44a4772329065ae94c8b300fa705ecc/articles.parquet",
                         "138e4d442b817bb12f78a02a720a59815d3f5d66df74b7db7b10c5bf41db8ffd"),
    "cases.parquet": (f"{REPO}/multicare-cases/resolve/e5b0a5418dbb6edce6b731c47664cb4f269833bb/cases.parquet",
                      "55edd53ab77a726d63c6badccd8d4d95360dd40fbcca6baad2af3ef1499724fa"),
}
OK_LICENCES = {"CC BY", "CC BY-SA"}
KEEP_RE = re.compile(r"discontinu|withdr[ae]w|stopp|ceas|re-?challeng|re-?introduc|re-?administ|re-?expos|restart|placebo|"
                     r"toxic|dose|adverse|reaction|induced|allerg|side[- ]effect|serum|laborator", re.I)


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for name, (url, want) in FILES.items():
        dest = out / name
        if not dest.exists():
            subprocess.run(["curl", "--fail", "--proto", "=https", "-sSL", "-o", str(dest), url], check=True)
        got = sha256_file(dest)
        if got != want:
            raise SystemExit(f"{name}: sha256 {got} != pinned {want}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="raw/multicare")
    a = ap.parse_args()
    out = Path(a.out)
    fetch(out)
    import pyarrow.parquet as pq  # noqa: PLC0415  (only this step needs it)

    meta = {}
    for row in pq.read_table(out / "articles.parquet").to_pylist():
        m = row["article_metadata"]
        meta[row["article_id"]] = m
    log: collections.Counter = collections.Counter()
    kept = 0
    with gzip.GzipFile(out / "cases_filtered.jsonl.gz", "wb", mtime=0) as gz:
        for row in pq.read_table(out / "cases.parquet").to_pylist():
            m = meta.get(row["article_id"])
            if m is None:
                log["no_article_metadata"] += 1
                continue
            lic = m.get("license")
            if lic not in OK_LICENCES:
                log[f"licence_dropped:{lic}"] += 1
                continue
            year = m.get("year") or ""
            if not year.isdigit() or int(year) >= 2026:
                log["year_dropped"] += 1
                continue
            for c in row["cases"]:
                text = c["case_text"] or ""
                if not KEEP_RE.search(text):
                    log["no_drug_effect_word"] += 1
                    continue
                rec = {"article_id": row["article_id"], "case_id": c["case_id"], "licence": lic, "year": int(year),
                       "title": m.get("title"), "doi": m.get("doi"), "text": text}
                gz.write((json.dumps(rec, sort_keys=True, ensure_ascii=False, separators=(",", ":")) + "\n").encode())
                kept += 1
    log["cases_kept"] = kept
    info = {"files": {n: {"url": u, "sha256": s} for n, (u, s) in FILES.items()}, "log": dict(sorted(log.items()))}
    (out / "SOURCE.json").write_text(json.dumps(info, indent=1, sort_keys=True) + "\n")
    print(json.dumps(info["log"], indent=1, sort_keys=True), file=sys.stderr)


if __name__ == "__main__":
    main()
