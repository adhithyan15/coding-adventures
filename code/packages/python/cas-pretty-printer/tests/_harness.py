"""Shared test-bootstrap registration and assertion helpers for cas-pretty-printer."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from typing import Any

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
)


def assert_raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    fn: Callable[[], Any],
    match: str | None = None,
) -> None:
    """Assert that calling ``fn()`` raises ``exc_type``."""
    expect(fn).to_raise(exc_type, match)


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
