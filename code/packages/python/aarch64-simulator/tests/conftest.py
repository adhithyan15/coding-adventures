"""Shared test helpers for the AArch64 simulator test suite."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

from aarch64_simulator import AArch64Simulator, AArch64State


def run_from_current(sim: AArch64Simulator) -> tuple[AArch64State, int]:
    """
    Step `sim` until HALT or 100 000 steps, starting from its current state.

    Returns (final_state, step_count).  Used by tests that pre-configure
    registers before running — call sim.load() first (to zero memory), then
    set sim._state, then call this helper.
    """
    steps = 0
    max_steps = 100_000
    while steps < max_steps:
        trace = sim.step()
        steps += 1
        if trace.mnemonic.startswith("ERROR:"):
            break
        if sim.get_state().halted:
            break
    return sim.get_state(), steps


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Wrap a zero-arg assertion test into a TF01 HarnessVerdict callback."""

    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def register_module_tests(
    suite: Suite, prefix: str, namespace: dict[str, Any]
) -> None:
    """Register all zero-argument ``test_*`` functions from ``namespace``."""
    for name, obj in namespace.items():
        if name.startswith("test_") and callable(obj):
            suite.add(f"{prefix}/{name}", wrap_test(obj))
