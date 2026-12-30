"""DEV-calibrated, single-finding-per-span reader overlay for the ER pool."""

from __future__ import annotations

from bisect import bisect_left
from collections import defaultdict
from math import ceil

from .pool import features, score
from .schema import GROUPS, candidates


def isotonic_table(observations, bins=48):
    """Fit a compact monotone empirical P(label | raw score) table using PAV."""
    ordered = sorted((float(s), int(y)) for s, y in observations)
    if not ordered:
        return {"upper": [0.0], "prob": [0.0]}
    equal = []
    for score_value, label in ordered:
        if not equal or equal[-1][0] != score_value:
            equal.append([score_value, label, 1])
        else:
            equal[-1][1] += label
            equal[-1][2] += 1
    target = max(1, ceil(len(ordered) / bins))
    chunks, pending = [], [None, 0, 0]
    for score_value, positives, count in equal:
        pending = [score_value, pending[1] + positives, pending[2] + count]
        if pending[2] >= target:
            chunks.append(pending)
            pending = [None, 0, 0]
    if pending[2]:
        chunks.append(pending)
    blocks = []
    for upper, positives, count in chunks:
        blocks.append([upper, positives, count])
        while (
            len(blocks) > 1
            and blocks[-2][1] / blocks[-2][2] > blocks[-1][1] / blocks[-1][2]
        ):
            right = blocks.pop()
            left = blocks.pop()
            blocks.append([right[0], left[1] + right[1], left[2] + right[2]])
    return {"upper": [b[0] for b in blocks], "prob": [b[1] / b[2] for b in blocks]}


def calibrated(table, raw_score):
    i = bisect_left(table["upper"], float(raw_score))
    return table["prob"][min(i, len(table["prob"]) - 1)]


def routed_experts(text, router):
    raw = text.encode("utf-8")
    spans = [(span, features(raw[span[0] : span[1]])) for span in candidates(raw)]
    scores = {
        expert: max((score(head, grams) for _, grams in spans), default=None)
        for expert, head in router.items()
    }
    return [
        expert
        for expert in GROUPS
        if spans
        and scores.get(expert) is not None
        and scores[expert] >= router[expert]["threshold"]
    ], scores


def score_records(records, router, models):
    """Build per-span raw scores and exact-span gold labels from DEV records."""
    rows, observations = [], defaultdict(list)
    for record in records:
        raw = record["input"].encode("utf-8")
        routed, route_scores = routed_experts(record["input"], router)
        gold = {
            tuple(f["span"]): f["field"] + ":" + f["value"] for f in record["facts"]
        }
        for span in candidates(raw):
            grams = features(raw[span[0] : span[1]])
            values = {}
            for expert in routed:
                for label, head in models[expert].items():
                    raw_score = score(head, grams)
                    values[label] = raw_score
                    observations[label].append(
                        (raw_score, int(gold.get(tuple(span)) == label))
                    )
            rows.append(
                {
                    "id": record["id"],
                    "span": list(span),
                    "gold": gold.get(tuple(span)),
                    "scores": values,
                    "routes": routed,
                    "route_scores": route_scores,
                }
            )
    return rows, observations


def predict_row(row, tables, confidence_threshold, margin_threshold):
    ranked = sorted(
        (
            (calibrated(tables[label], raw), label)
            for label, raw in row["scores"].items()
        ),
        reverse=True,
    )
    if not ranked:
        return None
    top_p, top_label = ranked[0]
    runner_up = ranked[1][0] if len(ranked) > 1 else 0.0
    if top_p < confidence_threshold or top_p - runner_up < margin_threshold:
        return None
    field, value = top_label.split(":", 1)
    return {
        "field": field,
        "value": value,
        "span": row["span"],
        "confidence": top_p,
        "margin": top_p - runner_up,
    }


def read_selective(pool, text, always_all=False):
    """Run calibrated heads from routed experts; emit no more than one fact/span."""
    raw = text.encode("utf-8")
    spans = [(span, features(raw[span[0] : span[1]])) for span in candidates(raw)]
    router_scores = {
        expert: max(
            (score(pool.router[expert], grams) for _, grams in spans), default=None
        )
        for expert in GROUPS
    }
    routes = (
        list(GROUPS)
        if always_all and spans
        else [
            expert
            for expert in GROUPS
            if spans
            and router_scores.get(expert) is not None
            and router_scores[expert] >= pool.router[expert]["threshold"]
        ]
    )
    events = []
    tables = pool.selective["calibration"]
    confidence_threshold = pool.selective["confidence_threshold"]
    margin_threshold = pool.selective["margin_threshold"]
    # Keep only scalar scores between pages: with a one-page limit, no previous
    # specialist dictionary remains referenced while the next page is loaded.
    per_span = [{} for _ in spans]
    assertion_rows = []
    use_mlp = "assertion_threshold" in pool.selective and "symptom" in routes

    def score_expert(expert):
        page = pool.page(expert, events)
        if expert == "symptom" and use_mlp:
            from .assertion_mlp import score_proposals

            # Only scalar summaries escape this function. Even a cached closure
            # over the page would keep the MLP alive past a one-slot eviction.
            weights = page["_assertion_mlp"]
            for span, _ in spans:
                assertion_rows.append(score_proposals(weights, raw, span))
        for i, (_, grams) in enumerate(spans):
            per_span[i].update(
                {
                    label: score(head, grams)
                    for label, head in page.items()
                    if not label.startswith("_")
                }
            )

    for expert in routes:
        score_expert(expert)
    facts, diagnostics = [], []
    for i, (span, _) in enumerate(spans):
        row = {"span": list(span), "scores": per_span[i]}
        selected = predict_row(row, tables, confidence_threshold, margin_threshold)
        decisions = [selected] if selected is not None else []
        if use_mlp:
            from .assertion_mlp import adjust as adjust_mlp

            decisions = adjust_mlp(
                assertion_rows[i], selected, pool.selective["assertion_threshold"]
            )
        elif pool.selective.get("assertion_guard") == 1 and "symptom" in routes:
            from .assertion import adjust

            decisions = adjust(raw, span, selected)
        for selected in decisions:
            facts.append(
                {
                    "field": selected["field"],
                    "value": selected["value"],
                    "span": selected["span"],
                }
            )
            if selected.get("method") == "assertion_mlp":
                diagnostics.append(
                    {
                        "span": selected["span"],
                        "method": selected["method"],
                        "score": selected["score"],
                    }
                )
                continue
            if selected.get("method") == "symbolic_assertion":
                diagnostics.append(
                    {"span": selected["span"], "method": selected["method"]}
                )
                continue
            diagnostics.append(
                {
                    "span": selected["span"],
                    "confidence": selected["confidence"],
                    "margin": selected["margin"],
                }
            )
    facts.sort(key=lambda f: (f["field"], f["span"]))
    diagnostics.sort(key=lambda f: f["span"])
    return {
        "input": text,
        "routes": routes,
        "router_scores": router_scores,
        "cache_events": events,
        "facts": facts,
        "selective_scores": diagnostics,
    }


def fact_metrics(predictions, gold_by_id, candidate_count):
    pred = {
        (record_id, f["field"], f["value"], tuple(f["span"]))
        for record_id, facts in predictions.items()
        for f in facts
    }
    gold = {
        (record_id, f["field"], f["value"], tuple(f["span"]))
        for record_id, facts in gold_by_id.items()
        for f in facts
    }
    tp = len(pred & gold)
    fp = len(pred - gold)
    fn = len(gold - pred)
    total = candidate_count * (sum(len(fields) for fields in GROUPS.values()) * 3)
    tn = max(0, total - tp - fp - fn)
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": tp / max(tp + fp, 1),
        "recall": tp / max(tp + fn, 1),
        "f1": 2 * tp / max(2 * tp + fp + fn, 1),
        "specificity": tn / max(tn + fp, 1),
        "exact_span_f": len(pred & gold),
        "predictions": len(pred),
        "gold": len(gold),
    }


def select_policy(
    rows, tables, gold_by_id, baseline_metrics, candidate_count, recall_fraction=0.90
):
    """Maximize micro specificity while preserving a fraction of baseline TP."""
    target_tp = ceil(baseline_metrics["tp"] * recall_fraction)
    confs = [i / 20 for i in range(21)]
    margins = [i / 20 for i in range(21)]
    ranked_rows = []
    for row in rows:
        ranked = sorted(
            (
                (calibrated(tables[label], raw), label)
                for label, raw in row["scores"].items()
            ),
            reverse=True,
        )
        if ranked:
            top_p, top_label = ranked[0]
            runner_up = ranked[1][0] if len(ranked) > 1 else 0.0
            field, value = top_label.split(":", 1)
            ranked_rows.append(
                (row["id"], row["span"], field, value, top_p, top_p - runner_up)
            )
        else:
            ranked_rows.append((row["id"], row["span"], None, None, 0.0, 0.0))
    trials, best = [], None
    for confidence in confs:
        for margin in margins:
            predictions = defaultdict(list)
            for record_id, span, field, value, probability, gap in ranked_rows:
                if field is not None and probability >= confidence and gap >= margin:
                    predictions[record_id].append(
                        {
                            "field": field,
                            "value": value,
                            "span": span,
                            "confidence": probability,
                            "margin": gap,
                        }
                    )
            metrics = fact_metrics(predictions, gold_by_id, candidate_count)
            trial = {
                "confidence_threshold": confidence,
                "margin_threshold": margin,
                **metrics,
            }
            trials.append(trial)
            if metrics["tp"] < target_tp:
                continue
            rank = (
                metrics["specificity"],
                metrics["precision"],
                metrics["tp"],
                confidence,
                margin,
            )
            if best is None or rank > best[0]:
                best = (rank, trial)
    if best is None:
        raise RuntimeError(f"no selective policy preserves recall floor {target_tp} TP")
    return best[1], trials, target_tp
