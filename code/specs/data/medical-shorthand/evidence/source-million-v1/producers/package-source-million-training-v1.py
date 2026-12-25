"""Combine two verified owned archives and the exact original warm-start reader."""

import hashlib
import json
import shutil
import zipfile
from pathlib import Path, PurePosixPath

WORK = Path("/workspace/medical-extractor-design")
BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


corpus = WORK / "source-million-corpus-v1.zip"
replay = WORK / "source-million-reader-and-replay-v1.zip"
for path in (corpus, replay):
    if path.is_symlink() or not path.is_file():
        raise RuntimeError("package input must be an owned regular archive")
with corpus.open("rb") as stream:
    if (
        hashlib.file_digest(stream, "sha256").hexdigest()
        != "a14043652b88647447e55372e6fd396a8b3f0a74127387b68356444fa67fbec0"
    ):
        raise RuntimeError("completed source corpus archive differs")
with zipfile.ZipFile(replay) as z:
    summary = json.loads(z.read("results/summary.json"))
    report_raw = z.read("training/report.json")
    if digest(report_raw) != summary["training_report_sha256"]:
        raise RuntimeError("replay archive training report differs")
    if (
        summary["postprocessor_sha256"]
        != "2f4a85e97ee83d5529a50c228d87bcc8814575d1f6c023588113e7c2402360fa"
    ):
        raise RuntimeError("unapproved replay archive producer")
    for name, identity in summary["packaged_runtime"].items():
        if digest(z.read("runtime/" + name)) != identity:
            raise RuntimeError("frozen runtime differs from its reviewed pins")
    report = json.loads(report_raw)
parent = {}
for filename, key in (
    ("manifest.json", "manifest_sha256"),
    ("weights.npz", "weights_sha256"),
):
    path = BASE / "evidence/mycin-session-v1/reader" / filename
    if path.is_symlink():
        raise RuntimeError("unexpected parent reader symlink")
    raw = path.read_bytes()
    if digest(raw) != report["initialization"][key]:
        raise RuntimeError("original warm-start checkpoint differs")
    parent["parent-reader/" + filename] = raw

readme = """# Reproduce the source-million CPU adaptation

This bundle contains the complete million-note corpus (plus 2,048 dev and 2,048
test notes), licensed source bank/NOTICE/attribution, frozen code, original parent
reader, selected new reader, test predictions and replay cases. It contains no
private patient records. All intended labels and clinical rulebooks remain
unconfirmed research. Source diversity is controlled wording, not broad medical
coverage. It uses 58 MYCIN concepts and at most 128 UTF-8 bytes per input event.

Extract into a fresh private directory using umask 077. Use Python 3.12 and a
fresh virtual environment; install runtime/pointer/requirements-train.txt.
From runtime/ run, choosing a fresh output path:

    JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \\
      XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \\
      python -m source_synth.train ../corpus ../fresh-training ../parent-reader \\
      --steps 12000 --batch-size 32 --checkpoint-every 2000 --seed 7241 \\
      --allow-assistant-synthetic

Exact floating point results may vary by CPU/runtime. training/environment.json
records the measured Linux environment; neither Mac hardware nor Metal was
benchmarked. CPU training is supported; automatic distributed training and exact
optimizer resume are not implemented. Existing checkpoints contain inference
weights, and each warm start resets AdamW. To consume all million training
examples, plan a separate longer run and record its distinct-example exposure.

To generate another corpus, from runtime/ run:

    python -m source_synth.app ../fresh-corpus --count 1000000 --eval-count 2048 --seed 42719

Training uses development checkpoint/threshold selection before final test.
Optional clause rereading has a separate test report and additional model passes;
do not tune on those test predictions and then call them an untouched holdout.
The selected deployed checkpoint may precede the final update. See the full
training/report.json and reader/manifest.json for their different exposure counts.

New local inference needs NumPy. Native ADJ reasoning/replay additionally needs
the two native executables. They are not bundled: existing cases require the
exact Linux binary hashes recorded in their manifests. On a Mac or a different
build, compile the repository's native targets and create a fresh case epoch.
CPU case replay uses stdlib only, without loading neural libraries or calling a
model; Linux offline.py additionally denies socket syscalls. This is not complete
OS confinement. results/KIT_README.md describes the replay examples.
"""
output = WORK / "source-million-cpu-training-kit-v1.zip"
inventory = {}
with zipfile.ZipFile(
    output, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6
) as target:
    for archive_path in (corpus, replay):
        with zipfile.ZipFile(archive_path) as source:
            for info in source.infolist():
                relative = PurePosixPath(info.filename)
                if (
                    relative.is_absolute()
                    or ".." in relative.parts
                    or "\\" in info.filename
                    or info.filename in inventory
                    or info.is_dir()
                    or info.file_size > 128 * 1024 * 1024
                ):
                    raise RuntimeError("unexpected archive member")
                inventory[info.filename] = info.file_size
                with (
                    source.open(info) as data,
                    target.open(info.filename, "w", force_zip64=True) as dest,
                ):
                    shutil.copyfileobj(data, dest, length=1024 * 1024)
    for name, raw in {
        **parent,
        "training/hardware.json": (
            WORK / "diverse-source-survey-v1/hardware.json"
        ).read_bytes(),
        "README.md": readme.encode(),
        "package-source-million-training-v1.py": Path(__file__).read_bytes(),
    }.items():
        if name in inventory:
            raise RuntimeError("duplicate explicit package artifact")
        target.writestr(name, raw)
        inventory[name] = len(raw)
with zipfile.ZipFile(output) as z:
    if z.testzip() is not None or set(z.namelist()) != set(inventory):
        raise RuntimeError("training ZIP inventory/CRC differs")
    for name, raw in parent.items():
        if z.read(name) != raw:
            raise RuntimeError("training ZIP parent reader differs")
with output.open("rb") as stream:
    identity = hashlib.file_digest(stream, "sha256").hexdigest()
print(
    json.dumps(
        {
            "path": str(output),
            "bytes": output.stat().st_size,
            "sha256": identity,
            "members": len(inventory),
        }
    ),
    flush=True,
)
