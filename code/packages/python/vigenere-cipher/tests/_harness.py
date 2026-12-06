"""Shared test-bootstrap helpers for vigenere-cipher."""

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
    """Assert that the block raises ``exc_type`` (optionally matching ``match``)."""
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
    """Attach parameter sets to a test function or method for ``register_module``."""

    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",")]
            if isinstance(argnames, str)
            else list(argnames)
        )
        fn._param_spec = (names, list(argvalues))  # type: ignore[attr-defined]
        return fn

    return _decorator


def _sanitize_id(raw: object) -> str:
    text = re.sub(r"[^A-Za-z0-9._/-]+", "_", str(raw)).strip("_")
    return text or "case"


def _wrap_call(fn: Callable[..., None], kwargs: dict[str, Any]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn(**kwargs)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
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
                spec = getattr(member, "_param_spec", None)
                if spec is not None:
                    names, values = spec
                    for idx, raw_vals in enumerate(values):
                        if len(names) == 1:
                            kwargs = {names[0]: raw_vals}
                            suffix = _sanitize_id(raw_vals)
                        else:
                            kwargs = dict(zip(names, raw_vals, strict=True))
                            suffix = f"{idx}_{_sanitize_id(raw_vals[-1])}"

                        def _run_param(
                            cls: type[Any] = obj,
                            method_name: str = name,
                            bound: dict[str, Any] = kwargs,
                        ) -> None:
                            getattr(cls(), method_name)(**bound)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}.{suffix}",
                            _wrap_call(_run_param, {}),
                        )
                else:
                    params = [
                        p
                        for p in signature(member).parameters.values()
                        if p.name != "self"
                    ]
                    if params:
                        raise ValueError(f"Unexpected method params: {params}")

                    def _run_plain(
                        cls: type[Any] = obj,
                        method_name: str = name,
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        _wrap_call(_run_plain, {}),
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            spec = getattr(obj, "_param_spec", None)
            if spec is not None:
                names, values = spec
                for idx, raw_vals in enumerate(values):
                    if len(names) == 1:
                        kwargs = {names[0]: raw_vals}
                        suffix = _sanitize_id(raw_vals)
                    else:
                        kwargs = dict(zip(names, raw_vals, strict=True))
                        suffix = f"{idx}_{_sanitize_id(raw_vals[-1])}"
                    suite.add(
                        f"{mod_label}/{attr_name}.{suffix}",
                        _wrap_call(obj, kwargs),
                    )
            else:
                suite.add(f"{mod_label}/{attr_name}", _wrap_call(obj, {}))
