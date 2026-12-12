"""Shared test-bootstrap helpers for macsyma-repl."""

from __future__ import annotations

import inspect
import io
from collections.abc import Callable
from contextlib import ExitStack, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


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


def _wrap(fn: Callable[..., None]) -> Callable[[Ctx], HarnessVerdict]:
    params = list(inspect.signature(fn).parameters)

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                kwargs: dict[str, Any] = {}
                if "tmp_path" in params:
                    kwargs["tmp_path"] = Path(
                        stack.enter_context(
                            TemporaryDirectory(ignore_cleanup_errors=True)
                        )
                    )
                if "capsys" in params:
                    kwargs["capsys"] = stack.enter_context(CaptureFixture())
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

                def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                    getattr(cls(), method_name)()

                suite.add(f"{mod_label}/{obj.__name__}.{name}", _wrap(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", _wrap(obj))
