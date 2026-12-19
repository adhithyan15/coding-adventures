"""build.py -- join the reporter's outcome flags onto ADJ107's report rows (README 4, 6.1).

    python3 -I builder/build.py --data-csv 2019VAERSDATA.csv --reports reports.jsonl \\
        --manifest data/MANIFEST.json --year 2019 --out DIR

Why join instead of rebuilding
------------------------------
ADJ107's builder already turned the pinned 2019 zip into one row per report, with the
narrative, a row id (``VAERS_ID#ORDER``), a group and a split. Reusing those rows unchanged
means ADJ109 inherits ADJ107's split exactly (README 4). ADJ107's test reports stay test
reports here. This program adds only what ADJ107 did not keep: the outcome flags and the
structured vaccination year.

The flags (README 3)
--------------------
``DIED``, ``L_THREAT``, ``HOSPITAL``, ``X_STAY``, ``DISABLE`` and ``BIRTH_DEFECT`` are the six
seriousness flags. ``ER_VISIT`` / ``ER_ED_VISIT`` (an older and a newer form field) and
``OFC_VISIT`` are recorded too, as context for the non-criteria kinds. A flag is set exactly
when the field is ``Y``.

::

    serious  =  died OR l_threat OR hospital OR x_stay OR disable OR birth_defect

The boundary (README 2)
-----------------------
``main`` is the only code that opens files. It reads exactly the two inputs named on the
command line, both pinned by sha256 in the manifest, and writes exactly two files into
``--out``:

* ``ser_reports.jsonl``: one record per report. It is local only and never committed,
  because it holds narratives.
* ``summary.json``: counts only.

``join`` is pure: text in, records and counts out.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import paths  # noqa: E402

MAX_FIELD = 65_536                 # as ADJ107: a longer field is not the pinned data
csv.field_size_limit(MAX_FIELD)
ENC = "latin-1"                    # VAERS CSVs are not UTF-8 (ADJ107 3.1)

#: Flag name in ADJ109 -> CSV columns that set it (any of them ``Y``).
FLAGS = {
    "died": ("DIED",),
    "l_threat": ("L_THREAT",),
    "hospital": ("HOSPITAL",),
    "x_stay": ("X_STAY",),
    "disable": ("DISABLE",),
    "birth_defect": ("BIRTH_DEFECT",),
    "er": ("ER_VISIT", "ER_ED_VISIT"),
    "office": ("OFC_VISIT",),
}
SERIOUS_FLAGS = ("died", "l_threat", "hospital", "x_stay", "disable", "birth_defect")


class BuildError(Exception):
    pass


def vax_year(s: str) -> int | None:
    """``"01/15/2019"`` -> 2019; anything else -> None (VAX_DATE is MM/DD/YYYY or empty)."""
    parts = (s or "").strip().split("/")
    if len(parts) == 3 and len(parts[2]) == 4 and parts[2].isdigit():
        return int(parts[2])
    return None


def parse_data_csv(text: str) -> dict[str, dict]:
    """Row id -> ``{"flags": {...}, "vax_year": int|None}``. A repeated row id is an error."""
    out: dict[str, dict] = {}
    for r in csv.DictReader(io.StringIO(text, newline="")):
        rid = f"{r['VAERS_ID']}#{(r.get('ORDER') or '').strip()}"
        if rid in out:
            raise BuildError(f"duplicate row id {rid!r} in the data CSV")
        flags = {k: any((r.get(c) or "").strip() == "Y" for c in cols) for k, cols in FLAGS.items()}
        out[rid] = {"flags": flags, "vax_year": vax_year(r.get("VAX_DATE", ""))}
    return out


def join(report_lines: list[str], data: dict[str, dict]) -> tuple[list[dict], dict]:
    """ADJ107 rows + flags -> ADJ109 rows and counts.  Every ADJ107 row must find its flags."""
    rows, c = [], Counter()
    for line in report_lines:
        if not line:
            continue
        r = json.loads(line)
        d = data.get(r["id"])
        if d is None:
            raise BuildError(f"report row {r['id']!r} has no data-CSV row")
        serious = any(d["flags"][k] for k in SERIOUS_FLAGS)
        rows.append({"id": r["id"], "group": r["group"], "split": r["split"], "text": r["text"],
                     "manufacturer": r.get("manufacturer", False), "flags": d["flags"],
                     "serious": serious, "vax_year": d["vax_year"]})
        s = r["split"]
        c[f"rows_{s}"] += 1
        c[f"serious_{s}"] += serious
        for k, v in d["flags"].items():
            c[f"flag_{k}_{s}"] += v
    return rows, dict(sorted(c.items()))


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--data-csv", required=True)
    ap.add_argument("--reports", required=True)
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--year", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    out = Path(a.out)
    if not out.is_dir():
        raise SystemExit(f"--out {out} must be an existing directory")
    paths.refuse_inside_repo(out, "--out")
    man = json.loads(Path(a.manifest).read_text(encoding="utf-8"))
    pins = {"data_csv": man["data_csv"][a.year], "adj107_reports": man["adj107_reports"][a.year]}
    raw_csv = Path(a.data_csv).read_bytes()
    raw_rep = Path(a.reports).read_bytes()
    for what, raw in (("data_csv", raw_csv), ("adj107_reports", raw_rep)):
        if sha256_bytes(raw) != pins[what]["sha256"]:
            raise SystemExit(f"{what}: sha256 does not match the manifest; refusing")
    rows, counts = join(raw_rep.decode("utf-8").split("\n"), parse_data_csv(raw_csv.decode(ENC)))
    with paths.open_private(out / "ser_reports.jsonl", "--out") as fh:
        for r in rows:
            fh.write(json.dumps(r, sort_keys=True, ensure_ascii=False) + "\n")
    summary = {"year": a.year, "inputs_sha256": {k: v["sha256"] for k, v in pins.items()}, "counts": counts}
    (out / "summary.json").write_text(json.dumps(summary, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(counts))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
