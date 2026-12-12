"""Shared test-bootstrap helpers for sql-vm."""

from __future__ import annotations

import inspect
import re
from contextlib import contextmanager
from types import ModuleType
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable, Iterator


class Approx:
    """Minimal float tolerance matcher replacing ``pytest.approx``."""

    def __init__(
        self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self._expected = expected
        self._rel = rel
        self._abs = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)) or isinstance(other, bool):
            return False
        tol = max(self._rel * abs(self._expected), self._abs)
        return abs(float(other) - self._expected) <= tol


def approx(expected: float, rel: float = 1e-6, abs_tol: float = 1e-12) -> Approx:
    """Return a tolerance matcher for floating-point equality."""
    return Approx(expected, rel=rel, abs_tol=abs_tol)


class ExcInfo:
    """Container exposing the caught exception on ``raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExcInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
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


def fixture(fn: Callable[..., Any]) -> Callable[..., Any]:
    """Mark a function as a per-test fixture factory."""
    fn._is_fixture = True  # type: ignore[attr-defined]
    return fn


def _parse_argnames(argnames: str | Iterable[str]) -> tuple[str, ...]:
    if isinstance(argnames, str):
        return tuple(p.strip() for p in argnames.split(",") if p.strip())
    return tuple(argnames)


def parametrize(
    argnames: str | Iterable[str],
    argvalues: Iterable[Any],
) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
    """Attach parameter sets to a test function or method."""
    names = _parse_argnames(argnames)
    rows: list[dict[str, Any]] = []
    for item in argvalues:
        if len(names) == 1:
            if isinstance(item, tuple) and len(item) == 1:
                rows.append({names[0]: item[0]})
            else:
                rows.append({names[0]: item})
        else:
            rows.append(dict(zip(names, item, strict=True)))

    def _decorator(fn: Callable[..., Any]) -> Callable[..., Any]:
        fn._param_rows = rows  # type: ignore[attr-defined]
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


def collect_fixtures(mod: ModuleType) -> dict[str, Callable[[], Any]]:
    """Collect ``@fixture`` functions from ``mod``."""
    return {
        k: v
        for k, v in mod.__dict__.items()
        if callable(v) and getattr(v, "_is_fixture", False)
    }


def _invoke_with_fixtures(
    callable_fn: Callable[..., Any],
    fixture_params: list[str],
    fixtures: dict[str, Callable[[], Any]],
    extra_kwargs: dict[str, Any],
) -> None:
    kwargs = {p: fixtures[p]() for p in fixture_params}
    kwargs.update(extra_kwargs)
    callable_fn(**kwargs)


def _register_target(
    suite: Suite,
    test_id: str,
    callable_fn: Callable[..., Any],
    skip_first: bool,
    raw_fn: Callable[..., Any],
    fixtures: dict[str, Callable[[], Any]],
) -> None:
    params = list(inspect.signature(raw_fn).parameters.keys())
    if skip_first and params:
        params = params[1:]
    param_rows: list[dict[str, Any]] | None = getattr(raw_fn, "_param_rows", None)
    row_keys = set(param_rows[0].keys()) if param_rows else set()
    fixture_params = [p for p in params if p not in row_keys]
    for p in fixture_params:
        if p not in fixtures:
            raise KeyError(f"Unknown fixture {p!r} for {test_id}")
    if param_rows is None:
        suite.add(
            test_id,
            wrap_test(
                lambda fn=callable_fn, fp=fixture_params, fx=fixtures: (
                    _invoke_with_fixtures(fn, fp, fx, {})
                )
            ),
        )
        return
    for idx, row in enumerate(param_rows):
        suite.add(
            f"{test_id}/case_{idx}",
            wrap_test(
                lambda fn=callable_fn, fp=fixture_params, fx=fixtures, r=row: (
                    _invoke_with_fixtures(fn, fp, fx, r)
                )
            ),
        )


def register_module(
    suite: Suite,
    mod: ModuleType,
    shared_fixtures: dict[str, Callable[[], Any]] | None = None,
) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixtures = dict(shared_fixtures or {})
    fixtures.update(collect_fixtures(mod))
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kw: object,
                    ) -> None:
                        getattr(cls(), method_name)(**kw)

                    _register_target(
                        suite,
                        f"{mod_label}/{obj.__name__}.{name}",
                        _call,
                        skip_first=True,
                        raw_fn=member,
                        fixtures=fixtures,
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_target(
                suite,
                f"{mod_label}/{attr_name}",
                obj,
                skip_first=False,
                raw_fn=obj,
                fixtures=fixtures,
            )
