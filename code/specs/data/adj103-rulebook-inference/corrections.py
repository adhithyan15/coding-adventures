"""ADJ103 correction-locality experiment.

When an output is disputed, what does it cost to fix it and what else moves?

 arm E : fine-tune the end-to-end model on the corrected example (same
         recipe for each: 30 Adam steps, lr 3e-4, the one example x8).
         Measure every OTHER output that changes, and paraphrase transfer.
 arm I : a reviewer-signed override recorded in the audit trail
         (A) a replacement EVIDENCE SELECTION for one query, or
         (B) a replacement of one premise sentence's text (hit by every
             query that cites that sentence).
         The set of affected outputs is computed in advance from the
         records alone (dependency index), then the WHOLE pool is recomputed
         and compared record-by-record (hash equality).

    python corrections.py WEIGHTS_DIR SEED OUT.json
"""
import json
import sys

import jax
import jax.numpy as jnp
import numpy as np
import optax

import adj103_core as C
import evaluate as EV
import pipeline as P


def make_pool(seed=4242, n_docs=80, q_per_doc=4):
    rng = np.random.default_rng(seed)
    plan = (["id_d2"] * 25 + ["id_d1"] * 10 + ["d3"] * 15 + ["absent"] * 20
            + ["long"] * 5 + ["ood"] * 5)
    items = []
    for i in range(n_docs):
        kind = plan[i % len(plan)]
        if kind == "id_d2":
            d = C.gen_doc(rng, 2, "present", int(rng.integers(4, 8)))
        elif kind == "id_d1":
            d = C.gen_doc(rng, 1, "present", int(rng.integers(4, 8)))
        elif kind == "d3":
            d = C.gen_doc(rng, 3, "present", int(rng.integers(5, 8)))
        elif kind == "absent":
            d = C.gen_doc(rng, 2, str(rng.choice(C.ABSENT)), int(rng.integers(4, 8)))
        elif kind == "long":
            d = C.gen_doc(rng, 2, "present", 9)
        else:
            d = C.gen_doc(rng, 2, "present", int(rng.integers(4, 8)), "train", "ood")
        d["doc_id"], d["cond"] = i, kind
        qs = [d] + C.other_queries(rng, d, q_per_doc - 1)
        for q in qs:
            q["doc_id"], q["cond"] = i, kind
        items.extend(qs)
    return items


def paraphrase(rng, d):
    """Same facts and query, different templates / order."""
    sents = []
    for t, f in d["sents"]:
        sents.append((C.fam_sentence(rng, f[0], f[1], "train") if f else t, f))
    order = rng.permutation(len(sents))
    return C.make_doc([sents[i] for i in order], d["k"], d["X"], d["kind"])


def run_E2(pE, items):
    """Arm E in this experiment = the in-weights end-to-end pointer model
    that reads the gold evidence sentences + a direct k-hop query (ptr2)."""
    pre = [C.stage2_example(d, d["gold"])["prefix"] for d in items]
    outs = C.decode(pE, pre, "ptr2")
    return outs, [C.parse_answer(o["text"]) for o in outs]


def finetune(pE, ex, steps=30, lr=3e-4, rep=8):
    """Arm E's correction: same recipe for every dispute: 30 Adam steps,
    lr 3e-4, on the one corrected example (x8)."""
    opt = optax.adam(lr)
    st = opt.init(pE)
    b = {k: jnp.asarray(v) for k, v in C.batch_stage2(
        None, rep, src=[(ex, ex["gold"])] * rep).items()}

    @jax.jit
    def step(p, st):
        loss, g = jax.value_and_grad(lambda q: C.loss_fn(q, b, "ptr2"))(p)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss
    p = pE
    for _ in range(steps):
        p, st, _ = step(p, st)
    return p


def main():
    wd, seed, outp = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    ft_lr = float(sys.argv[4]) if len(sys.argv) > 4 else 3e-4      # E recipe
    ft_steps = int(sys.argv[5]) if len(sys.argv) > 5 else 30
    only_E = len(sys.argv) > 6 and sys.argv[6] == "only_E"
    M = EV.load(wd, seed)
    (p1, m1), (p2, m2) = M["stage1"], M["stage2"]
    pE, mE = M["E2deep"]
    keys = P.DEMO_KEYS
    pool = make_pool()
    gold = [d["answer"] for d in pool]
    n = len(pool)
    res = dict(pool_size=n, docs=len({d["doc_id"] for d in pool}))
    # ------------------------------------------------------------- arm E
    oE, aE = run_E2(pE, pool)
    wrongE = [i for i in range(n) if aE[i] != gold[i]]
    res["E_baseline"] = EV.tally(aE, gold)
    seen, picks = set(), []
    for i in wrongE:
        if pool[i]["doc_id"] not in seen and len(picks) < 15:
            seen.add(pool[i]["doc_id"])
            picks.append(i)
    prng = np.random.default_rng(99)
    rowsE = []
    for i in picks:
        d = pool[i]
        paras = [paraphrase(prng, d) for _ in range(3)]
        _, pa0 = run_E2(pE, paras)
        pE2 = finetune(pE, d, ft_steps, ft_lr)
        _, a2 = run_E2(pE2, pool)
        _, pa2 = run_E2(pE2, paras)
        others = [j for j in range(n) if j != i]
        changed = [j for j in others if a2[j] != aE[j]]
        c2w = [j for j in others if aE[j] == gold[j] and a2[j] != gold[j]]
        w2c = [j for j in others if aE[j] != gold[j] and a2[j] == gold[j]]
        same_doc = [j for j in changed if pool[j]["doc_id"] == d["doc_id"]]
        rowsE.append(dict(
            idx=i, cond=d["cond"], k=d["k"], before=aE[i], after=a2[i],
            gold=gold[i], fixed=a2[i] == gold[i],
            others_changed=len(changed), correct_to_wrong=len(c2w),
            wrong_to_correct=len(w2c), changed_same_doc=len(same_doc),
            changed_other_docs=len(changed) - len(same_doc),
            para_correct_before=sum(a == d["answer"] for a in pa0),
            para_correct_after=sum(a == d["answer"] for a in pa2),
            para_n=len(paras)))
        print("E fix", rowsE[-1], flush=True)
    res["E_rows"] = rowsE
    res["E_recipe"] = dict(optimizer="adam", lr=ft_lr, steps=ft_steps, batch="1 example x8")
    if only_E:
        json.dump(res, open(outp, "w"), indent=1)
        return
    # ------------------------------------------------------------- arm I
    base, cache, _ = P.run_I(p1, m1, p2, m2, pool, keys)
    aI = [r["answer"] for r in base]
    res["I_baseline"] = EV.tally(aI, gold)
    idx = P.dependency_index(base)
    wrongI = [i for i in range(n) if aI[i] != gold[i]]
    res["I_wrong_total"] = len(wrongI)

    def recompute(**kw):
        new, _, _ = P.run_I(p1, m1, p2, m2, pool, keys, cache=cache, **kw)
        ch = {i for i in range(n) if new[i]["record_sha256"] != base[i]["record_sha256"]}
        an = {i for i in range(n) if new[i]["answer"] != base[i]["answer"]}
        return new, ch, an
    rowsA, seen = [], set()
    for i in wrongI:
        if len(rowsA) >= 15:
            break
        d = pool[i]
        sha = base[i]["input"]["sha256"]
        # the disputed premise: the evidence selection of this output's FIRST
        # hop that went wrong (hop whose answer differs from the gold chain)
        gold_chain = []
        cur = d["X"]
        par = {f[1]: f[0] for _, f in d["sents"] if f}
        for _h in range(d["k"]):
            if cur not in par:
                break
            cur = par[cur]
            gold_chain.append(cur)
        hop_i = next((h for h, hp in enumerate(base[i]["hops"])
                      if h >= len(gold_chain) or hp["output"]["answer"] != gold_chain[h]),
                     len(base[i]["hops"]) - 1)
        hop_i = min(hop_i, len(base[i]["hops"]) - 1)
        nm = base[i]["hops"][hop_i]["query"]["name"]
        gj = [j for j, (_, f) in enumerate(d["sents"]) if f and f[1] == nm]
        spans = [C.segment(d["doc"])[j] for j in gj]
        pred = idx[("selection", sha, nm)]
        new, ch, an = recompute(sel_over={(sha, nm): dict(
            by="reviewer:alice", spans=spans)})
        rowsA.append(dict(
            idx=i, cond=d["cond"], k=d["k"], edits=1, predicted=sorted(pred),
            records_changed=sorted(ch), predicted_exactly=ch == set(pred),
            collateral_records=len(ch - set(pred)),
            answers_changed_outside_prediction=len(an - set(pred)),
            fixed=new[i]["answer"] == gold[i], hop=hop_i, name=nm,
            before=aI[i], after=new[i]["answer"], gold=gold[i],
            others_bit_identical=n - len(ch)))
        print("I-A fix", {k: v for k, v in rowsA[-1].items() if k != "predicted"}, flush=True)
    res["I_selection_override_rows"] = rowsA
    # (B) premise-level: span cited by many records
    spans_by_count = sorted(((len(v), k) for k, v in idx.items() if k[0] == "span"),
                            key=lambda t: (-t[0], t[1]))
    rowsB = []
    rng = np.random.default_rng(3)
    for cnt, key in spans_by_count:
        if len(rowsB) >= 12 or cnt < 2:
            break
        _, sha, s, e = key
        j0 = min(idx[key])
        txt = next(x["text"] for hp in base[j0]["hops"] for x in hp["evidence"]
                   if x["byte_start"] == s and x["byte_end"] == e)
        pf = C.parse_fact(txt)
        if not pf:
            continue
        new_p = C.new_name(rng, set())
        new_txt = txt[:pf[2][0]] + new_p + txt[pf[2][1]:]
        pred = idx[key]
        new, ch, an = recompute(text_over={(sha, s, e): dict(
            by="reviewer:bob", text=new_txt)})
        rowsB.append(dict(
            span=[s, e], original=txt, replacement=new_txt, edits=1,
            predicted=sorted(pred), records_changed=sorted(ch),
            predicted_exactly=ch == set(pred),
            collateral_records=len(ch - set(pred)),
            answers_changed=len(an), answers_changed_outside_prediction=len(an - set(pred)),
            others_bit_identical=n - len(ch)))
        print("I-B fix", {k: v for k, v in rowsB[-1].items()
                          if k not in ("predicted", "records_changed")}, flush=True)
    res["I_premise_override_rows"] = rowsB
    json.dump(res, open(outp, "w"), indent=1)


if __name__ == "__main__":
    main()
