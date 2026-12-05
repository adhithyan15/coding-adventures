"""Shared test-bootstrap helpers for jit-profiling-insights."""

from __future__ import annotations

import inspect
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable


def fixture(fn: Callable[..., Any]) -> Callable[..., Any]:
    """Mark a function or method as a lightweight test fixture."""
    setattr(fn, "_is_bootstrap_fixture", True)
    return fn


def _collect_fixtures(namespace: dict[str, Any], instance: Any = None) -> dict[str, Callable[..., Any]]:
    fixtures: dict[str, Callable[..., Any]] = {}
    for name, obj in namespace.items():
        if getattr(obj, "_is_bootstrap_fixture", False) and callable(obj):
            fixtures[name] = getattr(instance, name) if instance is not None else obj
    return fixtures


def _resolve_fixture(
    name: str,
    fixtures: dict[str, Callable[..., Any]],
    cache: dict[str, Any],
) -> Any:
    if name in cache:
        return cache[name]
    provider = fixtures[name]
    sig = inspect.signature(provider)
    kwargs = {
        param: _resolve_fixture(param, fixtures, cache)
        for param in sig.parameters
    }
    value = provider(**kwargs)
    cache[name] = value
    return value


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: Any, conftest_mod: Any = None) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    shared_fixtures = (
        _collect_fixtures(conftest_mod.__dict__) if conftest_mod is not None else {}
    )
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                    ) -> None:
                        instance = cls()
                        method = getattr(instance, method_name)
                        fixtures = dict(shared_fixtures)
                        fixtures.update(_collect_fixtures(cls.__dict__, instance))
                        cache: dict[str, Any] = {}
                        sig = inspect.signature(method)
                        kwargs = {
                            param: _resolve_fixture(param, fixtures, cache)
                            for param in sig.parameters
                        }
                        method(**kwargs)

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):

            def _call_fn(fn: Callable[..., Any] = obj) -> None:
                cache: dict[str, Any] = {}
                sig = inspect.signature(fn)
                kwargs = {
                    param: _resolve_fixture(param, shared_fixtures, cache)
                    for param in sig.parameters
                }
                fn(**kwargs)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
