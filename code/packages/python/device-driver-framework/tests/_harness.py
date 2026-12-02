"""Test-bootstrap registration and assertion helpers for device-driver-framework."""

from __future__ import annotations

from collections.abc import Callable, Iterable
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


def register_class_tests(
    suite: Suite, prefix: str, classes: Iterable[type[object]]
) -> None:
    """Register all ``test_*`` methods from each class in ``classes``."""
    for cls in classes:
        cls_name = cls.__name__
        for name in sorted(dir(cls)):
            if not name.startswith("test_"):
                continue

            def _make_fn(
                _cls: type[object] = cls, _name: str = name
            ) -> Callable[[], None]:
                def _call() -> None:
                    getattr(_cls(), _name)()

                return _call

            suite.add(f"{prefix}/{cls_name}/{name}", wrap_test(_make_fn()))
