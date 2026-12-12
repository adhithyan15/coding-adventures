"""Shared test-bootstrap helpers for hardware-vm."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])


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
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
) -> Callable[[_F], _F]:
    """Attach parameter cases for ``register_module`` expansion."""
    names = (
        [argnames]
        if isinstance(argnames, str) and "," not in argnames
        else (
            [n.strip() for n in argnames.split(",")]
            if isinstance(argnames, str)
            else list(argnames)
        )
    )

    def _decorator(fn: _F) -> _F:
        fn._param_cases = (names, list(argvalues))  # type: ignore[attr-defined]
        return fn

    return _decorator


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: Any) -> None:
    """Register top-level ``test_*`` functions defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if not (
            attr_name.startswith("test_")
            and callable(obj)
            and obj.__module__ == mod.__name__
        ):
            continue
        param_spec: tuple[list[str], list[Any]] | None = getattr(
            obj, "_param_cases", None
        )
        if param_spec is None:
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
            continue
        names, values = param_spec
        for idx, val in enumerate(values):
            row = val if len(names) > 1 else (val,)
            extra = dict(zip(names, row, strict=True))

            def _call_param(fn: Callable[..., Any] = obj, kw: dict[str, Any] = extra) -> None:
                fn(**kw)

            suite.add(f"{mod_label}/{attr_name}.{idx}", wrap_test(_call_param))
