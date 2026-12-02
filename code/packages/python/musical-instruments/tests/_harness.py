"""Shared test-bootstrap helpers for musical-instruments."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Iterator
from contextlib import contextmanager
from types import ModuleType
from typing import TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_FnT = TypeVar("_FnT", bound=Callable[..., object])


class ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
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


class Approx:
    """Float tolerance matcher matching ``pytest.approx(...)``."""

    def __init__(
        self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self.expected = expected
        self.rel = rel
        self.abs_tol = abs_tol

    def __eq__(self, actual: object) -> bool:
        if not isinstance(actual, (int, float)) or isinstance(actual, bool):
            return False
        tol = max(self.rel * max(abs(actual), abs(self.expected)), self.abs_tol)
        return abs(actual - self.expected) <= tol

    def __repr__(self) -> str:
        return f"approx({self.expected!r}, rel={self.rel!r}, abs={self.abs_tol!r})"


def approx(
    expected: float, rel: float = 1e-6, abs: float = 1e-12  # noqa: A002
) -> Approx:
    """Return an approximate float comparator."""
    return Approx(expected, rel=rel, abs_tol=abs)


def parametrize(
    argnames: str | tuple[str, ...] | list[str],
    argvalues: Iterable[object],
    ids: list[str] | Callable[[object], str] | None = None,
) -> Callable[[_FnT], _FnT]:
    """Attach parametrized test cases for expansion by ``register_module``."""
    multi = not isinstance(argnames, str) or "," in argnames
    values = list(argvalues)
    cases = [
        tuple(v) if (multi and isinstance(v, (tuple, list))) else (v,) for v in values
    ]
    raw_ids: list[str] | None = None
    if ids is not None:
        raw_ids = [str(ids(v)) for v in values] if callable(ids) else list(ids)

    def _decorator(fn: _FnT) -> _FnT:
        fn._param_cases = cases  # type: ignore[attr-defined]
        fn._param_ids = raw_ids  # type: ignore[attr-defined]
        return fn

    return _decorator


def _sanitize_id(raw: str) -> str:
    return "".join(c if (c.isalnum() or c in "._-") else "_" for c in raw)


def wrap_test(fn: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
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
                cases = getattr(member, "_param_cases", None)
                case_ids = getattr(member, "_param_ids", None)
                if cases is None:

                    def _call(
                        cls: type[object] = obj, method_name: str = name
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
                else:
                    for idx, args in enumerate(cases):
                        suffix = (
                            _sanitize_id(case_ids[idx])
                            if case_ids and idx < len(case_ids)
                            else str(idx)
                        )

                        def _pcall(
                            cls: type[object] = obj,
                            method_name: str = name,
                            pargs: tuple[object, ...] = args,
                        ) -> None:
                            getattr(cls(), method_name)(*pargs)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}-{suffix}",
                            wrap_test(_pcall),
                        )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            cases = getattr(obj, "_param_cases", None)
            case_ids = getattr(obj, "_param_ids", None)
            if cases is None:
                suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
            else:
                for idx, args in enumerate(cases):
                    suffix = (
                        _sanitize_id(case_ids[idx])
                        if case_ids and idx < len(case_ids)
                        else str(idx)
                    )

                    def _fcall(
                        fn: Callable[..., object] = obj,
                        pargs: tuple[object, ...] = args,
                    ) -> None:
                        fn(*pargs)

                    suite.add(f"{mod_label}/{attr_name}-{suffix}", wrap_test(_fcall))
