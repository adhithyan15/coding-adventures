"""Shared TAP v14 test helpers for coding-adventures-audio-device-sink."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Wrap a zero-arg assertion test into a TF01 HarnessVerdict callback."""

    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def wrap_ctx_test(fn: Callable[[Ctx], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Wrap a Ctx-accepting assertion test into a TF01 HarnessVerdict callback."""

    def _body(ctx: Ctx) -> HarnessVerdict:
        try:
            fn(ctx)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


@contextmanager
def patch_attr(target: object, name: str, replacement: Any) -> Iterator[None]:
    """Temporarily replace ``getattr(target, name)`` and restore it on exit."""
    original = getattr(target, name)
    setattr(target, name, replacement)
    try:
        yield
    finally:
        setattr(target, name, original)
