//! # `BvDomain`: write a specification once, enumerate it and bit-blast it
//!
//! A specification is a function from bit-vectors to bit-vectors. VER18 needs it in two
//! forms: **symbolic**, as AIG edges that a miter can XOR against the netlist, and
//! **concrete**, evaluated on real values for enumeration and for replaying a counterexample.
//! Writing it twice invites the two copies to drift. Instead the specification is written
//! once, against this trait, and run in either domain:
//!
//! ```text
//!                        fn eval<D: BvDomain>(&self, d: &mut D, io) -> outputs
//!                                         |
//!                    +--------------------+--------------------+
//!                    v                                         v
//!             Concrete (64 lanes)                        Symbolic (AIG edges)
//!        bit j of every value is one u64:           bit j of every value is an Edge:
//!        lane l of word j = bit j of pattern l      the miter reads them directly
//! ```
//!
//! ## The two value types
//!
//! A bit-vector value is LSB first (`v[0]` is bit 0). [`Symbolic`] uses `bit_blaster::BitVec`.
//! [`Concrete`] uses `Vec<u64>` ([`Lanes`]): **bit-sliced**, so one operation evaluates 64
//! patterns at once. A single value (a replay) is all 64 lanes equal, read from lane 0.
//!
//! ```text
//!   the 3-bit values 5, 2, 7 in lanes 0, 1, 2 (other lanes 0):
//!     word[0] (bit 0) = 0b101      lane0: 1  lane1: 0  lane2: 1
//!     word[1] (bit 1) = 0b100      lane0: 0  lane1: 1  lane2: 1
//!     word[2] (bit 2) = 0b101      lane0: 1  lane1: 0  lane2: 1
//! ```
//!
//! ## Independence (VER18 section 7.5)
//!
//! `Concrete` does **not** call the AIG builder. Its adder is its own ripple-carry over `u64`
//! words, written below, so a bug in `bit_blaster::bv::add` is not shared with the side that
//! checks it. A claim may add a native Rust-integer function as a third form
//! (`Claim::with_native`) which enumeration compares lane by lane.
//!
//! ## Total on hostile specs: faults, not panics
//!
//! A specification is author code, but it is still run over untrusted widths. `bit_blaster`'s
//! operations `assert!` on a width mismatch; here every operation checks first. A violation
//! sets the domain's **sticky fault** (the first one is kept), returns a harmless zero value
//! of a sensible width, and short-circuits every later operation. The caller reads
//! [`BvDomain::fault`] after the specification returns and refuses the claim (`HW10`) if it is
//! set. Widths are capped at [`MAX_WIDTH`] and the symbolic domain stops at `max_ands`.
//!
//! ## What is in it
//!
//! `and or xor not add sub eq ult mux`, constants, `slice`, `concat`. Booleans are 1-bit
//! vectors (`eq`, `ult` return one, `mux` takes one). More operations are added only when a
//! test needs them.

use bit_blaster::aig::Aig;
use bit_blaster::bv::{self, BitVec};
use std::fmt;

/// The widest value either domain will make: 2^16 bits.
pub const MAX_WIDTH: usize = 1 << 16;

/// A concrete bit-vector: word `j` holds bit `j` of 64 patterns, one per lane.
pub type Lanes = Vec<u64>;

/// What went wrong inside a domain (the first fault is kept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainFault {
    /// Two operands of different widths.
    WidthMismatch {
        /// The operation.
        op: &'static str,
        /// Left width.
        left: usize,
        /// Right width.
        right: usize,
    },
    /// An operand that must be one bit (a condition, a predicate) is not.
    NotOneBit {
        /// The operation.
        op: &'static str,
        /// The width given.
        got: usize,
    },
    /// A slice outside the value, or with `hi < lo`.
    BadSlice {
        /// The value's width.
        width: usize,
        /// The high index.
        hi: usize,
        /// The low index.
        lo: usize,
    },
    /// A value wider than [`MAX_WIDTH`].
    TooWide {
        /// The operation.
        op: &'static str,
        /// The width asked for.
        width: usize,
    },
    /// The symbolic domain grew past its AND budget.
    TooLarge {
        /// ANDs in the graph.
        ands: usize,
        /// The budget.
        max: usize,
    },
}

impl fmt::Display for DomainFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DomainFault::WidthMismatch { op, left, right } => {
                write!(f, "{op}: operand widths {left} and {right} differ")
            }
            DomainFault::NotOneBit { op, got } => {
                write!(f, "{op}: expected a 1-bit value, got {got} bits")
            }
            DomainFault::BadSlice { width, hi, lo } => {
                write!(f, "slice [{hi}:{lo}] is outside a {width}-bit value")
            }
            DomainFault::TooWide { op, width } => {
                write!(f, "{op}: width {width} is above the maximum {MAX_WIDTH}")
            }
            DomainFault::TooLarge { ands, max } => {
                write!(
                    f,
                    "the specification grew the graph to {ands} AND nodes (budget {max})"
                )
            }
        }
    }
}

/// Bit-vector operations a specification is written against. See the module documentation.
pub trait BvDomain {
    /// A bit-vector value in this domain.
    type V: Clone + fmt::Debug;

    /// The width of `v`.
    fn width(&self, v: &Self::V) -> usize;
    /// The constant `value` truncated to `width` bits (bits above 127 are 0).
    fn constant(&mut self, width: usize, value: u128) -> Self::V;
    /// Bitwise NOT.
    fn not(&mut self, a: &Self::V) -> Self::V;
    /// Bitwise AND (equal widths).
    fn and(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Bitwise OR (equal widths).
    fn or(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Bitwise XOR (equal widths).
    fn xor(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Addition modulo 2^width (equal widths).
    fn add(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Subtraction modulo 2^width (equal widths).
    fn sub(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `a == b` as a 1-bit value (equal widths).
    fn eq(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Unsigned `a < b` as a 1-bit value (equal widths).
    fn ult(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `if c then t else e`; `c` is 1 bit, `t` and `e` have equal widths.
    fn mux(&mut self, c: &Self::V, t: &Self::V, e: &Self::V) -> Self::V;
    /// Bits `lo..=hi` of `a`, as a value of width `hi - lo + 1`.
    fn slice(&mut self, a: &Self::V, hi: usize, lo: usize) -> Self::V;
    /// `hi` above `lo`: the result's bit 0 is `lo`'s bit 0.
    fn concat(&mut self, hi: &Self::V, lo: &Self::V) -> Self::V;
    /// The first fault, if any operation was misused.
    fn fault(&self) -> Option<&DomainFault>;

    /// Bit `k` of `a` as a 1-bit value (a `slice`).
    fn bit(&mut self, a: &Self::V, k: usize) -> Self::V {
        self.slice(a, k, k)
    }
}

// ------------------------------------------------------------------ Concrete --

/// The concrete domain: 64 patterns at once, bit-sliced. See the module documentation.
#[derive(Debug, Default)]
pub struct Concrete {
    fault: Option<DomainFault>,
}

impl Concrete {
    /// A fresh domain with no fault.
    pub fn new() -> Concrete {
        Concrete::default()
    }

    fn set(&mut self, f: DomainFault) {
        if self.fault.is_none() {
            self.fault = Some(f);
        }
    }

    /// Both operands usable: no earlier fault, and equal widths.
    fn pair(&mut self, op: &'static str, a: &Lanes, b: &Lanes) -> bool {
        if self.fault.is_some() {
            return false;
        }
        if a.len() != b.len() {
            self.set(DomainFault::WidthMismatch {
                op,
                left: a.len(),
                right: b.len(),
            });
            return false;
        }
        true
    }

    /// A ripple-carry sum of `a`, `b` and the carry-in word `cin`; returns the sum bits and the
    /// final carry. Written here on `u64` words, not through the AIG builder.
    fn ripple(a: &Lanes, b: &Lanes, cin: u64) -> (Lanes, u64) {
        let mut carry = cin;
        let mut out = Vec::with_capacity(a.len());
        for (&x, &y) in a.iter().zip(b) {
            let half = x ^ y;
            out.push(half ^ carry);
            carry = (x & y) | (carry & half);
        }
        (out, carry)
    }
}

impl BvDomain for Concrete {
    type V = Lanes;

    fn width(&self, v: &Lanes) -> usize {
        v.len()
    }

    fn constant(&mut self, width: usize, value: u128) -> Lanes {
        if self.fault.is_some() {
            return Vec::new();
        }
        if width > MAX_WIDTH {
            self.set(DomainFault::TooWide {
                op: "constant",
                width,
            });
            return Vec::new();
        }
        (0..width)
            .map(|j| {
                if j < 128 && (value >> j) & 1 == 1 {
                    !0
                } else {
                    0
                }
            })
            .collect()
    }

    fn not(&mut self, a: &Lanes) -> Lanes {
        a.iter().map(|&w| !w).collect()
    }

    fn and(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("and", a, b) {
            return vec![0; a.len()];
        }
        a.iter().zip(b).map(|(&x, &y)| x & y).collect()
    }

    fn or(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("or", a, b) {
            return vec![0; a.len()];
        }
        a.iter().zip(b).map(|(&x, &y)| x | y).collect()
    }

    fn xor(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("xor", a, b) {
            return vec![0; a.len()];
        }
        a.iter().zip(b).map(|(&x, &y)| x ^ y).collect()
    }

    fn add(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("add", a, b) {
            return vec![0; a.len()];
        }
        Concrete::ripple(a, b, 0).0
    }

    fn sub(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("sub", a, b) {
            return vec![0; a.len()];
        }
        // a - b = a + !b + 1
        let nb: Lanes = b.iter().map(|&w| !w).collect();
        Concrete::ripple(a, &nb, !0).0
    }

    fn eq(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("eq", a, b) {
            return vec![0];
        }
        let same = a.iter().zip(b).fold(!0u64, |acc, (&x, &y)| acc & !(x ^ y));
        vec![same]
    }

    fn ult(&mut self, a: &Lanes, b: &Lanes) -> Lanes {
        if !self.pair("ult", a, b) {
            return vec![0];
        }
        // a - b borrows exactly when a < b: the carry-out of a + !b + 1 is "no borrow".
        let nb: Lanes = b.iter().map(|&w| !w).collect();
        let (_, carry) = Concrete::ripple(a, &nb, !0);
        vec![!carry]
    }

    fn mux(&mut self, c: &Lanes, t: &Lanes, e: &Lanes) -> Lanes {
        if self.fault.is_some() {
            return vec![0; t.len()];
        }
        if c.len() != 1 {
            self.set(DomainFault::NotOneBit {
                op: "mux",
                got: c.len(),
            });
            return vec![0; t.len()];
        }
        if !self.pair("mux", t, e) {
            return vec![0; t.len()];
        }
        let s = c[0];
        t.iter().zip(e).map(|(&x, &y)| (s & x) | (!s & y)).collect()
    }

    fn slice(&mut self, a: &Lanes, hi: usize, lo: usize) -> Lanes {
        if self.fault.is_some() {
            return Vec::new();
        }
        if lo > hi || hi >= a.len() {
            self.set(DomainFault::BadSlice {
                width: a.len(),
                hi,
                lo,
            });
            return Vec::new();
        }
        a[lo..=hi].to_vec()
    }

    fn concat(&mut self, hi: &Lanes, lo: &Lanes) -> Lanes {
        if self.fault.is_some() {
            return Vec::new();
        }
        let width = lo.len().saturating_add(hi.len());
        if width > MAX_WIDTH {
            self.set(DomainFault::TooWide {
                op: "concat",
                width,
            });
            return Vec::new();
        }
        lo.iter().chain(hi).copied().collect()
    }

    fn fault(&self) -> Option<&DomainFault> {
        self.fault.as_ref()
    }
}

// ------------------------------------------------------------------ Symbolic --

/// The symbolic domain: values are AIG edges. It owns the graph it extends (the miter builder
/// hands it a clone of the cut AIG, so the netlist's own graph is never touched).
#[derive(Debug)]
pub struct Symbolic {
    aig: Aig,
    max_ands: usize,
    fault: Option<DomainFault>,
    /// Which value this is. Every constructor takes a fresh number, so a closure that
    /// assigns `*d = Symbolic::new(..)` (to wipe the sticky fault or lift the AND budget)
    /// leaves a domain with a different identity, which the miter builder detects.
    id: u64,
}

/// The source of [`Symbolic`] identities.
static NEXT_SYMBOLIC_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Symbolic {
    /// A domain over `aig`, refusing to grow it past `max_ands` AND nodes.
    pub fn new(aig: Aig, max_ands: usize) -> Symbolic {
        Symbolic {
            aig,
            max_ands,
            fault: None,
            id: NEXT_SYMBOLIC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// The identity of this value (see the field).
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// The graph.
    pub fn aig(&self) -> &Aig {
        &self.aig
    }

    /// The graph, mutably. Crate-private: only the miter builder adds raw nodes (its XORs); a
    /// specification builds through the [`BvDomain`] operations.
    pub(crate) fn aig_mut(&mut self) -> &mut Aig {
        &mut self.aig
    }

    /// Give the graph back.
    pub fn into_aig(self) -> Aig {
        self.aig
    }

    fn set(&mut self, f: DomainFault) {
        if self.fault.is_none() {
            self.fault = Some(f);
        }
    }

    /// Record `TooLarge` if the graph passed its budget.
    fn guard(&mut self) {
        let ands = self.aig.num_ands();
        if ands > self.max_ands {
            self.set(DomainFault::TooLarge {
                ands,
                max: self.max_ands,
            });
        }
    }

    fn pair(&mut self, op: &'static str, a: &BitVec, b: &BitVec) -> bool {
        if self.fault.is_some() {
            return false;
        }
        if a.width() != b.width() {
            self.set(DomainFault::WidthMismatch {
                op,
                left: a.width(),
                right: b.width(),
            });
            return false;
        }
        true
    }

    fn zeros(width: usize) -> BitVec {
        BitVec::constant(width, 0)
    }
}

impl BvDomain for Symbolic {
    type V = BitVec;

    fn width(&self, v: &BitVec) -> usize {
        v.width()
    }

    fn constant(&mut self, width: usize, value: u128) -> BitVec {
        if self.fault.is_some() {
            return Symbolic::zeros(0);
        }
        if width > MAX_WIDTH {
            self.set(DomainFault::TooWide {
                op: "constant",
                width,
            });
            return Symbolic::zeros(0);
        }
        BitVec::constant(width, value)
    }

    fn not(&mut self, a: &BitVec) -> BitVec {
        bv::not(a)
    }

    fn and(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("and", a, b) {
            return Symbolic::zeros(a.width());
        }
        let r = bv::and(&mut self.aig, a, b);
        self.guard();
        r
    }

    fn or(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("or", a, b) {
            return Symbolic::zeros(a.width());
        }
        let r = bv::or(&mut self.aig, a, b);
        self.guard();
        r
    }

    fn xor(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("xor", a, b) {
            return Symbolic::zeros(a.width());
        }
        let r = bv::xor(&mut self.aig, a, b);
        self.guard();
        r
    }

    fn add(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("add", a, b) {
            return Symbolic::zeros(a.width());
        }
        let r = bv::add(&mut self.aig, a, b);
        self.guard();
        r
    }

    fn sub(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("sub", a, b) {
            return Symbolic::zeros(a.width());
        }
        let r = bv::sub(&mut self.aig, a, b);
        self.guard();
        r
    }

    fn eq(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("eq", a, b) {
            return Symbolic::zeros(1);
        }
        let e = bv::eq(&mut self.aig, a, b);
        self.guard();
        BitVec { bits: vec![e] }
    }

    fn ult(&mut self, a: &BitVec, b: &BitVec) -> BitVec {
        if !self.pair("ult", a, b) {
            return Symbolic::zeros(1);
        }
        let e = bv::ult(&mut self.aig, a, b);
        self.guard();
        BitVec { bits: vec![e] }
    }

    fn mux(&mut self, c: &BitVec, t: &BitVec, e: &BitVec) -> BitVec {
        if self.fault.is_some() {
            return Symbolic::zeros(t.width());
        }
        if c.width() != 1 {
            self.set(DomainFault::NotOneBit {
                op: "mux",
                got: c.width(),
            });
            return Symbolic::zeros(t.width());
        }
        if !self.pair("mux", t, e) {
            return Symbolic::zeros(t.width());
        }
        let r = bv::ite(&mut self.aig, c.bits[0], t, e);
        self.guard();
        r
    }

    fn slice(&mut self, a: &BitVec, hi: usize, lo: usize) -> BitVec {
        if self.fault.is_some() {
            return Symbolic::zeros(0);
        }
        if lo > hi || hi >= a.width() {
            self.set(DomainFault::BadSlice {
                width: a.width(),
                hi,
                lo,
            });
            return Symbolic::zeros(0);
        }
        bv::extract(a, hi, lo)
    }

    fn concat(&mut self, hi: &BitVec, lo: &BitVec) -> BitVec {
        if self.fault.is_some() {
            return Symbolic::zeros(0);
        }
        let width = lo.width().saturating_add(hi.width());
        if width > MAX_WIDTH {
            self.set(DomainFault::TooWide {
                op: "concat",
                width,
            });
            return Symbolic::zeros(0);
        }
        bv::concat(hi, lo)
    }

    fn fault(&self) -> Option<&DomainFault> {
        self.fault.as_ref()
    }
}
