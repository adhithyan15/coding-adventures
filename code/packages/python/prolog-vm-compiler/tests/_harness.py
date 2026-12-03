"""Shared test-bootstrap helpers for prolog-vm-compiler."""

from __future__ import annotations

import io
import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import ExitStack, contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from inspect import signature
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_F = TypeVar("_F", bound=Callable[..., Any])
_MISSING = object()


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


@dataclass(frozen=True)
class CaptureResult[T]:
    """Captured stdout and stderr strings."""

    out: T
    err: T


class CaptureFixture[T]:
    """Minimal ``capsys`` replacement using ``redirect_stdout``/``redirect_stderr``."""

    def __init__(self) -> None:
        self._out = io.StringIO()
        self._err = io.StringIO()
        self._stack = ExitStack()

    def __enter__(self) -> CaptureFixture[T]:
        self._stack.enter_context(redirect_stdout(self._out))
        self._stack.enter_context(redirect_stderr(self._err))
        return self

    def __exit__(self, *_args: object) -> None:
        self._stack.close()

    def readouterr(self) -> CaptureResult[str]:
        """Return captured output since the last call and clear the buffers."""
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return CaptureResult(out=out, err=err)


class MonkeyPatch:
    """Minimal ``monkeypatch`` replacement restoring mutated attributes on exit."""

    def __init__(self) -> None:
        self._undo: list[tuple[object, str, object]] = []

    def __enter__(self) -> MonkeyPatch:
        return self

    def __exit__(self, *_args: object) -> None:
        for target, name, original in reversed(self._undo):
            if original is _MISSING:
                delattr(target, name)
            else:
                setattr(target, name, original)
        self._undo.clear()

    def setattr(self, target: object, name: str, value: object) -> None:
        """Temporarily set ``target.name = value`` until the test finishes."""
        original = getattr(target, name, _MISSING)
        self._undo.append((target, name, original))
        setattr(target, name, value)


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
) -> Callable[[_F], _F]:
    """Attach parameter sets to a test function for ``register_module``."""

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


def wrap_test(
    fn: Callable[..., None],
    extra_kwargs: dict[str, Any] | None = None,
) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a test function (injecting fixture args) to a ``Suite`` callback."""
    params = set(signature(fn).parameters)
    bound = dict(extra_kwargs or {})

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                call_kwargs = dict(bound)
                if "tmp_path" in params:
                    call_kwargs["tmp_path"] = Path(
                        stack.enter_context(TemporaryDirectory())
                    )
                if "capsys" in params:
                    call_kwargs["capsys"] = stack.enter_context(CaptureFixture())
                if "monkeypatch" in params:
                    call_kwargs["monkeypatch"] = stack.enter_context(MonkeyPatch())
                fn(**call_kwargs)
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
                if name.startswith("test_") and callable(member):
                    wrapped_params = [
                        p
                        for p in signature(member).parameters.values()
                        if p.name != "self"
                    ]
                    if wrapped_params:
                        pnames = tuple(p.name for p in wrapped_params)
                        if pnames == ("tmp_path",):

                            def _c_tmp(
                                tmp_path: Path,
                                cls: type[Any] = obj,
                                method_name: str = name,
                            ) -> None:
                                getattr(cls(), method_name)(tmp_path)

                            suite.add(
                                f"{mod_label}/{obj.__name__}.{name}",
                                wrap_test(_c_tmp),
                            )
                        elif pnames == ("capsys",):

                            def _c_cap(
                                capsys: CaptureFixture[str],
                                cls: type[Any] = obj,
                                method_name: str = name,
                            ) -> None:
                                getattr(cls(), method_name)(capsys)

                            suite.add(
                                f"{mod_label}/{obj.__name__}.{name}",
                                wrap_test(_c_cap),
                            )
                        else:
                            raise ValueError(f"Unexpected method params: {pnames}")
                    else:

                        def _c_plain(
                            cls: type[Any] = obj,
                            method_name: str = name,
                        ) -> None:
                            getattr(cls(), method_name)()

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}",
                            wrap_test(_c_plain),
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
                        wrap_test(obj, kwargs),
                    )
            else:
                suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
