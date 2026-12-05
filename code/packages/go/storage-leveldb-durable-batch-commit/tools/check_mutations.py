#!/usr/bin/env python3
"""Exercise durable batch publication's ordering and admission controls."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "commit.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-durable-batch-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "commit.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
            timeout=90,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "install-after-not-before-durable-append",
    "receipt, err := storageleveldblogdurableappend.Append(writer, offset, prepared.wire)",
    "_, _ = storageleveldbwalbatchapply.InstallPrepared(table, prepared.apply)\n\treceipt, err := storageleveldblogdurableappend.Append(writer, offset, prepared.wire)",
    "TestPrepareOwnsCanonicalWireAndApplyPlanUntilDurablePublication",
    "prepared revision changed before append Sync",
)
mutation(
    "append-failure-stops-before-install",
    "if err != nil {\n\t\treturn receipt, err\n\t}",
    "if false {\n\t\treturn receipt, err\n\t}",
    "TestPublishWriteFailurePreservesExactErrorAndDoesNotApply",
    "failure=(",
)
mutation(
    "sync-ack-required-before-install",
    "if err != nil {\n\t\treturn receipt, err\n\t}",
    "if err != nil && receipt.Stage != storageleveldblogdurableappend.StageSyncUncertain {\n\t\treturn receipt, err\n\t}",
    "TestPublishSyncFailurePreservesExactErrorAndDoesNotApply",
    "failure=(",
)
mutation(
    "zero-prepared-value-refused-before-append",
    "if prepared.wire == nil {\n\t\treturn storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, ErrUnpreparedBatch\n\t}",
    "if false {\n\t\treturn storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, ErrUnpreparedBatch\n\t}",
    "TestPublishRefusesNilTableAndZeroPlanBeforeWriter",
    "zero plan=",
)
