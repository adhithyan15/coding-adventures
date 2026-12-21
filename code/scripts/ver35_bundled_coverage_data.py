"""Two fixed source roles retain reported, differently counted line metrics.

LLVM's function-group sums and merged-file DA rows are different units. This
pure receiver admits bounded reported data and source bytes; it authenticates
no execution, mapping completeness or effect verdict. Host/native processing
belongs to a separately confined owning application. VER35da.
"""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass

import ver35_producer_sources as sources
from ver35_native_coverage_summary import CoverageSummaryError, _count

MAX_SUMMARY, MAX_DETAIL, MAX_ROWS, MAX_FUNCTIONS = 2048, 512*1024, 8192, 65536
TAGS = (b"FNF", b"FNH", b"BRF", b"BRH", b"LF", b"LH")


class BundledCoverageError(Exception):
    """Fixed refusal without source/report/digest/path values."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _metric(found, hit):
    return {"found": found, "hit": hit, "basis_points": hit*10000//found}


@dataclass(frozen=True)
class SourceCoverage:
    name: str
    source: bytes
    summary: bytes
    functions_found: int
    functions_hit: int
    lines_found: int
    lines_hit: int
    rows: tuple[tuple[int, int], ...] | None

    def describe(self):
        result = {"source": _identity(self.source), "physical_lines": self.source.count(b"\n")+int(not self.source.endswith(b"\n")),
                  "reported_function_groups": _metric(self.functions_found, self.functions_hit),
                  "reported_function_group_line_coverage": _metric(self.lines_found, self.lines_hit)}
        if self.rows is not None:
            result |= {"unique_file_lines": _metric(len(self.rows), sum(count > 0 for _, count in self.rows)),
                       "uncovered_mapped_lines": [line for line, count in self.rows if count == 0]}
        return result


@dataclass(frozen=True)
class BundledCoverage:
    report: bytes
    summary: bytes
    source_bundle: sources.SourceBundle
    records: tuple[SourceCoverage, ...]
    detailed: bool

    def describe(self):
        # Sum the units before dividing. A short file must not receive the
        # same weight as a long file merely because each has a percentage.
        result = {"schema": "ver35-bundled-coverage-data-v1", "profile": "fixed-two-source-llvm-file-lines-v1" if self.detailed else "fixed-two-source-llvm-summary-v1",
                  "identity": _identity(self.report), "summary_identity": _identity(self.summary), "source_bundle": self.source_bundle.describe(),
                  "sources": {row.name: row.describe() for row in self.records},
                  "reported_function_groups": _metric(sum(row.functions_found for row in self.records), sum(row.functions_hit for row in self.records)),
                  "reported_function_group_line_coverage": _metric(sum(row.lines_found for row in self.records), sum(row.lines_hit for row in self.records)),
                  "measurement_status": "data-only", "measurement_origin": "not-authenticated", "native_measurement": "not-established",
                  "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "source_native_binding": "not-established",
                  "production_artifact_coverage": "not-established", "compiler_sdk_coverage": "not-measured", "branch_coverage": "not-measured",
                  "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
                  "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
        if self.detailed:
            result["unique_file_lines"] = _metric(sum(len(row.rows) for row in self.records), sum(count > 0 for row in self.records for _, count in row.rows))
        return result


def _record(records, member, detailed):
    if (not 8+int(detailed) <= len(records) <= 8+(4096 if detailed else 0)
            or records[0] != b"SF:/input/producer-src/"+member.name.encode("ascii") or records[-1] != b"end_of_record"):
        raise BundledCoverageError("bundled coverage source record differs")
    normalized = (*records[:3], *records[-5:])
    found, hit, branches, branch_hits, lines, line_hits = tuple(_count(row, tag) for tag, row in zip(TAGS, normalized[1:-1], strict=True))
    physical = member.payload.count(b"\n")+int(not member.payload.endswith(b"\n"))
    if (not 1 <= found <= MAX_FUNCTIONS or hit > found or not 1 <= lines <= found*physical
            or line_hits > lines or branches != 0 or branch_hits != 0):
        raise BundledCoverageError("bundled coverage independent summary bounds differ")
    rows = None
    if detailed:
        collected, last = [], 0
        for raw in records[3:-5]:
            match = re.fullmatch(rb"DA:([1-9][0-9]{0,9}),(0|[1-9][0-9]{0,19})", raw)
            if match is None:
                raise BundledCoverageError("bundled coverage line encoding differs")
            line, count = int(match[1]), int(match[2])
            if not last < line <= physical or count > 2**64-1:
                raise BundledCoverageError("bundled coverage line range or order differs")
            collected.append((line, count))
            last = line
        rows = tuple(collected)
    return SourceCoverage(member.name, member.payload, b"\n".join(normalized)+b"\n", found, hit, lines, line_hits, rows)


def _decode(payload, *, manifest, source_members, expected_sha256, detailed):
    try:
        bundle = sources.decode_source_bundle(manifest, source_members, expected_sha256=expected_sha256)
    except sources.SourceBundleError:
        raise BundledCoverageError("bundled coverage source-set admission refused") from None
    limit = MAX_DETAIL if detailed else MAX_SUMMARY
    if type(payload) is not bytes or not 0 < len(payload) <= limit:
        raise BundledCoverageError("bundled coverage report bytes refused")
    # Even a byte-budget-sized all-newline input cannot allocate an unbounded
    # row list. One extra split distinguishes the exact maximum from overflow.
    rows = payload.split(b"\n", MAX_ROWS+17)
    if not 17+2*int(detailed) <= len(rows) <= (MAX_ROWS+17 if detailed else 17) or rows[-1]:
        raise BundledCoverageError("bundled coverage record budget or terminator differs")
    ends = [index for index, row in enumerate(rows) if row == b"end_of_record"]
    if len(ends) != 2 or ends[-1] != len(rows)-2:
        raise BundledCoverageError("bundled coverage source cardinality differs")
    result, start = [], 0
    try:
        for end, member in zip(ends, bundle.members, strict=True):
            result.append(_record(rows[start:end+1], member, detailed))
            start = end+1
    except CoverageSummaryError:
        raise BundledCoverageError("bundled coverage counter encoding differs") from None
    summary = b"".join(row.summary for row in result)
    return BundledCoverage(payload, summary, bundle, tuple(result), detailed)


def decode_bundled_summary(payload, *, manifest, source_members, expected_sha256):
    return _decode(payload, manifest=manifest, source_members=source_members, expected_sha256=expected_sha256, detailed=False)


def decode_bundled_lines(payload, *, manifest, source_members, expected_sha256):
    return _decode(payload, manifest=manifest, source_members=source_members, expected_sha256=expected_sha256, detailed=True)
