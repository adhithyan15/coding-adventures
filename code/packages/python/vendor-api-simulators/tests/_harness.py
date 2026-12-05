"""Shared test-bootstrap helpers for vendor-api-simulators."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from inspect import signature
from types import ModuleType
from typing import Any

import conftest
from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _resolve_fixtures(
    params: list[str],
    mod: ModuleType,
) -> dict[str, Any]:
    kwargs: dict[str, Any] = {}
    for param in params:
        if param == "self":
            continue
        mod_provider = getattr(mod, param, None)
        if callable(mod_provider):
            kwargs[param] = mod_provider()
            continue
        conftest_provider = getattr(conftest, param, None)
        if callable(conftest_provider):
            kwargs[param] = conftest_provider()
            continue
        raise KeyError(f"Unknown test fixture: {param}")
    return kwargs


def _wrap(
    fn: Callable[..., None],
    param_names: list[str],
    mod: ModuleType,
) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a test callable (injecting fixture args) to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            kwargs = _resolve_fixtures(param_names, mod)
            fn(**kwargs)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method from ``mod`` into ``suite``."""
    prefix = mod.__name__.split(".")[-1]
    for attr_name, obj in list(vars(mod).items()):
        if attr_name.startswith("Test") and isinstance(obj, type):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    param_names = list(signature(member).parameters)

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kwargs: Any,
                    ) -> None:
                        getattr(cls(), method_name)(**kwargs)

                    suite.add(
                        f"{prefix}.{obj.__name__}.{name}",
                        _wrap(_call, param_names, mod),
                    )
