"""Owned application: retain completed, hash-bound experiment evidence in Git.

Large corpus shards, encoded caches and optimizer checkpoints stay in the
downloadable kit. The reviewable evidence retains actual selected reader bytes,
every saved test prediction, all fixed native cases, frozen runtime and logs.
It never rewrites the five historical pre-training records already committed.
"""

import argparse
import hashlib
import json
import time
import zipfile
from pathlib import Path, PurePosixPath

WORK = Path("/workspace/medical-extractor-design")
BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
ROOT = BASE / "evidence/full-million-curriculum-v1"
SELF = Path(__file__).read_bytes()
EXPECTED_PRODUCERS = {
    "finish-full-million-v1.py": "1a72a8cfd7dea7b2fba16fe19c58f4416db92a5eb030bae3eb709b27ad00866b",
    "prepare-full-million-cache-v1.py": "6ca3740bf9451be7b596450d00d6f29ca7be4d20763669c691b546b04d364ea3",
    "package-full-million-training-v1.py": "3f5f2807e6e8a8df49f383bcd5b77b96637bc73e39f4ddf3107f2ccd6f787cd4",
    "benchmark-full-million-reader-v1.py": "157d6aa5c7856d250bf9424d4e4c28348427139ba0935bdbe5a518d10d332a37",
}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--after-pid", type=int, action="append", default=[])
arguments = parser.parse_args()
if any(pid <= 1 for pid in arguments.after_pid):
    raise RuntimeError("invalid explicit producer process binding")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def raw(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError("selected evidence input is not an owned regular file")
    with path.open("rb") as stream:
        data = stream.read(32 * 1024 * 1024 + 1)
    if len(data) > 32 * 1024 * 1024:
        raise RuntimeError("bounded evidence file exceeded")
    return data


def file_hash(path):
    if path.is_symlink() or not path.is_file():
        raise RuntimeError("archive input is not regular")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def safe_name(name):
    p = PurePosixPath(name)
    if p.is_absolute() or ".." in p.parts or "\\" in name or not name:
        raise RuntimeError("unsafe owned evidence path")
    return name


while any(Path(f"/proc/{pid}").exists() for pid in arguments.after_pid):
    time.sleep(15)
if not (WORK / "full-million-training-kit-v1.json").is_file() or not (WORK / "full-million-inference-benchmark-v1/report.json").is_file():
    raise RuntimeError("bound producers ended without final artifacts; inspect their logs")
report_raw = raw(WORK / "full-million-reader-v1/report.json")
report = json.loads(report_raw)
validation_raw = raw(WORK / "full-million-results-v1/archive-validation.json")
validation = json.loads(validation_raw)
replay_path = WORK / "full-million-reader-and-replay-v1.zip"
if file_hash(replay_path) != validation["archive_sha256"] or report["stage"] != "complete":
    raise RuntimeError("completed input epoch differs")
kit_raw = raw(WORK / "full-million-training-kit-v1.json")
kit = json.loads(kit_raw)
training_zip = WORK / "full-million-cpu-training-kit-v1.zip"
if (file_hash(training_zip) != kit["sha256"]
        or kit["producer_sha256"] != EXPECTED_PRODUCERS["package-full-million-training-v1.py"]):
    raise RuntimeError("completed training kit differs")
benchmark_raw = raw(WORK / "full-million-inference-benchmark-v1/report.json")
benchmark = json.loads(benchmark_raw)
if (benchmark["training_report_sha256"] != digest(report_raw)
        or benchmark["producer_sha256"] != EXPECTED_PRODUCERS["benchmark-full-million-reader-v1.py"]):
    raise RuntimeError("benchmark input epoch differs")
files = {}


def capture(name, data):
    safe_name(name)
    if name in files:
        raise RuntimeError("duplicate evidence destination")
    files[name] = data


native_cases = {"uppercase_denial", "conflicting_results", "meningitis", "bacteremia", "scope", "conflict",
                "dependency", "typed-followup", "rule-revision"}
with zipfile.ZipFile(replay_path) as z:
    if len(z.namelist()) != len(set(z.namelist())) or sum(i.file_size for i in z.infolist()) > 256 * 1024 * 1024:
        raise RuntimeError("replay inventory budget/uniqueness differs")
    summary_raw = z.read("results/summary.json")
    summary = json.loads(summary_raw)
    if (summary["training_report_sha256"] != digest(report_raw)
            or summary["postprocessor_sha256"] != EXPECTED_PRODUCERS["finish-full-million-v1.py"]):
        raise RuntimeError("replay producer/report epoch differs")
    for info in z.infolist():
        name = safe_name(info.filename)
        parts = PurePosixPath(name).parts
        if info.is_dir() or info.file_size > 32 * 1024 * 1024:
            raise RuntimeError("unexpected replay member")
        if parts[0] == "runtime":
            data = z.read(info)
            relative = "/".join(parts[1:])
            if digest(data) != summary["packaged_runtime"][relative]:
                raise RuntimeError("frozen runtime differs")
            capture("frozen-runtime/" + relative, data)
        elif parts[0] == "reader":
            data = z.read(info)
            key = "manifest_sha256" if parts[-1] == "manifest.json" else "weights_sha256"
            if digest(data) != report["evaluated_reader"][key]:
                raise RuntimeError("selected reader differs")
            capture(name, data)
        elif len(parts) >= 3 and parts[0] == "results" and parts[1] in native_cases:
            capture("native/" + "/".join(parts[1:]), z.read(info))
    capture("validation/native-summary.json", summary_raw)
    for name in ("error-analysis.json", "development-controls.json"):
        capture("validation/" + name, z.read("results/" + name))
capture("validation/archive-validation.json", validation_raw)
capture("validation/inference-benchmark.json", benchmark_raw)
capture("training/report.json", report_raw)
with zipfile.ZipFile(training_zip) as z:
    if len(z.namelist()) != len(set(z.namelist())):
        raise RuntimeError("duplicate training kit member")
    if z.read("training/report.json") != report_raw:
        raise RuntimeError("training kit report differs from captured completion")
    inventory = json.loads(z.read("provenance/training-kit-inventory.json"))
    members = ["training/lineage.json"]
    members.extend(f"training/{split}-{name}-{mode}.json" for split in ("fresh_test", "exposed_old_test")
                   for name in ("new", "parent") for mode in ("raw", "grounded"))
    for name in members:
        if z.getinfo(name).file_size > 32 * 1024 * 1024:
            raise RuntimeError("training evidence member budget exceeded")
        data = z.read(name)
        if inventory[name] != {"bytes": len(data), "sha256": digest(data)}:
            raise RuntimeError("training evidence differs from audited ZIP inventory")
        capture(name, data)
for filename in ("full-million-training-v1.log", "full-million-training-v1.resources",
                 "full-million-targets-generation-v1.log", "full-million-targets-generation-v1.resources",
                 "full-million-postprocess-v1.log", "full-million-package-v1.log", "full-million-benchmark-v1.log",
                 "curriculum-final-coverage.txt", "curriculum-training-tests-final.log", "curriculum-strict-resume-test.log"):
    capture("logs/" + filename, raw(WORK / filename))
for name, identity in EXPECTED_PRODUCERS.items():
    data = raw(WORK / name)
    if digest(data) != identity:
        raise RuntimeError("evidence producer changed")
    capture("producers/" + name, data)
capture("producers/collect-full-million-evidence-v1.py", SELF)
capture("training-kit.json", kit_raw)
complete = {"stage": "complete", "implementation_commit": json.loads(raw(ROOT / "RUN.json"))["implementation_commit"],
            "training_report_sha256": digest(report_raw), "selected_reader": report["evaluated_reader"],
            "selected_step": report["selected_checkpoint"]["step"], "selected_exposure": report["selected_exposure"],
            "final_step": report["last_step"], "final_exposure": report["exposure"], "clinical_validation": False,
            "replay_archive": {"sha256": validation["archive_sha256"], "bytes": validation["archive_bytes"]},
            "training_kit": kit, "producer_sha256": digest(SELF)}
capture("RUN_COMPLETE.json", json.dumps(complete, sort_keys=True, indent=2).encode())
if (Path(__file__).read_bytes() != SELF or raw(WORK / "full-million-reader-v1/report.json") != report_raw
        or file_hash(training_zip) != kit["sha256"] or file_hash(replay_path) != validation["archive_sha256"]):
    raise RuntimeError("evidence inputs changed")
if any((ROOT / name).exists() for name in files):
    raise RuntimeError("refusing to overwrite existing experiment evidence")
for name, data in files.items():
    path = ROOT / name
    path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
    if any(p.is_symlink() for p in path.parents):
        raise RuntimeError("evidence parent link rejected")
    with path.open("xb") as stream:
        stream.write(data)
collection = {"producer_sha256": digest(SELF), "files": {n: {"bytes": len(data), "sha256": digest(data)} for n, data in files.items()}}
with (ROOT / "COLLECTION.json").open("x") as stream:
    json.dump(collection, stream, sort_keys=True, indent=2)
print(json.dumps({"stage": "evidence_collected", "files": len(files), "bytes": sum(map(len, files.values())),
                  "root": str(ROOT), "producer_sha256": digest(SELF)}), flush=True)
