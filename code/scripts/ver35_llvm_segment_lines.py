"""Finite segment-array semantics, not LLVM-document or mapping admission.

LLVM's file-line iterator carries the last segment across empty lines. A gap
entry can mark a line without contributing its own execution count; a skipped
start can suppress that carried mapping. Keeping those rules separate avoids
mistaking an interval union for the pinned algorithm. VER35du.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from ver35_llvm_json import LLVMJSONError, decode_llvm_json

MAX_BYTES, MAX_SEGMENTS, MAX_SPAN = 512*1024, 8192, 4096
MAX_COORDINATE, SATURATED_COUNT = 1000000, 2**63-1


class SegmentLinesError(Exception):
    """Fixed refusal without report text, coordinates, counters or paths."""


@dataclass(frozen=True)
class SegmentLineData:
    payload: bytes
    segments: tuple[tuple[int, int, int, bool, bool, bool], ...]
    rows: tuple[tuple[int, int], ...]

    def describe(self):
        return {"profile": "ver35-llvm-segment-array-lines-v1", "status": "data-only",
                "identity": {"length": len(self.payload), "sha256": hashlib.sha256(self.payload).hexdigest()},
                "segments": len(self.segments),
                "scan_span": self.segments[-1][0]-self.segments[0][0]+1 if self.segments else 0,
                "mapped_lines": len(self.rows), "hit_lines": sum(count > 0 for _, count in self.rows),
                "mapping_completeness": "not-established", "source_binding": "not-established",
                "producer_binding": "not-established", "origin": "not-authenticated",
                "complete_effects": "not-established", "capability_verdict": "not-evaluated",
                "eligibility": "not-evaluated"}


def _rows(segments):
    if not segments:
        return ()
    rows, index, wrapped = [], 0, None
    for line in range(segments[0][0], segments[-1][0]+1):
        begin = index
        while index < len(segments) and segments[index][0] == line:
            index += 1
        current = segments[begin:index]
        # Non-gap counted starts contribute to the max, whereas ANY counted
        # entry (even a gap) may mark a line. Neither test substitutes for the
        # other. Wrapped initialization also retains Count when HasCount=false.
        starts = [s[2] for s in current if not s[5] and s[3] and s[4]]
        skipped = bool(current and not current[0][3] and current[0][4])
        mapped = (not skipped and (bool(wrapped and wrapped[3]) or bool(starts))) or any(s[3] and s[4] for s in current)
        if mapped:
            count = wrapped[2] if wrapped else 0
            if starts:
                count = max(count, *starts)
            rows.append((line, count))
        if current:
            wrapped = current[-1]
    return tuple(rows)


def decode_segment_lines(payload):
    if type(payload) is not bytes or not 0 < len(payload) <= MAX_BYTES:
        raise SegmentLinesError("segment line bytes exceed bounds")
    try:
        data = decode_llvm_json(payload)
    except LLVMJSONError:
        raise SegmentLinesError("segment line JSON refused") from None
    if type(data) is not list or len(data) > MAX_SEGMENTS:
        raise SegmentLinesError("segment line array exceeds profile")
    previous = (0, 0)
    for segment in data:
        if type(segment) is not list or len(segment) != 6:
            raise SegmentLinesError("segment line tuple differs")
        line, column, count, has_count, entry, gap = segment
        if (type(line) is not int or not 1 <= line <= MAX_COORDINATE or
                type(column) is not int or not 1 <= column <= MAX_COORDINATE or
                type(count) is not int or not 0 <= count < SATURATED_COUNT or
                any(type(flag) is not bool for flag in (has_count, entry, gap))):
            raise SegmentLinesError("segment line fields refused")
        if (line, column) <= previous:
            raise SegmentLinesError("segment line coordinates are unordered")
        previous = (line, column)
    if data and data[-1][0]-data[0][0]+1 > MAX_SPAN:
        raise SegmentLinesError("segment line scan span exceeds bounds")
    # Validation of every later tuple and the inclusive span precedes row
    # allocation. Caller mutations cannot change the retained immutable data.
    segments = tuple(tuple(segment) for segment in data)
    return SegmentLineData(payload, segments, _rows(segments))
