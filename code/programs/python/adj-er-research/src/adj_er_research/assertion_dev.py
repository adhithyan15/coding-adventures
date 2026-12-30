"""Evaluate the frozen symbolic guard on ordinary DEV and a separate stress DEV."""

from __future__ import annotations

import argparse
import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

from .adj import summarize
from .assertion import proposals
from .contrast import TARGETS
from .evaluate_adj import cited_facts, interpret
from .pool import Pool
from .schema import EXPERT, candidates


def _summary(counts):
    tp, fp, fn = (counts[name] for name in ("tp", "fp", "fn"))
    return {
        **dict(counts),
        "precision": tp / max(1, tp + fp),
        "recall": tp / max(1, tp + fn),
        "f1": 2 * tp / max(1, 2 * tp + fp + fn),
    }


def measure(records, model, labels):
    pool = Pool(model, limit=4)
    guard = (
        pool.selective.get("assertion_guard") == 1
        or "assertion_threshold" in pool.selective
    )
    counts = Counter()
    details = {
        label: Counter(tp=0, fp=0, fn=0, segment=0, route=0, reader=0)
        for label in TARGETS
    }
    for record in records:
        raw = record["input"].encode()
        read = pool.read(record["input"])
        gold = cited_facts(raw, record["facts"])
        found = cited_facts(raw, read["facts"])
        refs = labels(raw, record["facts"])
        predictions = labels(raw, read["facts"])
        spans = set(candidates(raw))
        possible = (
            spans | {alt for span in spans for alt in proposals(raw, span)}
            if guard
            else spans
        )
        counts.update(
            tp=len(gold & found),
            fp=len(found - gold),
            fn=len(gold - found),
            exact_findings=int(found == gold),
            hypothesis_exact=int(predictions["hypothesis"] == refs["hypothesis"]),
            all_queries_exact=int(predictions == refs),
            expert_calls=len(read["routes"]),
            extra_hypothesis_notes=int(
                bool(set(predictions["hypothesis"]) - set(refs["hypothesis"]))
            ),
            learned=sum(
                d.get("method") == "assertion_mlp" for d in read["selective_scores"]
            ),
            symbolic=sum(
                d.get("method") == "symbolic_assertion"
                for d in read["selective_scores"]
            ),
        )
        for fact in gold | found:
            field, value, i, j = fact
            label = field + ":" + value
            if label not in details:
                continue
            tally = details[label]
            if fact not in gold:
                tally["fp"] += 1
            elif fact in found:
                tally["tp"] += 1
            else:
                tally["fn"] += 1
                reason = (
                    "segment"
                    if (i, j) not in possible
                    else "route"
                    if EXPERT[field] not in read["routes"]
                    else "reader"
                )
                tally[reason] += 1
    combined = Counter()
    for d in details.values():
        combined.update(d)
    return {**_summary(counts), "target": _summary(combined), "by_target": details}


def compare(base, model, dev, stress, cli):
    if not all(
        (model / f).read_bytes() == (base / f).read_bytes()
        for f in (
            "router.json",
            "measurement.json",
            "timeline.json",
            "neuro.json",
        )
    ):
        raise ValueError("R1 weights must stay fixed")
    # R3 adds only a reserved MLP payload to the symptom page.
    symptom = json.loads((model / "symptom.json").read_bytes())
    symptom.pop("_assertion_mlp", None)
    if symptom != json.loads((base / "symptom.json").read_bytes()):
        raise ValueError("R1 symptom heads must stay fixed")
    del symptom
    base_policy = json.loads((base / "selective.json").read_bytes())
    candidate_policy = json.loads((model / "selective.json").read_bytes())
    enabled = candidate_policy.pop("assertion_guard", None)
    threshold = candidate_policy.pop("assertion_threshold", None)
    symbolic = enabled == 1 and threshold is None
    learned = (
        enabled is None and type(threshold) in (float, int) and 0 <= threshold <= 1
    )
    if base_policy != candidate_policy or not (symbolic or learned):
        raise ValueError("Only the assertion option may change in the DEV comparison")
    results = {}
    cache = {}

    def labels(raw, facts):
        key = tuple(sorted({(f["field"], f["value"]) for f in facts}))
        if key not in cache:
            cache[key] = summarize(interpret(path, cli, raw, facts))
        return cache[key]

    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "case.adj"
        for split, source in (("dev", dev), ("stress", stress)):
            rows = [json.loads(line) for line in source.read_bytes().splitlines()]
            if not rows or not all(r["id"].startswith("dev-") for r in rows):
                raise ValueError("Only DEV allowed")
            results[split] = {
                "sha256": sha256(source.read_bytes()).hexdigest(),
                "notes": len(rows),
            }
            for name, root in (("base", base), ("guard", model)):
                results[split][name] = measure(rows, root, labels)
    old, new = results["dev"]["base"], results["dev"]["guard"]
    a, b = results["stress"]["base"]["target"], results["stress"]["guard"]["target"]
    gates = {
        "precision": new["precision"] >= old["precision"] - 0.002,
        "exact_adj": new["all_queries_exact"] >= old["all_queries_exact"],
        "exact_hypotheses": new["hypothesis_exact"] >= old["hypothesis_exact"],
        "stress_f1": b["f1"] > a["f1"],
        "stress_fp": b["fp"] <= a["fp"],
    }
    return {
        **results,
        "unique_native_calls": len(cache),
        "gates": gates,
        "passed": all(gates.values()),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "model", "dev", "stress", "cli"):
        parser.add_argument("--" + name, required=True, type=Path)
    print(json.dumps(compare(**vars(parser.parse_args())), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
