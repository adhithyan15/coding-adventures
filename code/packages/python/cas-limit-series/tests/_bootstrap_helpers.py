"""Shared test-bootstrap helpers for the cas-limit-series test suite."""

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


def register_module(suite: Suite, prefix: str, module: Any) -> None:
    """Register all top-level ``test_*`` functions and ``Test*`` classes."""
    for name, member in vars(module).items():
        if name.startswith("test_") and callable(member):
            suite.add(f"{prefix}/{name}", wrap_test(member))
        elif (
            isinstance(member, type)
            and name.startswith("Test")
            and member.__module__ == module.__name__
        ):
            for method_name, method in member.__dict__.items():
                if method_name.startswith("test_") and callable(method):

                    def _call(
                        cls: type[Any] = member, mname: str = method_name
                    ) -> None:
                        getattr(cls(), mname)()

                    suite.add(f"{prefix}/{name}.{method_name}", wrap_test(_call))
