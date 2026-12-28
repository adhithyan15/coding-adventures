"""build.py -- from the owner's VAERS 2021 zip to ADJ110's screened reports (README 4).

    python3 -I builder/build.py --zip PATH/2021VAERSData.zip --manifest data/MANIFEST.json \\
        --out PRIVATE_DIR --summary results/build_2021.json

What it does
------------
::

    zip ─sha256 + size vs MANIFEST─▶ members vs MANIFEST ─▶ VAX csv: mRNA ids ─┐
                                                                          │
    DATA csv (streamed, row by row) ── mRNA? ── seed screen (screen.py) ──┴─▶ screened rows
                                                                          │
                       ADJ107 MinHash grouping ─▶ group key ─▶ seeded split (70/15/15)
                                                                          │
                            reports.jsonl (PRIVATE_DIR, never committed) ◀┤
                            build summary (counts only, committed)       ◀┘

* **Nothing outside the manifest is read.** The zip must match its pinned sha256 and size.
  Each CSV member must match its pinned size. The ``__MACOSX/`` AppleDouble entries and
  directory entries are metadata from re-packing on macOS: they are listed in the
  manifest's comment, checked to be nothing else, and never read. Any other member fails
  the build.
* **The DATA CSV is streamed** (660 MB). Only screened rows are kept in memory: about
  7,000 of 768,704.
* **Rows and ids.** The unit is the row, keyed ``VAERS_ID#ORDER`` as in ADJ107. Rows of
  one ``VAERS_ID`` always share a group, so they share a split.
* **Splits** come from ADJ107's ``groups.group_keys`` (near-duplicate narratives share a
  group) and a seeded hash of the group key with ADJ110's own salt.

The boundary
------------
``main`` opens the files: the zip and the manifest named on the command line, plus the
two outputs. The private output goes through ADJ109's ``open_private``, which refuses a
path inside a git working tree. ``build`` takes an open ``zipfile.ZipFile`` and the
manifest entry, so tests can pass a small in-memory zip.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import os
import statistics
import sys
import zipfile
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "..")
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(DATA, "adj107-vaers-onset", "builder"))
sys.path.insert(0, os.path.join(DATA, "adj109-vaers-seriousness", "builder"))

import groups  # noqa: E402  (ADJ107's near-duplicate grouping)
import paths  # noqa: E402   (ADJ109's open_private)

import screen  # noqa: E402

MAX_FIELD = screen.MAX_TEXT
csv.field_size_limit(MAX_FIELD)
ENC = "latin-1"                   # VAERS CSVs are not UTF-8 (ADJ107 3.1); latin-1 never fails
SPLIT_SALT = "adj110-split-v1"
METADATA_PREFIX = "__MACOSX/"


class BuildError(Exception):
    pass


def split_of(group_key: str) -> str:
    """README 4.2: buckets 0-69 train, 70-84 dev, 85-99 test."""
    bucket = int(hashlib.sha256(f"{SPLIT_SALT}|{group_key}".encode()).hexdigest()[:8], 16) % 100
    return "train" if bucket < 70 else "dev" if bucket < 85 else "test"


def manifest_entry(digest: str, size: int, manifest: dict) -> tuple[str, dict]:
    """The zip's manifest entry, matched by sha256 and size, or BuildError."""
    for name, ent in manifest.get("zips", {}).items():
        if ent.get("sha256") == digest:
            if ent.get("bytes") != size:
                raise BuildError(f"{name}: size {size} != manifest {ent.get('bytes')}")
            return name, ent
    raise BuildError(f"zip sha256 {digest} is not in the manifest")


def check_members(zf: zipfile.ZipFile, ent: dict) -> None:
    """Every pinned member is present at its pinned size. Every other entry is macOS
    metadata or a directory, and is never read."""
    want = ent["members"]
    infos = {i.filename: i for i in zf.infolist()}
    for name, size in want.items():
        if name not in infos:
            raise BuildError(f"member {name} is missing")
        if infos[name].file_size != size:
            raise BuildError(f"{name}: size {infos[name].file_size} != manifest {size}")
    for name in infos:
        if name in want or name.startswith(METADATA_PREFIX) or name.endswith("/"):
            continue
        raise BuildError(f"unexpected zip member {name!r}")


def rows(zf: zipfile.ZipFile, name: str, size: int):
    """Stream one pinned CSV member as dicts. The decompressed length is counted, and a
    member that yields more or fewer bytes than pinned fails the build."""
    with zf.open(name) as raw:
        counted = _Counting(raw)
        yield from csv.DictReader(io.TextIOWrapper(counted, encoding=ENC, newline=""))
        if counted.n != size:
            raise BuildError(f"{name}: read {counted.n} bytes, expected {size}")


class _Counting(io.RawIOBase):
    def __init__(self, inner):
        self.inner, self.n = inner, 0

    def readable(self) -> bool:
        return True

    def readinto(self, b) -> int:
        data = self.inner.read(len(b))
        self.n += len(data)
        b[:len(data)] = data
        return len(data)


def _field(r: dict, k: str) -> str:
    return (r.get(k) or "").strip()


def _number(s: str) -> float | None:
    try:
        x = float(s)
    except ValueError:
        return None
    return x if x == x and abs(x) < 1e6 else None          # not NaN, not absurd


def build(zf: zipfile.ZipFile, name: str, ent: dict) -> tuple[list[dict], dict]:
    """Screened reports and counts. Reads only the pinned CSV members of ``zf``."""
    check_members(zf, ent)
    year = ent["year"]
    prefix = f"{year}VAERSData/"
    members = {k.removeprefix(prefix): (k, v) for k, v in ent["members"].items()}
    vax_m, vax_n = members[f"{year}VAERSVAX.csv"]
    data_m, data_n = members[f"{year}VAERSDATA.csv"]

    manus: dict[str, set[str]] = {}
    doses: dict[str, set[str]] = {}
    for r in rows(zf, vax_m, vax_n):
        m = screen.mrna_manufacturer(r.get("VAX_TYPE"), r.get("VAX_MANU"))
        if m is not None:
            manus.setdefault(r["VAERS_ID"], set()).add(m)
            doses.setdefault(r["VAERS_ID"], set()).add(_field(r, "VAX_DOSE_SERIES") or "UNK")

    c: Counter = Counter()
    kept = []
    seen_ids: set[str] = set()
    for r in rows(zf, data_m, data_n):
        c["rows"] += 1
        vid = r["VAERS_ID"]
        uid = f"{vid}#{_field(r, 'ORDER')}"
        if uid in seen_ids:
            raise BuildError("duplicate (VAERS_ID, ORDER) in the data CSV")
        seen_ids.add(uid)
        if vid not in manus:
            continue
        c["rows_mrna"] += 1
        text = r.get("SYMPTOM_TEXT") or ""
        h = screen.hits(text)
        for k in h:
            c[f"mrna_hit_{k}"] += 1
        if not screen.passes(h):
            continue
        lab = r.get("LAB_DATA") or ""
        kept.append({
            "id": uid, "vaers_id": vid, "text": text, "lab": lab,
            "history": r.get("HISTORY") or "", "cur_ill": r.get("CUR_ILL") or "",
            "age_yrs": _number(_field(r, "AGE_YRS")), "sex": _field(r, "SEX") or None,
            "vax_date": _field(r, "VAX_DATE") or None, "onset_date": _field(r, "ONSET_DATE") or None,
            "numdays": _number(_field(r, "NUMDAYS")),
            "manufacturer": sorted(manus[vid]), "dose_series": sorted(doses[vid]),
            "hits": sorted(h), "lab_hits": sorted(screen.hits(lab)),
        })

    keys = groups.group_keys([k["id"] for k in kept], [k["text"] for k in kept], [k["vaers_id"] for k in kept])
    for k, key in zip(kept, keys, strict=True):
        k["group"] = key
        k["split"] = split_of(key)
        c[f"split_{k['split']}"] += 1
        c[f"screened_by_{'myo_or_peri' if {'myo', 'peri'} & set(k['hits']) else 'chest_plus'}"] += 1
        for f in ("lab", "history", "cur_ill"):
            c[f"nonempty_{f}"] += bool(k[f].strip())
        if "trop" in k["lab_hits"] and "trop" not in k["hits"]:
            c["troponin_only_in_lab_data"] += 1
        if k["age_yrs"] is not None and k["age_yrs"] < 12:
            c["age_under_12"] += 1
        if k["age_yrs"] is None:
            c["age_missing"] += 1
        for m in k["manufacturer"]:
            c[f"manufacturer_{m}"] += 1
    lengths = sorted(len(k["text"].encode("utf-8")) for k in kept)
    sizes = Counter(Counter(keys).values())
    summary = {
        "zip": name, "zip_sha256": ent["sha256"], "screen": "seed v1 (builder/screen.py)",
        "split_salt": SPLIT_SALT,
        "screened": len(kept), "groups": len(set(keys)),
        "group_size_histogram": {str(s): sizes[s] for s in sorted(sizes)},
        "narrative_utf8_bytes": {"median": statistics.median(lengths) if lengths else 0,
                                 "p90": lengths[int(len(lengths) * 0.9)] if lengths else 0,
                                 "max": lengths[-1] if lengths else 0},
        "counts": dict(sorted(c.items())),
    }
    return kept, summary


def sha256_fh(fh) -> tuple[str, int]:
    """Digest and size of an open binary file, read from its start."""
    fh.seek(0)
    h = hashlib.sha256()
    n = 0
    for block in iter(lambda: fh.read(1 << 20), b""):
        h.update(block)
        n += len(block)
    fh.seek(0)
    return h.hexdigest(), n


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--zip", required=True)
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--out", required=True, help="private directory for reports.jsonl (outside the repository)")
    ap.add_argument("--summary", required=True, help="counts-only JSON (safe to commit)")
    a = ap.parse_args(argv)
    with open(a.manifest, encoding="utf-8") as fh:
        manifest = json.load(fh)
    # One descriptor for the digest and the read, so the bytes checked are the bytes read.
    with open(a.zip, "rb") as raw:
        digest, size = sha256_fh(raw)
        name, ent = manifest_entry(digest, size, manifest)
        with zipfile.ZipFile(raw) as zf:
            kept, summary = build(zf, name, ent)
    with paths.open_private(os.path.join(a.out, "reports.jsonl"), "reports") as fh:
        for k in kept:
            fh.write(json.dumps(k, sort_keys=True) + "\n")
    with open(a.summary, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: summary[k] for k in ("screened", "groups")}), summary["counts"].get("rows_mrna"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
