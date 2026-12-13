//! # The stack-pointer invariant and the pure mod-3 stack (VER18 12.3)
//!
//! PF46 section 5: "three registers of `W` bits and a pointer that counts modulo 3". The pointer
//! is two bits wide, so it has four values and **3 is not a legal one**: the specification does
//! not say what a fourth slot would do. `stack_spec.rs` (the *all-states* claim) therefore had
//! to state what the netlist does at 3 (it indexes like 2, a push writes slot 2 and wraps to 0, a
//! pop goes to 2), a fact in neither PF46 nor PF46d. This file is the other way to be honest
//! about it:
//!
//! ```text
//!   Inv_stack(s) = NOT( ptr[1] AND ptr[0] )          "the pointer is not 3"
//!   base  : reset forces ptr = 0                      (the reset claim, any state, rst = 1)
//!   step  : 0 -> 1 -> 2 -> 0 on push, 0 -> 2 -> 1 -> 0 on pop, otherwise hold: never 3
//! ```
//!
//! The invariant is established by 1-induction (`Claim::invariant`: a `base` row and a `step` row).
//! Then a **new step specification, [`StackModSpec`]**, is written in PF46's own words, with
//! nothing about 3 in it, and the claim is stated *under* the invariant (`with_inv`): it is
//! only asserted on states the pointer of which is 0, 1 or 2. Both claims stay: the
//! all-states claim is evidence about the netlist at 3, this one is the clean statement about
//! the states that can occur.
//!
//! ## What this adds, and what it does not
//!
//! On a pointer in {0, 1, 2} [`StackModSpec`] is **equal** to the all-states `StackSpec`: the two
//! differ only at `ptr = 3`, which the invariant excludes. So the under-Inv rows are logically
//! *entailed* by the all-states rows. Their value is the cleaner PF46 statement (nothing about
//! a pointer value PF46 does not have), not extra proof strength.
//!
//! ## The pure specification
//!
//!
//! ```text
//!   slot p      the slot named by the pointer, p in {0, 1, 2}
//!   top    = s[(p - 1) mod 3]                                  what a pop reads
//!   push   : s[p] <- din ; p <- (p + 1) mod 3
//!   pop    : p <- (p - 1) mod 3
//!   push and pop together: push wins (PF46 6.4)     neither: hold     rst: everything 0
//! ```
//!
//! "mod 3" is written as the arithmetic it is: `p + 1`, then 0 if that is 3; `p - 1`, then 2 if
//! `p` was 0. A slot is selected by comparing `p` with 0, 1 and 2. A bit-vector language has
//! no "undefined", so the expressions evaluate to *something* at `p = 3`: a push finds no slot
//! (it writes none), a read of `s[(p - 1) mod 3]` lands on slot 2 (which the netlist, indexing
//! like 2, does not do). Those values are artifacts of the notation; the claim never relies on
//! them, because under `Inv` no state has `p = 3`. That they differ from the netlist is exactly
//! why the invariant is *necessary*: see `tests/reset_inv.rs`, which runs this very
//! specification without the invariant and gets a counterexample with `ptr = 3` (VER18 7.2's
//! necessity control; the engine has no `M-relax` yet, so the test does it by running the claim
//! unconditioned).
//!
//! The slots of the netlist are rotated against PF46's (`stack_spec.rs`, "The netlist's rotated
//! slots"); [`StackLayout`] gives the flop order and this file converts at the edges the same
//! way: `s_j = e_((j + 1) mod 3)`.

use crate::stack_spec::{gather, Field, StackLayout};
use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// `Inv_stack(s) = NOT(ptr[1] AND ptr[0])` over the flops of a stack at entry width `w`.
#[derive(Clone, Copy, Debug)]
pub struct PtrNotThree {
    /// The entry width of the stack the predicate is read against (it fixes the flop order).
    pub w: usize,
}

impl Pred for PtrNotThree {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let lay = StackLayout::new(self.w);
        let at = |f: Field| {
            lay.owner
                .iter()
                .position(|&x| x == f)
                .expect("every field of the stack is one of its flops")
        };
        let p0 = d.bit(&io.state, at(Field::Ptr(0)));
        let p1 = d.bit(&io.state, at(Field::Ptr(1)));
        let both = d.and(&p1, &p0);
        d.not(&both)
    }
}

/// The pure mod-3 stack, one clock (PF46 section 5 and 6.4), valid where the pointer is 0, 1 or 2.
#[derive(Clone, Copy, Debug)]
pub struct StackModSpec {
    /// The entry width, 1 to 16.
    pub w: usize,
}

impl StackModSpec {
    /// The specification at width `w`.
    ///
    /// # Panics
    /// If `w` is not in 1 to 16.
    pub fn new(w: usize) -> StackModSpec {
        assert!((1..=16).contains(&w), "stack width {} is outside 1..=16", w);
        StackModSpec { w }
    }
}

impl Spec for StackModSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        assert!(
            (1..=16).contains(&self.w),
            "stack width {} is outside 1..=16",
            self.w
        );
        let lay = StackLayout::new(self.w);
        let (push, pop, din, rst) = (&io.inputs[0], &io.inputs[1], &io.inputs[2], &io.inputs[4]);
        let n = lay.owner.len();
        let zero_state = d.constant(n, 0);
        // Async reset: the logic sees the cleared state (VER18 3.5).
        let q = d.mux(rst, &zero_state, &io.state);
        let entry = |d: &mut D, i: usize| -> D::V {
            let pos: Vec<usize> = (0..self.w)
                .map(|b| {
                    lay.owner
                        .iter()
                        .position(|&f| f == Field::Entry(i, b))
                        .expect("every entry bit is a flop")
                })
                .collect();
            gather(d, &q, &pos)
        };
        let (e0, e1, e2) = (entry(d, 0), entry(d, 1), entry(d, 2));
        let ptr_pos: Vec<usize> = (0..2)
            .map(|b| {
                lay.owner
                    .iter()
                    .position(|&f| f == Field::Ptr(b))
                    .expect("both pointer bits are flops")
            })
            .collect();
        let p = gather(d, &q, &ptr_pos);
        // PF46 slots: s_j = e_((j + 1) mod 3).
        let (s0, s1, s2) = (e1, e2, e0);

        let k = |d: &mut D, v: u128| d.constant(2, v);
        let (k0, k1, k2) = (k(d, 0), k(d, 1), k(d, 2));
        let one = k(d, 1);
        let (is0, is1, is2) = (d.eq(&p, &k0), d.eq(&p, &k1), d.eq(&p, &k2));

        // (p - 1) mod 3 and (p + 1) mod 3, as arithmetic and a wrap.
        let p_minus = d.sub(&p, &one);
        let prev = d.mux(&is0, &k2, &p_minus);
        let p_plus = d.add(&p, &one);
        let next_p = d.mux(&is2, &k0, &p_plus);

        // top = s[prev]: three slots, selected by comparing `prev` with 0 and 1 (2 is the rest).
        let prev_is0 = d.eq(&prev, &k0);
        let prev_is1 = d.eq(&prev, &k1);
        let top = {
            let t = d.mux(&prev_is1, &s1, &s2);
            d.mux(&prev_is0, &s0, &t)
        };

        // push: s[p] <- din, where a slot is selected by p = 0, p = 1, p = 2 (no default).
        let w0 = d.and(push, &is0);
        let w1 = d.and(push, &is1);
        let w2 = d.and(push, &is2);
        let n0 = d.mux(&w0, din, &s0);
        let n1 = d.mux(&w1, din, &s1);
        let n2 = d.mux(&w2, din, &s2);
        // Pointer: push wins over pop, otherwise hold.
        let p_next = {
            let t = d.mux(pop, &prev, &p);
            d.mux(push, &next_p, &t)
        };

        // Back to kit entries: e_k = s_((k + 2) mod 3), and out to the flops.
        let (ne0, ne1, ne2) = (n2, n0, n1);
        let fields: Vec<D::V> = lay
            .owner
            .iter()
            .map(|&f| match f {
                Field::Entry(i, b) => {
                    let e = [&ne0, &ne1, &ne2][i];
                    d.bit(e, b)
                }
                Field::Ptr(b) => d.bit(&p_next, b),
            })
            .collect();
        let mut next = fields[0].clone();
        for f in &fields[1..] {
            next = d.concat(f, &next);
        }
        let next = d.mux(rst, &zero_state, &next);
        SpecOut {
            outputs: vec![top, p],
            next: Some(next),
        }
    }
}

/// The native-integer form of [`StackModSpec`] (VER18 7.5: an enumerated obligation compares the
/// bit-vector form with a native function). Written on purpose in a different style: plain
/// integers, `(p + 1) % 3`, an array of slots indexed by the pointer, no bit-vector operators.
/// It is only compared where the invariant holds, so it says nothing about `ptr = 3`.
///
/// Conventions as in `stack_spec::stack_native`: inputs `push, pop, din, clk, rst`; outputs
/// `top, ptr`; the state is the flops in [`StackLayout`] order; entry `e_k` is PF46 slot
/// `(k + 2) % 3`.
pub fn stack_mod_native(w: usize) -> impl Fn(&NativeIo) -> NativeOut {
    assert!((1..=16).contains(&w), "stack width {w} is outside 1..=16");
    let lay = StackLayout::new(w);
    move |io| {
        let push = io.inputs[0] & 1 == 1;
        let pop = io.inputs[1] & 1 == 1;
        let din = io.inputs[2] & ((1u64 << w) - 1);
        let reset = io.inputs[4] & 1 == 1;
        // Reset: the logic sees an all-zero state, and the next state is all zero.
        let state = if reset { 0 } else { io.state };
        // Unpack: slot[j] is the kit entry (j + 1) % 3.
        let mut slot = [0u64; 3];
        let mut ptr = 0usize;
        for (k, f) in lay.owner.iter().enumerate() {
            let bit = (state >> k) & 1;
            match *f {
                Field::Entry(i, b) => slot[(i + 2) % 3] |= bit << b,
                Field::Ptr(b) => ptr |= (bit as usize) << b,
            }
        }
        let top = slot[(ptr + 2) % 3];
        let mut next_ptr = ptr;
        if push {
            // `ptr = 3` is outside the invariant, where this form is never compared (the
            // enumeration evaluates it only on lanes where `Inv` holds). A push there writes no
            // slot, as in the bit-vector form, instead of indexing past the three entries.
            if let Some(s) = slot.get_mut(ptr) {
                *s = din;
            }
            next_ptr = (ptr + 1) % 3;
        } else if pop {
            next_ptr = (ptr + 2) % 3;
        }
        let mut next = 0u64;
        for (k, f) in lay.owner.iter().enumerate() {
            let bit = match *f {
                Field::Entry(i, b) => (slot[(i + 2) % 3] >> b) & 1,
                Field::Ptr(b) => ((next_ptr >> b) & 1) as u64,
            };
            next |= bit << k;
        }
        NativeOut {
            outputs: vec![top, ptr as u64],
            next: if reset { 0 } else { next },
        }
    }
}
