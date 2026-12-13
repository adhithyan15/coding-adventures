"""Fixed MIR error identity and direct byte-region data, never a receipt.

The application must stage these exact bytes and independently own native
source/ELF/tool/runtime/exit/output context. JSON can report this witness
without executing a compiler; prose and child diagnostics cannot supply it.
No host compiler module or backend is imported here. VER35bv.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from ver35_rust_diagnostics import DiagnosticError, decode_diagnostics

SOURCE = b'pub fn mismatch() -> u32 { "deliberate type mismatch" }\n'
FILE = "/input/mir-fixture.rs"
REGION = (SOURCE.index(b'"'), SOURCE.rindex(b'"')+1)


class MirRefusalError(Exception):
    """Fixed refusal without compiler/source/message text or input paths."""


@dataclass(frozen=True)
class MirTypeRefusal:
    start: int
    end: int
    stderr_length: int
    stderr_sha256: str

    def describe(self):
        return {"schema": "ver35-fixed-mir-refusal-data-v1", "scope": "fixed-refusal-data-only",
                "case": "typed-mir-json-type-error", "code": "E0308", "byte_start": self.start, "byte_end": self.end,
                "source": {"length": len(SOURCE), "sha256": hashlib.sha256(SOURCE).hexdigest()},
                "stderr": {"length": self.stderr_length, "sha256": self.stderr_sha256},
                "producer_origin": "not-authenticated", "source_binding": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def require_mir_type_error(payload):
    try:
        records = decode_diagnostics(payload)
    except DiagnosticError:
        raise MirRefusalError("structured MIR diagnostic bytes refused") from None
    errors = tuple(row for row in records if row.level == "error")
    roots = tuple(row for row in errors if row.code == "E0308")
    if (len(roots) != 1 or sum(row.abort_summary for row in errors) > 1
            or any(row.code != "E0308" and not row.abort_summary for row in errors)):
        raise MirRefusalError("structured MIR primary error identities differ")
    primary = tuple(span for span in roots[0].spans if span.is_primary)
    if len(primary) != 1:
        raise MirRefusalError("structured MIR primary span count differs")
    span = primary[0]
    if span.expanded or span.file_name != FILE or not REGION[0] <= span.start < span.end <= REGION[1]:
        raise MirRefusalError("structured MIR direct fixture span differs")
    return MirTypeRefusal(span.start, span.end, len(payload), hashlib.sha256(payload).hexdigest())
