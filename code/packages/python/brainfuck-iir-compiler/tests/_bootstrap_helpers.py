"""Shared test-bootstrap helpers for ``brainfuck-iir-compiler``."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType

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


def register_module(
    suite: Suite, mod: ModuleType, *, exclude: set[str] | None = None
) -> None:
    """Register every top-level ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    skip = exclude or set()
    for name, obj in mod.__dict__.items():
        if (
            name.startswith("test_")
            and name not in skip
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{name}", wrap_test(obj))
