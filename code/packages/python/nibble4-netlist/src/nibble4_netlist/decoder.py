"""Instruction decoder netlist builder (Nibble-4 block 3b).

Mirrors ``intel4004_gatelevel.decoder.decode`` but reduced to the 16 opcodes
of PF46 section 4 (14 measured + NOP + CLC).  Pure combinational logic from
the 8-bit opcode byte ``op[7:0]`` (``op[7]`` is the MSB).

Family detection is "match the high nibble, then maybe the low nibble"::

    LDM  = 1101 ....      hi == D                       (AND4 of 4 literals)
    LD   = 1010 ....      XCH = 1011 ....   ADD = 1000 ....   SUB = 1001 ....
    BBL  = 1100 ....      JUN = 0100 ....   JMS = 0101 ....   JCN = 0001 ....
    FIM  = 0010 ...0      (0010 ...1 is SRC: unimplemented)
    HLT  = 0000 0001
    IAC  = 1111 0010      CMA = 1111 0100   TCS = 1111 1001   CLC = 1111 0001

Every other byte (INC, ISZ, SRC, FIN, JIN, I/O, the other accumulator ops) is
**decoded as NOP**: ``nop`` is high for 0x00 *and* for every unimplemented
byte, so a stray byte never wedges the machine (PF46 section 4.3).  Exactly
one of the 16 one-hot outputs is high for every byte.

``two_byte`` is high for FIM, JCN, JUN, JMS.  One deliberate difference from
the oracle: the oracle's ``is_two_byte`` also covers ISZ, which Nibble-4 does
not implement, so here ISZ is a one-byte NOP.

ALU control lines (feeding ``alu.py``, op encoding ADD=0 SUB=1 IAC=2 CMA=3
TCS=4)::

    alu_op[0] = sub OR cma        alu_op[1] = iac OR cma        alu_op[2] = tcs
    use_alu   = add OR sub OR iac OR cma OR tcs
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import Bus, NetlistBuilder, Sig

# One-hot outputs, in port order.
ONE_HOT = (
    "nop", "hlt", "ldm", "ld", "xch", "add", "sub", "iac", "cma", "tcs",
    "clc", "fim", "jcn", "jun", "jms", "bbl",
)  # fmt: skip


def decoder_block(b: NetlistBuilder, op: Bus) -> dict[str, Sig]:
    """Emit the decoder; returns a dict of named output wires."""
    inv: dict[int, Sig] = {}

    def lit(i: int, want: int) -> Sig:
        if want:
            return op[i]
        if i not in inv:
            inv[i] = b.not_(op[i])
        return inv[i]

    def nibble(hi: bool, value: int) -> Sig:
        base = 4 if hi else 0
        return b.and_(*(lit(base + k, (value >> k) & 1) for k in range(4)))

    hi_cache: dict[int, Sig] = {}

    def hi(value: int) -> Sig:
        if value not in hi_cache:
            hi_cache[value] = nibble(True, value)
        return hi_cache[value]

    out: dict[str, Sig] = {
        "hlt": b.and_(hi(0), nibble(False, 1)),
        "ldm": hi(0xD),
        "ld": hi(0xA),
        "xch": hi(0xB),
        "add": hi(0x8),
        "sub": hi(0x9),
        "iac": b.and_(hi(0xF), nibble(False, 0x2)),
        "cma": b.and_(hi(0xF), nibble(False, 0x4)),
        "tcs": b.and_(hi(0xF), nibble(False, 0x9)),
        "clc": b.and_(hi(0xF), nibble(False, 0x1)),
        "fim": b.and_(hi(0x2), lit(0, 0)),
        "jcn": hi(0x1),
        "jun": hi(0x4),
        "jms": hi(0x5),
        "bbl": hi(0xC),
    }
    others = list(out.values())
    # NOP = none of the other fifteen.  OR4 x4 -> OR4 -> NOT.
    groups = [b.or_(*others[i : i + 4]) for i in range(0, 15, 4)]  # 4+4+4+3
    out["nop"] = b.not_(b.or_(*groups))
    out["two_byte"] = b.or_(out["fim"], out["jcn"], out["jun"], out["jms"])
    out["alu_op0"] = b.or_(out["sub"], out["cma"])
    out["alu_op1"] = b.or_(out["iac"], out["cma"])
    out["alu_op2"] = out["tcs"]
    out["use_alu"] = b.or_(*(b.or_(out["add"], out["sub"], out["iac"]), out["cma"], out["tcs"]))
    return out


def build_decoder_netlist() -> Netlist:
    """Port ``op[8]`` -> 16 one-hot bits, ``two_byte``, ``alu_op[3]``, ``use_alu``."""
    b = NetlistBuilder("nibble4_decoder")
    op = b.input("op", 8)
    sigs = decoder_block(b, op)
    for name in ONE_HOT:
        b.output(name).drive(sigs[name])
    b.output("two_byte").drive(sigs["two_byte"])
    b.output("alu_op", 3).drive([sigs["alu_op0"], sigs["alu_op1"], sigs["alu_op2"]])
    b.output("use_alu").drive(sigs["use_alu"])
    return b.finish()
