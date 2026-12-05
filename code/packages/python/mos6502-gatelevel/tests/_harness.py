"""Shared test-bootstrap helpers for mos6502-gatelevel."""

from __future__ import annotations

import inspect
import re
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


def fixture(fn: Callable[..., Any] | None = None) -> Any:
    """Minimal replacement for ``@pytest.fixture()``."""
    if fn is not None:
        fn._is_fixture = True  # type: ignore[attr-defined]
        return fn

    def _decorator(inner: Callable[..., Any]) -> Callable[..., Any]:
        inner._is_fixture = True  # type: ignore[attr-defined]
        return inner

    return _decorator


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


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _collect_fixtures(mod: Any) -> dict[str, Callable[[], Any]]:
    fixtures: dict[str, Callable[[], Any]] = {}
    for name, obj in mod.__dict__.items():
        if callable(obj) and getattr(obj, "_is_fixture", False):
            fixtures[name] = obj
    return fixtures


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixtures = _collect_fixtures(mod)
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    params = [
                        p
                        for p in inspect.signature(member).parameters
                        if p != "self"
                    ]

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        param_names: list[str] = params,
                        fix_map: dict[str, Callable[[], Any]] = fixtures,
                    ) -> None:
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        teardown = getattr(inst, "teardown_method", None)
                        if callable(setup):
                            setup()
                        kwargs = {p: fix_map[p]() for p in param_names}
                        try:
                            getattr(inst, method_name)(**kwargs)
                        finally:
                            if callable(teardown):
                                teardown()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            params = list(inspect.signature(obj).parameters)

            def _call_fn(
                fn: Callable[..., Any] = obj,
                param_names: list[str] = params,
                fix_map: dict[str, Callable[[], Any]] = fixtures,
            ) -> None:
                kwargs = {p: fix_map[p]() for p in param_names}
                fn(**kwargs)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
