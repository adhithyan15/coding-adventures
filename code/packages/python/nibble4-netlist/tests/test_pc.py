"""Program counter vs the oracle, at W=12 (exact) and W=8 (Tiny Tapeout, mod 256)."""

from __future__ import annotations

import random

import pytest
from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel.pc import ProgramCounter

from nibble4_netlist import build_pc_netlist

STEPS = 10_000


@pytest.mark.parametrize("width", [8, 12])
def test_valid_and_counts(width: int) -> None:
    nl = build_pc_netlist(width)
    assert_valid(nl)
    # W flops, W muxes, W xors, W-1 ands
    assert cell_counts(nl) == {
        "AND2": width - 1,
        "DFF_R": width,
        "MUX2": width,
        "XOR2": width,
    }


def test_directed_wrap_and_priority() -> None:
    sim = HnlSimulator(build_pc_netlist(8))
    sim.set_input("addr", 0xFF)
    sim.set_input("load", 1)
    sim.tick()
    assert sim.read("pc") == 0xFF
    sim.set_input("inc", 1)  # load beats inc
    sim.tick()
    assert sim.read("pc") == 0xFF
    sim.set_input("load", 0)
    sim.tick()
    assert sim.read("pc") == 0  # wraps modulo 256
    sim.set_input("inc", 0)
    sim.tick()
    assert sim.read("pc") == 0  # hold
    sim.set_input("load", 1)
    sim.tick()
    sim.set_input("rst", 1)
    assert sim.read("pc") == 0


@pytest.mark.parametrize("width", [8, 12])
def test_random_sequence_matches_oracle(width: int) -> None:
    rng = random.Random(0x0C + width)
    mask = (1 << width) - 1
    sim = HnlSimulator(build_pc_netlist(width))
    pc = ProgramCounter()
    for step in range(STEPS):
        if rng.random() < 0.01:
            sim.set_input("rst", 1)
            sim.set_input("rst", 0)
            pc.reset()
        load, inc = int(rng.random() < 0.15), int(rng.random() < 0.7)
        # bias addresses toward the all-ones edge so carries ripple fully
        addr = rng.choice((mask, mask - 1, rng.randrange(mask + 1)))
        sim.set_input("addr", addr)
        sim.set_input("load", load)
        sim.set_input("inc", inc)
        sim.tick()
        if load:
            pc.load(addr)
        elif inc:
            pc.increment()
        assert sim.read("pc") == pc.read() & mask, step
