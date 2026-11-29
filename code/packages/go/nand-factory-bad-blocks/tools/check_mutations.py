#!/usr/bin/env python3
"""Verify the named factory-bad-block runtime mutations in clean scratch trees."""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
FIXTURE = PACKAGE.parents[2] / "specs" / "fixtures" / "database-media-v1" / "nand-factory-bad-blocks.json"
GO = os.environ.get("GO", "go")
MUTATIONS = [
    ("lost last block", "block >= profile.blocks", "block >= profile.blocks-1", "TestLastConfiguredBlockIsAddressable", "last block was excluded"),
    ("aliased constructor list", "owned := append([]int(nil), badBlocks...)", "owned := badBlocks", "TestZeroValueAndDetachedBadBlockLists", "constructor did not copy input"),
    ("wrong block/page precedence", "return ErrBlock\n\t}\n\tif page", "return ErrPage\n\t}\n\tif page", "TestReadValidationBlockPrecedesPageAndFaultMembership", "CheckRead(-1,2)"),
    ("permanent fault falls through", "return ErrFactoryBadBlock", "return nil", "TestPermanentBadBlockSuppressesMediaRead", "permanent fault no fallthrough"),
]


def prepare(root: Path) -> Path:
    packages = root / "code" / "packages" / "go"
    packages.mkdir(parents=True)
    package = packages / "nand-factory-bad-blocks"
    shutil.copytree(PACKAGE, package, ignore=shutil.ignore_patterns("tools", "*.test", "coverage.out"))
    shutil.copytree(PACKAGE.parent / "nand-flash", packages / "nand-flash")
    shutil.copytree(PACKAGE.parent / "nand-read-fault-schedule", packages / "nand-read-fault-schedule")
    fixture = root / "code" / "specs" / "fixtures" / "database-media-v1"
    fixture.mkdir(parents=True)
    shutil.copy2(FIXTURE, fixture / FIXTURE.name)
    return package


def run(package: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run([GO, *args], cwd=package, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="nand-factory-bad-mutants-") as temp:
        clean = run(prepare(Path(temp) / "clean"), "test", "-count=1", "./...")
        if clean.returncode:
            print(clean.stdout)
            raise SystemExit("clean control failed")
        print("CLEAN PASS", clean.stdout.strip().splitlines()[-1])
        for index, (name, old, new, target, witness) in enumerate(MUTATIONS):
            package = prepare(Path(temp) / f"mutant-{index}")
            source = package / "profile.go"
            text = source.read_text()
            if text.count(old) != 1:
                raise SystemExit(f"{name}: expected one mutation anchor, found {text.count(old)}")
            source.write_text(text.replace(old, new, 1))
            result = run(package, "test", "-count=1", "-run", f"^{target}$", "./...")
            if result.returncode == 0 or witness not in result.stdout:
                print(result.stdout)
                raise SystemExit(f"{name}: intended witness did not fail")
            print(f"KILLED {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
