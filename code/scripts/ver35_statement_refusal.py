"""New fixed statement case, unchanged original MIR source-error predicate.

Pure source-data correspondence does not authenticate a native invocation.
The owner separately retains its fresh bundled build and runtime. VER35cx.
"""

from dataclasses import dataclass

from ver35_mir_refusal import MirRefusalError, MirTypeRefusal, require_mir_type_error


class StatementRefusalError(Exception):
    """Fixed refusal without diagnostics, source or private paths."""


@dataclass(frozen=True)
class StatementTypeRefusal(MirTypeRefusal):
    def describe(self):
        return super().describe() | {"schema": "ver35-fixed-statement-refusal-data-v1", "case": "statement-categories-type-error",
                                    "source_predicate": "ver35-fixed-mir-refusal-data-v1"}


def require_statement_type_error(payload):
    try:
        value = require_mir_type_error(payload)
    except MirRefusalError:
        raise StatementRefusalError("statement fixed source refusal differed") from None
    return StatementTypeRefusal(value.start, value.end, value.stderr_length, value.stderr_sha256)
