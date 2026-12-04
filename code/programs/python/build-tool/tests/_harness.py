"""Shared test-bootstrap helpers for python build-tool."""

from __future__ import annotations

import inspect
import io
import os
import re
from collections.abc import Callable, Iterator, MutableMapping, Sequence
from contextlib import ExitStack, contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any, NoReturn, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])
_MISSING = object()
_FIXTURE_PARAMS = frozenset({"tmp_path", "capsys", "monkeypatch"})


class SkipTest(Exception):
    """Signal that a test case was dynamically skipped."""


def skip(reason: str = "") -> NoReturn:
    """Skip the current test case."""
    raise SkipTest(reason)


def fail(msg: str = "") -> NoReturn:
    """Fail the current test case with an AssertionError."""
    raise AssertionError(msg or "test failed")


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


@dataclass(frozen=True)
class CaptureResult:
    """Captured stdout and stderr strings."""

    out: str
    err: str


class CaptureFixture:
    """Minimal ``capsys`` replacement using ``redirect_stdout``/``redirect_stderr``."""

    def __init__(self) -> None:
        self._out = io.StringIO()
        self._err = io.StringIO()
        self._stack = ExitStack()

    def __enter__(self) -> CaptureFixture:
        self._stack.enter_context(redirect_stdout(self._out))
        self._stack.enter_context(redirect_stderr(self._err))
        return self

    def __exit__(self, *_args: object) -> None:
        self._stack.close()

    def readouterr(self) -> CaptureResult:
        """Return captured output since the last call and clear buffers."""
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return CaptureResult(out=out, err=err)


class MonkeyPatch:
    """Minimal ``monkeypatch`` replacement restoring attributes, env, and cwd."""

    def __init__(self) -> None:
        self._attr_undo: list[tuple[object, str, object]] = []
        self._item_undo: list[tuple[MutableMapping[Any, Any], Any, object]] = []
        self._env_undo: list[tuple[str, str | None]] = []
        self._orig_cwd: str | None = None

    def __enter__(self) -> MonkeyPatch:
        return self

    def __exit__(self, *_args: object) -> None:
        if self._orig_cwd is not None:
            os.chdir(self._orig_cwd)
        for key, prev in reversed(self._env_undo):
            if prev is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = prev
        for mapping, key, prev in reversed(self._item_undo):
            if prev is _MISSING:
                mapping.pop(key, None)
            else:
                mapping[key] = prev
        for target, name, original in reversed(self._attr_undo):
            if original is _MISSING:
                delattr(target, name)
            else:
                setattr(target, name, original)
        self._env_undo.clear()
        self._item_undo.clear()
        self._attr_undo.clear()

    def chdir(self, path: str | Path) -> None:
        """Change working directory and restore it on exit."""
        if self._orig_cwd is None:
            self._orig_cwd = os.getcwd()
        os.chdir(path)

    def setattr(
        self, target: object, name: str, value: object, raising: bool = True
    ) -> None:
        """Temporarily set ``target.name = value``."""
        original = getattr(target, name, _MISSING)
        if original is _MISSING and raising:
            raise AttributeError(f"{target!r} has no attribute {name!r}")
        self._attr_undo.append((target, name, original))
        setattr(target, name, value)

    def delattr(
        self, target: object, name: str, raising: bool = True
    ) -> None:
        """Temporarily delete ``target.name``."""
        original = getattr(target, name, _MISSING)
        if original is _MISSING:
            if raising:
                raise AttributeError(f"{target!r} has no attribute {name!r}")
            return
        delattr(target, name)
        self._attr_undo.append((target, name, original))

    def setitem(self, mapping: MutableMapping[Any, Any], key: Any, value: Any) -> None:
        """Temporarily set ``mapping[key] = value``."""
        original = mapping.get(key, _MISSING)
        self._item_undo.append((mapping, key, original))
        mapping[key] = value

    def setenv(self, name: str, value: str) -> None:
        """Temporarily set environment variable ``name``."""
        self._env_undo.append((name, os.environ.get(name)))
        os.environ[name] = value

    def delenv(self, name: str, raising: bool = True) -> None:
        """Temporarily delete environment variable ``name``."""
        if name not in os.environ:
            if raising:
                raise KeyError(name)
            return
        self._env_undo.append((name, os.environ.get(name)))
        del os.environ[name]


@dataclass(frozen=True)
class ParamSpec:
    """Minimal replacement for ``pytest.param``."""

    values: tuple[Any, ...]
    id: str | None = None


def param(*values: Any, id: str | None = None) -> ParamSpec:
    """Create an explicit parameter entry with optional test id."""
    return ParamSpec(values=values, id=id)


def mark_skipif(condition: bool, reason: str = "") -> Callable[[_F], _F]:
    """Minimal replacement for ``@pytest.mark.skipif``."""

    def _decorator(fn: _F) -> _F:
        if condition:
            fn._skip_reason = reason or "skipped"  # type: ignore[attr-defined]
        return fn

    return _decorator


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
    ids: Sequence[str] | None = None,
) -> Callable[[_F], _F]:
    """Attach parameter sets to a test function or method."""

    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",") if n.strip()]
            if isinstance(argnames, str)
            else list(argnames)
        )
        cases: list[tuple[str, dict[str, Any]]] = []
        for idx, entry in enumerate(argvalues):
            if isinstance(entry, ParamSpec):
                vals = entry.values
                raw_id = entry.id if entry.id is not None else f"{idx}_{vals[-1]}"
            else:
                vals = (entry,) if len(names) == 1 else tuple(entry)
                raw_id = ids[idx] if ids is not None else f"{idx}_{vals[-1]}"
            safe_id = re.sub(r"[^A-Za-z0-9._/-]+", "_", str(raw_id)).strip("_")
            cases.append((safe_id or str(idx), dict(zip(names, vals, strict=True))))
        fn._parametrize_cases = cases  # type: ignore[attr-defined]
        return fn

    return _decorator


def _wrap(
    fn: Callable[..., None],
    param_names: Sequence[str],
    extra_kwargs: dict[str, Any] | None = None,
) -> Callable[[Ctx], HarnessVerdict]:
    needed_fixtures = [p for p in param_names if p in _FIXTURE_PARAMS]
    bound = dict(extra_kwargs or {})

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                call_kwargs = dict(bound)
                if "tmp_path" in needed_fixtures:
                    call_kwargs["tmp_path"] = Path(
                        stack.enter_context(
                            TemporaryDirectory(ignore_cleanup_errors=True)
                        )
                    ).resolve()
                if "capsys" in needed_fixtures:
                    call_kwargs["capsys"] = stack.enter_context(CaptureFixture())
                if "monkeypatch" in needed_fixtures:
                    call_kwargs["monkeypatch"] = stack.enter_context(MonkeyPatch())
                fn(**call_kwargs)
        except SkipTest:
            return PASS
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
                if getattr(member, "_skip_reason", None) is not None:
                    suite.add(f"{mod_label}/{obj.__name__}.{name}", lambda _ctx: PASS)
                    continue
                param_names = [
                    p for p in inspect.signature(member).parameters if p != "self"
                ]
                cases = getattr(member, "_parametrize_cases", None)
                if cases is not None:
                    for case_id, case_kwargs in cases:

                        def _call_param(
                            cls: type[Any] = obj,
                            method_name: str = name,
                            **kw: Any,
                        ) -> None:
                            getattr(cls(), method_name)(**kw)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}.{case_id}",
                            _wrap(_call_param, param_names, case_kwargs),
                        )
                else:

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kw: Any,
                    ) -> None:
                        getattr(cls(), method_name)(**kw)

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        _wrap(_call, param_names),
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            if getattr(obj, "_skip_reason", None) is not None:
                suite.add(f"{mod_label}/{attr_name}", lambda _ctx: PASS)
                continue
            param_names = list(inspect.signature(obj).parameters)
            cases = getattr(obj, "_parametrize_cases", None)
            if cases is not None:
                for case_id, case_kwargs in cases:
                    suite.add(
                        f"{mod_label}/{attr_name}.{case_id}",
                        _wrap(obj, param_names, case_kwargs),
                    )
            else:
                suite.add(f"{mod_label}/{attr_name}", _wrap(obj, param_names))
