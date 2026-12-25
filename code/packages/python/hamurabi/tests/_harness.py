"""Shared test-bootstrap helpers for hamurabi."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict


class ExceptionInfo[_E: BaseException]:
    """Minimal replacement for ``pytest.ExceptionInfo``."""

    def __init__(self) -> None:
        self._value: _E | None = None

    @property
    def value(self) -> _E:
        assert self._value is not None, "ExceptionInfo has no captured exception"
        return self._value


@contextmanager
def raises[_E: BaseException](
    exc_type: type[_E],
    match: str | None = None,
) -> Iterator[ExceptionInfo[_E]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExceptionInfo[_E] = ExceptionInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info._value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def sanitize_test_id(raw: str) -> str:
    """Normalize an arbitrary string into a valid TF01 ASCII test ID."""
    cleaned = re.sub(r"[^A-Za-z0-9._/-]", "_", raw)
    return cleaned or "case"
