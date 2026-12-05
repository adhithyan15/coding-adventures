"""Shared test-bootstrap helpers for nibble4-netlist."""

from __future__ import annotations

import itertools
import re
from collections.abc import Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


class ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as exc_info``."""

    def __init__(self) -> None:
        self.value: Any = None


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
) -> Iterator[ExceptionInfo]:
    """Assert that the block raises ``exc_type``."""
    info = ExceptionInfo()
    try:
        yield info
    except exc_type as exc:
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Iterable[Any],
    ids: Sequence[str] | None = None,
) -> Callable[[Any], Any]:
    """Attach parameter sets to a test function for ``register_module``."""
    names = (
        tuple(a.strip() for a in argnames.split(",") if a.strip())
        if isinstance(argnames, str)
        else tuple(argnames)
    )
    values = list(argvalues)

    def _decorator(fn: Any) -> Any:
        specs: list[tuple[tuple[str, ...], list[Any], Sequence[str] | None]] = list(
            getattr(fn, "_parametrize_specs", [])
        )
        specs.insert(0, (names, values, ids))
        fn._parametrize_specs = specs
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


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if not (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            continue
        specs = getattr(obj, "_parametrize_specs", None)
        if not specs:
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
            continue
        option_lists: list[list[tuple[str, dict[str, Any]]]] = []
        for names, values, ids in specs:
            entries: list[tuple[str, dict[str, Any]]] = []
            for idx, val in enumerate(values):
                kwargs = (
                    {names[0]: val}
                    if len(names) == 1
                    else dict(zip(names, val, strict=True))
                )
                raw_label = ids[idx] if ids is not None else str(idx)
                label = re.sub(r"[^A-Za-z0-9._-]", "_", raw_label)
                entries.append((label, kwargs))
            option_lists.append(entries)
        for combo in itertools.product(*option_lists):
            merged: dict[str, Any] = {}
            labels: list[str] = []
            for label, kw in combo:
                labels.append(label)
                merged.update(kw)

            def _bound(f: Any = obj, kw: dict[str, Any] = merged) -> None:
                f(**kw)

            suite.add(f"{mod_label}/{attr_name}/{'-'.join(labels)}", wrap_test(_bound))
