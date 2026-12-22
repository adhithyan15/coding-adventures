"""Owned application: verify completed training, run fixed ADJ controls, archive.

This application receives only the already authorized local experiment roots.
It never changes data, training code, checkpoints or native binaries. Runtime
sources are captured from explicit allowlists before waiting for the run. The
clinical source adapter records only files actually requested by the existing
rulebook capture operation. File identity is not clinical validation.
"""

import argparse
import hashlib
import json
import subprocess
import zipfile
from collections import Counter
from pathlib import Path, PurePosixPath
from worker_completion_v2 import wait_dependencies, check_code as check_waiter_code

import core
from runtime import CODE_FILES, Native, read, write_files
from pointer import contract
from pointer.assets import Store
from pointer.experiment import extract
from pointer.model_assets import install_reader, load_reader
from synthetic_reader.app import check_loaded_code
from synthetic_reader.evaluate import summarize
from synthetic_reader.normalization import make_table, normalize
from source_curriculum.train import check_code
from layout_repair import app as repair
from mycin_session import app, knowledge
from mycin_session.domain import project

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
TRAIN = WORK / "layout-repair-reader-v2"
ROOT = WORK / "layout-repair-results-v2"
PRODUCER = read(Path(__file__))
def code_epoch():
    return {**check_code(), **repair.check_code()}


CODE = code_epoch()
SESSION_CODE = app.check_code()
EXPECTED_BINARIES = {
    "cli": "1487632ab56125760592591eef1028876b2871aefcb6f23170fef93522622fa0",
    "verify": "51d19f87ac0fe0931b139b7e1fd1a8abe9fcd2281b1dedc64d4eaa318a2d0fd7",
}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--preflight-only", action="store_true")
parser.add_argument("--after-pid", type=int, required=True)
parser.add_argument("--after-receipt", type=Path, action="append", required=True)
arguments = parser.parse_args()
if arguments.after_pid <= 1:
    raise RuntimeError("invalid bound training process")


def owned(path):
    """Reject links through parents as well as at the selected leaf."""
    if path.is_symlink() or any(p.is_symlink() for p in path.parents):
        raise RuntimeError("symlink in selected experiment input")
    return read(path)


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def safe_name(name):
    path = PurePosixPath(name)
    if path.is_absolute() or ".." in path.parts or "\\" in name or not name:
        raise RuntimeError("unsafe archive member")
    return name


allowed = set(CODE) | set(CODE_FILES)
allowed.update(str((BASE / "mycin_session" / n).resolve().relative_to(BASE)) for n in SESSION_CODE)
for folder, files in check_loaded_code().items():
    if isinstance(files, dict):
        allowed.update(folder + "/" + n for n in files)
allowed.update({
    "offline.py", "pointer/__init__.py", "pointer/requirements-train.txt",
    "pointer/required_capabilities.json", "mycin_session/required_capabilities.json",
    "mycin_session/README.md", "mycin_session/CLINICAL_REVIEW.md",
    "source_synth/refine.py", "source_synth/README.md", "source_synth/SOURCES.md",
    "source_synth/SYNTHEA_NOTICE.txt", "source_synth/required_capabilities.json",
    "source_curriculum/README.md", "source_curriculum/CHANGELOG.md",
    "layout_repair/README.md", "layout_repair/CHANGELOG.md",
    "synthetic_reader/README.md", "synthetic_reader/required_capabilities.json",
})
runtime = {safe_name(n): owned(BASE / n) for n in sorted(allowed)}
runtime_pins = {n: core.digest(raw) for n, raw in runtime.items()}
clinical = {}


def clinical_source(name):
    safe_name(name)
    raw = owned(BASE.parent / "mycin-2026" / name)
    if name in clinical and clinical[name] != raw:
        raise RuntimeError("clinical input changed during capture")
    clinical[name] = raw
    return raw


knowledge.capture(clinical_source, core.digest)
for name in (*app.FORMULARIES.values(), "diagnosis/organisms/identify.py"):
    clinical_source(name)
legacy_raw = clinical_source("treatment/antibiotics/cas/registry.json")
legacy = json.loads(legacy_raw)["root"]
if not isinstance(legacy, str) or len(legacy) != 16 or any(c not in "0123456789abcdef" for c in legacy):
    raise RuntimeError("unexpected legacy formulary identity")
clinical_source("treatment/antibiotics/cas/objects/" + legacy + ".json")
cache_producer = owned(WORK / "prepare-full-million-cache-v1.py")
start_raw = owned(WORK / "layout-repair-start-v2.json")
config_raw = owned(TRAIN / "config.json")
configuration = json.loads(config_raw)
start = json.loads(start_raw)
preflight_raw = owned(WORK / "layout-repair-preflight-v2.json")
preflight = json.loads(preflight_raw)
if (core.digest(preflight_raw) != start["preflight_sha256"] or configuration["plan"] != start["plan"]
        or configuration["plan"] != preflight["plan"] or configuration["runtime"] != preflight["runtime"]
        or configuration["parent_manifest_sha256"] != preflight["parent_manifest_sha256"]
        or configuration["parent_weights_sha256"] != preflight["parent_weights_sha256"]
        or configuration["base_manifest_sha256"] != preflight["base_manifest_sha256"]
        or configuration["target_manifest_sha256"] != preflight["target_manifest_sha256"]):
    raise RuntimeError("active training differs from recorded preflight plan/model/data/runtime")
if configuration["code"] != CODE:
    raise RuntimeError("producer runtime differs from active training")
binaries = BASE.parents[2] / "packages/rust/target/debug"
native = Native(binaries / "adj-lang-cli", binaries / "adj-verify")
if native.identity != EXPECTED_BINARIES:
    raise RuntimeError("native epoch differs from existing auditable cases")
if arguments.preflight_only:
    print(json.dumps({"stage": "preflight_passed", "runtime_files": len(runtime),
                      "clinical_source_files": len(clinical), "native_binaries": native.identity,
                      "producer_sha256": core.digest(PRODUCER)}), flush=True)
    raise SystemExit(0)

APPROVED_LAUNCHERS = {'79e2622c8cb5e13df0cd2bb47a1767211af2312a3f0fd5352be394a87f49f934', 'b21a343a8e50bf130cf570f927624e5347a3a4eaa161db081916e31cf6c2d7c9'}
WAITER_SHA = '76460552ee335de8c9d93c3c562123566116e75fc22c352c3dbdbc1877a8f575'
if check_waiter_code() != WAITER_SHA:
    raise RuntimeError("completion adapter differs from reviewed source")
WAITER_SOURCE = owned(WORK / "worker_completion_v2.py")
COMPLETION = wait_dependencies(WORK, arguments.after_receipt, {'train'}, APPROVED_LAUNCHERS)
report_raw = owned(TRAIN / "report.json")
report = json.loads(report_raw)
if (report.get("stage") != "complete" or report["run_config"] != configuration
        or report["last_step"] != 43750 or report["clinical_validation"] is not False
        or not report["selected_exposure"]["eligible"]
        or report["selected_exposure"]["original_unique"] != 1000000
        or report["selected_exposure"]["target_unique"] != 300000
        or report["exposure"] != json.loads(start_raw)["expected_final_exposure"]):
    raise RuntimeError("training did not complete the authorized full-coverage plan")
if code_epoch() != CODE or app.check_code() != SESSION_CODE:
    raise RuntimeError("implementation changed while waiting")
ROOT.mkdir(mode=0o700)
write_files(ROOT, {"captured-training-report.json": report_raw, "captured-start-record.json": start_raw})
selected = TRAIN / "selected-reader"
selected_raw = owned(selected / "manifest.json")
selected_weights = owned(selected / "weights.npz")
expected = report["evaluated_reader"]
if (core.digest(selected_raw) != expected["manifest_sha256"]
        or core.digest(selected_weights) != expected["weights_sha256"]):
    raise RuntimeError("reader differs from the actually evaluated selection")
store = Store(ROOT / "reader-cas")
reader = install_reader(store, selected, "mycin_research")
parameters, config, vocabulary, manifest, package = load_reader(store, reader)
if (package["manifest"] != expected["manifest_sha256"] or package["weights"] != expected["weights_sha256"]
        or manifest["training"]["exposure"] != report["selected_exposure"]
        or manifest["training"]["run_config"] != configuration):
    raise RuntimeError("CAS reader lineage differs from selected experiment")


def infer(source):
    return extract(parameters, config, vocabulary, source, report["selected_threshold"])


# Recompute every saved metric without running another model or editing labels.
# Attribute mismatches are counted only at exact spans; missing spans are separate.
recomputed, errors, spans, transitions, samples = {}, Counter(), Counter(), Counter(), []
all_strata = {}
for split in ("fresh_test", "exposed_old_test", "exposed_target_dev", "exposed_target_test"):
    by_name = {}
    for name in ("new", "parent"):
        for mode in ("raw", "grounded"):
            filename = split + "-" + name + "-" + mode + ".json"
            predictions = json.loads(owned(TRAIN / filename))
            if len(predictions) != (4096 if split == "fresh_test" else 2048):
                raise RuntimeError("incomplete test predictions")
            scores, strata = [], {}
            for record in predictions:
                row = record["record"]
                source = row["text"].encode()
                prediction = record["prediction"] if mode == "raw" else record["grounded"]
                score = contract.scores(source, row["items"], prediction)
                if score != record["score"]:
                    raise RuntimeError("saved prediction score cannot be reproduced")
                scores.append(score)
                strata.setdefault(row.get("evaluation_stratum", "original_grammar"), []).append(score)
                interpreted = core.validate(source, prediction)["items"]
                actual = {(p["span"]["start"], p["span"]["end"]): p for p in interpreted}
                gold = {(p["start"], p["end"]): p for p in row["items"]}
                label = split + ":" + name + ":" + mode
                spans[label + ":missing"] += len(set(gold) - set(actual))
                spans[label + ":extra"] += len(set(actual) - set(gold))
                for span in set(gold) & set(actual):
                    for attr in contract.ATTRIBUTES:
                        errors[label + ":" + attr] += gold[span][attr] != actual[span][attr]
                if split == "fresh_test" and name == "new" and mode == "grounded" and not score["exact"] and len(samples) < 20:
                    samples.append(record)
            metric = summarize(scores)
            published = report["comparisons"][split + ":" + name][mode]
            if any(published[k] != v for k, v in metric.items()):
                raise RuntimeError("recomputed metrics differ from training report")
            for stratum, values in strata.items():
                m = summarize(values)
                all_strata[label + ":" + stratum] = m
                if split == "fresh_test":
                    expected_stratum = report["comparisons"][split + ":" + name]["strata"][stratum][mode]
                    if any(expected_stratum[k] != v for k, v in m.items()):
                        raise RuntimeError("recomputed stratum differs")
            recomputed[label] = metric
            if mode == "grounded":
                by_name[name] = predictions
    for new, parent in zip(by_name["new"], by_name["parent"], strict=True):
        if new["record"] != parent["record"]:
            raise RuntimeError("comparators evaluated different examples")
        transitions[split + f":parent_{parent['score']['exact']}_new_{new['score']['exact']}"] += 1
analysis = {"clinical_validation": False, "model_calls": 0, "metrics": recomputed,
            "strata": all_strata, "attribute_mismatches_at_exact_spans": dict(errors), "unmatched_spans": dict(spans),
            "grounded_exact_note_transitions": dict(transitions), "first_twenty_fresh_grounded_failures": samples,
            "training_report_sha256": core.digest(report_raw)}
write_files(ROOT, {"error-analysis.json": core.canonical(analysis)})

catalog_path = BASE / "source_synth/catalog.json"
catalog = json.loads(runtime["source_synth/catalog.json"])
table = make_table(catalog)
controls = []
source_fixtures = json.loads(runtime["source_synth/development_cases.json"])["cases"]
repair_fixtures = [
    {"id": "metadata_current_fever", "text": "Chart of patient: fever; timing: now", "accepted": {"fever": "present"}},
    {"id": "metadata_family_history", "text": "Chart of mom: fever; timing: prior | patient | time=now | CSF GS neg",
     "accepted": {"csf_gram_stain": "negative"}},
]
for fixture in [*source_fixtures, *repair_fixtures]:
    source = fixture["text"].encode()
    raw, withheld = infer(source)
    grounded, normalization = normalize(source, raw, table)
    projection = project([{"id": fixture["id"], "interpretation": core.validate(source, grounded)}], catalog)
    actual = {k: v["value"] for k, v in projection["accepted"].items()}
    controls.append({**fixture, "raw": raw, "grounded": grounded, "withheld": withheld,
                     "normalization": normalization, "projection": projection, "actual": actual,
                     "observation_projection_matches": actual == fixture["accepted"]
                     and sorted(projection["conflicts"]) == fixture.get("conflicts", [])})
write_files(ROOT, {"development-controls.json": core.canonical(controls),
                   "profile.json": core.canonical({"age_band": "adult", "exclusions_complete": True,
                                                   "exclusions": [], "risks_complete": True, "risks": [],
                                                   "resistance_complete": True, "resistance": []})})
legacy_fixtures = json.loads(runtime["mycin_session/development_cases.json"])["cases"]
cases = []
for fixture in [source_fixtures[0], source_fixtures[4], *legacy_fixtures, *repair_fixtures]:
    note = ROOT / (fixture["id"] + ".txt")
    write_files(ROOT, {note.name: fixture["text"].encode()})
    result = app.create(note, ROOT / fixture["id"], selected, native,
                        clinical_root=BASE.parent / "mycin-2026",
                        domain_name=fixture.get("domain", "meningitis"),
                        profile_path=ROOT / "profile.json" if fixture["id"] in {"meningitis", "bacteremia", "dependency"} else None,
                        catalog_path=catalog_path, reader_mode="single_pass")
    if result["reader"] != reader:
        raise RuntimeError("native consultation used a different reader")
    actual = {k: v["value"] for k, v in result["projection"]["accepted"].items()}
    expected_projection = fixture.get("expected", fixture.get("accepted"))
    cases.append({"case": fixture["id"], "actual": actual, "expected": expected_projection,
                  "observation_projection_matches": actual == expected_projection,
                  "conflicts": result["projection"]["conflicts"], "model_calls": result["new_model_calls"],
                  "therapy_status": result["therapy"]["status"], "replay": app.replay(ROOT / fixture["id"], native)})
    print(json.dumps({"native_case": cases[-1]}), flush=True)
parent_report = json.loads(owned(ROOT / "bacteremia/report.json"))
question = next(q for q in parent_report["questions"] if q["field"] == "healthcare_associated")
write_files(ROOT, {"answer.txt": b"absent"})
child = app.extend(ROOT / "bacteremia", ROOT / "typed-followup", native,
                   note=ROOT / "answer.txt", question_id=question["id"])
revision = app.extend(ROOT / "dependency", ROOT / "rule-revision", native, revision="baseline")
if child["new_model_calls"] or revision["new_model_calls"]:
    raise RuntimeError("typed update or rule revision unexpectedly used a model")


def cold(runtime_root, case):
    command = ["/usr/bin/python3", str(runtime_root / "offline.py"), "/usr/bin/python3", "-m", "mycin_session.app",
               "--cli", str(native.paths["cli"]), "--verify", str(native.paths["verify"]), "replay", str(case)]
    completed = subprocess.run(command, cwd=runtime_root, capture_output=True, timeout=300)
    if completed.returncode:
        raise RuntimeError("cold replay failed: " + completed.stderr.decode()[:2000])
    result = json.loads(completed.stdout)
    if result["model_calls"] or result["neural_runtime_loaded"] or not result["replayed"]:
        raise RuntimeError("cold replay used a neural runtime or did not replay")
    return result


offline = {name: cold(BASE, ROOT / name) for name in ("conflicting_results", "rule-revision", "typed-followup", "metadata_current_fever")}
summary = {"clinical_validation": False, "reference_substitutions": 0, "reader": reader, "producer_completion": COMPLETION,
           "postprocessor_sha256": core.digest(PRODUCER), "training_report_sha256": core.digest(report_raw),
           "selected_reader": expected, "selected_exposure": report["selected_exposure"], "final_exposure": report["exposure"],
           "selected_step": report["selected_checkpoint"]["step"], "comparisons": report["comparisons"],
           "development_controls_matching_observation_projection": sum(c["observation_projection_matches"] for c in controls),
           "development_controls_total": len(controls), "native_controls": cases,
           "typed_followup_model_calls": child["new_model_calls"], "rule_revision_model_calls": revision["new_model_calls"],
           "offline_replay": offline, "packaged_runtime": runtime_pins,
           "clinical_source_pins": {n: core.digest(raw) for n, raw in clinical.items()},
           "native_binaries": native.identity,
           "scope": "controlled synthetic research and previously used development controls; not independent clinical validation"}
write_files(ROOT, {"summary.json": core.canonical(summary)})


def check_epoch():
    if (check_waiter_code() != WAITER_SHA or code_epoch() != CODE or app.check_code() != SESSION_CODE or read(Path(__file__)) != PRODUCER
            or owned(WORK / "layout-repair-start-v2.json") != start_raw
            or owned(WORK / "layout-repair-preflight-v2.json") != preflight_raw
            or owned(TRAIN / "report.json") != report_raw or owned(TRAIN / "config.json") != config_raw
            or owned(selected / "manifest.json") != selected_raw or owned(selected / "weights.npz") != selected_weights):
        raise RuntimeError("producer, runtime or selected inputs changed")
    for name, raw in runtime.items():
        if owned(BASE / name) != raw:
            raise RuntimeError("captured runtime changed")
    for name, raw in clinical.items():
        if owned(BASE.parent / "mycin-2026" / name) != raw:
            raise RuntimeError("captured clinical assets changed")


check_epoch()
kit = WORK / "layout-repair-reader-and-replay-v2.zip"
with zipfile.ZipFile(kit, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for path in sorted(ROOT.rglob("*")):
        if path.is_symlink():
            raise RuntimeError("link in owned result tree")
        if path.is_file():
            z.writestr(safe_name("results/" + str(path.relative_to(ROOT))), owned(path))
    z.writestr("reader/manifest.json", store.get(package["manifest"]))
    z.writestr("reader/weights.npz", store.get(package["weights"]))
    for name, raw in runtime.items():
        z.writestr("runtime/" + name, raw)
    z.writestr("finish-layout-repair-v2.py", PRODUCER)
    z.writestr("worker_completion_v2.py", WAITER_SOURCE)
with zipfile.ZipFile(kit) as z:
    if z.testzip() is not None or len(z.namelist()) != len(set(z.namelist())):
        raise RuntimeError("replay ZIP integrity failed")
    for name, raw in runtime.items():
        if z.read("runtime/" + name) != raw:
            raise RuntimeError("frozen archive runtime differs")
    if z.read("reader/manifest.json") != selected_raw or z.read("reader/weights.npz") != selected_weights:
        raise RuntimeError("archived reader differs")
    fresh = WORK / "layout-repair-extracted-validation-v2"
    fresh.mkdir(mode=0o700)
    if sum(i.file_size for i in z.infolist()) > 256 * 1024 * 1024:
        raise RuntimeError("replay ZIP extraction budget exceeded")
    for info in z.infolist():
        safe_name(info.filename)
        if (info.external_attr >> 16) & 0o170000 == 0o120000:
            raise RuntimeError("archive link rejected")
    z.extractall(fresh)
for name, raw in runtime.items():
    if owned(fresh / "runtime" / name) != raw:
        raise RuntimeError("extracted runtime differs")
extracted = {name: cold(fresh / "runtime", fresh / "results" / name) for name in ("conflicting_results", "rule-revision", "metadata_current_fever")}
validation = {"archive_sha256": file_hash(kit), "archive_bytes": kit.stat().st_size,
              "runtime_pins_verified": len(runtime), "cold_replays": extracted, "clinical_validation": False}
write_files(ROOT, {"archive-validation.json": core.canonical(validation)})
check_epoch()
print(json.dumps({"stage": "replay_complete", "kit": str(kit), "validation": validation,
                  "summary_sha256": core.digest(owned(ROOT / "summary.json"))}), flush=True)
