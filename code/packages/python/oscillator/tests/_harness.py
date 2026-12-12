"""Shared test-bootstrap helpers for oscillator."""

from __future__ import annotations

import inspect
import math
import re
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator, Sequence


class ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExceptionInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = ExceptionInfo()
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


def approx_equal(
    actual: float,
    expected: float,
    *,
    abs_tol: float | None = None,
    rel_tol: float | None = None,
) -> bool:
    """Compare two floats using ``pytest.approx`` default or explicit tolerances."""
    rel = 0.0 if (abs_tol is not None and rel_tol is None) else (
        1e-6 if rel_tol is None else rel_tol
    )
    abs_t = 1e-12 if abs_tol is None else abs_tol
    return math.isclose(actual, expected, rel_tol=rel, abs_tol=abs_t)


def approx_seq(
    actual: Sequence[float],
    expected: Sequence[float],
    *,
    abs_tol: float | None = None,
    rel_tol: float | None = None,
) -> bool:
    """Element-wise approximate sequence comparison."""
    if len(actual) != len(expected):
        return False
    return all(
        approx_equal(a, e, abs_tol=abs_tol, rel_tol=rel_tol)
        for a, e in zip(actual, expected, strict=True)
    )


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
    """Register every zero-arg ``Test*`` method, ``test_*`` fn, and parametrized."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if (
                    name.startswith("test_")
                    and callable(member)
                    and len(inspect.signature(member).parameters) == 1
                ):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
            and not inspect.signature(obj).parameters
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))

    reg_param = getattr(mod, "register_parametrized", None)
    if callable(reg_param):
        reg_param(suite)
