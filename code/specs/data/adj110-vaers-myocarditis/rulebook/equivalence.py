"""equivalence.py -- the two myocarditis rulebooks must agree (README 6.4, 6.4a).

    python3 -I rulebook/equivalence.py --adjrun PATH/adjrun --out results/rulebook_equivalence.json

``myocarditis.py`` (Python) and ``myocarditis.adj`` (Adj-Lang, run by ``adjrun``) get the
same cases. Each case is a small graph in lowered form: nodes, edges, an age band and
comparison facts. The two must agree on:

* the myocarditis output, the pericarditis output and myopericarditis;
* ``upgrade_blocked``;
* every ``support(fact, id)`` pair, which is the derivation in comparable form.

The suites (README 6.4a)
------------------------
    suite      content                                                         cases
    ---------  --------------------------------------------------------------  ------
    singles    every mention type (and ``untyped``) x 3 polarities x 3          ~2,800
               modalities x 2 subjects x 3 age bands
    troponin   every troponin structure x test polarity x symptom present or       ~1,500
               not x MRI present or not x age band
    random     seeded sets of up to 4 mentions, a troponin structure, an       20,000
               untyped ECG finding or not, and an age band

The negative control
--------------------
The same suites run against a copy of the Adj-Lang rulebook with ``pleuritic_pain``
removed from the pericarditis chest criterion. The comparison must find mismatches there.

Host services: ``run_adj`` is injected; ``main`` binds it to the ``adjrun`` binary
(no shell).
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

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import myocarditis as R  # noqa: E402
import schema as S  # noqa: E402

POLARITY = ("affirmed", "denied", "uncertain")
MODALITY = ("present", "past", "family_history")
AGE = ("under_12", "twelve_plus", "unknown")
BROKEN = ("relate peri_chest_type(pleuritic_pain)\n", "")
QUERIES = ("? myo($C, $O)\n? peri($C, $O)\n? myoperi($C)\n? upgrade_blocked($C, $R)\n"
           "? support($C, $N, $F)\n")

Case = tuple  # (nodes dict, edges list, age_band, cmps list)


class Builder:
    """Builds one case: node ids n1.., edge ids e0.., plus a Document node n0."""

    def __init__(self):
        self.nodes = {"n0": ("document", "affirmed", "present")}
        self.edges: list[tuple[str, str, str, str]] = []
        self.cmps: list[tuple[str, str, str]] = []

    def node(self, t: str, p: str = "affirmed", m: str = "present") -> str:
        i = f"n{len(self.nodes)}"
        self.nodes[i] = (t, p, m)
        return i

    def edge(self, rel: str, a: str, b: str) -> None:
        self.edges.append((f"e{len(self.edges)}", rel, a, b))

    def other(self, f: str) -> None:
        self.edge("about_subject", f, self.node("other_person"))

    def case(self, age: str) -> Case:
        return (dict(self.nodes), list(self.edges), age, list(self.cmps))


TROPONIN = ("test_only", "value_only", "limit_gt", "limit_eq", "limit_lt", "limit_other_unit", "word",
            "word_denied", "value_and_word", "word_on_value_limit_lt")


def add_troponin(b: Builder, structure: str, test_pol: str = "affirmed") -> None:
    t = b.node("troponin_test", test_pol)
    if structure == "test_only":
        return
    if structure in ("word", "word_denied", "value_and_word"):
        b.edge("qualifies", b.node("elevated_word", "denied" if structure == "word_denied" else "affirmed"), t)
        if structure != "value_and_word":
            return
    q = b.node("result_value")
    b.edge("result_of", q, t)
    if structure in ("value_only", "value_and_word"):
        return
    lim = b.node("reference_limit")
    b.edge("limit_of", lim, q)
    if structure == "limit_other_unit":
        return                                   # different units: compare.py writes no cmp fact
    r = {"limit_gt": "gt", "limit_eq": "eq", "limit_lt": "lt", "word_on_value_limit_lt": "lt"}[structure]
    b.cmps.append((q, lim, r))
    if structure == "word_on_value_limit_lt":
        b.edge("qualifies", b.node("elevated_word"), t)


def singles() -> list[Case]:
    out = []
    for t in S.MENTIONS + ("untyped",):
        for p, m, other, age in itertools.product(POLARITY, MODALITY, (False, True), AGE):
            b = Builder()
            f = b.node(t, p, m)
            if other:
                b.other(f)
            if t == "untyped":
                b.edge("finding_of", f, b.node("ecg"))
            out.append(b.case(age))
    return out


def troponin() -> list[Case]:
    out = []
    for s, tp, sym, mri, age in itertools.product(TROPONIN, POLARITY, (False, True), (False, True), AGE):
        b = Builder()
        add_troponin(b, s, tp)
        if sym:
            b.node("chest_pain")
        if mri:
            b.node("mri_consistent")
        out.append(b.case(age))
    return out


def random_cases(n: int, seed: int = 110) -> list[Case]:
    rng = random.Random(seed)
    pool = list(S.MENTIONS)
    weighted = ["chest_pain", "pleuritic_pain", "pericardial_rub", "st_elevation", "pr_depression",
                "pericardial_effusion", "mri_consistent", "histology_myocarditis", "autopsy", "lge",
                "irritability", "vomiting", "lethargy", "covid_infection", "other_viral"] * 4
    out = []
    for _ in range(n):
        b = Builder()
        for _ in range(rng.randint(0, 4)):
            f = b.node(rng.choice(pool + weighted), rng.choice(POLARITY + ("affirmed", "affirmed")),
                       rng.choice(MODALITY + ("present", "present")))
            if rng.random() < 0.1:
                b.other(f)
        if rng.random() < 0.5:
            add_troponin(b, rng.choice(TROPONIN), rng.choice(POLARITY + ("affirmed",)))
        if rng.random() < 0.1:
            b.edge("finding_of", b.node("untyped", "uncertain"), b.node("ecg"))
        out.append(b.case(rng.choice(AGE)))
    return out


def suites(n_random: int = 20000) -> dict[str, list[Case]]:
    return {"singles": singles(), "troponin": troponin(), "random": random_cases(n_random)}


def comparable(d: dict) -> tuple:
    return (d["myocarditis"], d["pericarditis"], d["myopericarditis"], frozenset(d["upgrade_blocked"]),
            frozenset(d["support"]))


def program(rulebook: str, batch: list[Case]) -> str:
    lines = [rulebook]
    for c, (nodes, edges, age, cmps) in enumerate(batch):
        lines += [f"relate node(c{c}, {i}, {t}, {p}, {m}, extracted)" for i, (t, p, m) in nodes.items()]
        lines += [f"relate edge(c{c}, {e}, {rel}, {a}, {b}, extracted)" for e, rel, a, b in edges]
        lines.append(f"relate age_band(c{c}, {age})")
        lines += [f"relate cmp(c{c}, {q}, {lim}, {r})" for q, lim, r in cmps]
    lines.append(QUERIES)
    return "\n".join(lines)


def parse_answers(lines: list[str], n: int) -> list[tuple]:
    out = [{"myocarditis": None, "pericarditis": None, "myopericarditis": False, "upgrade_blocked": set(),
            "support": set()} for _ in range(n)]
    for line in lines:
        head, args = line.rstrip(")").split("(", 1)
        a = [x.strip() for x in args.split(",")]
        c = out[int(a[0][1:])]
        if head == "myo":
            o = a[1].replace("insufficient_", "insufficient:", 1)
            if c["myocarditis"] is not None:
                raise ValueError(f"two myocarditis outputs: {c['myocarditis']} and {o}")
            c["myocarditis"] = o
        elif head == "peri":
            if c["pericarditis"] is not None:
                raise ValueError("two pericarditis outputs")
            c["pericarditis"] = a[1]
        elif head == "myoperi":
            c["myopericarditis"] = True
        elif head == "upgrade_blocked":
            c["upgrade_blocked"].add(a[1])
        elif head == "support":
            c["support"].add((a[1], a[2]))
        else:
            raise ValueError(f"unexpected answer {line!r}")
    return [comparable(d) for d in out]


def compare(rulebook: str, cases: list[Case], run_adj, batch: int = 50) -> dict:
    agree = 0
    examples = []
    for i in range(0, len(cases), batch):
        chunk = cases[i:i + batch]
        got = parse_answers(run_adj(program(rulebook, chunk)), len(chunk))
        for case, adj in zip(chunk, got):
            py = comparable(R.grade(*case))
            if py == adj:
                agree += 1
            elif len(examples) < 5:
                examples.append({"case": [sorted(case[0].items()), case[1], case[2], case[3]],
                                 "python": [py[0], py[1], py[2], sorted(py[3]), sorted(py[4])],
                                 "adj": [adj[0], adj[1], adj[2], sorted(adj[3]), sorted(adj[4])]})
    return {"cases": len(cases), "agree": agree, "mismatch": len(cases) - agree, "examples": examples}


def break_rulebook(rulebook: str) -> str:
    if rulebook.count(BROKEN[0]) != 1:
        raise ValueError("negative control: the pleuritic_pain line was not found exactly once")
    return rulebook.replace(*BROKEN)


def run(rulebook: str, run_adj, n_random: int = 20000) -> dict:
    s = suites(n_random)
    out = {"rulebook_sha256": hashlib.sha256(rulebook.encode("utf-8")).hexdigest(), "suites": {}, "control": {}}
    outputs: dict[str, int] = {}
    for cases in s.values():
        for case in cases:
            o = R.grade(*case)["myocarditis"]
            outputs[o] = outputs.get(o, 0) + 1
    out["python_output_coverage"] = dict(sorted(outputs.items()))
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
    ap.add_argument("--adjrun", required=True)
    ap.add_argument("--rulebook", default=os.path.join(HERE, "myocarditis.adj"))
    ap.add_argument("--random", type=int, default=20000)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    with open(a.rulebook, encoding="utf-8") as fh:
        rulebook = fh.read()
    out = run(rulebook, subprocess_runner(a.adjrun), a.random)
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: out[k] for k in ("equivalent", "control_detected")}),
          {n: (v["cases"], v["mismatch"]) for n, v in out["suites"].items()},
          {n: (v["cases"], v["mismatch"]) for n, v in out["control"].items()})
    return 0 if out["equivalent"] and out["control_detected"] else 1


if __name__ == "__main__":
    sys.exit(main())
