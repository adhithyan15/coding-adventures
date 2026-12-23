#!/usr/bin/env python3
"""Kill locked-create receipt regressions using its private lifecycle witnesses."""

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
        "name": "record-bootstrap-adapter-close-attempt",
        "old": "receipt.BootstrapAdapter.CloseError = adapter.Close()",
        "new": "receipt.BootstrapAdapter.CloseError = nil",
        "test": "TestCreateLockedRootWithReceiptCleanupOrderingAndIdentity",
        "witness": "cleanup errors=",
    },
    {
        "name": "preserve-publish-error-primary",
        "old": "return DB{}, receipt, publishErr",
        "new": "return DB{}, receipt, receipt.BootstrapAdapter.CloseError",
        "test": "TestCreateLockedRootWithReceiptCleanupOrderingAndIdentity",
        "witness": "primary error identity=",
    },
    {
        "name": "record-failed-open-recovery",
        "old": "receipt.Recovery = recovery",
        "new": "receipt.Recovery = storageleveldbwaltailrestore.Receipt{AppendOffset: recovery.AppendOffset}",
        "test": "TestCreateLockedRootWithReceiptCarriesFailedRecoveryAndClosesInOrder",
        "witness": "failed recovery evidence=",
    },
    {
        "name": "close-rotation-before-lease-on-open-refusal",
        "old": "if receipt.RotationAdapter.Acquired {\n\t\t\treceipt.RotationAdapter.CloseAttempted = true\n\t\t\treceipt.RotationAdapter.CloseError = rotation.Close()\n\t\t}\n\t\tcloseLease()\n\t\treturn DB{}, receipt, openErr",
        "new": "closeLease()\n\t\tif receipt.RotationAdapter.Acquired {\n\t\t\treceipt.RotationAdapter.CloseAttempted = true\n\t\t\treceipt.RotationAdapter.CloseError = rotation.Close()\n\t\t}\n\t\treturn DB{}, receipt, openErr",
        "test": "TestCreateLockedRootWithReceiptCarriesFailedRecoveryAndClosesInOrder",
        "witness": "events=",
    },
    {
        "name": "transfer-lease-only-after-open-success",
        "old": "receipt.DirectoryLease.Transferred = true",
        "new": "receipt.DirectoryLease.Transferred = false",
        "test": "TestCreateLockedRootWithReceiptTransfersResourcesAndPreservesRotationRefusal",
        "witness": "receipt=",
    },
    {
        "name": "transfer-rotation-only-after-open-success",
        "old": "receipt.RotationAdapter.Transferred = true",
        "new": "receipt.RotationAdapter.Transferred = false",
        "test": "TestCreateLockedRootWithReceiptTransfersRotationAdapter",
        "witness": "receipt=",
    },
    {
        "name": "reject-nil-lease-before-following-callbacks",
        "old": "if nilCloser(lease) {",
        "new": "if false {",
        "test": "TestCreateLockedRootWithReceiptRejectsInvalidLifecycleResults/nil_lease",
        "witness": "err=<nil>",
    },
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {mutation["name"] for mutation in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "locked_create_receipt.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(
        prefix="locked-create-receipt-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutant, overlay = root / "locked_create_receipt.go", root / "overlay.json"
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
            raise SystemExit(f"{mutation['name']}: expected receipt witness missing")
    print(f"PASS {mutation['name']}")
