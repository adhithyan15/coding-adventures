"""dev_diagnostic.py -- ONE run of v2 and v2+silver on the benchmark DEV presentations (README 12.9).

    python dev_diagnostic.py --arms-dir ARMS --xml-dir BENCH_XML --out OUT.json \\
        --arm v2=WEIGHTS.npz,THRESHOLDS.json --arm v2_silver=WEIGHTS.npz,THRESHOLDS.json

A diagnostic, run once after selection and the held-out tests; nothing is chosen from it.  The benchmark
is reached only through section 11's split guard, ``arms/devset.py`` (on the ``adj/106-arms`` branch, passed
in with ``--arms-dir``): it recomputes the split from each PMCID and drops every test entry before any
per-case file is opened, and its XML reader refuses a non-dev PMCID.  The benchmark test split is never
touched.

Output (committed): aggregate counts only, no case identifiers and no case text (the repository's benchmark
content policy): right / wrong / abstain, abstention reasons, how many cases have an admitted
``temporal_sequence`` / ``alternative_causes`` fact, and the rulebook total minus the authors' total.
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import sys

import adj106_core as C
import pipeline as P


def load_devset(arms_dir: str):
    spec = importlib.util.spec_from_file_location("devset", f"{arms_dir}/devset.py")
    mod = importlib.util.module_from_spec(spec)
    sys.modules["devset"] = mod
    spec.loader.exec_module(mod)
    return mod


def run_arm(cases, gold, npz: str, thr: dict) -> dict:
    p = C.load_weights(npz)
    ex = P.PointerExtractor(p, C.weights_sha256(p), thr)
    tally = dict(right=0, wrong=0, abstain=0)
    reasons: dict = {}
    found = dict(temporal_sequence=0, alternative_causes=0, dechallenge=0, rechallenge=0, objective_evidence=0)
    diffs, forced_right = [], 0
    for c in cases:
        r = P.run_case(ex, c.text)
        g = gold[c.pmcid]
        cat = r["decision"]["category"]
        if cat is None:
            tally["abstain"] += 1
            reasons[r["decision"]["abstain"]] = reasons.get(r["decision"]["abstain"], 0) + 1
        else:
            tally["right" if cat == g.category else "wrong"] += 1
        forced_right += r["rulebook"]["naranjo"]["category_if_forced"] == g.category
        for k in found:
            found[k] += any(f["predicate"] == k for f in r["facts"])
        if g.total is not None:
            diffs.append(r["rulebook"]["naranjo"]["score"] - g.total)
    return dict(weights_sha256=C.weights_sha256(p), thresholds=thr, n=len(cases), **tally, abstain_reasons=reasons,
                cases_with_admitted=found, forced_category_right=forced_right,
                total_minus_authors=dict(n=len(diffs), mean=sum(diffs) / len(diffs) if diffs else None,
                                         below=sum(d < 0 for d in diffs), equal=sum(d == 0 for d in diffs),
                                         above=sum(d > 0 for d in diffs)))


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--arms-dir", required=True)
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--arm", action="append", required=True)
    a = ap.parse_args()
    D = load_devset(a.arms_dir)
    cases = D.load_dev_cases(D.xml_dir_reader(a.xml_dir))
    gold = D.load_dev_gold()
    if not all(D.is_dev(c.pmcid) for c in cases):
        raise SystemExit("split guard: a non-dev case")
    res = dict(split="dev", n_cases=len(cases), guard="arms/devset.py (section 11.1)", code_sha256=C.code_sha256(),
               note="diagnostic, run once after selection and test; not used for any choice", arms={})
    for spec in a.arm:
        name, rest = spec.split("=", 1)
        npz, thrp = rest.split(",")
        thr = json.load(open(thrp))
        thr = thr.get("selected", {}).get("thresholds", thr)
        res["arms"][name] = run_arm(cases, gold, npz, thr)
        print(name, json.dumps({k: v for k, v in res["arms"][name].items() if k != "thresholds"}), flush=True)
    json.dump(res, open(a.out, "w"), indent=1, sort_keys=True)


if __name__ == "__main__":
    main()
