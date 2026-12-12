"""Shared test-bootstrap helpers for cowsay."""

from __future__ import annotations

import inspect
import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import ExitStack, contextmanager, suppress
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])


class SkipTest(Exception):
    """Signal that a test case is skipped on this platform."""


def fixture(fn: Callable[..., Any] | None = None) -> Any:
    """Minimal replacement for ``@pytest.fixture``."""
    if fn is not None:
        fn._is_fixture = True  # type: ignore[attr-defined]
        return fn

    def _decorator(inner: Callable[..., Any]) -> Callable[..., Any]:
        inner._is_fixture = True  # type: ignore[attr-defined]
        return inner

    return _decorator


def mark_skipif(condition: bool, reason: str = "") -> Callable[[_F], _F]:
    """Minimal replacement for ``@pytest.mark.skipif``."""

    def _decorator(fn: _F) -> _F:
        if condition:
            fn._skip_reason = reason or "skipped"  # type: ignore[attr-defined]
        return fn

    return _decorator


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
) -> Callable[[_F], _F]:
    """Attach parameter sets to a test function for ``register_module``."""

    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",") if n.strip()]
            if isinstance(argnames, str)
            else list(argnames)
        )
        cases: list[tuple[str, dict[str, Any]]] = []
        for idx, raw_vals in enumerate(argvalues):
            vals = (raw_vals,) if len(names) == 1 else tuple(raw_vals)
            raw_id = f"{idx}_{vals[-1]}"
            safe_id = re.sub(r"[^A-Za-z0-9._/-]+", "_", raw_id).strip("_") or str(idx)
            cases.append((safe_id, dict(zip(names, vals, strict=True))))
        fn._parametrize_cases = cases  # type: ignore[attr-defined]
        return fn

    return _decorator


def _enter_fixture(
    stack: ExitStack,
    name: str,
    fix_map: dict[str, Callable[..., Any]],
) -> Any:
    fn = fix_map[name]
    params = list(inspect.signature(fn).parameters)
    kwargs = _resolve_params(stack, params, fix_map, {})
    if inspect.isgeneratorfunction(fn):

        @contextmanager
        def _cm() -> Iterator[Any]:
            gen = fn(**kwargs)
            val = next(gen)
            try:
                yield val
            finally:
                with suppress(StopIteration):
                    next(gen)

        return stack.enter_context(_cm())
    return fn(**kwargs)


def _resolve_params(
    stack: ExitStack,
    param_names: list[str],
    fix_map: dict[str, Callable[..., Any]],
    extra_kwargs: dict[str, Any],
) -> dict[str, Any]:
    kwargs: dict[str, Any] = {}
    for name in param_names:
        if name in extra_kwargs:
            kwargs[name] = extra_kwargs[name]
        elif name == "tmp_path":
            kwargs[name] = Path(
                stack.enter_context(TemporaryDirectory(ignore_cleanup_errors=True))
            )
        elif name in fix_map:
            kwargs[name] = _enter_fixture(stack, name, fix_map)
        else:
            raise RuntimeError(f"Unknown fixture parameter: {name!r}")
    return kwargs


def _wrap(
    fn: Callable[..., None],
    fix_map: dict[str, Callable[..., Any]],
    extra_kwargs: dict[str, Any] | None = None,
) -> Callable[[Ctx], HarnessVerdict]:
    params = list(inspect.signature(fn).parameters)
    bound = dict(extra_kwargs or {})

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                kwargs = _resolve_params(stack, params, fix_map, bound)
                fn(**kwargs)
        except SkipTest:
            return PASS
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register all ``test_*`` functions from ``mod`` into ``suite``."""
    mod_label = mod.__name__
    fix_map = {
        name: obj
        for name, obj in mod.__dict__.items()
        if callable(obj) and getattr(obj, "_is_fixture", False)
    }
    for name, obj in mod.__dict__.items():
        if (
            name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            if getattr(obj, "_skip_reason", None) is not None:
                suite.add(f"{mod_label}/{name}", lambda _ctx: PASS)
                continue
            cases = getattr(obj, "_parametrize_cases", None)
            if cases is not None:
                for case_id, kwargs in cases:
                    suite.add(
                        f"{mod_label}/{name}.{case_id}",
                        _wrap(obj, fix_map, kwargs),
                    )
            else:
                suite.add(f"{mod_label}/{name}", _wrap(obj, fix_map))
