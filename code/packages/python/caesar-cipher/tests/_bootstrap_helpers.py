"""Shared test-bootstrap helpers for the caesar-cipher test suite."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_test_classes(
    suite: Suite, prefix: str, *classes: type[Any]
) -> None:
    """Register every ``test_*`` method on each test class into ``suite``."""
    for test_cls in classes:
        for name, member in test_cls.__dict__.items():
            if name.startswith("test_") and callable(member):

                def _call(cls: type[Any] = test_cls, method_name: str = name) -> None:
                    getattr(cls(), method_name)()

                suite.add(f"{prefix}/{test_cls.__name__}.{name}", wrap_test(_call))
