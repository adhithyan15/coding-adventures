"""Closed SourceMap/extern error witnesses are data, never compiler receipts.

Two fixture families have different source bytes, filenames and literal byte
regions. Bind all three together here without importing a host probe. A later
application must stage these bytes and independently own the actual producer,
runtime and exit/stream context. Fabricated valid JSON can satisfy this parser.
VER35bz deliberately leaves native modes and earlier raw-text controls alone.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from ver35_rust_diagnostics import DiagnosticError, decode_diagnostics

SOURCE_MAP_ROOT = b'mod source_module;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n'
SOURCE_MAP_MODULE = b"pub const VALUE: u32 = 7; // \xce\xbb\r\n"
EXTERN_ROOT = b'#![no_std]\nextern crate std as benign;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n'


class FixtureRefusalError(Exception):
    """Fixed refusal without source text, diagnostic messages or input paths."""


def _context(case):
    # Select before diagnostic decoding. There is no caller-supplied filename,
    # source map or policy that can broaden these two independently fixed cases.
    if type(case) is not str:
        raise FixtureRefusalError("structured fixture context refused")
    if case == "source-map-json-type-error":
        return "/input/source-fixture.rs", SOURCE_MAP_ROOT, (("root", SOURCE_MAP_ROOT), ("module", SOURCE_MAP_MODULE))
    if case == "extern-json-type-error":
        return "/input/extern-fixture.rs", EXTERN_ROOT, (("root", EXTERN_ROOT),)
    raise FixtureRefusalError("structured fixture context refused")


@dataclass(frozen=True)
class SourceIdentity:
    role: str
    length: int
    sha256: str


@dataclass(frozen=True)
class FixtureTypeRefusal:
    case: str
    start: int
    end: int
    sources: tuple[SourceIdentity, ...]
    stderr_length: int
    stderr_sha256: str

    def describe(self):
        # Fresh mutable descriptions cannot mutate retained frozen identities.
        return {"schema": "ver35-fixed-fixture-refusal-data-v1", "scope": "fixed-refusal-data-only",
                "case": self.case, "code": "E0308", "byte_start": self.start, "byte_end": self.end,
                "sources": [{"role": item.role, "length": item.length, "sha256": item.sha256} for item in self.sources],
                "stderr": {"length": self.stderr_length, "sha256": self.stderr_sha256},
                "producer_origin": "not-authenticated", "source_binding": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def require_fixture_type_error(payload, *, case):
    file_name, source, sources = _context(case)
    region = (source.index(b'"'), source.rindex(b'"')+1)
    try:
        records = decode_diagnostics(payload)
    except DiagnosticError:
        raise FixtureRefusalError("structured fixture diagnostic bytes refused") from None
    errors = tuple(row for row in records if row.level == "error")
    roots = tuple(row for row in errors if row.code == "E0308")
    # Warnings and secondary spans may be data. They cannot become witnesses.
    if (len(roots) != 1 or sum(row.abort_summary for row in errors) > 1
            or any(row.code != "E0308" and not row.abort_summary for row in errors)):
        raise FixtureRefusalError("structured fixture primary error identities differ")
    primary = tuple(span for span in roots[0].spans if span.is_primary)
    if len(primary) != 1:
        raise FixtureRefusalError("structured fixture primary span count differs")
    span = primary[0]
    if span.expanded or span.file_name != file_name or not region[0] <= span.start < span.end <= region[1]:
        raise FixtureRefusalError("structured fixture direct source span differs")
    identities = tuple(SourceIdentity(role, len(raw), hashlib.sha256(raw).hexdigest()) for role, raw in sources)
    return FixtureTypeRefusal(case, span.start, span.end, identities, len(payload), hashlib.sha256(payload).hexdigest())
