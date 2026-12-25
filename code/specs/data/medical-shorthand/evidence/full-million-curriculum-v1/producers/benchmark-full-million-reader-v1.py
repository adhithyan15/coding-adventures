"""Fresh-process NumPy-only timing after the full CPU training job completes.

This is an application on eight repeated synthetic development notes. It is not
an isolated clinical workload, a native-reasoner timing or a Mac benchmark.
"""

import json
import resource
import sys
import time
from pathlib import Path

import core
from runtime import read, write_files
from pointer.experiment import extract, load_student_bytes
from synthetic_reader.normalization import make_table, normalize

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
TRAIN = WORK / "full-million-reader-v1"
PRODUCER = read(Path(__file__))
CODE = {n: read(BASE / n) for n in ("core.py", "pointer/experiment.py", "pointer/network.py",
                                  "pointer/contract.py", "synthetic_reader/normalization.py")}
while not (WORK / "full-million-results-v1/archive-validation.json").is_file():
    time.sleep(15)
report_raw = read(TRAIN / "report.json")
report = json.loads(report_raw)
if report["stage"] != "complete" or not report["selected_exposure"]["eligible"]:
    raise RuntimeError("benchmark requires a completed full-coverage selection")
if any(core.digest(data) != report["run_config"]["code"][name] for name, data in CODE.items()):
    raise RuntimeError("benchmark implementation differs from evaluated training runtime")
selected = TRAIN / "selected-reader"
manifest_raw, weights_raw = read(selected / "manifest.json"), read(selected / "weights.npz")
if (core.digest(manifest_raw) != report["evaluated_reader"]["manifest_sha256"]
        or core.digest(weights_raw) != report["evaluated_reader"]["weights_sha256"]):
    raise RuntimeError("benchmark reader differs from actual evaluated reader")
started = time.perf_counter()
parameters, config, vocabulary, manifest = load_student_bytes(manifest_raw, weights_raw)
load_seconds = time.perf_counter() - started
fixtures_raw = read(BASE / "source_synth/development_cases.json")
fixtures = json.loads(fixtures_raw)["cases"]
catalog_raw = read(BASE / "source_synth/catalog.json")
table = make_table(json.loads(catalog_raw))


def run(source):
    raw, _ = extract(parameters, config, vocabulary, source, report["selected_threshold"])
    normalize(source, raw, table)


def percentile(values, q):
    values = sorted(values)
    position = q * (len(values) - 1)
    lower = int(position)
    upper = min(lower + 1, len(values) - 1)
    return values[lower] + (values[upper] - values[lower]) * (position - lower)


for fixture in fixtures:
    run(fixture["text"].encode())
latencies = []
for _ in range(30):
    for fixture in fixtures:
        started = time.perf_counter()
        run(fixture["text"].encode())
        latencies.append(time.perf_counter() - started)
result = {
    "weights_sha256": core.digest(weights_raw), "manifest_sha256": core.digest(manifest_raw),
    "training_report_sha256": core.digest(report_raw), "notes_sha256": core.digest(fixtures_raw),
    "catalog_sha256": core.digest(catalog_raw), "producer_sha256": core.digest(PRODUCER),
    "parameter_count": manifest["parameter_count"], "weights_bytes": len(weights_raw),
    "checkpoint_load_seconds_after_imports": load_seconds,
    "notes": len(latencies), "model_calls": len(latencies),
    "p50_seconds": percentile(latencies, .5), "p95_seconds": percentile(latencies, .95),
    "total_seconds": sum(latencies), "raw_latencies_seconds": latencies,
    "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
    "jax_loaded": any(n == "jax" or n.startswith("jax.") for n in sys.modules),
    "clinical_validation": False,
    "scope": "Linux NumPy CPU; 8 repeated synthetic dev notes, warm parameters; training finished; shared host, not isolated; excludes native reasoning; no Mac measurement",
}
if result["jax_loaded"]:
    raise RuntimeError("fresh inference process unexpectedly loaded JAX")
if (read(Path(__file__)) != PRODUCER or any(read(BASE / name) != data for name, data in CODE.items())
        or read(TRAIN / "report.json") != report_raw or read(selected / "manifest.json") != manifest_raw
        or read(selected / "weights.npz") != weights_raw or read(BASE / "source_synth/development_cases.json") != fixtures_raw
        or read(BASE / "source_synth/catalog.json") != catalog_raw):
    raise RuntimeError("benchmark inputs changed")
root = WORK / "full-million-inference-benchmark-v1"
root.mkdir(mode=0o700)
write_files(root, {"report.json": core.canonical(result)})
print(json.dumps(result), flush=True)
