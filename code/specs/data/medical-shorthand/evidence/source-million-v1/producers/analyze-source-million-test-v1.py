"""Recompute recorded test scores and expose failures, without model inference."""

import json
from collections import Counter
from pathlib import Path

import core
from runtime import read, write_files
from pointer.contract import ATTRIBUTES, scores
from synthetic_reader.evaluate import summarize

WORK = Path("/workspace/medical-extractor-design")
TRAIN = WORK / "source-million-reader-v1"
RESULTS = WORK / "source-million-results-v1"
report_raw = read(TRAIN / "report.json")
report = json.loads(report_raw)
raw = json.loads(read(TRAIN / "raw-test-predictions.json"))
grounded = json.loads(read(TRAIN / "test-predictions.json"))
optional = json.loads(read(RESULTS / "optional-test-predictions.json"))
summary = json.loads(read(RESULTS / "summary.json"))
if core.digest(report_raw) != summary["training_report_sha256"]:
    raise RuntimeError("analysis report does not match selected run")
if not len(raw) == len(grounded) == len(optional) == 2048:
    raise RuntimeError("test records missing")
metrics = {
    mode: [] for mode in ("raw", "grounded", "optional_raw", "optional_grounded")
}
errors, unmatched, failures, transitions = Counter(), Counter(), [], Counter()
for r, g, o in zip(raw, grounded, optional, strict=True):
    row = r["record"]
    if row != g["record"] or row != o["record"]:
        raise RuntimeError("test prediction rows differ")
    source = row["text"].encode()
    predicted = {
        "raw": r["prediction"],
        "grounded": g["grounded"],
        "optional_raw": o["refined"],
        "optional_grounded": o["grounded"],
    }
    measured = {
        mode: scores(source, row["items"], value) for mode, value in predicted.items()
    }
    if measured["raw"] != r["score"] or measured["grounded"] != g["score"]:
        raise RuntimeError("primary recorded score cannot be reproduced")
    if (
        measured["optional_raw"] != o["raw_score"]
        or measured["optional_grounded"] != o["grounded_score"]
    ):
        raise RuntimeError("optional recorded score cannot be reproduced")
    for mode, score in measured.items():
        metrics[mode].append(score)
    transitions[
        f"primary_{measured['grounded']['exact']}_optional_{measured['optional_grounded']['exact']}"
    ] += 1
    for mode in ("grounded", "optional_grounded"):
        items = core.validate(source, predicted[mode])["items"]
        spans = {(p["span"]["start"], p["span"]["end"]): p for p in items}
        gold_spans = {(g["start"], g["end"]) for g in row["items"]}
        unmatched[mode + ":extra_spans"] += len(set(spans) - gold_spans)
        for gold in row["items"]:
            match = spans.get((gold["start"], gold["end"]))
            if match is None:
                unmatched[mode + ":missing_spans"] += 1
            else:
                for key in ATTRIBUTES:
                    if match[key] != gold[key]:
                        errors[mode + ":" + key] += 1
    if not measured["grounded"]["exact"] and len(failures) < 15:
        failures.append(
            {
                "id": row["id"],
                "text": row["text"],
                "intended": row["items"],
                "grounded": predicted["grounded"],
                "optional_grounded": predicted["optional_grounded"],
            }
        )
metrics = {mode: summarize(rows) for mode, rows in metrics.items()}
for mode, expected in (
    ("raw", report["raw_test"]),
    ("grounded", report["cpu_grounded_test"]),
    ("optional_raw", summary["optional_test"]["raw"]),
    ("optional_grounded", summary["optional_test"]["cpu_grounded"]),
):
    if any(expected[key] != value for key, value in metrics[mode].items()):
        raise RuntimeError("recomputed summary differs from published measurement")
result = {
    "training_report_sha256": core.digest(report_raw),
    "producer_sha256": core.digest(read(Path(__file__))),
    "metrics_recomputed": metrics,
    "incorrect_attributes_at_matched_spans": dict(errors),
    "unmatched_spans": dict(unmatched),
    "exact_note_transitions": dict(transitions),
    "first_fifteen_primary_grounded_failures": failures,
    "clinical_validation": False,
    "scope": "post-evaluation diagnostic; intended synthetic labels, not physician adjudication; no model inference or tuning",
}
output = WORK / "source-million-error-analysis-v1"
output.mkdir(mode=0o700)
write_files(output, {"report.json": core.canonical(result)})
print(
    json.dumps(
        {
            k: v
            for k, v in result.items()
            if k != "first_fifteen_primary_grounded_failures"
        }
    ),
    flush=True,
)
