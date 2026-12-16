#!/usr/bin/env python3
"""train_pool.py -- build TRAIN_POOL.json and prove it is disjoint from the benchmark.

The training pool is open-access case reports first published BEFORE the
benchmark cutoff (2015-01-01 .. 2026-06-30), in the same clinical scope, for
training our own pointer/copy extractor.  It carries no labels.  The XML itself
stays in scratch and is never committed; only identifiers, hashes, licences and
the canonical-text sha256 (same canon.py as the benchmark) are written.

Disjointness is checked three ways against the benchmark manifest AND against
every benchmark *candidate* (including those excluded), because an excluded
benchmark case is still a case we must not train on:

  1. identifier overlap  -- no shared PMCID, PMID or DOI;
  2. title similarity    -- token-set Jaccard >= 0.80 or difflib ratio >= 0.90;
  3. abstract shingles   -- Jaccard of 5-word shingles >= 0.50.

Pairs over a threshold are reported and the training record is dropped (a
re-publication, erratum or translation of a benchmark case must not leak into
training).  Date windows are disjoint by construction, so a hit would itself be
a red flag worth reading.
"""

from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import re
from pathlib import Path

import canon

HERE = Path(__file__).resolve().parent


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def toks(s: str) -> set[str]:
    return set(re.findall(r"[a-z0-9]+", (s or "").lower()))


def shingles(s: str, k: int = 5) -> set[tuple[str, ...]]:
    w = re.findall(r"[a-z0-9]+", (s or "").lower())
    return {tuple(w[i:i + k]) for i in range(max(0, len(w) - k + 1))}


def jaccard(a: set, b: set) -> float:
    return len(a & b) / len(a | b) if a and b else 0.0


def norm_doi(d: str | None) -> str | None:
    return d.lower().strip() if d else None


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--train-candidates", required=True)
    ap.add_argument("--train-xml", required=True)
    ap.add_argument("--bench-candidates", required=True, help="ALL benchmark search candidates")
    ap.add_argument("--manifest", default=str(HERE / "MANIFEST.json"))
    ap.add_argument("--out", default=str(HERE / "TRAIN_POOL.json"))
    ap.add_argument("--report", default=str(HERE / "disjointness_report.json"))
    args = ap.parse_args()

    bench = json.loads(Path(args.bench_candidates).read_text())
    manifest = json.loads(Path(args.manifest).read_text())
    included = {c["pmcid"] for c in manifest["cases"]}
    b_ids = {c["pmcid"] for c in bench} | included
    b_pmid = {c["pmid"] for c in bench if c.get("pmid")}
    b_doi = {norm_doi(c.get("doi")) for c in bench if c.get("doi")}
    b_info = [(c["pmcid"], toks(c.get("title")), c.get("title") or "",
               shingles(c.get("abstract"))) for c in bench]

    train = json.loads(Path(args.train_candidates).read_text())
    xml_dir = Path(args.train_xml)
    records, dropped = [], []
    for c in sorted(train, key=lambda c: c["pmcid"]):
        f = xml_dir / f"{c['pmcid']}.xml"
        if not f.exists():
            continue
        raw = f.read_bytes()
        reasons = []
        if c["pmcid"] in b_ids:
            reasons.append("shared PMCID")
        if c.get("pmid") and c["pmid"] in b_pmid:
            reasons.append("shared PMID")
        if norm_doi(c.get("doi")) in b_doi and c.get("doi"):
            reasons.append("shared DOI")
        t, ab = toks(c.get("title")), shingles(c.get("abstract"))
        for pm, bt, btitle, bab in b_info:
            jt = jaccard(t, bt)
            # difflib is slow, so it only runs on pairs that already share half their tokens
            if jt >= 0.80 or (jt >= 0.50 and difflib.SequenceMatcher(
                    None, (c.get("title") or "").lower(), btitle.lower()).ratio() >= 0.90):
                reasons.append(f"title similar to {pm} (jaccard {jt:.2f})")
            ja = jaccard(ab, bab)
            if ja >= 0.50:
                reasons.append(f"abstract shingles similar to {pm} (jaccard {ja:.2f})")
        if reasons:
            dropped.append({"pmcid": c["pmcid"], "reasons": reasons})
            continue
        try:
            ctext = canon.canonicalize(raw).encode("utf-8")
        except Exception:
            dropped.append({"pmcid": c["pmcid"], "reasons": ["XML did not parse"]})
            continue
        records.append({
            "pmcid": c["pmcid"], "doi": c.get("doi"), "pmid": c.get("pmid"),
            "first_publication_date": c["first_publication_date"],
            "license": (c.get("license") or "unknown").lower(),
            "xml_sha256": sha256(raw), "canonical_text_sha256": sha256(ctext),
            "canonical_text_bytes": len(ctext),
        })
    pool = {
        "schema": "adj105-train-pool/1",
        "window": ["2015-01-01", "2026-06-30"],
        "note": "Unlabelled. XML is NOT committed; re-fetch with fetch_cases.py and verify hashes.",
        "canonicalizer_sha256": sha256((HERE / "canon.py").read_bytes()),
        "records": records,
    }
    Path(args.out).write_text(json.dumps(pool, indent=1) + "\n")
    ids = {r["pmcid"] for r in records}
    report = {
        "train_records": len(records), "dropped_for_similarity_or_overlap": dropped,
        "benchmark_candidates_checked": len(bench),
        "benchmark_included_checked": len(included),
        "pmcid_intersection": sorted(ids & b_ids),
        "doi_intersection": sorted({norm_doi(r["doi"]) for r in records if r["doi"]} & b_doi),
        "pmid_intersection": sorted({r["pmid"] for r in records if r["pmid"]} & b_pmid),
        "max_date_train": max((r["first_publication_date"] for r in records), default=None),
        "min_date_bench": min((c["first_publication_date"] for c in bench), default=None),
    }
    Path(args.report).write_text(json.dumps(report, indent=1) + "\n")
    print(json.dumps({k: (v if not isinstance(v, list) else len(v)) for k, v in report.items()}))


if __name__ == "__main__":
    main()
