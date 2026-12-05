"""Exhaustive decoder check: all 256 bytes against intel4004_gatelevel.decode."""

from __future__ import annotations

from _harness import parametrize
from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel.decoder import decode

from nibble4_netlist import ONE_HOT, build_decoder_netlist

ACCUM = {0x1: "clc", 0x2: "iac", 0x4: "cma", 0x9: "tcs"}
ALU_OP = {"add": 0, "sub": 1, "iac": 2, "cma": 3, "tcs": 4}


def expected(raw: int) -> str:
    """Which single one-hot output the oracle's fields imply (else 'nop')."""
    d = decode(raw)
    for name in ("hlt", "ldm", "ld", "xch", "add", "sub", "fim", "jcn", "jun", "jms", "bbl"):
        if getattr(d, f"is_{name}"):
            return name
    if d.is_accum and d.lower in ACCUM:
        return ACCUM[d.lower]
    return "nop"  # NOP itself and every unimplemented opcode


def test_valid_and_counts() -> None:
    nl = build_decoder_netlist()
    assert_valid(nl)
    assert nl.stats().total_cells == sum(cell_counts(nl).values()) == 43


@parametrize("raw", range(256))
def test_every_byte(raw: int) -> None:
    sim = _SIM
    sim.set_input("op", raw)
    want = expected(raw)
    got = [n for n in ONE_HOT if sim.read(n)]
    assert got == [want], (hex(raw), got, want)
    d = decode(raw)
    # two_byte: oracle's flag minus ISZ (unimplemented here -> one-byte NOP)
    assert sim.read("two_byte") == int(bool(d.is_two_byte) and not d.is_isz)
    alu = want in ALU_OP
    assert sim.read("use_alu") == int(alu)
    if alu:
        assert sim.read("alu_op") == ALU_OP[want]


_SIM = HnlSimulator(build_decoder_netlist())
