"""Shared zero-regex test-bootstrap helpers for audio-spectral-editor."""

from __future__ import annotations

from collections.abc import Callable, Iterator, Mapping
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExcInfo:
    """Container for a caught exception."""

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
        if match is not None and match not in str(exc):
            msg = f"Substring {match!r} not found in {str(exc)!r}"
            raise AssertionError(msg) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {expected!r} to be raised")


def wrap_test(fn: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail(
                "not-deep-equal", str(exc) or "assertion failed"
            )
        return PASS

    return _run


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, object]
) -> None:
    """Register all ``test_*`` functions in ``namespace``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
