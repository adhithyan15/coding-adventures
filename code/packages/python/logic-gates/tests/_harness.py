"""Shared test-bootstrap helpers for logic-gates."""

from __future__ import annotations

import inspect
import itertools
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from dataclasses import dataclass
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_FnT = TypeVar("_FnT", bound=Callable[..., None])
_MISSING = object()


@dataclass
class ExcInfo:
    """Captured exception container returned by ``raises``."""

    value: Any = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExcInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = ExcInfo()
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


class MonkeyPatch:
    """Minimal replacement for ``pytest.MonkeyPatch``."""

    def __init__(self) -> None:
        self._undo: list[tuple[object, str, object]] = []

    def setattr(self, target: object, name: str, value: object) -> None:
        """Temporarily set ``target.name = value`` and restore on ``undo()``."""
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


def _parse_argnames(argnames: str | Sequence[str]) -> tuple[str, ...]:
    if isinstance(argnames, str):
        return tuple(part.strip() for part in argnames.split(",") if part.strip())
    return tuple(argnames)


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Iterable[Any],
) -> Callable[[_FnT], _FnT]:
    """Attach parameter specs for expansion by ``register_module``."""
    names = _parse_argnames(argnames)
    values = list(argvalues)

    def _decorator(fn: _FnT) -> _FnT:
        specs: list[tuple[tuple[str, ...], list[Any]]] = getattr(
            fn, "_param_specs", []
        )
        specs.append((names, values))
        fn._param_specs = specs  # type: ignore[attr-defined]
        return fn

    return _decorator


def _expand_param_kwargs(fn: Callable[..., Any]) -> list[dict[str, Any]]:
    specs: list[tuple[tuple[str, ...], list[Any]]] = getattr(
        fn, "_param_specs", []
    )
    if not specs:
        return [{}]
    # Decorators execute bottom-up, so reverse to keep top-down order.
    ordered = list(reversed(specs))
    expanded: list[dict[str, Any]] = []
    for combo in itertools.product(*(vals for _names, vals in ordered)):
        kwargs: dict[str, Any] = {}
        for (names, _vals), item in zip(ordered, combo, strict=True):
            if len(names) == 1:
                kwargs[names[0]] = item
            else:
                for k, v in zip(names, item, strict=True):
                    kwargs[k] = v
        expanded.append(kwargs)
    return expanded


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test callback to a ``Suite`` test callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_callable(
    suite: Suite,
    test_id: str,
    raw_fn: Callable[..., Any],
    call_target: Callable[..., Any],
) -> None:
    needs_monkeypatch = "monkeypatch" in inspect.signature(raw_fn).parameters
    param_sets = _expand_param_kwargs(raw_fn)
    is_param = len(param_sets) > 1 or hasattr(raw_fn, "_param_specs")
    for idx, kwargs in enumerate(param_sets):
        entry_id = f"{test_id}-{idx}" if is_param else test_id

        def _make_call(
            _target: Callable[..., Any] = call_target,
            _kwargs: dict[str, Any] = kwargs,
            _needs_mp: bool = needs_monkeypatch,
        ) -> Callable[[], None]:
            def _call() -> None:
                if _needs_mp:
                    mp = MonkeyPatch()
                    try:
                        _target(monkeypatch=mp, **_kwargs)
                    finally:
                        mp.undo()
                else:
                    _target(**_kwargs)

            return _call

        suite.add(entry_id, wrap_test(_make_call()))


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register all top-level ``test_*`` functions and ``Test*`` methods."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(suite, f"{mod_label}/{attr_name}", obj, obj)
        elif (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _bound(
                        cls: type[Any] = obj, method_name: str = name
                    ) -> Callable[..., None]:
                        def _invoke(**kwargs: object) -> None:
                            getattr(cls(), method_name)(**kwargs)

                        return _invoke

                    _register_callable(
                        suite,
                        f"{mod_label}/{obj.__name__}.{name}",
                        member,
                        _bound(),
                    )
