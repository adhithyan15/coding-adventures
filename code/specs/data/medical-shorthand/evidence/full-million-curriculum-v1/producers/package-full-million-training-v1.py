"""Owned application: assemble the full-corpus curriculum reproduction kit.

Inputs are immutable completed experiment artifacts. The original corpus ZIP is
checked against its already published identity. The new replay ZIP pins its
producer/runtime. This application never modifies inputs or trains a model.
"""

import hashlib
import json
import time
import zipfile
from pathlib import Path, PurePosixPath

WORK = Path("/workspace/medical-extractor-design")
BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
TRAIN = WORK / "full-million-reader-v1"
RESULTS = WORK / "full-million-results-v1"
SELF = Path(__file__).read_bytes()
EXPECTED_REPLAY_PRODUCER = "1a72a8cfd7dea7b2fba16fe19c58f4416db92a5eb030bae3eb709b27ad00866b"
EXPECTED_CORPUS = "a14043652b88647447e55372e6fd396a8b3f0a74127387b68356444fa67fbec0"
EXPECTED_CACHE_PRODUCER = "6ca3740bf9451be7b596450d00d6f29ca7be4d20763669c691b546b04d364ea3"


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def selected(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError("package input is not an owned regular file")
    return path


def raw(path):
    if selected(path).stat().st_size > 32 * 1024 * 1024:
        raise RuntimeError("explicit artifact exceeds byte budget")
    return path.read_bytes()


def safe_name(name):
    path = PurePosixPath(name)
    if path.is_absolute() or ".." in path.parts or "\\" in name or not name:
        raise RuntimeError("unsafe archive name")
    return name


while not (RESULTS / "archive-validation.json").is_file():
    time.sleep(15)
corpus_zip = selected(WORK / "source-million-corpus-v1.zip")
replay_zip = selected(WORK / "full-million-reader-and-replay-v1.zip")
if file_hash(corpus_zip) != EXPECTED_CORPUS:
    raise RuntimeError("original corpus ZIP differs from its published identity")
validation_raw = raw(RESULTS / "archive-validation.json")
validation = json.loads(validation_raw)
if file_hash(replay_zip) != validation["archive_sha256"]:
    raise RuntimeError("validated replay ZIP changed")
report_raw = raw(TRAIN / "report.json")
report = json.loads(report_raw)
if report["stage"] != "complete" or not report["selected_exposure"]["eligible"]:
    raise RuntimeError("training is not complete")
with zipfile.ZipFile(replay_zip) as source:
    summary_raw = source.read("results/summary.json")
    summary = json.loads(summary_raw)
    if (summary["postprocessor_sha256"] != EXPECTED_REPLAY_PRODUCER
            or summary["training_report_sha256"] != digest(report_raw)):
        raise RuntimeError("unexpected replay producer or training report")
    for name, expected in summary["packaged_runtime"].items():
        if digest(source.read("runtime/" + safe_name(name))) != expected:
            raise RuntimeError("frozen runtime differs from reviewed pins")
parent = {n: raw(BASE / "evidence/source-million-v1/reader" / n) for n in ("manifest.json", "weights.npz")}
configuration = report["run_config"]
if (digest(parent["manifest.json"]) != configuration["parent_manifest_sha256"]
        or digest(parent["weights.npz"]) != configuration["parent_weights_sha256"]):
    raise RuntimeError("packaged parent differs from warm-start lineage")
baseline_raw = raw(WORK / "source-million-reader-v1/report.json")
if digest(baseline_raw) != configuration["base_cache"]["report_sha256"]:
    raise RuntimeError("baseline cache authority differs")
cache_producer = raw(WORK / "prepare-full-million-cache-v1.py")
if digest(cache_producer) != EXPECTED_CACHE_PRODUCER:
    raise RuntimeError("cache producer differs from tested implementation")
targets = WORK / "full-million-targets-v1"
target_raw = raw(targets / "manifest.json")
target = json.loads(target_raw)
if digest(target_raw) != configuration["target_manifest_sha256"]:
    raise RuntimeError("target corpus identity differs from training")

readme = """# Full million plus targeted medical shorthand: CPU research kit

This kit contains every original million training note, 100,000 targeted notes,
both held-out sets, licenses/attribution, the exact parent and selected readers,
all new checkpoints and numeric optimizer state, predictions including failures,
frozen training/replay code and draft CAS/ADJ cases. Clinical labels and rulebooks
are assistant authored and unconfirmed. This is a 58-concept MYCIN experiment,
with 128 UTF-8 bytes per event; it has no independent medical or frontier test.

Use umask 077 and extract into a fresh private directory. Create a Python 3.12
virtual environment and install runtime/pointer/requirements-train.txt. For the
measured numerical environment, inspect training/config.json. CPU/thread/OS,
versions and architecture are checked for exact continuation; numerical equality
across different CPUs or operating systems is not promised. No Mac timing was
measured. Native binaries are not bundled and existing replay cases pin their
exact Linux hashes. Other builds need new consultation epochs.

From runtime/, rebuild the original signed cache into a fresh private root:

    PYTHONPATH=. OPENBLAS_NUM_THREADS=1 python ../prepare-full-million-cache-v1.py \\
      ../corpus ../baseline-run/report.json ../parent-reader ../prepared-base-run

This performs zero model calls. All nine cache hashes must match the original
report. The large disk cache is deliberately excluded from the archive.

Then reproduce the full-coverage update into another fresh private root:

    JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \\
      XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \\
      python -m source_curriculum.train ../corpus ../targets ../prepared-base-run \\
      ../parent-reader ../new-training --allow-assistant-synthetic \\
      --checkpoint-every 5000 --seed 7259

The update warm-starts the parent with NEW AdamW, then takes one permutation of
all 1,100,000 notes and a 100,000-draw balanced rehearsal tail: 37,500 updates at
batch 32. The final run saw 1,050,000 original draws and 150,000 target draws,
covering every unique training note. Only checkpoints at/after update 34,375 are
eligible for deployment selection; selected and final exposures are separate.
Development chooses checkpoint and threshold. The old test was exposed during
error analysis, so it is secondary regression data. Fresh controlled scenarios
share language components and are not independent real clinical text. Test
predictions must not be used to tune this release while calling them untouched.

To resume a saved checkpoint with exact optimizer/sampler state, use the same
command/config/runtime with a fresh output root and --resume ../training/step-N.
Use an actual zero-padded saved directory name. State preserves the best eligible
ancestor; never relabel a warm start or changed numerical runtime as exact resume.

The new targets can be regenerated from runtime/ with:

    python -m source_curriculum.app ../corpus ../fresh-targets \\
      --count 100000 --eval-count 2048 --seed 59377

For socket-denied stdlib-only replay from runtime/:

    python3 offline.py python3 -m mycin_session.app \\
      --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \\
      replay /absolute/private/extraction/results/rule-revision

Replay makes zero model calls and verifies the saved transformations/programs;
it does not prove the clinical correctness of an extraction or rulebook. Native
LR results are uncalibrated; drug doses are illustrative. Typed answers and rule
revisions demonstrate local correction with zero new model calls. The offline
socket filter is a narrow observation harness, not full OS confinement. Host
adapters declare effects; generated scoped interfaces and full native/transitive
effect analysis remain gaps. Review results/error-analysis.json and all raw and
grounded training/*test*.json predictions, including regressions. This combined
experiment cannot attribute changes separately to full coverage vs targeting.
"""
output = WORK / "full-million-cpu-training-kit-v1.zip"
inventory = {}


def add_bytes(archive, name, data):
    safe_name(name)
    if name in inventory:
        raise RuntimeError("duplicate archive artifact")
    archive.writestr(name, data)
    inventory[name] = {"bytes": len(data), "sha256": digest(data)}


with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for archive_path in (corpus_zip, replay_zip):
        with zipfile.ZipFile(archive_path) as source:
            for info in source.infolist():
                name = safe_name(info.filename)
                if name in inventory or info.is_dir() or info.file_size > 128 * 1024 * 1024:
                    raise RuntimeError("unexpected archive member")
                h = hashlib.sha256()
                count = 0
                with source.open(info) as data, z.open(name, "w", force_zip64=True) as dest:
                    while block := data.read(1024 * 1024):
                        count += len(block)
                        h.update(block)
                        dest.write(block)
                if count != info.file_size:
                    raise RuntimeError("source member length differs")
                inventory[name] = {"bytes": count, "sha256": h.hexdigest()}
    for filename, metadata in target["files"].items():
        data = raw(targets / safe_name(filename))
        if len(data) != metadata["bytes"] or digest(data) != metadata["sha256"]:
            raise RuntimeError("target shard differs from manifest")
        add_bytes(z, "targets/" + filename, data)
    add_bytes(z, "targets/manifest.json", target_raw)
    for name in ("catalog.json", "profile.json"):
        data = raw(targets / name)
        if digest(data) != target[name.removesuffix(".json") + "_sha256"]:
            raise RuntimeError("target catalog/profile differs from captured manifest")
        add_bytes(z, "targets/" + name, data)
    # A finished invocation-owned artifact tree is enumerated; live source code
    # is never swept into the release. Exclude only the large encoded cache.
    for path in sorted(TRAIN.rglob("*")):
        relative = path.relative_to(TRAIN)
        if path.is_symlink():
            raise RuntimeError("link in completed training tree")
        if "cache" not in relative.parts and path.is_file():
            add_bytes(z, "training/" + str(relative), raw(path))
    for name, data in parent.items():
        add_bytes(z, "parent-reader/" + name, data)
    add_bytes(z, "baseline-run/report.json", baseline_raw)
    add_bytes(z, "results/archive-validation.json", validation_raw)
    for name, identity in summary["clinical_source_pins"].items():
        data = raw(BASE.parent / "mycin-2026" / safe_name(name))
        if digest(data) != identity:
            raise RuntimeError("clinical asset changed after capture")
        add_bytes(z, "clinical-assets/" + name, data)
    for filename in ("full-million-start-v1.json", "full-million-preflight-v1.json",
                     "full-million-training-v1.log", "full-million-training-v1.resources",
                     "full-million-targets-generation-v1.log", "full-million-targets-generation-v1.resources",
                     "cache-preparation-validation-v1.json"):
        add_bytes(z, "provenance/" + filename, raw(WORK / filename))
    add_bytes(z, "README.md", readme.encode())
    add_bytes(z, "prepare-full-million-cache-v1.py", cache_producer)
    add_bytes(z, "package-full-million-training-v1.py", SELF)
    add_bytes(z, "provenance/training-kit-inventory.json", json.dumps(inventory, sort_keys=True, indent=2).encode())
with zipfile.ZipFile(output) as z:
    if z.testzip() is not None or set(z.namelist()) != set(inventory):
        raise RuntimeError("training ZIP CRC/inventory differs")
    for name, entry in inventory.items():
        with z.open(name) as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != entry["sha256"]:
                raise RuntimeError("training ZIP artifact identity differs")
if (Path(__file__).read_bytes() != SELF or raw(TRAIN / "report.json") != report_raw
        or raw(targets / "manifest.json") != target_raw
        or file_hash(replay_zip) != validation["archive_sha256"] or file_hash(corpus_zip) != EXPECTED_CORPUS):
    raise RuntimeError("package inputs changed during assembly")
record = {"path": str(output), "sha256": file_hash(output), "bytes": output.stat().st_size,
          "members": len(inventory), "producer_sha256": digest(SELF), "clinical_validation": False}
with (WORK / "full-million-training-kit-v1.json").open("x") as stream:
    stream.write(json.dumps(record, indent=2))
print(json.dumps(record), flush=True)
