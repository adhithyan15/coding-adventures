"""Shared test-bootstrap helpers for ml-framework-core."""

from __future__ import annotations

import re
import unittest
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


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
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: Any) -> None:
    """Register ``unittest.TestCase``, ``Test*``, and ``test_*`` entries in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            isinstance(obj, type)
            and issubclass(obj, unittest.TestCase)
            and obj is not unittest.TestCase
            and obj.__module__ == mod.__name__
        ):
            for name in unittest.defaultTestLoader.getTestCaseNames(obj):

                def _call_ut(
                    cls: type[unittest.TestCase] = obj, method_name: str = name
                ) -> None:
                    case = cls(methodName=method_name)
                    result = unittest.TestResult()
                    case.run(result)
                    if result.failures:
                        raise AssertionError(result.failures[0][1])
                    if result.errors:
                        raise RuntimeError(result.errors[0][1])

                suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call_ut))
        elif (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        teardown = getattr(inst, "teardown_method", None)
                        if callable(setup):
                            setup()
                        try:
                            getattr(inst, method_name)()
                        finally:
                            if callable(teardown):
                                teardown()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
