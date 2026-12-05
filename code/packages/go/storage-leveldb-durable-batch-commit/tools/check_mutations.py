#!/usr/bin/env python3
"""Exercise acknowledged-batch token and publication ordering controls."""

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
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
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
    "append-failure-returns-no-acknowledged-token",
    "if err != nil {\n\t\treturn receipt, SyncedBatch{}, err\n\t}",
    "if err != nil {\n\t\treturn receipt, SyncedBatch{apply: prepared.apply, acknowledged: true}, err\n\t}",
    "TestAppendFailureReturnsNoInstallTokenEvenAfterSyncEffect",
    "failed append yielded installable token",
)
mutation(
    "publish-installs-acknowledged-plan",
    "if err := Install(table, synced); err != nil {\n\t\treturn receipt, err\n\t}",
    "if false {\n\t\treturn receipt, ErrUnacknowledgedBatch\n\t}\n\t_ = synced",
    "TestPrepareOwnsCanonicalWireAndApplyPlanUntilDurablePublication",
    "published value=",
)
mutation(
    "zero-prepared-refused-before-append",
    "if prepared.wire == nil {\n\t\treturn storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, SyncedBatch{}, ErrUnpreparedBatch\n\t}",
    "if false {\n\t\treturn storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, SyncedBatch{}, ErrUnpreparedBatch\n\t}",
    "TestAppendRefusesZeroPreparedValueBeforeWriter",
    "zero prepared append=",
)
mutation(
    "zero-synced-token-refused-before-install",
    "if !synced.acknowledged {",
    "if false {",
    "TestInstallNilPrecedesZeroTokenAndEmptyAcknowledgementIsReusable",
    "zero token install=",
)
