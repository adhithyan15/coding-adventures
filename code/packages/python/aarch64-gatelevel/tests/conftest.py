"""Shared test helpers for the AArch64 gate-level test suite."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Wrap a zero-arg assertion test into a TF01 HarnessVerdict callback."""

    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def register_module_tests(
    suite: Suite, prefix: str, namespace: dict[str, Any]
) -> None:
    """Register all zero-argument ``test_*`` functions from ``namespace``."""
    for name, obj in namespace.items():
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
