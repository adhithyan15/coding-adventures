"""Bounded pinned rustc JSON and direct injected-region correspondence (VER35aw).

An error message can quote arbitrary source. Only a top-level error's code and
direct primary span can establish this small data predicate. Even that is not
an authenticated compiler receipt, a capability verdict or release approval.
No host service or implicit provider is acquired here.
"""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass

from ver35_json import JSONError, decode_json

MAX_BYTES, MAX_LINES = 512 * 1024, 128
MAX_SOURCE = 8 * 1024 * 1024 + 4096
MAX_DIAGNOSTICS, MAX_SPANS, MAX_CHILDREN, MAX_CHILD_DEPTH = 256, 512, 128, 8
PROBE_FILE = "/input/codec/src/lib.rs"
FIELDS = frozenset(("message", "code", "level", "spans", "children", "rendered"))
SPAN_FIELDS = frozenset(("file_name", "byte_start", "byte_end", "line_start", "line_end", "column_start",
                         "column_end", "is_primary", "text", "label", "suggested_replacement",
                         "suggestion_applicability", "expansion"))
POLICIES = {"ambient-std": ("E0433", frozenset(("E0433",))),
            "missing-module": ("E0433", frozenset(("E0433",))),
            "unsafe": ("unsafe_code", frozenset(("unsafe_code",))),
            "allow-override": ("E0453", frozenset(("E0453", "unsafe_code")))}


class DiagnosticError(Exception):
    """Fixed refusal without source, messages, producer values or caller paths."""


def _fields(value, fields):
    if type(value) is not dict or set(value) != fields:
        raise DiagnosticError("compiler diagnostic fields are unsupported")


def _uint(value):
    if type(value) is not int or not 0 <= value <= MAX_SOURCE:
        raise DiagnosticError("compiler diagnostic coordinate is unsupported")
    return value


def _text(value, *, nullable=False):
    if nullable and value is None:
        return
    if type(value) is not str:
        raise DiagnosticError("compiler diagnostic text is unsupported")
    try:
        if len(value.encode("utf-8")) > MAX_BYTES:
            raise DiagnosticError("compiler diagnostic text exceeds bound")
    except UnicodeError:
        raise DiagnosticError("compiler diagnostic UTF-8 is unsupported") from None


@dataclass(frozen=True)
class DiagnosticSpan:
    file_name: str
    start: int
    end: int
    is_primary: bool
    expanded: bool


@dataclass(frozen=True)
class Diagnostic:
    code: str | None
    level: str
    spans: tuple[DiagnosticSpan, ...]
    abort_summary: bool


def _span(value, budget, depth=0):
    _fields(value, SPAN_FIELDS)
    budget[1] += 1
    if budget[1] > MAX_SPANS or depth > MAX_CHILD_DEPTH:
        raise DiagnosticError("compiler diagnostic span budget exceeded")
    _text(value["file_name"])
    start, end = _uint(value["byte_start"]), _uint(value["byte_end"])
    if end < start or type(value["is_primary"]) is not bool:
        raise DiagnosticError("compiler diagnostic span is unsupported")
    for key in ("line_start", "line_end", "column_start", "column_end"):
        _uint(value[key])
    if type(value["text"]) is not list or len(value["text"]) > MAX_SPANS:
        raise DiagnosticError("compiler diagnostic snippets exceed bound")
    for row in value["text"]:
        _fields(row, {"text", "highlight_start", "highlight_end"})
        _text(row["text"])
        if _uint(row["highlight_end"]) < _uint(row["highlight_start"]):
            raise DiagnosticError("compiler diagnostic highlight is unsupported")
    for key in ("label", "suggested_replacement", "suggestion_applicability"):
        _text(value[key], nullable=True)
    expansion = value["expansion"]
    if expansion is not None:
        # Validate the bounded pinned shape but never use expansion/call-site
        # spans as evidence for a direct injected source region.
        _fields(expansion, {"span", "macro_decl_name", "def_site_span"})
        _text(expansion["macro_decl_name"])
        _span(expansion["span"], budget, depth + 1)
        _span(expansion["def_site_span"], budget, depth + 1)
    return DiagnosticSpan(value["file_name"], start, end, value["is_primary"], expansion is not None)


def _diagnostic(value, budget, *, top, depth=0):
    _fields(value, FIELDS | {"$message_type"} if top else FIELDS)
    budget[0] += 1
    if budget[0] > MAX_DIAGNOSTICS or depth > MAX_CHILD_DEPTH:
        raise DiagnosticError("compiler diagnostic record budget exceeded")
    if top and value["$message_type"] != "diagnostic":
        raise DiagnosticError("compiler diagnostic message type is unsupported")
    _text(value["message"])
    _text(value["rendered"], nullable=True)
    code = value["code"]
    if code is not None:
        _fields(code, {"code", "explanation"})
        _text(code["explanation"], nullable=True)
        code = code["code"]
        if type(code) is not str or len(code) > 128 or re.fullmatch(r"E[0-9]{4}|[a-z][a-z0-9_]*", code) is None:
            raise DiagnosticError("compiler diagnostic code is unsupported")
    level = value["level"]
    if type(level) is not str or level not in ("error", "warning", "note", "help", "failure-note"):
        raise DiagnosticError("compiler diagnostic level is unsupported")
    if type(value["spans"]) is not list or len(value["spans"]) > MAX_SPANS:
        raise DiagnosticError("compiler diagnostic span array is unsupported")
    spans = tuple(_span(row, budget) for row in value["spans"])
    children = value["children"]
    if type(children) is not list or len(children) > MAX_CHILDREN:
        raise DiagnosticError("compiler diagnostic children exceed bound")
    for child in children:
        _diagnostic(child, budget, top=False, depth=depth + 1)
    summary = code is None and level == "error" and not spans and re.fullmatch(
        r"aborting due to [1-9][0-9]{0,3} previous errors?(?:; [1-9][0-9]{0,3} warnings? emitted)?",
        value["message"],
    ) is not None
    return Diagnostic(code, level, spans, summary)


def decode_diagnostics(payload):
    """Decode exact immutable NDJSON; discard all rendered/prose evidence."""
    if type(payload) is not bytes or not payload or len(payload) > MAX_BYTES:
        raise DiagnosticError("compiler diagnostic bytes exceed bound")
    if not payload.endswith(b"\n") or b"\r" in payload:
        raise DiagnosticError("compiler diagnostic line framing is unsupported")
    lines = payload[:-1].split(b"\n")
    if not 1 <= len(lines) <= MAX_LINES or any(not line for line in lines):
        raise DiagnosticError("compiler diagnostic line count is unsupported")
    budget = [0, 0]
    result = []
    for line in lines:
        try:
            value = decode_json(line, max_bytes=MAX_BYTES, max_depth=16, max_nodes=100000)
        except JSONError:
            raise DiagnosticError("compiler diagnostic JSON is unsupported") from None
        result.append(_diagnostic(value, budget, top=True))
    return tuple(result)


def check_refusal_codes(payload, *, case):
    """Classify four fixed controls using only actual root error identities."""
    if type(case) is not str or case not in POLICIES:
        raise DiagnosticError("compiler refusal case is unsupported")
    required, allowed = POLICIES[case]
    records = decode_diagnostics(payload)
    for row in records:
        if row.level == "error" and row.code not in allowed and not row.abort_summary:
            raise DiagnosticError("compiler refusal contains an unexpected primary error")
    if not any(row.level == "error" and row.code == required for row in records):
        raise DiagnosticError("compiler refusal lacks the required primary error")
    return records


@dataclass(frozen=True)
class ProbeRefusal:
    case: str
    code: str
    start: int
    end: int
    source_length: int
    source_sha256: str
    stderr_length: int
    stderr_sha256: str

    def describe(self):
        return {"schema": "ver35-structured-probe-match-v1", "case": self.case, "code": self.code,
                "byte_start": self.start, "byte_end": self.end,
                "source": {"length": self.source_length, "sha256": self.source_sha256},
                "stderr": {"length": self.stderr_length, "sha256": self.stderr_sha256},
                "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated",
                "eligibility": "not-evaluated"}


def require_probe_refusal(payload, *, case, source, regions):
    """Match a required primary error to caller-assembled original-byte ranges.

    The source and ranges are trusted inputs supplied by the closed probe
    assembler, never ranges selected by the diagnostic itself. UTF-8 boundary
    checks prevent confusing byte offsets with character/normalized positions.
    """
    if type(source) is not bytes or len(source) > MAX_SOURCE:
        raise DiagnosticError("compiler probe source exceeds bound")
    try:
        source.decode("utf-8")
    except UnicodeError:
        raise DiagnosticError("compiler probe source UTF-8 is unsupported") from None
    if type(regions) is not tuple or not 1 <= len(regions) <= 8:
        raise DiagnosticError("compiler probe regions are unsupported")
    previous = 0
    for region in regions:
        if type(region) is not tuple or len(region) != 2:
            raise DiagnosticError("compiler probe region shape is unsupported")
        start, end = _uint(region[0]), _uint(region[1])
        if not previous <= start < end <= len(source):
            raise DiagnosticError("compiler probe region bounds are unsupported")
        previous = end
    records = check_refusal_codes(payload, case=case)
    required = POLICIES[case][0]
    for row in records:
        if row.level != "error" or row.code != required:
            continue
        for span in row.spans:
            if (span.is_primary and not span.expanded and span.file_name == PROBE_FILE
                    and any(start <= span.start < span.end <= end for start, end in regions)
                    and source[span.start] & 0xC0 != 0x80
                    and (span.end == len(source) or source[span.end] & 0xC0 != 0x80)):
                return ProbeRefusal(case, required, span.start, span.end, len(source), hashlib.sha256(source).hexdigest(),
                                    len(payload), hashlib.sha256(payload).hexdigest())
    raise DiagnosticError("compiler refusal lacks a direct primary injected-region match")
