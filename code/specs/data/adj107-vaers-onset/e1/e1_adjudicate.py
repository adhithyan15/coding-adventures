"""e1_adjudicate.py -- adjudication by a person, blind to arm (README 19.8, 19.15).

The sheet is written during the single test run, because it shows test narratives and they
are read only then. The tally runs later and reads no report at all::

    run time    wrong answers per arm --seeded 30--> pool --shuffle--> sheet.txt   (no arm)
                                                                  \\--> key.json    (item -> arm)
    later       owner fills verdicts.json for every item
                tally: refuse unless every item has a verdict, THEN open key.json

    python3 -I e1/e1_adjudicate.py --dir RUN_DIR --results results/2018/test_e1.json \\
        --verdicts owner.json (--second claude.json | --no-second-rater REASON) --out counts.json

Only counts and Cohen's kappa come out (2.4).
"""

from __future__ import annotations

import argparse
import json
import random
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I does not add the script's directory

import e1_freeze as FZ  # also puts builder/ on the path

# isort: split

import audit  # noqa: E402  (control-character escaping for untrusted narratives)
import e1_pins as P

CATEGORIES = ("reader", "grammar", "oracle", "uncitable")
ADJUDICATED = ("A+frozen", "A+2018/s0", "E/s0", "B1", "B2", "F")
N_MAX = 30
MAY_BE_UNCITABLE = ("B1", "B2", "F")


def sample_wrongs(wrong_ids: list[str], arm: str) -> list[str]:
    """19.15's draw. ``arm`` is the name in 19.15, so A+2018/s0 draws as "A+2018"."""
    ids = sorted(wrong_ids)
    return random.Random(P.ADJUDICATION_SEED + arm.split("/")[0]).sample(ids, min(N_MAX, len(ids)))


def _show(text: str, cites: list[dict]) -> str:
    """The narrative as the arms saw it, every located citation in [[...]], control and bidi
    characters escaped so that printing the sheet cannot run a terminal sequence."""
    raw = text.encode("utf-8")
    spans = sorted((c["byte_start"], c["byte_end"]) for c in cites
                   if 0 <= c["byte_start"] < c["byte_end"] <= len(raw) and raw[c["byte_start"]:c["byte_end"]]
                   == c["quote"].encode("utf-8"))
    out, pos = b"", 0
    for a, b in spans:
        if a >= pos:
            out += raw[pos:a] + b"[[" + raw[a:b] + b"]]"
            pos = b
    return _clean((out + raw[pos:]).decode("utf-8", "replace"))


def _clean(s: str) -> str:
    s = " ".join(s.split())                  # one line: a narrative cannot forge an item header
    return audit._CONTROL.sub(lambda m: f"\\u{ord(m.group()):04x}", s)


def make_sheet(wrong: dict[str, list[str]], shown: dict[str, str], decisions: dict) -> tuple[str, list[dict]]:
    """(sheet text, key). ``wrong`` maps arm -> ids it answered wrong in the primary population."""
    pool = [(arm, rid) for arm in ADJUDICATED if arm in wrong for rid in sample_wrongs(wrong[arm], arm)]
    random.Random(P.ADJUDICATION_SEED + "shuffle").shuffle(pool)
    lines, key = [], []
    for i, (arm, rid) in enumerate(pool, 1):
        d = decisions[arm][rid]
        quotes = " | ".join(_clean(c["quote"]) for c in d["cites"])
        lines.append(f"#{i} answer={d['answer']} days\n   CITED: {quotes}\n   TEXT: {_show(shown[rid], d['cites'])}")
        key.append(dict(item=i, arm=arm, id=rid))
    return "\n".join(lines) + "\n", key


def kappa(a: list[str], b: list[str]) -> float | None:
    """Cohen's kappa: agreement beyond what the two raters' own category rates would give."""
    n = len(a)
    if n == 0 or n != len(b):
        return None
    po = sum(x == y for x, y in zip(a, b, strict=True)) / n
    ca, cb = Counter(a), Counter(b)
    pe = sum(ca[k] * cb[k] for k in ca) / (n * n)
    return 1.0 if pe == 1 else round((po - pe) / (1 - pe), 4)


def read_verdicts(path: Path, sheet_sha: str, n: int, at_least: int) -> dict[int, str]:
    """item number -> category, for this sheet. ``at_least`` items must be judged."""
    doc = FZ.parse_json(FZ.read_bytes(path, "verdicts"), "verdicts")
    v = doc.get("verdicts") if isinstance(doc, dict) else None
    FZ.need(isinstance(doc, dict) and doc.get("sheet_sha256") == sheet_sha, "verdicts were written for a different sheet")
    FZ.need(isinstance(v, dict) and set(v) <= {str(i) for i in range(1, n + 1)} and len(v) >= at_least,
            f"every item 1 to {n} needs a verdict before the arm key is opened")
    FZ.need(all(x in CATEGORIES for x in v.values()), f"every verdict must be one of {CATEGORIES}")
    return {int(i): x for i, x in v.items()}


def tally(run_dir: Path, results: Path, verdicts: Path, second: Path | None, no_second: str | None = None) -> dict:
    """19.8. The key is opened once, so the second (independent) rating must be in by then; going
    without it has to be said, with a reason, and is recorded. The second rater may leave out the
    F items, all of them and nothing else (F may be the same model as that rater)."""
    FZ.need((second is None) != (not (no_second or "").strip()),
            "give either --second or --no-second-rater REASON (a rating made after the key is opened is not blind)")
    meta = FZ.parse_json(FZ.read_bytes(results, "results"), "results")["adjudication"]
    n, sheet = meta["items"], meta["sheet_sha256"]
    first = read_verdicts(verdicts, sheet, n, n)                         # before the key is read
    other = read_verdicts(second, sheet, n, n - meta.get("per_arm", {}).get("F", 0)) if second else None
    FZ.check_digest(Path(run_dir) / "adjudication.key.ids.json", meta["key_sha256"], "arm key")
    FZ.check_digest(Path(run_dir) / "adjudication.sheet.txt", sheet, "adjudication sheet")
    key = json.loads((Path(run_dir) / "adjudication.key.ids.json").read_text(encoding="utf-8"))
    arm = {k["item"]: k["arm"] for k in key}
    if other is not None:
        left_out = set(arm) - set(other)
        FZ.need(not left_out or left_out == {i for i, a in arm.items() if a == "F"},
                "the second rater may leave out only the F items, and all of them")
    for rating in filter(None, (first, other)):                          # 6.7
        FZ.need(all(v != "uncitable" or arm[i] in MAY_BE_UNCITABLE for i, v in rating.items()),
                "\"uncitable\" was given to an arm that is not an LLM (6.7)")
    out: dict = {"items": n, "primary_verdicts": {}, "kappa": None, "no_second_rater": no_second,
                 "verdicts_sha256": FZ.sha256_file(verdicts),
                 "second_sha256": FZ.sha256_file(second) if second else None}
    for i, v in sorted(first.items()):
        out["primary_verdicts"].setdefault(arm[i], {c: 0 for c in CATEGORIES})[v] += 1
    if other:
        both = sorted(other)
        out["kappa"], out["kappa_items"] = kappa([first[i] for i in both], [other[i] for i in both]), len(both)
    return out


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dir", required=True, type=Path)
    ap.add_argument("--results", required=True, type=Path)
    ap.add_argument("--verdicts", required=True, type=Path, help="the owner's (primary)")
    ap.add_argument("--second", type=Path)
    ap.add_argument("--no-second-rater", metavar="REASON")
    ap.add_argument("--out", required=True, type=Path)
    a = ap.parse_args(argv)
    try:
        rep = tally(a.dir, a.results, a.verdicts, a.second, a.no_second_rater)
    except FZ.Refused as e:
        raise SystemExit(f"refused: {e}") from None
    try:        # created, never overwritten: --out must not land on a verdicts or results file
        with open(a.out, "x", encoding="utf-8") as fh:
            fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    except OSError as e:
        raise SystemExit(f"refused: cannot create {a.out} ({e.strerror})") from None
    print(json.dumps(rep, indent=1, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
