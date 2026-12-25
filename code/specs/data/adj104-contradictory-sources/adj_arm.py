"""ADJ104 arm R: the precedence policy as a real ADJ rulebook (``adj-lang-cli``).

    python adj_arm.py CLI_BINARY OUT.json [WEIGHTS_DIR]

The Python rulebook in ``adj104_core.resolve`` is the reference.  Here the SAME
precedence is written as ADJ rules over a ``claim`` table whose every row carries
the cited sentence (``source``) and its byte locator, so each answer's proof
steps resolve to input bytes.  Two policy files (P1 reliability, P2 latest) differ
only in their ``beats`` rules / policy tables: flipping policy = swapping a file.

SCOPE (honest): the ADJ encoding covers documents whose claims are all POSITIVE
(agreement, tiers, ties, corrections, near-identical names, three-way). The
negation semantics (retraction by a higher-ranked negative claim, ties between
a negation and an assertion) are implemented in the Python rulebook only and
are not encoded in ADJ here.

With WEIGHTS_DIR the claims come from the trained extractor (arm X); without it
the oracle (true) claims are used, which tests the rulebook half alone.
"""
import json
import os
import re
import resource
import subprocess
import sys
import tempfile
import time

import adj104_core as A
import evaluate104 as E
import pipeline104 as P

C = A.C
TIER_ORDER = [("registry", "diary"), ("registry", "plain"), ("registry", "rumor"),
              ("diary", "plain"), ("diary", "rumor"), ("plain", "rumor")]

COMMON = """rule { head: beaten($X)
       when: beats($Y, $X)
       source "a claim is beaten when another claim outranks it" locator "policy.adj" @trust(secondary) }
rule { head: maximal($X, $V)
       when: claim($X, $V, $S, $C), not beaten($X)
       source "the unbeaten claims" locator "policy.adj" @trust(secondary) }
rule { head: same($A, $A)
       when: value($A)
       source "identity" locator "policy.adj" @trust(secondary) }
rule { head: rival($V)
       when: maximal($X, $V), maximal($Y, $W), not same($V, $W)
       source "two unbeaten claims with different values" locator "policy.adj" @trust(secondary) }
rule { head: answer($V)
       when: maximal($X, $V), not rival($V)
       source "the unbeaten value is the answer" locator "policy.adj" @trust(secondary) }
"""
P1_RULES = """table tier_gt {
    columns hi, lo
""" + "\n".join(f'    row ({a}, {b}) {{ source "policy P1: {a} outranks {b}" '
                 f'locator "policy:P1_reliability" }}' for a, b in TIER_ORDER) + """
    source "source-tier order"
    locator "policy:P1_reliability"
    @trust(secondary)
}
table corr_gt {
    columns hi, lo
    row (corr, base) { source "policy P1: a correction outranks a non-correction" locator "policy:P1_reliability" }
    source "correction order"
    locator "policy:P1_reliability"
    @trust(secondary)
}
rule { head: beats($X, $Y)
       when: claim($X, $V, $S1, $C1), claim($Y, $W, $S2, $C2), tier_gt($S1, $S2)
       source "P1: a higher source tier outranks" locator "policy.adj" @trust(secondary) }
rule { head: beats($X, $Y)
       when: claim($X, $V, $S, $C1), claim($Y, $W, $S, $C2), corr_gt($C1, $C2)
       source "P1: at equal tier a correction outranks" locator "policy.adj" @trust(secondary) }
"""
P2_RULES = """rule { head: beats($X, $Y)
       when: later($X, $Y)
       source "P2: the later claim outranks" locator "policy.adj" @trust(secondary) }
"""


def esc(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')


def atom(n):
    return "p_" + n.lower()


def program(doc, sha, claims, policy):
    """claims: dicts id,value,src,corr,pos,byte_start,byte_end (positive only)."""
    cl = "\n".join(
        f'    row (c{c["id"]}, {atom(c["value"])}, {c["src"]}, {"corr" if c["corr"] else "base"})'
        f' {{ source "{esc(doc[c["bs"]:c["be"]])}" locator "doc:{sha}#bytes={c["bs"]}-{c["be"]}" }}'
        for c in claims)
    out = [f'table claim {{\n    columns id, value, src, corr\n{cl}\n    source "extracted claims"'
           f'\n    locator "doc:{sha}"\n    @trust(inferred)\n}}']
    vals = sorted({c["value"] for c in claims})
    out.append("table value {\n    columns name\n" + "\n".join(
        f'    row ({atom(v)}) {{ source "{v}" locator "doc:{sha}" }}' for v in vals)
        + f'\n    source "names"\n    locator "doc:{sha}"\n    @trust(inferred)\n}}')
    if policy == "P1_reliability":
        out.append(P1_RULES)
    else:
        later = [(a, b) for a in claims for b in claims if a["pos"] > b["pos"]]
        rows = "\n".join(f'    row (c{a["id"]}, c{b["id"]}) {{ source "document order" '
                         f'locator "doc:{sha}" }}' for a, b in later) or \
            f'    row (c_none, c_none) {{ source "no order" locator "doc:{sha}" }}'
        out.append(f'table later {{\n    columns hi, lo\n{rows}\n    source "document order"'
                   f'\n    locator "doc:{sha}"\n    @trust(inferred)\n}}')
        out.append(P2_RULES)
    out.append(COMMON)
    out += ["? answer($V)", "? rival($V)"]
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


def adj_decide(cli, doc, sha, claims, policy):
    if not claims:
        return dict(answer=None, reason="no_claim", cites=[]), 0.0, 0.0
    js, w, c = run_cli(cli, program(doc, sha, claims, policy))
    ans = {a["bindings"]["V"] for a in js["recall"][0]["answers"]}
    riv = {a["bindings"]["V"] for a in js["recall"][1]["answers"]}
    cites = [(x["locator"], x["source"]) for a in js["recall"][0]["answers"]
             for x in a["citations"]]
    if ans:
        return dict(answer=sorted(ans)[0].removeprefix("p_").capitalize(), reason=None,
                    cites=cites), w, c
    return dict(answer=None, reason="conflict_unresolved" if riv else "no_claim",
                cites=[]), w, c


def main():
    cli, outp = sys.argv[1], sys.argv[2]
    W = sys.argv[3] if len(sys.argv) > 3 else None
    items = E.make_eval(scale=0.5)
    recs = None
    if W:
        pX, mX = E.load_arm(W, "X")
        recs, _ = P.run_X(pX, mX, items, "P1_reliability", with_hash=False)
    res = dict(source="trained extractor X" if W else "oracle (true) claims",
               n_considered=0, skipped_negation=0, per_policy={})
    for policy in ("P1_reliability", "P2_latest"):
        pol = A.POLICIES[policy]
        agree = bad_cite = n = 0
        wall = cpu = 0.0
        mism = []
        for k, d in enumerate(items):
            if recs is not None:
                claims = [dict(id=c["id"], value=c["value"], pol=c["pol"], src=c["src"],
                               corr=c["corr"], pos=c["pos"],
                               bs=recs[k]["sentences"][c["id"]]["byte_start"],
                               be=recs[k]["sentences"][c["id"]]["byte_end"])
                          for c in recs[k]["claims"]]
            else:
                claims = [dict(c, bs=d["spans"][c["id"]][0], be=d["spans"][c["id"]][1])
                          for c in d["gold_claims"]]
            if any(c["pol"] == "neg" for c in claims):
                res["skipped_negation"] += policy == "P1_reliability"
                continue
            sha = C.sha_bytes(d["doc"].encode())
            ref = A.resolve([{k_: v for k_, v in c.items() if k_ not in ("bs", "be")}
                             for c in claims], pol)
            got, w, c_ = adj_decide(cli, d["doc"], sha, claims, policy)
            n += 1
            wall += w
            cpu += c_
            ok = got["answer"] == ref["answer"] and got["reason"] == ref["reason"]
            agree += ok
            if not ok and len(mism) < 5:
                mism.append(dict(doc=d["doc"], adj=got, py=ref))
            for loc, src in got["cites"]:
                m = re.fullmatch(r"doc:([0-9a-f]+)#bytes=(\d+)-(\d+)", loc)
                if not m or m.group(1) != sha or d["doc"][int(m.group(2)):int(m.group(3))] != src:
                    bad_cite += 1
        res["per_policy"][policy] = dict(
            n=n, adj_equals_python=agree, bad_citations=bad_cite, mismatches=mism,
            cli_wall_ms_per_query=1e3 * wall / max(n, 1), cli_cpu_ms_per_query=1e3 * cpu / max(n, 1))
        res["n_considered"] = n
        print(policy, res["per_policy"][policy], flush=True)
    A.dump(res, outp)


if __name__ == "__main__":
    main()
