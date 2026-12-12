"""Deterministic smoke tests for xor-hidden-layer-demo."""

from __future__ import annotations

import io
from contextlib import redirect_stdout

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

from main import (
    format_row,
    run_graph_vm_success,
    run_hidden_success,
    run_linear_failure,
)


def _wrap(fn) -> object:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def test_format_row_rounds_and_formats_hidden() -> None:
    plain = format_row([0.0, 1.0], 1.0, 0.75)
    assert plain == "[0.0, 1.0] target=1.0 prediction=0.7500 rounded=1"
    with_hidden = format_row([0.0, 0.0], 0.0, 0.125, [0.11924, 0.99751])
    assert "rounded=0" in with_hidden
    assert "hidden=[0.1192, 0.9975]" in with_hidden


def test_linear_network_cannot_learn_xor() -> None:
    buf = io.StringIO()
    with redirect_stdout(buf):
        run_linear_failure()
    out = buf.getvalue()
    assert "No hidden layer after many runs:" in out
    assert "[0.0, 0.0] target=0.0" in out


def test_two_layer_network_solves_xor() -> None:
    buf = io.StringIO()
    with redirect_stdout(buf):
        run_hidden_success()
    out = buf.getvalue()
    assert "With one hidden layer:" in out
    assert "[0.0, 0.0] target=0.0" in out
    assert "rounded=0" in out
    assert "[0.0, 1.0] target=1.0" in out
    assert "rounded=1" in out


def test_graph_vm_solves_xor() -> None:
    buf = io.StringIO()
    with redirect_stdout(buf):
        run_graph_vm_success()
    out = buf.getvalue()
    assert "Graph API -> bytecode VM:" in out
    assert "[0.0, 0.0] target=0.0 prediction=0.0000 rounded=0" in out
    assert "[0.0, 1.0] target=1.0 prediction=1.0000 rounded=1" in out
    assert "[1.0, 0.0] target=1.0 prediction=1.0000 rounded=1" in out
    assert "[1.0, 1.0] target=0.0 prediction=0.0000 rounded=0" in out
    assert "bytecode instructions from the graph" in out


def register_tests(suite: Suite) -> None:
    """Register all xor-hidden-layer-demo tests into ``suite``."""
    for name, fn in list(globals().items()):
        if name.startswith("test_") and callable(fn):
            suite.add(f"test_xor_demo/{name}", _wrap(fn))
