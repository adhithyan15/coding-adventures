"""Shared test-bootstrap helpers for note-frequency."""

from __future__ import annotations

import itertools
import math
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from typing import Any, Optional, Union

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: Any = None


@contextmanager
def raises(
    exc_type: Union[type[BaseException], tuple[type[BaseException], ...]],
    match: Optional[str] = None,
) -> Iterator[ExceptionInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = ExceptionInfo()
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


class approx:  # noqa: N801
    """Minimal float tolerance comparator matching ``pytest.approx``."""

    def __init__(self, expected: float, *, rel: float = 1e-6, abs: float = 1e-12) -> None:  # noqa: A002
        self.expected = expected
        self.rel = rel
        self.abs = abs

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)):
            return NotImplemented
        return math.isclose(float(other), self.expected, rel_tol=self.rel, abs_tol=self.abs)

    def __repr__(self) -> str:
        return f"approx({self.expected!r}, rel={self.rel!r}, abs={self.abs!r})"


def parametrize(
    argnames: Union[str, Sequence[str]],
    argvalues: Iterable[Any],
    ids: Optional[Sequence[str]] = None,
) -> Callable[[Any], Any]:
    """Attach parameter sets to a test function or method for ``register_module``."""
    names = (
        tuple(a.strip() for a in argnames.split(",") if a.strip())
        if isinstance(argnames, str)
        else tuple(argnames)
    )
    values = list(argvalues)

    def _decorator(fn: Any) -> Any:
        specs: list[tuple[tuple[str, ...], list[Any], Optional[Sequence[str]]]] = list(
            getattr(fn, "_parametrize_specs", [])
        )
        specs.insert(0, (names, values, ids))
        fn._parametrize_specs = specs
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


def _register_callable(suite: Suite, base_id: str, fn: Any) -> None:
    specs = getattr(fn, "_parametrize_specs", None)
    if not specs:
        suite.add(base_id, wrap_test(fn))
        return
    option_lists: list[list[tuple[str, dict[str, Any]]]] = []
    for names, values, ids in specs:
        entries: list[tuple[str, dict[str, Any]]] = []
        for idx, val in enumerate(values):
            kwargs = (
                {names[0]: val}
                if len(names) == 1
                else dict(zip(names, val, strict=True))
            )
            raw_label = ids[idx] if ids is not None else str(idx)
            label = re.sub(r"[^A-Za-z0-9._-]", "_", raw_label)
            entries.append((label, kwargs))
        option_lists.append(entries)
    for combo in itertools.product(*option_lists):
        merged: dict[str, Any] = {}
        labels: list[str] = []
        for label, kw in combo:
            labels.append(label)
            merged.update(kw)

        def _bound(f: Any = fn, kw: dict[str, Any] = merged) -> None:
            f(**kw)

        suite.add(f"{base_id}/{'-'.join(labels)}", wrap_test(_bound))


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    specs = getattr(member, "_parametrize_specs", None)

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kw: Any,
                    ) -> None:
                        getattr(cls(), method_name)(**kw)

                    if specs is not None:
                        _call._parametrize_specs = specs  # type: ignore[attr-defined]
                    _register_callable(suite, f"{mod_label}/{obj.__name__}.{name}", _call)
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(suite, f"{mod_label}/{attr_name}", obj)
