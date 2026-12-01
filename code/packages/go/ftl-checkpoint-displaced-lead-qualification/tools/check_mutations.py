#!/usr/bin/env python3
"""Run isolated named mutants for bank selection, wear, and fences."""
from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "qualification.go"
GO = os.environ.get("GO", "go")
READ_BLOCK = (
    "candidate, found, err := "
    "ftlcheckpointbankreader.ReadVersioned(mounted.Area, displaced, read)\n"
    "\tif err != nil {\n"
    "\t\treturn Result{}, err\n"
    "\t}"
)
READ_ACCEPTS_INCOMPLETE = (
    "candidate, found, err := "
    "ftlcheckpointbankreader.ReadVersioned(mounted.Area, displaced, read)\n"
    "\tif err != nil {\n"
    "\t\tif err == ftlmetadataslotreader.ErrIncompleteErase {\n"
    "\t\t\treturn Result{}, nil\n"
    "\t\t}\n"
    "\t\treturn Result{}, err\n"
    "\t}"
)
LIVE_OWNER_LOOP = (
    "\tfor block, reserved := range fences.Metadata {\n"
    "\t\tif !reserved {\n"
    "\t\t\tcontinue\n"
    "\t\t}\n"
    "\t\tlive, liveErr := device.LivePagesInBlock(int64(block))\n"
    "\t\tif liveErr != nil {\n"
    "\t\t\treturn Result{}, liveErr\n"
    "\t\t}\n"
    "\t\tif live != 0 {\n"
    "\t\t\treturn Result{}, "
    "ftlmetadatadevice.MetadataBlockHasOwners{Block: int64(block)}\n"
    "\t\t}\n"
    "\t}"
)
SELECTED_OLD = (
    "if selected == ftlcheckpointlayout.BankA {\n"
    "\t\tdisplaced = ftlcheckpointlayout.BankB\n"
    "\t}"
)
SELECTED_MUTANT = (
    "if selected == ftlcheckpointlayout.BankA {\n"
    "\t\tdisplaced = ftlcheckpointlayout.BankA\n"
    "\t}"
)
ADVANCED_MUTANT = (
    "return Result{SuccessorBank: selected, SuccessorGeneration: "
    "state.Authority.Generation, DisplacedBank: displaced, LeadBlock: lead, "
    "PriorCompletedErases: observedWear}, nil"
)
RETIREMENT_MUTANT = (
    "cleanLedger, _ := ftlallocationretirement.New("
    "int64(len(device.ReclamationSnapshot().Blocks))*"
    "device.ReclamationSnapshot().PagesPerBlock, "
    "device.ReclamationSnapshot().PagesPerBlock, nil)\n"
    "\tfences, err := ftlmetadatafences.ObserveFences(metadata, cleanLedger)"
)
CASES = [
    (
        "selected-bank",
        "TestQualifyBothBankOrientationsUsesExactCandidateAndIsReadOnly",
        "displaced checkpoint qualification: predecessor generation does not match",
        SELECTED_OLD,
        SELECTED_MUTANT,
    ),
    (
        "ignore-recorded-wear",
        "TestQualifyPredecessorGenerationAndRecordedWear",
        "lead wear mismatch delta=1",
        "if observedWear != recordedWear {",
        "if false && observedWear != recordedWear {",
    ),
    (
        "accept-incomplete-lead",
        "TestQualifyRefusalOrderAndZeroResults",
        "partial lead result",
        READ_BLOCK,
        READ_ACCEPTS_INCOMPLETE,
    ),
    (
        "accept-advanced-spent-lead",
        "TestQualifyCompletedAndAdvancedLeadWearBranches",
        "spent advanced lead",
        "return Result{}, ErrPredecessorEraseAdvanced",
        ADVANCED_MUTANT,
    ),
    (
        "omit-live-reserved-owner-check",
        "TestQualifyDetectsLiveReservedPageMapOwner",
        "live owner result",
        LIVE_OWNER_LOOP,
        "",
    ),
    (
        "ignore-retirement-fence",
        "TestQualifyRejectsSelectedDurableOwnersAndRetirementFences",
        "status factory_bad",
        "fences, err := ftlmetadatafences.ObserveFences(metadata, ledger)",
        RETIREMENT_MUTANT,
    ),
]


def run(test: str, marker: str, overlay: Path | None) -> str:
    command = [GO, "test", "-count=1", "-v", "-run", f"^{test}$"]
    if overlay is not None:
        command = [
            GO, "test", "-overlay", str(overlay), "-count=1", "-v", "-run", f"^{test}$"
        ]
    env = os.environ.copy()
    env.update(
        {
            "GOTOOLCHAIN": "local",
            "GOWORK": "off",
            "GOPROXY": "off",
            "GOFLAGS": "-p=1",
        }
    )
    completed = subprocess.run(
        command,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        env=env,
    )
    if overlay is None:
        if completed.returncode != 0 or f"--- PASS: {test}" not in completed.stdout:
            raise SystemExit(f"clean {test} failed:\n{completed.stdout}")
    elif (
        completed.returncode == 0
        or f"--- FAIL: {test}" not in completed.stdout
        or marker not in completed.stdout
    ):
        raise SystemExit(f"mutant did not hit {test} / {marker}:\n{completed.stdout}")
    return completed.stdout


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    for name, test, marker, old, new in CASES:
        run(test, marker, None)
        mutated = original.replace(old.encode(), new.encode(), 1)
        if mutated == original:
            raise SystemExit(f"{name}: exact source anchor not found")
        with tempfile.TemporaryDirectory(prefix="ftl-e234-mutant-") as tmp:
            directory = Path(tmp)
            mutant = directory / "qualification.go"
            mutant.write_bytes(mutated)
            overlay = directory / "overlay.json"
            overlay.write_text(
                json.dumps({"Replace": {str(SOURCE.resolve()): str(mutant.resolve())}})
            )
            run(test, marker, overlay)
        print(f"{name}: clean PASS; mutant EXPECTED-FAIL")
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("production source changed during overlay controls")
    print(f"qualification.go sha256 {digest}")


if __name__ == "__main__":
    main()
