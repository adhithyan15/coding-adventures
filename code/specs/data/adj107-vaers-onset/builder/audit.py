"""audit.py -- the pre-registered label-precision audit (README 4.4) and the A0-error diagnostic.

    python3 -I builder/audit.py sample   --reports DIR/reports.jsonl --round 1 --n 200 --out ITEMS.txt
    python3 -I builder/audit.py a0wrong  --reports DIR/reports.jsonl --n 50 --out ITEMS.txt
    python3 -I builder/audit.py tally    --verdicts VERDICTS.json

`sample` draws a stratified sample of TRAIN labels and writes a reviewer sheet: one entry
per label with the sentence around the span, the span marked [[like this]], the stated
interval and NUMDAYS. The sheet holds narrative text, so it is written outside the
repository and never committed (README 2.4).

Strata are (manufacturer report?, VARZOS?, phrase family). --only restricts the pool to
given ids (README 4.6: the labels a grammar revision added or changed). The sample is allocated to strata
in proportion to their size by the largest-remainder method, then drawn inside each
stratum with random.Random(SEED + round). The seed is fixed in this file, which is
committed before any sample is drawn. Round 2, if needed, excludes every round-1 item.

`tally` reads a verdicts file, {"verdicts": {"<item number>": "clean|partial|wrong", ...}}
(item numbers only, no ids or text), and prints the counts and the Wilson 95% interval
for "clean". Those counts are what get committed.

`a0wrong` samples train rows where arm A0 answered and disagreed with NUMDAYS. It is a
diagnostic of the *oracle*: how often is a "wrong" a phrase about something else, and how
often does the narrative state an onset that differs from the coded dates (in which case
NUMDAYS, not the reader, is what is off)?
"""

from __future__ import annotations

import argparse
import json
import math
import random
import re
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import onset  # noqa: E402
import paths  # noqa: E402

SEED = "adj107-audit-v1"


def wilson(k: int, n: int, z: float = 1.96) -> tuple[float, float]:
    """Wilson score interval for k successes in n trials."""
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (c - h, c + h)


def allocate(sizes: dict[tuple, int], n: int) -> dict[tuple, int]:
    """Largest-remainder proportional allocation of n draws over strata (deterministic)."""
    total = sum(sizes.values())
    if total == 0:
        return {k: 0 for k in sizes}
    n = min(n, total)
    exact = {k: n * v / total for k, v in sizes.items()}
    alloc = {k: int(x) for k, x in exact.items()}
    rest = n - sum(alloc.values())
    for k in sorted(sizes, key=lambda k: (-(exact[k] - alloc[k]), k))[:rest]:
        alloc[k] += 1
    return {k: min(alloc[k], sizes[k]) for k in sizes}


# C0/C1 controls, plus the Unicode format and bidi controls that can reorder what a reader sees
_CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f-\x9f\u200b-\u200f\u202a-\u202e\u2066-\u2069]")


def excerpt(text: str, b0: int, b1: int, width: int = 400) -> str:
    """The sentence holding byte span [b0, b1), with the span marked [[...]]."""
    raw = text.encode("utf-8")
    c0 = len(raw[:b0].decode("utf-8"))
    c1 = c0 + len(raw[b0:b1].decode("utf-8"))
    lo, hi = onset.sentence_bounds(text, c0, c1)
    lo, hi = max(lo, c0 - width), min(hi, c1 + width)
    out = (text[lo:c0] + "[[" + text[c0:c1] + "]]" + text[c1:hi]).replace("\n", " ").strip()
    # narratives are untrusted: show control characters (ESC, CSI, ...) escaped, never raw,
    # so printing a reading sheet in a terminal cannot run escape sequences
    return _CONTROL.sub(lambda m: f"\\u{ord(m.group()):04x}" if ord(m.group()) > 0xFF else f"\\x{ord(m.group()):02x}", out)


def load(path: Path) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


def sample_labels(recs: list[dict], n: int, rnd: int, exclude: set[str], only: set[str] | None = None) -> list[dict]:
    strata: dict[tuple, list[dict]] = defaultdict(list)
    for r in recs:
        if only is not None and r["id"] not in only:
            continue
        if r["split"] == "train" and r["label"] is not None and r["id"] not in exclude:
            strata[(r["manufacturer"], r["varzos"], r["label"]["family"])].append(r)
    for v in strata.values():
        v.sort(key=lambda r: r["id"])
    alloc = allocate({k: len(v) for k, v in strata.items()}, n)
    rng = random.Random(f"{SEED}|round{rnd}")
    out = []
    for k in sorted(strata):
        out.extend(rng.sample(strata[k], alloc[k]))
    return out


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sample")
    s.add_argument("--reports", type=Path, required=True)
    s.add_argument("--round", type=int, default=1)
    s.add_argument("--n", type=int, default=200)
    s.add_argument("--exclude", type=Path, help="an earlier round's id list (local)")
    s.add_argument("--only", type=Path, nargs="*", help="id lists (local) to sample from, e.g. labels a revision changed")
    s.add_argument("--out", type=Path, required=True)
    w = sub.add_parser("a0wrong")
    w.add_argument("--reports", type=Path, required=True)
    w.add_argument("--n", type=int, default=50)
    w.add_argument("--out", type=Path, required=True)
    t = sub.add_parser("tally")
    t.add_argument("--verdicts", type=Path, required=True)
    a = ap.parse_args(argv)

    if a.cmd == "tally":
        v = json.loads(a.verdicts.read_text(encoding="utf-8"))["verdicts"]
        counts = {k: sum(1 for x in v.values() if x == k) for k in ("clean", "partial", "wrong")}
        if sum(counts.values()) != len(v):
            raise SystemExit("verdicts must be clean, partial or wrong")
        lo, hi = wilson(counts["clean"], len(v))
        print(json.dumps({"n": len(v), **counts, "clean_wilson95": [round(lo, 4), round(hi, 4)],
                          "gate_lower_bound_ge_0.85": lo >= 0.85}, indent=1))
        return 0

    paths.refuse_inside_repo(a.out, "--out")      # the sheet holds narrative excerpts and ids
    recs = load(a.reports)
    lines = []
    if a.cmd == "sample":
        exclude = set(json.loads(a.exclude.read_text())) if a.exclude else set()
        only = set().union(*(json.loads(p.read_text()) for p in a.only)) if a.only else None
        items = sample_labels(recs, a.n, a.round, exclude, only)
        for i, r in enumerate(items, 1):
            lab = r["label"]
            lines.append(f"#{i} family={lab['family']} mfr={int(r['manufacturer'])} varzos={int(r['varzos'])} "
                         f"stated=[{lab['lo']},{lab['hi']}] NUMDAYS={r['numdays']}\n   "
                         + excerpt(r["text"], lab["byte_start"], lab["byte_end"]))
        with paths.open_private(a.out.with_suffix(".ids.json"), "--out") as fh:
            fh.write(json.dumps([r["id"] for r in items]))
    else:
        pool = sorted((r for r in recs if r["split"] == "train" and r["numdays"] is not None and r["a0"] is not None
                       and onset.score((r["a0"]["lo"], r["a0"]["hi"]), r["numdays"]) == "wrong"),
                      key=lambda r: r["id"])
        items = random.Random(f"{SEED}|a0wrong").sample(pool, min(a.n, len(pool)))
        for i, r in enumerate(items, 1):
            x = r["a0"]
            lines.append(f"#{i} stated=[{x['lo']},{x['hi']}] NUMDAYS={r['numdays']} words={r['words']}\n   "
                         + excerpt(r["text"], x["byte_start"], x["byte_end"]))
    with paths.open_private(a.out, "--out") as fh:
        fh.write("\n".join(lines) + "\n")
    print(f"wrote {len(lines)} items to {a.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
