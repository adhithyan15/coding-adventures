"""metrics.py -- gold construction and scoring for the ADJ106 extractor.

Pure functions over records; no model, no clock.  Used by evaluate.py, corrections.py and the
tests.

Three kinds of gold, depending on the tier (README section 9.5):

* ``template``: the fact set is exact by construction; the gold category is the rulebook on
  those facts (already stored in ``meta.gold.naranjo``; recomputed here and asserted equal).
* ``real_naranjo``: gold facts are the printed Naranjo table rows.  The tier labels no
  mentions, so for the CATEGORY the rulebook is run on gold facts plus three synthetic
  subject facts (a drug, an event, a link): every document is by selection a report of a
  suspected adverse drug reaction.  The authors' own printed total gives a second gold.
* ``phee``: spans only; there are no item labels, so no category.
"""

from __future__ import annotations

import adj106_core as C
import pipeline as P

RB = P.RB
SUBJECT = [{"predicate": "drug_mention", "polarity": "present", "value": "suspect"},
           {"predicate": "ae_mention", "polarity": "present", "value": None},
           {"predicate": "drug_ae_link", "polarity": "present", "value": None}]


def gold_of(rec: dict) -> dict:
    kept, dropped = C.resolve_facts(rec["facts"])
    facts = rec["facts"]
    if rec["tier"] == "real_naranjo":
        facts = facts + SUBJECT
    out = dict(kept=kept, dropped=len(dropped), category=None, abstain=None, answers=None, stated_category=None)
    if rec["tier"] == "phee":
        return out
    ass = RB.assess_naranjo(facts)
    if rec["tier"] == "template":
        assert ass["category"] == rec["meta"]["gold"]["naranjo"]["category"], rec["id"]
        assert ass["abstain"] == rec["meta"]["gold"]["naranjo"]["abstain"], rec["id"]
    answers = {int(n): a for n, a in ass["answers"].items()}
    if rec["tier"] == "real_naranjo":
        for n, a in rec["meta"]["item_answers"].items():
            if a["answer"] is None:
                answers[int(n)] = None                         # ambiguous zero: gold unknown
            elif a["answer"] == "dk" and answers[int(n)] == "not_reported":
                answers[int(n)] = "dk"
        out["stated_category"] = RB.naranjo_category(rec["meta"]["stated_total"])
    out.update(category=ass["category"], abstain=ass["abstain"], answers=answers, score=ass["score"],
               forced=ass["category_if_forced"])
    return out


# ------------------------------------------------------------------ span scores
def _iou(a, b):
    inter = min(a[1], b[1]) - max(a[0], b[0])
    if inter <= 0:
        return 0.0
    return inter / (max(a[1], b[1]) - min(a[0], b[0]))


def match_counts(gold: list[tuple], pred: list[tuple], mode: str) -> tuple[int, int, int]:
    """(tp, fp, fn) for one document and one key.  gold/pred: (start, end) lists.
    ``exact``: identical offsets.  ``overlap``: one-to-one greedy matching by IoU > 0."""
    if mode == "exact":
        g, p = set(gold), set(pred)
        tp = len(g & p)
        return tp, len(p) - tp, len(g) - tp
    pairs = sorted(((_iou(g, p), i, j) for i, g in enumerate(gold) for j, p in enumerate(pred) if _iou(g, p) > 0),
                   key=lambda t: (-t[0], t[1], t[2]))
    ug, up, tp = set(), set(), 0
    for _, i, j in pairs:
        if i not in ug and j not in up:
            ug.add(i)
            up.add(j)
            tp += 1
    return tp, len(pred) - tp, len(gold) - tp


def prf(tp: int, fp: int, fn: int) -> dict:
    p = tp / (tp + fp) if tp + fp else None
    r = tp / (tp + fn) if tp + fn else None
    f = 2 * p * r / (p + r) if p and r else (0.0 if (tp + fp and tp + fn) else None)
    return dict(tp=tp, fp=fp, fn=fn, precision=p, recall=r, f1=f)


def span_scores(golds: list[list[dict]], preds: list[list[dict]], keyfn, mode: str) -> dict:
    """Micro P/R/F1 per key.  golds/preds: per document, lists of fact dicts having byte_start,
    byte_end and whatever ``keyfn`` needs."""
    tot: dict = {}
    for g, p in zip(golds, preds):
        keys = {keyfn(f) for f in g} | {keyfn(f) for f in p}
        for k in keys:
            gs = [(f["byte_start"], f["byte_end"]) for f in g if keyfn(f) == k]
            ps = [(f["byte_start"], f["byte_end"]) for f in p if keyfn(f) == k]
            tp, fp, fn = match_counts(gs, ps, mode)
            a = tot.setdefault(k, [0, 0, 0])
            a[0] += tp
            a[1] += fp
            a[2] += fn
    return {k: prf(*v) for k, v in sorted(tot.items(), key=lambda kv: str(kv[0]))}


def key_variant(f: dict) -> str:
    c = C.class_of_fact(f)
    if c is None:
        return "?"
    p, v = C.CLASSES[c]
    return f"{p}={v}" if v else p


def key_predicate(f: dict) -> str:
    return f["predicate"]


def micro(scores: dict, keys=None) -> dict:
    tp = sum(v["tp"] for k, v in scores.items() if keys is None or k in keys)
    fp = sum(v["fp"] for k, v in scores.items() if keys is None or k in keys)
    fn = sum(v["fn"] for k, v in scores.items() if keys is None or k in keys)
    return prf(tp, fp, fn)


# ------------------------------------------------------------------ item answers
def norm_answer(a: str | None) -> str | None:
    """not_reported and dk both score 0 in the rulebook; they compare equal."""
    return "dk" if a == "not_reported" else a


def item_confusion(gold_answers: list[dict], pred_answers: list[dict]) -> dict:
    """Per item 1..10 and overall: correct / wrong / missed / spurious.
    missed: gold yes/no, predicted dk or not_reported.  spurious: gold dk, predicted yes/no.
    A gold of None (ambiguous in the real tier) is skipped."""
    per = {n: dict(correct=0, wrong=0, missed=0, spurious=0, dk_agree=0, skipped=0) for n in range(1, 11)}
    for g, p in zip(gold_answers, pred_answers):
        for n in range(1, 11):
            ga, pa = g.get(n), norm_answer(p.get(n))
            if ga is None:
                per[n]["skipped"] += 1
                continue
            ga = norm_answer(ga)
            row = per[n]
            if ga == pa:
                row["correct" if ga in ("yes", "no") else "dk_agree"] += 1
            elif ga in ("yes", "no") and pa == "dk":
                row["missed"] += 1
            elif ga == "dk" and pa in ("yes", "no"):
                row["spurious"] += 1
            else:
                row["wrong"] += 1
    tot = {k: sum(r[k] for r in per.values()) for k in per[1]}
    n_all = tot["correct"] + tot["wrong"] + tot["missed"] + tot["spurious"] + tot["dk_agree"]
    gold_rep = tot["correct"] + tot["wrong"] + tot["missed"]
    pred_rep = tot["correct"] + tot["wrong"] + tot["spurious"]
    tot.update(
        accuracy=(tot["correct"] + tot["dk_agree"]) / n_all if n_all else None,
        recall_on_reported=tot["correct"] / gold_rep if gold_rep else None,
        precision_of_reported=tot["correct"] / pred_rep if pred_rep else None)
    return dict(per_item=per, total=tot)


# ------------------------------------------------------------------ category scores
def category_outcome(rec: dict, gold: dict) -> str:
    """right | wrong | abstain for a record against the gold category.
    Gold abstention (no category) is its own bucket: answering there is wrong, abstaining is
    a correct_abstain."""
    cat = rec["decision"]["category"]
    if gold["category"] is None:
        return "false_answer" if cat is not None else "correct_abstain"
    if cat is None:
        return "abstain"
    return "right" if cat == gold["category"] else "wrong"


def category_tally(outcomes: list[str]) -> dict:
    n = len(outcomes)
    c = {k: outcomes.count(k) for k in ("right", "wrong", "abstain", "correct_abstain", "false_answer")}
    answerable = c["right"] + c["wrong"] + c["abstain"]
    answered = c["right"] + c["wrong"]
    c.update(n=n, gold_answerable=answerable,
             selective_accuracy=c["right"] / answered if answered else None,
             coverage_of_answerable=answered / answerable if answerable else None)
    return c


def risk_coverage(recs: list[dict], golds: list[dict], grid: list[float]) -> list[dict]:
    """Sweep the case-confidence threshold over records produced with min_conf=0.  A case is
    answered iff it has a category and confidence >= tau; risk = wrong answers / answered,
    where answering a gold-abstain case counts as wrong."""
    out = []
    for tau in grid:
        ans = wrong = 0
        for r, g in zip(recs, golds):
            cat = r["decision"]["category"]
            if cat is None or r["decision"]["confidence"] < tau:
                continue
            ans += 1
            wrong += cat != g["category"]
        out.append(dict(tau=tau, coverage=ans / len(recs), answered=ans, risk=wrong / ans if ans else None))
    return out


def explain_failure(rec: dict, gold: dict) -> str | None:
    """Which extraction failure explains a non-right outcome (None if right/correct_abstain)."""
    o = category_outcome(rec, gold)
    if o in ("right", "correct_abstain"):
        return None
    dec = rec["decision"]
    ans = {int(n): a for n, a in rec["rulebook"]["naranjo"]["answers"].items()}
    g = gold["answers"] or {}
    if o == "false_answer":
        return f"answered_but_gold_abstains:{gold['abstain']}"
    if o == "abstain":
        return f"abstained:{dec['abstain']}"
    diffs = [n for n in range(1, 11) if g.get(n) is not None and norm_answer(g[n]) != norm_answer(ans[n])]
    kinds = set()
    for n in diffs:
        ga, pa = norm_answer(g[n]), norm_answer(ans[n])
        kinds.add("wrong_value" if ga in ("yes", "no") and pa in ("yes", "no") else
                  "missed_item" if pa == "dk" else "spurious_item")
    return "wrong_category:" + "+".join(sorted(kinds)) if kinds else "wrong_category:unexplained"
