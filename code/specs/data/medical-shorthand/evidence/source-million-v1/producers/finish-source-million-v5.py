"""Assemble measured CPU results after training; never substitute reference output.

The optional method was fixed on development data before this test is read.
Full-test predictions, failures, intermediate clauses and actual calls survive.
This is an explicit local filesystem/process application, not a reusable core.
"""

import json
import subprocess
import time
import zipfile
from pathlib import Path

import core
from runtime import CODE_FILES, Native, read, write_files
from pointer import contract
from pointer.assets import Store
from pointer.model_assets import install_reader, load_reader
from pointer.experiment import extract
from synthetic_reader.evaluate import summarize
from synthetic_reader.normalization import make_table, normalize
from source_synth.app import check_code as source_code, load, rows
from source_synth.refine import refine
from synthetic_reader.app import check_loaded_code
from mycin_session import app as consultation
from mycin_session.domain import project

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
SELF = core.digest(read(Path(__file__)))
CODE = consultation.check_code()
TRAIN = WORK / "source-million-reader-v1"
allowed = set(source_code()) | set(CODE_FILES)
allowed.update(str(Path("mycin_session") / name) for name in CODE)
synthetic_code = check_loaded_code()
for folder in ("synthetic_reader", "pointer"):
    allowed.update(folder + "/" + name for name in synthetic_code[folder])
allowed.update(
    {
        "offline.py",
        "pointer/__init__.py",
        "pointer/requirements-train.txt",
        "synthetic_reader/README.md",
        "mycin_session/README.md",
        "mycin_session/CLINICAL_REVIEW.md",
        "source_synth/refine.py",
        "source_synth/README.md",
        "source_synth/SOURCES.md",
        "source_synth/SYNTHEA_NOTICE.txt",
        "source_synth/required_capabilities.json",
        "mycin_session/required_capabilities.json",
        "pointer/required_capabilities.json",
        "synthetic_reader/required_capabilities.json",
    }
)
runtime_snapshot = {}
for name in sorted(allowed):
    candidate = BASE / name
    if candidate.is_symlink() or any(p.is_symlink() for p in candidate.parents):
        raise RuntimeError("symlink in explicit runtime allowlist")
    path = candidate.resolve(strict=True)
    relative = str(path.relative_to(BASE))
    runtime_snapshot[relative] = read(path)
runtime_pins = {name: core.digest(raw) for name, raw in runtime_snapshot.items()}

while Path("/proc/88175").exists():
    time.sleep(15)
if not (TRAIN / "report.json").is_file():
    raise RuntimeError("training ended without a final report; inspect its log")
report_raw = read(TRAIN / "report.json")
report_identity = core.digest(report_raw)
report = json.loads(report_raw)
if report["clinical_validation"] is not False or report["steps"] != 12000:
    raise RuntimeError("unexpected training completion record")
choice = report["selected_checkpoint"]
if choice["path"] != f"step-{choice['step']:09d}":
    raise RuntimeError("unexpected selected checkpoint path")
selected = TRAIN / choice["path"]
root = WORK / "source-million-results-v1"
root.mkdir(mode=0o700)
store = Store(root / "reader-cas")
reader = install_reader(store, selected, "mycin_research")
p, config, vocabulary, manifest, package = load_reader(store, reader)
if (
    manifest["weights_sha256"] != choice["weights_sha256"]
    or manifest["training"]["steps"] != choice["step"]
    or manifest["training"]["selected_threshold"] != report["selected_threshold"]
):
    raise RuntimeError("selected reader metadata does not match development choice")
catalog_path = BASE / "source_synth/catalog.json"
catalog = json.loads(read(catalog_path))
table = make_table(catalog)
threshold = report["selected_threshold"]


def infer(source):
    return extract(p, config, vocabulary, source, threshold)


dataset = WORK / "source-million-corpus-v1"
dataset_raw = read(dataset / "manifest.json")
dataset_identity = core.digest(dataset_raw)
dataset_manifest, dataset_catalog, cues = load(dataset, manifest_raw=dataset_raw)
if (
    dataset_identity != report["dataset"]["manifest_sha256"]
    or dataset_identity != manifest["training"]["dataset"]["manifest_sha256"]
):
    raise RuntimeError("evaluation corpus differs from the selected training corpus")
if dataset_catalog != catalog:
    raise RuntimeError("evaluation catalog differs from installed catalog")
write_files(
    root,
    {
        "captured-training-report.json": report_raw,
        "captured-corpus-manifest.json": dataset_raw,
    },
)
started = time.perf_counter()
predictions = []
for row in rows(dataset, dataset_manifest, catalog, cues, "test"):
    source = row["text"].encode()
    first, withheld = infer(source)
    refined, trace = refine(source, first, infer)
    grounded, normalization = normalize(source, refined, table)
    predictions.append(
        {
            "record": row,
            "first_pass": first,
            "first_withheld": withheld,
            "refined": refined,
            "trace": trace,
            "grounded": grounded,
            "normalization": normalization,
            "raw_score": contract.scores(source, row["items"], refined),
            "grounded_score": contract.scores(source, row["items"], grounded),
        }
    )
    if len(predictions) % 256 == 0:
        print(json.dumps({"optional_test_records": len(predictions)}), flush=True)
optional = {
    "method": "clause_refine",
    "selected_by": "unchanged primary single-pass dev selection",
    "reader": reader,
    "dataset_manifest_sha256": dataset_identity,
    "training_report_sha256": report_identity,
    "clinical_validation": False,
    "reference_substitutions": 0,
    "raw": summarize([x["raw_score"] for x in predictions]),
    "cpu_grounded": summarize([x["grounded_score"] for x in predictions]),
    "model_calls": sum(x["trace"]["model_calls"] for x in predictions),
    "seconds": time.perf_counter() - started,
    "scope": "post-hoc development-designed method on controlled synthetic test; not clinical validation",
}
write_files(
    root,
    {
        "optional-test-report.json": core.canonical(optional),
        "optional-test-predictions.json": core.canonical(predictions),
    },
)

fixtures = json.loads(read(BASE / "source_synth/development_cases.json"))["cases"]
controls = []
for fixture in fixtures:
    source = fixture["text"].encode()
    first, withheld = infer(source)
    refined, trace = refine(source, first, infer)
    variants = {}
    for mode, raw in (("single_pass", first), ("clause_refine", refined)):
        grounded, normalization = normalize(source, raw, table)
        projection = project(
            [{"id": fixture["id"], "interpretation": core.validate(source, grounded)}],
            catalog,
        )
        actual = {k: v["value"] for k, v in projection["accepted"].items()}
        variants[mode] = {
            "actual": actual,
            "raw": raw,
            "grounded": grounded,
            "normalization": normalization,
            "projection": projection,
            "observation_projection_matches": actual == fixture["accepted"]
            and sorted(projection["conflicts"]) == fixture.get("conflicts", []),
        }
    controls.append(
        {**fixture, "variants": variants, "first_withheld": withheld, "trace": trace}
    )
write_files(root, {"development-controls.json": core.canonical(controls)})

binaries = BASE.parents[2] / "packages/rust/target/debug"
native = Native(binaries / "adj-lang-cli", binaries / "adj-verify")
cases = []
# Fixed demonstration choices, not filtered by success against expected findings.
for index, mode in ((0, "single_pass"), (4, "clause_refine")):
    fixture = fixtures[index]
    note = root / (fixture["id"] + ".txt")
    write_files(root, {note.name: fixture["text"].encode()})
    destination = root / fixture["id"]
    result = consultation.create(
        note,
        destination,
        selected,
        native,
        clinical_root=BASE.parent / "mycin-2026",
        catalog_path=catalog_path,
        reader_mode=mode,
    )
    if result["reader"] != reader:
        raise RuntimeError("native case did not use the captured selected checkpoint")
    repeated = consultation.replay(destination, native)
    cases.append(
        {
            "case": fixture["id"],
            "reader_mode": mode,
            "model_calls": result["new_model_calls"],
            "replay": repeated,
        }
    )
    print(json.dumps(cases[-1]), flush=True)

command = [
    "/usr/bin/python3",
    str(BASE / "offline.py"),
    "/usr/bin/python3",
    "-m",
    "mycin_session.app",
    "--cli",
    str(native.paths["cli"]),
    "--verify",
    str(native.paths["verify"]),
    "replay",
    str(root / fixtures[4]["id"]),
]
cold = subprocess.run(command, cwd=BASE, capture_output=True, check=True, timeout=240)
offline = json.loads(cold.stdout)
if offline["model_calls"] or offline["neural_runtime_loaded"]:
    raise RuntimeError("offline replay used a model runtime")
summary = {
    "clinical_validation": False,
    "reference_output_substitutions": 0,
    "reader": reader,
    "selected_checkpoint": choice,
    "run_examples_seen": report["examples_seen"],
    "selected_checkpoint_examples_seen": manifest["training"]["examples_seen"],
    "controls_matching_observation_projection": {
        mode: sum(
            x["variants"][mode]["observation_projection_matches"] for x in controls
        )
        for mode in ("single_pass", "clause_refine")
    },
    "controls_total": len(controls),
    "cases": cases,
    "offline_replay": offline,
    "postprocessor_sha256": SELF,
    "dataset_manifest_sha256": dataset_identity,
    "training_report_sha256": report_identity,
    "packaged_runtime": runtime_pins,
    "raw_test": report["raw_test"],
    "cpu_grounded_test": report["cpu_grounded_test"],
    "parent_raw_test": report["parent_raw_test"],
    "parent_cpu_grounded_test": report["parent_cpu_grounded_test"],
    "optional_test": optional,
}
write_files(root, {"summary.json": core.canonical(summary)})
readme = """# Source-million CPU reader and replay kit

Research only: synthetic intended labels and draft clinical rules are unconfirmed.
Selected reader is a development-selected inference checkpoint, not the full
run's final weights. See training/report.json for both update exposure counts.
Optional clause rereading was designed using development data; its test report
is separate. Controls test active-observation projection, not full parse accuracy.

Extract under a fresh private directory with umask 077. The separate source
corpus ZIP contains the million training notes and held-out sets, source licenses
and attribution. No private patient data or external-model calls were used.

Replay requires Python stdlib and the exact two Linux binaries recorded in
each results/*/manifest.json. Binaries are not bundled; on a different binary
epoch create a fresh session, never relabel an old record. From runtime:

    python3 offline.py python3 -m mycin_session.app --cli /path/to/adj-lang-cli --verify /path/to/adj-verify replay ../results/scope-history

Inspect results/summary.json for the actual case directory names if different.
All cases retain bytes, source imports, reader weights, raw interpretations,
normalization, optional candidates, ADJ programs, native outputs and proofs.
Replay rechecks the computation and recorded transformation, not medical truth
or the correctness of neural inference. New inference needs NumPy; training uses
the pinned runtime/pointer/requirements-train.txt and CPU JAX. No Mac performance
has been measured. Full test predictions include failures without filtering.
"""
# Use the actual fixed case name in the executable example.
readme = readme.replace("results/scope-history", "results/" + fixtures[4]["id"])
write_files(root, {"KIT_README.md": readme.encode()})
if consultation.check_code() != CODE or core.digest(read(Path(__file__))) != SELF:
    raise RuntimeError("postprocessor/runtime changed during execution")

kit = WORK / "source-million-reader-and-replay-v1.zip"
with zipfile.ZipFile(kit, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for folder, prefix in ((root, "results"),):
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                if path.is_symlink():
                    raise RuntimeError("symlink in owned result tree")
                z.write(path, str(Path(prefix) / path.relative_to(folder)))
    z.writestr("reader/manifest.json", store.get(package["manifest"]))
    z.writestr("reader/weights.npz", store.get(package["weights"]))
    for name in (
        "report.json",
        "test-predictions.json",
        "raw-test-predictions.json",
        "initialization.json",
        "dataset.json",
        "starting-dev.json",
        "cache-hashes.json",
    ):
        if name == "report.json":
            z.writestr("training/" + name, report_raw)
        elif name == "dataset.json":
            z.writestr("training/" + name, dataset_raw)
        else:
            if (TRAIN / name).is_symlink():
                raise RuntimeError("symlink in training artifacts")
            z.write(TRAIN / name, "training/" + name)
    for name in ("environment.json", "generation.resources", "training.resources"):
        z.write(WORK / "diverse-source-survey-v1" / name, "training/" + name)
    for name, raw in sorted(runtime_snapshot.items()):
        z.writestr("runtime/" + name, raw)
    z.write(Path(__file__), "finish-source-million-v5.py")
with zipfile.ZipFile(kit) as z:
    if z.testzip() is not None:
        raise RuntimeError("reader/replay ZIP integrity failed")
    for name, identity in runtime_pins.items():
        if core.digest(z.read("runtime/" + name)) != identity:
            raise RuntimeError("archived runtime differs from captured epoch")
    for name, identity in CODE.items():
        relative = str((BASE / "mycin_session" / name).resolve().relative_to(BASE))
        if core.digest(z.read("runtime/" + relative)) != identity:
            raise RuntimeError("archived replay code differs from case pins")
    if (
        core.digest(z.read("reader/manifest.json")) != package["manifest"]
        or core.digest(z.read("reader/weights.npz")) != package["weights"]
        or core.digest(z.read("training/report.json")) != report_identity
        or core.digest(z.read("training/dataset.json")) != dataset_identity
    ):
        raise RuntimeError("archived reader or dataset/report provenance differs")
print(
    json.dumps({"summary": summary, "kit": str(kit), "kit_bytes": kit.stat().st_size}),
    flush=True,
)
