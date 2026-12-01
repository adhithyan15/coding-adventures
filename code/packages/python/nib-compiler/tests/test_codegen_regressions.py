"""End-to-end regression tests for four Nib -> Intel 4004 code generation bugs.

Why these tests exist
---------------------------------------------------------------------------
An audit compiled small Nib programs and ran them on *both* 4004 simulators
(behavioural and gate-level).  The two simulators agreed with each other on
every program -- and several of the answers were wrong.  Two simulators that
agree only prove that the *hardware model* is consistent; they say nothing
about whether the *compiler* preserved the meaning of the source program.

So every test below carries an **oracle on the source semantics**: the
expected value is worked out by hand from the Nib program text ("3 == 3 is
true, so the then-arm runs"), never read back from a simulator.

The four bugs (all in the back end, ``ir-to-intel-4004-compiler``):

1. ``ADD`` ran without clearing carry first.  The 4004 computes
   ``ACC = ACC + Rn + carry``, so a carry left over from an earlier overflow
   leaked into the next, unrelated addition.  (``SUB`` has the mirror-image
   problem: it computes ``ACC + ~Rn + (1 - carry)``, so it needs carry *clear* as well.)
2. ``for`` loops never terminated: ``i < n`` was lowered with ``TCS``, which
   yields 9 or 10 (never 0), and the loop exits on 0.
3. ``==`` had inverted polarity: it produced 0 when the operands were equal.
4. ``&`` emitted an ``AND`` mnemonic that the 4004 does not have, so the
   assembler rejected the program.

Register layout used to read results back: ``v0`` is the constant zero,
``v1`` is scratch, and each ``let`` takes the next register in declaration
order, so the first variable lives in R2, the second in R3, and so on.

Programs deliberately use *named variables* as operands.  Two *literal*
operands in one expression (``2 +% 3``) hit a separate front-end issue (both
literals are loaded into the same scratch register); that is tracked
independently and is not what these tests are about.
"""

from __future__ import annotations

from collections.abc import Callable

import pytest
from intel4004_simulator import Intel4004Simulator
from intel_4004_packager import decode_hex

from nib_compiler import compile_source

_MAX_STEPS = 5_000

Runner = Callable[[str], list[int]]


def _binary(source: str) -> bytes:
    _, binary = decode_hex(compile_source(source).hex_text)
    return binary


def _run_behavioural(source: str) -> list[int]:
    """Run on the behavioural simulator; return the 16 registers."""
    result = Intel4004Simulator().execute(_binary(source), max_steps=_MAX_STEPS)
    assert result.halted, "program did not halt (infinite loop?)"
    return list(result.final_state.registers)


def _run_gatelevel(source: str) -> list[int]:
    """Run on the gate-level simulator; return the 16 registers."""
    gatelevel = pytest.importorskip("intel4004_gatelevel")
    cpu = gatelevel.Intel4004GateLevel()
    cpu.run(_binary(source), max_steps=_MAX_STEPS)
    assert cpu.halted, "program did not halt (infinite loop?)"
    return list(cpu.registers)


# Both simulators must give the *source-semantics* answer.
_RUNNERS = pytest.mark.parametrize(
    "run", [_run_behavioural, _run_gatelevel], ids=["behavioural", "gatelevel"]
)

R = {"x": 2, "y": 3, "a": 4, "p": 5, "q": 6, "b": 7}


# ---------------------------------------------------------------------------
# Bug 1: stale carry
# ---------------------------------------------------------------------------


@_RUNNERS
def test_wrapping_add_ignores_stale_carry(run: Runner) -> None:
    """15 +% 1 overflows (carry out); 2 +% 3 afterwards must still be 5."""
    source = """
fn main() {
    let x: u4 = 15;
    let y: u4 = 1;
    let a: u4 = x +% y;
    let p: u4 = 2;
    let q: u4 = 3;
    let b: u4 = p +% q;
}
"""
    regs = run(source)
    assert regs[R["a"]] == 0  # 15 + 1 wraps to 0
    assert regs[R["b"]] == 5  # not 6 (the stale carry)


@_RUNNERS
def test_plain_add_ignores_stale_carry(run: Runner) -> None:
    source = """
fn main() {
    let x: u4 = 15;
    let y: u4 = 1;
    let a: u4 = x +% y;
    let p: u4 = 4;
    let q: u4 = 4;
    let b: u4 = p + q;
}
"""
    assert run(source)[R["b"]] == 8


@_RUNNERS
def test_subtraction_ignores_stale_carry_and_borrow(run: Runner) -> None:
    """5 - 3 is 2 whether the previous operation set carry or not."""
    source = """
fn main() {
    let p: u4 = 5;
    let q: u4 = 3;
    let a: u4 = p - q;
    let x: u4 = 15;
    let y: u4 = 1;
    let b: u4 = x +% y;
    let r: u4 = p - q;
}
"""
    regs = run(source)
    assert regs[4] == 2  # a, first subtraction on a fresh machine
    assert regs[7] == 0  # b
    assert regs[8] == 2  # r, subtraction after an overflowing add


# ---------------------------------------------------------------------------
# Bug 2: for loops terminate
# ---------------------------------------------------------------------------


@_RUNNERS
def test_for_loop_runs_exactly_n_times_and_halts(run: Runner) -> None:
    source = """
fn main() {
    let n: u4 = 0;
    for i: u4 in 0..5 {
        n = n +% 1;
    }
}
"""
    assert run(source)[2] == 5


@_RUNNERS
def test_for_loop_with_empty_range_never_runs_body(run: Runner) -> None:
    source = """
fn main() {
    let n: u4 = 0;
    for i: u4 in 3..3 {
        n = n +% 1;
    }
}
"""
    assert run(source)[2] == 0


# ---------------------------------------------------------------------------
# Bug 3: == polarity
# ---------------------------------------------------------------------------


_EQ_TEMPLATE = """
fn main() {{
    let x: u4 = {x};
    let y: u4 = {y};
    let r: u4 = 0;
    if x == y {{
        r = 1;
    }} else {{
        r = 2;
    }}
}}
"""


@_RUNNERS
@pytest.mark.parametrize(
    ("x", "y", "expected"),
    [(3, 3, 1), (3, 4, 2), (0, 0, 1), (0, 15, 2), (15, 15, 1), (7, 0, 2)],
)
def test_equality_takes_then_arm_only_when_equal(
    run: Runner, x: int, y: int, expected: int
) -> None:
    regs = run(_EQ_TEMPLATE.format(x=x, y=y))
    assert regs[4] == expected


# ---------------------------------------------------------------------------
# Bug 4: & must assemble and compute the bitwise AND
# ---------------------------------------------------------------------------

_AND_TEMPLATE = """
fn main() {{
    let x: u4 = {x};
    let y: u4 = {y};
    let r: u4 = x & y;
}}
"""


@_RUNNERS
@pytest.mark.parametrize(
    ("x", "y"), [(12, 10), (15, 15), (0, 15), (5, 10), (9, 3), (1, 1)]
)
def test_bitwise_and_matches_python(run: Runner, x: int, y: int) -> None:
    assert run(_AND_TEMPLATE.format(x=x, y=y))[4] == (x & y)


def test_bitwise_and_exhaustive_on_behavioural_simulator() -> None:
    """All 256 operand pairs: the AND lowering is branch-free, so cheap to sweep."""
    for x in range(16):
        for y in range(16):
            got = _run_behavioural(_AND_TEMPLATE.format(x=x, y=y))[4]
            assert got == (x & y), (x, y)
