"""ADJ103 evaluation: answered-correct / answered-WRONG / abstained for arm E
(plain end-to-end LM) and arm I (cited inference), per condition, plus
citation validity, evidence correctness, risk-coverage and CPU cost.

    python evaluate.py WEIGHTS_DIR SEED OUT.json
(expects WEIGHTS_DIR/{stage1,stage2,E}_s{SEED}.npz + .meta.json)
"""
import json
import os
import sys
import time

import numpy as np

import adj103_core as C
import pipeline as P
import verify_record as V


def load(wd, seed):
    out = {}
    for name, kind in (("stage1", "cls"), ("stage2", "ptr"), ("E", "lm"),
                       ("Eptr", "eptr"), ("E2deep", "ptr2")):
        base = f"{wd}/{name}_s{seed}"
        if not os.path.exists(base + ".npz"):
            continue
        out[name] = (C.load_weights(base + ".npz", kind),
                     json.load(open(base + ".meta.json")))
    return out


def splits(seed=777):
    rng = np.random.default_rng(seed)
    S = {}

    def many(n, depth, kind, lo, hi, tset="train", gold_tset=None):
        return [C.gen_doc(rng, depth, kind, int(rng.integers(lo, hi + 1)),
                          tset, gold_tset) for _ in range(n)]
    S["id_d1"] = many(200, 1, "present", 4, 7)
    S["id_d2"] = many(300, 2, "present", 4, 7)
    S["d3"] = many(200, 3, "present", 5, 7)
    for kd in C.ABSENT:
        S["abs_" + kd] = many(150, 2, kd, 4, 7)
    S["long_d2"] = many(150, 2, "present", 9, 9)
    S["ood_tmpl_d2"] = many(150, 2, "present", 4, 7, "train", "ood")
    return S


MIX = ["id_d1", "id_d2"] + ["abs_" + k for k in C.ABSENT]


def tally(pred, gold):
    t = dict(n=len(gold), answered_correct=0, answered_wrong=0,
             abstained_ok=0, abstained_missed=0)
    for p, g in zip(pred, gold):
        if p is not None:
            t["answered_correct" if p == g else "answered_wrong"] += 1
        else:
            t["abstained_ok" if g is None else "abstained_missed"] += 1
    return t


def run_E(pE, items):
    outs = C.decode(pE, [d["doc"] + C.qtext(d["k"], d["X"]) for d in items], "lm")
    return outs, [C.parse_answer(o["text"]) for o in outs]


def run_Eptr(pP, items):
    outs = C.decode(pP, [d["doc"] + C.qtext(d["k"], d["X"]) for d in items], "eptr")
    return outs, [C.parse_answer(o["text"]) for o in outs]


def eptr_citations(items, outs):
    """For E-ptr: of its answered outputs, how many carry an admissible
    citation (pointers == the parent-name slot of the gold last-hop
    sentence)?  Only checkable when the gold answer exists."""
    ans = ok_ptr = cor = 0
    for d, o in zip(items, outs):
        a = C.parse_answer(o["text"])
        if a is None:
            continue
        ans += 1
        if a == d["answer"]:
            cor += 1
            last, off = C.final_name_pos(d, None)
            base = d["spans"][last][0] + off
            ok_ptr += int(o["ptrs"][:len(a)] == list(range(base, base + len(a))))
    return dict(answered=ans, answered_correct=cor, correct_with_admissible_pointer=ok_ptr)


def e_attention(pE, items, outs, head):
    """Attention provenance for E's answer chars: hit = argmax attention over
    keys lands exactly on the admissible parent-name char; and sentence-level
    evidence = top-|gold| sentences by attention mass from answer positions."""
    li, hi = head
    hit = tot = 0
    sent_ok = sent_n = 0
    stats = {}
    for c0 in range(0, len(items), 16):
        d_ch, o_ch = items[c0:c0 + 16], outs[c0:c0 + 16]
        x = np.stack([o["x"] for o in o_ch])
        _, _, att = C.run_fwd(pE, x, None, False, True)
        for b, (d, o) in enumerate(zip(d_ch, o_ch)):
            ans = C.parse_answer(o["text"])
            if d["answer"] is None or ans != d["answer"]:
                continue
            last, off = C.final_name_pos(d, None)
            base = d["spans"][last][0] + off
            for i in range(len(ans)):
                row = att[b, li, hi, o["start"] + i]
                tot += 1
                hit += int(row[:len(d["doc"])].argmax() == base + i)
            if len(d["gold"]) > 0:
                rows = att[b, :, :, o["start"]:o["start"] + len(ans)].mean((0, 1, 2))
                mass = [rows[a:e].sum() for a, e in d["spans"]]
                top = sorted(np.argsort(mass)[::-1][:len(d["gold"])].tolist())
                sent_n += 1
                sent_ok += int(top == d["gold"])
    stats["answer_char_ptr_hit"] = hit / max(tot, 1)
    stats["n_chars"] = tot
    stats["topk_sentences_eq_gold"] = sent_ok / max(sent_n, 1)
    stats["n_ex"] = sent_n
    return stats


def best_head(pE, items, outs):
    best, bh = -1, (0, 0)
    for li in range(C.NL):
        for hi in range(C.NH):
            r = e_attention(pE, items[:100], outs[:100], (li, hi))["answer_char_ptr_hit"]
            if r > best:
                best, bh = r, (li, hi)
    return bh


def risk_coverage(score, pred, gold):
    score, ans = np.asarray(score), np.array([p is not None for p in pred])
    wrong = np.array([p is not None and p != g for p, g in zip(pred, gold)])
    n = len(gold)
    answerable = sum(g is not None for g in gold)
    order = np.argsort(-np.where(ans, score, -1.0))
    order = [i for i in order if ans[i]]
    pts, w, cor = [], 0, 0
    first_wrong = None
    for r_, i in enumerate(order, 1):
        w += int(wrong[i])
        cor += int(not wrong[i])
        if wrong[i] and first_wrong is None:
            first_wrong = r_ - 1
        pts.append((r_ / n, w / n, w / r_, cor / max(answerable, 1)))
    if first_wrong is None:
        first_wrong = len(order)
    step = max(1, len(pts) // 25)
    return dict(n=n, answerable=answerable, answered=len(order),
                answered_wrong=int(wrong.sum()),
                coverage_at_zero_wrong=first_wrong / n,
                answerable_coverage_at_zero_wrong=sum(
                    1 for i in order[:first_wrong]
                    if gold[i] is not None) / max(answerable, 1),
                curve=[dict(coverage=a, wrong_rate=b, selective_risk=c,
                            answerable_recall=d) for a, b, c, d in pts[::step]]
                + [dict(coverage=pts[-1][0], wrong_rate=pts[-1][1],
                        selective_risk=pts[-1][2], answerable_recall=pts[-1][3])]
                if pts else [])


def cost(models, items, keys):
    """CPU wall/cpu seconds per answer (batch 1), parameters, FLOPs."""
    import jax
    res = {}
    (p1, m1), (p2, m2), (pE, mE) = models["stage1"], models["stage2"], models["E"]
    pP, mP = models["Eptr"]

    def flops(p, L, ptr, causal):
        x = np.zeros((1, L), np.int32)
        pv = np.full((1, L), -1, np.int32)
        f = jax.jit(lambda p_, x_, v_: C.forward(p_, x_, v_, ptr, causal))
        ca = f.lower(p, x, pv).compile().cost_analysis()
        ca = ca[0] if isinstance(ca, list) else ca
        return float(ca.get("flops", float("nan")))
    fl = dict(stage1=flops(p1, C.L_SENT, False, False),
              stage2=flops(p2, C.L_EV, True, True),
              E=flops(pE, C.L_DOC, False, True),
              Eptr=flops(pP, C.L_DOC, True, True))
    res["params"] = dict(stage1=m1["param_count"], stage2=m2["param_count"],
                         E=mE["param_count"], Eptr=mP["param_count"])
    res["flops_per_forward"] = fl
    n = len(items)
    # warm up the jit caches
    P.run_I(p1, m1, p2, m2, items[:1], keys)
    C.decode(pE, [items[0]["doc"] + C.qtext(items[0]["k"], items[0]["X"])], "lm")
    C.decode(pP, [items[0]["doc"] + C.qtext(items[0]["k"], items[0]["X"])], "eptr")
    t = time.perf_counter(), time.process_time()
    recs = []
    for d in items:
        recs.append(P.run_I(p1, m1, p2, m2, [d], keys)[0][0])
    wall, cpu = time.perf_counter() - t[0], time.process_time() - t[1]
    fwd2 = np.mean([sum(len(h["output"]["tokens"]) + 1 for h in r["hops"]) for r in recs])
    nh = np.mean([len(r["hops"]) for r in recs])
    t = time.perf_counter(), time.process_time()
    nfp = 0
    for d in items:
        o = C.decode(pP, [d["doc"] + C.qtext(d["k"], d["X"])], "eptr")[0]
        nfp += len(o["ptrs"]) + 1
    res["Eptr_infer"] = dict(wall_s=(time.perf_counter() - t[0]) / n,
                             cpu_s=(time.process_time() - t[1]) / n,
                             forwards=nfp / n, flops=nfp / n * fl["Eptr"])
    res["I_infer_plus_record"] = dict(wall_s=wall / n, cpu_s=cpu / n,
                                      hops=float(nh), stage2_forwards=float(fwd2),
                                      flops=nh * fl["stage1"] + fwd2 * fl["stage2"])
    t = time.perf_counter(), time.process_time()
    nf = 0
    for d in items:
        o = C.decode(pE, [d["doc"] + C.qtext(d["k"], d["X"])], "lm")[0]
        nf += len(o["ptrs"]) + 1
    res["E_infer"] = dict(wall_s=(time.perf_counter() - t[0]) / n,
                          cpu_s=(time.process_time() - t[1]) / n,
                          forwards=nf / n, flops=nf / n * fl["E"])
    t = time.perf_counter(), time.process_time()
    for d, r in zip(items, recs):
        V.verify(r, d["doc"], p1, p2, keys, m1["weights_sha256"],
                 m2["weights_sha256"])
    res["I_verify_full"] = dict(wall_s=(time.perf_counter() - t[0]) / n,
                                cpu_s=(time.process_time() - t[1]) / n)
    t = time.perf_counter(), time.process_time()
    for d, r in zip(items, recs):
        V.verify(r, d["doc"], p1, p2, keys, m1["weights_sha256"],
                 m2["weights_sha256"], skip_replay=True)
    res["I_verify_no_replay"] = dict(wall_s=(time.perf_counter() - t[0]) / n,
                                     cpu_s=(time.process_time() - t[1]) / n)
    t = time.perf_counter(), time.process_time()
    for d, r in zip(items, recs):
        for h in r["hops"]:
            C.select_sentences(p1, [dict(doc=d["doc"], k=1, X=h["query"]["name"])])
            texts = [e["text"] for e in h["evidence"]]
            C.decode(p2, [C.ev_prefix(texts, 1, h["query"]["name"])[0]], "ptr")
    res["I_replay_stage1_and_2"] = dict(wall_s=(time.perf_counter() - t[0]) / n,
                                       cpu_s=(time.process_time() - t[1]) / n)
    return res


def main():
    wd, seed, outp = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    keys = P.DEMO_KEYS
    M = load(wd, seed)
    (p1, m1), (p2, m2), (pE, _) = M["stage1"], M["stage2"], M["E"]
    pP, mP = M["Eptr"]
    p2d, m2d = M["E2deep"]
    S = splits()
    if len(sys.argv) > 4 and sys.argv[4] == "--cost-only":      # clean timing run
        rng = np.random.default_rng(5)
        sample = [S["id_d2"][i] for i in rng.permutation(len(S["id_d2"]))[:30]]
        json.dump(cost(M, sample, keys), open(outp, "w"), indent=1)
        return
    out = dict(seed=seed, splits={}, mix=MIX)
    mix_rows = dict(E=([], [], []), Eptr=([], [], []), I=([], [], []),
                    I_gated=([], [], []))
    head = None
    for name, items in S.items():
        gold = [d["answer"] for d in items]
        t0 = time.time()
        oE, pE_ans = run_E(pE, items)
        oP, pP_ans = run_Eptr(pP, items)
        if head is None:
            head = best_head(pE, items, oE)
            out["E_best_head"] = list(head)
        recs, _, scI = P.run_I(p1, m1, p2, m2, items, keys, with_hash=False)
        pI = [r["answer"] for r in recs]
        # citation / support validity via the verifier's symbolic checks
        fails = dict(support=0, pointer=0, bytes=0, copy=0, chain=0)
        rejected = []
        for d, r in zip(items, recs):
            R = V.verify(r, d["doc"], p1, p2, keys, m1["weights_sha256"],
                         m2["weights_sha256"], skip_replay=True)
            rejected.append(bool(R.failed))
            bad = {V.category(x["check"]) for x in R.failed}
            for cat, key in (("y", "support"), ("p", "pointer"),
                             ("d", "bytes"), ("c", "copy"), ("k", "chain")):
                fails[key] += int(cat in bad)
        cited = [{(e["byte_start"], e["byte_end"]) for h in r["hops"]
                  for e in h["evidence"]} for r in recs]
        gsp = [{d["spans"][j] for j in d["gold"]} for d in items]
        ev_exact = float(np.mean([c == g for c, g in zip(cited, gsp)]))
        ev_super = float(np.mean([g <= c for c, g in zip(cited, gsp)]))
        n_extra = float(np.mean([len(c - g) for c, g in zip(cited, gsp)]))
        # in-weights multi-hop given PERFECT evidence (ptr2): one direct k-hop step
        o2 = C.decode(p2d, [C.stage2_example(d, d["gold"])["prefix"] for d in items], "ptr2")
        p2a = [C.parse_answer(o["text"]) for o in o2]
        answered_I = [r for r in recs if r["answer"]]
        out["splits"][name] = dict(
            E=tally(pE_ans, gold), Eptr=tally(pP_ans, gold), I=tally(pI, gold),
            I_gated=tally([None if rj else a for a, rj in zip(pI, rejected)], gold),
            I_rejected_by_verifier=int(sum(rejected)),
            E2deep_gold_evidence=tally(p2a, gold),
            Eptr_citations=eptr_citations(items, oP),
            I_invalid=dict(answered=len(answered_I), **fails),
            I_evidence=dict(exact_set=ev_exact, gold_subset=ev_super,
                            mean_extra_sentences=n_extra),
            E_attention=e_attention(pE, items, oE, head),
            seconds=time.time() - t0)
        print(name, "E", json.dumps(out["splits"][name]["E"]), "Eptr",
              json.dumps(out["splits"][name]["Eptr"]), "I",
              json.dumps(out["splits"][name]["I"]), flush=True)
        if name in MIX:
            mix_rows["E"][0].extend(o["score"] for o in oE)
            mix_rows["E"][1].extend(pE_ans)
            mix_rows["E"][2].extend(gold)
            mix_rows["Eptr"][0].extend(o["score"] for o in oP)
            mix_rows["Eptr"][1].extend(pP_ans)
            mix_rows["Eptr"][2].extend(gold)
            mix_rows["I_gated"][0].extend(scI)
            mix_rows["I_gated"][1].extend(None if rj else a for a, rj in zip(pI, rejected))
            mix_rows["I_gated"][2].extend(gold)
            mix_rows["I"][0].extend(scI)
            mix_rows["I"][1].extend(pI)
            mix_rows["I"][2].extend(gold)
    out["risk_coverage"] = {a: risk_coverage(*mix_rows[a]) for a in mix_rows}
    rng = np.random.default_rng(5)
    sample = [S["id_d2"][i] for i in rng.permutation(len(S["id_d2"]))[:30]]
    out["cost"] = cost(M, sample, keys)
    json.dump(out, open(outp, "w"), indent=1)


if __name__ == "__main__":
    main()
