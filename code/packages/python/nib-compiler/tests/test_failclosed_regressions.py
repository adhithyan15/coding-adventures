"""End-to-end regressions: expression temporaries and fail-closed code generation.

Why these tests exist
---------------------------------------------------------------------------
Two classes of silent miscompilation remained after the carry / compare / AND
fixes (see ``test_codegen_regressions.py``):

1. **Scratch-register reuse.**  Every literal and operator result lands in
   the scratch register ``v1``, so ``2 +% 3`` loaded both literals into ``v1``
   and computed ``3 + 3 = 6``.  The same clobbering hit ``(a +% 1) +% 2`` and
   ``~(a +% 1)``.
2. **Fail-open back end.**  ``!=``, ``>`` and ``AND_IMM`` with an unhandled
   mask were lowered to an assembly *comment*.  Comments assemble, so the
   program compiled, ran, and quietly did the wrong thing.  Also, ``<=`` and
   ``>=`` were lowered to the wrong strict comparison.

Each test has a *source-semantics oracle*: the expected value is computed from
the Nib program text (``2 + 3 = 5``), never read back from a simulator.

Register layout: ``v0`` is zero, ``v1`` is scratch, and each ``let`` takes the
next register in declaration order (first variable R2, second R3, ...).
"""

from __future__ import annotations

from collections.abc import Callable

import pytest
from compiler_ir import (
    IDGenerator,
    IrImmediate,
    IrInstruction,
    IrOp,
    IrProgram,
    IrRegister,
)
from intel4004_simulator import Intel4004Simulator
from intel_4004_assembler import assemble
from intel_4004_packager import decode_hex
from ir_to_intel_4004_compiler import IrToIntel4004Compiler

from nib_compiler import PackageError, compile_source

_MAX_STEPS = 5_000

Runner = Callable[[str], list[int]]


def _binary(source: str) -> bytes:
    _, binary = decode_hex(compile_source(source).hex_text)
    return binary


def _run_behavioural(source: str) -> list[int]:
    result = Intel4004Simulator().execute(_binary(source), max_steps=_MAX_STEPS)
    assert result.halted, "program did not halt"
    return list(result.final_state.registers)


def _run_gatelevel(source: str) -> list[int]:
    gatelevel = pytest.importorskip("intel4004_gatelevel")
    cpu = gatelevel.Intel4004GateLevel()
    cpu.run(_binary(source), max_steps=_MAX_STEPS)
    assert cpu.halted, "program did not halt"
    return list(cpu.registers)


_RUNNERS = pytest.mark.parametrize(
    "run", [_run_behavioural, _run_gatelevel], ids=["behavioural", "gatelevel"]
)


# ---------------------------------------------------------------------------
# 1. Two scratch-resident operands
# ---------------------------------------------------------------------------


@_RUNNERS
@pytest.mark.parametrize(
    ("expr", "expected"),
    [
        ("2 +% 3", 5),
        ("7 +% 8", 15),
        ("9 +% 9", 2),  # wraps: 18 mod 16
        ("1 +% 2 +% 3", 6),
        ("(1 +% 2) +% (3 +% 4)", 10),
        ("5 - 2", 3),
        ("9 - 4 - 2", 3),
        ("(6 +% 5) - (1 +% 1)", 9),
    ],
)
def test_two_literals_use_distinct_registers(
    run: Runner, expr: str, expected: int
) -> None:
    regs = run(f"fn main() {{ let r: u4 = {expr}; }}")
    assert regs[2] == expected


@_RUNNERS
def test_nested_expression_with_variable_operands(run: Runner) -> None:
    source = """
fn main() {
    let a: u4 = 4;
    let r: u4 = (a +% 1) +% 2;
    let s: u4 = (a +% 1) +% (a +% 2);
}
"""
    regs = run(source)
    assert regs[3] == 7
    assert regs[4] == 11


@_RUNNERS
def test_complement_of_a_scratch_result(run: Runner) -> None:
    """``~(a +% 1)``: the operand sits in v1, so the mask must not be loaded there."""
    source = """
fn main() {
    let a: u4 = 4;
    let r: u4 = ~(a +% 1);
}
"""
    assert run(source)[3] == 15 - 5


@_RUNNERS
def test_literal_comparisons_and_logic(run: Runner) -> None:
    source = """
fn main() {
    let a: bool = 1 < 2;
    let b: bool = 2 < 1;
    let c: bool = (1 < 2) && (3 > 2);
    let d: bool = (2 < 1) || (3 > 2);
}
"""
    regs = run(source)
    assert regs[2:6] == [1, 0, 1, 1]


# ---------------------------------------------------------------------------
# 2. !=, >, <=, >= (were comments / wrong comparisons)
# ---------------------------------------------------------------------------

_CMP_TEMPLATE = """
fn main() {{
    let x: u4 = {x};
    let y: u4 = {y};
    let r: u4 = 0;
    if x {op} y {{
        r = 1;
    }} else {{
        r = 2;
    }}
}}
"""

_ORACLE = {
    "!=": lambda x, y: x != y,
    ">": lambda x, y: x > y,
    "<=": lambda x, y: x <= y,
    ">=": lambda x, y: x >= y,
}


@pytest.mark.parametrize("op", list(_ORACLE))
def test_comparison_over_all_u4_pairs(op: str) -> None:
    """Exhaustive: all 256 (x, y) pairs on the behavioural simulator."""
    for x in range(16):
        for y in range(16):
            regs = _run_behavioural(_CMP_TEMPLATE.format(x=x, y=y, op=op))
            want = 1 if _ORACLE[op](x, y) else 2
            assert regs[4] == want, (x, op, y)


@_RUNNERS
@pytest.mark.parametrize("op", list(_ORACLE))
@pytest.mark.parametrize("x", [0, 3, 8, 15])
@pytest.mark.parametrize("y", [0, 3, 9, 15])
def test_comparison_on_both_simulators(run: Runner, op: str, x: int, y: int) -> None:
    want = 1 if _ORACLE[op](x, y) else 2
    assert run(_CMP_TEMPLATE.format(x=x, y=y, op=op))[4] == want


# ---------------------------------------------------------------------------
# 3. AND_IMM with an arbitrary mask (cannot be written in Nib: drive the IR)
# ---------------------------------------------------------------------------


def _run_and_imm(value: int, mask: int) -> int:
    ids = IDGenerator()
    prog = IrProgram(entry_label="_start")
    for op, operands in [
        (IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(value)]),
        (IrOp.AND_IMM, [IrRegister(3), IrRegister(2), IrImmediate(mask)]),
        (IrOp.HALT, []),
    ]:
        prog.add_instruction(IrInstruction(op, operands, id=ids.next()))
    binary = assemble(IrToIntel4004Compiler().compile(prog))
    result = Intel4004Simulator().execute(binary, max_steps=_MAX_STEPS)
    assert result.halted
    return result.final_state.registers[3]


@pytest.mark.parametrize("mask", [0, 1, 6, 9, 15, 0x1B, 255])
def test_and_imm_any_mask_matches_python(mask: int) -> None:
    for value in range(16):
        assert _run_and_imm(value, mask) == (value & mask & 0xF), (value, mask)


# ---------------------------------------------------------------------------
# 4. Unsupported constructs are compile-time errors, not silent wrong code
# ---------------------------------------------------------------------------


def test_saturating_add_is_rejected() -> None:
    with pytest.raises(PackageError) as info:
        compile_source("fn main() { let a: u4 = 15; let r: u4 = a +? 1; }")
    assert "saturating" in str(info.value)
