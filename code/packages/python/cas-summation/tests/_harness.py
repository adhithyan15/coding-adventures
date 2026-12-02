"""Shared test-bootstrap registration and assertion helpers for cas-summation."""

from __future__ import annotations

from collections.abc import Callable, Iterable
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


def parametrize_cases(cases: Iterable[tuple[Any, ...]]) -> Callable[[Any], Any]:
    """Attach a list of argument tuples for expansion by ``register_class_tests``."""
    case_list = list(cases)

    def _decorator(fn: Any) -> Any:
        fn._param_cases = case_list
        return fn

    return _decorator


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument assertion test to a ``Suite`` test callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_class_tests(
    suite: Suite, prefix: str, classes: Iterable[type[object]]
) -> None:
    """Register all ``test_*`` methods from each class in ``classes``."""
    for cls in classes:
        cls_name = cls.__name__
        for name in sorted(dir(cls)):
            if not name.startswith("test_"):
                continue
            method_obj = getattr(cls, name)
            param_cases = getattr(method_obj, "_param_cases", None)
            if param_cases is None:

                def _make_fn(
                    _cls: type[object] = cls, _name: str = name
                ) -> Callable[[], None]:
                    def _call() -> None:
                        getattr(_cls(), _name)()

                    return _call

                suite.add(f"{prefix}/{cls_name}/{name}", wrap_test(_make_fn()))
            else:
                for idx, args in enumerate(param_cases):

                    def _make_param_fn(
                        _cls: type[object] = cls,
                        _name: str = name,
                        _args: tuple[Any, ...] = args,
                    ) -> Callable[[], None]:
                        def _call() -> None:
                            getattr(_cls(), _name)(*_args)

                        return _call

                    suite.add(
                        f"{prefix}/{cls_name}/{name}-{idx}", wrap_test(_make_param_fn())
                    )
