#!/usr/bin/env python3
"""Run four clean-controlled mutations against the in-service read-fault API."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
GO = os.environ.get("GO", "go")

MUTATIONS = [
    (
        "irregular block boundary",
        "if block < 0 || block >= len(profile.unavailable) {",
        "if block < 0 || block > len(profile.unavailable) {",
        "TestMarkInvalidAddressPreservesProfileAndUsesExactError",
        "--- FAIL: TestMarkInvalidAddressPreservesProfileAndUsesExactError",
        2,
        1,
    ),
    (
        "dropped final unavailable block",
        "for block, unavailable := range profile.unavailable {",
        "for block, unavailable := range profile.unavailable[:len(profile.unavailable)-1] {",
        "TestMarkIsCopyOnWriteIdempotentAndSortedListDetached",
        "--- FAIL: TestMarkIsCopyOnWriteIdempotentAndSortedListDetached",
        1,
        1,
    ),
    (
        "aliased predecessor mask",
        "mask := append([]bool(nil), profile.unavailable...)",
        "mask := profile.unavailable",
        "TestMarkIsCopyOnWriteIdempotentAndSortedListDetached",
        "--- FAIL: TestMarkIsCopyOnWriteIdempotentAndSortedListDetached",
        1,
        1,
    ),
    (
        "reversed address precedence",
        """if block < 0 || block >= len(profile.unavailable) {
		return ErrBlock
	}
	if page < 0 || page >= profile.pagesPerBlock {
		return ErrPage
	}""",
        """if page < 0 || page >= profile.pagesPerBlock {
		return ErrPage
	}
	if block < 0 || block >= len(profile.unavailable) {
		return ErrBlock
	}""",
        "TestReadValidationPrecedenceAndUnavailableIdentity",
        "CheckRead(-1,2) = page index out of range; want exact block index out of range",
        1,
        1,
    ),
]


def materialize(destination: Path) -> Path:
    package = destination / "nand-in-service-read-faults"
    package.mkdir(parents=True)
    for source in PACKAGE.glob("*.go"):
        shutil.copy2(source, package / source.name)
    shutil.copy2(PACKAGE / "go.mod", package / "go.mod")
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
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="nand-service-read-mutants-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        result = run(clean, "test", "-count=1", "-cover", "./...")
        if result.returncode != 0 or "coverage:" not in result.stdout:
            print(result.stdout)
            raise SystemExit("clean control failed or reported no tests")
        print("CLEAN PASS", result.stdout.strip().splitlines()[-1])

        source_path = PACKAGE / "profile.go"
        original = source_path.read_text(encoding="utf-8")
        for index, (name, old, new, target, witness, expected_count, occurrence) in enumerate(MUTATIONS):
            package = materialize(root / f"mutant-{index}")
            source = package / "profile.go"
            source_text = original
            if source_text.count(old) != expected_count:
                raise SystemExit(f"{name}: expected {expected_count} source anchors, found {source_text.count(old)}")
            if occurrence < 1 or occurrence > expected_count:
                raise SystemExit(f"{name}: invalid occurrence {occurrence}")
            before = source_text.split(old)
            source_text = old.join(before[:occurrence]) + new + old.join(before[occurrence:])
            source.write_text(source_text, encoding="utf-8")
            result = run(package, "test", "-count=1", "-run", f"^{target}$", ".")
            if result.returncode == 0 or witness not in result.stdout:
                print(result.stdout)
                raise SystemExit(f"{name}: intended failing witness was absent")
            print(f"KILLED {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
