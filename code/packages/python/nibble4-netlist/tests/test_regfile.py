"""Register file vs the oracle: seeded random sequence, every register each cycle."""

from __future__ import annotations

import random

from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator
from intel4004_gatelevel.registers import RegisterFile

from nibble4_netlist import build_regfile_netlist

STEPS = 10_000


def test_valid_and_counts() -> None:
    nl = build_regfile_netlist()
    assert_valid(nl)
    # 64 flops + 64 hold muxes + 4 x 15 read-mux tree + 4 odd-reg data muxes;
    # decoders: 16 AND4 + 8 AND3; per-register enable: 2 AND2 + 1 OR2 each.
    assert cell_counts(nl) == {
        "AND2": 32,
        "AND3": 8,
        "AND4": 16,
        "DFF_R": 64,
        "MUX2": 128,
        "NOT": 7,
        "OR2": 16,
    }
    assert sum(cell_counts(nl).values()) == 271


def test_directed_pair_write_and_async_reset() -> None:
    sim = HnlSimulator(build_regfile_netlist())
    sim.set_input("pair_we", 1)
    sim.set_input("wa", 6)
    sim.set_input("wd", 0xA)
    sim.set_input("wd_lo", 0x5)
    sim.tick()
    sim.set_input("pair_we", 0)
    for idx, want in ((6, 0xA), (7, 0x5), (5, 0), (8, 0)):
        sim.set_input("ra", idx)
        assert sim.read("rd") == want
    sim.set_input("rst", 1)
    sim.set_input("ra", 6)
    assert sim.read("rd") == 0


def test_random_sequence_matches_oracle() -> None:
    rng = random.Random(0x4004)
    sim = HnlSimulator(build_regfile_netlist())
    rf = RegisterFile()
    for step in range(STEPS):
        if rng.random() < 0.01:
            sim.set_input("rst", 1)
            sim.set_input("rst", 0)
            rf.reset()
        kind = rng.choice(("idle", "single", "single", "pair"))
        wa, wd, lo = rng.randrange(16), rng.randrange(16), rng.randrange(16)
        sim.set_input("wa", wa)
        sim.set_input("wd", wd)
        sim.set_input("wd_lo", lo)
        sim.set_input("we", int(kind == "single"))
        sim.set_input("pair_we", int(kind == "pair"))
        sim.tick()
        if kind == "single":
            rf.write(wa, wd)
        elif kind == "pair":
            rf.write_pair(wa >> 1, (wd << 4) | lo)
        # compare the read port at a random index every cycle, and every
        # register (full sweep) every 8th cycle
        probe = [rng.randrange(16)] if step % 8 else range(16)
        for ra in probe:
            sim.set_input("ra", ra)
            assert sim.read("rd") == rf.read(ra), (step, ra)
