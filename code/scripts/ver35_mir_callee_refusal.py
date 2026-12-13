"""A distinct source-data case reuses the fixed MIR literal predicate.

The input source/file/region is identical; the new runtime mode is separately
owned by its application. Neither description authenticates a producer. Keep
the original MIR predicate and its schema/case unchanged. VER35cj.
"""

from dataclasses import dataclass

from ver35_mir_refusal import MirRefusalError, MirTypeRefusal, require_mir_type_error


class CalleeRefusalError(Exception):
    """Fixed refusal without raw source, diagnostic text or input paths."""


@dataclass(frozen=True)
class CalleeTypeRefusal(MirTypeRefusal):
    def describe(self):
        return super().describe() | {"schema": "ver35-fixed-callee-source-refusal-data-v1", "case": "mir-callees-type-error",
                                    "source_predicate": "ver35-fixed-mir-refusal-data-v1"}


def require_callee_type_error(payload):
    try:
        value = require_mir_type_error(payload)
    except MirRefusalError:
        raise CalleeRefusalError("MIR callee structured source refusal differed") from None
    return CalleeTypeRefusal(value.start, value.end, value.stderr_length, value.stderr_sha256)
