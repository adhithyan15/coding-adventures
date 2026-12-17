"""evaluate_silver.py -- selection and held-out scoring for v2+silver (README 12.9).

    python evaluate_silver.py select CKPT_PREFIX OUT.json
    python evaluate_silver.py test WEIGHTS.npz THRESHOLDS_JSON OUT.json [ARM_NAME] [base,silver]
    python evaluate_silver.py silver-precision WEIGHTS.npz THRESHOLDS_JSON OUT.json SAMPLE.json  # 12.7 (v2's agreement)

``select`` uses the VALIDATION splits only: for every checkpoint, the item threshold is tuned on template +
real + silver validation pooled and the other threshold on template + PHEE (``evaluate.tune``'s grid), and the
checkpoint maximising mean(template item F1, real item F1, PHEE other F1, silver item F1) is kept.

``test`` scores one arm (any weights + thresholds: v2 or v2+silver) once on the test splits: the tiers of
``evaluate.py test`` (template, PHEE, real, real with its tables deleted) and the silver test slice
(``score_silver``).  Nothing here reads the benchmark directory.

Silver gold.  A silver record's facts are the narrative spans the local model pointed at, for SOME of the
items the authors' table answers.  So:
* span metrics use the silver spans (recall is the meaningful number: an extractor span on evidence the
  model did not quote counts as a false positive, so precision is a lower bound);
* item answers and the category use the TABLE's answers for every item it answers (``meta.item_answers``),
  plus the three synthetic subject facts of the real tier (every report is a suspected ADR), exactly the real
  tier's gold; the authors' printed total is reported beside the rulebook total.
"""

from __future__ import annotations

import glob
import json
import re
import sys
from pathlib import Path

import adj106_core as C
import evaluate as E
import metrics as M
import pipeline as P

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "training" / "silver"))
import build_silver as BS  # noqa: E402

SILVER = "real_silver"
RB = P.RB


def silver_gold(r: dict) -> dict:
    """The real tier's gold shape (``metrics.gold_of``) for a silver record: spans = silver facts, answers =
    the table's."""
    kept, dropped = C.resolve_facts(r["facts"])
    facts = [{"predicate": p, "polarity": "present", "value": v} for _, p, v in BS.asked_items(r["meta"]["item_answers"])]
    ass = RB.assess_naranjo(facts + M.SUBJECT)
    answers = {int(n): a for n, a in ass["answers"].items()}
    for n, a in r["meta"]["item_answers"].items():
        if a["answer"] is None:
            answers[int(n)] = None
        elif a["answer"] == "dk" and answers[int(n)] == "not_reported":
            answers[int(n)] = "dk"
    return dict(kept=kept, dropped=len(dropped), category=ass["category"], abstain=ass["abstain"], answers=answers,
                score=ass["score"], forced=ass["category_if_forced"],
                stated_category=RB.naranjo_category(r["meta"]["stated_total"]), stated_total=r["meta"]["stated_total"])


def score_silver(recs: list[dict], outs: list[dict]) -> dict:
    for r, o in zip(recs, outs, strict=True):
        if o["input"]["sha256"] != C.sha_bytes(r["text"].encode("utf-8")):
            raise ValueError(f"record for {r['id']} was made from other input bytes")
    golds = [silver_gold(r) for r in recs]
    preds = [[f for f in o["facts"] if f["predicate"] in C.ITEM_PREDS] for o in outs]
    gk = [g["kept"] for g in golds]
    res: dict = dict(tier=SILVER, n_docs=len(recs), gold_spans=sum(len(k) for k in gk),
                     gold_spans_dropped_overlap=sum(g["dropped"] for g in golds),
                     note="span precision is a lower bound: evidence the model did not quote counts as a false positive")
    res["span_overlap"] = M.span_scores(gk, preds, M.key_variant, "overlap")
    res["span_exact"] = M.span_scores(gk, preds, M.key_variant, "exact")
    res["item_micro_overlap"] = M.micro(res["span_overlap"])
    res["item_micro_exact"] = M.micro(res["span_exact"])
    ga = [g["answers"] for g in golds]
    pa = [{int(n): a for n, a in o["rulebook"]["naranjo"]["answers"].items()} for o in outs]
    res["item_answers"] = M.item_confusion(ga, pa)
    res["category"] = M.category_tally([M.category_outcome(o, g) for o, g in zip(outs, golds)])
    res["category_vs_authors_stated"] = M.category_tally(
        ["abstain" if o["decision"]["category"] is None else
         "right" if o["decision"]["category"] == g["stated_category"] else "wrong" for o, g in zip(outs, golds)])
    res["abstain_reasons"] = {k: sum(o["decision"]["abstain"] == k for o in outs) for k in P.ABSTAIN_REASONS}
    res["gold_abstain_reasons"] = {str(k): sum(g["abstain"] == k for g in golds) for k in {g["abstain"] for g in golds}}

    def found(o, pred):
        return any(f["predicate"] == pred for f in o["facts"])
    res["found"] = {p: sum(found(o, p) for o in outs) for p in ("temporal_sequence", "alternative_causes", "dechallenge",
                                                               "rechallenge", "objective_evidence",
                                                               "prior_literature_reports")}
    diffs = [o["rulebook"]["naranjo"]["score"] - g["stated_total"] for o, g in zip(outs, golds)]
    res["total_minus_authors"] = dict(mean=sum(diffs) / len(diffs) if diffs else None,
                                      below=sum(d < 0 for d in diffs), equal=sum(d == 0 for d in diffs),
                                      above=sum(d > 0 for d in diffs))
    res["forced_category_vs_authors"] = sum(o["rulebook"]["naranjo"]["category_if_forced"] == g["stated_category"]
                                            for o, g in zip(outs, golds))
    n_cand = n_ok = 0
    for r, o in zip(recs, outs):
        raw = r["text"].encode()
        for f in o["extraction"]["candidates"]:
            n_cand += 1
            n_ok += P.COMMON.verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote"))
    res["citation_validity"] = dict(candidates=n_cand, valid=n_ok, rate=n_ok / n_cand if n_cand else None)
    res["record_hashes"] = [o["record_sha256"] for o in outs]
    return res


def select(prefix: str, outp: str):
    val = E.load_val()
    val[SILVER] = C.load_split(SILVER, "validation")
    rows = []
    for npz in sorted(glob.glob(prefix + ".step*.npz"), key=lambda s: int(re.search(r"step(\d+)", s).group(1))):
        ex = E.make_extractor(npz, {"item": 0.5, "other": 0.5})
        best, curves = {}, {}
        for group, tiers in (("item", ("template", "real_naranjo", SILVER)), ("other", ("template", "phee"))):
            pts = []
            for tau in E.GRID:
                ex.thresholds = {"item": tau if group == "item" else 0.5, "other": tau if group == "other" else 0.5}
                pts.append(((E._micro_overlap(ex, [val[t] for t in tiers], group)["f1"] or 0.0), tau))
            curves[group] = [dict(tau=t, f1=f) for f, t in pts]
            best[group] = max(pts, key=lambda r: (r[0], -r[1]))[1]
        ex.thresholds = dict(best)
        f = {k: E._micro_overlap(ex, [val[t]], g)["f1"] or 0.0
             for k, t, g in (("template", "template", "item"), ("real", "real_naranjo", "item"),
                             ("phee", "phee", "other"), ("silver", SILVER, "item"))}
        rows.append(dict(weights=npz, step=int(re.search(r"step(\d+)", npz).group(1)), thresholds=dict(best),
                         curves=curves, val_item_f1_template=f["template"], val_item_f1_real=f["real"],
                         val_other_f1_phee=f["phee"], val_item_f1_silver=f["silver"], val_score=sum(f.values()) / 4,
                         weights_sha256=ex.weights_sha256))
        print({k: v for k, v in rows[-1].items() if k != "curves"}, flush=True)
    best = max(rows, key=lambda r: (r["val_score"], -r["step"]))
    json.dump(dict(rows=rows, selected=best, rule="max mean(item F1 template val, item F1 real val, other F1 phee val, "
                   "item F1 silver val), overlap; thresholds tuned per checkpoint on validation (item: template+real+"
                   "silver pooled)"), open(outp, "w"), indent=1, sort_keys=True)
    print("selected", best["step"], best["val_score"])


def test(npz: str, thrp: str, outp: str, arm: str = "arm", parts: str = "base,silver"):
    """``parts``: ``base`` = the section-10 test tiers, ``silver`` = the silver test slice (both by default)."""
    parts = set(parts.split(","))
    thr = json.load(open(thrp))
    thr = thr.get("selected", {}).get("thresholds", thr)
    ex = E.make_extractor(npz, thr)
    res = dict(arm=arm, split="test", weights_sha256=ex.weights_sha256, thresholds=thr, code_sha256=C.code_sha256(),
               pipeline_sha256=P.pipeline_sha256(), rulebook_sha256=P.rulebook_sha256(), tiers={}, replay={})
    if "silver" in parts:
        silver = C.load_split(SILVER, "test")
        outs = [P.run_case(ex, r["text"]) for r in silver]
        res["tiers"][SILVER] = score_silver(silver, outs)
        ex2 = E.make_extractor(npz, thr)
        res["replay"][SILVER] = all(P.run_case(ex2, r["text"])["record_sha256"] == h
                                    for r, h in zip(silver, res["tiers"][SILVER]["record_hashes"]))
        print(arm, "silver", {k: res["tiers"][SILVER][k] for k in ("item_micro_overlap", "category", "found")}, flush=True)
    if "base" not in parts:
        json.dump(res, open(outp, "w"), indent=1, sort_keys=True)
        print("wrote", outp)
        return
    tests = {t: C.load_split(t, "test") for t in E.TIERS}
    for t in E.TIERS:
        res["tiers"][t] = E.eval_tier(ex, t, tests[t])
        print(arm, t, "micro overlap", res["tiers"][t]["micro_overlap"], flush=True)
    real_narr = [dict(r, text=E.narrative_only(r["text"])) for r in tests["real_naranjo"]]
    res["tiers"]["real_narrative_only"] = E.eval_tier(ex, "real_naranjo", real_narr, tag="_narrative_only")
    # replay: a fresh extractor reproduces the real record hashes
    ex2 = E.make_extractor(npz, thr)
    res["replay"]["real_naranjo"] = all(P.run_case(ex2, r["text"])["record_sha256"] == h for r, h in
                                        zip(tests["real_naranjo"], res["tiers"]["real_naranjo"]["record_hashes"]))
    json.dump(res, open(outp, "w"), indent=1, sort_keys=True)
    print("wrote", outp)


def silver_precision_v2(npz: str, thrp: str, outp: str, sample_path: str):
    """v2's agreement with each sampled silver fact: does v2 admit an overlapping layer-A span of the same class?"""
    thr = json.load(open(thrp))
    thr = thr.get("selected", {}).get("thresholds", thr)
    ex = E.make_extractor(npz, thr)
    sample = json.load(open(sample_path))["sample"]
    recs = {r["id"]: r for split in ("train", "validation", "test") for r in C.load_split(SILVER, split)}
    cache: dict = {}
    agree = 0
    by_b: dict = {}  # agreement split by classifier B's verdict (training/silver/precision.py) and by split
    for s in sample:
        r = recs[s["id"]]
        if r["id"] not in cache:
            cache[r["id"]] = E.admitted_facts(ex, r)
        hit = any(f["predicate"] == s["predicate"] and f.get("value") == s["value"]
                  and f["byte_start"] < s["byte_end"] and s["byte_start"] < f["byte_end"] for f in cache[r["id"]])
        agree += hit
        for key in ("B:" + s.get("B", "?"), "split:" + s["split"]):   # train-split facts were trained on
            row = by_b.setdefault(key, dict(n=0, v2_agrees=0))
            row["n"] += 1
            row["v2_agrees"] += hit
    json.dump(dict(n=len(sample), v2_agrees=agree, rate=agree / len(sample) if sample else None, by_verdict_and_split=by_b,
                   weights_sha256=ex.weights_sha256, thresholds=thr), open(outp, "w"), indent=1, sort_keys=True)
    print("v2 agrees with", agree, "of", len(sample))


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "select":
        select(sys.argv[2], sys.argv[3])
    elif cmd == "test":
        test(*sys.argv[2:7])
    elif cmd == "silver-precision":
        silver_precision_v2(*sys.argv[2:6])
    else:
        raise SystemExit(__doc__)
