#!/usr/bin/env python3
"""Run board-vm-ir Warrant evidence to a fresh manifest and compare HEAD bytes."""
from __future__ import annotations
import os
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from run_board_vm_crc_evidence import committed_baseline, evidence_argv, fresh_manifest_run
from warrant_negctl import run_command

MANIFEST_REL = "code/packages/rust/board-vm-ir/evidence/test-manifest.json"
PACKAGE = "board-vm-ir"
FIXTURE_CHECK = "code/specs/fixtures/board-vm-ir-v1/generate.py"
HEAD_INPUT_PATHS = (
    "code/specs/fixtures/board-vm-ir-v1/call-u8.tfv",
    "code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
    "code/packages/rust/board-vm-ir/tests/generated/warrant_evidence.rs",
    "code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv",
    "code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
)


def head_byte_parity(repo_root: Path, paths=HEAD_INPUT_PATHS) -> tuple[bool, str]:
    """Require selected worktree inputs to match their exact committed HEAD bytes."""
    for relative in paths:
        baseline, error = committed_baseline(repo_root, relative)
        if baseline is None:
            return False, error
        path = repo_root / relative
        if path.is_symlink() or not path.is_file():
            return False, f"generated evidence input is missing or not a regular file: {relative}"
        try:
            current = path.read_bytes()
        except OSError as error:
            return False, f"cannot read generated evidence input {relative}: {error}"
        if current != baseline:
            return False, f"generated evidence input differs from committed HEAD bytes: {relative}"
    return True, "fixture and generated evidence inputs match committed HEAD bytes"


def check_generated_inputs(repo_root: Path) -> tuple[bool, str]:
    """Run both real generators in check mode before enforcing HEAD parity."""
    env = os.environ.copy()
    for variable in ("WARRANT_EVIDENCE_OUT", "WARRANT_EVIDENCE_FAULT", "WARRANT_EVIDENCE_FILTER"):
        env.pop(variable, None)
    checks = (
        (
            "independent fixture producer",
            [sys.executable, str(repo_root / FIXTURE_CHECK), "--check"],
            repo_root,
            30,
        ),
        (
            "Warrant evidence generator",
            [
                "cargo", "run", "--locked", "-q", "-p", "coding_adventures_warrant_grammar",
                "--example", "gen_evidence", "--", "--check", PACKAGE,
            ],
            repo_root / "code/packages/rust",
            300,
        ),
    )
    for label, argv, cwd, timeout in checks:
        code, stdout, stderr, launch_error, timed_out = run_command(
            argv,
            timeout=timeout,
            cwd=str(cwd),
            env=env,
        )
        if launch_error is not None:
            return False, f"could not launch {label}: {launch_error}"
        if timed_out:
            return False, f"{label} timed out; process tree was terminated"
        if code != 0:
            return False, f"{label} exited {code}\n{stdout}\n{stderr}"
    return head_byte_parity(repo_root)

def main() -> int:
    repo_root = Path(__file__).resolve().parents[2]
    inputs_ok, inputs_detail = check_generated_inputs(repo_root)
    if not inputs_ok:
        print(f"IR generated input check: {inputs_detail}", file=sys.stderr)
        return 1
    baseline, error = committed_baseline(repo_root, MANIFEST_REL)
    if baseline is None:
        print(error, file=sys.stderr)
        return 1
    ok, detail = fresh_manifest_run(
        baseline, evidence_argv(PACKAGE), repo_root / "code" / "packages" / "rust",
        prefix="board-vm-ir-evidence-",
    )
    print(f"IR Warrant evidence: {inputs_detail}; {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1

if __name__ == "__main__":
    raise SystemExit(main())
