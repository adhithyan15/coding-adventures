"""DEV-only comparison of fixed and refitted readers under one frozen router."""

import argparse
import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

from .adj import summarize
from .contrast import TARGETS
from .evaluate_adj import cited_facts, interpret
from .pool import Pool
from .refine import _records


def compare(base, candidate, dev, cli):
    if (base / "router.json").read_bytes() != (candidate / "router.json").read_bytes():
        raise ValueError("Router must be frozen")
    records = list(_records(dev))
    if not records or not all(row["id"].startswith("dev-") for row in records):
        raise ValueError("Expected DEV records only")
    cache = {}

    def labels(raw, facts):
        key = tuple(sorted({(f["field"], f["value"]) for f in facts}))
        if key not in cache:
            cache[key] = summarize(interpret(program, cli, raw, facts))
        return cache[key]

    def measure(model):
        pool = Pool(model, limit=4)
        counts = Counter()
        matches = Counter()
        for record in records:
            raw = record["input"].encode()
            gold = record["facts"]
            output = pool.read(record["input"])
            facts = output["facts"]
            actual = cited_facts(raw, facts)
            expected = cited_facts(raw, gold)
            wanted = labels(raw, gold)
            returned = labels(raw, facts)
            counts.update(
                tp=len(actual & expected),
                fp=len(actual - expected),
                fn=len(expected - actual),
                exact_findings=int(actual == expected),
                expert_calls=len(output["routes"]),
                all_queries_exact=int(wanted == returned),
                hypothesis_exact=int(wanted["hypothesis"] == returned["hypothesis"]),
                extra_hypothesis_notes=int(
                    bool(set(returned["hypothesis"]) - set(wanted["hypothesis"]))
                ),
            )
            matches.update(
                f"{field}:{value}" for field, value, _, _ in actual & expected
            )
        return {
            **counts,
            "precision": counts["tp"] / max(1, counts["tp"] + counts["fp"]),
            "recall": counts["tp"] / max(1, counts["tp"] + counts["fn"]),
            "f1": 2
            * counts["tp"]
            / max(1, 2 * counts["tp"] + counts["fp"] + counts["fn"]),
            "target_hits": {target: matches[target] for target in TARGETS},
        }

    with TemporaryDirectory() as tmp:
        program = Path(tmp) / "case.adj"
        prior = measure(base)
        new = measure(candidate)
    gates = {
        "precision_at_least_98pct": new["precision"] >= 0.98,
        "at_most_50_extra_false_findings": new["fp"] <= prior["fp"] + 50,
        "at_least_300_more_true_findings": new["tp"] >= prior["tp"] + 300,
        "no_target_decline": all(
            new["target_hits"][t] >= prior["target_hits"][t] for t in TARGETS
        ),
        "hypothesis_non_decrease": new["hypothesis_exact"] >= prior["hypothesis_exact"],
        "all_queries_non_decrease": new["all_queries_exact"]
        >= prior["all_queries_exact"],
    }
    return {
        "dev_sha256": sha256(dev.read_bytes()).hexdigest(),
        "notes": len(records),
        "baseline": prior,
        "candidate": new,
        "unique_adj_calls": len(cache),
        "gates": gates,
        "passed": all(gates.values()),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "candidate", "dev", "cli"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(compare(**vars(parser.parse_args())), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
