"""Shared test-bootstrap harness for ``warrant-oracle``."""

from __future__ import annotations

import importlib
import inspect
import io
import itertools
import os
import re
import sys
from collections.abc import Callable, Iterator, MutableMapping, Sequence
from contextlib import ExitStack, contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

_MISSING = object()


class _SkipTest(Exception):
    """Internal signal raised by ``skip()`` / ``mark.skipif``."""


def skip(reason: str = "") -> None:
    """Skip the current test at runtime."""
    raise _SkipTest(reason)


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
        """Return captured output since the last call and clear the buffers."""
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return CaptureResult(out=out, err=err)


class MonkeyPatch:
    """Minimal ``monkeypatch`` replacement restoring mutated state on exit."""

    def __init__(self) -> None:
        self._undo: list[Callable[[], None]] = []

    def __enter__(self) -> MonkeyPatch:
        return self

    def __exit__(self, *_args: object) -> None:
        for fn in reversed(self._undo):
            fn()
        self._undo.clear()

    @classmethod
    @contextmanager
    def context(cls) -> Iterator[MonkeyPatch]:
        """Yield a scoped ``MonkeyPatch`` instance."""
        with cls() as mp:
            yield mp

    def setattr(self, target: object, name: Any, value: Any = _MISSING) -> None:
        """Temporarily set an attribute (supports dotted string targets)."""
        if value is _MISSING:
            if not isinstance(target, str) or "." not in target:
                raise TypeError("Two-argument setattr requires a dotted path string")
            mod_name, attr_name = target.rsplit(".", 1)
            obj: object = importlib.import_module(mod_name)
            val = name
        else:
            obj = target
            attr_name = name
            val = value
        original = getattr(obj, attr_name, _MISSING)
        if original is _MISSING:
            self._undo.append(lambda o=obj, a=attr_name: delattr(o, a))
        else:
            self._undo.append(lambda o=obj, a=attr_name, v=original: setattr(o, a, v))
        setattr(obj, attr_name, val)

    def setenv(self, name: str, value: str) -> None:
        """Temporarily set an environment variable."""
        self.setitem(os.environ, name, value)

    def delenv(self, name: str, raising: bool = True) -> None:
        """Temporarily remove an environment variable."""
        self.delitem(os.environ, name, raising=raising)

    def setitem(
        self, mapping: MutableMapping[Any, Any], key: Any, value: Any
    ) -> None:
        """Temporarily set ``mapping[key] = value``."""
        existed = key in mapping
        original = mapping[key] if existed else _MISSING
        if existed:
            self._undo.append(lambda m=mapping, k=key, v=original: m.__setitem__(k, v))
        else:
            self._undo.append(lambda m=mapping, k=key: m.pop(k, None))
        mapping[key] = value

    def delitem(
        self, mapping: MutableMapping[Any, Any], key: Any, raising: bool = True
    ) -> None:
        """Temporarily delete ``mapping[key]``."""
        if key not in mapping:
            if raising:
                raise KeyError(key)
            return
        original = mapping[key]
        self._undo.append(lambda m=mapping, k=key, v=original: m.__setitem__(k, v))
        del mapping[key]

    def syspath_prepend(self, path: object) -> None:
        """Temporarily prepend ``path`` to ``sys.path``."""
        original = list(sys.path)

        def _undo(orig: list[str] = original) -> None:
            sys.path[:] = orig
            importlib.invalidate_caches()

        self._undo.append(_undo)
        sys.path.insert(0, str(path))
        importlib.invalidate_caches()


class TmpPathFactory:
    """Minimal ``tmp_path_factory`` replacement backed by a session temp dir."""

    def __init__(self, root: Path) -> None:
        self._root = root
        self._counter = 0

    def mktemp(self, basename: str, numbered: bool = True) -> Path:
        """Create and return a fresh temporary directory."""
        if numbered:
            path = self._root / f"{basename}-{self._counter}"
            self._counter += 1
        else:
            path = self._root / basename
        path.mkdir(parents=True, exist_ok=True)
        return path


def fixture(
    func: Callable[..., Any] | None = None,
    *,
    scope: str = "function",
    autouse: bool = False,
) -> Any:
    """Mark a function as a fixture with optional ``scope`` and ``autouse``."""

    def _decorate(fn: Callable[..., Any]) -> Callable[..., Any]:
        fn._fixture_meta = (scope, autouse)  # type: ignore[attr-defined]
        return fn

    if func is not None:
        return _decorate(func)
    return _decorate


class _Mark:
    """Namespace providing ``parametrize`` and ``skipif`` decorators."""

    @staticmethod
    def parametrize(
        argnames: str | Sequence[str],
        argvalues: Sequence[Any],
        ids: Sequence[str] | Callable[[Any], str] | None = None,
    ) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
        names = (
            [n.strip() for n in argnames.split(",") if n.strip()]
            if isinstance(argnames, str)
            else list(argnames)
        )
        values = list(argvalues)

        def _decorator(fn: Callable[..., Any]) -> Callable[..., Any]:
            specs = list(getattr(fn, "_param_specs", ()))
            specs.append((names, values, ids))
            fn._param_specs = specs  # type: ignore[attr-defined]
            return fn

        return _decorator

    @staticmethod
    def skipif(
        condition: bool,
        reason: str = "",
    ) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
        def _decorator(fn: Callable[..., Any]) -> Callable[..., Any]:
            skips = list(getattr(fn, "_skipif_list", ()))
            skips.append((bool(condition), reason))
            fn._skipif_list = skips  # type: ignore[attr-defined]
            return fn

        return _decorator


mark = _Mark()


def _sanitize_id(raw: object) -> str:
    text = re.sub(r"[^A-Za-z0-9._/-]+", "_", str(raw)).strip("_")
    return text or "case"


class FixtureManager:
    """Resolve and cache session/module/function fixtures across test modules."""

    def __init__(self, conftest_mod: ModuleType | None = None) -> None:
        self._conftest = conftest_mod
        self._stack = ExitStack()
        self._session_cache: dict[str, Any] = {}
        self._module_cache: dict[tuple[str, str], Any] = {}
        self._tmp_factory: TmpPathFactory | None = None

    def __enter__(self) -> FixtureManager:
        root = Path(self._stack.enter_context(TemporaryDirectory()))
        self._tmp_factory = TmpPathFactory(root)
        if self._conftest is not None:
            for name, obj in self._conftest.__dict__.items():
                meta = getattr(obj, "_fixture_meta", None)
                if meta is not None and meta == ("session", True):
                    self.resolve(name, self._conftest, self._stack)
        return self

    def __exit__(self, *_args: object) -> None:
        self._stack.close()
        self._session_cache.clear()
        self._module_cache.clear()

    def _find_fixture(
        self, name: str, mod: ModuleType
    ) -> tuple[Callable[..., Any], str, ModuleType] | None:
        for search_mod in (mod, self._conftest):
            if search_mod is None:
                continue
            obj = search_mod.__dict__.get(name)
            meta = getattr(obj, "_fixture_meta", None)
            if callable(obj) and meta is not None:
                return obj, meta[0], search_mod
        return None

    def resolve(
        self, name: str, mod: ModuleType, call_stack: ExitStack
    ) -> Any:
        """Resolve fixture ``name`` for a test in ``mod``."""
        if name == "tmp_path":
            return Path(call_stack.enter_context(TemporaryDirectory()))
        if name == "capsys":
            return call_stack.enter_context(CaptureFixture())
        if name == "monkeypatch":
            return call_stack.enter_context(MonkeyPatch())
        if name == "tmp_path_factory":
            assert self._tmp_factory is not None
            return self._tmp_factory

        found = self._find_fixture(name, mod)
        if found is None:
            raise KeyError(f"Unknown fixture {name!r} in {mod.__name__}")
        fn, scope, owner_mod = found

        if scope == "session" and name in self._session_cache:
            return self._session_cache[name]
        if scope == "module" and (owner_mod.__name__, name) in self._module_cache:
            return self._module_cache[(owner_mod.__name__, name)]

        target_stack = self._stack if scope in ("session", "module") else call_stack
        kwargs = {
            param: self.resolve(param, owner_mod, target_stack)
            for param in inspect.signature(fn).parameters
        }
        if inspect.isgeneratorfunction(fn):
            val = target_stack.enter_context(contextmanager(fn)(**kwargs))
        else:
            val = fn(**kwargs)

        if scope == "session":
            self._session_cache[name] = val
        elif scope == "module":
            self._module_cache[(owner_mod.__name__, name)] = val
        return val


def _make_wrapper(
    fn: Callable[..., Any],
    mod: ModuleType,
    manager: FixtureManager,
    autouse_names: list[str],
    bound_kwargs: dict[str, Any],
    skip_reasons: list[str],
) -> Callable[[Ctx], HarnessVerdict]:
    params = [p for p in inspect.signature(fn).parameters if p not in bound_kwargs]

    def _run(_ctx: Ctx) -> HarnessVerdict:
        if skip_reasons:
            return PASS
        try:
            with ExitStack() as call_stack:
                for af in autouse_names:
                    manager.resolve(af, mod, call_stack)
                kwargs = dict(bound_kwargs)
                for p in params:
                    kwargs[p] = manager.resolve(p, mod, call_stack)
                fn(**kwargs)
        except _SkipTest:
            return PASS
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(
    suite: Suite, mod: ModuleType, manager: FixtureManager
) -> None:
    """Register every ``test_*`` function and ``Test*`` method defined in ``mod``."""
    mod_label = mod.__name__
    autouse_names = [
        name
        for name, obj in mod.__dict__.items()
        if callable(obj)
        and getattr(obj, "_fixture_meta", None) == ("function", True)
    ]
    seen_ids: set[str] = set()

    def _add_unique(test_id: str, cb: Callable[[Ctx], HarnessVerdict]) -> None:
        candidate = test_id
        if candidate in seen_ids:
            suffix = 1
            while f"{test_id}_{suffix}" in seen_ids:
                suffix += 1
            candidate = f"{test_id}_{suffix}"
        seen_ids.add(candidate)
        suite.add(candidate, cb)

    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for method_name, member in obj.__dict__.items():
                if not (method_name.startswith("test_") and callable(member)):
                    continue
                _register_callable(
                    f"{mod_label}/{obj.__name__}.{method_name}",
                    member,
                    mod,
                    manager,
                    autouse_names,
                    _add_unique,
                    cls=obj,
                )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(
                f"{mod_label}/{attr_name}",
                obj,
                mod,
                manager,
                autouse_names,
                _add_unique,
            )


def _register_callable(
    base_id: str,
    fn: Callable[..., Any],
    mod: ModuleType,
    manager: FixtureManager,
    autouse_names: list[str],
    add_fn: Callable[[str, Callable[[Ctx], HarnessVerdict]], None],
    cls: type[Any] | None = None,
) -> None:
    skip_reasons = [
        reason for cond, reason in getattr(fn, "_skipif_list", ()) if cond
    ]
    specs = list(reversed(getattr(fn, "_param_specs", ())))

    def _target(**kw: Any) -> Any:
        if cls is not None:
            return getattr(cls(), fn.__name__)(**kw)
        return fn(**kw)

    sig = inspect.signature(fn)
    if cls is not None:
        # Preserve signature without ``self`` for fixture resolution.
        params_no_self = [
            p for p in sig.parameters.values() if p.name != "self"
        ]
        _target.__signature__ = sig.replace(parameters=params_no_self)  # type: ignore[attr-defined]
    else:
        _target.__signature__ = sig  # type: ignore[attr-defined]

    if not specs:
        add_fn(
            base_id,
            _make_wrapper(_target, mod, manager, autouse_names, {}, skip_reasons),
        )
        return

    # Expand Cartesian product across stacked @mark.parametrize decorators.
    per_spec_entries: list[list[tuple[dict[str, Any], str]]] = []
    for names, values, ids in specs:
        entries: list[tuple[dict[str, Any], str]] = []
        for idx, raw in enumerate(values):
            kw = (
                {names[0]: raw}
                if len(names) == 1
                else dict(zip(names, raw, strict=True))
            )
            if ids is None:
                label = f"{idx}_{_sanitize_id(raw)}"
            elif callable(ids):
                label = _sanitize_id(ids(raw))
            else:
                label = _sanitize_id(ids[idx])
            entries.append((kw, label))
        per_spec_entries.append(entries)

    for combo in itertools.product(*per_spec_entries):
        merged_kw: dict[str, Any] = {}
        label_parts: list[str] = []
        for kw, label in combo:
            merged_kw.update(kw)
            label_parts.append(label)
        test_id = f"{base_id}.{'-'.join(label_parts)}"
        add_fn(
            test_id,
            _make_wrapper(
                _target, mod, manager, autouse_names, merged_kw, skip_reasons
            ),
        )
