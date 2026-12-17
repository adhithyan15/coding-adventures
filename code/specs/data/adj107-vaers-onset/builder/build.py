"""build.py -- from one owner-supplied VAERS zip to local labels, splits and committed counts.

    python3 -I builder/build.py --zip PATH --manifest data/MANIFEST.json --out DIR

The program boundary (README 2.5). It is the only code here that opens files:

    main()  reads exactly the zip named by --zip and the manifest named by --manifest, and
            writes exactly two files into --out (which must already exist):
              reports.jsonl   one record per report; LOCAL ONLY, never committed (README 2.4)
              summary.json    aggregate counts only; this is what gets committed

    build() is pure: bytes in, records and counts out. Tests call it with an in-memory zip.

Fail-closed rules:
  * the zip's sha256 and size must match a manifest entry, and so must each CSV member's size;
  * two rows with the same (VAERS_ID, ORDER) are an error (it would make a row id ambiguous);
  * --out must be an existing directory outside any git working tree (builder/paths.py),
    because reports.jsonl holds narratives; the zip's size is checked before it is read.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import sys
import zipfile
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import groups  # noqa: E402
import onset  # noqa: E402
import paths  # noqa: E402

# The longest field in the pinned 2019 files is 26,639 characters. A field past 64 KiB is not
# the pinned data: csv raises and the build fails closed instead of feeding a huge narrative
# to the grammar.
MAX_FIELD = 65_536
csv.field_size_limit(MAX_FIELD)
ENC = "latin-1"     # VAERS CSVs are not UTF-8 (README 3.1); latin-1 never fails, so no row drops


class BuildError(Exception):
    pass


def check_zip(zip_bytes: bytes, manifest: dict) -> tuple[str, dict]:
    """The manifest entry this zip matches (by sha256 and size), or BuildError."""
    digest = hashlib.sha256(zip_bytes).hexdigest()
    for name, ent in manifest.get("zips", {}).items():
        if ent.get("sha256") == digest:
            if ent.get("bytes") != len(zip_bytes):
                raise BuildError(f"{name}: size {len(zip_bytes)} != manifest {ent.get('bytes')}")
            return name, ent
    raise BuildError(f"zip sha256 {digest} is not in the manifest")


def read_members(zip_bytes: bytes, ent: dict) -> dict[str, str]:
    """Decode the three CSVs, checking each member's size against the manifest."""
    want = ent["members"]
    out = {}
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        names = {i.filename: i for i in zf.infolist()}
        if set(names) != set(want):
            raise BuildError(f"zip members {sorted(names)} != manifest {sorted(want)}")
        for name, size in want.items():
            if names[name].file_size != size:
                raise BuildError(f"{name}: size {names[name].file_size} != manifest {size}")
            data = zf.read(name)
            if len(data) != size:
                raise BuildError(f"{name}: read {len(data)} bytes, expected {size}")
            out[name] = data.decode(ENC)
    return out


def build(zip_bytes: bytes, manifest: dict) -> tuple[list[dict], dict]:
    """All reports of one year -> (records, summary). Pure."""
    name, ent = check_zip(zip_bytes, manifest)
    year = ent["year"]
    members = read_members(zip_bytes, ent)

    vax_types: dict[str, set[str]] = {}
    for r in csv.DictReader(io.StringIO(members[f"{year}VAERSVAX.csv"], newline="")):
        vax_types.setdefault(r["VAERS_ID"], set()).add((r.get("VAX_TYPE") or "").strip())

    rows = list(csv.DictReader(io.StringIO(members[f"{year}VAERSDATA.csv"], newline="")))
    # A report can appear as several rows that differ in ORDER (and in other fields, the
    # narrative included): versions of one report (README 3.6). The unit is the row, keyed
    # VAERS_ID#ORDER; all rows of one VAERS_ID share a group, so they share a split.
    ids = [f"{r['VAERS_ID']}#{(r.get('ORDER') or '').strip()}" for r in rows]
    if len(set(ids)) != len(ids):
        raise BuildError("duplicate (VAERS_ID, ORDER) in the data CSV")
    bases = [r["VAERS_ID"] for r in rows]
    texts = [r.get("SYMPTOM_TEXT") or "" for r in rows]
    keys = groups.group_keys(ids, texts, bases)

    records = []
    c: Counter = Counter()
    for r, uid, text, key in zip(rows, ids, texts, keys, strict=True):
        nd = onset.valid_numdays(r.get("NUMDAYS"), r.get("VAX_DATE"), r.get("ONSET_DATE"))
        ps = onset.phrases(text)
        label, reason = onset.onset_label(text, nd, ps)
        a0 = onset.a0_answer(text, ps)
        split = groups.split_of(key)
        vd, od = onset.parse_date(r.get("VAX_DATE")), onset.parse_date(r.get("ONSET_DATE"))
        same = vd is not None and vd == od
        rec = {
            "id": uid,
            "group": key,
            "split": split,
            "text": text,
            "numdays": nd,
            "label": None if label is None else label.__dict__,
            "reason": reason,
            "a0": None if a0 is None else {"lo": a0[0], "hi": a0[1], "byte_start": a0[2], "byte_end": a0[3]},
            "vax_date_span": None if same else onset.date_label(text, vd),
            "onset_date_span": None if same else onset.date_label(text, od),
            "manufacturer": bool((r.get("SPLTTYPE") or "").strip()),
            "varzos": "VARZOS" in vax_types.get(r["VAERS_ID"], set()),
            "words": len(text.split()),
        }
        records.append(rec)

        c["rows"] += 1
        c[f"split_{split}"] += 1
        c[f"reason_{reason}"] += 1
        if label is not None:
            c[f"labels_{split}"] += 1
            c[f"label_family_{label.family}"] += 1
        if nd is not None:
            c[f"p_all_{split}"] += 1
        # Outcome metrics are never computed on test here: test is scored once, by the
        # evaluator, under the freeze (README 6.5). Counts of rows and labels are not outcomes.
        if nd is not None and split != "test":
            res = onset.score(None if a0 is None else (a0[0], a0[1]), nd)
            c[f"a0_{split}_{res}"] += 1
            if label is not None:
                c[f"a0_label_{split}_{res}"] += 1
        if rec["vax_date_span"] is not None:
            c["vax_date_labels"] += 1
        if rec["onset_date_span"] is not None:
            c["onset_date_labels"] += 1

    sizes = Counter(Counter(keys).values())
    summary = {
        "zip": name,
        "zip_sha256": ent["sha256"],
        "distinct_vaers_ids": len(set(bases)),
        "groups": len(set(keys)),
        "group_size_histogram": {str(k): sizes[k] for k in sorted(sizes)},
        "largest_group": max(sizes) if sizes else 0,
        "counts": dict(sorted(c.items())),
    }
    return records, summary


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--zip", required=True, type=Path)
    ap.add_argument("--manifest", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    a = ap.parse_args(argv)
    out = a.out.resolve()
    if not out.is_dir():
        raise SystemExit(f"--out {out} must be an existing directory")
    if "tests" in out.parts:
        raise SystemExit("--out must not be under a tests/ directory")
    paths.refuse_inside_repo(out, "--out")
    manifest = json.loads(a.manifest.read_text(encoding="utf-8"))
    sizes = {ent.get("bytes") for ent in manifest.get("zips", {}).values()}
    if a.zip.stat().st_size not in sizes:
        raise SystemExit("build refused: the zip's size matches no manifest entry")
    zip_bytes = a.zip.read_bytes()
    try:
        records, summary = build(zip_bytes, manifest)
    except BuildError as e:
        raise SystemExit(f"build refused: {e}") from None
    with paths.open_private(out / "reports.jsonl", "--out") as fh:
        for rec in records:
            fh.write(json.dumps(rec, ensure_ascii=False, sort_keys=True) + "\n")
    with paths.open_private(out / "summary.json", "--out") as fh:
        fh.write(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    print(json.dumps(summary["counts"], indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
