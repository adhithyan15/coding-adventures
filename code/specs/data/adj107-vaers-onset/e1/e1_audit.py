"""e1_audit.py -- prepare the 2018 label-precision audit (README 4.4, 19.3 item 3, 19.15).

    python3 -I e1/e1_audit.py --reports DIR/reports.jsonl --out ~/src/medical-data/e1-2018/audit

It draws nothing of its own: it checks the reports file's digest and runs the frozen
``builder/audit.py sample --round 1 --n 200`` (seed ``adj107-audit-v1``, train labels only,
no ``--exclude``, no ``--only``), then writes beside the sheet an empty verdicts file::

    round1.txt             the reviewer sheet (narrative excerpts; never committed)
    round1.ids.json        the sampled row ids (never committed)
    round1.verdicts.json   {"reviewer": "", "sheet_sha256": ..., "verdicts": {"1": "", ...}}

The reviewer fills each verdict with clean, partial or wrong. This program judges nothing.
It refuses to run twice into one place, so a half-filled verdicts file cannot be overwritten.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I does not add the script's directory

import e1_freeze as FZ  # first: it puts builder/ on the path

# isort: split
import audit
import e1_pins as P
import paths

FILES = ("round1.txt", "round1.ids.json", "round1.verdicts.json")


def prepare(reports: Path, out: Path, pins: P.Pins = P.PRODUCTION, n: int = FZ.GATE_N) -> dict:
    out = Path(out)
    paths.refuse_inside_repo(out, "--out")
    FZ.check_digest(reports, pins.reports_sha256, "reports")
    out.mkdir(mode=0o700, parents=False, exist_ok=True)
    for name in FILES:
        FZ.need(not os.path.lexists(out / name), f"{out / name} already exists; not overwriting an audit")
    audit.main(["sample", "--reports", str(reports), "--round", "1", "--n", str(n), "--out", str(out / "round1.txt")])
    ids = json.loads((out / "round1.ids.json").read_text(encoding="utf-8"))
    FZ.need(len(ids) == n and len(set(ids)) == n, f"the sample has {len(ids)} items, not {n}")
    doc = {"reviewer": "", "sheet_sha256": FZ.sha256_file(out / "round1.txt"),
           "verdicts": {str(i): "" for i in range(1, n + 1)}}
    with paths.open_private(out / "round1.verdicts.json", "--out") as fh:
        fh.write(json.dumps(doc, indent=1) + "\n")
    return {name: dict(bytes=(out / name).stat().st_size, sha256=FZ.sha256_file(out / name)) for name in FILES}


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--reports", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    a = ap.parse_args(argv)
    try:
        info = prepare(a.reports, a.out)
    except FZ.Refused as e:
        raise SystemExit(f"audit preparation refused: {e}") from None
    print(json.dumps(info, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
