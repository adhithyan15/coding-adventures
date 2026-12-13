"""Reported instrumented lines, never a native execution or mapping receipt.

Only a later owning application may bind an isolated detailed export to actual
source/ELF/profile/tool context. This pure receiver checks finite data shape,
source bounds and independent summary consistency. Unmapped physical lines
have no inferred meaning here. VER35bs.
"""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass

from ver35_native_coverage_summary import (
    CoverageSummaryError,
    NativeCoverageSummary,
    decode_native_coverage,
)

MAX_BYTES, MAX_ROWS = 256*1024, 4096


class NativeLinesError(Exception):
    """Fixed refusal without report/source text or provider paths."""


@dataclass(frozen=True)
class NativeLineCoverage:
    report: bytes
    summary: NativeCoverageSummary
    rows: tuple[tuple[int, int], ...]

    def describe(self):
        description = self.summary.describe()
        return description | {"schema": "ver35-native-line-data-v1", "scope": "reported-instrumented-lines",
                              "summary_identity": description["identity"],
                              "identity": {"length": len(self.report), "sha256": hashlib.sha256(self.report).hexdigest()},
                              "reported_mapped_lines": len(self.rows),
                              "reported_hit_lines": sum(count > 0 for _, count in self.rows),
                              "uncovered_mapped_lines": [line for line, count in self.rows if count == 0]}


def decode_native_lines(payload, *, source):
    if type(payload) is not bytes or not 0 < len(payload) <= MAX_BYTES:
        raise NativeLinesError("native line report bytes refused")
    records = payload.split(b"\n")
    # Nine fixed records, including the trailing empty field, surround the
    # nonempty DA block. Bound this before creating per-line result objects.
    if not 10 <= len(records) <= MAX_ROWS+9:
        raise NativeLinesError("native line report row budget differs")
    try:
        normalized = b"\n".join((*records[:3], *records[-6:]))
        summary = decode_native_coverage(normalized, source=source)
    except CoverageSummaryError:
        raise NativeLinesError("native line report summary or source refused") from None
    rows, last = [], 0
    for record in records[3:-6]:
        match = re.fullmatch(rb"DA:([1-9][0-9]{0,9}),(0|[1-9][0-9]{0,19})", record)
        if match is None:
            raise NativeLinesError("native line record encoding differs")
        line, count = int(match[1]), int(match[2])
        if not last < line <= summary.source_lines or count > 2**64-1:
            raise NativeLinesError("native line record range or order differs")
        rows.append((line, count))
        last = line
    if len(rows) != summary.lines_found or sum(count > 0 for _, count in rows) != summary.lines_hit:
        raise NativeLinesError("native line records disagree with summary")
    return NativeLineCoverage(payload, summary, tuple(rows))
