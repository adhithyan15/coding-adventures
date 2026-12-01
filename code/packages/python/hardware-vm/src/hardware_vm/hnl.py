"""HnlSimulator: cycle-accurate executor for flat HNL netlists with flip-flops.

Why this exists
---------------
``HardwareVM`` runs HIR continuous assignments only.  The Nibble-4 CPU is a
*netlist* of gates and flip-flops, so we need something that can run one.  This
module is that executor; it is also the first place in the repo where a
flip-flop actually *does* something.

The flip-flop in one picture (``DFF_R``: async active-high reset)
-----------------------------------------------------------------

::

            ___     ___     ___     ___
    CLK  __|   |___|   |___|   |___|   |___
             ^       ^       ^       ^         rising edges: the only moments
             |       |       |       |         a DFF looks at D
    D    ___/‾‾‾‾‾‾‾‾‾\\_______/‾‾‾‾‾‾‾‾‾‾‾‾
    Q    ______/‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾\\___________     Q copies D at the edge and
              (edge 1: D=1)  (edge 3: D=0)       holds it until the next one
    R    ___________________________/‾‾‾‾‾‾     R=1: Q=0 *immediately*, and
                                                 D is ignored while R stays 1

Think of a camera shutter: D may wobble all it likes between edges; Q is the
photo taken at the instant CLK rises.

Sample-then-update (why shift registers work)
---------------------------------------------

Two flops in a row, ``in -> A -> B``.  At one clock edge both fire "at the same
time".  If A updated first, B would then copy A's *new* value and the bit would
race through both stages in one edge.  So every edge does two phases::

    phase 1  every DFF whose CLK just rose reads D        (nothing changes yet)
    phase 2  every such DFF drives Q := what it read      (all together)

Result: the bit advances exactly one stage per edge.

No combinational loop through Q
-------------------------------

Q changes only at an edge or by reset/set, never because D changed.  Feedback
``Q -> incrementer -> D`` is therefore fine (that is a counter).  A loop made
only of combinational cells (e.g. a NOT feeding itself) has no stable value;
we detect it as "still changing after ``MAX_DELTAS`` rounds" and raise.

Kernel
------

Values live per bit, keyed ``(net, bit)``, power-up 0 (no X state).  A change
re-evaluates only the cells reading that bit (fan-out table).  Rounds
("deltas") repeat until nothing changes.
"""

from __future__ import annotations

from collections.abc import Callable

from gate_netlist_format import Direction, Instance, Netlist

MAX_DELTAS = 1000

Bit = tuple[str, int]  # (net or port name, bit index)


def _xor(*v: int) -> int:
    out = 0
    for x in v:
        out ^= x
    return out


def _and(*v: int) -> int:
    return int(all(v))


def _or(*v: int) -> int:
    return int(any(v))


# Combinational truth functions, keyed by HNL cell type.  Pins are passed in
# the cell's declared input order (A, B, C, D) except MUX2 (A, B, S).
_COMB: dict[str, Callable[..., int]] = {
    "BUF": lambda a: a,
    "NOT": lambda a: 1 - a,
    "MUX2": lambda a, b, s: b if s else a,
    "CONST_0": lambda: 0,
    "CONST_1": lambda: 1,
}
for _n in (2, 3, 4):
    _COMB[f"AND{_n}"] = _and
    _COMB[f"OR{_n}"] = _or
    _COMB[f"NAND{_n}"] = lambda *v: 1 - _and(*v)
    _COMB[f"NOR{_n}"] = lambda *v: 1 - _or(*v)
for _n in (2, 3):
    _COMB[f"XOR{_n}"] = _xor
    _COMB[f"XNOR{_n}"] = lambda *v: 1 - _xor(*v)

_SEQ = ("DFF", "DFF_R", "DFF_S", "DFF_RS")
_COMB_PINS = {"MUX2": ("A", "B", "S")}


class HnlSimulator:
    """Executes the top module of a flat HNL netlist, one clock edge at a time."""

    def __init__(self, netlist: Netlist) -> None:
        self.netlist = netlist
        self.module = netlist.modules[netlist.top]
        self.values: dict[Bit, int] = {}
        self._comb: list[tuple[Instance, Callable[..., int]]] = []
        self._seq: list[Instance] = []
        self._fanout: dict[Bit, list[int]] = {}
        for inst in self.module.instances:
            if inst.cell_type in _COMB:
                idx = len(self._comb)
                self._comb.append((inst, _COMB[inst.cell_type]))
                for pin in self._in_pins(inst):
                    self._fanout.setdefault(self._bit(inst, pin), []).append(idx)
            elif inst.cell_type in _SEQ:
                self._seq.append(inst)
            else:
                raise NotImplementedError(f"cell type {inst.cell_type!r} (instance {inst.name})")
        for net in (*self.module.nets, *self.module.ports):
            for b in range(net.width):
                self.values[(net.name, b)] = 0
        # Settle power-up: every bit counts as "changed" (old == new, so no
        # clock edge is seen, but gates and async resets all run), and every
        # combinational cell is evaluated once because inputless cells
        # (CONST_0/CONST_1) have no fan-in bit that could ever wake them.
        self._run(dict(self.values), everything=True)

    # -- pin helpers ---------------------------------------------------
    @staticmethod
    def _in_pins(inst: Instance) -> tuple[str, ...]:
        if inst.cell_type in _COMB_PINS:
            return _COMB_PINS[inst.cell_type]
        return tuple(p for p in ("A", "B", "C", "D") if p in inst.connections)

    @staticmethod
    def _bit(inst: Instance, pin: str) -> Bit:
        s = inst.connections[pin]
        return (s.net, s.bits[0])

    def _get(self, inst: Instance, pin: str) -> int:
        return self.values[self._bit(inst, pin)]

    # -- public API ----------------------------------------------------
    def set_input(self, name: str, value: int) -> None:
        """Drive an input port (all bits) and settle the circuit."""
        port = self.module.port(name)
        if port is None or port.direction is not Direction.INPUT:
            raise KeyError(f"{name!r} is not an input port")
        changes: dict[Bit, int] = {}
        for b in range(port.width):
            new = (value >> b) & 1
            if self.values[(name, b)] != new:
                changes[(name, b)] = self.values[(name, b)]
                self.values[(name, b)] = new
        self._run(changes)

    def read(self, name: str) -> int:
        """Read a port or net as an unsigned integer (bit 0 = LSB)."""
        net = self.module.port(name) or self.module.net(name)
        if net is None:
            raise KeyError(name)
        return sum(self.values[(name, b)] << b for b in range(net.width))

    def tick(self, clk: str = "clk") -> None:
        """One full clock cycle: low, rising edge (flops sample), low again."""
        self.set_input(clk, 0)
        self.set_input(clk, 1)
        self.set_input(clk, 0)

    # -- kernel --------------------------------------------------------
    def _drive(self, bit: Bit, new: int, changes: dict[Bit, int]) -> None:
        old = self.values[bit]
        if old != new:
            self.values[bit] = new
            changes.setdefault(bit, old)  # remember the pre-round value

    def _run(self, changes: dict[Bit, int], everything: bool = False) -> None:
        """Delta rounds until quiescent. ``changes`` maps bit -> value before."""
        for _ in range(MAX_DELTAS):
            if not changes:
                return
            nxt: dict[Bit, int] = {}
            # Phase 1: flip-flops read D / R / S as of *before* this round's
            # Q updates (but after the edge that triggered the round).
            q_updates: list[tuple[Bit, int]] = []
            for ff in self._seq:
                q = self._bit(ff, "Q")
                clk = self._bit(ff, "CLK")
                pins = {p for p in ("R", "S") if p in ff.connections}
                rose = clk in changes and changes[clk] == 0 and self.values[clk] == 1
                level_hit = any(self._bit(ff, p) in changes for p in pins)
                if not (rose or level_hit):
                    continue
                if "R" in pins and self._get(ff, "R"):
                    q_updates.append((q, 0))  # reset beats set beats D
                elif "S" in pins and self._get(ff, "S"):
                    q_updates.append((q, 1))
                elif rose:
                    q_updates.append((q, self._get(ff, "D")))
            # Combinational fan-out of what changed.
            todo = {i for bit in changes for i in self._fanout.get(bit, ())}
            if everything:
                todo = set(range(len(self._comb)))
                everything = False
            for i in sorted(todo):
                inst, fn = self._comb[i]
                self._drive(self._bit(inst, "Y"), fn(*(self._get(inst, p) for p in self._in_pins(inst))), nxt)
            # Phase 2: all Q outputs update together.
            for q, v in q_updates:
                self._drive(q, v, nxt)
            changes = nxt
        raise RuntimeError(f"combinational loop: no steady state after {MAX_DELTAS} rounds")
