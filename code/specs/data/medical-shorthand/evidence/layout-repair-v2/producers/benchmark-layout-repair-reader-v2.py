"""Fresh-process NumPy-only timing after the full CPU training job completes.

This is an application on eight repeated synthetic development notes. It is not
an isolated clinical workload, a native-reasoner timing or a Mac benchmark.
"""

import argparse
import json
import resource
import sys
import time
from pathlib import Path
from worker_completion_v2 import wait_dependencies, check_code as check_waiter_code

import core
from runtime import read, write_files
from pointer.experiment import extract, load_student_bytes
from synthetic_reader.normalization import make_table, normalize

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
TRAIN = WORK / "layout-repair-reader-v2"
PRODUCER = read(Path(__file__))
CODE = {n: read(BASE / n) for n in ("core.py", "pointer/experiment.py", "pointer/network.py",
                                  "pointer/contract.py", "synthetic_reader/normalization.py")}
APPROVED_LAUNCHERS = {'79e2622c8cb5e13df0cd2bb47a1767211af2312a3f0fd5352be394a87f49f934', 'b21a343a8e50bf130cf570f927624e5347a3a4eaa161db081916e31cf6c2d7c9'}
WAITER_SHA = '76460552ee335de8c9d93c3c562123566116e75fc22c352c3dbdbc1877a8f575'
if check_waiter_code() != WAITER_SHA:
    raise RuntimeError("completion adapter differs from reviewed source")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--after-receipt", type=Path, action="append", required=True)
arguments = parser.parse_args()
COMPLETION = wait_dependencies(WORK, arguments.after_receipt, {'package', 'finish'}, APPROVED_LAUNCHERS)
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
    "notes": len(latencies), "timed_model_calls": len(latencies),
    "warmup_model_calls": len(fixtures), "model_calls": len(latencies) + len(fixtures),
    "producer_completion": COMPLETION,
    "p50_seconds": percentile(latencies, .5), "p95_seconds": percentile(latencies, .95),
    "total_seconds": sum(latencies), "raw_latencies_seconds": latencies,
    "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
    "jax_loaded": any(n == "jax" or n.startswith("jax.") for n in sys.modules),
    "clinical_validation": False,
    "scope": "Linux NumPy CPU; 8 repeated synthetic dev notes, warm parameters; training finished; shared host, not isolated; excludes native reasoning; no Mac measurement",
}
if result["jax_loaded"]:
    raise RuntimeError("fresh inference process unexpectedly loaded JAX")
if (check_waiter_code() != WAITER_SHA or read(Path(__file__)) != PRODUCER or any(read(BASE / name) != data for name, data in CODE.items())
        or read(TRAIN / "report.json") != report_raw or read(selected / "manifest.json") != manifest_raw
        or read(selected / "weights.npz") != weights_raw or read(BASE / "source_synth/development_cases.json") != fixtures_raw
        or read(BASE / "source_synth/catalog.json") != catalog_raw):
    raise RuntimeError("benchmark inputs changed")
root = WORK / "layout-repair-inference-benchmark-v2"
root.mkdir(mode=0o700)
write_files(root, {"report.json": core.canonical(result)})
print(json.dumps(result), flush=True)
