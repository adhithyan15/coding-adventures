"""Shared test-bootstrap helpers for scaffold-generator."""

from __future__ import annotations

import inspect
import os
import re
from collections.abc import Callable, Iterator
from contextlib import ExitStack, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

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


class MonkeyPatch:
    """Minimal ``monkeypatch`` replacement restoring cwd and attributes on exit."""

    def __init__(self) -> None:
        self._undo: list[tuple[object, str, object]] = []
        self._orig_cwd: str | None = None

    def __enter__(self) -> MonkeyPatch:
        return self

    def __exit__(self, *_args: object) -> None:
        if self._orig_cwd is not None:
            os.chdir(self._orig_cwd)
        for target, name, original in reversed(self._undo):
            if original is _MISSING:
                delattr(target, name)
            else:
                setattr(target, name, original)
        self._undo.clear()

    def chdir(self, path: str | Path) -> None:
        """Change working directory and restore it on exit."""
        if self._orig_cwd is None:
            self._orig_cwd = os.getcwd()
        os.chdir(path)

    def setattr(self, target: object, name: str, value: object) -> None:
        """Temporarily set ``target.name = value`` until the test finishes."""
        original = getattr(target, name, _MISSING)
        self._undo.append((target, name, original))
        setattr(target, name, value)


def _wrap(
    fn: Callable[..., None],
) -> Callable[[Ctx], HarnessVerdict]:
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
                if "monkeypatch" in params:
                    kwargs["monkeypatch"] = stack.enter_context(MonkeyPatch())
                fn(**kwargs)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method defined in ``mod``."""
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
                member_params = [
                    p for p in inspect.signature(member).parameters if p != "self"
                ]
                if not member_params:

                    def _call_plain(
                        cls: type[Any] = obj,
                        method_name: str = name,
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        _wrap(_call_plain),
                    )
                elif tuple(member_params) == ("tmp_path",):

                    def _call_tmp(
                        tmp_path: Path,
                        cls: type[Any] = obj,
                        method_name: str = name,
                    ) -> None:
                        getattr(cls(), method_name)(tmp_path)

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        _wrap(_call_tmp),
                    )
                elif tuple(member_params) == ("tmp_path", "monkeypatch"):

                    def _call_tmp_mp(
                        tmp_path: Path,
                        monkeypatch: MonkeyPatch,
                        cls: type[Any] = obj,
                        method_name: str = name,
                    ) -> None:
                        getattr(cls(), method_name)(tmp_path, monkeypatch)

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        _wrap(_call_tmp_mp),
                    )
                else:
                    raise ValueError(f"Unexpected parameters: {member_params}")
