"""Shared test-bootstrap helpers for lexer."""

from __future__ import annotations

import inspect
import re
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable, Iterator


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
    """Mark a function or method as a lightweight test fixture."""
    setattr(fn, "_is_bootstrap_fixture", True)
    return fn


def parametrize(
    argnames: str | list[str] | tuple[str, ...],
    argvalues: Iterable[Any],
) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
    """Attach parametrized case data to a test function or method."""
    names = (
        [n.strip() for n in argnames.split(",") if n.strip()]
        if isinstance(argnames, str)
        else list(argnames)
    )
    values = list(argvalues)

    def _decorator(fn: Callable[..., Any]) -> Callable[..., Any]:
        setattr(fn, "_bootstrap_parametrize", (names, values))
        return fn

    return _decorator


def _collect_fixtures(
    namespace: dict[str, Any], instance: Any = None
) -> dict[str, Callable[..., Any]]:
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


def _register_callable(
    suite: Suite,
    test_id: str,
    fn_factory: Callable[[], Callable[..., Any]],
    fixtures_factory: Callable[[], dict[str, Callable[..., Any]]],
    raw_fn: Callable[..., Any],
) -> None:
    param_spec = getattr(raw_fn, "_bootstrap_parametrize", None)
    if param_spec is None:

        def _run_one() -> None:
            target = fn_factory()
            fixtures = fixtures_factory()
            cache: dict[str, Any] = {}
            sig = inspect.signature(target)
            kwargs = {
                p: _resolve_fixture(p, fixtures, cache) for p in sig.parameters
            }
            target(**kwargs)

        suite.add(test_id, wrap_test(_run_one))
        return

    names, values = param_spec
    for idx, val in enumerate(values):
        case_vals = val if (len(names) > 1 and isinstance(val, tuple)) else (val,)
        bound_args = dict(zip(names, case_vals, strict=True))

        def _run_case(extra: dict[str, Any] = bound_args) -> None:
            target = fn_factory()
            fixtures = fixtures_factory()
            cache: dict[str, Any] = {}
            sig = inspect.signature(target)
            kwargs = dict(extra)
            for p in sig.parameters:
                if p not in kwargs:
                    kwargs[p] = _resolve_fixture(p, fixtures, cache)
            target(**kwargs)

        suite.add(f"{test_id}/{idx}", wrap_test(_run_case))


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    module_fixtures = _collect_fixtures(mod.__dict__)
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _make_method_runner(
                        cls: type[Any] = obj, method_name: str = name
                    ) -> tuple[
                        Callable[[], Callable[..., Any]],
                        Callable[[], dict[str, Callable[..., Any]]],
                    ]:
                        state: dict[str, Any] = {}

                        def _fn() -> Callable[..., Any]:
                            if "inst" not in state:
                                state["inst"] = cls()
                            return getattr(state["inst"], method_name)

                        def _fx() -> dict[str, Callable[..., Any]]:
                            if "inst" not in state:
                                state["inst"] = cls()
                            merged = dict(module_fixtures)
                            merged.update(_collect_fixtures(cls.__dict__, state["inst"]))
                            return merged

                        return _fn, _fx

                    fn_factory, fx_factory = _make_method_runner()
                    _register_callable(
                        suite,
                        f"{mod_label}/{obj.__name__}.{name}",
                        fn_factory,
                        fx_factory,
                        member,
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(
                suite,
                f"{mod_label}/{attr_name}",
                lambda fn=obj: fn,
                lambda: module_fixtures,
                obj,
            )
