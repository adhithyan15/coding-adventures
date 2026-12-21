"""Fixed legacy development cases with the newly selected reader, no gold injection."""

import json
import subprocess
import time
import zipfile
from pathlib import Path

import core
from runtime import Native, read, write_files
from mycin_session import app

BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
WORK = Path("/workspace/medical-extractor-design")
CODE = app.check_code()
SELF = core.digest(read(Path(__file__)))
while not (WORK / "source-million-results-v1/summary.json").is_file():
    if (
        not Path("/proc/88175").exists()
        and not (WORK / "source-million-reader-v1/report.json").is_file()
    ):
        raise RuntimeError("training failed before final selection")
    time.sleep(15)
summary_raw = read(WORK / "source-million-results-v1/summary.json")
summary = json.loads(summary_raw)
EXPECTED_PRODUCER = "2f4a85e97ee83d5529a50c228d87bcc8814575d1f6c023588113e7c2402360fa"
if summary["postprocessor_sha256"] != EXPECTED_PRODUCER:
    raise RuntimeError("showcase did not receive the approved v5 producer summary")
for name, identity in CODE.items():
    relative = str((BASE / "mycin_session" / name).resolve().relative_to(BASE))
    if summary["packaged_runtime"][relative] != identity:
        raise RuntimeError("showcase runtime differs from the advertised v5 runtime")
report_raw = read(WORK / "source-million-reader-v1/report.json")
if core.digest(report_raw) != summary["training_report_sha256"]:
    raise RuntimeError("training report changed")
report = json.loads(report_raw)
choice = report["selected_checkpoint"]
if choice["path"] != f"step-{choice['step']:09d}":
    raise RuntimeError("invalid selected checkpoint path")
selected = WORK / "source-million-reader-v1" / choice["path"]
binaries = BASE.parents[2] / "packages/rust/target/debug"
native = Native(binaries / "adj-lang-cli", binaries / "adj-verify")
root = WORK / "source-million-mycin-showcase-v1"
root.mkdir(mode=0o700)
fixtures_raw = read(BASE / "mycin_session/development_cases.json")
fixtures = json.loads(fixtures_raw)["cases"]
write_files(
    root,
    {
        "fixtures.json": fixtures_raw,
        "selected-run-summary.json": summary_raw,
        "profile.json": core.canonical(
            {
                "age_band": "adult",
                "exclusions_complete": True,
                "exclusions": [],
                "risks_complete": True,
                "risks": [],
                "resistance_complete": True,
                "resistance": [],
            }
        ),
    },
)
results = []
for fixture in fixtures:
    note = root / (fixture["id"] + ".txt")
    write_files(root, {note.name: fixture["text"].encode()})
    result = app.create(
        note,
        root / fixture["id"],
        selected,
        native,
        clinical_root=BASE.parent / "mycin-2026",
        domain_name=fixture["domain"],
        profile_path=root / "profile.json"
        if fixture["id"] in {"meningitis", "bacteremia", "dependency"}
        else None,
        catalog_path=BASE / "source_synth/catalog.json",
        reader_mode="single_pass",
    )
    if result["reader"] != summary["reader"]:
        raise RuntimeError("showcase reader differs from the selected captured reader")
    actual = {k: v["value"] for k, v in result["projection"]["accepted"].items()}
    results.append(
        {
            "case": fixture["id"],
            "expected": fixture["expected"],
            "actual": actual,
            "observation_projection_matches": actual == fixture["expected"],
            "model_calls": result["new_model_calls"],
            "therapy_status": result["therapy"]["status"],
        }
    )
    print(json.dumps(results[-1]), flush=True)

# A question and answer are chosen by field identity, never expected diagnosis.
parent = root / "bacteremia"
parent_report = json.loads(read(parent / "report.json"))
question = next(
    q for q in parent_report["questions"] if q["field"] == "healthcare_associated"
)
write_files(root, {"answer.txt": b"absent"})
child = app.extend(
    parent,
    root / "typed-followup",
    native,
    note=root / "answer.txt",
    question_id=question["id"],
)
revised = app.extend(
    root / "dependency", root / "rule-revision", native, revision="baseline"
)
if child["new_model_calls"] != 0 or revised["new_model_calls"] != 0:
    raise RuntimeError("typed followup or rule revision unexpectedly called a reader")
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
    str(root / "rule-revision"),
]
cold = json.loads(
    subprocess.run(
        command, cwd=BASE, check=True, capture_output=True, timeout=240
    ).stdout
)
if cold["model_calls"] or cold["neural_runtime_loaded"]:
    raise RuntimeError("cold replay loaded a neural runtime")
final = {
    "clinical_validation": False,
    "reference_substitutions": 0,
    "reader": summary["reader"],
    "training_report_sha256": core.digest(report_raw),
    "selected_run_summary_sha256": core.digest(summary_raw),
    "expected_v5_producer_sha256": EXPECTED_PRODUCER,
    "postprocessor_sha256": SELF,
    "controls": results,
    "observation_projection_matches": sum(
        x["observation_projection_matches"] for x in results
    ),
    "typed_followup_model_calls": child["new_model_calls"],
    "rule_revision_model_calls": revised["new_model_calls"],
    "offline_replay": cold,
    "scope": "previously used synthetic development controls, not independent clinical tests",
}
write_files(root, {"summary.json": core.canonical(final)})
if app.check_code() != CODE or core.digest(read(Path(__file__))) != SELF:
    raise RuntimeError("showcase producer changed")
kit = WORK / "source-million-mycin-showcase-v1.zip"
with zipfile.ZipFile(kit, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError("symlink in owned showcase tree")
        if path.is_file():
            z.write(path, str(path.relative_to(root)))
    z.write(Path(__file__), "finish-source-million-showcase-v1.py")
with zipfile.ZipFile(kit) as z:
    if z.testzip() is not None:
        raise RuntimeError("showcase ZIP CRC check failed")
print(
    json.dumps({"summary": final, "kit": str(kit), "bytes": kit.stat().st_size}),
    flush=True,
)
