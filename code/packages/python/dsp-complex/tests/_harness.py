"""Shared test-bootstrap registration and assertion helpers for dsp-complex."""

from __future__ import annotations

import re
from collections.abc import Callable, Mapping
from typing import Any

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
)


def assert_raises[E: BaseException](
    exc_type: type[E],
    fn: Callable[[], Any],
    match: str | None = None,
) -> E:
    """Assert that calling ``fn()`` raises ``exc_type`` and return the exception."""
    try:
        fn()
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {exc!r} did not match regex {match!r}"
            ) from exc
        return exc
    raise AssertionError(f"expected {exc_type.__name__} to be raised, none raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` test callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, Any]
) -> None:
    """Register all ``test_*`` functions from ``namespace`` under ``prefix``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
