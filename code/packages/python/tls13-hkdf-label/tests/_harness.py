"""Shared test-bootstrap helpers for tls13-hkdf-label."""

from __future__ import annotations

import inspect
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo[E: BaseException]:
    """Captured exception container matching ``pytest.raises(...)``."""

    def __init__(self) -> None:
        self.value: E | None = None


@contextmanager
def raises[E: BaseException](
    exc_type: type[E],
    match: str | None = None,
) -> Iterator[ExceptionInfo[E]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExceptionInfo[E] = ExceptionInfo()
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


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: Any) -> None:  # noqa: ANN401
    """Register every zero-arg ``test_*`` function and ``register_parametrized``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
            and not inspect.signature(obj).parameters
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))

    reg_param = getattr(mod, "register_parametrized", None)
    if callable(reg_param):
        reg_param(suite)
