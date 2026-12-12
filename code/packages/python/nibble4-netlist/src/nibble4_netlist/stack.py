"""3-level return-address stack netlist builder (Nibble-4 block 3a).

Mirrors ``intel4004_gatelevel.stack.HardwareStack``; PF46 section 5.

State: three ``W``-bit slots S0 S1 S2 and a 2-bit pointer ``ptr`` that only
ever holds 0, 1 or 2 (it counts modulo 3).  Oracle behaviour::

    push(a):  S[ptr] <- a;   ptr <- (ptr + 1) mod 3
    pop():    ptr <- (ptr - 1) mod 3;   return S[ptr]

There is no overflow or underflow detection: a fourth push silently overwrites
the oldest address.

Netlist view
------------
``top`` is combinational: it always shows ``S[(ptr - 1) mod 3]``, the value a
pop *would* return.  In a pop clock the CPU copies ``top`` into the PC while
the edge moves ``ptr`` down by one, so "decrement then read" collapses into
"read the slot below the pointer, then decrement"::

    ptr   0   1   2
    top   S2  S0  S1          (the slot just below ptr, wrapping)

The pointer is decoded to one-hot (``is0``, ``is1``, ``is2``) and the next
pointer is built from it, with no adder::

    push:  0->1  1->2  2->0      p0' = is0   p1' = is1
    pop :  0->2  1->0  2->1      p0' = is2   p1' = is0
    else:  hold

    encoding   ptr0=00   ptr1=01   ptr2=10   (11 is unreachable)

Slot k loads ``din`` when ``push AND is_k``.  If ``push`` and ``pop`` are both
asserted, push wins (the control unit never does that).  Reset clears every
slot and the pointer to 0.

Cost: 3W + 2 DFF_R, 3W + 2 hold MUX2, 2W read MUX2, a handful of gates.
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import Bus, NetlistBuilder, Sig


def return_stack(
    b: NetlistBuilder, clk: Sig, rst: Sig, push: Sig, pop: Sig, din: Bus
) -> tuple[Bus, Bus]:
    """Emit the stack; returns ``(top, ptr)`` where ``ptr`` is the 2-bit pointer."""
    p0, p1 = b.wire("ptr0"), b.wire("ptr1")
    n0, n1 = b.not_(p0), b.not_(p1)
    is0, is1, is2 = b.and_(n0, n1), b.and_(p0, n1), b.and_(p1, n0)

    slots = [b.reg_we(din, b.and_(push, sel), clk, rst) for sel in (is0, is1, is2)]

    d0 = b.mux(b.mux(p0, is2, pop), is0, push)
    d1 = b.mux(b.mux(p1, is0, pop), is1, push)
    b.dff_r(d0, clk, rst, p0)
    b.dff_r(d1, clk, rst, p1)

    # top = ptr==0 ? S2 : ptr==1 ? S0 : S1
    top = [
        b.mux(b.mux(slots[1][i], slots[0][i], is1), slots[2][i], is0)
        for i in range(len(din))
    ]
    return top, [p0, p1]


def build_stack_netlist(width: int = 12) -> Netlist:
    """Ports ``clk rst push pop din[W]`` -> ``top[W] ptr[2]``."""
    b = NetlistBuilder(f"nibble4_stack{width}")
    clk, rst = b.input("clk")[0], b.input("rst")[0]
    push, pop = b.input("push")[0], b.input("pop")[0]
    din = b.input("din", width)
    top, ptr = return_stack(b, clk, rst, push, pop, din)
    b.output("top", width).drive(top)
    b.output("ptr", 2).drive(ptr)
    return b.finish()
