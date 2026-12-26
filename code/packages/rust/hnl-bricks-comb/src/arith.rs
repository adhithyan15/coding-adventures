//! Arithmetic and comparison blocks.
//!
//! ## Why a ripple-carry adder?
//!
//! Adding two binary numbers by hand goes right to left, carrying a 1 when a
//! column overflows.  A **full adder** does one column; chaining W of them,
//! carry-out of column `i` into carry-in of column `i+1`, adds W-bit numbers.
//! It is slow (the carry ripples through W stages) but tiny and obviously
//! correct, which is what a teaching CPU wants.
//!
//! ```text
//!   a3 b3     a2 b2     a1 b1     a0 b0
//!    │  │      │  │      │  │      │  │
//!   ┌┴──┴┐    ┌┴──┴┐    ┌┴──┴┐    ┌┴──┴┐
//!   │ FA │◄───│ FA │◄───│ FA │◄───│ FA │◄── cin
//!   └┬──┬┘ c3 └┬───┘ c2 └┬───┘ c1 └┬───┘
//!  cout s3     s2         s1         s0
//! ```

use hnl_builder::{Bus, InstOut, NetlistBuilder, Sig};

fn one(s: Sig) -> Bus {
    vec![s]
}

// -------------------------------------------------------------------------
// Half adder
// -------------------------------------------------------------------------

/// Half adder: adds two bits, no carry in.
///
/// ```text
///   a b │ sum carry
///   ────┼───────────
///   0 0 │  0    0
///   0 1 │  1    0
///   1 0 │  1    0
///   1 1 │  0    1        sum = a XOR b,  carry = a AND b
/// ```
///
/// Returns `(sum, carry)`.  2 cells.
pub fn half_adder(b: &mut NetlistBuilder, a: Sig, x: Sig) -> (Sig, Sig) {
    (b.xor(a, x), b.and(a, x))
}

/// Defines module `half_adder` (ports `a`, `b`; outputs `sum`, `carry`).
pub fn half_adder_module(b: &mut NetlistBuilder) -> String {
    b.define_once("half_adder", |b| {
        b.define_module("half_adder", |m| {
            let a = m.input_bit("a");
            let x = m.input_bit("b");
            let (s, c) = half_adder(m, a, x);
            m.output_sig("sum", s);
            m.output_sig("carry", c);
        });
    });
    "half_adder".to_string()
}

/// Instance form of [`half_adder`].
pub fn half_adder_inst(b: &mut NetlistBuilder, inst: &str, a: Sig, x: Sig) -> (Sig, Sig) {
    let m = half_adder_module(b);
    let o = b.instance(inst, &m, &[("a", &one(a)), ("b", &one(x))]);
    (b.out_sig(&o, "sum"), b.out_sig(&o, "carry"))
}

// -------------------------------------------------------------------------
// Full adder
// -------------------------------------------------------------------------

/// Full adder: `a + b + cin` as a 2-bit result.
///
/// ```text
///   p     = a XOR b                 ("propagate": carry passes through)
///   sum   = p XOR cin
///   carry = (a AND b) OR (p AND cin)   ("generate" OR "propagate and carry in")
///
///   a b cin │ sum cout
///   ────────┼──────────
///   0 0  0  │  0   0
///   0 1  0  │  1   0
///   1 1  0  │  0   1
///   1 1  1  │  1   1
/// ```
///
/// Returns `(sum, cout)`.  5 cells.
pub fn full_adder(b: &mut NetlistBuilder, a: Sig, x: Sig, cin: Sig) -> (Sig, Sig) {
    let p = b.xor(a, x);
    let sum = b.xor(p, cin);
    let g = b.and(a, x);
    let t = b.and(p, cin);
    let cout = b.or(g, t);
    (sum, cout)
}

/// Defines module `full_adder` (ports `a`, `b`, `cin`; outputs `sum`, `cout`).
pub fn full_adder_module(b: &mut NetlistBuilder) -> String {
    b.define_once("full_adder", |b| {
        b.define_module("full_adder", |m| {
            let a = m.input_bit("a");
            let x = m.input_bit("b");
            let c = m.input_bit("cin");
            let (s, co) = full_adder(m, a, x, c);
            m.output_sig("sum", s);
            m.output_sig("cout", co);
        });
    });
    "full_adder".to_string()
}

/// Instance form of [`full_adder`].
pub fn full_adder_inst(b: &mut NetlistBuilder, inst: &str, a: Sig, x: Sig, cin: Sig) -> (Sig, Sig) {
    let m = full_adder_module(b);
    let o = b.instance(
        inst,
        &m,
        &[("a", &one(a)), ("b", &one(x)), ("cin", &one(cin))],
    );
    (b.out_sig(&o, "sum"), b.out_sig(&o, "cout"))
}

// -------------------------------------------------------------------------
// Ripple-carry adder
// -------------------------------------------------------------------------

/// W-bit ripple-carry adder: `a + b + cin`.  Returns `(sum, cout)`, `sum`
/// being W bits.  `5 * W` cells.
pub fn ripple_adder(b: &mut NetlistBuilder, a: &Bus, x: &Bus, cin: Sig) -> (Bus, Sig) {
    if !b.check_eq("ripple_adder", a.len(), x.len()) {
        return (Vec::new(), b.placeholder());
    }
    let mut carry = cin;
    let mut sum = Vec::with_capacity(a.len());
    for (&ai, &xi) in a.iter().zip(x) {
        let (s, c) = full_adder(b, ai, xi, carry);
        sum.push(s);
        carry = c;
    }
    (sum, carry)
}

/// Defines module `ripple_adder_w{w}` (ports `a`, `b` of width `w`, `cin`;
/// outputs `sum`, `cout`).  Its body is a chain of `full_adder` **instances**,
/// so the hierarchy is two levels deep.
pub fn ripple_adder_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("ripple_adder_w{w}");
    b.define_once(&name, |b| {
        full_adder_module(b);
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let x = m.input("b", w);
            let mut carry = m.input_bit("cin");
            let mut sum = Vec::new();
            for (i, (&ai, &xi)) in a.iter().zip(&x).enumerate() {
                let (s, c) = full_adder_inst(m, &format!("u_fa{i}"), ai, xi, carry);
                sum.push(s);
                carry = c;
            }
            m.output_bus("sum", &sum);
            m.output_sig("cout", carry);
        });
    });
    name
}

/// Instance form of [`ripple_adder`].
pub fn ripple_adder_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    a: &Bus,
    x: &Bus,
    cin: Sig,
) -> (Bus, Sig) {
    let m = ripple_adder_module(b, a.len());
    let o = b.instance(inst, &m, &[("a", a), ("b", x), ("cin", &one(cin))]);
    (b.out_bus(&o, "sum"), b.out_sig(&o, "cout"))
}

// -------------------------------------------------------------------------
// Incrementer / decrementer
// -------------------------------------------------------------------------

/// Incrementer: `a + cin` where `cin` is a single bit (0 or 1).  A chain of
/// half adders: the carry only continues while the bits below are all 1.
///
/// ```text
///   0111 + 1 = 1000      carry ripples through the 1s and stops at the first 0
/// ```
///
/// Returns `(sum, cout)`; `cout` is 1 exactly when `a` is all ones and
/// `cin` is 1 (the value wrapped).  `2 * W` cells.
pub fn incrementer(b: &mut NetlistBuilder, a: &Bus, cin: Sig) -> (Bus, Sig) {
    let mut carry = cin;
    let mut sum = Vec::with_capacity(a.len());
    for &ai in a {
        let (s, c) = half_adder(b, ai, carry);
        sum.push(s);
        carry = c;
    }
    (sum, carry)
}

/// Defines module `incrementer_w{w}` (ports `a`, `cin`; outputs `sum`, `cout`).
pub fn incrementer_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("incrementer_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let cin = m.input_bit("cin");
            let (s, c) = incrementer(m, &a, cin);
            m.output_bus("sum", &s);
            m.output_sig("cout", c);
        });
    });
    name
}

/// Instance form of [`incrementer`].
pub fn incrementer_inst(b: &mut NetlistBuilder, inst: &str, a: &Bus, cin: Sig) -> (Bus, Sig) {
    let m = incrementer_module(b, a.len());
    let o = b.instance(inst, &m, &[("a", a), ("cin", &one(cin))]);
    (b.out_bus(&o, "sum"), b.out_sig(&o, "cout"))
}

/// Decrementer: `a - bin` where `bin` is a single bit.  Bit `i` flips when
/// every bit below it is 0 (the "borrow" reaches it).
///
/// ```text
///   1000 - 1 = 0111      borrow ripples through the 0s and stops at the first 1
/// ```
///
/// Returns `(diff, bout)`; `bout` is 1 when `a` is 0 and `bin` is 1 (wrapped).
/// `3 * W` cells.
pub fn decrementer(b: &mut NetlistBuilder, a: &Bus, bin: Sig) -> (Bus, Sig) {
    let mut borrow = bin;
    let mut diff = Vec::with_capacity(a.len());
    for &ai in a {
        diff.push(b.xor(ai, borrow));
        let na = b.not(ai);
        borrow = b.and(na, borrow);
    }
    (diff, borrow)
}

/// Defines module `decrementer_w{w}` (ports `a`, `bin`; outputs `diff`, `bout`).
pub fn decrementer_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("decrementer_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let bin = m.input_bit("bin");
            let (d, bo) = decrementer(m, &a, bin);
            m.output_bus("diff", &d);
            m.output_sig("bout", bo);
        });
    });
    name
}

/// Instance form of [`decrementer`].
pub fn decrementer_inst(b: &mut NetlistBuilder, inst: &str, a: &Bus, bin: Sig) -> (Bus, Sig) {
    let m = decrementer_module(b, a.len());
    let o = b.instance(inst, &m, &[("a", a), ("bin", &one(bin))]);
    (b.out_bus(&o, "diff"), b.out_sig(&o, "bout"))
}

// -------------------------------------------------------------------------
// Subtractor
// -------------------------------------------------------------------------

/// Subtractor by add-invert: `a - b - bin`.
///
/// Two's complement says `-b = NOT b + 1`, so `a - b = a + NOT b + 1`: invert
/// every bit of `b` and feed a carry-in of 1 into an ordinary adder.  With a
/// borrow-in the carry-in is `NOT bin`.  The adder's carry-out is then the
/// inverse of the borrow:
///
/// ```text
///   a - b - bin  =  a + (NOT b) + (NOT bin)        carry-out = 1  <=>  no borrow
/// ```
///
/// Returns `(diff, bout)` where `bout` = 1 means `a < b + bin` (borrowed).
/// `5 * W + W + 2` cells.
pub fn subtractor(b: &mut NetlistBuilder, a: &Bus, x: &Bus, bin: Sig) -> (Bus, Sig) {
    let nx = b.not_bus(x);
    let cin = b.not(bin);
    let (diff, cout) = ripple_adder(b, a, &nx, cin);
    let bout = b.not(cout);
    (diff, bout)
}

/// Defines module `subtractor_w{w}` (ports `a`, `b`, `bin`; outputs `diff`, `bout`).
pub fn subtractor_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("subtractor_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let x = m.input("b", w);
            let bin = m.input_bit("bin");
            let (d, bo) = subtractor(m, &a, &x, bin);
            m.output_bus("diff", &d);
            m.output_sig("bout", bo);
        });
    });
    name
}

/// Instance form of [`subtractor`].
pub fn subtractor_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    a: &Bus,
    x: &Bus,
    bin: Sig,
) -> (Bus, Sig) {
    let m = subtractor_module(b, a.len());
    let o = b.instance(inst, &m, &[("a", a), ("b", x), ("bin", &one(bin))]);
    (b.out_bus(&o, "diff"), b.out_sig(&o, "bout"))
}

// -------------------------------------------------------------------------
// Comparators
// -------------------------------------------------------------------------

/// Equality comparator: 1 when `a == b`.  One `XNOR2` per bit says "this bit
/// agrees"; an AND tree demands that every bit agrees.  `W + ceil((W-1)/3)`
/// cells.
pub fn equal(b: &mut NetlistBuilder, a: &Bus, x: &Bus) -> Sig {
    if !b.check_eq("equal", a.len(), x.len()) {
        return b.placeholder();
    }
    let agree: Vec<Sig> = a.iter().zip(x).map(|(&p, &q)| b.xnor(p, q)).collect();
    b.and_n(&agree)
}

/// Defines module `equal_w{w}` (ports `a`, `b`; output `eq`).
pub fn equal_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("equal_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let x = m.input("b", w);
            let e = equal(m, &a, &x);
            m.output_sig("eq", e);
        });
    });
    name
}

/// Instance form of [`equal`].
pub fn equal_inst(b: &mut NetlistBuilder, inst: &str, a: &Bus, x: &Bus) -> Sig {
    let m = equal_module(b, a.len());
    let o: InstOut = b.instance(inst, &m, &[("a", a), ("b", x)]);
    b.out_sig(&o, "eq")
}

/// Zero detect: 1 when every bit of `a` is 0 (`NOR` of all bits).
pub fn is_zero(b: &mut NetlistBuilder, a: &Bus) -> Sig {
    b.nor_n(a)
}

/// Defines module `is_zero_w{w}` (port `a`; output `z`).
pub fn is_zero_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("is_zero_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let z = is_zero(m, &a);
            m.output_sig("z", z);
        });
    });
    name
}

/// Instance form of [`is_zero`].
pub fn is_zero_inst(b: &mut NetlistBuilder, inst: &str, a: &Bus) -> Sig {
    let m = is_zero_module(b, a.len());
    let o = b.instance(inst, &m, &[("a", a)]);
    b.out_sig(&o, "z")
}

/// 1 when `a` equals the constant `value` (bits of `value` above `a`'s width
/// must be zero).  Each bit contributes itself or its inverse to an AND tree.
pub fn equals_const(b: &mut NetlistBuilder, a: &Bus, value: u64) -> Sig {
    if a.len() < 64 && value >> a.len() != 0 {
        b.fail(hnl_builder::BuildError::BadParameter(format!(
            "constant {value} does not fit in {} bits",
            a.len()
        )));
        return b.placeholder();
    }
    let lits: Vec<Sig> = a
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            if i < 64 && (value >> i) & 1 == 1 {
                s
            } else {
                b.not(s)
            }
        })
        .collect();
    b.and_n(&lits)
}
