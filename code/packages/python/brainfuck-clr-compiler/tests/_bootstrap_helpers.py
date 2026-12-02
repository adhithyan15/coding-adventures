"""Shared test-bootstrap helpers for ``brainfuck-clr-compiler``."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType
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


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every top-level ``test_*`` and ``Test*`` method in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if getattr(obj, "__module__", None) != mod.__name__:
            continue
        if attr_name.startswith("test_") and callable(obj):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
        elif attr_name.startswith("Test") and isinstance(obj, type):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(
                        cls: type[Any] = obj, method_name: str = name
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
