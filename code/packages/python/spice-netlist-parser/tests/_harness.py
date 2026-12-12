"""Shared test-bootstrap helpers for spice-netlist-parser."""

from __future__ import annotations

import builtins
import itertools
import math
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class Approx:
    """Minimal tolerance matcher replacing ``pytest.approx``."""

    def __init__(
        self,
        expected: float | complex | Sequence[float | complex],
        rel: float = 1e-6,
        abs_tol: float = 1e-12,
    ) -> None:
        self._expected = expected
        self._rel = rel
        self._abs = abs_tol

    def _matches_scalar(self, actual: object, target: float | complex) -> bool:
        if not isinstance(actual, (int, float, complex)) or isinstance(actual, bool):
            return False
        if isinstance(actual, complex) or isinstance(target, complex):
            tol = max(self._rel * builtins.abs(target), self._abs)
            return builtins.abs(complex(actual) - complex(target)) <= tol
        tol = max(self._rel * math.fabs(float(target)), self._abs)
        return math.fabs(float(actual) - float(target)) <= tol

    def __eq__(self, other: object) -> bool:
        if isinstance(self._expected, (tuple, list)):
            if not isinstance(other, (tuple, list)) or len(other) != len(
                self._expected
            ):
                return False
            return all(
                self._matches_scalar(a, b)
                for a, b in zip(other, self._expected, strict=True)
            )
        return self._matches_scalar(other, self._expected)


def approx(
    expected: float | complex | Sequence[float | complex],
    rel: float = 1e-6,
    abs: float = 1e-12,  # noqa: A002 — matches pytest.approx keyword
) -> Approx:
    """Return a tolerance matcher for scalar or sequence equality."""
    return Approx(expected, rel=rel, abs_tol=abs)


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
