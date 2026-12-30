"""Measure native ADJ label agreement on synthetic TEST, plus uncached demo proofs."""

import json
from argparse import ArgumentParser
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

from .adj import QUERIES, ROOT, compile_case, summarize
from .native import replay
from .notes import fixtures
from .pool import Pool
from .schema import EXPERT, GROUPS

POLICIES = {"learned": False, "always_all": True}


def cited_facts(raw, facts):
    result = set()
    for fact in facts:
        i, j = fact["span"]
        if not 0 <= i < j <= len(raw) or not raw[i:j].decode("utf-8").strip():
            raise ValueError(f"Invalid UTF-8 evidence span {i}:{j}")
        result.add((fact["field"], fact["value"], i, j))
    return result


def interpret(path, cli, raw, facts):
    program, _ = compile_case([("intake.txt", raw, facts)])
    path.write_text(program, encoding="utf-8")
    return replay(path, cli)


def check_demo(path, cli, pool):
    """Check proof references against actual source offsets without the TEST cache."""
    checks = []
    for note in fixtures():
        raw = note["input"].encode("utf-8")
        gold = cited_facts(raw, note["facts"])
        for policy in ("gold", *POLICIES):
            facts = (
                note["facts"]
                if policy == "gold"
                else pool.read(note["input"], always_all=POLICIES[policy])["facts"]
            )
            evidence = cited_facts(raw, facts)
            native = interpret(path, cli, raw, facts)
            expected = {}
            for index, fact in enumerate(facts):
                i, j = fact["span"]
                field, value = fact["field"], fact["value"]
                expected[(f"intake.txt#f{index}", f"{field}={i}:{j}", "inferred")] = (
                    f"finding({field}, {value})",
                    (field, value, i, j) in gold,
                )

            def key(item):
                return (item["source"], item["locator"], item["trust"])

            citations = unmatched = 0
            for query in native["recall"]:
                for answer in query["answers"]:
                    refs = {key(c) for c in answer["citations"]}
                    steps = [s for s in answer["steps"] if s["kind"] == "fact"]
                    if not refs or refs != {key(s) for s in steps}:
                        raise ValueError(
                            "Proof citations disagree with positive fact steps"
                        )
                    for step in steps:
                        if expected[key(step)][0] != step["goal"]:
                            raise ValueError(
                                "Proof citation points to the wrong finding"
                            )
                    citations += len(refs)
                    unmatched += sum(not expected[ref][1] for ref in refs)
            checks.append(
                {
                    "id": note["id"],
                    "policy": policy,
                    "labels": summarize(native),
                    "citations_checked": citations,
                    "citations_outside_gold": unmatched,
                    "findings_outside_gold": len(evidence - gold),
                }
            )
    return checks


def rates(counts):
    tp, fp, fn = (counts[k] for k in ("tp", "fp", "fn"))
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": tp / (tp + fp) if tp + fp else None,
        "recall": tp / (tp + fn) if tp + fn else None,
    }


def evaluate(model_dir, cli, path, *, data_path=None, expected_sha256=None):
    data = (
        data_path if data_path is not None else model_dir / "test.jsonl"
    ).read_bytes()
    digest = sha256(data).hexdigest()
    if expected_sha256 is not None and digest != expected_sha256:
        raise ValueError("evaluation input does not match its frozen SHA-256")
    records = [json.loads(line) for line in data.splitlines()]
    if not records or len({r["id"] for r in records}) != len(records):
        raise ValueError("Expected nonempty TEST with unique record IDs")
    pool = Pool(model_dir, limit=len(GROUPS))
    cache = {}

    def labels(raw, facts):
        # Only label sets are invariant to order, repetition and proof locators.
        # Each miss executes a genuine case with the first note's actual spans.
        key = tuple(sorted({(f["field"], f["value"]) for f in facts}))
        if key not in cache:
            cache[key] = summarize(interpret(path, cli, raw, facts))
        return cache[key]

    results = {}
    for policy, always_all in POLICIES.items():
        totals, exact = Counter(), Counter()
        hypotheses = defaultdict(Counter)
        families = defaultdict(Counter)
        finding_labels = defaultdict(Counter)
        required_routes, covered_routes = Counter(), Counter()
        for record in records:
            raw = record["input"].encode("utf-8")
            read = pool.read(record["input"], always_all=always_all)
            facts = read["facts"]
            expected_routes = {EXPERT[fact["field"]] for fact in record["facts"]}
            required_routes.update(expected_routes)
            covered_routes.update(expected_routes.intersection(read["routes"]))
            totals["expert_calls"] += len(read["routes"])
            reference, found = (
                cited_facts(raw, record["facts"]),
                cited_facts(raw, facts),
            )
            for evidence, outcome in (
                (found & reference, "tp"),
                (found - reference, "fp"),
                (reference - found, "fn"),
            ):
                for field, value, _, _ in evidence:
                    finding_labels[f"{field}:{value}"][outcome] += 1
            gold, predicted = labels(raw, record["facts"]), labels(raw, facts)
            totals.update(
                all_queries_exact=int(predicted == gold),
                findings_exact=int(found == reference),
                findings_and_queries_exact=int(
                    found == reference and predicted == gold
                ),
                findings_outside_gold=len(found - reference),
                missed_findings=len(reference - found),
                notes_with_findings_outside_gold=int(bool(found - reference)),
            )
            for category in QUERIES:
                exact[category] += predicted[category] == gold[category]
            wanted, got = set(gold["hypothesis"]), set(predicted["hypothesis"])
            families[record["family"]].update(
                notes=1,
                exact_findings=int(found == reference),
                exact_queries=int(predicted == gold),
                extra_findings=len(found - reference),
                missed_findings=len(reference - found),
            )
            totals["notes_with_extra_hypotheses"] += bool(got - wanted)
            totals["notes_with_missed_hypotheses"] += bool(wanted - got)
            for label in wanted | got:
                outcome = (
                    "fp" if label not in wanted else "fn" if label not in got else "tp"
                )
                hypotheses[label][outcome] += 1
        results[policy] = {
            **totals,
            "query_sets_exact": dict(exact),
            "by_family": dict(families),
            "routing_recall": {
                expert: [covered_routes[expert], required_routes[expert]]
                for expert in GROUPS
            },
            "by_finding_label": {
                label: rates(counts) for label, counts in finding_labels.items()
            },
            "hypotheses": {k: rates(v) for k, v in hypotheses.items()},
        }
    checks = check_demo(path, cli, pool)
    return {
        "scope": "Synthetic agreement with the same ADJ rules fed gold findings. No clinical validation.",
        "notes": len(records),
        "test_sha256": digest,
        "interpreter_sha256": sha256(cli.read_bytes()).hexdigest(),
        "rules_sha256": {
            name: sha256((ROOT / "rules" / name).read_bytes()).hexdigest()
            for name in ("er.adj", "queries.adj")
        },
        "test_cache": {
            "key": "Sorted unique (field,value) pairs shared across gold and both policies. "
            "Only TEST label sets omit order, repetition and spans. Finding comparisons "
            "include UTF-8 byte spans. Proofs are never reused.",
            "unique_interpreter_calls": len(cache),
        },
        "policies": results,
        "demo_uncached_interpreter_calls": len(checks),
        "demo_proof_checks": checks,
    }


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--adj-cli", required=True, type=Path)
    parser.add_argument("--model-dir", type=Path, default=Path("run"))
    parser.add_argument("--output", type=Path, help="Write JSON here instead of stdout")
    parser.add_argument("--data", type=Path, help="Alternate frozen corpus JSONL")
    parser.add_argument(
        "--expected-sha256", help="Verify input bytes before evaluating"
    )
    args = parser.parse_args(argv)
    with TemporaryDirectory() as directory:
        report = evaluate(
            args.model_dir,
            args.adj_cli,
            Path(directory) / "case.adj",
            data_path=args.data,
            expected_sha256=args.expected_sha256,
        )
    text = json.dumps(report, indent=2, sort_keys=True, allow_nan=False)
    if args.output:
        args.output.write_text(text + "\n", encoding="utf-8")
    else:
        print(text)


if __name__ == "__main__":
    main()
