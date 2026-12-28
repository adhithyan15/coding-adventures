from __future__ import annotations

import asyncio
import inspect
from collections.abc import Callable, Coroutine
from typing import Any

from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

from forme_plugin_runner import CancellationError, StageError, define_stage
from forme_plugin_runner.stage import CancellationToken


async def test_define_stage_records_an_immutable_contract() -> None:
    @define_stage(
        name="@example/test",
        version="1.0.0",
        api_version=2,
        consumes="ContentNode",
        produces="ContentNode",
        capabilities=["storage:read"],
    )
    async def stage(value: object, _config: object, _ctx: object) -> object:
        return value

    assert stage.name == "@example/test"
    assert stage.capabilities == ("storage:read",)
    assert await stage.run({"ok": True}, {}, object()) == {"ok": True}


def test_stage_and_cancellation_errors_are_typed() -> None:
    error = StageError("BROKEN", "broken", fields={"line": 3})
    assert error.code == "BROKEN"
    assert error.fields == {"line": 3}
    token = CancellationToken()
    token.cancel("stop")
    with raises(CancellationError, match="stop"):
        token.throw_if_cancelled()


def _namespace_with_sync_tests() -> dict[str, Any]:
    """Return ``globals()`` with every ``async def test_*`` run to completion.

    ``register_namespace`` calls each test body and does not await it, so a bare
    coroutine function would "pass" without executing.  Each coroutine test is
    therefore wrapped in ``asyncio.run`` -- a fresh event loop per test, exactly
    what the per-test loop of the async plugin it replaces provided.
    """
    namespace = dict(globals())
    for name, obj in list(namespace.items()):
        if name.startswith("test_") and inspect.iscoroutinefunction(obj):
            namespace[name] = _run_sync(obj)
    return namespace


def _run_sync(test: Callable[[], Coroutine[Any, Any, None]]) -> Callable[[], None]:
    def run() -> None:
        asyncio.run(test())

    return run


def register_tests(suite: Suite) -> None:
    """Register all stage tests into ``suite``."""
    register_namespace(suite, "stage", _namespace_with_sync_tests())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
