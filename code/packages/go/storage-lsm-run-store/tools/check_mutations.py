#!/usr/bin/env python3
"""Verify cleanup authority, conservative reservations, and sealed receipts."""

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
        "GOFLAGS": "-p=2 -mod=readonly",
        "GOMAXPROCS": "2",
    }
)

MUTATIONS = [
    {
        "name": "retain-failed-open-close-refusal",
        "file": "store.go",
        "old": "receipt.CloseAttempted = true\n\t\t\treceipt.CloseError = file.Close()\n\t\t}\n\t\treturn nil, receipt, err",
        "new": "receipt.CloseAttempted = true\n\t\t\t_ = file.Close()\n\t\t}\n\t\treturn nil, receipt, err",
        "test": "TestOpenWithReceiptRetainsEveryFailedAdmissionClose",
        "witness": "receipt=",
    },
    {
        "name": "never-remove-unknown-create-outcome",
        "file": "store.go",
        "old": "if record.state == runUnknown {\n\t\treturn ErrNotOwned",
        "new": "if false {\n\t\treturn ErrNotOwned",
        "test": "TestUnknownAndNoEffectCreationNeverAuthorizeRemoval",
        "witness": "Remove(unknown) =",
    },
    {
        "name": "retain-full-reservation-for-unknown-create",
        "file": "store.go",
        "old": "case CreateUnknown:\n\t\tstate.records[id] = &runRecord{state: runUnknown, reservation: maximum}",
        "new": "case CreateUnknown:\n\t\tstate.retained -= maximum\n\t\tstate.records[id] = &runRecord{state: runUnknown, reservation: maximum}",
        "test": "TestUnknownAndNoEffectCreationNeverAuthorizeRemoval",
        "witness": "unknown accounting retained=",
    },
    {
        "name": "release-budget-after-no-effect-create",
        "file": "store.go",
        "old": "case CreateNoEffect:\n\t\tstate.liveRuns--\n\t\tstate.retained -= maximum",
        "new": "case CreateNoEffect:\n\t\tstate.liveRuns--",
        "test": "TestUnknownAndNoEffectCreationNeverAuthorizeRemoval",
        "witness": "no-effect accounting retained=",
    },
    {
        "name": "verify-sealed-receipt-at-eof",
        "file": "reader.go",
        "old": "if !sameReceipt(actual, reader.record.receipt) {",
        "new": "if false {",
        "test": "TestReaderRequiresReceiptMatchAtVerifiedEOF",
        "witness": "EOF Next() = more",
    },
    {
        "name": "abort-does-not-write-footer",
        "file": "writer.go",
        "old": "primary := writer.firstErr\n\tcloseErr := writer.closeFile()",
        "new": "primary := writer.firstErr\n\t_, _ = writer.codec.Finish()\n\tcloseErr := writer.closeFile()",
        "test": "TestAbortWritesNoFooterKeepsIDUnsealedAndAllowsCleanup",
        "witness": "aborted file bytes=",
    },
    {
        "name": "aborted-run-remains-unreadable",
        "file": "writer.go",
        "old": "writer.record.writer = nil\n\twriter.record.state = runOwnedUnsealed\n\twriter.owner.active = nil\n\treturn primary",
        "new": "writer.record.writer = nil\n\twriter.record.state = runSealed\n\twriter.owner.active = nil\n\treturn primary",
        "test": "TestAbortWritesNoFooterKeepsIDUnsealedAndAllowsCleanup",
        "witness": "Open aborted ID=",
    },
    {
        "name": "begin-does-not-fork-shared-owner-scalars",
        "file": "store.go",
        "old": "if state == nil {\n\t\treturn nil, Attempt{}, ErrAttemptLimit\n\t}\n\tif state.closed {",
        "new": "if state == nil {\n\t\treturn nil, Attempt{}, ErrAttemptLimit\n\t}\n\tstateCopy := *state\n\tstate = &stateCopy\n\tif state.closed {",
        "test": "TestCopiedStoreSharesRunQuotaAndIdentifierHighWater",
        "witness": "Begin",
    },
    {
        "name": "close-does-not-detach-shared-owner-state",
        "file": "store.go",
        "old": "if state.closed {\n\t\treturn state.closeErr\n\t}\n\tstate.closed = true",
        "new": "stateCopy := *state\n\tstate = &stateCopy\n\tif state.closed {\n\t\treturn state.closeErr\n\t}\n\tstate.closed = true",
        "test": "TestCopiedStoreCloseIsSharedExactlyOnce",
        "witness": "Begin after alias Close()",
    },
]

selected = set(sys.argv[1:])
if selected:
    known = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - known
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

for mutation in MUTATIONS:
    source = PACKAGE / mutation["file"]
    original = source.read_text(encoding="utf-8")
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-run-store-mutant-") as temporary:
        root = Path(temporary)
        mutated, overlay = root / mutation["file"], root / "overlay.json"
        mutated.write_text(
            original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8"
        )
        overlay.write_text(
            json.dumps({"Replace": {str(source): str(mutated)}}), encoding="utf-8"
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
            raise SystemExit(
                f"{mutation['name']}: behavioral witness did not kill the mutant"
            )
    print(f"PASS {mutation['name']}")
