"""Shared test-bootstrap helpers for lunar-lander."""

from __future__ import annotations

import re
from contextlib import contextmanager
from typing import TYPE_CHECKING

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator
    from types import ModuleType


class ExcInfo[E: BaseException]:
    """Holder exposing ``.value`` for raised exceptions."""

    value: E


@contextmanager
def raises[E: BaseException](
    exc_type: type[E] | tuple[type[E], ...],
    match: str | None = None,
) -> Iterator[ExcInfo[E]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExcInfo[E] = ExcInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc  # type: ignore[assignment]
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


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every top-level ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
