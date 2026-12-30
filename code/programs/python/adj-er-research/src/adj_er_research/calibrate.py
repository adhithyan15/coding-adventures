"""Calibrate the selective ER reader on frozen DEV records only."""

from __future__ import annotations

import argparse
import json
import shutil
from collections import defaultdict
from pathlib import Path

from .pool import load
from .schema import GROUPS
from .selective import (
    fact_metrics,
    isotonic_table,
    predict_row,
    score_records,
    select_policy,
)


def _records(path):
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            if line.strip():
                yield json.loads(line)


def _write_json(path, value):
    path.write_text(
        json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--model-root",
        type=Path,
        required=True,
        help="frozen NN58 run directory containing router and four experts",
    )
    parser.add_argument("--dev", type=Path, required=True, help="frozen DEV JSONL")
    parser.add_argument(
        "--output-dir",
        type=Path,
        required=True,
        help="staging directory for model, calibration and DEV report",
    )
    parser.add_argument(
        "--test-to-copy",
        type=Path,
        help="optional frozen TEST JSONL; copied after policy selection, never scored",
    )
    parser.add_argument(
        "--recall-floor",
        type=float,
        default=0.90,
        help="minimum fraction of baseline DEV true positives to retain",
    )
    args = parser.parse_args(argv)
    if not 0.0 <= args.recall_floor <= 1.0:
        parser.error("--recall-floor must be between zero and one")

    model_root = args.model_root.resolve()
    output_dir = args.output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    model_dir = output_dir / "model"
    model_dir.mkdir(exist_ok=True)
    # Copy frozen source pages byte-for-byte, then put the candidate overlay beside them.
    for name in ("router.json", *(f"{group}.json" for group in GROUPS)):
        shutil.copyfile(model_root / name, model_dir / name)

    dev_records = list(_records(args.dev))
    models = {group: load(model_root / f"{group}.json") for group in GROUPS}
    router = load(model_root / "router.json")
    rows, observations = score_records(dev_records, router, models)
    baseline_by_id = {}
    gold_by_id = {}
    for record in dev_records:
        baseline_by_id[record["id"]] = []
        gold_by_id[record["id"]] = record["facts"]
    # Reproduce the frozen Pool's per-expert thresholding directly from the
    # same raw scores, avoiding repeated disk page churn across 4,000 notes.
    for row in rows:
        for expert in row["routes"]:
            heads = models[expert]
            margin, label = max(
                (row["scores"][label] - head["threshold"], label)
                for label, head in heads.items()
            )
            if margin >= 0:
                field, value = label.split(":", 1)
                baseline_by_id[row["id"]].append(
                    {"field": field, "value": value, "span": row["span"]}
                )
    candidate_count = len(rows)
    baseline_metrics = fact_metrics(baseline_by_id, gold_by_id, candidate_count)
    tables = {label: isotonic_table(values) for label, values in observations.items()}
    # Include empty/rare labels with a neutral empirical table so runtime is total.
    for heads in models.values():
        for label in heads:
            tables.setdefault(label, {"upper": [0.0], "prob": [0.0]})
    selected, trials, target_tp = select_policy(
        rows, tables, gold_by_id, baseline_metrics, candidate_count, args.recall_floor
    )

    candidate_by_id = defaultdict(list)
    for row in rows:
        fact = predict_row(
            row, tables, selected["confidence_threshold"], selected["margin_threshold"]
        )
        if fact is not None:
            candidate_by_id[row["id"]].append(fact)
    candidate_metrics = fact_metrics(candidate_by_id, gold_by_id, candidate_count)
    overlay = {
        "version": 1,
        "calibration": tables,
        "confidence_threshold": selected["confidence_threshold"],
        "margin_threshold": selected["margin_threshold"],
        "recall_floor_fraction": args.recall_floor,
        "baseline_tp_target": target_tp,
    }
    _write_json(model_dir / "selective.json", overlay)
    _write_json(output_dir / "trials.json", {"selection": selected, "trials": trials})
    report = {
        "dev_records": len(dev_records),
        "candidate_spans": candidate_count,
        "label_calibrators": len(tables),
        "baseline": baseline_metrics,
        "candidate": candidate_metrics,
        "selected_policy": selected,
        "baseline_tp_target": target_tp,
        "test_used_for_selection": False,
    }
    _write_json(output_dir / "report.json", report)
    with (output_dir / "dev_cases.jsonl").open("w", encoding="utf-8") as stream:
        for record in dev_records:
            stream.write(
                json.dumps(
                    {
                        "id": record["id"],
                        "gold": record["facts"],
                        "baseline": baseline_by_id[record["id"]],
                        "candidate": candidate_by_id.get(record["id"], []),
                    },
                    sort_keys=True,
                )
                + "\n"
            )

    # TEST is copied only after selection and is never opened by this program.
    if args.test_to_copy:
        shutil.copyfile(args.test_to_copy, model_dir / "test.jsonl")
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
