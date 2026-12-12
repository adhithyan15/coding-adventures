"""Shared test-bootstrap registration, fixture, and assertion helpers."""

from __future__ import annotations

import inspect
from collections.abc import Callable, Mapping
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

from code_packager import CodeArtifact, Target


def assert_raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    fn: Callable[[], Any],
    match: str | None = None,
) -> BaseException:
    """Assert that calling ``fn()`` raises ``exc_type`` and return the exception."""
    try:
        fn()
    except exc_type as exc:
        if match is not None and match not in str(exc):
            raise AssertionError(
                f"expected {exc_type} matching {match!r}, got {exc!r}"
            ) from exc
        return exc
    raise AssertionError(f"expected {exc_type} to be raised, none raised")


def _build_fixtures() -> dict[str, Callable[[], Any]]:
    def nop_x86() -> bytes:
        return b"\x90"

    def small_code() -> bytes:
        return b"\x48\x31\xc0\xc3"

    def linux_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=small_code(),
            entry_point=0,
            target=Target.linux_x64(),
            symbol_table={"main": 0},
        )

    def windows_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=small_code(),
            entry_point=0,
            target=Target.windows_x64(),
        )

    def macos_arm64_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=small_code(),
            entry_point=0,
            target=Target.macos_arm64(),
        )

    def macos_x64_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=small_code(),
            entry_point=0,
            target=Target.macos_x64(),
        )

    def raw_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=b"\xd7\x01\xc0",
            entry_point=0,
            target=Target.raw(arch="i4004"),
        )

    def hex_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=b"\xd7\x01\xc0",
            entry_point=0,
            target=Target.intel_4004(),
        )

    def wasm_artifact() -> CodeArtifact:
        return CodeArtifact(
            native_bytes=b"\x41\x2a\x0b",
            entry_point=0,
            target=Target.wasm(),
        )

    return {
        "nop_x86": nop_x86,
        "small_code": small_code,
        "linux_artifact": linux_artifact,
        "windows_artifact": windows_artifact,
        "macos_arm64_artifact": macos_arm64_artifact,
        "macos_x64_artifact": macos_x64_artifact,
        "raw_artifact": raw_artifact,
        "hex_artifact": hex_artifact,
        "wasm_artifact": wasm_artifact,
    }


_FIXTURES = _build_fixtures()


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
    """Register all ``test_*`` functions and ``Test*`` methods from ``namespace``."""
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
        elif name.startswith("Test") and isinstance(obj, type):
            for method_name, method in list(obj.__dict__.items()):
                if not (method_name.startswith("test_") and callable(method)):
                    continue
                params = [
                    p
                    for p in inspect.signature(method).parameters
                    if p != "self"
                ]

                def _run_method(
                    cls: type[Any] = obj,
                    mname: str = method_name,
                    arg_names: list[str] = params,
                ) -> None:
                    inst = cls()
                    if hasattr(inst, "setup_method"):
                        inst.setup_method()
                    kwargs = {arg: _FIXTURES[arg]() for arg in arg_names}
                    getattr(inst, mname)(**kwargs)

                suite.add(f"{prefix}/{name}.{method_name}", wrap_test(_run_method))
