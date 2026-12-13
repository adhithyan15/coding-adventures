"""A separate fixed source-data case reuses the original MIR literal witness.

Same exact source/file/span predicate, unchanged old schema and case. The
owning application separately binds its new native mode/runtime context;
matching diagnostics alone never authenticate execution. VER35cp.
"""

from dataclasses import dataclass

from ver35_mir_refusal import MirRefusalError, MirTypeRefusal, require_mir_type_error


class ContextRefusalError(Exception):
    """Fixed refusal without raw diagnostics, source or private paths."""


@dataclass(frozen=True)
class ContextTypeRefusal(MirTypeRefusal):
    def describe(self):
        return super().describe() | {"schema": "ver35-fixed-callee-context-refusal-data-v1", "case": "callee-context-type-error",
                                    "source_predicate": "ver35-fixed-mir-refusal-data-v1"}


def require_context_type_error(payload):
    try:
        value = require_mir_type_error(payload)
    except MirRefusalError:
        raise ContextRefusalError("callee/import fixed source refusal differed") from None
    return ContextTypeRefusal(value.start, value.end, value.stderr_length, value.stderr_sha256)
