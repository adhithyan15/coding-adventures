"""Sequential equivalence: accumulator + carry flag vs the oracle (PF-046c)."""

from __future__ import annotations

import random

from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel.registers import Accumulator, CarryFlag

from nibble4_netlist import build_acc_carry_netlist

STEPS = 10_000


def test_valid_and_counts() -> None:
    nl = build_acc_carry_netlist()
    assert_valid(nl)
    assert cell_counts(nl) == {"DFF_R": 5, "MUX2": 5}


def test_directed_hold_and_reset() -> None:
    sim = HnlSimulator(build_acc_carry_netlist())
    assert (sim.read("acc"), sim.read("cy")) == (0, 0)
    sim.set_input("acc_d", 9)
    sim.tick()  # we=0: nothing happens
    assert sim.read("acc") == 0
    sim.set_input("acc_we", 1)
    sim.set_input("cy_d", 1)
    sim.set_input("cy_we", 1)
    sim.tick()
    assert (sim.read("acc"), sim.read("cy")) == (9, 1)
    sim.set_input("acc_we", 0)
    sim.set_input("acc_d", 3)
    sim.tick()
    assert sim.read("acc") == 9  # held
    sim.set_input("rst", 1)  # asynchronous: no clock needed
    assert (sim.read("acc"), sim.read("cy")) == (0, 0)
    sim.set_input("rst", 0)


def test_random_sequence_matches_oracle() -> None:
    rng = random.Random(0xACC)
    sim = HnlSimulator(build_acc_carry_netlist())
    acc, cy = Accumulator(), CarryFlag()
    for step in range(STEPS):
        if rng.random() < 0.02:  # occasional reset
            sim.set_input("rst", 1)
            sim.set_input("rst", 0)
            acc.reset()
            cy.reset()
        d, we = rng.randrange(16), rng.randrange(2)
        cd, cwe = rng.randrange(2), rng.randrange(2)
        sim.set_input("acc_d", d)
        sim.set_input("acc_we", we)
        sim.set_input("cy_d", cd)
        sim.set_input("cy_we", cwe)
        sim.tick()
        if we:
            acc.write(d)
        if cwe:
            cy.write(bool(cd))
        assert sim.read("acc") == acc.read(), step
        assert sim.read("cy") == int(cy.read()), step
