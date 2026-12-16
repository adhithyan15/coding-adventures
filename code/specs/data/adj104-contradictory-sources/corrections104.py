"""ADJ104 Q2: the correction loop on contradictory-source outputs.

    python corrections104.py WEIGHTS_DIR OUT.json

Two kinds of dispute, each with three ways of fixing it.

Class E  the EXTRACTOR mis-extracted a claim (wrong label / wrong name /
         dropped claim / unknown source phrase), so the pipeline's answer
         is wrong.
   (a) signed CLAIM OVERRIDE on the CPU side (no weights change)
   (b) fine-tune the extractor on the corrected sentence (30 Adam steps, lr 3e-4,
       the example x8: ADJ103's recipe) and ship it
   (c) the same fine-tune, then a FULL-CORPUS replay diff; ship only if the diff
       shows no correct->wrong flip, otherwise reject (roll back)
Class R  the reviewer disagrees with the policy's RESOLUTION of a conflict
         (here: the policy abstained with conflict_unresolved, the reviewer
         wants the latest claim to win for this document).
   (a) signed PRECEDENCE OVERRIDE (pins the winning claim; no weights change)
   (b) fine-tune the silent-resolve model S1 on the desired answer
   (c) fine-tune S1 + full-corpus replay diff and the same ship/reject gate
       (the extractor X has nothing to fine-tune here: it never resolved)

For every fix we measure, over the whole replay corpus: outputs changed,
whether the changed set was predicted IN ADVANCE from stored records (the
dependency index / rulebook on stored claims), collateral (correct->wrong),
whether the fix works, and whether it transfers to paraphrases of the case.
"""
import functools
import json
import sys
import time

import numpy as np

import adj104_core as A
import evaluate104 as E
import pipeline104 as P
import verify104 as V

C = A.C
jax, jnp = A.jax, A.jnp
DEMO = P.DEMO_KEYS
POL = "P1_reliability"


@functools.partial(jax.jit, static_argnums=(5,))
def ft_step(p, m, v, t, b, kind, lr):
    loss, g = jax.value_and_grad(C.loss_fn)(p, b, kind)
    m = jax.tree_util.tree_map(lambda m_, g_: 0.9 * m_ + 0.1 * g_, m, g)
    v = jax.tree_util.tree_map(lambda v_, g_: 0.999 * v_ + 0.001 * g_ * g_, v, g)
    p = jax.tree_util.tree_map(
        lambda p_, m_, v_: p_ - lr * (m_ / (1 - 0.9 ** t)) /
        (jnp.sqrt(v_ / (1 - 0.999 ** t)) + 1e-8), p, m, v)
    return p, m, v, loss


def finetune(p, batch, kind, steps=30, lr=3e-4):
    m = jax.tree_util.tree_map(jnp.zeros_like, p)
    v = jax.tree_util.tree_map(jnp.zeros_like, p)
    b = {k: jnp.asarray(x) for k, x in batch.items()}
    for t in range(1, steps + 1):
        p, m, v, _ = ft_step(p, m, v, jnp.float32(t), b, kind, jnp.float32(lr))
    return p


def final(r):
    return (r["answer"], r["reason"])


def want_of(d, item_i, disputed_i, desired):
    return desired if item_i == disputed_i else (d["gold"][POL]["answer"],
                                                 d["gold"][POL]["reason"])


def make_items(seed, scale):
    items = E.make_eval(seed, scale)
    out = []
    for d in items:
        out.append(d)
        for X in A.other_queries(d)[:1]:
            if X != d["X"] and A.mentions(d["doc"], X):
                v = A.query_view(d, X)
                v["cond"] = d["cond"]
                out.append(v)
    return out


def score(items, recs, want):
    """Return list of 'ok' booleans: final decision equals the wanted one."""
    return [final(r) == w for r, w in zip(recs, want)]


def dispute_diff(base_recs, new_recs, want, i_disp, items):
    ch = [i for i, (a, b) in enumerate(zip(base_recs, new_recs)) if final(a) != final(b)]
    ok0 = [final(a) == w for a, w in zip(base_recs, want)]
    ok1 = [final(b) == w for b, w in zip(new_recs, want)]
    c2w = [i for i in ch if ok0[i] and not ok1[i]]
    w2c = [i for i in ch if (not ok0[i]) and ok1[i] and i != i_disp]
    same_doc = [i for i in ch if i != i_disp and items[i]["doc"] == items[i_disp]["doc"]]
    return dict(changed=len(ch), changed_ids=ch, c2w=len(c2w), w2c=len(w2c),
                same_doc_changed=len(same_doc), other_doc_changed=len(ch) - len(same_doc)
                - (1 if i_disp in ch else 0), fixed=ok1[i_disp])


def main():
    W, outp = sys.argv[1], sys.argv[2]
    n_disp = int(sys.argv[3]) if len(sys.argv) > 3 else 15
    pX, mX = E.load_arm(W, "X")
    pS1, mS1 = E.load_arm(W, "S1")
    big = make_items(777, float(sys.argv[4]) if len(sys.argv) > 4 else 0.25)
    cache = {}
    t0 = time.time()
    base, _ = P.run_X(pX, mX, big, POL, DEMO, cache=cache, with_hash=True)
    t_replay_X = time.time() - t0
    out = dict(corpus_outputs=len(big), x_full_replay_seconds=t_replay_X,
               n_disputes_requested=n_disp)
    # ------------------------------------------------ class E (extraction)
    wrong = [i for i, (d, r) in enumerate(zip(big, base))
             if final(r) != (d["gold"][POL]["answer"], d["gold"][POL]["reason"])]
    seen, picks = set(), []
    for i in wrong:
        if big[i]["doc"] not in seen:
            seen.add(big[i]["doc"])
            picks.append(i)
    out["E_candidates"] = len(wrong)
    picks = picks[:n_disp]
    idx = P.dependency_index(base)
    rng = np.random.default_rng(99)
    E_res = []
    for kind_name, steps, lr in (("30x3e-4", 30, 3e-4), ("8x1e-4", 8, 1e-4)):
        E_res.append((kind_name, steps, lr))
    resE = dict(a=[], b={}, c={}, n=len(picks), causes=[])
    for i in picks:
        d, r = big[i], base[i]
        want = [(x["gold"][POL]["answer"], x["gold"][POL]["reason"]) for x in big]
        sha, X = r["input"]["sha256"], d["X"]
        bad = [j for j, s in enumerate(d["sents"]) if A.mentions(s["text"], X)
               and not E.claim_level_equal(cache[(s["text"], X)]["lab"], A.true_label(s, X))]
        resE["causes"].append([(big[i]["cond"], big[i]["sents"][j]["text"], A.true_label(
            big[i]["sents"][j], X), cache[(big[i]["sents"][j]["text"], X)]["lab"]) for j in bad])
        # ---- (a) signed claim override(s): no weight change
        over = {}
        for j in bad:
            lab = A.true_label(d["sents"][j], X)
            ex = dict(rel=lab["rel"])
            if lab["rel"] == "parent":
                ex.update(pol=lab["pol"], src=lab["src"], corr=lab["corr"],
                          value_span=list(lab["value_span"]))
            over[(sha, X, j)] = dict(by="reviewer:carol", ext=ex)
        t1 = time.time()
        # exact prediction from stored claims only (no model, no re-run)
        pred_idx = set()
        for j in bad:
            pred_idx |= idx.get(("claim", sha, X, j), set())
        pred_exact = set()
        for k in pred_idx:
            rk = base[k]
            cl = P.claims_of(rk)
            for j in bad:
                if rk["input"]["sha256"] == sha and rk["input"]["query"]["name"] == X:
                    lab = A.true_label(d["sents"][j], X)
                    cl = [c for c in cl if c["id"] != j]
                    if lab["rel"] == "parent":
                        cl.append(dict(id=j, value=lab["value"], pol=lab["pol"],
                                       src=lab["src"], corr=lab["corr"] == "corr",
                                       pos=d["spans"][j][0]))
            nd = A.resolve(sorted(cl, key=lambda c: c["id"]), A.POLICIES[POL])
            if (nd["answer"], nd["reason"]) != final(rk):
                pred_exact.add(k)
        new, _ = P.run_X(pX, mX, big, POL, DEMO, cache=cache, claim_over=over, with_hash=True)
        dt = time.time() - t1
        diff = dispute_diff(base, new, want, i, big)
        same_bytes = sum(1 for a, b in zip(base, new)
                         if a["record_sha256"] == b["record_sha256"])
        ver = V.verify(json.loads(json.dumps(new[i])), d["doc"], pX, C.weights_sha256(pX),
                       DEMO, False, {})
        # paraphrases: the override is keyed on the input hash, so it cannot apply
        paras = [A.paraphrase(np.random.default_rng(1000 + 7 * i + k), d) for k in range(3)]
        pr, _ = P.run_X(pX, mX, paras, POL, DEMO, cache=cache, claim_over=over,
                        with_hash=False)
        para_ok = sum(final(x) == (pp["gold"][POL]["answer"], pp["gold"][POL]["reason"])
                      for x, pp in zip(pr, paras))
        resE["a"].append(dict(
            i=i, cond=d["cond"], **{k: v for k, v in diff.items() if k != "changed_ids"},
            predicted_index_superset=len(pred_idx),
            predicted_exact=len(pred_exact), predicted_equals_actual=pred_exact == set(
                diff["changed_ids"]), actual_subset_of_index=set(diff["changed_ids"]) <= pred_idx,
            records_byte_identical=same_bytes, of=len(big), verifier_verified=not ver.failed,
            verifier_fails=[x["check"] for x in ver.failed], seconds=dt,
            paraphrase_ok_after=para_ok, paraphrases=len(paras)))
        # ---- (b)/(c) fine-tune the extractor on the corrected sentences
        for nm, steps, lr in E_res:
            ex_src = [(d["sents"][j]["text"], X, A.true_label(d["sents"][j], X))
                      for j in bad] or [(d["sents"][0]["text"], X, A.true_label(
                          d["sents"][0], X))]
            src = (ex_src * 8)[:8]
            b = A.batch_X(rng, 8, src=src)
            pnew = finetune(pX, b, "ptr", steps, lr)
            c2 = {}
            t1 = time.time()
            newrec, _ = P.run_X(pnew, dict(mX, weights_sha256=C.weights_sha256(pnew)), big,
                                POL, DEMO, cache=c2, with_hash=False)
            dt = time.time() - t1
            diff = dispute_diff(base, newrec, want, i, big)
            pr2, _ = P.run_X(pnew, mX, paras, POL, DEMO, cache=c2, with_hash=False)
            pb, _ = P.run_X(pX, mX, paras, POL, DEMO, cache=cache, with_hash=False)
            row = dict(i=i, **{k: v for k, v in diff.items() if k != "changed_ids"},
                       replay_seconds=dt,
                       para_ok_before=sum(final(x) == (pp["gold"][POL]["answer"],
                                                       pp["gold"][POL]["reason"])
                                          for x, pp in zip(pb, paras)),
                       para_ok_after=sum(final(x) == (pp["gold"][POL]["answer"],
                                                      pp["gold"][POL]["reason"])
                                         for x, pp in zip(pr2, paras)),
                       paraphrases=len(paras))
            resE["b"].setdefault(nm, []).append(row)
            resE["c"].setdefault(nm, []).append(dict(row, shipped=row["c2w"] == 0
                                                     and row["fixed"]))
        print("E", i, "done", flush=True)
    out["E"] = resE
    # ------------------------------------------------ class R (resolution)
    S_base, _ = P.run_S(pS1, mS1, big, POL, with_hash=True)
    cands = []
    seenR = set()
    for i, (d, r) in enumerate(zip(big, base)):
        g1, g2 = d["gold"][POL], d["gold"]["P2_latest"]
        if g1["reason"] == "conflict_unresolved" and g2["answer"] and d["doc"] not in seenR \
                and final(r) == (None, "conflict_unresolved") and S_base[i]["answer"] != g2[
                    "answer"]:
            seenR.add(d["doc"])
            cands.append(i)
    cands = cands[:n_disp]
    resR = dict(a=[], b={}, c={}, n=len(cands))
    rngR = np.random.default_rng(123)
    sbase_final = [(r["answer"], r["reason"]) for r in S_base]
    for i in cands:
        d = big[i]
        g2 = d["gold"]["P2_latest"]
        desired = (g2["answer"], None)
        sha, X = base[i]["input"]["sha256"], d["X"]
        want_X = [(x["gold"][POL]["answer"], x["gold"][POL]["reason"]) for x in big]
        want_X[i] = desired
        want_S = list(want_X)
        # (a) signed precedence override pinning the latest claim
        winner = g2["winner"][0]
        po = {(sha, X): dict(by="reviewer:dave", winner=winner)}
        pred_slot = idx.get(("slot", sha, X), set())
        t1 = time.time()
        new, _ = P.run_X(pX, mX, big, POL, DEMO, cache=cache, prec_over=po, with_hash=True)
        dt = time.time() - t1
        diff = dispute_diff(base, new, want_X, i, big)
        ver = V.verify(json.loads(json.dumps(new[i])), d["doc"], pX, C.weights_sha256(pX),
                       DEMO, False, {})
        paras = [A.paraphrase(np.random.default_rng(2000 + 7 * i + k), d) for k in range(3)]
        pr, _ = P.run_X(pX, mX, paras, POL, DEMO, cache=cache, prec_over=po, with_hash=False)
        resR["a"].append(dict(
            i=i, **{k: v for k, v in diff.items() if k != "changed_ids"},
            predicted_index_set=len(pred_slot),
            predicted_equals_actual=set(diff["changed_ids"]) <= pred_slot,
            records_byte_identical=sum(1 for a, b in zip(base, new)
                                       if a["record_sha256"] == b["record_sha256"]),
            of=len(big), verifier_verified=not ver.failed,
            verifier_fails=[x["check"] for x in ver.failed], seconds=dt,
            paraphrase_ok_after=sum(final(x) == (pp["gold"]["P2_latest"]["answer"], None)
                                    for x, pp in zip(pr, paras)),
            paraphrases=len(paras)))
        # (b)/(c) fine-tune S1 on the desired answer
        for nm, steps, lr in E_res:
            cs, texts, offs = A.s_evidence(d, X)
            src0, ans, _dec = A.s_target(d, X, "P2_latest")
            prefix, toks, sr = A.s_seq(texts, X, ans, src0)
            arrs = A.new_arrs(8, A.L_S)
            for k in range(8):
                A.fill_row(arrs, k, A.enc(prefix), toks, sr, A.L_S)
            pnew = finetune(pS1, A.as_batch(arrs), "ptr", steps, lr)
            t1 = time.time()
            srec, _ = P.run_S(pnew, dict(mS1, weights_sha256=C.weights_sha256(pnew)), big,
                              POL, with_hash=False)
            dt = time.time() - t1
            nf = [(r["answer"], r["reason"]) for r in srec]
            ch = [k for k in range(len(big)) if nf[k] != sbase_final[k]]
            ok0 = [sbase_final[k] == want_S[k] for k in range(len(big))]
            ok1 = [nf[k] == want_S[k] for k in range(len(big))]
            # S has no typed reason: compare answers only (abstention == None)
            ok0 = [sbase_final[k][0] == want_S[k][0] for k in range(len(big))]
            ok1 = [nf[k][0] == want_S[k][0] for k in range(len(big))]
            c2w = sum(1 for k in ch if ok0[k] and not ok1[k])
            w2c = sum(1 for k in ch if (not ok0[k]) and ok1[k] and k != i)
            same_doc = sum(1 for k in ch if k != i and big[k]["doc"] == d["doc"])
            pp_b, _ = P.run_S(pS1, mS1, paras, POL, with_hash=False)
            pp_a, _ = P.run_S(pnew, mS1, paras, POL, with_hash=False)
            tgt = [pp["gold"]["P2_latest"]["answer"] for pp in paras]
            row = dict(i=i, changed=len(ch), c2w=c2w, w2c=w2c, same_doc_changed=same_doc,
                       other_doc_changed=len(ch) - same_doc - (1 if i in ch else 0),
                       fixed=ok1[i], replay_seconds=dt,
                       para_ok_before=sum(r["answer"] == t_ for r, t_ in zip(pp_b, tgt)),
                       para_ok_after=sum(r["answer"] == t_ for r, t_ in zip(pp_a, tgt)),
                       paraphrases=len(paras))
            resR["b"].setdefault(nm, []).append(row)
            resR["c"].setdefault(nm, []).append(dict(row, shipped=c2w == 0 and ok1[i]))
        print("R", i, "done", flush=True)
    del rngR
    out["R"] = resR
    A.dump(out, outp)


if __name__ == "__main__":
    main()
