"""Exhaustive ALU equivalence against intel4004_gatelevel.GateALU (PF-046c)."""

from __future__ import annotations

import itertools

from _harness import parametrize
from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel import Intel4004GateLevel
from intel4004_gatelevel.alu import GateALU

from nibble4_netlist import (
    OP_ADD,
    OP_CMA,
    OP_IAC,
    OP_SUB,
    OP_TCS,
    build_alu_netlist,
)

ORACLE = GateALU()


def oracle(op: int, a: int, b: int, cy: int) -> tuple[int, int]:
    if op == OP_ADD:
        y, c = ORACLE.add(a, b, cy)
    elif op == OP_SUB:
        y, c = ORACLE.subtract(a, b, 0 if cy else 1)
    elif op == OP_IAC:
        y, c = ORACLE.increment(a)
    elif op == OP_CMA:
        return ORACLE.complement(a), cy  # carry untouched
    else:  # OP_TCS is checked against the full CPU below
        raise AssertionError
    return y, int(c)


def drive(sim: HnlSimulator, op: int, a: int, b: int, cy: int) -> tuple[int, int]:
    sim.set_input("op", op)
    sim.set_input("a", a)
    sim.set_input("b", b)
    sim.set_input("cy", cy)
    return sim.read("y"), sim.read("cout")


def test_netlist_is_valid() -> None:
    assert_valid(build_alu_netlist())


@parametrize("op", [OP_ADD, OP_SUB, OP_IAC, OP_CMA])
def test_exhaustive_against_gate_alu(op: int) -> None:
    sim = HnlSimulator(build_alu_netlist())
    for a, b, cy in itertools.product(range(16), range(16), range(2)):
        assert drive(sim, op, a, b, cy) == oracle(op, a, b, cy), (op, a, b, cy)


def test_tcs_against_cpu() -> None:
    sim = HnlSimulator(build_alu_netlist())
    for cy in (0, 1):
        cpu = Intel4004GateLevel()
        cpu.reset()
        cpu.load_program(bytes([0xFA if cy else 0xF1, 0xF9]))  # STC|CLC ; TCS
        cpu.step()
        cpu.step()
        for a, b in itertools.product(range(16), range(16)):
            assert drive(sim, OP_TCS, a, b, cy) == (cpu.accumulator, int(cpu.carry))
    # also the don't-care encodings 101, 110, 111 behave as TCS
    for op in (5, 6, 7):
        assert drive(sim, op, 3, 4, 1) == (10, 0)


def test_cell_counts() -> None:
    counts = cell_counts(build_alu_netlist())
    assert sum(counts.values()) == 55
