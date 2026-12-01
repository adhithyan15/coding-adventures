#!/usr/bin/env python3
"""Run named one-line NAND read-schedule negative controls in disposable copies."""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
NAND = PACKAGE.parent / "nand-flash"
FIXTURE = PACKAGE.parents[2] / "specs" / "fixtures" / "database-media-v1" / "nand-read-fault-schedule.json"
GO = os.environ.get("GO", "go")

MUTATIONS = [
    ("invalid request advancement", "if block < 0 || block >= schedule.blocks {", "if false {", "TestAdvancePrecedenceDoesNotConsumeInvalidRequests", "invalid request"),
    ("wrong-address matching", "if event.Block == block && event.Page == page {", "if event.Block == block {", "TestWrongAddressConsumesOrdinalAndExpiresEvent", "wrong address at event ordinal should pass through"),
    ("wrong-address expiry", "\t\tnextEvent++\n\t}\n\n\tnext := schedule", "\t\tif event.Block == block && event.Page == page { nextEvent++ }\n\t}\n\n\tnext := schedule", "TestWrongAddressConsumesOrdinalAndExpiresEvent", "later event after expiry should retry"),
    ("acceptance beyond attempt ceiling", "if schedule.attempt >= maxAttempt {", "if schedule.attempt > maxAttempt {", "TestExactPortableAttemptCeilingAndPrecedence", "ceiling request"),
]


def prepare(root: Path) -> Path:
    package = root / "code" / "packages" / "go" / "nand-read-fault-schedule"
    nand = root / "code" / "packages" / "go" / "nand-flash"
    package.parent.mkdir(parents=True)
    shutil.copytree(PACKAGE, package, ignore=shutil.ignore_patterns("tools", "*.test", "coverage.out"))
    shutil.copytree(NAND, nand)
    fixture = root / "code" / "specs" / "fixtures" / "database-media-v1"
    fixture.mkdir(parents=True)
    shutil.copy2(FIXTURE, fixture / FIXTURE.name)
    return package


def run(package: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run([GO, *args], cwd=package, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="nand-read-schedule-mutants-") as temp:
        result = run(prepare(Path(temp) / "clean"), "test", "-count=1", "./...")
        if result.returncode:
            print(result.stdout)
            raise SystemExit("clean control failed")
        print("CLEAN PASS", result.stdout.strip().splitlines()[-1])
        for index, (name, old, new, target, witness) in enumerate(MUTATIONS):
            package = prepare(Path(temp) / f"mutant-{index}")
            source = package / "schedule.go"
            text = source.read_text()
            if text.count(old) != 1:
                raise SystemExit(f"{name}: mutation anchor count {text.count(old)}")
            source.write_text(text.replace(old, new, 1))
            result = run(package, "test", "-count=1", "-run", f"^{target}$", "./...")
            if result.returncode == 0 or witness not in result.stdout:
                print(result.stdout)
                raise SystemExit(f"{name}: intended witness did not fail")
            print(f"KILLED {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
