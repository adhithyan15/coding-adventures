"""Closed common-producer data agreement, never a native mapping receipt.

The original JSON document and LCOV report keep separate identities. A compact
integer/bool segment array is only a derived validation view: copying its rows
does not transfer the original document's identity or authenticate its origin.
Complete source/tool/profile/ELF ownership belongs to a later application.
VER35dv.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from decimal import Decimal

import ver35_bundled_coverage_data as lcov_data
import ver35_llvm_segment_lines as segment_data
from ver35_llvm_json import LLVMJSONError, decode_llvm_json

MAX_BYTES, MAX_COUNT = 512*1024, 2**32-1
CATEGORIES = ("lines", "functions", "instantiations", "regions", "branches", "mcdc")
WITH_NOTCOVERED = frozenset(("regions", "branches", "mcdc"))


class JSONLCOVError(Exception):
    """Fixed refusal without report/source/key/counter/path details."""


def _fields(value, fields):
    if type(value) is not dict or set(value) != set(fields):
        raise JSONLCOVError("JSON LCOV object fields differ")


@dataclass(frozen=True)
class Metric:
    name: str
    count: int
    covered: int
    percent: int | Decimal
    notcovered: int | None


def _summary(value):
    _fields(value, CATEGORIES)
    metrics = []
    for name in CATEGORIES:
        row = value[name]
        _fields(row, ("count", "covered", "percent", "notcovered") if name in WITH_NOTCOVERED else ("count", "covered", "percent"))
        count, covered, percent = row["count"], row["covered"], row["percent"]
        if (type(count) is not int or not 0 <= count <= MAX_COUNT or
                type(covered) is not int or not 0 <= covered <= count):
            raise JSONLCOVError("JSON LCOV metric counts refused")
        if (type(percent) not in (int, Decimal) or
                type(percent) is Decimal and not percent.is_finite() or not 0 <= percent <= 100):
            raise JSONLCOVError("JSON LCOV reported percentage refused")
        if ((covered == 0 and percent != 0) or (covered == count > 0 and percent != 100) or
                0 < covered < count and not 0 < percent < 100):
            raise JSONLCOVError("JSON LCOV percentage endpoint differs")
        notcovered = row.get("notcovered")
        if name in WITH_NOTCOVERED and (type(notcovered) is not int or notcovered != count-covered):
            raise JSONLCOVError("JSON LCOV metric complement differs")
        if name in ("branches", "mcdc") and count != 0:
            raise JSONLCOVError("JSON LCOV unsupported coverage category")
        metrics.append(Metric(name, count, covered, percent, notcovered))
    return tuple(metrics)


def _segments(values, physical):
    # JSON has already bounded raw lexemes/allocation. Restrict the complete
    # subtree before serialization: Decimal cannot become int, strings cannot
    # acquire a numeric meaning, and there is no user serializer callback.
    for row in values:
        if (type(row) is not list or len(row) != 6 or any(type(v) is not int for v in row[:3]) or
                any(type(v) is not bool for v in row[3:])):
            raise JSONLCOVError("JSON LCOV segment field types differ")
        if not 1 <= row[0] <= physical:
            raise JSONLCOVError("JSON LCOV segment line exceeds source")
    derived = json.dumps(values, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")
    try:
        return segment_data.decode_segment_lines(derived)
    except segment_data.SegmentLinesError:
        raise JSONLCOVError("JSON LCOV segment data refused") from None


@dataclass(frozen=True)
class JSONSourceData:
    name: str
    metrics: tuple[Metric, ...]
    segments: segment_data.SegmentLineData


@dataclass(frozen=True)
class JSONLCOVData:
    payload: bytes
    lcov: lcov_data.BundledCoverage
    records: tuple[JSONSourceData, ...]
    totals: tuple[Metric, ...]

    def describe(self):
        return self.lcov.describe() | {"schema": "ver35-json-lcov-line-data-v1", "profile": "llvm3.1-file-line-data-no-functions-v1",
                                       "identity": lcov_data._identity(self.payload), "lcov_identity": lcov_data._identity(self.lcov.report),
                                       "segment_views": {row.name: {"identity_scope": "derived-segment-array", **row.segments.describe()}
                                                         for row in self.records},
                                       "file_line_correspondence": "exact-ordered-data-only", "function_records": "not-included",
                                       "unsupported_record_policy": "empty-branches-expansions-mcdc-only",
                                       "native_export_binding": "not-established"}


def decode_json_lcov_lines(json_payload, lcov_payload, *, manifest, source_members, expected_sha256):
    if type(json_payload) is not bytes or not 0 < len(json_payload) <= MAX_BYTES:
        raise JSONLCOVError("JSON LCOV JSON bytes exceed bounds")
    try:
        lcov = lcov_data.decode_bundled_lines(lcov_payload, manifest=manifest, source_members=source_members, expected_sha256=expected_sha256)
    except lcov_data.BundledCoverageError:
        raise JSONLCOVError("JSON LCOV source or LCOV data refused") from None
    try:
        root = decode_llvm_json(json_payload)
    except LLVMJSONError:
        raise JSONLCOVError("JSON LCOV JSON data refused") from None
    _fields(root, ("data", "type", "version"))
    if (type(root["type"]) is not str or root["type"] != "llvm.coverage.json.export" or
            type(root["version"]) is not str or root["version"] != "3.1.0" or
            type(root["data"]) is not list or len(root["data"]) != 1):
        raise JSONLCOVError("JSON LCOV document profile differs")
    section = root["data"][0]
    _fields(section, ("files", "totals"))
    files = section["files"]
    if type(files) is not list or len(files) != 2:
        raise JSONLCOVError("JSON LCOV source cardinality differs")
    total_segments = 0
    for file, reference in zip(files, lcov.records, strict=True):
        _fields(file, ("filename", "branches", "expansions", "mcdc_records", "segments", "summary"))
        if type(file["filename"]) is not str or file["filename"] != "/input/producer-src/"+reference.name:
            raise JSONLCOVError("JSON LCOV source role differs")
        if any(type(file[key]) is not list or file[key] for key in ("branches", "expansions", "mcdc_records")):
            raise JSONLCOVError("JSON LCOV unsupported records present")
        if type(file["segments"]) is not list:
            raise JSONLCOVError("JSON LCOV segment array differs")
        total_segments += len(file["segments"])
    if total_segments > segment_data.MAX_SEGMENTS:
        raise JSONLCOVError("JSON LCOV aggregate segments exceed bounds")
    records = []
    for file, reference in zip(files, lcov.records, strict=True):
        metrics = _summary(file["summary"])
        lines, functions = metrics[:2]
        if ((functions.count, functions.covered, lines.count, lines.covered) !=
                (reference.functions_found, reference.functions_hit, reference.lines_found, reference.lines_hit)):
            raise JSONLCOVError("JSON LCOV function-group metrics disagree")
        physical = reference.source.count(b"\n")+int(not reference.source.endswith(b"\n"))
        segments = _segments(file["segments"], physical)
        if segments.rows != reference.rows:
            raise JSONLCOVError("JSON LCOV ordered mapped rows disagree")
        records.append(JSONSourceData(reference.name, metrics, segments))
    totals = _summary(section["totals"])
    for index, metric in enumerate(totals):
        expected = (sum(row.metrics[index].count for row in records), sum(row.metrics[index].covered for row in records),
                    sum(row.metrics[index].notcovered for row in records) if metric.name in WITH_NOTCOVERED else None)
        if (metric.count, metric.covered, metric.notcovered) != expected:
            raise JSONLCOVError("JSON LCOV aggregate metrics disagree")
    return JSONLCOVData(json_payload, lcov, tuple(records), totals)
