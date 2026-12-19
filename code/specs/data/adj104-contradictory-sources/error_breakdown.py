"""Where does the extractor X go wrong?  Breaks sentence-level errors into types
on a 15% sample of the evaluation set (the figures quoted in FINDINGS.md section 2).

    python error_breakdown.py WEIGHTS_DIR
"""
import collections
import sys

import adj104_core as A
import evaluate104 as E
import pipeline104 as P


def main():
    items = E.make_eval(scale=0.15)
    pX, _ = E.load_arm(sys.argv[1], "X")
    cache = {}
    P.extract_all(pX, items, cache, False)
    typ, tot = collections.Counter(), collections.Counter()
    for d in items:
        for s in d["sents"]:
            if not A.mentions(s["text"], d["X"]):
                continue
            truth = A.true_label(s, d["X"])
            pred = cache[(s["text"], d["X"])]["lab"]
            f = s["fact"]
            if truth["rel"] == "parent":
                kind = "claim"
            elif f and f["P"] == d["X"]:
                kind = "X_is_parent_decoy"
            else:
                kind = truth["rel"]
            tot[kind] += 1
            if not E.claim_level_equal(pred, truth):
                typ[(kind, "pred_" + (pred["rel"] if pred else "None"))] += 1
    print("sentences by true kind:", dict(tot))
    print("errors (true kind, predicted):", dict(typ))


if __name__ == "__main__":
    main()
