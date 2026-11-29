#!/usr/bin/env python3
"""Run exact WAL frontier commit controls and mutants in a disposable package copy."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE_NAME = "commit.go"
GO = os.environ.get("GO") or shutil.which("go") or "go"
ENV = os.environ.copy()
ENV["GOWORK"] = "off"
ENV["GOPROXY"] = "off"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run_go(args: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run([GO, *args], check=False, cwd=cwd, env=ENV, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def local_replacements() -> list[str]:
    result = run_go(["mod", "edit", "-json"], PACKAGE)
    if result.returncode:
        raise SystemExit(f"go mod edit -json failed:\n{result.stdout}")
    manifest = json.loads(result.stdout)
    replacements: list[str] = []
    for item in manifest.get("Replace", []):
        old, new = item["Old"], item["New"]
        path = new.get("Path", "")
        if not path:
            continue
        target = Path(path)
        if not target.is_absolute():
            target = (PACKAGE / target).resolve()
        if not target.is_dir():
            raise SystemExit(f"local replacement target is missing: {target}")
        old_spec = old["Path"] + ("@" + old["Version"] if old.get("Version") else "")
        replacements.append(old_spec + "=" + str(target))
    return replacements


def isolated_package(parent: Path) -> Path:
    root = parent / PACKAGE.name
    shutil.copytree(PACKAGE, root, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
    for replacement in local_replacements():
        result = run_go(["mod", "edit", "-replace=" + replacement], root)
        if result.returncode:
            raise SystemExit(f"could not set disposable local replacement {replacement}:\n{result.stdout}")
    return root


def run_test(root: Path, name: str, should_pass: bool) -> None:
    result = run_go(["test", "-count=1", "-p=1", "-parallel=1", "-run", f"^{name}$", "-v", "."], root)
    marker = ("--- PASS: " if should_pass else "--- FAIL: ") + name
    failed_unexpectedly = result.returncode != 0 if should_pass else result.returncode == 0
    if failed_unexpectedly or marker not in result.stdout:
        outcome = "PASS" if should_pass else "FAIL"
        raise SystemExit(f"expected named {outcome} {name}\n{result.stdout}")


def mutate(root: Path, original: str, expected_hash: str, old: str, new: str,
           name: str, test: str, failure: str) -> None:
    if original.count(old) != 1:
        raise SystemExit(f"{name} mutation anchor missing or ambiguous")
    source = root / SOURCE_NAME
    source.write_text(original.replace(old, new, 1))
    try:
        run_test(root, test, False)
    finally:
        source.write_text(original)
    if digest(source.read_bytes()) != expected_hash:
        raise SystemExit(f"mutation source was not restored in disposable copy after {name}")
    print(f"KILLED {name}: {failure}")


def main() -> None:
    original = (PACKAGE / SOURCE_NAME).read_text()
    original_hash = digest(original.encode())
    package_hashes = {p.relative_to(PACKAGE): digest(p.read_bytes()) for p in PACKAGE.rglob("*") if p.is_file()}
    with tempfile.TemporaryDirectory(prefix="storage-wal-frontier-commit-mutations-") as temp:
        root = isolated_package(Path(temp))
        run_test(root, "TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge", True)
        print("PASS clean TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge")

        publish = """	result.Log, err = storagewalpublishcommit.Publish(device, log, data, txID, images)
	if err != nil {
		return result, err
	}

	result.Frontier, err = storagewalfrontierbankpublication.Publish(
"""
        publish_mutant = """	result.Log, err = storagewalpublishcommit.Publish(device, log, data, txID, images)
	if err != nil {
		return result, err
	}
	result.Data, err = storagewalredoapply.Replay(device, data, result.Log.Committed)
	if err != nil {
		return result, err
	}

	result.Frontier, err = storagewalfrontierbankpublication.Publish(
"""
        mutate(root, original, original_hash, publish, publish_mutant,
               "early-data-replay", "TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge",
               "data replay before frontier publication")

        run_test(root, "TestCommitPublishesWALThenAllFrontiersThenData", True)
        print("PASS clean TestCommitPublishesWALThenAllFrontiersThenData")
        rank = "device, log, data, checkpoint, frontier, snapshot.Frontier.Record, result.Log.LastLSN,"
        rank_mutant = "device, log, data, checkpoint, frontier, snapshot.Frontier.Record, snapshot.Frontier.Record.LastCommitLSN+1,"
        mutate(root, original, original_hash, rank, rank_mutant,
               "frontier-rank-drift", "TestCommitPublishesWALThenAllFrontiersThenData",
               "frontier advances by wrong rank")

    actual_hashes = {p.relative_to(PACKAGE): digest(p.read_bytes()) for p in PACKAGE.rglob("*") if p.is_file()}
    if actual_hashes != package_hashes:
        raise SystemExit("original package changed while running disposable mutations")
    print(f"PASS original package unchanged; source sha256={original_hash}")


if __name__ == "__main__":
    main()
