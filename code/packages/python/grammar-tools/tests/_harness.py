"""Shared test-bootstrap helpers for grammar-tools."""

from __future__ import annotations

import inspect
import io
import re
import tempfile
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])


class ExceptionInfo[_E: BaseException]:
    """Minimal replacement for ``pytest.ExceptionInfo``."""

    def __init__(self) -> None:
        self._value: _E | None = None

    @property
    def value(self) -> _E:
        assert self._value is not None, "ExceptionInfo has no captured exception"
        return self._value


@contextmanager
def raises[_E: BaseException](
    exc_type: type[_E],
    match: str | None = None,
) -> Iterator[ExceptionInfo[_E]]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info: ExceptionInfo[_E] = ExceptionInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info._value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def fixture() -> Callable[[_F], _F]:
    """Mark a parameterless factory function as a test fixture."""

    def _decorator(fn: _F) -> _F:
        fn._is_fixture = True  # type: ignore[attr-defined]
        return fn

    return _decorator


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


@dataclass
class CapturedOutput:
    """Captured stdout/stderr text."""

    out: str
    err: str


class Capsys:
    """Minimal replacement for ``pytest.CaptureFixture[str]``."""

    def __init__(self, out_buf: io.StringIO, err_buf: io.StringIO) -> None:
        self._out = out_buf
        self._err = err_buf

    def readouterr(self) -> CapturedOutput:
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return CapturedOutput(out=out, err=err)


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
    callable_obj: Callable[..., Any],
    fixtures: dict[str, Callable[[], Any]],
    extra_kwargs: dict[str, Any],
) -> None:
    sig = inspect.signature(callable_obj)
    param_names = [
        p
        for p in sig.parameters
        if p != "self" and p not in extra_kwargs
    ]
    uses_tmp_path = "tmp_path" in param_names
    uses_capsys = "capsys" in param_names

    def _run_inner(tmp_dir: Path | None, cap: Capsys | None) -> None:
        kwargs = dict(extra_kwargs)
        for p in param_names:
            if p == "tmp_path" and tmp_dir is not None:
                kwargs[p] = tmp_dir
            elif p == "capsys" and cap is not None:
                kwargs[p] = cap
            elif p in fixtures:
                kwargs[p] = fixtures[p]()
        callable_obj(**kwargs)

    if uses_tmp_path and uses_capsys:
        out_buf, err_buf = io.StringIO(), io.StringIO()
        with (
            tempfile.TemporaryDirectory() as tmp_dir,
            redirect_stdout(out_buf),
            redirect_stderr(err_buf),
        ):
            _run_inner(Path(tmp_dir), Capsys(out_buf, err_buf))
    elif uses_tmp_path:
        with tempfile.TemporaryDirectory() as tmp_dir:
            _run_inner(Path(tmp_dir), None)
    elif uses_capsys:
        out_buf, err_buf = io.StringIO(), io.StringIO()
        with redirect_stdout(out_buf), redirect_stderr(err_buf):
            _run_inner(None, Capsys(out_buf, err_buf))
    else:
        _run_inner(None, None)


def _register_callable(
    suite: Suite,
    test_id: str,
    callable_obj: Callable[..., Any],
    fixtures: dict[str, Callable[[], Any]],
) -> None:
    param_spec: tuple[list[str], list[Any]] | None = getattr(
        callable_obj, "_param_cases", None
    )
    if param_spec is None:

        def _call(
            fn: Callable[..., Any] = callable_obj,
            fix: dict[str, Callable[[], Any]] = fixtures,
        ) -> None:
            _invoke_with_fixtures(fn, fix, {})

        suite.add(test_id, wrap_test(_call))
        return

    names, values = param_spec
    for idx, val in enumerate(values):
        row = val if len(names) > 1 else (val,)
        extra = dict(zip(names, row, strict=True))

        def _call_param(
            fn: Callable[..., Any] = callable_obj,
            fix: dict[str, Callable[[], Any]] = fixtures,
            kw: dict[str, Any] = extra,
        ) -> None:
            _invoke_with_fixtures(fn, fix, kw)

        suite.add(f"{test_id}.{idx}", wrap_test(_call_param))


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register top-level ``test_*`` functions and ``Test*`` class methods."""
    mod_label = mod.__name__
    module_fixtures: dict[str, Callable[[], Any]] = {
        name: obj
        for name, obj in mod.__dict__.items()
        if callable(obj) and getattr(obj, "_is_fixture", False)
    }
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("test_")
            and callable(obj)
            and obj.__module__ == mod.__name__
        ):
            _register_callable(suite, f"{mod_label}/{attr_name}", obj, module_fixtures)
        elif (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            instance = obj()
            class_fixtures = dict(module_fixtures)
            for fname, fmember in obj.__dict__.items():
                if callable(fmember) and getattr(fmember, "_is_fixture", False):
                    class_fixtures[fname] = getattr(instance, fname)
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    bound = getattr(obj(), name)
                    _register_callable(
                        suite,
                        f"{mod_label}/{obj.__name__}.{name}",
                        bound,
                        class_fixtures,
                    )
