"""Shared test-bootstrap registration and assertion helpers for cpu-simulator."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
)


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the enclosed block raises ``exc_type`` (matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        return
    raise AssertionError(f"expected {exc_type} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_class_tests(
    suite: Suite, prefix: str, classes: Iterable[type[Any]]
) -> None:
    """Register all ``test_*`` methods from each class in ``classes``."""
    for test_cls in classes:
        cls_name = test_cls.__name__
        for name in sorted(dir(test_cls)):
            if not name.startswith("test_"):
                continue
            method_obj = getattr(test_cls, name)
            if callable(method_obj):

                def _call(
                    cls: type[Any] = test_cls, method_name: str = name
                ) -> None:
                    getattr(cls(), method_name)()

                suite.add(f"{prefix}/{cls_name}/{name}", wrap_test(_call))
