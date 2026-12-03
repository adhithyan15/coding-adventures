"""Shared test-bootstrap helpers for state-machine."""

from __future__ import annotations

import inspect
import re
from contextlib import contextmanager
from types import ModuleType
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def fixture(fn: Callable[..., Any]) -> Callable[..., Any]:
    """Mark a module-level factory function as a per-test fixture."""
    fn._is_fixture = True  # type: ignore[attr-defined]
    return fn


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _resolve_params(
    fn: Callable[..., Any],
    fixtures: dict[str, Callable[[], Any]],
    skip_first: bool,
) -> list[str]:
    params = list(inspect.signature(fn).parameters.keys())
    if skip_first and params:
        params = params[1:]
    for name in params:
        if name not in fixtures:
            raise KeyError(f"Unknown fixture {name!r} for {fn.__qualname__}")
    return params


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixtures: dict[str, Callable[[], Any]] = {
        k: v
        for k, v in mod.__dict__.items()
        if callable(v) and getattr(v, "_is_fixture", False)
    }
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    param_names = _resolve_params(member, fixtures, skip_first=True)

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        pnames: list[str] = param_names,
                    ) -> None:
                        kwargs = {p: fixtures[p]() for p in pnames}
                        getattr(cls(), method_name)(**kwargs)

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            param_names = _resolve_params(obj, fixtures, skip_first=False)

            def _call_fn(
                func: Callable[..., Any] = obj,
                pnames: list[str] = param_names,
            ) -> None:
                kwargs = {p: fixtures[p]() for p in pnames}
                func(**kwargs)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
