"""Shared test-bootstrap helpers for ``zstd``."""

from __future__ import annotations

import itertools
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo:
    """Container holding the exception caught by ``raises``."""

    def __init__(self) -> None:
        self.value: Any = None


@contextmanager
def raises(
    expected: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[ExceptionInfo]:
    """Assert that the wrapped block raises ``expected``."""
    info = ExceptionInfo()
    try:
        yield info
    except expected as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {expected} to be raised")


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Iterable[Any],
    ids: Sequence[str] | Callable[[Any], str] | None = None,
) -> Callable[[Any], Any]:  # noqa: ANN401
    """Attach parameter sets to a test function or method."""
    names = (
        tuple(a.strip() for a in argnames.split(",") if a.strip())
        if isinstance(argnames, str)
        else tuple(argnames)
    )
    values = list(argvalues)

    def _decorator(fn: Any) -> Any:  # noqa: ANN401
        specs: list[
            tuple[
                tuple[str, ...],
                list[Any],
                Sequence[str] | Callable[[Any], str] | None,
            ]
        ] = list(getattr(fn, "_parametrize_specs", []))
        specs.insert(0, (names, values, ids))
        fn._parametrize_specs = specs
        return fn

    return _decorator


def wrap_test(fn: Callable[..., None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_callable(suite: Suite, base_id: str, fn: Any) -> None:  # noqa: ANN401
    specs = getattr(fn, "_parametrize_specs", None)
    if not specs:
        suite.add(base_id, wrap_test(fn))
        return
    option_lists: list[list[tuple[str, dict[str, Any]]]] = []
    for names, values, ids in specs:
        entries: list[tuple[str, dict[str, Any]]] = []
        for idx, val in enumerate(values):
            kwargs = (
                {names[0]: val}
                if len(names) == 1
                else dict(zip(names, val, strict=True))
            )
            if callable(ids):
                raw_label = str(ids(val))
            elif ids is not None:
                raw_label = ids[idx]
            else:
                raw_label = str(idx)
            label = re.sub(r"[^A-Za-z0-9._-]", "_", raw_label)
            entries.append((label, kwargs))
        option_lists.append(entries)
    for combo in itertools.product(*option_lists):
        merged: dict[str, Any] = {}
        labels: list[str] = []
        for label, kw in combo:
            labels.append(label)
            merged.update(kw)

        def _bound(f: Any = fn, kw: dict[str, Any] = merged) -> None:  # noqa: ANN401
            f(**kw)

        suite.add(f"{base_id}/{'-'.join(labels)}", wrap_test(_bound))


def register_module(suite: Suite, mod: Any) -> None:  # noqa: ANN401
    """Register every ``Test*`` method and ``test_*`` function in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    specs = getattr(member, "_parametrize_specs", None)

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        **kw: Any,  # noqa: ANN401
                    ) -> None:
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        if callable(setup):
                            setup()
                        try:
                            getattr(inst, method_name)(**kw)
                        finally:
                            teardown = getattr(inst, "teardown_method", None)
                            if callable(teardown):
                                teardown()

                    if specs is not None:
                        specs_attr = "_parametrize_specs"
                        setattr(_call, specs_attr, specs)
                    test_id = f"{mod_label}/{obj.__name__}.{name}"
                    _register_callable(suite, test_id, _call)
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            _register_callable(suite, f"{mod_label}/{attr_name}", obj)
