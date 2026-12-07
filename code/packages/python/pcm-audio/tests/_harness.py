"""Shared test-bootstrap helpers for pcm-audio."""

from __future__ import annotations

import inspect
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_MISSING = object()


class ExcInfo[ExcT: BaseException]:
    """Lightweight holder mimicking ``pytest.ExceptionInfo``."""

    value: ExcT


class MonkeyPatch:
    """Minimal attribute patcher replacing ``pytest.MonkeyPatch``."""

    def __init__(self) -> None:
        self._undo: list[tuple[object, str, object]] = []

    def setattr(self, target: object, name: str, value: object) -> None:
        """Temporarily set ``target.name = value`` until ``undo()``."""
        old = getattr(target, name, _MISSING)
        self._undo.append((target, name, old))
        setattr(target, name, value)

    def undo(self) -> None:
        """Restore all patched attributes in reverse order."""
        for target, name, old in reversed(self._undo):
            if old is _MISSING:
                delattr(target, name)
            else:
                setattr(target, name, old)
        self._undo.clear()


@contextmanager
def raises[ExcT: BaseException](
    exc_type: type[ExcT],
    match: str | None = None,
) -> Iterator[ExcInfo[ExcT]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExcInfo[ExcT] = ExcInfo()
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


def _wrap_with_monkeypatch(
    fn: Callable[[MonkeyPatch], None],
) -> Callable[[Ctx], HarnessVerdict]:
    def _call() -> None:
        mp = MonkeyPatch()
        try:
            fn(mp)
        finally:
            mp.undo()

    return wrap_test(_call)


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    sig = inspect.signature(member)
                    params = [p for p in sig.parameters if p != "self"]
                    if params == ["monkeypatch"]:

                        def _call_mp(
                            cls: type[object] = obj, method_name: str = name
                        ) -> None:
                            mp = MonkeyPatch()
                            try:
                                getattr(cls(), method_name)(mp)
                            finally:
                                mp.undo()

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call_mp)
                        )
                    elif not params:

                        def _call(
                            cls: type[object] = obj, method_name: str = name
                        ) -> None:
                            getattr(cls(), method_name)()

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call)
                        )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            sig = inspect.signature(obj)
            params = list(sig.parameters)
            if params == ["monkeypatch"]:
                suite.add(f"{mod_label}/{attr_name}", _wrap_with_monkeypatch(obj))
            elif not params:
                suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
