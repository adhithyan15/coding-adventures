"""Instrumented native output plus opaque profile bytes, never a receipt.

The application still owns fixed-case classification, exact execution/tool/
source binding and isolated native profile processing. This receiver only
preserves bounded immutable transport data without host services. VER35bn.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import re
from dataclasses import dataclass

MAGIC = b"ver35-instrumented-native-frame-v1"
MAX_FRAME, MAX_ORDINARY, MAX_PROFILE = 2*1024*1024, 512*1024, 512*1024


class CoverageFrameError(Exception):
    """Fixed refusal without binary input, producer values or local paths."""


def _decode(field, limit):
    if len(field) > 4*((limit+2)//3):
        raise CoverageFrameError("instrumented frame encoded stream exceeds limit")
    try:
        value = base64.b64decode(field, validate=True)
    except (ValueError, binascii.Error):
        raise CoverageFrameError("instrumented frame encoding is unsupported") from None
    if len(value) > limit or base64.b64encode(value) != field:
        raise CoverageFrameError("instrumented frame stream is noncanonical or excessive")
    return value


@dataclass(frozen=True)
class CoverageFrame:
    status: int
    stdout: bytes
    stderr: bytes
    artifact: bytes
    profile: bytes

    def ordinary(self):
        return self.status, self.stdout, self.stderr, self.artifact

    def describe(self):
        return {"schema": "ver35-instrumented-frame-diagnostic-v1", "status": self.status,
                "streams": {name: {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
                            for name, raw in zip(("stdout", "stderr", "artifact", "profile"),
                                                 (self.stdout, self.stderr, self.artifact, self.profile), strict=True)},
                "transport": "data-only", "profile_format": "not-validated", "producer_origin": "not-authenticated",
                "source_binding": "not-established", "tool_binding": "not-established", "image_binding": "not-established",
                "instrumented_artifact_binding": "not-established", "coverage_completeness": "not-established",
                "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_coverage_frame(payload):
    if type(payload) is not bytes or len(payload) > MAX_FRAME:
        raise CoverageFrameError("instrumented frame bytes exceed transport limit")
    fields = payload.split(b"\n")
    if (len(fields) != 7 or fields[0] != MAGIC or fields[-1]
            or re.fullmatch(rb"0|[1-9][0-9]{0,2}", fields[1]) is None or int(fields[1]) > 255):
        raise CoverageFrameError("instrumented frame framing or status is unsupported")
    ordinary, remaining = [], MAX_ORDINARY
    for field in fields[2:5]:
        raw = _decode(field, remaining)
        remaining -= len(raw)
        ordinary.append(raw)
    profile = _decode(fields[5], MAX_PROFILE)
    if not profile:
        raise CoverageFrameError("instrumented frame profile is missing")
    return CoverageFrame(int(fields[1]), *ordinary, profile)
