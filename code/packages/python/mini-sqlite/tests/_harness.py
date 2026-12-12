"""Shared test-bootstrap helpers for mini-sqlite."""

from __future__ import annotations

import inspect
import re
import tempfile
from contextlib import ExitStack, contextmanager, suppress
from pathlib import Path
from typing import TYPE_CHECKING, Any, NoReturn

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator, Sequence


class SkipTest(Exception):
    """Signal that a test is intentionally skipped."""


class ExcInfo:
    """Minimal exception holder mirroring ``pytest.ExceptionInfo``."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


def skip(reason: str = "") -> NoReturn:
    """Raise ``SkipTest`` to skip the active test case."""
    raise SkipTest(reason)


def fail(msg: str = "") -> NoReturn:
    """Fail the active test case with ``AssertionError``."""
    raise AssertionError(msg or "test failed")


def fixture(fn: Callable[..., Any] | None = None) -> Any:
    """Minimal replacement for ``@pytest.fixture``."""
    if fn is not None:
        fn._is_fixture = True  # type: ignore[attr-defined]
        return fn

    def _decorator(inner: Callable[..., Any]) -> Callable[..., Any]:
        inner._is_fixture = True  # type: ignore[attr-defined]
        return inner

    return _decorator


def mark_skip(reason: str = "") -> Callable[[Any], Any]:
    """Minimal replacement for ``@pytest.mark.skip``."""

    def _decorator(obj: Any) -> Any:
        obj._skip_reason = reason or "skipped"
        return obj

    return _decorator


def parametrize(
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
    ids: Sequence[str] | None = None,
) -> Callable[[Any], Any]:
    """Minimal replacement for ``@pytest.mark.parametrize``."""
    if isinstance(argnames, str):
        names = [n.strip() for n in argnames.split(",") if n.strip()]
    else:
        names = list(argnames)

    def _decorator(obj: Any) -> Any:
        cases: list[tuple[str, dict[str, Any]]] = []
        for idx, raw_val in enumerate(argvalues):
            vals = (raw_val,) if len(names) == 1 else tuple(raw_val)
            raw_id = ids[idx] if ids is not None else str(idx)
            safe_id = re.sub(r"[^A-Za-z0-9._/-]", "_", raw_id) or str(idx)
            cases.append((safe_id, dict(zip(names, vals, strict=True))))
        obj._parametrize_cases = cases
        return obj

    return _decorator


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
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except SkipTest:
            return PASS
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _collect_fixtures(mod: Any) -> dict[str, Callable[[], Any]]:
    fixtures: dict[str, Callable[[], Any]] = {}
    for name, obj in mod.__dict__.items():
        if callable(obj) and getattr(obj, "_is_fixture", False):
            fixtures[name] = obj
    return fixtures


def _enter_fixture(stack: ExitStack, fn: Callable[[], Any]) -> Any:
    if inspect.isgeneratorfunction(fn):

        @contextmanager
        def _cm() -> Iterator[Any]:
            gen = fn()
            val = next(gen)
            try:
                yield val
            finally:
                with suppress(StopIteration):
                    next(gen)

        return stack.enter_context(_cm())
    return fn()


def _resolve_params(
    stack: ExitStack,
    param_names: list[str],
    fix_map: dict[str, Callable[[], Any]],
    extra_kwargs: dict[str, Any] | None = None,
) -> dict[str, Any]:
    kwargs: dict[str, Any] = {}
    provided = extra_kwargs or {}
    for name in param_names:
        if name in provided:
            kwargs[name] = provided[name]
        elif name == "tmp_path":
            tmp_dir = stack.enter_context(
                tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
            )
            kwargs[name] = Path(tmp_dir)
        elif name in fix_map:
            kwargs[name] = _enter_fixture(stack, fix_map[name])
        else:
            raise RuntimeError(f"Unknown test fixture parameter: {name!r}")
    return kwargs


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixtures = _collect_fixtures(mod)
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if not (name.startswith("test_") and callable(member)):
                    continue
                if getattr(member, "_skip_reason", None) is not None:
                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        lambda _ctx: PASS,
                    )
                    continue
                params = [
                    p
                    for p in inspect.signature(member).parameters
                    if p != "self"
                ]
                cases = getattr(member, "_parametrize_cases", None)
                if cases is not None:
                    for case_id, case_kwargs in cases:

                        def _call_param(
                            cls: type[Any] = obj,
                            method_name: str = name,
                            param_names: list[str] = params,
                            fix_map: dict[str, Callable[[], Any]] = fixtures,
                            extra: dict[str, Any] = case_kwargs,
                        ) -> None:
                            with ExitStack() as stack:
                                inst = cls()
                                setup = getattr(inst, "setup_method", None)
                                teardown = getattr(inst, "teardown_method", None)
                                if callable(setup):
                                    setup()
                                kwargs = _resolve_params(
                                    stack, param_names, fix_map, extra
                                )
                                try:
                                    getattr(inst, method_name)(**kwargs)
                                finally:
                                    if callable(teardown):
                                        teardown()

                        suite.add(
                            f"{mod_label}/{obj.__name__}.{name}.{case_id}",
                            wrap_test(_call_param),
                        )
                else:

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        param_names: list[str] = params,
                        fix_map: dict[str, Callable[[], Any]] = fixtures,
                    ) -> None:
                        with ExitStack() as stack:
                            inst = cls()
                            setup = getattr(inst, "setup_method", None)
                            teardown = getattr(inst, "teardown_method", None)
                            if callable(setup):
                                setup()
                            kwargs = _resolve_params(stack, param_names, fix_map)
                            try:
                                getattr(inst, method_name)(**kwargs)
                            finally:
                                if callable(teardown):
                                    teardown()

                    suite.add(
                        f"{mod_label}/{obj.__name__}.{name}",
                        wrap_test(_call),
                    )
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            if getattr(obj, "_skip_reason", None) is not None:
                suite.add(f"{mod_label}/{attr_name}", lambda _ctx: PASS)
                continue
            params = list(inspect.signature(obj).parameters)
            cases = getattr(obj, "_parametrize_cases", None)
            if cases is not None:
                for case_id, case_kwargs in cases:

                    def _call_fn_param(
                        fn: Callable[..., Any] = obj,
                        param_names: list[str] = params,
                        fix_map: dict[str, Callable[[], Any]] = fixtures,
                        extra: dict[str, Any] = case_kwargs,
                    ) -> None:
                        with ExitStack() as stack:
                            kwargs = _resolve_params(
                                stack, param_names, fix_map, extra
                            )
                            fn(**kwargs)

                    suite.add(
                        f"{mod_label}/{attr_name}.{case_id}",
                        wrap_test(_call_fn_param),
                    )
            else:

                def _call_fn(
                    fn: Callable[..., Any] = obj,
                    param_names: list[str] = params,
                    fix_map: dict[str, Callable[[], Any]] = fixtures,
                ) -> None:
                    with ExitStack() as stack:
                        kwargs = _resolve_params(stack, param_names, fix_map)
                        fn(**kwargs)

                suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
