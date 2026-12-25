"""crossyear.py -- which 2018 rows nearly duplicate a 2019 training or dev row (README 19.3 item 2).

    python3 -I builder/crossyear.py \\
        --reports-2018 DIR18/reports.jsonl --sha256-2018 HEX \\
        --reports-2019 DIR19/reports.jsonl --sha256-2019 HEX \\
        --out DIR

Why this exists. A manufacturer files thousands of reports from one template, and the same
templates are used year after year. A 2018 test report that is almost word for word a 2019
training report would let a model trained on 2019 score by memory rather than by reading.
Such rows leave the primary test population, for every arm.

The method is the one ``groups.py`` uses within a year, unchanged: word 5-gram shingles,
128 MinHash permutations, 32 LSH bands of 4, and an estimated Jaccard of at least 0.8.
Only the question differs. Within a year we ask "which rows belong together?". Across
years we ask "does this 2018 row have *any* close match among the 2019 rows?":

    2019 train+dev signatures --band--> buckets
    a 2018 signature -----------band--> the same bucket?  then compare all 128 positions
                                        with every 2019 signature in it; >= 0.8 is a match

Every candidate in a bucket is compared, not only the bucket's first member (``groups.py``
may take that shortcut because its union-find gets other chances; a yes/no question
should not). Identical narratives have identical signatures, so they always match.

The unit is the row, as in 3.7. 2019 *test* rows are not part of the reference.

Outputs, both into --out (outside any git tree):
    crossyear-excluded.ids.json   the matching 2018 row ids; LOCAL ONLY (README 2.4)
    crossyear.json                aggregate counts and digests; this is what gets committed

Fail-closed rules: each input must have exactly the sha256 given; neither side may be
empty, because an empty reference would "exclude nothing" and look like a clean result;
row ids must be unique.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "arms"))

import groups  # noqa: E402
import paths  # noqa: E402
import score  # noqa: E402  (answerable() and the 2,000-byte cut; README 15.1, 6.2a)

REFERENCE_SPLITS = ("train", "dev")


class CrossYearError(Exception):
    pass


def signatures(texts: list[str]) -> np.ndarray:
    """One 128-wide MinHash signature per text, exactly as ``groups.py`` computes it."""
    a, b = groups._coefficients()
    return np.stack([groups.signature(groups.shingles(t), a, b) for t in texts])


def matches(target: list[str], reference: list[str]) -> list[bool]:
    """For each target text: does any reference text match it at the threshold?"""
    if not target or not reference:
        raise CrossYearError("both sides of the comparison must be non-empty")
    ref = np.unique(signatures(reference), axis=0)      # templates repeat: compare each once
    sig = signatures(target)
    found = [False] * len(target)
    for band in range(groups.BANDS):
        cols = slice(band * groups.ROWS, (band + 1) * groups.ROWS)
        buckets: dict[bytes, list[int]] = {}
        for j, row in enumerate(ref[:, cols]):
            buckets.setdefault(row.tobytes(), []).append(j)
        for i, row in enumerate(sig[:, cols]):
            if found[i]:
                continue
            members = buckets.get(row.tobytes())
            if members and ((ref[members] == sig[i]).mean(axis=1) >= groups.THRESHOLD).any():
                found[i] = True
    return found


def kinds_of(r: dict) -> set[str]:
    """The answerable kinds of a row (README 15.1), on the narrative as shown."""
    return score.answerable(r, len(score.truncate(r["text"])[0].encode("utf-8")))


def exclude(recs18: list[dict], recs19: list[dict]) -> tuple[list[str], dict]:
    """(excluded 2018 row ids, sorted; counts per split). Pure."""
    for name, recs in (("2018", recs18), ("2019", recs19)):
        if len({r["id"] for r in recs}) != len(recs):
            raise CrossYearError(f"{name}: duplicate row ids")
    reference = [r["text"] for r in recs19 if r["split"] in REFERENCE_SPLITS]
    found = matches([r["text"] for r in recs18], reference)
    out = {r["id"] for r, hit in zip(recs18, found, strict=True) if hit}

    counts: dict = {"reference_rows_2019": len(reference), "splits": {}}
    for split in ("train", "dev", "test"):
        rows = [r for r in recs18 if r["split"] == split]
        populations = {
            "rows": rows,
            "p_all": [r for r in rows if r["numdays"] is not None],
            "labels": [r for r in rows if r["label"] is not None],
        }
        # 15.1: an answerable row is a P-all row whose shown text carries the full data.
        for kind in ("phrase", "date"):
            populations[f"{kind}_answerable"] = [r for r in populations["p_all"] if kind in kinds_of(r)]
        counts["splits"][split] = {
            k: {"total": len(v), "excluded": sum(r["id"] in out for r in v)} for k, v in populations.items()
        }
    return sorted(out), counts


def read_pinned(path: Path, want: str) -> list[dict]:
    """The records of a builder output, only if its bytes have the expected sha256."""
    data = path.read_bytes()
    got = hashlib.sha256(data).hexdigest()
    if got != want:
        raise CrossYearError(f"{path}: sha256 {got} != expected {want}")
    # Split on "\n" only: the builder writes one record per line, and a narrative may hold
    # other line-break characters that str.splitlines() would also cut on.
    return [json.loads(line) for line in data.decode("utf-8").split("\n") if line]


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    for year in ("2018", "2019"):
        ap.add_argument(f"--reports-{year}", required=True, type=Path)
        ap.add_argument(f"--sha256-{year}", required=True)
    ap.add_argument("--out", required=True, type=Path)
    a = ap.parse_args(argv)
    out = a.out.resolve()
    if not out.is_dir():
        raise SystemExit(f"--out {out} must be an existing directory")
    paths.refuse_inside_repo(out, "--out")
    try:
        ids, counts = exclude(read_pinned(a.reports_2018, a.sha256_2018),
                              read_pinned(a.reports_2019, a.sha256_2019))
    except CrossYearError as e:
        raise SystemExit(f"cross-year exclusion refused: {e}") from None
    ids_bytes = (json.dumps(ids, indent=0) + "\n").encode("utf-8")
    with paths.open_private(out / "crossyear-excluded.ids.json", "--out", "wb") as fh:
        fh.write(ids_bytes)
    summary = {
        "method": {"shingle_words": groups.SHINGLE, "permutations": groups.N_PERM, "bands": groups.BANDS,
                   "threshold": groups.THRESHOLD, "seed": groups.SEED,
                   "reference_splits": list(REFERENCE_SPLITS)},
        "input_sha256": {"reports_2018": a.sha256_2018, "reports_2019": a.sha256_2019},
        "code_sha256": {f: hashlib.sha256((HERE / f).read_bytes()).hexdigest()
                        for f in ("crossyear.py", "groups.py")},
        "excluded_ids_file_sha256": hashlib.sha256(ids_bytes).hexdigest(),
        "excluded_rows_all_splits": len(ids),
        **counts,
    }
    with paths.open_private(out / "crossyear.json", "--out") as fh:
        fh.write(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    print(json.dumps(summary, indent=1, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
