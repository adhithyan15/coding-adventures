"""Shared test-bootstrap helpers for trig."""

from __future__ import annotations

import math
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


class Approx:
    """Minimal tolerance matcher replacing ``pytest.approx`` for scalars."""

    def __init__(
        self, expected: float, *, rel: float = 1e-6, abs: float = 1e-12
    ) -> None:
        self.expected = expected
        self.rel = rel
        self.abs = abs

    def __eq__(self, actual: object) -> bool:
        if not isinstance(actual, (int, float)) or isinstance(actual, bool):
            return False
        tol = max(
            self.abs,
            self.rel * max(math.fabs(float(actual)), math.fabs(float(self.expected))),
        )
        return math.fabs(float(actual) - float(self.expected)) <= tol

    def __repr__(self) -> str:
        return f"approx({self.expected!r}, rel={self.rel!r}, abs={self.abs!r})"


def approx(expected: float, *, rel: float = 1e-6, abs: float = 1e-12) -> Approx:
    """Return a tolerance matcher for floating-point equality assertions."""
    return Approx(expected, rel=rel, abs=abs)


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
) -> Iterator[None]:
    """Assert that the block raises ``exc_type``."""
    try:
        yield
    except exc_type:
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


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
