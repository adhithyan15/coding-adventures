"""Shared test helpers and bootstrap registration for BLAS library tests."""

from __future__ import annotations

import re
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


@contextmanager
def raises(
    exc_type: type[BaseException], *, match: str | None = None
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        return
    raise AssertionError(f"expected {exc_type.__name__} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test callable to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_classes(
    suite: Suite,
    prefix: str,
    *classes: type[Any],
    make_args: Callable[[], tuple[Any, ...]] | None = None,
) -> None:
    """Register every ``test_*`` method on ``classes`` into ``suite``."""
    for test_cls in classes:
        for name, member in test_cls.__dict__.items():
            if name.startswith("test_") and callable(member):

                def _call(
                    cls: type[Any] = test_cls,
                    method_name: str = name,
                    args_factory: Callable[[], tuple[Any, ...]] | None = make_args,
                ) -> None:
                    args = args_factory() if args_factory is not None else ()
                    getattr(cls(), method_name)(*args)

                suite.add(f"{prefix}/{test_cls.__name__}.{name}", wrap_test(_call))


def approx_equal(a: float, b: float, tol: float = 1e-5) -> bool:
    """Check if two floats are approximately equal."""
    return abs(a - b) < tol


def approx_list(a: list[float], b: list[float], tol: float = 1e-5) -> bool:
    """Check if two lists of floats are element-wise approximately equal."""
    if len(a) != len(b):
        return False
    return all(abs(x - y) < tol for x, y in zip(a, b, strict=False))
