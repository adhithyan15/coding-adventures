"""Shared test-bootstrap helpers for the cache test suite."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo[ExcT: BaseException]:
    """Holds the captured exception instance from ``raises``."""

    value: ExcT


@contextmanager
def raises[ExcT: BaseException](
    exc_type: type[ExcT], *, match: str | None = None
) -> Iterator[ExceptionInfo[ExcT]]:
    """Assert that the enclosed block raises ``exc_type`` (matching ``match``)."""
    info: ExceptionInfo[ExcT] = ExceptionInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"expected {exc_type.__name__} to be raised")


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
