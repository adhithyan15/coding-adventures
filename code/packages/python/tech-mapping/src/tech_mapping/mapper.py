"""Technology mapping: generic HNL -> standard-cell HNL.

v0.1.0 implements a rule-based mapper:
- Cell-type rename via a fixed mapping table (default: Sky130-style stdcells).
- Bubble-pushing: replace AND2 with NAND2+INV, eliminate INV-INV pairs.
- Polarity fix-up: HNL control pins (R, S, OE) are active-high but the Sky130
  pins they land on (RESET_B, SET_B, TE_B) are active-low, so one shared
  ``inv_1`` per source net is inserted in front of each such pin.
- AOI/OAI folding: deferred to v0.2.0 (needs DAG covering).
- Drive-strength selection: deferred to v0.2.0 (needs load estimation).
"""

from __future__ import annotations

from dataclasses import dataclass, field

from gate_netlist_format import (
    Instance,
    Level,
    Module,
    Net,
    Netlist,
    NetSlice,
)

# Default mapping: HNL built-in cell types -> Sky130-style stdcell names.
# Each pair maps (generic_type, stdcell_type, pin_remap).
# pin_remap: dict from generic-pin-name to stdcell-pin-name. Sky130 uses
# A/B/Y for inputs/outputs which match HNL conventions, so most pin_remaps
# are identity.
DEFAULT_MAP: dict[str, tuple[str, dict[str, str]]] = {
    "BUF": ("buf_1", {"A": "A", "Y": "X"}),
    "NOT": ("inv_1", {"A": "A", "Y": "Y"}),
    "AND2": ("and2_1", {"A": "A", "B": "B", "Y": "X"}),
    "AND3": ("and3_1", {"A": "A", "B": "B", "C": "C", "Y": "X"}),
    "AND4": ("and4_1", {"A": "A", "B": "B", "C": "C", "D": "D", "Y": "X"}),
    "OR2":  ("or2_1",  {"A": "A", "B": "B", "Y": "X"}),
    "OR3":  ("or3_1",  {"A": "A", "B": "B", "C": "C", "Y": "X"}),
    "OR4":  ("or4_1",  {"A": "A", "B": "B", "C": "C", "D": "D", "Y": "X"}),
    "NAND2": ("nand2_1", {"A": "A", "B": "B", "Y": "Y"}),
    "NAND3": ("nand3_1", {"A": "A", "B": "B", "C": "C", "Y": "Y"}),
    "NAND4": ("nand4_1", {"A": "A", "B": "B", "C": "C", "D": "D", "Y": "Y"}),
    "NOR2":  ("nor2_1",  {"A": "A", "B": "B", "Y": "Y"}),
    "NOR3":  ("nor3_1",  {"A": "A", "B": "B", "C": "C", "Y": "Y"}),
    "NOR4":  ("nor4_1",  {"A": "A", "B": "B", "C": "C", "D": "D", "Y": "Y"}),
    "XOR2": ("xor2_1", {"A": "A", "B": "B", "Y": "X"}),
    "XOR3": ("xor3_1", {"A": "A", "B": "B", "C": "C", "Y": "X"}),
    "XNOR2": ("xnor2_1", {"A": "A", "B": "B", "Y": "Y"}),
    "XNOR3": ("xnor3_1", {"A": "A", "B": "B", "C": "C", "Y": "X"}),
    "MUX2": ("mux2_1", {"A": "A0", "B": "A1", "S": "S", "Y": "X"}),
    "DFF":  ("dfxtp_1", {"D": "D", "CLK": "CLK", "Q": "Q"}),
    "DFF_R": ("dfrtp_1", {"D": "D", "CLK": "CLK", "R": "RESET_B", "Q": "Q"}),
    "DFF_S": ("dfstp_1", {"D": "D", "CLK": "CLK", "S": "SET_B", "Q": "Q"}),
    "DFF_RS": ("dfsrtp_1", {"D": "D", "CLK": "CLK", "R": "RESET_B", "S": "SET_B", "Q": "Q"}),
    "DLATCH": ("dlxtp_1", {"D": "D", "EN": "GATE", "Q": "Q"}),
    "TBUF": ("ebufn_1", {"A": "A", "OE": "TE_B", "Y": "Z"}),
    "CONST_0": ("conb_1", {"Y": "LO"}),
    "CONST_1": ("conb_1", {"Y": "HI"}),
}

# Polarity table: generic cell type -> the GENERIC pins whose signal sense is
# the opposite of the library pin they are mapped to.
#
# Why this exists.  A rename table says "pin R is called RESET_B"; it says
# nothing about *which level means yes*.  HNL's R is active-high (R=1 resets);
# Sky130's RESET_B has the trailing "_B" ("bar") meaning active-low (0 resets).
# Wiring R straight to RESET_B holds the flop in reset whenever R is 0, i.e.
# all the time.  The fix is an inverter in between:
#
#     R --[inv_1]--> RESET_B      (R=1 -> RESET_B=0 -> reset asserted)
#
# Sky130 cells that are active-HIGH on the mapped pin (dlxtp GATE, mux2 S,
# conb HI/LO) need nothing and are deliberately absent.
DEFAULT_INVERTED_PINS: dict[str, frozenset[str]] = {
    "DFF_R": frozenset({"R"}),
    "DFF_S": frozenset({"S"}),
    "DFF_RS": frozenset({"R", "S"}),
    "TBUF": frozenset({"OE"}),
}


@dataclass
class MappingReport:
    cells_before: int = 0
    cells_after: int = 0
    bubbles_canceled: int = 0
    aoi_oai_folded: int = 0
    polarity_inverters: int = 0  # inv_1 cells inserted for active-low pins
    unmapped: list[str] = field(default_factory=list)


@dataclass
class TechMapper:
    """Generic-cell -> stdcell mapper."""

    cell_map: dict[str, tuple[str, dict[str, str]]] = field(
        default_factory=lambda: dict(DEFAULT_MAP)
    )
    # generic cell type -> generic pins needing an inverter (see above).
    inverted_pins: dict[str, frozenset[str]] = field(
        default_factory=lambda: dict(DEFAULT_INVERTED_PINS)
    )

    def map(self, netlist: Netlist) -> tuple[Netlist, MappingReport]:
        """Map every Instance's cell_type via the cell_map. Returns a new
        Netlist with level=STDCELL plus a MappingReport."""
        report = MappingReport()
        new_modules: dict[str, Module] = {}

        for mod_name, mod in netlist.modules.items():
            new_module = self._map_module(mod, report)
            new_modules[mod_name] = new_module

        report.cells_after = sum(len(m.instances) for m in new_modules.values())
        return (
            Netlist(
                top=netlist.top,
                modules=new_modules,
                level=Level.STDCELL,
                version=netlist.version,
            ),
            report,
        )

    def _map_module(self, mod: Module, report: MappingReport) -> Module:
        new_instances: list[Instance] = []
        # One polarity inverter per distinct source (net, bit): a reset net
        # fanning out to many flops costs one inverter, as in a real flow.
        shared_inverters: dict[tuple[str, int], NetSlice] = {}
        used_names = {i.name for i in mod.instances}
        used_nets = {n.name for n in mod.nets} | {p.name for p in mod.ports}
        extra_nets: list[Net] = []
        inverter_instances: list[Instance] = []

        def invert(src: NetSlice) -> NetSlice:
            if len(src.bits) != 1:
                raise ValueError(
                    f"cannot insert a polarity inverter on a {len(src.bits)}-bit slice "
                    f"of net {src.net!r}; control pins must be 1 bit"
                )
            key = (src.net, src.bits[0])
            if key in shared_inverters:
                return shared_inverters[key]
            base = f"{src.net}_{src.bits[0]}_n"
            net_name, k = base, 0
            while net_name in used_nets:
                k += 1
                net_name = f"{base}{k}"
            used_nets.add(net_name)
            k = 0
            while f"pol_inv_{k}" in used_names:
                k += 1
            inv_name = f"pol_inv_{k}"
            used_names.add(inv_name)
            out = NetSlice(net_name, (0,))
            extra_nets.append(Net(net_name, 1))
            inverter_instances.append(Instance(
                name=inv_name,
                cell_type="inv_1",
                connections={"A": src, "Y": out},
            ))
            shared_inverters[key] = out
            report.polarity_inverters += 1
            return out

        for inst in mod.instances:
            report.cells_before += 1
            mapping = self.cell_map.get(inst.cell_type)
            if mapping is None:
                # User module or unknown — pass through unchanged.
                new_instances.append(inst)
                if inst.cell_type not in report.unmapped:
                    report.unmapped.append(inst.cell_type)
                continue

            stdcell, pin_remap = mapping
            flipped = self.inverted_pins.get(inst.cell_type, frozenset())
            new_conns: dict[str, NetSlice] = {}
            for generic_pin, slice_ in inst.connections.items():
                stdcell_pin = pin_remap.get(generic_pin, generic_pin)
                if generic_pin in flipped:
                    slice_ = invert(slice_)
                new_conns[stdcell_pin] = slice_

            new_instances.append(Instance(
                name=inst.name,
                cell_type=stdcell,
                connections=new_conns,
                parameters=dict(inst.parameters),
            ))

        return Module(
            name=mod.name,
            ports=list(mod.ports),
            nets=list(mod.nets) + extra_nets,
            instances=new_instances + inverter_instances,
        )


def map_to_stdcell(netlist: Netlist) -> tuple[Netlist, MappingReport]:
    """Convenience entrypoint with the default Sky130-style mapping."""
    return TechMapper().map(netlist)


# ----------------------------------------------------------------------------
# Bubble-pushing optimization (post-mapping)
# ----------------------------------------------------------------------------


def push_bubbles(netlist: Netlist) -> tuple[Netlist, int]:
    """Eliminate adjacent INV-INV pairs.

    Walks each module; finds pairs (inv1.Y -> inv2.A) where both are inv_1 and
    the wire between them is private (see ``_find_cancellable_pair``).
    Removes the pair and short-circuits inv1.A -> every reader of inv2.Y.

    Returns (new netlist, count of pairs canceled).
    """
    cancelled = 0
    new_modules: dict[str, Module] = {}

    for mod_name, mod in netlist.modules.items():
        new_mod, n = _cancel_inv_pairs(mod)
        new_modules[mod_name] = new_mod
        cancelled += n

    return (
        Netlist(
            top=netlist.top,
            modules=new_modules,
            level=netlist.level,
            version=netlist.version,
        ),
        cancelled,
    )


# Pin names that are OUTPUTS across the cells this package emits.  Everything
# else on an instance is treated as an input (a reader of its net).
_OUTPUT_PINS = frozenset({"Y", "X", "Q", "Q_N", "Z", "HI", "LO"})
_INV_CELL_TYPES = frozenset({"inv_1", "NOT"})


def _find_cancellable_pair(mod: Module, instances: list[Instance]) -> tuple[Instance, Instance] | None:
    """Return (inv1, inv2) with inv1.Y -> inv2.A that is safe to delete, or None.

    Safe means: the middle net has no other reader and is not a module port
    (a port is observable from outside), and inv2's output net is not a port
    either (deleting its driver would leave the port undriven).  Readers are
    counted over EVERY instance, not just inverters, so a net that also feeds a
    flop's RESET_B or a buffer is never treated as a private inverter-to-
    inverter wire.
    """
    port_nets = {p.name for p in mod.ports}
    readers: dict[tuple[str, int], int] = {}
    for inst in instances:
        for pin, sl in inst.connections.items():
            if pin not in _OUTPUT_PINS:
                for bit in sl.bits:
                    readers[(sl.net, bit)] = readers.get((sl.net, bit), 0) + 1

    inv_by_input: dict[tuple[str, int], Instance] = {}
    for inst in instances:
        if inst.cell_type in _INV_CELL_TYPES:
            a = inst.connections.get("A")
            if a is not None and len(a.bits) == 1:
                inv_by_input[(a.net, a.bits[0])] = inst

    for inv1 in instances:
        if inv1.cell_type not in _INV_CELL_TYPES:
            continue
        y1 = inv1.connections.get("Y")
        a1 = inv1.connections.get("A")
        if y1 is None or a1 is None or len(y1.bits) != 1 or len(a1.bits) != 1:
            continue
        if y1.net in port_nets or readers.get((y1.net, y1.bits[0])) != 1:
            continue
        inv2 = inv_by_input.get((y1.net, y1.bits[0]))
        if inv2 is None or inv2 is inv1:
            continue
        y2 = inv2.connections.get("Y")
        if y2 is None or len(y2.bits) != 1 or y2.net in port_nets:
            continue
        return inv1, inv2
    return None


def _cancel_inv_pairs(mod: Module) -> tuple[Module, int]:
    """Repeatedly delete an inverter pair and wire inv1's input straight to
    every reader of inv2's output, until no safe pair remains.

    One pair is applied at a time and the connectivity is re-derived, so
    chains (INV-INV-INV-INV) and pairs that share a polarity inverter stay
    consistent.
    """
    instances = list(mod.instances)
    cancelled = 0
    while True:
        pair = _find_cancellable_pair(mod, instances)
        if pair is None:
            break
        inv1, inv2 = pair
        src = inv1.connections["A"]
        dead = inv2.connections["Y"]
        survivors: list[Instance] = []
        for inst in instances:
            if inst is inv1 or inst is inv2:
                continue
            conns = dict(inst.connections)
            for pin, sl in conns.items():
                if pin not in _OUTPUT_PINS and sl == dead:
                    conns[pin] = src
            survivors.append(Instance(
                name=inst.name,
                cell_type=inst.cell_type,
                connections=conns,
                parameters=dict(inst.parameters),
            ))
        instances = survivors
        cancelled += 1

    return (
        Module(
            name=mod.name,
            ports=list(mod.ports),
            nets=list(mod.nets),
            instances=instances,
        ),
        cancelled,
    )
