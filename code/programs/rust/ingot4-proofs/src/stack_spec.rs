//! # The Ingot-4 return stack, one clock (a `step-equiv` specification)
//!
//! Sources: PF46 section 5 ("Stack: three registers of `W` bits and a pointer that counts
//! modulo 3. `push`: write slot `ptr`, then `ptr <- (ptr + 1) mod 3`. `pop`: `ptr <- (ptr - 1)
//! mod 3`, then read slot `ptr`. There is no overflow or underflow detection: a fourth nested
//! call silently overwrites the oldest return address"), PF46 section 5 again for reset
//! ("stack pointer = 0"), and PF46 section 6 for the `JMS` push and the `BBL` pop. Three facts
//! are **not** in PF46 and come only from the headers of `ingot4-netlist/src/stack.rs` and
//! `hnl-builder/src/datapath/seq.rs`, so for them this file is not an independent source:
//! (1) push beats pop when both are asserted (the decoder never does that); (2) reset clears the
//! three entries as well as the pointer (PF46 section 5 names only the pointer); (3) what a
//! pointer value of 3 does. The pointer is two bits, so the value 3 exists although it counts
//! modulo 3 and cannot be reached from reset; a step claim holds for every state, reachable or
//! not, so this file has to say what the netlist does there: it indexes like 2 (the read mux
//! clamps, `datapath::mux_tree`), a push writes slot 2 and wraps to 0, a pop goes to 2.
//!
//! ```text
//!   PF46 slots s0 s1 s2 and pointer p; reset q_eff = 0
//!   top    = the slot a pop reads  = s[(p - 1) mod 3]        (an output; p = 3 reads like p = 2)
//!   push   : s[p] <- din ; p <- (p + 1) mod 3                (p = 3: writes s2, p <- 0)
//!   pop    : p <- (p - 1) mod 3                              (p = 0: p <- 2; p = 3: p <- 2)
//!   neither: hold            push and pop: push wins
//!   next state = rst ? 0 : that
//! ```
//!
//! ## The netlist's rotated slots
//!
//! The kit keeps its pointer **on the top entry** (the header of `stack.rs` says so): after a push
//! the pointer has moved first and the entry written is the new top. So kit entry `e_k` is PF46
//! slot `k - 1 (mod 3)`, that is `s_j = e_((j + 1) mod 3)`. The observable behaviour (which value
//! a pop returns, including after wrap-around) is the same; this file works in PF46's slots and
//! converts at the edges.
//!
//! ## Flop order
//!
//! HNLF sorts flops by instance name as bytes. The state is `e0_q_0 .. e2_q_(W-1)` (entry `i`,
//! bit `b`, named `e{i}_q_{b}`) then the pointer `sp_0 sp_1`; at `W >= 11` the bit order inside
//! an entry is `0 1 10 11 2 ...`. [`StackLayout`] derives the order by sorting those names, and
//! `tests/mem.rs` checks it against the netlist's symbol table.
//!
//! Ports, in order. Inputs: `push`, `pop`, `din[W]`, `clk` (not a variable), `rst`. Outputs:
//! `top[W]`, `ptr[2]`. State: `3 W + 2` flops.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The stack depth (PF46 section 5).
pub const DEPTH: usize = 3;

/// What one flop of the state is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Bit `b` of kit entry `i`.
    Entry(usize, usize),
    /// Bit `b` of the pointer.
    Ptr(usize),
}

/// The state in flop order: `owner[k]` says what flop `k` holds.
#[derive(Clone, Debug)]
pub struct StackLayout {
    /// The width of an entry.
    pub w: usize,
    /// What each flop holds, in flop order.
    pub owner: Vec<Field>,
}

impl StackLayout {
    /// The layout at entry width `w`: the fields sorted by their instance names, as bytes.
    pub fn new(w: usize) -> StackLayout {
        let mut named: Vec<(String, Field)> = Vec::new();
        for i in 0..DEPTH {
            for b in 0..w {
                named.push((format!("e{i}_q_{b}"), Field::Entry(i, b)));
            }
        }
        for b in 0..2 {
            named.push((format!("sp_{b}"), Field::Ptr(b)));
        }
        named.sort_by(|a, b| a.0.cmp(&b.0));
        StackLayout {
            w,
            owner: named.into_iter().map(|(_, f)| f).collect(),
        }
    }

    /// The instance names in flop order (for the test against the netlist).
    pub fn names(&self) -> Vec<String> {
        self.owner
            .iter()
            .map(|f| match f {
                Field::Entry(i, b) => format!("e{i}_q_{b}"),
                Field::Ptr(b) => format!("sp_{b}"),
            })
            .collect()
    }

    /// The flop holding `field`.
    fn at(&self, field: Field) -> usize {
        self.owner.iter().position(|&f| f == field).unwrap_or(0)
    }
}

/// The stack specification at entry width `w`.
#[derive(Clone, Copy, Debug)]
pub struct StackSpec {
    /// The width of a return address, 1 to 16.
    pub w: usize,
    /// Only a test sets this: pop beats push (wrong; PF46 header says push wins).
    pub pop_beats_push: bool,
    /// Only a test sets this: a pop reads slot `p` instead of slot `p - 1` (wrong).
    pub top_is_slot_ptr: bool,
}

impl StackSpec {
    /// The correct specification at width `w` (1 to 16).
    ///
    /// # Panics
    /// If `w` is not in 1 to 16.
    pub fn new(w: usize) -> StackSpec {
        check_width(w);
        StackSpec {
            w,
            pop_beats_push: false,
            top_is_slot_ptr: false,
        }
    }
}

fn check_width(w: usize) {
    assert!((1..=16).contains(&w), "stack width {w} is outside 1..=16");
}

/// Bits `positions[0]`, `positions[1]`, ... of `v`, as one value (bit 0 first).
fn gather<D: BvDomain>(d: &mut D, v: &D::V, positions: &[usize]) -> D::V {
    let mut out = d.bit(v, positions[0]);
    for &p in &positions[1..] {
        let b = d.bit(v, p);
        out = d.concat(&b, &out);
    }
    out
}

impl Spec for StackSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        check_width(self.w);
        let lay = StackLayout::new(self.w);
        let (push, pop, din, rst) = (&io.inputs[0], &io.inputs[1], &io.inputs[2], &io.inputs[4]);
        let n = lay.owner.len();
        let zero_state = d.constant(n, 0);
        let q = d.mux(rst, &zero_state, &io.state);
        // Kit entries and the pointer, read out of the flops.
        let entry = |d: &mut D, i: usize| -> D::V {
            let pos: Vec<usize> = (0..self.w).map(|b| lay.at(Field::Entry(i, b))).collect();
            gather(d, &q, &pos)
        };
        let (e0, e1, e2) = (entry(d, 0), entry(d, 1), entry(d, 2));
        let p = gather(d, &q, &[lay.at(Field::Ptr(0)), lay.at(Field::Ptr(1))]);
        // PF46 slots: s_j = e_((j + 1) mod 3).
        let (s0, s1, s2) = (e1, e2, e0);

        let c = |d: &mut D, k: u128| d.constant(2, k);
        let (k0, k1, k2) = (c(d, 0), c(d, 1), c(d, 2));
        let (is0, is1, is2) = (d.eq(&p, &k0), d.eq(&p, &k1), d.eq(&p, &k2));
        let is3 = {
            let k3 = c(d, 3);
            d.eq(&p, &k3)
        };
        let high = d.or(&is2, &is3);

        // The slot a pop reads, s[(p - 1) mod 3]; or s[p] in the wrong form. (Both forms are
        // built and the knob indexes between them: no branch on a field, which keeps the
        // generic code one path for every domain.)
        let popped_ok = {
            let t = d.mux(&is1, &s0, &s1);
            d.mux(&is0, &s2, &t)
        };
        let popped_bad = {
            let t = d.mux(&is1, &s1, &s2);
            d.mux(&is0, &s0, &t)
        };
        let popped = [popped_ok, popped_bad][usize::from(self.top_is_slot_ptr)].clone();

        // push: write s[p] (p = 3 writes s2), then p <- (p + 1) mod 3 (p = 3 goes to 0).
        let writing = {
            let np = d.not(pop);
            let push_only = d.and(push, &np);
            [push.clone(), push_only][usize::from(self.pop_beats_push)].clone()
        };
        let w0 = d.and(&writing, &is0);
        let w1 = d.and(&writing, &is1);
        let w2 = d.and(&writing, &high);
        let n0 = d.mux(&w0, din, &s0);
        let n1 = d.mux(&w1, din, &s1);
        let n2 = d.mux(&w2, din, &s2);
        let one = c(d, 1);
        let p_plus = d.add(&p, &one);
        let p_push = d.mux(&high, &k0, &p_plus);
        // pop: p <- (p - 1) mod 3 (p = 0 goes to 2, p = 3 to 2).
        let p_minus = d.sub(&p, &one);
        let p_pop = d.mux(&is0, &k2, &p_minus);
        let p_next = {
            let t = d.mux(pop, &p_pop, &p);
            let push_wins = d.mux(push, &p_push, &t);
            let t = d.mux(push, &p_push, &p);
            let pop_wins = d.mux(pop, &p_pop, &t);
            [push_wins, pop_wins][usize::from(self.pop_beats_push)].clone()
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
            outputs: vec![popped, p],
            next: Some(next),
        }
    }
}

/// The native-integer form at entry width `w` (state up to 64 bits: `3 w + 2 <= 64`).
pub fn stack_native(spec: StackSpec) -> impl Fn(&NativeIo) -> NativeOut {
    check_width(spec.w);
    let w = spec.w;
    let lay = StackLayout::new(w);
    let mask = (1u64 << w) - 1;
    move |io| {
        let (push, pop, din, rst) = (
            io.inputs[0] & 1,
            io.inputs[1] & 1,
            io.inputs[2] & mask,
            io.inputs[4] & 1,
        );
        let q = if rst == 1 { 0 } else { io.state };
        let mut e = [0u64; 3];
        let mut p = 0u64;
        for (k, f) in lay.owner.iter().enumerate() {
            let bit = (q >> k) & 1;
            match *f {
                Field::Entry(i, b) => e[i] |= bit << b,
                Field::Ptr(b) => p |= bit << b,
            }
        }
        // PF46 slots.
        let mut s = [e[1], e[2], e[0]];
        let c = p.min(2) as usize;
        let top = s[[(c + 2) % 3, c][usize::from(spec.top_is_slot_ptr)]];
        // Push wins, or (in the wrong form) pop wins: whoever loses is masked when both are set.
        let pw = u64::from(spec.pop_beats_push);
        let do_push = push & (1 ^ (pw & pop));
        let do_pop = pop & (1 ^ ((1 ^ pw) & push));
        let mut np = p;
        if do_push == 1 {
            s[c] = din;
            np = if p >= 2 { 0 } else { p + 1 };
        } else if do_pop == 1 {
            np = if p == 0 { 2 } else { p - 1 };
        }
        let ne = [s[2], s[0], s[1]];
        let mut next = 0u64;
        for (k, f) in lay.owner.iter().enumerate() {
            let bit = match *f {
                Field::Entry(i, b) => (ne[i] >> b) & 1,
                Field::Ptr(b) => (np >> b) & 1,
            };
            next |= bit << k;
        }
        NativeOut {
            outputs: vec![top, p],
            next: if rst == 1 { 0 } else { next },
        }
    }
}
