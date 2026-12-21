r"""Ergonomic helpers for porting pytest-style suites onto the L0 harness.

The Level 0 harness (``harness.py``) only knows about named test bodies that
return a verdict.  Real-world suites are written in terms of a handful of
familiar idioms instead: "this call must raise", "these floats are close",
"run the same body over a table of cases", "temporarily patch an attribute",
and test *classes* whose ``test_*`` methods share ``setup_method`` hooks.

This module supplies exactly those idioms -- and nothing that needs a host
service.  Everything here is pure in-memory computation, so the package keeps
its empty ``required_capabilities.json``.  Deliberately **not** provided:

* regular expressions (callers pass a compiled pattern if they need one);
* temporary directories, ``chdir`` and environment-variable patching
  (filesystem / process authority -- tests that need them import ``tempfile``
  or ``os`` themselves, where the authority is visible and reviewable);
* ``skip`` / ``xfail`` outcomes (the TF01 TAP vocabulary is closed; a test
  whose precondition is absent returns early with a comment saying why).

The helpers
-----------

``raises(exc, match=None)``
    Context manager.  Passes only when the body raises ``exc`` (a class or a
    tuple of classes) and, when ``match`` is given, the message matches: a
    ``str`` is a *substring* test, and anything with a ``search`` method (a
    compiled ``re.Pattern`` the caller built) is a regex test.  The bootstrap
    itself never imports ``re`` -- regex is a declared capability elsewhere in
    this repository -- so a test that wants a regex imports ``re`` visibly in its
    own file.  Yields an ``ExceptionInfo`` whose ``.value`` / ``.type`` can be
    inspected after the block::

        with raises(ValueError, match="negative") as info:
            sqrt(-1)
        assert info.value.args == ("negative input",)
        with raises(ValueError, match=re.compile(r"bad \d+")):
            parse("bad 42")

``approx(expected, rel=1e-6, abs=1e-12)``
    A comparison wrapper: ``0.1 + 0.2 == approx(0.3)`` is true.  Works on
    numbers, and element-wise on lists/tuples and dict values.

``parametrize(suite, prefix, cases, body, ids=None)``
    Register one test per case.  ``body`` is called as ``body(*case)`` (or
    ``body(case)`` when the case is not a tuple).  Names are sanitised to the
    TF01 test-id alphabet and disambiguated, so tables of strings are safe.

``register_namespace(suite, prefix, namespace)``
    The pytest-collection analogue: registers every ``test_*`` function and
    every ``Test*`` class's ``test_*`` methods found in ``namespace`` (usually
    ``globals()``).  Classes get a fresh instance per test, with
    ``setup_method`` / ``teardown_method`` honoured, like pytest.

``MonkeyPatch``
    Reversible ``setattr`` / ``delattr`` / ``setitem`` / ``delitem`` on live
    objects, undone in reverse order on ``undo()`` or leaving the ``with``
    block.

A tiny worked example::

    from coding_adventures_test_bootstrap import (
        Suite, approx, parametrize, raises, register_namespace, run_main,
    )

    def test_close():
        assert 0.1 + 0.2 == approx(0.3)

    class TestMath:
        def test_div(self):
            with raises(ZeroDivisionError):
                1 / 0

    if __name__ == "__main__":
        suite = Suite()
        register_namespace(suite, "demo", globals())
        parametrize(suite, "demo/sq", [(2, 4), (3, 9)], lambda n, sq: None)
        raise SystemExit(run_main(suite))
"""

from __future__ import annotations

import builtins
import inspect
import math
from collections.abc import Callable, Iterable, Mapping, Sequence
from types import TracebackType
from typing import Any, Protocol

from coding_adventures_test_bootstrap.harness import Ctx, Suite, is_valid_test_id
from coding_adventures_test_bootstrap.verdict import PASS, HarnessVerdict

__all__ = [
    "Approx",
    "ExceptionInfo",
    "MonkeyPatch",
    "Searchable",
    "approx",
    "parametrize",
    "raises",
    "register_namespace",
    "sanitize_test_id",
]

_MISSING = object()

#: Deepest list/dict nesting ``approx`` will compare, so a self-referencing
#: structure fails loudly instead of exhausting the interpreter stack.
_MAX_DEPTH = 32

#: Failure id used when a ported assertion (``assert`` / ``raises``) fails.  It is
#: one of the registered L0 ids, so the TAP boundary accepts it.
_ASSERT_FAILURE_ID = "not-deep-equal"


# ---------------------------------------------------------------------------
# raises
# ---------------------------------------------------------------------------


class Searchable(Protocol):
    """Anything with ``search(text)`` returning a truthy match -- ``re.Pattern``."""

    def search(self, text: str) -> object:
        """Return a truthy value when ``text`` matches."""


class ExceptionInfo:
    """What ``raises`` captured: the exception ``value`` and its ``type``."""

    __slots__ = ("type", "value")

    def __init__(self) -> None:
        self.type: type[BaseException] | None = None
        self.value: BaseException | None = None

    def __repr__(self) -> str:
        return f"ExceptionInfo({self.type!r}, {self.value!r})"

    def __str__(self) -> str:
        return str(self.value)


class _Raises:
    """Context manager returned by :func:`raises`."""

    def __init__(
        self,
        expected: type[BaseException] | tuple[type[BaseException], ...],
        match: str | Searchable | None,
    ) -> None:
        classes = expected if isinstance(expected, tuple) else (expected,)
        if not classes or not all(
            isinstance(c, type) and issubclass(c, BaseException) for c in classes
        ):
            raise TypeError("raises() expects an exception class or a tuple of them")
        if (
            match is not None
            and not isinstance(match, str)
            and not callable(getattr(match, "search", None))
        ):
            raise TypeError(
                "raises(match=...) takes a substring or a compiled pattern"
            )
        self._expected = expected
        self._match = match
        self.info = ExceptionInfo()

    def _matches(self, text: str) -> bool:
        if isinstance(self._match, str):
            return self._match in text
        return self._match.search(text) is not None  # type: ignore[union-attr]

    def __enter__(self) -> ExceptionInfo:
        return self.info

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        tb: TracebackType | None,
    ) -> bool:
        if exc_type is None or exc is None:
            raise AssertionError(f"DID NOT RAISE {self._expected!r}")
        if not issubclass(exc_type, self._expected):
            return False  # a different exception: let it propagate unchanged
        if self._match is not None and not self._matches(str(exc)):
            raise AssertionError(
                f"Pattern {self._match!r} did not match {str(exc)!r}"
            )
        self.info.type = exc_type
        self.info.value = exc
        return True


def raises(
    expected: type[BaseException] | tuple[type[BaseException], ...],
    match: str | Searchable | None = None,
) -> _Raises:
    """Return a context manager asserting its body raises ``expected``.

    ``match`` is a substring (``str``) or a compiled pattern (``.search``).
    """
    return _Raises(expected, match)


# ---------------------------------------------------------------------------
# approx
# ---------------------------------------------------------------------------


class Approx:
    """A value that compares equal to anything numerically close to it."""

    def __init__(
        self,
        expected: Any,
        rel: float = 1e-6,
        abs: float = 1e-12,  # noqa: A002
    ) -> None:
        if rel < 0 or abs < 0:
            raise ValueError("approx tolerances must be non-negative")
        self.expected = expected
        self.rel = rel
        self.abs = abs

    def _scalar_close(self, actual: Any, expected: Any) -> bool:
        if isinstance(actual, bool) or isinstance(expected, bool):
            return actual is expected
        numeric = (int, float)
        if not isinstance(actual, numeric) or not isinstance(expected, numeric):
            return False
        if math.isnan(actual) or math.isnan(expected):
            return False  # NaN is never close to anything, itself included
        if actual == expected:  # also covers matching infinities
            return True
        if math.isinf(actual) or math.isinf(expected):
            return False
        scale = max(builtins_abs(actual), builtins_abs(expected))
        tolerance = max(self.rel * scale, self.abs)
        return builtins_abs(actual - expected) <= tolerance

    def _close(self, actual: Any, expected: Any, depth: int = 0) -> bool:
        if depth > _MAX_DEPTH:
            raise ValueError(f"approx() structure nests deeper than {_MAX_DEPTH}")
        if isinstance(expected, Mapping):
            return (
                isinstance(actual, Mapping)
                and actual.keys() == expected.keys()
                and all(
                    self._close(actual[k], expected[k], depth + 1) for k in expected
                )
            )
        if isinstance(expected, Sequence) and not isinstance(expected, (str, bytes)):
            return (
                isinstance(actual, Sequence)
                and not isinstance(actual, (str, bytes))
                and len(actual) == len(expected)
                and all(
                    self._close(a, e, depth + 1)
                    for a, e in zip(actual, expected, strict=True)
                )
            )
        return self._scalar_close(actual, expected)

    def __eq__(self, actual: object) -> bool:
        return self._close(actual, self.expected)

    def __ne__(self, actual: object) -> bool:
        return not self.__eq__(actual)

    __hash__ = None  # type: ignore[assignment]

    def __repr__(self) -> str:
        return f"approx({self.expected!r}, rel={self.rel!r}, abs={self.abs!r})"


builtins_abs = abs


def approx(
    expected: Any,
    rel: float = 1e-6,
    abs: float = 1e-12,  # noqa: A002
) -> Approx:
    """Wrap ``expected`` so ``==`` tolerates small numeric differences."""
    return Approx(expected, rel=rel, abs=abs)


# ---------------------------------------------------------------------------
# monkeypatch
# ---------------------------------------------------------------------------


class MonkeyPatch:
    """Reversible patches on attributes and mapping items (no host authority)."""

    def __init__(self) -> None:
        self._undo: list[Callable[[], None]] = []

    def setattr(
        self, target: object, name: str, value: Any, raising: bool = True
    ) -> None:
        """Set ``target.name = value``; ``raising=False`` allows a new attribute."""
        old = builtins.getattr(target, name, _MISSING)
        if old is _MISSING and raising:
            raise AttributeError(f"{target!r} has no attribute {name!r}")
        if old is _MISSING:
            self._undo.append(lambda: builtins.delattr(target, name))
        else:
            self._undo.append(lambda: builtins.setattr(target, name, old))
        builtins.setattr(target, name, value)

    def delattr(self, target: object, name: str, raising: bool = True) -> None:
        """Delete ``target.name``; ``raising=False`` tolerates it being absent."""
        old = builtins.getattr(target, name, _MISSING)
        if old is _MISSING:
            if raising:
                raise AttributeError(f"{target!r} has no attribute {name!r}")
            return
        self._undo.append(lambda: builtins.setattr(target, name, old))
        builtins.delattr(target, name)

    def setitem(self, mapping: Any, key: Any, value: Any) -> None:
        """Set ``mapping[key] = value`` and restore the old state on undo."""
        old = mapping.get(key, _MISSING)
        if old is _MISSING:
            self._undo.append(lambda: mapping.pop(key, None))
        else:
            self._undo.append(lambda: mapping.__setitem__(key, old))
        mapping[key] = value

    def delitem(self, mapping: Any, key: Any, raising: bool = True) -> None:
        """Delete ``mapping[key]``; ``raising=False`` tolerates it being absent."""
        if key not in mapping:
            if raising:
                raise KeyError(key)
            return
        old = mapping[key]
        self._undo.append(lambda: mapping.__setitem__(key, old))
        del mapping[key]

    def undo(self) -> None:
        """Undo every patch, newest first.  Safe to call more than once."""
        while self._undo:
            self._undo.pop()()

    def __enter__(self) -> MonkeyPatch:
        return self

    def __exit__(self, *exc_info: object) -> None:
        self.undo()


# ---------------------------------------------------------------------------
# registration
# ---------------------------------------------------------------------------


def sanitize_test_id(text: str) -> str:
    """Map ``text`` into the TF01 test-id alphabet ``[A-Za-z0-9._/-]``."""
    cleaned = "".join(c if is_valid_test_id(c) else "_" for c in str(text))
    return cleaned or "_"


def _wrap(body: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain ``assert``-style callable to an L0 test body."""

    def run(_ctx: Ctx) -> HarnessVerdict:
        try:
            body()
        except AssertionError as exc:
            detail = str(exc) or "assertion failed"
            return HarnessVerdict.fail(_ASSERT_FAILURE_ID, detail)
        return PASS

    return run


def parametrize(
    suite: Suite,
    prefix: str,
    cases: Iterable[Any],
    body: Callable[..., object],
    ids: Sequence[str] | None = None,
) -> int:
    """Register ``body`` once per case under ``prefix/<id>``; return the count.

    A tuple case is unpacked (``body(*case)``); any other value is passed as a
    single argument.  Default ids are the case index followed by a sanitised
    ``repr``; explicit ``ids`` must match the number of cases.
    """
    table = list(cases)
    if ids is not None and len(ids) != len(table):
        raise ValueError(f"{len(ids)} ids for {len(table)} cases")
    seen: set[str] = set()
    for index, case in enumerate(table):
        label = ids[index] if ids is not None else f"{index}-{case!r}"
        name = sanitize_test_id(label)[:80]
        if name in seen:
            name = f"{name}.{index}"
        seen.add(name)
        args = case if isinstance(case, tuple) else (case,)

        def call(args: tuple[Any, ...] = args) -> object:
            return body(*args)

        suite.add(f"{prefix}/{name}", _wrap(call))
    return len(table)


def _call_hook(hook: Any, method: Callable[[], object]) -> None:
    """Call a ``setup_method`` / ``teardown_method`` hook like pytest does.

    The hook receives the test method only when it declares a parameter for it,
    so both ``def setup_method(self)`` and ``def setup_method(self, method)``
    work.
    """
    if not callable(hook):
        return
    if inspect.signature(hook).parameters:
        hook(method)
    else:
        hook()


def _class_method_runner(cls: type, method_name: str) -> Callable[[], object]:
    """Build a callable running one method on a fresh instance with hooks."""

    def run() -> object:
        instance = cls()
        method = getattr(instance, method_name)
        _call_hook(getattr(instance, "setup_method", None), method)
        try:
            return method()
        finally:
            _call_hook(getattr(instance, "teardown_method", None), method)

    return run


def register_namespace(
    suite: Suite, prefix: str, namespace: Mapping[str, Any]
) -> int:
    """Register every ``test_*`` function and ``Test*`` class method; return count.

    ``namespace`` is normally ``globals()`` of the test module.  Functions that
    take parameters (pytest fixtures) are rejected loudly rather than skipped,
    so a half-ported test cannot silently vanish from the suite.
    """
    count = 0
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and inspect.isfunction(obj):
            if inspect.signature(obj).parameters:
                raise TypeError(
                    f"{name} takes parameters; inline its fixtures or use parametrize()"
                )
            suite.add(f"{prefix}/{sanitize_test_id(name)}", _wrap(obj))
            count += 1
        elif name.startswith("Test") and inspect.isclass(obj):
            for method_name, method in list(vars(obj).items()):
                if not (method_name.startswith("test_") and inspect.isfunction(method)):
                    continue
                if len(inspect.signature(method).parameters) > 1:
                    raise TypeError(
                        f"{name}.{method_name} takes parameters; inline its fixtures"
                    )
                cls_id = sanitize_test_id(name)
                test_id = f"{prefix}/{cls_id}/{sanitize_test_id(method_name)}"
                suite.add(test_id, _wrap(_class_method_runner(obj, method_name)))
                count += 1
    return count
