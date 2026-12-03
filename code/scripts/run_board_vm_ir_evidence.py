#!/usr/bin/env python3
"""Run board-vm-ir Warrant evidence to a fresh manifest and compare HEAD bytes."""
from __future__ import annotations
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from run_board_vm_crc_evidence import committed_baseline, evidence_argv, fresh_manifest_run

MANIFEST_REL = "code/packages/rust/board-vm-ir/evidence/test-manifest.json"
PACKAGE = "board-vm-ir"

def main() -> int:
    repo_root = Path(__file__).resolve().parents[2]
    baseline, error = committed_baseline(repo_root, MANIFEST_REL)
    if baseline is None:
        print(error, file=sys.stderr)
        return 1
    ok, detail = fresh_manifest_run(
        baseline, evidence_argv(PACKAGE), repo_root / "code" / "packages" / "rust",
        prefix="board-vm-ir-evidence-",
    )
    print(f"IR Warrant evidence: {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1

if __name__ == "__main__":
    raise SystemExit(main())
