"""adjudicate.py -- the 6.7 adjudication of each arm's dev wrongs.

``sheet``  Draw a seeded sample of up to 50 of one arm's P-all wrongs
           (``random.Random("adj107-adjudicate-v1|<arm>")`` over the wrong row ids in sorted
           order) and write a reading sheet OUTSIDE the repository: per row, NUMDAYS, the arm's
           answer, its citation marked ``[[...]]`` in the narrative as the arm saw it.  For an
           LLM arm the quote is located in the narrative if it is verbatim; otherwise the sheet
           says so (that row is "uncitable" by definition).
``tally``  Read a verdict file (``<row id> <category>`` per line; categories ``reader``,
           ``grammar``, ``oracle``, ``uncitable``) and write counts only: the per-category
           counts, and the adjudicated wrong rate on answered, (wrong - oracle) / answered,
           where the oracle share is estimated from the sample and scaled to all wrongs, with a
           Wilson interval on that share (6.7).  The raw rate stays the pre-registered metric.

Decision files come from ``extractor/evaluate.py select --decisions`` (arm A; A0 is rescored
here with the frozen grammar) or ``llm_report.py --decisions`` (rows tagged with ``model``).
"""

from __future__ import annotations

import argparse
import json
import os
import random
import sys
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "builder"))

import onset as G  # noqa: E402
import paths  # noqa: E402
import score as S  # noqa: E402
from audit import excerpt  # noqa: E402

CATEGORIES = ("reader", "grammar", "oracle", "uncitable")
N_MAX = 50
SEED = "adj107-adjudicate-v1"


def read_jsonl(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        return [json.loads(x) for x in fh.read().split("\n") if x]


def arm_rows(arm: str, recs: list[dict], decisions: str | None, split: str = "dev") -> dict[str, dict]:
    """row id -> dict(answer, spans) for every scored row of ``arm``.  ``spans`` are byte
    offsets into the narrative as shown, or None when the arm's quote is not verbatim."""
    by_id = {r["id"]: r for r in recs}
    out = {}
    if arm == "A0":
        for r in S.p_all(recs, split):
            shown = S.truncate(r["text"])[0]
            x = G.a0_answer(shown)
            out[r["id"]] = dict(answer=None if x is None else [x[0], x[1]], spans=None if x is None else [(x[2], x[3])])
        return out
    for d in read_jsonl(decisions):
        if arm in ("A", "A+") and "model" not in d:      # A+ decisions (README 16) share A's shape
            out[d["id"]] = dict(answer=d["answer"], spans=[(c["byte_start"], c["byte_end"]) for c in d["cites"]])
        elif d.get("model") == arm:
            out[d["id"]] = dict(answer=d["answer"], spans=None, cited=d["cited"])
    # arm A's decision file covers every dev row; only P-all rows (a valid NUMDAYS) are scored
    return {rid: d for rid, d in out.items() if by_id[rid]["numdays"] is not None}


def wrongs(rows: dict[str, dict], recs: list[dict]) -> list[str]:
    nd = {r["id"]: r["numdays"] for r in recs}
    return sorted((rid for rid, d in rows.items()
                   if G.score(tuple(d["answer"]) if d["answer"] else None, nd[rid]) == "wrong"), key=S._row_key)


def draw(arm: str, ids: list[str], split: str = "dev") -> list[str]:
    """The seeded sample of up to 50 wrongs.  Dev keeps its phase-2 seed; test (6.7, run
    once after the single test run) draws with the split in the seed."""
    seed = f"{SEED}|{arm}" if split == "dev" else f"{SEED}|{split}|{arm}"
    return sorted(random.Random(seed).sample(ids, min(N_MAX, len(ids))), key=S._row_key)


def cmd_sheet(a) -> None:
    out = Path(a.out)
    paths.refuse_inside_repo(out.parent, "--out directory")
    recs = read_jsonl(a.reports)
    by_id = {r["id"]: r for r in recs}
    rows = arm_rows(a.arm, recs, a.decisions, a.split)
    llm = {}
    if a.completions:
        llm = {x["id"]: x for x in read_jsonl(a.completions)}
    picked = draw(a.arm, wrongs(rows, recs), a.split)
    with paths.open_private(out, "--out") as fh:
        for rid in picked:
            r, d = by_id[rid], rows[rid]
            shown = S.truncate(r["text"])[0]
            fh.write(f"=== {rid}  NUMDAYS={r['numdays']}  answer={d['answer']}\n")
            if d["spans"]:
                for b0, b1 in d["spans"]:
                    fh.write("  " + excerpt(shown, b0, b1) + "\n")
            elif rid in llm:
                o, _ = S.parse_llm(llm[rid]["raw"])
                q = o["quote"] if o else llm[rid]["raw"]
                k = shown.encode("utf-8").find(q.encode("utf-8")) if q else -1
                if k >= 0:
                    fh.write("  " + excerpt(shown, k, k + len(q.encode("utf-8"))) + "\n")
                else:
                    fh.write(f"  QUOTE NOT IN NARRATIVE: {q!r}\n  NARRATIVE: {shown[:1500]!r}\n")
            fh.write("\n")
    print(f"{a.arm}: {len(picked)} of {len(wrongs(rows, recs))} wrongs -> {out}")


def cmd_tally(a) -> None:
    recs = read_jsonl(a.reports)
    rows = arm_rows(a.arm, recs, a.decisions, a.split)
    w = wrongs(rows, recs)
    answered = sum(d["answer"] is not None for d in rows.values())
    picked = set(draw(a.arm, w, a.split))
    verdict = {}
    with open(a.verdicts, encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                rid, cat = line.split()[:2]
                if rid not in picked or cat not in CATEGORIES:
                    raise SystemExit(f"bad verdict line: {line.strip()!r}")
                verdict[rid] = cat
    if set(verdict) != picked:
        raise SystemExit(f"{len(picked - set(verdict))} sampled rows have no verdict")
    counts = {c: sum(v == c for v in verdict.values()) for c in CATEGORIES}
    n = len(picked)
    share = counts["oracle"] / n if n else 0.0
    lo, hi = S.wilson(counts["oracle"], n)
    adj = (len(w) - share * len(w)) / answered if answered else None
    rep = dict(arm=a.arm, split=a.split, answered=answered, wrong=len(w), sampled=n, counts=counts,
               oracle_share=round(share, 4), oracle_share_wilson=[round(lo, 4), round(hi, 4)],
               raw_wrong_rate=round(len(w) / answered, 4) if answered else None,
               adjudicated_wrong_rate=round(adj, 4) if adj is not None else None,
               adjudicated_wrong_rate_range=[round((len(w) - hi * len(w)) / answered, 4),
                                             round((len(w) - lo * len(w)) / answered, 4)] if answered else None)
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rep, indent=1, sort_keys=True) + "\n")
    print(json.dumps(rep))


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("sheet", "tally"):
        p = sub.add_parser(name)
        p.add_argument("--arm", required=True)
        p.add_argument("--reports", required=True)
        p.add_argument("--decisions")
        p.add_argument("--out", required=True)
        p.add_argument("--split", choices=("dev", "test"), default="dev")
        if name == "sheet":
            p.add_argument("--completions")
        else:
            p.add_argument("--verdicts", required=True)
    a = ap.parse_args(argv)
    {"sheet": cmd_sheet, "tally": cmd_tally}[a.cmd](a)


if __name__ == "__main__":
    main()
