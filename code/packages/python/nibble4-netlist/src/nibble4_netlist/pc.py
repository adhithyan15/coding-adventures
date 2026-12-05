"""Program-counter netlist builder (Nibble-4 block 2b).

Mirrors ``intel4004_gatelevel.pc.ProgramCounter`` (``load`` and ``increment``);
``increment2`` is not needed because Nibble-4 fetches one byte per clock
(PF46 section 6.1).  The width ``W`` is a parameter: 12 for the architectural
machine, 8 for the Tiny Tapeout profile.

One half-adder chain does both "count" and "hold"
-------------------------------------------------
Instead of a separate hold mux, the incrementer's carry-in *is* the ``inc``
control.  ``inc = 0`` adds 0 (hold), ``inc = 1`` adds 1::

    c[0] = inc
    next[i] = pc[i] XOR c[i]          half adder: sum
    c[i+1]  = pc[i] AND c[i]          half adder: carry

    pc = 0b0111, inc = 1:  c = 1,1,1,1  ->  next = 1000   (carry ripples)
    pc = 0b0111, inc = 0:  c = 0,0,0,0  ->  next = 0111   (hold)

Then one MUX2 per bit lets a jump override it::

    d[i] = load ? addr[i] : next[i]        (load wins over inc)

Cost: W DFF_R, W XOR2 + W AND2 (the incrementer; the top AND is unused and
dropped), W MUX2.  Reset (async) clears the PC to 0.
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import Bus, NetlistBuilder, Sig


def program_counter(
    b: NetlistBuilder, clk: Sig, rst: Sig, inc: Sig, load: Sig, addr: Bus
) -> Bus:
    """Emit a ``len(addr)``-bit PC; returns the Q bus."""
    q = b.wires("pc", len(addr))
    carry = inc
    for i in range(len(addr)):
        nxt = b.xor(q[i], carry)
        if i + 1 < len(addr):
            carry = b.and_(q[i], carry)
        b.dff_r(b.mux(nxt, addr[i], load), clk, rst, q[i])
    return q


def build_pc_netlist(width: int = 12) -> Netlist:
    """Ports ``clk rst inc load addr[W]`` -> ``pc[W]``."""
    b = NetlistBuilder(f"nibble4_pc{width}")
    clk, rst = b.input("clk")[0], b.input("rst")[0]
    inc, load = b.input("inc")[0], b.input("load")[0]
    addr = b.input("addr", width)
    b.output("pc", width).drive(program_counter(b, clk, rst, inc, load, addr))
    return b.finish()
