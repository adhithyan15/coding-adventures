"""Shared test-bootstrap helpers for percussion-kit."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class Approx:
    """Minimal float tolerance matcher replacing ``pytest.approx``."""

    def __init__(
        self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self._expected = expected
        self._rel = rel
        self._abs = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)) or isinstance(other, bool):
            return False
        tol = max(self._rel * abs(self._expected), self._abs)
        return abs(float(other) - self._expected) <= tol


def approx(
    expected: float, rel: float = 1e-6, abs: float = 1e-12  # noqa: A002
) -> Approx:
    """Return a tolerance matcher for floating-point equality."""
    return Approx(expected, rel=rel, abs_tol=abs)


class ExcInfo[ExcT: BaseException]:
    """Lightweight holder mimicking ``pytest.ExceptionInfo``."""

    value: ExcT


@contextmanager
def raises[ExcT: BaseException](
    exc_type: type[ExcT],
    match: str | None = None,
) -> Iterator[ExcInfo[ExcT]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExcInfo[ExcT] = ExcInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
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


def register_module(suite: Suite, mod: ModuleType) -> None:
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

                    def _call(
                        cls: type[object] = obj, method_name: str = name
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
