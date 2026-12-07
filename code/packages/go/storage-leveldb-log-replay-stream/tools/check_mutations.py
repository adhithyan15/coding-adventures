#!/usr/bin/env python3
"""Check replay cursor selection and no-speculative-read behavior."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "reader.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="log-replay-stream-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "reader.go"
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
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "use-replay-cursor-for-raw-types",
    "storageleveldblogreadblock.OpenForReplay(reader.source, reader.fileSize, reader.blockStart)",
    "storageleveldblogreadblock.Open(reader.source, reader.fileSize, reader.blockStart)",
    "TestUnknownRawTypeContinuesWithinBlockAndOrphansReport",
    "unknown/follower replay=",
)
mutation(
    "return-complete-record-before-another-read",
    "if outcome.Complete {\n\t\t\treader.lastRecordEnd = reader.cursor.Offset()\n\t\t\treturn Record{Offset: outcome.Offset, Bytes: outcome.Bytes}, true, nil",
    "if outcome.Complete && false {\n\t\t\treader.lastRecordEnd = reader.cursor.Offset()\n\t\t\treturn Record{Offset: outcome.Offset, Bytes: outcome.Bytes}, true, nil",
    "TestReplayRecordAndDropOrderingWithoutNextBlockRead",
    "Next=",
)

mutation(
    "only-round-the-last-five-block-bytes",
    "blockBytes-6",
    "blockBytes-7",
    "TestNewAtValidationRoundingAndNoReadAtOrBeyondEOF",
    "six_bytes_remaining",
)

mutation(
    "report-filter-includes-equality",
    "report.Bytes > uint64(consumed-reader.initialOffset)",
    "report.Bytes >= uint64(consumed-reader.initialOffset)",
    "TestNewAtReportFilterUsesConsumedSpanAndIncludesEquality",
    "exact_consumed_span",
)

mutation(
    "propagate-report-policy-error",
    "if err := reader.report(report); err != nil {\n\t\t\treader.offset = report.Offset\n\t\t\treturn err\n\t\t}",
    "if err := reader.report(report); err != nil {\n\t\t\treader.offset = report.Offset\n\t\t\treturn nil\n\t\t}",
    "TestRejectingPhysicalReportStopsBeforeNextBlockAndSticks",
    "rejecting physical report=",
)

mutation(
    "policy-error-sticky-before-read",
    "if reader.sticky != nil {\n\t\treturn Record{}, false, reader.sticky\n\t}",
    "if false {\n\t\treturn Record{}, false, reader.sticky\n\t}",
    "TestRejectingPhysicalReportStopsBeforeNextBlockAndSticks",
    "sticky Next=",
)

mutation(
    "remember-exclusive-end-for-delivered-record",
    "if outcome.Complete {\n\t\t\treader.lastRecordEnd = reader.cursor.Offset()\n\t\t\treturn Record{Offset: outcome.Offset, Bytes: outcome.Bytes}, true, nil",
    "if outcome.Complete {\n\t\t\treturn Record{Offset: outcome.Offset, Bytes: outcome.Bytes}, true, nil",
    "TestLastRecordEndTracksOnlySuccessfullyDeliveredRecords",
    "record 0 end=",
)

mutation(
    "record-end-is-exclusive-not-record-start",
    "reader.lastRecordEnd = reader.cursor.Offset()",
    "reader.lastRecordEnd = outcome.Offset",
    "TestLastRecordEndTracksOnlySuccessfullyDeliveredRecords",
    "record 0 end=",
)

mutation(
    "record-end-waits-for-same-feed-report-admission",
    "if err := reader.emitLogical(item.Offset, reader.cursor.Offset(), outcome.Drop); err != nil {\n\t\t\treturn Record{}, false, reader.fail(err)\n\t\t}",
    "if outcome.Complete {\n\t\t\treader.lastRecordEnd = reader.cursor.Offset()\n\t\t}\n\t\tif err := reader.emitLogical(item.Offset, reader.cursor.Offset(), outcome.Drop); err != nil {\n\t\t\treturn Record{}, false, reader.fail(err)\n\t\t}",
    "TestLastRecordEndWaitsForSameFeedDropReportBeforeCandidateDelivery",
    "candidate end recorded before report admission=",
)
