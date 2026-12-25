"""ADJ103 arm R (secondary): extracted facts + a hand-written ADJ rulebook,
inference by the real ``adj-lang-cli`` on the CPU.

IMPORTANT LIMIT: in this experiment the facts are extracted from each
sentence by the *reference parser* (``adj103_core.parse_fact``), standing in
for a trained extractor (ADJ102 showed a pointer extractor is feasible; it is
not retrained here).  So arm R measures only the RULEBOOK half: composition
at unseen depth, abstention, CLI cost, the "ratchet" of residual queries, and
rule-correction locality.

    python arm_r.py CLI_BINARY OUT.json
"""
import json
import os
import re
import resource
import subprocess
import sys
import tempfile
import time

import adj103_core as C
import corrections as CO

HERE = __import__("os").path.dirname(__import__("os").path.abspath(__file__))

RULES = {
    "grandparent": """rule { head: grandparent($X, $Z)
       when: parent_of($Y, $X), parent_of($Z, $Y)
       source "grandparent = parent of a parent" locator "rulebook.adj" @trust(secondary) }""",
    "great_grandparent": """rule { head: great_grandparent($X, $Z)
       when: parent_of($Y, $X), parent_of($W, $Y), parent_of($Z, $W)
       source "great-grandparent = parent of a grandparent" locator "rulebook.adj" @trust(secondary) }""",
    "same": """rule { head: same($A, $A)
       when: person($A)
       source "identity" locator "rulebook.adj" @trust(secondary) }""",
    "sibling_buggy": """rule { head: sibling($X, $Y)
       when: parent_of($P, $X), parent_of($P, $Y)
       source "siblings share a parent" locator "rulebook.adj" @trust(secondary) }""",
    "sibling": """rule { head: sibling($X, $Y)
       when: parent_of($P, $X), parent_of($P, $Y), not same($X, $Y)
       source "siblings share a parent (and are different people)" locator "rulebook.adj" @trust(secondary) }""",
    "aunt_or_uncle": """rule { head: aunt_or_uncle($A, $Y)
       when: sibling($A, $P), parent_of($P, $Y)
       source "an aunt/uncle is a sibling of a parent" locator "rulebook.adj" @trust(secondary) }""",
}
VERSIONS = {  # the ratchet: each version only ADDS or FIXES one rule
    "v0": ["grandparent"],
    "v1": ["grandparent", "great_grandparent", "same", "sibling_buggy"],
    "v2": ["grandparent", "great_grandparent", "same", "sibling_buggy", "aunt_or_uncle"],
    "v3": ["grandparent", "great_grandparent", "same", "sibling", "aunt_or_uncle"],
}


def atom(n):
    return "p_" + n.lower()


def esc(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')


def program(doc, sha, rules, queries):
    rows, people = [], set()
    for s, e in C.segment(doc):
        pf = C.parse_fact(doc[s:e])
        if pf:
            people.update(pf[:2])
            rows.append(f'    row ({atom(pf[0])}, {atom(pf[1])}) {{ source "{esc(doc[s:e])}" '
                        f'locator "doc:{sha}#bytes={s}-{e}" }}')
    out = ["table parent_of {\n    columns parent, child\n" + "\n".join(rows)
           + f'\n    source "extracted facts"\n    locator "doc:{sha}"\n    @trust(inferred)\n}}'
           if rows else
           'table parent_of {\n    columns parent, child\n    row (p_none, p_none)\n'
           f'    source "empty"\n    locator "doc:{sha}"\n    @trust(inferred)\n}}']
    out.append("table person {\n    columns name\n" + "\n".join(
        f'    row ({atom(n)}) {{ source "{n}" locator "doc:{sha}" }}'
        for n in sorted(people) or ["none"]) +
        f'\n    source "names"\n    locator "doc:{sha}"\n    @trust(inferred)\n}}')
    out += [RULES[r] for r in rules]
    out += queries
    return "\n".join(out) + "\n"


def run_cli(cli, text):
    with tempfile.NamedTemporaryFile("w", suffix=".adj", delete=False) as f:
        f.write(text)
        path = f.name
    try:
        t = time.perf_counter()
        r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
        p = subprocess.run([cli, path], capture_output=True, text=True, timeout=60)
        r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    finally:
        os.unlink(path)
    wall = time.perf_counter() - t
    cpu = (r1.ru_utime - r0.ru_utime) + (r1.ru_stime - r0.ru_stime)
    return json.loads(p.stdout), wall, cpu


def answers(js, qi):
    rc = js["recall"][qi]
    return rc, {a["bindings"][next(iter(a["bindings"]))].removeprefix("p_").capitalize()
                for a in rc["answers"]}


def gold_sets(sents, X, pred):
    par = {}
    for _, f in sents:
        if f:
            par.setdefault(f[1], set()).add(f[0])
    kids = {}
    for c, ps in par.items():
        for p in ps:
            kids.setdefault(p, set()).add(c)

    def sib(x):
        return {y for p in par.get(x, ()) for y in kids[p]} - {x}
    if pred == "sibling":
        return sib(X)
    if pred == "sibling_buggy":
        return {y for p in par.get(X, ()) for y in kids[p]}
    if pred == "aunt_or_uncle":
        return {a for p in par.get(X, ()) for a in sib(p)}
    k = dict(parent_of=1, grandparent=2, great_grandparent=3)[pred]
    cur = {X}
    for _ in range(k):
        cur = {p for c in cur for p in par.get(c, ())}
    return cur


def check_citations(rc, doc, sha):
    """Every cited locator resolves to input bytes whose text == source."""
    bad = 0
    for a in rc["answers"]:
        for c in a["citations"]:
            m = re.fullmatch(r"doc:([0-9a-f]+)#bytes=(\d+)-(\d+)", c["locator"])
            if not m or m.group(1) != sha or doc[int(m.group(2)):int(m.group(3))] != c["source"]:
                bad += 1
    return bad


def main():
    cli, outp = sys.argv[1], sys.argv[2]
    pool = CO.make_pool(seed=4242, n_docs=60, q_per_doc=1)
    res = {"extraction": "oracle reference parser (NOT a trained extractor)"}
    # --- 1. depth composition + abstention with the final rulebook (v3)
    splits = {}
    for name, items in __import__("evaluate").splits(seed=778).items():
        items = items[:80]
        pm = {1: "parent_of", 2: "grandparent", 3: "great_grandparent"}
        t = dict(n=0, answered_correct=0, answered_wrong=0, abstained_ok=0,
                 abstained_missed=0, bad_citations=0, cli_wall=0.0, cli_cpu=0.0)
        for d in items:
            sha = C.sha_bytes(d["doc"].encode())
            q = f"? {pm[d['k']]}({atom(d['X'])}, $A)" if d["k"] > 1 else \
                f"? parent_of($A, {atom(d['X'])})"
            if d["k"] == 1:
                q = f"? parent_of($A, {atom(d['X'])})"
            js, w, c = run_cli(cli, program(d["doc"], sha, VERSIONS["v3"], [q]))
            rc, got = answers(js, 0)
            t["cli_wall"] += w
            t["cli_cpu"] += c
            t["n"] += 1
            t["bad_citations"] += check_citations(rc, d["doc"], sha)
            g = d["answer"]
            if got:
                t["answered_correct" if got == {g} else "answered_wrong"] += 1
            else:
                t["abstained_ok" if g is None else "abstained_missed"] += 1
        t["cli_wall_per_query_ms"] = 1e3 * t.pop("cli_wall") / t["n"]
        t["cli_cpu_per_query_ms"] = 1e3 * t.pop("cli_cpu") / t["n"]
        splits[name] = t
        print("R", name, t, flush=True)
    res["splits_v3"] = splits
    # --- 2. the ratchet: residual (queries with no derivation) per version
    preds = ["grandparent", "great_grandparent", "sibling", "aunt_or_uncle"]
    queries = []
    for d in pool:
        for pr in preds:
            queries.append((d, pr))
    ratchet = {}
    saved = {}
    for ver, rules in VERSIONS.items():
        resid, correct, wrong_ans, total_gold_nonempty = {}, 0, 0, 0
        outputs = {}
        for qi, (d, pr) in enumerate(queries):
            sha = C.sha_bytes(d["doc"].encode())
            q = f"? {pr}({atom(d['X'])}, $A)" if pr != "aunt_or_uncle" \
                else f"? aunt_or_uncle($A, {atom(d['X'])})"
            js, _, _ = run_cli(cli, program(d["doc"], sha, rules, [q]))
            rc, got = answers(js, 0)
            sv = "sibling" if (pr == "sibling") else pr
            gold = gold_sets(d["sents"], d["X"], sv)
            has_rule = pr in rules or (pr == "sibling" and any(
                r.startswith("sibling") for r in rules))
            if not has_rule:
                resid[pr] = resid.get(pr, 0) + 1
            outputs[qi] = dict(
                answers=sorted(got), abstained=rc["abstained"], gold=sorted(gold),
                rules_cited=sorted({s["goal"].split("(")[0] for a in rc["answers"]
                                    for s in a["steps"] if s["kind"] == "rule"}))
            if got and got == gold:
                correct += 1
            elif got:
                wrong_ans += 1
            if gold:
                total_gold_nonempty += 1
        ratchet[ver] = dict(rules=rules, residual_no_rule=resid,
                            residual_total=sum(resid.values()),
                            answered_equal_gold=correct, answered_not_gold=wrong_ans,
                            gold_nonempty=total_gold_nonempty, n=len(queries))
        saved[ver] = outputs
        print("ratchet", ver, ratchet[ver], flush=True)
    res["ratchet"] = ratchet
    # --- 3. rule correction: v2 (buggy sibling) -> v3 (fixed sibling)
    pred_aff = {qi for qi, o in saved["v2"].items() if "sibling" in o["rules_cited"]}
    chg = {qi for qi in saved["v2"] if saved["v2"][qi] != saved["v3"][qi]}
    res["rule_correction"] = dict(
        edit="sibling rule: add `not same($X,$Y)` guard", edits=1,
        predicted_from_proof_steps=len(pred_aff),
        outputs_changed=len(chg),
        changed_subset_of_predicted=chg <= pred_aff,
        collateral=len(chg - pred_aff),
        n=len(queries),
        changed_to_correct=sum(1 for qi in chg if saved["v3"][qi]["answers"] == saved["v3"][qi]["gold"]),
        unchanged_bit_identical=len(queries) - len(chg))
    print("rule correction", res["rule_correction"], flush=True)
    json.dump(res, open(outp, "w"), indent=1)


if __name__ == "__main__":
    main()
