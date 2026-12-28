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


def register_module(suite: Suite, mod: Any) -> list[tuple[str, str]]:
    """Register ``unittest.TestCase``, ``Test*``, and ``test_*`` entries in ``mod``.

    The L0 ``Suite`` has only two verdicts, pass and fail, so a test that is
    marked skipped must never reach it: it would be printed as ``ok``.  Such
    tests are left out and returned as ``(test_id, reason)`` pairs for the
    runner to print and count.
    """
    skipped: list[tuple[str, str]] = []
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            isinstance(obj, type)
            and issubclass(obj, unittest.TestCase)
            and obj is not unittest.TestCase
            and obj.__module__ == mod.__name__
        ):
            for name in unittest.defaultTestLoader.getTestCaseNames(obj):
                test_id = f"{mod_label}/{obj.__name__}.{name}"
                reason = _skip_reason(obj, getattr(obj, name))
                if reason is not None:
                    skipped.append((test_id, reason))
                    continue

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
                    if result.skipped:
                        # ``self.skipTest()`` while running: too late to
                        # leave the plan, and ``ok`` would be a lie.
                        raise AssertionError(
                            "skipped while running (use a skip decorator): "
                            f"{result.skipped[0][1]}"
                        )
                    if result.unexpectedSuccesses:
                        raise AssertionError("expected failure succeeded")

                suite.add(test_id, wrap_test(_call_ut))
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
    return skipped


def _skip_reason(case: type[unittest.TestCase], method: Any) -> str | None:
    """The reason ``unittest``'s skip decorators recorded, or ``None``."""
    for target in (case, method):
        if getattr(target, "__unittest_skip__", False):
            return str(getattr(target, "__unittest_skip_why__", "")) or "no reason"
    return None
