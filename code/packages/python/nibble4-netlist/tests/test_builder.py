"""NetlistBuilder behaviour: output aliasing, BUF fallback, error paths."""

from __future__ import annotations

from _harness import raises
from conftest import assert_valid, cell_counts
from hardware_vm import HnlSimulator

from nibble4_netlist import NetlistBuilder


def test_output_drive_renames_wire_without_buf() -> None:
    b = NetlistBuilder("t")
    x, y = b.input("x", 2)
    b.output("o").drive(b.and_(x, y))
    nl = b.finish()
    assert cell_counts(nl) == {"AND2": 1}
    assert nl.modules["t"].nets == []
    assert_valid(nl)


def test_passthrough_and_fanout_get_buf() -> None:
    b = NetlistBuilder("t")
    (x,) = b.input("x")
    n = b.not_(x)
    b.output("p").drive(x)  # input straight to output
    b.output("q", 2).drive([n, n])  # one wire to two output bits
    nl = b.finish()
    assert cell_counts(nl) == {"BUF": 2, "NOT": 1}
    assert_valid(nl)
    sim = HnlSimulator(nl)
    sim.set_input("x", 1)
    assert (sim.read("p"), sim.read("q")) == (1, 0)


def test_width_mismatch_and_duplicate_port() -> None:
    b = NetlistBuilder("t")
    b.input("x")
    with raises(ValueError):
        b.input("x")
    with raises(ValueError):
        b.output("o", 2).drive([b.const(0)])


def test_const_is_shared_and_mux_bus() -> None:
    b = NetlistBuilder("t")
    assert b.const(1) == b.const(1)
    s = b.input("s")[0]
    out = b.mux_bus([b.const(0)] * 2, [b.const(1)] * 2, s)
    b.output("o", 2).drive(out)
    sim = HnlSimulator(b.finish())
    sim.set_input("s", 1)
    assert sim.read("o") == 3


def test_fanout_buf_reads_the_renamed_wire() -> None:
    b = NetlistBuilder("t")
    (x,) = b.input("x")
    n = b.not_(x)
    b.output("p").drive(n)
    b.output("q").drive(n)  # second port on the same wire: BUF from the first
    sim = HnlSimulator(b.finish())
    sim.set_input("x", 0)
    assert (sim.read("p"), sim.read("q")) == (1, 1)
