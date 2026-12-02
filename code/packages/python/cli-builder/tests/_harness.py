"""Shared test-bootstrap helpers for cli-builder."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from functools import partial
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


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


def _run_method(cls: type[object], method_name: str) -> None:
    getattr(cls(), method_name)()


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, Any]
) -> None:
    """Register all ``test_*`` functions and ``Test*`` methods under ``prefix``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
        elif name.startswith("Test") and isinstance(obj, type):
            for attr in sorted(dir(obj)):
                if attr.startswith("test_") and callable(getattr(obj, attr)):
                    suite.add(
                        f"{prefix}/{name}.{attr}",
                        wrap_test(partial(_run_method, obj, attr)),
                    )
