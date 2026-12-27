#!/usr/bin/env python3
"""Kill bounded journal admission, identity, padding, and poison mutants."""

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
        "name": "check-event-cap-before-decode",
        "old": "if uint64(len(events)) >= limits.MaxEvents || len(events) == int(^uint(0)>>1) {",
        "new": "if len(events) == int(^uint(0)>>1) {",
        "test": "TestOpenLimitsRefuseBeforeTheirWorkBoundary",
        "witness": "event cap result=",
    },
    {
        "name": "check-append-event-cap-before-lower-call",
        "old": "if len(state.events) == int(^uint(0)>>1) || uint64(len(state.events)) >= state.limits.MaxEvents {",
        "new": "if false {",
        "test": "TestAppendEventAndOperationCapsRefuseBeforeLowerIO",
        "witness": "append event cap refusal=",
    },
    {
        "name": "check-append-operation-cap-before-lower-call",
        "old": "if event.Phase == PhaseIntent && state.operations >= state.limits.MaxOperations {",
        "new": "if false {",
        "test": "TestAppendEventAndOperationCapsRefuseBeforeLowerIO",
        "witness": "append operation cap refusal=",
    },
    {
        "name": "reject-unplanned-trailing-extent",
        "old": "if end != fileSize || (fileSize == 0 && hasLast) || (fileSize != 0 && (!hasLast || lastEnd != fileSize)) {",
        "new": "if false && (fileSize == 0 && hasLast || fileSize != 0 && (!hasLast || lastEnd != fileSize)) {",
        "test": "TestOpenRejectsInnerCorruptionTruncationAndTrailingBytes",
        "witness": "truncated prefix 1=",
    },
    {
        "name": "refuse-noncanonical-logical-record-end",
        "old": "if !hasActualEnd || actualEnd != end {",
        "new": "if !hasActualEnd || (actualEnd != end && false) {",
        "test": "TestOpenRejectsInnerCorruptionTruncationAndTrailingBytes",
        "witness": "split record with noncanonical planned end=",
    },
    {
        "name": "check-short-padding-bytes",
        "old": "if value != 0 {",
        "new": "if value != 0 && false {",
        "test": "TestCanonicalJournalPaddingAndZeroPaddingRefusal",
        "witness": "nonzero-padding refusal=",
    },
    {
        "name": "preflight-cumulative-work-before-append",
        "old": "if workNeed < candidateCount || workNeed > state.limits.MaxWorkUnits-state.work {",
        "new": "if workNeed < candidateCount {",
        "test": "TestAppendPreflightAndDurabilityPoisoning",
        "witness": "work refusal=",
    },
    {
        "name": "preflight-reader-work-before-callback",
        "old": "if reader.calls == math.MaxUint64 || reader.work == reader.maxWork {",
        "new": "if reader.calls == math.MaxUint64 {",
        "test": "TestOpenIdentityExtentAndFinalReplayWorkRefusals",
        "witness": "zero work pre-read refusal=",
    },
    {
        "name": "charge-final-replay-work",
        "old": "if !budget.consumeWork(uint64(len(events))) {",
        "new": "if false {",
        "test": "TestOpenIdentityExtentAndFinalReplayWorkRefusals",
        "witness": "post-decode replay work refusal=",
    },
    {
        "name": "check-physical-end-before-encode",
        "old": "if plannedEnd < state.cursor || uint64(plannedEnd) > state.limits.MaxJournalBytes {",
        "new": "if plannedEnd < state.cursor {",
        "test": "TestAppendPreflightAndDurabilityPoisoning",
        "witness": "extent refusal=",
    },
    {
        "name": "poison-after-attempted-write-or-sync",
        "old": "case storageleveldblogdurableappend.StageWriteAttempted, storageleveldblogdurableappend.StageSyncUncertain:\n\t\tstate.poisoned = true",
        "new": "case storageleveldblogdurableappend.StageWriteAttempted, storageleveldblogdurableappend.StageSyncUncertain:\n\t\tstate.poisoned = false",
        "test": "TestAppendPreflightAndDurabilityPoisoning",
        "witness": "append after attempted write failure =",
    },
    {
        "name": "bind-operation-to-session-owner",
        "old": "return operation.owner == state &&",
        "new": "return true &&",
        "test": "TestOperationHandlesAreBoundToTheirIssuingSession",
        "witness": "foreign operation handle accepted:",
    },
    {
        "name": "advance-create-run-evidence-id",
        "old": "if state.nextRunID == math.MaxUint64 {\n\t\tstate.runExhausted = true\n\t} else {\n\t\tstate.nextRunID++\n\t}",
        "new": "if state.nextRunID == math.MaxUint64 {\n\t\tstate.runExhausted = true\n\t} else {\n\t\tstate.nextRunID = state.nextRunID\n\t}",
        "test": "TestRecoveredPendingIsConservativeAndOnlyTupleFinalizable",
        "witness": "create after finalized no-effect=",
    },
]

selected = set(sys.argv[1:])
if selected:
    known = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - known
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "journal.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    old = mutation["old"]
    if original.count(old) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(
        prefix="lsm-run-intent-journal-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutated, overlay = root / "journal.go", root / "overlay.json"
        mutated.write_text(original.replace(old, mutation["new"], 1), encoding="utf-8")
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
                f"{mutation['name']}: behavioral witness did not kill mutant"
            )
    print(f"PASS {mutation['name']}")
