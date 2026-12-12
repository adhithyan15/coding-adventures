"""Tests for tech-mapping."""

from __future__ import annotations

import itertools
from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from gate_netlist_format import (
    Direction,
    Instance,
    Level,
    Module,
    Net,
    Netlist,
    NetSlice,
    Port,
)

from tech_mapping import (
    DEFAULT_INVERTED_PINS,
    DEFAULT_MAP,
    TechMapper,
    map_to_stdcell,
    push_bubbles,
)


def make_simple_netlist() -> Netlist:
    """An AND2 + INV chain: a, b -> AND2.Y -> INV.A -> y."""
    m = Module(
        name="x",
        ports=[
            Port("a", Direction.INPUT, 1),
            Port("b", Direction.INPUT, 1),
            Port("y", Direction.OUTPUT, 1),
        ],
        nets=[Net("ab", 1)],
        instances=[
            Instance(
                name="u_and",
                cell_type="AND2",
                connections={
                    "A": NetSlice("a", (0,)),
                    "B": NetSlice("b", (0,)),
                    "Y": NetSlice("ab", (0,)),
                },
            ),
            Instance(
                name="u_inv",
                cell_type="NOT",
                connections={
                    "A": NetSlice("ab", (0,)),
                    "Y": NetSlice("y", (0,)),
                },
            ),
        ],
    )
    return Netlist(top="x", modules={"x": m}, level=Level.GENERIC)


# ---- Cell-type renaming ----


def test_map_renames_cells():
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    types = [i.cell_type for i in mapped.modules["x"].instances]
    assert "and2_1" in types
    assert "inv_1" in types


def test_map_changes_level():
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    assert mapped.level == Level.STDCELL


def test_map_preserves_top():
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    assert mapped.top == nl.top


def test_map_preserves_ports_and_nets():
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    assert len(mapped.modules["x"].ports) == 3
    assert len(mapped.modules["x"].nets) == 1


# ---- Pin remap ----


def test_pin_remap_y_to_x_for_combinational():
    """HNL `Y` -> Sky130 `X` for combinational cells."""
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    and_inst = next(i for i in mapped.modules["x"].instances if i.cell_type == "and2_1")
    assert "X" in and_inst.connections
    assert "Y" not in and_inst.connections


def test_pin_remap_y_kept_for_inverting():
    """HNL `Y` -> Sky130 `Y` for inverting cells (NOT, NAND, etc.)."""
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    inv_inst = next(i for i in mapped.modules["x"].instances if i.cell_type == "inv_1")
    assert "Y" in inv_inst.connections


# ---- Mapping report ----


def test_report_counts():
    nl = make_simple_netlist()
    _, report = map_to_stdcell(nl)
    assert report.cells_before == 2
    assert report.cells_after == 2
    assert report.unmapped == []


def test_unmapped_cells_pass_through():
    """A user-defined module type stays unchanged."""
    m = Module(
        name="top",
        instances=[
            Instance(
                name="u",
                cell_type="my_user_module",
                connections={},
            ),
        ],
    )
    nl = Netlist(top="top", modules={"top": m}, level=Level.GENERIC)
    mapped, report = map_to_stdcell(nl, strict=False)
    assert mapped.modules["top"].instances[0].cell_type == "my_user_module"
    assert "my_user_module" in report.unmapped


# ---- DEFAULT_MAP coverage ----


def test_default_map_covers_all_hnl_builtins():
    expected = {
        "BUF", "NOT", "AND2", "AND3", "AND4",
        "OR2", "OR3", "OR4",
        "NAND2", "NAND3", "NAND4",
        "NOR2", "NOR3", "NOR4",
        "XOR2", "XOR3", "XNOR2", "XNOR3",
        "MUX2", "DFF", "DFF_R", "DFF_S", "DFF_RS",
        "DLATCH", "TBUF", "CONST_0", "CONST_1",
    }
    assert expected.issubset(set(DEFAULT_MAP.keys()))


# ---- Custom mapping ----


def test_custom_cell_map():
    custom = {"AND2": ("custom_and", {"A": "in0", "B": "in1", "Y": "out"})}
    nl = make_simple_netlist()
    mapped, report = TechMapper(cell_map=custom).map(nl)
    and_inst = next(i for i in mapped.modules["x"].instances if i.name == "u_and")
    assert and_inst.cell_type == "custom_and"
    assert "in0" in and_inst.connections
    assert "out" in and_inst.connections
    # NOT was not in custom map; passes through as unmapped.
    assert "NOT" in report.unmapped


# ---- push_bubbles ----


def test_push_bubbles_cancels_inv_inv():
    """A -> INV -> INV -> Y should reduce to A -> Y (both INVs gone)."""
    m = Module(
        name="x",
        ports=[
            Port("a", Direction.INPUT, 1),
            Port("y", Direction.OUTPUT, 1),
        ],
        nets=[Net("mid", 1), Net("yy", 1)],
        instances=[
            Instance(
                name="u_inv1",
                cell_type="inv_1",
                connections={
                    "A": NetSlice("a", (0,)),
                    "Y": NetSlice("mid", (0,)),
                },
            ),
            Instance(
                name="u_inv2",
                cell_type="inv_1",
                connections={
                    "A": NetSlice("mid", (0,)),
                    "Y": NetSlice("yy", (0,)),
                },
            ),
            # A consumer of inv2's output, reading net "y"
            Instance(
                name="u_consumer",
                cell_type="buf_1",
                connections={
                    "A": NetSlice("yy", (0,)),
                    "X": NetSlice("y", (0,)),
                },
            ),
        ],
    )
    nl = Netlist(top="x", modules={"x": m}, level=Level.STDCELL)
    optimized, count = push_bubbles(nl)
    # Both INVs cancelled
    inv_count = sum(1 for i in optimized.modules["x"].instances if i.cell_type == "inv_1")
    assert inv_count == 0
    assert count == 1
    # ...and the consumer now reads the original input directly.
    buf = next(i for i in optimized.modules["x"].instances if i.name == "u_consumer")
    assert buf.connections["A"].net == "a"


def test_push_bubbles_no_cancellation():
    """A single INV shouldn't cancel."""
    m = Module(
        name="x",
        ports=[
            Port("a", Direction.INPUT, 1),
            Port("y", Direction.OUTPUT, 1),
        ],
        instances=[
            Instance(
                name="u_inv",
                cell_type="inv_1",
                connections={
                    "A": NetSlice("a", (0,)),
                    "Y": NetSlice("y", (0,)),
                },
            ),
        ],
    )
    nl = Netlist(top="x", modules={"x": m}, level=Level.STDCELL)
    _, count = push_bubbles(nl)
    assert count == 0


def test_push_bubbles_preserves_other_cells():
    """Non-INV cells are untouched."""
    nl = make_simple_netlist()
    mapped, _ = map_to_stdcell(nl)
    optimized, _ = push_bubbles(mapped)
    types = {i.cell_type for i in optimized.modules["x"].instances}
    # AND2 still there
    assert "and2_1" in types


# ---- 4-bit-adder smoke ----


def test_4bit_adder_mapping_smoke():
    """Synthesized adder has 8 XOR2 + 8 AND2 + 4 OR2 cells; verify mapping
    rewrites all of them."""
    m = Module(
        name="adder4",
        ports=[
            Port("a", Direction.INPUT, 4),
            Port("b", Direction.INPUT, 4),
            Port("sum", Direction.OUTPUT, 4),
            Port("cout", Direction.OUTPUT, 1),
        ],
        instances=[
            *[Instance(
                f"x{i}", "XOR2",
                {"A": NetSlice("a", (i % 4,)), "B": NetSlice("b", (i % 4,)),
                 "Y": NetSlice(f"xo{i}", (0,))},
            ) for i in range(8)],
            *[Instance(
                f"a{i}", "AND2",
                {"A": NetSlice("a", (i % 4,)), "B": NetSlice("b", (i % 4,)),
                 "Y": NetSlice(f"ao{i}", (0,))},
            ) for i in range(8)],
            *[Instance(
                f"o{i}", "OR2",
                {"A": NetSlice("a", (i,)), "B": NetSlice("b", (i,)),
                 "Y": NetSlice(f"oo{i}", (0,))},
            ) for i in range(4)],
            # A real consumer so the port bits are driven.
            Instance("s", "BUF", {"A": NetSlice("xo0", (0,)), "Y": NetSlice("sum", (0,))}),
            Instance("c", "BUF", {"A": NetSlice("ao0", (0,)), "Y": NetSlice("cout", (0,))}),
            *[Instance(f"sb{i}", "BUF", {"A": NetSlice("xo1", (0,)), "Y": NetSlice("sum", (i,))})
              for i in (1, 2, 3)],
        ],
        nets=[Net(f"xo{i}", 1) for i in range(8)] + [Net(f"ao{i}", 1) for i in range(8)]
        + [Net(f"oo{i}", 1) for i in range(4)],
    )
    nl = Netlist(top="adder4", modules={"adder4": m}, level=Level.GENERIC)

    mapped, report = map_to_stdcell(nl)
    types = [i.cell_type for i in mapped.modules["adder4"].instances]
    assert sum(1 for t in types if t == "xor2_1") == 8
    assert sum(1 for t in types if t == "and2_1") == 8
    assert sum(1 for t in types if t == "or2_1") == 4
    assert mapped.level == Level.STDCELL
    assert report.unmapped == []

# ---- Polarity: reference evaluation of generic vs mapped netlists ----
#
# HNL control pins (R, S, OE) are ACTIVE-HIGH; the Sky130 cells they land on
# (RESET_B, SET_B, TE_B) are ACTIVE-LOW.  A mapper that only renames pins
# leaves every flop in reset.  These tests do not look at pin names to decide
# what is right: they give each cell (generic and Sky130) a tiny *behavioural*
# model and demand that the mapped netlist computes the same function as the
# generic one for every input combination.

Z = "Z"  # high-impedance


def _generic_cell(cell: str, pins: dict[str, Any], q: int) -> dict[str, Any]:
    """Behaviour of the HNL built-ins used below (spec: gate-netlist-format.md)."""
    if cell == "NOT":
        return {"Y": 1 - pins["A"]}
    if cell == "BUF":
        return {"Y": pins["A"]}
    if cell == "DFF_R":
        return {"Q": 0 if pins["R"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "DFF_S":
        return {"Q": 1 if pins["S"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "DFF_RS":  # R has priority over S
        if pins["R"]:
            return {"Q": 0}
        return {"Q": 1 if pins["S"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "TBUF":
        return {"Y": pins["A"] if pins["OE"] else Z}
    raise AssertionError(cell)


def _sky130_cell(cell: str, pins: dict[str, Any], q: int) -> dict[str, Any]:
    """Behaviour of the Sky130 cells, from the liberty pin semantics.

    "CLK" here stands for "a rising edge happened this step".
    RESET_B / SET_B / TE_B are active-LOW.  dfsrtp: reset wins over set.
    """
    if cell == "inv_1":
        return {"Y": 1 - pins["A"]}
    if cell == "dfrtp_1":
        return {"Q": 0 if not pins["RESET_B"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "dfstp_1":
        return {"Q": 1 if not pins["SET_B"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "dfsrtp_1":
        if not pins["RESET_B"]:
            return {"Q": 0}
        return {"Q": 1 if not pins["SET_B"] else (pins["D"] if pins["CLK"] else q)}
    if cell == "ebufn_1":
        return {"Z": pins["A"] if not pins["TE_B"] else Z}
    raise AssertionError(cell)


_OUT_PINS = {"Y", "X", "Q", "Z"}


def _evaluate(mod: Module, model, inputs: dict[str, int], q: int) -> dict[str, Any]:
    """Resolve every net of ``mod`` for one step; returns {net: value}."""
    nets: dict[str, Any] = dict(inputs)
    pending = list(mod.instances)
    while pending:
        progressed = False
        for inst in list(pending):
            ins = {p: nets.get(s.net) for p, s in inst.connections.items() if p not in _OUT_PINS}
            if any(v is None for v in ins.values()):
                continue
            outs = model(inst.cell_type, ins, q)
            for p, v in outs.items():
                nets[inst.connections[p].net] = v
            pending.remove(inst)
            progressed = True
        assert progressed, "netlist has an undriven or cyclic net"
    return nets


def _control_netlist(cell: str, ctrl: list[str], out_pin: str) -> Netlist:
    ports = [Port("d", Direction.INPUT, 1), Port("clk", Direction.INPUT, 1)]
    ports += [Port(c.lower(), Direction.INPUT, 1) for c in ctrl]
    ports.append(Port("q", Direction.OUTPUT, 1))
    conns = {"CLK": NetSlice("clk", (0,))}
    if cell == "TBUF":
        conns = {"A": NetSlice("d", (0,))}
    else:
        conns["D"] = NetSlice("d", (0,))
    for c in ctrl:
        conns[c] = NetSlice(c.lower(), (0,))
    conns[out_pin] = NetSlice("q", (0,))
    m = Module(name="m", ports=ports, instances=[Instance("u", cell, conns)])
    return Netlist(top="m", modules={"m": m}, level=Level.GENERIC)


def _assert_equivalent(cell: str, ctrl: list[str], out_pin: str) -> None:
    generic = _control_netlist(cell, ctrl, out_pin)
    mapped, _ = map_to_stdcell(generic)
    names = ["d", "clk"] + [c.lower() for c in ctrl]
    for q in (0, 1):
        for vals in itertools.product((0, 1), repeat=len(names)):
            ins = dict(zip(names, vals, strict=True))
            g = _evaluate(generic.modules["m"], _generic_cell, ins, q)["q"]
            m = _evaluate(mapped.modules["m"], _sky130_cell, ins, q)["q"]
            assert g == m, f"{cell}: inputs={ins} q0={q}: generic={g} mapped={m}"


def test_dff_r_equivalent_to_generic():
    _assert_equivalent("DFF_R", ["R"], "Q")


def test_dff_s_equivalent_to_generic():
    _assert_equivalent("DFF_S", ["S"], "Q")


def test_dff_rs_equivalent_to_generic():
    _assert_equivalent("DFF_RS", ["R", "S"], "Q")


def test_tbuf_equivalent_to_generic():
    _assert_equivalent("TBUF", ["OE"], "Y")


def _insts(nl: Netlist, cell: str) -> list[Instance]:
    return [i for i in nl.modules["m"].instances if i.cell_type == cell]


def test_dff_r_routes_r_through_exactly_one_inverter():
    mapped, report = map_to_stdcell(_control_netlist("DFF_R", ["R"], "Q"))
    invs = _insts(mapped, "inv_1")
    assert len(invs) == 1
    assert invs[0].connections["A"].net == "r"
    flop = _insts(mapped, "dfrtp_1")[0]
    assert flop.connections["RESET_B"] == invs[0].connections["Y"]
    assert flop.connections["RESET_B"].net != "r"
    assert report.polarity_inverters == 1


def _assert_nets_declared(nl: Netlist) -> None:
    """Every net an instance touches must be a declared net or a port."""
    for mod in nl.modules.values():
        known = {n.name for n in mod.nets} | {p.name for p in mod.ports}
        for inst in mod.instances:
            for pin, sl in inst.connections.items():
                assert sl.net in known, f"{inst.name}.{pin} uses undeclared net {sl.net}"


def test_polarity_inverter_net_is_declared():
    mapped, _ = map_to_stdcell(_control_netlist("DFF_RS", ["R", "S"], "Q"))
    mod = mapped.modules["m"]
    declared = {n.name for n in mod.nets}
    for inv in _insts(mapped, "inv_1"):
        assert inv.connections["Y"].net in declared
    assert len(_insts(mapped, "inv_1")) == 2
    _assert_nets_declared(mapped)


def test_inverter_shared_across_fanout():
    """One reset net feeding many flops gets ONE inverter, not one per flop."""
    ports = [Port("clk", Direction.INPUT, 1), Port("rst", Direction.INPUT, 1)]
    insts = []
    for i in range(4):
        ports += [Port(f"d{i}", Direction.INPUT, 1), Port(f"q{i}", Direction.OUTPUT, 1)]
        insts.append(Instance(f"ff{i}", "DFF_R", {
            "D": NetSlice(f"d{i}", (0,)), "CLK": NetSlice("clk", (0,)),
            "R": NetSlice("rst", (0,)), "Q": NetSlice(f"q{i}", (0,)),
        }))
    nl = Netlist(top="m", modules={"m": Module("m", ports, [], insts)}, level=Level.GENERIC)
    mapped, report = map_to_stdcell(nl)
    assert len(_insts(mapped, "inv_1")) == 1
    assert report.polarity_inverters == 1
    reset_nets = {f.connections["RESET_B"].net for f in _insts(mapped, "dfrtp_1")}
    assert len(reset_nets) == 1
    _assert_nets_declared(mapped)


def test_polarity_inverter_name_and_net_do_not_collide():
    nl = _control_netlist("DFF_R", ["R"], "Q")
    m = nl.modules["m"]
    m.nets.append(Net("r_0_n", 1))
    m.instances.append(Instance("pol_inv_0", "NOT", {
        "A": NetSlice("d", (0,)), "Y": NetSlice("r_0_n", (0,))}))
    mapped, _ = map_to_stdcell(nl)
    names = [i.name for i in mapped.modules["m"].instances]
    assert len(names) == len(set(names))
    nets = [n.name for n in mapped.modules["m"].nets]
    assert len(nets) == len(set(nets))


def test_report_counts_include_polarity_inverters():
    mapped, report = map_to_stdcell(_control_netlist("DFF_RS", ["R", "S"], "Q"))
    assert report.cells_before == 1
    assert report.cells_after == 3  # flop + two polarity inverters
    assert report.polarity_inverters == 2


def test_custom_cell_map_without_polarity_info_inserts_nothing():
    mapper = TechMapper(cell_map=dict(DEFAULT_MAP), inverted_pins={})
    mapped, report = mapper.map(_control_netlist("DFF_R", ["R"], "Q"))
    assert report.polarity_inverters == 0
    assert not _insts(mapped, "inv_1")


def test_multibit_inverted_pin_is_rejected():
    nl = _control_netlist("DFF_R", ["R"], "Q")
    nl.modules["m"].instances[0].connections["R"] = NetSlice("r", (0, 1))
    try:
        map_to_stdcell(nl)
    except ValueError:
        return
    raise AssertionError("expected ValueError")


# ---- Polarity inverter x bubble pushing ----


def test_bubble_push_cancels_polarity_inverter_with_driving_inverter():
    """NOT driving R: NOT + polarity inverter cancel, so RESET_B = the source."""
    ports = [Port("d", Direction.INPUT, 1), Port("clk", Direction.INPUT, 1),
             Port("rn", Direction.INPUT, 1), Port("q", Direction.OUTPUT, 1)]
    insts = [
        Instance("u_not", "NOT", {"A": NetSlice("rn", (0,)), "Y": NetSlice("r", (0,))}),
        Instance("ff", "DFF_R", {"D": NetSlice("d", (0,)), "CLK": NetSlice("clk", (0,)),
                                 "R": NetSlice("r", (0,)), "Q": NetSlice("q", (0,))}),
    ]
    nl = Netlist("m", {"m": Module("m", ports, [Net("r", 1)], insts)}, Level.GENERIC)
    mapped, _ = map_to_stdcell(nl)
    assert len(_insts(mapped, "inv_1")) == 2
    opt, n = push_bubbles(mapped)
    assert n == 1
    assert not _insts(opt, "inv_1")
    assert _insts(opt, "dfrtp_1")[0].connections["RESET_B"].net == "rn"


def test_bubble_push_keeps_polarity_inverter_when_driver_is_shared():
    """If the driving inverter's output also feeds other logic, it must stay."""
    ports = [Port("d", Direction.INPUT, 1), Port("clk", Direction.INPUT, 1),
             Port("rn", Direction.INPUT, 1), Port("q", Direction.OUTPUT, 1),
             Port("o", Direction.OUTPUT, 1)]
    insts = [
        Instance("u_not", "NOT", {"A": NetSlice("rn", (0,)), "Y": NetSlice("r", (0,))}),
        Instance("u_buf", "BUF", {"A": NetSlice("r", (0,)), "Y": NetSlice("o", (0,))}),
        Instance("ff", "DFF_R", {"D": NetSlice("d", (0,)), "CLK": NetSlice("clk", (0,)),
                                 "R": NetSlice("r", (0,)), "Q": NetSlice("q", (0,))}),
    ]
    nl = Netlist("m", {"m": Module("m", ports, [Net("r", 1)], insts)}, Level.GENERIC)
    mapped, _ = map_to_stdcell(nl)
    opt, n = push_bubbles(mapped)
    assert n == 0
    assert len(_insts(opt, "inv_1")) == 2
    for q in (0, 1):
        for vals in itertools.product((0, 1), repeat=4):
            ins = dict(zip(["d", "clk", "rn"], vals[:3], strict=True))
            g = _evaluate(nl.modules["m"], _generic_cell, ins, q)
            o = _evaluate(opt.modules["m"], _sky_with_buf, ins, q)
            assert g["q"] == o["q"] and g["o"] == o["o"]


def _sky_with_buf(cell: str, pins: dict[str, Any], q: int) -> dict[str, Any]:
    if cell == "buf_1":
        return {"X": pins["A"]}
    return _sky130_cell(cell, pins, q)


def test_bubble_push_never_removes_port_driver():
    """An INV pair whose output IS a module port must not be cancelled: the
    port would lose its driver."""
    ports = [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)]
    insts = [
        Instance("i1", "inv_1", {"A": NetSlice("a", (0,)), "Y": NetSlice("mid", (0,))}),
        Instance("i2", "inv_1", {"A": NetSlice("mid", (0,)), "Y": NetSlice("y", (0,))}),
    ]
    nl = Netlist("m", {"m": Module("m", ports, [Net("mid", 1)], insts)}, Level.STDCELL)
    opt, n = push_bubbles(nl)
    assert n == 0
    assert len(_insts(opt, "inv_1")) == 2


# ---- Pin-name audit against Sky130 liberty ----


def test_sky130_pin_names_audit():
    """Pins checked against sky130_fd_sc_hd liberty: xnor3 output is X (unlike
    xnor2 -> Y); mux2: S=1 selects A1; dlxtp: GATE is active-high; conb: HI/LO."""
    assert DEFAULT_MAP["XNOR3"][1]["Y"] == "X"
    assert DEFAULT_MAP["XNOR2"][1]["Y"] == "Y"
    assert DEFAULT_MAP["MUX2"][1] == {"A": "A0", "B": "A1", "S": "S", "Y": "X"}
    assert DEFAULT_MAP["DLATCH"][1]["EN"] == "GATE"
    assert DEFAULT_MAP["CONST_0"][1]["Y"] == "LO"
    assert DEFAULT_MAP["CONST_1"][1]["Y"] == "HI"
    assert "DLATCH" not in DEFAULT_INVERTED_PINS


# ---- Hardening: performance, fail-closed bubble pushing, input validation ----


def _inv(name: str, a: NetSlice, y: NetSlice) -> Instance:
    return Instance(name, "inv_1", {"A": a, "Y": y})


def _sl(net: str, bit: int = 0) -> NetSlice:
    return NetSlice(net, (bit,))


def _chain(n: int, out_net: str = "w") -> Module:
    """in -> n inverters -> out_net (an internal net read by a BUF -> y)."""
    nets = [Net(f"c{i}", 1) for i in range(1, n)] + [Net(out_net, 1)]
    insts = []
    for i in range(n):
        src = _sl("a") if i == 0 else _sl(f"c{i}")
        dst = _sl(out_net) if i == n - 1 else _sl(f"c{i + 1}")
        insts.append(_inv(f"i{i}", src, dst))
    insts.append(Instance("b", "buf_1", {"A": _sl(out_net), "X": _sl("y")}))
    ports = [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)]
    return Module("m", ports, nets, insts)


def test_long_inverter_chain_is_linear_time():
    import time

    for n, remaining in ((20000, 0), (20001, 1)):
        nl = Netlist("m", {"m": _chain(n)}, Level.STDCELL)
        t0 = time.time()
        opt, pairs = push_bubbles(nl)
        assert time.time() - t0 < 5.0
        assert pairs == n // 2
        assert len(_insts(opt, "inv_1")) == remaining


def test_chain_parity_rewires_consumer():
    opt, _ = push_bubbles(Netlist("m", {"m": _chain(4)}, Level.STDCELL))
    assert _insts(opt, "buf_1")[0].connections["A"].net == "a"
    opt, _ = push_bubbles(Netlist("m", {"m": _chain(3)}, Level.STDCELL))
    (inv,) = _insts(opt, "inv_1")
    assert inv.connections["A"].net == "a"
    assert _insts(opt, "buf_1")[0].connections["A"] == inv.connections["Y"]


def test_many_polarity_inverters_are_fast():
    import time

    ports = [Port("clk", Direction.INPUT, 1), Port("d", Direction.INPUT, 1)]
    nets, insts = [], []
    for i in range(3000):
        nets.append(Net(f"r{i}", 1))
        nets.append(Net(f"q{i}", 1))
        insts.append(Instance(f"f{i}", "DFF_R", {
            "D": _sl("d"), "CLK": _sl("clk"), "R": _sl(f"r{i}"), "Q": _sl(f"q{i}")}))
        insts.append(Instance(f"s{i}", "BUF", {"A": _sl(f"q{i}"), "Y": _sl(f"r{i}")}))
    # (nets r{i} are driven by the BUFs; flops read them as reset)
    nl = Netlist("m", {"m": Module("m", ports, nets, insts)}, Level.GENERIC)
    t0 = time.time()
    _, report = map_to_stdcell(nl)
    assert time.time() - t0 < 5.0
    assert report.polarity_inverters == 3000


def _pb(insts: list[Instance], nets: list[str], extra_ports: list[Port] | None = None):
    ports = [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)] + (extra_ports or [])
    m = Module("m", ports, [Net(n, 1) for n in nets], insts)
    return push_bubbles(Netlist("m", {"m": m}, Level.STDCELL))


def test_unknown_cell_on_middle_net_blocks_cancellation():
    """(a) a cell we know nothing about may read or drive the wire."""
    insts = [
        _inv("i1", _sl("a"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("w")),
        Instance("mystery", "weird_cell", {"P": _sl("mid"), "Q": _sl("w")}),
        Instance("b", "buf_1", {"A": _sl("w"), "X": _sl("y")}),
    ]
    _, n = _pb(insts, ["mid", "w"])
    assert n == 0


def test_unknown_pin_on_known_cell_is_an_error():
    from tech_mapping import TechMappingError

    insts = [
        _inv("i1", _sl("a"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("w")),
        Instance("b", "buf_1", {"A": _sl("w"), "X": _sl("y"), "ODD": _sl("w")}),
    ]
    try:
        _pb(insts, ["mid", "w"])
    except TechMappingError as exc:
        assert "ODD" in str(exc)
        return
    raise AssertionError("expected TechMappingError")


def test_direction_comes_from_table_not_pin_name():
    """A hierarchical instance's pin called 'Y' that is really an INPUT must
    count as a reader (the old name heuristic called it a driver)."""
    sub = Module("sub", [Port("Y", Direction.INPUT, 1), Port("o", Direction.OUTPUT, 1)])
    insts = [
        _inv("i1", _sl("a"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("w")),
        Instance("u", "sub", {"Y": _sl("w"), "o": _sl("y")}),
    ]
    top = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)],
                 [Net("mid", 1), Net("w", 1)], insts)
    opt, n = push_bubbles(Netlist("m", {"m": top, "sub": sub}, Level.STDCELL))
    assert n == 1
    u = next(i for i in opt.modules["m"].instances if i.name == "u")
    assert u.connections["Y"].net == "a"


def test_partial_overlap_reader_blocks_cancellation():
    """(b) a reader of a 2-bit slice that includes the dead bit."""
    insts = [
        _inv("i1", _sl("a"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("w", 0)),
        Instance("d1", "buf_1", {"A": _sl("a"), "X": _sl("w", 1)}),
        Instance("b", "buf_1", {"A": NetSlice("w", (0, 1)), "X": _sl("y")}),
    ]
    m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1),
                     Port("w1", Direction.INPUT, 1)],
               [Net("mid", 1), Net("w", 2)], insts)
    _, n = push_bubbles(Netlist("m", {"m": m}, Level.STDCELL))
    assert n == 0


def test_two_inverter_ring_is_not_cancelled():
    """(c) inv1.A = n and inv2.Y = n."""
    insts = [
        _inv("i1", _sl("n"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("n")),
        Instance("b", "buf_1", {"A": _sl("n"), "X": _sl("y")}),
    ]
    opt, n = _pb(insts, ["n", "mid"])
    assert n == 0
    assert len(_insts(opt, "inv_1")) == 2


def test_chain_whose_output_feeds_its_own_input_is_kept():
    insts = [
        _inv("i1", _sl("n"), _sl("m1")),
        _inv("i2", _sl("m1"), _sl("n")),
        Instance("b", "buf_1", {"A": _sl("n"), "X": _sl("y")}),
        Instance("c", "buf_1", {"A": _sl("n"), "X": _sl("z")}),
    ]
    opt, n = _pb(insts, ["n", "m1", "z"])
    assert n == 0


def test_second_driver_on_dead_net_blocks_cancellation():
    """(d) inv2.Y's net is also driven by something else."""
    insts = [
        _inv("i1", _sl("a"), _sl("mid")),
        _inv("i2", _sl("mid"), _sl("w")),
        Instance("other", "buf_1", {"A": _sl("a"), "X": _sl("w")}),
        Instance("b", "buf_1", {"A": _sl("w"), "X": _sl("y")}),
    ]
    mod = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)],
                 [Net("mid", 1), Net("w", 1)], insts)
    from tech_mapping.mapper import _cancel_inv_pairs, _directions, _inverter_specs

    nl = Netlist("m", {"m": mod}, Level.STDCELL)
    _, n = _cancel_inv_pairs(mod, _directions(nl, DEFAULT_MAP), _inverter_specs(DEFAULT_MAP))
    assert n == 0
    # ...and the fail-closed validator flags the already-broken input.
    from tech_mapping import TechMappingError

    try:
        push_bubbles(nl)
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


def test_validator_rejects_undriven_input_bit():
    from tech_mapping import TechMappingError, check_drivers

    insts = [Instance("b", "buf_1", {"A": _sl("floating"), "X": _sl("y")})]
    m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)],
               [Net("floating", 1)], insts)
    try:
        check_drivers(Netlist("m", {"m": m}, Level.STDCELL))
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


def test_validator_rejects_double_driver_but_allows_tristate_bus():
    from tech_mapping import TechMappingError, check_drivers

    def mod(cell: str, ap: str, op: str) -> Netlist:
        insts = [
            Instance("t1", cell, {"A": _sl("a"), "TE_B": _sl("a"), "Z": _sl("bus")}),
            Instance("t2", cell, {"A": _sl("a"), "TE_B": _sl("a"), "Z": _sl("bus")}),
            Instance("b", "buf_1", {"A": _sl("bus"), "X": _sl("y")}),
        ]
        m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)],
                   [Net("bus", 1)], insts)
        return Netlist("m", {"m": m}, Level.STDCELL)

    check_drivers(mod("ebufn_1", "A", "Z"))  # tristate bus is legal
    bad = mod("buf_1", "A", "X")
    m = bad.modules["m"]
    m.instances[:2] = [Instance(n, "buf_1", {"A": _sl("a"), "X": _sl("bus")}) for n in ("t1", "t2")]
    try:
        check_drivers(bad)
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


def test_map_runs_validator_and_rejects_netlist_it_would_break():
    from tech_mapping import TechMappingError

    insts = [Instance("b", "BUF", {"A": _sl("nowhere"), "Y": _sl("y")})]
    m = Module("m", [Port("y", Direction.OUTPUT, 1)], [Net("nowhere", 1)], insts)
    try:
        map_to_stdcell(Netlist("m", {"m": m}, Level.GENERIC))
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


def test_missing_control_pin_is_an_error():
    from tech_mapping import TechMappingError

    for cell, pin in (("DFF_R", "R"), ("DFF_S", "S"), ("TBUF", "OE")):
        nl = _control_netlist(cell, [pin], "Q" if cell != "TBUF" else "Y")
        del nl.modules["m"].instances[0].connections[pin]
        try:
            map_to_stdcell(nl)
        except TechMappingError as exc:
            assert pin in str(exc)
        else:
            raise AssertionError(f"{cell} without {pin} should be rejected")
    nl = _control_netlist("DFF_RS", ["R", "S"], "Q")
    del nl.modules["m"].instances[0].connections["S"]
    try:
        map_to_stdcell(nl)
    except TechMappingError:
        return
    raise AssertionError("DFF_RS without S should be rejected")


def test_polarity_inverter_uses_custom_not_mapping():
    cmap = dict(DEFAULT_MAP)
    cmap["NOT"] = ("myinv_2", {"A": "I", "Y": "O"})
    mapped, _ = TechMapper(cell_map=cmap).map(_control_netlist("DFF_R", ["R"], "Q"))
    (inv,) = _insts(mapped, "myinv_2")
    assert inv.connections["I"].net == "r" and "O" in inv.connections
    assert not _insts(mapped, "inv_1")
    flop = _insts(mapped, "dfrtp_1")[0]
    assert flop.connections["RESET_B"] == inv.connections["O"]


def test_pin_remap_collision_is_an_error():
    from tech_mapping import TechMappingError

    cmap = dict(DEFAULT_MAP)
    cmap["AND2"] = ("and2_1", {"A": "A", "B": "A", "Y": "X"})
    nl = Netlist("m", {"m": Module(
        "m", [Port("a", Direction.INPUT, 1), Port("b", Direction.INPUT, 1),
              Port("y", Direction.OUTPUT, 1)], [],
        [Instance("g", "AND2", {"A": _sl("a"), "B": _sl("b"), "Y": _sl("y")})])}, Level.GENERIC)
    try:
        TechMapper(cell_map=cmap).map(nl)
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


# ---- Round 2 hardening ----


def test_huge_output_port_width_does_not_hang():
    import time

    from tech_mapping import TechMappingError, check_drivers

    m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 10**9)], [],
               [Instance("b", "buf_1", {"A": _sl("a"), "X": _sl("y")})])
    t0 = time.time()
    try:
        check_drivers(Netlist("m", {"m": m}, Level.STDCELL))
    except TechMappingError as exc:
        assert "undriven" in str(exc)
    else:
        raise AssertionError("expected TechMappingError")
    assert time.time() - t0 < 2.0


def test_wide_output_port_fully_driven_passes():
    from tech_mapping import check_drivers

    insts = [Instance(f"b{i}", "buf_1", {"A": _sl("a"), "X": _sl("y", i)}) for i in range(4)]
    m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 4)], [], insts)
    check_drivers(Netlist("m", {"m": m}, Level.STDCELL))


def test_composed_rewrites_across_dependent_paths():
    """a->i1->m->i2->D ; D->j1->n->j2->E ; D->b1->y ; E->b2->z."""
    insts = [
        _inv("i1", _sl("a"), _sl("m")), _inv("i2", _sl("m"), _sl("D")),
        _inv("j1", _sl("D"), _sl("n")), _inv("j2", _sl("n"), _sl("E")),
        Instance("b1", "buf_1", {"A": _sl("D"), "X": _sl("y")}),
        Instance("b2", "buf_1", {"A": _sl("E"), "X": _sl("z")}),
    ]
    ports = [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1),
             Port("z", Direction.OUTPUT, 1)]
    m = Module("m", ports, [Net(n, 1) for n in ("m", "n", "D", "E")], insts)
    for order in (insts, list(reversed(insts))):
        mod = Module("m", ports, m.nets, order)
        opt, pairs = push_bubbles(Netlist("m", {"m": mod}, Level.STDCELL))
        assert pairs == 2
        assert not _insts(opt, "inv_1")
        assert all(b.connections["A"].net == "a" for b in _insts(opt, "buf_1"))


def test_cross_path_rewrite_cycle_is_left_alone():
    """p1: E -> .. -> D and p2: D -> .. -> E: resolving would loop forever."""
    insts = [
        _inv("i1", _sl("E"), _sl("m")), _inv("i2", _sl("m"), _sl("D")),
        _inv("j1", _sl("D"), _sl("n")), _inv("j2", _sl("n"), _sl("E")),
        Instance("b1", "buf_1", {"A": _sl("D"), "X": _sl("y")}),
        Instance("b2", "buf_1", {"A": _sl("E"), "X": _sl("z")}),
    ]
    ports = [Port("y", Direction.OUTPUT, 1), Port("z", Direction.OUTPUT, 1)]
    mod = Module("m", ports, [Net(n, 1) for n in ("m", "n", "D", "E")], insts)
    opt, pairs = push_bubbles(Netlist("m", {"m": mod}, Level.STDCELL))
    assert pairs <= 1
    assert _insts(opt, "inv_1")


def test_strict_mode_rejects_unmapped_cells():
    from tech_mapping import TechMappingError

    m = Module("top", [], [], [Instance("u", "mystery", {})])
    nl = Netlist("top", {"top": m}, Level.GENERIC)
    try:
        map_to_stdcell(nl)
    except TechMappingError as exc:
        assert "mystery" in str(exc)
    else:
        raise AssertionError("strict is the default")
    _, report = map_to_stdcell(nl, strict=False)
    assert report.unmapped == ["mystery"]


def test_strict_mode_allows_hierarchical_user_modules():
    sub = Module("sub", [Port("i", Direction.INPUT, 1), Port("o", Direction.OUTPUT, 1)], [],
                 [Instance("g", "BUF", {"A": _sl("i"), "Y": _sl("o")})])
    top = Module("top", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)], [],
                 [Instance("u", "sub", {"i": _sl("a"), "o": _sl("y")})])
    map_to_stdcell(Netlist("top", {"top": top, "sub": sub}, Level.GENERIC))


def test_driving_an_input_port_is_flagged():
    from tech_mapping import TechMappingError, check_drivers

    insts = [Instance("b", "buf_1", {"A": _sl("a"), "X": _sl("a2")}),
             Instance("c", "buf_1", {"A": _sl("a2"), "X": _sl("y")}),
             Instance("evil", "buf_1", {"A": _sl("a2"), "X": _sl("a")})]
    m = Module("m", [Port("a", Direction.INPUT, 1), Port("y", Direction.OUTPUT, 1)],
               [Net("a2", 1)], insts)
    try:
        check_drivers(Netlist("m", {"m": m}, Level.STDCELL))
    except TechMappingError as exc:
        assert "input port" in str(exc)
        return
    raise AssertionError("expected TechMappingError")


def test_inout_net_needs_tristate_drivers():
    from tech_mapping import TechMappingError, check_drivers

    def build(cell: str, pins: dict[str, str]) -> Netlist:
        conns = {k: _sl(v) for k, v in pins.items()}
        insts = [Instance("t", cell, conns),
                 Instance("r", "buf_1", {"A": _sl("io"), "X": _sl("y")})]
        m = Module("m", [Port("a", Direction.INPUT, 1), Port("io", Direction.INOUT, 1),
                         Port("y", Direction.OUTPUT, 1)], [], insts)
        return Netlist("m", {"m": m}, Level.STDCELL)

    check_drivers(build("ebufn_1", {"A": "a", "TE_B": "a", "Z": "io"}))
    try:
        check_drivers(build("buf_1", {"A": "a", "X": "io"}))
    except TechMappingError:
        return
    raise AssertionError("expected TechMappingError")


def _ladder(n: int, reverse: bool) -> Module:
    """Stage i: D(i-1) -> inv -> m(i) -> inv -> D(i); D(i) also feeds a buffer."""
    insts, nets = [], []
    for i in range(1, n + 1):
        src = _sl("a") if i == 1 else _sl(f"D{i - 1}")
        insts.append(_inv(f"p{i}", src, _sl(f"m{i}")))
        insts.append(_inv(f"q{i}", _sl(f"m{i}"), _sl(f"D{i}")))
        insts.append(Instance(f"b{i}", "buf_1", {"A": _sl(f"D{i}"), "X": _sl(f"o{i}")}))
        nets += [Net(f"m{i}", 1), Net(f"D{i}", 1), Net(f"o{i}", 1)]
    if reverse:
        insts.reverse()
    return Module("m", [Port("a", Direction.INPUT, 1)], nets, insts)


def test_ladder_resolution_is_linear_time():
    import time

    for reverse in (False, True):
        nl = Netlist("m", {"m": _ladder(50000, reverse)}, Level.STDCELL)
        t0 = time.time()
        opt, pairs = push_bubbles(nl)
        assert time.time() - t0 < 10.0
        assert pairs == 50000
        assert all(b.connections["A"].net == "a" for b in _insts(opt, "buf_1"))


def test_many_output_ports_with_many_opaque_bits_is_fast():
    import time

    from tech_mapping import check_drivers

    n = 8000
    ports = [Port("a", Direction.INPUT, 1)] + [Port(f"y{i}", Direction.OUTPUT, 1) for i in range(n)]
    insts = [Instance(f"b{i}", "buf_1", {"A": _sl("a"), "X": _sl(f"y{i}")}) for i in range(n)]
    insts += [Instance(f"u{i}", "blackbox", {"P": _sl(f"w{i}")}) for i in range(n)]
    nets = [Net(f"w{i}", 1) for i in range(n)]
    t0 = time.time()
    check_drivers(Netlist("m", {"m": Module("m", ports, nets, insts)}, Level.STDCELL))
    assert time.time() - t0 < 5.0


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all tech-mapping tests into one deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if method_name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, m: str = method_name) -> None:
                        getattr(cls(), m)()

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
        elif name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
