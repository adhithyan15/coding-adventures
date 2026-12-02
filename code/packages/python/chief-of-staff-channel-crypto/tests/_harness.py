"""Shared test-bootstrap helpers for chief-of-staff-channel-crypto."""

from __future__ import annotations

import re
from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
)


def sanitize_test_id(raw: str) -> str:
    """Normalize a fixture case name to valid TAP test ID characters."""
    cleaned = re.sub(r"[^A-Za-z0-9._/-]", "_", raw).strip("/")
    return cleaned or "case"


def assert_raises[E: BaseException](
    exc_type: type[E],
    operation: Callable[[], object],
    match: str | None = None,
) -> E:
    """Assert that ``operation()`` raises ``exc_type`` and return the exception."""
    try:
        operation()
    except exc_type as exc:
        if match is not None and match not in str(exc):
            raise AssertionError(
                f"expected {exc_type.__name__} matching {match!r}, got {exc!r}"
            ) from exc
        return exc
    raise AssertionError(f"expected {exc_type.__name__} to be raised, none raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run
