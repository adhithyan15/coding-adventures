"""Fixed development controls through actual inference, CPU follow-up and replay.

Every selected case runs, including failures. Expected interpretations are used
only to report scores after inference, never to create an event or ADJ program.
This application orchestrates explicit local paths and offline child execution.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

import core
from runtime import Native, read, write_files
from .app import HERE, check_code, create, extend, replay


def demonstrate(student, output, clinical_root, native):
    check_code()
    fixtures_raw = read(HERE / "development_cases.json")
    fixtures = json.loads(fixtures_raw)["cases"]
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {"development_cases.json": fixtures_raw,
                        "profile.json": core.canonical({"age_band": "adult", "exclusions_complete": True,
                        "exclusions": [], "risks_complete": True, "risks": [], "resistance_complete": True, "resistance": []})})
    rows, reports = [], {}
    for fixture in fixtures:
        note = output / (fixture["id"] + "_note.txt")
        write_files(output, {note.name: fixture["text"].encode()})
        root = output / fixture["id"]
        report = create(note, root, student, native, clinical_root=clinical_root, domain_name=fixture["domain"],
                        profile_path=output / "profile.json" if fixture["id"] in {"meningitis", "bacteremia", "dependency"} else None)
        actual = {k: row["value"] for k, row in report["projection"]["accepted"].items()}
        rows.append({"id": fixture["id"], "expected": fixture["expected"], "actual": actual,
                     "matches": actual == fixture["expected"], "conflicts": list(report["projection"]["conflicts"]),
                     "therapy_status": report["therapy"]["status"], "model_calls": report["new_model_calls"],
                     "replay": replay(root, native)})
        reports[fixture["id"]] = report
        print(json.dumps({"case": fixture["id"], "matches": rows[-1]["matches"], "replayed": True}), flush=True)
    # Result unavailable is a typed answer, not the result 'negative'.
    question = next(q for q in reports["meningitis"]["questions"] if q["field"] == "csf_culture")
    write_files(output, {"unavailable.txt": b"unavailable", "positive.txt": b"positive"})
    unavailable = extend(output / "meningitis", output / "unavailable", native, note=output / "unavailable.txt", question_id=question["id"])
    if "csf_culture" in unavailable["projection"]["accepted"] or any(q["field"] == "csf_culture" for q in unavailable["questions"]):
        raise core.Invalid("unavailable answer fabricated a result or was asked again")
    # A conflict is resolved only by an explicit replacement of its own field.
    question = next(q for q in reports["conflict"]["questions"] if q["field"] == "csf_gram_stain")
    corrected = extend(output / "conflict", output / "corrected", native, note=output / "positive.txt", question_id=question["id"], replace=True)
    baseline = extend(output / "dependency", output / "baseline", native, revision="baseline")
    revised = extend(output / "baseline", output / "revised", native, revision="dependency-corrected")
    for name in ("unavailable", "corrected", "baseline", "revised"):
        replay(output / name, native)
    command = [sys.executable, str(HERE.parent / "offline.py"), sys.executable, "-m", "mycin_session.app",
               "--cli", str(native.paths["cli"]), "--verify", str(native.paths["verify"]), "replay", str(output / "revised")]
    cold = subprocess.run(command, capture_output=True, timeout=180, check=True,
                          env={"PATH": "/usr/bin:/bin", "LANG": "C", "PYTHONDONTWRITEBYTECODE": "1"}, cwd=HERE.parent)
    offline = json.loads(cold.stdout)
    if offline["model_calls"] or offline["neural_runtime_loaded"]:
        raise core.Invalid("cold replay loaded neural machinery")
    def bacterial(report):
        return next(r["posterior"] for r in report["models"]["meningitis"]["ranked"] if r["hypothesis"] == "bacterial_meningitis")
    summary = {"status": "research_unconfirmed", "cases": rows, "reference_output_substitutions": 0,
               "clinical_validation": False, "development_controls_only": True,
               "typed_unavailable_model_calls": unavailable["new_model_calls"],
               "explicit_correction_model_calls": corrected["new_model_calls"],
               "baseline_score": bacterial(baseline), "dependency_corrected_score": bacterial(revised),
               "revision_model_calls": revised["new_model_calls"], "offline_replay": offline,
               "meaning_of_scores": "uncalibrated legacy LR model outputs; illustrative dependency correction"}
    check_code()
    write_files(output, {"summary.json": core.canonical(summary)})
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("student", "output", "clinical_root", "cli", "verify"):
        parser.add_argument(name, type=Path)
    args = vars(parser.parse_args())
    native = Native(args.pop("cli"), args.pop("verify"))
    print(json.dumps(demonstrate(**args, native=native)))
