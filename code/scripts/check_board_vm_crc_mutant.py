#!/usr/bin/env python3
"""Run the real CRC Warrant table/examples against an isolated source mutant.

This is a bounded semantic negative control, not a verifier. It copies the
protocol package to a temporary directory, changes exactly one CRC polynomial
literal, and runs the checked-in generated public-export harness there. Success
requires the named table and published-example TAP points to fail. A compile
failure, generic nonzero status, missing manifest, or source-hash refusal is not
accepted as evidence that the independent oracle detected the mutation.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from warrant_negctl import judge  # existing strict TAP judge; its ID grammar stays unchanged

EXPECTED_TABLE = "warrant/board_vm_protocol/table/crc16_singletons"
EXPECTED_EXAMPLE = "warrant/board_vm_protocol/example/crc16_check"
SOURCE_OLD = "crc = (crc << 1) ^ 0x1021;"
SOURCE_NEW = "crc = (crc << 1) ^ 0x1020;"


def mutate_source(source: str) -> str:
    """Change exactly the production polynomial assignment or refuse safely."""
    count = source.count(SOURCE_OLD)
    if count != 1:
        raise ValueError(f"expected one CRC polynomial anchor, found {count}")
    return source.replace(SOURCE_OLD, SOURCE_NEW, 1)


def named_failure(output: str, test_id: str) -> bool:
    """Require a specific TAP semantic failure, not any process failure."""
    pattern = re.compile(rf"^not ok [0-9]+ - {re.escape(test_id)}\s*$", re.MULTILINE)
    return pattern.search(output) is not None


def semantic_problems(returncode: int, stdout: str, stderr: str) -> list[str]:
    """Apply the existing strict example judge plus a named stdout-only table check."""
    problems = judge(returncode, stdout, stderr, EXPECTED_EXAMPLE)
    if not named_failure(stdout, EXPECTED_TABLE):
        problems.append("required named table TAP failure was absent from stdout")
    return problems


def valid_source_hash(value: object) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def distinct_source_hash(mutant_hash: object, baseline_hash: object) -> bool:
    return (
        valid_source_hash(mutant_hash)
        and valid_source_hash(baseline_hash)
        and mutant_hash != baseline_hash
    )


def cargo_argv(manifest_path: Path) -> list[str]:
    """Build a shell-free, platform-neutral cargo invocation."""
    return [
        "cargo", "test", "--offline", "--manifest-path", str(manifest_path),
        "--test", "warrant_evidence", "--", "--nocapture",
    ]


def run_mutant(crate_dir: Path) -> tuple[bool, str]:
    rust_root = crate_dir.parent
    baseline_manifest = crate_dir / "evidence" / "test-manifest.json"
    try:
        baseline_source = json.loads(baseline_manifest.read_text(encoding="utf-8"))["source_sha256"]
        if not valid_source_hash(baseline_source):
            return False, "committed baseline source_sha256 is not 64 lowercase hexadecimal characters"
    except (OSError, ValueError, KeyError, TypeError) as error:
        return False, f"cannot read committed baseline source hash: {error}"

    with tempfile.TemporaryDirectory(prefix="board-vm-crc-mutant-", dir=rust_root) as scratch_name:
        scratch = Path(scratch_name)
        mutant = scratch / "board-vm-protocol"
        shutil.copytree(crate_dir, mutant, ignore=shutil.ignore_patterns("target", ".git"))
        # Copy the small local dependency closure instead of symlinking it:
        # Windows does not reliably permit directory symlinks for ordinary
        # users, and the isolated compile must not write into the source tree.
        for dependency in ("sha256", "zeroize", "test-bootstrap"):
            shutil.copytree(
                rust_root / dependency,
                scratch / dependency,
                ignore=shutil.ignore_patterns("target", ".git"),
            )

        source_path = mutant / "src" / "lib.rs"
        try:
            source = source_path.read_text(encoding="utf-8")
            source_path.write_text(mutate_source(source), encoding="utf-8", newline="")
        except (OSError, ValueError) as error:
            return False, f"mutation anchor refused: {error}"

        # Make this copied crate a standalone workspace. Its copied local
        # dependency closure remains isolated from both source and target writes.
        manifest_path = mutant / "Cargo.toml"
        with manifest_path.open("a", encoding="utf-8", newline="") as manifest:
            manifest.write("\n[workspace]\n")
        output_manifest = scratch / "mutant-test-manifest.json"
        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = str(scratch / "target")
        env["WARRANT_EVIDENCE_OUT"] = str(output_manifest)
        env.pop("WARRANT_EVIDENCE_FAULT", None)
        env.pop("WARRANT_EVIDENCE_FILTER", None)
        argv = cargo_argv(manifest_path)
        try:
            child = subprocess.run(
                argv,
                cwd=rust_root,
                env=env,
                capture_output=True,
                text=True,
                timeout=240,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            return False, f"isolated cargo invocation failed: {error}"
        combined = child.stdout + "\n" + child.stderr
        if child.returncode == 0:
            return False, "mutated implementation unexpectedly passed"
        problems = semantic_problems(child.returncode, child.stdout, child.stderr)
        if problems:
            return False, "; ".join(problems) + "\n" + combined[-6000:]
        try:
            mutant_source_hash = json.loads(output_manifest.read_text(encoding="utf-8"))["source_sha256"]
        except (OSError, ValueError, KeyError, TypeError) as error:
            return False, f"mutant run did not produce a source-bound manifest: {error}\n" + combined[-6000:]
        if not distinct_source_hash(mutant_source_hash, baseline_source):
            return False, "mutant run manifest did not bind a distinct source hash"
        return True, "isolated polynomial mutant failed the named table and published-example TAP points with a distinct run-produced source hash"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="run the isolated semantic mutant control")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    crate_dir = Path(__file__).resolve().parents[1] / "packages" / "rust" / "board-vm-protocol"
    rust_root = crate_dir.parent
    leftovers = list(rust_root.glob("board-vm-crc-mutant-*"))
    if leftovers:
        print("CRC source mutation: stale isolated scratch directories exist", file=sys.stderr)
        return 1
    ok, detail = run_mutant(crate_dir)
    if list(rust_root.glob("board-vm-crc-mutant-*")):
        print("CRC source mutation: isolated temporary copy was not cleaned up", file=sys.stderr)
        return 1
    print(f"CRC source mutation: {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
