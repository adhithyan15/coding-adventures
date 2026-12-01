"""Nibble-4 netlist builders: HNL generators for the CPU blocks (PF-046c)."""

from nibble4_netlist.alu import (
    OP_ADD,
    OP_CMA,
    OP_IAC,
    OP_SUB,
    OP_TCS,
    alu,
    build_alu_netlist,
    full_adder,
    half_adder,
    ripple_adder,
)
from nibble4_netlist.builder import NetlistBuilder, OutputPort, sig
from nibble4_netlist.registers import build_acc_carry_netlist

__all__ = [
    "OP_ADD",
    "OP_CMA",
    "OP_IAC",
    "OP_SUB",
    "OP_TCS",
    "NetlistBuilder",
    "OutputPort",
    "alu",
    "build_acc_carry_netlist",
    "build_alu_netlist",
    "full_adder",
    "half_adder",
    "ripple_adder",
    "sig",
]
