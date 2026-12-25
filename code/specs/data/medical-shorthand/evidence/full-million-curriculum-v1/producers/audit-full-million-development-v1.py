"""Post-selection development diagnostic; no tuning or new test selection.

The strong final synthetic test and much weaker development score use different
fixed layout families. Report both development strata and their actual failures
so test performance cannot be mistaken for universal formatting robustness.
"""

import json
import sys
import time
import zipfile
from pathlib import Path

import core
from runtime import read, write_files
from pointer.contract import scores
from pointer.experiment import evaluate, load_student_bytes
from source_curriculum import app
from source_curriculum.train import check_code
from synthetic_reader.evaluate import summarize
from synthetic_reader.normalization import make_table, normalize

WORK = Path("/workspace/medical-extractor-design")
TRAIN = WORK / "full-million-reader-v1"
SELF = read(Path(__file__))
while not (WORK / "full-million-inference-benchmark-v1/report.json").is_file():
    time.sleep(15)
report_raw = read(TRAIN / "report.json")
report = json.loads(report_raw)
if report["stage"] != "complete" or check_code() != report["run_config"]["code"]:
    raise core.Invalid("development diagnostic source epoch differs")
model_raw, weights = read(TRAIN / "selected-reader/manifest.json"), read(TRAIN / "selected-reader/weights.npz")
if (core.digest(model_raw) != report["evaluated_reader"]["manifest_sha256"]
        or core.digest(weights) != report["evaluated_reader"]["weights_sha256"]):
    raise core.Invalid("development diagnostic reader identity differs")
parameters, config, vocabulary, manifest = load_student_bytes(model_raw, weights)
base, targets = WORK / "source-million-corpus-v1", WORK / "full-million-targets-v1"
target_raw = read(targets / "manifest.json")
if core.digest(target_raw) != report["run_config"]["target_manifest_sha256"]:
    raise core.Invalid("development corpus identity differs")
dataset, catalog, cues = app.load(targets, base, manifest_raw=target_raw)
examples = list(app.rows(targets, dataset, catalog, cues, "dev"))
raw_score, raw_predictions = evaluate(parameters, config, vocabulary, examples, report["selected_threshold"])
if any(raw_score[k] != value for k, value in report["selected_checkpoint"]["dev"].items() if k != "seconds"):
    raise core.Invalid("fresh selected-reader development score does not reproduce")
table = make_table(catalog)
grounded_predictions = []
for prediction in raw_predictions:
    row = prediction["record"]
    source = row["text"].encode()
    grounded, resolution = normalize(source, prediction["prediction"], table)
    grounded_predictions.append({"record": row, "raw": prediction["prediction"], "grounded": grounded,
                                 "normalization": resolution, "score": scores(source, row["items"], grounded)})
parent_raw = read(WORK / "full-million-parent-dev-v1/report.json")
parent = json.loads(parent_raw)
parent_predictions_raw = read(WORK / "full-million-parent-dev-v1/raw-predictions.json")
parent_grounded_raw = read(WORK / "full-million-parent-dev-v1/grounded-predictions.json")
parent_predictions = json.loads(parent_predictions_raw)
parent_grounded = json.loads(parent_grounded_raw)
if (parent["manifest_sha256"] != report["run_config"]["parent_manifest_sha256"]
        or parent["weights_sha256"] != report["run_config"]["parent_weights_sha256"]
        or [r["record"] for r in parent_predictions] != examples):
    raise core.Invalid("saved parent development comparator differs")
if [r["record"] for r in parent_grounded] != examples:
    raise core.Invalid("parent grounded comparator rows differ")
for mode, predictions in (("raw", parent_predictions), ("grounded", parent_grounded)):
    recomputed = []
    for p in predictions:
        row = p["record"]
        measured = scores(row["text"].encode(), row["items"], p["prediction"] if mode == "raw" else p["grounded"])
        if measured != p["score"]:
            raise core.Invalid("parent saved development score does not reproduce")
        recomputed.append(measured)
    if any(parent[mode][k] != value for k, value in summarize(recomputed).items()):
        raise core.Invalid("parent development aggregate differs")
strata = {s: {"raw": summarize([p["score"] for p in raw_predictions if p["record"]["evaluation_stratum"] == s]),
               "grounded": summarize([p["score"] for p in grounded_predictions if p["record"]["evaluation_stratum"] == s])}
          for s in sorted({r["evaluation_stratum"] for r in examples})}
result = {"role": "post-selection development diagnostic; no parameter/threshold/method changes or fresh-test tuning",
          "clinical_validation": False, "producer_sha256": core.digest(SELF), "training_report_sha256": core.digest(report_raw),
          "target_manifest_sha256": core.digest(target_raw), "reader": report["evaluated_reader"],
          "model_calls": len(examples), "raw": raw_score,
          "grounded": summarize([p["score"] for p in grounded_predictions]), "strata": strata,
          "parent_development": parent, "parent_development_report_sha256": core.digest(parent_raw),
          "jax_loaded": any(n == "jax" or n.startswith("jax.") for n in sys.modules)}
if result["jax_loaded"]:
    raise core.Invalid("development inference unexpectedly loaded JAX")
if (read(Path(__file__)) != SELF or read(TRAIN / "report.json") != report_raw
        or read(TRAIN / "selected-reader/manifest.json") != model_raw or read(TRAIN / "selected-reader/weights.npz") != weights
        or read(targets / "manifest.json") != target_raw or check_code() != report["run_config"]["code"]
        or read(WORK / "full-million-parent-dev-v1/report.json") != parent_raw
        or read(WORK / "full-million-parent-dev-v1/raw-predictions.json") != parent_predictions_raw
        or read(WORK / "full-million-parent-dev-v1/grounded-predictions.json") != parent_grounded_raw):
    raise core.Invalid("development diagnostic inputs changed")
root = WORK / "full-million-development-audit-v1"
root.mkdir(mode=0o700)
files = {"report.json": core.canonical(result), "raw-predictions.json": core.canonical(raw_predictions),
         "grounded-predictions.json": core.canonical(grounded_predictions),
         "first-twenty-grounded-failures.json": core.canonical([p for p in grounded_predictions if not p["score"]["exact"]][:20]),
         "producer.py": SELF, "captured-parent-report.json": parent_raw}
write_files(root, files)
archive = WORK / "full-million-development-audit-v1.zip"
with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for name, data in files.items():
        z.writestr(name, data)
with zipfile.ZipFile(archive) as z:
    if z.testzip() is not None or any(z.read(name) != data for name, data in files.items()):
        raise core.Invalid("development diagnostic archive differs")
print(json.dumps({"report": result, "archive": str(archive), "archive_bytes": archive.stat().st_size,
                  "archive_sha256": core.digest(read(archive))}), flush=True)
