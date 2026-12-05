"""Shared test-bootstrap helpers for sql-backend."""

from __future__ import annotations

import itertools
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from types import ModuleType
from typing import Any, NoReturn

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExcInfo[E: BaseException]:
    """Captured exception container mirroring ``pytest.ExceptionInfo``."""

    value: E


@contextmanager
def raises[E: BaseException](
    exc_type: type[E] | tuple[type[E], ...],
    match: str | None = None,
) -> Iterator[ExcInfo[E]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExcInfo[E] = ExcInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def fail(message: str = "") -> NoReturn:
    """Abort the current test with an explicit assertion failure."""
    raise AssertionError(message or "test failed")


def parametrize[F: Callable[..., Any]](
    argnames: str | Sequence[str],
    argvalues: Iterable[Any],
) -> Callable[[F], F]:
    """Attach parameter sets to a test function or method."""
    names = (
        tuple(p.strip() for p in argnames.split(",") if p.strip())
        if isinstance(argnames, str)
        else tuple(argnames)
    )
    rows: list[dict[str, Any]] = []
    for item in argvalues:
        if len(names) == 1:
            rows.append({names[0]: item})
        else:
            rows.append(dict(zip(names, item, strict=True)))

    def _decorator(fn: F) -> F:
        specs: list[list[dict[str, Any]]] = getattr(fn, "_parametrize_specs", [])
        specs.insert(0, rows)
        fn._parametrize_specs = specs  # type: ignore[attr-defined]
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


def _register_callable(
    suite: Suite,
    test_id: str,
    member: Callable[..., Any],
    cls: type[Any] | None = None,
    method_name: str = "",
) -> None:
    specs: list[list[dict[str, Any]]] | None = getattr(
        member, "_parametrize_specs", None
    )
    if specs is None:
        if cls is None:
            suite.add(test_id, wrap_test(member))
        else:

            def _call(c: type[Any] = cls, m: str = method_name) -> None:
                getattr(c(), m)()

            suite.add(test_id, wrap_test(_call))
        return

    for idx, combo in enumerate(itertools.product(*specs)):
        merged: dict[str, Any] = {}
        for part in combo:
            merged.update(part)
        if cls is None:

            def _fn_call(
                fn: Callable[..., None] = member, kwargs: dict[str, Any] = merged
            ) -> None:
                fn(**kwargs)

            suite.add(f"{test_id}.{idx}", wrap_test(_fn_call))
        else:

            def _cls_call(
                c: type[Any] = cls,
                m: str = method_name,
                kwargs: dict[str, Any] = merged,
            ) -> None:
                getattr(c(), m)(**kwargs)

            suite.add(f"{test_id}.{idx}", wrap_test(_cls_call))


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in list(mod.__dict__.items()):
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    _register_callable(
                        suite, f"{mod_label}/{obj.__name__}.{name}", member, obj, name
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(suite, f"{mod_label}/{attr_name}", obj)
