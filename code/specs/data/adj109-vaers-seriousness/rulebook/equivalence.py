"""equivalence.py -- the two rulebooks must agree (README 5.3).

    python3 -I rulebook/equivalence.py --adjrun PATH/TO/adjrun --out results/equivalence_p1b.json

The seriousness rules exist twice: ``seriousness.py`` (Python) and ``seriousness.adj``
(Adj-Lang, run by ``adj-lang`` and ``logic-engine`` through the ``adjrun`` binary). This
program feeds both the same cases and requires the same decision from each:

* the output (serious / not_serious / insufficient_evidence);
* the set of (criterion, fact) pairs met;
* the set of (fact, gate) rejections: which gate rejected each fact.

The case space
--------------
A fact has five fields with closed domains::

    kind      9 values (6 criteria + er_visit, observation, office_visit)
    polarity  affirmed, negated, uncertain
    subject   patient, other, unknown
    timing    after_vaccination, before_vaccination, unknown
    setting   none, er, observation

so there are 9 x 3^4 = 729 distinct facts. The suites:

    suite        cases                                               count
    -----------  --------------------------------------------------  -------
    singles      every fact, under every one of the 32 gate subsets   23,328
    pairs        every unordered pair of facts (repeats allowed)     266,085
    triples      seeded random triples, each with a random subset     20,000

README 5.3 asked for every combination up to three facts. Every triple is 64.8 million
cases, so triples are sampled; the decision is a union over facts of a per-fact gate
outcome, so singles under every gate subset plus every pair already exercise each rule
and each pairwise interaction (one fact met while another abstains, two criteria, and
so on). This divergence is stated in README 14.

The negative control
--------------------
The same suites are run against a deliberately broken copy of the Adj-Lang rulebook
(the timing gate reads ``after_vaccination`` instead of ``before_vaccination``). The
comparison must find mismatches there; a harness that cannot tell a broken rulebook
from a correct one proves nothing.

Host services: the runner (``run_adj``) is injected. ``main`` binds it to a subprocess
call of the ``adjrun`` binary, with no shell, at this program's boundary.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
import os
import random
import subprocess
import sys
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import seriousness as R  # noqa: E402

KINDS = R.CRITERIA + ("er_visit", "observation", "office_visit")
POLARITY = ("affirmed", "negated", "uncertain")
SUBJECT = ("patient", "other", "unknown")
TIMING = ("after_vaccination", "before_vaccination", "unknown")
SETTING = ("none", "er", "observation")
FACTS = list(itertools.product(KINDS, POLARITY, SUBJECT, TIMING, SETTING))
OFF_SETS = [frozenset(c) for n in range(len(R.ABLATABLE) + 1) for c in itertools.combinations(R.ABLATABLE, n)]
QUERIES = "? met($C, $K, $F)\n? rejected($C, $F, $G)\n? serious($C)\n? insufficient($C)\n? not_serious($C)\n"
BROKEN = ("fact($C, $F, $K, $P, $S, before_vaccination, $Z), gate_on(timing)",
          "fact($C, $F, $K, $P, $S, after_vaccination, $Z), gate_on(timing)")


def suites(n_triples: int = 20000, seed: int = 109) -> dict[str, list[tuple[tuple, frozenset]]]:
    """Cases as (facts, gates switched off); each fact is a 5-tuple from FACTS."""
    rng = random.Random(seed)
    return {
        "singles": [((f,), off) for f in FACTS for off in OFF_SETS],
        "pairs": [(p, frozenset()) for p in itertools.combinations_with_replacement(FACTS, 2)],
        "triples": [(tuple(rng.choice(FACTS) for _ in range(3)), rng.choice(OFF_SETS)) for _ in range(n_triples)],
    }


def python_decision(facts: tuple, off: frozenset) -> tuple:
    """seriousness.py's decision, reduced to the comparable form. Fact i gets span [i, i+1],
    so the span's start is the fact's id."""
    fs = [{"kind": k, "polarity": p, "subject": s, "timing": t, "setting": z, "span": [i, i + 1]}
          for i, (k, p, s, t, z) in enumerate(facts)]
    d = R.decide(fs, off)
    met = frozenset((k, sp[0]) for k, spans in d["criteria"].items() for sp in spans)
    rej = frozenset((sp[0], g) for _, sp, g in d["rejected"])
    return d["output"], met, rej


def program(rulebook: str, batch: list[tuple[tuple, frozenset]]) -> str:
    """One Adj-Lang program for a batch of cases that share a gate subset."""
    lines = [rulebook]
    offs = {off for _, off in batch}
    assert len(offs) == 1, "a batch shares one gate subset"
    lines += [f"relate gate_off({g})" for g in sorted(offs.pop())]
    for c, (facts, _) in enumerate(batch):
        lines.append(f"relate case(c{c})")
        lines += [f"relate fact(c{c}, f{i}, {k}, {p}, {s}, {t}, {z})" for i, (k, p, s, t, z) in enumerate(facts)]
    lines.append(QUERIES)
    return "\n".join(lines)


def parse_answers(lines: list[str], n: int) -> list[tuple]:
    """adjrun's answer lines -> one comparable decision per case."""
    out = [{"output": None, "met": set(), "rej": set()} for _ in range(n)]
    names = {"serious": "serious", "insufficient": "insufficient_evidence", "not_serious": "not_serious"}
    for line in lines:
        head, args = line.rstrip(")").split("(", 1)
        a = [x.strip() for x in args.split(",")]
        c = int(a[0][1:])
        if head == "met":
            out[c]["met"].add((a[1], int(a[2][1:])))
        elif head == "rejected":
            out[c]["rej"].add((int(a[1][1:]), a[2]))
        elif head in names:
            if out[c]["output"] is not None:
                raise ValueError(f"case c{c} derived two outputs: {out[c]['output']} and {names[head]}")
            out[c]["output"] = names[head]
        else:
            raise ValueError(f"unexpected answer {line!r}")
    return [(o["output"], frozenset(o["met"]), frozenset(o["rej"])) for o in out]


def compare(rulebook: str, cases: list[tuple[tuple, frozenset]], run_adj, batch: int = 10) -> dict:
    """Run every case through both rulebooks; count agreements and keep the first mismatches."""
    groups: dict[frozenset, list] = {}
    for case in cases:
        groups.setdefault(case[1], []).append(case)
    agree = total = 0
    examples = []
    for off in sorted(groups, key=sorted):
        g = groups[off]
        for i in range(0, len(g), batch):
            chunk = g[i:i + batch]
            got = parse_answers(run_adj(program(rulebook, chunk)), len(chunk))
            for case, adj in zip(chunk, got):
                py = python_decision(*case)
                total += 1
                if py == adj:
                    agree += 1
                elif len(examples) < 5:
                    examples.append({"facts": [list(f) for f in case[0]], "off": sorted(case[1]),
                                     "python": [py[0], sorted(py[1]), sorted(py[2])],
                                     "adj": [adj[0], sorted(adj[1]), sorted(adj[2])]})
    return {"cases": total, "agree": agree, "mismatch": total - agree, "examples": examples}


def break_rulebook(rulebook: str) -> str:
    if rulebook.count(BROKEN[0]) != 1:
        raise ValueError("negative control: the timing rule text was not found exactly once")
    return rulebook.replace(*BROKEN)


def run(rulebook: str, run_adj, n_triples: int = 20000) -> dict:
    s = suites(n_triples)
    out = {"rulebook_sha256": hashlib.sha256(rulebook.encode("utf-8")).hexdigest(), "suites": {}, "control": {}}
    for name, cases in s.items():
        out["suites"][name] = compare(rulebook, cases, run_adj)
    broken = break_rulebook(rulebook)
    for name, cases in s.items():
        r = compare(broken, cases, run_adj)
        out["control"][name] = {k: r[k] for k in ("cases", "agree", "mismatch")}
    out["equivalent"] = all(v["mismatch"] == 0 for v in out["suites"].values())
    out["control_detected"] = sum(v["mismatch"] for v in out["control"].values()) > 0
    return out


def subprocess_runner(binary: str):
    def run_adj(src: str) -> list[str]:
        p = subprocess.run([binary], input=src, capture_output=True, text=True, check=False)
        if p.returncode != 0:
            raise RuntimeError(f"adjrun failed ({p.returncode}): {p.stderr.strip()[:500]}")
        return p.stdout.splitlines()
    return run_adj


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--adjrun", required=True, help="path to the built adjrun binary")
    ap.add_argument("--rulebook", default=os.path.join(HERE, "seriousness.adj"))
    ap.add_argument("--triples", type=int, default=20000)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    out = run(Path(a.rulebook).read_text(encoding="utf-8"), subprocess_runner(a.adjrun), a.triples)
    Path(a.out).write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({k: out[k] for k in ("equivalent", "control_detected")}),
          {n: (v["cases"], v["mismatch"]) for n, v in out["suites"].items()},
          {n: (v["cases"], v["mismatch"]) for n, v in out["control"].items()})
    return 0 if out["equivalent"] and out["control_detected"] else 1


if __name__ == "__main__":
    sys.exit(main())
