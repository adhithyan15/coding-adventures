"""Shared test-bootstrap helpers for heap-construction-benchmark."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from inspect import signature
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])


class ExcInfo:
    """Minimal exception holder replacing ``pytest.ExceptionInfo``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExcInfo]:
    """Assert that the block raises ``exc_type``."""
    info = ExcInfo()
    try:
        yield info
    except exc_type as exc:
        info.value = exc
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
    """Attach parameter sets to a test function for ``register_module``."""

    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",") if n.strip()]
            if isinstance(argnames, str)
            else list(argnames)
        )
        fn._param_spec = (names, list(argvalues))  # type: ignore[attr-defined]
        return fn

    return _decorator


def _sanitize_id(raw: object) -> str:
    text = re.sub(r"[^A-Za-z0-9._/-]+", "_", str(raw)).strip("_")
    return text or "case"


def _wrap(
    fn: Callable[..., None],
    kwargs: dict[str, Any] | None = None,
) -> Callable[[Ctx], HarnessVerdict]:
    bound = dict(kwargs or {})

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn(**bound)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for name, obj in mod.__dict__.items():
        if (
            name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            spec = getattr(obj, "_param_spec", None)
            if spec is not None:
                names, values = spec
                for idx, raw_vals in enumerate(values):
                    if len(names) == 1:
                        kwargs = {names[0]: raw_vals}
                        suffix = f"{idx}_{_sanitize_id(raw_vals)}"
                    else:
                        vals = tuple(raw_vals)
                        kwargs = dict(zip(names, vals, strict=True))
                        suffix = f"{idx}_{_sanitize_id(vals[-1])}"
                    suite.add(f"{mod_label}/{name}.{suffix}", _wrap(obj, kwargs))
            else:
                if signature(obj).parameters:
                    raise ValueError(f"Unexpected parameters in {name}")
                suite.add(f"{mod_label}/{name}", _wrap(obj))
