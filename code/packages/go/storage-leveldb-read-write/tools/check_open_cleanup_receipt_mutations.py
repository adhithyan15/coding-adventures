#!/usr/bin/env python3
"""Kill locked-open cleanup receipt regressions with private seam witnesses."""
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
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1 -mod=readonly", "GOMAXPROCS": "2"})
MUTATIONS = [
    {
        "name": "call-adapter-close-on-primary-refusal",
        "old": "receipt.RotationAdapter.CloseError = rotationDir.Close()",
        "new": "receipt.RotationAdapter.CloseError = nil",
        "test": "TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors",
        "witness": "callback order=",
    },
    {
        "name": "call-lease-close-on-primary-refusal",
        "old": "receipt.DirectoryLease.CloseError = lease.Close()",
        "new": "receipt.DirectoryLease.CloseError = nil",
        "test": "TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors",
        "witness": "callback order=",
    },
    {
        "name": "preserve-adapter-before-lease-order",
        "old": "if rotationDir != nil {\n\t\t\treceipt.RotationAdapter.CloseAttempted = true\n\t\t\treceipt.RotationAdapter.CloseError = rotationDir.Close()\n\t\t}\n\t\treceipt.DirectoryLease.CloseAttempted = true\n\t\treceipt.DirectoryLease.CloseError = lease.Close()",
        "new": "receipt.DirectoryLease.CloseAttempted = true\n\t\treceipt.DirectoryLease.CloseError = lease.Close()\n\t\tif rotationDir != nil {\n\t\t\treceipt.RotationAdapter.CloseAttempted = true\n\t\t\treceipt.RotationAdapter.CloseError = rotationDir.Close()\n\t\t}",
        "test": "TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors",
        "witness": "callback order=",
    },
    {
        "name": "preserve-primary-error-identity",
        "old": "receipt.DirectoryLease.CloseError = lease.Close()\n\t\treturn DB{}, receipt, err",
        "new": "receipt.DirectoryLease.CloseError = lease.Close()\n\t\treturn DB{}, receipt, fmt.Errorf(\"open refusal: %w\", err)",
        "test": "TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors",
        "witness": "want zero DB and exact primary",
    },
    {
        "name": "require-lease-before-callback",
        "old": "if nilCloser(lease) {",
        "new": "if false {",
        "test": "TestLockedOpenReceiptNilResourcesAndAcquisitionRefusals",
        "witness": "panic: runtime error",
    },
    {
        "name": "transfer-lease-only-on-success",
        "old": "receipt.DirectoryLease.Transferred = true",
        "new": "receipt.DirectoryLease.Transferred = false",
        "test": "TestLockedOpenReceiptTransfersResourcesToDBClose",
        "witness": "lease was not transferred",
    },
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {m["name"] for m in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [m for m in MUTATIONS if m["name"] in selected]

source = PACKAGE / "read_write.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="locked-open-receipt-mutant-") as temporary:
        root = Path(temporary)
        mutant, overlay = root / "read_write.go", root / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE, env=ENV, text=True, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected receipt witness missing")
    print(f"PASS {mutation['name']}")
