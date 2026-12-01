"""Return stack vs HardwareStack: random push/pop sequences that overflow it."""

from __future__ import annotations

import random

import pytest
from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel.stack import HardwareStack

from nibble4_netlist import build_stack_netlist

STEPS = 10_000


@pytest.mark.parametrize("width", [8, 12])
def test_valid_and_counts(width: int) -> None:
    nl = build_stack_netlist(width)
    assert_valid(nl)
    counts = cell_counts(nl)
    assert counts["DFF_R"] == 3 * width + 2
    # 3W+2 flops + 3W+2 hold muxes + 2W read muxes + 2 NOT + 6 AND2
    assert nl.stats().total_cells == {8: 78, 12: 110}[width]


def test_directed_overflow_wraps() -> None:
    sim = HnlSimulator(build_stack_netlist(8))
    for a in (1, 2, 3, 4):  # fourth push overwrites the oldest (1)
        sim.set_input("din", a)
        sim.set_input("push", 1)
        sim.tick()
    sim.set_input("push", 0)
    sim.set_input("pop", 1)
    seen = []
    for _ in range(3):
        seen.append(sim.read("top"))
        sim.tick()
    assert seen == [4, 3, 2]
    assert sim.read("ptr") == 1  # 4 pushes leave ptr=1; 3 pops walk it 1->0->2->1


@pytest.mark.parametrize("width", [8, 12])
def test_random_sequence_matches_oracle(width: int) -> None:
    rng = random.Random(0x57AC + width)
    mask = (1 << width) - 1
    sim = HnlSimulator(build_stack_netlist(width))
    st = HardwareStack()
    for step in range(STEPS):
        if rng.random() < 0.01:
            sim.set_input("rst", 1)
            sim.set_input("rst", 0)
            st.reset()
        kind = rng.choice(("idle", "push", "push", "pop", "pop"))
        din = rng.randrange(mask + 1)
        sim.set_input("din", din)
        sim.set_input("push", int(kind == "push"))
        sim.set_input("pop", int(kind == "pop"))
        if kind == "pop":
            assert sim.read("top") == st.pop() & mask, step
            sim.tick()
        else:
            sim.tick()
            if kind == "push":
                st.push(din)
        assert sim.read("ptr") == st.depth, step
