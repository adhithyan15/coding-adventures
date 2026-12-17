"""Shared test-bootstrap helpers for gpu-core."""

from __future__ import annotations

import inspect
import math
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])


def fixture() -> Callable[[_F], _F]:
    """Mark a parameterless factory function as a test fixture."""

    def _decorator(fn: _F) -> _F:
        fn._is_fixture = True  # type: ignore[attr-defined]
        return fn

    return _decorator


class ApproxScalar:
    """Minimal replacement for ``pytest.approx`` on scalars."""

    def __init__(
        self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self._expected = expected
        self._rel = rel
        self._abs_tol = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, int | float):
            return False
        return math.isclose(
            float(other), self._expected, rel_tol=self._rel, abs_tol=self._abs_tol
        )

    def __repr__(self) -> str:
        return f"approx({self._expected!r}, rel={self._rel!r})"


def approx(
    expected: float, rel: float = 1e-6, abs: float = 1e-12
) -> ApproxScalar:
    """Create an approximate float matcher."""
    return ApproxScalar(expected, rel=rel, abs_tol=abs)


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` class method defined in ``mod``."""
    mod_label = mod.__name__
    fixtures: dict[str, Callable[[], Any]] = {
        name: obj
        for name, obj in mod.__dict__.items()
        if callable(obj) and getattr(obj, "_is_fixture", False)
    }
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if not (name.startswith("test_") and callable(member)):
                    continue
                sig = inspect.signature(member)
                param_names = [
                    p
                    for p in sig.parameters
                    if p != "self"
                ]

                def _call(
                    cls: type[Any] = obj,
                    method_name: str = name,
                    pnames: list[str] = param_names,
                    fix: dict[str, Callable[[], Any]] = fixtures,
                ) -> None:
                    kwargs = {p: fix[p]() for p in pnames}
                    getattr(cls(), method_name)(**kwargs)

                suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
