"""Register file R0-R15 netlist builder (Nibble-4 block 2a).

Mirrors ``intel4004_gatelevel.registers.RegisterFile``; PF46 section 5/9.

Picture::

   wa[3:0] --> 4-to-16 decoder --> dec[0..15] --+
   wa[3:1] --> 3-to-8  decoder --> pdec[0..7] --+--> per-register write enable
   we, pair_we ---------------------------------+
                                                       we_i = (we AND dec_i)
   wd[3:0]    --+--> R0  R2  R4 ... (even regs)               OR (pair_we AND pdec_(i>>1))
   wd_lo[3:0] --+--> R1  R3  R5 ... (odd regs, pair writes only)

   each Ri = 4 x (DFF_R + hold MUX2)           (see registers.py)

   ra[3:0] --> four 16:1 muxes (15 MUX2 each, a binary tree) --> rd[3:0]

Single write (``we``): ``R[wa] <- wd``.
Pair write (``pair_we``): ``R[wa & 14] <- wd`` and ``R[wa | 1] <- wd_lo`` in the
*same* clock; this is what ``FIM Pp,D`` needs (``wd = D[7:4]``, ``wd_lo =
D[3:0]``, ``wa = 2p``).  Even registers take ``wd`` and odd registers take
``wd_lo`` when ``pair_we`` is 1; otherwise both take ``wd``.

Reading is combinational: ``rd`` shows ``R[ra]`` at all times, so a value
written on a clock edge is visible right after that edge.

The 16:1 mux tree selects with ``ra[0]`` at the leaves and ``ra[3]`` at the
root::

    level 0: 8 MUX2 pick between (R0,R1) (R2,R3) ...   select = ra[0]
    level 1: 4 MUX2 ...                                select = ra[1]
    level 2: 2 MUX2                                    select = ra[2]
    level 3: 1 MUX2                                    select = ra[3]
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import Bus, NetlistBuilder, Sig


def decoder(b: NetlistBuilder, addr: Bus) -> list[Sig]:
    """n-to-2**n one-hot decoder: output ``i`` is 1 iff ``addr == i``."""
    inv = [b.not_(x) for x in addr]
    outs = []
    for i in range(1 << len(addr)):
        lits = [addr[k] if (i >> k) & 1 else inv[k] for k in range(len(addr))]
        outs.append(b.and_(*lits))
    return outs


def mux_tree(b: NetlistBuilder, items: list[Sig], sel: Bus) -> Sig:
    """2**len(sel):1 mux; ``sel[0]`` chooses at the leaves."""
    level = items
    for s in sel:
        level = [b.mux(level[i], level[i + 1], s) for i in range(0, len(level), 2)]
    return level[0]


def register_file(
    b: NetlistBuilder,
    clk: Sig,
    rst: Sig,
    ra: Bus,
    wa: Bus,
    we: Sig,
    pair_we: Sig,
    wd: Bus,
    wd_lo: Bus,
) -> tuple[Bus, list[Bus]]:
    """Emit the file; returns ``(rd, regs)`` (read bus, and each Ri's Q bus)."""
    dec = decoder(b, wa)
    pdec = decoder(b, wa[1:])
    d_odd = b.mux_bus(wd, wd_lo, pair_we)  # even regs take wd directly
    regs: list[Bus] = []
    for i in range(16):
        en = b.or_(b.and_(we, dec[i]), b.and_(pair_we, pdec[i >> 1]))
        regs.append(b.reg_we(wd if i % 2 == 0 else d_odd, en, clk, rst))
    rd = [mux_tree(b, [regs[r][bit] for r in range(16)], ra) for bit in range(4)]
    return rd, regs


def build_regfile_netlist() -> Netlist:
    """Ports ``clk rst ra[4] wa[4] we pair_we wd[4] wd_lo[4]`` -> ``rd[4]``."""
    b = NetlistBuilder("nibble4_regfile")
    clk, rst = b.input("clk")[0], b.input("rst")[0]
    ra, wa = b.input("ra", 4), b.input("wa", 4)
    we, pair_we = b.input("we")[0], b.input("pair_we")[0]
    wd, wd_lo = b.input("wd", 4), b.input("wd_lo", 4)
    rd, _ = register_file(b, clk, rst, ra, wa, we, pair_we, wd, wd_lo)
    b.output("rd", 4).drive(rd)
    return b.finish()
