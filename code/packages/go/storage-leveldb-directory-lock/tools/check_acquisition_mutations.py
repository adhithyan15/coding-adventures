#!/usr/bin/env python3
"""Kill narrow acquisition-receipt mutations with exact lifecycle witnesses."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update(
    {
        "GOWORK": "off",
        "GOTOOLCHAIN": "local",
        "GOPROXY": "off",
        "GOFLAGS": "-p=1 -mod=readonly",
        "GOMAXPROCS": "2",
    }
)
MUTATIONS = [
    {
        "name": "record-returned-handle",
        "file": "acquisition.go",
        "old": "receipt := AcquisitionReceipt{HandleAcquired: true}",
        "new": "receipt := AcquisitionReceipt{}",
        "test": "TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup",
        "witness": "receipt=",
    },
    {
        "name": "mark-lease-transfer",
        "file": "acquisition.go",
        "old": "receipt.LeaseTransferred = true",
        "new": "receipt.LeaseTransferred = false",
        "test": "TestAcquisitionReceiptSuccessTransfersOneCloseOwner",
        "witness": "receipt=",
    },
    {
        "name": "record-cleanup-attempt",
        "file": "acquisition.go",
        "old": "receipt.CloseAttempted = true",
        "new": "receipt.CloseAttempted = false",
        "test": "TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup",
        "witness": "receipt=",
    },
    {
        "name": "preserve-close-error-and-call",
        "file": "acquisition.go",
        "old": "receipt.CloseError = lifecycle.close(file)",
        "new": "receipt.CloseError = nil",
        "test": "TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup",
        "witness": "cleanup error=",
    },
    {
        "name": "close-once",
        "file": "acquisition.go",
        "old": "receipt.CloseError = lifecycle.close(file)",
        "new": "receipt.CloseError = lifecycle.close(file)\n\t_ = lifecycle.close(file)",
        "test": "TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup",
        "witness": "calls open=",
    },
    {
        "name": "reject-typed-nil-stat-info",
        "file": "acquisition.go",
        "old": "if nilFileInfo(info) {",
        "new": "if info == nil {",
        "test": "TestAcquisitionReceiptRejectsNilInfoWithOneCleanupAttempt",
        "witness": "typed-nil-info",
    },
    {
        "name": "require-regular-lock-file",
        "file": "acquisition.go",
        "old": "if !info.Mode().IsRegular() {",
        "new": "if false {",
        "test": "TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup",
        "witness": "primary error=",
    },
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {mutation["name"] for mutation in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

for mutation in MUTATIONS:
    source = PACKAGE / mutation["file"]
    original = source.read_text(encoding="utf-8")
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(
        prefix="directory-lock-acquire-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutant, overlay = root / source.name, root / "overlay.json"
        mutant.write_text(
            original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8"
        )
        overlay.write_text(
            json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [
                GO,
                "test",
                f"-overlay={overlay}",
                "-count=1",
                "-run",
                f"^{mutation['test']}$",
                ".",
            ],
            cwd=PACKAGE,
            env=ENV,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if (
            result.returncode == 0
            or mutation["witness"] not in result.stdout
            or "build failed" in result.stdout
        ):
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected lifecycle witness missing")
    print(f"PASS {mutation['name']}")
