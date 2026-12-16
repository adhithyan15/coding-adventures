"""ADJ104 evaluation: Q1 (surface vs silently resolve), the policy-flip test, and
Q3 (closed-output extractor vs generic LM).

    python evaluate104.py WEIGHTS_DIR OUT.json

WEIGHTS_DIR holds X_s0, G_s0, S1_s0, S2_s0 (.npz + .meta.json).

Outcome vocabulary (per query, against the REFERENCE decision = the policy
applied to the true claims of the document):
  correct          answered and equals the reference answer
  WRONG            answered and the reference is a different answer OR an abstention
  abstain_ok       abstained and the reference abstains
  abstain_missed   abstained but the reference had an answer (coverage loss)
"""
import collections
import json
import sys
import time

import numpy as np

import adj104_core as A
import pipeline104 as P
import verify104 as V

C = A.C
DEMO = P.DEMO_KEYS
POLS = ["P1_reliability", "P2_latest", "P3_strict"]

EVAL_PLAN = [("agree1", 150), ("agree2", 150), ("conf_tier", 200), ("conf_tie", 150),
             ("correction", 200), ("near_name", 150), ("negation", 200),
             ("neg_other", 100), ("three_way", 150), ("absent", 150),
             ("ood_tmpl", 150), ("ood_tag", 150)]
BASE_FOR_OOD = ["conf_tier", "conf_tie", "correction", "agree1"]


def make_eval(seed=4242, scale=1.0):
    rng = np.random.default_rng(seed)
    items = []
    for cond, n in EVAL_PLAN:
        for _ in range(int(n * scale)):
            if cond == "ood_tmpl":
                d = A.gen_doc(rng, str(rng.choice(BASE_FOR_OOD)), tset="ood")
            elif cond == "ood_tag":
                d = A.gen_doc(rng, str(rng.choice(BASE_FOR_OOD)), ood_tag=True)
            else:
                d = A.gen_doc(rng, cond)
            d["cond"] = cond
            items.append(d)
    return items


def load_arm(W, arm):
    meta = json.load(open(f"{W}/{arm}_s0.meta.json"))
    return A.load_weights(f"{W}/{arm}_s0.npz", arm), meta


def outcome(ans, gold):
    if ans is not None:
        return "correct" if ans == gold["answer"] else "WRONG"
    return "abstain_ok" if gold["answer"] is None else "abstain_missed"


def tally(rows):
    t = collections.Counter(n=len(rows))
    for o, reason_ok in rows:
        t[o] += 1
        if o == "abstain_ok" and reason_ok:
            t["reason_match"] += 1
    return {k: t.get(k, 0) for k in ("n", "correct", "WRONG", "abstain_ok", "abstain_missed",
                                     "reason_match")}


def by_cond(items, per_item):
    """per_item: list of (outcome, reason_ok) aligned with items."""
    out = {}
    for cond in dict.fromkeys(d["cond"] for d in items):
        out[cond] = tally([x for d, x in zip(items, per_item) if d["cond"] == cond])
    out["ALL"] = tally(per_item)
    return out


def label_equal(pred, truth):
    if pred is None or pred["rel"] != truth["rel"]:
        return False
    if truth["rel"] != "parent":
        return True
    return all(pred[k] == truth[k] for k in ("pol", "src", "corr", "value"))


def claim_level_equal(pred, truth):
    """none/unmapped are interchangeable for the rulebook; claims must match fully."""
    if pred is None:
        return False
    if (pred["rel"] == "parent") != (truth["rel"] == "parent"):
        return False
    return label_equal(pred, truth) if truth["rel"] == "parent" else True


def gate(rec, doc):
    """The verifier's symbolic checks (no weights, no replay)."""
    R = V.verify(rec, doc, None, rec["model"]["weights_sha256"], DEMO, True, {})
    return R


def run_X_eval(pX, mX, items, pol_id, cache):
    recs, _ = P.run_X(pX, mX, items, pol_id, DEMO, cache=cache, with_hash=False)
    return recs


def x_rows(items, recs, pol_id):
    rows = []
    for d, r in zip(items, recs):
        g = d["gold"][pol_id]
        rows.append((outcome(r["answer"], g), r["reason"] == g["reason"]))
    return rows


def extraction_stats(items, cache, getlab):
    """Per candidate sentence: strict label accuracy and claim-level accuracy."""
    n = strict = claim = 0
    per = collections.defaultdict(lambda: [0, 0, 0])
    errs = []
    for d in items:
        for i, s in enumerate(d["sents"]):
            if not A.mentions(s["text"], d["X"]):
                continue
            truth = A.true_label(s, d["X"])
            pred = getlab(s["text"], d["X"])
            n += 1
            a, b = label_equal(pred, truth), claim_level_equal(pred, truth)
            strict += a
            claim += b
            pc = per[d["cond"]]
            pc[0] += 1
            pc[1] += a
            pc[2] += b
            if not b:
                errs.append((d["cond"], s["text"], d["X"], truth, pred))
    return dict(sentences=n, strict_acc=strict / n, claim_acc=claim / n,
                per_cond={k: dict(n=v[0], strict=v[1] / v[0], claim=v[2] / v[0])
                          for k, v in per.items()}), errs


def wrong_analysis_X(items, recs, cache, pol_id):
    out = collections.Counter()
    for d, r in zip(items, recs):
        g = d["gold"][pol_id]
        if outcome(r["answer"], g) != "WRONG":
            continue
        out["wrong"] += 1
        bad = [i for i, s in enumerate(d["sents"]) if A.mentions(s["text"], d["X"])
               and not claim_level_equal(cache[(s["text"], d["X"])]["lab"],
                                         A.true_label(s, d["X"]))]
        out["has_extraction_error"] += bool(bad)
        listed = {c["id"] for c in r["claims"]}
        out["bad_sentence_listed_in_record"] += all(
            r["sentences"][i]["candidate"] for i in bad) and bool(bad)
        out["disputed_flag_in_record"] += bool(r["resolution"]["disputed"])
        R = gate(r, d["doc"])
        out["caught_by_symbolic_gate"] += bool(R.failed)
        del listed
    return dict(out)


# ---------------------------------------------------------------- arm G ----

def run_G(pG, items, cache):
    """Generic LM: per candidate sentence emit the structured text, parse it.
    Returns per-item results; fills cache[(sentence, X)]."""
    need = []
    for d in items:
        for (s, e) in C.segment(d["doc"]):
            t = d["doc"][s:e]
            if A.mentions(t, d["X"]) and (t, d["X"]) not in cache and (t, d["X"]) not in need:
                need.append((t, d["X"]))
    outs = A.decode_free(pG, [t + A.qtext(X) for t, X in need], A.L_G, False, 44)
    for (t, X), r in zip(need, outs):
        txt = r["text"]
        cache[(t, X)] = dict(text=txt, lab=A.parse_G(txt) if r["eos"] else None,
                             hall=A.hallucinated_chars(txt, t), eos=r["eos"],
                             score=r["score"])
    return cache


def g_decide(d, cache, pol_id, gated=False):
    """CPU rulebook over G's parsed claims.  Any invalid output => abstain
    (typed invalid_output).  gated: also require agreement with the reader."""
    claims, pol = [], A.POLICIES[pol_id]
    for i, (s, e) in enumerate(C.segment(d["doc"])):
        t = d["doc"][s:e]
        if not A.mentions(t, d["X"]):
            continue
        c = cache[(t, d["X"])]
        if c["lab"] is None:
            return None, "invalid_output"
        sl = A.sentence_label(t, d["X"])
        if gated:
            if c["lab"]["rel"] == "parent":
                if sl is None or any(sl[k] != c["lab"][k] for k in
                                     ("value", "pol", "src", "corr")):
                    return None, "rejected"
            elif sl is not None:
                return None, "rejected"
        if c["lab"]["rel"] == "parent":
            claims.append(dict(id=i, value=c["lab"]["value"], pol=c["lab"]["pol"],
                               src=c["lab"]["src"], corr=c["lab"]["corr"] == "corr", pos=s))
    dec = A.resolve(claims, pol)
    return dec["answer"], dec["reason"]


# ------------------------------------------------------------------ main ---

def main():
    W, outp = sys.argv[1], sys.argv[2]
    scale = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
    items = make_eval(scale=scale)
    pX, mX = load_arm(W, "X")
    pG, mG = load_arm(W, "G")
    pS1, mS1 = load_arm(W, "S1")
    pS2, mS2 = load_arm(W, "S2")
    out = dict(n_queries=len(items), seed=4242, scale=scale,
               conds={c: sum(1 for d in items if d["cond"] == c) for c, _ in EVAL_PLAN},
               gold_mix={pid: dict(collections.Counter(
                   (d["gold"][pid]["reason"] or "answer") for d in items)) for pid in POLS},
               params=dict(X=mX["param_count"], G=mG["param_count"], S1=mS1["param_count"],
                           S2=mS2["param_count"]),
               final_loss=dict(X=mX["final_loss"], G=mG["final_loss"], S1=mS1["final_loss"],
                               S2=mS2["final_loss"]),
               train_seconds=dict(X=mX["train_seconds"], G=mG["train_seconds"],
                                  S1=mS1["train_seconds"], S2=mS2["train_seconds"]),
               steps=dict(X=mX["steps"], G=mG["steps"], S1=mS1["steps"], S2=mS2["steps"]))
    t = time.time()
    # ---- arm X: extract once, resolve under every policy
    cache = {}
    recs = {pid: run_X_eval(pX, mX, items, pid, cache) for pid in POLS}
    out["X"] = {}
    for pid in POLS:
        out["X"][pid] = by_cond(items, x_rows(items, recs[pid], pid))
        gated_rows, rej = [], 0
        for d, r in zip(items, recs[pid]):
            g = d["gold"][pid]
            ok = not gate(r, d["doc"]).failed
            rej += not ok
            gated_rows.append((outcome(r["answer"] if ok else None, g),
                               ok and r["reason"] == g["reason"]))
        out["X"][pid + "_gated"] = by_cond(items, gated_rows)
        out["X"][pid + "_gate_rejections"] = rej
    st, errs = extraction_stats(items, cache, lambda t_, X: cache[(t_, X)]["lab"])
    out["X_extraction"] = st
    out["X_extraction_errors_sample"] = [
        dict(cond=c, text=t_, name=X, truth=tr, pred=pr) for c, t_, X, tr, pr in errs[:40]]
    out["X_wrong_analysis_P1"] = wrong_analysis_X(items, recs["P1_reliability"], cache,
                                                  "P1_reliability")
    out["X_mean_decode_conf"] = float(np.mean([v["score"] for v in cache.values()]))
    print("X done", time.time() - t, flush=True)
    # ---- arm S (silent resolve): S1 trained on P1 answers, S2 on P2 answers
    recS = {}
    for nm, p_, m_, pid in (("S1", pS1, mS1, "P1_reliability"), ("S2", pS2, mS2, "P2_latest")):
        recS[nm], _ = P.run_S(p_, m_, items, pid, with_hash=False)
    out["S"] = {}
    for nm in ("S1", "S2"):
        for pid in ("P1_reliability", "P2_latest"):
            rows = [(outcome(r["answer"], d["gold"][pid]), False)
                    for d, r in zip(items, recS[nm])]
            out["S"][f"{nm}_vs_{pid}"] = by_cond(items, rows)
    # S gated by the CPU rulebook check
    for nm, pid in (("S1", "P1_reliability"), ("S2", "P2_latest")):
        rows, rej, ana = [], 0, collections.Counter()
        for d, r in zip(items, recS[nm]):
            g = d["gold"][pid]
            R = V.verify(r, d["doc"], None, r["model"]["weights_sha256"], DEMO, True, {})
            ok = not R.failed
            rej += not ok
            o_u = outcome(r["answer"], g)
            if o_u == "WRONG":
                ana["wrong"] += 1
                ana["disputed_doc"] += bool(g["disputed"])
                ana["caught_by_cpu_gate"] += not ok
                ana["claims_listed_in_record"] += bool(r["claims"])
            rows.append((outcome(r["answer"] if ok else None, g), False))
        out["S"][f"{nm}_gated"] = by_cond(items, rows)
        out["S"][f"{nm}_gate_rejections"] = rej
        out["S"][f"{nm}_wrong_analysis"] = dict(ana)
    print("S done", time.time() - t, flush=True)
    # ---- policy flip: X (no retraining) vs S (retrain)
    flip = {}
    r1, r2 = recs["P1_reliability"], recs["P2_latest"]
    pred = {i for i, (a, b) in enumerate(zip(r1, r2))
            if A.resolve(P.claims_of(a), A.POLICIES["P2_latest"])["answer"] != a["answer"]
            or A.resolve(P.claims_of(a), A.POLICIES["P2_latest"])["reason"] != a["reason"]}
    actual = {i for i, (a, b) in enumerate(zip(r1, r2))
              if (a["answer"], a["reason"]) != (b["answer"], b["reason"])}
    flip["X"] = dict(changed_outputs=len(actual), predicted_from_stored_claims=len(pred),
                     predicted_equals_actual=pred == actual, retrained_weights=False,
                     wrong_after_flip=out["X"]["P2_latest"]["ALL"]["WRONG"],
                     correct_after_flip=out["X"]["P2_latest"]["ALL"]["correct"],
                     collateral_correct_to_wrong=sum(
                         1 for i in range(len(items))
                         if outcome(r1[i]["answer"], items[i]["gold"]["P1_reliability"])
                         == "correct" and outcome(r2[i]["answer"],
                                                  items[i]["gold"]["P2_latest"]) == "WRONG"))
    s1, s2 = recS["S1"], recS["S2"]
    ch = {i for i in range(len(items)) if (s1[i]["answer"]) != (s2[i]["answer"])}
    flip["S"] = dict(changed_outputs_after_retrain=len(ch),
                     predicted_by_claim_diff_recall=len(ch & pred) / max(1, len(ch)),
                     predicted_by_claim_diff_precision=len(ch & pred) / max(1, len(pred)),
                     S1_correct_under_P2_gold=out["S"]["S1_vs_P2_latest"]["ALL"]["correct"],
                     S2_correct_under_P2_gold=out["S"]["S2_vs_P2_latest"]["ALL"]["correct"],
                     S2_correct_to_wrong_vs_S1=sum(
                         1 for i in range(len(items))
                         if outcome(s1[i]["answer"], items[i]["gold"]["P2_latest"]) == "correct"
                         and outcome(s2[i]["answer"], items[i]["gold"]["P2_latest"]) == "WRONG"),
                     train_seconds_S2=mS2["train_seconds"])
    out["policy_flip"] = flip
    # ---- Q3: X constrained vs X unconstrained vs G (sentence-level extraction)
    gcache = {}
    run_G(pG, items, gcache)
    keys = list(cache)
    q3 = {}
    # X constrained
    q3["X_constrained"] = dict(
        validity=float(np.mean([cache[k]["lab"] is not None for k in keys])),
        hallucinated_chars=int(sum(A.hallucinated_chars_X(dict(toks=cache[k]["toks"],
                                                                ptrs=cache[k]["ptrs"]))
                                   for k in keys)),
        outputs_with_hallucination=int(sum(A.hallucinated_chars_X(dict(
            toks=cache[k]["toks"], ptrs=cache[k]["ptrs"])) > 0 for k in keys)),
        n_outputs=len(keys), **{k_: v for k_, v in st.items() if k_ != "per_cond"},
        per_cond=st["per_cond"], params=mX["param_count"])
    # X weights, grammar OFF (what the constraint buys)
    uo = A.decode_free(pX, [t_ + A.qtext(X) for t_, X in keys], A.L_X, True, 17)
    ucache = {}
    hall_u = hall_n = valid_u = 0
    for k, r in zip(keys, uo):
        n_tok = len(r["ptrs"]) + (1 if r["eos"] else 0)   # decode_free trims the EOS from text
        ids = [int(i) for i in r["x"][r["start"] + 1:r["start"] + 1 + n_tok]]
        pr = (r["ptrs"] + [-1])[:len(ids)]
        rr = dict(toks=ids, ptrs=pr)
        lab = A.parse_X(rr, k[0])
        ucache[k] = dict(lab=lab)
        hh = A.hallucinated_chars_X(rr) + (0 if ids and ids[-1] == A.EOS else 1)
        hall_u += hh
        hall_n += hh > 0
        valid_u += lab is not None
    st_u, _ = extraction_stats(items, ucache, lambda t_, X: ucache[(t_, X)]["lab"])
    q3["X_unconstrained_decoding"] = dict(
        validity=valid_u / len(keys), hallucinated_chars=int(hall_u),
        outputs_with_hallucination=int(hall_n), n_outputs=len(keys),
        **{k_: v for k_, v in st_u.items() if k_ != "per_cond"}, per_cond=st_u["per_cond"],
        params=mX["param_count"])
    gl = {k: v for k, v in gcache.items()}
    st_g, errs_g = extraction_stats(items, gl, lambda t_, X: gl[(t_, X)]["lab"])
    q3["G_generic_lm"] = dict(
        validity=float(np.mean([gl[k]["lab"] is not None for k in keys])),
        hallucinated_chars=int(sum(gl[k]["hall"] for k in keys)),
        outputs_with_hallucination=int(sum(gl[k]["hall"] > 0 for k in keys)),
        n_outputs=len(keys), **{k_: v for k_, v in st_g.items() if k_ != "per_cond"},
        per_cond=st_g["per_cond"], params=mG["param_count"])
    out["G_errors_sample"] = [dict(cond=c, text=t_, name=X, truth=tr, pred=pr)
                              for c, t_, X, tr, pr in errs_g[:25]]
    out["Q3"] = q3
    # end-to-end under P1 for G
    out["G"] = {}
    for gated in (False, True):
        rows = []
        for d in items:
            a, reason = g_decide(d, gcache, "P1_reliability", gated)
            g = d["gold"]["P1_reliability"]
            rows.append((outcome(a, g), reason == g["reason"]))
        nm = "G_P1_gated" if gated else "G_P1"
        out["G"][nm] = by_cond(items, rows)
    out["G"]["invalid_outputs_queries"] = sum(
        1 for d in items if g_decide(d, gcache, "P1_reliability")[1] == "invalid_output")
    out["G_sample_outputs"] = [(k[0], gl[k]["text"]) for k in keys[:12]]
    print("Q3 done", time.time() - t, flush=True)
    A.dump(out, outp)


if __name__ == "__main__":
    main()
