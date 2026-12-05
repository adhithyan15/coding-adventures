"""PF-046b acceptance tests for the HNL flip-flop executor."""

from __future__ import annotations

import pytest
from gate_netlist_format import (
    Direction,
    Instance,
    Module,
    Net,
    Netlist,
    NetSlice,
    Port,
)

from hardware_vm import HnlSimulator


def sl(net: str, bit: int = 0) -> NetSlice:
    return NetSlice(net, (bit,))


def mk(ports, nets, insts, top="t") -> Netlist:
    return Netlist(top=top, modules={top: Module(top, ports, nets, insts)})


def counter4() -> Netlist:
    """4-bit synchronous counter: 4 DFF_R + half-adder incrementer.

        c0 = 1;  d[i] = q[i] XOR c[i];  c[i+1] = q[i] AND c[i]
    """
    ports = [
        Port("clk", Direction.INPUT, 1),
        Port("rst", Direction.INPUT, 1),
        Port("q", Direction.OUTPUT, 4),
    ]
    nets = [Net("d", 4), Net("c", 5)]
    insts = [Instance("one", "CONST_1", {"Y": sl("c", 0)})]
    for i in range(4):
        insts += [
            Instance(f"sum{i}", "XOR2", {"A": sl("q", i), "B": sl("c", i), "Y": sl("d", i)}),
            Instance(f"cy{i}", "AND2", {"A": sl("q", i), "B": sl("c", i), "Y": sl("c", i + 1)}),
            Instance(
                f"ff{i}", "DFF_R",
                {"D": sl("d", i), "CLK": sl("clk"), "R": sl("rst"), "Q": sl("q", i)},
            ),
        ]
    return mk(ports, nets, insts, "counter4")


def run_counter(sim: HnlSimulator) -> list[int]:
    out = [sim.read("q")]
    for _ in range(20):
        sim.tick()
        out.append(sim.read("q"))
    return out


def test_counter_counts_and_wraps():
    sim = HnlSimulator(counter4())
    seq = run_counter(sim)
    print(seq)
    assert seq == [i % 16 for i in range(21)]


def test_counter_reset_mid_count():
    sim = HnlSimulator(counter4())
    for _ in range(7):
        sim.tick()
    assert sim.read("q") == 7
    sim.set_input("rst", 1)  # async: no clock needed
    assert sim.read("q") == 0
    sim.tick()  # D ignored while R=1
    assert sim.read("q") == 0
    sim.set_input("rst", 0)
    for expect in (1, 2, 3):
        sim.tick()
        assert sim.read("q") == expect


def test_json_round_trip_resimulates_identically():
    nl = counter4()
    again = Netlist.from_json_str(nl.to_json_str())
    assert again.to_dict() == nl.to_dict()
    assert run_counter(HnlSimulator(again)) == run_counter(HnlSimulator(nl))
    assert nl.validate().ok


def shift2() -> Netlist:
    ports = [
        Port("clk", Direction.INPUT, 1),
        Port("din", Direction.INPUT, 1),
        Port("b", Direction.OUTPUT, 1),
    ]
    insts = [
        Instance("A", "DFF", {"D": sl("din"), "CLK": sl("clk"), "Q": sl("a")}),
        Instance("B", "DFF", {"D": sl("a"), "CLK": sl("clk"), "Q": sl("b")}),
    ]
    return mk(ports, [Net("a", 1)], insts)


def test_shift_register_moves_one_stage_per_edge():
    sim = HnlSimulator(shift2())
    sim.set_input("din", 1)
    sim.set_input("clk", 1)  # edge 1: A takes 1, B must still see old A (0)
    assert (sim.read("a"), sim.read("b")) == (1, 0)
    sim.set_input("clk", 0)
    assert (sim.read("a"), sim.read("b")) == (1, 0)  # falling edge: nothing
    sim.set_input("clk", 1)  # edge 2
    assert (sim.read("a"), sim.read("b")) == (1, 1)


def test_d_changes_between_edges_do_not_leak():
    sim = HnlSimulator(shift2())
    sim.set_input("din", 1)
    assert sim.read("a") == 0  # D alone never moves Q
    sim.set_input("clk", 1)
    sim.set_input("din", 0)  # after the edge
    assert sim.read("a") == 1


def test_set_and_reset_priority():
    ports = [
        Port("clk", Direction.INPUT, 1),
        Port("r", Direction.INPUT, 1),
        Port("s", Direction.INPUT, 1),
        Port("q", Direction.OUTPUT, 1),
        Port("qs", Direction.OUTPUT, 1),
    ]
    insts = [
        Instance("z", "CONST_0", {"Y": sl("zero")}),
        Instance(
            "rs", "DFF_RS",
            {"D": sl("zero"), "CLK": sl("clk"), "R": sl("r"), "S": sl("s"), "Q": sl("q")},
        ),
        Instance(
            "sf", "DFF_S",
            {"D": sl("zero"), "CLK": sl("clk"), "S": sl("s"), "Q": sl("qs")},
        ),
    ]
    sim = HnlSimulator(mk(ports, [Net("zero", 1)], insts))
    sim.set_input("s", 1)
    assert (sim.read("q"), sim.read("qs")) == (1, 1)  # async set
    sim.tick()
    assert sim.read("q") == 1  # D=0 ignored while S=1
    sim.set_input("r", 1)
    assert sim.read("q") == 0  # reset beats set
    sim.set_input("s", 0)
    sim.set_input("r", 0)
    sim.tick()
    assert (sim.read("q"), sim.read("qs")) == (0, 0)


def test_combinational_cells_truth():
    ports = [Port("a", Direction.INPUT, 1), Port("b", Direction.INPUT, 1),
             Port("s", Direction.INPUT, 1)]
    outs = {
        "BUF": 1, "NOT": 1, "AND2": 2, "OR2": 2, "NAND2": 2, "NOR2": 2,
        "XOR2": 2, "XNOR2": 2, "AND3": 3, "OR3": 3, "NAND3": 3, "NOR3": 3,
        "XOR3": 3, "XNOR3": 3, "AND4": 4, "OR4": 4, "NAND4": 4, "NOR4": 4, "MUX2": 3,
    }
    nets, insts, ref = [], [], {}
    for cell, n in outs.items():
        nets.append(Net(f"y_{cell}", 1))
        pins = ["A", "B", "C", "D"][:n]
        conn = {p: sl("a" if i % 2 == 0 else "b") for i, p in enumerate(pins)}
        if cell == "MUX2":
            conn = {"A": sl("a"), "B": sl("b"), "S": sl("s")}
        conn["Y"] = sl(f"y_{cell}")
        insts.append(Instance(cell, cell, conn))
    sim = HnlSimulator(mk(ports, nets, insts))
    for a in (0, 1):
        for b in (0, 1):
            for s in (0, 1):
                sim.set_input("a", a)
                sim.set_input("b", b)
                sim.set_input("s", s)
                x3, x4 = a ^ b ^ a, a & b
                ref = {
                    "BUF": a, "NOT": 1 - a, "AND2": a & b, "OR2": a | b,
                    "NAND2": 1 - (a & b), "NOR2": 1 - (a | b), "XOR2": a ^ b,
                    "XNOR2": 1 - (a ^ b), "AND3": a & b & a, "OR3": a | b | a,
                    "NAND3": 1 - (a & b), "NOR3": 1 - (a | b), "XOR3": x3,
                    "XNOR3": 1 - x3, "AND4": x4, "OR4": a | b,
                    "NAND4": 1 - x4, "NOR4": 1 - (a | b),
                    "MUX2": b if s else a,
                }
                for cell, want in ref.items():
                    assert sim.read(f"y_{cell}") == want, (cell, a, b, s)


def test_combinational_loop_is_rejected():
    insts = [Instance("inv", "NOT", {"A": sl("x"), "Y": sl("x")})]
    with pytest.raises(RuntimeError, match="combinational loop"):
        HnlSimulator(mk([], [Net("x", 1)], insts))


def test_unsupported_cell_and_bad_names():
    insts = [Instance("l", "DLATCH", {"D": sl("x"), "EN": sl("x"), "Q": sl("y")})]
    with pytest.raises(NotImplementedError):
        HnlSimulator(mk([], [Net("x", 1), Net("y", 1)], insts))
    sim = HnlSimulator(shift2())
    with pytest.raises(KeyError):
        sim.set_input("b", 1)  # output port
    with pytest.raises(KeyError):
        sim.read("nope")
