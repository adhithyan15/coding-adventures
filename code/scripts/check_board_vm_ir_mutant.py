#!/usr/bin/env python3
"""Exercise real IR export mutations in isolated, owned package copies."""
from __future__ import annotations
import argparse
import hashlib
import json
import os
import re
import sys
import tempfile
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_board_vm_crc_mutant import _committed_manifest, canonical_owned_scratch_root, copy_mutant_package, source_sha256
from warrant_negctl import judge, run_command

PACKAGE = "board-vm-ir"
MANIFEST_REL = "code/packages/rust/board-vm-ir/evidence/test-manifest.json"
SPEC_REL = "code/specs/board-vm-ir.warrant"
CALL_U16_ID = "warrant/board_vm_ir/table/call_u16"
WIDE_ID = "warrant/board_vm_ir/example/wide_call"
HALT_ID = "warrant/board_vm_ir/example/none_halt"
APPROVED_U16_TABLE_SHA256 = "19fcc3a757e2c90430f3aad5406413f5f2e6432b56f6587717d2e464f78be858"


def mutate_wide(source: str) -> str:
    old, new = "Op::CallU16(id) => Some(id),", "Op::CallU16(id) => Some(id as u8 as u16),"
    if source.count(old) != 1:
        raise ValueError("expected one CallU16 classification anchor")
    return source.replace(old, new, 1)


def mutate_halt(source: str) -> str:
    old, new = "        _ => None,", "        Op::Halt => Some(0),\n        _ => None,"
    if source.count(old) != 1:
        raise ValueError("expected one called_capability default arm")
    return source.replace(old, new, 1)


def _row(manifest: dict, test_id: str) -> dict | None:
    rows = manifest.get("tests")
    matches = [r for r in rows if isinstance(r, dict) and r.get("id") == test_id] if isinstance(rows, list) else []
    return matches[0] if len(matches) == 1 else None


def named_failure(output: str, test_id: str) -> bool:
    return re.search(rf"^not ok [0-9]+ - {re.escape(test_id)}\s*$", output, re.MULTILINE) is not None


def semantic_problems(
    returncode: int,
    stdout: str,
    stderr: str,
    expected_failure_id: str,
    table_failure_id: str | None = None,
) -> list[str]:
    problems = []
    if returncode < 0:
        problems.append(f"mutant test process was terminated by signal (return code {returncode})")
    problems.extend(judge(returncode, stdout, stderr, expected_failure_id))
    if table_failure_id is not None and not named_failure(stdout, table_failure_id):
        problems.append(f"required named table TAP failure was absent: {table_failure_id}")
    return problems


def call_u16_table_problems(row: dict) -> list[str]:
    problems = []
    if row.get("verdict") != "fail":
        problems.append("CallU16 table manifest row is not fail")
    if row.get("cases") != 65536 or row.get("rows_pinned") != 65536:
        problems.append("CallU16 table manifest does not retain its 65,536-row pin")
    if row.get("table_sha256") != APPROVED_U16_TABLE_SHA256:
        problems.append("CallU16 table manifest has the wrong pinned TFV SHA-256")
    if row.get("failed_rows") != 65280:
        problems.append("CallU16 truncation must fail exactly 65,280 operands above 255")
    return problems


def run_one(crate_dir: Path, *, temp_parent: Path | None, name: str, mutator, required: tuple[str, ...], expected_failure_id: str, table_failure_id: str | None = None) -> tuple[bool, str]:
    repo = crate_dir.parents[3]
    rust_root = repo / "code/packages/rust"
    try:
        baseline = _committed_manifest(repo, MANIFEST_REL)
        if source_sha256(crate_dir / "src") != baseline.get("source_sha256"):
            return False, "working IR source differs from committed baseline"
        spec_hash = hashlib.sha256((repo / SPEC_REL).read_bytes()).hexdigest()
        if baseline.get("spec_sha256") != spec_hash:
            return False, "committed manifest is stale against Warrant bytes"
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        return False, f"cannot validate committed evidence: {error}"

    try:
        with tempfile.TemporaryDirectory(prefix=f"board-vm-ir-{name}-", dir=temp_parent) as temp_name:
            scratch = canonical_owned_scratch_root(temp_name)
            mutant = scratch / PACKAGE
            copy_mutant_package(crate_dir, mutant, rust_root, dependencies=("sha256", "zeroize", "test-bootstrap"), source_mutator=mutator)
            actual_source_hash = source_sha256(mutant / "src")
            if actual_source_hash == baseline.get("source_sha256"):
                return False, "source mutation did not change the independently framed digest"
            output = scratch / "mutant-test-manifest.json"
            if output.exists():
                return False, "mutant output manifest was not fresh"
            env = os.environ.copy()
            env.pop("WARRANT_EVIDENCE_FAULT", None)
            env.pop("WARRANT_EVIDENCE_FILTER", None)
            env["WARRANT_EVIDENCE_OUT"] = str(output)
            env["CARGO_TARGET_DIR"] = str(scratch / "target")
            argv = ["cargo", "test", "--offline", "--manifest-path", str(mutant / "Cargo.toml"), "--test", "warrant_evidence", "--", "--nocapture"]
            code, stdout, stderr, launch_error, timed_out = run_command(argv, timeout=300, cwd=str(rust_root), env=env)
            if launch_error or timed_out:
                return False, f"mutant process did not complete safely: {launch_error or 'timeout'}"
            problems = semantic_problems(code, stdout, stderr, expected_failure_id, table_failure_id)
            if problems:
                return False, "mutant run lacked complete named TAP evidence: " + "; ".join(problems)
            if not output.is_file() or output.is_symlink():
                return False, "mutant run did not create a fresh regular manifest\n" + (stdout + "\n" + stderr)[-5000:]
            manifest = json.loads(output.read_text(encoding="utf-8"))
            if manifest.get("source_sha256") != actual_source_hash:
                return False, "run manifest source digest differs from independently framed mutant source"
            for key in ("schema", "warrant_version", "module", "spec", "spec_sha256", "evidence_seed"):
                if manifest.get(key) != baseline.get(key):
                    return False, f"mutant changed Warrant identity field {key}"
            for test_id in required:
                row = _row(manifest, test_id)
                if row is None or row.get("verdict") != "fail":
                    return False, f"manifest did not record required failed row {test_id}"
            if CALL_U16_ID in required:
                row = _row(manifest, CALL_U16_ID)
                problems = call_u16_table_problems(row)
                if problems:
                    return False, "; ".join(problems)
    except (OSError, ValueError, TypeError, KeyError) as error:
        return False, f"isolated mutation run failed closed: {error}"
    return True, f"{name} mutant was detected at named real-export rows: {', '.join(required)}"


def run_all(crate_dir: Path, *, temp_parent: Path | None = None) -> tuple[bool, str]:
    cases = [
        ("call-u16-truncation", mutate_wide, (WIDE_ID, CALL_U16_ID), WIDE_ID, CALL_U16_ID),
        ("halt-some", mutate_halt, (HALT_ID,), HALT_ID, None),
    ]
    results = []
    for name, mutator, required, expected_failure_id, table_failure_id in cases:
        ok, detail = run_one(crate_dir, temp_parent=temp_parent, name=name, mutator=mutator, required=required, expected_failure_id=expected_failure_id, table_failure_id=table_failure_id)
        results.append(detail)
        if not ok:
            return False, detail
    return True, "; ".join(results)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    crate = Path(__file__).resolve().parents[1] / "packages/rust/board-vm-ir"
    ok, detail = run_all(crate)
    print(f"IR source mutations: {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1

if __name__ == "__main__":
    raise SystemExit(main())
