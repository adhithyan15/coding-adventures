"""NetlistBuilder: a tiny assembler for flat HNL netlists.

Why a builder?
--------------
Nibble-4 has hundreds of cells.  Writing ``Instance(...)`` literals by hand
would be unreadable and error-prone, so every block is a *generator*: a Python
function that calls gate helpers and gets back the wires it created.  The
shape of the Python code mirrors the shape of the circuit, exactly like the
gate-level 4004 code in ``intel4004-gatelevel`` (same recipes, now emitted as
cells instead of being evaluated on the spot).

A *signal* is one bit of some net (an HNL ``NetSlice`` of width 1).  A *bus*
is a list of signals, least-significant bit first::

    a = b.input("a", 4)            # [a[0], a[1], a[2], a[3]]
    s = b.xor(a[0], a[1])          # one XOR2 cell, returns its output wire

Every gate helper allocates a fresh 1-bit net for its output, so a netlist is
"one wire per gate output".  That is wasteful to read but trivial to check,
and a synthesis tool flattens it anyway.

Driving an output port
----------------------
``b.output("y", 4)`` declares an output port and returns a handle.  Calling
``handle.drive(bus)`` records "port bit i is the same wire as bus[i]".  At
``finish()`` the builder *renames* the driving wire to the port bit instead of
inserting a BUF cell, so output ports cost zero cells.  (If the driver is an
input port bit, there is nothing to rename and a BUF is inserted.)
"""

from __future__ import annotations

from dataclasses import dataclass

from gate_netlist_format import (
    Direction,
    Instance,
    Module,
    Net,
    Netlist,
    NetSlice,
    Port,
)

Sig = NetSlice
Bus = list[NetSlice]


def sig(net: str, bit: int = 0) -> Sig:
    """One bit of a net."""
    return NetSlice(net, (bit,))


@dataclass
class OutputPort:
    """Handle returned by :meth:`NetlistBuilder.output`."""

    name: str
    width: int
    _builder: NetlistBuilder

    def bit(self, i: int) -> Sig:
        return sig(self.name, i)

    def drive(self, bus: Bus | Sig) -> None:
        bits = [bus] if isinstance(bus, NetSlice) else list(bus)
        if len(bits) != self.width:
            raise ValueError(
                f"output {self.name!r}: width {self.width} driven by {len(bits)} bits"
            )
        for i, s in enumerate(bits):
            self._builder._alias(self.bit(i), s)


class NetlistBuilder:
    """Accumulates ports, wires and cells; ``finish()`` returns a Netlist."""

    def __init__(self, name: str) -> None:
        self.name = name
        self._ports: list[Port] = []
        self._port_names: set[str] = set()
        self._insts: list[Instance] = []
        self._wires: list[str] = []
        self._aliases: list[tuple[Sig, Sig]] = []
        self._count = 0
        self._const: dict[int, Sig] = {}

    # -- ports and wires -------------------------------------------------
    def input(self, name: str, width: int = 1) -> Bus:
        self._add_port(Port(name, Direction.INPUT, width))
        return [sig(name, i) for i in range(width)]

    def output(self, name: str, width: int = 1) -> OutputPort:
        self._add_port(Port(name, Direction.OUTPUT, width))
        return OutputPort(name, width, self)

    def _add_port(self, port: Port) -> None:
        if port.name in self._port_names:
            raise ValueError(f"duplicate port {port.name!r}")
        self._port_names.add(port.name)
        self._ports.append(port)

    def wire(self, hint: str = "w") -> Sig:
        """A fresh 1-bit net."""
        self._count += 1
        name = f"{hint}_{self._count}"
        self._wires.append(name)
        return sig(name)

    def wires(self, hint: str, width: int) -> Bus:
        return [self.wire(f"{hint}{i}") for i in range(width)]

    # -- cells -----------------------------------------------------------
    def cell(self, cell_type: str, pins: dict[str, Sig], out_pin: str, hint: str) -> Sig:
        """Instantiate any cell; allocates and returns its output wire."""
        out = self.wire(hint)
        self._insts.append(
            Instance(f"{hint}_{self._count}", cell_type, {**pins, out_pin: out})
        )
        return out

    def const(self, value: int) -> Sig:
        """Shared CONST_0 / CONST_1 cell (one of each per netlist at most)."""
        if value not in self._const:
            self._const[value] = self.cell(f"CONST_{value}", {}, "Y", f"const{value}")
        return self._const[value]

    def not_(self, a: Sig) -> Sig:
        return self.cell("NOT", {"A": a}, "Y", "not")

    def gate(self, kind: str, *ins: Sig) -> Sig:
        """AND/OR/NAND/NOR/XOR/XNOR with 2-4 inputs (XOR/XNOR: 2-3)."""
        pins = dict(zip("ABCD", ins, strict=False))
        return self.cell(f"{kind.upper()}{len(ins)}", pins, "Y", kind.lower())

    def and_(self, *ins: Sig) -> Sig:
        return self.gate("AND", *ins)

    def or_(self, *ins: Sig) -> Sig:
        return self.gate("OR", *ins)

    def xor(self, *ins: Sig) -> Sig:
        return self.gate("XOR", *ins)

    def mux(self, a: Sig, b: Sig, s: Sig) -> Sig:
        """``s ? b : a``."""
        return self.cell("MUX2", {"A": a, "B": b, "S": s}, "Y", "mux")

    def mux_bus(self, a: Bus, b: Bus, s: Sig) -> Bus:
        return [self.mux(x, y, s) for x, y in zip(a, b, strict=True)]

    def dff_r(self, d: Sig, clk: Sig, rst: Sig, q: Sig | None = None) -> Sig:
        """Async-reset flop.  ``q`` may be pre-allocated (for feedback loops)."""
        out = q if q is not None else self.wire("q")
        self._count += 1
        self._insts.append(
            Instance(
                f"ff_{self._count}", "DFF_R", {"D": d, "CLK": clk, "R": rst, "Q": out}
            )
        )
        return out

    def reg_we(self, d: Bus, we: Sig, clk: Sig, rst: Sig) -> Bus:
        """Register with write enable: ``q <- we ? d : q`` on each clock edge.

        One MUX2 + one DFF_R per bit; the MUX2 feeds Q back to D when
        ``we == 0``.  Returns the Q bus.
        """
        q = self.wires("q", len(d))
        for i, di in enumerate(d):
            self.dff_r(self.mux(q[i], di, we), clk, rst, q[i])
        return q

    def _alias(self, port_bit: Sig, driver: Sig) -> None:
        self._aliases.append((port_bit, driver))

    # -- finishing -------------------------------------------------------
    def finish(self) -> Netlist:
        rename: dict[tuple[str, int], Sig] = {}
        extra: list[Instance] = []
        for port_bit, drv in self._aliases:
            key = (drv.net, drv.bits[0])
            if drv.net in self._port_names or key in rename:
                # Driven by an input port bit, or the same wire feeds two
                # output bits: a BUF is the honest way to say it.
                extra.append(
                    Instance(
                        f"obuf_{port_bit.net}_{port_bit.bits[0]}",
                        "BUF",
                        {"A": drv, "Y": port_bit},
                    )
                )
            else:
                rename[key] = port_bit

        def fix(s: Sig) -> Sig:
            return rename.get((s.net, s.bits[0]), s)

        insts = [
            Instance(
                i.name,
                i.cell_type,
                {p: fix(s) for p, s in i.connections.items()},
                i.parameters,
            )
            for i in (*self._insts, *extra)
        ]
        used = {s.net for i in insts for s in i.connections.values()}
        nets = [Net(w, 1) for w in self._wires if w in used]
        module = Module(self.name, list(self._ports), nets, insts)
        return Netlist(top=self.name, modules={self.name: module})
