"""Shared test-bootstrap helpers for twig-beam-compiler."""

from __future__ import annotations

import functools
import inspect
import re
import tempfile
from contextlib import contextmanager
from pathlib import Path
from typing import TYPE_CHECKING, Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator

_T = TypeVar("_T")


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


def skip_unless(cond: bool) -> Callable[[_T], _T]:
    """Decorator gating a test function or class on ``cond``."""

    def _dec(obj: _T) -> _T:
        if isinstance(obj, type):
            obj._skip_unless = cond  # type: ignore[attr-defined]
            return obj

        @functools.wraps(obj)  # type: ignore[arg-type]
        def _wrapped(*args: Any, **kwargs: Any) -> Any:
            if not cond:
                return None
            return obj(*args, **kwargs)  # type: ignore[operator]

        return _wrapped  # type: ignore[return-value]

    return _dec


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _invoke_with_fixtures(
    fn: Callable[..., Any],
    fixtures: dict[str, Callable[..., Any]],
) -> None:
    params = inspect.signature(fn).parameters
    needs_tmp = "tmp_path" in params or any(
        pname in fixtures
        and "tmp_path" in inspect.signature(fixtures[pname]).parameters
        for pname in params
    )
    if needs_tmp:
        with tempfile.TemporaryDirectory() as raw_tmp:
            tmp_path = Path(raw_tmp)
            kwargs: dict[str, Any] = {}
            for pname in params:
                if pname == "tmp_path":
                    kwargs["tmp_path"] = tmp_path
                elif pname in fixtures:
                    fac = fixtures[pname]
                    if "tmp_path" in inspect.signature(fac).parameters:
                        kwargs[pname] = fac(tmp_path)
                    else:
                        kwargs[pname] = fac()
            fn(**kwargs)
    else:
        kwargs = {pname: fixtures[pname]() for pname in params if pname in fixtures}
        fn(**kwargs)


def register_module(
    suite: Suite,
    mod: Any,
    *,
    fixtures: dict[str, Callable[..., Any]] | None = None,
) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixture_map = fixtures or {}
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            class_cond = getattr(obj, "_skip_unless", True)
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        enabled: bool = class_cond,
                    ) -> None:
                        if not enabled:
                            return
                        _invoke_with_fixtures(getattr(cls(), method_name), fixture_map)

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):

            def _call_fn(target: Callable[..., Any] = obj) -> None:
                _invoke_with_fixtures(target, fixture_map)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
