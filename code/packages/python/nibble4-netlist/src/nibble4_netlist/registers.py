"""Accumulator and carry-flag netlist builders (Nibble-4 block 1b).

Mirrors ``intel4004_gatelevel.registers.Accumulator`` / ``CarryFlag``.

A register that only loads when told to
---------------------------------------
A bare D flip-flop copies D on *every* clock edge.  To make "write only when
``we`` is 1" we feed Q back through a 2:1 mux::

              +-----+
     q  ----->|0    |
              | MUX |--> D --[DFF_R]--+--> q
     d  ----->|1    |      ^          |
              +--S--+      |          |
                 ^         clk        +--- (feedback to mux input 0)
                 we

``we=0``: D = Q, the flop reloads its own value (holds).  ``we=1``: D = d.
Reset is the flop's asynchronous ``R`` pin: ``rst=1`` forces Q=0 at once,
matching the oracle's all-zero power-up and reset state.

Cost: 5 flops (4 ACC + 1 CY) and 5 muxes.
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import NetlistBuilder


def build_acc_carry_netlist() -> Netlist:
    """Ports ``clk rst acc_d[4] acc_we cy_d cy_we`` -> ``acc[4] cy``."""
    b = NetlistBuilder("nibble4_acc_carry")
    clk, rst = b.input("clk")[0], b.input("rst")[0]
    acc_d, acc_we = b.input("acc_d", 4), b.input("acc_we")[0]
    cy_d, cy_we = b.input("cy_d")[0], b.input("cy_we")[0]
    b.output("acc", 4).drive(b.reg_we(acc_d, acc_we, clk, rst))
    b.output("cy").drive(b.reg_we([cy_d], cy_we, clk, rst))
    return b.finish()
