"""Shared test-bootstrap helpers for virtual-dac."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import ExitStack, contextmanager
from inspect import signature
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
    *,
    ids: Sequence[str] | None = None,
) -> Callable[[_F], _F]:
    """Attach parameter sets to a test function or method for ``register_module``."""

    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",")]
            if isinstance(argnames, str)
            else list(argnames)
        )
        fn._param_spec = (names, list(argvalues), list(ids) if ids is not None else None)  # type: ignore[attr-defined]
        return fn

    return _decorator


def _sanitize_id(raw: object) -> str:
    text = re.sub(r"[^A-Za-z0-9._/-]+", "_", str(raw)).strip("_")
    return text or "case"


def _wrap_test(
    fn: Callable[..., None],
    extra_kwargs: dict[str, Any] | None = None,
) -> Callable[[Ctx], HarnessVerdict]:
    params = set(signature(fn).parameters)
    bound = dict(extra_kwargs or {})

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            with ExitStack() as stack:
                call_kwargs = dict(bound)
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
                if not (name.startswith("test_") and callable(member)):
                    continue
                spec = getattr(member, "_param_spec", None)
                if spec is not None:
                    names, values, ids = spec
                    for idx, raw_vals in enumerate(values):
                        if len(names) == 1:
                            kwargs = {names[0]: raw_vals}
                        else:
                            kwargs = dict(zip(names, raw_vals, strict=True))
                        suffix = (
                            ids[idx]
                            if ids is not None
                            else f"{idx}_{_sanitize_id(raw_vals)}"
                        )

                        def _run_param(
                            cls: type[Any] = obj,
                            method_name: str = name,
                            bound: dict[str, Any] = kwargs,
                        ) -> None:
                            getattr(cls(), method_name)(**bound)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}.{suffix}",
                            _wrap_test(_run_param),
                        )
                else:
                    pnames = tuple(
                        p.name
                        for p in signature(member).parameters.values()
                        if p.name != "self"
                    )
                    if pnames == ("monkeypatch",):

                        def _run_mp(
                            monkeypatch: MonkeyPatch,
                            cls: type[Any] = obj,
                            method_name: str = name,
                        ) -> None:
                            getattr(cls(), method_name)(monkeypatch)

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}",
                            _wrap_test(_run_mp),
                        )
                    elif not pnames:

                        def _run_plain(
                            cls: type[Any] = obj,
                            method_name: str = name,
                        ) -> None:
                            getattr(cls(), method_name)()

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}",
                            _wrap_test(_run_plain),
                        )
                    else:
                        raise ValueError(f"Unexpected method params: {pnames}")
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", _wrap_test(obj))
