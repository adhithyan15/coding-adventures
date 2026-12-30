"""Fit byte n-gram evidence features and NN58 Neural VM affine heads on CPU."""

import json
import platform
import time
from argparse import ArgumentParser
from collections import Counter, defaultdict
from hashlib import sha256
from math import log
from pathlib import Path

from .curriculum import SEED as CURRICULUM_SEED
from .curriculum import generate_training
from .notes import DEFAULT_SIZES, generate
from .pool import Pool, feature_score, features, score
from .schema import EXPERT, GROUPS, VALUES, candidates
from .vm_head import VM_METADATA, fit_scalar


def encode(record):
    raw = record["input"].encode("utf-8")
    gold = {
        tuple(fact["span"]): f"{fact['field']}:{fact['value']}"
        for fact in record["facts"]
    }
    rows = [(raw[i:j], gold.get((i, j))) for i, j in candidates(raw)]
    return rows, len(gold) - sum(label is not None for _, label in rows)


def threshold(scores, gold, *, beta=1):
    """Maximize F-beta at complete score groups, favoring the higher tie."""
    if not scores:
        raise ValueError("No DEV scores")
    ranked = sorted(
        zip(scores, gold, strict=True), key=lambda pair: pair[0], reverse=True
    )
    total = sum(gold)
    positives = 0
    best_f = -1.0
    for calls, (value, relevant) in enumerate(ranked, 1):
        positives += int(relevant)
        if calls < len(ranked) and value == ranked[calls][0]:
            continue
        f = (1 + beta**2) * positives / (beta**2 * total + calls)
        if f > best_f:
            best_f, cutoff = f, value
    return float(cutoff)


def fit(rows, counts, positive, seed):
    distributions = (Counter(), Counter())
    totals = [0, 0]
    for (raw, label), count in counts.items():
        flag = int(positive(label))
        totals[flag] += count
        for gram in features(raw):
            distributions[flag][gram] += count
    absent, present = distributions
    weight = {
        gram: log(
            ((present[gram] + 1) / (totals[1] + 2))
            / ((absent[gram] + 1) / (totals[0] + 2))
        )
        for gram in absent.keys() | present.keys()
    }
    scores = {raw: feature_score(weight, features(raw)) for raw, _ in counts}
    x = [scores[raw] for raw, _ in rows]
    gold = [int(positive(label)) for _, label in rows]
    coefficient, bias, steps = fit_scalar(x, gold, seed=seed)
    return {"ngrams": weight, "weight": coefficient, "bias": bias, "vm_steps": steps}


def write_json(path, data):
    path.write_text(
        json.dumps(data, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8"
    )


def measure(records, pool, *, always_all):
    required, routed, positives, matched = Counter(), Counter(), Counter(), Counter()
    exact = calls = route_exact = false_facts = 0
    by_family = defaultdict(Counter)
    for record in records:
        found = pool.read(record["input"], always_all=always_all)
        gold = record["facts"]
        expected = {EXPERT[f["field"]] for f in gold}
        required.update(expected)
        routed.update(expected.intersection(found["routes"]))
        calls += len(found["routes"])
        route_exact += expected == set(found["routes"])
        exact += gold == found["facts"]
        positives.update(EXPERT[f["field"]] for f in gold)
        matched.update(EXPERT[f["field"]] for f in found["facts"] if f in gold)
        false_facts += sum(f not in gold for f in found["facts"])
        by_family[record["family"]].update(rows=1, exact=int(gold == found["facts"]))
    return {
        "notes": len(records),
        "expert_calls": calls,
        "route_sets_exact": route_exact,
        "fact_sets_exact": exact,
        "false_facts": false_facts,
        "routing_recall": {e: [routed[e], required[e]] for e in GROUPS},
        "exact_positive_facts": {e: [matched[e], positives[e]] for e in GROUPS},
        "by_family": by_family,
    }


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    for split, size in DEFAULT_SIZES.items():
        parser.add_argument(f"--{split}", type=int, default=size)
    parser.add_argument("--output", type=Path, default=Path("run"))
    parser.add_argument(
        "--extra-train", type=int, default=0, help="Add DEV-gap curriculum records"
    )
    parser.add_argument(
        "--skip-test", action="store_true", help="Fit and export without TEST scoring"
    )
    args = parser.parse_args(argv)
    if min(args.train, args.dev, args.test) < 12:
        parser.error("each split needs at least 12 notes")
    if args.extra_train < 0:
        parser.error("--extra-train must be non-negative")
    started = time.perf_counter()
    args.output.mkdir(parents=True, exist_ok=True)
    splits, descriptions = {}, {}
    for split in DEFAULT_SIZES:
        records = list(generate(split, getattr(args, split)))
        if split == "train" and args.extra_train:
            records.extend(generate_training(args.extra_train))
        content = "".join(
            json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n"
            for row in records
        )
        raw = content.encode()
        (args.output / f"{split}.jsonl").write_bytes(raw)
        descriptions[split] = {
            "notes": len(records),
            "unique_inputs": len({r["input"] for r in records}),
            "sha256": sha256(raw).hexdigest(),
        }
        splits[split] = records
    outlines = {}
    for split in ("train", "dev"):
        outlines[split] = []
        for record in splits[split]:
            rows, missing = encode(record)
            if missing:
                raise ValueError(
                    f"{record['id']}: {missing} gold finding spans lack a candidate"
                )
            outlines[split].append(rows)
    rows = [row for clauses in outlines["train"] for row in clauses]
    counts = Counter(rows)
    dev = outlines["dev"]
    dev_rows = [row for clauses in dev for row in clauses]
    router = {}
    for index, expert in enumerate(GROUPS):

        def relevant(label, expert=expert):
            return label is not None and EXPERT[label.split(":")[0]] == expert

        head = fit(rows, counts, relevant, 8401 + index)
        maxima = [
            max(score(head, features(raw)) for raw, _ in clauses) for clauses in dev
        ]
        relevant_notes = [
            any(relevant(label) for _, label in clauses) for clauses in dev
        ]
        head["threshold"] = threshold(maxima, relevant_notes, beta=2)
        router[expert] = head
        print("trained router head", expert, "VM steps", head["vm_steps"], flush=True)
    write_json(args.output / "router.json", router)
    steps = sum(head["vm_steps"] for head in router.values())
    seed = 8500
    for expert, fields in GROUPS.items():
        heads = {}
        for field in fields:
            for value in VALUES[field]:
                label = f"{field}:{value}"
                head = fit(
                    rows, counts, lambda other, label=label: other == label, seed
                )
                seed += 1
                steps += head["vm_steps"]
                dev_scores = [score(head, features(raw)) for raw, _ in dev_rows]
                gold = [other == label for _, other in dev_rows]
                head["threshold"] = threshold(dev_scores, gold)
                heads[label] = head
        write_json(args.output / f"{expert}.json", heads)
        print("trained independent expert", expert, flush=True)
    metrics = {
        "splits": descriptions,
        "vm": VM_METADATA,
        "vm_optimizer_steps": steps,
        "platform": {
            "system": platform.system(),
            "architecture": platform.machine(),
            "python": platform.python_version(),
            "threshold_backend": "stdlib",
        },
    }
    if args.extra_train:
        metrics["curriculum"] = {
            "seed": CURRICULUM_SEED,
            "base_train": args.train,
            "added_train": args.extra_train,
        }
    if not args.skip_test:
        metrics["test"] = {
            policy: measure(
                splits["test"], Pool(args.output, limit=4), always_all=all_experts
            )
            for policy, all_experts in (("learned", False), ("always_all", True))
        }
        metrics["test_uncandidate_gold_spans"] = sum(
            encode(record)[1] for record in splits["test"]
        )
    write_json(args.output / "metrics.json", metrics)
    print(json.dumps(metrics, indent=2, sort_keys=True))
    print(
        f"Generated, trained and evaluated on CPU in {time.perf_counter() - started:.1f} seconds."
    )


if __name__ == "__main__":
    main()
