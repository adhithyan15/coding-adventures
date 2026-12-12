"""Shared test-bootstrap registration and assertion helpers for cas-solve."""

from __future__ import annotations

import inspect
from collections.abc import Callable, Iterable, Mapping
from contextlib import AbstractContextManager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


def assert_approx(
    actual: float,
    expected: float,
    *,
    rel: float = 1e-6,
    abs_tol: float = 1e-12,
) -> None:
    """Assert ``actual`` and ``expected`` match within relative/absolute tolerances."""
    tol = max(rel * max(abs(actual), abs(expected)), abs_tol)
    if abs(actual - expected) > tol:
        raise AssertionError(f"expected {expected!r} ± {tol!r}, got {actual!r}")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` test callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, Any]
) -> None:
    """Register all ``test_*`` functions from ``namespace`` under ``prefix``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))


def register_class_tests(
    suite: Suite,
    prefix: str,
    classes: Iterable[type[object]],
    fixtures: Mapping[str, Callable[[], AbstractContextManager[Any]]] | None = None,
) -> None:
    """Register all ``test_*`` methods from each class in ``classes``."""
    fixture_map = fixtures or {}
    for cls in classes:
        cls_name = cls.__name__
        for name in sorted(dir(cls)):
            if not name.startswith("test_"):
                continue
            method_obj = getattr(cls, name)
            params = [
                p for p in inspect.signature(method_obj).parameters if p != "self"
            ]

            def _make_fn(
                _cls: type[object] = cls,
                _name: str = name,
                _params: list[str] = params,
            ) -> Callable[[], None]:
                def _call() -> None:
                    inst = _cls()
                    setup = getattr(inst, "setup_method", None)
                    teardown = getattr(inst, "teardown_method", None)
                    if callable(setup):
                        setup()
                    try:
                        method = getattr(inst, _name)
                        if not _params:
                            method()
                            return
                        if len(_params) == 1 and _params[0] in fixture_map:
                            with fixture_map[_params[0]]() as val:
                                method(val)
                            return
                        raise AssertionError(f"unsupported fixture params {_params!r}")
                    finally:
                        if callable(teardown):
                            teardown()

                return _call

            suite.add(f"{prefix}/{cls_name}/{name}", wrap_test(_make_fn()))
