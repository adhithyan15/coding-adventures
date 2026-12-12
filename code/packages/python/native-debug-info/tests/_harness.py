"""Shared test-bootstrap helpers for native-debug-info."""

from __future__ import annotations

import inspect
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExceptionInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = ExceptionInfo()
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


def wrap_test(fn: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(
    suite: Suite,
    mod: ModuleType,
    fixtures: dict[str, Callable[[], object]] | None = None,
) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixture_map = fixtures or {}
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if not (name.startswith("test_") and callable(member)):
                    continue
                sig = inspect.signature(member)
                needed = [p for p in sig.parameters if p != "self"]

                def _call(
                    cls: type[object] = obj,
                    method_name: str = name,
                    req: list[str] = needed,
                ) -> None:
                    kwargs = {k: fixture_map[k]() for k in req}
                    getattr(cls(), method_name)(**kwargs)

                suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            sig = inspect.signature(obj)
            needed = list(sig.parameters)

            def _fcall(
                fn: Callable[..., object] = obj,
                req: list[str] = needed,
            ) -> None:
                kwargs = {k: fixture_map[k]() for k in req}
                fn(**kwargs)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_fcall))
