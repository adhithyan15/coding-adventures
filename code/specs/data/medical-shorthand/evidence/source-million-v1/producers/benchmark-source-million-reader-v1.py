"""Fresh-process NumPy CPU inference timing on eight fixed development notes."""

import json
import resource
import sys
import time
from pathlib import Path

import core
from runtime import read, write_files
from pointer.experiment import extract, load_student
from source_synth.refine import refine
from synthetic_reader.normalization import make_table, normalize

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
training_raw = read(WORK / "source-million-reader-v1/report.json")
training = json.loads(training_raw)
choice = training["selected_checkpoint"]
if choice["path"] != f"step-{choice['step']:09d}":
    raise RuntimeError("invalid selected checkpoint path")
student = WORK / "source-million-reader-v1" / choice["path"]
started = time.perf_counter()
p, config, vocabulary, manifest = load_student(student)
load_seconds = time.perf_counter() - started
if manifest["weights_sha256"] != choice["weights_sha256"]:
    raise RuntimeError("benchmark reader differs from development selection")
fixtures_raw = read(BASE / "source_synth/development_cases.json")
fixtures = json.loads(fixtures_raw)["cases"]
table = make_table(json.loads(read(BASE / "source_synth/catalog.json")))


def infer(source):
    return extract(p, config, vocabulary, source, training["selected_threshold"])


def run(source, mode):
    first, _ = infer(source)
    if mode == "clause_refine":
        raw, trace = refine(source, first, infer)
        calls = trace["model_calls"]
    else:
        raw, calls = first, 1
    normalize(source, raw, table)
    return calls


def percentile(values, q):
    values = sorted(values)
    position = q * (len(values) - 1)
    lower = int(position)
    upper = min(lower + 1, len(values) - 1)
    return values[lower] + (values[upper] - values[lower]) * (position - lower)


results = {}
for mode in ("single_pass", "clause_refine"):
    for fixture in fixtures:
        run(fixture["text"].encode(), mode)
    latencies, calls = [], 0
    for _ in range(30):
        for fixture in fixtures:
            started = time.perf_counter()
            calls += run(fixture["text"].encode(), mode)
            latencies.append(time.perf_counter() - started)
    results[mode] = {
        "notes": len(latencies),
        "model_calls": calls,
        "p50_seconds": percentile(latencies, 0.5),
        "p95_seconds": percentile(latencies, 0.95),
        "total_seconds": sum(latencies),
    }
report = {
    "weights_sha256": manifest["weights_sha256"],
    "parameter_count": manifest["parameter_count"],
    "weights_bytes": (student / "weights.npz").stat().st_size,
    "manifest_sha256": core.digest(read(student / "manifest.json")),
    "training_report_sha256": core.digest(training_raw),
    "notes_sha256": core.digest(fixtures_raw),
    "producer_sha256": core.digest(read(Path(__file__))),
    "checkpoint_load_seconds_after_imports": load_seconds,
    "measurements": results,
    "clinical_validation": False,
    "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
    "jax_loaded": any(n == "jax" or n.startswith("jax.") for n in sys.modules),
    "scope": "Linux NumPy CPU, eight repeated synthetic dev notes, warm parameters, no native reasoning; not a Mac benchmark",
}
if report["jax_loaded"]:
    raise RuntimeError("inference benchmark unexpectedly loaded JAX")
root = WORK / "source-million-inference-benchmark-v1"
root.mkdir(mode=0o700)
write_files(root, {"report.json": core.canonical(report)})
print(json.dumps(report), flush=True)
