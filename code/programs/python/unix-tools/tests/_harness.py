"""Shared test-bootstrap helpers for unix-tools."""

from __future__ import annotations

import inspect
import io
import os
import re
from collections.abc import Callable, Iterator
from contextlib import ExitStack, contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any, NoReturn

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class SkipTest(Exception):
    """Signal that a test case was dynamically skipped."""


def skip(reason: str = "") -> NoReturn:
    """Skip the current test case."""
    raise SkipTest(reason)


def require_symlink(tmp_path: Path) -> None:
    """Skip if creating symbolic links is not permitted in this environment."""
    probe_target = tmp_path / ".symlink_probe_target"
    probe_link = tmp_path / ".symlink_probe_link"
    probe_target.write_text("", encoding="utf-8")
    try:
        os.symlink(str(probe_target), str(probe_link))
    except OSError as exc:
        skip(f"symlink creation unavailable: {exc}")
    finally:
        if probe_link.is_symlink() or probe_link.exists():
            probe_link.unlink()
        if probe_target.exists():
            probe_target.unlink()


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


class _TextCaptureStream(io.StringIO):
    """StringIO with a ``.buffer`` binary adapter for ``sys.stdout.buffer``."""

    def __init__(self) -> None:
        super().__init__()
        self._binary = _BinaryCaptureAdapter(self)

    @property
    def buffer(self) -> _BinaryCaptureAdapter:
        return self._binary


class _BinaryCaptureAdapter:
    def __init__(self, text_stream: _TextCaptureStream) -> None:
        self._text = text_stream

    def write(self, data: bytes | bytearray | memoryview) -> int:
        raw = bytes(data)
        self._text.write(raw.decode("utf-8", errors="replace"))
        return len(raw)

    def flush(self) -> None:
        self._text.flush()


class CaptureFixture[T]:
    """Minimal ``capsys`` replacement using ``redirect_stdout``/``redirect_stderr``."""

    def __init__(self) -> None:
        self._out = _TextCaptureStream()
        self._err = _TextCaptureStream()
        self._stack = ExitStack()

    def __enter__(self) -> CaptureFixture[T]:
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


def _wrap(
    fn: Callable[..., None],
    param_names: list[str],
) -> Callable[[Ctx], HarnessVerdict]:
    needed = [p for p in param_names if p in ("tmp_path", "capsys")]

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                kwargs: dict[str, Any] = {}
                if "tmp_path" in needed:
                    kwargs["tmp_path"] = Path(
                        stack.enter_context(
                            TemporaryDirectory(ignore_cleanup_errors=True)
                        )
                    )
                if "capsys" in needed:
                    kwargs["capsys"] = stack.enter_context(CaptureFixture())
                fn(**kwargs)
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
                param_names = [
                    p for p in inspect.signature(member).parameters if p != "self"
                ]

                def _call(
                    cls: type[Any] = obj,
                    method_name: str = name,
                    **kw: object,
                ) -> None:
                    inst = cls()
                    setup = getattr(inst, "setup_method", None)
                    teardown = getattr(inst, "teardown_method", None)
                    if callable(setup):
                        setup()
                    try:
                        getattr(inst, method_name)(**kw)
                    finally:
                        if callable(teardown):
                            teardown()

                suite.add(
                    f"{mod_label}/{obj.__name__}.{name}",
                    _wrap(_call, param_names),
                )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            param_names = list(inspect.signature(obj).parameters)
            suite.add(f"{mod_label}/{attr_name}", _wrap(obj, param_names))
