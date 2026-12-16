"""CPU cost per query, batch 1 (one document at a time), idle machine.

    python cost104.py WEIGHTS_DIR OUT.json [ADJ_CLI]

wall_s = perf_counter, cpu_s = process_time (all threads of this process; XLA's
pool can spin so cpu_s may exceed wall_s).  FLOPs = XLA cost analysis of ONE
forward pass at the model's context length times the number of forward passes
the decode actually ran (decoding re-runs the whole sequence each step: there
is no KV cache here, as in ADJ103), summed over the sentences/steps used.
"""
import json
import sys
import time

import numpy as np

import adj104_core as A
import evaluate104 as E
import pipeline104 as P
import verify104 as V

C = A.C
jax = A.jax


def flops(p, L, ptr):
    f = jax.jit(C.forward, static_argnums=(3, 4))
    x = np.zeros((1, L), np.int32)
    prev = np.full((1, L), -1, np.int32)
    comp = f.lower(p, x, prev if ptr else None, ptr, True).compile()
    ca = comp.cost_analysis()
    ca = ca[0] if isinstance(ca, list) else ca
    return float(ca.get("flops", 0.0))


def timed(fn, reps):
    w0, c0 = time.perf_counter(), time.process_time()
    for _ in range(reps):
        fn()
    return (time.perf_counter() - w0) / reps, (time.process_time() - c0) / reps


def main():
    W, outp = sys.argv[1], sys.argv[2]
    items = E.make_eval(seed=909, scale=0.1)[:80]
    pX, mX = E.load_arm(W, "X")
    pG, mG = E.load_arm(W, "G")
    pS, mS = E.load_arm(W, "S1")
    fX, fG, fS = flops(pX, A.L_X, True), flops(pG, A.L_G, False), flops(pS, A.L_S, True)
    res = dict(n_queries=len(items), flops_per_forward=dict(X_L128=fX, G_L176=fG, S_L288=fS),
               params=dict(X=mX["param_count"], G=mG["param_count"], S1=mS["param_count"]))
    # warm up jit shapes for batch 1..8 so compile time is not counted
    for d in items[:6]:
        P.run_X(pX, mX, [d], "P1_reliability", with_hash=True)
        P.run_S(pS, mS, [d], "P1_reliability", with_hash=True)
        E.run_G(pG, [d], {})
    fx = []
    for d in items:
        P.run_X(pX, mX, [d], "P1_reliability", with_hash=False)
    res["X_extract_resolve_record_no_hash"] = dict(zip(("wall_s", "cpu_s"), timed(
        lambda: [P.run_X(pX, mX, [d], "P1_reliability", with_hash=False) for d in items], 1)))
    res["X_extract_resolve_record_with_logits_hash"] = dict(zip(("wall_s", "cpu_s"), timed(
        lambda: [P.run_X(pX, mX, [d], "P1_reliability", with_hash=True) for d in items], 1)))
    for k in ("X_extract_resolve_record_no_hash", "X_extract_resolve_record_with_logits_hash"):
        res[k] = {a: b / len(items) for a, b in res[k].items()}
    recs = [P.run_X(pX, mX, [d], "P1_reliability", with_hash=True)[0][0] for d in items]
    nfwd = sum(len(t["tokens"]) for r in recs for t in r["sentences"] if t["candidate"])
    ncand = sum(1 for r in recs for t in r["sentences"] if t["candidate"])
    res["X_forward_passes_per_query"] = nfwd / len(items)
    res["X_candidate_sentences_per_query"] = ncand / len(items)
    res["X_flops_per_query"] = nfwd / len(items) * fX
    # rulebook alone
    claims = [P.claims_of(r) for r in recs]
    w, c = timed(lambda: [A.resolve(cl, A.POLICIES["P1_reliability"]) for cl in claims], 200)
    res["rulebook_python_per_query"] = dict(wall_s=w / len(claims), cpu_s=c / len(claims))
    # verification
    t = time.perf_counter(), time.process_time()
    for d, r in zip(items, recs):
        V.verify(json.loads(json.dumps(r)), d["doc"], None, r["model"]["weights_sha256"],
                 P.DEMO_KEYS, True, {})
    res["X_verify_citation_only"] = dict(wall_s=(time.perf_counter() - t[0]) / len(items),
                                         cpu_s=(time.process_time() - t[1]) / len(items))
    t = time.perf_counter(), time.process_time()
    wh = C.weights_sha256(pX)
    for d, r in zip(items[:30], recs[:30]):
        V.verify(json.loads(json.dumps(r)), d["doc"], pX, wh, P.DEMO_KEYS, False, {})
    res["X_verify_full_replay"] = dict(wall_s=(time.perf_counter() - t[0]) / 30,
                                       cpu_s=(time.process_time() - t[1]) / 30)
    # G
    t = time.perf_counter(), time.process_time()
    gsteps = 0
    for d in items:
        gc = {}
        E.run_G(pG, [d], gc)
        gsteps += sum(len(v["text"]) + 1 for v in gc.values())
        E.g_decide(d, gc, "P1_reliability")
    res["G_extract_resolve"] = dict(wall_s=(time.perf_counter() - t[0]) / len(items),
                                    cpu_s=(time.process_time() - t[1]) / len(items))
    res["G_forward_passes_per_query"] = gsteps / len(items)
    res["G_flops_per_query"] = gsteps / len(items) * fG
    # S
    t = time.perf_counter(), time.process_time()
    ssteps = 0
    for d in items:
        r, _ = P.run_S(pS, mS, [d], "P1_reliability", with_hash=False)
        ssteps += len(r[0]["output"]["text"]) + 1
    res["S_resolve_record_no_hash"] = dict(wall_s=(time.perf_counter() - t[0]) / len(items),
                                           cpu_s=(time.process_time() - t[1]) / len(items))
    res["S_forward_passes_per_query"] = ssteps / len(items)
    res["S_flops_per_query"] = ssteps / len(items) * fS
    del fx
    A.dump(res, outp)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
