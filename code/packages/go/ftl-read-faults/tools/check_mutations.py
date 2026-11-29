#!/usr/bin/env python3
"""Run four clean-controlled owner-read mutations in disposable copies."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
DEPENDENCIES = PACKAGE.parent
GO = os.environ.get("GO", "go")

MUTATIONS = [
    (
        "stale physical binding",
        "if err := checkPhysicalRead(faults, physical, pagesPerBlock); err != nil {",
        "if err := checkPhysicalRead(faults, physical*0, pagesPerBlock); err != nil {",
        "TestInterruptedThenPublishedReplacementChangesFaultedOwner",
    ),
    (
        "missing unavailable-block guard",
        "if err := checkPhysicalRead(faults, physical, pagesPerBlock); err != nil {",
        "if err := checkPhysicalRead(faults, physical, pagesPerBlock); err == nil {",
        "TestUnavailableOwnerIsTypedAndDoesNotChangeDeviceOrProfile",
    ),
    (
        "wrong unavailable error identity",
        "func (UnavailableOwner) Unwrap() error {\n\treturn nandinservicereadfaults.ErrBlockUnavailable\n}",
        "func (UnavailableOwner) Unwrap() error {\n\treturn ErrGeometryMismatch\n}",
        "TestUnavailableOwnerIsTypedAndDoesNotChangeDeviceOrProfile",
    ),
    (
        "dropped detached read bytes",
        "return device.Read(logical)",
        "return nil, true, nil",
        "TestHealthyReadsAreDetachedAndLogicalOwnersAreDistinct",
    ),
    (
        "report checks the wrong block",
        "checkErr := faults.CheckRead(int(block), 0)",
        "checkErr := faults.CheckRead(0, 0)",
        "TestReportBlockHealthyAndUnavailableEmptyBlocks",
    ),
    (
        "report shifts physical owner identity",
        "owners[index] = UnavailableOwner{Logical: owner.Logical, Physical: owner.Physical}",
        "owners[index] = UnavailableOwner{Logical: owner.Logical, Physical: owner.Physical + 1}",
        "TestReportBlockOwnersAreDetachedAndMatchTypedReads",
    ),
    (
        "report omits unavailable state",
        "if checkErr == nil {",
        "if checkErr != nil {",
        "TestReportBlockHealthyAndUnavailableEmptyBlocks",
    ),
    (
        "report bypasses profile geometry gate",
        "blocks, _, err := matchingGeometry(device, faults)",
        "blocks, _, err := matchingGeometry(device, nandinservicereadfaults.Profile{})",
        "TestProfileAndDeviceGeometryPrecedence",
    ),
    (
        "prepares a readable owner",
        "\treturn LossClaim{}, false, nil\n}\n\n// ValidateLoss",
        "\treturn LossClaim{observation: observation}, true, nil\n}\n\n// ValidateLoss",
        "TestPrepareLossRequiresUnavailableCurrentOwner",
    ),
    (
        "validate accepts a stale publication",
        "if !device.MatchesOwner(claim.observation) {\n\t\treturn ErrLossClaimStale\n\t}",
        "if false {\n\t\treturn ErrLossClaimStale\n\t}",
        "TestLossClaimSurvivesPartialReplacementButNotPublication",
    ),
    (
        "validate accepts a readable owner",
        "return ErrLossBlockReadable",
        "return nil",
        "TestPrepareLossRequiresUnavailableCurrentOwner",
    ),
    (
        "prepare drops the publication identity",
        "return LossClaim{observation: observation}, true, nil",
        "return LossClaim{}, true, nil",
        "TestPrepareLossRequiresUnavailableCurrentOwner",
    ),
    (
        "apply skips claim validation",
        "if err := ValidateLoss(device, faults, claim); err != nil {\n\t\treturn device, err\n\t}",
        "if false {\n\t\treturn device, ValidateLoss(device, faults, claim)\n\t}",
        "TestApplyLossValidatesBeforeSettlingMappingAndPreservesInputs",
    ),
    (
        "apply accepts stale claim error identity",
        "if err := ValidateLoss(device, faults, claim); err != nil {\n\t\treturn device, err\n\t}",
        "if err := ValidateLoss(device, faults, claim); err != nil {\n\t\treturn device, nil\n\t}",
        "TestApplyLossValidatesBeforeSettlingMappingAndPreservesInputs",
    ),
    (
        "apply validates but does not invalidate",
        "return device.InvalidateOwner(claim.observation)",
        "return device, nil",
        "TestApplyLossValidatesBeforeSettlingMappingAndPreservesInputs",
    ),
]


def materialize(destination: Path) -> Path:
    package = destination / "ftl-read-faults"
    package.mkdir(parents=True)
    for source in PACKAGE.glob("*.go"):
        shutil.copy2(source, package / source.name)
    module = (PACKAGE / "go.mod").read_text(encoding="utf-8")
    for path in DEPENDENCIES.iterdir():
        if path.is_dir():
            module = module.replace(f"=> ../{path.name}", f"=> {path.resolve()}")
    (package / "go.mod").write_text(module, encoding="utf-8")
    return package


def run(package: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, *arguments],
        cwd=package,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local", "GOWORK": "off"},
    )


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="ftl-read-fault-mutants-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(clean, "test", "-count=1", "-cover", "./...")
        if baseline.returncode != 0 or "coverage:" not in baseline.stdout:
            print(baseline.stdout)
            raise SystemExit("clean control failed or did not run package tests")
        print("CLEAN PASS", baseline.stdout.strip().splitlines()[-1])

        original = (PACKAGE / "read.go").read_text(encoding="utf-8")
        for index, (name, old, new, target) in enumerate(MUTATIONS):
            package = materialize(root / f"mutant-{index}")
            source = package / "read.go"
            text = original
            if text.count(old) != 1:
                raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)}")
            source.write_text(text.replace(old, new, 1), encoding="utf-8")
            result = run(package, "test", "-count=1", "-run", f"^{target}$", ".")
            witness = f"--- FAIL: {target}"
            if result.returncode == 0 or witness not in result.stdout:
                print(result.stdout)
                raise SystemExit(f"{name}: intended test witness did not fail")
            print(f"KILLED {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
