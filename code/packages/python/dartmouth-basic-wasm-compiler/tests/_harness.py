"""Shared test-bootstrap registration helpers."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator, Mapping
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExcInfo:
    """Container for a caught exception, mirroring pytest's ``ExceptionInfo``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    expected: type[BaseException] | tuple[type[BaseException], ...],
    *,
    match: str | None = None,
) -> Iterator[ExcInfo]:
    """Assert that the wrapped block raises an instance of ``expected``."""
    info = ExcInfo()
    try:
        yield info
    except expected as exc:
        if match is not None and re.search(match, str(exc)) is None:
            msg = f"Regex pattern {match!r} did not match {str(exc)!r}"
            raise AssertionError(msg) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {expected!r} to be raised")


def wrap_test(fn: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` test callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail(
                "not-deep-equal", str(exc) or "assertion failed"
            )
        return PASS

    return _run


def _wrap_method(
    cls: type[object], method_name: str
) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        instance = cls()
        setup = getattr(instance, "setup_method", None)
        if callable(setup):
            setup()
        try:
            try:
                getattr(instance, method_name)()
            except AssertionError as exc:
                return HarnessVerdict.fail(
                    "not-deep-equal", str(exc) or "assertion failed"
                )
        finally:
            teardown = getattr(instance, "teardown_method", None)
            if callable(teardown):
                teardown()
        return PASS

    return _run


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, object]
) -> None:
    """Register all ``test_*`` functions and ``Test*`` classes in ``namespace``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
        elif isinstance(obj, type) and name.startswith("Test"):
            for attr, member in list(vars(obj).items()):
                if attr.startswith("test_") and callable(member):
                    suite.add(
                        f"{prefix}/{name}.{attr}",
                        _wrap_method(obj, attr),
                    )
