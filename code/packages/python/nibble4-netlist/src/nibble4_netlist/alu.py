"""4-bit ALU netlist builder (Nibble-4 block 1).

Mirrors ``arithmetic`` (``half_adder`` -> ``full_adder`` -> ripple adder) and
``intel4004_gatelevel.alu.GateALU``; see PF46 section 6.2.

One adder, five operations
--------------------------
The 4004's trick is that SUB, IAC and ADD are all the *same* adder with the
operands conditioned first::

    ADD Rn :  ACC + Rn  + CY          b_eff = Rn        cin = CY
    SUB Rn :  ACC + ~Rn + ~CY         b_eff = ~Rn       cin = ~CY   (CY=1: no borrow)
    IAC    :  ACC + 0   + 1           b_eff = 0         cin = 1
    CMA    :  ~ACC                    (adder unused; four NOT gates)
    TCS    :  9 + CY, then CY <- 0    (adder unused; constants + one NOT)

Operand conditioning, per bit and for the carry::

    b_eff[i] = (b[i] XOR sub) AND NOT iac        sub=1 inverts, iac=1 zeroes
    cin      = (CY XOR sub) OR iac               ADD: CY   SUB: ~CY   IAC: 1

Full adder (the truth table the oracle's ``full_adder`` implements)::

    a b cin | sum cout          sum  = a XOR b XOR cin
    --------+---------          cout = (a AND b) OR (cin AND (a XOR b))
    0 0  0  |  0    0           5 cells: XOR2 x2, AND2 x2, OR2
    0 0  1  |  1    0
    0 1  0  |  1    0           Built exactly like arithmetic.full_adder:
    0 1  1  |  0    1             half_adder(a, b)   -> s1, c1
    1 0  0  |  1    0             half_adder(s1,cin) -> sum, c2
    1 0  1  |  0    1             cout = c1 OR c2
    1 1  0  |  0    1
    1 1  1  |  1    1

Op encoding (3 bits).  Only the pattern needed to tell ops apart is decoded,
so the decode is a handful of gates; bit patterns not listed are "don't care"
that still produce a deterministic value::

    op[2:0]   op     decode used
    000       ADD    sub = op0 AND NOT op1      (so op=101 also subtracts; adder unused)
    001       SUB    iac = op1 AND NOT op0
    010       IAC    cma = op1 AND op0 AND NOT op2
    011       CMA    tcs = op2
    1xx       TCS

Result and carry-out selection::

    y    = tcs ? {1,0,CY,~CY}(MSB..LSB) : cma ? ~ACC : adder_sum
    cout = tcs ? 0 : cma ? CY (carry untouched) : adder_cout

TCS spelled out: 9 = 1001b, 10 = 1010b, so ``y = 9 + CY`` has bit0 = ~CY,
bit1 = CY, bit2 = 0, bit3 = 1.  (PF46 sketches running TCS through the adder;
this builder uses the direct form because it is cheaper.  Behaviour is
identical and is checked against the gate-level CPU.)
"""

from __future__ import annotations

from gate_netlist_format import Netlist

from nibble4_netlist.builder import Bus, NetlistBuilder, Sig

OP_ADD, OP_SUB, OP_IAC, OP_CMA, OP_TCS = 0, 1, 2, 3, 4


def half_adder(b: NetlistBuilder, x: Sig, y: Sig) -> tuple[Sig, Sig]:
    """sum = x XOR y, carry = x AND y  (2 cells)."""
    return b.xor(x, y), b.and_(x, y)


def full_adder(b: NetlistBuilder, x: Sig, y: Sig, cin: Sig) -> tuple[Sig, Sig]:
    """Two half adders and an OR (5 cells), as in ``arithmetic.full_adder``."""
    s1, c1 = half_adder(b, x, y)
    s, c2 = half_adder(b, s1, cin)
    return s, b.or_(c1, c2)


def ripple_adder(b: NetlistBuilder, x: Bus, y: Bus, cin: Sig) -> tuple[Bus, Sig]:
    """Chain of full adders, carry rippling LSB to MSB."""
    out: Bus = []
    carry = cin
    for xi, yi in zip(x, y, strict=True):
        s, carry = full_adder(b, xi, yi, carry)
        out.append(s)
    return out, carry


def alu(b: NetlistBuilder, a: Bus, rn: Bus, cy: Sig, op: Bus) -> tuple[Bus, Sig]:
    """Emit the ALU into ``b``; returns ``(y, cout)`` wires.

    ``a`` = accumulator, ``rn`` = register operand, ``cy`` = carry flag,
    ``op`` = 3-bit operation code (see module docstring).
    """
    op0, op1, op2 = op
    n_op0, n_op1, n_op2 = b.not_(op0), b.not_(op1), b.not_(op2)
    sub = b.and_(op0, n_op1)
    iac = b.and_(op1, n_op0)
    cma = b.and_(op1, op0, n_op2)
    tcs = op2
    n_iac = b.not_(iac)

    b_eff = [b.and_(b.xor(bi, sub), n_iac) for bi in rn]
    cin = b.or_(b.xor(cy, sub), iac)
    total, cout = ripple_adder(b, a, b_eff, cin)

    n_cy = b.not_(cy)
    tcs_val = [n_cy, cy, b.const(0), b.const(1)]
    y: Bus = []
    for i in range(4):
        not_a = b.not_(a[i])
        y.append(b.mux(b.mux(total[i], not_a, cma), tcs_val[i], tcs))

    cout_final = b.and_(b.mux(cout, cy, cma), b.not_(tcs))
    return y, cout_final


def build_alu_netlist() -> Netlist:
    """Stand-alone ALU: ports ``a[4] b[4] cy op[3]`` -> ``y[4] cout``."""
    b = NetlistBuilder("nibble4_alu")
    a, rn, cy, op = b.input("a", 4), b.input("b", 4), b.input("cy"), b.input("op", 3)
    y, cout = alu(b, a, rn, cy[0], op)
    b.output("y", 4).drive(y)
    b.output("cout").drive(cout)
    return b.finish()
