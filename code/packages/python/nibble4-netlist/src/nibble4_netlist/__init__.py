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
from nibble4_netlist.pc import build_pc_netlist, program_counter
from nibble4_netlist.regfile import build_regfile_netlist, decoder, mux_tree, register_file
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
    "build_pc_netlist",
    "build_regfile_netlist",
    "decoder",
    "mux_tree",
    "program_counter",
    "register_file",
    "build_alu_netlist",
    "full_adder",
    "half_adder",
    "ripple_adder",
    "sig",
]
