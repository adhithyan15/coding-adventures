"""Shared test-bootstrap helpers for fp-arithmetic."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Iterator
from contextlib import contextmanager
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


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


def parametrize(
    argnames: str,
    argvalues: Iterable[tuple[Any, ...]],
) -> Callable[[Callable[..., None]], Callable[..., None]]:
    """Attach parameter sets to a test method for ``register_module``."""
    names = [name.strip() for name in argnames.split(",") if name.strip()]
    cases = [tuple(row) for row in argvalues]

    def _decorator(fn: Callable[..., None]) -> Callable[..., None]:
        fn._parametrize = (names, cases)  # type: ignore[attr-defined]
        return fn

    return _decorator


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` class method defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if not (name.startswith("test_") and callable(member)):
                    continue
                param_spec = getattr(member, "_parametrize", None)
                if param_spec is None:

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
                else:
                    names, cases = param_spec
                    for idx, row in enumerate(cases):
                        kwargs = dict(zip(names, row, strict=True))

                        def _pcall(
                            cls: type[Any] = obj,
                            method_name: str = name,
                            kw: dict[str, Any] = kwargs,
                        ) -> None:
                            getattr(cls(), method_name)(**kw)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}/{idx}",
                            wrap_test(_pcall),
                        )
