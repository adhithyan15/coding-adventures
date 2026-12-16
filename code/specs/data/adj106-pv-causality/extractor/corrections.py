"""Correction locality: what does it cost to fix ONE wrong extraction, and what else moves?

    python corrections.py WEIGHTS.npz SELECT.json META.json OUT.json

Two ways to fix the same disputed fact, on a pool of held-out documents:

  arm O  a reviewer-SIGNED override recorded in the audit trail:
         (A) case-scoped   ``fact_set``    keyed by input sha256 + byte span
         (B) phrase-scoped ``phrase_rule`` keyed by the exact bytes of the gold quote
         The set of records it can touch is PREDICTED before anything is recomputed, from the
         pool's bytes alone (sha256 equality, or "contains these bytes").  Then the whole pool is
         recomputed and compared record by record (hash equality).
  arm F  fine-tune the model on the corrected window (30 Adam steps, lr 3e-4, the one example x8,
         the ADJ103 recipe), re-run the whole pool, and count every output that moves.

The pool is template validation+test, real test and 100 PHEE test documents, so this experiment reads no training data and selects
nothing; it only measures blast radius.  "Output" = the admitted fact spans, the item answers
and the category.
"""

from __future__ import annotations

import json
import sys

import adj106_core as C
import evaluate as EV
import jax
import jax.numpy as jnp
import metrics as M
import numpy as np
import optax
import pipeline as P


def build_pool() -> list[dict]:
    pool = []
    for tier, splits, cap in (("template", ("validation", "test"), 10**9), ("real_naranjo", ("test",), 10**9),
                              ("phee", ("test",), 100)):
        for sp in splits:
            pool += C.load_split(tier, sp)[:cap]
    return pool


def view(rec: dict) -> tuple:
    """What a user sees: admitted spans+values, item answers, category."""
    return (tuple(sorted((C.class_of_fact(f), f["byte_start"], f["byte_end"]) for f in rec["facts"])),
            tuple(sorted(rec["rulebook"]["naranjo"]["answers"].items())), rec["decision"]["category"])


def gold_item_facts(g: dict) -> list[dict]:
    return [f for f in g["kept"] if f["predicate"] in P.COMMON.ITEM_PREDICATES]


def status_of(rec: dict, gf: dict) -> str:
    """ok | wrong_value | missing for one gold item fact against the admitted facts."""
    for f in rec["facts"]:
        if f["predicate"] == gf["predicate"] and f["byte_start"] < gf["byte_end"] and gf["byte_start"] < f["byte_end"]:
            return "ok" if f["value"] == gf["value"] else "wrong_value"
    return "missing"


def finetune(p, ex_rec: dict, gf: dict, steps=30, lr=3e-4, rep=8):
    """30 Adam steps on the corrected window (the window holding the disputed fact, with ALL of that
    document's gold labels in it), repeated x8."""
    raw = ex_rec["text"].encode()
    kept, _ = C.resolve_facts(ex_rec["facts"])
    win = next((s, e) for s, e in C.windows(raw) if s <= gf["byte_start"] and gf["byte_end"] <= e)
    x = C.encode_window(raw, *win)
    y = C.label_window(kept, *win).astype(np.int32)
    b = dict(x=jnp.asarray(np.stack([x] * rep)), y=jnp.asarray(np.stack([y] * rep)),
             tier=jnp.full((rep,), C.TIER_ID[ex_rec["tier"]], jnp.int32))
    opt = optax.adam(lr)
    st = opt.init(p)

    @jax.jit
    def step(p, st):
        loss, g = jax.value_and_grad(lambda q: C.loss_fn(q, b))(p)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss
    for _ in range(steps):
        p, st, _ = step(p, st)
    return p


def run_pool(ex, pool, overrides=None):
    return [P.run_case(ex, r["text"], overrides=overrides, keys=P.DEMO_KEYS) for r in pool]


def tally(base, new, golds, skip=()):
    """Movement of the outputs of ``new`` relative to ``base``, over documents not in ``skip``."""
    idx = [i for i in range(len(base)) if i not in skip]
    moved = [i for i in idx if view(base[i]) != view(new[i])]
    cat_moved = [i for i in idx if base[i]["decision"]["category"] != new[i]["decision"]["category"]]
    c2w = w2c = 0
    for i in cat_moved:
        g = golds[i]
        if g["category"] is None and golds[i]["answers"] is None:
            continue
        before, after = M.category_outcome(base[i], g), M.category_outcome(new[i], g)
        good = ("right", "correct_abstain")
        c2w += before in good and after not in good
        w2c += before not in good and after in good
    return dict(outputs_moved=len(moved), category_moved=len(cat_moved), category_right_to_wrong=c2w,
                category_wrong_to_right=w2c, moved_idx=moved)


def main():
    wpath, selp, metap, outp = sys.argv[1:5]
    thr = json.load(open(selp))["selected"]["thresholds"]
    ex = EV.make_extractor(wpath, thr, json.load(open(metap)))
    pool = build_pool()
    golds = [M.gold_of(r) for r in pool]
    sha = [C.sha_bytes(r["text"].encode()) for r in pool]
    base = run_pool(ex, pool)
    res = dict(pool_size=len(pool), tiers={t: sum(r["tier"] == t for r in pool) for t in ("template", "real_naranjo", "phee")},
               recipe_finetune=dict(optimizer="adam", lr=3e-4, steps=30, batch="1 corrected window x8"), cases=[])
    # ----------------------------------------------------- choose the disputed facts
    cases = []
    for want_tier, n_want in (("template", 6), ("real_naranjo", 3)):
        for i, (r, g) in enumerate(zip(pool, golds)):
            if r["tier"] != want_tier or sum(c["tier"] == want_tier for c in (pool[j] for j, _ in cases)) >= n_want:
                continue
            if g["abstain"] == "contradiction":
                continue
            bad = [gf for gf in gold_item_facts(g) if status_of(base[i], gf) != "ok"]
            if bad:
                cases.append((i, bad[0]))
    res["n_cases"] = len(cases)
    for i, gf in cases:
        r, g = pool[i], golds[i]
        quote = gf["quote"]
        row = dict(doc=r["id"], tier=r["tier"], predicate=gf["predicate"], gold_value=gf["value"],
                   before=status_of(base[i], gf), category_before=M.category_outcome(base[i], g))
        # ------------------------------------------------ arm O (A): case-scoped fact_set
        for scope in ("case", "phrase"):
            if scope == "case":
                o = P.sign(P.DEMO_KEYS, dict(index=0, kind="fact_set", by="reviewer:alice", input_sha256=sha[i], predicate=gf["predicate"],
                                             value=gf["value"], byte_start=gf["byte_start"], byte_end=gf["byte_end"]))
            else:
                o = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:bob", pattern=quote, predicate=gf["predicate"],
                                             value=gf["value"]))
            predicted = {j for j in range(len(pool)) if P.override_matches(o, sha[j], pool[j]["text"].encode())}
            new = run_pool(ex, pool, [o])
            changed = {j for j in range(len(pool)) if new[j]["record_sha256"] != base[j]["record_sha256"]}
            others = tally(base, new, golds, skip={i})
            # items the rule touched in OTHER documents: was the fact wrong before and right after (vs gold)?
            helped = hurt = 0
            for j in predicted - {i}:
                for gf2 in gold_item_facts(golds[j]):
                    if gf2["predicate"] == gf["predicate"] and gf2["quote"] == quote:
                        helped += status_of(base[j], gf2) != "ok" and status_of(new[j], gf2) == "ok"
                        hurt += status_of(base[j], gf2) == "ok" and status_of(new[j], gf2) != "ok"
            row[f"override_{scope}"] = dict(
                predicted_radius=len(predicted), records_changed=len(changed), predicted_exactly=changed == predicted,
                collateral_records=len(changed - predicted), fixed=status_of(new[i], gf) == "ok",
                category_after=M.category_outcome(new[i], g), others_bit_identical=len(pool) - len(changed),
                other_outputs_moved=others["outputs_moved"], other_category_right_to_wrong=others["category_right_to_wrong"],
                other_category_wrong_to_right=others["category_wrong_to_right"], other_facts_fixed=int(helped), other_facts_broken=int(hurt))
        # ------------------------------------------------ arm F: fine-tune
        p2 = finetune(ex.p, r, gf)
        ex2 = P.PointerExtractor(p2, C.weights_sha256(p2), ex.thresholds, {})
        new = run_pool(ex2, pool)
        others = tally(base, new, golds, skip={i})
        same_phrase = [j for j in range(len(pool)) if j != i and any(gf2["quote"] == quote for gf2 in gold_item_facts(golds[j]))]
        row["finetune"] = dict(
            fixed=status_of(new[i], gf) == "ok", category_after=M.category_outcome(new[i], g),
            other_outputs_moved=others["outputs_moved"], other_category_moved=others["category_moved"],
            other_category_right_to_wrong=others["category_right_to_wrong"],
            other_category_wrong_to_right=others["category_wrong_to_right"],
            other_docs_unchanged=len(pool) - 1 - others["outputs_moved"],
            same_phrase_docs=len(same_phrase),
            same_phrase_fixed=sum(status_of(base[j], gf2) != "ok" and status_of(new[j], gf2) == "ok"
                                  for j in same_phrase for gf2 in gold_item_facts(golds[j]) if gf2["quote"] == quote),
            weights_changed_params=int(sum(int(np.any(np.asarray(a) != np.asarray(b))) for a, b in
                                           zip(jax.tree_util.tree_leaves(ex.p), jax.tree_util.tree_leaves(p2)))))
        res["cases"].append(row)
        print(json.dumps({k: row[k] for k in ("doc", "predicate", "before")}), "|",
              {k: row["override_case"][k] for k in ("predicted_radius", "records_changed", "predicted_exactly", "fixed")}, "|",
              {k: row["finetune"][k] for k in ("fixed", "other_outputs_moved", "other_category_right_to_wrong")}, flush=True)
    json.dump(res, open(outp, "w"), indent=1, sort_keys=True)


if __name__ == "__main__":
    main()
