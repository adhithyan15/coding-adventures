"""Owned application: assemble the full-corpus curriculum reproduction kit.

Inputs are immutable completed experiment artifacts. The original corpus ZIP is
checked against its already published identity. The new replay ZIP pins its
producer/runtime. This application never modifies inputs or trains a model.
"""

import hashlib
import argparse
import json
import zipfile
from pathlib import Path, PurePosixPath
from worker_completion_v2 import wait_dependencies, check_code as check_waiter_code

WORK = Path("/workspace/medical-extractor-design")
BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
TRAIN = WORK / "layout-repair-reader-v2"
RESULTS = WORK / "layout-repair-results-v2"
SELF = Path(__file__).read_bytes()
EXPECTED_REPLAY_PRODUCER = "1604940f2b8599ff76df2b4683e415a63385411bb4e98b07b2cc49269e98da66"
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


APPROVED_LAUNCHERS = {'79e2622c8cb5e13df0cd2bb47a1767211af2312a3f0fd5352be394a87f49f934', 'b21a343a8e50bf130cf570f927624e5347a3a4eaa161db081916e31cf6c2d7c9'}
WAITER_SHA = '76460552ee335de8c9d93c3c562123566116e75fc22c352c3dbdbc1877a8f575'
if check_waiter_code() != WAITER_SHA:
    raise RuntimeError("completion adapter differs from reviewed source")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--after-receipt", type=Path, action="append", required=True)
arguments = parser.parse_args()
COMPLETION = wait_dependencies(WORK, arguments.after_receipt, {'finish'}, APPROVED_LAUNCHERS)
corpus_zip = selected(WORK / "source-million-corpus-v1.zip")
replay_zip = selected(WORK / "layout-repair-reader-and-replay-v2.zip")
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
parent = {n: raw(BASE / "evidence/full-million-curriculum-v1/reader" / n) for n in ("manifest.json", "weights.npz")}
configuration = report["run_config"]
if (digest(parent["manifest.json"]) != configuration["parent_manifest_sha256"]
        or digest(parent["weights.npz"]) != configuration["parent_weights_sha256"]):
    raise RuntimeError("packaged parent differs from warm-start lineage")
baseline_raw = raw(WORK / "source-million-reader-v1/report.json")
if digest(baseline_raw) != configuration["base_cache"]["report_sha256"]:
    raise RuntimeError("baseline cache authority differs")
cache_authority = {n: raw(BASE / "evidence/source-million-v1/reader" / n) for n in ("manifest.json", "weights.npz")}
if digest(cache_authority["weights.npz"]) != json.loads(baseline_raw)["selected_checkpoint"]["weights_sha256"]:
    raise RuntimeError("cache authority reader differs from original report")
cache_producer = raw(WORK / "prepare-full-million-cache-v1.py")
if digest(cache_producer) != EXPECTED_CACHE_PRODUCER:
    raise RuntimeError("cache producer differs from tested implementation")
targets = WORK / "layout-repair-targets-v2"
target_raw = raw(targets / "manifest.json")
target = json.loads(target_raw)
if digest(target_raw) != configuration["target_manifest_sha256"]:
    raise RuntimeError("target corpus identity differs from training")
prior_raw = raw(targets / "prior-holdouts/manifest.json")
if digest(prior_raw) != target["prior_manifest_sha256"]:
    raise RuntimeError("prior holdout authority differs")
prior = json.loads(prior_raw)
prior_train = {n: e for n, e in prior["files"].items() if e["split"] == "train"}
if any(target["files"].get(n) != e for n, e in prior_train.items()):
    raise RuntimeError("retained prior training entries differ")


readme = "# Metadata-layout repair v2: CPU research kit\n\nThis kit includes the original million notes and 300,000 targets (100,000 exact\nretained TRAIN plus 200,000 new repair notes), fresh dev/test, previous excluded\nholdouts, licences, all new checkpoints/optimizer state, exact v1 parent/v2\nselected readers, original cache-authority reader, frozen code and native cases.\nClinical labels/rules are assistant authored and unreviewed. Scope remains 58\nconcepts and 128 UTF-8 bytes per event; no independent clinical/frontier claim.\n\nUse umask 077 and a fresh private extraction. Python 3.12.14 and the exact numeric\nversions/config in training/config.json are required for measured exact resume.\nOther CPUs/OSes may not produce identical training bytes. Install numerical\nrequirements only in your own reviewed virtual environment. Native binaries\nare not bundled; existing cases pin exact Linux binary hashes. Other builds\nrequire new case epochs. The repository's numerical admission review remains.\n\nFrom runtime/, rebuild the original cache using ITS authority reader, which is\nseparate from the v1 reader used to warm-start this update:\n\n    PYTHONPATH=. OPENBLAS_NUM_THREADS=1 python ../prepare-full-million-cache-v1.py \\\n      ../corpus ../baseline-run/report.json ../cache-authority-reader ../prepared-base-run\n\nThis uses zero model calls and must reproduce all nine original signed-cache hashes.\nThen reproduce the update into a fresh root:\n\n    JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \\\n      XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \\\n      python -m layout_repair.train ../corpus ../targets ../prepared-base-run \\\n      ../parent-reader ../new-training --allow-assistant-synthetic \\\n      --checkpoint-every 5000 --seed 104729\n\nThe schedule covers 1,300,000 unique notes before selection, then 100,000 balanced\nrehearsal draws: 43,750 updates at batch 32. Warm start resets AdamW. Exact resume\nuses the same command/config/runtime with --resume ../training/step-N and a\nfresh output root; use the actual zero-padded saved directory name. Selection\nremembers the best eligible ancestor. Different data/software/runtime is a new\nexperiment, not an exact optimizer continuation.\n\nThe complete prior-targets/ directory is separate from the intentionally\npartial targets/prior-holdouts/ exclusion directory. Regenerate the new target\ncorpus from runtime/ into a fresh private root with:\n\n    python -m layout_repair.app ../corpus ../prior-targets ../fresh-targets \\\n      --count 200000 --eval-count 2048 --test-count 4096 --seed 91673\n\nAll retained prior TRAIN payloads are exact old bytes; copying them for data\nregeneration does not add another training pass or increase the training count.\n\nOld dev/test are explicitly exposed regressions. Fresh dev/test were frozen\nbefore gradients, with seen-layout, novel-composed-layout and original-grammar\nstrata. All predictions and failures are retained; inspect each stratum and the\nmetadata cases, not only aggregate F1. Whole-clause byte validity and replay\nagreement do not establish correct interpretation or medical truth. Typing an\nanswer or revising a rulebook uses zero new model calls; those supplied answers\nand profiles are not findings inferred from source prose. Clinical likelihood\nratios remain uncalibrated, doses illustrative, and the observed socket-denial\nharness does not prove full OS confinement. Capability/transitive analysis gaps\nremain declared. This is one seeded combined data intervention.\n\nFor fresh stdlib-only replay from runtime/:\n\n    python3 offline.py python3 -m mycin_session.app \\\n      --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \\\n      replay /absolute/private/extraction/results/metadata_current_fever\n"
output = WORK / "layout-repair-cpu-training-kit-v2.zip"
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
        if filename in prior_train:
            add_bytes(z, "prior-targets/" + filename, data)
    add_bytes(z, "targets/prior-holdouts/manifest.json", prior_raw)
    add_bytes(z, "prior-targets/manifest.json", prior_raw)
    for filename, metadata in prior["files"].items():
        if metadata["split"] != "train":
            data = raw(targets / "prior-holdouts" / safe_name(filename))
            if len(data) != metadata["bytes"] or digest(data) != metadata["sha256"]:
                raise RuntimeError("prior holdout differs from captured authority")
            add_bytes(z, "targets/prior-holdouts/" + filename, data)
            add_bytes(z, "prior-targets/" + filename, data)
    for name in ("catalog.json", "profile.json"):
        data = raw(targets / "prior-holdouts" / name)
        if digest(data) != prior[name.removesuffix(".json") + "_sha256"]:
            raise RuntimeError("prior holdout catalog/profile differs")
        add_bytes(z, "targets/prior-holdouts/" + name, data)
        add_bytes(z, "prior-targets/" + name, data)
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
    for name, data in cache_authority.items():
        add_bytes(z, "cache-authority-reader/" + name, data)
    add_bytes(z, "baseline-run/report.json", baseline_raw)
    add_bytes(z, "results/archive-validation.json", validation_raw)
    for name, identity in summary["clinical_source_pins"].items():
        data = raw(BASE.parent / "mycin-2026" / safe_name(name))
        if digest(data) != identity:
            raise RuntimeError("clinical asset changed after capture")
        add_bytes(z, "clinical-assets/" + name, data)
    for filename in ("layout-repair-start-v2.json", "layout-repair-preflight-v2.json",
                     "layout-repair-training-v2.log", "layout-repair-training-v2.resources",
                     "layout-repair-generation-v2.log", "layout-repair-generation-v2.resources",
                     "cache-preparation-validation-v1.json"):
        add_bytes(z, "provenance/" + filename, raw(WORK / filename))
    add_bytes(z, "README.md", readme.encode())
    add_bytes(z, "prepare-full-million-cache-v1.py", cache_producer)
    add_bytes(z, "package-layout-repair-training-v2.py", SELF)
    add_bytes(z, "provenance/training-kit-inventory.json", json.dumps(inventory, sort_keys=True, indent=2).encode())
with zipfile.ZipFile(output) as z:
    if z.testzip() is not None or set(z.namelist()) != set(inventory):
        raise RuntimeError("training ZIP CRC/inventory differs")
    for name, entry in inventory.items():
        with z.open(name) as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != entry["sha256"]:
                raise RuntimeError("training ZIP artifact identity differs")
if (check_waiter_code() != WAITER_SHA or Path(__file__).read_bytes() != SELF or raw(TRAIN / "report.json") != report_raw
        or raw(targets / "manifest.json") != target_raw or raw(targets / "prior-holdouts/manifest.json") != prior_raw
        or file_hash(replay_zip) != validation["archive_sha256"] or file_hash(corpus_zip) != EXPECTED_CORPUS):
    raise RuntimeError("package inputs changed during assembly")
record = {"path": str(output), "sha256": file_hash(output), "bytes": output.stat().st_size,
          "members": len(inventory), "producer_sha256": digest(SELF), "producer_completion": COMPLETION, "clinical_validation": False}
with (WORK / "layout-repair-training-kit-v2.json").open("x") as stream:
    stream.write(json.dumps(record, indent=2))
print(json.dumps(record), flush=True)
