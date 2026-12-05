"""Pure L0 verdict core and closed failure vocabulary (TF01 §3, §5.3).

Two pure functions decide whether a test check passed: ``deep_equal`` and
``error_is``.  They never throw on valid inputs, never print, and never read
configuration, so the same inputs always yield the same verdict across every
language lane.

Truth table for ``error_is(raised, expected_id)``:

=================  ========================
``raised``         Verdict
=================  ========================
``None``           ``Fail("no-error")``
``expected_id``    ``Pass``
any other string   ``Fail("wrong-error")``
=================  ========================
"""

from __future__ import annotations

import json
from dataclasses import dataclass

from coding_adventures_test_bootstrap.tfv import (
    TfvValue,
    encode_tfv_value,
    values_equal,
)

# Closed TF01 §5.3 failure vocabulary across L0, VER05 (PBT), and VER06 (Fuzz).
L0_FAILURE_IDS: frozenset[str] = frozenset(
    {
        "not-deep-equal",
        "no-error",
        "wrong-error",
        "panic",
        "corpus-mismatch",
        "corpus-malformed",
    }
)

REGISTERED_FAILURE_IDS: frozenset[str] = L0_FAILURE_IDS | frozenset(
    {
        "property-counterexample",
        "property-exhausted",
        "property-timeout",
        "property-panic",
        "fuzz-crash",
        "fuzz-timeout",
        "fuzz-oom",
        "fuzz-leak",
        "fuzz-panic",
    }
)


def is_registered_failure_id(candidate: object) -> bool:
    """True iff ``candidate`` is a ``str`` in the closed TF01 §5.3 vocabulary.

    The runner invokes this predicate at the TAP serialization boundary so a
    callback constructing ``HarnessVerdict`` directly cannot emit an
    unregistered failure id.
    """
    return isinstance(candidate, str) and candidate in REGISTERED_FAILURE_IDS


@dataclass(frozen=True)
class HarnessVerdict:
    """Outcome of a single L0 test check or test body."""

    passed: bool
    failure_id: str | None = None
    message: str = ""

    def __post_init__(self) -> None:
        if self.passed:
            if self.failure_id is not None or self.message != "":
                raise ValueError("Passing HarnessVerdict cannot carry failure details")
        elif not isinstance(self.failure_id, str):
            raise ValueError("Failing HarnessVerdict requires a string failure_id")

    @property
    def failed(self) -> bool:
        """True when the verdict is a failure."""
        return not self.passed

    @classmethod
    def pass_(cls) -> HarnessVerdict:
        """Construct a passing verdict."""
        return PASS

    @classmethod
    def fail(cls, failure_id: str, message: str) -> HarnessVerdict:
        """Construct a failing verdict with a failure id and diagnostic detail."""
        return cls(passed=False, failure_id=failure_id, message=message)


PASS = HarnessVerdict(passed=True)


def fail_verdict(failure_id: str, message: str) -> HarnessVerdict:
    """Construct a failing ``HarnessVerdict``."""
    return HarnessVerdict.fail(failure_id, message)


def deep_equal(actual: TfvValue, expected: TfvValue) -> HarnessVerdict:
    """Return ``PASS`` when ``actual`` and ``expected`` are deep-equal (TF01 §3.1).

    On mismatch, returns ``Fail("not-deep-equal")`` with both sides formatted
    in canonical TFV notation: ``expected <expected>, got <actual>``.
    """
    if values_equal(actual, expected):
        return PASS
    return HarnessVerdict.fail(
        "not-deep-equal",
        f"expected {encode_tfv_value(expected)}, got {encode_tfv_value(actual)}",
    )


def error_is(raised: str | None, expected_id: str) -> HarnessVerdict:
    """Check whether the raised error id matches ``expected_id`` (TF01 §3.2).

    ``raised`` is ``None`` when no error was raised, or the exact error id
    string (compared without whitespace trimming or case folding).
    """
    if raised is None:
        return HarnessVerdict.fail(
            "no-error",
            f"expected error {json.dumps(expected_id)}, none raised",
        )
    if raised == expected_id:
        return PASS
    return HarnessVerdict.fail(
        "wrong-error",
        f"expected error {json.dumps(expected_id)}, got {json.dumps(raised)}",
    )
