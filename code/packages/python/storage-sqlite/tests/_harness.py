"""Shared test-bootstrap helpers for storage-sqlite."""

from __future__ import annotations

import gc
import importlib
import inspect
import re
import shutil
import tempfile
from contextlib import contextmanager
from pathlib import Path
from types import ModuleType
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable, Iterator

_UNSET = object()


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


class MonkeyPatch:
    """Minimal attribute patcher replacing ``pytest.MonkeyPatch``."""

    def __init__(self) -> None:
        self._undo: list[tuple[object, str, object]] = []

    def setattr(
        self,
        target: object,
        name: object,
        value: object = _UNSET,
    ) -> None:
        """Patch an attribute by ``(obj, attr, val)`` or ``("mod.attr", val)``."""
        if value is _UNSET and isinstance(target, str):
            mod_name, attr = target.rsplit(".", 1)
            obj: object = importlib.import_module(mod_name)
            new_val = name
        else:
            obj = target
            if not isinstance(name, str):
                raise TypeError("Attribute name must be a string")
            attr = name
            new_val = value
        old_val = getattr(obj, attr, _UNSET)
        self._undo.append((obj, attr, old_val))
        setattr(obj, attr, new_val)

    def undo(self) -> None:
        """Restore patched attributes in reverse order."""
        for obj, attr, old_val in reversed(self._undo):
            if old_val is _UNSET:
                delattr(obj, attr)
            else:
                setattr(obj, attr, old_val)
        self._undo.clear()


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


def _invoke_with_env(
    callable_fn: Callable[..., Any],
    param_names: list[str],
    extra_kwargs: dict[str, Any],
) -> None:
    needs_tmp = "tmp_path" in param_names
    needs_mp = "monkeypatch" in param_names
    tmpdir: str | None = tempfile.mkdtemp(prefix="storage_sqlite_") if needs_tmp else None
    mp = MonkeyPatch() if needs_mp else None
    try:
        kwargs = dict(extra_kwargs)
        if tmpdir is not None:
            kwargs["tmp_path"] = Path(tmpdir)
        if mp is not None:
            kwargs["monkeypatch"] = mp
        callable_fn(**kwargs)
    finally:
        if mp is not None:
            mp.undo()
        if tmpdir is not None:
            gc.collect()
            shutil.rmtree(tmpdir, ignore_errors=True)


def _register_target(
    suite: Suite,
    test_id: str,
    callable_fn: Callable[..., Any],
    skip_first: bool,
    raw_fn: Callable[..., Any],
) -> None:
    params = list(inspect.signature(raw_fn).parameters.keys())
    if skip_first and params:
        params = params[1:]
    param_rows: list[dict[str, Any]] | None = getattr(raw_fn, "_param_rows", None)
    if param_rows is None:
        suite.add(
            test_id,
            wrap_test(lambda fn=callable_fn, p=params: _invoke_with_env(fn, p, {})),
        )
        return
    for idx, row in enumerate(param_rows):
        suite.add(
            f"{test_id}/case_{idx}",
            wrap_test(
                lambda fn=callable_fn, p=params, r=row: _invoke_with_env(fn, p, r)
            ),
        )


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

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kw: Any,
                    ) -> None:
                        getattr(cls(), method_name)(**kw)

                    _register_target(
                        suite,
                        f"{mod_label}/{obj.__name__}.{name}",
                        _call,
                        skip_first=True,
                        raw_fn=member,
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
            )
