#!/usr/bin/env python3
"""Run focused mutants for sticky poison, tombstone precedence, and read visibility."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "writer.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-held-wal-mutant-") as temporary:
        root = Path(temporary)
        changed = root / "writer.go"
        overlay = root / "overlay.json"
        changed.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(changed)}}), encoding="utf-8")
        try:
            result = subprocess.run(
                [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
                cwd=PACKAGE,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                check=False,
                timeout=30,
            )
        except subprocess.TimeoutExpired as error:
            output = error.stdout or b""
            if isinstance(output, bytes):
                output = output.decode(errors="replace")
            if marker not in output:
                print(output, file=sys.stderr)
                raise SystemExit(f"{name}: timed out without its witness assertion")
            print(f"PASS {name}")
            return
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "uncertain-append-keeps-sticky-poison",
    "if receipt.Stage != storageleveldblogdurableappend.StageNoEffects {\n\t\t\twriter.poisoned = &PoisonedWriterError{cause: err}\n\t\t}",
    "if false {\n\t\t\twriter.poisoned = &PoisonedWriterError{cause: err}\n\t\t}",
    "TestUncertainSyncKeepsOldViewPoisonsWriterAndColdReopensDurableBatch",
    "later write did not retain sticky cause",
)
mutation(
    "active-tombstone-hides-recovered-value",
    "if activeResult.Kind != storagelsmversionedmemtable.ReadMissing {",
    "if false {",
    "TestOpenRecoversLatestAndWritesTombstonesOverBaseline",
    "tombstone did not hide baseline",
)
mutation(
    "reader-gate-is-not-held-over-sync",
    "receipt, synced, err := storageleveldbdurablebatchcommit.Append(writer.device, writer.appendOffset, prepared)",
    "writer.stateMu.Lock()\n\treceipt, synced, err := storageleveldbdurablebatchcommit.Append(writer.device, writer.appendOffset, prepared)\n\twriter.stateMu.Unlock()",
    "TestReadersFinishOnOldViewWhileSyncBlocksAndWritersGetDisjointSequences",
    "reader blocked behind a pending Sync",
)
mutation(
    "open-threads-operation-and-retained-budgets",
    "recovered, receipt, err = storageleveldbwaltailrestore.RestoreWithBudget(device, fileSize, limits, *budget)",
    "recovered, receipt, err = storageleveldbwaltailrestore.Restore(device, fileSize, limits)",
    "TestOpenWithBudgetRefusalReturnsNoWriterAndMutatesNothing",
    "operation_cap",
)
mutation(
    "budget-refusal-never-publishes-a-writer",
    "if err != nil {\n\t\treturn nil, receipt, err\n\t}",
    "if err != nil {\n\t\treturn &Writer{}, receipt, err\n\t}",
    "TestOpenWithBudgetRefusalReturnsNoWriterAndMutatesNothing",
    "OpenWithBudget refusal=",
)
