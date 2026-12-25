"""Measure raw neural and CPU-grounded outputs separately, retaining every row."""
from __future__ import annotations

import argparse
import json
import resource
import sys
import time
from pathlib import Path

import core
from runtime import write_files
from pointer.contract import checked_record, scores
from pointer.experiment import extract, load_student
from .app import bounded_read, check_loaded_code
from .normalization import make_table, normalize


def summarize(rows: list[dict]) -> dict:
    totals = {key: sum(row[key] for row in rows) for key in ("gold", "predicted", "correct", "exact", "complete", "byte_valid")}
    p = totals["correct"] / max(1, totals["predicted"])
    r = totals["correct"] / max(1, totals["gold"])
    return {**totals, "records": len(rows), "precision": p, "recall": r,
            "f1": 2 * p * r / max(1e-12, p + r), "exact_record_accuracy": totals["exact"] / max(1, len(rows))}


def evaluate(student: Path, records: Path, catalog: Path, output: Path, label: str):
    code = check_loaded_code()
    raw_records = bounded_read(records, 32 * 1024 * 1024)
    lines = raw_records.splitlines()
    if not 1 <= len(lines) <= 2048 or any(len(line) > 32768 for line in lines):
        raise core.Invalid("evaluation record budget exceeded")
    examples = [json.loads(line) for line in lines]
    for row in examples:
        checked_record(row)
    table = make_table(json.loads(bounded_read(catalog, 65536)))
    parameters, config, vocabulary, manifest = load_student(student)
    predictions = []
    started = time.perf_counter()
    for row in examples:
        source = row["text"].encode()
        raw, withheld = extract(parameters, config, vocabulary, source, manifest["training"]["selected_threshold"])
        grounded, resolution = normalize(source, raw, table)
        predictions.append({"record": row, "raw_completion": raw, "raw_withheld": withheld,
                            "grounded_completion": grounded, "normalization": resolution,
                            "raw_score": scores(source, row["items"], raw),
                            "grounded_score": scores(source, row["items"], grounded)})
    usage = resource.getrusage(resource.RUSAGE_SELF)
    report = {"label": core.text(label, "evaluation label", 1000), "weights_sha256": manifest["weights_sha256"],
              "records_sha256": core.digest(raw_records), "table_sha256": core.digest(core.canonical(table)), "code": code,
              "raw": summarize([p["raw_score"] for p in predictions]),
              "cpu_grounded": summarize([p["grounded_score"] for p in predictions]),
              "seconds": time.perf_counter() - started,
              "peak_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
              "jax_loaded": any(name == "jax" or name.startswith("jax.") for name in sys.modules),
              "clinical_validation": False, "reference_substitutions": 0,
              "scope": "assistant-authored synthetic known aliases; CPU changes only canonical value/allowed relation type"}
    check_loaded_code()
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {"report.json": core.canonical(report), "predictions.json": core.canonical(predictions),
                         "alias-table.json": core.canonical(table)})
    print(json.dumps(report), flush=True)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("student", "records", "catalog", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--label", required=True)
    evaluate(**vars(parser.parse_args()))
