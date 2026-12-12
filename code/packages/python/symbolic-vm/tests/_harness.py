"""Shared test-bootstrap helpers for ``symbolic-vm``."""

from __future__ import annotations

import importlib
import inspect
import math
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class SkipTest(Exception):
    """Raised when an optional downstream module is unavailable."""


class ExceptionInfo:
    """Container holding the exception caught by ``raises``."""

    def __init__(self) -> None:
        self.value: Any = None


@contextmanager
def raises(
    expected: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExceptionInfo]:
    """Assert that the wrapped block raises ``expected``."""
    info = ExceptionInfo()
    try:
        yield info
    except expected as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {expected} to be raised")


class _Approx:
    """Approximate floating-point equality matching ``pytest.approx`` defaults."""

    def __init__(
        self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self.expected = float(expected)
        self.rel = rel
        self.abs_tol = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)):
            return False
        val = float(other)
        if math.isnan(self.expected) and math.isnan(val):
            return True
        tol = max(self.rel * max(abs(self.expected), abs(val)), self.abs_tol)
        return abs(val - self.expected) <= tol

    def __repr__(self) -> str:
        return f"approx({self.expected!r}, rel={self.rel!r}, abs={self.abs_tol!r})"


def approx(expected: float, rel: float = 1e-6, abs: float = 1e-12) -> _Approx:
    """Return an approximate numeric comparator."""
    return _Approx(expected, rel=rel, abs_tol=abs)


def fail(msg: str = "") -> None:
    """Fail the current test with ``msg``."""
    raise AssertionError(msg or "test failed")


def importorskip(modname: str, reason: str = "") -> Any:
    """Import ``modname`` or skip the test when unavailable."""
    try:
        return importlib.import_module(modname)
    except ImportError as exc:
        raise SkipTest(reason or f"{modname} not available") from exc


def fixture(fn: Callable[..., Any] | None = None) -> Any:
    """Mark a fixture factory function (no-op decorator)."""
    if fn is not None:
        return fn
    return lambda inner: inner


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except SkipTest:
            return PASS
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in list(mod.__dict__.items()):
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    params = [
                        p for p in inspect.signature(member).parameters if p != "self"
                    ]

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        p_names: list[str] = params,
                        module: Any = mod,
                    ) -> None:
                        inst = cls()
                        args = []
                        for pname in p_names:
                            factory = getattr(inst, pname, None) or getattr(
                                module, pname
                            )
                            args.append(factory())
                        getattr(inst, method_name)(*args)

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            params = list(inspect.signature(obj).parameters)

            def _call_fn(
                fn: Callable[..., Any] = obj,
                p_names: list[str] = params,
                module: Any = mod,
            ) -> None:
                args = [getattr(module, pname)() for pname in p_names]
                fn(*args)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
