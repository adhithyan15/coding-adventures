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
    Direction,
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

class TechMappingError(ValueError):
    """The netlist or cell map cannot be mapped (or optimised) safely."""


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

    def map(self, netlist: Netlist, strict: bool = False) -> tuple[Netlist, MappingReport]:
        """Map every Instance's cell_type via the cell_map. Returns a new
        Netlist with level=STDCELL plus a MappingReport.

        With ``strict=True`` any cell type that is neither in the cell map nor
        a module of this netlist raises TechMappingError (it would otherwise
        pass through unmapped and escape the driver check)."""
        report = MappingReport()
        new_modules: dict[str, Module] = {}

        for mod_name, mod in netlist.modules.items():
            new_module = self._map_module(mod, report)
            new_modules[mod_name] = new_module

        if strict:
            stray = [t for t in report.unmapped if t not in netlist.modules]
            if stray:
                raise TechMappingError(f"unmapped cell types: {', '.join(sorted(stray))}")
        report.cells_after = sum(len(m.instances) for m in new_modules.values())
        result = Netlist(
            top=netlist.top,
            modules=new_modules,
            level=Level.STDCELL,
            version=netlist.version,
        )
        # Fail closed: never hand back a netlist with undriven or multiply
        # driven nets (see check_drivers).
        check_drivers(result, self.cell_map)
        return result, report

    def _map_module(self, mod: Module, report: MappingReport) -> Module:
        new_instances: list[Instance] = []
        # One polarity inverter per distinct source (net, bit): a reset net
        # fanning out to many flops costs one inverter, as in a real flow.
        shared_inverters: dict[tuple[str, int], NetSlice] = {}
        used_names = {i.name for i in mod.instances}
        used_nets = {n.name for n in mod.nets} | {p.name for p in mod.ports}
        extra_nets: list[Net] = []
        inverter_instances: list[Instance] = []
        counter = 0  # monotonic: names are probed forward, never from zero

        # The polarity inverter is whatever the cell map says NOT is.
        inv_cell, inv_remap = self.cell_map.get("NOT", ("inv_1", {"A": "A", "Y": "Y"}))
        inv_a = inv_remap.get("A", "A")
        inv_y = inv_remap.get("Y", "Y")

        def invert(src: NetSlice) -> NetSlice:
            nonlocal counter
            if len(src.bits) != 1:
                raise TechMappingError(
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
            inv_name = f"pol_inv_{counter}"
            while inv_name in used_names:
                counter += 1
                inv_name = f"pol_inv_{counter}"
            counter += 1
            used_names.add(inv_name)
            out = NetSlice(net_name, (0,))
            extra_nets.append(Net(net_name, 1))
            inverter_instances.append(Instance(
                name=inv_name,
                cell_type=inv_cell,
                connections={inv_a: src, inv_y: out},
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
            for pin in sorted(flipped):
                if pin not in inst.connections:
                    # An unconnected active-high control would become a
                    # floating active-low pin on the library cell.
                    raise TechMappingError(
                        f"{mod.name}.{inst.name} ({inst.cell_type}): control pin "
                        f"{pin} is not connected"
                    )
            new_conns: dict[str, NetSlice] = {}
            for generic_pin, slice_ in inst.connections.items():
                stdcell_pin = pin_remap.get(generic_pin, generic_pin)
                if generic_pin in flipped:
                    slice_ = invert(slice_)
                if stdcell_pin in new_conns:
                    raise TechMappingError(
                        f"{mod.name}.{inst.name} ({inst.cell_type}): two generic pins "
                        f"map to library pin {stdcell_pin}"
                    )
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


def map_to_stdcell(netlist: Netlist, strict: bool = True) -> tuple[Netlist, MappingReport]:
    """Convenience entrypoint with the default Sky130-style mapping.

    ``strict`` (default) rejects cell types the map does not know about."""
    return TechMapper().map(netlist, strict=strict)


# ----------------------------------------------------------------------------
# Bubble-pushing optimization (post-mapping)
# ----------------------------------------------------------------------------


def push_bubbles(
    netlist: Netlist,
    cell_map: dict[str, tuple[str, dict[str, str]]] | None = None,
) -> tuple[Netlist, int]:
    """Eliminate INV-INV pairs in one linear pass per module.

    Runs of inverters joined by private wires are cancelled two at a time
    (see ``_cancel_inv_pairs``); the result is re-checked with
    ``check_drivers`` and a violation raises ``TechMappingError``.

    Returns (new netlist, count of pairs canceled).
    """
    cmap = DEFAULT_MAP if cell_map is None else cell_map
    dirs = _directions(netlist, cmap)
    inv_specs = _inverter_specs(cmap)
    cancelled = 0
    new_modules: dict[str, Module] = {}

    for mod_name, mod in netlist.modules.items():
        new_mod, n = _cancel_inv_pairs(mod, dirs, inv_specs)
        new_modules[mod_name] = new_mod
        cancelled += n

    result = Netlist(
        top=netlist.top,
        modules=new_modules,
        level=netlist.level,
        version=netlist.version,
    )
    check_drivers(result, cmap)
    return result, cancelled


# ----------------------------------------------------------------------------
# Pin directions (a table, never a guess from pin names)
# ----------------------------------------------------------------------------

_PinDirs = tuple[frozenset[str], frozenset[str]]  # (input pins, output pins)
_TRISTATE_CELLS = frozenset({"TBUF", "ebufn_1"})


def _directions(
    netlist: Netlist, cell_map: dict[str, tuple[str, dict[str, str]]]
) -> dict[str, _PinDirs | None]:
    """cell_type -> (inputs, outputs); None when the direction is not known.

    * Generic cells and the library cells they map to come from ``cell_map``:
      a generic cell's outputs are ``Q`` (state cells) or ``Y``; the library
      cell's pins are the remapped names.
    * Hierarchical instances take directions from their module's ports; an
      INOUT port makes the whole cell unknown.
    * Anything else is unknown and callers must treat it as opaque.
    """
    table: dict[str, _PinDirs | None] = {}
    for generic, (lib, remap) in cell_map.items():
        outs = {"Q"} if "Q" in remap else {"Y"}
        g_in = frozenset(set(remap) - outs)
        table[generic] = (g_in, frozenset(outs))
        lib_outs = {remap[o] for o in outs if o in remap}
        lib_ins = frozenset(set(remap.values()) - lib_outs)
        prev = table.get(lib)
        if isinstance(prev, tuple):  # e.g. conb_1 serves CONST_0 and CONST_1
            lib_ins |= prev[0]
            lib_outs |= prev[1]
        table[lib] = (lib_ins, frozenset(lib_outs))
    for name, mod in netlist.modules.items():
        if name in table:
            continue
        if any(p.direction == Direction.INOUT for p in mod.ports):
            table[name] = None
            continue
        table[name] = (
            frozenset(p.name for p in mod.ports if p.direction == Direction.INPUT),
            frozenset(p.name for p in mod.ports if p.direction == Direction.OUTPUT),
        )
    return table


def _inverter_specs(
    cell_map: dict[str, tuple[str, dict[str, str]]],
) -> dict[str, tuple[str, str]]:
    """cell_type -> (input pin, output pin) for every inverter we may cancel."""
    specs = {"NOT": ("A", "Y")}
    if "NOT" in cell_map:
        cell, remap = cell_map["NOT"]
        specs[cell] = (remap.get("A", "A"), remap.get("Y", "Y"))
    return specs


def check_drivers(
    netlist: Netlist,
    cell_map: dict[str, tuple[str, dict[str, str]]] | None = None,
) -> None:
    """Raise TechMappingError unless every consumed bit has a sane driver.

    For each module: every bit read by an instance input pin (and every bit of
    an OUTPUT port) that is not driven from outside (INPUT/INOUT port) must have
    exactly one driving output pin.  Several drivers are allowed only when all
    of them are tristate buffers (a shared bus).  Bits touched by a pin whose
    direction is unknown are skipped: we cannot judge them.
    """
    cmap = DEFAULT_MAP if cell_map is None else cell_map
    dirs = _directions(netlist, cmap)

    def sane(ds: list[str]) -> bool:
        return len(ds) == 1 or (len(ds) > 1 and all(c in _TRISTATE_CELLS for c in ds))

    for mod in netlist.modules.values():
        port_dir = {p.name: p.direction for p in mod.ports}
        drivers: dict[tuple[str, int], list[str]] = {}
        needed: dict[tuple[str, int], str] = {}
        opaque: set[tuple[str, int]] = set()
        for inst in mod.instances:
            d = dirs.get(inst.cell_type)
            for pin, sl in inst.connections.items():
                if d is not None and pin not in d[0] and pin not in d[1]:
                    raise TechMappingError(
                        f"{mod.name}.{inst.name} ({inst.cell_type}): unknown pin {pin}"
                    )
                for bit in sl.bits:
                    key = (sl.net, bit)
                    if d is None:
                        opaque.add(key)
                    elif pin in d[1]:
                        drivers.setdefault(key, []).append(inst.cell_type)
                    else:
                        needed.setdefault(key, f"{inst.name}.{pin}")
        # Who may drive what: an INPUT port is driven from outside, so an
        # instance output on it is a conflict; an INOUT is shared with the
        # outside, so only tristate cells may drive it from inside.
        for (net, bit), ds in drivers.items():
            kind = port_dir.get(net)
            if kind == Direction.INPUT:
                raise TechMappingError(
                    f"{mod.name}: instance drives input port bit {net}[{bit}]"
                )
            if kind == Direction.INOUT and not all(c in _TRISTATE_CELLS for c in ds):
                raise TechMappingError(
                    f"{mod.name}: non-tristate instance drives inout port bit {net}[{bit}]"
                )
        for key, who in needed.items():
            kind = port_dir.get(key[0])
            if key in opaque or kind in (Direction.INPUT, Direction.INOUT):
                continue
            ds = drivers.get(key, [])
            if not sane(ds):
                raise TechMappingError(
                    f"{mod.name}: net bit {key[0]}[{key[1]}] read by {who} has "
                    f"{len(ds)} drivers (undriven or conflicting)"
                )
        opaque_nets = {k[0] for k in opaque}
        # Output ports: compare COUNTS of correctly driven bits with the
        # declared width, never enumerating the width (it is untrusted input).
        if not mod.instances:
            continue  # black-box declaration
        by_net: dict[str, list[tuple[int, list[str]]]] = {}
        for (net, bit), ds in drivers.items():
            by_net.setdefault(net, []).append((bit, ds))
        for p in mod.ports:
            if p.direction != Direction.OUTPUT:
                continue
            if p.name in opaque_nets:
                continue
            good = sum(1 for bit, ds in by_net.get(p.name, []) if 0 <= bit < p.width and sane(ds))
            if good != p.width:
                raise TechMappingError(
                    f"{mod.name}: output port {p.name} has {p.width - good} undriven "
                    f"or conflicting bit(s)"
                )


# ----------------------------------------------------------------------------
# Single-pass inverter-pair cancellation
# ----------------------------------------------------------------------------


def _cancel_inv_pairs(
    mod: Module,
    dirs: dict[str, _PinDirs | None],
    inv_specs: dict[str, tuple[str, str]],
) -> tuple[Module, int]:
    """Cancel inverter pairs along chains, in O(instances).

    1. Index once: for every net bit, who reads it, who drives it, and whether
       an opaque pin (unknown cell/pin direction, multi-bit reader) touches it.
    2. A *link* inv_a -> inv_b exists when inv_a.Y is read by exactly inv_b.A,
       has exactly one driver, is not a port, and is touched by nothing else.
       Each inverter has at most one successor and one predecessor, so links
       form disjoint paths (pure rings have no start and are left alone).
    3. Along a path c1..cL remove an even number k of inverters from the front
       (k = L when L is even and the final output is safe to re-source, else
       the largest even number below L).  The first survivor (or every reader
       of cL.Y when k = L) is re-pointed at c1's input.  Parity is preserved.
    4. Apply all rewrites in one final pass.
    """
    insts = mod.instances
    port_nets = {p.name for p in mod.ports}
    readers: dict[tuple[str, int], list[tuple[int, str]]] = {}
    drivers: dict[tuple[str, int], int] = {}
    opaque: set[tuple[str, int]] = set()
    inv_idx: dict[int, tuple[str, str]] = {}
    for i, inst in enumerate(insts):
        d = dirs.get(inst.cell_type)
        spec = inv_specs.get(inst.cell_type)
        if spec is not None and set(inst.connections) == set(spec) and all(
            len(sl.bits) == 1 for sl in inst.connections.values()
        ):
            inv_idx[i] = spec
        for pin, sl in inst.connections.items():
            wide = len(sl.bits) > 1
            for bit in sl.bits:
                key = (sl.net, bit)
                if d is None or (pin not in d[0] and pin not in d[1]) or wide:
                    opaque.add(key)
                elif pin in d[1]:
                    drivers[key] = drivers.get(key, 0) + 1
                else:
                    readers.setdefault(key, []).append((i, pin))

    def key_of(i: int, pin: str) -> tuple[str, int]:
        sl = insts[i].connections[pin]
        return (sl.net, sl.bits[0])

    succ: dict[int, int] = {}
    has_pred: set[int] = set()
    for i, (_a, y) in inv_idx.items():
        k = key_of(i, y)
        rs = readers.get(k, [])
        if k[0] in port_nets or k in opaque or drivers.get(k) != 1 or len(rs) != 1:
            continue
        j, pin = rs[0]
        if j == i or j not in inv_idx or pin != inv_idx[j][0]:
            continue
        succ[i] = j
        has_pred.add(j)

    removed: set[int] = set()
    rewrites: dict[tuple[int, str], NetSlice] = {}
    # dead net bit -> the slice that replaces it.  A later path may start from
    # an earlier path's dead net, so replacements are resolved transitively
    # (and a replacement that would close a loop is refused).
    dead_map: dict[tuple[str, int], NetSlice] = {}

    def resolve(sl: NetSlice) -> NetSlice:
        # Follow replacements to the terminal slice, then point every visited
        # entry straight at it (path compression) so repeated lookups are O(1).
        trail: list[tuple[str, int]] = []
        while (sl.net, sl.bits[0]) in dead_map:
            trail.append((sl.net, sl.bits[0]))
            sl = dead_map[trail[-1]]
        for key in trail:
            dead_map[key] = sl
        return sl
    pairs = 0
    for start in inv_idx:
        if start in has_pred or start not in succ:
            continue
        path = [start]
        while path[-1] in succ:
            path.append(succ[path[-1]])
        last = path[-1]
        src = insts[start].connections[inv_idx[start][0]]
        k = len(path) - len(path) % 2
        dead_key = key_of(last, inv_idx[last][1])
        dead = insts[last].connections[inv_idx[last][1]]
        if k == len(path):
            safe = (
                dead.net not in port_nets
                and dead_key not in opaque
                and drivers.get(dead_key) == 1
                and src != dead
            )
            end = src
            if safe:
                end = resolve(src)
                safe = (end.net, end.bits[0]) != dead_key
            if not safe:
                k -= 2
        if k <= 0:
            continue
        removed.update(path[:k])
        pairs += k // 2
        if k == len(path):
            dead_map[dead_key] = end
            for r, pin in readers.get(dead_key, []):
                rewrites[(r, pin)] = src
        else:
            rewrites[(path[k], inv_idx[path[k]][0])] = src

    out: list[Instance] = []
    for i, inst in enumerate(insts):
        if i in removed:
            continue
        conns = dict(inst.connections)
        for pin in conns:
            new = rewrites.get((i, pin))
            if new is not None:
                conns[pin] = resolve(new)
        out.append(Instance(
            name=inst.name,
            cell_type=inst.cell_type,
            connections=conns,
            parameters=dict(inst.parameters),
        ))
    return (
        Module(name=mod.name, ports=list(mod.ports), nets=list(mod.nets), instances=out),
        pairs,
    )
