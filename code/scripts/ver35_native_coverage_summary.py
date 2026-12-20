"""Bounded reported source coverage, never an authenticated producer receipt.

Only the pinned line-only LCOV summary shape is admitted. Caller-supplied
counts and source bytes cannot bind an instrumented or production executable;
no threshold, host service or qualification authority exists here. VER35bl.
"""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass

MAX_BYTES, MAX_SOURCE, MAX_FUNCTIONS = 1024, 64 * 1024, 65536
SOURCE_RECORD = b"SF:/input/definition-driver.rs"
TAGS = (b"FNF", b"FNH", b"BRF", b"BRH", b"LF", b"LH")


class CoverageSummaryError(Exception):
    """Fixed refusal without raw source, report text or caller paths."""


def _count(record, tag):
    if not record.startswith(tag+b":"):
        raise CoverageSummaryError("native coverage summary tag differs")
    token = record[len(tag)+1:]
    if re.fullmatch(rb"0|[1-9][0-9]{0,9}", token) is None or int(token) > 2**32-1:
        raise CoverageSummaryError("native coverage summary count is unsupported")
    return int(token)


@dataclass(frozen=True)
class NativeCoverageSummary:
    summary: bytes
    source_length: int
    source_sha256: str
    source_lines: int
    functions_found: int
    functions_hit: int
    lines_found: int
    lines_hit: int

    def describe(self):
        # Integer basis points round down, never giving a float or empty
        # denominator an apparently perfect score. These remain reported data.
        return {"schema": "ver35-native-coverage-summary-diagnostic-v1", "scope": "producer-source-only",
                "profile": "rust1.100-producer-line-only-v1", "measurement_status": "data-only",
                "identity": {"length": len(self.summary), "sha256": hashlib.sha256(self.summary).hexdigest()},
                "source": {"length": self.source_length, "sha256": self.source_sha256, "physical_lines": self.source_lines},
                "reported_functions_found": self.functions_found, "reported_functions_hit": self.functions_hit,
                "reported_lines_found": self.lines_found, "reported_lines_hit": self.lines_hit,
                "reported_function_basis_points": self.functions_hit*10000//self.functions_found,
                "reported_line_basis_points": self.lines_hit*10000//self.lines_found,
                "measurement_origin": "not-authenticated", "instrumented_artifact_binding": "not-established",
                "production_artifact_coverage": "not-established", "dependency_compiler_library_coverage": "not-measured",
                "branch_coverage": "unmeasured", "region_coverage": "unmeasured", "semantic_completeness": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_native_coverage(payload, *, source):
    if type(source) is not bytes or not 0 < len(source) <= MAX_SOURCE or b"\0" in source:
        raise CoverageSummaryError("native coverage source input refused")
    try:
        source.decode("utf-8", errors="strict")
    except UnicodeError:
        raise CoverageSummaryError("native coverage source encoding refused") from None
    source_lines = source.count(b"\n") + int(not source.endswith(b"\n"))
    if type(payload) is not bytes or not 0 < len(payload) <= MAX_BYTES:
        raise CoverageSummaryError("native coverage summary bytes refused")
    rows = payload.split(b"\n")
    if len(rows) != 9 or rows[0] != SOURCE_RECORD or rows[7] != b"end_of_record" or rows[8]:
        raise CoverageSummaryError("native coverage summary framing differs")
    found, hit, branches, branch_hits, lines, line_hits = tuple(_count(row, tag) for tag, row in zip(TAGS, rows[1:7], strict=True))
    if not 1 <= found <= MAX_FUNCTIONS or hit > found or not 1 <= lines <= source_lines or line_hits > lines:
        raise CoverageSummaryError("native coverage summary totals differ")
    if branches != 0 or branch_hits != 0:
        raise CoverageSummaryError("native coverage branch profile is unsupported")
    return NativeCoverageSummary(payload, len(source), hashlib.sha256(source).hexdigest(), source_lines, found, hit, lines, line_hits)
