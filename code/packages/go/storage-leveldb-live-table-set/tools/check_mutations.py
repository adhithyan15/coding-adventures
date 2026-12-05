#!/usr/bin/env python3
"""Kill focused mutations to live-table admission and owner lifetime."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "set.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-live-set-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "set.go"
        overlay = root / "overlay.json"
        mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "skip-number-and-size-bound-before-read",
    "if file.FileSize != entry.binding.DeclaredSize {",
    "if false && file.FileSize != entry.binding.DeclaredSize {",
    "TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
    "extent error=",
)
mutation(
    "close-forward-instead-of-reverse",
    "func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := len(ordered) - 1; index >= 0; index-- {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
    "func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := 0; index < len(ordered); index++ {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
    "TestCloseContinuesAndMemoizesFirstReverseError",
    "first close result=",
)
mutation(
    "admit-lookups-after-set-close",
    "if state.closed {\n\t\treturn storageleveldbtablepoint.Result{}, fs.ErrClosed\n\t}",
    "if false && state.closed {\n\t\treturn storageleveldbtablepoint.Result{}, fs.ErrClosed\n\t}",
    "TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
    "closed lookup error=",
)
mutation(
    "skip-duplicate-recheck-before-adoption",
    "if _, exists := state.byNumber[binding.Number]; exists {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn ErrDuplicateFileNumber\n\t}",
    "if false {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn ErrDuplicateFileNumber\n\t}",
    "TestConcurrentDuplicateAddsCloseLosingCandidateOnce",
    "duplicate Add results=",
)
mutation(
    "leave-losing-table-open-after-duplicate",
    "if _, exists := state.byNumber[binding.Number]; exists {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn ErrDuplicateFileNumber\n\t}",
    "if _, exists := state.byNumber[binding.Number]; exists {\n\t\tstate.mu.Unlock()\n\t\treturn ErrDuplicateFileNumber\n\t}",
    "TestConcurrentDuplicateAddsCloseLosingCandidateOnce",
    "closed losing candidates=",
)
mutation(
    "preserve-duplicate-error-after-loser-close-error",
    "if _, exists := state.byNumber[binding.Number]; exists {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn ErrDuplicateFileNumber\n\t}",
    "if _, exists := state.byNumber[binding.Number]; exists {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn fs.ErrClosed\n\t}",
    "TestAddDuplicateRefusalSurvivesLosingCandidateCloseError",
    "duplicate refusal replaced by candidate close error:",
)
mutation(
    "adopt-candidate-after-set-close",
    "state.mu.Lock()\n\tif state.closed {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn fs.ErrClosed\n\t}",
    "state.mu.Lock()\n\tif false {\n\t\tstate.mu.Unlock()\n\t\t_ = table.Close()\n\t\treturn fs.ErrClosed\n\t}",
    "TestAddCloseDuringValidationRejectsAndClosesCandidate",
    "Add after Close error=",
)
