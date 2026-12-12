"""Shared test-bootstrap registration and assertion helpers for chacha20-poly1305."""

from __future__ import annotations

from collections.abc import Callable, Iterable, Mapping
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
)

_FnT = TypeVar("_FnT", bound=Callable[..., None])


def assert_raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    fn: Callable[[], Any],
    match: str | None = None,
) -> None:
    """Assert that calling ``fn()`` raises ``exc_type``."""
    expect(fn).to_raise(exc_type, match)


def parametrize_cases(
    cases: Iterable[tuple[Any, ...]],
) -> Callable[[_FnT], _FnT]:
    """Attach a list of argument tuples for expansion by ``register_class_tests``."""
    case_list = list(cases)

    def _decorator(fn: _FnT) -> _FnT:
        fn._param_cases = case_list  # type: ignore[attr-defined]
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


def register_module_tests(
    suite: Suite, prefix: str, namespace: Mapping[str, Any]
) -> None:
    """Register all ``test_*`` functions from ``namespace`` under ``prefix``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))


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
